//! Read-only measurements of existing UVs, in source triangle order.
use crate::mesh::{cross3, dot3, norm_sq3, sub3};
use crate::{validate_input, weld_coincident_positions, MeshInput};
use serde::Serialize;
use std::collections::HashMap;

mod pairs;
#[cfg(test)]
mod tests;

pub const FLIPPED: u32 = 1;
pub const DEGENERATE: u32 = 2;
pub const OVERLAP: u32 = 4;
pub const TINY_ISLAND: u32 = 8;
pub const INSUFFICIENT_GAP: u32 = 16;
pub const STRETCHED: u32 = 32;

#[derive(Debug, Serialize)]
pub struct FaceMetrics {
    /// Zero-based island index, in order of first occurrence.
    pub island: usize,
    /// Ratio of largest to smallest principal scale. Zero for degenerate faces.
    pub stretch: f64,
    /// Pixels per metre. Zero for degenerate faces.
    pub density: f64,
    pub flags: u32,
}

#[derive(Debug, Serialize)]
pub struct Diagnostics {
    pub faces: Vec<FaceMetrics>,
    pub island_count: usize,
    /// Unordered pairs of triangles with intersecting UV interiors.
    pub overlap_pairs: usize,
    /// Non-overlapping triangle pairs on different islands within the requested margin.
    pub close_pairs: usize,
    /// Pixels per metre from total UV and surface areas.
    pub density: f64,
}

type Uv = [f64; 2];
type Triangle = [Uv; 3];

/// Inspect one UV per triangle corner. Positions are in metres, resolution is the
/// width of a square texture, and tiny_px is an area in square pixels. Negative
/// winding flags a flip even when the whole island has been mirrored.
pub fn diagnose(
    mesh: &MeshInput,
    corner_uvs: &[Uv],
    resolution: usize,
    margin_px: usize,
    tiny_px: f64,
    stretch_limit: f64,
    weld_positions: bool,
) -> Result<Diagnostics, String> {
    validate_input(mesh)?;
    if mesh.faces.is_empty() || corner_uvs.len() != 3 * mesh.faces.len() {
        return Err("Pass at least one triangle and one UV per triangle corner".into());
    }
    if corner_uvs.iter().flatten().any(|value| !value.is_finite()) {
        return Err("Pass finite UV coordinates".into());
    }
    if resolution == 0 || !tiny_px.is_finite() || tiny_px < 0.0 {
        return Err("Pass a positive resolution and a finite nonnegative tiny island area".into());
    }
    if !stretch_limit.is_finite() || stretch_limit < 1.0 {
        return Err("Pass a finite stretch limit of 1 or more".into());
    }

    let resolution = resolution as f64;
    let welded = weld_positions.then(|| weld_coincident_positions(mesh));
    let mesh = welded.as_ref().unwrap_or(mesh);
    let (islands, island_count) = island_ids(mesh, corner_uvs);
    let mut island_areas = vec![0.0; island_count];
    let mut total_uv = 0.0;
    let mut total_surface = 0.0;
    let mut faces = Vec::with_capacity(mesh.faces.len());
    let mut triangles = Vec::with_capacity(mesh.faces.len());

    for (index, &face) in mesh.faces.iter().enumerate() {
        let positions = face.map(|vertex| mesh.positions[vertex]);
        let mut uv = [0, 1, 2].map(|corner| corner_uvs[3 * index + corner]);
        let island = islands[index];
        let (metrics, surface_area, uv_area) =
            measure(positions, uv, island, resolution, stretch_limit)?;
        if surface_area > 0.0 {
            total_surface += surface_area;
            total_uv += uv_area;
        }
        island_areas[island] += uv_area;
        if uv_area > 0.0 {
            // Keep every valid UV footprint for overlap tests, including ones
            // whose corresponding 3D triangles have collapsed.
            if metrics.flags & FLIPPED != 0 {
                uv.swap(1, 2);
            }
            triangles.push(pairs::Footprint::new(index, uv, island));
        }
        faces.push(metrics);
    }
    for face in &mut faces {
        if island_areas[face.island] * resolution * resolution < tiny_px {
            face.flags |= TINY_ISLAND;
        }
    }
    let density = if total_surface > 0.0 {
        resolution * total_uv.sqrt() / total_surface.sqrt()
    } else {
        0.0
    };
    if !density.is_finite() || !total_surface.is_finite() {
        return Err("Rescale positions or UVs to keep total area and density finite".into());
    }
    let (overlap_pairs, close_pairs) =
        pairs::mark(&mut faces, &mut triangles, margin_px as f64 / resolution)?;
    Ok(Diagnostics {
        faces,
        island_count,
        overlap_pairs,
        close_pairs,
        density,
    })
}

