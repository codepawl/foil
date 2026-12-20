"""Run inside Blender through smoke.py."""
from pathlib import Path
import sys

import bpy


def install():
    archive, profile = sys.argv[-2:]
    repository = next(
        repo for repo in bpy.context.preferences.extensions.repos if repo.module == "user_default"
    )
    if not Path(repository.directory).resolve().is_relative_to(Path(profile).resolve()):
        raise RuntimeError("Run this check through smoke.py with a temporary profile")
    assert bpy.ops.extensions.package_install_files(
        filepath=archive, repo=repository.module, enable_on_install=True
    ) == {'FINISHED'}
    assert hasattr(bpy.types, "VIEW3D_MT_foil")


def active_mesh(positions, faces):
    mesh = bpy.data.meshes.new("Surface")
    mesh.from_pydata(positions, [], faces)
    mesh.update()
    active_object = bpy.data.objects.new("Surface", mesh)
    bpy.context.collection.objects.link(active_object)
    bpy.context.view_layer.objects.active = active_object
    return mesh


def coordinates(layer):
    return [tuple(point.vector) for point in layer.uv]


def expect_error(operation, message):
    try:
        operation()
    except RuntimeError as error:
        assert message in str(error), str(error)
    else:
        raise AssertionError("Expected the operator to reject invalid input")


SQUARE = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)]


def check_unwrap():
    mesh = active_mesh(SQUARE, [(0, 1, 2), (0, 2, 3)])
    expect_error(bpy.ops.uv.foil_pack, "unwrap")
    expect_error(bpy.ops.uv.foil_optimize, "unwrap")
    assert not mesh.uv_layers
    for edge in mesh.edges:
        edge.use_seam = set(edge.vertices) == {0, 2}
    assert bpy.ops.uv.foil_unwrap(resolution=2048, margin_px=8) == {'FINISHED'}
    original = coordinates(mesh.uv_layers.active)
    assert original[0] != original[3]
    assert [tuple(face.vertices) for face in mesh.polygons] == [(0, 1, 2), (0, 2, 3)]
    assert sum(edge.use_seam for edge in mesh.edges) == 1
    assert bpy.ops.uv.foil_pack() == {'FINISHED'}
    packed = coordinates(mesh.uv_layers.active)
    assert all(0 <= axis <= 1 for point in packed for axis in point)
    assert packed[0] != packed[3]
    assert len(mesh.uv_layers) == 2
    assert coordinates(mesh.uv_layers[0]) == original
    assert mesh.uv_layers[0].active_render


def check_optimize():
    faces = [(index, (index + 1) % 4, 4) for index in range(4)]
    mesh = active_mesh([*SQUARE, (0.5, 0.5, 0)], faces)
    original = mesh.uv_layers.new(name="Artist", do_init=False)
    for loop in mesh.loops:
        point = (0.65, 0.4) if loop.vertex_index == 4 else SQUARE[loop.vertex_index][:2]
        original.uv[loop.index].vector = point
    before = coordinates(original)
    assert bpy.ops.uv.foil_optimize() == {'FINISHED'}
    assert coordinates(mesh.uv_layers["Artist"]) == before
    assert mesh.uv_layers["Artist"].active_render
    after = coordinates(mesh.uv_layers.active)
    for loop in mesh.loops:
        if loop.vertex_index == 4:
            assert all(abs(value - 0.5) < 0.001 for value in after[loop.index])
        else:
            assert before[loop.index] == after[loop.index]


def check_quad():
    mesh = active_mesh(SQUARE, [(0, 1, 2, 3)])
    mesh.uv_layers.new(name="Empty", do_init=False)
    expect_error(bpy.ops.uv.foil_pack, "area")
    assert len(mesh.uv_layers) == 1
    assert bpy.ops.uv.foil_unwrap() == {'FINISHED'}
    assert len(mesh.polygons) == 1
    assert len(set(coordinates(mesh.uv_layers.active))) == 4


def check_unwrap_options():
    props = bpy.ops.uv.foil_unwrap.get_rna_type().properties
    assert props["preset"].default == "balanced"
    assert props["front"].default == "auto"
    assert props["symmetry"].default == "off"
    for operator in (bpy.ops.uv.foil_pack, bpy.ops.uv.foil_optimize):
        assert {"preset", "front", "symmetry"}.isdisjoint(operator.get_rna_type().properties.keys())

    # The two quads meet at X = 0. Symmetry packs the halves separately.
    mesh = active_mesh(
        [(-1, 0, 0), (0, 0, 0), (1, 0, 0), (-1, 1, 0), (0, 1, 0), (1, 1, 0)],
        [(0, 1, 4, 3), (1, 2, 5, 4)],
    )
    assert bpy.ops.uv.foil_unwrap() == {'FINISHED'}
    original = coordinates(mesh.uv_layers.active)
    assert original[1] == original[4]
    for preset in ("fewer-islands", "low-stretch", "compact"):
        assert bpy.ops.uv.foil_unwrap(preset=preset, front="-y", symmetry="x") == {'FINISHED'}
        points = coordinates(mesh.uv_layers.active)
        assert points[1] != points[4] and points[2] != points[7]
        assert all(0 <= axis <= 1 for point in points for axis in point)
    assert coordinates(mesh.uv_layers[0]) == original
    assert mesh.uv_layers[0].active_render

    mesh.vertices[0].co.y += 0.25
    mesh.update()
    before = [coordinates(layer) for layer in mesh.uv_layers]
    expect_error(lambda: bpy.ops.uv.foil_unwrap(symmetry="x"), "symmetry")
    assert [coordinates(layer) for layer in mesh.uv_layers] == before


install()
check_unwrap()
check_optimize()
check_quad()
check_unwrap_options()
print("foil Blender extension checks passed")
