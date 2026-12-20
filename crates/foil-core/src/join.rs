use crate::mesh::PreparedMesh;
use crate::parameterize::{parameterize_single_disk, signed_uv_area, ParameterizedChart};
use crate::segment::uncut_disk;

// Limit repeated solves on meshes with thousands of isolated slivers.
pub(crate) const SMALL: usize = 12;
pub(crate) const MAX_COMBINED: usize = 384;
const MAX_NEIGHBORS: usize = 3;

pub(crate) fn merge_small_charts(
    mesh: &PreparedMesh,
    charts: Vec<ParameterizedChart>,
    costs: &[f64],
    max_faces: usize,
    automatic: bool,
) -> Vec<ParameterizedChart> {
    // A two-triangle fold is not a pair of slivers. Limit automatic
    // candidates by surface share as well as triangle count.
    let area_limit = if automatic {
        0.01 * mesh.face_areas.iter().sum::<f64>()
    } else {
        f64::INFINITY
    };
    let mut owner = vec![usize::MAX; mesh.faces.len()];
    let mut queue = Vec::new();
    for (index, chart) in charts.iter().enumerate() {
        for &face in &chart.disk.global_faces {
            owner[face] = index;
        }
        let size = chart.disk.global_faces.len();
        if size <= max_faces && chart.area_3d <= area_limit {
            queue.push((size, index));
        }
    }
    queue.sort_unstable();
    let mut slots: Vec<_> = charts.into_iter().map(Some).collect();
    for (_, index) in queue {
        let Some(small) = slots[index].as_ref() else {
            continue;
        };
        if small.disk.global_faces.len() > max_faces || small.area_3d > area_limit {
            continue;
        }
        let mut neighbors = Vec::new();
        for &face in &small.disk.global_faces {
            for corner in 0..3 {
                let edge_id = mesh.face_edge_indices[face][corner];
                let edge = &mesh.edges[edge_id];
                let Some(other) = mesh.face_neighbors[face][corner] else {
                    continue;
                };
                let target = owner[other];
                if target == usize::MAX
                    || index == target
                    || edge.is_forced_seam
                    || edge.is_non_manifold
                {
                    continue;
                }
                neighbors.push((target, costs[edge_id]));
            }
        }
        // Prefer to remove the most visible shared edge. Break ties by chart order.
        neighbors.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        let mut tried = Vec::new();
        for (target, _) in neighbors {
            if tried.contains(&target) {
                continue;
            }
            if tried.len() == MAX_NEIGHBORS {
                break;
            }
            tried.push(target);
            let Some(other) = slots.get(target).and_then(Option::as_ref) else {
                continue;
            };
            if let Some(merged) = try_merge(mesh, small, other, costs, automatic) {
                for &face in &small.disk.global_faces {
                    owner[face] = target;
                }
                slots[index] = None;
                slots[target] = Some(merged);
                break;
            }
        }
    }
    slots.into_iter().flatten().collect()
}

fn area_error(mesh: &PreparedMesh, chart: &ParameterizedChart) -> f64 {
    chart
        .disk
        .global_faces
        .iter()
        .zip(&chart.disk.local_faces)
        .map(|(&global, &local)| {
            (signed_uv_area(&chart.uvs, local) - mesh.face_areas[global]).abs()
        })
        .sum()
}

