use super::*;

const UNIT: Triangle = [[0., 0.], [1., 0.], [0., 1.]];

fn separate_faces(count: usize) -> MeshInput {
    let mut mesh = MeshInput {
        positions: Vec::new(),
        faces: Vec::new(),
        face_groups: Vec::new(),
        forced_seams: Vec::new(),
    };
    for index in 0..count {
        let first = mesh.positions.len();
        mesh.faces.push([first, first + 1, first + 2]);
        mesh.positions
            .extend(UNIT.map(|[u, v]| [index as f64, u, v]));
    }
    mesh
}

fn inspect(triangles: &[Triangle], margin_px: usize) -> Diagnostics {
    diagnose(
        &separate_faces(triangles.len()),
        triangles.as_flattened(),
        1024,
        margin_px,
        0.,
        2.,
        false,
    )
    .unwrap()
}

#[test]
fn density_uses_surface_area_and_stretch_uses_the_principal_scales() {
    let mut mesh = separate_faces(2);
    mesh.positions[1] = [0., 2., 0.];
    mesh.positions[2] = [0., 0., 2.];
    // Rotate the first triangle. Scale the second by 3 along one axis.
    let uv = [
        [[0., 0.], [0., 1.], [-1., 0.]],
        [[1., 0.], [4., 0.], [1., 1.]],
    ];
    let report = diagnose(&mesh, uv.as_flattened(), 512, 0, 0., 2., false).unwrap();
    assert_eq!(report.faces[0].flags, 0);
    assert_eq!(report.faces[0].stretch, 1.);
    assert_eq!(report.faces[0].density, 256.);
    assert_eq!(report.faces[1].flags, STRETCHED);
    assert_eq!(report.faces[1].stretch, 3.);
    assert_eq!(report.faces[1].density, 512. * 3f64.sqrt());
    assert!((report.density - 512. * 0.8f64.sqrt()).abs() < 1e-10);
    let shear = inspect(&[[[0., 0.], [1., 0.], [1., 1.]]], 0);
    assert!((shear.faces[0].stretch - (3. + 5f64.sqrt()) / 2.).abs() < 1e-12);
}

#[test]
fn tiny_threshold_applies_to_the_whole_island_and_respects_welding() {
    let mut mesh = separate_faces(2);
    mesh.positions[3..].copy_from_slice(&[[0., 0., 1.], [0., 1., 0.], [0., 1., 1.]]);
    let uv = [UNIT, [[-0., 1.], [1., -0.], [1., 1.]]];
    let joined = diagnose(&mesh, uv.as_flattened(), 8, 1, 64., 1., true).unwrap();
    assert_eq!(joined.island_count, 1);
    assert!(joined.faces.iter().all(|face| face.flags == 0));
    let split = diagnose(&mesh, uv.as_flattened(), 8, 1, 64., 1., false).unwrap();
    assert_eq!(split.island_count, 2);
    assert_eq!(split.close_pairs, 1);
    assert!(split
        .faces
        .iter()
        .all(|face| face.flags == TINY_ISLAND | INSUFFICIENT_GAP));
    let mut seam = uv;
    seam[1][0][0] = 0.1;
    let separate = diagnose(&mesh, seam.as_flattened(), 8, 0, 0., 2., true).unwrap();
    assert_eq!(separate.island_count, 2);
}

#[test]
fn coincident_crossing_and_contained_faces_count_once_in_either_winding() {
    let mirrored = [UNIT[0], UNIT[2], UNIT[1]];
    let inside = [[0.1, 0.1], [0.2, 0.1], [0.1, 0.2]];
    let crossing = [[-1., 0.5], [2., 0.5], [2., 0.6]];
    let report = inspect(&[UNIT, mirrored, inside, crossing], 1);
    assert_eq!(report.overlap_pairs, 5);
    assert_eq!(report.close_pairs, 0);
    assert_eq!(report.faces[1].flags, OVERLAP | FLIPPED);
    assert!(report.faces.iter().all(|face| face.flags & OVERLAP != 0));
    let touching = inspect(
        &[
            UNIT,
            [[1., 1.], [0., 1.], [1., 0.]],
            [[-1., 0.], [0., 0.], [-1., 1.]],
        ],
        0,
    );
    assert_eq!(touching.overlap_pairs, 0);
    assert!(touching.faces.iter().all(|face| face.flags == 0));
}

#[test]
fn folded_neighbors_in_the_same_island_still_overlap() {
    let mut mesh = separate_faces(2);
    mesh.faces[1] = [2, 1, 3];
    let uv = [UNIT, [UNIT[2], UNIT[1], [0.1, 0.1]]];
    let report = diagnose(&mesh, uv.as_flattened(), 1024, 4, 0., 20., false).unwrap();
    assert_eq!(report.island_count, 1);
    assert_eq!(report.overlap_pairs, 1);
    assert_eq!(report.faces[0].flags, OVERLAP);
    assert_eq!(report.faces[1].flags, OVERLAP | FLIPPED);
}

