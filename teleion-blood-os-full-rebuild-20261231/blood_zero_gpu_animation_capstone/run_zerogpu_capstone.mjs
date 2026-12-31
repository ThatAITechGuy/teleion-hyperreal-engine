#!/usr/bin/env node
/**
 * Wave 32A — Pure-Node Triple-Blood-Wasm Zero-GPU 3D Animation Runner (`run_zerogpu_capstone.mjs`)
 *
 * Modes:
 *   --self-test    : Pre-baton safe! Runs 3 hero frames (Acts I, II, III) + 1.0s Blood Phonk audio check
 *                    100% inside compiled Blood v0.0.28 Wasm (ZERO GPU, ZERO Chrome, ZERO ffmpeg),
 *                    writing renders/act0{1..3}_*.png and build/zerogpu_selftest_receipt.json.
 *   --render-all   : Baton-gated! Renders all 360 deterministic 640x360 RGBA8 frames + 15.0s Blood Phonk WAV
 *                    to the requested temp directory for Lanczos 1920x1080@24 MP4 encoding.
 */

import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import zlib from "node:zlib";
import { performance } from "node:perf_hooks";
import { fileURLToPath, pathToFileURL } from "node:url";
import { createZeroGpuCapstoneRuntime } from "./zerogpu_scene_engine.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const HOME = os.homedir();
const RENDERS_DIR = path.join(HERE, "renders");
const BUILD_DIR = path.join(HERE, "build");

const UNITY_DIR = path.join(HOME, "projects", "teleion-blood-engine-and-bloodgl-20261231", "teleion_blood_unity_engine");
const BLOODGL_DIR = path.join(HOME, "projects", "teleion-blood-engine-and-bloodgl-20261231", "blood_gl_webgl_runtime");
const PHONK_DIR = path.join(HOME, "projects", "wave26-blood-creative-foundry-20261231", "blood_phonk_music_studio");

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c ^= buf[i];
    for (let k = 0; k < 8; k++) c = (c >>> 1) ^ (0xedb88320 & -(c & 1));
  }
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length, 0);
  const tb = Buffer.from(type, "ascii");
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([tb, data])), 0);
  return Buffer.concat([len, tb, data, crc]);
}

function encodePngRgba(rgba, width, height) {
  const raw = Buffer.alloc(height * (1 + width * 4));
  for (let y = 0; y < height; y++) {
    const rowStart = y * (1 + width * 4);
    raw[rowStart] = 0;
    const srcOff = y * width * 4;
    raw.set(rgba.subarray(srcOff, srcOff + width * 4), rowStart + 1);
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  const idat = zlib.deflateSync(raw, { level: 9 });
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    pngChunk("IHDR", ihdr),
    pngChunk("IDAT", idat),
    pngChunk("IEND", Buffer.alloc(0)),
  ]);
}

function encodeWavStereoI16(left, right, sampleRate = 48000) {
  const n = left.length;
  const dataBytes = n * 4;
  const buf = Buffer.alloc(44 + dataBytes);
  buf.write("RIFF", 0);
  buf.writeUInt32LE(36 + dataBytes, 4);
  buf.write("WAVE", 8);
  buf.write("fmt ", 12);
  buf.writeUInt32LE(16, 16);
  buf.writeUInt16LE(1, 20); // PCM
  buf.writeUInt16LE(2, 22); // stereo
  buf.writeUInt32LE(sampleRate, 24);
  buf.writeUInt32LE(sampleRate * 4, 28);
  buf.writeUInt16LE(4, 32);
  buf.writeUInt16LE(16, 34);
  buf.write("data", 36);
  buf.writeUInt32LE(dataBytes, 40);
  let off = 44;
  for (let i = 0; i < n; i++) {
    const l = Math.max(-1, Math.min(1, left[i]));
    const r = Math.max(-1, Math.min(1, right[i]));
    buf.writeInt16LE(Math.round(l * 32767), off);
    buf.writeInt16LE(Math.round(r * 32767), off + 2);
    off += 4;
  }
  return buf;
}

function stereoCorrelation(left, right) {
  let num = 0, dl = 0, dr = 0;
  for (let i = 0; i < left.length; i++) {
    num += left[i] * right[i];
    dl += left[i] * left[i];
    dr += right[i] * right[i];
  }
  return dl > 1e-12 && dr > 1e-12 ? num / Math.sqrt(dl * dr) : 0;
}

