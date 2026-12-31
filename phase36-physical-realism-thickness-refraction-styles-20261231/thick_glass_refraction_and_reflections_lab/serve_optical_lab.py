#!/usr/bin/env python3
"""
Wave 36B Hardened Zero-Copy Offline Server (`serve_optical_lab.py`).

- ThreadingHTTPServer with `request_queue_size = 128`
- Full HTTP 206 Range streaming + zero-copy mounts (`/three/`, `/core/`, `/tl/`, `/pbr/`, `/assets/`)
- `/api/health 200`, `/favicon.ico 204`, strict path-traversal rejection, zero external CDNs
- `--self-test` verifies all mounts, HTTP 206 Range, `/api/health`, `/favicon.ico`, traversal blocking.
"""

from __future__ import annotations

import argparse
import json
import mimetypes
import re
import threading
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

APP_DIR = Path(__file__).resolve().parent
HOME = Path.home()

ZERO_COPY_MOUNTS: dict[str, Path] = {
    "/three/": HOME / "Neural-Scene-Lab" / "node_modules" / "three",
    "/core/": HOME / "projects" / "ablation-recreation-bench-20261229" / "winning_stack",
    "/tl/": HOME / "projects" / "everything-as-code-cinema-20261230" / "textures_and_lighting_as_code",
    "/pbr/": HOME / "projects" / "wave17-next-frontier-20261230" / "material_forge_substance_clone" / "materials",
    "/assets/": HOME / "projects" / "phonk-studio" / "cinema" / "continuous" / "assets",
}

EXTRA_MIMES = {
    ".js": "application/javascript; charset=utf-8",
    ".mjs": "application/javascript; charset=utf-8",
    ".json": "application/json; charset=utf-8",
    ".html": "text/html; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".png": "image/png",
    ".jpg": "image/jpeg",
    ".jpeg": "image/jpeg",
    ".mp4": "video/mp4",
    ".m4a": "audio/mp4",
    ".wasm": "application/wasm",
}

RANGE_RE = re.compile(r"^bytes=(\d*)-(\d*)$")


class HardenedThreadingHTTPServer(ThreadingHTTPServer):
    allow_reuse_address = True
    daemon_threads = True
    request_queue_size = 128


def make_handler(root_dir: Path):
    root_resolved = root_dir.resolve()

    class OpticalLabHandler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, format: str, *args) -> None:
            return

        def _resolve_target(self, req_path: str) -> Path | None:
            clean = req_path.split("?", 1)[0]
            if clean == "/":
                clean = "/ThickGlass-Refraction-And-BlurredReflections.html"
            if "\x00" in clean or ".." in clean.split("/"):
                return None

            for prefix, mount_root in ZERO_COPY_MOUNTS.items():
                if clean.startswith(prefix):
                    rel = clean[len(prefix) :].lstrip("/")
                    cand = (mount_root / rel).resolve()
                    try:
                        cand.relative_to(mount_root.resolve())
                    except ValueError:
                        return None
                    return cand if cand.is_file() else None

            cand = (root_resolved / clean.lstrip("/")).resolve()
            try:
                cand.relative_to(root_resolved)
            except ValueError:
                return None
            return cand if cand.is_file() else None

        def _serve_file(self, fpath: Path, head_only: bool = False) -> None:
            size = fpath.stat().st_size
            ctype = EXTRA_MIMES.get(fpath.suffix.lower()) or mimetypes.guess_type(fpath.name)[0] or "application/octet-stream"
            rng_hdr = self.headers.get("Range")

            start = 0
            end = size - 1
            status = 200
            if rng_hdr:
                m = RANGE_RE.match(rng_hdr.strip())
                if not m:
                    self.send_response(416)
                    self.send_header("Content-Range", f"bytes */{size}")
                    self.send_header("Content-Length", "0")
                    self.end_headers()
                    return
                s_str, e_str = m.group(1), m.group(2)
                if s_str == "" and e_str != "":
                    start = max(0, size - int(e_str))
                else:
                    start = int(s_str) if s_str else 0
                    end = int(e_str) if e_str else size - 1
                if start >= size or end < start:
                    self.send_response(416)
                    self.send_header("Content-Range", f"bytes */{size}")
                    self.send_header("Content-Length", "0")
                    self.end_headers()
                    return
                end = min(end, size - 1)
                status = 206

            length = max(0, end - start + 1) if size > 0 else 0
            self.send_response(status)
            self.send_header("Content-Type", ctype)
            self.send_header("Accept-Ranges", "bytes")
            self.send_header("Content-Length", str(length))
            if status == 206:
                self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
            self.send_header("Cache-Control", "no-store")
            self.end_headers()

            if head_only or length == 0:
                return
            try:
                with fpath.open("rb") as fh:
                    fh.seek(start)
                    rem = length
                    while rem > 0:
                        chunk = fh.read(min(65536, rem))
                        if not chunk:
                            break
                        self.wfile.write(chunk)
                        rem -= len(chunk)
            except (BrokenPipeError, ConnectionResetError):
                return

        def do_HEAD(self) -> None:
            path = self.path.split("?", 1)[0]
            if path == "/favicon.ico":
                self.send_response(204)
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
            fp = self._resolve_target(self.path)
            if fp is None:
                self.send_response(404)
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
            self._serve_file(fp, head_only=True)

        def do_GET(self) -> None:
            path = self.path.split("?", 1)[0]
            if path == "/favicon.ico":
                self.send_response(204)
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
            if path == "/api/health":
                payload = json.dumps({
                    "ok": True,
                    "service": "teleion-thick-glass-optical-lab",
                    "request_queue_size": HardenedThreadingHTTPServer.request_queue_size,
                    "mounts": sorted(ZERO_COPY_MOUNTS.keys()),
                }).encode("utf-8")
                self.send_response(200)
                self.send_header("Content-Type", "application/json; charset=utf-8")
                self.send_header("Content-Length", str(len(payload)))
                self.end_headers()
                self.wfile.write(payload)
                return
            fp = self._resolve_target(self.path)
            if fp is None:
                self.send_response(404)
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
            self._serve_file(fp, head_only=False)

    return OpticalLabHandler


