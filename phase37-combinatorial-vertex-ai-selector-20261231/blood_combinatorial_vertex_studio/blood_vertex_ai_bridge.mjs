/**
 * Wave 37A — Dual Browser+Node ESM Bridge for `build/blood_vertex_ai_selector.wasm`
 * Zero-import Blood v0.0.28 Engine #20: Combinatorial Vertex Super-Graph + 2D Parametric
 * Blueprint SDF Encoder + 2-Layer MLP & Simulated-Annealing Selector + Watertight Thick Solid Stitcher.
 */

export const REQUIRED_EXPORTS = Object.freeze([
  "bvs_default_blueprint",
  "bvs_eval_blueprint_sdf_grid",
  "bvs_generate_supergraph",
  "bvs_run_ai_selector_and_mesh",
  "bvs_audit_manifold",
  "bvs_eval_mlp_single",
]);

export const BLUEPRINT_NAMES = Object.freeze([
  "D1 · Cantilevered Museum Pavilion",
  "D2 · Art-Deco Fluted Spire",
  "D3 · Biomorphic Ceramic Acoustic Shell",
  "D4 · Aerospace Faceted Nacelle",
]);

export const GRAMMAR_NAMES = Object.freeze([
  "0 · Architectural Monolith",
  "1 · Art-Deco Fluted",
  "2 · Biomorphic Ceramic",
  "3 · Aerospace Faceted",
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

export async function loadBloodVertexAi(source = new URL("./build/blood_vertex_ai_selector.wasm", import.meta.url)) {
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

  function packConfig(cfgPtr, cfg) {
    const view = dv();
    view.setInt32(cfgPtr + 0, (cfg.blueprintId ?? 0) | 0, true);
    view.setInt32(cfgPtr + 4, (cfg.styleGrammar ?? 0) | 0, true);
    view.setUint32(cfgPtr + 8, (cfg.seed ?? 42) >>> 0, true);
    view.setInt32(cfgPtr + 12, (cfg.candCount ?? 2560) | 0, true);
    view.setInt32(cfgPtr + 16, (cfg.annealSteps ?? 360) | 0, true);
    view.setInt32(cfgPtr + 20, (cfg.ringDivs ?? 28) | 0, true);
    view.setInt32(cfgPtr + 24, (cfg.heightDivs ?? 16) | 0, true);
    view.setInt32(cfgPtr + 28, 0, true);
    view.setFloat64(cfgPtr + 32, Number(cfg.threshold ?? 0.52), true);
    view.setFloat64(cfgPtr + 40, Number(cfg.wallThicknessMm ?? 42.0), true);
    view.setFloat64(cfgPtr + 48, Number(cfg.curvatureWeight ?? 0.35), true);
    view.setFloat64(cfgPtr + 56, Number(cfg.structWeight ?? 0.45), true);
  }

  function unpackMetrics(mPtr) {
    const view = dv();
    return {
      candidatesGenerated: view.getInt32(mPtr + 0, true),
      candidatesSelected: view.getInt32(mPtr + 4, true),
      outVerts: view.getInt32(mPtr + 8, true),
      outTris: view.getInt32(mPtr + 12, true),
      nakedEdges: view.getInt32(mPtr + 16, true),
      nonManifoldEdges: view.getInt32(mPtr + 20, true),
      blueprintSdfBefore: view.getFloat64(mPtr + 24, true),
      blueprintSdfAfter: view.getFloat64(mPtr + 32, true),
      structScoreBefore: view.getFloat64(mPtr + 40, true),
      structScoreAfter: view.getFloat64(mPtr + 48, true),
      volumeCm3: view.getFloat64(mPtr + 56, true),
      minThicknessMm: view.getFloat64(mPtr + 64, true),
      surfaceAreaCm2: view.getFloat64(mPtr + 72, true),
    };
  }

  function getDefaultBlueprint(blueprintId = 0) {
    const ptr = alloc(32 * 8);
    try {
      const rc = ex.bvs_default_blueprint(blueprintId | 0, ptr, 32);
      if (rc !== 0) throw new Error(`bvs_default_blueprint failed (${rc})`);
      return new Float64Array(f64(ptr, 32));
    } finally {
      free(ptr, 32 * 8);
    }
  }

  function evalBlueprintSdfGrid(ctrlPts, gridW = 96, gridH = 96) {
    const cPtr = alloc(32 * 8);
    const outPtr = alloc(gridW * gridH * 8);
    try {
      f64(cPtr, 32).set(ctrlPts);
      const rc = ex.bvs_eval_blueprint_sdf_grid(cPtr, 32, gridW | 0, gridH | 0, outPtr, gridW * gridH);
      if (rc !== 0) throw new Error(`bvs_eval_blueprint_sdf_grid failed (${rc})`);
      return new Float64Array(f64(outPtr, gridW * gridH));
    } finally {
      free(cPtr, 32 * 8);
      free(outPtr, gridW * gridH * 8);
    }
  }

  function evalMlpSingle(feats, styleGrammar = 0) {
    return ex.bvs_eval_mlp_single(
      feats[0], feats[1], feats[2], feats[3],
      feats[4], feats[5], feats[6], feats[7],
      styleGrammar | 0
    );
  }

  function runCombinatorialPipeline(cfg = {}, ctrlPtsIn = null) {
    const ctrlPts = ctrlPtsIn ? new Float64Array(ctrlPtsIn) : getDefaultBlueprint(cfg.blueprintId ?? 0);
    const candCount = Math.max(2048, Math.min(4096, (cfg.candCount ?? 2560) | 0));
    const ringDivs = Math.max(16, Math.min(48, (cfg.ringDivs ?? 28) | 0));
    const heightDivs = Math.max(10, Math.min(24, (cfg.heightDivs ?? 16) | 0));
    const mRings = heightDivs * 2;
    const vTotal = mRings * ringDivs + 2;
    const tTotal = (mRings - 1) * ringDivs * 2 + ringDivs * 2;
    const maxE = tTotal * 3;
    const htCap = nextPow2(maxE * 2);
    const scratchLen = htCap + maxE * 4 + 128;

    const cfgPtr = alloc(64);
    const ctrlPtr = alloc(32 * 8);
    const cxyzPtr = alloc(candCount * 3 * 8);
    const cfeatPtr = alloc(candCount * 8 * 8);
    const maskPtr = alloc(candCount);
    const scorePtr = alloc(candCount * 8);
    const vPtr = alloc(vTotal * 3 * 8);
    const nPtr = alloc(vTotal * 3 * 8);
    const uvPtr = alloc(vTotal * 2 * 8);
    const tPtr = alloc(tTotal * 3 * 4);
    const scPtr = alloc(scratchLen * 4);
    const mPtr = alloc(80);

    try {
      packConfig(cfgPtr, { ...cfg, candCount, ringDivs, heightDivs });
      f64(ctrlPtr, 32).set(ctrlPts);

      const nGen = ex.bvs_generate_supergraph(
        cfgPtr, ctrlPtr, 32,
        cxyzPtr, candCount * 3,
        cfeatPtr, candCount * 8
      );
      if (nGen !== candCount) throw new Error(`bvs_generate_supergraph returned ${nGen} != ${candCount}`);

      const rc = ex.bvs_run_ai_selector_and_mesh(
        cfgPtr, ctrlPtr, 32,
        cxyzPtr, candCount * 3,
        cfeatPtr, candCount * 8,
        maskPtr, candCount,
        scorePtr, candCount,
        vPtr, vTotal * 3,
        nPtr, vTotal * 3,
        uvPtr, vTotal * 2,
        tPtr, tTotal * 3,
        scPtr, scratchLen,
        mPtr
      );
      if (rc !== 0) throw new Error(`bvs_run_ai_selector_and_mesh failed (${rc})`);

      const metrics = unpackMetrics(mPtr);
      return {
        ctrlPts,
        metrics,
        candXyz: new Float64Array(f64(cxyzPtr, candCount * 3)),
        candFeat: new Float64Array(f64(cfeatPtr, candCount * 8)),
        candMask: new Uint8Array(u8(maskPtr, candCount)),
        candScores: new Float64Array(f64(scorePtr, candCount)),
        verts: new Float64Array(f64(vPtr, metrics.outVerts * 3)),
        normals: new Float64Array(f64(nPtr, metrics.outVerts * 3)),
        uvs: new Float64Array(f64(uvPtr, metrics.outVerts * 2)),
        tris: new Int32Array(i32(tPtr, metrics.outTris * 3)),
      };
    } finally {
      free(cfgPtr, 64);
      free(ctrlPtr, 32 * 8);
      free(cxyzPtr, candCount * 3 * 8);
      free(cfeatPtr, candCount * 8 * 8);
      free(maskPtr, candCount);
      free(scorePtr, candCount * 8);
      free(vPtr, vTotal * 3 * 8);
      free(nPtr, vTotal * 3 * 8);
      free(uvPtr, vTotal * 2 * 8);
      free(tPtr, tTotal * 3 * 4);
      free(scPtr, scratchLen * 4);
      free(mPtr, 80);
    }
  }

  return {
    wasmBytes: bytes.length,
    importCount: imports.length,
    exports: Object.keys(ex),
    getDefaultBlueprint,
    evalBlueprintSdfGrid,
    evalMlpSingle,
    runCombinatorialPipeline,
  };
}

/** Builds a standard Binary STL (millimeter scale: 1m -> scaleMm, default 50mm/m => 120mm architectural miniature) */
export function buildBinaryStl(verts, tris, scaleMm = 50.0, headerText = "Teleion Blood v0.0.28 Combinatorial AI Vertex Selector Watertight STL") {
  const triCount = (tris.length / 3) | 0;
  const buf = new ArrayBuffer(84 + triCount * 50);
  const u8 = new Uint8Array(buf);
  for (let i = 0; i < Math.min(80, headerText.length); i++) u8[i] = headerText.charCodeAt(i) & 0x7f;
  const view = new DataView(buf);
  view.setUint32(80, triCount, true);

  let off = 84;
  for (let t = 0; t < triCount; t++) {
    const i0 = tris[t * 3] * 3;
    const i1 = tris[t * 3 + 1] * 3;
    const i2 = tris[t * 3 + 2] * 3;
    // Map Y-up Three.js (x, y, z) -> Z-up 3D-print slicer (x, -z, y) preserving outward CCW handedness!
    const ax = verts[i0] * scaleMm, ay = -verts[i0 + 2] * scaleMm, az = verts[i0 + 1] * scaleMm;
    const bx = verts[i1] * scaleMm, by = -verts[i1 + 2] * scaleMm, bz = verts[i1 + 1] * scaleMm;
    const cx = verts[i2] * scaleMm, cy = -verts[i2 + 2] * scaleMm, cz = verts[i2 + 1] * scaleMm;
    const abx = bx - ax, aby = by - ay, abz = bz - az;
    const acx = cx - ax, acy = cy - ay, acz = cz - az;
    let nx = aby * acz - abz * acy;
    let ny = abz * acx - abx * acz;
    let nz = abx * acy - aby * acx;
    const nl = Math.hypot(nx, ny, nz) || 1.0;
    nx /= nl; ny /= nl; nz /= nl;

    view.setFloat32(off + 0, nx, true); view.setFloat32(off + 4, ny, true); view.setFloat32(off + 8, nz, true);
    view.setFloat32(off + 12, ax, true); view.setFloat32(off + 16, ay, true); view.setFloat32(off + 20, az, true);
    view.setFloat32(off + 24, bx, true); view.setFloat32(off + 28, by, true); view.setFloat32(off + 32, bz, true);
    view.setFloat32(off + 36, cx, true); view.setFloat32(off + 40, cy, true); view.setFloat32(off + 44, cz, true);
    view.setUint16(off + 48, 0, true);
    off += 50;
  }
  return new Uint8Array(buf);
}

/** Builds a clean Wavefront .OBJ string with vertices, smooth normals, UVs, and 1-indexed faces. */
export function buildWavefrontObj(verts, normals, uvs, tris, objectName = "TeleionCombinatorialSolid") {
  const lines = [
    `# Teleion Blood v0.0.28 Combinatorial AI Vertex Selector`,
    `o ${objectName}`,
  ];
  const vCount = (verts.length / 3) | 0;
  for (let i = 0; i < vCount; i++) {
    lines.push(`v ${verts[i * 3].toFixed(6)} ${verts[i * 3 + 1].toFixed(6)} ${verts[i * 3 + 2].toFixed(6)}`);
  }
  for (let i = 0; i < vCount; i++) {
    lines.push(`vn ${normals[i * 3].toFixed(6)} ${normals[i * 3 + 1].toFixed(6)} ${normals[i * 3 + 2].toFixed(6)}`);
  }
  for (let i = 0; i < vCount; i++) {
    lines.push(`vt ${uvs[i * 2].toFixed(5)} ${uvs[i * 2 + 1].toFixed(5)}`);
  }
  const tCount = (tris.length / 3) | 0;
  for (let t = 0; t < tCount; t++) {
    const a = tris[t * 3] + 1, b = tris[t * 3 + 1] + 1, c = tris[t * 3 + 2] + 1;
    lines.push(`f ${a}/${a}/${a} ${b}/${b}/${b} ${c}/${c}/${c}`);
  }
  return lines.join("\n") + "\n";
}
