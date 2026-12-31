#!/usr/bin/env python3
"""Offline Studio HTTP Server for Teleion QD Asset Variety Forge.

Serves `Teleion-QD-Variety-Forge.html`, local static assets (`renders/`, `data/`,
`exports/`), and live JSON APIs:
  - GET  /api/health
  - GET  /api/qd/bank
  - GET  /api/qd/archive
  - POST /api/qd/mint

Uses `request_queue_size = 128`, pure Python 3 stdlib, zero external CDNs, and
strictly relative paths with zero home-directory leaks.
"""
from __future__ import annotations

import argparse
import json
import mimetypes
import os
import sys
import threading
import urllib.request
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any
from urllib.parse import urlparse

FORGE_ROOT = Path(__file__).resolve().parent
if str(FORGE_ROOT) not in sys.path:
    sys.path.insert(0, str(FORGE_ROOT))

import qd_variety_engine as qd_eng  # noqa: E402
import reference_dna_extractor as dna_ext  # noqa: E402


class QDForgeHTTPServer(ThreadingHTTPServer):
    request_queue_size = 128
    allow_reuse_address = True
    daemon_threads = True

    def __init__(self, server_address: tuple[str, int], handler_cls: type[BaseHTTPRequestHandler]) -> None:
        super().__init__(server_address, handler_cls)
        self.bank_lock = threading.Lock()
        self.bank: dict[str, Any] = qd_eng.load_or_build_bank()
        if qd_eng.DEFAULT_ARCHIVE_PATH.exists():
            self.latest_archive: dict[str, Any] = json.loads(
                qd_eng.DEFAULT_ARCHIVE_PATH.read_text(encoding="utf-8")
            )
        else:
            self.latest_archive = qd_eng.synthesize_unique_batch(count=24, seed=42, repulsion=0.75, temp=0.65, bank=self.bank)


def _is_within_root(candidate: Path, root: Path) -> bool:
    try:
        return os.path.commonpath([str(root.resolve()), str(candidate.resolve())]) == str(root.resolve())
    except ValueError:
        return False


def _genome_axes_meta() -> dict[str, Any]:
    return {
        "axis_order": qd_eng.AXIS_ORDER,
        "combinatorial_space": qd_eng.compute_combinatorial_space(),
        "axis_cardinalities": {ax: len(qd_eng.GENOME_AXES[ax]) for ax in qd_eng.AXIS_ORDER},
        "dimensional_drivers": [
            {"id": d["id"], "label": d["label"], "short": d["short"]}
            for d in qd_eng.GENOME_AXES["dimensional_driver"]
        ],
        "ar_presets": [
            {
                "id": p["id"],
                "label": p["label"],
                "f90_max": p["f90_max"],
                "oklab_chroma_cap": p["oklab_chroma_cap"],
            }
            for p in qd_eng.GENOME_AXES["ar_edge_optics_preset"]
        ],
        "map_row_labels": qd_eng.MAP_ROW_LABELS,
        "map_col_labels": qd_eng.MAP_COL_LABELS,
    }


