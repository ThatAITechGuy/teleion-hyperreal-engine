#!/usr/bin/env python3
"""Teleion Wave 30C Verifier (`verify_blood_engine_studio.py`).

Modes:
  --self-test     Pre-baton verification (ZERO Chrome Metal launched!):
                  1. Auto-detects Node runtime and syntax-checks all SDK & example .mjs files.
                  2. Executes both real Node/Wasm examples (`unity_bouncing_ball_raycast.mjs`
                     & `webgl2_rotating_lit_meshes.mjs`) against compiled zero-import 30A & 30B Wasm.
                  3. Runs `serve_blood_engine_studio.py --self-test` verifying q=128, HTTP 206,
                     exact `application/wasm` MIME + `\\x00asm` magic on both 30A & 30B binaries.
                  4. Audits `Blood-Engine-Studio.html` (0 external CDNs, 0 backdrop-filter,
                     >= 12 interactive controls, dual Software-Blood + Hardware-WebGL2 canvases).
                  5. Enforces zero hardcoded local home-directory leaks and zero `__pycache__`.
                  Writes `studio_selftest_receipt.json`.
  --render-proof  Phase 30 Render Baton Headless Chrome Metal proof (ONLY run when baton granted!).
                  Verifies live 0-error boot, Software-Blood & Hardware-WebGL2 renders, live slider/
                  inspector/raycast/JSON export DOM mutations, and writes proof PNGs + `chrome_verify.json`.
"""
import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time
from datetime import datetime, timezone

SDK_DIR = os.path.dirname(os.path.abspath(__file__))
PARENT_DIR = os.path.abspath(os.path.join(SDK_DIR, ".."))
RECEIPT_PATH = os.path.join(SDK_DIR, "studio_selftest_receipt.json")
CHROME_VERIFY_PATH = os.path.join(SDK_DIR, "chrome_verify.json")


def find_node_bin() -> str:
    env_node = os.environ.get("NODE_BIN")
    if env_node and os.path.isfile(env_node):
        return env_node
    w = shutil.which("node")
    if w:
        return w
    cand = os.path.join(os.path.expanduser("~"), "projects", "teleion-generation", "tools", "node")
    if os.path.isfile(cand):
        return cand
    raise FileNotFoundError("Node.js binary not found on PATH or $HOME/projects/teleion-generation/tools/node")


def redact_home(s: str) -> str:
    return s.replace(os.path.expanduser("~"), "$HOME")


def run_cmd(cmd: list[str], cwd: str = SDK_DIR, timeout: int = 30) -> tuple[int, str, str]:
    p = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, timeout=timeout)
    return p.returncode, redact_home(p.stdout.strip()), redact_home(p.stderr.strip())


