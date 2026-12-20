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
    assert bpy.types.IMAGE_PT_foil.bl_category == "foil"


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
        context.mode = bpy.context.mode
        context.area = SimpleNamespace(type='VIEW_3D')
        assert operator.invoke(operator, context, None) == "This UV map has pins"
    context.area.type = 'IMAGE_EDITOR'
    settings = SimpleNamespace(use_uv_select_sync=False)
    context.scene = SimpleNamespace(tool_settings=settings)
    assert operator.invoke(operator, context, None) == "Edit mesh face selection"
    settings.use_uv_select_sync = True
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


def add_map(mesh, points):
    layer = mesh.uv_layers.new(name="Artist", do_init=False)
    for corner, point in zip(layer.uv, points, strict=True):
        corner.vector = point
    return coordinates(layer)


def check_diagnostics():
    mesh = active_mesh([*SQUARE, (2, 0, 0), (3, 0, 0), (2, 1, 0)], [(0, 1, 2, 3), (4, 5, 6)])
    expect_error(bpy.ops.uv.foil_diagnose, "unwrap")
    source = add_map(mesh, [(0, 0), (0.4, 0), (0.4, 0.4), (0, 0.4), (0, 0), (0, 0.1), (0.4, 0)])
    mesh.uv_layers.active.data[1].pin_uv = True
    assert bpy.ops.uv.foil_diagnose() == {'FINISHED'}
    bpy.ops.object.mode_set(mode='EDIT')
    bpy.ops.mesh.select_all(action='SELECT')
    edit = bmesh.from_edit_mesh(mesh)
    for issue, expected in (
        ("FLIPPED", [False, True]), ("REPORT", [False, True]),
        ("OVERLAP", [True, True]), ("STRETCH", [False, True]),
        ("TINY", [False, False]), ("ALL", [True, True]),
    ):
        assert bpy.ops.uv.foil_diagnose(issue=issue) == {'FINISHED'}
        assert [face.select for face in edit.faces] == expected, issue
    bpy.ops.object.mode_set(mode='OBJECT')
    assert len(mesh.uv_layers) == 1 and not mesh.color_attributes
    assert coordinates(mesh.uv_layers.active) == source and mesh.uv_layers.active.data[1].pin_uv


def check_seam_weights():
    mesh = active_mesh(SQUARE, [(0, 1, 2), (0, 2, 3)])
    groups = bpy.context.active_object.vertex_groups
    assert bpy.ops.uv.foil_seam_group(group="protected_edges") == {'FINISHED'}
    assert groups.active.name == "foil protect"
    groups.active.add([0, 2], 0.5, 'REPLACE')
    assert bpy.ops.uv.foil_unwrap() == {'FINISHED'}
    source = coordinates(mesh.uv_layers.active)
    assert source[0] == source[3] and source[2] == source[4]
    assert bpy.ops.uv.foil_seam_group(group="preferred_edges") == {'FINISHED'}
    assert groups.active.name == "foil prefer"
    groups.active.add([0, 2], 1, 'REPLACE')
    bpy.ops.object.mode_set(mode='EDIT')
    bpy.ops.mesh.select_all(action='SELECT')
    expect_error(bpy.ops.uv.foil_unwrap, "protected")
    assert bpy.ops.uv.foil_unwrap(use_paint=False) == {'FINISHED'}
    bpy.ops.object.mode_set(mode='OBJECT')
    assert len(mesh.uv_layers) == 2 and coordinates(mesh.uv_layers[0]) == source
    assert not any(edge.use_seam for edge in mesh.edges)
    groups["foil protect"].remove([0, 2])
    assert bpy.ops.uv.foil_unwrap() == {'FINISHED'}


