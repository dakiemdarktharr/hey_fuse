"""Test helper: starts the add-on in an empty Blender and plays the user by running snippets the test drops in a folder."""
import os
import sys

import bpy

here = os.environ["FUSE_TEST_FOLDER"]
sys.path.insert(0, os.environ["FUSE_TEST_ADDON"])
import fuse_bridge

fuse_bridge.register()


def play():
    task = os.path.join(here, "user.py")
    if os.path.exists(task):
        with open(task, encoding="utf-8") as file:
            code = file.read()
        os.remove(task)
        scope = {"bpy": bpy, "result": ""}
        try:
            with bpy.context.temp_override(window=bpy.context.window_manager.windows[0]):
                exec(code, scope)
        except Exception as error:
            scope["result"] = f"ERROR {error}"
        with open(os.path.join(here, "user.tmp"), "w", encoding="utf-8") as file:
            file.write(str(scope["result"]))
        os.replace(os.path.join(here, "user.tmp"), os.path.join(here, "user.out"))
    return 0.05


bpy.app.timers.register(play, persistent=True)
