# Teleion Hyperreal Engine

Rendering, physics and image-quality modules for 3D games and films. Most are written in Blood and compiled to WebAssembly with zero imports; two are Rust. Status: experimental, first public release, 31 December 2026.

![Spectral path tracer, rendered on the CPU](teleion-blood-os-full-rebuild-20261231/blood_photon_and_materials_science/renders/blood_photon_materials_pathtrace.png)

## Start with the smaller repositories

This was the first release. The parts now have focused homes, and new work goes there:

| If you want | Go to |
|---|---|
| Live demos, reusable systems, free models and sounds | [teleion-rendering-systems](https://github.com/ThatAITechGuy/teleion-rendering-systems) |
| A render that improves itself | [teleion-realism-loops](https://github.com/ThatAITechGuy/teleion-realism-loops) |
| Light, glass and highlights that look real, and a realism checker | [teleion-physical-realism-lab](https://github.com/ThatAITechGuy/teleion-physical-realism-lab) |
| A game engine core with an offline editor | [teleion-blood-engine](https://github.com/ThatAITechGuy/teleion-blood-engine) |
| Glass, geometry, image and color math | [teleion-blood-kernels](https://github.com/ThatAITechGuy/teleion-blood-kernels) |
| New shapes, voxels and printable solids | [teleion-shape-engines](https://github.com/ThatAITechGuy/teleion-shape-engines) |

The Rust film compositor, [`wave24-rust-node-layer-cinema-forge`](wave24-rust-node-layer-cinema-forge), still lives here. The other folders stay so that existing links keep working.

## What's inside

| Module | What it does |
|---|---|
| [`blood_gl_webgl_runtime`](teleion-blood-engine-and-bloodgl-20261231/blood_gl_webgl_runtime) | Software 3D rasterizer in WebAssembly, plus a WebGL2 backend |
| [`teleion_blood_unity_engine`](teleion-blood-engine-and-bloodgl-20261231/teleion_blood_unity_engine) | Scene graph, rigid bodies and raycasts behind a Unity-style API |
| [`teleion-blood-engine`](teleion-blood-engine-and-bloodgl-20261231/publishable_blood_engine_sdk/teleion-blood-engine) | The two above as one SDK, with an offline scene editor |
| [`blood_photon_and_materials_science`](teleion-blood-os-full-rebuild-20261231/blood_photon_and_materials_science) | Spectral path tracer and measured-material math |
| [`blood_polygon_and_pixel_kernel`](teleion-blood-os-full-rebuild-20261231/blood_polygon_and_pixel_kernel) | Catmull-Clark subdivision, SDF modeling and pixel checks |
| [`blood_profiler_cv_geometry`](teleion-blood-os-full-rebuild-20261231/blood_profiler_cv_geometry) | Profiler, image analysis, BVH and CSG |
| [`optics_core_v3`](phase35-atmosphere-ar-edge-optics-20261231/optics_core_v3), [`blood_optics_v2_showcase`](phase35-atmosphere-ar-edge-optics-20261231/blood_optics_v2_showcase) | Mist, light shafts and softer edge highlights |
| [`guard_v3_physical_realism`](phase36-physical-realism-thickness-refraction-styles-20261231/guard_v3_physical_realism) | Scores how photographic an image looks |
| [`thick_glass_refraction_and_reflections_lab`](phase36-physical-realism-thickness-refraction-styles-20261231/thick_glass_refraction_and_reflections_lab) | Thick glass, absorption and rough reflections in WebGL2 |
| [`blood_combinatorial_vertex_studio`](phase37-combinatorial-vertex-ai-selector-20261231/blood_combinatorial_vertex_studio), [`teleion-qd-asset-variety-forge`](teleion-qd-asset-variety-forge) | Generate and compare many shape variations |
| [`wave24-rust-node-layer-cinema-forge`](wave24-rust-node-layer-cinema-forge) | Rust film-look compositor and node graph |
| [`symmesh-rs`](wave25-blood-voxel-council-forge/symmesh-rs) | Rust mesh symmetry, voxel structures and GLB export |

## Try it

You need Node 24 or later. The compiled `.wasm` files are included, so you don't need the Blood compiler.

```bash
node teleion-blood-engine-and-bloodgl-20261231/blood_gl_webgl_runtime/test_blood_gl.mjs
node teleion-blood-engine-and-bloodgl-20261231/publishable_blood_engine_sdk/teleion-blood-engine/examples/unity_bouncing_ball_raycast.mjs
```

For the Rust modules, run the first command, then the second from `wave25-blood-voxel-council-forge/symmesh-rs`. That module uses the first one's core library, so plain `cargo build` does not work for it.

```bash
bash wave24-rust-node-layer-cinema-forge/build_rust.sh
rustc --edition 2021 -C opt-level=3 --extern teleion_core=../../wave24-rust-node-layer-cinema-forge/target/release/libteleion_core.rlib -L dependency=../../wave24-rust-node-layer-cinema-forge/target/release src/main.rs -o symmesh && ./symmesh --self-test
```

## Checked before release

On an Apple silicon Mac: all 10 Node test and example programs, the Rust build script's self-tests, the `symmesh` self-test and the realism guard's self-test passed. Other platforms are untested.

## Known limits

- Some `build_*`, `serve_*`, `render_*` and `verify_*` scripts expect the Blood 0.0.28 compiler or sibling folders under `$HOME/projects` that are not in this repository.
- The realism guard reads pixel statistics. It cannot see wrong scale, wrong anatomy or a badly composed shot, so a high score is not proof that an image looks right.
- Some sample renders were removed because the license of a model shown in them is not recorded.
- Folder names follow the original work folders, because the modules import each other by path.

## License

MIT. See [LICENSE](LICENSE).

Unity is a trademark of Unity Technologies and WebGL is a trademark of The Khronos Group. This project is not affiliated with either.
