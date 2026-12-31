#!/usr/bin/env node
/**
 * Wave 34B — End-to-End Self-Test & Proof Harness for `blood_profiler_cv_geometry.wasm`
 * Proves zero-import Blood v0.0.28 Wasm across:
 *   1. Real Wave 30B `blood_gl_pure_software_render.png` & Wave 31B `blood_photon_materials_pathtrace.png`
 *      decoded in pure Node (`node:zlib`) -> Canny, CLAHE, dHash64+Hamming, SSIM/PSNR, Optical Flow, 2D Radix-2 FFT 1/f^beta
 *   2. 1,280-triangle subdivided geodesic icosphere -> 8-bin SAH BVH vs Brute-Force exact raycast parity across 256 rays + speedup,
 *      3D SDF CSG Booleans (Union/Intersection/Subtraction/SmoothMin), Triplanar & Spherical UVs + Mesh Quality
 *   3. Pure-Blood Instrumentation Profiler capturing real nested Wasm execution spans -> Heapsort P50/P95/P99/P99.9 quantiles,
 *      memory high-watermark, valid Chrome Trace Event JSON (`build/blood_profile_trace.json`) & folded flamegraph (`build/blood_profile_flamegraph.folded`).
 */

import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';
import {
  PROF_CAT,
  SDF_OP,
  SDF_SHAPE,
  UV_MODE,
  loadBloodProfilerCvGeometry,
} from './blood_profiler_cv_geometry_bridge.mjs';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const BUILD_DIR = path.join(__dirname, 'build');

// ---------------------------------------------------------------------------
// Minimal Pure-Node PNG Decoder (8-bit RGB / RGBA, all 5 PNG scanline filters)
// ---------------------------------------------------------------------------

function paethPredictor(a, b, c) {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  if (pa <= pb && pa <= pc) return a;
  if (pb <= pc) return b;
  return c;
}

function decodePngToRgba(filePath) {
  const buf = fs.readFileSync(filePath);
  const sig = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  assert.ok(buf.subarray(0, 8).equals(sig), `Invalid PNG signature: ${filePath}`);

  let pos = 8;
  let width = 0;
  let height = 0;
  let bitDepth = 0;
  let colorType = 0;
  const idatChunks = [];

  while (pos + 8 <= buf.length) {
    const len = buf.readUInt32BE(pos);
    const type = buf.subarray(pos + 4, pos + 8).toString('ascii');
    const data = buf.subarray(pos + 8, pos + 8 + len);
    pos += 12 + len;
    if (type === 'IHDR') {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      bitDepth = data[8];
      colorType = data[9];
    } else if (type === 'IDAT') {
      idatChunks.push(data);
    } else if (type === 'IEND') {
      break;
    }
  }

  assert.equal(bitDepth, 8, `Expected 8-bit PNG, got ${bitDepth}`);
  const bpp = colorType === 6 ? 4 : colorType === 2 ? 3 : colorType === 0 ? 1 : 0;
  assert.ok(bpp > 0, `Unsupported PNG colorType=${colorType}`);

  const raw = zlib.inflateSync(Buffer.concat(idatChunks));
  const stride = width * bpp;
  const recon = new Uint8Array(height * stride);

  for (let y = 0; y < height; y++) {
    const f = raw[y * (stride + 1)];
    const srcOff = y * (stride + 1) + 1;
    const dstOff = y * stride;
    for (let i = 0; i < stride; i++) {
      const x = raw[srcOff + i];
      const a = i >= bpp ? recon[dstOff + i - bpp] : 0;
      const b = y > 0 ? recon[dstOff - stride + i] : 0;
      const c = y > 0 && i >= bpp ? recon[dstOff - stride + i - bpp] : 0;
      let v = x;
      if (f === 1) v = (x + a) & 0xff;
      else if (f === 2) v = (x + b) & 0xff;
      else if (f === 3) v = (x + ((a + b) >> 1)) & 0xff;
      else if (f === 4) v = (x + paethPredictor(a, b, c)) & 0xff;
      recon[dstOff + i] = v;
    }
  }

  const rgba = new Uint8Array(width * height * 4);
  for (let p = 0; p < width * height; p++) {
    if (bpp === 4) {
      rgba[p * 4] = recon[p * 4];
      rgba[p * 4 + 1] = recon[p * 4 + 1];
      rgba[p * 4 + 2] = recon[p * 4 + 2];
      rgba[p * 4 + 3] = recon[p * 4 + 3];
    } else if (bpp === 3) {
      rgba[p * 4] = recon[p * 3];
      rgba[p * 4 + 1] = recon[p * 3 + 1];
      rgba[p * 4 + 2] = recon[p * 3 + 2];
      rgba[p * 4 + 3] = 255;
    } else {
      const g = recon[p];
      rgba[p * 4] = g;
      rgba[p * 4 + 1] = g;
      rgba[p * 4 + 2] = g;
      rgba[p * 4 + 3] = 255;
    }
  }
  return { width, height, rgba };
}

