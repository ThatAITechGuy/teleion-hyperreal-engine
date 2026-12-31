/**
 * Wave 31C — Dual Browser+Node ESM Bridge for `build/blood_polygon_pixel.wasm` (zero-import Blood v0.0.28).
 */

export const REQUIRED_EXPORTS = Object.freeze([
  "bpp_build_control_cage",
  "bpp_catmull_clark_subdivide",
  "bpp_audit_and_triangulate",
  "bpp_sdf_polygonize",
  "bpp_guard_pixel_metrics",
  "bpp_resample_lanczos3",
  "bpp_edge_preserving_denoise",
  "bpp_kodak2383_grade",
]);

async function resolveWasmBytes(source) {
  if (source instanceof Uint8Array) return source;
  if (source instanceof ArrayBuffer) return new Uint8Array(source);
  if (ArrayBuffer.isView(source)) return new Uint8Array(source.buffer, source.byteOffset, source.byteLength);
  const str = String(source);
  const isBrowser = typeof window !== "undefined" && typeof document !== "undefined";
  if (typeof fetch === "function" && (str.startsWith("http://") || str.startsWith("https://") || (isBrowser && str.startsWith("/")))) {
    const r = await fetch(str);
    if (!r.ok) throw new Error(`HTTP ${r.status} fetching ${str}`);
    return new Uint8Array(await r.arrayBuffer());
  }
  const { readFile } = await import("node:fs/promises");
  return new Uint8Array(await readFile(source instanceof URL ? source : str));
}

function nextPow2(n) {
  let p = 64;
  while (p < n) p *= 2;
  return p;
}

