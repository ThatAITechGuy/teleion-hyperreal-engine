#!/usr/bin/env python3
"""Compile Wave 35A `blood_ar_atmosphere.wasm` using real Blood v0.0.28 + isolated --db."""
from __future__ import annotations

import hashlib
import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent
PKG_DIR = ROOT / "pkg"
BUILD_DIR = ROOT / "build"
BLOOD_BIN = Path.home() / ".cache" / "understory-blood" / "0.0.28" / "blood"
WASM_LD_BIN = Path.home() / ".cache" / "understory-blood" / "bin" / "wasm-ld"


def read_uleb128(data: bytes, pos: int) -> tuple[int, int]:
    result = 0
    shift = 0
    while True:
        b = data[pos]
        pos += 1
        result |= (b & 0x7F) << shift
        if (b & 0x80) == 0:
            return result, pos
        shift += 7


def inspect_wasm(wasm_bytes: bytes) -> dict[str, object]:
    if wasm_bytes[:4] != b"\x00asm":
        raise ValueError("Invalid WebAssembly magic header")
    pos = 8
    import_count = 0
    exports: list[str] = []
    while pos < len(wasm_bytes):
        sec_id = wasm_bytes[pos]
        pos += 1
        sec_size, pos = read_uleb128(wasm_bytes, pos)
        sec_end = pos + sec_size
        if sec_id == 2:
            import_count, _ = read_uleb128(wasm_bytes, pos)
        elif sec_id == 7:
            exp_cnt, p = read_uleb128(wasm_bytes, pos)
            for _ in range(exp_cnt):
                nlen, p = read_uleb128(wasm_bytes, p)
                name = wasm_bytes[p : p + nlen].decode("utf-8", errors="replace")
                p += nlen
                _kind = wasm_bytes[p]
                p += 1
                _idx, p = read_uleb128(wasm_bytes, p)
                exports.append(name)
        pos = sec_end
    return {"imports": import_count, "exports": exports}


def run_cmd(cmd: list[str], cwd: Path, env: dict[str, str]) -> str:
    proc = subprocess.run(cmd, cwd=str(cwd), env=env, capture_output=True, text=True)
    combined = (proc.stdout + "\n" + proc.stderr).strip()
    if proc.returncode != 0:
        raise RuntimeError(f"Command failed ({proc.returncode}): {' '.join(cmd)}\n{combined}")
    return combined


def main() -> int:
    if not BLOOD_BIN.is_file():
        raise FileNotFoundError(f"Missing blood compiler binary: {BLOOD_BIN}")
    BUILD_DIR.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ)
    env["PATH"] = f"{WASM_LD_BIN.parent}:{env.get('PATH', '')}"
    tmp_db = tempfile.mkdtemp(prefix="blood_ar_atmo_db_")
    try:
        ver = run_cmd([str(BLOOD_BIN), "--version"], PKG_DIR, env).splitlines()[0]
        check_out = run_cmd([str(BLOOD_BIN), "--db", tmp_db, "check"], PKG_DIR, env)
        test_out = run_cmd([str(BLOOD_BIN), "--db", tmp_db, "test"], PKG_DIR, env)
        lint_out = run_cmd([str(BLOOD_BIN), "--db", tmp_db, "lint"], PKG_DIR, env)
        if "0 lint findings" not in lint_out:
            raise RuntimeError(f"Blood lint failed:\n{lint_out}")

        out_wasm = BUILD_DIR / "blood_ar_atmosphere.wasm"
        out_h = BUILD_DIR / "blood_ar_atmosphere.h"
        run_cmd(
            [
                str(BLOOD_BIN),
                "--db",
                tmp_db,
                "build",
                "--target",
                "wasm32-unknown-unknown",
                "--emit",
                "cdylib",
                "--opt",
                "2",
                "--emit-header",
                str(out_h),
                "-o",
                str(out_wasm),
            ],
            PKG_DIR,
            env,
        )
        if not out_wasm.is_file() or not out_h.is_file():
            raise RuntimeError("Missing compiled wasm or C11 header output")

        wasm_bytes = out_wasm.read_bytes()
        meta = inspect_wasm(wasm_bytes)
        if meta["imports"] != 0:
            raise RuntimeError(f"Expected 0 Wasm imports, got {meta['imports']}")

        manifest = {
            "schema_version": "teleion.blood_build_manifest.v1",
            "phase": "35A",
            "compiler": ver,
            "target": "wasm32-unknown-unknown",
            "emit": "cdylib",
            "opt_level": "2",
            "modules": ["ar_atmosphere_kernel.blood"],
            "wasm_file": "build/blood_ar_atmosphere.wasm",
            "header_file": "build/blood_ar_atmosphere.h",
            "wasm_bytes": len(wasm_bytes),
            "wasm_sha256": hashlib.sha256(wasm_bytes).hexdigest(),
            "wasm_imports": meta["imports"],
            "wasm_exports": len(meta["exports"]),
            "exports_list": meta["exports"],
            "blood_check_ok": True,
            "blood_lint_findings": 0,
            "check_summary": check_out.splitlines()[-1],
            "test_summary": test_out.splitlines()[-1],
            "lint_summary": lint_out.splitlines()[-1],
        }
        (BUILD_DIR / "build_manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(manifest, indent=2))
        return 0
    finally:
        shutil.rmtree(tmp_db, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())
