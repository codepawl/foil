use foil_core::tools::run_tools;
use foil_core::{edit_uvs, ArtistOptions, EditOptions, MeshInput, UnwrapConfig, UvOperation};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

type CornerUvs = Vec<[[f64; 2]; 3]>;

#[pyfunction]
#[pyo3(signature = (
    operation, positions, faces, polygon_ids, seams, corners, margin_px, resolution,
    *, preset = "balanced", symmetry = "off", front = "auto", pinned_corners = None,
    selected_faces = None, materials = None, lock_rotation = false
))]
fn process(
    py: Python<'_>,
    operation: &str,
    positions: Vec<[f64; 3]>,
    faces: Vec<[usize; 3]>,
    polygon_ids: Vec<u32>,
    seams: Vec<[usize; 2]>,
    corners: CornerUvs,
    margin_px: usize,
    resolution: usize,
    preset: &str,
    symmetry: &str,
    front: &str,
    pinned_corners: Option<Vec<u8>>,
    selected_faces: Option<Vec<u8>>,
    materials: Option<Vec<u32>>,
    lock_rotation: bool,
) -> PyResult<(CornerUvs, usize)> {
    // Blender already distinguishes separate vertices that happen to coincide.
    let config = UnwrapConfig {
        weld_positions: false,
        margin_px,
        resolution,
        ..Default::default()
    };
    let operation = match operation {
        "unwrap" => UvOperation::Unwrap,
        "pack" => UvOperation::Pack,
        "optimize" => UvOperation::Optimize,
        _ => return Err(PyValueError::new_err("Choose unwrap, pack or optimize")),
    };
    let input = MeshInput {
        positions,
        faces,
        forced_seams: seams,
        face_groups: polygon_ids,
    };
    let artist =
        ArtistOptions::from_names(preset, symmetry, front).map_err(PyValueError::new_err)?;
    let options = EditOptions {
        corner_uvs: corners.as_flattened(),
        pinned_corners: pinned_corners.as_deref().unwrap_or_default(),
        selected_faces: selected_faces.as_deref().unwrap_or_default(),
        materials: materials.as_deref().unwrap_or_default(),
        lock_rotation,
    };
    let (output, stats) = py
        .detach(|| edit_uvs(&input, &config, &artist, operation, &options))
        .map_err(PyValueError::new_err)?;
    let triangles = output
        .face_uvs
        .into_iter()
        .map(|face| face.map(|index| output.uvs[index]))
        .collect();
    Ok((triangles, stats.chart_count))
}

#[pyfunction]
fn tools(py: Python<'_>, request: &str) -> PyResult<String> {
    py.detach(|| {
        let input = serde_json::from_str(request).map_err(|error| error.to_string())?;
        let result = run_tools(input)?;
        serde_json::to_string(&result).map_err(|error| error.to_string())
    })
    .map_err(PyValueError::new_err)
}

#[pymodule]
fn codepawl_foil_native(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(process, module)?)?;
    module.add_function(wrap_pyfunction!(tools, module)?)?;
    Ok(())
}
