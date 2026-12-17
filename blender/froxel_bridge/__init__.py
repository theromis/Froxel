# SPDX-License-Identifier: MIT
"""Blender client for a Froxel bridge session."""

bl_info = {
    "name": "Froxel Bridge",
    "author": "Froxel contributors",
    "version": (0, 7, 0),
    "blender": (4, 2, 0),
    "location": "View3D > Sidebar > Froxel",
    "description": "Import a live Froxel model and bake it into the scene",
    "category": "Import-Export",
}

import json
import time

import bpy
from bpy.props import (
    BoolProperty,
    CollectionProperty,
    EnumProperty,
    FloatProperty,
    FloatVectorProperty,
    IntProperty,
    StringProperty,
)

from . import protocol

_suspend = False
_client = None

# floats, vec2s and vec3s are edited as JSON text: [1, 2] or [[0, 0], [4, 2]].
LISTS = ("floats", "vec2s", "vec3s")
# How often a refresh on save asks Froxel whether the document was saved.
STATUS_EVERY = 1.0


def _tag(self, context):
    if _suspend or _client is None:
        return
    clamp(self)
    _client.touched.add(self.socket_id)
    _client.mark()


def clamp(item):
    """Keep a number inside the script's range; Froxel rejects values outside it."""
    global _suspend
    field = {"float": "number", "int": "integer"}.get(item.kind)
    if field is None:
        return
    value = getattr(item, field)
    bounded = min(max(value, item.low), item.high)
    if item.kind == "int":
        bounded = int(bounded)
    if bounded != value:
        _suspend = True
        try:
            setattr(item, field, bounded)
        finally:
            _suspend = False


class FroxelParam(bpy.types.PropertyGroup):
    socket_id: StringProperty()
    kind: StringProperty()
    label: StringProperty()
    number: FloatProperty(update=_tag)
    integer: IntProperty(update=_tag)
    flag: BoolProperty(update=_tag)
    color: FloatVectorProperty(subtype="COLOR", size=3, min=0.0, max=1.0, update=_tag)
    text: StringProperty(update=_tag)
    low: FloatProperty()
    high: FloatProperty()


