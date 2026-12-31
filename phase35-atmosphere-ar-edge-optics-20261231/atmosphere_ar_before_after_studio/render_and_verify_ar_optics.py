#!/usr/bin/env python3
"""
Wave 35B — Atmosphere, AR Grazing & Edge-Feathering Render & QA Driver (`render_and_verify_ar_optics.py`)
=========================================================================================================
Modes:
  --self-test    : Pre-baton static + server verification (ZERO Chrome, ZERO ffmpeg spawned!).
  --stills-only  : Post-baton headless Chrome Metal capture of 3 Before/After pairs + 3 Split-Wipe stills
                   + HUD proof + Guard v2 & AP-R17 Edge-Glare quantitative scoring.
  --all          : Full stills + 15s 1920x1080@24 -16.0 LUFS Before->After Split-Wipe MP4
                   (`Atmosphere-AR-Optics-Before-After-15s.mp4`) + 6-frame contact strip + receipt JSON.
"""

from __future__ import annotations

import argparse
import importlib.util
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

ROOT = Path(__file__).resolve().parent
HOME = Path.home()
OPTICS_V3_DIR = ROOT.parent / "optics_core_v3"
GUARD_V2_PATH = HOME / "projects" / "ablation-recreation-bench-20261229" / "winning_stack" / "guard_v2.py"
AUDIO_SRC = (
    HOME
    / "projects"
    / "next-gen-wave15-20261230"
    / "music_arrangement_daw_as_code"
    / "songs"
    / "03_3AM_Obsidian_Ambient_Wave_86bpm_56s.m4a"
)
NODE_BIN = HOME / "projects" / "teleion-generation" / "tools" / "node"
if not NODE_BIN.is_file():
    NODE_BIN = Path(shutil.which("node") or "node")

sys.path.insert(0, str(ROOT))
import serve_ar_optics  # noqa: E402


def disk_free_gib() -> float:
    st = os.statvfs("/")
    return round((st.f_bavail * st.f_frsize) / (1024 ** 3), 2)


def folder_size_bytes(path: Path) -> int:
    total = 0
    for p in path.rglob("*"):
        if p.is_file():
            total += p.stat().st_size
    return total


def load_module(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, str(path))
    if spec is None or spec.loader is None:
        raise RuntimeError(f"Cannot load module {name} from {path}")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def run_pre_baton_self_test() -> dict:
    """Zero-Chrome, zero-ffmpeg static, HTML craft, Node syntax, and server self-test."""
    srv_res = serve_ar_optics.run_self_test()
    assert srv_res["self_test_ok"] is True

    html_path = ROOT / "Atmosphere-AR-EdgeOptics-Studio.html"
    assert html_path.is_file(), "Missing Atmosphere-AR-EdgeOptics-Studio.html"
    html = html_path.read_text(encoding="utf-8")

    # Craft & zero-CDN / zero-backdrop-filter / zero-home-leak audit
    ext_cdns = re.findall(r"https?://[^\s'\"<>]+", html)
    backdrop_hits = re.findall(r"backdrop-filter", html, flags=re.IGNORECASE)
    home_leaks = re.findall(r"/" + r"Users/", html)
    required_ids = [
        "sl-wipe",
        "sl-fog",
        "sl-mie",
        "sl-ar",
        "sl-feather",
        "sl-knee",
        "sl-halation",
        "sl-focal",
        "btn-export-json",
        "btn-p1",
        "btn-p2",
        "btn-p3",
    ]
    missing_ids = [cid for cid in required_ids if f'id="{cid}"' not in html]
    has_hook = "window.__AR_OPTICS__" in html
    imports_v3 = "/optics/cinema_core_v3_optics.js" in html

    # Node syntax check on capture_ar_optics.mjs
    subprocess.run([str(NODE_BIN), "--check", str(ROOT / "capture_ar_optics.mjs")], check=True)

    receipt = {
        "phase": "35B",
        "mode": "pre_baton_self_test",
        "chrome_launched": False,
        "ffmpeg_launched": False,
        "server_self_test": srv_res,
        "html_bytes": len(html.encode("utf-8")),
        "external_cdn_count": len(ext_cdns),
        "backdrop_filter_count": len(backdrop_hits),
        "users_path_leak_count": len(home_leaks),
        "required_controls_ok": len(missing_ids) == 0,
        "missing_controls": missing_ids,
        "window_hook_present": has_hook,
        "imports_cinema_core_v3_optics": imports_v3,
        "optics_v3_module_present": (OPTICS_V3_DIR / "cinema_core_v3_optics.js").is_file(),
        "ap_r17_critic_present": (OPTICS_V3_DIR / "ap_r17_edge_glare_critic.py").is_file(),
        "disk_free_gib": disk_free_gib(),
        "folder_bytes": folder_size_bytes(ROOT),
        "self_test_ok": (
            srv_res["self_test_ok"]
            and len(ext_cdns) == 0
            and len(backdrop_hits) == 0
            and len(home_leaks) == 0
            and len(missing_ids) == 0
            and has_hook
            and imports_v3
        ),
    }
    (ROOT / "ar_optics_selftest_receipt.json").write_text(json.dumps(receipt, indent=2), encoding="utf-8")
    return receipt


