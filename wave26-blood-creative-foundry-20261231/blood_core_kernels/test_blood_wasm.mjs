#!/usr/bin/env node
/**
 * Wave 26-Prep — Automated Node/Wasm Self-Test Suite for All 5 Compiled Blood v0.0.28 Modules
 * Verifies real zero-import `build/teleion_foundry.wasm` execution across:
 *   1. phonk_dsp.blood       (132 BPM TR-808 kick + Memphis cowbell + Float32/Int16 PCM parity)
 *   2. phonk_3d_world.blood  (Curved viaduct spline + 3D tunnel arch mesh + projection + beat wet specular)
 *   3. stylizer_oklab.blood  (RGB<->OKLab round-trip + AP-R14 chroma clamp <= 0.145 + Kodak2383/Cel-PBR RGBA)
 *   4. analyzer_learner.blood (Audio/Frame telemetry + online gradient-descent convergence > 95%)
 *   5. content_factory.blood (Downbeat gapless shot plan + non-overlapping captions + closed-loop tick)
 */

import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { createBloodFoundry } from "./blood_foundry_bridge.mjs";

const DIR = path.dirname(fileURLToPath(import.meta.url));
const WASM_PATH = path.join(DIR, "build", "teleion_foundry.wasm");
const RECEIPT_PATH = path.join(DIR, "build", "wasm_selftest_receipt.json");

function makeSyntheticNeonFrame(w, h) {
  const buf = new Uint8Array(w * h * 4);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const i = (y * w + x) * 4;
      const stripe = ((x >> 2) ^ (y >> 2)) & 1;
      // Deliberately harsh cartoon neon magenta/cyan stripes to prove OKLab clamp + Guard lift
      buf[i + 0] = stripe ? 255 : 18;
      buf[i + 1] = stripe ? 14 : 245;
      buf[i + 2] = stripe ? 235 : 255;
      buf[i + 3] = 255;
    }
  }
  return buf;
}

