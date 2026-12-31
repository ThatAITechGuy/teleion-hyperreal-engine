#!/usr/bin/env python3
"""Hardened local zero-copy HTTP server for Teleion Blood Engine Studio (`Wave 30C`).

Features (`QV-11` / `QV-12`):
  - ThreadingHTTPServer with `request_queue_size = 128`
  - Exact `Content-Type: application/wasm` (no charset/parameters, per W3C wasm-web-api-2)
  - Strict HTTP `206` Partial Content Range streaming
  - Zero-copy mounts `/vendor/30a/` -> `../../teleion_blood_unity_engine/`
                     `/vendor/30b/` -> `../../blood_gl_webgl_runtime/`
  - Path-traversal blocking, `/api/health` (`200`), `/favicon.ico` (`204`), 0 external CDNs.
"""
import argparse
import json
import mimetypes
import os
import posixpath
import socketserver
import sys
import threading
import urllib.error
import urllib.parse
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

STUDIO_DIR = os.path.dirname(os.path.abspath(__file__))
PHASE30_ROOT = os.path.abspath(os.path.join(STUDIO_DIR, "..", ".."))
MOUNT_30A = os.path.join(PHASE30_ROOT, "teleion_blood_unity_engine")
MOUNT_30B = os.path.join(PHASE30_ROOT, "blood_gl_webgl_runtime")

ZERO_COPY_MOUNTS = {
    "/vendor/30a/": MOUNT_30A,
    "/vendor/30b/": MOUNT_30B,
}

EXACT_MIME = {
    ".wasm": "application/wasm",
    ".mjs": "application/javascript; charset=utf-8",
    ".js": "application/javascript; charset=utf-8",
    ".html": "text/html; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".json": "application/json; charset=utf-8",
    ".md": "text/markdown; charset=utf-8",
    ".png": "image/png",
    ".svg": "image/svg+xml",
    ".h": "text/plain; charset=utf-8",
    ".blood": "text/plain; charset=utf-8",
}


class HardenedThreadingHTTPServer(ThreadingHTTPServer):
    allow_reuse_address = True
    daemon_threads = True
    request_queue_size = 128


def resolve_safe_path(req_path: str) -> tuple[str | None, str | None]:
    """Resolve request path safely against STUDIO_DIR or ZERO_COPY_MOUNTS; reject traversal."""
    clean_raw = urllib.parse.unquote(req_path.split("?", 1)[0].split("#", 1)[0])
    if "\\" in clean_raw or "\x00" in clean_raw:
        return None, "invalid_path"
    parts = [p for p in clean_raw.split("/") if p]
    if any(p == ".." for p in parts):
        return None, "path_traversal_blocked"

    norm = posixpath.normpath("/" + clean_raw.lstrip("/"))
    if norm == "/":
        norm = "/Blood-Engine-Studio.html"

    for prefix, base_dir in ZERO_COPY_MOUNTS.items():
        bare = prefix.rstrip("/")
        if norm == bare or norm.startswith(prefix):
            rel = norm[len(prefix):] if norm.startswith(prefix) else ""
            if not rel:
                return None, "directory_listing_disabled"
            full = os.path.realpath(os.path.join(base_dir, rel))
            base_real = os.path.realpath(base_dir)
            if not (full == base_real or full.startswith(base_real + os.sep)):
                return None, "mount_escape_blocked"
            return full, None

    rel = norm.lstrip("/")
    full = os.path.realpath(os.path.join(STUDIO_DIR, rel))
    studio_real = os.path.realpath(STUDIO_DIR)
    if not (full == studio_real or full.startswith(studio_real + os.sep)):
        return None, "root_escape_blocked"
    return full, None


def guess_content_type(filepath: str) -> str:
    ext = os.path.splitext(filepath)[1].lower()
    if ext in EXACT_MIME:
        return EXACT_MIME[ext]
    mt, _ = mimetypes.guess_type(filepath)
    return mt or "application/octet-stream"


