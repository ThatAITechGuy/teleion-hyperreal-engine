#!/usr/bin/env python3
"""
Offline Local Server for Teleion Cinema Atmosphere, Anti-Reflection (AR) & Edge-Feathering Lab v3
==================================================================================================
Features:
  - ThreadingHTTPServer with `request_queue_size = 128`, `allow_reuse_address = True`
  - Zero external CDNs, zero hardcoded user home directory paths
  - HTTP 206 Partial Content Range streaming for PNG renders & proof sheets
  - Live JSON `/api/status` & `/api/snippets` exposing AP-R17 telemetry, presets, and FFmpeg filters
  - Optional read-only offline `/three/` mount auto-discovered via `Path.home()` / sibling `projects/`
  - Built-in `--self-test` validating HTTP 200/206 endpoints, `request_queue_size == 128`,
    0 external CDNs, and 0 home-path leaks across all project files.
"""

from __future__ import annotations

import argparse
import json
import mimetypes
import re
import threading
import urllib.request
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple
from urllib.parse import unquote, urlparse

PROJECT_ROOT = Path(__file__).resolve().parent
PROJECTS_DIR = PROJECT_ROOT.parent
DEFAULT_HTML = "Cinema-Atmosphere-AR-Lab.html"

FAVICON_SVG = (
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">'
    '<rect width="64" height="64" rx="14" fill="#0B0E14"/>'
    '<circle cx="32" cy="32" r="21" fill="none" stroke="#D8A756" stroke-width="2.2" stroke-opacity="0.82"/>'
    '<circle cx="32" cy="32" r="13" fill="none" stroke="#64C4A8" stroke-width="1.8" stroke-opacity="0.88"/>'
    '<circle cx="32" cy="32" r="5" fill="#F0E6D2"/>'
    "</svg>"
).encode("utf-8")

MIME_OVERRIDES: Dict[str, str] = {
    ".html": "text/html; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".js": "application/javascript; charset=utf-8",
    ".mjs": "application/javascript; charset=utf-8",
    ".json": "application/json; charset=utf-8",
    ".png": "image/png",
    ".jpg": "image/jpeg",
    ".webp": "image/webp",
    ".svg": "image/svg+xml",
    ".ico": "image/svg+xml",
    ".txt": "text/plain; charset=utf-8",
    ".md": "text/markdown; charset=utf-8",
}

FORBIDDEN_CDN_TOKENS = (
    "https://" + "cdn.",
    "http://" + "cdn.",
    "unpkg" + ".com",
    "cdn." + "jsdelivr.net",
    "cdnjs." + "cloudflare.com",
    "fonts." + "googleapis.com",
    "fonts." + "gstatic.com",
    "esm" + ".sh",
    "skypack" + ".dev",
)

HOME_LEAK_RE = re.compile("/" + "Users/[A-Za-z0-9._-]+/")


def _discover_three_dir() -> Optional[Path]:
    home = Path.home()
    candidates = [
        home / "Neural-Scene-Lab" / "node_modules" / "three",
        PROJECTS_DIR / "understory-relay" / "engine" / "three",
    ]
    for c in candidates:
        if (c / "build" / "three.module.js").is_file():
            return c.resolve()
    return None


def _safe_resolve_under(base: Path, rel_path: str) -> Optional[Path]:
    clean = unquote(rel_path).lstrip("/")
    if "\x00" in clean:
        return None
    target = (base / clean).resolve()
    try:
        target.relative_to(base.resolve())
    except ValueError:
        return None
    return target


def _load_audit_json() -> Dict[str, Any]:
    audit_path = PROJECT_ROOT / "reports" / "ar_atmosphere_audit.json"
    if audit_path.is_file():
        return json.loads(audit_path.read_text(encoding="utf-8"))
    return {
        "schema": "teleion.ap_r17.ar_atmosphere_audit.v3",
        "status": "pending_plate_run",
        "plates": [],
        "summary": {},
        "ffmpeg_filters": {},
    }


class ARLabHTTPServer(ThreadingHTTPServer):
    allow_reuse_address = True
    daemon_threads = True
    request_queue_size = 128

    def __init__(self, server_address: Tuple[str, int], handler_cls):
        self.three_dir = _discover_three_dir()
        super().__init__(server_address, handler_cls)


class ARLabHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt: str, *args: Any) -> None:
        if getattr(self.server, "quiet", False):
            return
        super().log_message(fmt, *args)

    def _send_bytes(
        self,
        payload: bytes,
        content_type: str,
        status: int = HTTPStatus.OK,
        extra_headers: Optional[Dict[str, str]] = None,
    ) -> None:
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(payload)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        if extra_headers:
            for k, v in extra_headers.items():
                self.send_header(k, v)
        self.end_headers()
        if self.command != "HEAD":
            try:
                self.wfile.write(payload)
            except (BrokenPipeError, ConnectionResetError):
                pass

    def _send_json(self, obj: Any, status: int = HTTPStatus.OK) -> None:
        raw = (json.dumps(obj, indent=2) + "\n").encode("utf-8")
        self._send_bytes(raw, "application/json; charset=utf-8", status=status)

    def _serve_file(self, file_path: Path) -> None:
        if not file_path.is_file():
            self._send_json({"error": "Not found"}, status=HTTPStatus.NOT_FOUND)
            return

        ext = file_path.suffix.lower()
        ctype = MIME_OVERRIDES.get(ext) or mimetypes.guess_type(file_path.name)[0] or "application/octet-stream"
        size = file_path.stat().st_size
        range_hdr = self.headers.get("Range")

        if range_hdr and range_hdr.startswith("bytes="):
            spec = range_hdr[6:].split(",")[0].strip()
            parts = spec.split("-")
            try:
                start = int(parts[0]) if parts[0] else 0
                end = int(parts[1]) if len(parts) > 1 and parts[1] else size - 1
            except ValueError:
                self._send_bytes(b"Invalid Range", "text/plain; charset=utf-8", status=HTTPStatus.REQUESTED_RANGE_NOT_SATISFIABLE)
                return
            if start < 0 or end < start or start >= size:
                self._send_bytes(
                    b"Range Not Satisfiable",
                    "text/plain; charset=utf-8",
                    status=HTTPStatus.REQUESTED_RANGE_NOT_SATISFIABLE,
                    extra_headers={"Content-Range": f"bytes */{size}"},
                )
                return
            end = min(end, size - 1)
            length = end - start + 1
            with file_path.open("rb") as fh:
                fh.seek(start)
                chunk = fh.read(length)
            self._send_bytes(
                chunk,
                ctype,
                status=HTTPStatus.PARTIAL_CONTENT,
                extra_headers={
                    "Accept-Ranges": "bytes",
                    "Content-Range": f"bytes {start}-{end}/{size}",
                },
            )
            return

        data = file_path.read_bytes()
        self._send_bytes(data, ctype, status=HTTPStatus.OK, extra_headers={"Accept-Ranges": "bytes"})

    def do_HEAD(self) -> None:
        self.do_GET()

    def do_GET(self) -> None:
        parsed = urlparse(self.path)
        req_path = parsed.path

        if req_path in ("/", "/index.html"):
            self._serve_file(PROJECT_ROOT / DEFAULT_HTML)
            return

        if req_path == "/favicon.ico":
            self._send_bytes(FAVICON_SVG, "image/svg+xml", status=HTTPStatus.OK)
            return

        if req_path == "/api/status":
            audit = _load_audit_json()
            self._send_json({
                "service": "teleion-cinema-ar-atmosphere-v3",
                "version": "3.0.0",
                "request_queue_size": self.server.request_queue_size,
                "offline_three_available": self.server.three_dir is not None,
                "audit": audit,
            })
            return

        if req_path == "/api/snippets":
            audit = _load_audit_json()
            js_path = PROJECT_ROOT / "cinema_atmosphere_ar_v3.js"
            js_source = js_path.read_text(encoding="utf-8") if js_path.is_file() else ""
            self._send_json({
                "cinema_atmosphere_ar_v3_js": js_source,
                "ffmpeg_filters": audit.get("ffmpeg_filters", {}),
            })
            return

        if req_path.startswith("/three/"):
            three_dir: Optional[Path] = self.server.three_dir
            if three_dir is None:
                self._send_json({"error": "Offline Three.js directory not mounted"}, status=HTTPStatus.NOT_FOUND)
                return
            target = _safe_resolve_under(three_dir, req_path[len("/three/"):])
            if target is None:
                self._send_json({"error": "Forbidden"}, status=HTTPStatus.FORBIDDEN)
                return
            self._serve_file(target)
            return

        target = _safe_resolve_under(PROJECT_ROOT, req_path)
        if target is None:
            self._send_json({"error": "Forbidden"}, status=HTTPStatus.FORBIDDEN)
            return
        self._serve_file(target)