def score_ap_r17_glare(before_png: Path, after_png: Path) -> dict:
    """Invoke 35A's ap_r17_edge_glare_critic.evaluate_edge_glare_py directly on Before vs After PNGs."""
    import numpy as np
    from PIL import Image

    critic_py = OPTICS_V3_DIR / "ap_r17_edge_glare_critic.py"
    if critic_py.is_file():
        mod = load_module("ap_r17_edge_glare_critic", critic_py)
        if hasattr(mod, "evaluate_edge_glare_py"):
            b_arr = np.asarray(Image.open(before_png).convert("RGB"), dtype=np.uint8)
            a_arr = np.asarray(Image.open(after_png).convert("RGB"), dtype=np.uint8)
            bm = mod.evaluate_edge_glare_py(b_arr)
            am = mod.evaluate_edge_glare_py(a_arr)
            br = float(bm.get("edge_white_glare_ratio", 0.0))
            ar = float(am.get("edge_white_glare_ratio", 0.0))
            red = ((br - ar) / max(br, 1e-9)) * 100.0 if br > 0 else 100.0
            return {
                "source": "optics_core_v3/ap_r17_edge_glare_critic.py",
                "before": bm,
                "after": am,
                "glare_reduction_pct": round(red, 2),
                "edge_p99_drop": round(float(bm.get("edge_luma_p99", 0.0)) - float(am.get("edge_luma_p99", 0.0)), 2),
            }

    def measure(p: Path) -> dict:
        arr = np.asarray(Image.open(p).convert("RGB"), dtype=np.float64)
        y = 0.2126 * arr[..., 0] + 0.7152 * arr[..., 1] + 0.0722 * arr[..., 2]
        gx = (
            -y[:-2, :-2] + y[:-2, 2:]
            - 2.0 * y[1:-1, :-2] + 2.0 * y[1:-1, 2:]
            - y[2:, :-2] + y[2:, 2:]
        ) / (4.0 * 255.0)
        gy = (
            -y[:-2, :-2] - 2.0 * y[:-2, 1:-1] - y[:-2, 2:]
            + y[2:, :-2] + 2.0 * y[2:, 1:-1] + y[2:, 2:]
        ) / (4.0 * 255.0)
        mag = np.hypot(gx, gy)
        yc = y[1:-1, 1:-1]
        edge_y = yc[mag > 0.08]
        edge_cnt = int(edge_y.size)
        if edge_cnt == 0:
            return {"edge_white_glare_ratio": 0.0, "edge_luma_p99": 0.0, "edge_pixel_count": 0}
        glare_cnt = int(np.sum(edge_y > 225.0))
        return {
            "edge_white_glare_ratio": round(float(glare_cnt / edge_cnt), 6),
            "edge_luma_p99": round(float(np.percentile(edge_y, 99)), 2),
            "edge_pixel_count": edge_cnt,
            "glare_pixel_count": glare_cnt,
        }

    bm = measure(before_png)
    am = measure(after_png)
    br = bm["edge_white_glare_ratio"]
    ar = am["edge_white_glare_ratio"]
    red = ((br - ar) / max(br, 1e-9)) * 100.0 if br > 0 else 100.0
    return {
        "source": "builtin_sobel_y225",
        "before": bm,
        "after": am,
        "glare_reduction_pct": round(red, 2),
        "edge_p99_drop": round(float(bm["edge_luma_p99"]) - float(am["edge_luma_p99"]), 2),
    }


