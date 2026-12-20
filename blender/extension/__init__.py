# SPDX-FileCopyrightText: 2026 CodePawl
# SPDX-License-Identifier: GPL-3.0-or-later

from contextlib import contextmanager
from math import isfinite

import bmesh
import bpy
from bpy.props import BoolProperty, EnumProperty, IntProperty, StringProperty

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


def _corners(mesh, operator, selected_only):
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
    if operator.respect_pins and any(pins):
        pinned = [int(pins[loop]) for triangle in triangles for loop in triangle.loops]
    coordinates = []
    if operator.operation != "unwrap" or selection or pinned:
        if original is None:
            raise ValueError("Select a UV map or unwrap the whole mesh first")
        coordinates = [
            [tuple(original.uv[loop].vector) for loop in triangle.loops]
            for triangle in triangles
        ]
    materials = None
    if operator.material_boundaries:
        materials = [mesh.polygons[index].material_index for index in polygons]
    result, charts = codepawl_foil_native.process(
        operator.operation,
        [tuple(vertex.co) for vertex in mesh.vertices],
        [tuple(triangle.vertices) for triangle in triangles],
        polygons,
        [tuple(edge.vertices) for edge in mesh.edges if edge.use_seam],
        coordinates,
        getattr(operator, "margin_px", 4),
        getattr(operator, "resolution", 1024),
        pinned_corners=pinned,
        selected_faces=selection,
        materials=materials,
        lock_rotation=getattr(operator, "lock_rotation", False),
        **operator._options(),
    )
    return _loop_values(mesh, result), pins, charts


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
        else:
            write(backup)
        raise
    finally:
        if render is not None:
            mesh.uv_layers[render].active_render = True


class _FoilOperation:
    bl_options = {'REGISTER', 'UNDO'}

    output: EnumProperty(
        name="Output",
        items=[
            ('NEW', "New map", "Keep the original and select the new UV map"),
            ('ACTIVE', "Update active", "Replace coordinates on the source UV map, even if used for rendering"),
        ],
        default='NEW',
        options={'SKIP_SAVE'},
    )
    map_name: StringProperty(
        name="Map name", description="Leave blank to name the map after the operation", options={'SKIP_SAVE'},
    )
    selection_only: BoolProperty(
        name="Selection only", description="Edit only selected mesh faces on the active object",
        default=True, options={'SKIP_SAVE'},
    )
    respect_pins: BoolProperty(
        name="Respect pins",
        description="Keep pinned faces on unwrap, pinned islands on pack and pinned UVs on optimize",
        default=True, options={'SKIP_SAVE'},
    )
    material_boundaries: BoolProperty(
        name="Material boundaries", description="Treat edges between material slots as cuts",
    )

    @classmethod
    def poll(cls, context):
        active_object = context.active_object
        if not active_object or active_object.type != 'MESH' or context.mode not in {'OBJECT', 'EDIT_MESH'}:
            cls.poll_message_set("Select a mesh in Object Mode or Edit Mode")
            return False
        if not active_object.data.is_editable or active_object.data.users > 1:
            cls.poll_message_set("Make the mesh local and single user first")
            return False
        return True

    def invoke(self, context, event):
        mesh = context.active_object.data
        if len(mesh.uv_layers) >= 8:
            return context.window_manager.invoke_props_dialog(self, title="All UV map slots are in use")
        # A pinned island can fill the tile. Let the artist adjust the settings
        # before packing, since F9 is unavailable after a cancelled operation.
        if self.operation != "optimize" and mesh.uv_layers.active is not None:
            if mesh.is_editmode:
                edit = bmesh.from_edit_mesh(mesh)
                layer = edit.loops.layers.uv.active
                pinned = layer and any(loop[layer].pin_uv for face in edit.faces for loop in face.loops)
            else:
                flags = [False] * len(mesh.loops)
                mesh.uv_layers.active.data.foreach_get("pin_uv", flags)
                pinned = any(flags)
            if pinned:
                return context.window_manager.invoke_props_dialog(self, title="This UV map has pins")
        return self.execute(context)

    def draw(self, context):
        layout = self.layout
        layout.use_property_split = True
        layout.use_property_decorate = False
        layout.prop(self, "output")
        if self.output == 'NEW':
            layout.prop(self, "map_name", placeholder=f"foil {self.operation}")
        if context.mode == 'EDIT_MESH':
            layout.prop(self, "selection_only")
        layout.prop(self, "respect_pins")
        layout.prop(self, "material_boundaries")
        if self.operation == "unwrap":
            layout.prop(self, "preset")
            layout.prop(self, "front")
            layout.prop(self, "symmetry")
        if self.operation != "optimize":
            layout.prop(self, "lock_rotation")
            layout.prop(self, "margin_px")
            layout.prop(self, "resolution")

    def _options(self):
        return {}

    def execute(self, context):
        mesh = context.active_object.data
        edit = bmesh.from_edit_mesh(mesh) if mesh.is_editmode else None
        new_name = None
        backup = None
        try:
            if self.output == 'NEW':
                if len(mesh.uv_layers) >= 8:
                    raise ValueError("Choose Update active or free a UV map slot")
                new_name = self.map_name.strip() or f"foil {self.operation}"
            with _source_mesh(mesh, edit) as source:
                if not new_name:
                    if source.uv_layers.active is None:
                        raise ValueError("Choose New map to create the first UV map")
                    backup = [0.0] * (2 * len(source.loops))
                    source.uv_layers.active.uv.foreach_get("vector", backup)
                values, pins, charts = _corners(source, self, edit is not None and self.selection_only)
            layer = _write_layer(mesh, edit, new_name, values, pins, backup)
        except (ValueError, RuntimeError, OverflowError) as error:
            self.report({'ERROR'}, str(error))
            return {'CANCELLED'}
        noun = "island" if charts == 1 else "islands"
        verb = "Created" if new_name else "Updated"
        self.report({'INFO'}, f"{verb} {layer} ({charts} UV {noun} processed)")
        return {'FINISHED'}


