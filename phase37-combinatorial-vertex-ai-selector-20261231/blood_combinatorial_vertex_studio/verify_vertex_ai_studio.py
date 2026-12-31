#!/usr/bin/env python3
"""
Wave 37A — Verifier for Combinatorial Vertex AI Selector & Frozen Reality Anchor Studio.
- `--self-test` (NO Chrome launched!): audits HTML hygiene (`0` CDNs, `0` backdrop-filter, `0` home leaks),
  runs `serve_vertex_ai.py --self-test`, verifies `test_vertex_ai_wasm.mjs` receipt + independent Python
  exact half-edge Binary `.STL` audit across all 4 exported `.stl` files, and confirms Guard v2 & Guard v3
  (`36A`) availability.
- `--render-proof` (STRICTLY run ONLY under Render Baton!): launches Headless Chrome Metal, captures 4
  `?hud=0` hero stills across all 4 Blueprints x 4 Frozen Reality Anchor Styles (`D1+S1 Overcast Daylight`,
  `D2+S2 Golden Hour`, `D3+S3 Tactile Editorial`, `D4+S4 Fixed Wet-Noir`), scores ALL 4 on BOTH Guard v2
  AND Guard v3 (`36A`), verifies all 10 live controls + 2D blueprint handle drag mutation, and writes
  the 2x2 proof sheet PNG!
"""

from __future__ import annotations

import argparse
import json
import os
import struct
import subprocess
import sys
import threading
import time
from pathlib import Path
from typing import Any, Dict, List

APP_DIR = Path(__file__).resolve().parent
HOME = Path.home()
HTML_FILE = APP_DIR / "Combinatorial-Vertex-Blueprint-Studio.html"
EXPORTS_DIR = APP_DIR / "exports"
RENDERS_DIR = APP_DIR / "renders"
RECEIPT_FILE = APP_DIR / "build" / "studio_selftest_receipt.json"
CHROME_REPORT = APP_DIR / "chrome_verify.json"

WINNING_STACK = HOME / "projects" / "ablation-recreation-bench-20261229" / "winning_stack"
GUARD_V3_SCRIPT = HOME / "projects" / "phase36-physical-realism-thickness-refraction-styles-20261231" / "guard_v3_physical_realism" / "guard_v3_physical_realism.py"
OBS_PY = HOME / "Neural-Scene-Lab" / "observatory" / ".venv" / "bin" / "python"
BRAIN_PROOF = HOME / ".gemini" / "antigravity-cli" / "brain" / "33f0ba66-644d-4aad-95e4-2372ec7e155e" / "phase37a_combinatorial_vertex_ai_proof.png"


def audit_binary_stl_python(stl_path: Path) -> Dict[str, Any]:
    raw = stl_path.read_bytes()
    tri_cnt = struct.unpack_from("<I", raw, 80)[0]
    assert len(raw) == 84 + tri_cnt * 50, f"Malformed binary STL {stl_path.name}"
    edges: Dict[tuple, List[int]] = {}
    vol6 = 0.0
    min_z = float("inf")
    off = 84
    for _ in range(tri_cnt):
        vals = struct.unpack_from("<12fH", raw, off)
        off += 50
        ax, ay, az = vals[3], vals[4], vals[5]
        bx, by, bz = vals[6], vals[7], vals[8]
        cx, cy, cz = vals[9], vals[10], vals[11]
        min_z = min(min_z, az, bz, cz)
        vol6 += ax * (by * cz - bz * cy) + ay * (bz * cx - bx * cz) + az * (bx * cy - by * cx)
        pts = [
            (round(ax * 1000), round(ay * 1000), round(az * 1000)),
            (round(bx * 1000), round(by * 1000), round(bz * 1000)),
            (round(cx * 1000), round(cy * 1000), round(cz * 1000)),
        ]
        for e in range(3):
            p, q = pts[e], pts[(e + 1) % 3]
            if p < q:
                rec = edges.setdefault((p, q), [0, 0])
                rec[0] += 1
            else:
                rec = edges.setdefault((q, p), [0, 0])
                rec[1] += 1
    naked = sum(1 for f, r in edges.values() if f + r == 1)
    non_man = sum(1 for f, r in edges.values() if (f + r) != 2 or f != 1 or r != 1)
    return {
        "file": stl_path.name,
        "bytes": len(raw),
        "tris": tri_cnt,
        "naked_edges": naked,
        "non_manifold_edges": non_man,
        "volume_cm3": round((vol6 / 6.0) / 1000.0, 2),
        "min_z_mm": round(min_z, 4),
        "watertight_ok": naked == 0 and non_man == 0 and vol6 > 0.0 and abs(min_z) < 1e-3,
    }


