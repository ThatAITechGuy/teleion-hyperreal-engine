#!/usr/bin/env python3
"""
Wave 32A — Hardened Zero-Copy Local Server for `Blood-ZeroGPU-Capstone-Viewer.html` (`serve_zerogpu.py`).
Features:
  - ThreadingHTTPServer with request_queue_size = 128, allow_reuse_address = True
  - Strict MIME (.wasm -> application/wasm, .mjs -> application/javascript, .mp4 -> video/mp4)
  - Full RFC 7233 HTTP 206 Range streaming
  - /api/health (200 JSON) & /favicon.ico (204 No Content)
  - Zero-copy local mounts: /vendor/30a/, /vendor/30b/, /vendor/26a/ (ZERO copied .wasm binaries!)
"""

from __future__ import annotations

import argparse
import json
import mimetypes
import re
import threading
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any
from urllib.parse import unquote, urlparse

HOME = Path.home()
APP_DIR = Path(__file__).resolve().parent
INDEX_FILE = APP_DIR / "Blood-ZeroGPU-Capstone-Viewer.html"
RANGE_RE = re.compile(r"^bytes=(\d*)-(\d*)$")

MOUNTS: dict[str, Path] = {
    "/vendor/30a/": HOME / "projects" / "teleion-blood-engine-and-bloodgl-20261231" / "teleion_blood_unity_engine",
    "/vendor/30b/": HOME / "projects" / "teleion-blood-engine-and-bloodgl-20261231" / "blood_gl_webgl_runtime",
    "/vendor/26a/": HOME / "projects" / "wave26-blood-creative-foundry-20261231" / "blood_phonk_music_studio",
}

EXTRA_MIMES = {
    ".wasm": "application/wasm",
    ".mjs": "application/javascript; charset=utf-8",
    ".js": "application/javascript; charset=utf-8",
    ".json": "application/json; charset=utf-8",
    ".html": "text/html; charset=utf-8",
    ".png": "image/png",
    ".jpg": "image/jpeg",
    ".mp4": "video/mp4",
}


class HardenedThreadingHTTPServer(ThreadingHTTPServer):
    request_queue_size = 128
    allow_reuse_address = True
    daemon_threads = True


def _resolve_mount(req_path: str) -> Path | None:
    clean = unquote(urlparse(req_path).path)
    for prefix, root in MOUNTS.items():
        if clean.startswith(prefix):
            rel = clean[len(prefix) :].lstrip("/")
            if ".." in Path(rel).parts:
                return None
            cand = (root / rel).resolve()
            try:
                cand.relative_to(root.resolve())
                return cand
            except ValueError:
                return None
    rel = clean.lstrip("/")
    if not rel or rel == "index.html":
        return INDEX_FILE
    if ".." in Path(rel).parts:
        return None
    cand = (APP_DIR / rel).resolve()
    try:
        cand.relative_to(APP_DIR.resolve())
        return cand
    except ValueError:
        return None


class ZeroGpuHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt: str, *args: Any) -> None:
        return

    def _send(self, status: int, body: bytes, ctype: str, extra: dict[str, str] | None = None) -> None:
        self.send_response(status)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        if extra:
            for k, v in extra.items():
                self.send_header(k, v)
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def _serve_range(self, fpath: Path) -> None:
        if not fpath.is_file():
            self._send(404, b"Not Found", "text/plain; charset=utf-8")
            return
        size = fpath.stat().st_size
        ctype = EXTRA_MIMES.get(fpath.suffix.lower()) or mimetypes.guess_type(str(fpath))[0] or "application/octet-stream"

        rng = self.headers.get("Range")
        if rng:
            m = RANGE_RE.match(rng.strip())
            if not m:
                self._send(416, b"", "text/plain", {"Content-Range": f"bytes */{size}"})
                return
            s_raw, e_raw = m.group(1), m.group(2)
            start = int(s_raw) if s_raw else max(0, size - int(e_raw or 0))
            end = min(int(e_raw) if e_raw else size - 1, size - 1)
            if start < 0 or start > end or start >= size:
                self._send(416, b"", "text/plain", {"Content-Range": f"bytes */{size}"})
                return
            length = end - start + 1
            with fpath.open("rb") as fh:
                fh.seek(start)
                chunk = fh.read(length)
            self._send(
                206,
                chunk,
                ctype,
                {"Accept-Ranges": "bytes", "Content-Range": f"bytes {start}-{end}/{size}"},
            )
            return

        data = fpath.read_bytes()
        self._send(200, data, ctype, {"Accept-Ranges": "bytes"})

    def do_HEAD(self) -> None:
        self.do_GET()

    def do_GET(self) -> None:
        path_only = urlparse(self.path).path
        if path_only == "/favicon.ico":
            self._send(204, b"", "image/x-icon")
            return
        if path_only == "/api/health":
            mp4 = APP_DIR / "Blood-ZeroGPU-PureWasm-Animation-15s.mp4"
            payload = {
                "status": "ok",
                "service": "wave32a_blood_zero_gpu_animation_capstone",
                "request_queue_size": HardenedThreadingHTTPServer.request_queue_size,
                "mp4_ready": mp4.is_file(),
                "mp4_bytes": mp4.stat().st_size if mp4.is_file() else 0,
                "mounts": {k: v.is_dir() for k, v in MOUNTS.items()},
            }
            self._send(200, (json.dumps(payload, indent=2) + "\n").encode("utf-8"), "application/json; charset=utf-8")
            return

        target = _resolve_mount(self.path)
        if target is None:
            self._send(403, b"Forbidden", "text/plain; charset=utf-8")
            return
        self._serve_range(target)


def run_self_test() -> int:
    srv = HardenedThreadingHTTPServer(("127.0.0.1", 0), ZeroGpuHandler)
    port = srv.server_address[1]
    t = threading.Thread(target=srv.serve_forever, daemon=True)
    t.start()
    base = f"http://127.0.0.1:{port}"
    try:
        with urllib.request.urlopen(f"{base}/api/health", timeout=5) as r:
            assert r.status == 200
            h = json.loads(r.read().decode("utf-8"))
            assert h["status"] == "ok" and h["request_queue_size"] == 128
            assert all(h["mounts"].values()), f"Missing mount: {h['mounts']}"

        with urllib.request.urlopen(f"{base}/favicon.ico", timeout=5) as r:
            assert r.status == 204

        with urllib.request.urlopen(f"{base}/", timeout=5) as r:
            assert r.status == 200
            html = r.read().decode("utf-8")
            assert "Zero-GPU" in html and "https://" not in html and "http://" not in html
            assert "backdrop-filter" not in html

        # Verify all 3 zero-copy mounted Blood v0.0.28 .wasm modules serve application/wasm + \0asm magic + HTTP 206!
        wasm_paths = [
            "/vendor/30a/build/blood_unity_engine.wasm",
            "/vendor/30b/build/blood_gl.wasm",
            "/vendor/26a/build/blood_phonk_synth.wasm",
        ]
        for wp in wasm_paths:
            with urllib.request.urlopen(f"{base}{wp}", timeout=5) as r:
                assert r.status == 200
                assert "application/wasm" in r.headers.get("Content-Type", "")
                assert r.read(4) == b"\x00asm"
            req = urllib.request.Request(f"{base}{wp}", headers={"Range": "bytes=0-127"})
            with urllib.request.urlopen(req, timeout=5) as r:
                assert r.status == 206 and len(r.read()) == 128

        print(
            "[SELF-TEST PASS] serve_zerogpu.py: q=128, /api/health 200, /favicon.ico 204, "
            "/ 200 (0 CDNs, 0 backdrop-filter), 3/3 zero-copy Blood .wasm application/wasm + HTTP 206 OK"
        )
        return 0
    finally:
        srv.shutdown()
        srv.server_close()


def main() -> int:
    ap = argparse.ArgumentParser(description="Serve Wave 32A Pure-Blood Zero-GPU Animation Capstone Viewer")
    ap.add_argument("--host", default="127.0.0.1")
    ap.add_argument("--port", type=int, default=8782)
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()
    if args.self_test:
        return run_self_test()

    srv = HardenedThreadingHTTPServer((args.host, args.port), ZeroGpuHandler)
    print(f"Serving Blood-ZeroGPU-Capstone-Viewer at http://{args.host}:{args.port}/ (q=128)")
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        srv.server_close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