async function bootRuntime() {
  const unityMod = await import(pathToFileURL(path.join(UNITY_DIR, "blood_unity_shim.mjs")).href);
  const bloodGlMod = await import(pathToFileURL(path.join(BLOODGL_DIR, "blood_gl_context.mjs")).href);
  const phonkMod = await import(pathToFileURL(path.join(PHONK_DIR, "blood_phonk_bridge.mjs")).href);

  const unityWasmBytes = fs.readFileSync(path.join(UNITY_DIR, "build", "blood_unity_engine.wasm"));
  const bloodGlWasmBytes = fs.readFileSync(path.join(BLOODGL_DIR, "build", "blood_gl.wasm"));
  const phonkWasmBytes = fs.readFileSync(path.join(PHONK_DIR, "build", "blood_phonk_synth.wasm"));

  return createZeroGpuCapstoneRuntime({
    unityMod,
    bloodGlMod,
    phonkMod,
    unityWasmBytes,
    bloodGlWasmBytes,
    phonkWasmBytes,
    width: 640,
    height: 360,
  });
}

async function runSelfTest() {
  const t0 = performance.now();
  const rt = await bootRuntime();
  try {
    assert.equal(rt.wasmInfo.unityImports, 0);
    assert.equal(rt.wasmInfo.bloodGlImports, 0);
    assert.equal(rt.wasmInfo.phonkImports, 0);

    fs.mkdirSync(RENDERS_DIR, { recursive: true });
    fs.mkdirSync(BUILD_DIR, { recursive: true });

    const heroSpecs = [
      { frame: 36, file: "act01_orbital_drop.png" },
      { frame: 168, file: "act02_kinetic_raycast.png" },
      { frame: 300, file: "act03_harmonic_convergence.png" },
    ];

    const heroResults = [];
    for (const spec of heroSpecs) {
      const out = rt.stepAndRenderFrame(spec.frame);
      assert.ok(out.telemetry.drawnTris >= 400, `Expected rich 3D mesh tris, got ${out.telemetry.drawnTris}`);
      assert.ok(out.telemetry.pixelsShaded >= 50000, `Expected shaded pixels >= 50k, got ${out.telemetry.pixelsShaded}`);
      assert.ok(out.telemetry.raycastHit, `Expected Physics.Raycast hit on frame ${spec.frame}`);
      const png = encodePngRgba(out.rgbaTopDown, out.width, out.height);
      fs.writeFileSync(path.join(RENDERS_DIR, spec.file), png);
      heroResults.push({
        file: `renders/${spec.file}`,
        png_bytes: png.length,
        ...out.telemetry,
      });
    }

    // Verify 3 distinct frames & state hashes across the 3 acts
    assert.notEqual(heroResults[0].stateHash, heroResults[1].stateHash);
    assert.notEqual(heroResults[1].stateHash, heroResults[2].stateHash);
    assert.ok(heroResults[2].totalBounces >= 2, `Expected dynamic bounces >= 2, got ${heroResults[2].totalBounces}`);

    // Verify Blood Phonk 1.0s audio synthesis
    const aud = rt.renderPhonkStereoF32(1.0, 48000, 0);
    const corr = stereoCorrelation(aud.left, aud.right);
    let rmsSq = 0;
    for (let i = 0; i < aud.left.length; i++) rmsSq += aud.left[i] * aud.left[i];
    const rms = Math.sqrt(rmsSq / aud.left.length);
    assert.ok(rms > 0.20, `Expected punchy Blood Phonk RMS > 0.20, got ${rms}`);
    assert.ok(corr >= 0.90, `Expected high stereo mono correlation >= 0.90, got ${corr}`);

    const receipt = {
      schema_version: "wave32a_zerogpu_selftest_v1",
      self_test_ok: true,
      zero_gpu: true,
      triple_blood_wasm: rt.wasmInfo,
      hero_frames: heroResults,
      blood_audio_check: {
        style_id: 0,
        bpm: aud.bpm,
        sample_rate: aud.sampleRate,
        rms: Number(rms.toFixed(4)),
        broadband_corr: Number(corr.toFixed(4)),
      },
      elapsed_ms: Number((performance.now() - t0).toFixed(2)),
    };
    fs.writeFileSync(path.join(BUILD_DIR, "zerogpu_selftest_receipt.json"), JSON.stringify(receipt, null, 2) + "\n", "utf8");
    console.log(
      `[SELF-TEST PASS] Wave 32A Zero-GPU Triple-Blood-Wasm (0 imports across 30A+30B+26A) | ` +
        `3 Acts rendered (${heroResults.map((h) => `${h.drawnTris}t/${h.rasterMs}ms`).join(", ")}) | ` +
        `Bounces=${heroResults[2].totalBounces} | Raycast=3/3 | Phonk RMS=${rms.toFixed(3)} corr=${corr.toFixed(4)} in ${receipt.elapsed_ms}ms`
    );
  } finally {
    rt.dispose();
  }
}