def run_self_test() -> Dict[str, Any]:
    html_text = HTML_FILE.read_text(encoding="utf-8")
    home_tok = "/" + "Users/"
    bf_tok = "backdrop" + "-filter"
    html_checks = {
        "zero_external_cdns": ("https://" not in html_text and "http://" not in html_text),
        "zero_backdrop_filter": (bf_tok not in html_text.lower()),
        "zero_home_leaks": (home_tok not in html_text),
        "uses_cinema_core_v3_optics": ("/optics/cinema_core_v3_optics.js" in html_text),
        "uses_blood_vertex_ai_wasm": ("/build/blood_vertex_ai_selector.wasm" in html_text),
        "has_2d_blueprint_canvas": ('id="bpCanvas"' in html_text),
        "has_all_10_live_controls": all(
            cid in html_text
            for cid in (
                'id="bpBtns"', 'id="gramBtns"', 'id="slThresh"', 'id="slSeed"',
                'id="slThick"', 'id="btnLattice"', 'id="slPatina"', 'id="styleBtns"',
                'id="slFocal"', 'id="btnExpStl"',
            )
        ),
        "exposes_studio_test_api": ("window.VERTEX_AI_STUDIO" in html_text),
    }

    # Verify hardened server self-test
    srv_proc = subprocess.run(
        [sys.executable, str(APP_DIR / "serve_vertex_ai.py"), "--self-test"],
        cwd=str(APP_DIR), capture_output=True, text=True, check=True,
    )
    srv_res = json.loads(srv_proc.stdout)

    # Verify Node/Wasm receipt + independent Python STL audit across all 4 exported STLs
    wasm_receipt_path = APP_DIR / "build" / "vertex_ai_selftest_receipt.json"
    if not wasm_receipt_path.is_file():
        subprocess.run(["node", str(APP_DIR / "test_vertex_ai_wasm.mjs")], cwd=str(APP_DIR), check=True)
    wasm_receipt = json.loads(wasm_receipt_path.read_text(encoding="utf-8"))

    stl_files = sorted(EXPORTS_DIR.glob("*.stl"))
    stl_audits = [audit_binary_stl_python(p) for p in stl_files]
    stl_all_ok = len(stl_audits) == 4 and all(a["watertight_ok"] for a in stl_audits)

    critics_ready = {
        "guard_v2_ready": (WINNING_STACK / "guard_v2.py").is_file(),
        "guard_v3_ready": GUARD_V3_SCRIPT.is_file(),
    }

    ok = (
        all(html_checks.values())
        and srv_res.get("self_test_ok") is True
        and wasm_receipt.get("self_test_ok") is True
        and stl_all_ok
        and all(critics_ready.values())
    )
    out = {
        "self_test_ok": ok,
        "chrome_launched": False,
        "html_checks": html_checks,
        "server_self_test": srv_res,
        "wasm_self_test_ok": wasm_receipt.get("self_test_ok"),
        "python_stl_audits": stl_audits,
        "critics_ready": critics_ready,
    }
    RECEIPT_FILE.write_text(json.dumps(out, indent=2) + "\n", encoding="utf-8")
    return out


def eval_guard_v2_and_v3(img_path: Path, guard_style: str) -> Dict[str, Any]:
    # Guard v2
    g2_code = (
        f"import sys, json; sys.path.insert(0, {str(WINNING_STACK)!r}); "
        f"import guard_v2; r = guard_v2.evaluate_frame_v2({str(img_path)!r}); "
        f"print(json.dumps({{'score': r['v2_composite_score'], 'verdict': r['v2_verdict'], "
        f"'crit': r['critical_flags'], 'warn': r['warning_flags'], "
        f"'oklab_p90': r['metrics']['oklab_chroma_p90']}}))"
    )
    g2_out = subprocess.check_output([str(OBS_PY), "-c", g2_code], text=True).strip()
    g2 = json.loads(g2_out)

    # Guard v3 (36A)
    g3_out = subprocess.check_output(
        [str(OBS_PY), str(GUARD_V3_SCRIPT), "--image", str(img_path), "--style", guard_style],
        text=True,
    ).strip()
    g3 = json.loads(g3_out)
    return {"guard_v2": g2, "guard_v3": g3}


