use foil_core::{
    optimize_uvs, pack_uvs, unwrap_with_options, ArtistOptions, MeshInput, UnwrapConfig, UvOutput,
};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

type CornerUvs = Vec<[[f64; 2]; 3]>;

#[pyfunction]
#[pyo3(signature = (
    operation, positions, faces, polygon_ids, seams, corners, margin_px, resolution,
    *, preset = "balanced", symmetry = "off", front = "auto"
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
) -> PyResult<(CornerUvs, usize)> {
    // Blender already distinguishes separate vertices that happen to coincide.
    let config = UnwrapConfig {
        weld_positions: false,
        margin_px,
        resolution,
        ..Default::default()
    };
    let (output, stats) = py
        .detach(|| match operation {
            "unwrap" => {
                let mesh = MeshInput {
                    positions,
                    faces,
                    forced_seams: seams,
                    face_groups: polygon_ids,
                };
                let options = ArtistOptions::from_names(preset, symmetry, front)?;
                unwrap_with_options(&mesh, &config, &options)
            }
            "pack" | "optimize" => {
                let layout = UvOutput {
                    positions,
                    face_positions: faces,
                    face_uvs: (0..corners.len())
                        .map(|index| [3 * index, 3 * index + 1, 3 * index + 2])
                        .collect(),
                    uvs: corners.into_iter().flatten().collect(),
                };
                if operation == "pack" {
                    pack_uvs(&layout, &config)
                } else {
                    optimize_uvs(&layout, &config)
                }
            }
            _ => Err("Choose unwrap, pack or optimize".into()),
        })
        .map_err(PyValueError::new_err)?;
    let triangles = output
        .face_uvs
        .into_iter()
        .map(|face| face.map(|index| output.uvs[index]))
        .collect();
    Ok((triangles, stats.chart_count))
}

#[pymodule]
fn codepawl_foil_native(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(process, module)?)?;
    Ok(())
}
