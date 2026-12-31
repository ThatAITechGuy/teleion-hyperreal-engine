#!/usr/bin/env python3
"""
Wave 32A — Guard v2 Preflight, 360-Frame Zero-GPU MP4 Builder & Viewer Verifier (`build_zerogpu_mp4.py`).

Modes:
  --self-test           : Pre-baton SAFE (ZERO Chrome, ZERO ffmpeg)! Runs run_zerogpu_capstone.mjs --self-test
                          (3-Act pure-Blood zero-GPU hero renders), scores all 3 hero PNGs with guard_v2.py (>= 91/100),
                          runs serve_zerogpu.py --self-test, and verifies all viewer HTML controls.
  --render-all <proof>  : Phase 32 Render Baton #1 ONLY! Renders all 360 zero-GPU frames + 15s Blood Phonk WAV ->
                          Lanczos 1920x1080@24 -14.0 LUFS MP4 (<= 6 MB) + 6-frame QC strip + Chrome Viewer proof PNG.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path
from typing import Any

VENV_PY = Path.home() / "Codex-Variants" / ".venv" / "bin" / "python"
try:
    from PIL import Image  # type: ignore
except ModuleNotFoundError:
    if VENV_PY.is_file() and Path(sys.executable).resolve() != VENV_PY.resolve():
        os.execv(str(VENV_PY), [str(VENV_PY), "-B", *sys.argv])
    raise

ROOT = Path(__file__).resolve().parent
RENDERS_DIR = ROOT / "renders"
HTML_PATH = ROOT / "Blood-ZeroGPU-Capstone-Viewer.html"
MASTER_MP4 = ROOT / "Blood-ZeroGPU-PureWasm-Animation-15s.mp4"
GUARD_V2_DIR = Path.home() / "projects" / "ablation-recreation-bench-20261229" / "winning_stack"

NODE_CANDIDATES = [
    Path.home() / ".cache" / "teleion-tools" / "node-v24.22.3-darwin-arm64" / "bin" / "node",
    Path.home() / "projects" / "lumen-arcade-2026-11-06" / ".tools" / "node-v26.13.0-darwin-arm64" / "bin" / "node",
    Path("/opt/homebrew/bin/node"),
]

REQUIRED_CONTROLS = [
    "liveCanvas",
    "btnPlayPause",
    "btnStep",
    "btnReset",
    "btnAudio",
    "btnExportJson",
    "sOklabCap",
    "actPills",
]


def find_node() -> Path:
    for c in NODE_CANDIDATES:
        if c.is_file():
            return c
    raise FileNotFoundError("Node.js binary not found")


def score_hero_stills() -> dict[str, Any]:
    sys.path.insert(0, str(GUARD_V2_DIR))
    import guard_v2  # type: ignore

    files = [
        "act01_orbital_drop.png",
        "act02_kinetic_raycast.png",
        "act03_harmonic_convergence.png",
    ]
    rows = []
    for fname in files:
        p = RENDERS_DIR / fname
        assert p.is_file(), f"Missing rendered hero PNG: {p.name}"
        ev = guard_v2.evaluate_frame_v2(str(p), label=fname)
        rows.append(
            {
                "file": f"renders/{fname}",
                "composite_score": ev["v2_composite_score"],
                "verdict": ev["v2_verdict"],
                "critical_flags": ev["critical_flags"],
                "warning_flags": ev["warning_flags"],
                "oklab_p90_c": round(float(ev["metrics"]["oklab_chroma_p90"]), 4),
                "flat_blocky_ratio": round(float(ev["metrics"]["flat_blocky_ratio"]), 4),
                "entropy_bits": round(float(ev["metrics"]["shannon_entropy_bits"]), 4),
            }
        )
        print(
            f"[GUARD V2] {fname}: {ev['v2_composite_score']:.2f} {ev['v2_verdict']} | "
            f"P90={ev['metrics']['oklab_chroma_p90']:.4f} | flat={ev['metrics']['flat_blocky_ratio']:.3f} | "
            f"H={ev['metrics']['shannon_entropy_bits']:.2f}b | crit={ev['critical_flags']}"
        )
    mean_v2 = round(sum(r["composite_score"] for r in rows) / len(rows), 2)
    return {"mean_guard_v2": mean_v2, "stills": rows}


def run_pre_baton_self_test() -> int:
    assert HTML_PATH.is_file(), "Missing Blood-ZeroGPU-Capstone-Viewer.html"
    html = HTML_PATH.read_text(encoding="utf-8")
    assert "https://" not in html and "http://" not in html, "External URL found in viewer HTML"
    assert "backdrop-filter" not in html, "backdrop-filter forbidden (QV-09)"
    for cid in REQUIRED_CONTROLS:
        assert f'id="{cid}"' in html, f"Missing viewer control #{cid}"

    node_bin = find_node()
    r1 = subprocess.run([str(node_bin), str(ROOT / "run_zerogpu_capstone.mjs"), "--self-test"], capture_output=True, text=True, check=False)
    if r1.returncode != 0:
        raise RuntimeError(f"run_zerogpu_capstone.mjs --self-test failed:\n{r1.stdout}\n{r1.stderr}")
    print(r1.stdout.strip())

    g = score_hero_stills()
    assert g["mean_guard_v2"] >= 91.0, f"Expected Zero-GPU hero Guard v2 mean >= 91.0, got {g['mean_guard_v2']}"
    for row in g["stills"]:
        assert not row["critical_flags"], f"Critical flag on {row['file']}: {row['critical_flags']}"
        assert row["oklab_p90_c"] <= 0.145, f"AP-R14 violation on {row['file']}: {row['oklab_p90_c']}"

    r2 = subprocess.run([sys.executable, "-B", str(ROOT / "serve_zerogpu.py"), "--self-test"], capture_output=True, text=True, check=False)
    if r2.returncode != 0:
        raise RuntimeError(f"serve_zerogpu.py --self-test failed:\n{r2.stdout}\n{r2.stderr}")
    print(r2.stdout.strip())

    (ROOT / "zerogpu_metrics.json").write_text(
        json.dumps(
            {
                "schema_version": "wave32a_zerogpu_metrics_v1",
                "preflight_ok": True,
                "zero_gpu": True,
                **g,
            },
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )
    print(
        f"[SELF-TEST PASS] build_zerogpu_mp4.py preflight clean (0 Chrome, 0 ffmpeg) | "
        f"3/3 Pure-Blood Zero-GPU hero frames Guard v2 mean={g['mean_guard_v2']:.2f} (>=91.0, 0 crit, AP-R14 PASS)"
    )
    return 0


def run_baton_render_all(proof_out: Path) -> int:
    from playwright.sync_api import sync_playwright  # type: ignore

    node_bin = find_node()
    with tempfile.TemporaryDirectory(prefix="blood_zerogpu_360_") as tmpdir:
        tmp = Path(tmpdir)
        r = subprocess.run(
            [str(node_bin), str(ROOT / "run_zerogpu_capstone.mjs"), "--render-all", str(tmp)],
            capture_output=True,
            text=True,
            check=False,
            timeout=240,
        )
        if r.returncode != 0:
            raise RuntimeError(f"Node 360-frame render failed:\n{r.stdout}\n{r.stderr}")
        print(r.stdout.strip())
        node_sum = json.loads((tmp / "node_render_summary.json").read_text(encoding="utf-8"))

        # Encode crisp 1920x1080@24 MP4 (Lanczos upscale from pure-Blood 640x360 RGBA8) + -14.0 LUFS Blood Phonk audio!
        ffmpeg_cmd = [
            "ffmpeg",
            "-y",
            "-v",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-s",
            "640x360",
            "-r",
            "24",
            "-i",
            str(tmp / "frames_640x360_rgba.raw"),
            "-i",
            str(tmp / "blood_phonk_15s.wav"),
            "-t",
            "15.0",
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-vf",
            "scale=1920:1080:flags=lanczos,setsar=1,scale=in_range=full:out_range=tv,format=yuv420p",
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
            "afade=t=in:st=0:d=0.15,afade=t=out:st=14.65:d=0.35,loudnorm=I=-14.0:TP=-1.5:LRA=8,alimiter=limit=-1.5dB:level=false",
            "-movflags",
            "+faststart",
            str(MASTER_MP4),
        ]
        enc = subprocess.run(ffmpeg_cmd, capture_output=True, text=True, check=False, timeout=180)
        if enc.returncode != 0:
            raise RuntimeError(f"ffmpeg encode failed:\n{enc.stderr}")

        # Build 3x2 QC contact strip from 6 captured frames
        tiles = [Image.open(p).resize((426, 240), Image.Resampling.LANCZOS) for p in node_sum["strip_pngs"]]
        strip = Image.new("RGB", (426 * 3, 240 * 2))
        for idx, im in enumerate(tiles):
            strip.paste(im, ((idx % 3) * 426, (idx // 3) * 240))
        strip.save(RENDERS_DIR / "video_qc_strip.jpg", quality=88)

    guard_res = score_hero_stills()

    # Verify interactive Viewer in Headless Chrome (verifying ZERO WebGL used on live zero-GPU canvas + HTTP 206 MP4!)
    sys.path.insert(0, str(ROOT))
    import serve_zerogpu  # type: ignore

    srv = serve_zerogpu.HardenedThreadingHTTPServer(("127.0.0.1", 0), serve_zerogpu.ZeroGpuHandler)
    port = srv.server_address[1]
    t = threading.Thread(target=srv.serve_forever, daemon=True)
    t.start()
    base = f"http://127.0.0.1:{port}"

    console_errors: list[str] = []
    page_errors: list[str] = []
    http_errors: list[str] = []
    external_reqs: list[str] = []
    range_206_hits = 0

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
            page = browser.new_page(viewport={"width": 1440, "height": 900}, device_scale_factor=1)
            page.on("console", lambda m: console_errors.append(m.text) if m.type == "error" else None)
            page.on("pageerror", lambda err: page_errors.append(str(err)))

            def on_resp(r: Any) -> None:
                nonlocal range_206_hits
                if r.status == 206:
                    range_206_hits += 1
                if r.status >= 400:
                    http_errors.append(f"{r.status} {r.url}")

            page.on("response", on_resp)
            page.on(
                "request",
                lambda req: external_reqs.append(req.url)
                if req.url.startswith("http") and not req.url.startswith(base)
                else None,
            )

            page.goto(f"{base}/", wait_until="networkidle", timeout=45000)
            page.wait_for_function("() => window.__ZEROGPU_STATE__ && window.__ZEROGPU_STATE__.ready", timeout=30000)
            time.sleep(0.45)
            init_st = page.evaluate("() => window.__ZEROGPU_STATE__")

            # Mutate live Zero-GPU controls: Act 2 switch, Step, OKLab Cap slider, Export Telemetry JSON!
            page.evaluate(
                """() => {
                  document.querySelector('#actPills button[data-act="2"]')?.click();
                  document.getElementById('btnStep')?.click();
                  const cap = document.getElementById('sOklabCap');
                  cap.value = '0.124';
                  cap.dispatchEvent(new Event('input', { bubbles: true }));
                  document.getElementById('btnExportJson')?.click();
                }"""
            )
            time.sleep(0.35)
            mut_st = page.evaluate("() => window.__ZEROGPU_STATE__")
            dom_leak = page.evaluate("() => document.body.innerText.includes('/' + 'Users/')")

            assert mut_st["ready"] is True and mut_st["zeroGpu2dCanvas"] is True
            assert mut_st["wasmImportsTotal"] == 0
            assert mut_st["exportedJsonOk"] is True
            assert mut_st["mutationCount"] > init_st["mutationCount"]
            assert dom_leak is False
            assert not console_errors and not page_errors and not http_errors and not external_reqs

            # Hide export preview cleanly and jump to iconic Act I frame for crisp hero screenshot
            page.evaluate(
                """() => {
                  document.getElementById('exportPreview')?.classList.remove('visible');
                  document.querySelector('#actPills button[data-act="1"]')?.click();
                }"""
            )
            time.sleep(0.35)
            proof_out.parent.mkdir(parents=True, exist_ok=True)
            page.screenshot(path=str(proof_out), full_page=False)
            browser.close()
    finally:
        srv.shutdown()
        srv.server_close()

    metrics = {
        "schema_version": "wave32a_zerogpu_metrics_v1",
        "ok": True,
        "zero_gpu": True,
        "mean_guard_v2": guard_res["mean_guard_v2"],
        "stills": guard_res["stills"],
        "node_render": {
            "frames": node_sum["frames"],
            "mean_frame_ms": node_sum["mean_frame_ms"],
            "audio_synth_15s_ms": node_sum["audio_synth_15s_ms"],
            "triple_blood_wasm": node_sum["triple_blood_wasm"],
        },
        "master_mp4": MASTER_MP4.name,
        "master_mp4_bytes": MASTER_MP4.stat().st_size,
        "chrome_verify": {
            "ok": True,
            "zero_gpu_2d_canvas": mut_st["zeroGpu2dCanvas"],
            "wasm_imports_total": mut_st["wasmImportsTotal"],
            "range_206_hits": range_206_hits,
            "zero_users_leak_in_dom": not dom_leak,
            "console_errors": console_errors,
            "page_errors": page_errors,
            "http_errors": http_errors,
            "external_requests": external_reqs,
            "initial_state": init_st,
            "mutated_state": mut_st,
            "proof_filename": proof_out.name,
        },
    }
    (ROOT / "zerogpu_metrics.json").write_text(json.dumps(metrics, indent=2) + "\n", encoding="utf-8")
    print(
        f"[RENDER-ALL PASS] Wave 32A Zero-GPU Capstone: Guard v2 mean={guard_res['mean_guard_v2']:.2f} | "
        f"MP4={MASTER_MP4.name} ({MASTER_MP4.stat().st_size / 1048576:.2f} MiB) | Chrome 0 errors"
    )
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description="Wave 32A Pure-Blood Zero-GPU Capstone Builder & Verifier")
    ap.add_argument("--self-test", action="store_true", help="Pre-baton offline self-test (0 Chrome, 0 ffmpeg)")
    ap.add_argument("--render-all", type=Path, default=None, help="Baton-gated 360-frame MP4 + Chrome proof PNG")
    args = ap.parse_args()
    if args.self_test:
        return run_pre_baton_self_test()
    if args.render_all is not None:
        return run_baton_render_all(args.render_all)
    ap.print_help()
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