function downsampleRgba(rgba, srcW, srcH, dstW, dstH) {
  const out = new Uint8Array(dstW * dstH * 4);
  for (let y = 0; y < dstH; y++) {
    const sy = Math.min(srcH - 1, Math.floor(((y + 0.5) * srcH) / dstH));
    for (let x = 0; x < dstW; x++) {
      const sx = Math.min(srcW - 1, Math.floor(((x + 0.5) * srcW) / dstW));
      const si = (sy * srcW + sx) * 4;
      const di = (y * dstW + x) * 4;
      out[di] = rgba[si];
      out[di + 1] = rgba[si + 1];
      out[di + 2] = rgba[si + 2];
      out[di + 3] = 255;
    }
  }
  return out;
}

function translateRgba(rgba, w, h, dx, dy) {
  const out = new Uint8Array(w * h * 4);
  for (let y = 0; y < h; y++) {
    const sy = Math.max(0, Math.min(h - 1, y - dy));
    for (let x = 0; x < w; x++) {
      const sx = Math.max(0, Math.min(w - 1, x - dx));
      const si = (sy * w + sx) * 4;
      const di = (y * w + x) * 4;
      out[di] = rgba[si];
      out[di + 1] = rgba[si + 1];
      out[di + 2] = rgba[si + 2];
      out[di + 3] = 255;
    }
  }
  return out;
}

// ---------------------------------------------------------------------------
// Subdivided Geodesic Icosphere Generator (subdiv=3 -> 20 * 4^3 = 1,280 tris!)
// ---------------------------------------------------------------------------

