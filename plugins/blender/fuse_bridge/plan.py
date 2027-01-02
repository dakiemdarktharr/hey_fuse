"""Runs one plan at a time and undoes it as a whole."""

import math
import time
import zlib
from array import array

import bpy

from . import actions
from .actions import Refused, in_line

ABANDONED_SECONDS = 60
MAX_LISTED = 150
MAX_SELECTION_STEPS = 30


class Plans:
    def __init__(self):
        self._files = 0
        self.forget()

    def forget(self):
        self._files += 1
        self._before = None
        self._after = None
        self._scene = None  # name of the one the plan was made for
        self._last_seen = None  # set while a plan is running

    # Commands

    def describe(self, _request):
        with screen() as (scene, layer):
            return {"text": describe(scene, layer), "document": self._document(scene)}

    def start(self, request):
        self._close()
        with screen() as (scene, _):
            ready()
            if request.get("document") not in (None, self._document(scene)):
                raise Refused("moved", "another file or scene is open now")
            actions.check(scene, request.get("steps"))
            bpy.ops.ed.undo_push(message="Before Fuse")
            self._before = self._after = file_state()
            self._scene = scene.name
            self._last_seen = time.monotonic()

    def step(self, request):
        if self._last_seen is None:
            raise Refused("closed", "no plan is running")
        with screen() as (scene, layer):
            if scene.name != self._scene:
                raise Refused("switched", "another scene was opened during the plan")
            ready()
            if file_state() != self._after:
                raise Refused("changed", "the scene changed between steps")
            try:
                actions.run(scene, layer, request.get("step"))
            finally:
                layer.update()
                # Capture only our work, before the user can edit while Fuse waits or disconnects.
                self._after = file_state()
                redraw()
                self._last_seen = time.monotonic()

    def finish(self, _request):
        if self._last_seen is None:
            raise Refused("closed", "no plan is running")
        self._close()

    def undo(self, _request):
        self._close()
        if self._after is None:
            raise Refused("nothing", "no plan was applied")
        with screen() as (scene, _):
            ready()
            if scene.name != self._scene or file_state() != self._after:
                raise Refused("changed", "the scene changed after the plan")
        # A click to select something is also an entry. Step back over those, and only those.
        steps = 0
        while True:
            selected = selection()
            if not self._move(bpy.ops.ed.undo):
                break
            steps += 1
            now = file_state()
            if now == self._before:
                self._before = self._after = None
                redraw()
                return
            if now != self._after or selection() == selected or steps >= MAX_SELECTION_STEPS:
                break
        for _ in range(steps):
            self._move(bpy.ops.ed.redo)
        redraw()
        raise Refused("changed", "the newest undo entry is not the plan")

    def close_abandoned(self):
        if self._last_seen is not None and time.monotonic() - self._last_seen > ABANDONED_SECONDS:
            self._close()

    # Parts

    def _document(self, scene):
        return f"{self._files}:{scene.name}"

    def _close(self):
        """Ends a running plan, so its steps become one undo entry even if Fuse disappeared."""
        if self._last_seen is None:
            return
        self._last_seen = None
        with screen():
            bpy.ops.ed.undo_push(message="Fuse")
            # The user may have opened another scene meanwhile. A scene that is gone matches nothing, so it is never undone.
            scene = bpy.data.scenes.get(self._scene)
            if scene is None:
                self._after = ()

    @staticmethod
    def _move(operator):
        with screen():
            return operator.poll() and "FINISHED" in operator()


class screen:
    """Blender runs the bridge outside any window, but undo and the active collection need one."""

    def __enter__(self):
        windows = bpy.context.window_manager.windows
        if not windows:
            raise Refused("busy", "Blender has no window")
        self._override = bpy.context.temp_override(window=windows[0])
        self._override.__enter__()
        return bpy.context.scene, bpy.context.view_layer

    def __exit__(self, *error):
        return self._override.__exit__(*error)


