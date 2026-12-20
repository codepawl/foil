use foil_core::{optimize_uvs, pack_uvs, UnwrapConfig, UvOutput};

fn fan() -> UvOutput {
    let positions = vec![
        [0., 0., 0.],
        [1., 0., 0.],
        [1., 1., 0.],
        [0., 1., 0.],
        [0.5, 0.5, 0.],
    ];
    let face_positions = vec![[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]];
    let points = [[5., -1.], [3., -1.], [3., 1.], [5., 1.], [3.7, -0.2]];
    let uvs = face_positions
        .iter()
        .flatten()
        .map(|&index| points[index])
        .collect();
    UvOutput {
        positions,
        face_positions,
        uvs,
        face_uvs: vec![[0, 1, 2], [3, 4, 5], [6, 7, 8], [9, 10, 11]],
    }
}

fn corners(layout: &UvOutput) -> Vec<[f64; 2]> {
    layout
        .face_uvs
        .iter()
        .flatten()
        .map(|&index| layout.uvs[index])
        .collect()
}

#[test]
fn optimize_keeps_mirrored_outline_and_tile() {
    let original = fan();
    let (result, stats) = optimize_uvs(&original, &UnwrapConfig::default()).unwrap();
    assert_eq!(stats.chart_count, 1);
    assert_eq!(result.face_positions, original.face_positions);
    assert_eq!(result.positions, original.positions);
    for (corner, point) in corners(&result).iter().enumerate() {
        if corner % 3 == 2 {
            assert!((point[0] - 4.).hypot(point[1]) < 1e-3);
        } else {
            assert_eq!(*point, original.uvs[corner]);
        }
    }
}

#[test]
fn pack_preserves_shapes_and_relative_scale_across_separate_islands() {
    let mut original = fan();
    original.positions.extend([[2., 0., 0.], [2., 1., 0.]]);
    // This island only touches the original at a single point.
    original.face_positions.push([1, 5, 6]);
    original.face_uvs.push([12, 13, 14]);
    original.uvs.extend([[3., -1.], [2., -1.], [2., 0.]]);
    let (packed, stats) = pack_uvs(&original, &UnwrapConfig::default()).unwrap();
    assert_eq!(stats.chart_count, 2);
    assert_eq!(packed.face_positions, original.face_positions);
    assert!(packed
        .uvs
        .iter()
        .flatten()
        .all(|value| (0.0..=1.0).contains(value)));
    let result = corners(&packed);
    let length = |points: &[[f64; 2]], left: usize, right: usize| {
        (points[left][0] - points[right][0]).hypot(points[left][1] - points[right][1])
    };
    let scale = length(&result, 0, 1) / length(&original.uvs, 0, 1);
    for face in 0..5 {
        for corner in 0..3 {
            let start = 3 * face + corner;
            let end = 3 * face + (corner + 1) % 3;
            assert!(
                (length(&result, start, end) - scale * length(&original.uvs, start, end)).abs()
                    < 1e-10
            );
        }
    }
    let again = pack_uvs(&original, &UnwrapConfig::default()).unwrap().0;
    assert_eq!(result, corners(&again));
}

#[test]
fn joins_matching_corners_only_when_welding_is_enabled() {
    let mut original = fan();
    original.positions = original
        .face_positions
        .iter()
        .flatten()
        .map(|&index| original.positions[index])
        .collect();
    original.face_positions.clone_from(&original.face_uvs);
    let mut config = UnwrapConfig::default();
    assert_eq!(optimize_uvs(&original, &config).unwrap().1.chart_count, 1);
    config.weld_positions = false;
    let (separate, stats) = optimize_uvs(&original, &config).unwrap();
    assert_eq!(stats.chart_count, 4);
    assert_eq!(corners(&separate), original.uvs);
}

#[test]
fn malformed_atlases_fail_before_packing() {
    let check = |layout: &UvOutput| {
        assert!(pack_uvs(layout, &UnwrapConfig::default()).is_err());
        assert!(optimize_uvs(layout, &UnwrapConfig::default()).is_err());
    };
    let mut layout = fan();
    layout.uvs[1][1] = f64::NAN;
    check(&layout);
    let mut layout = fan();
    layout.uvs[1] = layout.uvs[0];
    check(&layout);
    let mut layout = fan();
    layout.face_uvs[0][1] = usize::MAX;
    check(&layout);
    let mut layout = fan();
    layout.face_positions[1][0] = usize::MAX;
    check(&layout);
    let mut layout = fan();
    layout.face_uvs.pop();
    check(&layout);
}

#[test]
fn subpixel_islands_have_a_separating_axis() {
    let input = UvOutput {
        positions: vec![
            [0., 0., 0.],
            [1., 0., 0.],
            [0., 1., 0.],
            [0., 0., 1.],
            [1., 0., 1.],
            [0., 1., 1.],
        ],
        face_positions: vec![[0, 1, 2], [3, 4, 5]],
        uvs: vec![[0., 0.], [1., 0.], [1., 0.0005]].repeat(2),
        face_uvs: vec![[0, 1, 2], [3, 4, 5]],
    };
    for fast_mode in [false, true] {
        let config = UnwrapConfig {
            fast_mode,
            ..Default::default()
        };
        let (output, stats) = pack_uvs(&input, &config).unwrap();
        assert_eq!(stats.chart_count, 2);
        let triangles = output
            .face_uvs
            .iter()
            .map(|face| face.map(|index| output.uvs[index]))
            .collect::<Vec<_>>();
        // Intersecting triangles overlap on every edge normal, even between texel centres.
        let separated = triangles.iter().any(|triangle| {
            (0..3).any(|index| {
                let start = triangle[index];
                let end = triangle[(index + 1) % 3];
                let project = |point: [f64; 2]| {
                    (end[0] - start[0]) * (point[1] - start[1])
                        - (end[1] - start[1]) * (point[0] - start[0])
                };
                let first = triangles[0].map(project);
                let second = triangles[1].map(project);
                first
                    .iter()
                    .all(|left| second.iter().all(|right| left < right))
                    || first
                        .iter()
                        .all(|left| second.iter().all(|right| left > right))
            })
        });
        assert!(separated, "islands intersect: {triangles:?}");
    }
}
