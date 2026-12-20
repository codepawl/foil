use foil_core::tools::{run_tools, MeshResult, Operation, ToolMesh, ToolRequest};
use foil_core::MeshInput;

fn square() -> ToolMesh {
    let mut item = ToolMesh::new(MeshInput {
        positions: vec![[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]],
        faces: vec![[0, 1, 2], [0, 2, 3]],
        face_groups: vec![],
        forced_seams: vec![],
    });
    item.corner_uvs = vec![[0., 0.], [1., 0.], [1., 1.], [0., 0.], [1., 1.], [0., 1.]];
    item
}

fn corners(out: &MeshResult) -> Vec<[f64; 2]> {
    out.face_uvs.iter().flatten().map(|&i| out.uvs[i]).collect()
}

fn pack_pair() -> ToolRequest {
    let mut request = ToolRequest::new(Operation::Pack, vec![square(), square()]);
    request.density = 768.;
    request.lock_rotation = true;
    request
}

#[test]
fn exact_density_does_not_shrink_or_split_an_island() {
    assert!(run_tools(pack_pair()).unwrap_err().contains("density"));
    let mut request = pack_pair();
    request.tile_start = 1010;
    request.tile_count = 2;
    let result = run_tools(request).unwrap();
    for (i, mesh) in result.meshes.iter().enumerate() {
        let points = corners(mesh);
        let tile = if i == 0 { [9., 0.] } else { [0., 1.] };
        assert!(points.iter().all(|point| point.map(f64::floor) == tile));
        assert!((points[1][0] - points[0][0] - 0.75).abs() < 1e-10);
    }
}

#[test]
fn pinned_island_reserves_space_across_tile_border() {
    let mut request = pack_pair();
    request.tile_start = 1002;
    let fixed = &mut request.meshes[0];
    fixed.pinned_corners = vec![1, 0, 0, 0, 0, 0];
    for p in &mut fixed.corner_uvs {
        p[0] *= 0.999;
    }
    let expected = fixed.corner_uvs.clone();
    let result = run_tools(request).unwrap();
    assert_eq!(corners(&result.meshes[0]), expected);
    assert!(result.meshes[1]
        .uvs
        .iter()
        .all(|uv| (uv[0] - 0.999) * 1024. >= 4.));
}

#[test]
fn reject_silent_margin_loss_and_float32_collapse() {
    let mut wide = pack_pair();
    wide.margin_px = 64;
    wide.density = 490.;
    assert!(run_tools(wide).unwrap_err().contains("density"));
    let mut tiny = pack_pair();
    tiny.meshes.pop();
    for vertex in &mut tiny.meshes[0].mesh.positions {
        for value in vertex {
            *value *= 0.001;
        }
    }
    tiny.tile_start = 1999;
    tiny.density = 1.;
    assert!(run_tools(tiny).unwrap_err().contains("float32"));
}

#[test]
fn cleanup_keeps_material_seams_pins_and_manual_cuts() {
    for case in 0..4 {
        let mut input = square();
        for uv in &mut input.corner_uvs[3..] {
            uv[0] += 1.;
        }
        match case {
            0 => input.mesh.forced_seams.push([0, 2]),
            1 => input.materials = vec![0, 1],
            2 => input.pinned_corners = vec![1, 0, 0, 0, 0, 0],
            _ => {}
        }
        let original = input.corner_uvs.clone();
        let result = run_tools(ToolRequest::new(Operation::Cleanup, vec![input])).unwrap();
        if case < 3 {
            assert_eq!(corners(&result.meshes[0]), original);
        } else {
            let uv = corners(&result.meshes[0]);
            assert_eq!(uv[0], uv[3]);
            assert_eq!(uv[2], uv[4]);
        }
    }
}

#[test]
fn protection_is_checked_after_welding_and_against_fixed_faces() {
    let mut input = square();
    input.mesh.positions.push(input.mesh.positions[0]);
    input.mesh.faces[1][0] = 4;
    input.protected_edges.push([4, 2]);
    let mut request = ToolRequest::new(Operation::Unwrap, vec![input]);
    request.meshes[0].mesh.forced_seams.push([2, 0]);
    assert!(run_tools(request).unwrap_err().contains("protected"));
    let mut input = square();
    input.protected_edges.push([0, 2]);
    input.selected_faces = vec![1, 0];
    assert!(run_tools(ToolRequest::new(Operation::Unwrap, vec![input]))
        .unwrap_err()
        .contains("protected"));
}

#[test]
fn straighten_preserves_mirrors_and_rejects_missing_polygon_groups() {
    let mut input = square();
    assert!(run_tools(ToolRequest::new(Operation::Straighten, vec![square()])).is_err());
    input.mesh.face_groups = vec![0, 0];
    for p in &mut input.corner_uvs {
        p[0] = -p[0] + p[1] * 0.2;
    }
    let out = run_tools(ToolRequest::new(Operation::Straighten, vec![input])).unwrap();
    let uv = corners(&out.meshes[0]);
    let [a, b, c] = [uv[0], uv[1], uv[2]];
    assert!((b[0] - a[0]) * (c[1] - a[1]) < (b[1] - a[1]) * (c[0] - a[0]));
    assert!(a[0] == b[0] || a[1] == b[1]);
}

#[test]
fn invalid_tile_ranges_and_empty_inputs_are_errors() {
    for (start, count) in [
        (1000, 1),
        (1001, 0),
        (1999, 2),
        (1001, 101),
        (usize::MAX, 1),
    ] {
        let mut request = pack_pair();
        request.tile_start = start;
        request.tile_count = count;
        assert!(run_tools(request).unwrap_err().contains("UDIM"));
    }
    assert!(run_tools(ToolRequest::new(Operation::Pack, vec![])).is_err());
}
