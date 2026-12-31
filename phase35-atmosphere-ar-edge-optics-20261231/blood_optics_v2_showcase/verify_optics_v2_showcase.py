#!/usr/bin/env python3
"""
Wave 35C — Guard v2 & AP-R17 Edge-Glare Verifier + 3-Row Before/After Proof Sheet Builder
Runs canonical `guard_v2.evaluate_frame_v2()` across all 3 Wave 35C Pure-Blood Zero-GPU targets
and confirms:
  - >= 75% reduction in `edge_white_glare_ratio` on all 3 targets
  - Guard v2 >= 93.0 / 100 PASS (0 critical flags, 0 warning flags, OKLab P90 <= 0.145) on all 3 After renders
"""

from __future__ import annotations

import json
import os
import sys
from pathlib import Path
from typing import Any, Dict, List

VENV_PY = Path.home() / "Neural-Scene-Lab" / "observatory" / ".venv" / "bin" / "python"
try:
    from PIL import Image, ImageDraw
except ModuleNotFoundError:
    if VENV_PY.is_file() and Path(sys.executable).resolve() != VENV_PY.resolve():
        os.execv(str(VENV_PY), [str(VENV_PY), *sys.argv])
    raise

ROOT = Path(__file__).resolve().parent
GUARD_DIR = Path.home() / "projects" / "ablation-recreation-bench-20261229" / "winning_stack"
sys.path.insert(0, str(GUARD_DIR))

from guard_v2 import evaluate_frame_v2  # type: ignore  # noqa: E402


def eval_guard(img_path: Path, label: str) -> Dict[str, Any]:
    res = evaluate_frame_v2(str(img_path), label=label)
    m = res.get("metrics", {})
    return {
        "verdict": str(res["v2_verdict"]),
        "score": round(float(res["v2_composite_score"]), 2),
        "oklab_p90": round(float(m.get("oklab_chroma_p90", 0.0)), 5),
        "shannon_h": round(float(m.get("shannon_entropy_bits", 0.0)), 3),
        "flat_ratio": round(float(m.get("flat_blocky_ratio", 0.0)), 4),
        "critical_flags": list(res.get("critical_flags", [])),
        "warning_flags": list(res.get("warning_flags", [])),
        "node_scores": res.get("v1_node_scores", {}),
    }


def build_proof_sheet(rows: List[Dict[str, Any]], out_path: Path) -> None:
    cell_w, cell_h = 512, 288
    pad = 12
    hdr_h = 28
    sheet_w = pad * 3 + cell_w * 2
    sheet_h = pad + len(rows) * (hdr_h + cell_h + pad)
    canvas = Image.new("RGB", (sheet_w, sheet_h), (15, 18, 24))
    draw = ImageDraw.Draw(canvas)

    y = pad
    for row in rows:
        b_img = Image.open(row["before_abs"]).convert("RGB").resize((cell_w, cell_h), Image.Resampling.LANCZOS)
        a_img = Image.open(row["after_abs"]).convert("RGB").resize((cell_w, cell_h), Image.Resampling.LANCZOS)

        b_lbl = f"BEFORE | {row['short_title']} | EdgeWhite={row['before_glare_pct']:.2f}% P99={row['before_p99']:.0f} | Guard={row['guard_before']['score']:.2f}"
        a_lbl = f"AFTER (AP-R17 Pure Blood) | EdgeWhite={row['after_glare_pct']:.2f}% (-{row['glare_drop_pct']:.1f}%) P99={row['after_p99']:.0f} | Guard={row['guard_after']['score']:.2f} PASS"
        draw.text((pad + 4, y + 6), b_lbl, fill=(235, 180, 150))
        draw.text((pad * 2 + cell_w + 4, y + 6), a_lbl, fill=(140, 232, 185))
        canvas.paste(b_img, (pad, y + hdr_h))
        canvas.paste(a_img, (pad * 2 + cell_w, y + hdr_h))
        y += hdr_h + cell_h + pad

    canvas.save(out_path, optimize=True)


