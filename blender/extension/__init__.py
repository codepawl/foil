# SPDX-FileCopyrightText: 2026 CodePawl
# SPDX-License-Identifier: GPL-3.0-or-later

from math import isfinite

import bpy
from bpy.props import EnumProperty, IntProperty

import codepawl_foil_native


def _corners(mesh, operation, margin, resolution, **options):
    if not mesh.polygons:
        raise ValueError("Select a mesh with faces")
    if len(mesh.uv_layers) >= 8:
        raise ValueError("Free a UV map slot before using foil")
    mesh.calc_loop_triangles()
    triangles = mesh.loop_triangles
    original = mesh.uv_layers.active
    coordinates = []
    if operation != "unwrap":
        if original is None:
            raise ValueError("Select a UV map or unwrap the mesh first")
        coordinates = [
            [tuple(original.uv[loop].vector) for loop in triangle.loops]
            for triangle in triangles
        ]
    result, charts = codepawl_foil_native.process(
        operation,
        [tuple(vertex.co) for vertex in mesh.vertices],
        [tuple(triangle.vertices) for triangle in triangles],
        [triangle.polygon_index for triangle in triangles],
        [tuple(edge.vertices) for edge in mesh.edges if edge.use_seam],
        coordinates,
        margin,
        resolution,
        **options,
    )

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
    return values, charts


def _write_layer(mesh, values):
    previous = mesh.uv_layers.active_index
    render = next((index for index, layer in enumerate(mesh.uv_layers) if layer.active_render), None)
    layer = mesh.uv_layers.new(name="foil", do_init=False)
    if layer is None:
        raise ValueError("Free a UV map slot before using foil")
    try:
        layer.uv.foreach_set("vector", values)
        mesh.uv_layers.active_index = len(mesh.uv_layers) - 1
        if render is not None:
            mesh.uv_layers[render].active_render = True
        mesh.update()
        return layer.name
    except Exception:
        mesh.uv_layers.remove(layer)
        if mesh.uv_layers:
            mesh.uv_layers.active_index = previous
        raise


class _FoilOperation:
    bl_options = {'REGISTER', 'UNDO'}

    @classmethod
    def poll(cls, context):
        active_object = context.active_object
        if not active_object or active_object.type != 'MESH' or context.mode != 'OBJECT':
            cls.poll_message_set("Select a mesh in Object Mode")
            return False
        if not active_object.data.is_editable or active_object.data.users > 1:
            cls.poll_message_set("Make the mesh local and single user first")
            return False
        return True

    def _options(self):
        return {}

    def execute(self, context):
        mesh = context.active_object.data
        try:
            values, charts = _corners(
                mesh, self.operation, getattr(self, "margin_px", 4), getattr(self, "resolution", 1024),
                **self._options(),
            )
            layer = _write_layer(mesh, values)
        except (ValueError, RuntimeError, OverflowError) as error:
            self.report({'ERROR'}, str(error))
            return {'CANCELLED'}
        noun = "island" if charts == 1 else "islands"
        self.report({'INFO'}, f"Created {layer} with {charts} UV {noun}")
        return {'FINISHED'}


class _PackedOperation(_FoilOperation):
    margin_px: IntProperty(name="Margin (px)", default=4, min=1, max=64)
    resolution: IntProperty(name="Texture size (px)", default=1024, min=64, max=16384)


class UV_OT_foil_unwrap(_PackedOperation, bpy.types.Operator):
    bl_idname = "uv.foil_unwrap"
    bl_label = "Unwrap with foil"
    bl_description = "Unwrap the active mesh into a new UV map using marked seams"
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
        description="Mirror the unwrap across the center of the bounding box and pack both halves separately",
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
    bl_description = "Pack the active UV map into a new map with the same cuts"
    operation = "pack"


class UV_OT_foil_optimize(_FoilOperation, bpy.types.Operator):
    bl_idname = "uv.foil_optimize"
    bl_label = "Optimize UVs with foil"
    bl_description = "Reduce area distortion in a new UV map while keeping island outlines fixed"
    operation = "optimize"


class VIEW3D_MT_foil(bpy.types.Menu):
    bl_label = "foil"

    def draw(self, context):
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


def unregister():
    bpy.types.VIEW3D_MT_object.remove(_menu)
    for item in reversed(_CLASSES):
        bpy.utils.unregister_class(item)
