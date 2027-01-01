"""The actions Fuse may run. Each one checks its own values and changes only named objects."""

import math

import bmesh
import bpy
from mathutils import Vector

FAR = 100000.0
LISTED_NAME_LENGTH = 80


class Refused(Exception):
    """A request that was turned down. Fuse turns the code into a sentence for the user."""

    def __init__(self, code, detail, name=""):
        super().__init__(detail)
        self.code = code
        self.name = name


# Reading values


def number(values, key, low, high, default=None):
    value = values.get(key, default)
    if value is None:
        return None
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not low <= value <= high:
        raise Refused("bad", f"{key} must be a number from {low} to {high}")
    return float(value)


def words(values, key, longest=200):
    value = values.get(key)
    if value is None:
        return None
    if not isinstance(value, str) or not value.strip() or len(value) > longest:
        raise Refused("bad", f"{key} must be a text of at most {longest} characters")
    return value


def one_of(values, key, choices):
    value = values.get(key)
    if value not in choices:
        raise Refused("bad", f"{key} must be one of {', '.join(choices)}")
    return value


def color(values, key):
    """Screen colors are sRGB, Blender calculates in linear light."""
    value = words(values, key, 7)
    if value is None:
        return None
    try:
        if len(value) != 7 or value[0] != "#" or any(c not in "0123456789abcdefABCDEF" for c in value[1:]):
            raise ValueError
        channels = [int(value[i:i + 2], 16) / 255 for i in (1, 3, 5)]
    except ValueError:
        raise Refused("bad", f"{key} must be #RRGGBB") from None
    return [c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4 for c in channels]


def hex_of(linear):
    shown = [c * 12.92 if c <= 0.0031308 else 1.055 * c ** (1 / 2.4) - 0.055 for c in linear[:3]]
    return "#" + "".join(f"{round(min(1, max(0, c)) * 255):02X}" for c in shown)


# Finding


def in_line(text):
    return text.replace("\n", "\\n").replace('"', "'")


def action_curves(owner):
    action = getattr(owner, "action", None)
    layers = getattr(action, "layers", ())
    if not layers:
        yield from getattr(action, "fcurves", ())
        return
    # A layered action can have channels for several different data blocks.
    slot = getattr(owner, "action_slot_handle", None)
    for layer in layers:
        for strip in layer.strips:
            for bag in getattr(strip, "channelbags", ()):
                if slot is None or bag.slot_handle == slot:
                    yield from bag.fcurves


def strip_curves(strips):
    for strip in strips:
        yield from action_curves(strip)
        yield from strip_curves(getattr(strip, "strips", ()))


def data_curves(animation):
    yield from getattr(animation, "drivers", ())
    yield from action_curves(animation)
    for track in getattr(animation, "nla_tracks", ()):
        yield from strip_curves(track.strips)


DATA_FIELDS = {
    "set_light": {"power": "energy", "color": "color"},
    "set_text": {"text": "body"},
    "set_lens": {"millimeters": "lens"},
}


def check_reference(scene, values):
    """A plan uses the one-line name in the description, which need not be unique."""
    name = words(values, "object")
    if name is None:
        return
    # An exact match alone is unsafe if a different name is printed the same way.
    if "'" in name or "\\n" in name or len(name) == LISTED_NAME_LENGTH:
        matches = (o for o in scene.objects if in_line(o.name)[:LISTED_NAME_LENGTH] == name)
        if next(matches, None) is not None and next(matches, None) is not None:
            raise Refused("missing", f"more than one object listed as {name}", name)


