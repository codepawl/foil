use super::{
    strip, MeshResult, Operation, ToolMesh, ToolRequest, ToolResult, UnwrapConfig, UvOperation,
};
use crate::edit::{mark_material_seams, subset};
use crate::mesh::{cross3, norm_sq3, sub3, PreparedMesh};
use crate::parameterize::{measure_for_join, signed_uv_area, ParameterizedChart as Chart};
use crate::{existing, join, pack, MeshInput, UvOutput};
use std::collections::HashMap;

fn area(chart: &Chart) -> f64 {
    chart
        .disk
        .local_faces
        .iter()
        .map(|&face| signed_uv_area(&chart.uvs, face).abs())
        .sum()
}

fn surface(mesh: &MeshInput, chart: &Chart) -> f64 {
    chart
        .disk
        .global_faces
        .iter()
        .map(|&face| {
            let [a, b, c] = mesh.faces[face].map(|i| mesh.positions[i]);
            0.5 * norm_sq3(cross3(sub3(b, a), sub3(c, a))).sqrt()
        })
        .sum()
}

fn rescale(chart: &mut Chart, target: f64) -> Result<(), String> {
    let scale = (target / area(chart)).sqrt();
    if !(scale.is_finite() && scale > 0.0 && target.is_finite()) {
        return Err("Use nondegenerate triangles and finite UV areas for this operation".into());
    }
    let [u, v] = chart.uvs[0];
    for point in &mut chart.uvs {
        *point = [(point[0] - u) * scale, (point[1] - v) * scale];
    }
    chart.area_3d = target;
    Ok(())
}

fn cleanup(
    item: &ToolMesh,
    charts: Vec<Chart>,
    config: &UnwrapConfig,
    threshold: usize,
) -> Result<Vec<Chart>, String> {
    let mut mesh = if config.weld_positions {
        crate::weld_coincident_positions(&item.mesh)
    } else {
        item.mesh.clone()
    };
    mark_material_seams(&mut mesh, &item.materials);
    let prepared = PreparedMesh::from_input(&crate::normalize_to_unit_size(&mesh));
    let mut eligible = Vec::new();
    let mut source = HashMap::new();
    let mut sizes = vec![0.0; mesh.faces.len()];
    let mut result = Vec::new();
    for mut chart in charts {
        // A mirrored island may be intentional. Keep its orientation and seams.
        if chart.disk.local_faces.len() > join::MAX_COMBINED
            || chart
                .disk
                .local_faces
                .iter()
                .any(|&face| signed_uv_area(&chart.uvs, face) <= 0.0)
        {
            result.push(chart);
            continue;
        }
        // The source subset has its own bounds. Compare both sides of a
        // proposed join in the same frame as the full prepared mesh.
        for (&global, &local) in chart.disk.global_faces.iter().zip(&chart.disk.local_faces) {
            for (corner, &index) in local.iter().enumerate() {
                chart.disk.local_positions[index] =
                    prepared.positions[prepared.faces[global][corner]];
            }
        }
        let measured = measure_for_join(&chart);
        if measured.has_defects || measured.area_3d <= 1e-12 {
            result.push(chart);
            continue;
        }
        let first = chart.disk.global_faces[0];
        sizes[first] = chart.area_3d;
        source.insert(first, chart);
        eligible.push(measured);
    }
    let costs = crate::visibility::compute_cut_costs(&prepared, &vec![1.0; prepared.edges.len()]);
    let merged = join::merge_small_charts(&prepared, eligible, &costs, threshold, false);
    for mut chart in merged {
        let faces = &chart.disk.global_faces;
        if source
            .get(&faces[0])
            .is_some_and(|old| old.disk.global_faces.len() == faces.len())
        {
            result.push(source.remove(&faces[0]).unwrap());
        } else {
            let target = faces.iter().map(|&i| sizes[i]).sum();
            rescale(&mut chart, target)?;
            result.push(chart);
        }
    }
    Ok(result)
}

type Triangle = [[f64; 2]; 3];

