# Guard v3 Anti-Goodhart Physical Realism Gap Audit (Waves 21–31)

> **Engine:** Pure-Blood `v0.0.28` `build/blood_guard_v3.wasm` (`0` Wasm imports) + paired Python `guard_v3_physical_realism.py` (`max parity delta = 0.068` pts, mean Blood Wasm time = `17.36 ms/frame`).

## 1. Executive Summary — Exposing the Goodhart Gap Honestly
- **Renders Audited:** `12` representative flagship stills across Waves 21–31.
- **Mean Guard v2 Score:** **`94.01 / 100`** vs. **Mean Guard v3 Score:** **`87.75 / 100`** (mean Goodhart gap: **`+6.27`** pts).
- **Guard v3 Verdicts:** `PASS_V3 = 5` · `WARN_V3 = 7` · `FAIL_V3 = 0`.
- **Dark-Obsidian Monoculture Share (`mean_y < 68 && p50 < 60`):** **`6 / 12` (`50.0%`)** — confirms the earlier diagnosis that Guard v2 inadvertently biased scenes toward dark rooms.
- **Detected Style Distribution:** `{"wet_noir_ar": 9, "golden_hour_exterior": 3}`
- **Uncanny-CG Flag Frequency:** `{"AP_R18_PAPER_THIN_OR_MILKY_OPTICS": 2, "AP_R17_HARD_HIGHLIGHT_CLIP": 1, "AP_R19_UNBLURRED_MIRROR_FLOOR": 3}`

## 2. Ranked 12-Render Audit Table (Worst Physical-Realism Gaps First)

| Rank | Render | Guard v2 | Guard v3 (Blood) | Gap (v2−v3) | Edge Glare% | Clip% | Mirror Floor | Contact AO | Thickness | Style Env | Detected Style | Dark Mono? | Guard v3 Flags |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|---|
| 1 | `W27B_Blood_Cymatics_Coral` | 97.53 | **80.03** (`WARN_V3`) | +17.50 | 2.85% | 0.47% | 64.2 | 87.1 | 70.7 | 100.0 | `golden_hour_exterior` | no | AP_R19_UNBLURRED_MIRROR_FLOOR |
| 2 | `W26C_Blood_Phonk_Tunnel` | 97.65 | **83.48** (`WARN_V3`) | +14.17 | 1.26% | 0.13% | 61.0 | 83.0 | 69.4 | 98.6 | `wet_noir_ar` | YES | AP_R19_UNBLURRED_MIRROR_FLOOR |
| 3 | `W22_Tourbillon_Macro` | 96.36 | **82.65** (`WARN_V3`) | +13.71 | 2.66% | 0.99% | 78.7 | 89.4 | 78.1 | 98.9 | `golden_hour_exterior` | no | AP_R17_HARD_HIGHLIGHT_CLIP |
| 4 | `W30B_BloodGL_ZeroGPU` | 93.53 | **89.17** (`WARN_V3`) | +4.36 | 0.92% | 0.03% | 67.9 | 80.9 | 95.2 | 100.0 | `wet_noir_ar` | no | AP_R19_UNBLURRED_MIRROR_FLOOR |
| 5 | `W23_GameRender_Monolith` | 92.36 | **88.06** (`WARN_V3`) | +4.30 | 0.75% | 0.21% | 86.1 | 77.1 | 64.1 | 100.0 | `wet_noir_ar` | YES | AP_R18_PAPER_THIN_OR_MILKY_OPTICS |
| 6 | `W21_Ando_Concrete` | 92.25 | **90.09** (`WARN_V3`) | +2.16 | 0.05% | 0.01% | 98.5 | 72.7 | 67.0 | 99.5 | `wet_noir_ar` | YES | AP_R18_PAPER_THIN_OR_MILKY_OPTICS |
| 7 | `W26E_Director_Nocturne` | 93.48 | **83.10** (`WARN_V3`) | +10.38 | 2.93% | 0.58% | 93.7 | 76.3 | 68.8 | 100.0 | `wet_noir_ar` | YES | NONE |
| 8 | `W23_Botanical_Glasshouse` | 94.26 | **86.67** (`PASS_V3`) | +7.59 | 0.39% | 0.09% | 75.9 | 82.8 | 77.6 | 83.8 | `golden_hour_exterior` | no | NONE |
| 9 | `W25_Drive_Elevation_Shamal` | 92.10 | **90.55** (`PASS_V3`) | +1.55 | 0.73% | 0.28% | 90.8 | 81.1 | 72.7 | 99.5 | `wet_noir_ar` | no | NONE |
| 10 | `W27C_Blood_Arch_Basilica` | 93.83 | **92.63** (`PASS_V3`) | +1.20 | 0.41% | 0.19% | 94.7 | 83.4 | 76.3 | 100.0 | `wet_noir_ar` | no | NONE |
| 11 | `W31B_Blood_Photon_PathTrace` | 93.16 | **93.00** (`PASS_V3`) | +0.16 | 0.53% | 0.30% | 95.0 | 83.7 | 80.7 | 100.0 | `wet_noir_ar` | YES | NONE |
| 12 | `W22_Blender_Museum` | 91.66 | **93.55** (`PASS_V3`) | -1.89 | 0.44% | 0.04% | 98.4 | 73.6 | 90.1 | 100.0 | `wet_noir_ar` | YES | NONE |

## 3. Concrete Action Targets for Waves 35B, 36B & 36C (`AP-R17`–`AP-R22`)
1. **`AP-R17` Edge White Glare & Clipping (`edge_white_glare_ratio <= 3.5%`, `highlight_clip_ratio <= 0.8%`):** Apply Kaplanyan-Tokuyoshi normal-variance roughness clamping + grazing-angle AR damping + soft-knee highlight ceiling (`<= 0.90`) + optical edge feathering (`35A` `cinema_core_v3_optics.js`).
2. **`AP-R19` Unblurred Mirror Floors (`mirror_reflection_unblurred_score >= 75`):** Replace raw razor-sharp Three.js `Reflector` mirrors with roughness-blurred multi-tap reflections, variable puddle depth masks, capillary wind ripples, and contact meniscus darkening (`36B`).
3. **`AP-R18` / `AP-R20` Physical Thickness & Beer-Lambert Refraction (`optical_thickness_refraction_score >= 75`):** Replace zero-thickness single-sheet walls/glass with solid `18–42 mm` beveled returns, dual-surface transmission, physical IOR (`1.52–2.42`), Beer-Lambert green/amber absorption, and darkened TIR bevels (`36B`).
4. **`AP-R21` Break Dark-Obsidian Monoculture:** Ship `4` genuinely distinct photographic lighting envelopes (`overcast_daylight`, `golden_hour_exterior`, `tactile_editorial`, `wet_noir_ar`) evaluated against their own natural tonal envelopes (`36C`).
5. **`AP-R22` Grounded Contact Shadows (`contact_grounding_score >= 75`):** Enforce shadow-gap architectural reveals, dark contact meniscus rings under every resting object, and zero glowing underbody edges.
