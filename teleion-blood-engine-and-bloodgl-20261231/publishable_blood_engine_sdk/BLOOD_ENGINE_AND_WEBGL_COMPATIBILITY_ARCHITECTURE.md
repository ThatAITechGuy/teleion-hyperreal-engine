# `TeleionBloodEngine` & `BloodGL` — Clean-Room Unity-API & WebGL 2.0 Compatibility Architecture

**Package:** `@teleionlabs/blood-engine` (`v0.1.0`, Clean-Room MIT)  
**Verified Compiler:** `blood v0.0.28` (`$HOME/.cache/understory-blood/0.0.28/blood`, target `wasm32-unknown-unknown`, **0 Wasm imports**)  
**Companion Contracts:** `$HOME/projects/wave26-blood-creative-foundry-20261231/TELEION_QUALITY_AND_USEFUL_VARIABLES_CONTRACT.md` (`QV-01`–`QV-12`) · `$HOME/projects/wave27-blood-multimodal-hyper-expansion-20261231/TELEION_BLOOD_CREATIVE_SDK_GUIDE.md`

> **Clean-Room & Trademark Notice:** `TeleionBloodEngine` and `BloodGL` are independent, clean-room MIT-licensed implementations authored from scratch in Blood (`.blood`), JavaScript ESM (`.mjs`), and Python. They contain **zero proprietary source code, binaries, shaders, headers, or assets** from any third-party commercial engine. *Unity* is a trademark of Unity Technologies; *WebGL* and *OpenGL ES* are trademarks of The Khronos Group Inc. Neither organization endorses or is affiliated with this project.

---

## 1. Architectural Thesis — Why Blood + Zero-Import Wasm?

Traditional browser and desktop game engines split simulation, physics, audio DSP, and rendering across heavy native runtimes, garbage-collected JavaScript wrappers, or non-deterministic floating-point paths. `TeleionBloodEngine` + `BloodGL` unify deterministic engine subsystems inside **pure zero-import `wasm32-unknown-unknown` modules compiled directly from Blood (`v0.0.28`)**:

- **Zero External Host Imports (`QV-09`):** `WebAssembly.Module.imports(mod).length === 0` for both `blood_unity_engine.wasm` (`30A`) and `blood_gl.wasm` (`30B`). Every module runs identically in Node.js, headless CI, offline browsers, edge workers, and future native Wasmtime/WAMR hosts without glue dependencies.
- **Deterministic Bit-Exact Simulation:** All `Transform` hierarchy TRS matrices, `FixedUpdate` rigid-body integration, AABB/Sphere collision resolution, and `Physics.Raycast` intersections execute inside Blood linear memory with deterministic seed/step replay.
- **Dual-Backend Graphics Parity (`BloodGL`):** One single WebGL 2.0-compatible API drives **Backend 1** (100% Pure-Blood CPU/Wasm perspective-correct Z-buffered software rasterizer outputting `RGBA8` directly from linear memory with ZERO GPU required) AND **Backend 2** (Zero-Copy Binary Command-Stream Encoder executing on native browser `WebGL2RenderingContext` at 60–120 FPS).
- **Hard Optical & Quality Discipline (`AP-R14`, `QV-01`–`QV-12`):** Both renderers enforce analytical OKLab chromaticity caps (`P90 <= 0.145`), Blinn-Phong + Fresnel rim lighting, filmic tone response, zero robotic OS TTS, and zero external CDNs.

---

## 2. System Dataflow & Module Boundaries

```mermaid
flowchart TD
    A["Developer Game Script / Editor\nBlood-Engine-Studio.html | examples/*.mjs"] --> B["Unified Clean-Room SDK\nteleion-blood-engine/index.mjs"]
    B --> C["30A: TeleionBloodEngine\nblood_unity_shim.mjs -> blood_unity_engine.wasm\n(GameObject · Transform · MonoBehaviour · RigidBody · Raycast · JSON)"]
    B --> D["30B: BloodGL Dual-Backend Runtime\nblood_gl_context.mjs -> blood_gl.wasm\n(WebGL2 State Machine · Buffers · Uniforms · Draw Calls)"]
    C -->|"World 4x4 Matrices & Camera VP"| D
    D --> E["Backend 1: Pure-Blood Software 3D Rasterizer\nBarycentric Clipping · f32 Z-Buffer · Blinn-Phong + Fresnel\nOKLab Tone Map -> Linear RGBA8 -> 2D Canvas / PNG"]
    D --> F["Backend 2: Binary Command-Stream Encoder\nZero-Copy Opcode Stream -> Hardware WebGL2RenderingContext\n(Future: Native Metal / Vulkan / wgpu Replay)"]
    C --> G["Teleion Creative Wasm Ecosystem (Phases 26-29)\nblood_phonk_synth · blood_multigenre_synth · blood_stl_sfx_forge\nblood_arch_mesh · blood_sim_physics · blood_vision_learner"]
```

