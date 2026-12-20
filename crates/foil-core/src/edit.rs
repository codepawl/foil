//! Per-operation constraints use triangle order. They never change the mesh indices
//! returned to the host, even when only some polygons enter the solver.
use crate::fast_hash::{HashMap, HashSet};
use crate::{existing, pack, ArtistOptions, MeshInput, UnwrapConfig, UnwrapStats, UvOutput};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UvOperation {
    Unwrap,
    Pack,
    Optimize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct EditOptions<'a> {
    /// Three source UVs per triangle. Required for existing UVs, pins and partial edits.
    pub corner_uvs: &'a [[f64; 2]],
    /// One 0 or 1 per triangle corner. An empty mask leaves all corners free.
    pub pinned_corners: &'a [u8],
    /// One 0 or 1 per triangle. An empty mask selects the entire mesh.
    pub selected_faces: &'a [u8],
    /// One material index per triangle, or empty to ignore material boundaries.
    pub materials: &'a [u32],
    /// Disallow packer rotations. Unwrap still computes its own initial coordinates.
    pub lock_rotation: bool,
}

fn check_mask(mask: &[u8], count: usize, name: &str) -> Result<(), String> {
    if !mask.is_empty() && (mask.len() != count || mask.iter().any(|&bit| bit > 1)) {
        return Err(format!("Pass {count} values of 0 or 1 for {name}"));
    }
    Ok(())
}

impl EditOptions<'_> {
    pub(crate) fn validate(&self, mesh: &MeshInput, operation: UvOperation) -> Result<(), String> {
        let n = mesh.faces.len();
        if n == 0 || mesh.positions.is_empty() {
            return Err("Pass a mesh with positions and triangles".into());
        }
        crate::validate_input(mesh)?;
        check_mask(self.pinned_corners, n * 3, "pinned corners")?;
        check_mask(self.selected_faces, n, "selected faces")?;
        if !self.selected_faces.is_empty() && !self.selected_faces.contains(&1) {
            return Err("Select at least one face".into());
        }
        if !self.materials.is_empty() && self.materials.len() != n {
            return Err("Pass one material index per triangle".into());
        }
        if !mesh.face_groups.is_empty() && mesh.face_groups.len() != n {
            return Err("Pass one polygon group per triangle".into());
        }
        let needs_uvs = operation != UvOperation::Unwrap
            || self.selected_faces.contains(&0)
            || self.pinned_corners.contains(&1);
        if (needs_uvs || !self.corner_uvs.is_empty()) && self.corner_uvs.len() != 3 * n {
            return Err(
                "Pass three source UVs per triangle to keep pins or unselected faces".into(),
            );
        }
        if self.corner_uvs.iter().flatten().any(|v| !v.is_finite()) {
            return Err("Pass finite source UV coordinates".into());
        }
        Ok(())
    }

    pub(crate) fn active_faces(&self, mesh: &MeshInput, operation: UvOperation) -> Result<Vec<usize>, String> {
        let mut groups = HashMap::default();
        let mut fixed = HashSet::default();
        let mut active = Vec::with_capacity(mesh.faces.len());
        for i in 0..mesh.faces.len() {
            let selected = self.selected_faces.get(i) != Some(&0);
            let group = mesh.face_groups.get(i).copied().unwrap_or(i as u32);
            if !mesh.face_groups.is_empty() {
                let key = (selected, self.materials.get(i).copied());
                if groups.insert(group, key).is_some_and(|old| old != key) {
                    return Err("Select whole polygons and assign one material per polygon".into());
                }
            }
            if operation == UvOperation::Unwrap
                && !self.pinned_corners.is_empty()
                && self.pinned_corners[3 * i..3 * i + 3].contains(&1)
            {
                fixed.insert(group);
            }
            if selected {
                active.push(i);
            }
        }
        if !fixed.is_empty() {
            active.retain(|&i| {
                !fixed.contains(&mesh.face_groups.get(i).copied().unwrap_or(i as u32))
            });
        }
        Ok(active)
    }
}

/// Compare materials after welding. Exporters can duplicate positions at a material seam.
pub(crate) fn mark_material_seams(mesh: &mut MeshInput, materials: &[u32]) {
    if materials.is_empty() {
        return;
    }
    let mut seen = HashMap::default();
    for (face, &material) in mesh.faces.iter().zip(materials) {
        for i in 0..3 {
            let a = face[i];
            let b = face[(i + 1) % 3];
            let key = [a.min(b), a.max(b)];
            if seen
                .insert(key, material)
                .is_some_and(|other| other != material)
            {
                mesh.forced_seams.push(key);
            }
        }
    }
}

type Outcome = Result<(UvOutput, UnwrapStats), String>;

