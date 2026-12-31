#!/usr/bin/env python3
"""
Teleion Wave 35B — Atmosphere, AR Grazing & Edge-Feathering Optics Studio Server (`serve_ar_optics.py`)
========================================================================================================
- Loopback-only `ThreadingHTTPServer` (`request_queue_size = 128`)
- Strict `application/wasm` & `model/gltf-binary` MIME + full HTTP `206 Partial Content` Range streaming
- Zero-copy static mounts (zero duplicated vendor/GLB/PBR/HDRI/Wasm/audio binaries!):
    /three/      -> Three.js r188 ESM
    /core/       -> winning_stack/ (cinema_core_v2.js)
    /optics/     -> Phase 35A optics_core_v3/ (cinema_core_v3_optics.js)
    /tl/         -> textures_and_lighting_as_code/ (lighting_dsl.js)
    /assets/     -> Poly Haven 2K PBR, .hdr HDRIs, m4.glb
    /blood_arch/ -> Wave 27C zero-import blood_arch_mesh.wasm & bridge
    /scifi/      -> Wave 28A NASA GLB spacecraft models
    /daw_audio/  -> Cleared ambient score stems (.m4a)
- `/api/health` (200 JSON), `/favicon.ico` (204 No Content), traversal guard (403/404), `--self-test` PASS.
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
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parent
HOME = Path.home()

MOUNTS = {
    "/three/": HOME / "Neural-Scene-Lab" / "node_modules" / "three",
    "/core/": HOME / "projects" / "ablation-recreation-bench-20261229" / "winning_stack",
    "/optics/": ROOT.parent / "optics_core_v3",
    "/tl/": HOME / "projects" / "everything-as-code-cinema-20261230" / "textures_and_lighting_as_code",
    "/assets/": HOME / "projects" / "phonk-studio" / "cinema" / "continuous" / "assets",
    "/blood_arch/": HOME / "projects" / "wave27-blood-multimodal-hyper-expansion-20261231" / "blood_architecture_and_type_studio",
    "/scifi/": HOME / "projects" / "wave28-scifi-lore-3d-assets-games-20261231" / "scifi_lore_3d_asset_vault" / "models",
    "/daw_audio/": HOME / "projects" / "next-gen-wave15-20261230" / "music_arrangement_daw_as_code" / "songs",
}

RANGE_RE = re.compile(r"^bytes=(\d*)-(\d*)$")

EXTRA_MIME = {
    ".html": "text/html; charset=utf-8",
    ".js": "application/javascript; charset=utf-8",
    ".mjs": "application/javascript; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".json": "application/json; charset=utf-8",
    ".wasm": "application/wasm",
    ".glb": "model/gltf-binary",
    ".gltf": "model/gltf+json",
    ".hdr": "application/octet-stream",
    ".m4a": "audio/mp4",
    ".mp4": "video/mp4",
    ".png": "image/png",
    ".jpg": "image/jpeg",
    ".jpeg": "image/jpeg",
    ".obj": "text/plain; charset=utf-8",
}


def resolve_path(url_path: str) -> tuple[Path | None, int]:
    """Return (resolved_path, error_status). Blocks directory traversal with 403."""
    clean = unquote(urlsplit(url_path).path)
    if ".." in clean.split("/"):
        return None, 403
    if clean in ("", "/"):
        cand = ROOT / "Atmosphere-AR-EdgeOptics-Studio.html"
        return (cand, 200) if cand.is_file() else (None, 404)

    for prefix, base in MOUNTS.items():
        if clean.startswith(prefix):
            rel = clean[len(prefix):].lstrip("/")
            if not base.exists():
                return None, 404
            base_res = base.resolve()
            cand = (base / rel).resolve()
            try:
                cand.relative_to(base_res)
            except ValueError:
                return None, 403
            return (cand, 200) if cand.is_file() else (None, 404)

    rel = clean.lstrip("/")
    root_res = ROOT.resolve()
    cand = (ROOT / rel).resolve()
    try:
        cand.relative_to(root_res)
    except ValueError:
        return None, 403
    return (cand, 200) if cand.is_file() else (None, 404)


class ArOpticsServer(ThreadingHTTPServer):
    allow_reuse_address = True
    daemon_threads = True
    request_queue_size = 128


class ArOpticsHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt: str, *args) -> None:
        pass

    def _mime_for(self, path: Path) -> str:
        suf = path.suffix.lower()
        if suf in EXTRA_MIME:
            return EXTRA_MIME[suf]
        guessed, _ = mimetypes.guess_type(str(path))
        return guessed or "application/octet-stream"

    def _send_json(self, code: int, payload: dict) -> None:
        raw = json.dumps(payload).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(raw)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(raw)

    def _serve_file(self, path: Path, head_only: bool = False) -> None:
        size = path.stat().st_size
        ctype = self._mime_for(path)
        rng = self.headers.get("Range")
        if rng:
            m = RANGE_RE.match(rng.strip())
            if not m or (m.group(1) == "" and m.group(2) == ""):
                self.send_response(416)
                self.send_header("Content-Range", f"bytes */{size}")
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
            s_str, e_str = m.group(1), m.group(2)
            if s_str == "":
                suffix = int(e_str)
                start = max(0, size - suffix)
                end = size - 1
            else:
                start = int(s_str)
                end = int(e_str) if e_str else size - 1
            if start >= size or start > end:
                self.send_response(416)
                self.send_header("Content-Range", f"bytes */{size}")
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
            end = min(end, size - 1)
            length = end - start + 1
            self.send_response(206)
            self.send_header("Content-Type", ctype)
            self.send_header("Accept-Ranges", "bytes")
            self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
            self.send_header("Content-Length", str(length))
            self.send_header("Cache-Control", "no-cache")
            self.end_headers()
            if not head_only:
                try:
                    with path.open("rb") as fh:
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
            return

        self.send_response(200)
        self.send_header("Content-Type", ctype)
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Length", str(size))
        self.send_header("Cache-Control", "no-cache")
        self.end_headers()
        if not head_only:
            try:
                with path.open("rb") as fh:
                    while True:
                        chunk = fh.read(65536)
                        if not chunk:
                            break
                        self.wfile.write(chunk)
            except (BrokenPipeError, ConnectionResetError):
                pass

    def _handle(self, head_only: bool) -> None:
        clean = unquote(urlsplit(self.path).path)
        if clean == "/favicon.ico":
            self.send_response(204)
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        if clean == "/api/health":
            mounts_status = {k: v.exists() for k, v in MOUNTS.items()}
            self._send_json(200, {
                "ok": True,
                "phase": "35B",
                "studio": "Atmosphere-AR-EdgeOptics-Studio",
                "request_queue_size": self.server.request_queue_size,
                "mounts": mounts_status,
            })
            return

        target, err = resolve_path(self.path)
        if target is None:
            self.send_response(err)
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        self._serve_file(target, head_only=head_only)

    def do_GET(self) -> None:
        self._handle(head_only=False)

    def do_HEAD(self) -> None:
        self._handle(head_only=True)


def run_self_test() -> dict:
    srv = ArOpticsServer(("127.0.0.1", 0), ArOpticsHandler)
    port = srv.server_address[1]
    t = threading.Thread(target=srv.serve_forever, daemon=True)
    t.start()
    base = f"http://127.0.0.1:{port}"
    try:
        # 1. /api/health
        with urllib.request.urlopen(f"{base}/api/health", timeout=5) as r:
            health = json.loads(r.read().decode("utf-8"))
            assert r.status == 200 and health["ok"] is True
            assert health["request_queue_size"] == 128

        # 2. /favicon.ico 204
        with urllib.request.urlopen(f"{base}/favicon.ico", timeout=5) as r:
            assert r.status == 204

        # 3. Directory traversal blocked 403
        trav_code = 0
        try:
            urllib.request.urlopen(f"{base}/assets/../../../etc/hosts", timeout=5)
        except urllib.error.HTTPError as exc:
            trav_code = exc.code
        assert trav_code == 403, f"Expected 403 on traversal, got {trav_code}"

        # 4. Zero-copy Blood Wasm MIME + magic
        with urllib.request.urlopen(f"{base}/blood_arch/build/blood_arch_mesh.wasm", timeout=5) as r:
            wasm_bytes = r.read()
            assert r.status == 200
            assert "application/wasm" in r.headers.get("Content-Type", "")
            assert wasm_bytes[:4] == b"\x00asm"

        # 5. Zero-copy GLB MIME + magic + HTTP 206 Range
        req = urllib.request.Request(f"{base}/assets/m4.glb", headers={"Range": "bytes=0-1023"})
        with urllib.request.urlopen(req, timeout=5) as r:
            part = r.read()
            assert r.status == 206
            assert len(part) == 1024
            assert part[:4] == b"glTF"
            assert "model/gltf-binary" in r.headers.get("Content-Type", "")
            cr_glb = r.headers.get("Content-Range", "")

        # 6. Zero-copy Audio HTTP 206 Range
        req_a = urllib.request.Request(
            f"{base}/daw_audio/03_3AM_Obsidian_Ambient_Wave_86bpm_56s.m4a",
            headers={"Range": "bytes=0-511"},
        )
        with urllib.request.urlopen(req_a, timeout=5) as r:
            part_a = r.read()
            assert r.status == 206 and len(part_a) == 512
            cr_aud = r.headers.get("Content-Range", "")

        # 7. Zero-copy NASA GLB + cinema_core_v2.js + lighting_dsl.js
        for check_url in [
            "/three/build/three.module.js",
            "/core/cinema_core_v2.js",
            "/tl/lighting_dsl.js",
            "/scifi/02_nasa_space_shuttle.glb",
            "/assets/modern_buildings_night_1k.hdr",
        ]:
            req_h = urllib.request.Request(f"{base}{check_url}", method="HEAD")
            with urllib.request.urlopen(req_h, timeout=5) as r:
                assert r.status == 200, f"HEAD {check_url} returned {r.status}"

        optics_v3_ready = (MOUNTS["/optics/"] / "cinema_core_v3_optics.js").is_file()
        return {
            "self_test_ok": True,
            "request_queue_size": 128,
            "favicon_204_ok": True,
            "traversal_403_ok": True,
            "wasm_magic_ok": True,
            "wasm_bytes": len(wasm_bytes),
            "glb_range_206_ok": True,
            "glb_content_range": cr_glb,
            "audio_range_206_ok": True,
            "audio_content_range": cr_aud,
            "mounts_ok": sum(1 for v in MOUNTS.values() if v.exists()),
            "mounts_total": len(MOUNTS),
            "optics_v3_ready": optics_v3_ready,
        }
    finally:
        srv.shutdown()
        srv.server_close()


def main() -> None:
    ap = argparse.ArgumentParser(description="Wave 35B Atmosphere & AR Edge-Optics Studio Server")
    ap.add_argument("--host", default="127.0.0.1")
    ap.add_argument("--port", type=int, default=8735)
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()

    if args.self_test:
        res = run_self_test()
        print(json.dumps(res, indent=2))
        return

    srv = ArOpticsServer((args.host, args.port), ArOpticsHandler)
    print(f"[serve_ar_optics] Listening on http://{args.host}:{args.port}/Atmosphere-AR-EdgeOptics-Studio.html", flush=True)
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        srv.server_close()


if __name__ == "__main__":
    main()
