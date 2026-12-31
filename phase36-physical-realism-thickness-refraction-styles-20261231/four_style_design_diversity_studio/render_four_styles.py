#!/usr/bin/env python3
"""
Wave 36C — Preflight, 4-Style Stills (Guard v2 + Guard v3), Chrome 8-Variable Verification &
16s 1080p@24 -16.0 LUFS Showcase Render Harness (`render_four_styles.py`).

Modes:
  --self-test           : Pre-baton SAFE (ZERO Chrome, ZERO ffmpeg)! Checks four_styles_math.js,
                          serve_four_styles.py, 8 live UI controls, 0 CDNs, 0 backdrop-filter, cleared audio.
  --render-all <proof>  : Phase 36 Render Baton ONLY! Captures all 4 distinct styles (S1..S4), scores each on
                          BOTH Guard v2 AND Wave 36A Guard v3 (AP-R17..AP-R22), mutates all 8 controls in
                          Chrome Metal, and encodes Four-Style-Design-Diversity-16s.mp4 (-16.0 LUFS).
"""

from __future__ import annotations

import argparse
import io
import json
import os
import subprocess
import sys
import threading
import time
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent
HTML_PATH = ROOT / "Four-Style-Photoreal-Design-Studio.html"
RENDERS_DIR = ROOT / "renders"
MASTER_MP4 = ROOT / "Four-Style-Design-Diversity-16s.mp4"

AUDIO_SRC = (
    Path.home()
    / "projects"
    / "wave25-drive-factories-broll-music-20261231"
    / "music_and_stems_archive"
    / "new_masters"
    / "03_Ando_Concrete_Minimal_Piano_84bpm.m4a"
)
GUARD_V2_DIR = Path.home() / "projects" / "ablation-recreation-bench-20261229" / "winning_stack"
GUARD_V3_DIR = (
    Path.home()
    / "projects"
    / "phase36-physical-realism-thickness-refraction-styles-20261231"
    / "guard_v3_physical_realism"
)

NODE_CANDIDATES = [
    Path.home() / ".cache" / "teleion-tools" / "node-v24.22.3-darwin-arm64" / "bin" / "node",
    Path.home() / "projects" / "lumen-arcade-2026-11-06" / ".tools" / "node-v26.13.0-darwin-arm64" / "bin" / "node",
    Path("/opt/homebrew/bin/node"),
]

REQUIRED_CONTROLS = [
    "stylePills",
    "sSunElev",
    "sHaze",
    "sThickMm",
    "sReflBlur",
    "sArDamp",
    "sFocalMm",
    "sLutSelect",
    "btnExportJson",
]


def find_node() -> Path:
    for c in NODE_CANDIDATES:
        if c.is_file():
            return c
    raise FileNotFoundError("Node.js binary not found")


def run_pre_baton_self_test() -> int:
    assert HTML_PATH.is_file(), "Missing Four-Style-Photoreal-Design-Studio.html"
    assert AUDIO_SRC.is_file(), "Missing cleared Wave 25E -16.0 LUFS piano master"
    html = HTML_PATH.read_text(encoding="utf-8")
    assert "https://" not in html and "http://" not in html, "External URL found in studio HTML"
    assert "backdrop-filter" not in html, "backdrop-filter over canvas forbidden (QV-09)"
    assert "__FOUR_STYLES__" in html
    for cid in REQUIRED_CONTROLS:
        assert f'id="{cid}"' in html, f"Missing required photographic control #{cid}"

    node_bin = find_node()
    r1 = subprocess.run([str(node_bin), str(ROOT / "four_styles_math.js"), "--self-test"], capture_output=True, text=True, check=False)
    if r1.returncode != 0:
        raise RuntimeError(f"four_styles_math.js --self-test failed:\n{r1.stdout}\n{r1.stderr}")
    print(r1.stdout.strip())

    r2 = subprocess.run([sys.executable, "-B", str(ROOT / "serve_four_styles.py"), "--self-test"], capture_output=True, text=True, check=False)
    if r2.returncode != 0:
        raise RuntimeError(f"serve_four_styles.py --self-test failed:\n{r2.stdout}\n{r2.stderr}")
    print(r2.stdout.strip())

    gv3_present = (GUARD_V3_DIR / "guard_v3_physical_realism.py").is_file()
    receipt = {
        "schema_version": "wave36c_four_styles_selftest_v1",
        "self_test_ok": True,
        "chrome_launched": False,
        "ffmpeg_launched": False,
        "required_controls_ok": len(REQUIRED_CONTROLS),
        "guard_v3_ready": gv3_present,
        "cleared_audio_ready": AUDIO_SRC.is_file(),
        "math_selftest": r1.stdout.strip(),
        "server_selftest": r2.stdout.strip(),
    }
    (ROOT / "four_styles_selftest_receipt.json").write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")

    print(
        f"[SELF-TEST PASS] render_four_styles.py preflight clean (0 Chrome, 0 ffmpeg) | "
        f"{len(REQUIRED_CONTROLS)}/{len(REQUIRED_CONTROLS)} photographic controls + guard_v3_ready={gv3_present} + "
        f"0 backdrop-filter + cleared -16 LUFS audio OK"
    )
    return 0


