#!/usr/bin/env python3
"""
Wave 31B — Reproducible Blood v0.0.28 Compiler for Spectral Photon Path Tracer & Materials Science
==================================================================================================
Runs `blood check`, `blood test`, `blood lint`, and `blood build --emit cdylib
--target wasm32-unknown-unknown --opt 2 --emit-header` in an isolated temp `--db`,
verifying 0 Wasm imports directly from the binary section table.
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
    proc = subprocess.run(cmd, cwd=str(cwd), env=env, capture_output=True, text=True, check=False, timeout=180)
    combined = (proc.stdout + proc.stderr).strip()
    if proc.returncode != 0:
        raise RuntimeError(f"Command failed ({proc.returncode}): {' '.join(cmd)}\n{combined}")
    return combined


def count_wasm_imports_exports(data: bytes) -> Dict[str, int]:
    assert len(data) >= 8 and data[:8] == b"\x00asm\x01\x00\x00\x00", "Invalid Wasm magic"
    pos = 8
    imports = 0
    exports = 0

    def read_u32(p: int) -> tuple[int, int]:
        val = 0
        sh = 0
        while p < len(data):
            b = data[p]
            p += 1
            val |= (b & 0x7F) << sh
            if (b & 0x80) == 0:
                break
            sh += 7
        return val, p

    while pos < len(data):
        sec_id = data[pos]
        pos += 1
        sec_len, pos = read_u32(pos)
        sec_end = pos + sec_len
        if sec_id == 2:
            imports, _ = read_u32(pos)
        elif sec_id == 7:
            exports, _ = read_u32(pos)
        pos = sec_end
    return {"imports": imports, "exports": exports}


def main() -> int:
    ap = argparse.ArgumentParser(description="Compile Wave 31B Blood Spectral Photon Path Tracer & Materials Science Engine")
    ap.add_argument("--opt", default="2", choices=["0", "1", "2", "3", "s", "z"])
    args = ap.parse_args()

    BUILD_DIR.mkdir(parents=True, exist_ok=True)
    env = build_env()
    version_out = run_cmd([str(BLOOD_BIN), "--version"], PKG_DIR, env)
    wasm_out = BUILD_DIR / "blood_photon_materials.wasm"
    hdr_out = BUILD_DIR / "blood_photon_materials.h"

    with tempfile.TemporaryDirectory(prefix="blood_photon_db_") as tmp_db:
        check_out = run_cmd([str(BLOOD_BIN), "--db", tmp_db, "check"], PKG_DIR, env)
        test_out = run_cmd([str(BLOOD_BIN), "--db", tmp_db, "test"], PKG_DIR, env)
        lint_out = run_cmd([str(BLOOD_BIN), "--db", tmp_db, "lint"], PKG_DIR, env)
        run_cmd(
            [
                str(BLOOD_BIN),
                "--db", tmp_db,
                "build", "blood_photon_materials",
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
    w_meta = count_wasm_imports_exports(wasm_bytes)
    assert w_meta["imports"] == 0, f"Expected 0 Wasm imports, got {w_meta['imports']}"
    lint_findings = 0 if (not lint_out or "0 lint" in lint_out.lower() or "ok:" in lint_out.lower()) else len(lint_out.splitlines())
    modules = sorted(p.name for p in PKG_DIR.glob("*.blood") if p.name != "package.blood")

    manifest: Dict[str, Any] = {
        "schema_version": "teleion.blood_build_manifest.v1",
        "phase": "31B",
        "compiler": version_out.splitlines()[0],
        "target": "wasm32-unknown-unknown",
        "emit": "cdylib",
        "opt_level": args.opt,
        "modules": modules,
        "wasm_file": "build/blood_photon_materials.wasm",
        "header_file": "build/blood_photon_materials.h",
        "wasm_bytes": len(wasm_bytes),
        "wasm_sha256": sha256,
        "wasm_imports": w_meta["imports"],
        "wasm_exports": w_meta["exports"],
        "blood_check_ok": True,
        "blood_lint_findings": lint_findings,
        "check_summary": check_out,
        "test_summary": test_out,
        "lint_summary": lint_out or "clean (0 warnings, 0 advice)",
    }
    (BUILD_DIR / "build_manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(manifest, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
