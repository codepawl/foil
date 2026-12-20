"""Run inside Blender through smoke.py."""
from pathlib import Path
from types import SimpleNamespace
import sys

import bmesh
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
    bpy.ops.object.select_all(action='DESELECT')
    active_object = bpy.data.objects.new("Surface", mesh)
    bpy.context.collection.objects.link(active_object)
    active_object.select_set(True)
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
    assert mesh.uv_layers.active.name == "foil unwrap"
    original = coordinates(mesh.uv_layers.active)
    assert original[0] != original[3]
    assert [tuple(face.vertices) for face in mesh.polygons] == [(0, 1, 2), (0, 2, 3)]
    assert sum(edge.use_seam for edge in mesh.edges) == 1
    assert bpy.ops.uv.foil_pack() == {'FINISHED'}
    assert mesh.uv_layers.active.name == "foil pack"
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
    assert mesh.uv_layers.active.name == "foil optimize"
    after = coordinates(mesh.uv_layers.active)
    for loop in mesh.loops:
        if loop.vertex_index == 4:
            assert all(abs(value - 0.5) < 0.001 for value in after[loop.index])
        else:
            assert before[loop.index] == after[loop.index]

    mesh.uv_layers.active_index = 0
    mesh.uv_layers.active.data[2].pin_uv = True
    assert bpy.ops.uv.foil_optimize() == {'FINISHED'}
    assert coordinates(mesh.uv_layers.active) == before
    assert mesh.uv_layers.active.data[2].pin_uv
    assert bpy.ops.uv.foil_optimize(respect_pins=False) == {'FINISHED'}
    assert coordinates(mesh.uv_layers.active) == after
    assert mesh.uv_layers.active.data[2].pin_uv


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
    for operator in (bpy.ops.uv.foil_unwrap, bpy.ops.uv.foil_pack, bpy.ops.uv.foil_optimize):
        options = operator.get_rna_type().properties
        assert options["output"].default == "NEW"
        assert options["respect_pins"].default and options["selection_only"].default
        assert not options["material_boundaries"].default
        assert ("lock_rotation" in options) == (operator.idname() != "UV_OT_foil_optimize")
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
        # Mirrored corners line up across a common vertical axis.
        span = points[0][0] + points[5][0]
        for left, right in ((0, 5), (1, 4), (2, 7), (3, 6)):
            assert abs(points[left][1] - points[right][1]) < 1e-6
            assert abs(points[left][0] + points[right][0] - span) < 1e-6
    assert coordinates(mesh.uv_layers[0]) == original
    assert mesh.uv_layers[0].active_render

    mesh.vertices[0].co.y += 0.25
    mesh.update()
    before = [coordinates(layer) for layer in mesh.uv_layers]
    expect_error(lambda: bpy.ops.uv.foil_unwrap(symmetry="x"), "symmetry")
    assert [coordinates(layer) for layer in mesh.uv_layers] == before


def check_material_boundaries():
    mesh = active_mesh(SQUARE, [(0, 1, 2), (0, 2, 3)])
    for name in ("A", "B"):
        mesh.materials.append(bpy.data.materials.new(name))
    mesh.polygons[1].material_index = 1
    assert bpy.ops.uv.foil_unwrap() == {'FINISHED'}
    source = coordinates(mesh.uv_layers.active)
    assert source[0] == source[3]
    for operator in (bpy.ops.uv.foil_unwrap, bpy.ops.uv.foil_pack):
        mesh.uv_layers.active_index = 0
        assert operator(material_boundaries=True, lock_rotation=True) == {'FINISHED'}
        result = coordinates(mesh.uv_layers.active)
        assert result[0] != result[3]
    assert coordinates(mesh.uv_layers[0]) == source
    assert not any(edge.use_seam for edge in mesh.edges)


def two_islands():
    mesh = active_mesh([*SQUARE, (2, 0, 0), (3, 0, 0), (2, 1, 0)], [(0, 1, 2, 3), (4, 5, 6)])
    layer = mesh.uv_layers.new(name="Artist", do_init=False)
    points = [(x / 4, y / 4) for x, y, _ in SQUARE]
    points.extend([(1.5, 2), (2, 2.5), (1.5, 3)])
    for corner, point in zip(layer.uv, points, strict=True):
        corner.vector = point
    return mesh, points


def check_pin_dialog():
    mesh, _ = two_islands()
    mesh.uv_layers.active.data[1].pin_uv = True
    manager = SimpleNamespace(invoke_props_dialog=lambda operator, title: title)
    context = SimpleNamespace(active_object=bpy.context.active_object, window_manager=manager)
    operator = bpy.types.UV_OT_foil_unwrap
    for mode in ('OBJECT', 'EDIT'):
        bpy.ops.object.mode_set(mode=mode)
        assert operator.invoke(operator, context, None) == "This UV map has pins"
    bpy.ops.object.mode_set(mode='OBJECT')