export async function loadBloodPolygonPixel(source = new URL("./build/blood_polygon_pixel.wasm", import.meta.url)) {
  const bytes = await resolveWasmBytes(source);
  const mod = await WebAssembly.compile(bytes);
  const imports = WebAssembly.Module.imports(mod);
  if (imports.length !== 0) {
    throw new Error(`Expected zero-import Blood Wasm, found ${imports.length} imports`);
  }
  const inst = await WebAssembly.instantiate(mod, {});
  const ex = inst.exports;
  for (const name of REQUIRED_EXPORTS) {
    if (typeof ex[name] !== "function") throw new Error(`Missing export: ${name}`);
  }

  function alloc(byteLen, align = 16) {
    const ptr = ex.blood_alloc(byteLen, align) >>> 0;
    if (!ptr) throw new Error(`blood_alloc(${byteLen}) failed`);
    return ptr;
  }
  function free(ptr, byteLen) {
    if (ptr) ex.blood_free(ptr >>> 0, byteLen);
  }
  function f64(ptr, len) { return new Float64Array(ex.memory.buffer, ptr, len); }
  function i32(ptr, len) { return new Int32Array(ex.memory.buffer, ptr, len); }
  function u8(ptr, len) { return new Uint8Array(ex.memory.buffer, ptr, len); }
  function dv() { return new DataView(ex.memory.buffer); }

  function buildControlCage(preset = 0) {
    const maxV = 64;
    const maxQ = 64;
    const vPtr = alloc(maxV * 3 * 8);
    const qPtr = alloc(maxQ * 4 * 4);
    const cPtr = alloc(8);
    try {
      const rc = ex.bpp_build_control_cage(preset | 0, vPtr, maxV * 3, qPtr, maxQ * 4, cPtr, 2);
      if (rc !== 0) throw new Error(`bpp_build_control_cage failed (${rc})`);
      const cnt = i32(cPtr, 2);
      const vCnt = cnt[0];
      const qCnt = cnt[1];
      return {
        vCnt,
        qCnt,
        verts: new Float64Array(f64(vPtr, vCnt * 3)),
        quads: new Int32Array(i32(qPtr, qCnt * 4)),
      };
    } finally {
      free(vPtr, maxV * 3 * 8);
      free(qPtr, maxQ * 4 * 4);
      free(cPtr, 8);
    }
  }

  function subdivideOnce(mesh, creaseYThresh = -999.0) {
    const { vCnt, qCnt, verts, quads } = mesh;
    const maxE = qCnt * 4;
    const htCap = nextPow2(maxE * 2);
    const scratchLen = htCap + maxE * 6 + qCnt * 4 + vCnt * 4 + 64;
    const outMaxV = vCnt + qCnt + maxE;
    const outMaxQ = qCnt * 4;

    const inVPtr = alloc(vCnt * 3 * 8);
    const inQPtr = alloc(qCnt * 4 * 4);
    const scPtr = alloc(scratchLen * 4);
    const outVPtr = alloc(outMaxV * 3 * 8);
    const outQPtr = alloc(outMaxQ * 4 * 4);
    const cPtr = alloc(8);
    try {
      f64(inVPtr, vCnt * 3).set(verts);
      i32(inQPtr, qCnt * 4).set(quads);
      const rc = ex.bpp_catmull_clark_subdivide(
        inVPtr, vCnt * 3,
        inQPtr, qCnt * 4,
        vCnt, qCnt, creaseYThresh,
        scPtr, scratchLen,
        outVPtr, outMaxV * 3,
        outQPtr, outMaxQ * 4,
        cPtr, 2
      );
      if (rc !== 0) throw new Error(`bpp_catmull_clark_subdivide failed (${rc})`);
      const cnt = i32(cPtr, 2);
      return {
        vCnt: cnt[0],
        qCnt: cnt[1],
        verts: new Float64Array(f64(outVPtr, cnt[0] * 3)),
        quads: new Int32Array(i32(outQPtr, cnt[1] * 4)),
      };
    } finally {
      free(inVPtr, vCnt * 3 * 8);
      free(inQPtr, qCnt * 4 * 4);
      free(scPtr, scratchLen * 4);
      free(outVPtr, outMaxV * 3 * 8);
      free(outQPtr, outMaxQ * 4 * 4);
      free(cPtr, 8);
    }
  }

  function auditAndTriangulate(mesh) {
    const { vCnt, qCnt, verts, quads } = mesh;
    const maxE = qCnt * 4;
    const htCap = nextPow2(maxE * 2);
    const scratchLen = htCap + maxE * 6 + 64;

    const vPtr = alloc(vCnt * 3 * 8);
    const qPtr = alloc(qCnt * 4 * 4);
    const scPtr = alloc(scratchLen * 4);
    const nPtr = alloc(vCnt * 3 * 8);
    const tPtr = alloc(qCnt * 6 * 4);
    const stPtr = alloc(64);
    try {
      f64(vPtr, vCnt * 3).set(verts);
      i32(qPtr, qCnt * 4).set(quads);
      const rc = ex.bpp_audit_and_triangulate(
        vPtr, vCnt * 3,
        qPtr, qCnt * 4,
        vCnt, qCnt,
        scPtr, scratchLen,
        nPtr, vCnt * 3,
        tPtr, qCnt * 6,
        stPtr
      );
      if (rc !== 0) throw new Error(`bpp_audit_and_triangulate failed (${rc})`);
      const view = dv();
      const stats = {
        vert_count: view.getInt32(stPtr + 0, true),
        face_count: view.getInt32(stPtr + 4, true),
        edge_count: view.getInt32(stPtr + 8, true),
        euler_chi: view.getInt32(stPtr + 12, true),
        naked_edges: view.getInt32(stPtr + 16, true),
        non_manifold_edges: view.getInt32(stPtr + 20, true),
        signed_volume: view.getFloat64(stPtr + 24, true),
        surface_area: view.getFloat64(stPtr + 32, true),
        min_y: view.getFloat64(stPtr + 40, true),
        max_y: view.getFloat64(stPtr + 48, true),
        max_norm_err: view.getFloat64(stPtr + 56, true),
      };
      return {
        ...mesh,
        normals: new Float64Array(f64(nPtr, vCnt * 3)),
        tris: new Int32Array(i32(tPtr, qCnt * 6)),
        stats,
      };
    } finally {
      free(vPtr, vCnt * 3 * 8);
      free(qPtr, qCnt * 4 * 4);
      free(scPtr, scratchLen * 4);
      free(nPtr, vCnt * 3 * 8);
      free(tPtr, qCnt * 6 * 4);
      free(stPtr, 64);
    }
  }

  function subdivideCatmullClark(mesh, levels = 2, creaseYThresh = -999.0) {
    let cur = mesh;
    for (let i = 0; i < levels; i++) {
      cur = subdivideOnce(cur, creaseYThresh);
    }
    return auditAndTriangulate(cur);
  }

  function polygonizeSdf(sdfId = 0, gridN = 18, bound = 1.8, subdivideLevels = 0) {
    const np1 = gridN + 1;
    const gTot = np1 * np1 * np1;
    const cTot = gridN * gridN * gridN;
    const maxV = Math.min(cTot, 24000);
    const maxQ = Math.min(cTot * 3, 48000);

    const gPtr = alloc(gTot * 8);
    const cvPtr = alloc(cTot * 4);
    const vPtr = alloc(maxV * 3 * 8);
    const qPtr = alloc(maxQ * 4 * 4);
    const cPtr = alloc(8);
    try {
      const rc = ex.bpp_sdf_polygonize(
        sdfId | 0, gridN | 0, bound,
        gPtr, gTot,
        cvPtr, cTot,
        vPtr, maxV * 3,
        qPtr, maxQ * 4,
        cPtr, 2
      );
      if (rc !== 0) throw new Error(`bpp_sdf_polygonize failed (${rc})`);
      const cnt = i32(cPtr, 2);
      let mesh = {
        vCnt: cnt[0],
        qCnt: cnt[1],
        verts: new Float64Array(f64(vPtr, cnt[0] * 3)),
        quads: new Int32Array(i32(qPtr, cnt[1] * 4)),
      };
      if (subdivideLevels > 0) {
        return subdivideCatmullClark(mesh, subdivideLevels, -999.0);
      }
      return auditAndTriangulate(mesh);
    } finally {
      free(gPtr, gTot * 8);
      free(cvPtr, cTot * 4);
      free(vPtr, maxV * 3 * 8);
      free(qPtr, maxQ * 4 * 4);
      free(cPtr, 8);
    }
  }

  function evalGuardPixelMetrics(rgbaBytes, w, h, iters = 1) {
    const n = w * h;
    const rgbaLen = n * 4;
    const scLen = n * 6;
    const rPtr = alloc(rgbaLen);
    const scPtr = alloc(scLen * 8);
    const outPtr = alloc(64);
    try {
      u8(rPtr, rgbaLen).set(rgbaBytes);
      const t0 = performance.now();
      for (let k = 0; k < iters; k++) {
        const rc = ex.bpp_guard_pixel_metrics(rPtr, rgbaLen, w | 0, h | 0, scPtr, scLen, outPtr);
        if (rc !== 0) throw new Error(`bpp_guard_pixel_metrics failed (${rc})`);
      }
      const elapsedMs = (performance.now() - t0) / iters;
      const view = dv();
      return {
        oklab_p50: view.getFloat64(outPtr + 0, true),
        oklab_p90: view.getFloat64(outPtr + 8, true),
        oklab_p99: view.getFloat64(outPtr + 16, true),
        shannon_entropy_bits: view.getFloat64(outPtr + 24, true),
        sobel_edge_density: view.getFloat64(outPtr + 32, true),
        flat_blocky_ratio_9x9: view.getFloat64(outPtr + 40, true),
        flat_blocky_ratio_16x16: view.getFloat64(outPtr + 48, true),
        orientation_entropy_bits: view.getFloat64(outPtr + 56, true),
        elapsed_ms: elapsedMs,
      };
    } finally {
      free(rPtr, rgbaLen);
      free(scPtr, scLen * 8);
      free(outPtr, 64);
    }
  }

  function resampleLanczos3(srcRgba, sw, sh, dw, dh) {
    const sLen = sw * sh * 4;
    const dLen = dw * dh * 4;
    const scLen = dw * sh * 3;
    const sPtr = alloc(sLen);
    const scPtr = alloc(scLen * 8);
    const dPtr = alloc(dLen);
    try {
      u8(sPtr, sLen).set(srcRgba);
      const rc = ex.bpp_resample_lanczos3(sPtr, sLen, sw | 0, sh | 0, scPtr, scLen, dPtr, dLen, dw | 0, dh | 0);
      if (rc !== 0) throw new Error(`bpp_resample_lanczos3 failed (${rc})`);
      return new Uint8Array(u8(dPtr, dLen));
    } finally {
      free(sPtr, sLen);
      free(scPtr, scLen * 8);
      free(dPtr, dLen);
    }
  }

  function edgePreservingDenoise(srcRgba, w, h, sigmaS = 1.4, sigmaR = 26.0) {
    const len = w * h * 4;
    const sPtr = alloc(len);
    const dPtr = alloc(len);
    try {
      u8(sPtr, len).set(srcRgba);
      const rc = ex.bpp_edge_preserving_denoise(sPtr, len, w | 0, h | 0, sigmaS, sigmaR, dPtr, len);
      if (rc !== 0) throw new Error(`bpp_edge_preserving_denoise failed (${rc})`);
      return new Uint8Array(u8(dPtr, len));
    } finally {
      free(sPtr, len);
      free(dPtr, len);
    }
  }

  function kodak2383Grade(srcRgba, w, h, contrast = 1.08, chromaCap = 0.142) {
    const len = w * h * 4;
    const sPtr = alloc(len);
    const dPtr = alloc(len);
    try {
      u8(sPtr, len).set(srcRgba);
      const rc = ex.bpp_kodak2383_grade(sPtr, len, w | 0, h | 0, contrast, chromaCap, dPtr, len);
      if (rc !== 0) throw new Error(`bpp_kodak2383_grade failed (${rc})`);
      return new Uint8Array(u8(dPtr, len));
    } finally {
      free(sPtr, len);
      free(dPtr, len);
    }
  }

  return {
    wasmBytes: bytes.byteLength,
    importCount: imports.length,
    exportNames: REQUIRED_EXPORTS.slice(),
    buildControlCage,
    subdivideOnce,
    subdivideCatmullClark,
    auditAndTriangulate,
    polygonizeSdf,
    evalGuardPixelMetrics,
    resampleLanczos3,
    edgePreservingDenoise,
    kodak2383Grade,
  };
}

