# Blood v0.0.28 Creative Foundry Toolchain Reference (Phase 26 Playbook)

**Verified Compiler:** `blood 0.0.28 (#43475fb3, store vintage #b6a0044a)`  
**Compiler Binary:** `$HOME/.cache/understory-blood/0.0.28/blood`  
**Wasm Linker:** `$HOME/.cache/understory-blood/bin/wasm-ld` (`lld`)  
**Verified Reference Builds Audited:** `$HOME/projects/rain-signal-studio/16_Blood/`, `$HOME/projects/glacier-blood/`, and `$HOME/projects/wave26-blood-creative-foundry-20261231/blood_core_kernels/`

---

## 1. Zero-Friction Environment & Build Commands

Always isolate your project `--db` inside a temporary directory (so multiple Phase 26 workers can compile in parallel without ever locking `~/.cache/understory-blood/store` or leaving large store artifacts inside deliverables):

```bash
BLOOD_ROOT="$HOME/.cache/understory-blood"
export PATH="$BLOOD_ROOT/0.0.28:$BLOOD_ROOT/bin:$PATH"
export BLOOD_WASM_LD="$BLOOD_ROOT/bin/wasm-ld"
export BLOOD_CACHE_DIR="$BLOOD_ROOT/cache"
export BLOOD_JOBS=2 NO_COLOR=1 LC_ALL=C

TMPDB="$(mktemp -d /tmp/blood_db_XXXXXX)"
trap 'rm -rf "$TMPDB"' EXIT

# 1. Typecheck, run native unit tests, and verify zero lint advice
blood --db "$TMPDB" check
blood --db "$TMPDB" test
blood --db "$TMPDB" lint

# 2. Build pure zero-import WebAssembly cdylib + C11 ABI header
blood --db "$TMPDB" build <pkg_name> \
  --emit cdylib \
  --target wasm32-unknown-unknown \
  --opt 2 \
  --emit-header ../build/<pkg_name>.h \
  -o ../build/<pkg_name>.wasm

# 3. Optional native macOS dylib or standalone executable
blood --db "$TMPDB" build <pkg_name> --emit cdylib -o ../build/lib<pkg_name>.dylib
blood --db "$TMPDB" build <pkg_name>.main --opt 2 -o ../build/<pkg_name>
```

Use `$HOME/projects/wave26-blood-creative-foundry-20261231/blood_core_kernels/build_blood_kernels.py` as a drop-in reproducible Python build template.

---

## 2. Package Manifest & Multi-Module Layout

A Blood package lives in a directory containing `package.blood` plus one or more `.blood` files sharing the same `namespace <pkg_name>`:

```blood
Package {
    name: "teleion_foundry"
    toolchain: "0.0.28"
    version: "0.1.0"
    ffi: Ffi { symbols: ["tf_*"] }
}
```

- Any package declaring `@export("...")` MUST declare `ffi: Ffi { symbols: ["prefix_*"] }` matching every exported symbol name.
- All `.blood` files in the package directory share one namespace (`namespace teleion_foundry`), so `content_factory.blood` calls helper functions from `phonk_dsp.blood`, `phonk_3d_world.blood`, `stylizer_oklab.blood`, and `analyzer_learner.blood` directly with zero import boilerplate.

---

## 3. The 7 Golden Blood v0.0.28 Compiler Laws (Avoid Every Syntax Trap!)

| # | Law | Correct Blood `0.0.28` Idiom | Common Mistake (Refused) |
|---|---|---|---|
| **1** | **Plain Impl + Thin `@export`** | Put logic in `pub fn foo_impl(...)` and call it from `@export("tf_foo") pub fn foo(...)` AND from sibling `.blood` helpers. | Calling an `@export` function directly from a non-export helper (`service_wiring` refusal!). |
| **2** | **`let` Is Mutable by Default** | `let x: f64 = 0.0; x += 1.0` | Writing `let mut x = 0.0` (`syntax_error`). |
| **3** | **Explicit Numeric Conversions** | `i.to_f64()`, `x.to_f32()`, `n.to_u64()`, `v.to_i16()`, `v.to_u8()`, `for i in 0u64..n` | Using Rust `as` casts or untyped `0.0` accumulators without `: f64` (`untyped_literal` / `type_mismatch`). |
| **4** | **Slice Length & Call-Site `mut`** | `slice.len()` returns `u64`. Pass mutable buffers/structs with explicit `mut` at BOTH signature AND call site: `foo(mut buf, mut st)`. | `.len` property access or omitting `mut` at call sites. |
| **5** | **Line Comments Only** | Use `//` and `///` doc comments. | `/* ... */` block comments (`syntax_error`). |
| **6** | **`@repr(C)` + `<= 64 B` `@derive(Copy)`** | Put `@repr(C)` on flat C-ABI structs; add `@derive(Copy)` ONLY when `sizeof <= 64 B` (omit `Copy` on `> 64 B` structs since params borrow by default). | Putting `@derive(Copy)` on `> 64 B` structs triggers `lint[large_copy_struct]`; omitting it on `<= 64 B` triggers `lint[unmarked_copy]`. |
| **7** | **Full `std.f64.*` Math Paths** | `std.f64.{PI, TAU, sin, cos, tan, atan2, hypot, exp, ln, log2, log10, pow, cbrt, sqrt, tanh, floor, ceil, fract, round, clamp, lerp, smoothstep, min, max, rem_euclid}` + `x.abs()`, `x.is_finite()`. | Calling bare `sin(x)` or `std.math.sin(x)` (no implicit imports!). |