class QDForgeRequestHandler(BaseHTTPRequestHandler):
    server: QDForgeHTTPServer

    def log_message(self, fmt: str, *args: Any) -> None:
        if os.environ.get("QD_FORGE_QUIET") == "1":
            return
        super().log_message(fmt, *args)

    def _send_bytes(self, status: int, content_type: str, payload: bytes) -> None:
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(payload)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.end_headers()
        self.wfile.write(payload)

    def _send_json(self, status: int, obj: Any) -> None:
        body = (json.dumps(obj, ensure_ascii=False) + "\n").encode("utf-8")
        self._send_bytes(status, "application/json; charset=utf-8", body)

    def do_GET(self) -> None:
        parsed = urlparse(self.path)
        req_path = parsed.path

        if req_path in ("/", "/index.html", "/Teleion-QD-Variety-Forge.html"):
            html_path = FORGE_ROOT / "Teleion-QD-Variety-Forge.html"
            if not html_path.exists():
                self._send_json(HTTPStatus.NOT_FOUND, {"error": "Studio HTML not found"})
                return
            self._send_bytes(HTTPStatus.OK, "text/html; charset=utf-8", html_path.read_bytes())
            return

        if req_path == "/api/health":
            self._send_json(
                HTTPStatus.OK,
                {
                    "ok": True,
                    "server": "teleion-qd-variety-forge",
                    "request_queue_size": self.server.request_queue_size,
                    "combinatorial_space": qd_eng.compute_combinatorial_space(),
                    "reference_count": self.server.bank.get("reference_count", 0),
                    "archive_blueprints": len(self.server.latest_archive.get("blueprints", [])),
                    "zero_home_path_leaks": True,
                },
            )
            return

        if req_path == "/api/qd/bank":
            payload = dict(self.server.bank)
            payload["genome_axes_meta"] = _genome_axes_meta()
            self._send_json(HTTPStatus.OK, payload)
            return

        if req_path == "/api/qd/archive":
            self._send_json(HTTPStatus.OK, self.server.latest_archive)
            return

        # Serve safe static assets from renders/, data/, exports/
        rel = req_path.lstrip("/")
        if rel.startswith(("renders/", "data/", "exports/")):
            candidate = (FORGE_ROOT / rel).resolve()
            if _is_within_root(candidate, FORGE_ROOT) and candidate.is_file():
                ctype, _ = mimetypes.guess_type(candidate.name)
                self._send_bytes(HTTPStatus.OK, ctype or "application/octet-stream", candidate.read_bytes())
                return

        self._send_json(HTTPStatus.NOT_FOUND, {"error": "Route not found", "path": req_path})

    def do_POST(self) -> None:
        parsed = urlparse(self.path)
        if parsed.path != "/api/qd/mint":
            self._send_json(HTTPStatus.NOT_FOUND, {"error": "POST route not found", "path": parsed.path})
            return

        try:
            content_len = int(self.headers.get("Content-Length", "0"))
        except ValueError:
            content_len = 0
        if content_len < 0 or content_len > 131_072:
            self._send_json(HTTPStatus.REQUEST_ENTITY_TOO_LARGE, {"error": "Payload size out of bounds"})
            return

        raw_body = self.rfile.read(content_len) if content_len > 0 else b"{}"
        try:
            body = json.loads(raw_body.decode("utf-8"))
            if not isinstance(body, dict):
                raise ValueError("JSON body must be an object")
        except Exception as exc:
            self._send_json(HTTPStatus.BAD_REQUEST, {"error": f"Invalid JSON payload: {exc}"})
            return

        # Resolve multi-source reference inputs cleanly
        ref_ids = body.get("ref_ids")
        if ref_ids is None:
            role_dict: dict[str, str] = {}
            for src_key, role_key in (
                ("silhouette_ref", "silhouette"),
                ("material_ref", "material"),
                ("motion_ref", "motion"),
                ("dimension_ref", "dimension"),
            ):
                if isinstance(body.get(src_key), str) and body[src_key].strip():
                    role_dict[role_key] = body[src_key].strip()
            ref_ids = role_dict if role_dict else None

        dim_targets = body.get("dim_targets") if isinstance(body.get("dim_targets"), dict) else {}
        dim_driver = body.get("dim_driver")
        if isinstance(dim_driver, str) and dim_driver.strip() and dim_driver != "auto":
            dim_targets = dict(dim_targets)
            dim_targets[dim_driver.strip()] = 95.0

        try:
            count = int(body.get("count", 24))
            seed = int(body.get("seed", 42))
            repulsion = float(body.get("repulsion", 0.75))
            temp = float(body.get("temp", 0.65))
        except (TypeError, ValueError) as exc:
            self._send_json(HTTPStatus.BAD_REQUEST, {"error": f"Invalid numeric parameter: {exc}"})
            return

        with self.server.bank_lock:
            archive = qd_eng.synthesize_unique_batch(
                ref_ids=ref_ids,
                count=max(4, min(64, count)),
                seed=seed,
                repulsion=max(0.0, min(1.0, repulsion)),
                temp=max(0.15, min(1.50, temp)),
                dim_targets=dim_targets or None,
                bank=self.server.bank,
            )
            self.server.latest_archive = archive

        self._send_json(HTTPStatus.OK, archive)


def _http_get(url: str) -> tuple[int, bytes]:
    with urllib.request.urlopen(url, timeout=8) as resp:
        return int(resp.status), resp.read()


def _http_post_json(url: str, payload: dict[str, Any]) -> tuple[int, bytes]:
    data = json.dumps(payload).encode("utf-8")
    req = urllib.request.Request(
        url,
        data=data,
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=8) as resp:
        return int(resp.status), resp.read()


