#!/usr/bin/env python3
"""
Wave 31C — Pure-Blood vs Python Guard v2 Numerical Parity & Wasm Speedup Benchmark + Independent STL Half-Edge Audit.
Compares `bpp_guard_pixel_metrics` in `blood_polygon_pixel.wasm` directly against canonical Python
`anti_cartoon_guard_graph.evaluate_frame()` on real PNG renders, and verifies exported Binary `.STL` manifolds.
"""

from __future__ import annotations

import json
import os
import struct
import subprocess
import sys
import tempfile
import time
from collections import defaultdict
from pathlib import Path
from typing import Any, Dict, List, Tuple

import numpy as np
from PIL import Image

HOME = Path.home()
DIR = Path(__file__).resolve().parent
BUILD_DIR = DIR / "build"
EXPORTS_DIR = DIR / "exports"

sys.path.insert(0, str(HOME / "Neural-Scene-Lab" / "observatory" / "cinema_real_assets"))
import anti_cartoon_guard_graph as guard_v1  # type: ignore


def find_node_bin() -> str:
    codex_root = HOME / "Library" / "Application Support" / "Codex" / "artifact-sessions" / "runtime-generations"
    cands = sorted(codex_root.glob("generation-*/runtime/bin/node"))
    if cands:
        return str(cands[-1])
    return "node"


def audit_binary_stl_half_edge(stl_path: Path) -> Dict[str, Any]:
    data = stl_path.read_bytes()
    tri_count = struct.unpack_from("<I", data, 80)[0]
    assert len(data) == 84 + tri_count * 50, f"STL size mismatch for {stl_path.name}"
    edge_counts: Dict[Tuple[Tuple[int, int, int], Tuple[int, int, int]], int] = defaultdict(int)
    dir_edges: Dict[Tuple[Tuple[int, int, int], Tuple[int, int, int]], int] = defaultdict(int)
    vol6 = 0.0
    off = 84
    for _ in range(tri_count):
        vals = struct.unpack_from("<12fH", data, off)
        off += 50
        v0 = (vals[3], vals[4], vals[5])
        v1 = (vals[6], vals[7], vals[8])
        v2 = (vals[9], vals[10], vals[11])
        q0 = (round(v0[0] * 1000), round(v0[1] * 1000), round(v0[2] * 1000))
        q1 = (round(v1[0] * 1000), round(v1[1] * 1000), round(v1[2] * 1000))
        q2 = (round(v2[0] * 1000), round(v2[1] * 1000), round(v2[2] * 1000))
        vol6 += (
            v0[0] * (v1[1] * v2[2] - v1[2] * v2[1])
            + v0[1] * (v1[2] * v2[0] - v1[0] * v2[2])
            + v0[2] * (v1[0] * v2[1] - v1[1] * v2[0])
        )
        for a, b in ((q0, q1), (q1, q2), (q2, q0)):
            key = (a, b) if a < b else (b, a)
            edge_counts[key] += 1
            dir_edges[(a, b)] += 1
    naked = sum(1 for c in edge_counts.values() if c == 1)
    non_manifold = sum(1 for c in edge_counts.values() if c != 2 and c != 1)
    orient_mismatch = sum(1 for (a, b), c in dir_edges.items() if c != 1 or dir_edges.get((b, a), 0) != 1)
    return {
        "file": stl_path.name,
        "bytes": len(data),
        "triangles": tri_count,
        "unique_edges": len(edge_counts),
        "naked_edges": naked,
        "non_manifold_edges": non_manifold,
        "orientation_mismatches": orient_mismatch,
        "volume_cm3": round((vol6 / 6.0) / 1000.0, 4),
        "watertight_manifold_ok": naked == 0 and non_manifold == 0 and orient_mismatch == 0 and vol6 > 0,
    }


