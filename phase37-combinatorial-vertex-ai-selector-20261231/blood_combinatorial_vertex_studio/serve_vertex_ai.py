#!/usr/bin/env python3
"""
Wave 37A — Hardened Zero-Copy HTTP 206 Range Server (`serve_vertex_ai.py`)
Serves `Combinatorial-Vertex-Blueprint-Studio.html`, compiled `build/blood_vertex_ai_selector.wasm`
with exact `application/wasm` MIME, exported `.stl`/`.obj` files, `/api/health`, and zero-copy mounts:
  - /three/    -> Three.js r188
  - /core/     -> winning_stack/ (cinema_core_v2.js)
  - /optics/   -> phase35 optics_core_v3/ (cinema_core_v3_optics.js)
  - /pbr/      -> Phase 17G seamless 8-channel PBR textures
  - /hdr_math/ -> Phase 23C float HDR generator
ThreadingHTTPServer with `request_queue_size = 128`, RFC 7233 HTTP 206 Range, traversal guard,
`/favicon.ico 204`, zero external CDNs.
"""

from __future__ import annotations

import argparse
import http.server
import json
import mimetypes
import re
import socketserver
import threading
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any, Dict, Optional, Tuple

APP_DIR = Path(__file__).resolve().parent
HOME = Path.home()

MOUNT_DIRS: Dict[str, Path] = {
    "/three": HOME / "Neural-Scene-Lab" / "node_modules" / "three",
    "/core": HOME / "projects" / "ablation-recreation-bench-20261229" / "winning_stack",
    "/optics": HOME / "projects" / "phase35-atmosphere-ar-edge-optics-20261231" / "optics_core_v3",
    "/pbr": HOME / "projects" / "wave17-next-frontier-20261230" / "material_forge_substance_clone" / "materials",
    "/hdr_math": HOME / "projects" / "wave23-cross-agent-audit-and-voiced-expansion-20261231" / "game_rendering_hyperreal_v2",
}

MIME_EXTRA = {
    ".html": "text/html; charset=utf-8",
    ".js": "application/javascript; charset=utf-8",
    ".mjs": "application/javascript; charset=utf-8",
    ".json": "application/json; charset=utf-8",
    ".wasm": "application/wasm",
    ".stl": "model/stl",
    ".obj": "text/plain; charset=utf-8",
    ".png": "image/png",
    ".jpg": "image/jpeg",
    ".hdr": "application/octet-stream",
}


