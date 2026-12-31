# `@teleionlabs/blood-engine` Examples

Two zero-dependency Node.js / ESM examples proving real end-to-end execution against the compiled zero-import `blood v0.0.28` WebAssembly modules (`blood_unity_engine.wasm` from `30A` and `blood_gl.wasm` from `30B`):

1. **`unity_bouncing_ball_raycast.mjs`** — Clean-room Unity-API scene (`GameObject`, parent/child `Transform`, `MonoBehaviour` lifecycle hooks, `Rigidbody` gravity drop & bounce restitution, exact `Physics.Raycast` hits, and `.bloodscene.json` round-trip verification):
   ```bash
   node examples/unity_bouncing_ball_raycast.mjs --self-test
   ```

2. **`webgl2_rotating_lit_meshes.mjs`** — Clean-room WebGL 2.0-compatible rendering demo (`BloodGL` state machine, chamfered beveled cube & smooth geodesic icosahedron vertex/index buffers, Blinn-Phong + Fresnel directional lighting, OKLab anti-cartoon tone map):
   - Renders a real lit, Z-buffered 3D frame in **Backend 1 (100% Pure-Blood CPU/Wasm Software Rasterizer, ZERO GPU)** and verifies non-zero lit pixels & depth occlusion.
   - Encodes and validates **Backend 2 (Zero-Copy Hardware WebGL2 Binary Command Stream)** parity for 60–120 FPS browser replay.
   ```bash
   node examples/webgl2_rotating_lit_meshes.mjs --self-test
   ```