class Client:
    def __init__(self):
        self.sock = None
        self.session = None
        self.frames = protocol.Frames()
        self.out = b""
        self.revision = 0
        self.wanted = -1
        self.dirty = False
        self.due = 0.0
        self.scene = None
        self.status = "Disconnected"
        self.running = False
        self.reset_refresh()

    def reset_refresh(self):
        # Parameter ids edited here since the last refresh on save.
        self.touched = set()
        self.saves_seen = -1
        # The status request in flight: -1 for none, -2 when the server has no status.
        self.status_pending = -1
        self.status_due = 0.0
        self.refresh_id = -1
        self.export_id = -1
        self.conflicts = []

    def connect(self, path):
        self.close()
        with open(path, encoding="utf-8") as handle:
            self.session = protocol.load_session(handle.read())
        import socket

        sock = socket.socket()
        sock.connect(("127.0.0.1", self.session["port"]))
        sock.setblocking(False)
        self.sock = sock
        self.frames = protocol.Frames()
        self.out = b""
        self.revision = 0
        self.wanted = -1
        self.dirty = False
        self.running = True
        self.reset_refresh()
        self.scene = bpy.context.scene
        self.status = "Connecting"
        self.send("describe")
        if not bpy.app.timers.is_registered(tick):
            bpy.app.timers.register(tick, persistent=True)

    def close(self):
        self.running = False
        if self.sock is not None:
            self.sock.close()
            self.sock = None
        self.status = "Disconnected"

    def mark(self):
        if self.sock is None:
            return
        self.scene = bpy.context.scene or self.scene
        self.dirty = True
        self.due = time.monotonic() + 0.15

    def send(self, op, extra=None):
        self.revision += 1
        body = {
            "v": 1,
            "id": self.revision,
            "token": self.session["token"],
            "op": op,
        }
        if extra:
            body.update(extra)
        self.out += protocol.encode(body)
        return self.revision

    def poll(self):
        if self.sock is None:
            return
        import socket

        if self.dirty and time.monotonic() >= self.due:
            self.dirty = False
            self.wanted = self.send("evaluate", {"values": snapshot()})
        scene = self.scene or bpy.context.scene
        if (
            scene is not None
            and scene.froxel_refresh_on_save
            and self.status_pending == -1
            and self.refresh_id < 0
            and time.monotonic() >= self.status_due
        ):
            self.status_due = time.monotonic() + STATUS_EVERY
            self.status_pending = self.send("status")
        if self.out:
            try:
                sent = self.sock.send(self.out)
                self.out = self.out[sent:]
            except BlockingIOError:
                pass
        try:
            data = self.sock.recv(65536)
        except BlockingIOError:
            return
        if not data:
            self.close()
            self.status = "Disconnected"
            return
        for message in self.frames.feed(data):
            self.handle(message)

    def handle(self, message):
        if message.get("v") != 1:
            return
        op = message.get("op")
        if op == "error":
            if int(message.get("id", -1)) == self.status_pending:
                # A Froxel older than refresh on save: stop asking.
                self.status_pending = -2
                self.status = "This Froxel does not report saves; update it to refresh on save"
                return
            self.status = str(message.get("message"))
            return
        if op == "status":
            self.status_pending = -1
            self.on_status(int(message.get("saves", 0)))
            return
        if op == "schema":
            if int(message.get("id", -1)) == self.refresh_id:
                self.refresh_id = -1
                self.refresh_schema(message.get("parameters") or [])
                return
            apply_schema(message.get("parameters") or [])
            self.status = "Connected"
            self.mark()
            return
        if op == "result":
            if int(message.get("id", -1)) == self.export_id and not self.dirty:
                self.wanted = self.export_id
            self.export_id = -1
            if self.dirty or int(message.get("id", -1)) != self.wanted:
                return
            path = protocol.accept_result(self.session, message.get("path", ""))
            import_result(path)
            self.status = "Applied revision %s" % message["id"]
            if self.conflicts:
                self.status += "; %s: %s" % (self.conflict_note(), ", ".join(self.conflicts))

    def on_status(self, saves):
        """The first count is where this connection starts; a later, different count is a save."""
        if self.saves_seen < 0 or saves == self.saves_seen:
            self.saves_seen = saves
            return
        self.saves_seen = saves
        self.refresh_id = self.send("describe")

    def keep_mine(self):
        scene = self.scene or bpy.context.scene
        return scene is None or scene.froxel_on_conflict == "MINE"

    def conflict_note(self):
        return "kept yours, changed in Froxel too" if self.keep_mine() else "took Froxel's, changed here too"

    def refresh_schema(self, parameters):
        """Merge the saved document's parameters with the panel's. Untouched ones
        take the saved value; ones edited here and changed by the save follow On
        Conflict. With nothing of the panel's to send back, the document is
        imported as it is, without running its scripts again."""
        mine = snapshot()
        apply_schema(parameters)
        values, self.conflicts, send = protocol.merge_refresh(
            mine, snapshot(), self.touched, self.keep_mine()
        )
        self.touched = set()
        write_values(values)
        if send:
            self.mark()
        else:
            self.export_id = self.send("export")
            self.wanted = self.export_id


def snapshot():
    values = {}
    scene = bpy.context.scene or (_client.scene if _client else None)
    if scene is None:
        return values
    for item in scene.froxel_params:
        if item.kind == "float":
            values[item.socket_id] = float(item.number)
        elif item.kind == "int":
            values[item.socket_id] = int(item.integer)
        elif item.kind == "bool":
            values[item.socket_id] = bool(item.flag)
        elif item.kind == "color":
            values[item.socket_id] = [float(item.color[0]), float(item.color[1]), float(item.color[2])]
        elif item.kind in LISTS:
            # Text that is not JSON is sent as it is, and Froxel's error names the parameter.
            try:
                values[item.socket_id] = json.loads(item.text)
            except ValueError:
                values[item.socket_id] = item.text
    return values


def write_values(values):
    """Set the panel's parameters from wire values, without sending them."""
    global _suspend
    scene = bpy.context.scene or (_client.scene if _client else None)
    if scene is None:
        return
    _suspend = True
    try:
        for item in scene.froxel_params:
            if item.socket_id not in values:
                continue
            value = values[item.socket_id]
            if item.kind == "float":
                item.number = float(value)
            elif item.kind == "int":
                item.integer = int(value)
            elif item.kind == "bool":
                item.flag = bool(value)
            elif item.kind == "color":
                item.color = (float(value[0]), float(value[1]), float(value[2]))
            elif item.kind in LISTS:
                item.text = value if isinstance(value, str) else json.dumps(value)
    finally:
        _suspend = False


