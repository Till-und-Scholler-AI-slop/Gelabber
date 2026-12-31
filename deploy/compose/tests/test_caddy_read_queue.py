"""After an API restart every client reads its lists again at once.

Reads that wait inside the API cost memory there and fail after two seconds,
so both Caddy sites let only so many through and keep the rest waiting. A real
Caddy runs here in front of a stub API that answers only when told to: the
queue may lose no read, and may hold up nothing but reads.
"""
from __future__ import annotations

import contextlib
import json
import os
import socket
import subprocess
import tempfile
import threading
import unittest
from pathlib import Path

from test_caddy_app_proxy import API_UPSTREAMS, CADDYFILES, _servers
from test_homelab_caddy import _adapt, _find_caddy, _iter_handlers

TIMEOUT = 20
# Longer than the detail of a server with 10,000 members (6 MB).
LONG = 8 * 1024 * 1024
UPGRADE = (
    "Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n"
    "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n"
)


class StubApi:
    """Holds every GET of `/api/held` until `release`, answers the rest.
    The answer to `/api/long` is longer than a connection takes unread."""

    def __init__(self) -> None:
        self.listener = socket.create_server(("127.0.0.1", 0), backlog=1024)
        self.address = "127.0.0.1:%d" % self.listener.getsockname()[1]
        self.release = threading.Event()
        self.held = 0
        self.changed = threading.Condition()
        threading.Thread(target=self._accept, daemon=True).start()

    def _accept(self) -> None:
        while True:
            try:
                connection, _ = self.listener.accept()
            except OSError:
                return
            threading.Thread(target=self._serve, args=(connection,), daemon=True).start()

    def _serve(self, connection: socket.socket) -> None:
        with contextlib.suppress(OSError):  # The test ends with sockets open.
            self._answer(connection)

    def _answer(self, connection: socket.socket) -> None:
        with connection, connection.makefile("rb") as requests:
            while line := requests.readline():
                headers = b""
                while (header := requests.readline()).strip():
                    headers += header.lower()
                if b"upgrade: websocket" in headers:
                    connection.sendall(
                        b"HTTP/1.1 101 Switching Protocols\r\n"
                        b"Connection: Upgrade\r\nUpgrade: websocket\r\n\r\n"
                    )
                    requests.read()
                    return
                if line.startswith(b"GET /api/held "):
                    with self.changed:
                        self.held += 1
                        self.changed.notify_all()
                    self.release.wait(TIMEOUT)
                body = bytes(LONG if line.startswith(b"GET /api/long ") else 2)
                connection.sendall(
                    b"HTTP/1.1 200 OK\r\nContent-Length: %d\r\n\r\n" % len(body) + body
                )

    def wait_for_held(self, count: int) -> bool:
        with self.changed:
            return self.changed.wait_for(lambda: self.held >= count, TIMEOUT)

    def close(self) -> None:
        self.release.set()
        self.listener.close()


class ReadQueueTest(unittest.TestCase):
    def _start(self, caddyfile: Path) -> int:
        """Runs `caddyfile` in front of a stub API; returns its read cap."""
        self.api = StubApi()
        self.addCleanup(self.api.close)
        caddy_bin = _find_caddy()
        adapted = _adapt(caddyfile.read_text(encoding="utf-8"), caddy_bin)
        config = json.loads(
            json.dumps(adapted).replace(API_UPSTREAMS[caddyfile.name], self.api.address)
        )
        caps = {
            proxy["transport"]["max_conns_per_host"]
            for proxy in _iter_handlers(config)
            if "max_conns_per_host" in proxy.get("transport", {})
        }
        self.assertEqual(len(caps), 1, "one cap, on the reads")
        with socket.socket() as free:
            free.bind(("127.0.0.1", 0))
            self.port = free.getsockname()[1]
        for server in _servers(config).values():
            server["listen"] = [f"127.0.0.1:{self.port}"]
            server["automatic_https"] = {"disable": True}
        config["apps"].pop("tls", None)
        config["admin"] = {"disabled": True, "config": {"persist": False}}
        home = tempfile.TemporaryDirectory()
        self.addCleanup(home.cleanup)
        path = Path(home.name) / "caddy.json"
        path.write_text(json.dumps(config), encoding="utf-8")
        caddy = subprocess.Popen(
            [caddy_bin, "run", "--config", str(path)],
            stderr=subprocess.PIPE,
            text=True,
            env={**os.environ, "HOME": home.name, "XDG_DATA_HOME": home.name},
        )
        self.addCleanup(caddy.communicate)
        self.addCleanup(caddy.terminate)
        for line in caddy.stderr:
            if "serving initial configuration" in line:
                return caps.pop()
        self.fail("Caddy did not start")

    def _send(self, method: str, path: str, headers: str = "") -> socket.socket:
        client = socket.create_connection(("127.0.0.1", self.port), timeout=TIMEOUT)
        self.addCleanup(client.close)
        client.sendall(
            f"{method} {path} HTTP/1.1\r\nHost: gelabber.home.arpa\r\n"
            f"Content-Length: 0\r\n{headers}\r\n".encode()
        )
        return client

    @staticmethod
    def _status(client: socket.socket) -> int:
        return int(client.recv(4096).split()[1])

    def test_a_flood_of_reads_waits_in_caddy_and_blocks_nothing_else(self) -> None:
        for caddyfile in CADDYFILES:
            with self.subTest(caddyfile.name):
                cap = self._start(caddyfile)
                # More sockets than the cap, open all the while.
                sockets = [self._send("GET", "/ws", UPGRADE) for _ in range(cap + 10)]
                self.assertEqual({self._status(s) for s in sockets}, {101})

                reads = [self._send("GET", "/api/held") for _ in range(cap + 50)]
                self.assertTrue(self.api.wait_for_held(cap), "the sockets used up the cap")

                for method, path in (
                    ("GET", "/ready"),
                    ("POST", "/api/channels/1/messages"),
                    ("PUT", "/api/attachments/1/upload"),
                    ("GET", "/api/attachments/1?size=400"),
                    ("GET", "/api/avatars/1/a.webp"),
                    ("GET", "/api/server-icons/1/a.webp"),
                    ("GET", "/api/channels/1/live-preview/1"),
                    ("GET", "/api/invites/abc/public/banner"),
                    ("GET", "/api/invites/abc/public/picture"),
                    ("GET", "/api/me/export/download"),
                    ("GET", "/api/gifs/search?q=a"),
                    ("GET", "/api/auth/session"),
                ):
                    self.assertEqual(self._status(self._send(method, path)), 200, path)
                self.assertEqual(
                    self._status(self._send("GET", "/ws", UPGRADE)), 101, "a new socket"
                )
                self.assertEqual(self.api.held, cap)

                self.api.release.set()
                self.assertEqual({self._status(read) for read in reads}, {200})
                self.assertEqual(self.api.held, cap + 50)

    def test_answers_that_nobody_takes_keep_no_place(self) -> None:
        for caddyfile in CADDYFILES:
            with self.subTest(caddyfile.name):
                cap = self._start(caddyfile)
                for _ in range(cap * 2):
                    self._send("GET", "/api/long")
                self.assertEqual(self._status(self._send("GET", "/api/me")), 200)


if __name__ == "__main__":
    unittest.main()
