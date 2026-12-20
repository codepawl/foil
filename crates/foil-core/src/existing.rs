//! Islands in an existing atlas follow UV continuity, irrespective of old UV indices.
use crate::fast_hash::HashMap;
use crate::parameterize::{balance_existing, ParameterizedChart};
use crate::segment::ChartDisk;
use crate::EditOptions;
use crate::{pack, validate_input, MeshInput, StageTimer, UnwrapConfig, UnwrapStats, UvOutput};

/// Fit existing islands into one tile using translation, rotation and a common scale.
/// Two triangles join only across a shared edge with matching UVs at both ends.
pub fn pack_uvs(
    input: &UvOutput,
    config: &UnwrapConfig,
) -> Result<(UvOutput, UnwrapStats), String> {
    pack_edited(input, config, &EditOptions::default(), &[])
}

pub(crate) fn pack_edited(
    input: &UvOutput,
    config: &UnwrapConfig,
    edit: &EditOptions<'_>,
    reserved: &[[[f64; 2]; 3]],
) -> Result<(UvOutput, UnwrapStats), String> {
    let mut timer = StageTimer::start();
    let (charts, mut stats) = islands(input, config, edit.materials)?;
    // A pin fixes the whole island during a rigid packing operation.
    let (fixed, mut charts): (Vec<_>, Vec<_>) = charts.into_iter().partition(|chart| {
        !edit.pinned_corners.is_empty()
            && chart
                .disk
                .global_faces
                .iter()
                .any(|&i| edit.pinned_corners[3 * i..3 * i + 3].contains(&1))
    });
    if charts.is_empty() {
        // The source may have one UV index per corner. Retain island connectivity.
        let mut output = UvOutput {
            positions: input.positions.clone(),
            face_positions: input.face_positions.clone(),
            uvs: Vec::new(),
            face_uvs: vec![[0; 3]; input.face_positions.len()],
        };
        for chart in fixed {
            append_chart(&mut output, chart);
        }
        stats.prep_ms = timer.elapsed_ms_and_reset();
        stats.runtime_ms = stats.prep_ms;
        return Ok((output, stats));
    }
    let mut obstacles = reserved.to_vec();
    for chart in &fixed {
        for &face in &chart.disk.local_faces {
            obstacles.push(face.map(|i| chart.uvs[i]));
        }
    }
    // Remove old tile offsets before rotating. A shared scale preserves relative texel density.
    let mut extent = 0.0_f64;
    for chart in &mut charts {
        let origin = chart.uvs[0];
        for point in &mut chart.uvs {
            for axis in 0..2 {
                point[axis] -= origin[axis];
                extent = extent.max(point[axis].abs());
            }
        }
    }
    if !extent.is_finite() || extent == 0.0 {
        return Err("Pass UV islands with finite nonzero extents".into());
    }
    for chart in &mut charts {
        for point in &mut chart.uvs {
            point[0] /= extent;
            point[1] /= extent;
        }
        // The packer sizes its search by the area in chart coordinates.
        chart.area_3d = chart
            .disk
            .local_faces
            .iter()
            .map(|&face| crate::parameterize::signed_uv_area(&chart.uvs, face).abs())
            .sum();
    }
    stats.prep_ms = timer.elapsed_ms_and_reset();
    let rules = pack::PackRules {
        lock_rotation: edit.lock_rotation,
        paired: false,
        minimum_coverage: None,
        reserved: &obstacles,
    };
    let (mut output, coverage) = pack::pack_constrained(
        &input.positions,
        &input.face_positions,
        charts,
        config,
        false,
        false,
        &rules,
    )?;
    stats.pack_scale = coverage;
    for chart in fixed {
        stats.pack_scale += chart.area_3d;
        append_chart(&mut output, chart);
    }
    stats.pack_ms = timer.elapsed_ms_and_reset();
    stats.runtime_ms = stats.prep_ms + stats.pack_ms;
    Ok((output, stats))
}