def mux_loudness_audio(video_only: Path, final_mp4: Path) -> dict:
    """Mux cleared ambient audio mastered cleanly to -16.0 LUFS / TP <= -1.5 dBFS (0 robotic TTS)."""
    assert AUDIO_SRC.is_file(), f"Missing cleared audio track: {AUDIO_SRC}"
    with tempfile.TemporaryDirectory() as td:
        aud_wav = Path(td) / "score_15s.wav"
        # First-pass loudnorm measurement
        p1 = subprocess.run(
            [
                "ffmpeg", "-y", "-hide_banner",
                "-i", str(AUDIO_SRC),
                "-t", "15.0",
                "-af", "afade=t=in:st=0:d=0.20,afade=t=out:st=14.65:d=0.35,loudnorm=I=-16:TP=-2.0:LRA=7:print_format=json",
                "-f", "null", "-",
            ],
            capture_output=True,
            text=True,
            check=True,
        )
        m = re.search(r"\{[^{}]*\"input_i\"[^{}]*\}", p1.stderr, flags=re.DOTALL)
        if not m:
            raise RuntimeError("Could not parse loudnorm pass-1 JSON")
        ln = json.loads(m.group(0))

        # Second-pass exact linear loudnorm -> 48kHz stereo WAV
        af2 = (
            "afade=t=in:st=0:d=0.20,afade=t=out:st=14.65:d=0.35,"
            f"loudnorm=I=-16:TP=-2.0:LRA=7:measured_I={ln['input_i']}:measured_TP={ln['input_tp']}"
            f":measured_LRA={ln['input_lra']}:measured_thresh={ln['input_thresh']}"
            f":offset={ln['target_offset']}:linear=true:print_format=summary"
        )
        subprocess.run(
            ["ffmpeg", "-y", "-v", "error", "-i", str(AUDIO_SRC), "-t", "15.0", "-af", af2, "-ar", "48000", "-ac", "2", str(aud_wav)],
            check=True,
        )

        # Mux with +faststart
        subprocess.run(
            [
                "ffmpeg", "-y", "-v", "error",
                "-i", str(video_only),
                "-i", str(aud_wav),
                "-map", "0:v:0", "-map", "1:a:0",
                "-c:v", "copy",
                "-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-ac", "2",
                "-shortest",
                "-movflags", "+faststart",
                str(final_mp4),
            ],
            check=True,
        )

    # Measure final muxed loudness + ffprobe
    p_ver = subprocess.run(
        ["ffmpeg", "-hide_banner", "-i", str(final_mp4), "-af", "loudnorm=I=-16:TP=-2.0:LRA=7:print_format=json", "-f", "null", "-"],
        capture_output=True,
        text=True,
        check=True,
    )
    mv = re.search(r"\{[^{}]*\"input_i\"[^{}]*\}", p_ver.stderr, flags=re.DOTALL)
    lv = json.loads(mv.group(0)) if mv else {}

    probe = json.loads(
        subprocess.check_output(
            [
                "ffprobe", "-v", "error",
                "-show_entries", "stream=codec_name,width,height,pix_fmt,r_frame_rate,nb_frames,sample_rate,channels:format=duration,size,bit_rate",
                "-of", "json",
                str(final_mp4),
            ],
            text=True,
        )
    )
    if isinstance(probe.get("format"), dict) and "filename" in probe["format"]:
        probe["format"]["filename"] = final_mp4.name
    return {
        "file": final_mp4.name,
        "size_bytes": final_mp4.stat().st_size,
        "size_mib": round(final_mp4.stat().st_size / (1024 * 1024), 2),
        "audio_source": AUDIO_SRC.name,
        "audio_loudness": {
            "integrated_lufs": float(lv.get("input_i", 0.0)),
            "true_peak_dbfs": float(lv.get("input_tp", 0.0)),
            "lra_lu": float(lv.get("input_lra", 0.0)),
        },
        "probe": probe,
        "robotic_tts_used": False,
    }