function buildIcosphereTriangles(radius = 2.0, subdivisions = 3) {
  const phi = (1 + Math.sqrt(5)) / 2;
  const norm = (v) => {
    const l = Math.hypot(v[0], v[1], v[2]) || 1;
    return [v[0] / l, v[1] / l, v[2] / l];
  };
  const verts = [
    [-1, phi, 0], [1, phi, 0], [-1, -phi, 0], [1, -phi, 0],
    [0, -1, phi], [0, 1, phi], [0, -1, -phi], [0, 1, -phi],
    [phi, 0, -1], [phi, 0, 1], [-phi, 0, -1], [-phi, 0, 1],
  ].map(norm);

  let faces = [
    [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11],
    [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
    [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9],
    [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1],
  ];

  for (let s = 0; s < subdivisions; s++) {
    const midCache = new Map();
    const midpoint = (a, b) => {
      const k = a < b ? `${a}_${b}` : `${b}_${a}`;
      if (midCache.has(k)) return midCache.get(k);
      const va = verts[a];
      const vb = verts[b];
      const idx = verts.length;
      verts.push(norm([(va[0] + vb[0]) * 0.5, (va[1] + vb[1]) * 0.5, (va[2] + vb[2]) * 0.5]));
      midCache.set(k, idx);
      return idx;
    };
    const next = [];
    for (const [a, b, c] of faces) {
      const ab = midpoint(a, b);
      const bc = midpoint(b, c);
      const ca = midpoint(c, a);
      next.push([a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]);
    }
    faces = next;
  }

  const out = new Float64Array(faces.length * 9);
  for (let i = 0; i < faces.length; i++) {
    const [ia, ib, ic] = faces[i];
    const va = verts[ia];
    const vb = verts[ib];
    const vc = verts[ic];
    const o = i * 9;
    out[o + 0] = va[0] * radius; out[o + 1] = va[1] * radius; out[o + 2] = va[2] * radius;
    out[o + 3] = vb[0] * radius; out[o + 4] = vb[1] * radius; out[o + 5] = vb[2] * radius;
    out[o + 6] = vc[0] * radius; out[o + 7] = vc[1] * radius; out[o + 8] = vc[2] * radius;
  }
  return { nTris: faces.length, tris: out };
}

// ---------------------------------------------------------------------------
// Main Self-Test Runner
// ---------------------------------------------------------------------------

async function main() {
  const t0 = performance.now();
  const engine = await loadBloodProfilerCvGeometry();
  assert.equal(engine.importCount, 0, 'Wasm must have 0 imports');
  assert.equal(engine.domainExportCount, 19, 'Expected 19 bpcg_* domain exports');

  const prof = engine.createProfilerSession(512, 16);
  const timed = (catId, memDelta, fn) => {
    if (memDelta > 0) prof.recordMem(memDelta);
    prof.beginSpan(catId);
    const res = fn();
    prof.endSpan();
    if (memDelta > 0) prof.recordMem(-memDelta);
    return res;
  };

  prof.beginSpan(PROF_CAT.ROOT_FRAME);

  // 1. REAL WAVE 30B & 31B PNG IMAGE CV VERIFICATION
  const wave30bPng = path.resolve(
    __dirname,
    '..',
    '..',
    'teleion-blood-engine-and-bloodgl-20261231',
    'blood_gl_webgl_runtime',
    'renders',
    'blood_gl_pure_software_render.png',
  );
  const wave31bPng = path.resolve(
    __dirname,
    '..',
    'blood_photon_and_materials_science',
    'renders',
    'blood_photon_materials_pathtrace.png',
  );
  assert.ok(fs.existsSync(wave30bPng), `Missing Wave 30B PNG: ${wave30bPng}`);
  assert.ok(fs.existsSync(wave31bPng), `Missing Wave 31B PNG: ${wave31bPng}`);

  const img30bFull = decodePngToRgba(wave30bPng);
  const img31bFull = decodePngToRgba(wave31bPng);
  const W = 256;
  const H = 144;
  const img30b = downsampleRgba(img30bFull.rgba, img30bFull.width, img30bFull.height, W, H);
  const img31b = downsampleRgba(img31bFull.rgba, img31bFull.width, img31bFull.height, W, H);

  const hash30b = engine.dhash64(img30b, W, H);
  const hash30bFull = engine.dhash64(img30bFull.rgba, img30bFull.width, img30bFull.height);
  const hash31b = engine.dhash64(img31b, W, H);
  const hamSelf = engine.hamming64(hash30b, hash30b);
  const hamScale = engine.hamming64(hash30b, hash30bFull);
  const hamCross = engine.hamming64(hash30b, hash31b);
  assert.equal(hamSelf, 0);
  assert.ok(hamScale <= 6, `Downsampled dHash drift too large: ${hamScale}`);
  assert.ok(hamCross >= 8, `Distinct Wave 30B vs 31B renders should differ in dHash: ${hamCross}`);

  const ssimSelf = timed(PROF_CAT.CV_SSIM_PSNR, img30b.byteLength * 2, () => engine.ssimPsnr(img30b, img30b, W, H));
  assert.ok(ssimSelf.ssim > 0.99999 && ssimSelf.psnr_db >= 99.9);

  const claheOut = timed(PROF_CAT.CV_CLAHE, img30b.byteLength * 2, () => engine.clahe(img30b, W, H, 4, 4, 2.5));
  const ssimClahe = timed(PROF_CAT.CV_SSIM_PSNR, img30b.byteLength * 2, () => engine.ssimPsnr(img30b, claheOut, W, H));
  assert.ok(ssimClahe.ssim > 0.55 && ssimClahe.ssim < 0.999, `Unexpected CLAHE SSIM: ${ssimClahe.ssim}`);
  assert.ok(ssimClahe.psnr_db > 14.0 && ssimClahe.psnr_db < 45.0, `Unexpected CLAHE PSNR: ${ssimClahe.psnr_db}`);

  const ssimCross = timed(PROF_CAT.CV_SSIM_PSNR, img30b.byteLength * 2, () => engine.ssimPsnr(img30b, img31b, W, H));
  assert.ok(ssimCross.ssim < 0.85, `Expected distinct renders SSIM < 0.85, got ${ssimCross.ssim}`);

  const cannyRes = timed(PROF_CAT.CV_CANNY, W * H * 25, () => engine.canny(img30b, W, H, 22.0, 68.0));
  assert.ok(cannyRes.strongCount > 500, `Expected rich Canny edges on Wave 30B render, got ${cannyRes.strongCount}`);
  assert.ok(cannyRes.edgeDensity > 0.02 && cannyRes.edgeDensity < 0.45);

  // Synthetic exact shift (+3, -2) of REAL Wave 30B image -> verify Blood block-matching optical flow recovers sign & magnitude
  const shifted30b = translateRgba(img30b, W, H, 3, -2);
  const flowRes = timed(PROF_CAT.CV_OPTICAL_FLOW, img30b.byteLength * 2, () =>
    engine.opticalFlow(img30b, shifted30b, W, H, 12, 4),
  );
  assert.ok(flowRes.blocks >= 50);
  assert.ok(flowRes.mean_dx > 1.8 && flowRes.mean_dx <= 3.2, `Expected mean_dx near +3, got ${flowRes.mean_dx}`);
  assert.ok(flowRes.mean_dy < -1.0 && flowRes.mean_dy >= -2.2, `Expected mean_dy near -2, got ${flowRes.mean_dy}`);

  // 128x128 Iterative Cooley-Tukey Radix-2 2D FFT 1/f^beta radial spectral slope
  const fft30b = timed(PROF_CAT.CV_FFT_SLOPE, 128 * 128 * 16, () => engine.fftSpectralSlope(img30b, W, H, 128));
  const fft31b = timed(PROF_CAT.CV_FFT_SLOPE, 128 * 128 * 16, () => engine.fftSpectralSlope(img31b, W, H, 128));
  assert.ok(fft30b.beta > 1.0 && fft30b.beta < 3.5 && fft30b.r_squared > 0.70, `Unexpected Wave 30B FFT: ${JSON.stringify(fft30b)}`);
  assert.ok(fft31b.beta > 1.0 && fft31b.beta < 3.5 && fft31b.r_squared > 0.70, `Unexpected Wave 31B FFT: ${JSON.stringify(fft31b)}`);

  // 2. 1,280-TRIANGLE 8-BIN SAH BVH + EXACT BRUTE-FORCE PARITY + SDF CSG + UV/QUALITY
  const { nTris, tris } = buildIcosphereTriangles(2.0, 3);
  assert.equal(nTris, 1280);

  const scene = timed(PROF_CAT.BVH_BUILD_SAH, tris.byteLength + nTris * 64, () => engine.createBvhScene(tris));
  let bvhHits = 0;
  let parityMismatches = 0;
  let maxDistErr = 0;
  let totalBvhTrisTested = 0;
  let totalBfTrisTested = 0;
  let totalBvhNodesVisited = 0;

  const numRays = 256;
  const bvhRayMsStart = performance.now();
  for (let i = 0; i < numRays; i++) {
    // Deterministic Fibonacci + miss rays
    const row = i % 16;
    const col = Math.floor(i / 16);
    const tx = ((row - 7.5) / 7.5) * 2.4;
    const ty = ((col - 7.5) / 7.5) * 2.4;
    const ox = tx * 0.4;
    const oy = ty * 0.4;
    const oz = 6.0;
    const rx = tx - ox;
    const ry = ty - oy;
    const rz = -oz;
    const rl = Math.hypot(rx, ry, rz);
    const dx = rx / rl;
    const dy = ry / rl;
    const dz = rz / rl;

    const rBvh = timed(PROF_CAT.BVH_RAYCAST, 0, () => scene.raycastBvh(ox, oy, oz, dx, dy, dz));
    const rBf = scene.raycastBruteForce(ox, oy, oz, dx, dy, dz);

    totalBvhTrisTested += rBvh.tris_tested;
    totalBfTrisTested += rBf.tris_tested;
    totalBvhNodesVisited += rBvh.nodes_visited;

    if (rBvh.hit !== rBf.hit || rBvh.hit_tri !== rBf.hit_tri) {
      // Check if an exact shared-edge tie exists at identical t
      if (!(rBvh.hit && rBf.hit && Math.abs(rBvh.t - rBf.t) < 1e-9)) {
        parityMismatches++;
      }
    }
    if (rBvh.hit && rBf.hit) {
      bvhHits++;
      maxDistErr = Math.max(maxDistErr, Math.abs(rBvh.t - rBf.t));
    }
  }
  const bvhLoopMs = performance.now() - bvhRayMsStart;
  scene.dispose();

  const triTestSpeedup = totalBfTrisTested / Math.max(1, totalBvhTrisTested);
  assert.equal(parityMismatches, 0, `BVH vs Brute-Force parity mismatches: ${parityMismatches}`);
  assert.ok(bvhHits >= 100, `Expected >= 100 ray hits, got ${bvhHits}`);
  assert.ok(maxDistErr < 1e-11, `BVH max dist error too large: ${maxDistErr}`);
  assert.ok(triTestSpeedup >= 15.0, `Expected SAH BVH >= 15x triangle-test reduction, got ${triTestSpeedup.toFixed(2)}x`);

  // 3D SDF CSG Boolean truth table (Primitive A = Rounded Box 0.85, Primitive B = Sphere r=0.90 or Torus R=0.65,r=0.22)
  const sdfTruth = timed(PROF_CAT.SDF_CSG_EVAL, 0, () => ({
    union_origin: engine.sdfCsgEval(0.0, 0.0, 0.0, SDF_OP.UNION, 0.7, 0.25, SDF_SHAPE.SPHERE),
    inter_overlap: engine.sdfCsgEval(0.4, 0.0, 0.0, SDF_OP.INTERSECTION, 0.7, 0.25, SDF_SHAPE.SPHERE),
    inter_left_only: engine.sdfCsgEval(-0.5, 0.0, 0.0, SDF_OP.INTERSECTION, 0.7, 0.25, SDF_SHAPE.SPHERE),
    sub_cut_zone: engine.sdfCsgEval(0.5, 0.0, 0.0, SDF_OP.SUBTRACTION, 0.7, 0.25, SDF_SHAPE.SPHERE),
    sub_kept_zone: engine.sdfCsgEval(-0.5, 0.0, 0.0, SDF_OP.SUBTRACTION, 0.7, 0.25, SDF_SHAPE.SPHERE),
    smin_mid: engine.sdfCsgEval(0.45, 0.92, 0.0, SDF_OP.SMOOTH_MIN, 0.9, 0.35, SDF_SHAPE.SPHERE),
    hard_union_mid: engine.sdfCsgEval(0.45, 0.92, 0.0, SDF_OP.UNION, 0.9, 0.35, SDF_SHAPE.SPHERE),
    torus_union: engine.sdfCsgEval(1.25, 0.0, 0.0, SDF_OP.UNION, 0.6, 0.2, SDF_SHAPE.TORUS),
    outside_far: engine.sdfCsgEval(5.0, 5.0, 5.0, SDF_OP.UNION, 0.7, 0.25, SDF_SHAPE.SPHERE),
  }));
  assert.ok(Math.abs(sdfTruth.union_origin - (-0.85)) < 1e-6);
  assert.ok(sdfTruth.inter_overlap < 0.0);
  assert.ok(sdfTruth.inter_left_only > 0.0);
  assert.ok(sdfTruth.sub_cut_zone > 0.0);
  assert.ok(sdfTruth.sub_kept_zone < 0.0);
  assert.ok(sdfTruth.smin_mid < sdfTruth.hard_union_mid, 'SmoothMin must blend strictly below hard Union');
  assert.ok(sdfTruth.torus_union < 0.0 && sdfTruth.outside_far > 5.0);

  // Triplanar + Spherical UVs & Mesh Quality on 1,280-tri icosphere (R=2 -> exact analytical area = 16*pi = 50.2655)
  const uvTri = timed(PROF_CAT.MESH_UV_QUALITY, tris.byteLength, () => engine.meshUvAndQuality(tris, UV_MODE.TRIPLANAR, 1.0));
  const uvSph = timed(PROF_CAT.MESH_UV_QUALITY, tris.byteLength, () => engine.meshUvAndQuality(tris, UV_MODE.SPHERICAL, 1.0));
  const analyticalArea = 4 * Math.PI * 4.0;
  assert.equal(uvTri.quality.valid_tris, nTris);
  assert.equal(uvTri.quality.degenerate_tris, 0);
  assert.ok(Math.abs(uvTri.quality.surface_area - analyticalArea) < 1.0);
  assert.ok(uvTri.quality.min_angle_deg > 45.0 && uvTri.quality.min_angle_deg < 62.0);
  assert.ok(uvTri.quality.max_aspect_ratio > 1.0 && uvTri.quality.max_aspect_ratio < 1.5);
  assert.ok(Math.abs(uvTri.quality.bbox_diag - 4.0 * Math.sqrt(3)) < 0.25);
  assert.equal(uvSph.uvs.length, nTris * 6);
  for (let i = 0; i < uvSph.uvs.length; i++) {
    assert.ok(Number.isFinite(uvSph.uvs[i]), 'Non-finite UV emitted');
  }

  prof.endSpan(); // close ROOT_FRAME

  // 3. PURE-BLOOD PROFILER QUANTILES + CHROME TRACE JSON + FOLDED FLAMEGRAPH
  const profState = prof.getState();
  const qAll = prof.quantiles(-1);
  const qBvhRay = prof.quantiles(PROF_CAT.BVH_RAYCAST);
  const chromeTraceJson = prof.exportChromeTrace(262144);
  const flamegraphFolded = prof.exportFlamegraph(65536);
  prof.dispose();

  const parsedTrace = JSON.parse(chromeTraceJson);
  assert.ok(Array.isArray(parsedTrace.traceEvents) && parsedTrace.traceEvents.length === profState.count);
  assert.ok(qAll.sample_count === profState.count && qAll.p50_ns <= qAll.p95_ns && qAll.p95_ns <= qAll.p99_ns && qAll.p99_ns <= qAll.max_ns);
  assert.equal(qBvhRay.sample_count, numRays);
  assert.ok(profState.peak_mem_bytes >= W * H * 25 && profState.cur_mem_bytes === 0, 'Peak memory tracked and balanced to 0');

  const foldedLines = flamegraphFolded.trim().split('\n').filter(Boolean);
  assert.ok(foldedLines.length >= 10, `Expected >= 10 folded flamegraph stacks, got ${foldedLines.length}`);
  assert.ok(foldedLines.some((l) => l.startsWith('root_frame;bvh_raycast ')));
  assert.ok(foldedLines.some((l) => l.startsWith('root_frame;cv_canny ')));
  assert.ok(foldedLines.some((l) => l.startsWith('root_frame;cv_fft_slope ')));

  fs.mkdirSync(BUILD_DIR, { recursive: true });
  const tracePath = path.join(BUILD_DIR, 'blood_profile_trace.json');
  const flamePath = path.join(BUILD_DIR, 'blood_profile_flamegraph.folded');
  const receiptPath = path.join(BUILD_DIR, 'wasm_selftest_receipt.json');
  fs.writeFileSync(tracePath, chromeTraceJson + '\n', 'utf8');
  fs.writeFileSync(flamePath, flamegraphFolded, 'utf8');

  const receipt = {
    schema_version: 'teleion.blood_profiler_cv_geometry_selftest.v1',
    self_test_ok: true,
    elapsed_ms: Number((performance.now() - t0).toFixed(2)),
    wasm: {
      file: 'build/blood_profiler_cv_geometry.wasm',
      bytes: engine.wasmBytes,
      imports: engine.importCount,
      total_exports: engine.exportCount,
      domain_exports: engine.domainExportCount,
    },
    image_cv_real_pngs: {
      wave30b_src: 'blood_gl_pure_software_render.png',
      wave30b_dims: [img30bFull.width, img30bFull.height],
      analysis_dims: [W, H],
      dhash64_wave30b_hex: '0x' + hash30b.toString(16).padStart(16, '0'),
      dhash64_wave31b_hex: '0x' + hash31b.toString(16).padStart(16, '0'),
      hamming_self: hamSelf,
      hamming_downsample_drift: hamScale,
      hamming_wave30b_vs_31b: hamCross,
      ssim_self: Number(ssimSelf.ssim.toFixed(6)),
      psnr_self_db: Number(ssimSelf.psnr_db.toFixed(2)),
      ssim_after_clahe: Number(ssimClahe.ssim.toFixed(4)),
      psnr_after_clahe_db: Number(ssimClahe.psnr_db.toFixed(2)),
      ssim_wave30b_vs_31b: Number(ssimCross.ssim.toFixed(4)),
      canny_strong_edges: cannyRes.strongCount,
      canny_edge_density: Number(cannyRes.edgeDensity.toFixed(4)),
      optical_flow_shift_3_neg2: {
        blocks: flowRes.blocks,
        mean_dx: Number(flowRes.mean_dx.toFixed(3)),
        mean_dy: Number(flowRes.mean_dy.toFixed(3)),
        mean_mag: Number(flowRes.mean_mag.toFixed(3)),
      },
      fft_128x128_wave30b: {
        beta: Number(fft30b.beta.toFixed(4)),
        r_squared: Number(fft30b.r_squared.toFixed(4)),
        high_freq_ratio: Number(fft30b.high_freq_ratio.toFixed(4)),
      },
      fft_128x128_wave31b: {
        beta: Number(fft31b.beta.toFixed(4)),
        r_squared: Number(fft31b.r_squared.toFixed(4)),
        high_freq_ratio: Number(fft31b.high_freq_ratio.toFixed(4)),
      },
    },
    geometry_bvh_csg: {
      icosphere_tris: nTris,
      sah_bvh_nodes: scene.nodeCount,
      rays_cast: numRays,
      bvh_hits: bvhHits,
      parity_mismatches_vs_bruteforce: parityMismatches,
      max_hit_t_error: maxDistErr,
      total_bvh_tris_tested: totalBvhTrisTested,
      total_bruteforce_tris_tested: totalBfTrisTested,
      avg_bvh_nodes_visited: Number((totalBvhNodesVisited / numRays).toFixed(2)),
      tri_test_speedup_ratio: Number(triTestSpeedup.toFixed(2)),
      bvh_and_bf_loop_ms: Number(bvhLoopMs.toFixed(2)),
      sdf_csg_truth_ok: true,
      sdf_smin_vs_union_delta: Number((sdfTruth.hard_union_mid - sdfTruth.smin_mid).toFixed(4)),
      mesh_quality_icosphere: {
        surface_area: Number(uvTri.quality.surface_area.toFixed(4)),
        analytical_sphere_area: Number(analyticalArea.toFixed(4)),
        min_angle_deg: Number(uvTri.quality.min_angle_deg.toFixed(2)),
        max_aspect_ratio: Number(uvTri.quality.max_aspect_ratio.toFixed(3)),
        valid_tris: uvTri.quality.valid_tris,
        degenerate_tris: uvTri.quality.degenerate_tris,
      },
    },
    profiler: {
      recorded_spans: profState.count,
      peak_mem_bytes: profState.peak_mem_bytes,
      end_mem_bytes: profState.cur_mem_bytes,
      all_spans_quantiles_ns: qAll,
      bvh_raycast_256_quantiles_ns: qBvhRay,
      chrome_trace_file: 'build/blood_profile_trace.json',
      chrome_trace_events: parsedTrace.traceEvents.length,
      chrome_trace_bytes: Buffer.byteLength(chromeTraceJson, 'utf8'),
      flamegraph_file: 'build/blood_profile_flamegraph.folded',
      flamegraph_lines: foldedLines.length,
    },
  };

  fs.writeFileSync(receiptPath, JSON.stringify(receipt, null, 2) + '\n', 'utf8');
  console.log(JSON.stringify(receipt, null, 2));
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