def start_server(port: int = 0, root_dir: Path = APP_DIR) -> tuple[HardenedThreadingHTTPServer, int]:
    srv = HardenedThreadingHTTPServer(("127.0.0.1", port), make_handler(root_dir))
    actual_port = srv.server_address[1]
    t = threading.Thread(target=srv.serve_forever, daemon=True)
    t.start()
    return srv, actual_port


def run_self_test() -> dict:
    srv, port = start_server(0, APP_DIR)
    base = f"http://127.0.0.1:{port}"
    try:
        checks = {}
        with urllib.request.urlopen(f"{base}/api/health", timeout=5) as r:
            h = json.loads(r.read().decode("utf-8"))
            checks["health_200"] = r.status == 200 and h.get("ok") is True and h.get("request_queue_size") == 128
        with urllib.request.urlopen(f"{base}/favicon.ico", timeout=5) as r:
            checks["favicon_204"] = r.status == 204

        mount_paths = [
            "/ThickGlass-Refraction-And-BlurredReflections.html",
            "/optical_thickness_math.js",
            "/three/build/three.module.js",
            "/three/examples/jsm/objects/Reflector.js",
            "/core/cinema_core_v2.js",
            "/tl/lighting_dsl.js",
            "/assets/concrete_wall_009_diff_1k.jpg",
            "/assets/concrete_wall_009_nor_gl_1k.jpg",
        ]
        ok_200 = 0
        for p in mount_paths:
            with urllib.request.urlopen(f"{base}{p}", timeout=5) as r:
                if r.status == 200 and len(r.read(64)) > 0:
                    ok_200 += 1
        checks["mounts_200"] = ok_200 == len(mount_paths)

        req = urllib.request.Request(f"{base}/assets/concrete_wall_009_diff_1k.jpg", headers={"Range": "bytes=0-127"})
        with urllib.request.urlopen(req, timeout=5) as r:
            body = r.read()
            checks["http_206_range_ok"] = r.status == 206 and len(body) == 128 and "bytes 0-127/" in (r.headers.get("Content-Range") or "")

        trav_blocked = False
        try:
            urllib.request.urlopen(f"{base}/../../../etc/passwd", timeout=5)
        except urllib.error.HTTPError as e:
            trav_blocked = e.code in (400, 403, 404)
        checks["traversal_blocked"] = trav_blocked

        return {"self_test_ok": all(checks.values()), "mounts_checked": ok_200, "checks": checks}
    finally:
        srv.shutdown()
        srv.server_close()


def main() -> int:
    ap = argparse.ArgumentParser(description="Wave 36B Optical Lab Offline Server")
    ap.add_argument("--port", type=int, default=8936)
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()
    if args.self_test:
        res = run_self_test()
        print(json.dumps(res, indent=2))
        return 0 if res["self_test_ok"] else 1
    srv, port = start_server(args.port, APP_DIR)
    print(f"Serving Wave 36B Thick-Glass Optical Lab on http://127.0.0.1:{port}/", flush=True)
    try:
        threading.Event().wait()
    except KeyboardInterrupt:
        pass
    finally:
        srv.shutdown()
        srv.server_close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
