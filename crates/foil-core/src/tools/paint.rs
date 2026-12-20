use super::{ArtistOptions, MeshResult, ToolMesh, UnwrapConfig, UvOperation};
use crate::fast_hash::{HashMap, HashSet};
use crate::mesh::PreparedMesh;

type Edge = [usize; 2];

fn key([a, b]: Edge) -> Edge {
    [a.min(b), a.max(b)]
}

pub(crate) struct Paint {
    preferred: HashSet<Edge>,
    protected: HashSet<Edge>,
}

impl Paint {
    pub(crate) fn lock(&self, mesh: &mut PreparedMesh) {
        let ids = &mesh.manifold_to_original;
        for edge in &mut mesh.edges {
            if self
                .protected
                .contains(&key([ids[edge.vertex_a], ids[edge.vertex_b]]))
            {
                edge.is_locked_interior = true;
            }
        }
    }

    pub(crate) fn bias(&self, mesh: &PreparedMesh, costs: &mut [f64]) {
        let ids = &mesh.manifold_to_original;
        for (edge, cost) in mesh.edges.iter().zip(costs) {
            let pair = key([ids[edge.vertex_a], ids[edge.vertex_b]]);
            if self.preferred.contains(&pair) && !edge.is_locked_interior {
                *cost *= 0.01;
            }
        }
    }
}

pub(super) fn unwrap(
    item: &ToolMesh,
    mut config: UnwrapConfig,
    artist: &ArtistOptions,
    lock_rotation: bool,
) -> Result<MeshResult, String> {
    let edit = item.edit(lock_rotation);
    if item.preferred_edges.is_empty() && item.protected_edges.is_empty() {
        let (output, _) = crate::edit_uvs(&item.mesh, &config, artist, UvOperation::Unwrap, &edit)?;
        return Ok(MeshResult {
            uvs: output.uvs,
            face_uvs: output.face_uvs,
            diagnostics: None,
        });
    }
    if artist.symmetry.is_some() {
        return Err("Turn off symmetry before unwrapping with painted edges".into());
    }
    // Remap the three sets of edges through exactly the same weld as the geometry.
    let mut mesh = item.mesh.clone();
    let seams = mesh.forced_seams.len();
    mesh.forced_seams.extend_from_slice(&item.preferred_edges);
    mesh.forced_seams.extend_from_slice(&item.protected_edges);
    crate::validate_input(&mesh)?;
    if config.weld_positions {
        mesh = crate::weld_coincident_positions(&mesh);
        config.weld_positions = false;
    }
    let protected = mesh
        .forced_seams
        .split_off(seams + item.preferred_edges.len());
    let preferred = mesh.forced_seams.split_off(seams);
    let paint = Paint {
        preferred: preferred.into_iter().map(key).collect(),
        protected: protected.into_iter().map(key).collect(),
    };
    crate::edit::mark_material_seams(&mut mesh, &item.materials);
    if !paint.preferred.is_disjoint(&paint.protected)
        || mesh
            .forced_seams
            .iter()
            .any(|&edge| paint.protected.contains(&key(edge)))
    {
        return Err(
            "A protected edge conflicts with a seam, material boundary or preferred cut".into(),
        );
    }
    let mut seen = HashSet::default();
    let mut checks = Vec::new();
    for (i, face) in mesh.faces.iter().enumerate() {
        for a in 0..3 {
            let b = (a + 1) % 3;
            let pair = key([face[a], face[b]]);
            if paint.protected.contains(&pair) {
                checks.push((pair, i, if face[a] < face[b] { [a, b] } else { [b, a] }));
            }
            if paint.protected.contains(&pair) || paint.preferred.contains(&pair) {
                seen.insert(pair);
            }
        }
    }
    if seen.len() != paint.protected.len() + paint.preferred.len() {
        return Err("Paint existing mesh edges only".into());
    }
    let (output, _) = crate::edit::edit_with_paint(
        &mesh,
        &config,
        artist,
        UvOperation::Unwrap,
        &edit,
        Some(&paint),
    )?;
    // Closed surfaces, pinned polygons and non-manifold edges can make a hard
    // constraint impossible. Never deliver a hidden cut across a protected edge.
    let mut endpoints = HashMap::default();
    for (pair, i, indices) in checks {
        let uvs = indices.map(|j| output.uvs[output.face_uvs[i][j]]);
        if endpoints.insert(pair, uvs).is_some_and(|old| old != uvs) {
            return Err("Cannot keep a protected edge connected. Release a protected edge or change the selection".into());
        }
    }
    Ok(MeshResult {
        uvs: output.uvs,
        face_uvs: output.face_uvs,
        diagnostics: None,
    })
}
