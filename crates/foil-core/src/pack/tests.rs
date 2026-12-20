use super::*;
use crate::segment::ChartDisk;

const TRIANGLE: [[f64; 2]; 3] = [[-1.2, 1.0], [0.8, 1.4], [-1.4, 1.7]];

fn chart(index: usize, points: [[f64; 2]; 3]) -> ParameterizedChart {
    let [a, b, c] = points;
    let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
    let face = if area > 0.0 { [0, 1, 2] } else { [0, 2, 1] };
    ParameterizedChart {
        disk: ChartDisk {
            global_faces: vec![index],
            local_positions: points.map(|[x, y]| [x, y, 0.0]).to_vec(),
            local_faces: vec![face],
            local_to_global_vert: vec![0, 1, 2],
            boundary_loop: face.to_vec(),
            local_edge_cut_costs: Default::default(),
        },
        uvs: points.to_vec(),
        area_3d: area.abs() / 2.0,
        sym_dirichlet_mean: 2.0,
        sym_dirichlet_p95: 2.0,
        has_defects: false,
    }
}

fn pack(
    charts: Vec<ParameterizedChart>,
    config: &UnwrapConfig,
    rules: PackRules,
) -> Result<UvOutput, String> {
    let faces: Vec<_> = charts
        .iter()
        .map(|chart| chart.disk.local_faces[0])
        .collect();
    let positions = charts[0].disk.local_positions.clone();
    pack_constrained(&positions, &faces, charts, config, false, true, &rules).map(|(mesh, _)| mesh)
}

fn cover_until(u: f64) -> [[[f64; 2]; 3]; 2] {
    [
        [[-1.0, -1.0], [u, -1.0], [u, 2.0]],
        [[u, 2.0], [-1.0, 2.0], [-1.0, -1.0]],
    ]
}

fn assert_orientation(uvs: &[[f64; 2]]) {
    let dx = uvs[1][0] - uvs[0][0];
    let dy = uvs[1][1] - uvs[0][1];
    assert!(dx > 0.0);
    assert!((dy / dx - 0.2).abs() < 1e-10);
}

#[test]
fn locked_island_preserves_direction_and_clears_fixed_faces_at_tile_edges() {
    for edge in [0.5, 0.989] {
        let uv = pack(
            vec![chart(0, TRIANGLE)],
            &UnwrapConfig::default(),
            PackRules {
                reserved: &cover_until(edge),
                lock_rotation: true,
                ..Default::default()
            },
        )
        .unwrap()
        .uvs;
        assert_orientation(&uv);
        assert!(uv.iter().all(|[u, _]| *u >= edge + 4.0 / 1024.0));
    }
}

#[test]
fn fixed_faces_covering_the_tile_prevent_grid_fallback() {
    let error = pack(
        vec![chart(0, TRIANGLE)],
        &UnwrapConfig::default(),
        PackRules {
            reserved: &cover_until(2.0),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(error.contains("No room"));
}

#[test]
fn empty_and_off_tile_faces_do_not_block_cells() {
    let empty = [
        [[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]],
        [[-1.1, 0.0], [-1.2, 1.0], [-2.0, 0.5]],
        [[1.1, 0.0], [1.2, 1.0], [2.0, 0.5]],
        [[0.0, -1.1], [1.0, -1.2], [0.5, -2.0]],
        [[0.0, 1.1], [1.0, 1.2], [0.5, 2.0]],
    ];
    assert!(reserved_mask(&empty, 2, &mut Vec::new()).unwrap().is_none());
    assert!(reserved_mask(&[[[f64::NAN, 0.0]; 3]], 2, &mut Vec::new()).is_err());
}

fn assert_pair(uvs: &[[f64; 2]], margin: f64) {
    let (left, right) = uvs.split_at(3);
    let axis_twice = left[0][0] + right[0][0];
    for (a, b) in left.iter().zip(right) {
        assert!((a[0] + b[0] - axis_twice).abs() < 1e-12);
        assert!((a[1] - b[1]).abs() < 1e-12);
    }
    let left_edge = left.iter().map(|uv| uv[0]).fold(0.0, f64::max);
    let right_edge = right.iter().map(|uv| uv[0]).fold(1.0, f64::min);
    let gap = (right_edge - left_edge) * GRID_SIZE as f64;
    assert!((margin..=margin + 2.0).contains(&gap), "gap {gap}");
}

#[test]
fn mirrored_pairs_remain_adjacent_at_one_scale_with_or_without_rotation() {
    for (lock_rotation, fast_mode) in [(false, false), (true, true), (true, false)] {
        let mut charts = Vec::new();
        for points in [TRIANGLE, TRIANGLE.map(|[x, y]| [x * 0.5, y * 0.5])] {
            charts.push(chart(charts.len(), points));
            charts.push(chart(charts.len(), points.map(|[x, y]| [-x, y])));
        }
        let config = UnwrapConfig {
            fast_mode,
            resolution: 512,
            ..Default::default()
        };
        let uv = pack(
            charts,
            &config,
            PackRules {
                paired: true,
                lock_rotation,
                minimum_coverage: None,
                reserved: &cover_until(0.25),
            },
        )
        .unwrap()
        .uvs;
        assert!(uv.iter().all(|[u, _]| *u >= 0.25 + 4.0 / 512.0));
        for pair in uv.chunks_exact(6) {
            assert_pair(pair, 8.0);
            if lock_rotation {
                assert_orientation(pair);
            }
        }
        let length = |i: usize| (uv[i + 1][0] - uv[i][0]).hypot(uv[i + 1][1] - uv[i][1]);
        assert!((length(0) / length(6) - 2.0).abs() < 1e-12);
    }
}

#[test]
fn slender_pairs_fit_at_the_capped_margin_on_tiny_textures() {
    let points = [[0.0, 0.0], [1.0, 0.0], [0.0, 1e-9]];
    let charts = vec![chart(0, points), chart(1, points.map(|[x, y]| [-x, y]))];
    let config = UnwrapConfig {
        resolution: 1,
        ..Default::default()
    };
    let uv = pack(
        charts,
        &config,
        PackRules {
            paired: true,
            ..Default::default()
        },
    )
    .unwrap()
    .uvs;
    assert_pair(&uv, 16.0);
}
