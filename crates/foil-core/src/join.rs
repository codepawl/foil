use crate::mesh::PreparedMesh;
use crate::parameterize::{parameterize_single_disk, signed_uv_area, ParameterizedChart};
use crate::segment::uncut_disk;

// Limit repeated solves on meshes with thousands of isolated slivers.
const SMALL: usize = 12;
const MAX_COMBINED: usize = 384;
const MAX_NEIGHBORS: usize = 3;

pub(crate) fn merge_small_charts(
    mesh: &PreparedMesh,
    charts: Vec<ParameterizedChart>,
    costs: &[f64],
) -> Vec<ParameterizedChart> {
    let mut owner = vec![usize::MAX; mesh.faces.len()];
    let mut queue = Vec::new();
    for (index, chart) in charts.iter().enumerate() {
        for &face in &chart.disk.global_faces {
            owner[face] = index;
        }
        let size = chart.disk.global_faces.len();
        if size <= SMALL {
            queue.push((size, index));
        }
    }
    queue.sort_unstable();
    let mut slots: Vec<_> = charts.into_iter().map(Some).collect();
    for (_, index) in queue {
        let Some(small) = slots[index].as_ref() else {
            continue;
        };
        if small.disk.global_faces.len() > SMALL {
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
                if index == target || edge.is_forced_seam || edge.is_non_manifold {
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
            if let Some(merged) = try_merge(mesh, small, other, costs) {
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
    Some(merged)
}
