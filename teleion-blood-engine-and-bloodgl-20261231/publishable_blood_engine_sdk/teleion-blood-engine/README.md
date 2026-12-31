# `teleion-blood-engine` (`@teleionlabs/blood-engine`)

**Clean-room MIT-licensed Unity-API-compatible game engine core (`TeleionBloodEngine`) + WebGL 2.0-compatible dual-backend 3D renderer (`BloodGL`) compiled from Blood `v0.0.28` to pure zero-import `wasm32-unknown-unknown`.**

- **Zero External Runtime Dependencies & Zero Wasm Imports:** Both `blood_unity_engine.wasm` and `blood_gl.wasm` compile with `WebAssembly.Module.imports(mod).length === 0`.
- **Dual-Backend `BloodGL` Renderer:** Switch live with one click between **Backend 1 (100% Pure-Blood CPU/Wasm perspective-correct Z-buffered software 3D rasterizer — ZERO GPU required)** and **Backend 2 (Zero-Copy Binary Command-Stream executed on native Hardware `WebGL2RenderingContext`)**.
- **Deterministic Unity-Style ECS & Physics:** Hierarchical `GameObject`/`Transform` TRS matrices, `MonoBehaviour` lifecycle (`Awake`, `Start`, `FixedUpdate`, `Update`, `LateUpdate`), 3D `Rigidbody`/`Collider` gravity & bounce physics, exact `Physics.Raycast`, `Camera`, `Light`, `AudioSource` events, and lossless `.bloodscene.json` round-trip serialization.
- **Interactive Offline 3-Pane Studio Editor:** `Blood-Engine-Studio.html` provides a Unity-style Scene Hierarchy, live Transform/Rigidbody/Material Inspector, Play/Pause/Step toolbar, Software-Blood vs. Hardware-WebGL2 switcher, click-to-raycast viewport, Console, and 1-click Scene JSON export — with **0 external CDNs** and **0 `backdrop-filter`**.

> **Clean-Room & Trademark Disclaimer:** Independent clean-room MIT implementation containing zero proprietary third-party code or assets. *Unity* is a trademark of Unity Technologies; *WebGL* is a trademark of The Khronos Group Inc. Neither organization endorses or is affiliated with this project.

---

## Quickstart

### 1. Run the Offline 3-Pane Studio Editor

```bash
python3 -B serve_blood_engine_studio.py --port 8730
# Open http://127.0.0.1:8730/Blood-Engine-Studio.html
```

### 2. Run Node.js / Wasm Examples & Self-Tests

```bash
# Unity-style bouncing ball, parent/child transforms, MonoBehaviour & Physics.Raycast
node examples/unity_bouncing_ball_raycast.mjs --self-test

# WebGL2-style rotating lit cube & icosahedron (Pure-Blood Software Rasterizer + Command Stream)
node examples/webgl2_rotating_lit_meshes.mjs --self-test

# Full SDK + Server + Hygiene Pre-Baton Verification
python3 -B verify_blood_engine_studio.py --self-test
```

### 3. Unified ESM API Usage

```js
import {
  createEngineRuntime,
  GameObject,
  Rigidbody,
  SphereCollider,
  Physics,
  Vector3,
  GL,
} from "./index.mjs";

const runtime = await createEngineRuntime({ width: 640, height: 360 });

// Unity-style deterministic scene + rigid-body drop + raycast (blood_unity_engine.wasm)
const scene = runtime.createScene("Sandbox");
const ball = new GameObject("HeroSphere", { position: new Vector3(0, 4.0, 0) });
ball.addComponent(Rigidbody, { mass: 1.0, restitution: 0.78 });
ball.addComponent(SphereCollider, { radius: 0.5 });

for (let i = 0; i < 60; i++) scene.step(1 / 60);
const hit = Physics.Raycast(new Vector3(0, 8, 0), Vector3.down, 20.0);

// BloodGL WebGL2-compatible render (Backend 1 Pure-Blood CPU or Backend 2 Hardware WebGL2)
const { gl } = runtime;
gl.viewport(0, 0, 640, 360);
gl.clearColor(0.06, 0.08, 0.11, 1.0);
gl.clear(GL.COLOR_BUFFER_BIT | GL.DEPTH_BUFFER_BIT);
gl.enable(GL.DEPTH_TEST);
gl.enable(GL.CULL_FACE);
```

---

## Repository Layout

```text
teleion-blood-engine/
├── LICENSE                         # Clean-room MIT license
├── README.md                       # Documentation & quickstart
├── package.json                    # Zero-dependency ESM package manifest
├── index.mjs                       # Unified TeleionBloodEngine + BloodGL ESM entrypoint
├── Blood-Engine-Studio.html        # Offline 3-pane Unity-style visual studio & backend switcher
├── serve_blood_engine_studio.py    # Hardened ThreadingHTTPServer (q=128, HTTP 206, application/wasm)
├── verify_blood_engine_studio.py   # Automated SDK, server, example & Chrome-ready verifier
└── examples/
    ├── README.md
    ├── unity_bouncing_ball_raycast.mjs
    └── webgl2_rotating_lit_meshes.mjs
```

See `../BLOOD_ENGINE_AND_WEBGL_COMPATIBILITY_ARCHITECTURE.md` for the full clean-room compatibility matrix, architecture diagram, and Stage 1–4 roadmap (`v0.1` Wasm -> WIT/C# -> Native Metal/Vulkan/`wgpu` -> Full Studio).