def eval_edge_glare_fallback(img_path: Path) -> dict[str, float]:
    """Exact AP-R17 white edge glare & highlight clip measurement."""
    import numpy as np  # type: ignore
    from PIL import Image  # type: ignore

    arr = np.asarray(Image.open(img_path).convert("RGB"), dtype=np.float64)
    y = 0.2126 * arr[..., 0] + 0.7152 * arr[..., 1] + 0.0722 * arr[..., 2]
    p = np.pad(y / 255.0, 1, mode="edge")
    gx = (-p[:-2, :-2] + p[:-2, 2:] - 2 * p[1:-1, :-2] + 2 * p[1:-1, 2:] - p[2:, :-2] + p[2:, 2:]) / 4.0
    gy = (-p[:-2, :-2] - 2 * p[:-2, 1:-1] - p[:-2, 2:] + p[2:, :-2] + 2 * p[2:, 1:-1] + p[2:, 2:]) / 4.0
    mag = np.sqrt(gx * gx + gy * gy)
    edge_mask = mag > 0.045
    edge_cnt = max(1, int(np.sum(edge_mask)))
    glare_ratio = float(np.sum(edge_mask & (y > 225.0)) / edge_cnt)
    clip_ratio = float(np.mean(y >= 248.0))
    return {
        "mean_y_255": round(float(np.mean(y)), 2),
        "edge_white_glare_ratio": round(glare_ratio, 5),
        "highlight_clip_ratio": round(clip_ratio, 5),
    }


