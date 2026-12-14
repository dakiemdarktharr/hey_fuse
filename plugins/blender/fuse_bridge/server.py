"""One JSON line in, one JSON line out, over a localhost socket. Work runs on Blender's main thread."""

import hmac
import json
import os
import queue
import secrets
import socket
import threading
import traceback

from .actions import Refused

MAX_REQUEST = 256 * 1024
READ_SECONDS = 5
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
            try:
                connection, _ = self._socket.accept()
            except OSError:
                return  # closed
            with connection:
                try:
                    connection.settimeout(READ_SECONDS)
                    reply = self._serve(connection)
                    if reply is not None:
                        connection.sendall(json.dumps(reply).encode("utf-8") + b"\n")
                except OSError:
                    pass  # the caller went away

    def _serve(self, connection):
        data = b""
        while not data.endswith(b"\n"):
            part = connection.recv(65536)
            if not part or len(data) + len(part) > MAX_REQUEST:
                return None
            data += part
        try:
            request = json.loads(data)
            token = request.pop("token")
            if not hmac.compare_digest(token.encode(), self._token.encode()):
                return None
        except (ValueError, KeyError, AttributeError, TypeError):
            return None
        job = Job(request)
        self._jobs.put(job)
        if not job.done.wait(WORK_SECONDS):
            with job.lock:
                if not job.started:
                    job.given_up = True
                    return {"ok": False, "code": "busy", "name": "", "detail": "Blender did not get to the request in time"}
            job.done.wait()
        return job.reply
