use crate::mesh::{norm_sq3, sub3};
use crate::parameterize::{signed_uv_area, ParameterizedChart};
use std::collections::{BTreeMap, HashMap};

const STRIP: &str =
    "Select an open strip of quads with one polygon group per quad and cuts along both sides";

fn perimeter(triangles: &[[usize; 3]]) -> Result<[usize; 4], String> {
    if triangles.len() != 2 {
        return Err(STRIP.into());
    }
    let [a, b, c] = triangles[0];
    let other = triangles[1];
    for [x, y, z] in [[a, b, c], [b, c, a], [c, a, b]] {
        for j in 0..3 {
            if other[j] == y && other[(j + 1) % 3] == x {
                let w = other[(j + 2) % 3];
                if w != z {
                    return Ok([x, w, y, z]);
                }
            }
        }
    }
    Err(STRIP.into())
}

pub(super) fn straighten(chart: &mut ParameterizedChart, groups: &[u32]) -> Result<(), String> {
    let disk = &chart.disk;
    let sign = signed_uv_area(&chart.uvs, disk.local_faces[0]).signum();
    let mut polygons = BTreeMap::new();
    for (&face, &tri) in disk.global_faces.iter().zip(&disk.local_faces) {
        if signed_uv_area(&chart.uvs, tri) * sign <= 0.0 {
            return Err("Fix flipped faces before straightening the strip".into());
        }
        polygons
            .entry(*groups.get(face).ok_or(STRIP)?)
            .or_insert_with(Vec::new)
            .push(tri);
    }
    let quads = polygons
        .values()
        .map(|tris| perimeter(tris))
        .collect::<Result<Vec<_>, _>>()?;
    if chart.uvs.len() != 2 * quads.len() + 2 {
        return Err(STRIP.into());
    }
    let mut owners = HashMap::new();
    for (i, quad) in quads.iter().enumerate() {
        for j in 0..4 {
            if owners
                .insert((quad[j], quad[(j + 1) % 4]), (i, j))
                .is_some()
            {
                return Err(STRIP.into());
            }
        }
    }
    let mut start = None;
    for (i, quad) in quads.iter().enumerate() {
        let joints: Vec<_> = (0..4)
            .filter(|&j| owners.contains_key(&(quad[(j + 1) % 4], quad[j])))
            .collect();
        match joints.as_slice() {
            [] if quads.len() == 1 => start = Some((i, 0)),
            [edge] => {
                start.get_or_insert((i, (edge + 2) % 4));
            }
            [first, second] if second - first == 2 => {}
            _ => return Err(STRIP.into()),
        }
    }
    // Walk opposite sides. A constant width keeps both rails straight while
    // the mean length of each pair of rails preserves longitudinal spacing.
    let length = |a: usize, b: usize| {
        norm_sq3(sub3(disk.local_positions[a], disk.local_positions[b])).sqrt()
    };
    let mut current = start;
    let mut rows = Vec::new();
    let mut distance = 0.0;
    let mut width = 0.0;
    let mut visited = vec![false; quads.len()];
    while let Some((i, j)) = current {
        if visited[i] {
            return Err(STRIP.into());
        }
        visited[i] = true;
        let mut quad = quads[i];
        quad.rotate_left(j);
        let [a, b, c, d] = quad;
        if rows.is_empty() {
            rows.push((a, b, distance));
            width += length(a, b);
        }
        distance += (length(a, d) + length(b, c)) * 0.5;
        rows.push((d, c, distance));
        width += length(d, c);
        current = owners.get(&(d, c)).copied();
    }
    if rows.len() != quads.len() + 1 || width <= 0.0 {
        return Err(STRIP.into());
    }
    width = sign * width / rows.len() as f64;
    for (a, b, x) in rows {
        chart.uvs[a] = [x, width];
        chart.uvs[b] = [x, 0.0];
    }
    Ok(())
}