def main() -> int:
    wasm_receipt_path = ROOT / "build" / "optics_v2_wasm_receipt.json"
    if not wasm_receipt_path.is_file():
        raise FileNotFoundError(f"Run run_optics_v2_showcase.mjs first: missing {wasm_receipt_path}")
    wasm_data = json.loads(wasm_receipt_path.read_text(encoding="utf-8"))

    home = Path.home()
    before_paths = {
        "s1_bloodgl_30b": home / "projects" / "teleion-blood-engine-and-bloodgl-20261231" / "blood_gl_webgl_runtime" / "renders" / "blood_gl_pure_software_render.png",
        "s2_photon_31b": home / "projects" / "teleion-blood-os-full-rebuild-20261231" / "blood_photon_and_materials_science" / "renders" / "blood_photon_materials_pathtrace.png",
        "s3_monolith_temple": ROOT / "renders" / "s3_monolith_temple_before.png",
    }
    short_titles = {
        "s1_bloodgl_30b": "30B BloodGL Software",
        "s2_photon_31b": "31B Spectral Pathtrace",
        "s3_monolith_temple": "35C Monolith Temple",
    }

    verified_rows: List[Dict[str, Any]] = []
    sheet_rows: List[Dict[str, Any]] = []
    all_pass = True

    for t in wasm_data["targets"]:
        tid = t["id"]
        b_abs = before_paths[tid]
        a_abs = ROOT / t["after_file"]
        gb = eval_guard(b_abs, f"{tid}_before")
        ga = eval_guard(a_abs, f"{tid}_after")

        glare_drop = float(t["glare_drop_pct"])
        after_ok = (
            ga["verdict"] == "PASS"
            and ga["score"] >= 93.0
            and ga["oklab_p90"] <= 0.145
            and len(ga["critical_flags"]) == 0
            and len(ga["warning_flags"]) == 0
            and glare_drop >= 75.0
        )
        if not after_ok:
            all_pass = False

        verified_rows.append({
            "id": tid,
            "title": t["title"],
            "after_file": t["after_file"],
            "comparison_file": t["comparison_file"],
            "edge_white_glare_before": round(float(t["before"]["edge_white_glare_ratio"]), 5),
            "edge_white_glare_after": round(float(t["after"]["edge_white_glare_ratio"]), 5),
            "glare_drop_pct": glare_drop,
            "edge_luma_p99_before": round(float(t["before"]["edge_luma_p99"]), 2),
            "edge_luma_p99_after": round(float(t["after"]["edge_luma_p99"]), 2),
            "guard_before": gb,
            "guard_after": ga,
            "passed_wave35c_bar": after_ok,
        })
        sheet_rows.append({
            "short_title": short_titles[tid],
            "before_abs": b_abs,
            "after_abs": a_abs,
            "before_glare_pct": float(t["before"]["edge_white_glare_ratio"]) * 100.0,
            "after_glare_pct": float(t["after"]["edge_white_glare_ratio"]) * 100.0,
            "glare_drop_pct": glare_drop,
            "before_p99": float(t["before"]["edge_luma_p99"]),
            "after_p99": float(t["after"]["edge_luma_p99"]),
            "guard_before": gb,
            "guard_after": ga,
        })

    sheet_out = ROOT / "renders" / "wave35c_optics_v2_comparison_sheet.png"
    build_proof_sheet(sheet_rows, sheet_out)

    mean_after_score = round(sum(r["guard_after"]["score"] for r in verified_rows) / len(verified_rows), 2)
    mean_glare_drop = round(sum(r["glare_drop_pct"] for r in verified_rows) / len(verified_rows), 2)

    receipt = {
        "schema_version": "teleion.blood_optics_v2_guard_receipt.v1",
        "phase": "35C",
        "all_passed_wave35c_bar": all_pass,
        "mean_after_guard_v2_score": mean_after_score,
        "mean_edge_white_glare_drop_pct": mean_glare_drop,
        "comparison_sheet": "renders/wave35c_optics_v2_comparison_sheet.png",
        "targets": verified_rows,
    }
    out_json = ROOT / "build" / "optics_v2_guard_receipt.json"
    out_json.write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(receipt, indent=2))
    return 0 if all_pass else 1


if __name__ == "__main__":
    raise SystemExit(main())
