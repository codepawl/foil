//! Solve the negative side once. Reflect each chart before packing so both sides
//! keep matching cuts but get independent texture space.

use crate::fast_hash::{HashMap, HashSet};
use crate::parameterize::{signed_uv_area, ParameterizedChart};
use crate::MeshInput;

// Input is centered and normalized to unit radius. Leave room for f32 exports.
const EPS: f64 = 1e-6;
const MISMATCH: &str =
    "For symmetry, match the polygon boundaries and winding on both sides of the selected axis";
const CUT_PLANE: &str =
    "For symmetry, split polygons along the center plane and remove faces lying on that plane";
const INVALID_UV: &str =
    "Could not mirror UVs safely. Check the mesh for degenerate faces or disable symmetry";

/// Geometric labels for polygon matching only. Coincident vertices in separate
/// fans (e.g. the eyelid and eye of Suzanne) must retain their distinct indices.
fn folded_labels(input: &MeshInput, axis: usize) -> Vec<usize> {
    let mut cells = HashMap::<[i32; 3], (usize, [f64; 3])>::default();
    let mut labels = vec![usize::MAX; input.positions.len()];
    for &v in input.faces.iter().flatten() {
        if labels[v] != usize::MAX {
            continue;
        }
        let mut point = input.positions[v];
        point[axis] = point[axis].abs();
        let [x, y, z] = point.map(|component| (component / EPS).floor() as i32);
        let mut label = v;
        'search: for a in x - 1..=x + 1 {
            for b in y - 1..=y + 1 {
                for component in z - 1..=z + 1 {
                    if let Some(&(index, other_point)) = cells.get(&[a, b, component]) {
                        if (0..3).all(|i| (point[i] - other_point[i]).abs() <= EPS) {
                            label = index;
                            break 'search;
                        }
                    }
                }
            }
        }
        if label == v {
            cells.insert([x, y, z], (v, point));
        }
        labels[v] = label;
    }
    labels
}

fn group(input: &MeshInput, face: usize) -> u32 {
    input.face_groups.get(face).copied().unwrap_or(face as u32)
}

struct Pairs {
    vertices: Vec<Option<usize>>,
    faces: Vec<usize>,
}

// Cancel the two opposite copies of each internal edge. The remaining
// directed boundary matches even if a quad used the other diagonal.
fn outline(
    input: &MeshInput,
    faces: &[usize],
    labels: &[usize],
    reverse: bool,
    seams: &HashSet<[usize; 2]>,
) -> Result<Vec<[usize; 2]>, String> {
    let mut edges = HashSet::default();
    for &i in faces {
        let face = input.faces[i];
        for j in 0..3 {
            let a = face[j];
            let b = face[(j + 1) % 3];
            if edges.remove(&[b, a]) {
                if seams.contains(&[a, b]) || seams.contains(&[b, a]) {
                    return Err(
                        "For symmetry, split the polygon at the marked diagonal or remove its seam"
                            .into(),
                    );
                }
            } else if !edges.insert([a, b]) {
                return Err(MISMATCH.into());
            }
        }
    }
    if edges.len() != faces.len() + 2 {
        return Err(MISMATCH.into());
    }
    let mut edges: Vec<_> = edges
        .into_iter()
        .map(|[a, b]| if reverse { [b, a] } else { [a, b] })
        .collect();
    edges.sort_unstable_by_key(|&[a, b]| (labels[a], labels[b]));
    if edges
        .windows(2)
        .any(|pair| labels[pair[0][0]] == labels[pair[1][0]])
    {
        return Err(MISMATCH.into());
    }
    Ok(edges)
}