fn run(
    mesh: &MeshInput,
    config: &UnwrapConfig,
    artist: &ArtistOptions,
    operation: UvOperation,
    edit: &EditOptions<'_>,
    reserved: &[[[f64; 2]; 3]],
    paint: Option<&crate::tools::Paint>,
) -> Outcome {
    if operation == UvOperation::Unwrap {
        let rules = pack::PackRules {
            paired: artist.symmetry.is_some(),
            lock_rotation: edit.lock_rotation,
            minimum_coverage: None,
            reserved,
        };
        return crate::unwrap_constrained(mesh, config, artist, edit.materials, &rules, paint);
    }
    let source = UvOutput {
        positions: mesh.positions.clone(),
        face_positions: mesh.faces.clone(),
        uvs: edit.corner_uvs.to_vec(),
        face_uvs: (0..mesh.faces.len())
            .map(|i| [3 * i, 3 * i + 1, 3 * i + 2])
            .collect(),
    };
    match operation {
        UvOperation::Pack => existing::pack_edited(&source, config, edit, reserved),
        UvOperation::Optimize => existing::optimize_edited(&source, config, edit),
        UvOperation::Unwrap => unreachable!(),
    }
}

pub(crate) fn subset<T: Copy>(values: &[T], active: &[usize], stride: usize) -> Vec<T> {
    if values.is_empty() {
        return Vec::new();
    }
    active
        .iter()
        .flat_map(|&i| values[stride * i..stride * (i + 1)].iter().copied())
        .collect()
}

/// Return a complete atlas. UVs outside the selection keep their exact input coordinates.
/// Packing treats them as obstacles, and fails if the requested margin cannot fit.
pub fn edit_uvs(
    input: &MeshInput,
    config: &UnwrapConfig,
    artist: &ArtistOptions,
    operation: UvOperation,
    options: &EditOptions<'_>,
) -> Outcome {
    edit_with_paint(input, config, artist, operation, options, None)
}

pub(crate) fn edit_with_paint(
    input: &MeshInput,
    config: &UnwrapConfig,
    artist: &ArtistOptions,
    operation: UvOperation,
    options: &EditOptions<'_>,
    paint: Option<&crate::tools::Paint>,
) -> Outcome {
    options.validate(input, operation)?;
    let active = options.active_faces(input, operation)?;
    if active.len() == input.faces.len() {
        return run(input, config, artist, operation, options, &[], paint);
    }
    let selected = MeshInput {
        positions: input.positions.clone(),
        faces: subset(&input.faces, &active, 1),
        face_groups: subset(&input.face_groups, &active, 1),
        forced_seams: input.forced_seams.clone(),
    };
    let edit = EditOptions {
        corner_uvs: &subset(options.corner_uvs, &active, 3),
        selected_faces: &[],
        pinned_corners: &subset(options.pinned_corners, &active, 3),
        materials: &subset(options.materials, &active, 1),
        lock_rotation: options.lock_rotation,
    };
    let mut output = UvOutput {
        positions: input.positions.clone(),
        face_positions: input.faces.clone(),
        uvs: Vec::new(),
        face_uvs: vec![[0; 3]; input.faces.len()],
    };
    let mut reserved = Vec::new();
    let mut next = active.iter().copied().peekable();
    let mut fixed = HashMap::default();
    for (i, face) in input.faces.iter().enumerate() {
        if next.peek() == Some(&i) {
            // Report the original triangle number before the selection is renumbered.
            if operation != UvOperation::Unwrap {
                existing::check_uv_area(options.corner_uvs, [3 * i, 3 * i + 1, 3 * i + 2], i)?;
            }
            next.next();
            continue;
        }
        let points = [
            options.corner_uvs[3 * i],
            options.corner_uvs[3 * i + 1],
            options.corner_uvs[3 * i + 2],
        ];
        reserved.push(points);
        for j in 0..3 {
            let key = (
                face[j],
                points[j].map(f64::to_bits),
                options.materials.get(i),
            );
            output.face_uvs[i][j] = *fixed.entry(key).or_insert_with(|| {
                output.uvs.push(points[j]);
                output.uvs.len() - 1
            });
        }
    }
    if active.is_empty() {
        return Ok((output, UnwrapStats::default()));
    }
    let (result, stats) = run(&selected, config, artist, operation, &edit, &reserved, paint)?;
    // Reuse unchanged boundary vertices across the selection. A new UV index
    // would unnecessarily split the vertex when exported to indexed geometry.
    let mut indices = vec![None; result.uvs.len()];
    for (&global, local) in active.iter().zip(result.face_uvs) {
        for (corner, index) in local.into_iter().enumerate() {
            output.face_uvs[global][corner] = *indices[index].get_or_insert_with(|| {
                let point = result.uvs[index];
                let key = (
                    input.faces[global][corner],
                    point.map(f64::to_bits),
                    options.materials.get(global),
                );
                fixed.remove(&key).unwrap_or_else(|| {
                    output.uvs.push(point);
                    output.uvs.len() - 1
                })
            });
        }
    }
    Ok((output, stats))
}
