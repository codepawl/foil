#![forbid(unsafe_code)]

pub mod bvh;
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
    pub margin_px: usize,
    pub resolution: usize,
    pub sd_limit: f64,
    pub rays_per_edge: usize,
    pub max_split_depth: usize,
    #[serde(default)]
    pub fast_mode: bool,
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
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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

pub fn unwrap_and_pack(
    input: &MeshInput,
    config: &UnwrapConfig,
) -> Result<(UvOutput, UnwrapStats), String> {
    if input.positions.is_empty() || input.faces.is_empty() {
        return Err("Input mesh has no vertices or faces".to_string());
    }

    let mut timer = StageTimer::start();
    let prepared = mesh::PreparedMesh::from_input(input);
    let prep_ms = timer.elapsed_ms_and_reset();

    let effective_rays = if config.fast_mode {
        config.rays_per_edge.min(12)
    } else {
        config.rays_per_edge
    };
    let edge_visibilities = visibility::compute_edge_visibility(&prepared, effective_rays);
    let cut_costs = visibility::compute_cut_costs(&prepared, &edge_visibilities);
    let visibility_ms = timer.elapsed_ms_and_reset();

    let initial_charts = segment::build_disk_charts(&prepared, &cut_costs);
    let segment_ms = timer.elapsed_ms_and_reset();

    let (parameterized_charts, split_count) =
        parameterize::parameterize_charts(&prepared, initial_charts, &cut_costs, config);
    let parameterize_ms = timer.elapsed_ms_and_reset();

    let chart_count = parameterized_charts.len();
    let (uv_output, pack_scale) = pack::pack_charts(&prepared, parameterized_charts, config);
    let pack_ms = timer.elapsed_ms_and_reset();

    Ok((
        uv_output,
        UnwrapStats {
            chart_count,
            pack_scale,
            runtime_ms: 0.0,
            edge_count: prepared.edges.len(),
            split_count,
            prep_ms,
            visibility_ms,
            segment_ms,
            parameterize_ms,
            pack_ms,
        },
    ))
}