/// Redistribute UV area within each island. Boundaries, tile offsets and winding stay fixed.
/// Islands without movable vertices, or without a safe improvement, keep their coordinates.
pub fn optimize_uvs(
    input: &UvOutput,
    config: &UnwrapConfig,
) -> Result<(UvOutput, UnwrapStats), String> {
    optimize_edited(input, config, &EditOptions::default())
}

fn append_chart(output: &mut UvOutput, chart: ParameterizedChart) {
    let offset = output.uvs.len();
    output.uvs.extend(chart.uvs);
    for (face, local) in chart.disk.global_faces.iter().zip(chart.disk.local_faces) {
        output.face_uvs[*face] = local.map(|index| offset + index);
    }
}

pub(crate) fn optimize_edited(
    input: &UvOutput,
    config: &UnwrapConfig,
    edit: &EditOptions<'_>,
) -> Result<(UvOutput, UnwrapStats), String> {
    let mut timer = StageTimer::start();
    let (charts, mut stats) = islands(input, config, edit.materials)?;
    stats.prep_ms = timer.elapsed_ms_and_reset();
    let mut output = UvOutput {
        positions: input.positions.clone(),
        face_positions: input.face_positions.clone(),
        uvs: Vec::with_capacity(input.uvs.len()),
        face_uvs: vec![[0; 3]; input.face_positions.len()],
    };
    for mut chart in charts {
        if !edit.pinned_corners.is_empty() {
            // Existing layouts store a set of fixed vertices in boundary_loop.
            let disk = &mut chart.disk;
            for (&i, local) in disk.global_faces.iter().zip(&disk.local_faces) {
                for (j, &vertex) in local.iter().enumerate() {
                    if edit.pinned_corners[3 * i + j] != 0 {
                        disk.boundary_loop.push(vertex);
                    }
                }
            }
            disk.boundary_loop.sort_unstable();
            disk.boundary_loop.dedup();
        }
        balance_existing(&mut chart);
        append_chart(&mut output, chart);
    }
    stats.parameterize_ms = timer.elapsed_ms_and_reset();
    stats.runtime_ms = stats.prep_ms + stats.parameterize_ms;
    Ok((output, stats))
}

fn prepared_layout(input: &UvOutput, config: &UnwrapConfig) -> Result<MeshInput, String> {
    if input.face_positions.is_empty() || input.face_positions.len() != input.face_uvs.len() {
        return Err("Pass one UV triangle per face and at least one triangle".into());
    }
    let mesh = MeshInput {
        positions: input.positions.clone(),
        faces: input.face_positions.clone(),
        face_groups: Vec::new(),
        forced_seams: Vec::new(),
    };
    validate_input(&mesh)?;
    if input.uvs.iter().flatten().any(|value| !value.is_finite()) {
        return Err("Pass finite UV coordinates".into());
    }
    let mesh = if config.weld_positions {
        crate::weld_coincident_positions(&mesh)
    } else {
        mesh
    };
    Ok(crate::normalize_to_unit_size(&mesh))
}

pub(crate) fn check_uv_area(
    uvs: &[[f64; 2]],
    face: [usize; 3],
    index: usize,
) -> Result<(), String> {
    let area = crate::parameterize::signed_uv_area(uvs, face);
    if !area.is_finite() || area == 0.0 {
        return Err(format!(
            "Face {index} needs a UV triangle with finite nonzero area"
        ));
    }
    Ok(())
}