fn try_merge(
    mesh: &PreparedMesh,
    small: &ParameterizedChart,
    neighbor: &ParameterizedChart,
    costs: &[f64],
    automatic: bool,
) -> Option<ParameterizedChart> {
    let count = small.disk.global_faces.len() + neighbor.disk.global_faces.len();
    if count > MAX_COMBINED || small.area_3d <= 1e-12 || neighbor.area_3d <= 1e-12 {
        return None;
    }
    let mut faces = neighbor.disk.global_faces.clone();
    faces.extend_from_slice(&small.disk.global_faces);
    let disk = uncut_disk(mesh, &faces, costs)?;
    let merged = parameterize_single_disk(&disk);
    let previous =
        small.sym_dirichlet_mean * small.area_3d + neighbor.sym_dirichlet_mean * neighbor.area_3d;
    let worst = small.sym_dirichlet_p95.max(neighbor.sym_dirichlet_p95);
    // Bound both average and local stretch. A large neighbor can hide a bad join.
    if merged.has_defects
        || merged.sym_dirichlet_mean * merged.area_3d > previous * 1.005
        || merged.sym_dirichlet_p95 > worst.max(2.08)
        || area_error(mesh, &merged)
            > area_error(mesh, small) + area_error(mesh, neighbor) + 0.01 * merged.area_3d
        || !crate::parameterize::within_join_limits(&merged)
    {
        return None;
    }
    // Automatic cleanup must be at least as good as the two separate charts.
    // Leave the wider tolerance above to an explicit request for fewer islands.
    if automatic {
        let eps = 1e-8 * merged.area_3d;
        if merged.sym_dirichlet_mean * merged.area_3d > previous + eps
            || merged.sym_dirichlet_p95 > worst + 1e-8
            || area_error(mesh, &merged)
                > area_error(mesh, small) + area_error(mesh, neighbor) + eps
        {
            return None;
        }
    }
    Some(merged)
}

/// Compare actual covered area and the area-weighted absolute density error
/// after relaxation. A flat or inverted source face must never mask a new flip.
pub(crate) fn safe_layout(
    mesh: &crate::MeshInput,
    old: &crate::UvOutput,
    new: &crate::UvOutput,
) -> bool {
    use crate::mesh::{cross3, norm_sq3, sub3};
    let measure =
        |output: &crate::UvOutput, i: usize| signed_uv_area(&output.uvs, output.face_uvs[i]);
    let mut stretch_delta = 0.0;
    let mut total = 0.0;
    let mut before = 0.0;
    let mut after = 0.0;
    let mut weights = Vec::with_capacity(mesh.faces.len());
    for (i, face) in mesh.faces.iter().enumerate() {
        let [a, b, c] = face.map(|id| mesh.positions[id]);
        let surface = 0.5 * norm_sq3(cross3(sub3(b, a), sub3(c, a))).sqrt();
        if surface <= 1e-12 {
            continue;
        }
        let left = measure(old, i);
        let right = measure(new, i);
        if right <= 0.0 || !right.is_finite() {
            return false;
        }
        let stretch = |output: &crate::UvOutput| {
            let uv = output.face_uvs[i].map(|j| output.uvs[j]);
            crate::diagnostics::measure([a, b, c], uv, 0, 1.0, 1.0).map(|(m, _, _)| m.stretch)
        };
        let (Ok(previous), Ok(current)) = (stretch(old), stretch(new)) else {
            return false;
        };
        stretch_delta += surface * (current - previous);
        weights.push((surface, left, right));
        total += surface;
        before += left;
        after += right;
    }
    if before <= 0.0 || after + 1e-10 < before {
        return false;
    }
    let delta: f64 = weights
        .into_iter()
        .map(|(area, a, b)| (b / after - area / total).abs() - (a / before - area / total).abs())
        .sum();
    if delta > 1e-8 || stretch_delta > 1e-8 * total {
        return false;
    }
    // Catch collisions across islands and precision loss in the actual
    // host channels. An inconclusive inspection keeps the original atlas.
    let corners: Vec<_> = new
        .face_uvs
        .iter()
        .flatten()
        .map(|&id| new.uvs[id].map(|v| (v as f32) as f64))
        .collect();
    crate::diagnostics::diagnose(mesh, &corners, 1, 0, 0.0, 1.5, false).is_ok_and(|report| {
        report.overlap_pairs == 0
            && report.faces.iter().enumerate().all(|(index, m)| {
                if m.flags & (crate::diagnostics::FLIPPED | crate::diagnostics::DEGENERATE) == 0 {
                    return true;
                }
                // Repeated source vertices have no surface to unwrap. Do not
                // veto unrelated joins for those pre-existing zero-area faces.
                let [a, b, c] = mesh.faces[index].map(|id| mesh.positions[id]);
                norm_sq3(cross3(sub3(b, a), sub3(c, a))) == 0.0
            })
    })
}
