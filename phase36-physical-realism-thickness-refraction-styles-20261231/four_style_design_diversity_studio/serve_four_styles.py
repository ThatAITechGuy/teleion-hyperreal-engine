#!/usr/bin/env python3
"""
Wave 36C — Hardened Zero-Copy Local Server for `Four-Style-Photoreal-Design-Studio.html` (`serve_four_styles.py`).
ThreadingHTTPServer (request_queue_size = 128), RFC 7233 HTTP 206 Range, /api/health, /favicon.ico 204,
zero-copy local mounts (/three/, /core/, /assets/, /pbr/, /music/).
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
INDEX_FILE = APP_DIR / "Four-Style-Photoreal-Design-Studio.html"
RANGE_RE = re.compile(r"^bytes=(\d*)-(\d*)$")

MOUNTS: dict[str, Path] = {
    "/three/": HOME / "Neural-Scene-Lab" / "node_modules" / "three",
    "/core/": HOME / "projects" / "ablation-recreation-bench-20261229" / "winning_stack",
    "/assets/": HOME / "projects" / "phonk-studio" / "cinema" / "continuous" / "assets",
    "/pbr/": HOME / "projects" / "wave17-next-frontier-20261230" / "material_forge_substance_clone" / "materials",
    "/music/": HOME / "projects" / "wave25-drive-factories-broll-music-20261231" / "music_and_stems_archive" / "new_masters",
}

EXTRA_MIMES = {
    ".js": "application/javascript; charset=utf-8",
    ".mjs": "application/javascript; charset=utf-8",
    ".json": "application/json; charset=utf-8",
    ".html": "text/html; charset=utf-8",
    ".png": "image/png",
    ".jpg": "image/jpeg",
    ".hdr": "application/octet-stream",
    ".mp4": "video/mp4",
    ".m4a": "audio/mp4",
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
            direct = root / rel
            if direct.is_file():
                return direct
            cand = direct.resolve()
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


class FourStylesHandler(BaseHTTPRequestHandler):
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
            self._send(206, chunk, ctype, {"Accept-Ranges": "bytes", "Content-Range": f"bytes {start}-{end}/{size}"})
            return
        self._send(200, fpath.read_bytes(), ctype, {"Accept-Ranges": "bytes"})

    def do_HEAD(self) -> None:
        self.do_GET()

    def do_GET(self) -> None:
        path_only = urlparse(self.path).path
        if path_only == "/favicon.ico":
            self._send(204, b"", "image/x-icon")
            return
        if path_only == "/api/health":
            payload = {
                "status": "ok",
                "service": "wave36c_four_style_design_diversity_studio",
                "request_queue_size": HardenedThreadingHTTPServer.request_queue_size,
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
    srv = HardenedThreadingHTTPServer(("127.0.0.1", 0), FourStylesHandler)
    port = srv.server_address[1]
    t = threading.Thread(target=srv.serve_forever, daemon=True)
    t.start()
    base = f"http://127.0.0.1:{port}"
    try:
        with urllib.request.urlopen(f"{base}/api/health", timeout=5) as r:
            assert r.status == 200
            h = json.loads(r.read().decode("utf-8"))
            assert h["status"] == "ok" and h["request_queue_size"] == 128
            assert all(h["mounts"].values()), f"Missing mounts: {h['mounts']}"

        with urllib.request.urlopen(f"{base}/favicon.ico", timeout=5) as r:
            assert r.status == 204

        with urllib.request.urlopen(f"{base}/", timeout=5) as r:
            assert r.status == 200
            html = r.read().decode("utf-8")
            assert "Four-Style" in html and "https://" not in html and "http://" not in html
            assert "backdrop-filter" not in html

        for p_str in (
            "/three/build/three.module.js",
            "/core/cinema_core_v2.js",
            "/assets/monbachtal_riverbank_1k.hdr",
            "/assets/asphalt_02_diff_2k.jpg",
            "/pbr/m4_brutalist_concrete/albedo.png",
            "/music/03_Ando_Concrete_Minimal_Piano_84bpm.m4a",
        ):
            req = urllib.request.Request(f"{base}{p_str}", headers={"Range": "bytes=0-127"})
            with urllib.request.urlopen(req, timeout=5) as r:
                assert r.status == 206 and len(r.read()) == 128

        print(
            "[SELF-TEST PASS] serve_four_styles.py: q=128, /api/health 200, /favicon.ico 204, "
            "/ 200 (0 CDNs, 0 backdrop-filter), 6/6 zero-copy HTTP 206 mounts OK"
        )
        return 0
    finally:
        srv.shutdown()
        srv.server_close()


def main() -> int:
    ap = argparse.ArgumentParser(description="Serve Wave 36C 4-Style Design Diversity Studio")
    ap.add_argument("--host", default="127.0.0.1")
    ap.add_argument("--port", type=int, default=8786)
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()
    if args.self_test:
        return run_self_test()

    srv = HardenedThreadingHTTPServer((args.host, args.port), FourStylesHandler)
    print(f"Serving Four-Style-Photoreal-Design-Studio at http://{args.host}:{args.port}/ (q=128)")
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        srv.server_close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