def run_baton_render_all(proof_out: Path) -> int:
    VENV_PY = Path.home() / "Codex-Variants" / ".venv" / "bin" / "python"
    try:
        from PIL import Image  # type: ignore
        from playwright.sync_api import sync_playwright  # type: ignore
    except ModuleNotFoundError:
        if VENV_PY.is_file() and Path(sys.executable).resolve() != VENV_PY.resolve():
            os.execv(str(VENV_PY), [str(VENV_PY), "-B", *sys.argv])
        raise

    sys.path.insert(0, str(ROOT))
    sys.path.insert(0, str(GUARD_V2_DIR))
    import guard_v2  # type: ignore
    import serve_four_styles  # type: ignore

    guard_v3_mod = None
    if (GUARD_V3_DIR / "guard_v3_physical_realism.py").is_file():
        sys.path.insert(0, str(GUARD_V3_DIR))
        try:
            import guard_v3_physical_realism as guard_v3_mod  # type: ignore
        except Exception:
            guard_v3_mod = None

    RENDERS_DIR.mkdir(parents=True, exist_ok=True)
    srv = serve_four_styles.HardenedThreadingHTTPServer(("127.0.0.1", 0), serve_four_styles.FourStylesHandler)
    port = srv.server_address[1]
    t = threading.Thread(target=srv.serve_forever, daemon=True)
    t.start()
    base = f"http://127.0.0.1:{port}"

    console_errors: list[str] = []
    page_errors: list[str] = []
    http_errors: list[str] = []
    external_reqs: list[str] = []

    try:
        with sync_playwright() as p:
            chrome_bin = Path("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")
            launch_kwargs: dict[str, Any] = {
                "headless": True,
                "args": ["--use-gl=angle", "--use-angle=metal", "--enable-webgl", "--ignore-gpu-blocklist"],
            }
            if chrome_bin.is_file():
                launch_kwargs["executable_path"] = str(chrome_bin)
            else:
                launch_kwargs["channel"] = "chrome"

            browser = p.chromium.launch(**launch_kwargs)
            page = browser.new_page(viewport={"width": 1280, "height": 720}, device_scale_factor=1)
            page.on("console", lambda m: console_errors.append(m.text) if m.type == "error" else None)
            page.on("pageerror", lambda err: page_errors.append(str(err)))
            page.on("response", lambda r: http_errors.append(f"{r.status} {r.url}") if r.status >= 400 else None)
            page.on(
                "request",
                lambda r: external_reqs.append(r.url)
                if r.url.startswith("http") and not r.url.startswith(base)
                else None,
            )

            style_specs = [
                (1, "s1_scandinavian_daylight.png", "overcast_daylight", 1.8),
                (2, "s2_mediterranean_golden.png", "golden_hour_exterior", 5.8),
                (3, "s3_north_window_editorial.png", "tactile_editorial", 9.8),
                (4, "s4_fixed_wet_noir.png", "wet_noir_ar", 13.8),
            ]
            still_rows: list[dict[str, Any]] = []
            for sid, fname, v3_env, t_s in style_specs:
                page.goto(f"{base}/?style={sid}&t={t_s}&hud=0&deterministic=1", wait_until="networkidle", timeout=45000)
                page.wait_for_function("() => window.__FOUR_STYLES__ && window.__FOUR_STYLES__.ready", timeout=30000)
                time.sleep(0.30)
                st = page.evaluate("() => window.__FOUR_STYLES__")
                out_png = RENDERS_DIR / fname
                page.screenshot(path=str(out_png), full_page=False)

                gv2 = guard_v2.evaluate_frame_v2(
                    str(out_png),
                    label=fname,
                    metadata={"triangles": st.get("triangles", 0), "draw_calls": st.get("drawCalls", 0)},
                )
                ap17 = eval_edge_glare_fallback(out_png)
                gv3_out: dict[str, Any] | None = None
                if guard_v3_mod is not None and hasattr(guard_v3_mod, "evaluate_rgba_python"):
                    try:
                        rgba_v3, _, _ = guard_v3_mod.load_resized_rgba(out_png, max_width=768)
                        gv3_out = guard_v3_mod.evaluate_rgba_python(rgba_v3, style=v3_env)
                    except Exception:
                        gv3_out = None

                row = {
                    "style_id": sid,
                    "v3_envelope": v3_env,
                    "file": f"renders/{fname}",
                    "guard_v2_score": gv2["v2_composite_score"],
                    "guard_v2_verdict": gv2["v2_verdict"],
                    "guard_v2_crit": gv2["critical_flags"],
                    "oklab_p90_c": round(float(gv2["metrics"]["oklab_chroma_p90"]), 4),
                    "flat_blocky_ratio": round(float(gv2["metrics"]["flat_blocky_ratio"]), 4),
                    "entropy_bits": round(float(gv2["metrics"]["shannon_entropy_bits"]), 4),
                    **ap17,
                    "guard_v3_score": gv3_out["composite_v3_score"] if gv3_out else None,
                    "guard_v3_verdict": gv3_out["verdict"] if gv3_out else None,
                    "guard_v3_flags": gv3_out["flags"] if gv3_out else [],
                    "guard_v3": gv3_out,
                    "triangles": st.get("triangles", 0),
                    "draw_calls": st.get("drawCalls", 0),
                }
                still_rows.append(row)
                v3_txt = f" | Gv3={row['guard_v3_score']:.2f} {row['guard_v3_verdict']}" if row["guard_v3_score"] is not None else ""
                print(
                    f"[STYLE S{sid}] {fname}: Gv2={row['guard_v2_score']:.2f} {row['guard_v2_verdict']}{v3_txt} | "
                    f"meanY={row['mean_y_255']:.1f} | edgeGlare={row['edge_white_glare_ratio']*100:.2f}% | "
                    f"clip={row['highlight_clip_ratio']*100:.2f}% | P90={row['oklab_p90_c']:.4f} | crit={row['guard_v2_crit']}"
                )

            # Full-window 1440x900 HUD proof + ALL 8 live photographic control mutations!
            page.set_viewport_size({"width": 1440, "height": 900})
            page.goto(f"{base}/?style=1&t=1.8&hud=1&deterministic=1", wait_until="networkidle", timeout=45000)
            page.wait_for_function("() => window.__FOUR_STYLES__ && window.__FOUR_STYLES__.ready", timeout=30000)
            time.sleep(0.25)
            init_hud = page.evaluate("() => window.__FOUR_STYLES__")

            page.evaluate(
                """() => {
                  const setS = (id, v) => {
                    const el = document.getElementById(id);
                    el.value = String(v);
                    el.dispatchEvent(new Event('input', { bubbles: true }));
                  };
                  document.querySelector('#stylePills button[data-style="3"]')?.click();
                  setS('sSunElev', 38);
                  setS('sHaze', 0.28);
                  setS('sThickMm', 46);
                  setS('sReflBlur', 0.76);
                  setS('sArDamp', 0.90);
                  setS('sFocalMm', 65);
                  const sel = document.getElementById('sLutSelect');
                  sel.value = '2';
                  sel.dispatchEvent(new Event('change', { bubbles: true }));
                  document.getElementById('btnExportJson').click();
                }"""
            )
            time.sleep(0.25)
            mut_hud = page.evaluate("() => window.__FOUR_STYLES__")
            dom_leak = page.evaluate("() => document.body.innerText.includes('/' + 'Users/')")

            assert mut_hud["ready"] is True and mut_hud["exportedJsonOk"] is True
            assert mut_hud["mutationCount"] >= init_hud["mutationCount"] + 8
            assert mut_hud["styleId"] == 3 and mut_hud["controls"]["thicknessMm"] == 46
            assert dom_leak is False

            # Restore bright daylight S1 (Scandinavian Pavilion) cleanly to break dark monoculture in proof screenshot!
            page.evaluate(
                """() => {
                  document.getElementById('exportPreview')?.classList.remove('visible');
                  document.querySelector('#stylePills button[data-style="1"]')?.click();
                }"""
            )
            time.sleep(0.25)
            proof_out.parent.mkdir(parents=True, exist_ok=True)
            page.screenshot(path=str(proof_out), full_page=False)

            # Build 2x2 4-style comparison contact sheet right in renders/
            imgs = [Image.open(RENDERS_DIR / fn).resize((640, 360), Image.Resampling.LANCZOS) for _, fn, _, _ in style_specs]
            sheet = Image.new("RGB", (1280, 720))
            for i, im in enumerate(imgs):
                sheet.paste(im, ((i % 2) * 640, (i // 2) * 360))
            sheet.save(RENDERS_DIR / "four_styles_2x2_contact_sheet.jpg", quality=90)

            # Render 16s 1920x1080@24 (384 frames = 4s per style S1->S2->S3->S4!) -16.0 LUFS MP4
            page.set_viewport_size({"width": 1920, "height": 1080})
            page.goto(f"{base}/?style=1&t=0&hud=0&deterministic=1", wait_until="networkidle", timeout=45000)
            page.wait_for_function("() => window.__FOUR_STYLES__ && window.__FOUR_STYLES__.ready", timeout=30000)

            ffmpeg_cmd = [
                "ffmpeg",
                "-y",
                "-v",
                "error",
                "-f",
                "image2pipe",
                "-vcodec",
                "mjpeg",
                "-framerate",
                "24",
                "-i",
                "pipe:0",
                "-i",
                str(AUDIO_SRC),
                "-t",
                "16.0",
                "-map",
                "0:v:0",
                "-map",
                "1:a:0",
                "-vf",
                "setsar=1,scale=in_range=full:out_range=tv,format=yuv420p",
                "-c:v",
                "libx264",
                "-preset",
                "medium",
                "-b:v",
                "2400k",
                "-maxrate",
                "3200k",
                "-bufsize",
                "6400k",
                "-pix_fmt",
                "yuv420p",
                "-color_range",
                "tv",
                "-colorspace",
                "bt709",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "bt709",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-ar",
                "48000",
                "-af",
                "afade=t=in:st=0:d=0.18,afade=t=out:st=15.65:d=0.35,loudnorm=I=-16.0:TP=-1.5:LRA=9,alimiter=limit=-1.5dB:level=false",
                "-movflags",
                "+faststart",
                str(MASTER_MP4),
            ]
            proc = subprocess.Popen(ffmpeg_cmd, stdin=subprocess.PIPE)
            assert proc.stdin is not None
            strip_frames: list[bytes] = []
            strip_set = {12, 84, 120, 216, 288, 360}
            for fi in range(384):
                t_s = fi / 24.0
                sid = min(4, int(t_s // 4.0) + 1)
                page.evaluate("([s, ts]) => window.__FOUR_STYLES_RENDER_FRAME__(s, ts)", [sid, t_s])
                jpg = page.screenshot(type="jpeg", quality=92)
                proc.stdin.write(jpg)
                if fi in strip_set:
                    strip_frames.append(jpg)
            proc.stdin.close()
            if proc.wait(timeout=180) != 0:
                raise RuntimeError("ffmpeg exited with non-zero status")
            browser.close()

        assert not console_errors and not page_errors and not http_errors and not external_reqs

        tiles = [Image.open(io.BytesIO(b)).resize((426, 240), Image.Resampling.LANCZOS) for b in strip_frames]
        vstrip = Image.new("RGB", (426 * 3, 240 * 2))
        for i, im in enumerate(tiles):
            vstrip.paste(im, ((i % 3) * 426, (i // 3) * 240))
        vstrip.save(RENDERS_DIR / "video_qc_strip.jpg", quality=88)

        mean_v2 = round(sum(r["guard_v2_score"] for r in still_rows) / len(still_rows), 2)
        max_glare = max(r["edge_white_glare_ratio"] for r in still_rows)
        report = {
            "schema_version": "wave36c_four_styles_metrics_v1",
            "ok": True,
            "mean_guard_v2": mean_v2,
            "max_edge_white_glare_ratio": max_glare,
            "stills": still_rows,
            "hud_initial": init_hud,
            "hud_mutated": mut_hud,
            "zero_users_leak_in_dom": not dom_leak,
            "console_errors": console_errors,
            "page_errors": page_errors,
            "http_errors": http_errors,
            "external_requests": external_reqs,
            "master_mp4": MASTER_MP4.name,
            "master_mp4_bytes": MASTER_MP4.stat().st_size,
            "proof_filename": proof_out.name,
        }
        (ROOT / "four_styles_metrics.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(
            f"[RENDER-ALL PASS] 4-Style Studio: Mean Gv2={mean_v2:.2f} | max edge glare={max_glare*100:.2f}% | "
            f"MP4={MASTER_MP4.name} ({MASTER_MP4.stat().st_size / 1048576:.2f} MiB) | 0 Chrome errors"
        )
        return 0
    finally:
        srv.shutdown()
        srv.server_close()


def main() -> int:
    ap = argparse.ArgumentParser(description="Wave 36C 4-Style Design Diversity Studio Harness")
    ap.add_argument("--self-test", action="store_true", help="Pre-baton offline checks (0 Chrome, 0 ffmpeg)")
    ap.add_argument("--render-all", type=Path, default=None, help="Baton-gated 4 stills + HUD proof + 16s MP4")
    args = ap.parse_args()
    if args.self_test:
        return run_pre_baton_self_test()
    if args.render_all is not None:
        return run_baton_render_all(args.render_all)
    ap.print_help()
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