def find(scene, values, kinds=None, action=None):
    name = words(values, "object")
    if name is None:
        raise Refused("bad", "object is missing")
    found = scene.objects.get(name)
    if found is None:
        # It was described in one line between quotes, so a quote or a line break in the name was written another way.
        alike = [o for o in scene.objects if in_line(o.name) == name]
        found = alike[0] if len(alike) == 1 else None
    if found is None:
        raise Refused("missing", f"no object named {name}", name)
    if kinds and found.type not in kinds:
        raise Refused("kind", f"{name} is a {found.type}", name)
    if not found.is_editable or (found.data is not None and not found.data.is_editable):
        raise Refused("linked", f"{name} comes from another file", name)
    # The very same object can belong to several scenes. Copying its data would still change them all.
    if len(getattr(found, "users_scene", ())) > 1:
        raise Refused("shared", f"{found.name} belongs to more than one scene", found.name)
    animation = found.animation_data
    if animation and (animation.action or animation.drivers or getattr(animation, "nla_tracks", ())):
        raise Refused("animated", f"{found.name} has animation that would override the change", found.name)
    fields = {path for key, path in DATA_FIELDS.get(action, {}).items() if key in values}
    if fields and any(curve.data_path in fields for curve in data_curves(getattr(found.data, "animation_data", None))):
        raise Refused("animated", f"{found.name} has animation that would override the change", found.name)
    return found


def own_data(found):
    """Shared meshes and lights would change every copy, so give this object its own first."""
    if found.data.users > 1:
        found.data = found.data.copy()
    return found.data


def check_name(values, added=(), removed=()):
    name = words(values, "name", 60)
    if name and (name in added or (name not in removed and name in bpy.data.objects)):
        raise Refused("taken", f"{name} already exists", name)
    return name


def link(scene, layer, data, values, default_name):
    name = words(values, "name", 60) or default_name
    made = bpy.data.objects.new(name, data)
    collection = layer.active_layer_collection.collection
    # A child collection can be linked into several scenes. The scene root is private.
    if not collection.is_editable or any(
        other != scene and (other.collection == collection or
                            any(child == collection for child in other.collection.children_recursive))
        for other in bpy.data.scenes
    ):
        collection = scene.collection
    collection.objects.link(made)
    made.location = [number(values, axis, -FAR, FAR, 0) for axis in "xyz"]
    return made


# Changing


def move(scene, layer, values):
    found = find(scene, values)
    for i, axis in enumerate("xyz"):
        value = number(values, axis, -FAR, FAR)
        if value is not None:
            found.location[i] = value


def rotate(scene, layer, values):
    found = find(scene, values)
    turned = found.rotation_euler.copy() if len(found.rotation_mode) == 3 else found.matrix_basis.to_euler()
    for i, axis in enumerate("xyz"):
        value = number(values, axis, -3600, 3600)
        if value is not None:
            turned[i] = math.radians(value)
    turn_to(found, turned)


def turn_to(found, euler):
    if found.rotation_mode == "QUATERNION":
        found.rotation_quaternion = euler.to_quaternion()
    elif found.rotation_mode == "AXIS_ANGLE":
        axis, angle = euler.to_quaternion().to_axis_angle()
        found.rotation_axis_angle = (angle, *axis)
    else:
        found.rotation_euler = euler.to_quaternion().to_euler(found.rotation_mode)


def resize(scene, layer, values):
    found = find(scene, values)
    wanted = [number(values, key, 0.0001, FAR) for key in ("width", "depth", "height")]
    factor = number(values, "factor", 0.001, 1000)
    if factor is not None:
        if any(size is not None for size in wanted):
            raise Refused("bad", "give factor or sizes, not both")
        found.scale = found.scale * factor
    sizes = list(found.dimensions)
    if any(size is not None and now < 1e-6 for size, now in zip(wanted, sizes)):
        raise Refused("flat", f"{found.name} has no thickness in that direction", found.name)
    for i, size in enumerate(wanted):
        if size is not None:
            found.scale[i] *= size / sizes[i]


def surface(tree, output_type, shader_type):
    """Only edit a simple shader feeding the active Surface directly."""
    if tree is None or len(tree.nodes) != 2:
        return None
    output = next((n for n in tree.nodes if n.type == output_type and n.is_active_output), None)
    socket = output.inputs.get("Surface") if output else None
    if not socket or not socket.is_linked or len(socket.links) != 1:
        return None
    link = socket.links[0]
    node = link.from_node
    if not link.is_valid or link.is_muted or node.type != shader_type or getattr(node, "mute", False):
        return None
    return node


def shader(material):
    return surface(material.node_tree, "OUTPUT_MATERIAL", "BSDF_PRINCIPLED")


