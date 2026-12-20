use foil_core::{
    edit_uvs, ArtistOptions, EditOptions, MeshInput, UnwrapConfig, UnwrapStats, UvOperation,
    UvOutput,
};

fn run(
    mesh: &MeshInput,
    op: UvOperation,
    edit: EditOptions<'_>,
) -> Result<(UvOutput, UnwrapStats), String> {
    edit_uvs(
        mesh,
        &UnwrapConfig::default(),
        &ArtistOptions::default(),
        op,
        &edit,
    )
}

fn corners(result: &UvOutput) -> Vec<[f64; 2]> {
    result
        .face_uvs
        .iter()
        .flatten()
        .map(|&i| result.uvs[i])
        .collect()
}

fn sheet() -> MeshInput {
    MeshInput {
        positions: vec![[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]],
        faces: vec![[0, 1, 2], [0, 2, 3]],
        forced_seams: vec![],
        face_groups: vec![],
    }
}

const UV: [[f64; 2]; 6] = [[0., 0.], [1., 0.], [1., 1.], [0., 0.], [1., 1.], [0., 1.]];

#[test]
fn material_boundaries_survive_welding_and_island_merging() {
    let mut mesh = sheet();
    mesh.positions.extend_from_within(0..4);
    mesh.faces[1] = [4, 6, 7];
    let artist = ArtistOptions::from_names("fewer-islands", "off", "auto").unwrap();
    for op in [
        UvOperation::Unwrap,
        UvOperation::Pack,
        UvOperation::Optimize,
    ] {
        for (materials, expected) in [([2, 2], 1), ([3, 8], 2)] {
            let edit = EditOptions {
                corner_uvs: &UV,
                materials: &materials,
                ..Default::default()
            };
            let (output, stats) =
                edit_uvs(&mesh, &UnwrapConfig::default(), &artist, op, &edit).unwrap();
            assert_eq!(stats.chart_count, expected);
            assert_eq!(output.face_positions, mesh.faces);
            if expected == 2 && op != UvOperation::Optimize {
                assert_ne!(corners(&output)[0], corners(&output)[3]);
            }
        }
    }
}

#[test]
fn selection_leaves_the_other_triangle_in_place_and_keeps_a_gutter() {
    for op in [UvOperation::Unwrap, UvOperation::Pack] {
        let edit = EditOptions {
            corner_uvs: &UV,
            selected_faces: &[0, 1],
            ..Default::default()
        };
        let (output, _) = run(&sheet(), op, edit).unwrap();
        let points = corners(&output);
        assert_eq!(&points[..3], &UV[..3]);
        for &[x, y] in &points[3..] {
            assert!(y - x > 0.003, "occupied triangle or gutter: {x} {y}");
        }
    }
}

#[test]
fn full_tile_does_not_trigger_an_overlapping_grid_fallback() {
    let mut mesh = sheet();
    mesh.positions.extend_from_within(0..4);
    mesh.faces.push([4, 5, 6]);
    let source = [UV.as_slice(), &UV[..3]].concat();
    for op in [UvOperation::Pack, UvOperation::Unwrap] {
        let edit = EditOptions {
            corner_uvs: &source,
            selected_faces: &[0, 0, 1],
            ..Default::default()
        };
        assert!(run(&mesh, op, edit).is_err());
    }
}

#[test]
fn pin_keeps_the_whole_existing_island_but_free_islands_still_pack() {
    let mut mesh = sheet();
    mesh.positions
        .extend([[2., 0., 0.], [3., 0., 0.], [3., 1., 0.]]);
    mesh.faces.push([4, 5, 6]);
    let mut source = UV.map(|[x, y]| [x * 0.25, y * 0.25]).to_vec();
    source.extend([[1.5, 2.], [2., 2.5], [1.5, 3.]]);
    let edit = EditOptions {
        corner_uvs: &source,
        pinned_corners: &[1, 0, 0, 0, 0, 0, 0, 0, 0],
        lock_rotation: true,
        ..Default::default()
    };
    let (output, stats) = run(&mesh, UvOperation::Pack, edit).unwrap();
    let points = corners(&output);
    assert_eq!(stats.chart_count, 2);
    assert_eq!(points[..6], source[..6]);
    assert!(points[6..]
        .iter()
        .flatten()
        .all(|x| (0.0..=1.0).contains(x)));
    assert!((points[6][0] - points[8][0]).abs() < 1e-9);
    assert!(points[6][1] < points[8][1]);
    assert!(points[6][0] > 0.25 || points[6][1] > 0.25);
}