#[test]
fn measure_true_distance_from_a_vertex_to_a_slanted_edge() {
    let diagonal = [[0.503, 0.501], [0.7, 0.501], [0.503, 0.62]];
    // Distance to u + v = 1 is 0.004 / sqrt(2), or about 2.90 pixels.
    let report = inspect(&[UNIT, diagonal], 3);
    assert_eq!(report.close_pairs, 1);
    assert_eq!(report.overlap_pairs, 0);
    assert!(report
        .faces
        .iter()
        .all(|face| face.flags == INSUFFICIENT_GAP));
    assert_eq!(inspect(&[UNIT, diagonal], 2).close_pairs, 0);
}

#[test]
fn compare_the_actual_gap_across_tiles_without_wrapping() {
    let next = UNIT.map(|[u, v]| [u + 1. + 4. / 1024., v]);
    assert_eq!(inspect(&[UNIT, next], 4).close_pairs, 0);
    assert_eq!(inspect(&[UNIT, next], 5).close_pairs, 1);
    assert_eq!(inspect(&[UNIT, next], 5).overlap_pairs, 0);
}

#[test]
fn collapsed_uv_and_surface_are_reported_without_infinite_values() {
    let mut mesh = separate_faces(2);
    mesh.positions[5] = mesh.positions[4];
    let uv = [[[0., 0.], [1., 0.], [2., 0.]], UNIT];
    let report = diagnose(&mesh, uv.as_flattened(), 512, 1, 0., 2., true).unwrap();
    assert_eq!(report.density, 0.);
    for face in report.faces {
        assert_eq!(face.flags, DEGENERATE);
        assert_eq!(face.stretch, 0.);
        assert_eq!(face.density, 0.);
    }
    let tiny = UNIT.map(|[u, v]| [u * 1e-12, v * 1e-12]);
    assert_eq!(inspect(&[tiny, tiny], 0).overlap_pairs, 1);
}

#[test]
fn validate_before_indexing_or_returning_nonfinite_numbers() {
    let mut mesh = separate_faces(1);
    let invalid = |uv: &[Uv], resolution, tiny, limit| {
        diagnose(&mesh, uv, resolution, 0, tiny, limit, false).is_err()
    };
    assert!(invalid(&UNIT[..2], 1024, 0., 2.));
    assert!(invalid(&UNIT, 0, 0., 2.));
    assert!(invalid(&UNIT, 1024, -1., 2.));
    assert!(invalid(&UNIT, 1024, 0., f64::NAN));
    assert!(invalid(&UNIT, 1024, 0., 0.9));
    for bad in [f64::MAX, f64::NAN, f64::INFINITY] {
        assert!(invalid(&[UNIT[0], [bad, 0.], UNIT[2]], 1024, 0., 2.));
    }
    mesh.faces[0][1] = 9;
    assert!(diagnose(&mesh, &UNIT, 1024, 0, 0., 2., true).is_err());
}

#[test]
fn an_excessive_stack_returns_an_error_instead_of_a_partial_report() {
    let stack = vec![UNIT; 1001];
    let result = diagnose(
        &separate_faces(stack.len()),
        stack.as_flattened(),
        1024,
        0,
        0.,
        2.,
        false,
    );
    assert!(result.unwrap_err().contains("Too many nearby UV triangles"));
}

#[test]
fn fifty_thousand_faces_in_one_island_smaller_than_the_requested_margin() {
    let width = 250;
    let height = 100;
    let mut mesh = separate_faces(0);
    let mut uvs = Vec::new();
    for row in 0..=height {
        for column in 0..=width {
            mesh.positions.push([column as f64, row as f64, 0.]);
            if row < height && column < width {
                let a = row * (width + 1) + column;
                let b = a + width + 1;
                mesh.faces.extend([[a, a + 1, b], [b, a + 1, b + 1]]);
            }
        }
    }
    for &vertex in mesh.faces.iter().flatten() {
        let [x, y, _] = mesh.positions[vertex];
        uvs.push([x / 65536., y / 65536.]);
    }
    let report = diagnose(&mesh, &uvs, 1024, 4, 1., 1., true).unwrap();
    assert_eq!(report.faces.len(), 50_000);
    assert_eq!(report.island_count, 1);
    assert_eq!(report.overlap_pairs, 0);
    assert_eq!(report.close_pairs, 0);
    assert!(report
        .faces
        .iter()
        .all(|face| face.flags == 0 && face.density == 1. / 64.));
}
