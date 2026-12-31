// Wave 35C — Environment-Neutral Zero-Import Wasm Bridge for `blood_optics_v2.wasm`
// Matches `build/blood_optics_v2.h` (C11 ABI) byte-for-byte.

export const EXPECTED_EXPORTS = Object.freeze([
  "bov2_apply_ar_edge_feather",
  "bov2_measure_edge_glare",
  "bov2_render_monolith_temple",
]);

export async function createBloodOpticsV2(wasmBytes) {
  const mod = await WebAssembly.compile(wasmBytes);
  const imports = WebAssembly.Module.imports(mod);
  if (imports.length !== 0) {
    throw new Error(`Expected 0 Wasm imports, got ${imports.length}`);
  }
  const inst = await WebAssembly.instantiate(mod, {});
  const ex = inst.exports;
  if (!(ex.memory instanceof WebAssembly.Memory)) throw new Error("Missing linear memory");
  if (typeof ex.blood_alloc !== "function" || typeof ex.blood_free !== "function") {
    throw new Error("Missing blood_alloc/blood_free exports");
  }
  for (const name of EXPECTED_EXPORTS) {
    if (typeof ex[name] !== "function") throw new Error(`Missing required export: ${name}`);
  }

  function alloc(byteSize, align = 8) {
    const sz = Math.max(1, byteSize | 0);
    const ptr = ex.blood_alloc(sz, align);
    if (!ptr) throw new Error(`blood_alloc(${sz}, ${align}) failed`);
    return { ptr, size: sz, align };
  }

  function freeAll(allocs) {
    for (let i = allocs.length - 1; i >= 0; i -= 1) {
      const a = allocs[i];
      if (a && a.ptr) ex.blood_free(a.ptr, a.size, a.align);
    }
  }

  function measureEdgeGlare(rgba, w, h) {
    const allocs = [];
    try {
      const src = alloc(rgba.length, 1); allocs.push(src);
      new Uint8Array(ex.memory.buffer, src.ptr, rgba.length).set(rgba);
      const out = alloc(7 * 8, 8); allocs.push(out);
      const rc = ex.bov2_measure_edge_glare(src.ptr, rgba.length, w | 0, h | 0, out.ptr, 7);
      if (rc !== 0) throw new Error(`bov2_measure_edge_glare failed: ${rc}`);
      const m = new Float64Array(ex.memory.buffer, out.ptr, 7);
      return {
        edge_white_glare_ratio: m[0],
        edge_luma_p99: m[1],
        edge_count: m[2],
        edge_white_count: m[3],
        global_white_clip_ratio: m[4],
        global_luma_p99: m[5],
        edge_hot_205_ratio: m[6],
      };
    } finally {
      freeAll(allocs);
    }
  }

  function applyArEdgeFeather(
    srcRgba,
    w,
    h,
    {
      arDamp = 0.85,
      featherStrength = 0.85,
      knee = 0.70,
      ceiling = 0.855,
      halation = 0.45,
      atmMist = 0.45,
    } = {}
  ) {
    const allocs = [];
    try {
      const src = alloc(srcRgba.length, 1); allocs.push(src);
      new Uint8Array(ex.memory.buffer, src.ptr, srcRgba.length).set(srcRgba);
      const dst = alloc(srcRgba.length, 1); allocs.push(dst);
      const n = ex.bov2_apply_ar_edge_feather(
        src.ptr,
        srcRgba.length,
        w | 0,
        h | 0,
        Number(arDamp),
        Number(featherStrength),
        Number(knee),
        Number(ceiling),
        Number(halation),
        Number(atmMist),
        dst.ptr,
        srcRgba.length
      );
      if (n !== srcRgba.length) throw new Error(`bov2_apply_ar_edge_feather failed: ${n}`);
      return new Uint8Array(ex.memory.buffer, dst.ptr, n).slice();
    } finally {
      freeAll(allocs);
    }
  }

  function renderMonolithTemple(w, h, { enableArOptics = 1, seed = 42 } = {}) {
    const allocs = [];
    try {
      const n = w * h * 4;
      const dst = alloc(n, 1); allocs.push(dst);
      const rc = ex.bov2_render_monolith_temple(w | 0, h | 0, enableArOptics ? 1 : 0, seed >>> 0, dst.ptr, n);
      if (rc !== n) throw new Error(`bov2_render_monolith_temple failed: ${rc}`);
      return new Uint8Array(ex.memory.buffer, dst.ptr, n).slice();
    } finally {
      freeAll(allocs);
    }
  }

  return {
    importsCount: imports.length,
    exportNames: Object.keys(ex).filter((k) => k.startsWith("bov2_")).sort(),
    measureEdgeGlare,
    applyArEdgeFeather,
    renderMonolithTemple,
  };
}