/**
 * Serialize triangulated watertight mesh into a standard Binary .STL buffer (millimeter scale).
 */
export function exportBinarySTL(verts, tris, scaleMm = 20.0, headerText = "Teleion Blood Catmull-Clark/SDF Manifold STL") {
  const triCount = (tris.length / 3) | 0;
  const buf = new ArrayBuffer(84 + triCount * 50);
  const bytes = new Uint8Array(buf);
  for (let i = 0; i < Math.min(80, headerText.length); i++) bytes[i] = headerText.charCodeAt(i) & 0x7f;
  const dv = new DataView(buf);
  dv.setUint32(80, triCount, true);
  let off = 84;
  for (let t = 0; t < triCount; t++) {
    const ia = tris[t * 3 + 0] * 3;
    const ib = tris[t * 3 + 1] * 3;
    const ic = tris[t * 3 + 2] * 3;
    const ax = verts[ia] * scaleMm, ay = verts[ia + 1] * scaleMm, az = verts[ia + 2] * scaleMm;
    const bx = verts[ib] * scaleMm, by = verts[ib + 1] * scaleMm, bz = verts[ib + 2] * scaleMm;
    const cx = verts[ic] * scaleMm, cy = verts[ic + 1] * scaleMm, cz = verts[ic + 2] * scaleMm;
    const e1x = bx - ax, e1y = by - ay, e1z = bz - az;
    const e2x = cx - ax, e2y = cy - ay, e2z = cz - az;
    let nx = e1y * e2z - e1z * e2y;
    let ny = e1z * e2x - e1x * e2z;
    let nz = e1x * e2y - e1y * e2x;
    const nl = Math.hypot(nx, ny, nz) || 1;
    nx /= nl; ny /= nl; nz /= nl;
    dv.setFloat32(off + 0, nx, true);
    dv.setFloat32(off + 4, ny, true);
    dv.setFloat32(off + 8, nz, true);
    dv.setFloat32(off + 12, ax, true);
    dv.setFloat32(off + 16, ay, true);
    dv.setFloat32(off + 20, az, true);
    dv.setFloat32(off + 24, bx, true);
    dv.setFloat32(off + 28, by, true);
    dv.setFloat32(off + 32, bz, true);
    dv.setFloat32(off + 36, cx, true);
    dv.setFloat32(off + 40, cy, true);
    dv.setFloat32(off + 44, cz, true);
    dv.setUint16(off + 48, 0, true);
    off += 50;
  }
  return bytes;
}

