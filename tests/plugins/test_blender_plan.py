"""The real plugins/blender/fuse_bridge/plan.py over a stand-in for Blender. Needs only Python:

    python tests/plugins/test_blender_plan.py
"""
import contextlib
import copy
import pathlib
import sys
import types
import unittest
from array import array

sys.dont_write_bytecode = True  # everything in the add-on's folder is packed into Fuse


class Named(list):
    """A collection of Blender, which is also asked by name."""

    def get(self, name):
        return next((x for x in self if x.name == name), None)


class Mesh:
    users, is_editable = 1, True

    def __init__(self, count):
        self.coordinates = array("f", range(count * 3))
        self.vertices = self.Points(self)
        self.polygons = self.Faces()
        self.reads = 0

    def as_pointer(self):
        return id(self)

    class Points:
        def __init__(self, mesh):
            self.mesh = mesh

        def __len__(self):
            return len(self.mesh.coordinates) // 3

        def foreach_get(self, _name, target):
            self.mesh.reads += 1
            self.mesh.is_filled_at_once = isinstance(target, array)
            target[:] = self.mesh.coordinates if isinstance(target, array) else self.mesh.coordinates.tolist()

    class Faces(list):
        def foreach_get(self, _name, target):
            pass


def thing(name, data):
    return types.SimpleNamespace(
        name=name, type="MESH", mode="OBJECT", data=data, location=[0.0, 0.0, 0.0], rotation_euler=(0.0,) * 3, rotation_quaternion=(1.0, 0.0, 0.0, 0.0),
        rotation_axis_angle=(0.0,) * 4, scale=(1.0,) * 3, parent=None, hide_viewport=False, hide_render=False, modifiers=[], material_slots=[],
        is_editable=True, animation_data=None, select_get=lambda: False)


def scene(name, *objects):
    return types.SimpleNamespace(name=name, objects=Named(objects), world=None, camera=None)


class Undo:
    """Blender's undo history, of where objects are."""

    def __init__(self):
        self.entries, self.at = [], -1

    def push(self, message):
        self.entries = self.entries[:self.at + 1] + [[(o, list(o.location)) for s in bpy.data.scenes for o in s.objects]]
        self.at += 1

    def go(self, by):
        if not 0 <= self.at + by < len(self.entries):
            return {"CANCELLED"}
        self.at += by
        for o, location in self.entries[self.at]:
            o.location[:] = location
        return {"FINISHED"}


class Operator:
    def __init__(self, run):
        self.run = run

    def poll(self):
        return True

    def __call__(self, **values):
        return self.run(**values)


def open_blender(*scenes):
    """A new Blender with these scenes, showing the first."""
    history = Undo()
    window = types.SimpleNamespace(modal_operators=[], screen=types.SimpleNamespace(areas=[]))
    layer = types.SimpleNamespace(objects=Named(), update=lambda: None)
    layer.objects.active = None
    bpy.context = types.SimpleNamespace(
        window_manager=types.SimpleNamespace(windows=[window]), temp_override=lambda window: contextlib.nullcontext(), scene=scenes[0], view_layer=layer, mode="OBJECT",
        preferences=types.SimpleNamespace(edit=types.SimpleNamespace(use_global_undo=True)))
    bpy.data = types.SimpleNamespace(scenes=Named(scenes))
    bpy.ops = types.SimpleNamespace(ed=types.SimpleNamespace(undo_push=Operator(history.push), undo=Operator(lambda: history.go(-1)), redo=Operator(lambda: history.go(1))))


bpy = types.ModuleType("bpy")
bpy.app = types.ModuleType("bpy.app")
bpy.app.handlers = types.ModuleType("bpy.app.handlers")
bpy.app.handlers.persistent = lambda f: f
mathutils = types.ModuleType("mathutils")
mathutils.Vector = tuple
sys.modules.update({"bpy": bpy, "bpy.app": bpy.app, "bpy.app.handlers": bpy.app.handlers, "bmesh": types.ModuleType("bmesh"), "mathutils": mathutils})
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2] / "plugins" / "blender"))

from fuse_bridge import actions, plan  # noqa: E402
from fuse_bridge.actions import Refused  # noqa: E402


