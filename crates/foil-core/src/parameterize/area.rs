use super::{build_tri_frames, signed_uv_area, triangle_svd_and_sd, ParameterizedChart, TriFrame};
use crate::mesh::{dot3, norm_sq3, sub3};

struct Wedge<'a> {
    face: &'a [usize; 3],
    frame: &'a TriFrame,
    max_ratio: f64,
    left: usize,
    right: usize,
    left_weight: f64,
    right_weight: f64,
}

// Keep directional stretch within 2.5:1 or its current value for already elongated faces.
fn stretch_limit(uvs: &[[f64; 2]], face: &[usize; 3], frame: &TriFrame) -> f64 {
    let ([major, minor], _) = triangle_svd_and_sd(uvs, face, frame);
    (major / minor).max(2.5)
}

// In chart coordinates each triangle should occupy its 3D area. With the other two
// corners fixed, signed area is linear in this corner. A cotangent smoothing term
// discourages gaining area accuracy by stretching the triangle in one direction.
fn relax_vertex(uvs: &mut [[f64; 2]], vertex: usize, fan: &[Wedge]) {
    const SMOOTHING: f64 = 0.125;
    let original = uvs[vertex];
    let mut step = [0.0; 2];
    let mut weight = 0.0;
    for wedge in fan {
        let left = uvs[wedge.left];
        let right = uvs[wedge.right];
        let gradient = [0.5 * (left[1] - right[1]), 0.5 * (right[0] - left[0])];
        let area = signed_uv_area(uvs, [vertex, wedge.left, wedge.right]);
        let error = (wedge.frame.area_3d - area) / wedge.frame.area_3d;
        for axis in 0..2 {
            let smooth = wedge.left_weight * (left[axis] - original[axis])
                + wedge.right_weight * (right[axis] - original[axis]);
            step[axis] += error * gradient[axis] + SMOOTHING * smooth;
        }
        weight += (gradient[0].powi(2) + gradient[1].powi(2)) / wedge.frame.area_3d
            + SMOOTHING * (wedge.left_weight + wedge.right_weight);
    }
    if weight <= 0.0 || !weight.is_finite() {
        return;
    }
    uvs[vertex] = [
        original[0] + step[0] / weight,
        original[1] + step[1] / weight,
    ];
    if fan.iter().any(|wedge| {
        let ([major, minor], _) = triangle_svd_and_sd(uvs, wedge.face, wedge.frame);
        signed_uv_area(uvs, *wedge.face) < 0.1 * wedge.frame.area_3d
            || major > wedge.max_ratio * minor
    }) {
        uvs[vertex] = original;
    }
}

fn improves_chart(chart: &ParameterizedChart, candidate: &[[f64; 2]], frames: &[TriFrame]) -> bool {
    let mut gain = 0.0;
    let mut stretch = 0.0;
    for (face, frame) in chart.disk.local_faces.iter().zip(frames) {
        let before = signed_uv_area(&chart.uvs, *face);
        let after = signed_uv_area(candidate, *face);
        if after <= 1e-10 {
            return false;
        }
        gain += (before - frame.area_3d).abs() - (after - frame.area_3d).abs();
        // Interpolating two valid maps during backtracking can still shear a face.
        let ([major, minor], energy) = triangle_svd_and_sd(candidate, face, frame);
        if major > 2.5 * minor && major / minor > stretch_limit(&chart.uvs, face, frame) {
            return false;
        }
        stretch += frame.area_3d * energy;
    }
    // The chart mean alone can hide severe stretch in a tiny triangle.
    gain > 0.0 && stretch <= chart.sym_dirichlet_mean * chart.area_3d * 1.01
}

// Existing islands can be translated, mirrored or scaled independently. Work in
// positive, equal-area coordinates and only write back vertices that actually move.
pub(crate) fn balance_existing(chart: &mut ParameterizedChart) {
    let disk = &chart.disk;
    if disk.boundary_loop.is_empty() || disk.boundary_loop.len() == chart.uvs.len() {
        return;
    }
    let frames = build_tri_frames(&disk.local_positions, &disk.local_faces);
    let surface: f64 = frames.iter().map(|frame| frame.area_3d).sum();
    let sign = signed_uv_area(&chart.uvs, disk.local_faces[0]).signum();
    let scale = (surface / chart.area_3d).sqrt();
    if !scale.is_finite() || scale == 0.0 {
        return;
    }
    let origin = chart.uvs[0];
    let normalized: Vec<_> = chart
        .uvs
        .iter()
        .map(|point| {
            [
                (point[0] - origin[0]) * scale,
                (point[1] - origin[1]) * scale * sign,
            ]
        })
        .collect();
    let mut energy = 0.0;
    for (face, frame) in disk.local_faces.iter().zip(&frames) {
        if frame.area_3d <= 1e-12 || signed_uv_area(&normalized, *face) <= 1e-10 {
            return;
        }
        energy += frame.area_3d * triangle_svd_and_sd(&normalized, face, frame).1;
    }
    chart.sym_dirichlet_mean = energy / surface;
    chart.area_3d = surface;
    let mut original = std::mem::replace(&mut chart.uvs, normalized.clone());
    balance_area(chart);
    for (index, point) in chart.uvs.iter().enumerate() {
        if *point != normalized[index] {
            original[index] = [
                origin[0] + point[0] / scale,
                origin[1] + point[1] / scale * sign,
            ];
        }
    }
    chart.uvs = original;
}