def make_6frame_contact_strip(mp4_path: Path, strip_out: Path) -> None:
    """Create 3x2 6-frame verification strip (2 frames per chapter: mid-wipe + full After)."""
    times = [1.8, 4.1, 6.8, 9.1, 11.8, 14.1]
    with tempfile.TemporaryDirectory() as td:
        imgs = []
        for idx, ts in enumerate(times):
            out_p = Path(td) / f"f{idx}.jpg"
            subprocess.run(
                [
                    "ffmpeg", "-y", "-v", "error",
                    "-ss", f"{ts:.2f}",
                    "-i", str(mp4_path),
                    "-frames:v", "1",
                    "-vf", "scale=640:360:flags=lanczos",
                    "-q:v", "3",
                    str(out_p),
                ],
                check=True,
            )
            imgs.append(str(out_p))
        subprocess.run(
            [
                "ffmpeg", "-y", "-v", "error",
                "-i", imgs[0], "-i", imgs[1], "-i", imgs[2],
                "-i", imgs[3], "-i", imgs[4], "-i", imgs[5],
                "-filter_complex", "[0:v][1:v][2:v]hstack=3[top];[3:v][4:v][5:v]hstack=3[bot];[top][bot]vstack=2[out]",
                "-map", "[out]",
                "-q:v", "3",
                str(strip_out),
            ],
            check=True,
        )


