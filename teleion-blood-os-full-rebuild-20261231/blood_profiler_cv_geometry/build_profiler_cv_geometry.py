#!/usr/bin/env python3
"""
Wave 34B — Reproducible Blood v0.0.28 Compiler (`build_profiler_cv_geometry.py`).
Compiles `pkg/{package,profiler,image_cv,geometry_bvh_csg}.blood` into pure zero-import
`build/blood_profiler_cv_geometry.wasm` + C11 ABI header `build/blood_profiler_cv_geometry.h`.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
import tempfile
from pathlib import Path
from typing import Any, Dict, List

HOME = Path.home()
DIR = Path(__file__).resolve().parent
PKG_DIR = DIR / "pkg"
BUILD_DIR = DIR / "build"
BLOOD_ROOT = HOME / ".cache" / "understory-blood"
BLOOD_BIN = BLOOD_ROOT / "0.0.28" / "blood"
WASM_LD = BLOOD_ROOT / "bin" / "wasm-ld"


def build_env() -> Dict[str, str]:
    env = os.environ.copy()
    env["PATH"] = os.pathsep.join([str(BLOOD_ROOT / "0.0.28"), str(BLOOD_ROOT / "bin"), env.get("PATH", "")])
    env["BLOOD_WASM_LD"] = str(WASM_LD)
    env["BLOOD_CACHE_DIR"] = str(BLOOD_ROOT / "cache")
    env["BLOOD_JOBS"] = "2"
    env["NO_COLOR"] = "1"
    env["LC_ALL"] = "C"
    clang = Path("/opt/homebrew/opt/llvm/bin/clang")
    if clang.is_file():
        env.setdefault("BLOOD_CC", str(clang))
    return env


def run_cmd(cmd: List[str], cwd: Path, env: Dict[str, str]) -> str:
    proc = subprocess.run(cmd, cwd=str(cwd), env=env, capture_output=True, text=True, timeout=180)
    if proc.returncode != 0:
        raise RuntimeError(f"Command failed ({proc.returncode}): {' '.join(cmd)}\nSTDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}")
    return (proc.stdout + proc.stderr).strip()


def main() -> int:
    ap = argparse.ArgumentParser(description="Compile Wave 34B Blood Profiler, Image CV & Geometry BVH/CSG to Zero-Import Wasm")
    ap.add_argument("--opt", default="2", choices=["0", "1", "2", "3", "s", "z"])
    args = ap.parse_args()

    if not BLOOD_BIN.is_file():
        raise FileNotFoundError("Blood v0.0.28 compiler not found under $HOME/.cache/understory-blood/0.0.28/blood")
    if not WASM_LD.is_file():
        raise FileNotFoundError("Blood wasm-ld not found under $HOME/.cache/understory-blood/bin/wasm-ld")

    BUILD_DIR.mkdir(parents=True, exist_ok=True)
    env = build_env()
    version_out = run_cmd([str(BLOOD_BIN), "--version"], PKG_DIR, env)

    wasm_out = BUILD_DIR / "blood_profiler_cv_geometry.wasm"
    hdr_out = BUILD_DIR / "blood_profiler_cv_geometry.h"

    with tempfile.TemporaryDirectory(prefix="blood_bpcg_db_") as tmp_db:
        check_out = run_cmd([str(BLOOD_BIN), "--db", tmp_db, "check"], PKG_DIR, env)
        test_out = run_cmd([str(BLOOD_BIN), "--db", tmp_db, "test"], PKG_DIR, env)
        lint_out = run_cmd([str(BLOOD_BIN), "--db", tmp_db, "lint"], PKG_DIR, env)
        run_cmd(
            [
                str(BLOOD_BIN),
                "--db", tmp_db,
                "build", "blood_profiler_cv_geometry",
                "--emit", "cdylib",
                "--target", "wasm32-unknown-unknown",
                "--opt", args.opt,
                "--emit-header", str(hdr_out),
                "-o", str(wasm_out),
            ],
            PKG_DIR,
            env,
        )

    wasm_bytes = wasm_out.read_bytes()
    sha256 = hashlib.sha256(wasm_bytes).hexdigest()
    modules = sorted(p.name for p in PKG_DIR.glob("*.blood") if p.name != "package.blood")

    manifest: Dict[str, Any] = {
        "schema_version": "teleion.blood_profiler_cv_geometry_build.v1",
        "compiler": version_out.splitlines()[0],
        "target": "wasm32-unknown-unknown",
        "emit": "cdylib",
        "opt_level": args.opt,
        "modules": modules,
        "wasm_file": "build/blood_profiler_cv_geometry.wasm",
        "header_file": "build/blood_profiler_cv_geometry.h",
        "wasm_bytes": len(wasm_bytes),
        "wasm_sha256": sha256,
        "blood_check": check_out,
        "blood_test": test_out,
        "blood_lint": lint_out,
    }
    (BUILD_DIR / "build_manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(manifest, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
