#!/usr/bin/env python3
"""Wave 31B — Guard v2 Photoreal & Anti-Cartoon Verifier for Pure-Blood Spectral Pathtracer."""
from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent
GUARD_DIR = Path.home() / "projects" / "ablation-recreation-bench-20261229" / "winning_stack"
sys.path.insert(0, str(GUARD_DIR))

from guard_v2 import evaluate_frame_v2  # type: ignore  # noqa: E402


def main() -> int:
    png_path = ROOT / "renders" / "blood_photon_materials_pathtrace.png"
    if not png_path.is_file():
        raise FileNotFoundError(f"Missing pathtrace render: {png_path}")

    res = evaluate_frame_v2(str(png_path))
    oklab_p90 = float(res["metrics"]["oklab_chroma_p90"])
    score = float(res["v2_composite_score"])
    verdict = str(res["v2_verdict"])
    crit = list(res.get("critical_flags", []))
    warn = list(res.get("warning_flags", []))
    passed = bool(verdict == "PASS" and score >= 88.0 and oklab_p90 <= 0.145 and len(crit) == 0)

    receipt = {
        "schema_version": "teleion.blood_photon_render_guard.v1",
        "phase": "31B",
        "render_file": "renders/blood_photon_materials_pathtrace.png",
        "verdict": verdict,
        "passed_wave31b_bar": passed,
        "composite_score": round(score, 2),
        "oklab_chroma_p90": round(oklab_p90, 5),
        "critical_flags": crit,
        "warning_flags": warn,
        "node_scores": res.get("v1_node_scores", {}),
        "metrics": res.get("metrics", {}),
    }
    out_path = ROOT / "build" / "photon_render_guard_receipt.json"
    out_path.write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(receipt, indent=2))
    return 0 if passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
