#!/usr/bin/env node
/**
 * Wave 31C — Self-Test & Exporter for `blood_polygon_pixel.wasm`
 * Proves Catmull-Clark 2-level subdivision (Cube, Torus, 6-Arm Architectural Hub w/ sharp base crease),
 * 3D Surface Nets SDF Polygonizer (Orbital Gyroid Core + CSG High-Genus Manifold),
 * Lanczos-3 Resampling, 5x5 Bilateral Edge-Preserving Denoise, and Kodak 2383 OKLab <= 0.145 Pixel Grade.
 */

import { mkdir, readFile, writeFile } from "node:fs/promises";
import { createHash } from "node:crypto";
import {
  loadBloodPolygonPixel,
  exportBinarySTL,
  exportWavefrontOBJ,
} from "./blood_polygon_pixel_bridge.mjs";

function assert(cond, msg) {
  if (!cond) throw new Error(`ASSERTION FAILED: ${msg}`);
}

async function main() {
  const t0 = performance.now();
  const wasmUrl = new URL("./build/blood_polygon_pixel.wasm", import.meta.url);
  const wasmBytes = await readFile(wasmUrl);
  const wasmSha256 = createHash("sha256").update(wasmBytes).digest("hex");
  const eng = await loadBloodPolygonPixel(wasmBytes);
  const exportsDir = new URL("./exports/", import.meta.url);
  await mkdir(exportsDir, { recursive: true });
  const checks = [];

  // 1. Zero-import Wasm + 8 exports
  assert(eng.importCount === 0 && eng.exportNames.length === 8, "Wasm import/export check failed");
  checks.push({
    name: "zero_import_wasm_8_exports",
    ok: true,
    detail: { wasmBytes: eng.wasmBytes, importCount: 0, exports: eng.exportNames },
  });

  // 2. Catmull-Clark 2-Level Subdivision on Cube (chi=2), Torus (chi=0), and 6-Arm Architectural Hub (chi=2 + sharp base crease!)
  const cageNames = ["cube_chi2", "torus_chi0", "arch_hub_creased_chi2"];
  const expectedChi = [2, 0, 2];
  const creaseThresh = [-999.0, -999.0, 0.01];
  const subdResults = {};
  for (let p = 0; p < 3; p++) {
    const tSub0 = performance.now();
    const cage = eng.buildControlCage(p);
    const l2 = eng.subdivideCatmullClark(cage, 2, creaseThresh[p]);
    const ms = performance.now() - tSub0;
    const st = l2.stats;
    assert(st.naked_edges === 0 && st.non_manifold_edges === 0, `${cageNames[p]} not watertight`);
    assert(st.euler_chi === expectedChi[p], `${cageNames[p]} chi=${st.euler_chi} != ${expectedChi[p]}`);
    assert(st.signed_volume > 1.0, `${cageNames[p]} invalid volume ${st.signed_volume}`);
    assert(st.max_norm_err < 1e-12, `${cageNames[p]} normal error ${st.max_norm_err}`);
    if (p === 2) {
      // Sharp base crease keeps min_y locked strictly at 0.0!
      assert(Math.abs(st.min_y) < 1e-9, `creased arch hub base lifted: min_y=${st.min_y}`);
      const stl = exportBinarySTL(l2.verts, l2.tris, 15.0, "Teleion Blood Catmull-Clark Arch Hub L2");
      const obj = exportWavefrontOBJ(l2.verts, l2.normals, l2.quads, "catmull_clark_arch_hub_L2");
      await writeFile(new URL("./catmull_clark_arch_hub_L2.stl", exportsDir), stl);
      await writeFile(new URL("./catmull_clark_arch_hub_L2.obj", exportsDir), obj, "utf-8");
    }
    subdResults[cageNames[p]] = {
      cageVerts: cage.vCnt,
      cageQuads: cage.qCnt,
      l2Verts: st.vert_count,
      l2Quads: st.face_count,
      l2Tris: st.face_count * 2,
      eulerChi: st.euler_chi,
      nakedEdges: st.naked_edges,
      nonManifoldEdges: st.non_manifold_edges,
      signedVolume: Number(st.signed_volume.toFixed(4)),
      surfaceArea: Number(st.surface_area.toFixed(4)),
      minY: Number(st.min_y.toFixed(6)),
      maxNormErr: Number(st.max_norm_err.toExponential(3)),
      elapsedMs: Number(ms.toFixed(2)),
    };
  }
  checks.push({ name: "catmull_clark_2level_watertight_and_creases", ok: true, detail: subdResults });

  // 3. 3D Surface Nets SDF Polygonizer (+ optional Catmull-Clark smoothing) -> watertight manifold STL!
  const tSdf0 = performance.now();
  const gyroidL1 = eng.polygonizeSdf(0, 14, 1.85, 1); // 14^3 Surface Nets + 1-level Catmull-Clark smooth!
  const csgRaw = eng.polygonizeSdf(1, 18, 1.5, 0);    // 18^3 CSG Cube-minus-3-Cylinders (genus-5 manifold: chi = -8!)
  const sdfMs = performance.now() - tSdf0;
  assert(gyroidL1.stats.naked_edges === 0 && gyroidL1.stats.non_manifold_edges === 0 && gyroidL1.stats.signed_volume > 2.5, "gyroid SDF failed manifold check");
  assert(csgRaw.stats.naked_edges === 0 && csgRaw.stats.non_manifold_edges === 0 && csgRaw.stats.signed_volume > 2.0, "CSG SDF failed manifold check");
  assert(csgRaw.stats.euler_chi < 0, `expected negative Euler chi for multi-hole CSG manifold, got ${csgRaw.stats.euler_chi}`);

  await writeFile(
    new URL("./sdf_gyroid_core_subd.stl", exportsDir),
    exportBinarySTL(gyroidL1.verts, gyroidL1.tris, 18.0, "Teleion Blood SDF SurfaceNets+SubD Gyroid")
  );
  await writeFile(
    new URL("./sdf_csg_manifold.stl", exportsDir),
    exportBinarySTL(csgRaw.verts, csgRaw.tris, 20.0, "Teleion Blood SDF CSG High-Genus Manifold")
  );
  checks.push({
    name: "sdf_3d_surface_nets_watertight_manifolds",
    ok: true,
    detail: {
      elapsedMs: Number(sdfMs.toFixed(2)),
      gyroidSubdL1: {
        verts: gyroidL1.stats.vert_count,
        quads: gyroidL1.stats.face_count,
        tris: gyroidL1.stats.face_count * 2,
        eulerChi: gyroidL1.stats.euler_chi,
        nakedEdges: gyroidL1.stats.naked_edges,
        nonManifoldEdges: gyroidL1.stats.non_manifold_edges,
        signedVolume: Number(gyroidL1.stats.signed_volume.toFixed(4)),
      },
      csgCubeMinus3Cyls: {
        verts: csgRaw.stats.vert_count,
        quads: csgRaw.stats.face_count,
        tris: csgRaw.stats.face_count * 2,
        eulerChi: csgRaw.stats.euler_chi,
        nakedEdges: csgRaw.stats.naked_edges,
        nonManifoldEdges: csgRaw.stats.non_manifold_edges,
        signedVolume: Number(csgRaw.stats.signed_volume.toFixed(4)),
      },
    },
  });

  // 4. Pixel Kernels: Lanczos-3 Resampling + Bilateral Edge-Preserving Denoise + Kodak 2383 OKLab Cap
  const sw = 128, sh = 72;
  const noisy = new Uint8Array(sw * sh * 4);
  const clean = new Uint8Array(sw * sh * 4);
  for (let y = 0; y < sh; y++) {
    for (let x = 0; x < sw; x++) {
      const p = (y * sw + x) * 4;
      // Sharp vertical step edge at x = 64 + neon-saturated magenta patch on right half
      const baseR = x < 64 ? 42 : 242;
      const baseG = x < 64 ? 58 : 24;
      const baseB = x < 64 ? 80 : 228;
      // Deterministic pseudo-noise +-18
      const h = Math.sin(x * 12.9898 + y * 78.233) * 43758.5453;
      const n = ((h - Math.floor(h)) * 2 - 1) * 18;
      clean[p] = baseR; clean[p + 1] = baseG; clean[p + 2] = baseB; clean[p + 3] = 255;
      noisy[p] = Math.max(0, Math.min(255, Math.round(baseR + n)));
      noisy[p + 1] = Math.max(0, Math.min(255, Math.round(baseG + n)));
      noisy[p + 2] = Math.max(0, Math.min(255, Math.round(baseB + n)));
      noisy[p + 3] = 255;
    }
  }
  const denoised = eng.edgePreservingDenoise(noisy, sw, sh, 1.5, 28.0);
  let errBefore = 0, errAfter = 0, edgeJumpAfter = 0;
  for (let y = 4; y < sh - 4; y++) {
    for (let x = 4; x < sw - 4; x++) {
      if (Math.abs(x - 64) <= 2) continue;
      const p = (y * sw + x) * 4;
      errBefore += (noisy[p] - clean[p]) ** 2;
      errAfter += (denoised[p] - clean[p]) ** 2;
    }
    const leftP = (y * sw + 62) * 4;
    const rightP = (y * sw + 66) * 4;
    edgeJumpAfter += Math.abs(denoised[rightP] - denoised[leftP]);
  }
  const rmsBefore = Math.sqrt(errBefore / ((sw - 12) * (sh - 8)));
  const rmsAfter = Math.sqrt(errAfter / ((sw - 12) * (sh - 8)));
  const meanEdgeJump = edgeJumpAfter / (sh - 8);
  assert(rmsAfter < rmsBefore * 0.55, `denoise failed: ${rmsBefore} -> ${rmsAfter}`);
  assert(meanEdgeJump > 175.0, `denoise blurred sharp edge too much: jump=${meanEdgeJump}`);

  const down = eng.resampleLanczos3(clean, sw, sh, 64, 36);
  assert(down.length === 64 * 36 * 4 && down[(18 * 64 + 10) * 4] === 42 && down[(18 * 64 + 50) * 4] === 242, "Lanczos-3 resample mismatch");

  const rawM = eng.evalGuardPixelMetrics(noisy, sw, sh);
  const graded = eng.kodak2383Grade(noisy, sw, sh, 1.08, 0.140);
  const grdM = eng.evalGuardPixelMetrics(graded, sw, sh);
  assert(rawM.oklab_p90 > 0.25 && grdM.oklab_p90 <= 0.145, `Kodak 2383 OKLab cap failed: ${rawM.oklab_p90} -> ${grdM.oklab_p90}`);

  checks.push({
    name: "pixel_lanczos3_bilateral_denoise_and_kodak2383_ap_r14",
    ok: true,
    detail: {
      denoiseNoiseRmsBefore: Number(rmsBefore.toFixed(3)),
      denoiseNoiseRmsAfter: Number(rmsAfter.toFixed(3)),
      edgePreservationJump: Number(meanEdgeJump.toFixed(2)),
      lanczosDownDim: "64x36",
      oklabP90Raw: Number(rawM.oklab_p90.toFixed(4)),
      oklabP90KodakGraded: Number(grdM.oklab_p90.toFixed(4)),
    },
  });

  const receipt = {
    schema_version: "teleion.blood_polygon_pixel_selftest.v1",
    self_test_ok: true,
    elapsed_ms: Number((performance.now() - t0).toFixed(2)),
    wasm_bytes: eng.wasmBytes,
    wasm_sha256: wasmSha256,
    wasm_imports: eng.importCount,
    checks,
  };
  await writeFile(new URL("./build/polygon_pixel_selftest_receipt.json", import.meta.url), JSON.stringify(receipt, null, 2) + "\n", "utf-8");
  console.log(JSON.stringify(receipt, null, 2));
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