fn corner_ids(input: &UvOutput, mesh: &MeshInput) -> Result<Vec<[usize; 3]>, String> {
    let mut vertices = std::collections::HashMap::new();
    let mut faces = Vec::with_capacity(mesh.faces.len());
    for (index, (face, uv_face)) in mesh.faces.iter().zip(&input.face_uvs).enumerate() {
        let mut ids = [0; 3];
        for corner in 0..3 {
            let uv = input
                .uvs
                .get(uv_face[corner])
                .ok_or_else(|| format!("Face {index} references a missing UV"))?;
            let key = (face[corner], uv.map(|value| (value + 0.0).to_bits()));
            let next = vertices.len();
            ids[corner] = *vertices.entry(key).or_insert(next);
        }
        check_uv_area(&input.uvs, *uv_face, index)?;
        faces.push(ids);
    }

    Ok(faces)
}

pub(crate) fn islands(
    input: &UvOutput,
    config: &UnwrapConfig,
    materials: &[u32],
) -> Result<(Vec<ParameterizedChart>, UnwrapStats), String> {
    let mesh = prepared_layout(input, config)?;
    let faces = corner_ids(input, &mesh)?;
    // Ambiguous non-manifold edges form boundaries. Joining through a single point
    // would incorrectly fuse islands that only touch at a corner.
    let mut directed = HashMap::default();
    for (index, face) in faces.iter().enumerate() {
        for corner in 0..3 {
            let edge = (face[corner], face[(corner + 1) % 3]);
            directed
                .entry(edge)
                .and_modify(|pair| *pair = None)
                .or_insert(Some(index));
        }
    }
    let mut visited = vec![false; faces.len()];
    let mut charts = Vec::new();
    let mut paired = 0;
    for seed in 0..faces.len() {
        if visited[seed] {
            continue;
        }
        let mut disk = ChartDisk {
            global_faces: Vec::new(),
            local_positions: Vec::new(),
            local_faces: Vec::new(),
            local_to_global_vert: Vec::new(),
            boundary_loop: Vec::new(),
            local_edge_cut_costs: HashMap::default(),
        };
        let mut local_ids = HashMap::default();
        let mut uvs = Vec::new();
        let mut stack = vec![seed];
        visited[seed] = true;
        let mut coverage = 0.0;
        while let Some(index) = stack.pop() {
            let face = faces[index];
            let mut local = [0; 3];
            for corner in 0..3 {
                local[corner] = *local_ids.entry(face[corner]).or_insert_with(|| {
                    let vertex = mesh.faces[index][corner];
                    disk.local_positions.push(mesh.positions[vertex]);
                    disk.local_to_global_vert.push(vertex);
                    uvs.push(input.uvs[input.face_uvs[index][corner]]);
                    uvs.len() - 1
                });
            }
            for corner in 0..3 {
                let next = (corner + 1) % 3;
                let edge = (face[corner], face[next]);
                let reverse = (edge.1, edge.0);
                match directed.get(&reverse) {
                    Some(&Some(other))
                        if directed[&edge].is_some()
                            && materials.get(index) == materials.get(other) =>
                    {
                        paired += 1;
                        if !visited[other] {
                            visited[other] = true;
                            stack.push(other);
                        }
                    }
                    _ => disk.boundary_loop.extend([local[corner], local[next]]),
                }
            }
            coverage += crate::parameterize::signed_uv_area(&uvs, local).abs();
            disk.local_faces.push(local);
            disk.global_faces.push(index);
        }
        disk.boundary_loop.sort_unstable();
        disk.boundary_loop.dedup();
        charts.push(ParameterizedChart {
            disk,
            uvs,
            area_3d: coverage,
            sym_dirichlet_mean: 0.0,
            sym_dirichlet_p95: 0.0,
            has_defects: false,
        });
    }
    let stats = UnwrapStats {
        chart_count: charts.len(),
        edge_count: faces.len() * 3 - paired / 2,
        pack_scale: charts.iter().map(|chart| chart.area_3d).sum(),
        runtime_ms: 0.0,
        prep_ms: 0.0,
        visibility_ms: 0.0,
        segment_ms: 0.0,
        parameterize_ms: 0.0,
        pack_ms: 0.0,
        split_count: 0,
    };
    Ok((charts, stats))
}
