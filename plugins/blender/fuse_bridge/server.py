"""One JSON line in, one JSON line out, over a localhost socket. Work runs on Blender's main thread."""

import hmac
import json
import os
import queue
import re
import secrets
import select
import socket
import threading
import time
import traceback

from .actions import Refused

MAX_REQUEST = 256 * 1024
TOKEN_FIRST = re.compile(rb'\s*\{\s*"token"\s*:\s*"([0-9a-f]{64})"\s*,')
READ_SECONDS = 5  # for a whole request
WORK_SECONDS = 20


def bridge_folder():
    return os.environ.get("FUSE_BRIDGE_FOLDER") or os.path.join(os.environ["LOCALAPPDATA"], "Fuse", "blender")


class Job:
    def __init__(self, request):
        self.request = request
        self.reply = None
        self.lock = threading.Lock()
        self.started = False
        self.given_up = False
        self.done = threading.Event()


class Server:
    def __init__(self):
        self._token = secrets.token_hex(32)
        self._jobs = queue.Queue()
        self._closed = False
        self._socket = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self._socket.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
        self._socket.bind(("127.0.0.1", 0))
        self._socket.listen(4)
        folder = bridge_folder()
        os.makedirs(folder, exist_ok=True)
        self._file = os.path.join(folder, f"{os.getpid()}.json")
        with open(self._file, "w", encoding="utf-8") as file:
            json.dump({"port": self._socket.getsockname()[1], "token": self._token, "pid": os.getpid()}, file)
        threading.Thread(target=self._accept, name="Fuse bridge", daemon=True).start()

    def close(self):
        self._closed = True
        self._socket.close()
        if os.path.exists(self._file):
            os.remove(self._file)

    def run_waiting(self, answer):
        """Runs on the main thread."""
        while True:
            try:
                job = self._jobs.get_nowait()
            except queue.Empty:
                return
            with job.lock:
                if job.given_up:
                    continue
                job.started = True
            try:
                job.reply = {"ok": True, **(answer(job.request) or {})}
            except Refused as refusal:
                job.reply = {"ok": False, "code": refusal.code, "name": refusal.name, "detail": str(refusal)}
            except Exception as error:
                traceback.print_exc()
                job.reply = {"ok": False, "code": "failed", "name": "", "detail": f"{type(error).__name__}: {error}"}
            job.done.set()

    def _accept(self):
        while True:
            # Nothing a caller does may end this loop: without it the bridge is gone until Blender restarts.
            try:
                connection, _ = self._socket.accept()
            except OSError:
                if self._closed:
                    return
                time.sleep(0.1)  # that caller gave up before being let in
                continue
            try:
                with connection:
                    reply = self._serve(connection)
                    if reply is not None:
                        connection.settimeout(READ_SECONDS)
                        connection.sendall(json.dumps(reply).encode("utf-8") + b"\n")
            except OSError:
                pass  # the caller went away
            except Exception:
                traceback.print_exc()

    def _serve(self, connection):
        data = b""
        deadline = time.monotonic() + READ_SECONDS
        while not data.endswith(b"\n"):
            left = deadline - time.monotonic()
            if left <= 0:
                return None
            connection.settimeout(left)
            part = connection.recv(65536)
            if not part or len(data) + len(part) > MAX_REQUEST:
                return None
            data += part
        # Fuse puts the token first, so a stranger's text is never parsed.
        token = TOKEN_FIRST.match(data)
        if token is None or not hmac.compare_digest(token.group(1), self._token.encode()):
            return None
        try:
            request = json.loads(data)
        except (ValueError, RecursionError):
            return None
        job = Job(request)
        self._jobs.put(job)
        deadline = time.monotonic() + WORK_SECONDS
        while not job.done.wait(0.1):
            left = has_left(connection)
            if left or time.monotonic() > deadline:
                with job.lock:
                    if not job.started:
                        job.given_up = True
                        return None if left else {"ok": False, "code": "busy", "name": "", "detail": "Blender did not get to the request in time"}
                job.done.wait()  # a started request always finishes
        return job.reply


def has_left(connection):
    """True when the caller hung up, so a request it no longer waits for is not started."""
    readable, _, _ = select.select([connection], [], [], 0)
    if not readable:
        return False
    try:
        return connection.recv(1, socket.MSG_PEEK) == b""
    except OSError:
        return True