---

## 4. Zero-Import WebAssembly ABI & Memory Allocator Contract

Compiling with `--emit cdylib --target wasm32-unknown-unknown` produces a **pure zero-import `.wasm` module** (`WebAssembly.Module.imports(mod).length === 0`) exporting `memory`, `blood_alloc(size, align)`, `blood_free(ptr, size)`, optional `__wasm_call_ctors()`, and every `@export("...")` symbol:

1. **Bootstrap Once Per Instance:**
   ```js
   const mod = new WebAssembly.Module(wasmBytes);
   if (WebAssembly.Module.imports(mod).length !== 0) throw Error("Expected zero-import Wasm");
   const e = new WebAssembly.Instance(mod, {}).exports;
   e.__wasm_call_ctors?.();
   ```
2. **Allocator Discipline:**
   - Allocate caller scratch memory via `const ptr = e.blood_alloc(byteLen, 16) >>> 0;` (always check `ptr !== 0`) and release with `e.blood_free(ptr, byteLen)`.
   - **Always refresh `TypedArray` / `DataView` views after any call that could trigger `memory.grow`**, or slice out results before freeing.
3. **Parameter Lowering Rules (Verified via `--emit-header`):**
   - Scalar params (`i32`, `f64`, `f32`, `u32`): passed directly by value.
   - Slices (`s: [T]`, `mut out: [T]`): lowered to **2 Wasm arguments `(ptr, elem_len)`** — NOT byte length! Mutable slices MUST be pairwise disjoint (`NULL` with `len > 0` traps!).
   - Flat `@repr(C)` structs (`cfg: FactoryConfig`, `mut st: StyleLearner`): lowered to **1 pointer argument `(ptr)`** matching the exact byte offsets verified by `_Static_assert(sizeof(...))` in `--emit-header`.
   - **No Mutable Globals:** Pass caller-owned `@repr(C)` state structs across calls so each Wasm instance stays deterministic, thread-safe, and easy to snapshot/replay.
   - **Traps Latch Permanently:** If a trap occurs (OOB, NULL pointer, aliasing violation), discard the Wasm instance and instantiate a fresh one.

---

## 5. Phase 26-Prep Core Kernels Exported (`teleion_foundry.wasm`)

All `5` core modules compile together into `build/teleion_foundry.wasm` (`20` `@export("tf_*")` symbols, `0` Wasm imports):

| Module | Key `@export` Symbols | Capability |
|---|---|---|
| `phonk_dsp.blood` | `tf_dsp_sample`, `tf_dsp_render_f32`, `tf_dsp_render_i16`, `tf_dsp_beat_energy` | Analytical 808 pitch-drop kick, 540/800 Hz Memphis cowbell melody, snare/hat noise, `tanh` tape saturation, 132 BPM sequencer |
| `phonk_3d_world.blood` | `tf_world_road_x`, `tf_world_road_y`, `tf_world_project`, `tf_world_generate_arch_mesh`, `tf_world_wet_specular` | Curved Cybertron road spline, perspective drift camera, procedural 3D viaduct arch vertex/normal generator, GGX wet specular |
| `stylizer_oklab.blood` | `tf_style_rgb_to_oklab`, `tf_style_oklab_to_rgb`, `tf_style_clamp_chroma_rgb`, `tf_style_process_rgba` | Exact Ottosson RGB↔OKLab, hard `AP-R14` chroma clamp (`C <= 0.145`), Kodak 2383 print curve, Cel-PBR ramp, halation |
| `analyzer_learner.blood` | `tf_analyze_audio`, `tf_analyze_frame_rgba`, `tf_learner_predict_guard_score`, `tf_learner_step` | Audio RMS/Peak/LUFS/ZCR/Flux, frame YAVG/Sobel/Entropy/OKLab P90, 6-weight online gradient-descent learner w/ chroma barrier |
| `content_factory.blood` | `tf_factory_plan_shots`, `tf_factory_eval_frame`, `tf_factory_closed_loop_tick` | Downbeat-quantized gapless shot planner, non-overlapping caption windows, unified DSP→3D→OKLab→Learner closed-loop tick |