// Match the packer's directed-edge rule. An ambiguous edge is a boundary, and
// matching coordinates at only one end do not make an island.
fn island_ids(mesh: &MeshInput, corner_uvs: &[Uv]) -> (Vec<usize>, usize) {
    let edge = |index: usize, corner: usize| {
        let key = |slot: usize| {
            let uv = corner_uvs[3 * index + slot];
            (
                mesh.faces[index][slot],
                uv.map(|value| (value + 0.0).to_bits()),
            )
        };
        (key(corner), key((corner + 1) % 3))
    };
    let mut directed = HashMap::with_capacity(corner_uvs.len());
    for index in 0..mesh.faces.len() {
        for corner in 0..3 {
            directed
                .entry(edge(index, corner))
                .and_modify(|owner| *owner = None)
                .or_insert(Some(index));
        }
    }
    let mut ids = vec![usize::MAX; mesh.faces.len()];
    let mut count = 0;
    let mut stack = Vec::new();
    for seed in 0..ids.len() {
        if ids[seed] != usize::MAX {
            continue;
        }
        ids[seed] = count;
        stack.push(seed);
        while let Some(index) = stack.pop() {
            for corner in 0..3 {
                let (start, end) = edge(index, corner);
                if let Some(&Some(other)) = directed.get(&(end, start)) {
                    if ids[other] == usize::MAX && directed[&(start, end)].is_some() {
                        ids[other] = count;
                        stack.push(other);
                    }
                }
            }
        }
        count += 1;
    }
    (ids, count)
}

fn difference(point: Uv, origin: Uv) -> Uv {
    [point[0] - origin[0], point[1] - origin[1]]
}

fn dot(a: Uv, b: Uv) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn cross(a: Uv, b: Uv) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

pub(crate) fn measure(
    positions: [[f64; 3]; 3],
    uv: Triangle,
    island: usize,
    resolution: f64,
    stretch_limit: f64,
) -> Result<(FaceMetrics, f64, f64), String> {
    let first = sub3(positions[1], positions[0]);
    let second = sub3(positions[2], positions[0]);
    let normal = cross3(first, second);
    let surface = normal[0].hypot(normal[1]).hypot(normal[2]);
    let left = difference(uv[1], uv[0]);
    let right = difference(uv[2], uv[0]);
    let signed = cross(left, right);
    let length_sq = norm_sq3(first);
    let longest_surface = length_sq
        .max(norm_sq3(second))
        .max(norm_sq3(sub3(first, second)));
    let diagonal = difference(left, right);
    let longest_uv = dot(left, left)
        .max(dot(right, right))
        .max(dot(diagonal, diagonal));
    if !surface.is_finite()
        || !signed.is_finite()
        || !longest_surface.is_finite()
        || !longest_uv.is_finite()
    {
        return Err("Rescale positions or UVs to keep triangle areas and lengths finite".into());
    }

    // Relative tests preserve small, well-shaped triangles regardless of model units.
    let tolerance = 32.0 * f64::EPSILON;
    let surface = if surface <= tolerance * longest_surface {
        0.0
    } else {
        surface
    };
    let area = if signed.abs() <= tolerance * longest_uv {
        0.0
    } else {
        signed.abs()
    };
    let mut metrics = FaceMetrics {
        island,
        stretch: 0.0,
        density: 0.0,
        flags: 0,
    };
    if signed < 0.0 && area > 0.0 {
        metrics.flags |= FLIPPED;
    }
    if area == 0.0 || surface == 0.0 {
        metrics.flags |= DEGENERATE;
    } else {
        // Express the surface in a frame where its first edge is (1, 0).
        // Uniform scale cancels in the ratio of singular values.
        let x = dot3(first, second) / length_sq;
        let y = surface / length_sq;
        let [du_dx, dv_dx] = left;
        let du_dy = (right[0] - du_dx * x) / y;
        let dv_dy = (right[1] - dv_dx * x) / y;
        let major =
            0.5 * ((du_dx + dv_dy).hypot(du_dy - dv_dx) + (du_dx - dv_dy).hypot(du_dy + dv_dx));
        // The product of singular values is the absolute determinant.
        let ratio = major * major / (area / y);
        // Orthogonal equally scaled axes have ratio one. Avoid showing a
        // nonzero heatmap value from rounding a rotated basis.
        metrics.stretch = if ratio <= 1.0 + tolerance { 1.0 } else { ratio };
        metrics.density = resolution * area.sqrt() / surface.sqrt();
        if !metrics.stretch.is_finite() || !metrics.density.is_finite() {
            return Err("Rescale positions or UVs to keep stretch and density finite".into());
        }
        if metrics.stretch > stretch_limit * (1.0 + tolerance) {
            metrics.flags |= STRETCHED;
        }
    }
    Ok((metrics, 0.5 * surface, 0.5 * area))
}