---

## 3. Honest Inventory — What Runs 100% Blood-Native Today (`v0.1.0`)

### 3.1 `TeleionBloodEngine` (`30A` — Clean-Room Unity-API Compatibility Matrix)

| Unity-Style API Surface | Status in `v0.1.0` | Execution Layer | Verified Behavior & Honest Scope |
|---|---|---|---|
| `GameObject` (`name`, `tag`, `layer`, `active`, `Instantiate`, `Destroy`) | **Native Blood Wasm** | `blood_unity_engine.wasm` | Fixed-capacity handle-validated entity pool in linear memory with recycling & deterministic IDs. |
| `Transform` (`position`, `rotation` quaternion, `scale`, `parent`/`children`, `localToWorldMatrix`) | **Native Blood Wasm** | `blood_unity_engine.wasm` | Full hierarchical TRS 4×4 matrix propagation across arbitrary parent/child depths. |
| `MonoBehaviour` (`Awake`, `Start`, `FixedUpdate`, `Update`, `LateUpdate`) | **Blood Scheduler + ESM Hooks** | `blood_unity_engine.wasm` + `blood_unity_shim.mjs` | Deterministic phase ticks & accumulator driven by Blood `Time` state; user callbacks run cleanly in JS ESM. |
| `Time` (`deltaTime`, `fixedDeltaTime`, `timeScale`, `frameCount`, `time`) & `Input` (bitmask/axes) | **Native Blood Wasm** | `blood_unity_engine.wasm` | Shared linear-memory input/time register enabling 10,000-step bit-exact replay hashes. |
| `Rigidbody` & `Collider` (`AABB`, `Sphere`, ground plane, gravity, restitution bounce) | **Native Blood Wasm** | `blood_unity_engine.wasm` | Symplectic Euler integration, linear/angular velocity, impulse forces & bounce damping. |
| `Physics.Raycast(origin, dir, maxDist)` | **Native Blood Wasm** | `blood_unity_engine.wasm` | Exact analytical ray-sphere & slab ray-AABB intersection returning `(hit, entityId, distance, hitXYZ, normalXYZ)` (`< 1e-6` accuracy). |
| `Camera` (perspective View/Projection matrices), `Light`, `AudioSource` events | **Native Blood Wasm** | `blood_unity_engine.wasm` | Perspective/LookAt matrix solver + light uniforms + deterministic audio trigger queue (wired to Blood SFX/Music Wasm). |
| `SceneManager` & `.bloodscene.json` Serialization | **Native Blood + ESM** | `blood_unity_shim.mjs` | Lossless JSON snapshot export & reload of entities, hierarchy, physics states, materials & camera. |
| C# (`Mono` / `IL2CPP`), Skinned Mesh Animation, NavMesh, Terrain, URP/HDRP ShaderLab | **Roadmap (`v0.2`–`v1.0`)** | Planned | Explicitly out of scope for `v0.1.0`; see Section 5 roadmap (WASM Component Model / WIT + glTF 2.0 skinning + Recast/Jolt adapters). |

### 3.2 `BloodGL` (`30B` — Clean-Room WebGL 2.0 / OpenGL ES 3.0 Compatibility Matrix)

