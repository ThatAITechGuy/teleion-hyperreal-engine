# Wave 35C — `blood_optics_v2.wasm`: Pure-Blood `v0.0.28` Atmospheric Mist, AR Grazing Roll-Off & Edge-Feathering Zero-GPU Showcase

Pure **Blood `v0.0.28`** (`wasm32-unknown-unknown`, `--emit cdylib --opt 2`) zero-import WebAssembly library (`build/blood_optics_v2.wasm`, `0` imports, `3` C-ABI `bov2_*` exports) addressing **AP-R17** (eliminating harsh clipped white grazing edge reflections while enriching volumetric atmosphere & filmic highlight roll-off — 100% Zero-GPU!).

## Modules (`pkg/`)
- `pkg/optics_post_ar.blood`:
  - `bov2_measure_edge_glare`: Exact Sobel luminance gradient edge-glare critic measuring `edge_white_glare_ratio` (`Y > 225` over Sobel edges), `edge_luma_p99`, `global_white_clip_ratio`, and `global_luma_p99`.
  - `bov2_apply_ar_edge_feather`: Linear-light `5×5` luminance-guided optical MTF edge feathering, AR grazing Fresnel dampening, chromaticity-preserving soft-knee filmic shoulder (`<= 0.86` ceiling), warm tungsten film halation, layered height mist & diagonal Mie veil, and AP-R14 OKLab chroma protection.
- `pkg/monolith_atmosphere.blood`:
  - `bov2_render_monolith_temple`: `512×288` Pure-Blood Zero-GPU volumetric raymarched **Atmospheric Mist & Soft-Edge Monolith Temple** comparing raw PBR Fresnel (`enable_ar_optics=0`) vs full AP-R17 3D exponential height mist, pillar-occluded Mie forward-scattering god-rays, Kaplanyan-Tokuyoshi grazing roughness broadening, and AR Fresnel roll-off (`enable_ar_optics=1`).

## Reproducible Build & Verification
```bash
python3 -B build_optics_v2.py
"$HOME/.cache/teleion-tools/node-v24.22.3-darwin-arm64/bin/node" run_optics_v2_showcase.mjs
python3 -B verify_optics_v2_showcase.py
```