function runAllTests() {
  const t0 = performance.now();
  const bytes = fs.readFileSync(WASM_PATH);
  const sha256 = crypto.createHash("sha256").update(bytes).digest("hex");
  const foundry = createBloodFoundry(bytes);

  const checks = [];
  const check = (name, ok, detail) => {
    assert.equal(ok, true, `Check failed: ${name} (${JSON.stringify(detail)})`);
    checks.push({ name, ok: true, detail });
  };

  // 1. Pure Zero-Import Wasm & Symbol Table
  check("wasm_zero_imports_and_20_exports", foundry.importCount === 0 && foundry.exportedSymbols.length === 20, {
    importCount: foundry.importCount,
    exportCount: foundry.exportedSymbols.length,
    wasmBytes: bytes.length,
  });

  // 2. phonk_dsp.blood — 1.0s @ 48 kHz 132 BPM Float32 & Int16 PCM + audio analysis
  const sr = 48000;
  const f32 = foundry.dspRenderF32(sr, 0, sr, 132.0, 2.5, 0.58);
  const i16 = foundry.dspRenderI16(sr, 0, sr, 132.0, 2.5, 0.58);
  let maxParityErr = 0;
  for (let i = 0; i < 4096; i++) {
    const err = Math.abs(f32[i] - i16[i] / 32767.0);
    if (err > maxParityErr) maxParityErr = err;
  }
  const audioStats = foundry.analyzeAudio(f32);
  const beat0 = foundry.dspBeatEnergy(0.0, 132.0);
  const beatMid = foundry.dspBeatEnergy(0.22, 132.0);
  check(
    "phonk_dsp_waveform_and_f32_i16_parity",
    audioStats.rms > 0.12 && audioStats.peakDbfs <= -0.3 && maxParityErr < 0.0001 && beat0 > beatMid,
    {
      rms: Number(audioStats.rms.toFixed(4)),
      peakDbfs: Number(audioStats.peakDbfs.toFixed(2)),
      estLufs: Number(audioStats.estLufs.toFixed(2)),
      spectralFlux: Number(audioStats.spectralFlux.toFixed(5)),
      maxParityErr: Number(maxParityErr.toExponential(2)),
      beat0: Number(beat0.toFixed(3)),
      beatMid: Number(beatMid.toFixed(3)),
    }
  );

  // 3. phonk_3d_world.blood — curved spline, 3D arch mesh, camera projection, wet specular
  const rxNear = foundry.worldRoadX(0.0);
  const rxFar = foundry.worldRoadX(-100.0);
  const proj = foundry.worldProject(
    { x: 0.0, y: 1.8, z: 0.0, yaw: 0.0, pitch: -0.04, fov: 38.0, width: 1280, height: 720 },
    [0.0, 1.5, -14.0],
    0.88
  );
  const archVerts = foundry.worldGenerateArchMesh(16, 16, -4.0, 6.0, 1.25, 0.85);
  let maxNormErr = 0;
  for (let v = 0; v < 16 * 17; v++) {
    const nx = archVerts[v * 8 + 3];
    const ny = archVerts[v * 8 + 4];
    const nz = archVerts[v * 8 + 5];
    const nErr = Math.abs(Math.hypot(nx, ny, nz) - 1.0);
    if (nErr > maxNormErr) maxNormErr = nErr;
  }
  const wetLow = foundry.worldWetSpecular(-10.0, 0.25, 0.20, 0.10, 0.0);
  const wetHigh = foundry.worldWetSpecular(-10.0, 0.25, 0.20, 0.95, 0.0);
  check(
    "phonk_3d_world_spline_mesh_projection_specular",
    rxFar < -10.0 && proj !== null && proj.depth > 13.0 && archVerts.length === 16 * 17 * 8 && maxNormErr < 1e-4 && wetHigh[0] > wetLow[0],
    {
      roadX0: Number(rxNear.toFixed(3)),
      roadXFar: Number(rxFar.toFixed(3)),
      projDepth: Number(proj.depth.toFixed(3)),
      archVertCount: 16 * 17,
      maxNormalErr: Number(maxNormErr.toExponential(2)),
      wetLowR: Number(wetLow[0].toFixed(4)),
      wetHighR: Number(wetHigh[0].toFixed(4)),
    }
  );

  // 4. stylizer_oklab.blood — exact round-trip + anti-cartoon chroma clamp <= 0.145 + RGBA buffer pass
  const lab = foundry.rgbToOklab(0.64, 0.49, 0.36);
  const rt = foundry.oklabToRgb(lab.L, lab.a, lab.b);
  const rtErr = Math.max(Math.abs(rt[0] - 0.64), Math.abs(rt[1] - 0.49), Math.abs(rt[2] - 0.36));
  const clampedMagenta = foundry.clampChromaRgb(1.0, 0.0, 1.0, 0.145);
  const magentaAfter = foundry.rgbToOklab(...clampedMagenta);

  const w = 64, h = 64;
  const rawNeon = makeSyntheticNeonFrame(w, h);
  const beforeStats = foundry.analyzeFrameRgba(rawNeon, w, h);
  const styledKodak = foundry.processRgba(rawNeon, w, h, 0, 0.135, 1.15, 0.06);
  const afterKodak = foundry.analyzeFrameRgba(styledKodak, w, h);
  const styledCel = foundry.processRgba(rawNeon, w, h, 1, 0.140, 1.18, 0.04);
  const afterCel = foundry.analyzeFrameRgba(styledCel, w, h);

  check(
    "stylizer_oklab_roundtrip_and_chroma_clamp",
    rtErr < 1e-6 && magentaAfter.C <= 0.146 && beforeStats.oklabP90C > 0.20 && afterKodak.oklabP90C <= 0.145 && afterCel.oklabP90C <= 0.145 && afterKodak.guardProxy > beforeStats.guardProxy,
    {
      roundTripErr: Number(rtErr.toExponential(2)),
      neonMagentaClampedC: Number(magentaAfter.C.toFixed(4)),
      frameBeforeP90: Number(beforeStats.oklabP90C.toFixed(4)),
      frameAfterKodakP90: Number(afterKodak.oklabP90C.toFixed(4)),
      frameAfterCelP90: Number(afterCel.oklabP90C.toFixed(4)),
      guardProxyBefore: Number(beforeStats.guardProxy.toFixed(2)),
      guardProxyAfter: Number(afterKodak.guardProxy.toFixed(2)),
    }
  );

  // 5. analyzer_learner.blood — online gradient descent convergence & OKLab barrier
  let learner = {
    wExposure: 1.44,
    wContrast: 0.84,
    wChromaCap: 0.22,
    wGrain: 0.012,
    wLeadr: 0.36,
    wTempoNorm: 0.18,
    lastLoss: 1.0,
    emaLoss: 1.0,
    steps: 0,
  };
  const target = [1.10, 1.18, 0.120, 0.034, 0.58, 0.62];
  const step0 = foundry.learnerStep(learner, target, 0.14);
  learner = step0.state;
  let lastLoss = step0.loss;
  for (let s = 0; s < 49; s++) {
    const nxt = foundry.learnerStep(learner, target, 0.14);
    learner = nxt.state;
    lastLoss = nxt.loss;
  }
  const dropRatio = 1.0 - lastLoss / step0.loss;
  check(
    "analyzer_learner_online_gd_convergence",
    dropRatio > 0.96 && learner.wChromaCap <= 0.145 && learner.steps === 50,
    {
      initialLoss: Number(step0.loss.toFixed(6)),
      finalLoss: Number(lastLoss.toFixed(6)),
      lossReductionPct: Number((dropRatio * 100).toFixed(2)),
      finalChromaCap: Number(learner.wChromaCap.toFixed(4)),
      steps: learner.steps,
    }
  );

  // 6. content_factory.blood — gapless downbeat shot planning + caption windows + closed-loop tick
  const cfg = { styleId: 0, fps: 24, width: 1920, height: 1080, durationS: 12.0, bpm: 132.0, targetLufs: -16.0, maxOklabC: 0.135 };
  const shots = foundry.factoryPlanShots(cfg);
  let gapless = shots.length >= 3 && shots[0].startFrame === 0 && shots[shots.length - 1].endFrame === 288;
  for (let i = 1; i < shots.length; i++) {
    if (shots[i].startFrame !== shots[i - 1].endFrame) gapless = false;
  }
  let loopLearner = {
    wExposure: 1.38,
    wContrast: 0.88,
    wChromaCap: 0.19,
    wGrain: 0.015,
    wLeadr: 0.40,
    wTempoNorm: 0.25,
    lastLoss: 1.0,
    emaLoss: 1.0,
    steps: 0,
  };
  let firstTickLoss = 0;
  let lastTickLoss = 0;
  let sampleFrame = null;
  let sampleRgb = null;
  for (let f = 0; f < 48; f++) {
    const tick = foundry.factoryClosedLoopTick(cfg, f, loopLearner);
    loopLearner = tick.learner;
    if (f === 0) firstTickLoss = tick.loss;
    lastTickLoss = tick.loss;
    if (f === 12) {
      sampleFrame = tick.frame;
      sampleRgb = tick.rgbPreview;
    }
  }
  check(
    "content_factory_timeline_and_closed_loop",
    gapless && sampleFrame.captionActive === 1 && sampleFrame.captionEndMs > sampleFrame.captionStartMs && lastTickLoss < firstTickLoss * 0.2 && loopLearner.wChromaCap <= 0.145,
    {
      shotCount: shots.length,
      shots,
      sampleFrame12: {
        shotId: sampleFrame.shotId,
        beatIdx: sampleFrame.beatIdx,
        captionCueId: sampleFrame.captionCueId,
        captionWindowMs: [sampleFrame.captionStartMs, sampleFrame.captionEndMs],
        beatEnergy: Number(sampleFrame.beatEnergy.toFixed(3)),
      },
      closedLoopLossBefore: Number(firstTickLoss.toFixed(5)),
      closedLoopLossAfter: Number(lastTickLoss.toFixed(5)),
      sampleRgbPreview: sampleRgb.map((v) => Number(v.toFixed(4))),
    }
  );

  const elapsedMs = Number((performance.now() - t0).toFixed(2));
  const receipt = {
    schema_version: "teleion.blood_wasm_selftest.v1",
    self_test_ok: true,
    elapsed_ms: elapsedMs,
    wasm_bytes: bytes.length,
    wasm_sha256: sha256,
    wasm_imports: foundry.importCount,
    exported_symbols: foundry.exportedSymbols,
    checks,
  };
  fs.writeFileSync(RECEIPT_PATH, JSON.stringify(receipt, null, 2) + "\n", "utf8");
  console.log(JSON.stringify(receipt, null, 2));
}

runAllTests();
