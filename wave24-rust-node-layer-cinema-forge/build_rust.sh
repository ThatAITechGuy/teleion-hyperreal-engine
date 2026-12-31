#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")" && pwd)"
OUT="$ROOT/target/release"
mkdir -p "$OUT"

RUSTC_FLAGS=(--edition 2021 -C opt-level=3 -C target-cpu=native -C lto=thin)

echo "[build] Compiling teleion-core (rlib)..."
rustc "${RUSTC_FLAGS[@]}" --crate-type lib --crate-name teleion_core \
  "$ROOT/crates/teleion-core/src/lib.rs" -o "$OUT/libteleion_core.rlib"

echo "[test] Running teleion-core unit tests..."
rustc --edition 2021 --test "$ROOT/crates/teleion-core/src/lib.rs" -o "$OUT/teleion_core_tests"
"$OUT/teleion_core_tests"

echo "[build] Compiling teleion-audio-rs..."
rustc "${RUSTC_FLAGS[@]}" --crate-name teleion_audio_rs \
  "$ROOT/crates/teleion-audio/src/main.rs" -o "$OUT/teleion-audio-rs"
"$OUT/teleion-audio-rs" --self-test

if [ -f "$ROOT/crates/teleion-guard/src/main.rs" ]; then
  echo "[build] Compiling teleion-guard-rs..."
  rustc "${RUSTC_FLAGS[@]}" --crate-name teleion_guard_rs \
    --extern teleion_core="$OUT/libteleion_core.rlib" -L dependency="$OUT" \
    "$ROOT/crates/teleion-guard/src/main.rs" -o "$OUT/teleion-guard-rs"
  "$OUT/teleion-guard-rs" --self-test
fi

if [ -f "$ROOT/crates/teleion-queue/src/main.rs" ]; then
  echo "[build] Compiling teleion-queue-rs..."
  rustc "${RUSTC_FLAGS[@]}" --crate-name teleion_queue_rs \
    --extern teleion_core="$OUT/libteleion_core.rlib" -L dependency="$OUT" \
    "$ROOT/crates/teleion-queue/src/main.rs" -o "$OUT/teleion-queue-rs"
  "$OUT/teleion-queue-rs" --self-test
fi

if [ -f "$ROOT/crates/teleion-nodegraph/src/main.rs" ]; then
  echo "[build] Compiling teleion-nodegraph-rs..."
  rustc "${RUSTC_FLAGS[@]}" --crate-name teleion_nodegraph_rs \
    --extern teleion_core="$OUT/libteleion_core.rlib" -L dependency="$OUT" \
    "$ROOT/crates/teleion-nodegraph/src/main.rs" -o "$OUT/teleion-nodegraph-rs"
  "$OUT/teleion-nodegraph-rs" --self-test
fi

if [ -f "$ROOT/crates/teleion-social-render/src/main.rs" ]; then
  echo "[build] Compiling teleion-social-render-rs..."
  rustc "${RUSTC_FLAGS[@]}" --crate-name teleion_social_render_rs \
    --extern teleion_core="$OUT/libteleion_core.rlib" -L dependency="$OUT" \
    "$ROOT/crates/teleion-social-render/src/main.rs" -o "$OUT/teleion-social-render-rs"
  "$OUT/teleion-social-render-rs" --self-test
fi

echo "[build] ALL RUST TARGETS BUILT & TESTED CLEANLY."
ls -lh "$OUT"