def apply_schema(parameters):
    global _suspend
    scene = bpy.context.scene or (_client.scene if _client else None)
    if scene is None:
        raise RuntimeError("No scene")
    _suspend = True
    try:
        scene.froxel_params.clear()
        for spec in parameters:
            item = scene.froxel_params.add()
            item.socket_id = spec["id"]
            item.kind = spec["type"]
            item.label = "%s / %s" % (spec.get("objectName", spec.get("object")), spec["name"])
            value = spec.get("value")
            if spec["type"] in ("float", "int"):
                item.low = float(spec.get("min", value))
                item.high = float(spec.get("max", value))
            if spec["type"] == "float":
                item.number = float(value)
            elif spec["type"] == "int":
                item.integer = int(value)
            elif spec["type"] == "bool":
                item.flag = bool(value)
            elif spec["type"] == "color":
                item.color = (float(value[0]), float(value[1]), float(value[2]))
            elif spec["type"] in LISTS:
                item.text = json.dumps(value)
                item.label += " (at most %s)" % spec.get("maxLen")
    finally:
        _suspend = False


def purge_preview():
    doomed = [obj for obj in bpy.data.objects if obj.get("froxel_preview") == 1]
    blocks = []
    for obj in doomed:
        if obj.data is not None:
            blocks.append(obj.data)
        bpy.data.objects.remove(obj, do_unlink=True)
    for block in blocks:
        drop_block(block)


def drop_block(block):
    if block is None or block.users > 0:
        return
    materials = list(getattr(block, "materials", []) or [])
    if isinstance(block, bpy.types.Mesh):
        bpy.data.meshes.remove(block)
    elif isinstance(block, bpy.types.Armature):
        bpy.data.armatures.remove(block)
        return
    else:
        return
    for material in materials:
        if material is None or material.users > 0:
            continue
        images = []
        if material.node_tree:
            for node in material.node_tree.nodes:
                image = getattr(node, "image", None)
                if image is not None:
                    images.append(image)
        bpy.data.materials.remove(material)
        for image in images:
            if image.users == 0:
                bpy.data.images.remove(image)


def import_result(path):
    if not hasattr(bpy.ops.import_scene, "gltf"):
        raise RuntimeError("Enable the glTF 2.0 importer")
    purge_preview()
    before = set(bpy.data.objects)
    window = bpy.context.window
    if window is None and bpy.context.window_manager.windows:
        window = bpy.context.window_manager.windows[0]
    area = None
    region = None
    if window is not None:
        area = next((item for item in window.screen.areas if item.type == "VIEW_3D"), None)
        if area is not None:
            region = next((item for item in area.regions if item.type == "WINDOW"), None)
    if window is not None and area is not None and region is not None:
        with bpy.context.temp_override(window=window, area=area, region=region):
            bpy.ops.import_scene.gltf(filepath=path)
    else:
        bpy.ops.import_scene.gltf(filepath=path)
    for obj in bpy.data.objects:
        if obj not in before:
            obj["froxel_preview"] = 1
    shapes = bone_shapes()
    for obj in shapes:
        if obj.get("froxel_preview") == 1:
            obj["froxel_shape"] = 1
            obj.hide_set(True)
            obj.hide_render = True


def bone_shapes():
    """Objects Blender uses only to draw joints. They are not part of the model."""
    shapes = set()
    for obj in bpy.data.objects:
        if obj.type != "ARMATURE" or obj.pose is None:
            continue
        for bone in obj.pose.bones:
            if bone.custom_shape is not None:
                shapes.add(bone.custom_shape)
    return shapes


def tick():
    if _client is None or not _client.running:
        return None
    try:
        _client.poll()
    except Exception as exc:
        _client.status = str(exc)
    for window in bpy.context.window_manager.windows:
        for area in window.screen.areas:
            if area.type == "VIEW_3D":
                area.tag_redraw()
    return 0.05


class FROXEL_OT_connect(bpy.types.Operator):
    bl_idname = "froxel.connect"
    bl_label = "Connect Froxel"

    def execute(self, context):
        path = bpy.path.abspath(context.scene.froxel_session)
        if not path:
            self.report({"ERROR"}, "Choose a session file")
            return {"CANCELLED"}
        try:
            _client.connect(path)
        except Exception as exc:
            self.report({"ERROR"}, str(exc))
            return {"CANCELLED"}
        return {"FINISHED"}


class FROXEL_OT_disconnect(bpy.types.Operator):
    bl_idname = "froxel.disconnect"
    bl_label = "Stop Froxel Bridge"

    def execute(self, _context):
        _client.close()
        return {"FINISHED"}


