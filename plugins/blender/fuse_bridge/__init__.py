"""Lets Fuse change the open scene through a fixed list of actions.

Listens on this computer only. Every request needs a token that is new for each Blender session and readable
only by this Windows user. Requests name an action and plain values; nothing in a request is ever run as code.
"""

import bpy
from bpy.app.handlers import persistent

from .actions import Refused
from .plan import Plans
from .server import Server

_server = None
_plans = Plans()


def _tick():
    if _server is None:
        return None
    _server.run_waiting(_answer)
    _plans.close_abandoned()
    return 0.05


def _answer(request):
    commands = {
        "describe": _plans.describe,
        "start": _plans.start,
        "step": _plans.step,
        "finish": _plans.finish,
        "undo": _plans.undo,
    }
    command = commands.get(request.get("command"))
    if command is None:
        raise Refused("bad", "unknown command")
    return command(request)


@persistent
def _file_loaded(*_):
    _plans.forget()


def register():
    global _server
    if bpy.app.background:
        return
    _server = Server()
    bpy.app.handlers.load_post.append(_file_loaded)
    bpy.app.timers.register(_tick, persistent=True)


def unregister():
    global _server
    if _server is None:
        return
    bpy.app.handlers.load_post.remove(_file_loaded)
    _server.close()
    _server = None