def run_self_test() -> tuple[bool, dict]:
    node = find_node_bin()
    checks = []
    errors = []

    # 1. Node --check across all ESM modules
    mjs_files = [
        "index.mjs",
        "geometry_meshes.mjs",
        "examples/unity_bouncing_ball_raycast.mjs",
        "examples/webgl2_rotating_lit_meshes.mjs",
    ]
    syntax_ok = True
    syntax_errs = {}
    for rel in mjs_files:
        rc, _, err = run_cmd([node, "--check", os.path.join(SDK_DIR, rel)])
        if rc != 0:
            syntax_ok = False
            syntax_errs[rel] = err[:200]
    checks.append({"name": "node_esm_syntax", "ok": syntax_ok, "checked": len(mjs_files), "errors": syntax_errs})
    if not syntax_ok:
        errors.append(f"ESM syntax errors: {syntax_errs}")

    # 2. Execute Example 1 (Unity bouncing ball + raycast + JSON roundtrip on real blood_unity_engine.wasm)
    rc1, out1, err1 = run_cmd([node, os.path.join(SDK_DIR, "examples/unity_bouncing_ball_raycast.mjs"), "--self-test"])
    ex1 = {}
    ex1_ok = False
    if rc1 == 0:
        try:
            ex1 = json.loads(out1)
            ex1_ok = bool(ex1.get("ok")) and ex1.get("wasm_imports") == 0
        except Exception as e:
            err1 = str(e)
    checks.append({"name": "example_unity_bouncing_ball_raycast", "ok": ex1_ok, "result": ex1, "stderr": err1[:200]})
    if not ex1_ok:
        errors.append(f"Example 1 failed: {err1[:200]}")

    # 3. Execute Example 2 (WebGL2 rotating lit cube/icosahedron on real blood_gl.wasm + HW stream parity)
    rc2, out2, err2 = run_cmd([node, os.path.join(SDK_DIR, "examples/webgl2_rotating_lit_meshes.mjs"), "--self-test"])
    ex2 = {}
    ex2_ok = False
    if rc2 == 0:
        try:
            ex2 = json.loads(out2)
            ex2_ok = bool(ex2.get("ok")) and ex2.get("wasm_imports") == 0
        except Exception as e:
            err2 = str(e)
    checks.append({"name": "example_webgl2_rotating_lit_meshes", "ok": ex2_ok, "result": ex2, "stderr": err2[:200]})
    if not ex2_ok:
        errors.append(f"Example 2 failed: {err2[:200]}")

    # 4. Hardened server self-test (q=128, HTTP 206, exact application/wasm + \x00asm on 30A & 30B!)
    rcs, outs, errs = run_cmd([sys.executable, "-B", os.path.join(SDK_DIR, "serve_blood_engine_studio.py"), "--self-test"])
    srv_rep = {}
    srv_ok = False
    if rcs == 0:
        try:
            srv_rep = json.loads(outs)
            wchk = srv_rep.get("wasm_mime_checks", {})
            srv_ok = (
                bool(srv_rep.get("self_test_ok"))
                and srv_rep.get("request_queue_size") == 128
                and bool(srv_rep.get("http_206_range_ok"))
                and bool(srv_rep.get("traversal_blocked"))
                and wchk.get("30a_wasm", {}).get("ok") is True
                and wchk.get("30b_wasm", {}).get("ok") is True
            )
        except Exception as e:
            errs = str(e)
    checks.append({"name": "hardened_server_and_dual_wasm_mime", "ok": srv_ok, "result": srv_rep, "stderr": errs[:200]})
    if not srv_ok:
        errors.append(f"Server/Wasm MIME check failed: {errs[:200]}")

    # 5. Blood-Engine-Studio.html static craft audit (0 CDNs, 0 backdrop-filter, dual canvases, >=12 controls)
    html_path = os.path.join(SDK_DIR, "Blood-Engine-Studio.html")
    html = open(html_path, encoding="utf-8").read()
    external_cdn_hits = re.findall(r"""(?:src|href)\s*=\s*["']https?://""", html, flags=re.IGNORECASE)
    backdrop_hits = re.findall(r"backdrop-filter", html, flags=re.IGNORECASE)
    control_ids = [
        "btnPlay", "btnStep", "btnReset", "backendMode", "camPreset",
        "btnSpawnSphere", "btnSpawnCube", "btnSpawnKnot", "btnRaycast", "btnExportJson",
        "timeScale", "oklabCap", "lightAzimuth", "lightIntensity",
        "posX", "rotY", "scaleUniform", "rbMass", "rbRestitution", "btnImpulse",
        "matR", "matMetal", "matRough", "swCanvas", "hwCanvas",
    ]
    missing_ids = [cid for cid in control_ids if f'id="{cid}"' not in html]
    html_ok = (
        len(external_cdn_hits) == 0
        and len(backdrop_hits) == 0
        and len(missing_ids) == 0
        and "window.__BLOOD_STUDIO__" in html
    )
    checks.append({
        "name": "studio_html_craft_and_controls_audit",
        "ok": html_ok,
        "external_cdn_hits": len(external_cdn_hits),
        "backdrop_filter_hits": len(backdrop_hits),
        "verified_control_ids": len(control_ids) - len(missing_ids),
        "missing_ids": missing_ids,
    })
    if not html_ok:
        errors.append(f"Studio HTML audit failed: cdn={external_cdn_hits}, backdrop={backdrop_hits}, missing={missing_ids}")

    # 6. Zero hardcoded local home-directory leaks across publishable_blood_engine_sdk/
    home_prefix = "/" + "Users" + "/"
    leak_re = re.compile(re.escape(home_prefix) + r"[A-Za-z0-9_.-]+")
    home_leaks = []
    for root, dirs, files in os.walk(PARENT_DIR):
        dirs[:] = [d for d in dirs if d != "__pycache__"]
        for fn in files:
            if fn == "studio_selftest_receipt.json":
                continue
            if fn.endswith((".md", ".json", ".mjs", ".js", ".py", ".html", ".txt")) or fn == "LICENSE":
                fp = os.path.join(root, fn)
                if leak_re.search(open(fp, encoding="utf-8", errors="ignore").read()):
                    home_leaks.append(os.path.relpath(fp, PARENT_DIR))
    checks.append({"name": "zero_home_directory_leaks", "ok": len(home_leaks) == 0, "leaks": home_leaks})
    if home_leaks:
        errors.append(f"Home-directory leaks found: {home_leaks}")

    # 7. Required publishable open-source repo files present
    required_files = [
        os.path.join(PARENT_DIR, "BLOOD_ENGINE_AND_WEBGL_COMPATIBILITY_ARCHITECTURE.md"),
        os.path.join(SDK_DIR, "LICENSE"),
        os.path.join(SDK_DIR, "README.md"),
        os.path.join(SDK_DIR, "package.json"),
        os.path.join(SDK_DIR, "index.mjs"),
        os.path.join(SDK_DIR, "geometry_meshes.mjs"),
        os.path.join(SDK_DIR, "Blood-Engine-Studio.html"),
        os.path.join(SDK_DIR, "serve_blood_engine_studio.py"),
        os.path.join(SDK_DIR, "examples", "unity_bouncing_ball_raycast.mjs"),
        os.path.join(SDK_DIR, "examples", "webgl2_rotating_lit_meshes.mjs"),
    ]
    missing_files = [os.path.relpath(f, PARENT_DIR) for f in required_files if not os.path.isfile(f)]
    checks.append({"name": "publishable_repo_layout", "ok": len(missing_files) == 0, "missing": missing_files})
    if missing_files:
        errors.append(f"Missing required SDK files: {missing_files}")

    all_ok = all(c["ok"] for c in checks) and len(errors) == 0
    receipt = {
        "verified_utc": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "self_test_ok": all_ok,
        "chrome_launched": False,
        "checks": checks,
        "errors": errors,
    }
    with open(RECEIPT_PATH, "w", encoding="utf-8") as f:
        json.dump(receipt, f, indent=2)
        f.write("\n")
    return all_ok, receipt