class HighQueueThreadingHTTPServer(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True
    allow_reuse_address = True
    request_queue_size = 128


def _safe_resolve_under(root: Path, rel_parts: str) -> Optional[Path]:
    try:
        clean = rel_parts.lstrip("/")
        if ".." in Path(clean).parts or "\\" in clean:
            return None
        target = (root / clean).resolve()
        root_res = root.resolve()
        if (target == root_res or root_res in target.parents) and target.is_file():
            return target
    except Exception:
        return None
    return None


class VertexAiHandler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt: str, *args: Any) -> None:
        return

    def _send_json(self, payload: Any, status: int = 200) -> None:
        raw = json.dumps(payload).encode("utf-8")
        try:
            self.send_response(status)
            self.send_header("Content-Type", "application/json; charset=utf-8")
            self.send_header("Content-Length", str(len(raw)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(raw)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def _resolve_request_file(self, url_path: str) -> Tuple[Optional[Path], int]:
        path = urllib.parse.unquote(url_path.split("?", 1)[0])
        if ".." in path or "\\" in path:
            return None, 403
        if path in ("/", ""):
            path = "/Combinatorial-Vertex-Blueprint-Studio.html"
        for prefix, root in MOUNT_DIRS.items():
            if path == prefix or path.startswith(prefix + "/"):
                rel = path[len(prefix) :].lstrip("/")
                f = _safe_resolve_under(root, rel)
                return (f, 200) if f else (None, 404)
        f = _safe_resolve_under(APP_DIR, path.lstrip("/"))
        return (f, 200) if f else (None, 404)

    def _serve_file(self, fpath: Path, head_only: bool = False) -> None:
        size = fpath.stat().st_size
        mime = MIME_EXTRA.get(fpath.suffix.lower()) or mimetypes.guess_type(str(fpath))[0] or "application/octet-stream"
        rng = self.headers.get("Range")
        start, end = 0, size - 1
        status = 200

        if rng and size > 0:
            m = re.match(r"^bytes=(\d*)-(\d*)$", rng.strip())
            if m:
                s_str, e_str = m.group(1), m.group(2)
                if s_str == "" and e_str != "":
                    suffix = int(e_str)
                    start = max(0, size - suffix)
                    end = size - 1
                else:
                    start = int(s_str) if s_str else 0
                    end = int(e_str) if e_str else size - 1
                end = min(end, size - 1)
                if start >= size or start > end:
                    self.send_response(416)
                    self.send_header("Content-Range", f"bytes */{size}")
                    self.send_header("Content-Length", "0")
                    self.end_headers()
                    return
                status = 206

        length = (end - start + 1) if size > 0 else 0
        try:
            self.send_response(status)
            self.send_header("Content-Type", mime)
            self.send_header("Accept-Ranges", "bytes")
            if status == 206:
                self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
            self.send_header("Content-Length", str(length))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            if not head_only and length > 0:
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
            pass

    def do_HEAD(self) -> None:
        self._dispatch(head_only=True)

    def do_GET(self) -> None:
        self._dispatch(head_only=False)

    def _dispatch(self, head_only: bool) -> None:
        path = self.path.split("?", 1)[0]
        if path == "/favicon.ico":
            self.send_response(204)
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        if path == "/api/health":
            wasm_path = APP_DIR / "build" / "blood_vertex_ai_selector.wasm"
            self._send_json(
                {
                    "ok": True,
                    "studio": "wave37a_combinatorial_vertex_ai_selector",
                    "request_queue_size": 128,
                    "mounts_ready": {k: v.is_dir() for k, v in MOUNT_DIRS.items()},
                    "wasm_ready": wasm_path.is_file(),
                    "wasm_bytes": wasm_path.stat().st_size if wasm_path.is_file() else 0,
                }
            )
            return
        fpath, code = self._resolve_request_file(self.path)
        if fpath is None:
            self._send_json({"error": "forbidden" if code == 403 else "not found"}, status=code)
            return
        self._serve_file(fpath, head_only=head_only)


def run_self_test() -> Dict[str, Any]:
    srv = HighQueueThreadingHTTPServer(("127.0.0.1", 0), VertexAiHandler)
    port = srv.server_address[1]
    th = threading.Thread(target=srv.serve_forever, daemon=True)
    th.start()
    base = f"http://127.0.0.1:{port}"
    try:
        with urllib.request.urlopen(f"{base}/api/health", timeout=5) as r:
            health = json.loads(r.read().decode("utf-8"))

        # Check wasm exact MIME & magic bytes
        with urllib.request.urlopen(f"{base}/build/blood_vertex_ai_selector.wasm", timeout=5) as r:
            wasm_mime = r.headers.get("Content-Type", "")
            wasm_head = r.read(4)
        wasm_ok = (wasm_mime == "application/wasm" and wasm_head == b"\x00asm")

        # Check HTTP 206 Range across zero-copy mounts & studio files
        targets = [
            "/Combinatorial-Vertex-Blueprint-Studio.html",
            "/build/blood_vertex_ai_selector.wasm",
            "/three/build/three.module.js",
            "/core/cinema_core_v2.js",
            "/optics/cinema_core_v3_optics.js",
            "/pbr/m1_landfall_basalt/albedo.png",
            "/hdr_math/pbr_leadr_math.js",
        ]
        r206_ok = 0
        for t in targets:
            req = urllib.request.Request(f"{base}{t}", headers={"Range": "bytes=0-63"})
            with urllib.request.urlopen(req, timeout=5) as r:
                body = r.read()
                if r.status == 206 and len(body) == 64 and r.headers.get("Content-Range", "").startswith("bytes 0-63/"):
                    r206_ok += 1

        # Favicon 204
        with urllib.request.urlopen(f"{base}/favicon.ico", timeout=5) as r:
            fav_204 = (r.status == 204)

        # Traversal block
        trav_blocked = False
        try:
            urllib.request.urlopen(f"{base}/../README.md", timeout=5)
        except urllib.error.HTTPError as e:
            trav_blocked = e.code in (403, 404)

        ok = (
            health.get("ok") is True
            and wasm_ok
            and r206_ok == len(targets)
            and fav_204
            and trav_blocked
            and all(health.get("mounts_ready", {}).values())
        )
        return {
            "self_test_ok": ok,
            "port": port,
            "request_queue_size": srv.request_queue_size,
            "wasm_mime_and_magic_ok": wasm_ok,
            "http_206_verified": r206_ok,
            "http_206_tested": len(targets),
            "mounts_ready": health.get("mounts_ready", {}),
            "favicon_204": fav_204,
            "traversal_blocked": trav_blocked,
        }
    finally:
        srv.shutdown()
        srv.server_close()


def main() -> int:
    ap = argparse.ArgumentParser(description="Wave 37A Hardened HTTP 206 Server")
    ap.add_argument("--host", default="127.0.0.1")
    ap.add_argument("--port", type=int, default=8737)
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()
    if args.self_test:
        res = run_self_test()
        print(json.dumps(res, indent=2))
        return 0 if res["self_test_ok"] else 1
    srv = HighQueueThreadingHTTPServer((args.host, args.port), VertexAiHandler)
    print(f"Wave 37A Combinatorial Vertex AI Studio listening on http://{args.host}:{args.port}/")
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        srv.server_close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