def set_material(scene, layer, values):
    found = find(scene, values, ("MESH", "CURVE", "SURFACE", "FONT", "META"))
    tint, metallic, roughness = color(values, "color"), number(values, "metallic", 0, 1), number(values, "roughness", 0, 1)
    if len(found.data.materials) > 1:
        raise Refused("materials", f"{found.name} has {len(found.data.materials)} materials", found.name)
    changes = (("Base Color", None if tint is None else (*tint, 1)), ("Metallic", metallic), ("Roughness", roughness))
    material = found.active_material
    if material is not None:
        # All of it is checked before any of it changes: a step that was refused has done nothing.
        node = shader(material)
        if node is None:
            raise Refused("shader", f"{found.name} uses a custom material", found.name)
        for socket, value in changes:
            if value is not None and node.inputs[socket].is_linked:
                raise Refused("shader", f"{found.name}: {socket} comes from a texture or other nodes", found.name)
    data = own_data(found)
    if material is None:
        material = bpy.data.materials.new(found.name)
        material.use_nodes = True
        if data.materials:
            data.materials[0] = material
        else:
            data.materials.append(material)
    elif material.users > 1 or not material.is_editable:
        material = material.copy()
        found.active_material = material
    node = shader(material)
    if node is None:
        raise Refused("shader", f"{found.name} uses a custom material", found.name)
    for socket, value in changes:
        if value is not None:
            node.inputs[socket].default_value = value
    # Solid view shows these instead of the shader.
    if tint is not None:
        material.diffuse_color = (*tint, 1)
    if metallic is not None:
        material.metallic = metallic
    if roughness is not None:
        material.roughness = roughness


def add_object(scene, layer, values):
    check_name(values)
    kind = one_of(values, "kind", ("cube", "sphere", "cylinder", "cone", "plane"))
    size = number(values, "size", 0.0001, FAR, 2)
    mesh = bpy.data.meshes.new(kind.capitalize())
    shape = bmesh.new()
    try:
        if kind == "cube":
            bmesh.ops.create_cube(shape, size=size)
        elif kind == "sphere":
            bmesh.ops.create_uvsphere(shape, u_segments=48, v_segments=24, radius=size / 2)
        elif kind == "plane":
            bmesh.ops.create_grid(shape, x_segments=1, y_segments=1, size=size / 2)
        else:
            bmesh.ops.create_cone(shape, cap_ends=True, segments=48, radius1=size / 2, radius2=size / 2 if kind == "cylinder" else 0, depth=size)
        shape.to_mesh(mesh)
    finally:
        shape.free()
    if kind == "sphere":
        mesh.shade_smooth()
    link(scene, layer, mesh, values, kind.capitalize())


def add_text(scene, layer, values):
    check_name(values)
    text = words(values, "text", 2000)
    if text is None:
        raise Refused("bad", "text is missing")
    data = bpy.data.curves.new("Text", "FONT")
    data.body = text
    data.size = number(values, "size", 0.0001, FAR, 1)
    link(scene, layer, data, values, "Text")


def set_text(scene, layer, values):
    found = find(scene, values, ("FONT",), "set_text")
    text = words(values, "text", 2000)
    if text is None:
        raise Refused("bad", "text is missing")
    own_data(found).body = text


def add_light(scene, layer, values):
    check_name(values)
    kind = one_of(values, "kind", ("point", "sun", "spot", "area"))
    data = bpy.data.lights.new(kind.capitalize(), kind.upper())
    data.energy = number(values, "power", 0, 1e7, 3 if kind == "sun" else 500)
    tint = color(values, "color")
    if tint is not None:
        data.color = tint
    link(scene, layer, data, values, kind.capitalize())


def set_light(scene, layer, values):
    data = own_data(find(scene, values, ("LIGHT",), "set_light"))
    power, tint = number(values, "power", 0, 1e7), color(values, "color")
    if power is not None:
        data.energy = power
    if tint is not None:
        data.color = tint


def aim(scene, layer, values):
    found = find(scene, values, ("CAMERA", "LIGHT"))
    target = Vector([number(values, axis, -FAR, FAR, 0) for axis in "xyz"])
    layer.update()
    direction = target - found.matrix_world.translation
    if direction.length < 1e-6:
        raise Refused("bad", "the target is where the object already is")
    facing = direction.to_track_quat("-Z", "Y")
    if found.parent:
        facing = (found.parent.matrix_world @ found.matrix_parent_inverse).to_quaternion().inverted() @ facing
    turn_to(found, facing.to_euler())


