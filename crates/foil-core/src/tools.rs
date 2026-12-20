//! Mesh tools shared by the Blender and WebAssembly adapters. All indices
//! refer to source triangles and UVs are supplied in triangle corner order.
mod layout;
mod paint;
mod strip;

use crate::{diagnostics, ArtistOptions, EditOptions, MeshInput, UnwrapConfig, UvOperation};
pub(crate) use paint::Paint;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Operation {
    Diagnose,
    Pack,
    Cleanup,
    Straighten,
    Unwrap,
}

#[derive(Debug, Deserialize)]
pub struct ToolMesh {
    #[serde(flatten)]
    pub mesh: MeshInput,
    #[serde(default)]
    pub corner_uvs: Vec<[f64; 2]>,
    #[serde(default)]
    pub selected_faces: Vec<u8>,
    #[serde(default)]
    pub pinned_corners: Vec<u8>,
    #[serde(default)]
    pub materials: Vec<u32>,
    #[serde(default)]
    pub preferred_edges: Vec<[usize; 2]>,
    #[serde(default)]
    pub protected_edges: Vec<[usize; 2]>,
}

impl ToolMesh {
    pub fn new(mesh: MeshInput) -> Self {
        Self {
            mesh,
            corner_uvs: Vec::new(),
            selected_faces: Vec::new(),
            pinned_corners: Vec::new(),
            materials: Vec::new(),
            preferred_edges: Vec::new(),
            protected_edges: Vec::new(),
        }
    }

    fn edit(&self, lock_rotation: bool) -> EditOptions<'_> {
        EditOptions {
            corner_uvs: &self.corner_uvs,
            selected_faces: &self.selected_faces,
            pinned_corners: &self.pinned_corners,
            materials: &self.materials,
            lock_rotation,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolRequest {
    pub operation: Operation,
    pub meshes: Vec<ToolMesh>,
    #[serde(default = "resolution")]
    pub resolution: usize,
    #[serde(default = "margin")]
    pub margin_px: usize,
    #[serde(default = "weld")]
    pub weld_positions: bool,
    #[serde(default)]
    pub lock_rotation: bool,
    /// Pixels per metre, or zero to fit while retaining relative island sizes.
    #[serde(default)]
    pub density: f64,
    #[serde(default = "first")]
    pub tile_start: usize,
    #[serde(default = "one")]
    pub tile_count: usize,
    #[serde(default = "tiny")]
    pub tiny_px: f64,
    #[serde(default = "stretch")]
    pub stretch_limit: f64,
    #[serde(default = "small")]
    pub max_faces: usize,
    #[serde(default = "preset")]
    pub preset: String,
    #[serde(default = "front")]
    pub front: String,
    #[serde(default = "symmetry")]
    pub symmetry: String,
}

fn resolution() -> usize {
    1024
}
fn margin() -> usize {
    4
}
fn weld() -> bool {
    true
}
fn first() -> usize {
    1001
}
fn one() -> usize {
    1
}
fn tiny() -> f64 {
    16.0
}
fn stretch() -> f64 {
    1.5
}
fn small() -> usize {
    crate::join::SMALL
}
fn preset() -> String {
    "balanced".into()
}
fn front() -> String {
    "auto".into()
}
fn symmetry() -> String {
    "off".into()
}

impl ToolRequest {
    pub fn new(operation: Operation, meshes: Vec<ToolMesh>) -> Self {
        Self {
            operation,
            meshes,
            resolution: resolution(),
            margin_px: margin(),
            weld_positions: weld(),
            lock_rotation: false,
            density: 0.0,
            tile_start: first(),
            tile_count: one(),
            tiny_px: tiny(),
            stretch_limit: stretch(),
            max_faces: small(),
            preset: preset(),
            front: front(),
            symmetry: symmetry(),
        }
    }

    fn validate(&self) -> Result<(), String> {
        if !(1..=1024).contains(&self.meshes.len())
            || self
                .meshes
                .iter()
                .map(|item| item.mesh.faces.len())
                .sum::<usize>()
                > 2_000_000
            || self
                .meshes
                .iter()
                .map(|item| item.mesh.positions.len())
                .sum::<usize>()
                > 6_000_000
        {
            return Err("Pass 1 to 1024 meshes totalling at most 2 million triangles and 6 million vertices".into());
        }
        if !(1..=65536).contains(&self.resolution) || self.margin_px > self.resolution {
            return Err(
                "Choose resolution 1 to 65536 and a margin no larger than the texture".into(),
            );
        }
        if !self.density.is_finite() || self.density < 0.0 {
            return Err("Pass a finite density in px/m or zero to fit".into());
        }
        if !(1001..=1999).contains(&self.tile_start)
            || !(1..=100).contains(&self.tile_count)
            || self.tile_start + self.tile_count > 2000
        {
            return Err("Choose up to 100 consecutive UDIM tiles from 1001 to 1999".into());
        }
        if !(1..=128).contains(&self.max_faces) {
            return Err("Choose a cleanup threshold of 1 to 128 triangles".into());
        }
        if self.operation != Operation::Pack
            && (self.meshes.len() != 1
                || self.density != 0.0
                || self.tile_start != 1001
                || self.tile_count != 1)
        {
            return Err("Use Pack for multiple meshes, density or UDIM tiles".into());
        }
        for item in &self.meshes {
            let mode = if self.operation == Operation::Unwrap {
                UvOperation::Unwrap
            } else {
                if !item.preferred_edges.is_empty() || !item.protected_edges.is_empty() {
                    return Err("Use Unwrap to apply painted seams".into());
                }
                UvOperation::Pack
            };
            item.edit(self.lock_rotation).validate(&item.mesh, mode)?;
        }
        Ok(())
    }
}

#[derive(Debug, Serialize, Default)]
pub struct MeshResult {
    pub uvs: Vec<[f64; 2]>,
    pub face_uvs: Vec<[usize; 3]>,
    pub diagnostics: Option<diagnostics::Diagnostics>,
}

#[derive(Debug, Serialize)]
pub struct ToolResult {
    pub meshes: Vec<MeshResult>,
}

pub fn run_tools(request: ToolRequest) -> Result<ToolResult, String> {
    request.validate()?;
    let item = &request.meshes[0];
    let config = UnwrapConfig {
        resolution: request.resolution,
        margin_px: request.margin_px,
        weld_positions: request.weld_positions,
        ..Default::default()
    };
    let result = match request.operation {
        Operation::Diagnose => MeshResult {
            diagnostics: Some(diagnostics::diagnose(
                &item.mesh,
                &item.corner_uvs,
                request.resolution,
                request.margin_px,
                request.tiny_px,
                request.stretch_limit,
                request.weld_positions,
            )?),
            ..Default::default()
        },
        Operation::Unwrap => {
            let artist =
                ArtistOptions::from_names(&request.preset, &request.symmetry, &request.front)?;
            paint::unwrap(item, config, &artist, request.lock_rotation)?
        }
        _ => return layout::arrange(&request, &config),
    };
    Ok(ToolResult {
        meshes: vec![result],
    })
}