/// Adjust only interior vertices after placement. The boundary, seams and pack mask stay fixed.
pub(crate) fn balance_area(chart: &mut ParameterizedChart) {
    let disk = &chart.disk;
    if chart.has_defects
        || disk.boundary_loop.len() == chart.uvs.len()
        || chart.sym_dirichlet_mean < 2.0001
    {
        return;
    }
    let frames = build_tri_frames(&disk.local_positions, &disk.local_faces);
    let mut fans = Vec::with_capacity(chart.uvs.len());
    fans.resize_with(chart.uvs.len(), Vec::new);
    let mut fixed = vec![false; chart.uvs.len()];
    for &vertex in &disk.boundary_loop {
        fixed[vertex] = true;
    }
    for (face, frame) in disk.local_faces.iter().zip(&frames) {
        if frame.area_3d <= 1e-12 {
            return;
        }
        let max_ratio = stretch_limit(&chart.uvs, face, frame);
        for corner in 0..3 {
            let vertex = face[corner];
            if fixed[vertex] {
                continue;
            }
            let left = face[(corner + 1) % 3];
            let right = face[(corner + 2) % 3];
            let edge = sub3(disk.local_positions[left], disk.local_positions[right]);
            let tip = sub3(disk.local_positions[vertex], disk.local_positions[right]);
            let left_weight = 0.25 * dot3(edge, tip) / frame.area_3d;
            let right_weight = 0.25 * norm_sq3(edge) / frame.area_3d - left_weight;
            fans[vertex].push(Wedge {
                face,
                frame,
                max_ratio,
                left,
                right,
                left_weight,
                right_weight,
            });
        }
    }
    let mut candidate = chart.uvs.clone();
    for _ in 0..12 {
        for (vertex, fan) in fans.iter().enumerate() {
            if !fan.is_empty() {
                relax_vertex(&mut candidate, vertex, fan);
            }
        }
    }
    for attempt in 0..3 {
        if attempt > 0 {
            for (uv, old) in candidate.iter_mut().zip(&chart.uvs) {
                uv[0] = (uv[0] + old[0]) * 0.5;
                uv[1] = (uv[1] + old[1]) * 0.5;
            }
        }
        if improves_chart(chart, &candidate, &frames) {
            chart.uvs = candidate;
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parameterize::finalize_chart_metrics;
    use crate::segment::ChartDisk;

    fn square() -> ParameterizedChart {
        let disk = ChartDisk {
            global_faces: (0..4).collect(),
            local_positions: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.5, 0.5, 0.0],
            ],
            local_faces: vec![[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]],
            local_to_global_vert: (0..5).collect(),
            boundary_loop: (0..4).collect(),
            local_edge_cut_costs: Default::default(),
        };
        let frames = build_tri_frames(&disk.local_positions, &disk.local_faces);
        let mut uvs: Vec<_> = disk
            .local_positions
            .iter()
            .map(|point| [point[0], point[1]])
            .collect();
        uvs[4] = [0.65, 0.4];
        finalize_chart_metrics(&disk, uvs, &frames, 1.0)
    }

    #[test]
    fn redistributes_area_without_changing_the_outline() {
        let mut chart = square();
        let original = chart.uvs.clone();
        balance_area(&mut chart);
        assert_eq!(chart.uvs[..4], original[..4]);
        for &face in &chart.disk.local_faces {
            assert!((signed_uv_area(&chart.uvs, face) - 0.25).abs() < 1e-4);
        }
    }

    #[test]
    fn rejects_flips_and_shear_even_with_equal_areas() {
        let chart = square();
        let frames = build_tri_frames(&chart.disk.local_positions, &chart.disk.local_faces);
        let mut candidate = chart.uvs.clone();
        candidate[4] = [0.5, 0.5];
        assert!(improves_chart(&chart, &candidate, &frames));
        for uv in &mut candidate {
            uv[0] += 2.0 * uv[1];
        }
        assert!(!improves_chart(&chart, &candidate, &frames));
        candidate = chart.uvs.clone();
        candidate[4] = [1.1, 0.5];
        assert!(!improves_chart(&chart, &candidate, &frames));
    }

    #[test]
    fn preserves_defective_charts() {
        let mut chart = square();
        chart.has_defects = true;
        let original = chart.uvs.clone();
        balance_area(&mut chart);
        assert_eq!(chart.uvs, original);
    }
}