async function runRenderAll(outDir) {
  const t0 = performance.now();
  fs.mkdirSync(outDir, { recursive: true });
  fs.mkdirSync(RENDERS_DIR, { recursive: true });
  const rt = await bootRuntime();
  try {
    const rawStreamPath = path.join(outDir, "frames_640x360_rgba.raw");
    const wavPath = path.join(outDir, "blood_phonk_15s.wav");
    const fd = fs.openSync(rawStreamPath, "w");

    const heroMap = new Map([
      [36, "act01_orbital_drop.png"],
      [168, "act02_kinetic_raycast.png"],
      [300, "act03_harmonic_convergence.png"],
    ]);

    const perFrameMs = [];
    const stripFrames = [];
    const stripSet = new Set([0, 60, 120, 180, 240, 320]);
    const heroTelemetry = [];

    for (let fi = 0; fi < 360; fi++) {
      const out = rt.stepAndRenderFrame(fi);
      fs.writeSync(fd, out.rgbaTopDown);
      perFrameMs.push(out.telemetry.totalMs);
      if (heroMap.has(fi)) {
        const png = encodePngRgba(out.rgbaTopDown, out.width, out.height);
        const fname = heroMap.get(fi);
        fs.writeFileSync(path.join(RENDERS_DIR, fname), png);
        heroTelemetry.push({ file: `renders/${fname}`, ...out.telemetry });
      }
      if (stripSet.has(fi)) {
        const png = encodePngRgba(out.rgbaTopDown, out.width, out.height);
        const sf = path.join(outDir, `strip_${String(fi).padStart(3, "0")}.png`);
        fs.writeFileSync(sf, png);
        stripFrames.push(sf);
      }
    }
    fs.closeSync(fd);

    // Synthesize exact 15.000s stereo Phonk audio straight from blood_phonk_synth.wasm!
    const tAud0 = performance.now();
    const aud = rt.renderPhonkStereoF32(15.0, 48000, 0);
    const wavBuf = encodeWavStereoI16(aud.left, aud.right, 48000);
    fs.writeFileSync(wavPath, wavBuf);
    const audMs = performance.now() - tAud0;

    const meanFrameMs = perFrameMs.reduce((a, b) => a + b, 0) / perFrameMs.length;
    const summary = {
      ok: true,
      frames: 360,
      width: 640,
      height: 360,
      raw_stream: rawStreamPath,
      wav_path: wavPath,
      strip_pngs: stripFrames,
      mean_frame_ms: Number(meanFrameMs.toFixed(2)),
      audio_synth_15s_ms: Number(audMs.toFixed(2)),
      hero_telemetry: heroTelemetry,
      final_telemetry: rt.getLastTelemetry(),
      triple_blood_wasm: rt.wasmInfo,
      total_ms: Number((performance.now() - t0).toFixed(2)),
    };
    fs.writeFileSync(path.join(outDir, "node_render_summary.json"), JSON.stringify(summary, null, 2) + "\n", "utf8");
    console.log(
      `[NODE RENDER PASS] 360 pure-Blood zero-GPU frames (mean ${summary.mean_frame_ms} ms/f) + 15s Blood Phonk WAV (${summary.audio_synth_15s_ms} ms) in ${(summary.total_ms / 1000).toFixed(2)}s`
    );
  } finally {
    rt.dispose();
  }
}

const args = process.argv.slice(2);
if (args.includes("--self-test")) {
  await runSelfTest();
} else if (args.includes("--render-all")) {
  const idx = args.indexOf("--render-all");
  const outDir = args[idx + 1];
  if (!outDir) {
    console.error("Usage: node run_zerogpu_capstone.mjs --render-all <out_dir>");
    process.exit(2);
  }
  await runRenderAll(outDir);
} else {
  console.error("Usage: node run_zerogpu_capstone.mjs --self-test | --render-all <out_dir>");
  process.exit(1);
}
