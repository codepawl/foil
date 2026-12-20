# SPDX-FileCopyrightText: 2026 CodePawl
# SPDX-License-Identifier: GPL-3.0-or-later

import bmesh
import bpy
from bpy.props import BoolProperty, EnumProperty, FloatProperty, IntProperty, StringProperty

from .mesh import SEAM_GROUPS, diagnose, edit_maps


class _MeshOperator:
    bl_options = {'REGISTER', 'UNDO'}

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


class _FoilOperation(_MeshOperator):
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
        name="Selected mesh faces only", description="Edit only selected mesh faces in Edit Mode",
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

    def invoke(self, context, event):
        mesh = context.active_object.data
        if getattr(self, "shared_atlas", False):
            return context.window_manager.invoke_props_dialog(self, title="Pack selected meshes")
        if (
            context.mode == 'EDIT_MESH' and context.area and context.area.type == 'IMAGE_EDITOR'
            and not context.scene.tool_settings.use_uv_select_sync
        ):
            return context.window_manager.invoke_props_dialog(self, title="Edit mesh face selection")
        if len(mesh.uv_layers) >= 8:
            return context.window_manager.invoke_props_dialog(self, title="All UV map slots are in use")
        if self.operation == "unwrap" and any(
            name in context.active_object.vertex_groups for name in SEAM_GROUPS.values()
        ):
            return context.window_manager.invoke_props_dialog(self, title="Unwrap with seam weights")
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
            if self.selection_only and not context.scene.tool_settings.use_uv_select_sync:
                layout.label(text="Uses the 3D Viewport selection", icon='INFO')
        layout.prop(self, "respect_pins")
        layout.prop(self, "material_boundaries")
        if self.operation == "unwrap":
            layout.prop(self, "preset")
            layout.prop(self, "front")
            layout.prop(self, "symmetry")
            layout.prop(self, "use_paint")
        if self.operation == "cleanup":
            layout.prop(self, "max_faces")
        if self.operation == "pack":
            layout.prop(self, "shared_atlas")
            layout.prop(self, "density")
            layout.prop(self, "tile_start")
            layout.prop(self, "tile_count")
        if self.operation != "optimize":
            if self.operation != "straighten":
                layout.prop(self, "lock_rotation")
            layout.prop(self, "margin_px")
            layout.prop(self, "resolution")

    def _options(self):
        return {}

    def execute(self, context):
        try:
            result = edit_maps(context, self)
        except (ValueError, RuntimeError, OverflowError) as error:
            self.report({'ERROR'}, str(error))
            return {'CANCELLED'}
        self.report({'INFO'}, result)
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

    use_paint: BoolProperty(
        name="Use seam weights", default=True,
        description="Read the foil prefer and foil protect vertex groups when choosing cuts",
    )
    preset: EnumProperty(
        name="Preset",
        items=[
            ("balanced", "Balanced", "Join tiny islands when the packed UVs pass quality checks"),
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

    shared_atlas: BoolProperty(
        name="Pack selected meshes", options={'SKIP_SAVE'},
        description="Pack the active UV maps of selected meshes into one atlas",
    )
    density: FloatProperty(
        name="Density (px/m)", default=0, min=0, options={'SKIP_SAVE'},
        description="Use world scale and scene units for pixels per meter. Set zero to fit automatically",
    )
    tile_start: IntProperty(name="First UDIM", default=1001, min=1001, max=1999, options={'SKIP_SAVE'})
    tile_count: IntProperty(name="Tile count", default=1, min=1, max=100, options={'SKIP_SAVE'})

    def _options(self):
        if not (self.shared_atlas or self.density or self.tile_start != 1001 or self.tile_count != 1):
            return {}
        return {"density": self.density, "tile_start": self.tile_start, "tile_count": self.tile_count}


class UV_OT_foil_optimize(_FoilOperation, bpy.types.Operator):
    bl_idname = "uv.foil_optimize"
    bl_label = "Optimize UVs with foil"
    bl_description = "Reduce area distortion while keeping island outlines fixed"
    operation = "optimize"


class UV_OT_foil_cleanup(_PackedOperation, bpy.types.Operator):
    bl_idname = "uv.foil_cleanup"
    bl_label = "Clean up islands with foil"
    bl_description = "Join small islands where the surface allows it and pack the result"
    operation = "cleanup"

    max_faces: IntProperty(name="Max triangles", default=12, min=1, max=128)

    def _options(self):
        return {"max_faces": self.max_faces}


class UV_OT_foil_straighten(_PackedOperation, bpy.types.Operator):
    bl_idname = "uv.foil_straighten"
    bl_label = "Straighten quad strips with foil"
    bl_description = "Straighten a strip of quads in the active map and pack the result"
    operation = "straighten"


class UV_OT_foil_diagnose(_MeshOperator, bpy.types.Operator):
    bl_idname = "uv.foil_diagnose"
    bl_label = "Check UVs with foil"
    bl_description = "Measure the active UV map and optionally select problem faces in Edit Mode"
    operation = "diagnose"

    issue: EnumProperty(
        name="Select faces",
        items=[
            ("REPORT", "Report only", "Keep the current selection"),
            ("ALL", "All issues", "Select faces with any issue"),
            ("FLIPPED", "Flipped", "Select faces with reversed UV winding"),
            ("DEGENERATE", "Degenerate", "Select faces with zero area in UV or 3D space"),
            ("OVERLAP", "Overlap", "Select faces that share texture area"),
            ("TINY", "Tiny islands", "Select islands below the pixel area limit"),
            ("GUTTER", "Narrow gaps", "Select islands closer than the margin"),
            ("STRETCH", "High stretch", "Select faces above the stretch ratio"),
        ],
        default="REPORT", options={'SKIP_SAVE'},
    )
    resolution: IntProperty(name="Texture size (px)", default=1024, min=64, max=16384)
    margin_px: IntProperty(name="Margin (px)", default=4, min=1, max=64)
    tiny_px: FloatProperty(name="Tiny area (px²)", default=16, min=0)
    stretch_limit: FloatProperty(name="Stretch ratio", default=1.5, min=1)

    def _options(self):
        return {"tiny_px": self.tiny_px, "stretch_limit": self.stretch_limit}

    def invoke(self, context, event):
        return context.window_manager.invoke_props_dialog(self)

    def draw(self, context):
        layout = self.layout
        if context.mode == 'EDIT_MESH':
            layout.prop(self, "issue")
        for prop in ("resolution", "margin_px", "tiny_px", "stretch_limit"):
            layout.prop(self, prop)

    def execute(self, context):
        try:
            result = diagnose(context, self)
        except (ValueError, RuntimeError, OverflowError) as error:
            self.report({'ERROR'}, str(error))
            return {'CANCELLED'}
        self.report({'INFO'}, result)
        return {'FINISHED'}


class UV_OT_foil_seam_group(_MeshOperator, bpy.types.Operator):
    bl_idname = "uv.foil_seam_group"
    bl_label = "Choose foil seam weights"
    bl_description = "Activate a vertex group for Weight Paint. Paint both endpoints with at least 0.5"

    group: EnumProperty(
        name="Seam weights",
        items=[
            ("preferred_edges", "Prefer cuts", "Favor cuts along painted edges"),
            ("protected_edges", "Protect edges", "Keep painted edges together"),
        ],
    )

    def execute(self, context):
        groups = context.active_object.vertex_groups
        name = SEAM_GROUPS[self.group]
        group = groups.get(name) or groups.new(name=name)
        groups.active_index = group.index
        self.report({'INFO'}, f"Paint {name} in Weight Paint mode or assign vertices in Edit Mode")
        return {'FINISHED'}


def _actions(layout, panel=False):
    layout.operator_context = 'INVOKE_DEFAULT'
    for operator, label in (
        (UV_OT_foil_unwrap, "Unwrap"),
        (UV_OT_foil_pack, "Pack islands"),
        (UV_OT_foil_optimize, "Optimize UVs"),
        (UV_OT_foil_cleanup, "Clean up islands"),
        (UV_OT_foil_straighten, "Straighten quad strips"),
        (UV_OT_foil_diagnose, "Check UVs"),
    ):
        layout.operator(operator.bl_idname, text=label if panel else operator.bl_label)
        if operator is UV_OT_foil_pack:
            layout.operator(operator.bl_idname, text="Pack selected meshes").shared_atlas = True


class VIEW3D_MT_foil(bpy.types.Menu):
    bl_label = "foil"

    def draw(self, context):
        _actions(self.layout)
        self.layout.operator_menu_enum("uv.foil_seam_group", "group", text="Seam weights")


class IMAGE_PT_foil(bpy.types.Panel):
    bl_label = "foil"
    bl_space_type = 'IMAGE_EDITOR'
    bl_region_type = 'UI'
    bl_category = "foil"

    @classmethod
    def poll(cls, context):
        return context.space_data.mode == 'UV'

    def draw(self, context):
        layout = self.layout
        if context.mode == 'EDIT_MESH' and not context.scene.tool_settings.use_uv_select_sync:
            layout.label(text="Uses selected mesh faces", icon='INFO')
            layout.prop(context.scene.tool_settings, "use_uv_select_sync", text="Sync UV selection")
        _actions(layout.column(align=True), panel=True)
        editor = context.space_data
        if not editor.overlay.show_overlays:
            layout.prop(editor.overlay, "show_overlays", text="Show overlays")
        overlay = layout.column()
        overlay.active = editor.overlay.show_overlays
        overlay.prop(editor.uv_editor, "show_stretch", text="Stretch heatmap")
        if editor.uv_editor.show_stretch:
            overlay.prop(editor.uv_editor, "display_stretch_type", text="")
        layout.label(text="Seam weights")
        groups = layout.column(align=True)
        groups.operator("uv.foil_seam_group", text="Prefer cuts").group = "preferred_edges"
        groups.operator("uv.foil_seam_group", text="Protect edges").group = "protected_edges"


def _menu(self, context):
    self.layout.menu("VIEW3D_MT_foil")


_CLASSES = (
    UV_OT_foil_unwrap, UV_OT_foil_pack, UV_OT_foil_optimize,
    UV_OT_foil_cleanup, UV_OT_foil_straighten, UV_OT_foil_diagnose,
    UV_OT_foil_seam_group, VIEW3D_MT_foil, IMAGE_PT_foil,
)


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