class _PackedOperation(_FoilOperation):
    lock_rotation: BoolProperty(
        name="Lock rotation", description="Keep island orientation when fitting islands into the tile",
    )
    margin_px: IntProperty(name="Margin (px)", default=4, min=1, max=64)
    resolution: IntProperty(name="Texture size (px)", default=1024, min=64, max=16384)


class UV_OT_foil_unwrap(_PackedOperation, bpy.types.Operator):
    bl_idname = "uv.foil_unwrap"
    bl_label = "Unwrap with foil"
    bl_description = "Unwrap the active mesh using marked seams"
    operation = "unwrap"

    preset: EnumProperty(
        name="Preset",
        items=[
            ("balanced", "Balanced", "Use the original foil settings"),
            ("fewer-islands", "Fewer islands", "Join small islands where the surface allows it"),
            ("low-stretch", "Low stretch", "Limit stretch even if the mesh needs more cuts"),
            ("compact", "Compact", "Fit more of the UV map into the tile"),
        ],
        default="balanced",
    )
    front: EnumProperty(
        name="Front",
        description="Favor cuts away from the front of the model in local coordinates",
        items=[
            ("auto", "Auto", "Use surface visibility without a preferred direction"),
            *((axis.lower(), axis, f"The front faces local {axis}") for axis in ("X", "-X", "Y", "-Y", "Z", "-Z")),
        ],
        default="auto",
    )
    symmetry: EnumProperty(
        name="Symmetry",
        description="Mirror the unwrap across the center of the bounding box and pack matching islands together",
        items=[
            ("off", "Off", "Unwrap the whole mesh"),
            *((axis.lower(), axis, f"Match both halves along local {axis}") for axis in "XYZ"),
        ],
        default="off",
    )

    def _options(self):
        return {"preset": self.preset, "symmetry": self.symmetry, "front": self.front}


class UV_OT_foil_pack(_PackedOperation, bpy.types.Operator):
    bl_idname = "uv.foil_pack"
    bl_label = "Pack islands with foil"
    bl_description = "Pack the active UV map with the same cuts"
    operation = "pack"


class UV_OT_foil_optimize(_FoilOperation, bpy.types.Operator):
    bl_idname = "uv.foil_optimize"
    bl_label = "Optimize UVs with foil"
    bl_description = "Reduce area distortion while keeping island outlines fixed"
    operation = "optimize"


class VIEW3D_MT_foil(bpy.types.Menu):
    bl_label = "foil"

    def draw(self, context):
        self.layout.operator_context = 'INVOKE_DEFAULT'
        self.layout.operator("uv.foil_unwrap")
        self.layout.operator("uv.foil_pack")
        self.layout.operator("uv.foil_optimize")


def _menu(self, context):
    self.layout.menu("VIEW3D_MT_foil")


_CLASSES = (UV_OT_foil_unwrap, UV_OT_foil_pack, UV_OT_foil_optimize, VIEW3D_MT_foil)


def register():
    for item in _CLASSES:
        bpy.utils.register_class(item)
    bpy.types.VIEW3D_MT_object.append(_menu)
    bpy.types.VIEW3D_MT_uv_map.append(_menu)


def unregister():
    bpy.types.VIEW3D_MT_uv_map.remove(_menu)
    bpy.types.VIEW3D_MT_object.remove(_menu)
    for item in reversed(_CLASSES):
        bpy.utils.unregister_class(item)