class FROXEL_OT_bake(bpy.types.Operator):
    bl_idname = "froxel.bake"
    bl_label = "Bake Froxel into scene"

    def execute(self, context):
        previews = [
            obj
            for obj in bpy.data.objects
            if obj.get("froxel_preview") == 1 and obj.get("froxel_shape") != 1
        ]
        if not previews:
            self.report({"ERROR"}, "Nothing to bake yet")
            return {"CANCELLED"}
        copies = {}
        holder = bpy.data.objects.new("FroxelBake", None)
        context.collection.objects.link(holder)
        for obj in previews:
            copy = obj.copy()
            if obj.data:
                copy.data = obj.data.copy()
            copy["froxel_preview"] = 0
            copies[obj] = copy
            context.collection.objects.link(copy)
        for obj, copy in copies.items():
            world = obj.matrix_world.copy()
            parent = obj.parent
            copy.parent = copies[parent] if parent in copies else holder
            copy.matrix_world = world
            retarget(copy, copies)
        self.report({"INFO"}, "Baked %s" % holder.name)
        return {"FINISHED"}


def retarget(copy, copies):
    """Point a baked copy's modifiers and constraints at the other copies.

    Object.copy() keeps them on the preview, which the next import deletes,
    so a baked mesh would lose its armature.
    """
    owners = list(copy.modifiers) + list(copy.constraints)
    if copy.pose is not None:
        for bone in copy.pose.bones:
            owners.extend(bone.constraints)
    for owner in owners:
        for prop in owner.bl_rna.properties:
            if prop.type != "POINTER" or prop.fixed_type.identifier != "Object":
                continue
            target = getattr(owner, prop.identifier, None)
            if target in copies:
                setattr(owner, prop.identifier, copies[target])


class FROXEL_PT_bridge(bpy.types.Panel):
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "Froxel"
    bl_label = "Froxel Bridge"

    def draw(self, context):
        layout = self.layout
        layout.prop(context.scene, "froxel_session", text="Session")
        row = layout.row(align=True)
        row.operator("froxel.connect", text="Connect / Refresh")
        row.operator("froxel.disconnect", text="Stop")
        layout.label(text=_client.status if _client else "Disconnected")
        row = layout.row(align=True)
        row.prop(context.scene, "froxel_refresh_on_save")
        row.prop(context.scene, "froxel_on_conflict", text="")
        for item in context.scene.froxel_params:
            if item.kind == "float":
                layout.prop(item, "number", text=item.label)
            elif item.kind == "int":
                layout.prop(item, "integer", text=item.label)
            elif item.kind == "bool":
                layout.prop(item, "flag", text=item.label)
            elif item.kind == "color":
                layout.prop(item, "color", text=item.label)
            elif item.kind in LISTS:
                layout.label(text=item.label)
                layout.prop(item, "text", text="")
        layout.operator("froxel.bake", text="Bake into scene")


CLASSES = (
    FroxelParam,
    FROXEL_OT_connect,
    FROXEL_OT_disconnect,
    FROXEL_OT_bake,
    FROXEL_PT_bridge,
)


def register():
    global _client
    for cls in CLASSES:
        bpy.utils.register_class(cls)
    bpy.types.Scene.froxel_session = StringProperty(name="Session", subtype="FILE_PATH")
    bpy.types.Scene.froxel_params = CollectionProperty(type=FroxelParam)
    bpy.types.Scene.froxel_refresh_on_save = BoolProperty(
        name="Refresh on save",
        description="Ask Froxel once a second whether the document was saved and import it again",
        default=False,
    )
    bpy.types.Scene.froxel_on_conflict = EnumProperty(
        name="On conflict",
        description="A parameter edited here that the saved document also changed",
        items=(
            ("MINE", "Keep mine", "Keep this panel's value and send it back to Froxel"),
            ("FROXEL", "Use Froxel's", "Take the saved document's value"),
        ),
        default="MINE",
    )
    _client = Client()


def unregister():
    global _client
    if _client is not None:
        _client.close()
        _client = None
    if bpy.app.timers.is_registered(tick):
        bpy.app.timers.unregister(tick)
    del bpy.types.Scene.froxel_on_conflict
    del bpy.types.Scene.froxel_refresh_on_save
    del bpy.types.Scene.froxel_params
    del bpy.types.Scene.froxel_session
    for cls in reversed(CLASSES):
        bpy.utils.unregister_class(cls)
