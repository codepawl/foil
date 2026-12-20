use foil_core::{
    unwrap_and_pack, unwrap_with_options, ArtistOptions, MeshInput, UnwrapConfig, UvOutput,
};

fn unwrap(mesh: &MeshInput, preset: &str, symmetry: &str, front: &str) -> (UvOutput, usize) {
    let options = ArtistOptions::from_names(preset, symmetry, front).unwrap();
    let (atlas, stats) = unwrap_with_options(mesh, &UnwrapConfig::default(), &options).unwrap();
    assert_eq!(atlas.positions, mesh.positions);
    assert_eq!(atlas.face_positions, mesh.faces);
    assert_eq!(atlas.face_uvs.len(), mesh.faces.len());
    assert!(atlas.uvs.iter().flatten().all(|v| (0.0..=1.0).contains(v)));
    for triangle in &atlas.face_uvs {
        let [a, b, c] = triangle.map(|i| atlas.uvs[i]);
        assert!((b[0] - a[0]) * (c[1] - a[1]) > (b[1] - a[1]) * (c[0] - a[0]));
    }
    (atlas, stats.chart_count)
}

#[test]
fn joining_a_fold_respects_marked_seams_and_polygon_groups() {
    let mut mesh = MeshInput {
        positions: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., -0.5, 0.866]],
        faces: vec![[0, 1, 2], [1, 0, 3]],
        forced_seams: vec![],
        face_groups: vec![],
    };
    let (old, stats) = unwrap_and_pack(&mesh, &UnwrapConfig::default()).unwrap();
    let (balanced, count) = unwrap(&mesh, "balanced", "off", "auto");
    assert_eq!(count, 2);
    assert_eq!(count, stats.chart_count);
    assert_eq!(balanced.uvs, old.uvs);
    assert_eq!(balanced.face_uvs, old.face_uvs);
    let (joined, count) = unwrap(&mesh, "fewer-islands", "off", "auto");
    assert_eq!(count, 1);
    assert_eq!(joined.face_uvs[0][0], joined.face_uvs[1][1]);
    assert_eq!(joined.face_uvs[0][1], joined.face_uvs[1][0]);
    mesh.forced_seams.push([0, 1]);
    assert_eq!(unwrap(&mesh, "fewer-islands", "off", "-y").1, 2);
    mesh.forced_seams.clear();
    mesh.face_groups = vec![4, 4];
    assert_eq!(unwrap(&mesh, "low-stretch", "off", "z").1, 1);
}

#[test]
fn mirrored_polygons_have_matching_lengths_and_distinct_uvs() {
    let mesh = MeshInput {
        positions: vec![
            [4., 0., 0.],
            [5., 0., 0.],
            [6., 0., 0.],
            [4., 1., 0.],
            [5., 1., 0.],
            [6., 1., 0.],
        ],
        faces: vec![[0, 1, 4], [0, 4, 3], [1, 2, 5], [1, 5, 4]],
        face_groups: vec![1, 1, 2, 2],
        forced_seams: vec![],
    };
    for preset in ["balanced", "low-stretch", "compact", "fewer-islands"] {
        let (out, count) = unwrap(&mesh, preset, "x", "z");
        assert_eq!(count, 2);
        let left = out.face_uvs[0];
        let right = out.face_uvs[2];
        assert!(left.iter().all(|index| !right.contains(index)));
        let length = |a: usize, b: usize| {
            let [u, v] = out.uvs[a];
            (u - out.uvs[b][0]).hypot(v - out.uvs[b][1])
        };
        assert!((length(left[0], left[1]) - length(right[1], right[0])).abs() < 1e-9);
        assert_eq!(left[0], out.face_uvs[1][0]);
        assert_eq!(right[0], out.face_uvs[3][0]);
    }
}

#[test]
fn invalid_artist_settings_report_the_field() {
    for (preset, symmetry, front, field) in [
        ("paint", "off", "auto", "preset"),
        ("balanced", "xy", "auto", "symmetry"),
        ("compact", "off", "--z", "front"),
    ] {
        let error = ArtistOptions::from_names(preset, symmetry, front).unwrap_err();
        assert!(error.contains(field));
    }
}

#[test]
fn compact_fits_more_of_the_same_seven_panels() {
    let mut mesh = MeshInput {
        positions: vec![],
        faces: vec![],
        face_groups: vec![],
        forced_seams: vec![],
    };
    for (width, height) in [
        (10., 6.),
        (5., 1.),
        (7., 2.),
        (4., 6.),
        (9., 10.),
        (6., 3.),
        (6., 5.),
    ] {
        let first = mesh.positions.len();
        let x = first as f64 * 3.;
        mesh.positions.extend([
            [x, 0., 0.],
            [x + width, 0., 0.],
            [x + width, height, 0.],
            [x, height, 0.],
        ]);
        mesh.faces
            .extend([[first, first + 1, first + 2], [first, first + 2, first + 3]]);
    }
    let area = |preset| {
        let (out, count) = unwrap(&mesh, preset, "off", "auto");
        assert_eq!(count, 7);
        out.face_uvs
            .iter()
            .map(|face| {
                let [a, b, c] = face.map(|i| out.uvs[i]);
                0.5 * ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]))
            })
            .sum::<f64>()
    };
    assert!(area("compact") > area("balanced") + 0.05);
}

#[test]
fn mirrored_triangles_fill_the_tile_without_losing_pair_alignment() {
    let mut mesh = MeshInput {
        positions: vec![],
        faces: vec![],
        face_groups: vec![],
        forced_seams: vec![],
    };
    for (width, height) in [(1., 2.), (3., 1.), (5., 1.75), (2., 2.5)] {
        let v = mesh.positions.len();
        let y = v as f64 / 2.;
        for sign in [-1., 1.] {
            mesh.positions.extend([
                [sign, y, 0.],
                [sign, y + height, 0.],
                [sign * (1. + width), y, 0.],
            ]);
        }
        mesh.faces
            .extend([[v, v + 1, v + 2], [v + 3, v + 5, v + 4]]);
    }
    let (atlas, count) = unwrap(&mesh, "balanced", "x", "auto");
    assert_eq!(count, 8);
    let mut area = 0.0;
    for pair in atlas.face_uvs.chunks_exact(2) {
        let left = pair[0].map(|i| atlas.uvs[i]);
        let [a, b, c] = left;
        let [d, f, e] = pair[1].map(|i| atlas.uvs[i]);
        let axis_twice = a[0] + d[0];
        for (p, q) in left.into_iter().zip([d, e, f]) {
            assert!((p[0] + q[0] - axis_twice).abs() < 1e-10);
            assert!((p[1] - q[1]).abs() < 1e-10);
            assert!(q[0] - p[0] >= 4. / 1024.);
        }
        area += (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
    }
    // The original square search covered 45.65% of the tile.
    assert!(area > 0.49, "paired coverage {area}");
    let compact = ArtistOptions::from_names("compact", "x", "auto").unwrap();
    let (_, stats) = unwrap_with_options(&mesh, &UnwrapConfig::default(), &compact).unwrap();
    assert!(stats.pack_scale + 1e-10 >= area);
}