def set_lens(scene, layer, values):
    own_data(find(scene, values, ("CAMERA",), "set_lens")).lens = number(values, "millimeters", 1, 5000)


def smooth(scene, layer, values):
    mesh = own_data(find(scene, values, ("MESH",)))
    if values.get("on") is not True and values.get("on") is not False:
        raise Refused("bad", "on must be true or false")
    mesh.shade_smooth() if values["on"] else mesh.shade_flat()


def modifier(found, kind, name):
    return found.modifiers.get(name) or found.modifiers.new(name, kind)


def bevel(scene, layer, values):
    added = modifier(find(scene, values, ("MESH",)), "BEVEL", "Fuse Bevel")
    added.width = number(values, "width", 0, FAR)
    added.segments = int(number(values, "segments", 1, 20, 3))


def subdivide(scene, layer, values):
    added = modifier(find(scene, values, ("MESH",)), "SUBSURF", "Fuse Subdivision")
    added.levels = added.render_levels = int(number(values, "levels", 0, 4))


def delete(scene, layer, values):
    bpy.data.objects.remove(find(scene, values))


def set_background(scene, layer, values):
    tint, strength = color(values, "color"), number(values, "strength", 0, 1000)
    if scene.world is None:
        scene.world = bpy.data.worlds.new("World")
        scene.world.use_nodes = True
    if not scene.world.is_editable:
        raise Refused("linked", "the world comes from another file", scene.world.name)
    node = surface(scene.world.node_tree, "OUTPUT_WORLD", "BACKGROUND")
    if node is None or node.inputs["Color"].is_linked or (strength is not None and node.inputs["Strength"].is_linked):
        raise Refused("shader", "the world uses a picture or other nodes", scene.world.name)
    # The plan is for this scene only. Copy after validation, before writing either socket.
    if scene.world.users > 1:
        scene.world = scene.world.copy()
        node = surface(scene.world.node_tree, "OUTPUT_WORLD", "BACKGROUND")
    if tint is not None:
        node.inputs["Color"].default_value = (*tint, 1)
        scene.world.color = tint
    if strength is not None:
        node.inputs["Strength"].default_value = strength


ACTIONS = {
    f.__name__: f
    for f in (move, rotate, resize, set_material, add_object, add_text, set_text, add_light, set_light,
              aim, set_lens, smooth, bevel, subdivide, delete, set_background)
}


def check(scene, steps):
    """Refuses a plan with unknown actions or objects before anything changes."""
    if not isinstance(steps, list) or not 1 <= len(steps) <= 60:
        raise Refused("bad", "a plan needs 1 to 60 steps")
    added, removed = set(), set()
    for step in steps:
        action, values = read(step)
        if action == "resize" and "factor" in values and any(axis in values for axis in ("width", "depth", "height")):
            raise Refused("bad", "give factor or sizes, not both")
        color(values, "color")
        if action == "set_background" and scene.world and surface(scene.world.node_tree, "OUTPUT_WORLD", "BACKGROUND") is None:
            raise Refused("shader", "the world uses a picture or other nodes", scene.world.name)
        if "object" in values:
            name = values["object"]
            if name not in added:
                check_reference(scene, values)
                found = find(scene, values, action=action)
                name = found.name
                if name in removed:
                    raise Refused("missing", f"{name} was deleted earlier in the plan", name)
                if action == "set_material" and found.active_material and shader(found.active_material) is None:
                    raise Refused("shader", f"{name} uses a custom material", name)
            if action == "delete":
                added.discard(name)
                removed.add(name)
        if action in {"add_object", "add_text", "add_light"}:
            name = check_name(values, added, removed)
            if name:
                added.add(name)


def read(step):
    action = step.get("action") if isinstance(step, dict) else None
    values = step.get("arguments") if isinstance(step, dict) else None
    if action not in ACTIONS or not isinstance(values, dict):
        raise Refused("bad", "unknown action")
    return action, values


def run(scene, layer, step):
    action, values = read(step)
    check_reference(scene, values)
    ACTIONS[action](scene, layer, values)