def main() -> int:
    node_bin = find_node_bin()
    candidates = [
        ("blood_gl_pure_software_render", HOME / "projects" / "teleion-blood-engine-and-bloodgl-20261231" / "blood_gl_webgl_runtime" / "renders" / "blood_gl_pure_software_render.png"),
        ("wave26c_blood_phonk_hero", HOME / "projects" / "wave26-blood-creative-foundry-20261231" / "blood_3d_phonk_factory" / "renders" / "s1_neon_viaduct_hero.png"),
        ("wave26e_phonk_director_hero", HOME / "projects" / "wave26-blood-creative-foundry-20261231" / "phonk_3d_quality_calibrator" / "renders" / "d1_cybertron_nocturne.png"),
    ]
    targets = [(label, p) for label, p in candidates if p.is_file()]
    assert len(targets) >= 2, "Need at least 2 real PNG renders for parity benchmark"

    # Prepare raw RGBA buffers matching guard_v1's max_width=768 exact evaluation resolution
    py_results: List[Dict[str, Any]] = []
    manifest_entries: List[Dict[str, Any]] = []

    with tempfile.TemporaryDirectory(prefix="teleion_bpp_bench_") as tmp_dir:
        tmp = Path(tmp_dir)
        for label, img_path in targets:
            img = Image.open(img_path).convert("RGB")
            ow, oh = img.size
            if ow > 768:
                sc = 768.0 / float(ow)
                img_eval = img.resize((768, max(64, int(round(oh * sc)))), Image.Resampling.LANCZOS)
            else:
                img_eval = img
            w, h = img_eval.size
            rgba = np.asarray(img_eval.convert("RGBA"), dtype=np.uint8)
            raw_path = tmp / f"{label}.rgba"
            raw_path.write_bytes(rgba.tobytes())

            # Time Python canonical core metrics (5 warm runs on the exact same pre-resized array, fair apples-to-apples!)
            rgb255 = np.asarray(img_eval, dtype=np.float64)
            rgb01 = rgb255 / 255.0
            # Warmup
            l01 = 0.2126 * rgb01[..., 0] + 0.7152 * rgb01[..., 1] + 0.0722 * rgb01[..., 2]
            l255 = l01 * 255.0
            _ = guard_v1._sobel_gradients(l01)
            _ = guard_v1._shannon_entropy_bits(l255)
            _ = guard_v1._blocky_flat_metrics(l255, rgb255)
            _ = guard_v1._rgb_to_oklab_chroma(rgb01)

            py_iters = 5
            t0 = time.perf_counter()
            for _ in range(py_iters):
                l01 = 0.2126 * rgb01[..., 0] + 0.7152 * rgb01[..., 1] + 0.0722 * rgb01[..., 2]
                l255 = l01 * 255.0
                gx, gy, mag = guard_v1._sobel_gradients(l01)
                orient = guard_v1._orientation_silhouette_metrics(gx, gy, mag)
                ent = guard_v1._shannon_entropy_bits(l255)
                blocky = guard_v1._blocky_flat_metrics(l255, rgb255)
                _, chroma = guard_v1._rgb_to_oklab_chroma(rgb01)
                p50 = float(np.percentile(chroma, 50))
                p90 = float(np.percentile(chroma, 90))
                p99 = float(np.percentile(chroma, 99))
            py_ms = ((time.perf_counter() - t0) * 1000.0) / py_iters

            # Also capture full evaluate_frame() wall time for reference
            t_full0 = time.perf_counter()
            ev_full = guard_v1.evaluate_frame(str(img_path), label=label)
            py_full_ms = (time.perf_counter() - t_full0) * 1000.0

            py_results.append({
                "label": label,
                "width": w,
                "height": h,
                "py_core_ms": round(py_ms, 2),
                "py_full_guard_ms": round(py_full_ms, 2),
                "py_guard_score": round(ev_full.composite_score, 2),
                "py_metrics": {
                    "oklab_p50": round(p50, 5),
                    "oklab_p90": round(p90, 5),
                    "oklab_p99": round(p99, 5),
                    "shannon_entropy_bits": round(ent, 5),
                    "sobel_edge_density": round(orient["sobel_edge_density"], 5),
                    "flat_blocky_ratio_9x9": round(blocky["flat_blocky_ratio"], 5),
                    "orientation_entropy_bits": round(orient["orientation_entropy_bits"], 5),
                },
            })
            manifest_entries.append({"label": label, "raw_path": str(raw_path), "w": w, "h": h})

        # Run Pure-Blood Wasm benchmark in one Node process (warmup + 5 timed iterations each!)
        runner = tmp / "run_wasm_bench.mjs"
        runner.write_text(
            f"""
import {{ readFile }} from "node:fs/promises";
import {{ loadBloodPolygonPixel }} from {json.dumps(str(DIR / "blood_polygon_pixel_bridge.mjs"))};
const eng = await loadBloodPolygonPixel({json.dumps(str(BUILD_DIR / "blood_polygon_pixel.wasm"))});
const entries = {json.dumps(manifest_entries)};
const out = [];
for (const e of entries) {{
  const rgba = new Uint8Array(await readFile(e.raw_path));
  eng.evalGuardPixelMetrics(rgba, e.w, e.h, 1); // warm JIT/Wasm
  const m = eng.evalGuardPixelMetrics(rgba, e.w, e.h, 5);
  out.push({{ label: e.label, ...m }});
}}
console.log(JSON.stringify(out));
""",
            encoding="utf-8",
        )
        proc = subprocess.run([node_bin, str(runner)], capture_output=True, text=True, timeout=60)
        if proc.returncode != 0:
            raise RuntimeError(f"Node Wasm bench failed ({proc.returncode}):\nSTDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}")
        wasm_results = {r["label"]: r for r in json.loads(proc.stdout)}

    comparisons: List[Dict[str, Any]] = []
    max_deltas = {
        "oklab_p90": 0.0,
        "shannon_entropy_bits": 0.0,
        "sobel_edge_density": 0.0,
        "flat_blocky_ratio_9x9": 0.0,
        "orientation_entropy_bits": 0.0,
    }
    speedups_core = []
    speedups_full = []
    for pr in py_results:
        wr = wasm_results[pr["label"]]
        pm = pr["py_metrics"]
        deltas = {
            k: round(abs(pm[k] - float(wr[k])), 5)
            for k in max_deltas
        }
        for k, d in deltas.items():
            if d > max_deltas[k]:
                max_deltas[k] = d
        sp_core = pr["py_core_ms"] / max(wr["elapsed_ms"], 0.01)
        sp_full = pr["py_full_guard_ms"] / max(wr["elapsed_ms"], 0.01)
        speedups_core.append(sp_core)
        speedups_full.append(sp_full)
        comparisons.append({
            "label": pr["label"],
            "resolution": f"{pr['width']}x{pr['height']}",
            "py_guard_score": pr["py_guard_score"],
            "py_core_ms": pr["py_core_ms"],
            "py_full_guard_ms": pr["py_full_guard_ms"],
            "blood_wasm_ms": round(float(wr["elapsed_ms"]), 2),
            "speedup_vs_py_core": round(sp_core, 2),
            "speedup_vs_py_full": round(sp_full, 2),
            "py_metrics": pm,
            "blood_metrics": {
                "oklab_p50": round(float(wr["oklab_p50"]), 5),
                "oklab_p90": round(float(wr["oklab_p90"]), 5),
                "oklab_p99": round(float(wr["oklab_p99"]), 5),
                "shannon_entropy_bits": round(float(wr["shannon_entropy_bits"]), 5),
                "sobel_edge_density": round(float(wr["sobel_edge_density"]), 5),
                "flat_blocky_ratio_9x9": round(float(wr["flat_blocky_ratio_9x9"]), 5),
                "flat_blocky_ratio_16x16": round(float(wr["flat_blocky_ratio_16x16"]), 5),
                "orientation_entropy_bits": round(float(wr["orientation_entropy_bits"]), 5),
            },
            "abs_deltas": deltas,
        })

    # Independent Python half-edge audit of exported Binary .STL meshes
    stl_audits = [audit_binary_stl_half_edge(p) for p in sorted(EXPORTS_DIR.glob("*.stl"))]
    assert len(stl_audits) >= 3 and all(a["watertight_manifold_ok"] for a in stl_audits), f"STL manifold audit failed: {stl_audits}"

    parity_ok = (
        max_deltas["oklab_p90"] <= 0.002
        and max_deltas["shannon_entropy_bits"] <= 0.005
        and max_deltas["sobel_edge_density"] <= 0.001
        and max_deltas["flat_blocky_ratio_9x9"] <= 0.005
        and max_deltas["orientation_entropy_bits"] <= 0.02
    )
    report = {
        "schema_version": "teleion.blood_guard_parity_benchmark.v1",
        "parity_ok": parity_ok,
        "all_stls_watertight_manifold_ok": all(a["watertight_manifold_ok"] for a in stl_audits),
        "max_abs_deltas": max_deltas,
        "mean_speedup_vs_py_core": round(float(np.mean(speedups_core)), 2),
        "mean_speedup_vs_py_full": round(float(np.mean(speedups_full)), 2),
        "image_comparisons": comparisons,
        "independent_stl_audits": stl_audits,
    }
    (BUILD_DIR / "guard_parity_benchmark.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, indent=2))
    assert parity_ok, f"Parity exceeded tolerances: {max_deltas}"
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
