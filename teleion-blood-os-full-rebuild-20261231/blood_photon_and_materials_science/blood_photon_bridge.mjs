// Wave 31B — Clean-Room Environment-Neutral ESM Bridge for `blood_photon_materials.wasm`
// Zero `node:*` imports (works identically in browsers, workers, and Node.js ESM).

export const CONDUCTOR_METALS = Object.freeze({
  GOLD_24K: 0,
  COPPER: 1,
  TITANIUM: 2,
  SILVER: 3,
  HEAT_BLUED_STEEL: 4,
});

export const SELLMEIER_DIELECTRICS = Object.freeze({
  BK7_CROWN_GLASS: 0,
  OPTICAL_QUARTZ: 1,
  SYNTHETIC_RUBY: 2,
  CVD_DIAMOND: 3,
});

/**
 * Instantiate compiled zero-import `blood_photon_materials.wasm` and expose typed
 * Materials Science + 100% Pure-Blood Multi-Bounce Spectral Path Tracer methods.
 */
export async function loadPhotonMaterialsWasm(wasmBytes) {
  const bytes = wasmBytes instanceof Uint8Array ? wasmBytes : new Uint8Array(wasmBytes);
  const mod = await WebAssembly.compile(bytes);
  const imports = WebAssembly.Module.imports(mod);
  if (imports.length !== 0) {
    throw new Error(`Expected 0 Wasm imports, found ${imports.length}`);
  }
  const exportsList = WebAssembly.Module.exports(mod).map((e) => e.name);
  const instance = await WebAssembly.instantiate(mod, {});
  const ex = instance.exports;
  const mem = ex.memory;
  if (!mem) {
    throw new Error('Wasm module does not export linear memory');
  }

  // Reserve a dedicated 1-page (64 KiB) scratch arena at the top of initial linear memory
  const scratchBase = mem.grow(1) * 65536;
  // Separate persistent framebuffer arena grown on demand for pathtrace renders
  let fbBase = 0;
  let fbCapBytes = 0;

  function ensureFramebuffer(byteLen) {
    if (byteLen <= fbCapBytes && fbBase > 0) return fbBase;
    const pages = Math.ceil(byteLen / 65536);
    fbBase = mem.grow(pages) * 65536;
    fbCapBytes = pages * 65536;
    return fbBase;
  }

  return {
    importsCount: imports.length,
    exportsList,
    exports: ex,

    evalConductor(metalId, wlNm, cosTheta, baseAlpha = 0.16, slopeVar = 0.01) {
      const ptr = scratchBase; // 8-byte aligned, 48 bytes (6 x f64)
      const rc = ex.bpm_eval_conductor(metalId, wlNm, cosTheta, baseAlpha, slopeVar, ptr);
      if (rc !== 0) throw new Error(`bpm_eval_conductor failed rc=${rc}`);
      const dv = new Float64Array(mem.buffer, ptr, 6);
      return {
        fresnel: dv[0],
        ior_n: dv[1],
        extinction_k: dv[2],
        ggx_d: dv[3],
        smith_g2: dv[4],
        leadr_alpha: dv[5],
      };
    },

    evalThinFilm(cosTheta, wlNm, dNm, nFilm, subN, subK) {
      return ex.bpm_eval_thin_film(cosTheta, wlNm, dNm, nFilm, subN, subK);
    },

    evalSellmeier(matId, wlNm) {
      return ex.bpm_eval_sellmeier(matId, wlNm);
    },

    evalCIE1931(wlNm) {
      const ptr = scratchBase + 64; // 8-byte aligned, 24 bytes (3 x f64)
      const rc = ex.bpm_eval_cie1931(wlNm, ptr, 3);
      if (rc !== 0) throw new Error(`bpm_eval_cie1931 failed rc=${rc}`);
      const dv = new Float64Array(mem.buffer, ptr, 3);
      return { x: dv[0], y: dv[1], z: dv[2] };
    },

    xyzToSrgbOklab(x, y, z, oklabCap = 0.145) {
      const packed = ex.bpm_xyz_to_srgb_oklab(x, y, z, oklabCap) >>> 0;
      return {
        r: packed & 255,
        g: (packed >>> 8) & 255,
        b: (packed >>> 16) & 255,
        a: (packed >>> 24) & 255,
      };
    },

    renderSpectralPathtrace(width, height, passesPerWl = 6, oklabCap = 0.132, denoiseSigma = 6.5) {
      const byteLen = width * height * 4;
      const alignedStride = Math.ceil(byteLen / 64) * 64;
      const base = ensureFramebuffer(alignedStride * 2);
      const rawPtr = base;
      const outPtr = base + alignedStride;
      const t0 = performance.now();
      const rc = ex.bpm_render_pathtrace(rawPtr, byteLen, width, height, passesPerWl, oklabCap);
      if (rc !== 0) throw new Error(`bpm_render_pathtrace failed rc=${rc}`);
      let finalPtr = rawPtr;
      if (denoiseSigma > 0 && typeof ex.bpm_bilateral_denoise === 'function') {
        const drc = ex.bpm_bilateral_denoise(rawPtr, byteLen, outPtr, byteLen, width, height, denoiseSigma);
        if (drc !== 0) throw new Error(`bpm_bilateral_denoise failed rc=${drc}`);
        finalPtr = outPtr;
      }
      const elapsedMs = performance.now() - t0;
      const rgba = new Uint8Array(mem.buffer, finalPtr, byteLen).slice();
      return { width, height, passesPerWl, spp: passesPerWl * 8, elapsedMs, rgba };
    },
  };
}
