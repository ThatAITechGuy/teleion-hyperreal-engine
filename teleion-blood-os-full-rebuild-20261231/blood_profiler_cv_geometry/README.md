# Wave 34B — Pure-Blood `v0.0.28` Profiler, Image CV & Geometry Engine (`blood_profiler_cv_geometry.wasm`)

Standalone, zero-import WebAssembly (`wasm32-unknown-unknown`, `0` imports, `19` `bpcg_*` C-ABI exports + C11 header) compiled natively from 3 Blood modules:

1. **Pure-Blood Instrumentation Profiler (`pkg/profiler.blood`)** — Ring-buffer nested span recorder, deterministic Heapsort `P50 / P95 / P99 / P99.9` quantile analyzer, arena memory high-watermark tracker, Chrome Trace Event JSON exporter (`build/blood_profile_trace.json`), and Brendan Gregg folded-stack flamegraph exporter (`build/blood_profile_flamegraph.folded`).
2. **Pure-Blood Image Processing & Analysis (`pkg/image_cv.blood`)** — 4-stage Canny edge detector (5x5 Gaussian, Sobel magnitude/orientation, NMS, 8-connected hysteresis), tile-based CLAHE with bilinear interpolation, 64-bit perceptual `dHash` + Hamming distance, windowed `8x8` SSIM & PSNR, block-matching SAD Optical Flow, and iterative Cooley-Tukey Radix-2 2D FFT `1/f^beta` radial spectral slope analyzer.
3. **Pure-Blood Geometry Systems (`pkg/geometry_bvh_csg.blood`)** — Iterative 8-bin Surface Area Heuristic (SAH) BVH builder + Moller-Trumbore ray-triangle accelerator with exact brute-force reference parity verifier, 3D SDF CSG Boolean evaluator (`Union`, `Intersection`, `Subtraction`, `SmoothMin` across Rounded Box, Sphere & Torus), and Triplanar/Spherical UV generator + Mesh Quality analyzer.

## Build & Verify

```bash
python3 -B build_profiler_cv_geometry.py
node test_blood_profiler_cv_geometry.mjs --self-test
```
