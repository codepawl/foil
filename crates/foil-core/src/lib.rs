#![forbid(unsafe_code)]

mod artist;
mod edit;
pub use edit::{edit_uvs, EditOptions, UvOperation};
mod join;
mod symmetry;
pub use artist::{ArtistOptions, Axis, Front, UnwrapPreset};
mod fast_hash;
mod existing;
pub use existing::{optimize_uvs, pack_uvs};
pub mod bvh;
pub mod diagnostics;
pub mod tools;
pub mod mesh;
pub mod pack;
pub mod parameterize;
pub mod segment;
pub mod visibility;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshInput {
    pub positions: Vec<[f64; 3]>,
    pub faces: Vec<[usize; 3]>,
    #[serde(default)]
    pub forced_seams: Vec<[usize; 2]>,
    #[serde(default)]
    pub face_groups: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UvOutput {
    pub positions: Vec<[f64; 3]>,
    pub uvs: Vec<[f64; 2]>,
    pub face_positions: Vec<[usize; 3]>,
    pub face_uvs: Vec<[usize; 3]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnwrapConfig {
    /// Gutter between islands, in texels of `resolution`. The packer caps it at 16 cells of
    /// its 1024 grid, which is 16 texels at 1024 and 2 texels at 128.
    pub margin_px: usize,
    /// Texture size the atlas is meant for. Packing always runs on a 1024 grid; this only
    /// converts `margin_px` so the gutter holds at the size you bake at.
    pub resolution: usize,
    pub sd_limit: f64,
    pub rays_per_edge: usize,
    pub max_split_depth: usize,
    #[serde(default)]
    pub fast_mode: bool,
    /// Treat vertices at exactly the same place as one vertex. Turn it off to keep every
    /// repeated vertex as a border.
    #[serde(default = "default_weld_positions")]
    pub weld_positions: bool,
}

fn default_weld_positions() -> bool {
    true
}

impl Default for UnwrapConfig {
    fn default() -> Self {
        Self {
            margin_px: 4,
            resolution: 1024,
            sd_limit: 4.2,
            rays_per_edge: 24,
            max_split_depth: 4,
            fast_mode: false,
            weld_positions: true,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UnwrapStats {
    pub chart_count: usize,
    pub pack_scale: f64,
    pub runtime_ms: f64,
    pub edge_count: usize,
    pub split_count: usize,
    #[serde(default)]
    pub prep_ms: f64,
    #[serde(default)]
    pub visibility_ms: f64,
    #[serde(default)]
    pub segment_ms: f64,
    #[serde(default)]
    pub parameterize_ms: f64,
    #[serde(default)]
    pub pack_ms: f64,
}

#[cfg(not(target_arch = "wasm32"))]
struct StageTimer(std::time::Instant);

#[cfg(not(target_arch = "wasm32"))]
impl StageTimer {
    fn start() -> Self {
        Self(std::time::Instant::now())
    }
    fn elapsed_ms_and_reset(&mut self) -> f64 {
        let now = std::time::Instant::now();
        let elapsed = (now - self.0).as_secs_f64() * 1000.0;
        self.0 = now;
        elapsed
    }
}

#[cfg(target_arch = "wasm32")]
struct StageTimer;

#[cfg(target_arch = "wasm32")]
impl StageTimer {
    fn start() -> Self {
        Self
    }
    fn elapsed_ms_and_reset(&mut self) -> f64 {
        0.0
    }
}

/// Rejects input the pipeline cannot handle, with a message that names the offending element.
fn validate_input(input: &MeshInput) -> Result<(), String> {
    let vertex_count = input.positions.len();
    for (vertex_index, position) in input.positions.iter().enumerate() {
        if !position.iter().all(|coordinate| coordinate.is_finite()) {
            return Err(format!(
                "Vertex {vertex_index} has a NaN or infinite coordinate; pass finite positions"
            ));
        }
    }
    for (face_index, face) in input.faces.iter().enumerate() {
        if face.iter().any(|&vertex_index| vertex_index >= vertex_count) {
            return Err(format!(
                "Face {face_index} references a vertex outside 0..{vertex_count}"
            ));
        }
    }
    for (seam_index, seam) in input.forced_seams.iter().enumerate() {
        if seam.iter().any(|&vertex_index| vertex_index >= vertex_count) {
            return Err(format!(
                "Forced seam {seam_index} references a vertex outside 0..{vertex_count}"
            ));
        }
    }
    Ok(())
}

/// Returns a copy of the input moved to the origin and scaled so the farthest used vertex sits
/// at distance 1 from the bounding-box centre.
///
/// The pipeline has absolute tolerances (ray offsets, degenerate-area cutoffs), so without this
/// the same shape in millimetres and in metres gets different seams. UVs do not depend on the
/// size of the mesh, so the caller's positions go back into the output unchanged.
fn normalize_to_unit_size(input: &MeshInput) -> MeshInput {
    let mut lowest = [f64::INFINITY; 3];
    let mut highest = [f64::NEG_INFINITY; 3];
    for face in &input.faces {
        for &vertex_index in face {
            let position = input.positions[vertex_index];
            for axis in 0..3 {
                lowest[axis] = lowest[axis].min(position[axis]);
                highest[axis] = highest[axis].max(position[axis]);
            }
        }
    }
    let centre = [
        0.5 * lowest[0] + 0.5 * highest[0],
        0.5 * lowest[1] + 0.5 * highest[1],
        0.5 * lowest[2] + 0.5 * highest[2],
    ];
    let half_extent = (0..3)
        .map(|axis| 0.5 * highest[axis] - 0.5 * lowest[axis])
        .fold(0.0_f64, f64::max);
    if !(half_extent > 0.0 && half_extent.is_finite()) {
        return input.clone();
    }

    // Dividing by the half extent first keeps the distance below sqrt(3), so it cannot overflow.
    let to_box = |position: [f64; 3]| -> [f64; 3] {
        [
            (position[0] - centre[0]) / half_extent,
            (position[1] - centre[1]) / half_extent,
            (position[2] - centre[2]) / half_extent,
        ]
    };
    let mut farthest_sq = 0.0_f64;
    for face in &input.faces {
        for &vertex_index in face {
            farthest_sq = farthest_sq.max(mesh::norm_sq3(to_box(input.positions[vertex_index])));
        }
    }
    let farthest = farthest_sq.sqrt();
    if !(farthest > 0.0 && farthest.is_finite()) {
        return input.clone();
    }

    let mut normalized = input.clone();
    for position in &mut normalized.positions {
        let boxed = to_box(*position);
        *position = [boxed[0] / farthest, boxed[1] / farthest, boxed[2] / farthest];
    }
    normalized
}

/// Returns a copy of the input where vertices at exactly the same place share one index.
///
/// Exported meshes often repeat a vertex once per normal or per old UV island. Without welding
/// every repeat reads as an open border, so a model can fall apart into one chart per polygon.
/// A face that would collapse (two corners at one place) keeps its own vertices.
fn weld_coincident_positions(input: &MeshInput) -> MeshInput {
    let mut index_by_position: std::collections::HashMap<[u64; 3], usize> =
        std::collections::HashMap::with_capacity(input.positions.len());
    let mut welded_positions: Vec<[f64; 3]> = Vec::with_capacity(input.positions.len());
    let mut welded_index = Vec::with_capacity(input.positions.len());
    for position in &input.positions {
        // Adding 0.0 turns -0.0 into 0.0, so the two compare as one place.
        let key = [
            (position[0] + 0.0).to_bits(),
            (position[1] + 0.0).to_bits(),
            (position[2] + 0.0).to_bits(),
        ];
        let next_index = welded_positions.len();
        let index = *index_by_position.entry(key).or_insert(next_index);
        if index == next_index {
            welded_positions.push(*position);
        }
        welded_index.push(index);
    }
    if welded_positions.len() == input.positions.len() {
        return input.clone();
    }

    let mut welded_faces = Vec::with_capacity(input.faces.len());
    for face in &input.faces {
        let welded_face = [welded_index[face[0]], welded_index[face[1]], welded_index[face[2]]];
        let collapses = welded_face[0] == welded_face[1]
            || welded_face[1] == welded_face[2]
            || welded_face[0] == welded_face[2];
        if collapses {
            let first_private = welded_positions.len();
            for &vertex_index in face {
                welded_positions.push(input.positions[vertex_index]);
            }
            welded_faces.push([first_private, first_private + 1, first_private + 2]);
        } else {
            welded_faces.push(welded_face);
        }
    }
    let welded_seams = input
        .forced_seams
        .iter()
        .map(|seam| [welded_index[seam[0]], welded_index[seam[1]]])
        .collect();

    MeshInput {
        positions: welded_positions,
        faces: welded_faces,
        forced_seams: welded_seams,
        face_groups: input.face_groups.clone(),
    }
}

pub fn unwrap_and_pack(
    input: &MeshInput,
    config: &UnwrapConfig,
) -> Result<(UvOutput, UnwrapStats), String> {
    unwrap_with_options(input, config, &ArtistOptions::default())
}

/// Unwrap with artist controls, leaving the original configuration and API intact.
pub fn unwrap_with_options(
    input: &MeshInput,
    config: &UnwrapConfig,
    options: &ArtistOptions,
) -> Result<(UvOutput, UnwrapStats), String> {
    let rules = pack::PackRules {
        paired: options.symmetry.is_some(),
        ..Default::default()
    };
    unwrap_constrained(input, config, options, &[], &rules, None)
}

fn unwrap_constrained(
    input: &MeshInput,
    config: &UnwrapConfig,
    options: &ArtistOptions,
    materials: &[u32],
    rules: &pack::PackRules<'_>,
    paint: Option<&tools::Paint>,
) -> Result<(UvOutput, UnwrapStats), String> {
    if input.positions.is_empty() || input.faces.is_empty() {
        return Err("Input mesh has no vertices or faces".to_string());
    }
    validate_input(input)?;

    let mut timer = StageTimer::start();
    // Weld on the input coordinates: scaling can round two distinct places to one.
    let mut pipeline_input = if config.weld_positions {
        normalize_to_unit_size(&weld_coincident_positions(input))
    } else {
        normalize_to_unit_size(input)
    };
    edit::mark_material_seams(&mut pipeline_input, materials);
    let mut prep_ms = 0.0;
    let mut visibility_ms = 0.0;
    let mut segment_ms = 0.0;
    let mut parameterize_ms = 0.0;
    // The solver only sees one half under symmetry. Report the original
    // topology, including shared center edges and split non-manifold edges.
    let mut edge_count = if options.symmetry.is_some() {
        mesh::PreparedMesh::from_input(&pipeline_input).edges.len()
    } else {
        0
    };
    let balance = !config.fast_mode && options.preset != UnwrapPreset::LowStretch;
    let mut alternative = None;
    let mut solve = |source: &MeshInput| {
        let mut prepared = mesh::PreparedMesh::from_input(source);
        if let Some(paint) = paint {
            paint.lock(&mut prepared);
        }
        if options.symmetry.is_none() {
            edge_count = prepared.edges.len();
        }
        prep_ms = timer.elapsed_ms_and_reset();

        let effective_rays = if config.fast_mode {
            config.rays_per_edge.min(12)
        } else {
            config.rays_per_edge
        };
        let mut cut_costs = visibility::estimate_cut_costs(&prepared, effective_rays);
        if let Some(front) = options.front {
            // Symmetry solves the negative half and copies its cuts to the positive half.
            let view = match front {
                Front::Positive(axis) if Some(axis) == options.symmetry => Front::Negative(axis),
                _ => front,
            };
            artist::protect_front(&prepared, &mut cut_costs, view);
        }
        if let Some(paint) = paint {
            paint.bias(&prepared, &mut cut_costs);
        }
        visibility_ms = timer.elapsed_ms_and_reset();

        let initial_charts = segment::build_disk_charts(&prepared, &cut_costs);
        segment_ms = timer.elapsed_ms_and_reset();

        let mut settings = config.clone();
        // A half mesh has an open center line. Limit stretch before copying
        // a distorted patch onto both sides of the model.
        if options.symmetry.is_some() {
            settings.sd_limit = settings.sd_limit.min(2.4);
        }
        if options.preset == UnwrapPreset::LowStretch {
            settings.sd_limit = settings.sd_limit.min(2.25);
        }
        let (mut charts, splits) =
            parameterize::parameterize_charts(&prepared, initial_charts, &cut_costs, &settings);
        if options.preset == UnwrapPreset::FewerIslands {
            charts = join::merge_small_charts(&prepared, charts, &cut_costs, join::SMALL, false);
        } else if balance && paint.is_none() && charts.len() > 1 && charts.iter().any(|chart| chart.disk.global_faces.len() <= 4) {
            let joined = join::merge_small_charts(&prepared, charts.clone(), &cut_costs, 4, true);
            if joined.len() < charts.len() {
                alternative = Some(joined);
            }
        }
        // Correct area before reflection so different diagonals on the
        // matching quads cannot move corresponding corners independently.
        if balance && options.symmetry.is_some() {
            for chart in charts.iter_mut().chain(alternative.iter_mut().flatten()) {
                parameterize::balance_area(chart);
            }
        }
        parameterize_ms = timer.elapsed_ms_and_reset();
        (charts, splits)
    };
    let (charts, split_count) = match options.symmetry {
        Some(axis) => symmetry::symmetric_charts(&pipeline_input, axis as usize, solve)?,
        None => solve(&pipeline_input),
    };
    let mut chart_count = charts.len();
    let (mut uv_output, mut pack_scale) = pack::pack_constrained(
        &input.positions,
        &input.faces,
        charts,
        config,
        balance && options.symmetry.is_none(),
        options.preset == UnwrapPreset::Compact,
        rules,
    )?;
    // The joined islands may be harder to pack or relax than their originals.
    // Compare the finished layouts, including mirrored faces and fixed obstacles.
    let alternative = alternative.and_then(|charts| match options.symmetry {
        Some(axis) => symmetry::symmetric_charts(&pipeline_input, axis as usize, |_| (charts,0))
            .ok().map(|(paired,_)| paired),
        None => Some(charts),
    });
    if let Some(charts) = alternative {
        let count = charts.len();
        let trial = pack::PackRules { minimum_coverage: Some(pack_scale), ..*rules };
        if let Ok((candidate, coverage)) = pack::pack_constrained(
            &input.positions, &input.faces, charts, config, options.symmetry.is_none(), false, &trial,
        ) {
            if join::safe_layout(&pipeline_input, &uv_output, &candidate) {
                chart_count = count;
                uv_output = candidate;
                pack_scale = coverage;
            }
        }
    }
    let pack_ms = timer.elapsed_ms_and_reset();

    Ok((
        uv_output,
        UnwrapStats {
            chart_count,
            pack_scale,
            runtime_ms: 0.0,
            edge_count,
            split_count,
            prep_ms,
            visibility_ms,
            segment_ms,
            parameterize_ms,
            pack_ms,
        },
    ))
}
