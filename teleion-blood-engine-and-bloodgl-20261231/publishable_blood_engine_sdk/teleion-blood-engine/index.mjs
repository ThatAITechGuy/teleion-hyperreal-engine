/**
 * `@teleionlabs/blood-engine` — Unified Clean-Room MIT ESM SDK (`Wave 30C`).
 *
 * Combines:
 *  - `TeleionBloodEngine` (`30A`): Unity-API-compatible deterministic ECS, Transform hierarchy,
 *    MonoBehaviour lifecycle, 3D Rigidbody/Collider physics, analytical Physics.Raycast & JSON scenes
 *    backed 100% by zero-import `blood_unity_engine.wasm`.
 *  - `BloodGL` (`30B`): WebGL 2.0-compatible state machine, Pure-Blood CPU/Wasm Z-buffered 3D
 *    Software Rasterizer, and Zero-Copy Hardware WebGL2 Command-Stream Replayer backed 100% by
 *    zero-import `blood_gl.wasm`.
 *  - Clean-room procedural mesh helpers (`geometry_meshes.mjs`).
 */

import * as UnityEngine from "../../teleion_blood_unity_engine/blood_unity_shim.mjs";
import * as BloodGLRuntime from "../../blood_gl_webgl_runtime/blood_gl_context.mjs";
import * as GeometryMeshes from "./geometry_meshes.mjs";

export * from "../../teleion_blood_unity_engine/blood_unity_shim.mjs";
export * from "../../blood_gl_webgl_runtime/blood_gl_context.mjs";
export * from "./geometry_meshes.mjs";

export const TeleionBloodEngine = Object.freeze({ ...UnityEngine });
export const BloodGL = Object.freeze({ ...BloodGLRuntime });
export const ProceduralMeshes = Object.freeze({ ...GeometryMeshes });

export const SDK_VERSION = "0.1.0";

async function readBinarySource(source) {
  if (source instanceof Uint8Array) return source;
  if (source instanceof ArrayBuffer) return new Uint8Array(source);
  if (ArrayBuffer.isView(source)) {
    return new Uint8Array(source.buffer, source.byteOffset, source.byteLength);
  }
  const str = String(source);
  if (typeof fetch === "function" && (str.startsWith("http://") || str.startsWith("https://") || str.startsWith("/"))) {
    const resp = await fetch(str);
    if (!resp.ok) throw new Error(`Failed to fetch Wasm binary (${resp.status}): ${str}`);
    return new Uint8Array(await resp.arrayBuffer());
  }
  const { readFile } = await import("node:fs/promises");
  const target = source instanceof URL ? source : str.startsWith("file://") ? new URL(str) : str;
  return new Uint8Array(await readFile(target));
}

/**
 * Convenience bootstrapper loading BOTH zero-import Blood v0.0.28 Wasm runtimes
 * (`blood_unity_engine.wasm` and `blood_gl.wasm`) into a ready-to-use runtime bundle.
 */
export async function createEngineRuntime({
  width = 640,
  height = 360,
  backend = "blood-software",
  skyBackdrop = true,
  unityWasmSource = new URL("../../teleion_blood_unity_engine/build/blood_unity_engine.wasm", import.meta.url),
  glWasmSource = new URL("../../blood_gl_webgl_runtime/build/blood_gl.wasm", import.meta.url),
} = {}) {
  const [unityBytes, glBytes] = await Promise.all([
    readBinarySource(unityWasmSource),
    readBinarySource(glWasmSource),
  ]);
  const [unityWasm, gl] = await Promise.all([
    UnityEngine.loadBloodUnityEngine(unityBytes),
    BloodGLRuntime.createBloodGLContext(glBytes, { width, height, backend, skyBackdrop }),
  ]);
  return {
    version: SDK_VERSION,
    unityWasm,
    gl,
    createScene: (name = "MainScene") => UnityEngine.SceneManager.createScene(unityWasm, name),
    loadScene: (jsonOrObj) => UnityEngine.SceneManager.loadScene(unityWasm, jsonOrObj),
    dispose() {
      gl.dispose();
    },
  };
}