def health_payload() -> dict:
    wasm_30a = os.path.join(MOUNT_30A, "build", "blood_unity_engine.wasm")
    wasm_30b = os.path.join(MOUNT_30B, "build", "blood_gl.wasm")
    shim_30a = os.path.join(MOUNT_30A, "blood_unity_shim.mjs")
    shim_30b = os.path.join(MOUNT_30B, "blood_gl_context.mjs")
    return {
        "ok": True,
        "service": "teleion-blood-engine-studio",
        "request_queue_size": HardenedThreadingHTTPServer.request_queue_size,
        "http_206_range": True,
        "zero_external_cdns": True,
        "mounts": {
            "/vendor/30a/": {
                "present": os.path.isdir(MOUNT_30A),
                "wasm_ready": os.path.isfile(wasm_30a),
                "wasm_bytes": os.path.getsize(wasm_30a) if os.path.isfile(wasm_30a) else 0,
                "shim_ready": os.path.isfile(shim_30a),
            },
            "/vendor/30b/": {
                "present": os.path.isdir(MOUNT_30B),
                "wasm_ready": os.path.isfile(wasm_30b),
                "wasm_bytes": os.path.getsize(wasm_30b) if os.path.isfile(wasm_30b) else 0,
                "shim_ready": os.path.isfile(shim_30b),
            },
        },
    }


class BloodStudioHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):
        if os.environ.get("BLOOD_STUDIO_VERBOSE") == "1":
            super().log_message(fmt, *args)

    def _send_json(self, code: int, obj: dict):
        data = json.dumps(obj, indent=2).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(data)

    def _serve_file(self, head_only: bool = False):
        raw_path = self.path.split("?", 1)[0]
        if raw_path == "/favicon.ico":
            self.send_response(204)
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        if raw_path == "/api/health":
            if head_only:
                self.send_response(200)
                self.send_header("Content-Type", "application/json; charset=utf-8")
                self.send_header("Content-Length", "0")
                self.end_headers()
            else:
                self._send_json(200, health_payload())
            return

        fpath, err = resolve_safe_path(self.path)
        if err:
            self._send_json(403, {"ok": False, "error": err})
            return
        if not fpath or not os.path.isfile(fpath):
            self._send_json(404, {"ok": False, "error": "not_found"})
            return

        size = os.path.getsize(fpath)
        ctype = guess_content_type(fpath)
        range_hdr = self.headers.get("Range")

        if range_hdr and range_hdr.startswith("bytes="):
            spec = range_hdr[len("bytes="):].split(",", 1)[0].strip()
            try:
                start_s, end_s = spec.split("-", 1)
                if start_s == "":
                    length = int(end_s)
                    start = max(0, size - length)
                    end = size - 1
                else:
                    start = int(start_s)
                    end = int(end_s) if end_s else size - 1
                if start < 0 or end >= size or start > end:
                    self.send_response(416)
                    self.send_header("Content-Range", f"bytes */{size}")
                    self.send_header("Content-Length", "0")
                    self.end_headers()
                    return
            except ValueError:
                self.send_response(416)
                self.send_header("Content-Range", f"bytes */{size}")
                self.send_header("Content-Length", "0")
                self.end_headers()
                return

            chunk_len = end - start + 1
            self.send_response(206)
            self.send_header("Content-Type", ctype)
            self.send_header("Accept-Ranges", "bytes")
            self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
            self.send_header("Content-Length", str(chunk_len))
            self.send_header("Cache-Control", "no-cache")
            self.end_headers()
            if not head_only:
                with open(fpath, "rb") as f:
                    f.seek(start)
                    remaining = chunk_len
                    while remaining > 0:
                        buf = f.read(min(65536, remaining))
                        if not buf:
                            break
                        self.wfile.write(buf)
                        remaining -= len(buf)
            return

        self.send_response(200)
        self.send_header("Content-Type", ctype)
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Length", str(size))
        self.send_header("Cache-Control", "no-cache")
        self.end_headers()
        if not head_only:
            with open(fpath, "rb") as f:
                while True:
                    buf = f.read(65536)
                    if not buf:
                        break
                    self.wfile.write(buf)

    def do_GET(self):
        self._serve_file(head_only=False)

    def do_HEAD(self):
        self._serve_file(head_only=True)