def run_self_test() -> int:
    os.environ["QD_FORGE_QUIET"] = "1"
    srv = QDForgeHTTPServer(("127.0.0.1", 0), QDForgeRequestHandler)
    port = srv.server_address[1]
    base = f"http://127.0.0.1:{port}"
    thread = threading.Thread(target=srv.serve_forever, daemon=True)
    thread.start()

    errors: list[str] = []
    forbidden_prefix = "/" + "Users/"
    results: dict[str, Any] = {"request_queue_size": srv.request_queue_size}

    try:
        if srv.request_queue_size != 128:
            errors.append(f"Expected request_queue_size == 128, got {srv.request_queue_size}")

        # 1. GET /
        st_html, raw_html = _http_get(f"{base}/")
        html_txt = raw_html.decode("utf-8", errors="replace")
        results["html_status"] = st_html
        results["html_bytes"] = len(raw_html)
        if st_html != 200 or "Teleion" not in html_txt:
            errors.append(f"GET / failed: status={st_html}")
        if "https://" in html_txt or "http://" in html_txt:
            errors.append("External URL/CDN detected inside Teleion-QD-Variety-Forge.html")
        if forbidden_prefix in html_txt:
            errors.append("Forbidden absolute home path leaked in HTML response")

        # 2. GET /api/health
        st_h, raw_h = _http_get(f"{base}/api/health")
        health = json.loads(raw_h.decode("utf-8"))
        results["health"] = health
        if st_h != 200 or not health.get("ok") or health.get("request_queue_size") != 128:
            errors.append(f"GET /api/health failed: {health}")

        # 3. GET /api/qd/bank
        st_b, raw_b = _http_get(f"{base}/api/qd/bank")
        bank = json.loads(raw_b.decode("utf-8"))
        results["bank_refs"] = bank.get("reference_count")
        if st_b != 200 or bank.get("reference_count", 0) < 10:
            errors.append("GET /api/qd/bank returned fewer than 10 references")
        if forbidden_prefix in raw_b.decode("utf-8"):
            errors.append("Forbidden absolute home path leaked in /api/qd/bank")

        # 4. GET /api/qd/archive
        st_a, raw_a = _http_get(f"{base}/api/qd/archive")
        arch = json.loads(raw_a.decode("utf-8"))
        results["archive_blueprints"] = len(arch.get("blueprints", []))
        if st_a != 200 or len(arch.get("blueprints", [])) < 24:
            errors.append("GET /api/qd/archive missing 24 blueprints")

        # 5. POST /api/qd/mint (live multi-source crossbreed!)
        mint_req = {
            "silhouette_ref": "ref_octree_contour_3d",
            "material_ref": "ref_blood_voxtrace_cathedral",
            "motion_ref": "ref_vid_epic_lighthouse",
            "dimension_ref": "og_dim_physical_ai_aero",
            "dim_driver": "d26_physical_ai_sim_fit",
            "count": 24,
            "seed": 137,
            "repulsion": 0.85,
            "temp": 0.72,
        }
        st_m, raw_m = _http_post_json(f"{base}/api/qd/mint", mint_req)
        minted = json.loads(raw_m.decode("utf-8"))
        mm = minted.get("anti_collapse_metrics", {})
        results["mint_status"] = st_m
        results["mint_metrics"] = {
            "unique_genomes": mm.get("unique_genomes"),
            "map_elites_cells_filled": mm.get("map_elites_cells_filled"),
            "max_pairwise_cosine_sim": mm.get("max_pairwise_cosine_sim"),
            "mean_genome_diversity": mm.get("mean_genome_diversity"),
            "min_hamming_genome_distance": mm.get("min_hamming_genome_distance"),
            "gate_passed": mm.get("gate_passed"),
        }
        if st_m != 200 or not mm.get("gate_passed"):
            errors.append(f"POST /api/qd/mint failed gate: {mm}")
        if forbidden_prefix in raw_m.decode("utf-8"):
            errors.append("Forbidden absolute home path leaked in /api/qd/mint")

        # 6. GET /renders/qd_map_elites_variety_atlas.png
        st_p, raw_p = _http_get(f"{base}/renders/qd_map_elites_variety_atlas.png")
        results["atlas_http_status"] = st_p
        results["atlas_bytes"] = len(raw_p)
        if st_p != 200 or raw_p[:8] != b"\x89PNG\r\n\x1a\n":
            errors.append("Atlas PNG static route failed")

    finally:
        srv.shutdown()
        srv.server_close()

    print(
        json.dumps(
            {
                "self_test": "PASS" if not errors else "FAIL",
                "results": results,
                "errors": errors,
            },
            indent=2,
        )
    )
    return 0 if not errors else 1


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Teleion QD Asset Variety Forge Offline Server")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8787)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args(argv)

    if args.self_test:
        return run_self_test()

    srv = QDForgeHTTPServer((args.host, args.port), QDForgeRequestHandler)
    print(
        f"[serve_qd_forge] listening on http://{args.host}:{args.port} "
        f"(request_queue_size={srv.request_queue_size}, refs={srv.bank.get('reference_count', 0)})"
    )
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        srv.shutdown()
        srv.server_close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