class FingerprintTests(unittest.TestCase):
    def test_a_mesh_shared_by_many_objects_is_read_once(self):
        tree = Mesh(1000)
        forest = scene("Scene", *(thing(f"Tree {i}", tree) for i in range(200)))
        plan.fingerprint(forest)
        self.assertEqual(tree.reads, 1)
        self.assertTrue(tree.is_filled_at_once)

    def test_moving_one_vertex_changes_it_and_moving_it_back_restores_it(self):
        first, second = Mesh(1000), Mesh(1000)
        both = scene("Scene", thing("A", first), thing("B", second), thing("C", second))
        before = plan.fingerprint(both)
        self.assertEqual(plan.fingerprint(both), before)
        for at in (0, 1499, 2999):
            old, second.coordinates[at] = second.coordinates[at], second.coordinates[at] + 0.001
            self.assertNotEqual(plan.fingerprint(both), before)
            second.coordinates[at] = old
            self.assertEqual(plan.fingerprint(both), before)

    def test_a_mesh_without_vertices_has_one_too(self):
        self.assertEqual(plan.fingerprint(scene("Scene", thing("A", Mesh(0)))), plan.fingerprint(scene("Scene", thing("A", Mesh(0)))))


def move(x):
    return {"action": "move", "arguments": {"object": "Cube", "x": x}}


def surface_tree(node):
    ns = types.SimpleNamespace
    kind = "OUTPUT_WORLD" if node.type == "BACKGROUND" else "OUTPUT_MATERIAL"
    link = ns(from_node=node, is_muted=False, is_valid=True)
    surface = ns(name="Surface", identifier="Surface", is_linked=True, links=[link])
    output = ns(type=kind, name="Output", is_active_output=True, inputs=Named([surface]))
    return ns(nodes=[node, output], links=[link])