def check_pins_and_rotation():
    mesh, source = two_islands()
    mesh.uv_layers.active.data[1].pin_uv = True
    for operator in (bpy.ops.uv.foil_unwrap, bpy.ops.uv.foil_pack):
        mesh.uv_layers.active_index = 0
        assert operator(lock_rotation=True) == {'FINISHED'}
        layer = mesh.uv_layers.active
        assert [i for i, point in enumerate(layer.data) if point.pin_uv] == [1]
        points = coordinates(layer)
        assert points[:4] == source[:4]
        assert all(0 <= axis <= 1 for point in points[4:] for axis in point)
    assert abs(points[4][0] - points[6][0]) < 1e-6
    assert points[4][1] < points[6][1]
    assert coordinates(mesh.uv_layers[0]) == source


def check_full_maps():
    mesh, source = two_islands()
    assert bpy.ops.uv.foil_pack(map_name="Artist") == {'FINISHED'}
    assert mesh.uv_layers.active.name == "Artist.001"
    for index in range(6):
        mesh.uv_layers.new(name=f"Detail {index}", do_init=False)
    mesh.uv_layers.active_index = 2
    before = [coordinates(layer) for layer in mesh.uv_layers]
    expect_error(bpy.ops.uv.foil_unwrap, "Update active")
    expect_error(lambda: bpy.ops.uv.foil_pack(output="ACTIVE"), "area")
    assert [coordinates(layer) for layer in mesh.uv_layers] == before
    assert bpy.ops.uv.foil_unwrap(output="ACTIVE") == {'FINISHED'}
    assert len(mesh.uv_layers) == 8 and mesh.uv_layers.active_index == 2
    assert coordinates(mesh.uv_layers[0]) == source and mesh.uv_layers[0].active_render
    for index, layer in enumerate(mesh.uv_layers):
        assert (coordinates(layer) != before[index]) == (index == 2)


def check_edit_selection():
    mesh, source = two_islands()
    mesh.uv_layers.active.data[2].pin_uv = True
    bpy.ops.object.mode_set(mode='EDIT')
    bpy.ops.mesh.select_all(action='DESELECT')
    expect_error(bpy.ops.uv.foil_unwrap, "Select at least one face")
    edit = bmesh.from_edit_mesh(mesh)
    edit.faces.ensure_lookup_table()
    edit.faces[1].select_set(True)
    bmesh.update_edit_mesh(mesh)
    for operator in (bpy.ops.uv.foil_unwrap, bpy.ops.uv.foil_pack, bpy.ops.uv.foil_optimize):
        mesh.uv_layers.active_index = 0
        assert operator(respect_pins=False) == {'FINISHED'}
        assert bpy.context.mode == 'EDIT_MESH'
        assert [face.select for face in edit.faces] == [False, True]
    mesh.uv_layers.active_index = 1
    assert bpy.ops.uv.foil_pack(output="ACTIVE") == {'FINISHED'}
    assert mesh.uv_layers.active_index == 1
    bpy.ops.object.mode_set(mode='OBJECT')
    assert coordinates(mesh.uv_layers[0]) == source and mesh.uv_layers[0].active_render
    assert len(mesh.uv_layers) == 4
    for index, layer in enumerate(mesh.uv_layers):
        assert layer.data[2].pin_uv
        assert coordinates(layer)[:4] == source[:4]
        if index in (1, 2):
            assert coordinates(layer)[4:] != source[4:]


def check_edit_first_map():
    mesh = active_mesh(SQUARE, [(0, 1, 2), (0, 2, 3)])
    bpy.ops.object.mode_set(mode='EDIT')
    bpy.ops.mesh.select_all(action='DESELECT')
    edit = bmesh.from_edit_mesh(mesh)
    edit.faces.ensure_lookup_table()
    edit.faces[0].select_set(True)
    bmesh.update_edit_mesh(mesh)
    expect_error(bpy.ops.uv.foil_unwrap, "whole mesh")
    assert not mesh.uv_layers
    assert bpy.ops.uv.foil_unwrap(selection_only=False) == {'FINISHED'}
    assert bpy.context.mode == 'EDIT_MESH'
    bpy.ops.object.mode_set(mode='OBJECT')
    assert len(set(coordinates(mesh.uv_layers.active))) == 4


install()
check_unwrap()
check_optimize()
check_quad()
check_unwrap_options()
check_material_boundaries()
check_pin_dialog()
check_pins_and_rotation()
check_full_maps()
check_edit_selection()
check_edit_first_map()
print("foil Blender extension checks passed")
