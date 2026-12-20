# SPDX-FileCopyrightText: 2026 CodePawl
# SPDX-License-Identifier: GPL-3.0-or-later

from contextlib import contextmanager, ExitStack
from dataclasses import dataclass
import json
from math import isfinite

import bmesh
import bpy

import codepawl_foil_native


@contextmanager
def _source_mesh(mesh, edit):
    if edit is None:
        yield mesh
        return
    # In Edit Mode the live loops are in BMesh. Read their current order and
    # Blender's triangulation without flushing changes or leaving Edit Mode.
    snapshot = bpy.data.meshes.new("foil source")
    try:
        edit.to_mesh(snapshot)
        yield snapshot
    finally:
        bpy.data.meshes.remove(snapshot)


SEAM_GROUPS = {
    "preferred_edges": "foil prefer",
    "protected_edges": "foil protect",
}


def _painted_edges(mesh, mesh_object):
    edges = {}
    for key, name in SEAM_GROUPS.items():
        group = mesh_object.vertex_groups.get(name)
        if group is None:
            continue
        painted = {
            vertex.index for vertex in mesh.vertices
            if any(weight.group == group.index and weight.weight >= 0.5 for weight in vertex.groups)
        }
        pairs = [tuple(edge.vertices) for edge in mesh.edges if all(v in painted for v in edge.vertices)]
        if pairs:
            edges[key] = pairs
    return edges


def _mesh_input(mesh, operator, selected_only, transform=None):
    if not mesh.polygons:
        raise ValueError("Select a mesh with faces")
    mesh.calc_loop_triangles()
    triangles = mesh.loop_triangles
    polygons = [triangle.polygon_index for triangle in triangles]
    selection = None
    if selected_only:
        selection = [int(mesh.polygons[index].select) for index in polygons]
        if not any(selection):
            raise ValueError("Select at least one face in Edit Mode")
        if all(selection):
            selection = None
    original = mesh.uv_layers.active
    pins = [False] * len(mesh.loops)
    if original is not None:
        original.data.foreach_get("pin_uv", pins)
    pinned = None
    if getattr(operator, 'respect_pins', False) and any(pins):
        pinned = [int(pins[loop]) for triangle in triangles for loop in triangle.loops]
    coordinates = []
    if operator.operation != "unwrap" or selection or pinned:
        if original is None:
            raise ValueError("Select a UV map or unwrap the whole mesh first")
        coordinates = [
            [tuple(original.uv[loop].vector) for loop in triangle.loops]
            for triangle in triangles
        ]
    data = {
        "positions": [
            tuple(transform @ vertex.co) if transform is not None else tuple(vertex.co)
            for vertex in mesh.vertices
        ],
        "faces": [tuple(triangle.vertices) for triangle in triangles],
        "face_groups": polygons,
        "forced_seams": [tuple(edge.vertices) for edge in mesh.edges if edge.use_seam],
        "corner_uvs": coordinates,
    }
    if pinned:
        data["pinned_corners"] = pinned
    if selection:
        data["selected_faces"] = selection
    if getattr(operator, 'material_boundaries', False):
        data["materials"] = [mesh.polygons[index].material_index for index in polygons]
    return data, pins


def _process(data, operator):
    return codepawl_foil_native.process(
        operator.operation,
        data["positions"],
        data["faces"],
        data["face_groups"],
        data["forced_seams"],
        data["corner_uvs"],
        getattr(operator, "margin_px", 4),
        getattr(operator, "resolution", 1024),
        pinned_corners=data.get("pinned_corners"),
        selected_faces=data.get("selected_faces"),
        materials=data.get("materials"),
        lock_rotation=getattr(operator, "lock_rotation", False),
        **operator._options(),
    )


def _tools(inputs, operator):
    for data in inputs:
        data["corner_uvs"] = [uv for triangle in data["corner_uvs"] for uv in triangle]
    request = dict(
        operation=operator.operation, meshes=inputs, weld_positions=False,
        margin_px=operator.margin_px, resolution=operator.resolution,
        lock_rotation=getattr(operator, "lock_rotation", False),
        **operator._options(),
    )
    response = codepawl_foil_native.tools(json.dumps(request, allow_nan=False, separators=(",", ":")))
    return json.loads(response)["meshes"]