def main() -> None:
    ap = argparse.ArgumentParser(description="Wave 35B Atmosphere & AR Edge-Optics Verification Driver")
    ap.add_argument("--self-test", action="store_true", help="Pre-baton static & server test (0 Chrome/ffmpeg)")
    ap.add_argument("--stills-only", action="store_true", help="Post-baton stills + Guard v2 + AP-R17 glare audit")
    ap.add_argument("--all", action="store_true", help="Full stills + 15s MP4 + loudness + 6-frame strip")
    ap.add_argument("--brain-dir", default="", help="Own brain artifact dir for HUD proof copy")
    args = ap.parse_args()

    if args.self_test:
        res = run_pre_baton_self_test()
        print(json.dumps(res, indent=2))
        if not res["self_test_ok"]:
            sys.exit(1)
        return

    if not (args.stills_only or args.all):
        ap.error("Specify one of --self-test, --stills-only, or --all")

    disk_before = disk_free_gib()
    if disk_before < 12.0:
        raise RuntimeError(f"Disk floor violated: {disk_before} GiB < 12.0 GiB")

    renders_dir = ROOT / "renders"
    renders_dir.mkdir(parents=True, exist_ok=True)
    hud_proof = (
        Path(args.brain_dir) / "phase35b_atmosphere_ar_optics_proof.png"
        if args.brain_dir
        else renders_dir / "phase35b_atmosphere_ar_optics_proof.png"
    )

    srv = serve_ar_optics.ArOpticsServer(("127.0.0.1", 0), serve_ar_optics.ArOpticsHandler)
    port = srv.server_address[1]
    t = threading.Thread(target=srv.serve_forever, daemon=True)
    t.start()
    url = f"http://127.0.0.1:{port}/Atmosphere-AR-EdgeOptics-Studio.html"
    print(f"[serve_ar_optics] Listening on {url}", flush=True)

    try:
        # 1. Capture 3 Before/After pairs + 3 Split-Wipe stills + HUD proof
        stills_out = subprocess.check_output(
            [
                str(NODE_BIN),
                str(ROOT / "capture_ar_optics.mjs"),
                "--url", url,
                "--action", "stills",
                "--out-dir", str(renders_dir),
                "--hud-proof", str(hud_proof),
            ],
            text=True,
        )
        stills_chrome = json.loads(stills_out)
        if not stills_chrome.get("ok"):
            raise RuntimeError(f"Chrome stills capture failed: {json.dumps(stills_chrome, indent=2)}")

        # Lossless RGB PNG recompression (keeps exact pixel data while staying cleanly under <= 14 MB disk budget!)
        from PIL import Image as _PILImage
        for _p in sorted(renders_dir.glob("*.png")):
            _PILImage.open(_p).convert("RGB").save(_p, optimize=True, compress_level=9)
        if hud_proof.is_file():
            _PILImage.open(hud_proof).convert("RGB").save(hud_proof, optimize=True, compress_level=9)

        # 2. Score Guard v2 on all 3 AFTER stills + AP-R17 Edge-Glare reduction on all 3 Before->After pairs
        guard_mod = load_module("guard_v2", GUARD_V2_PATH)
        eval_guard = getattr(guard_mod, "evaluate_frame_v2", None) or getattr(guard_mod, "evaluate_frame")
        guard_results = []
        glare_results = []
        for idx, slug in [(1, "o1"), (2, "o2"), (3, "o3")]:
            b_png = renders_dir / f"{slug}_before.jpg"
            a_png = renders_dir / f"{slug}_after.png"
            g_after = eval_guard(str(a_png))
            g_after["file"] = a_png.name
            guard_results.append(g_after)
            print(
                f"[guard_v2] {a_png.name}: {g_after['v2_composite_score']:.2f} {g_after['v2_verdict']} "
                f"crit={g_after['critical_flags']} warn={g_after['warning_flags']}",
                flush=True,
            )

            gl = score_ap_r17_glare(b_png, a_png)
            gl["world"] = f"O{idx}"
            gl["before_file"] = b_png.name
            gl["after_file"] = a_png.name
            glare_results.append(gl)
            b_rat = gl.get("before", {}).get("edge_white_glare_ratio", 0.0)
            a_rat = gl.get("after", {}).get("edge_white_glare_ratio", 0.0)
            print(
                f"[ap_r17] O{idx} edge_white_glare_ratio: {b_rat:.4f} -> {a_rat:.4f} "
                f"(reduction = {gl.get('glare_reduction_pct', 0.0):.2f}%)",
                flush=True,
            )

        guard_mean = round(sum(r["v2_composite_score"] for r in guard_results) / len(guard_results), 2)
        glare_mean_red = round(sum(r.get("glare_reduction_pct", 0.0) for r in glare_results) / len(glare_results), 2)
        print(f"[guard_v2] AFTER MEAN = {guard_mean:.2f}/100 | AP-R17 MEAN GLARE CUT = {glare_mean_red:.2f}%", flush=True)

        mp4_chrome = None
        mp4_meta = None
        if args.all:
            final_mp4 = ROOT / "Atmosphere-AR-Optics-Before-After-15s.mp4"
            with tempfile.TemporaryDirectory() as td:
                vid_only = Path(td) / "video_only.mp4"
                mp4_out = subprocess.check_output(
                    [
                        str(NODE_BIN),
                        str(ROOT / "capture_ar_optics.mjs"),
                        "--url", url,
                        "--action", "mp4",
                        "--frames", "360",
                        "--fps", "24",
                        "--mp4-out", str(vid_only),
                    ],
                    text=True,
                )
                mp4_chrome = json.loads(mp4_out)
                if not mp4_chrome.get("ok"):
                    raise RuntimeError(f"Chrome MP4 capture failed: {json.dumps(mp4_chrome, indent=2)}")
                mp4_meta = mux_loudness_audio(vid_only, final_mp4)
            make_6frame_contact_strip(final_mp4, renders_dir / "mp4_6frame_verify_strip.jpg")
            print(
                f"[mp4] {final_mp4.name}: {mp4_meta['size_mib']} MiB | "
                f"I={mp4_meta['audio_loudness']['integrated_lufs']} LUFS | "
                f"TP={mp4_meta['audio_loudness']['true_peak_dbfs']} dBFS",
                flush=True,
            )

        f_bytes = folder_size_bytes(ROOT)
        disk_after = disk_free_gib()
        metrics = {
            "phase": "35B",
            "title": "Flagship Split-Wipe Before->After Atmosphere, AR Grazing & Edge-Feathering Optics Studio",
            "stills_chrome": stills_chrome,
            "guard_v2_after_results": guard_results,
            "guard_v2_after_mean": guard_mean,
            "ap_r17_glare_results": glare_results,
            "ap_r17_mean_glare_reduction_pct": glare_mean_red,
            "mp4_chrome": mp4_chrome,
            "mp4": mp4_meta,
            "folder_bytes": f_bytes,
            "folder_mib": round(f_bytes / (1024 * 1024), 2),
            "folder_mb_dec": round(f_bytes / 1_000_000, 2),
            "disk_free_gib_before": disk_before,
            "disk_free_gib_after": disk_after,
        }
        (ROOT / "ar_optics_metrics.json").write_text(json.dumps(metrics, indent=2), encoding="utf-8")
        print(f"[done] folder={metrics['folder_mib']} MiB ({metrics['folder_mb_dec']} MB) | disk_free={disk_after} GiB", flush=True)
    finally:
        srv.shutdown()
        srv.server_close()


if __name__ == "__main__":
    main()