def run_self_test() -> int:
    srv = HardenedThreadingHTTPServer(("127.0.0.1", 0), BloodStudioHandler)
    port = srv.server_address[1]
    t = threading.Thread(target=srv.serve_forever, daemon=True)
    t.start()
    base = f"http://127.0.0.1:{port}"
    results = {}
    ok = True
    try:
        # 1. /api/health
        with urllib.request.urlopen(f"{base}/api/health", timeout=5) as r:
            h = json.loads(r.read().decode("utf-8"))
            results["health_200"] = (r.status == 200 and h.get("ok") is True and h.get("request_queue_size") == 128)
            results["mounts"] = h.get("mounts")
            ok = ok and results["health_200"]

        # 2. /favicon.ico -> 204
        with urllib.request.urlopen(f"{base}/favicon.ico", timeout=5) as r:
            results["favicon_204"] = (r.status == 204)
            ok = ok and results["favicon_204"]

        # 3. HTTP 206 Range on package.json
        req = urllib.request.Request(f"{base}/package.json", headers={"Range": "bytes=0-31"})
        with urllib.request.urlopen(req, timeout=5) as r:
            chunk = r.read()
            results["http_206_range_ok"] = (
                r.status == 206
                and len(chunk) == 32
                and r.headers.get("Content-Range", "").startswith("bytes 0-31/")
            )
            ok = ok and results["http_206_range_ok"]

        # 4. Path traversal blocked -> 403
        try:
            urllib.request.urlopen(f"{base}/../BLOOD_ENGINE_AND_WEBGL_COMPATIBILITY_ARCHITECTURE.md", timeout=5)
            results["traversal_blocked"] = False
            ok = False
        except urllib.error.HTTPError as e:
            results["traversal_blocked"] = (e.code == 403)
            ok = ok and results["traversal_blocked"]

        # 5. Exact application/wasm MIME + \x00asm magic check when 30A/30B wasm binaries exist
        wasm_checks = {}
        for label, mount_url, disk_path in [
            ("30a_wasm", "/vendor/30a/build/blood_unity_engine.wasm", os.path.join(MOUNT_30A, "build", "blood_unity_engine.wasm")),
            ("30b_wasm", "/vendor/30b/build/blood_gl.wasm", os.path.join(MOUNT_30B, "build", "blood_gl.wasm")),
        ]:
            if os.path.isfile(disk_path):
                with urllib.request.urlopen(f"{base}{mount_url}", timeout=5) as r:
                    magic = r.read(4)
                    ctype = r.headers.get("Content-Type", "")
                    w_ok = (r.status == 200 and ctype == "application/wasm" and magic == b"\x00asm")
                    wasm_checks[label] = {"present": True, "ok": w_ok, "content_type": ctype, "magic_ok": magic == b"\x00asm"}
                    ok = ok and w_ok
            else:
                wasm_checks[label] = {"present": False, "note": "awaiting sibling 30A/30B compile"}
        results["wasm_mime_checks"] = wasm_checks
        results["exact_wasm_mime_table_ok"] = (guess_content_type("test.wasm") == "application/wasm")
        ok = ok and results["exact_wasm_mime_table_ok"]
    finally:
        srv.shutdown()
        srv.server_close()

    report = {"self_test_ok": ok, "request_queue_size": HardenedThreadingHTTPServer.request_queue_size, **results}
    print(json.dumps(report, indent=2))
    return 0 if ok else 1


def main() -> int:
    parser = argparse.ArgumentParser(description="Serve Teleion Blood Engine Studio locally (zero external CDNs)")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8730)
    parser.add_argument("--self-test", action="store_true", help="Run automated HTTP/206/WASM/traversal self-test and exit")
    args = parser.parse_args()

    if args.self_test:
        return run_self_test()

    srv = HardenedThreadingHTTPServer((args.host, args.port), BloodStudioHandler)
    print(f"[Teleion Blood Engine Studio] Serving http://{args.host}:{args.port}/Blood-Engine-Studio.html (q=128, HTTP 206, application/wasm)")
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        srv.shutdown()
        srv.server_close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