/**
 * Serialize quad mesh with smooth vertex normals into Wavefront .OBJ text.
 */
export function exportWavefrontOBJ(verts, normals, quads, name = "blood_subd_mesh") {
  const lines = [`# Generated by Teleion blood_polygon_pixel.wasm (Blood v0.0.28)`, `o ${name}`];
  const vCnt = (verts.length / 3) | 0;
  for (let i = 0; i < vCnt; i++) {
    lines.push(`v ${verts[i * 3].toFixed(6)} ${verts[i * 3 + 1].toFixed(6)} ${verts[i * 3 + 2].toFixed(6)}`);
  }
  for (let i = 0; i < vCnt; i++) {
    lines.push(`vn ${normals[i * 3].toFixed(6)} ${normals[i * 3 + 1].toFixed(6)} ${normals[i * 3 + 2].toFixed(6)}`);
  }
  const qCnt = (quads.length / 4) | 0;
  for (let q = 0; q < qCnt; q++) {
    const a = quads[q * 4 + 0] + 1;
    const b = quads[q * 4 + 1] + 1;
    const c = quads[q * 4 + 2] + 1;
    const d = quads[q * 4 + 3] + 1;
    lines.push(`f ${a}//${a} ${b}//${b} ${c}//${c} ${d}//${d}`);
  }
  return lines.join("\n") + "\n";
}