class PlanTests(unittest.TestCase):
    def refused(self, code, command, request=None):
        with self.assertRaises(Refused) as caught:
            command(request or {})
        self.assertEqual(caught.exception.code, code)

    def test_a_plan_stops_when_another_scene_is_opened_and_what_it_did_can_be_undone(self):
        cube, other = thing("Cube", Mesh(8)), thing("Cube", Mesh(8))
        first, second = scene("Scene", cube), scene("Scene.001", other)
        open_blender(first, second)
        plans = plan.Plans()
        plans.start({"steps": [move(1), move(2)]})
        plans.step({"step": move(1)})
        bpy.context.scene = second
        self.refused("switched", plans.step, {"step": move(2)})
        self.assertEqual((cube.location[0], other.location[0]), (1, 0))
        plans.finish({})
        # Nothing is touched while the other scene is open.
        self.refused("changed", plans.undo)
        self.assertEqual(cube.location[0], 1)
        bpy.context.scene = first
        plans.undo({})
        self.assertEqual(cube.location[0], 0)

    def test_a_plan_whose_scene_is_gone_is_not_undone(self):
        cube, other = thing("Cube", Mesh(8)), thing("Cube", Mesh(8))
        first, second = scene("Scene", cube), scene("Scene.001", other)
        open_blender(first, second)
        plans = plan.Plans()
        plans.start({"steps": [move(1)]})
        plans.step({"step": move(1)})
        bpy.context.scene = second
        bpy.data.scenes.remove(first)
        plans.finish({})
        self.refused("changed", plans.undo)
        self.assertEqual(other.location[0], 0)

    def test_undo_does_not_run_in_an_identical_scene(self):
        cube, other = thing("Cube", Mesh(8)), thing("Cube", Mesh(8))
        first, second = scene("Scene", cube), scene("Scene.001", other)
        other.location[0] = 1
        open_blender(first, second)
        undos = []
        undo = bpy.ops.ed.undo
        bpy.ops.ed.undo = Operator(lambda: undos.append(True) or undo())
        plans = plan.Plans()
        plans.start({"steps": [move(1)]})
        plans.step({"step": move(1)})
        plans.finish({})
        bpy.context.scene = second
        self.refused("changed", plans.undo)
        self.assertEqual(undos, [])
        self.assertEqual((cube.location[0], other.location[0]), (1, 1))
        bpy.context.scene = first
        plans.undo({})
        self.assertEqual((cube.location[0], other.location[0]), (0, 1))

    def test_undo_keeps_edits_after_the_last_step_before_finish(self):
        cube, other = thing("Cube", Mesh(8)), thing("Other", Mesh(8))
        open_blender(scene("Scene", cube, other))
        plans = plan.Plans()
        plans.start({"steps": [move(1)]})
        plans.step({"step": move(1)})
        other.location[0] = 42
        self.refused("changed", plans.undo)
        self.assertEqual((cube.location[0], other.location[0]), (1, 42))

    def test_an_edit_between_steps_does_not_become_part_of_the_plan(self):
        cube, other = thing("Cube", Mesh(8)), thing("Other", Mesh(8))
        open_blender(scene("Scene", cube, other))
        plans = plan.Plans()
        plans.start({"steps": [move(1), move(2)]})
        plans.step({"step": move(1)})
        other.location[0] = 42
        self.refused("changed", plans.step, {"step": move(2)})
        plans.finish({})
        self.refused("changed", plans.undo)
        self.assertEqual((cube.location[0], other.location[0]), (1, 42))

    def test_reload_changes_the_document_even_with_identical_descriptions(self):
        plans = plan.Plans()
        def describe():
            cube = thing("Cube", Mesh(8))
            cube.rotation_mode, cube.dimensions, cube.visible_get = "XYZ", (1, 1, 1), lambda: True
            open_blender(scene("Scene", cube))
            bpy.context.view_layer.objects.append(cube)
            return plans.describe({})
        first = describe()
        plans.forget()
        second = describe()
        self.assertEqual(first["text"], second["text"])
        self.assertNotEqual(first["document"], second["document"])
        self.refused("moved", plans.start, {"steps": [move(1)], "document": first["document"]})

    def test_adding_text_uses_only_the_open_scene(self):
        for shared in (True, False):
            with self.subTest(shared=shared):
                a, b = scene("A"), scene("B")
                open_blender(a, b)
                def collection(*scenes):
                    def link(obj):
                        obj.users_scene = scenes
                        for target in scenes:
                            target.objects.append(obj)
                    return types.SimpleNamespace(is_editable=True, objects=types.SimpleNamespace(link=link), children_recursive=[])
                active = collection(a, b) if shared else collection(a)
                a.collection, b.collection = collection(a), collection(b)
                a.collection.children_recursive = [active]
                if shared:
                    b.collection.children_recursive = [active]
                bpy.context.view_layer.active_layer_collection = types.SimpleNamespace(collection=active)
                bpy.data.curves = types.SimpleNamespace(new=lambda *args: types.SimpleNamespace(is_editable=True, extrude=0))
                def new(name, data):
                    obj = thing(name, data)
                    obj.type = "FONT"
                    return obj
                bpy.data.objects = Named()
                bpy.data.objects.new = new
                add = {"action": "add_text", "arguments": {"name": "Test", "text": "Demo", "x": 0, "y": 0, "z": 0}}
                change = {"action": "move", "arguments": {"object": "Test", "x": 20}}
                plans = plan.Plans()
                plans.start({"steps": [add, change]})
                plans.step({"step": add})
                self.assertEqual([obj.name for obj in b.objects], [])
                plans.step({"step": change})
                self.assertEqual(a.objects[0].location[0], 20)

    def test_animated_data_is_checked_only_for_the_fields_being_written(self):
        ns = types.SimpleNamespace
        for kind, action, args, path in [("LIGHT", "set_light", {"power": 900}, "energy"),
                                         ("LIGHT", "set_light", {"color": "#FFFFFF"}, "color"),
                                         ("CAMERA", "set_lens", {"millimeters": 30}, "lens"),
                                         ("FONT", "set_text", {"text": "Demo"}, "body")]:
            for source in ("action", "layer", "driver", "strip", "unrelated"):
                with self.subTest(kind=kind, path=path, source=source):
                    curves = [ns(data_path="unrelated" if source == "unrelated" else path)]
                    animation = ns(action=None, drivers=[], nla_tracks=[], action_slot_handle=1)
                    if source == "driver":
                        animation.drivers = curves
                    elif source == "strip":
                        animation.nla_tracks = [ns(strips=[ns(action=ns(fcurves=curves))])]
                    elif source == "layer":
                        bag = ns(slot_handle=1, fcurves=curves)
                        animation.action = ns(layers=[ns(strips=[ns(channelbags=[bag])])])
                    else:
                        animation.action = ns(fcurves=curves)
                    data = ns(type="POINT", is_editable=True, users=1, energy=25, color=[0, 0, 0],
                              lens=50, body="Old", size=1, extrude=0, animation_data=animation)
                    obj = thing("Target", data)
                    obj.type = kind
                    room = scene("Room", obj)
                    open_blender(room)
                    step = {"action": action, "arguments": {"object": obj.name, **args}}
                    plans = plan.Plans()
                    if source == "unrelated":
                        plans.start({"steps": [step]})
                        plans.step({"step": step})
                        continue
                    old = getattr(data, path)
                    with self.assertRaises(Refused) as caught:
                        plans.start({"steps": [step]})
                        plans.step({"step": step})
                    self.assertEqual(caught.exception.code, "animated")
                    self.refused("closed", plans.finish)
                    self.refused("animated", lambda s: actions.run(room, None, s), step)
                    self.assertEqual(getattr(data, path), old)

    def test_invalid_color_stops_the_whole_plan(self):
        cube = thing("Cube", Mesh(8))
        open_blender(scene("Room", cube))
        for color in ("#FFFFFF\n", "#FF 0FF", "#+0FF00"):
            bad = {"action": "set_material", "arguments": {"object": "Cube", "color": color}}
            self.refused("bad", plan.Plans().start, {"steps": [move(1), bad]})
            self.assertEqual(cube.location[0], 0)

    def test_animated_objects_are_not_deleted_or_edited(self):
        for animation in (dict(action=True), dict(drivers=[1]), dict(nla_tracks=[1])):
            for action in ("delete", "smooth"):
                with self.subTest(animation=animation, action=action):
                    cube = thing("Cube", Mesh(8))
                    cube.animation_data = types.SimpleNamespace(**(dict(action=None, drivers=[], nla_tracks=[]) | animation))
                    room = scene("Room", cube)
                    open_blender(room)
                    bpy.data.objects = room.objects
                    step = {"action": action, "arguments": {"object": "Cube"}}
                    plans = plan.Plans()
                    with self.assertRaises(Refused) as caught:
                        plans.start({"steps": [step]})
                        if action == "delete":
                            plans.step({"step": step})
                    self.assertEqual(caught.exception.code, "animated")
                    self.refused("closed", plans.finish)
                    self.refused("animated", lambda s: actions.run(room, None, s), step)
                    self.assertIs(room.objects.get("Cube"), cube)

    def test_edits_cannot_cross_scene_boundaries_through_the_same_object(self):
        cube = thing("Cube", Mesh(8))
        a, b = scene("A", cube), scene("B", cube)
        cube.users_scene = (a, b)
        open_blender(a, b)
        plans = plan.Plans()
        with self.assertRaises(Refused) as caught:
            plans.start({"steps": [move(1)]})
            plans.step({"step": move(1)})
        self.assertEqual(caught.exception.code, "shared")
        self.assertEqual(b.objects[0].location[0], 0)
        self.refused("shared", lambda s: actions.run(a, None, s), move(1))

    def test_scrubbing_and_read_only_render_status_do_not_block_the_plan(self):
        cube = thing("Cube", Mesh(8))
        room = scene("Room", cube)
        ns = types.SimpleNamespace
        room.render = ns(status=1, bl_rna=ns(properties=[ns(identifier="status", type="INT", is_readonly=True)]))
        room.frame_current = 1
        open_blender(room)
        plans = plan.Plans()
        plans.start({"steps": [move(1), move(2)]})
        plans.step({"step": move(1)})
        room.frame_current, room.render.status = 10, 2
        plans.step({"step": move(2)})
        plans.finish({})
        plans.undo({})
        self.assertEqual(cube.location[0], 0)

    def test_timing_and_light_edits_stop_steps_and_undo(self):
        ns = types.SimpleNamespace
        for field, value in (("fps", 48), ("fps_base", 2), ("frame_end", 400), ("frame_start", 10), ("frame_step", 2),
                             ("spot_size", 1.2), ("spot_blend", 0.75), ("shadow_soft_size", 0.8), ("diffuse_factor", 0.5)):
            for after in (False, True):
                with self.subTest(field=field, after=after):
                    cube = thing("Cube", Mesh(8))
                    light = thing("Lamp", ns(type="SPOT", energy=100, color=(1, 1, 1), spot_size=0.6,
                                             spot_blend=0.2, shadow_soft_size=0.3, diffuse_factor=1.0))
                    light.type = "LIGHT"
                    light.data.bl_rna = ns(properties=[ns(identifier="diffuse_factor", type="FLOAT", is_readonly=False)])
                    room = scene("Room", cube, light)
                    room.frame_start, room.frame_end, room.frame_step = 1, 200, 1
                    room.render = ns(fps=24, fps_base=1)
                    open_blender(room)
                    plans = plan.Plans()
                    plans.start({"steps": [move(1), move(2)]})
                    plans.step({"step": move(1)})
                    if after:
                        plans.finish({})
                    settings = next(s for s in (room, room.render, light.data) if hasattr(s, field))
                    setattr(settings, field, value)
                    if after:
                        self.refused("changed", plans.undo)
                    else:
                        self.refused("changed", plans.step, {"step": move(2)})
                    self.assertEqual((cube.location[0], getattr(settings, field)), (1, value))

    def test_render_output_changes_block_further_steps_and_undo(self):
        for field, value in (("film_transparent", True), ("engine", "CYCLES"), ("filepath", "//changed"),
                             ("file_format", "JPEG"), ("color_mode", "RGB")):
            for after in (False, True):
                with self.subTest(field=field, after=after):
                    cube = thing("Cube", Mesh(8))
                    room = scene("Room", cube)
                    image = types.SimpleNamespace(file_format="PNG", color_mode="RGBA")
                    room.render = types.SimpleNamespace(film_transparent=False, engine="BLENDER_EEVEE",
                                                        filepath="//test", image_settings=image)
                    open_blender(room)
                    plans = plan.Plans()
                    plans.start({"steps": [move(1), move(2)]})
                    plans.step({"step": move(1)})
                    if after:
                        plans.finish({})
                    settings = image if hasattr(image, field) else room.render
                    setattr(settings, field, value)
                    if after:
                        self.refused("changed", plans.undo)
                    else:
                        self.refused("changed", plans.step, {"step": move(2)})
                    self.assertEqual((cube.location[0], getattr(settings, field)), (1, value))

    def test_render_edits_stop_steps_and_undo(self):
        for field in ("resolution_x", "resolution_y", "resolution_percentage", "pixel_aspect_x", "border_max_y"):
            for after in (False, True):
                with self.subTest(field=field, after=after):
                    cube = thing("Cube", Mesh(8))
                    room = scene("Room", cube)
                    room.render = types.SimpleNamespace(resolution_x=1920, resolution_y=1080, resolution_percentage=100,
                                                        pixel_aspect_x=1, border_max_y=1)
                    open_blender(room)
                    plans = plan.Plans()
                    plans.start({"steps": [move(1), move(2)]})
                    plans.step({"step": move(1)})
                    if after:
                        plans.finish({})
                    setattr(room.render, field, getattr(room.render, field) / 2)
                    if after:
                        self.refused("changed", plans.undo)
                    else:
                        self.refused("changed", plans.step, {"step": move(2)})
                    self.assertEqual(cube.location[0], 1)

    def test_only_a_simple_connected_surface_is_edited(self):
        ns = types.SimpleNamespace
        black = (0, 0, 0, 1)
        for world in (False, True):
            for kind in ("extra", "unlinked", "muted", "inactive", "simple"):
                with self.subTest(world=world, kind=kind):
                    color = "Color" if world else "Base Color"
                    socket = ns(is_linked=False, default_value=black)
                    node = ns(type="BACKGROUND" if world else "BSDF_PRINCIPLED", inputs={color: socket})
                    tree = surface_tree(node)
                    if kind == "extra":
                        linked = ns(type=node.type, inputs={color: ns(is_linked=True, default_value=black)})
                        tree = surface_tree(linked)
                        tree.nodes.insert(0, node)
                    elif kind == "unlinked":
                        tree.links.clear()
                        tree.nodes[-1].inputs[0].is_linked = False
                    elif kind == "muted":
                        tree.links[0].is_muted = True
                    elif kind == "inactive":
                        tree.nodes[-1].is_active_output = False
                    cube = thing("Cube", Mesh(8))
                    room = scene("Room", cube)
                    look = ns(name="Mix", node_tree=tree, color=black[:3], diffuse_color=black, users=1, is_editable=True)
                    cube.data.materials, cube.active_material = [look], look
                    if world:
                        room.world = look
                    open_blender(room)
                    step = {"action": "set_background" if world else "set_material", "arguments": {"color": "#FF0000"}}
                    if not world:
                        step["arguments"]["object"] = "Cube"
                    if kind == "simple":
                        actions.check(room, [step])
                        actions.run(room, None, step)
                        self.assertEqual(socket.default_value, (1, 0, 0, 1))
                    else:
                        with self.subTest(stage="preflight"):
                            self.refused("shader", lambda request: actions.check(room, [move(1), request]), step)
                        self.refused("shader", lambda request: actions.run(room, None, request), step)
                        if not world:
                            self.assertIsNone(actions.shader(look))
                        self.assertEqual((socket.default_value, look.color, look.diffuse_color), (black, black[:3], black))

    def test_camera_framing_changes_stop_steps_and_undo(self):
        for field, value in (("ortho_scale", 20), ("type", "PERSP"), ("shift_x", 1), ("clip_end", 900)):
            for after in (False, True):
                with self.subTest(field=field, after=after):
                    cube = thing("Cube", Mesh(8))
                    cam = thing("Camera", types.SimpleNamespace(type="ORTHO", ortho_scale=10, lens=50, shift_x=0, clip_end=100))
                    cam.type = "CAMERA"
                    room = scene("Room", cube, cam)
                    room.camera = cam
                    open_blender(room)
                    plans = plan.Plans()
                    plans.start({"steps": [move(1), move(2)]})
                    plans.step({"step": move(1)})
                    if after:
                        plans.finish({})
                    setattr(cam.data, field, value)
                    if after:
                        self.refused("changed", plans.undo)
                    else:
                        self.refused("changed", plans.step, {"step": move(2)})
                    self.assertEqual(cube.location[0], 1)

    def test_changing_the_active_camera_stops_later_steps_and_undo(self):
        for after in (False, True):
            for clear in (False, True):
                with self.subTest(after=after, clear=clear):
                    cube = thing("Cube", Mesh(8))
                    a, b = (thing(name, types.SimpleNamespace(lens=50)) for name in ("A", "B"))
                    a.type = b.type = "CAMERA"
                    studio = scene("Studio", cube, a, b)
                    studio.camera = a
                    open_blender(studio)
                    plans = plan.Plans()
                    plans.start({"steps": [move(1), move(2)]})
                    plans.step({"step": move(1)})
                    if after:
                        plans.finish({})
                    studio.camera = None if clear else b
                    if after:
                        self.refused("changed", plans.undo)
                    else:
                        self.refused("changed", plans.step, {"step": move(2)})
                    self.assertEqual(cube.location[0], 1)
                    self.assertIs(studio.camera, None if clear else b)

    def test_blank_object_names_are_refused_before_the_first_move(self):
        cube = thing("Cube", Mesh(8))
        open_blender(scene("Room", cube))
        add = {"action": "add_object", "arguments": {"kind": "cube", "x": 0, "y": 0, "z": 0, "name": " "}}
        plans = plan.Plans()
        self.refused("bad", plans.start, {"steps": [move(1), add]})
        self.refused("closed", plans.step, {"step": move(1)})
        self.assertEqual(cube.location[0], 0)

    def test_undo_and_later_steps_protect_small_edits_in_every_scene(self):
        for after in (True, False):
            for in_other in (True, False):
                with self.subTest(after=after, in_other=in_other):
                    cube, other = thing("Cube", Mesh(8)), thing("Other", Mesh(8))
                    open_blender(scene("A", cube), scene("B", other))
                    plans = plan.Plans()
                    plans.start({"steps": [move(1), move(2)]})
                    plans.step({"step": move(1)})
                    if after:
                        plans.finish({})
                    edited = other if in_other else cube
                    edited.location[1] = 0.000004
                    if after:
                        self.refused("changed", plans.undo)
                    else:
                        self.refused("changed", plans.step, {"step": move(2)})
                    self.assertEqual((cube.location[0], edited.location[1]), (1, 0.000004))

    def test_mixed_resize_is_refused_before_the_first_move(self):
        for axis in ("width", "depth", "height"):
            cube = thing("Cube", Mesh(8))
            open_blender(scene("Room", cube))
            plans = plan.Plans()
            steps = [move(1), {"action": "resize", "arguments": {"object": "Cube", axis: 3, "factor": 2}}]
            with self.assertRaises(Refused) as caught:
                plans.start({"steps": steps})
                for step in steps:
                    plans.step({"step": step})
            self.assertEqual(caught.exception.code, "bad")
            self.assertEqual(cube.location[0], 0)
            self.refused("closed", plans.finish)

    def test_global_undo_checks_read_shared_geometry_once_per_snapshot(self):
        shared = Mesh(8)
        open_blender(scene("A", thing("One", shared)), scene("B", thing("Two", shared)))
        self.assertEqual(set(plan.file_state()), {"A", "B"})
        self.assertEqual(shared.reads, 1)

    def test_background_changes_only_the_open_scene_even_when_the_world_is_shared(self):
        first, second = scene("A"), scene("B")
        inputs = {"Color": types.SimpleNamespace(is_linked=False, default_value=(0, 0, 0, 1)),
                  "Strength": types.SimpleNamespace(is_linked=False, default_value=1)}
        tree = surface_tree(types.SimpleNamespace(type="BACKGROUND", inputs=inputs))
        world = types.SimpleNamespace(name="Sky", color=(0, 0, 0), node_tree=tree, is_editable=True, users=2)
        world.copy = lambda: copy.deepcopy(world)
        first.world = second.world = world
        open_blender(first, second)
        actions.set_background(first, None, {"color": "#FFFFFF", "strength": 3})
        self.assertEqual(tuple(first.world.color), (1, 1, 1))
        self.assertEqual(first.world.node_tree.nodes[0].inputs["Strength"].default_value, 3)
        self.assertEqual(tuple(second.world.color), (0, 0, 0))
        self.assertEqual(inputs["Color"].default_value, (0, 0, 0, 1))
        self.assertEqual(inputs["Strength"].default_value, 1)

    def test_undo_protects_edits_in_other_scenes_with_or_without_an_undo_entry(self):
        for pushed in (False, True):
            cube, other = thing("Cube", Mesh(8)), thing("Other", Mesh(8))
            open_blender(scene("A", cube), scene("B", other))
            plans = plan.Plans()
            plans.start({"steps": [move(1)]})
            plans.step({"step": move(1)})
            plans.finish({})
            other.location[0] = 42
            if pushed:
                bpy.ops.ed.undo_push(message="My edit")
            self.refused("changed", plans.undo)
            self.assertEqual((cube.location[0], other.location[0]), (1, 42))

    def test_a_linked_background_strength_refuses_the_whole_step(self):
        world = types.SimpleNamespace(name="Sky", color=(0, 0, 0), is_editable=True)
        inputs = {"Color": types.SimpleNamespace(is_linked=False), "Strength": types.SimpleNamespace(is_linked=True)}
        world.node_tree = surface_tree(types.SimpleNamespace(type="BACKGROUND", inputs=inputs))
        room = scene("Room")
        room.world = world
        self.refused("shader", lambda values: actions.set_background(room, None, values), {"color": "#FFFFFF", "strength": 2})
        self.assertEqual(world.color, (0, 0, 0))

    def test_a_step_that_is_refused_has_changed_nothing(self):
        sheet = thing("Sheet", Mesh(4))
        sheet.dimensions, sheet.scale = (2.0, 2.0, 0.0), [1.0, 1.0, 1.0]
        socket = lambda value, is_linked=False: types.SimpleNamespace(default_value=value, is_linked=is_linked)
        inputs = {"Base Color": socket((1, 1, 1, 1)), "Metallic": socket(0), "Roughness": socket(0.5, is_linked=True)}
        node = types.SimpleNamespace(type="BSDF_PRINCIPLED", inputs=inputs)
        look = types.SimpleNamespace(name="Look", users=1, is_editable=True, node_tree=surface_tree(node))
        sheet.data.materials, sheet.active_material = [look], look
        open_blender(scene("Scene", sheet))
        plans = plan.Plans()
        steps = [{"action": "resize", "arguments": {"object": "Sheet", "width": 4, "height": 1}},
                 {"action": "set_material", "arguments": {"object": "Sheet", "color": "#FF0000", "roughness": 0.1}}]
        for step, code in zip(steps, ("flat", "shader")):
            self.refused(code, lambda request: actions.run(bpy.context.scene, bpy.context.view_layer, request), step)
        self.assertEqual(sheet.scale, [1.0, 1.0, 1.0])
        self.assertEqual(inputs["Base Color"].default_value, (1, 1, 1, 1))

    def test_ambiguous_display_names_never_move_a_different_object(self):
        for names in [('A"B', "A'B"), ("A\nB", "A\\nB"), ("A" * 81, "A" * 80)]:
            with self.subTest(names=names):
                active, other = [thing(name, Mesh(8)) for name in names]
                active.select_get = lambda: True
                other.location[0] = 8
                open_blender(scene("Room", active, other))
                for obj in [active, other]:
                    obj.dimensions, obj.rotation_mode, obj.visible_get = (2, 2, 2), "XYZ", lambda: True
                    bpy.context.view_layer.objects.append(obj)
                bpy.context.view_layer.objects.active = active
                plans = plan.Plans()
                row = next(line for line in plans.describe({})["text"].splitlines() if "; active" in line)
                name = row.split('"')[1]
                step = {"action": "move", "arguments": {"object": name, "x": 15}}
                with self.assertRaises(Refused) as caught:
                    plans.start({"steps": [step]})
                    plans.step({"step": step})
                self.assertEqual(caught.exception.code, "missing")
                self.assertEqual((active.location[0], other.location[0]), (0, 8))

    def test_solid_material_edits_protect_the_next_step_and_undo(self):
        ns = types.SimpleNamespace
        class Inputs(dict):
            def __iter__(self):
                return iter(self.values())
        for field in ("roughness", "metallic"):
            with self.subTest(field=field):
                key = field.capitalize()
                socket = ns(identifier=key, is_linked=False, default_value=0.5)
                node = ns(type="BSDF_PRINCIPLED", name="Shader", inputs=Inputs({key: socket}))
                material = ns(name="M", diffuse_color=(1, 1, 1, 1), roughness=0.25, metallic=0.25,
                              users=1, is_editable=True, node_tree=surface_tree(node))
                cube = thing("Cube", ns(materials=[material], users=1, is_editable=True, body="Text", size=1, extrude=0))
                cube.type = "FONT"
                cube.material_slots = [ns(material=material)]
                cube.active_material = material
                open_blender(scene("Room", cube))
                plans = plan.Plans()
                step = {"action": "set_material", "arguments": {"object": "Cube", field: 0.6}}
                plans.start({"steps": [move(2), step]})
                plans.step({"step": move(2)})
                setattr(material, field, 0.75)
                self.refused("changed", plans.step, {"step": step})
                self.refused("changed", plans.undo)
                self.assertEqual((getattr(material, field), socket.default_value, cube.location[0]), (0.75, 0.5, 2))

    def test_deleted_targets_are_refused_before_any_step(self):
        def delete(name):
            return {"action": "delete", "arguments": {"object": name}}
        def add(name):
            return {"action": "add_text", "arguments": {"name": name, "text": "Demo", "x": 0, "y": 0, "z": 0}}
        for steps in ([delete("Cube"), move(1)], [move(1), delete("Cube"), delete("Cube")],
                      [delete("Cube"), add("Other"), move(2)],
                      [delete("Cube"), add("Cube"), delete("Cube"), move(2)],
                      [add("New"), delete("New"), delete("New")],
                      [delete("A'B"), delete('A"B')], [delete('A"B'), delete("A'B")]):
            with self.subTest(steps=steps):
                room = scene("Room", thing("Cube", Mesh(8)), thing('A"B', Mesh(8)))
                open_blender(room)
                bpy.data.objects = {o.name: o for o in room.objects}
                plans = plan.Plans()
                self.refused("missing", plans.start, {"steps": steps})
                self.refused("closed", plans.step, {"step": steps[0]})
                self.assertEqual(len(room.objects), 2)
                self.assertEqual(room.objects[0].location[0], 0)
        plan.Plans().start({"steps": [delete("Cube"), add("Cube"), move(1)]})
        plan.Plans().start({"steps": [add("New"), delete("New"), add("New"), delete("New")]})

    def test_delta_edits_protect_the_next_step_and_undo(self):
        for field in ["delta_location", "delta_rotation_euler", "delta_rotation_quaternion", "delta_scale"]:
            with self.subTest(field=field):
                cube, other = thing("Cube", Mesh(8)), thing("Other", Mesh(8))
                setattr(other, field, [0.0] * (4 if field.endswith("quaternion") else 3))
                open_blender(scene("Room", cube, other))
                plans = plan.Plans()
                plans.start({"steps": [move(1), move(2)]})
                plans.step({"step": move(1)})
                getattr(other, field)[0] = 50.0
                self.refused("changed", plans.step, {"step": move(2)})
                self.refused("changed", plans.undo)
                self.assertEqual((cube.location[0], getattr(other, field)[0]), (1, 50))

    def test_taken_names_are_refused_before_allocating_any_data(self):
        for action, args in [("add_text", {"text": "Demo"}), ("add_object", {"kind": "cube"}), ("add_light", {"kind": "point"})]:
            with self.subTest(action=action):
                cube = thing("Cube", Mesh(8))
                room = scene("Room", cube)
                open_blender(room)
                bpy.data.objects = {"Cube": cube}
                allocated = []
                def make(*args):
                    allocated.append(args)
                    return types.SimpleNamespace(users=0)
                bpy.data.curves = bpy.data.lights = bpy.data.meshes = types.SimpleNamespace(new=make)
                shape = types.SimpleNamespace(to_mesh=lambda mesh: None, free=lambda: None)
                actions.bmesh.new = lambda: shape
                actions.bmesh.ops = types.SimpleNamespace(create_cube=lambda shape, size: None)
                add = {"action": action, "arguments": {"name": "Cube", "x": 0, "y": 0, "z": 0, **args}}
                plans = plan.Plans()
                with self.assertRaises(Refused) as caught:
                    plans.start({"steps": [move(1), add]})
                    plans.step({"step": move(1)})
                    plans.step({"step": add})
                self.assertEqual(caught.exception.code, "taken")
                self.assertEqual(allocated, [])
                self.assertEqual(cube.location[0], 0)
                self.refused("taken", lambda step: actions.run(room, None, step), add)
                self.assertEqual(allocated, [])
                bpy.data.objects = {}
                self.refused("taken", plans.start, {"steps": [add, add]})

    def test_an_object_is_found_by_the_name_it_was_described_with(self):
        screen, other = thing('Screen 24"', Mesh(8)), thing("Other", Mesh(8))
        screen.dimensions = other.dimensions = (1.0, 1.0, 1.0)
        first = scene("Scene", screen, other)
        open_blender(first)
        plans = plan.Plans()
        step = {"action": "move", "arguments": {"object": "Screen 24'", "x": 3}}
        plans.start({"steps": [step]})
        plans.step({"step": step})
        plans.finish({})
        self.assertEqual((screen.location[0], other.location[0]), (3, 0))
        # With that very name on another object, that one is meant; with two that read the same, nobody knows.
        first.objects.append(thing("Screen 24'", Mesh(8)))
        self.assertIs(actions.find(first, {"object": "Screen 24'"}), first.objects[2])
        first.objects[2].name = 'Lamp "A"'
        first.objects.append(thing("Lamp 'A\"", Mesh(8)))
        self.refused("missing", lambda request: actions.find(first, request), {"object": "Lamp 'A'"})


if __name__ == "__main__":
    unittest.main()