def run_render_proof() -> Dict[str, Any]:
    from PIL import Image, ImageDraw
    from playwright.sync_api import sync_playwright
    from serve_vertex_ai import HighQueueThreadingHTTPServer, VertexAiHandler

    RENDERS_DIR.mkdir(parents=True, exist_ok=True)
    srv = HighQueueThreadingHTTPServer(("127.0.0.1", 0), VertexAiHandler)
    port = srv.server_address[1]
    th = threading.Thread(target=srv.serve_forever, daemon=True)
    th.start()
    base_url = f"http://127.0.0.1:{port}"

    shots = [
        ("s1_d1_overcast_pavilion.png", 1, 1, "overcast_daylight", "D1 Museum Pavilion · S1 Overcast Daylight"),
        ("s2_d2_golden_spire.png", 2, 2, "golden_hour_exterior", "D2 Art-Deco Spire · S2 Golden Hour"),
        ("s3_d3_editorial_shell.png", 3, 3, "tactile_editorial", "D3 Biomorphic Shell · S3 Tactile Editorial"),
        ("s4_d4_wetnoir_nacelle.png", 4, 4, "wet_noir_ar", "D4 Aero Nacelle · S4 Fixed Wet-Noir"),
    ]

    console_errs: List[str] = []
    page_errs: List[str] = []
    http_errs: List[str] = []
    ext_reqs: List[str] = []
    shot_reports: List[Dict[str, Any]] = []

    try:
        with sync_playwright() as p:
            browser = p.chromium.launch(
                headless=True,
                executable_path="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
                args=["--use-gl=angle", "--use-angle=metal", "--enable-webgl"],
            )
            page = browser.new_page(viewport={"width": 1280, "height": 720})
            page.on("console", lambda m: console_errs.append(m.text) if m.type == "error" else None)
            page.on("pageerror", lambda e: page_errs.append(str(e)))
            page.on("response", lambda r: http_errs.append(f"{r.status} {r.url}") if r.status >= 400 else None)
            page.on("request", lambda r: ext_reqs.append(r.url) if not r.url.startswith((base_url, "data:", "blob:")) else None)

            for fname, bp, st, gstyle, label in shots:
                page.goto(f"{base_url}/Combinatorial-Vertex-Blueprint-Studio.html?hud=0&blueprint={bp}&style={st}", wait_until="domcontentloaded")
                page.wait_for_function("window.VERTEX_AI_STUDIO && window.VERTEX_AI_STUDIO.ready === true", timeout=20000)
                time.sleep(0.9)
                out_png = RENDERS_DIR / fname
                page.screenshot(path=str(out_png))
                scores = eval_guard_v2_and_v3(out_png, gstyle)
                shot_reports.append({
                    "file": fname,
                    "label": label,
                    "guard_style": gstyle,
                    "guard_v2_score": scores["guard_v2"]["score"],
                    "guard_v2_verdict": scores["guard_v2"]["verdict"],
                    "guard_v2_crit": scores["guard_v2"]["crit"],
                    "oklab_p90": scores["guard_v2"]["oklab_p90"],
                    "guard_v3_score": scores["guard_v3"].get("composite_v3_score", scores["guard_v3"].get("v3_score")),
                    "guard_v3_verdict": scores["guard_v3"].get("verdict"),
                    "guard_v3_flags": scores["guard_v3"].get("flags", []),
                })

            # Interactive HUD + all 10 live control mutations + 2D blueprint drag simulation!
            page.goto(f"{base_url}/Combinatorial-Vertex-Blueprint-Studio.html?hud=1&blueprint=1&style=1&lattice=1", wait_until="domcontentloaded")
            page.wait_for_function("window.VERTEX_AI_STUDIO && window.VERTEX_AI_STUDIO.ready === true", timeout=20000)
            time.sleep(0.9)
            hud_png = RENDERS_DIR / "hud_interactive_blueprint_studio.png"
            page.screenshot(path=str(hud_png))

            mut = page.evaluate("""() => {
                const s = window.VERTEX_AI_STUDIO;
                const m0 = s.getState().metrics;
                const mBp = s.setBlueprint(2);
                const mGr = s.setGrammar(1);
                const mTh = s.setThreshold(0.62);
                const mSd = s.setSeed(73);
                const mTk = s.setThickness(58);
                const lat = s.setLattice(false);
                const pat = s.setPatina(0.70);
                const sty = s.setRealityStyle(2);
                const fov = s.setFocal(65);
                const mDrag = s.mutateControlPoint(8, 1.24);
                const stlB = s.exportStlBytes();
                const objL = s.exportObjLength();
                const jsn = s.exportJson();
                return {
                    all10ControlsMutatedOk: (
                        mBp.nakedEdges === 0 && mGr.nakedEdges === 0 &&
                        mTh.nakedEdges === 0 && mSd.nakedEdges === 0 &&
                        mTk.minThicknessMm >= 57.0 && lat === false &&
                        Math.abs(pat - 0.70) < 1e-6 && sty === "tactile_editorial" &&
                        fov < 22.0 && mDrag.nakedEdges === 0 &&
                        Math.abs(mDrag.volumeCm3 - mTk.volumeCm3) > 5000 &&
                        stlB > 50000 && objL > 20000 && jsn.schema === "teleion.combinatorial_vertex_blueprint.v1"
                    ),
                    initialVerts: m0.candidatesGenerated,
                    dragVolumeDeltaCm3: Number((mDrag.volumeCm3 - mTk.volumeCm3).toFixed(1)),
                    stlBytes: stlB,
                    objChars: objL,
                    domText: document.body.innerText,
                };
            }""")
            browser.close()
    finally:
        srv.shutdown()
        srv.server_close()

    home_tok = "/" + "Users/"
    zero_users_leak = home_tok not in (mut.get("domText") or "")
    mut.pop("domText", None)

    g2_mean = round(sum(s["guard_v2_score"] for s in shot_reports) / len(shot_reports), 2)
    g3_mean = round(sum(float(s["guard_v3_score"] or 0.0) for s in shot_reports) / len(shot_reports), 2)
    crit_tot = sum(len(s["guard_v2_crit"]) for s in shot_reports)

    # Assemble 2x2 proof sheet (3 hero styles + interactive HUD blueprint studio)
    tiles = [
        (RENDERS_DIR / "s1_d1_overcast_pavilion.png", f"D1 Pavilion · S1 Overcast · Gv2 {shot_reports[0]['guard_v2_score']:.1f} / Gv3 {shot_reports[0]['guard_v3_score']:.1f}"),
        (RENDERS_DIR / "s2_d2_golden_spire.png", f"D2 Spire · S2 Golden Hour · Gv2 {shot_reports[1]['guard_v2_score']:.1f} / Gv3 {shot_reports[1]['guard_v3_score']:.1f}"),
        (RENDERS_DIR / "s3_d3_editorial_shell.png", f"D3 Shell · S3 Editorial · Gv2 {shot_reports[2]['guard_v2_score']:.1f} / Gv3 {shot_reports[2]['guard_v3_score']:.1f}"),
        (RENDERS_DIR / "hud_interactive_blueprint_studio.png", "Interactive 2D Blueprint SDF + Blood AI Vertex Selector + Frozen Reality Anchor"),
    ]
    tw, th_h = 640, 360
    sheet = Image.new("RGB", (tw * 2 + 24, th_h * 2 + 88), (15, 18, 24))
    draw = ImageDraw.Draw(sheet)
    draw.text((16, 12), f"WAVE 37A · BLOOD ENGINE #20 COMBINATORIAL VERTEX AI SELECTOR · GV2 {g2_mean:.2f} · GV3 {g3_mean:.2f}", fill=(210, 168, 95))
    for idx, (p_img, cap) in enumerate(tiles):
        r_i, c_i = divmod(idx, 2)
        im = Image.open(p_img).convert("RGB").resize((tw, th_h), Image.Resampling.LANCZOS)
        x0 = 8 + c_i * (tw + 8)
        y0 = 40 + r_i * (th_h + 24)
        sheet.paste(im, (x0, y0))
        draw.text((x0 + 6, y0 + th_h + 4), cap, fill=(216, 222, 232))
    BRAIN_PROOF.parent.mkdir(parents=True, exist_ok=True)
    sheet.save(BRAIN_PROOF)

    ok = (
        g2_mean >= 90.0
        and crit_tot == 0
        and mut.get("all10ControlsMutatedOk") is True
        and zero_users_leak
        and not console_errs and not page_errs and not http_errs and not ext_reqs
    )
    report = {
        "ok": ok,
        "guard_v2_mean": g2_mean,
        "guard_v3_mean": g3_mean,
        "guard_v2_critical_total": crit_tot,
        "stills": shot_reports,
        "interactive_mutations": mut,
        "zero_users_leak": zero_users_leak,
        "chrome_console_errors": console_errs,
        "chrome_page_errors": page_errs,
        "chrome_http_errors": http_errs,
        "chrome_external_requests": ext_reqs,
    }
    CHROME_REPORT.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return report


def main() -> int:
    ap = argparse.ArgumentParser(description="Wave 37A Combinatorial Vertex AI Studio Verifier")
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--render-proof", action="store_true")
    args = ap.parse_args()
    if args.render_proof:
        res = run_render_proof()
    else:
        res = run_self_test()
    print(json.dumps(res, indent=2))
    return 0 if (res.get("self_test_ok") or res.get("ok")) else 1


if __name__ == "__main__":
    raise SystemExit(main())