def _triangle_uvs(result):
    uvs = result["uvs"]
    return ([uvs[index] for index in face] for face in result["face_uvs"])


def _loop_values(mesh, result):
    triangles = mesh.loop_triangles
    # A polygon loop can occur in several triangles but stores only one UV.
    corners = [None] * len(mesh.loops)
    for triangle, face in zip(triangles, result, strict=True):
        for loop, point in zip(triangle.loops, face, strict=True):
            if corners[loop] is not None and corners[loop] != point:
                raise ValueError(f"Triangulate face {triangle.polygon_index} to allow a split UV corner")
            corners[loop] = point
    if None in corners:
        raise ValueError("Repair degenerate faces and try again")
    values = [value for point in corners for value in point]
    if not all(isfinite(value) and abs(value) <= 3.4028234e38 for value in values):
        raise ValueError("Check the mesh for invalid coordinates")
    return values


def _set_edit_uvs(edit, layer, values, pins):
    # to_mesh emits loops in face order, independent of stale BMLoop indices.
    loops = (loop for face in edit.faces for loop in face.loops)
    for index, loop in enumerate(loops):
        point = loop[layer]
        point.uv = values[2 * index:2 * index + 2]
        if pins is not None:
            point.pin_uv = pins[index]


def _write_layer(mesh, edit, new_name, values, pins, backup):
    previous = mesh.uv_layers.active_index
    render = next((index for index, layer in enumerate(mesh.uv_layers) if layer.active_render), None)
    layers = mesh.uv_layers if edit is None else edit.loops.layers.uv
    if new_name is None:
        layer = layers.active
    elif edit is None:
        layer = layers.new(name=new_name, do_init=False)
    else:
        layer = layers.new(new_name)
    if layer is None:
        raise ValueError("Choose an active UV map or free a map slot")

    def write(points, flags=None):
        if edit is None:
            layer.uv.foreach_set("vector", points)
            if flags is not None and any(flags):
                layer.data.foreach_set("pin_uv", flags)
            mesh.update()
        else:
            _set_edit_uvs(edit, layer, points, flags)
            bmesh.update_edit_mesh(mesh, loop_triangles=False, destructive=False)

    try:
        write(values, pins if new_name else None)
        name = layer.name
        mesh.uv_layers.active_index = mesh.uv_layers.find(name)
        return name
    except Exception:
        if new_name:
            layers.remove(layer)
            if mesh.uv_layers:
                mesh.uv_layers.active_index = previous
        elif backup is not None:
            write(backup)
        raise
    finally:
        if render is not None:
            mesh.uv_layers[render].active_render = True


@dataclass
class _Target:
    mesh: bpy.types.Mesh
    edit: bmesh.types.BMesh | None
    previous: int
    backup: list | None
    pins: list
    values: list
    name: str = ""

    def restore(self):
        if self.backup is not None:
            _write_layer(self.mesh, self.edit, None, self.backup, None, None)
            return
        if self.edit is None:
            self.mesh.uv_layers.remove(self.mesh.uv_layers[self.name])
        else:
            layers = self.edit.loops.layers.uv
            layers.remove(layers[self.name])
            bmesh.update_edit_mesh(self.mesh, loop_triangles=False, destructive=False)
        if self.mesh.uv_layers:
            self.mesh.uv_layers.active_index = self.previous


def _targets(context, operator):
    if not getattr(operator, "shared_atlas", False):
        return [context.active_object]
    objects = context.objects_in_mode if context.mode == 'EDIT_MESH' else context.selected_objects
    meshes = [mesh_object for mesh_object in objects if mesh_object.type == 'MESH']
    if context.active_object not in meshes:
        raise ValueError("Select the active mesh to pack it with the other meshes")
    return sorted(meshes, key=lambda mesh_object: mesh_object.name)


def _meters(context, mesh_object):
    # Omit translation so distant objects retain their local edge precision.
    return mesh_object.matrix_world.to_3x3() * context.scene.unit_settings.scale_length