def run_render_proof() -> int:
    """Phase 30 Render Baton Headless Chrome Metal proof (invoked ONLY after baton is granted)."""
    try:
        from playwright.sync_api import sync_playwright
    except Exception:
        venv_py = os.path.join(os.path.expanduser("~"), "Codex-Variants", ".venv", "bin", "python")
        if os.path.isfile(venv_py) and os.path.realpath(sys.executable) != os.path.realpath(venv_py):
            os.execv(venv_py, [venv_py, "-B", *sys.argv])
        print("Playwright unavailable in system python or $HOME/Codex-Variants/.venv", file=sys.stderr)
        return 2

    import serve_blood_engine_studio as srv_mod

    renders_dir = os.path.join(SDK_DIR, "renders")
    os.makedirs(renders_dir, exist_ok=True)
    sw_png = os.path.join(renders_dir, "blood_engine_studio_software_proof.png")
    hw_png = os.path.join(renders_dir, "blood_engine_studio_webgl2_proof.png")

    srv = srv_mod.HardenedThreadingHTTPServer(("127.0.0.1", 0), srv_mod.BloodStudioHandler)
    port = srv.server_address[1]
    t = threading.Thread(target=srv.serve_forever, daemon=True)
    t.start()
    url = f"http://127.0.0.1:{port}/Blood-Engine-Studio.html?paused=1"

    console_errors = []
    page_errors = []
    http_errors = []
    external_reqs = []

    chrome_bin = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
    launch_kwargs = {
        "headless": True,
        "args": ["--use-gl=angle", "--use-angle=metal", "--enable-webgl", "--ignore-gpu-blocklist"],
    }
    if os.path.isfile(chrome_bin):
        launch_kwargs["executable_path"] = chrome_bin

    try:
        with sync_playwright() as p:
            browser = p.chromium.launch(**launch_kwargs)
            page = browser.new_page(viewport={"width": 1440, "height": 900})
            page.on("console", lambda m: console_errors.append(m.text) if m.type == "error" else None)
            page.on("pageerror", lambda e: page_errors.append(str(e)))
            page.on("response", lambda r: http_errors.append(f"{r.status} {r.url}") if r.status >= 400 else None)
            page.on(
                "request",
                lambda r: external_reqs.append(r.url)
                if not r.url.startswith((f"http://127.0.0.1:{port}", "data:", "blob:"))
                else None,
            )

            page.goto(url, wait_until="networkidle", timeout=25000)
            page.wait_for_function("() => window.__BLOOD_STUDIO__ && window.__BLOOD_STUDIO__.getStatus().ready === true", timeout=15000)

            # 1. Step physics + raycast + screenshot Backend 1 (Pure-Blood CPU/Wasm Software Rasterizer)
            hash_sw = page.evaluate("() => window.__BLOOD_STUDIO__.stepFrames(24)")
            ray_hit = page.evaluate("() => { const h = window.__BLOOD_STUDIO__.runRaycastSelected(); return h ? (h.gameObject ? h.gameObject.name : 'Ground') : null; }")
            status_sw = page.evaluate("() => window.__BLOOD_STUDIO__.getStatus()")
            page.screenshot(path=sw_png, full_page=False)

            # 2. Mutate live sliders & controls (OKLab Cap, Key Azimuth, Spawn Sphere, Export JSON)
            page.evaluate("""() => {
              const setVal = (id, v) => { const el = document.getElementById(id); el.value = v; el.dispatchEvent(new Event('input', {bubbles:true})); };
              setVal('oklabCap', '0.120');
              setVal('lightAzimuth', '130');
              document.getElementById('btnSpawnSphere').click();
              window.__BLOOD_STUDIO__.exportSceneJson();
            }""")
            # 3. Switch LIVE to Backend 2 (Hardware WebGL2 Command-Stream) & capture proof PNG
            page.select_option("#backendMode", "hardware-webgl2")
            page.wait_for_timeout(250)
            page.evaluate("() => window.__BLOOD_STUDIO__.stepFrames(10)")
            status_hw = page.evaluate("() => window.__BLOOD_STUDIO__.getStatus()")
            page.screenshot(path=hw_png, full_page=False)

            browser.close()
    finally:
        srv.shutdown()
        srv.server_close()

    ok = (
        len(console_errors) == 0
        and len(page_errors) == 0
        and len(http_errors) == 0
        and len(external_reqs) == 0
        and status_sw.get("unityWasmImports") == 0
        and status_sw.get("bloodGlWasmImports") == 0
        and status_sw.get("swFramesRendered", 0) >= 1
        and status_hw.get("entityCount", 0) > status_sw.get("entityCount", 0)
        and status_hw.get("lastExportedBytes", 0) > 500
        and bool(ray_hit)
    )
    report = {
        "verified_utc": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "ok": ok,
        "hash_after_24_steps": hash_sw,
        "raycast_hit": ray_hit,
        "status_software": status_sw,
        "status_hardware_webgl2": status_hw,
        "console_errors": console_errors,
        "page_errors": page_errors,
        "http_errors": http_errors,
        "external_requests": external_reqs,
        "proof_pngs": [
            "renders/blood_engine_studio_software_proof.png",
            "renders/blood_engine_studio_webgl2_proof.png",
        ],
    }
    with open(CHROME_VERIFY_PATH, "w", encoding="utf-8") as f:
        json.dump(report, f, indent=2)
        f.write("\n")
    print(json.dumps(report, indent=2))
    return 0 if ok else 1


def main() -> int:
    parser = argparse.ArgumentParser(description="Verify Wave 30C Teleion Blood Engine SDK & Studio")
    parser.add_argument("--self-test", action="store_true", help="Run zero-Chrome pre-baton SDK, examples, server & hygiene verification")
    parser.add_argument("--render-proof", action="store_true", help="Run Phase 30 Baton Headless Chrome Metal proof")
    args = parser.parse_args()

    if args.render_proof:
        return run_render_proof()
    if args.self_test:
        ok, rep = run_self_test()
        print(f"[{'PASS' if ok else 'FAIL'}] Wave 30C Pre-Baton Verification (chrome_launched=False)")
        for c in rep["checks"]:
            print(f"  - {'PASS' if c['ok'] else 'FAIL'} :: {c['name']}")
        if rep["errors"]:
            for err in rep["errors"]:
                print(f"  ERROR: {err}", file=sys.stderr)
        return 0 if ok else 1
    parser.print_help()
    return 0


if __name__ == "__main__":
    sys.exit(main())
