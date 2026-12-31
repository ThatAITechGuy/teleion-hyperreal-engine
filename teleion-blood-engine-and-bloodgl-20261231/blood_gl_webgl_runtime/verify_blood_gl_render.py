#!/usr/bin/env python3
"""
Wave 30B — Independent Visual & OKLab Anti-Cartoon Audit on Pure-Blood Software Render
======================================================================================
Verifies `renders/blood_gl_pure_software_render.png` (rendered 100% inside pure
`blood_gl.wasm` with ZERO GPU!) against OKLab P90 <= 0.145, non-trivial Shannon
entropy, luminance contrast, and canonical Guard v2 telemetry.
"""

from __future__ import annotations

import json
import os
import sys
from pathlib import Path

DIR = Path(__file__).resolve().parent
HOME = Path.home()
PNG_PATH = DIR / "renders" / "blood_gl_pure_software_render.png"
REPORT_PATH = DIR / "build" / "blood_gl_render_audit.json"
GUARD_DIR = HOME / "projects" / "ablation-recreation-bench-20261229" / "winning_stack"

VENV_PY = HOME / "Codex-Variants" / ".venv" / "bin" / "python"
if VENV_PY.is_file() and Path(sys.executable).resolve() != VENV_PY.resolve():
    os.execv(str(VENV_PY), [str(VENV_PY), *sys.argv])

sys.path.insert(0, str(GUARD_DIR))
import guard_v2  # type: ignore


def main() -> int:
    assert PNG_PATH.is_file(), f"Missing pure-Blood render: {PNG_PATH}"
    ev = guard_v2.evaluate_frame_v2(
        str(PNG_PATH),
        label="BloodGL_PureSoftware_640x360",
        metadata={"scene_type": "blood_software_rasterizer", "shot_role": "hero", "triangles": 100000, "draw_calls": 4},
    )
    m = ev["metrics"]
    assert m["oklab_chroma_p90"] <= 0.145, f"OKLab P90 breach: {m['oklab_chroma_p90']}"
    assert m["shannon_entropy_bits"] >= 5.5, f"Low entropy: {m['shannon_entropy_bits']}"
    assert m["yavg_bt709"] >= 22.0, f"Too dark: {m['yavg_bt709']}"

    summary = {
        "ok": True,
        "file": "renders/blood_gl_pure_software_render.png",
        "v2_composite_score": ev["v2_composite_score"],
        "v2_verdict": ev["v2_verdict"],
        "critical_flags": ev["critical_flags"],
        "warning_flags": ev["warning_flags"],
        "node_scores": ev["v1_node_scores"],
        "oklab_chroma_p90": m["oklab_chroma_p90"],
        "shannon_entropy_bits": m["shannon_entropy_bits"],
        "yavg_bt709": m["yavg_bt709"],
        "flat_blocky_ratio": m["flat_blocky_ratio"],
        "sobel_edge_density": m["sobel_edge_density"],
        "spectral_beta": m["spectral_beta"],
    }
    REPORT_PATH.write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(summary, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