fn movable(
    item: &ToolMesh,
    config: &UnwrapConfig,
    reserved: &mut Vec<Triangle>,
) -> Result<Vec<Chart>, String> {
    let edit = item.edit(false);
    let active = edit.active_faces(&item.mesh, UvOperation::Pack)?;
    for (i, corners) in item.corner_uvs.chunks_exact(3).enumerate() {
        if item.selected_faces.get(i) == Some(&0) {
            reserved.push([corners[0], corners[1], corners[2]]);
        }
    }
    let source = UvOutput {
        positions: item.mesh.positions.clone(),
        face_positions: subset(&item.mesh.faces, &active, 1),
        uvs: subset(&item.corner_uvs, &active, 3),
        face_uvs: (0..active.len())
            .map(|i| [3 * i, 3 * i + 1, 3 * i + 2])
            .collect(),
    };
    let (charts, _) = existing::islands(&source, config, &subset(&item.materials, &active, 1))?;
    let mut moving = Vec::new();
    for mut chart in charts {
        for face in &mut chart.disk.global_faces {
            *face = active[*face];
        }
        if !item.pinned_corners.is_empty()
            && chart
                .disk
                .global_faces
                .iter()
                .any(|&i| item.pinned_corners[3 * i..3 * i + 3].contains(&1))
        {
            for &face in &chart.disk.local_faces {
                reserved.push(face.map(|i| chart.uvs[i]));
            }
        } else {
            moving.push(chart);
        }
    }
    Ok(moving)
}

fn indexed(item: &ToolMesh, corners: &[[f64; 2]]) -> Result<MeshResult, String> {
    let mut ids = HashMap::new();
    let mut output = MeshResult::default();
    for (face, vertices) in item.mesh.faces.iter().enumerate() {
        let mut indices = [0; 3];
        for i in 0..3 {
            let point = corners[3 * face + i];
            if point.iter().any(|x| !x.is_finite()) {
                return Err("UV coordinates exceed the supported range".into());
            }
            let key = (
                vertices[i],
                point.map(f64::to_bits),
                item.materials.get(face),
            );
            indices[i] = *ids.entry(key).or_insert_with(|| {
                output.uvs.push(point);
                output.uvs.len() - 1
            });
        }
        output.face_uvs.push(indices);
    }
    Ok(output)
}

pub(super) fn arrange(request: &ToolRequest, config: &UnwrapConfig) -> Result<ToolResult, String> {
    let mut charts = Vec::new();
    let mut owners = Vec::new();
    let mut reserved = Vec::new();
    for (index, item) in request.meshes.iter().enumerate() {
        let mut moving = movable(item, config, &mut reserved)?;
        if request.operation == Operation::Cleanup {
            let count = moving.len();
            moving = cleanup(item, moving, config, request.max_faces)?;
            if count == moving.len() {
                return Ok(ToolResult {
                    meshes: vec![indexed(item, &item.corner_uvs)?],
                });
            }
        }
        for mut chart in moving {
            let mut target = chart.area_3d;
            if request.operation == Operation::Straighten {
                strip::straighten(&mut chart, &item.mesh.face_groups)?;
            }
            if request.density > 0.0 {
                target = surface(&item.mesh, &chart)
                    * (request.density / config.resolution as f64).powi(2);
            }
            rescale(&mut chart, target)?;
            owners.push(index);
            charts.push(chart);
        }
    }
    let rules = pack::PackRules {
        lock_rotation: request.lock_rotation || request.operation == Operation::Straighten,
        minimum_coverage: None,
        reserved: &reserved,
        paired: false,
    };
    pack::place_tiles(
        &mut charts,
        config,
        &rules,
        request.tile_start,
        request.tile_count,
        request.density > 0.0,
    )?;
    let mut corners: Vec<_> = request
        .meshes
        .iter()
        .map(|item| item.corner_uvs.clone())
        .collect();
    for (chart, owner) in charts.iter().zip(owners) {
        for (&face, &tri) in chart.disk.global_faces.iter().zip(&chart.disk.local_faces) {
            let points = tri.map(|id| chart.uvs[id]);
            existing::check_uv_area(&points, [0, 1, 2], face)?;
            // Both adapters write 32-bit channels. High UDIM offsets can
            // collapse a tiny triangle even if the solver sees a valid area.
            let stored = points.map(|point| point.map(|v| (v as f32) as f64));
            let before = signed_uv_area(&points, [0, 1, 2]);
            let after = signed_uv_area(&stored, [0, 1, 2]);
            if !after.is_finite() || before * after <= 0.0 {
                return Err(format!("Face {face} collapses at float32 precision. Increase density or choose a lower tile"));
            }
            corners[owner][3 * face..3 * face + 3].copy_from_slice(&points);
        }
    }
    let meshes = request
        .meshes
        .iter()
        .zip(corners)
        .map(|(item, uv)| indexed(item, &uv))
        .collect::<Result<_, _>>()?;
    Ok(ToolResult { meshes })
}