def scan_project_hygiene() -> Dict[str, Any]:
    """Verifies zero external CDN references and zero hardcoded home directory paths across project files."""
    cdn_hits: List[str] = []
    home_hits: List[str] = []
    scanned = 0
    for ext in ("*.py", "*.js", "*.html", "*.json", "*.css"):
        for fp in sorted(PROJECT_ROOT.rglob(ext)):
            scanned += 1
            text = fp.read_text(encoding="utf-8", errors="ignore")
            rel = fp.relative_to(PROJECT_ROOT).as_posix()
            for tok in FORBIDDEN_CDN_TOKENS:
                if tok in text:
                    cdn_hits.append(f"{rel}: contains {tok}")
            if HOME_LEAK_RE.search(text):
                home_hits.append(f"{rel}: contains hardcoded home path")
    return {
        "files_scanned": scanned,
        "cdn_hits": cdn_hits,
        "home_path_hits": home_hits,
    }


def run_self_test() -> int:
    server = ARLabHTTPServer(("127.0.0.1", 0), ARLabHandler)
    server.quiet = True
    assert server.request_queue_size == 128, f"Expected request_queue_size=128, got {server.request_queue_size}"
    host, port = server.server_address
    base = f"http://{host}:{port}"

    th = threading.Thread(target=server.serve_forever, daemon=True)
    th.start()
    try:
        # 1. HTML + Favicon + JS + API endpoints
        for route, expected_sub in [
            ("/", "Cinema Atmosphere"),
            ("/favicon.ico", "<svg"),
            ("/cinema_atmosphere_ar_v3.js", "patchAntiReflectionPBR"),
            ("/api/status", "teleion-cinema-ar-atmosphere-v3"),
            ("/api/snippets", "cinema_atmosphere_ar_v3_js"),
        ]:
            with urllib.request.urlopen(base + route, timeout=5) as resp:
                assert resp.status == 200, f"{route} returned {resp.status}"
                body = resp.read().decode("utf-8", errors="ignore")
                assert expected_sub in body, f"{route} missing expected content {expected_sub!r}"

        # 2. Audit JSON & HTTP 206 Range streaming on proof sheet + individual plates
        with urllib.request.urlopen(base + "/api/status", timeout=5) as resp:
            status_data = json.loads(resp.read().decode("utf-8"))
        audit = status_data["audit"]
        proof_rel = audit.get("proof_sheet", "renders/before_after_ar_atmosphere_proof.png")
        proof_file = PROJECT_ROOT / proof_rel
        if proof_file.is_file():
            req = urllib.request.Request(base + "/" + proof_rel, headers={"Range": "bytes=0-63"})
            with urllib.request.urlopen(req, timeout=5) as resp:
                assert resp.status == 206, f"Expected 206 Partial Content, got {resp.status}"
                chunk = resp.read()
                assert len(chunk) == 64 and chunk[:8] == b"\x89PNG\r\n\x1a\n"
            for plate in audit.get("plates", []):
                for key in ("before_render", "after_render"):
                    preq = urllib.request.Request(base + "/" + plate[key], headers={"Range": "bytes=0-31"})
                    with urllib.request.urlopen(preq, timeout=5) as resp:
                        assert resp.status == 206
                        assert resp.read(8) == b"\x89PNG\r\n\x1a\n"

        # 3. Hygiene scan: 0 CDNs, 0 hardcoded home paths
        hygiene = scan_project_hygiene()
        assert not hygiene["cdn_hits"], f"Forbidden CDN references found: {hygiene['cdn_hits']}"
        assert not hygiene["home_path_hits"], f"Hardcoded home paths found: {hygiene['home_path_hits']}"

        print(
            f"[serve_ar_lab self-test] PASS! port={port} queue={server.request_queue_size} "
            f"files_scanned={hygiene['files_scanned']} cdn_leaks=0 home_path_leaks=0 "
            f"offline_three={server.three_dir is not None}"
        )
        return 0
    finally:
        server.shutdown()
        server.server_close()


def main() -> int:
    parser = argparse.ArgumentParser(description="Serve Teleion Cinema Atmosphere AR Lab v3")
    parser.add_argument("--host", default="127.0.0.1", help="Bind host (default 127.0.0.1)")
    parser.add_argument("--port", type=int, default=8793, help="Bind port (default 8793)")
    parser.add_argument("--self-test", action="store_true", help="Run automated HTTP & hygiene self-test")
    args = parser.parse_args()

    if args.self_test:
        return run_self_test()

    server = ARLabHTTPServer((args.host, args.port), ARLabHandler)
    print(f"Teleion Cinema AR Atmosphere Lab v3 listening at http://{args.host}:{args.port}/ (queue=128)")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