| WebGL 2.0 API Surface | Status in `v0.1.0` | Backend 1 (Pure-Blood Software) | Backend 2 (Hardware WebGL2 Stream) |
|---|---|---|---|
| `viewport`, `clearColor`, `clear(COLOR_BUFFER_BIT \| DEPTH_BUFFER_BIT)` | **Native Blood Wasm** | Clears linear-memory `RGBA8` + `f32` depth buffer (`1.0`). | Encodes clear opcodes & executes on browser `WebGL2RenderingContext`. |
| `enable` / `disable` (`DEPTH_TEST`, `CULL_FACE`) | **Native Blood Wasm** | Exact depth compare & CCW/CW triangle winding cull. | Synchronizes hardware GL state bits in command stream. |
| `createBuffer`, `bindBuffer`, `bufferData` (`ARRAY_BUFFER`, `ELEMENT_ARRAY_BUFFER`) | **Native Blood Wasm** | Vertex/normal/index pools stored directly in Blood linear memory. | Uploads interleaved float/index views to native GPU VBO/IBO. |
| `createProgram`, `useProgram`, `uniformMatrix4fv`, `uniform4f` | **Native Blood Wasm** | Binds built-in Blinn-Phong + Fresnel + OKLab shader uniforms (MVP, Model, Light, Albedo, Chroma Cap). | Translates built-in/custom GLSL 300 es shader uniforms to GPU program. |
| `drawArrays`, `drawElements` (`TRIANGLES`) | **Native Blood Wasm** | Full perspective-correct projection, near-plane clip, edge-function barycentric rasterizer & per-pixel Z-test. | Replays compact binary command buffer via `gl.drawArrays` / `gl.drawElements` at 60–120 FPS. |
| `readPixels` | **Native Blood Wasm** | Zero-copy slice directly out of Blood's `RGBA8` framebuffer (headless Node PNG export with ZERO GPU!). | Reads back hardware framebuffer when inspection/QA is requested. |
| Arbitrary GLSL ES 3.00 AST Compilation, MSAA FBOs, 3D Textures, Compute Shaders | **Roadmap (`v0.2`–`v0.3`)** | Built-in PBR/Blinn-Phong/OKLab pipeline in `v0.1.0`. | Full custom GLSL/WGSL/Slang pass-through planned via `SPIRV-Cross` & `shader-slang`. |

---

## 4. Clean-Room Engineering & Open-Source Governance

1. **Strict Clean-Room Boundary:** All `.blood` kernels, C11 headers, ESM shims, and editor UI are written solely from public specifications (OpenGL ES 3.0 / WebGL 2.0 Khronos specifications and standard game-engine ECS/TRS/physics mathematics). Zero decompilation, zero copied proprietary headers, and zero proprietary sample assets.
2. **MIT License & Zero Lock-In:** Published under standard **MIT License** (`teleion-blood-engine/LICENSE`) with zero npm runtime dependencies and zero external CDN requests.
3. **Privacy, Security & Publishing Guardrails (`QV-12`):**
   - Verified with `$HOME/projects/github-teleion-publisher/sanitizer.py --strict-paths` (`0` blocked files, `0` tokens/PII, `0` hardcoded home-directory paths).
   - Verified with `$HOME/projects/teleion-creative-qa/engine/antipattern_gate.py --fail-on-warn` (`0` blocks, `0` warns, zero robotic TTS, zero `backdrop-filter` over canvas).
   - Staged locally only — **never** pushed automatically to GitHub without explicit owner/profile confirmation per `$HOME/GITHUB_PROFILES.md`.

---

## 5. Multi-Stage Architecture Roadmap (`v0.1` -> `v1.0`)

| Stage | Target | Core Architectural Milestones |
|---|---|---|
| **Stage 1 (`v0.1.0` — Shipped Today)** | Pure Zero-Import Wasm + Browser/Node SDK | `blood_unity_engine.wasm` (`30A`) + `blood_gl.wasm` (`30B`) dual Software/WebGL2 backends + `Blood-Engine-Studio.html` 3-pane editor + `7` Phase 26–27 creative Wasm engines + Phase 29B STL/SFX Forge. |
| **Stage 2 (`v0.2.0` — Component Model & Assets)** | WIT/WASI + C#/Rust/TS Bindings + glTF 2.0 | Emit WIT interfaces so C# (`.NET WASI`), Rust, TypeScript, and Blood scripts drive the same `blood_unity_engine.wasm` core; add `glTF 2.0` / `KTX2` / `meshoptimizer` asset ingestion + `Blender 5.3.1` live `bpy` asset sync. |
| **Stage 3 (`v0.3.0` — Native GPU Backends)** | Apple Metal, Vulkan & `wgpu` Command Replay | Decode `BloodGL`'s exact binary command stream directly inside native `wgpu` (Rust), `Metal` (macOS/iOS), and `Vulkan` runners, pairing `shader-slang` / `SPIRV-Cross` with `MaterialX` / `OpenPBR` and hardware `GTAO` / `AgX`. |
| **Stage 4 (`v1.0.0` — Full Cross-Platform Studio)** | Standalone Editor + Rollback Netcode + Dual Builds | Integrated deterministic rollback multiplayer (`GGRS`/input snapshots), spatial audio (`Steam Audio` HRTF + Blood DSP), NavMesh/GOAP AI, Guard v2 automated CI visual gates, and 1-click export to Web/Desktop/Mobile + 3D-Printable `.STL`/`.3MF`. |