fn pair_polygons(input: &MeshInput, axis: usize) -> Result<Pairs, String> {
    let labels = folded_labels(input, axis);
    let seams = input.forced_seams.iter().copied().collect();
    let mut polygons = HashMap::<u32, Vec<usize>>::default();
    type Polygon = (bool, Vec<usize>, Vec<[usize; 2]>);
    let mut pending = HashMap::<Vec<[usize; 2]>, Polygon>::default();
    let mut pairs = Pairs {
        vertices: vec![None; input.positions.len()],
        faces: vec![usize::MAX; input.faces.len()],
    };
    for i in 0..input.faces.len() {
        let id = group(input, i);
        polygons.entry(id).or_default().push(i);
    }
    for faces in polygons.into_values() {
        let mut negative = false;
        let mut positive = false;
        for &i in &faces {
            if input.faces[i]
                .iter()
                .all(|&v| input.positions[v][axis].abs() <= EPS)
            {
                return Err(CUT_PLANE.into());
            }
            for v in input.faces[i] {
                negative |= input.positions[v][axis] < -EPS;
                positive |= input.positions[v][axis] > EPS;
            }
        }
        if negative == positive {
            return Err(CUT_PLANE.into());
        }
        let edges = outline(input, &faces, &labels, positive, &seams)?;
        let key: Vec<_> = edges.iter().map(|edge| edge.map(|v| labels[v])).collect();
        if let Some((other_positive, other_faces, other_edges)) = pending.remove(&key) {
            if positive == other_positive || faces.len() != other_faces.len() {
                return Err(MISMATCH.into());
            }
            for (&i, j) in faces.iter().zip(other_faces) {
                pairs.faces[i] = j;
                pairs.faces[j] = i;
            }
            for ([v, _], [w, _]) in edges.into_iter().zip(other_edges) {
                for (a, b) in [(v, w), (w, v)] {
                    if pairs.vertices[a].replace(b).is_some_and(|old| old != b) {
                        return Err(MISMATCH.into());
                    }
                }
            }
        } else {
            pending.insert(key, (positive, faces, edges));
        }
    }
    if !pending.is_empty() {
        return Err(MISMATCH.into());
    }
    Ok(pairs)
}

pub(crate) fn symmetric_charts(
    input: &MeshInput,
    axis: usize,
    solve: impl FnOnce(&MeshInput) -> (Vec<ParameterizedChart>, usize),
) -> Result<(Vec<ParameterizedChart>, usize), String> {
    if axis >= 3 || (!input.face_groups.is_empty() && input.face_groups.len() != input.faces.len())
    {
        return Err(MISMATCH.into());
    }
    let pairs = pair_polygons(input, axis)?;
    let mut half = MeshInput {
        positions: input.positions.clone(),
        faces: Vec::new(),
        face_groups: Vec::new(),
        forced_seams: input.forced_seams.clone(),
    };
    for &[a, b] in &input.forced_seams {
        if let (Some(x), Some(y)) = (pairs.vertices[a], pairs.vertices[b]) {
            half.forced_seams.push([x, y]);
        }
    }
    let mut source = Vec::new();
    for (i, &face) in input.faces.iter().enumerate() {
        if face.iter().any(|&v| input.positions[v][axis] < -EPS) {
            source.push(i);
            half.faces.push(face);
            half.face_groups.push(group(input, i));
        }
    }

    let (charts, splits) = solve(&half);
    let mut result = Vec::with_capacity(charts.len() * 2);
    for mut chart in charts {
        let reflected = reflect_chart(&mut chart, input, &source, &pairs)?;
        result.push(chart);
        result.push(reflected);
    }
    Ok((result, 2 * splits))
}