def check_clean_and_straighten():
    mesh = active_mesh(SQUARE, [(0, 1, 2), (0, 2, 3)])
    original = add_map(mesh, [(0, 0), (0.4, 0), (0.4, 0.4), (0.5, 0), (0.9, 0.4), (0.5, 0.4)])
    assert bpy.ops.uv.foil_cleanup(max_faces=2) == {'FINISHED'}
    clean = coordinates(mesh.uv_layers.active)
    assert clean[0] == clean[3] and clean[2] == clean[4]
    assert coordinates(mesh.uv_layers[0]) == original
    mesh = active_mesh(
        [(0, 0, 0), (1, 0, 0), (2, 0, 0), (0, 1, 0), (1, 1, 0), (2, 1, 0)],
        [(0, 1, 4, 3), (1, 2, 5, 4)],
    )
    original = add_map(mesh, [(0, 0), (1, 0), (1.2, 1), (0.2, 1), (1, 0), (2, 0), (2.2, 1), (1.2, 1)])
    bpy.ops.object.mode_set(mode='EDIT')
    bpy.ops.mesh.select_all(action='SELECT')
    assert bpy.ops.uv.foil_straighten() == {'FINISHED'}
    assert bpy.context.mode == 'EDIT_MESH'
    bpy.ops.object.mode_set(mode='OBJECT')
    assert coordinates(mesh.uv_layers[0]) == original
    points = coordinates(mesh.uv_layers.active)
    assert points[1] == points[4] and points[2] == points[7]
    for start in (0, 4):
        a, b, _, d = points[start:start + 4]
        assert abs(sum((b[i] - a[i]) * (d[i] - a[i]) for i in range(2))) < 1e-6


def check_atlas_rollback(meshes, originals):
    from unittest.mock import patch

    adapter = sys.modules[bpy.types.UV_OT_foil_pack.__module__ + ".mesh"]
    write = adapter._write_layer
    for output in ("NEW", "ACTIVE"):
        writes = []

        def fail_second(mesh, *args):
            writes.append(mesh)
            if len(writes) == 2:
                raise RuntimeError("Simulated second write failure")
            return write(mesh, *args)

        with patch.object(adapter, "_write_layer", fail_second):
            expect_error(lambda: bpy.ops.uv.foil_pack(shared_atlas=True, output=output), "second write")
        assert len(writes) >= 2
        for mesh, original in zip(meshes, originals, strict=True):
            assert len(mesh.uv_layers) == 1 and mesh.uv_layers.active.name == "Artist"
            assert coordinates(mesh.uv_layers.active) == original and mesh.uv_layers.active.active_render


def check_shared_atlas():
    meshes = []
    objects = []
    originals = []
    for size in (2, 1):
        mesh = active_mesh(SQUARE, [(0, 1, 2, 3)])
        mesh_object = bpy.context.active_object
        mesh_object.scale = (size, size, size)
        objects.append(mesh_object)
        meshes.append(mesh)
        originals.append(add_map(mesh, [point[:2] for point in SQUARE]))
    objects[0].select_set(True)
    bpy.context.view_layer.update()
    check_atlas_rollback(meshes, originals)
    units = bpy.context.scene.unit_settings
    old_scale = units.scale_length
    try:
        units.scale_length = 0.5
        expect_error(lambda: bpy.ops.uv.foil_pack(shared_atlas=True, tile_start=1999, tile_count=2), "UDIM")
        assert all(len(mesh.uv_layers) == 1 for mesh in meshes)
        assert bpy.ops.uv.foil_pack(
            shared_atlas=True, density=768, tile_start=1010, tile_count=2, resolution=1024, lock_rotation=True,
        ) == {'FINISHED'}
        occupied = set()
        for mesh, original, span in zip(meshes, originals, [0.75, 0.375], strict=True):
            assert coordinates(mesh.uv_layers[0]) == original and mesh.uv_layers[0].active_render
            points = coordinates(mesh.uv_layers.active)
            tiles = {(int(u), int(v)) for u, v in points}
            assert len(tiles) == 1
            occupied.update(tiles)
            assert abs(max(u for u, _ in points) - min(u for u, _ in points) - span) < 1e-5
        assert occupied == {(9, 0), (0, 1)}
        bpy.ops.object.mode_set(mode='EDIT')
        bpy.ops.mesh.select_all(action='SELECT')
        assert bpy.ops.uv.foil_pack(shared_atlas=True, output="ACTIVE", lock_rotation=True) == {'FINISHED'}
        assert bpy.context.mode == 'EDIT_MESH'
        bpy.ops.object.mode_set(mode='OBJECT')
        boxes = []
        for mesh in meshes:
            assert len(mesh.uv_layers) == 2
            points = coordinates(mesh.uv_layers.active)
            assert all(0 <= axis <= 1 for point in points for axis in point)
            boxes.append([(min(axis), max(axis)) for axis in zip(*points)])
        assert any(a[1] < b[0] or b[1] < a[0] for a, b in zip(*boxes))
    finally:
        units.scale_length = old_scale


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
check_diagnostics()
check_seam_weights()
check_clean_and_straighten()
check_shared_atlas()
print("foil Blender extension checks passed")