def ready():
    if not bpy.context.preferences.edit.use_global_undo:
        raise Refused("undo_off", "Global Undo is off in Preferences")
    if bpy.context.mode != "OBJECT":
        raise Refused("mode", f"Blender is in {bpy.context.mode}")
    for window in bpy.context.window_manager.windows:
        if any(o.bl_idname != "SCREEN_OT_animation_step" for o in window.modal_operators):
            raise Refused("busy", "a tool is in use")


def redraw():
    for window in bpy.context.window_manager.windows:
        for area in window.screen.areas:
            area.tag_redraw()


def file_state():
    """Global Undo restores the whole file, including changes in scenes other than the one Fuse edited."""
    shapes = {}
    return {getattr(scene, "name_full", scene.name): fingerprint(scene, shapes) for scene in bpy.data.scenes}


def selection():
    with screen() as (_, layer):
        active = layer.objects.active
        return active.name if active else "", sorted(o.name for o in layer.objects if o.select_get())


def plain(value):
    # These values guard edits and undo. Only the human-readable description may round them.
    if isinstance(value, (bool, int, float, str)):
        return value
    try:
        return tuple(plain(v) for v in value)
    except TypeError:
        return getattr(value, "name", "")


def settings(owner, keys):
    """Include writable scalar and vector settings exposed by this Blender version, not runtime state or datablock links."""
    names = set(keys)
    for prop in getattr(getattr(owner, "bl_rna", None), "properties", ()):
        if prop.type in {"FLOAT", "INT", "BOOLEAN", "ENUM", "STRING"} and not prop.is_readonly and not getattr(prop, "is_enum_flag", False):
            names.add(prop.identifier)
    return tuple((key, plain(getattr(owner, key, None))) for key in sorted(names))


def nodes_of(tree):
    if tree is None:
        return ()
    return tuple(
        (n.name, n.type, tuple((s.identifier, s.is_linked, plain(getattr(s, "default_value", None))) for s in n.inputs))
        for n in tree.nodes)


def shape_of(mesh):
    # Blender fills an array of its own number type in one go. Lists of millions of numbers would freeze it for seconds.
    points = array("f", bytes(12 * len(mesh.vertices)))
    mesh.vertices.foreach_get("co", points)
    flat = [False] * len(mesh.polygons)
    mesh.polygons.foreach_get("use_smooth", flat)
    return len(mesh.vertices), len(mesh.polygons), zlib.crc32(points), zlib.crc32(bytes(flat))