#[test]
fn pins_protect_quads_and_selection_must_cover_whole_polygons() {
    let mut mesh = sheet();
    mesh.face_groups = vec![17, 17];
    let edit = EditOptions {
        corner_uvs: &UV,
        pinned_corners: &[0, 1, 0, 0, 0, 0],
        ..Default::default()
    };
    assert_eq!(
        corners(&run(&mesh, UvOperation::Unwrap, edit).unwrap().0),
        UV
    );
    let partial = EditOptions {
        selected_faces: &[1, 0],
        ..edit
    };
    assert!(run(&mesh, UvOperation::Unwrap, partial)
        .unwrap_err()
        .contains("whole polygons"));
    assert!(run(
        &mesh,
        UvOperation::Unwrap,
        EditOptions {
            materials: &[1, 2],
            ..edit
        }
    )
    .is_err());
}

#[test]
fn one_pinned_corner_fixes_the_shared_interior_vertex_during_optimization() {
    let mut mesh = sheet();
    mesh.positions.push([0.5, 0.5, 0.]);
    mesh.faces = vec![[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]];
    let source: Vec<_> = mesh
        .faces
        .iter()
        .flatten()
        .map(|&i| {
            if i == 4 {
                [0.67, 0.45]
            } else {
                [mesh.positions[i][0], mesh.positions[i][1]]
            }
        })
        .collect();
    let free = EditOptions {
        corner_uvs: &source,
        ..Default::default()
    };
    assert_ne!(
        corners(&run(&mesh, UvOperation::Optimize, free).unwrap().0),
        source
    );
    let pins = EditOptions {
        pinned_corners: &[0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        ..free
    };
    assert_eq!(
        corners(&run(&mesh, UvOperation::Optimize, pins).unwrap().0),
        source
    );
}

#[test]
fn reject_bad_masks_missing_source_and_empty_selection() {
    for edit in [
        EditOptions {
            selected_faces: &[1],
            ..Default::default()
        },
        EditOptions {
            selected_faces: &[0, 1],
            ..Default::default()
        },
        EditOptions {
            selected_faces: &[0, 0],
            corner_uvs: &UV,
            ..Default::default()
        },
        EditOptions {
            pinned_corners: &[0, 1],
            ..Default::default()
        },
        EditOptions {
            pinned_corners: &[0, 0, 0, 0, 2, 0],
            corner_uvs: &UV,
            ..Default::default()
        },
        EditOptions {
            materials: &[1],
            ..Default::default()
        },
        EditOptions {
            corner_uvs: &[[f64::NAN, 0.]; 6],
            ..Default::default()
        },
    ] {
        assert!(run(&sheet(), UvOperation::Unwrap, edit).is_err());
    }
}

#[test]
fn invalid_uv_errors_use_the_original_triangle_number() {
    let mut source = UV;
    source[4] = source[3];
    for op in [UvOperation::Pack, UvOperation::Optimize] {
        let edit = EditOptions {
            corner_uvs: &source,
            selected_faces: &[0, 1],
            ..Default::default()
        };
        let error = run(&sheet(), op, edit).unwrap_err();
        assert!(error.starts_with("Face 1 "), "{error}");
        let skip_invalid = EditOptions {
            selected_faces: &[1, 0],
            ..edit
        };
        let (result, _) = run(&sheet(), op, skip_invalid).unwrap();
        assert_eq!(corners(&result)[3..], source[3..]);
    }
}
