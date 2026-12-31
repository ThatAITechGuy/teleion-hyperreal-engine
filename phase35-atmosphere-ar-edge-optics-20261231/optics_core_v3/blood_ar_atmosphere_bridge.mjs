// Wave 35A — Environment-Neutral ESM Bridge for `blood_ar_atmosphere.wasm`
// Zero `node:*` imports (works identically in browsers, workers, and Node.js ESM).

export async function loadArAtmosphereWasm(wasmBytes) {
  const bytes = wasmBytes instanceof Uint8Array ? wasmBytes : new Uint8Array(wasmBytes);
  const mod = await WebAssembly.compile(bytes);
  const imports = WebAssembly.Module.imports(mod);
  if (imports.length !== 0) {
    throw new Error(`Expected 0 Wasm imports, got ${imports.length}`);
  }
  const exportsList = WebAssembly.Module.exports(mod).map((e) => e.name);
  const instance = await WebAssembly.instantiate(mod, {});
  const ex = instance.exports;
  const mem = ex.memory;
  if (!mem) throw new Error('Wasm module missing linear memory export');

  // Dedicated 1-page scratch for 64B EdgeGlareMetrics struct
  const metricsPtr = mem.grow(1) * 65536;
  let arenaBase = 0;
  let arenaCap = 0;

  function ensureArena(totalBytes) {
    if (totalBytes <= arenaCap && arenaBase > 0) return arenaBase;
    const pages = Math.ceil(totalBytes / 65536);
    arenaBase = mem.grow(pages) * 65536;
    arenaCap = pages * 65536;
    return arenaBase;
  }

  return {
    importsCount: imports.length,
    exportsList,
    exports: ex,

    measureEdgeGlare(rgba, width, height) {
      const byteLen = width * height * 4;
      const srcPtr = ensureArena(Math.ceil(byteLen / 64) * 64 * 2);
      new Uint8Array(mem.buffer, srcPtr, byteLen).set(rgba);
      const t0 = performance.now();
      const rc = ex.baa_measure_edge_glare(srcPtr, byteLen, width, height, metricsPtr);
      const elapsedMs = performance.now() - t0;
      if (rc !== 0) throw new Error(`baa_measure_edge_glare failed rc=${rc}`);
      const dv = new DataView(mem.buffer, metricsPtr, 64);
      return {
        edge_white_glare_ratio: dv.getFloat64(0, true),
        edge_luma_p99: dv.getFloat64(8, true),
        edge_luma_p95: dv.getFloat64(16, true),
        global_white_clip_ratio: dv.getFloat64(24, true),
        mean_luma: dv.getFloat64(32, true),
        mean_edge_luma: dv.getFloat64(40, true),
        edge_pixel_count: Number(dv.getBigUint64(48, true)),
        glare_pixel_count: Number(dv.getBigUint64(56, true)),
        elapsed_ms: Number(elapsedMs.toFixed(2)),
      };
    },

    applyApR17Optics(rgba, width, height, {
      fogStrength = 0.14,
      featherStrength = 0.85,
      knee = 0.72,
      ceiling = 0.865,
      halationStrength = 0.18,
      oklabCap = 0.140,
    } = {}) {
      const byteLen = width * height * 4;
      const stride = Math.ceil(byteLen / 64) * 64;
      const base = ensureArena(stride * 2);
      const srcPtr = base;
      const dstPtr = base + stride;
      new Uint8Array(mem.buffer, srcPtr, byteLen).set(rgba);
      const t0 = performance.now();
      const rc = ex.baa_apply_ap_r17_optics(
        srcPtr,
        byteLen,
        dstPtr,
        byteLen,
        width,
        height,
        fogStrength,
        featherStrength,
        knee,
        ceiling,
        halationStrength,
        oklabCap
      );
      const elapsedMs = performance.now() - t0;
      if (rc !== 0) throw new Error(`baa_apply_ap_r17_optics failed rc=${rc}`);
      const outRgba = new Uint8Array(mem.buffer, dstPtr, byteLen).slice();
      return { rgba: outRgba, elapsed_ms: Number(elapsedMs.toFixed(2)) };
    },
  };
}