def fingerprint(scene, shapes=None):
    """What Fuse or the user is likely to change, to notice later work and to prove that an undo was complete."""
    objects = []
    if shapes is None:
        shapes = {}  # copies often share one mesh, so each is read once
    for o in sorted(scene.objects, key=lambda o: o.name):
        facts = [o.name, o.type, plain(o.location), plain(o.rotation_euler), plain(o.rotation_quaternion), plain(o.rotation_axis_angle),
                 plain(o.scale), getattr(o, "rotation_mode", None),
                 tuple(plain(getattr(o, key, None)) for key in ("delta_location", "delta_rotation_euler", "delta_rotation_quaternion", "delta_scale")),
                 o.parent.name if o.parent else "", o.hide_viewport, o.hide_render,
                 tuple((m.name, m.type, tuple(plain(getattr(m, p.identifier)) for p in m.bl_rna.properties
                                             if p.type in {"FLOAT", "INT", "BOOLEAN", "ENUM"} and not p.is_readonly and not getattr(p, "is_enum_flag", False)))
                       for m in o.modifiers),
                 # Solid view stores its own values independently of the shader inputs.
                 tuple((s.material.name, plain(s.material.diffuse_color), plain(s.material.metallic), plain(s.material.roughness),
                        nodes_of(s.material.node_tree)) if s.material else None for s in o.material_slots)]
        data = o.data
        if o.type == "MESH" and o.mode == "OBJECT":
            key = data.as_pointer()
            if key not in shapes:
                shapes[key] = shape_of(data)
            facts += shapes[key]
        elif o.type == "FONT":
            facts += [data.body, plain(data.size), plain(data.extrude)]
        elif o.type == "LIGHT":
            facts.append(settings(data, ("type", "energy", "color", "spot_size", "spot_blend", "shadow_soft_size",
                                         "angle", "shape", "size", "size_y", "spread", "use_shadow")))
        elif o.type == "CAMERA":
            facts += [plain(getattr(data, key, None)) for key in (
                "type", "lens", "ortho_scale", "shift_x", "shift_y", "clip_start", "clip_end",
                "sensor_fit", "sensor_width", "sensor_height")]
        objects.append(tuple(facts))
    world = scene.world
    camera = scene.camera
    render = getattr(scene, "render", None)
    image = getattr(render, "image_settings", None)
    # Scrubbing the playhead is not an edit to the animation range.
    timing = tuple(getattr(scene, key, None) for key in (
        "frame_start", "frame_end", "frame_step", "use_preview_range", "frame_preview_start", "frame_preview_end"))
    output = settings(render, (
        "fps", "fps_base", "frame_map_old", "frame_map_new",
        "film_transparent", "engine", "filepath", "use_file_extension", "use_overwrite",
        "resolution_x", "resolution_y", "resolution_percentage", "pixel_aspect_x", "pixel_aspect_y",
        "use_border", "use_crop_to_border", "border_min_x", "border_min_y", "border_max_x", "border_max_y"))
    output += settings(image, ("file_format", "color_mode", "color_depth", "quality", "compression"))
    return objects, timing, output, getattr(camera, "name_full", camera.name) if camera else None, (world.name, plain(world.color), nodes_of(world.node_tree)) if world else None


def quote(text, longest=actions.LISTED_NAME_LENGTH):
    line = in_line(text)
    return f'"{line}"' if len(line) <= longest else f'"{line[:longest]}" (cut, {len(line)} characters)'


def describe(scene, layer):
    def row(values):
        return ", ".join(f"{round(v, 4) + 0.0:.4g}" for v in values)

    lines = [f"Scene {quote(scene.name)}, mode {bpy.context.mode}, camera {quote(scene.camera.name) if scene.camera else 'none'}",
             "Objects (name type; at x, y, z; turned in degrees; size width, depth, height):"]
    listed = [o for o in layer.objects]
    active = layer.objects.active
    for o in listed[:MAX_LISTED]:
        turned = o.rotation_euler if len(o.rotation_mode) == 3 else o.matrix_basis.to_euler()
        line = f"{quote(o.name)} {o.type.lower()}; at {row(o.location)}; turned {row(math.degrees(a) for a in turned)}"
        if max(o.dimensions) > 0:
            line += f"; size {row(o.dimensions)}"
        for slot in o.material_slots:
            node = actions.shader(slot.material) if slot.material else None
            if node:
                line += (f"; material {quote(slot.material.name)} {actions.hex_of(node.inputs['Base Color'].default_value)}"
                         f" metallic {node.inputs['Metallic'].default_value:.2g} roughness {node.inputs['Roughness'].default_value:.2g}")
        if o.type == "FONT":
            line += f"; text {quote(o.data.body, 600)}"
        elif o.type == "LIGHT":
            line += f"; {o.data.type.lower()} power {o.data.energy:.4g} {actions.hex_of(o.data.color)}"
        elif o.type == "CAMERA":
            line += f"; lens {o.data.lens:.3g} mm"
        if o.select_get():
            line += "; active" if o == active else "; selected"
        if not o.visible_get():
            line += "; hidden"
        lines.append(line)
    if len(listed) > MAX_LISTED:
        lines.append(f"{len(listed) - MAX_LISTED} more objects are not listed.")
    return "\n".join(lines)
