/**
 * Wave 34B — Zero-Import Blood v0.0.28 Profiler, Image CV & Geometry Engine ESM Bridge
 * Wraps `build/blood_profiler_cv_geometry.wasm` (19 `bpcg_*` C-ABI exports, 0 Wasm imports).
 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

export const DEFAULT_WASM_PATH = path.join(__dirname, 'build', 'blood_profiler_cv_geometry.wasm');

export const PROF_CAT = Object.freeze({
  ROOT_FRAME: 0,
  CV_CANNY: 1,
  CV_CLAHE: 2,
  CV_FFT_SLOPE: 3,
  CV_SSIM_PSNR: 4,
  CV_OPTICAL_FLOW: 5,
  BVH_BUILD_SAH: 6,
  BVH_RAYCAST: 7,
  SDF_CSG_EVAL: 8,
  MESH_UV_QUALITY: 9,
});

export const SDF_OP = Object.freeze({
  UNION: 0,
  INTERSECTION: 1,
  SUBTRACTION: 2,
  SMOOTH_MIN: 3,
});

export const SDF_SHAPE = Object.freeze({
  SPHERE: 0,
  TORUS: 1,
});

export const UV_MODE = Object.freeze({
  TRIPLANAR: 0,
  SPHERICAL: 1,
});

export async function loadBloodProfilerCvGeometry(wasmPath = DEFAULT_WASM_PATH) {
  const bytes = fs.readFileSync(wasmPath);
  const mod = await WebAssembly.compile(bytes);
  const imports = WebAssembly.Module.imports(mod);
  if (imports.length !== 0) {
    throw new Error(`Expected 0 WebAssembly imports, got ${imports.length}: ${JSON.stringify(imports)}`);
  }
  const instance = await WebAssembly.instantiate(mod, {});
  const ex = instance.exports;
  if (typeof ex.__wasm_call_ctors === 'function') {
    ex.__wasm_call_ctors();
  }
  const exportNames = WebAssembly.Module.exports(mod).map((e) => e.name);
  const domainExports = exportNames.filter((n) => n.startsWith('bpcg_')).sort();

  function alloc(byteLength, align = 8) {
    const ptr = ex.blood_alloc(byteLength, align);
    if (!ptr) throw new Error(`blood_alloc(${byteLength}, ${align}) failed`);
    return ptr;
  }

  function free(ptr, byteLength, align = 8) {
    if (ptr) ex.blood_free(ptr, byteLength, align);
  }

  function memBuf() {
    return ex.memory.buffer;
  }

  function copyU8In(arr) {
    const ptr = alloc(arr.byteLength, 1);
    new Uint8Array(memBuf(), ptr, arr.length).set(arr);
    return ptr;
  }

  function copyF64In(arr) {
    const f64 = arr instanceof Float64Array ? arr : Float64Array.from(arr);
    const ptr = alloc(f64.byteLength, 8);
    new Float64Array(memBuf(), ptr, f64.length).set(f64);
    return { ptr, len: f64.length, bytes: f64.byteLength };
  }

  // ---------------- Image CV Wrappers ----------------

  function dhash64(rgba, w, h) {
    const ptr = copyU8In(rgba);
    try {
      return BigInt.asUintN(64, ex.bpcg_cv_dhash64(ptr, rgba.length, w, h));
    } finally {
      free(ptr, rgba.byteLength, 1);
    }
  }

  function hamming64(a, b) {
    return ex.bpcg_cv_hamming64(BigInt.asUintN(64, a), BigInt.asUintN(64, b));
  }

  function ssimPsnr(rgbaA, rgbaB, w, h) {
    const pA = copyU8In(rgbaA);
    const pB = copyU8In(rgbaB);
    const pOut = alloc(32, 8);
    try {
      const rc = ex.bpcg_cv_ssim_psnr(pA, rgbaA.length, pB, rgbaB.length, w, h, pOut);
      if (rc !== 0) throw new Error(`bpcg_cv_ssim_psnr failed: ${rc}`);
      const dv = new DataView(memBuf(), pOut, 32);
      return {
        ssim: dv.getFloat64(0, true),
        psnr_db: dv.getFloat64(8, true),
        mse: dv.getFloat64(16, true),
        mae: dv.getFloat64(24, true),
      };
    } finally {
      free(pOut, 32, 8);
      free(pB, rgbaB.byteLength, 1);
      free(pA, rgbaA.byteLength, 1);
    }
  }

  function canny(rgba, w, h, lowT = 25.0, highT = 75.0) {
    const nPx = w * h;
    const pIn = copyU8In(rgba);
    const pScratch = alloc(nPx * 3 * 8, 8);
    const pOut = alloc(nPx, 1);
    try {
      const strongCount = ex.bpcg_cv_canny(pIn, rgba.length, w, h, lowT, highT, pScratch, nPx * 3, pOut, nPx);
      if (strongCount < 0) throw new Error(`bpcg_cv_canny failed: ${strongCount}`);
      const edges = new Uint8Array(nPx);
      edges.set(new Uint8Array(memBuf(), pOut, nPx));
      return { strongCount, edgeDensity: strongCount / nPx, edges };
    } finally {
      free(pOut, nPx, 1);
      free(pScratch, nPx * 3 * 8, 8);
      free(pIn, rgba.byteLength, 1);
    }
  }

  function clahe(rgba, w, h, gridX = 4, gridY = 4, clipLimit = 2.5) {
    const histLen = gridX * gridY * 256;
    const pIn = copyU8In(rgba);
    const pHist = alloc(histLen * 4, 4);
    const pOut = alloc(rgba.byteLength, 1);
    try {
      const rc = ex.bpcg_cv_clahe(pIn, rgba.length, w, h, gridX, gridY, clipLimit, pHist, histLen, pOut, rgba.length);
      if (rc !== 0) throw new Error(`bpcg_cv_clahe failed: ${rc}`);
      const out = new Uint8Array(rgba.length);
      out.set(new Uint8Array(memBuf(), pOut, rgba.length));
      return out;
    } finally {
      free(pOut, rgba.byteLength, 1);
      free(pHist, histLen * 4, 4);
      free(pIn, rgba.byteLength, 1);
    }
  }

  function opticalFlow(rgbaA, rgbaB, w, h, blockSz = 8, maxDisp = 4) {
    const pA = copyU8In(rgbaA);
    const pB = copyU8In(rgbaB);
    const pOut = alloc(4 * 8, 8);
    try {
      const blocks = ex.bpcg_cv_optical_flow(pA, rgbaA.length, pB, rgbaB.length, w, h, blockSz, maxDisp, pOut, 4);
      if (blocks < 0) throw new Error(`bpcg_cv_optical_flow failed: ${blocks}`);
      const dv = new DataView(memBuf(), pOut, 32);
      return {
        blocks,
        mean_dx: dv.getFloat64(0, true),
        mean_dy: dv.getFloat64(8, true),
        mean_mag: dv.getFloat64(16, true),
        block_count: dv.getFloat64(24, true),
      };
    } finally {
      free(pOut, 32, 8);
      free(pB, rgbaB.byteLength, 1);
      free(pA, rgbaA.byteLength, 1);
    }
  }

  function fftSpectralSlope(rgba, w, h, nFft = 128) {
    const n2 = nFft * nFft;
    const pIn = copyU8In(rgba);
    const pRe = alloc(n2 * 8, 8);
    const pIm = alloc(n2 * 8, 8);
    const pOut = alloc(32, 8);
    try {
      const rc = ex.bpcg_cv_fft_spectral_slope(pIn, rgba.length, w, h, nFft, pRe, n2, pIm, n2, pOut);
      if (rc !== 0) throw new Error(`bpcg_cv_fft_spectral_slope failed: ${rc}`);
      const dv = new DataView(memBuf(), pOut, 32);
      return {
        beta: dv.getFloat64(0, true),
        r_squared: dv.getFloat64(8, true),
        dc_power: dv.getFloat64(16, true),
        high_freq_ratio: dv.getFloat64(24, true),
      };
    } finally {
      free(pOut, 32, 8);
      free(pIm, n2 * 8, 8);
      free(pRe, n2 * 8, 8);
      free(pIn, rgba.byteLength, 1);
    }
  }

  // ---------------- Geometry BVH / Raycast / SDF / UV Wrappers ----------------

  function createBvhScene(trisF64) {
    const tris = trisF64 instanceof Float64Array ? trisF64 : Float64Array.from(trisF64);
    const nTris = Math.floor(tris.length / 9);
    const maxNodes = Math.max(16, nTris * 2 + 4);

    const pTris = alloc(tris.byteLength, 8);
    new Float64Array(memBuf(), pTris, tris.length).set(tris);
    const pIdx = alloc(nTris * 4, 4);
    const pNodes = alloc(maxNodes * 8 * 8, 8);
    const pHit = alloc(48, 8);

    const nodeCount = ex.bpcg_bvh_build_sah(pTris, tris.length, nTris, pIdx, nTris, pNodes, maxNodes * 8, maxNodes);
    if (nodeCount <= 0) {
      free(pHit, 48, 8);
      free(pNodes, maxNodes * 8 * 8, 8);
      free(pIdx, nTris * 4, 4);
      free(pTris, tris.byteLength, 8);
      throw new Error(`bpcg_bvh_build_sah failed: ${nodeCount}`);
    }

    function readHit() {
      const dv = new DataView(memBuf(), pHit, 48);
      return {
        hit_tri: dv.getInt32(0, true),
        nodes_visited: dv.getInt32(4, true),
        tris_tested: dv.getInt32(8, true),
        t: dv.getFloat64(16, true),
        u: dv.getFloat64(24, true),
        v: dv.getFloat64(32, true),
        dist: dv.getFloat64(40, true),
      };
    }

    return {
      nTris,
      nodeCount,
      raycastBvh(ox, oy, oz, dx, dy, dz) {
        const hit = ex.bpcg_bvh_raycast(pTris, tris.length, pIdx, nTris, pNodes, nodeCount * 8, ox, oy, oz, dx, dy, dz, pHit);
        return { hit: hit === 1, ...readHit() };
      },
      raycastBruteForce(ox, oy, oz, dx, dy, dz) {
        const hit = ex.bpcg_bruteforce_raycast(pTris, tris.length, nTris, ox, oy, oz, dx, dy, dz, pHit);
        return { hit: hit === 1, ...readHit() };
      },
      dispose() {
        free(pHit, 48, 8);
        free(pNodes, maxNodes * 8 * 8, 8);
        free(pIdx, nTris * 4, 4);
        free(pTris, tris.byteLength, 8);
      },
    };
  }

  function sdfCsgEval(px, py, pz, op = SDF_OP.UNION, shiftX = 0.6, smoothK = 0.25, shapeB = SDF_SHAPE.SPHERE) {
    return ex.bpcg_sdf_csg_eval(px, py, pz, op, shiftX, smoothK, shapeB);
  }

  function meshUvAndQuality(trisF64, uvMode = UV_MODE.TRIPLANAR, uvScale = 1.0) {
    const { ptr: pTris, len: tLen, bytes: tBytes } = copyF64In(trisF64);
    const nTris = Math.floor(tLen / 9);
    const uvLen = nTris * 6;
    const pUvs = alloc(uvLen * 8, 8);
    const pQual = alloc(48, 8);
    try {
      const rc = ex.bpcg_mesh_uv_and_quality(pTris, tLen, nTris, uvMode, uvScale, pUvs, uvLen, pQual);
      if (rc !== 0) throw new Error(`bpcg_mesh_uv_and_quality failed: ${rc}`);
      const uvs = new Float64Array(uvLen);
      uvs.set(new Float64Array(memBuf(), pUvs, uvLen));
      const dv = new DataView(memBuf(), pQual, 48);
      return {
        uvs,
        quality: {
          surface_area: dv.getFloat64(0, true),
          min_angle_deg: dv.getFloat64(8, true),
          max_aspect_ratio: dv.getFloat64(16, true),
          bbox_diag: dv.getFloat64(24, true),
          valid_tris: Number(dv.getBigInt64(32, true)),
          degenerate_tris: Number(dv.getBigInt64(40, true)),
        },
      };
    } finally {
      free(pQual, 48, 8);
      free(pUvs, uvLen * 8, 8);
      free(pTris, tBytes, 8);
    }
  }

  // ---------------- Pure-Blood Profiler Session ----------------

  function createProfilerSession(capacity = 512, maxDepth = 32) {
    const pState = alloc(8 * 8, 8);
    const pSpans = alloc(capacity * 4 * 8, 8);
    const pStack = alloc(maxDepth * 8, 8);
    const rc = ex.bpcg_prof_init(pState, 8, capacity);
    if (rc !== 0) throw new Error(`bpcg_prof_init failed: ${rc}`);

    function getState() {
      const u64 = new BigUint64Array(memBuf(), pState, 8);
      return {
        count: Number(u64[0]),
        capacity: Number(u64[1]),
        active_depth: Number(u64[2]),
        cur_mem_bytes: Number(u64[3]),
        peak_mem_bytes: Number(u64[4]),
        dropped_spans: Number(u64[5]),
        total_allocs: Number(u64[6]),
        total_frees: Number(u64[7]),
      };
    }

    return {
      beginSpan(catId, tsNs = process.hrtime.bigint()) {
        const slot = ex.bpcg_prof_begin_span(pState, 8, pSpans, capacity * 4, pStack, maxDepth, catId, BigInt(tsNs));
        if (slot < 0) throw new Error(`bpcg_prof_begin_span failed: ${slot}`);
        return slot;
      },
      endSpan(tsNs = process.hrtime.bigint()) {
        const dur = ex.bpcg_prof_end_span(pState, 8, pSpans, capacity * 4, pStack, maxDepth, BigInt(tsNs));
        if (dur < 0n) throw new Error(`bpcg_prof_end_span failed: ${dur}`);
        return Number(dur);
      },
      recordMem(deltaBytes) {
        return Number(ex.bpcg_prof_record_mem(pState, 8, BigInt(deltaBytes)));
      },
      getState,
      quantiles(catFilter = -1) {
        const st = getState();
        const cnt = Math.min(st.count, capacity);
        const pScratch = alloc(Math.max(1, cnt) * 8, 8);
        const pStats = alloc(64, 8);
        try {
          const m = ex.bpcg_prof_quantiles(pSpans, capacity * 4, cnt, catFilter, pScratch, Math.max(1, cnt), pStats);
          if (m < 0) throw new Error(`bpcg_prof_quantiles failed: ${m}`);
          const dv = new DataView(memBuf(), pStats, 64);
          return {
            sample_count: Number(dv.getBigInt64(0, true)),
            min_ns: Number(dv.getBigUint64(8, true)),
            mean_ns: Number(dv.getBigUint64(16, true)),
            p50_ns: Number(dv.getBigUint64(24, true)),
            p95_ns: Number(dv.getBigUint64(32, true)),
            p99_ns: Number(dv.getBigUint64(40, true)),
            p999_ns: Number(dv.getBigUint64(48, true)),
            max_ns: Number(dv.getBigUint64(56, true)),
          };
        } finally {
          free(pStats, 64, 8);
          free(pScratch, Math.max(1, cnt) * 8, 8);
        }
      },
      exportChromeTrace(bufSize = 131072) {
        const st = getState();
        const cnt = Math.min(st.count, capacity);
        const pOut = alloc(bufSize, 1);
        try {
          const n = ex.bpcg_prof_export_chrome_trace(pSpans, capacity * 4, cnt, pOut, bufSize);
          if (n < 0) throw new Error(`bpcg_prof_export_chrome_trace failed: ${n}`);
          return Buffer.from(new Uint8Array(memBuf(), pOut, n)).toString('utf8');
        } finally {
          free(pOut, bufSize, 1);
        }
      },
      exportFlamegraph(bufSize = 65536) {
        const st = getState();
        const cnt = Math.min(st.count, capacity);
        const pOut = alloc(bufSize, 1);
        try {
          const n = ex.bpcg_prof_export_flamegraph(pSpans, capacity * 4, cnt, pOut, bufSize);
          if (n < 0) throw new Error(`bpcg_prof_export_flamegraph failed: ${n}`);
          return Buffer.from(new Uint8Array(memBuf(), pOut, n)).toString('utf8');
        } finally {
          free(pOut, bufSize, 1);
        }
      },
      dispose() {
        free(pStack, maxDepth * 8, 8);
        free(pSpans, capacity * 4 * 8, 8);
        free(pState, 8 * 8, 8);
      },
    };
  }

  return {
    wasmPath,
    wasmBytes: bytes.length,
    importCount: imports.length,
    exportCount: exportNames.length,
    domainExportCount: domainExports.length,
    domainExports,
    exports: ex,
    dhash64,
    hamming64,
    ssimPsnr,
    canny,
    clahe,
    opticalFlow,
    fftSpectralSlope,
    createBvhScene,
    sdfCsgEval,
    meshUvAndQuality,
    createProfilerSession,
  };
}