def _prepare(context, operator, new_name, stack):
    targets = []
    sources = []
    inputs = []
    use_tools = operator.operation in {"cleanup", "straighten"} or (
        operator.operation == "pack" and bool(operator._options())
    )
    for mesh_object in _targets(context, operator):
        mesh = mesh_object.data
        if not mesh.is_editable or mesh.users > 1:
            raise ValueError(f"Make {mesh_object.name} local and single user first")
        if new_name and len(mesh.uv_layers) >= 8:
            raise ValueError(f"Choose Update active or free a UV map slot on {mesh_object.name}")
        edit = bmesh.from_edit_mesh(mesh) if mesh.is_editmode else None
        source = stack.enter_context(_source_mesh(mesh, edit))
        sources.append(source)
        backup = None
        if not new_name:
            if source.uv_layers.active is None:
                raise ValueError("Choose New map to create the first UV map")
            backup = [0.0] * (2 * len(source.loops))
            source.uv_layers.active.uv.foreach_get("vector", backup)
        transform = _meters(context, mesh_object) if getattr(operator, "density", 0) else None
        data, pins = _mesh_input(source, operator, edit is not None and operator.selection_only, transform)
        if operator.operation == "unwrap" and operator.use_paint:
            painted = _painted_edges(source, mesh_object)
            data.update(painted)
            use_tools = bool(painted)
        inputs.append(data)
        targets.append(_Target(mesh, edit, mesh.uv_layers.active_index, backup, pins, []))

    if use_tools:
        for source, target, result in zip(sources, targets, _tools(inputs, operator), strict=True):
            target.values = _loop_values(source, _triangle_uvs(result))
        return targets, None
    result, charts = _process(inputs[0], operator)
    targets[0].values = _loop_values(sources[0], result)
    return targets, charts


def edit_maps(context, operator):
    new_name = None
    if operator.output == 'NEW':
        new_name = operator.map_name.strip() or f"foil {operator.operation}"
    with ExitStack() as snapshots:
        targets, charts = _prepare(context, operator, new_name, snapshots)
    # Validate every output before writing. Undo earlier writes if a later
    # Blender layer allocation fails, including in multi-object Edit Mode.
    with ExitStack() as rollback:
        for target in targets:
            target.name = _write_layer(
                target.mesh, target.edit, new_name, target.values, target.pins, target.backup,
            )
            rollback.callback(target.restore)
        rollback.pop_all()
    verb = "Created" if new_name else "Updated"
    if len(targets) > 1:
        return f"{verb} one atlas across {len(targets)} meshes"
    if charts is None:
        return f"{verb} {targets[0].name}"
    noun = "island" if charts == 1 else "islands"
    return f"{verb} {targets[0].name} ({charts} UV {noun} processed)"


def _select_faces(mesh, edit, indices):
    layer = edit.loops.layers.uv.active
    edit.select_history.clear()
    for elements in (edit.faces, edit.edges, edit.verts):
        for element in elements:
            element.select = False
    for index, face in enumerate(edit.faces):
        selected = index in indices and not face.hide
        if selected:
            face.select_set(True)
        if not hasattr(edit, "uv_select_sync_from_mesh"):
            for loop in face.loops:
                loop[layer].select = selected
                loop[layer].select_edge = selected
    if hasattr(edit, "uv_select_sync_from_mesh"):
        edit.uv_select_sync_from_mesh()
    bmesh.update_edit_mesh(mesh, loop_triangles=False, destructive=False)


ISSUE_FLAGS = {
    "FLIPPED": 1,
    "DEGENERATE": 2,
    "OVERLAP": 4,
    "TINY": 8,
    "GUTTER": 16,
    "STRETCH": 32,
}


def diagnose(context, operator):
    mesh_object = context.active_object
    mesh = mesh_object.data
    edit = bmesh.from_edit_mesh(mesh) if mesh.is_editmode else None
    with _source_mesh(mesh, edit) as source:
        data, _ = _mesh_input(source, operator, False, _meters(context, mesh_object))
        report = _tools([data], operator)[0]["diagnostics"]
    mask = ISSUE_FLAGS.get(operator.issue, 63)
    flagged = {
        polygon for polygon, metrics in zip(data["face_groups"], report["faces"], strict=True)
        if metrics["flags"] & mask
    }
    if operator.issue != "REPORT":
        if edit is None:
            raise ValueError("Enter Edit Mode to select faces")
        _select_faces(mesh, edit, flagged)
    return (
        f'{report["island_count"]} islands, {report["density"]:.1f} px/m, '
        f'{len(flagged)} flagged faces, {report["overlap_pairs"]} overlaps, '
        f'{report["close_pairs"]} close pairs'
    )