// A paired face identifies the target polygon, not necessarily the same
// triangle. Map each target corner through its polygon's own copy of the UV.
fn reflect_chart(
    chart: &mut ParameterizedChart,
    input: &MeshInput,
    source: &[usize],
    pairs: &Pairs,
) -> Result<ParameterizedChart, String> {
    if chart.has_defects
        || chart
            .uvs
            .iter()
            .flatten()
            .any(|component| !component.is_finite())
    {
        return Err(INVALID_UV.into());
    }
    let disk = &mut chart.disk;
    let mut corners = HashMap::default();
    for (i, local) in disk.global_faces.iter_mut().zip(&disk.local_faces) {
        if signed_uv_area(&chart.uvs, *local) <= 0.0 {
            return Err(INVALID_UV.into());
        }
        *i = source[*i];
        let group = group(input, *i);
        for (&u, v) in local.iter().zip(input.faces[*i]) {
            disk.local_to_global_vert[u] = v;
            let mirror = pairs.vertices[v].ok_or(MISMATCH)?;
            if corners
                .insert((group, mirror), u)
                .is_some_and(|old| old != u)
            {
                return Err(INVALID_UV.into());
            }
        }
    }
    let mut reflected = chart.clone();
    for uv in &mut reflected.uvs {
        uv[0] = -uv[0];
    }
    let disk = &mut reflected.disk;
    disk.boundary_loop.reverse();
    for (i, local) in disk.global_faces.iter_mut().zip(&mut disk.local_faces) {
        let group = group(input, *i);
        *i = pairs.faces[*i];
        for (u, v) in local.iter_mut().zip(input.faces[*i]) {
            *u = *corners.get(&(group, v)).ok_or(MISMATCH)?;
            disk.local_to_global_vert[*u] = v;
            disk.local_positions[*u] = input.positions[v];
        }
        if signed_uv_area(&reflected.uvs, *local) <= 0.0 {
            return Err(INVALID_UV.into());
        }
    }
    Ok(reflected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{mesh::PreparedMesh, parameterize, segment, visibility, UnwrapConfig};

    fn solve(half: &MeshInput) -> (Vec<ParameterizedChart>, usize) {
        let mesh = PreparedMesh::from_input(half);
        let costs = visibility::estimate_cut_costs(&mesh, 4);
        let disks = segment::build_disk_charts(&mesh, &costs);
        parameterize::parameterize_charts(&mesh, disks, &costs, &UnwrapConfig::default())
    }

    fn sheet() -> MeshInput {
        MeshInput {
            positions: vec![
                [-1., 0., 0.],
                [0., 0., 0.],
                [1., 0., 0.],
                [-1., 1., 0.],
                [0., 1., 0.],
                [1., 1., 0.],
            ],
            faces: vec![[0, 1, 4], [0, 4, 3], [1, 2, 5], [1, 5, 4]],
            face_groups: vec![9, 9, 2, 2],
            forced_seams: vec![],
        }
    }

    #[test]
    fn mirrors_grouped_quads_with_opposite_diagonals() {
        let mut input = sheet();
        input.positions[2][0] -= 1e-7;
        let (charts, _) = symmetric_charts(&input, 0, solve).unwrap();
        assert_eq!(charts.len(), 2);
        let mut corners = [[0.0; 2]; 6];
        let mut seen = vec![];
        for chart in &charts {
            for (&face_index, &local) in chart.disk.global_faces.iter().zip(&chart.disk.local_faces)
            {
                seen.push(face_index);
                for (v, u) in input.faces[face_index].into_iter().zip(local) {
                    corners[v] = chart.uvs[u];
                }
            }
        }
        seen.sort_unstable();
        assert_eq!(seen, [0, 1, 2, 3]);
        assert_eq!(corners[2], [-corners[0][0], corners[0][1]]);
        assert_eq!(corners[5], [-corners[3][0], corners[3][1]]);
        let (out, _) = crate::pack::pack_layout(
            &input.positions,
            &input.faces,
            charts,
            &UnwrapConfig::default(),
            false,
        );
        assert!(out
            .face_uvs
            .iter()
            .all(|&face_index| signed_uv_area(&out.uvs, face_index) > 0.0));
        assert_eq!(out.face_uvs[0][0], out.face_uvs[1][0]);
        assert_ne!(out.face_uvs[0][1], out.face_uvs[2][0]);
    }

    #[test]
    fn mirrors_positive_side_seams_to_both_halves() {
        let mut input = sheet();
        input.face_groups.clear();
        input.faces[2] = [2, 4, 1];
        input.faces[3] = [2, 5, 4];
        input.forced_seams.push([2, 4]);
        for axis in 0..3 {
            let mut oriented = input.clone();
            for point in &mut oriented.positions {
                point.swap(0, axis);
            }
            let (charts, _) = symmetric_charts(&oriented, axis, solve).unwrap();
            assert_eq!(charts.len(), 4);
        }
    }

    #[test]
    fn rejects_unmatched_crossing_and_reversed_polygons() {
        let mut input = sheet();
        input.positions[2][0] = 0.8;
        assert_eq!(symmetric_charts(&input, 0, solve).unwrap_err(), MISMATCH);
        let mut input = sheet();
        input.faces[2].reverse();
        assert_eq!(symmetric_charts(&input, 0, solve).unwrap_err(), MISMATCH);
        let mut input = sheet();
        input.face_groups.fill(0);
        assert_eq!(symmetric_charts(&input, 0, solve).unwrap_err(), CUT_PLANE);
    }

    #[test]
    fn rejects_marked_diagonals_instead_of_dropping_the_seam() {
        let mut input = sheet();
        input.forced_seams.push([1, 5]);
        let error = symmetric_charts(&input, 0, solve).unwrap_err();
        assert!(error.contains("marked diagonal"));
    }
}
