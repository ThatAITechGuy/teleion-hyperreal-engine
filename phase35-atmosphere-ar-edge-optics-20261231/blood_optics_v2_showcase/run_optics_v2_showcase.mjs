#!/usr/bin/env node
// Wave 35C — Pure-Blood Zero-GPU Atmospheric Mist, AR Grazing Roll-Off & Edge-Feathering Showcase Runner
// Runs `blood_optics_v2.wasm` (0 imports, ZERO GPU!) on:
//   1. Wave 30B `blood_gl_pure_software_render.png` (640x360)
//   2. Wave 31B `blood_photon_materials_pathtrace.png` (512x288)
//   3. Brand-New 512x288 Pure-Blood Volumetric "Atmospheric Mist & Soft-Edge Monolith Temple" (Before vs After)

import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { performance } from "node:perf_hooks";
import { fileURLToPath } from "node:url";
import zlib from "node:zlib";

import { createBloodOpticsV2, EXPECTED_EXPORTS } from "./blood_optics_v2_bridge.mjs";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const WASM_PATH = path.join(__dirname, "build", "blood_optics_v2.wasm");
const RENDERS_DIR = path.join(__dirname, "renders");
const RECEIPT_PATH = path.join(__dirname, "build", "optics_v2_wasm_receipt.json");

// Pure Node stdlib PNG CRC32 + Encoder/Decoder (supports 8-bit RGB & RGBA, all 5 PNG filter types)
const CRC_TABLE = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n += 1) {
    let c = n;
    for (let k = 0; k < 8; k += 1) c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
    t[n] = c >>> 0;
  }
  return t;
})();

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i += 1) c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type, data) {
  const typeBuf = Buffer.from(type, "ascii");
  const lenBuf = Buffer.alloc(4);
  lenBuf.writeUInt32BE(data.length, 0);
  const crcInput = Buffer.concat([typeBuf, data]);
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(crcInput), 0);
  return Buffer.concat([lenBuf, typeBuf, data, crcBuf]);
}

function encodePngRgba(rgba, w, h) {
  const stride = w * 4;
  const raw = Buffer.alloc((stride + 1) * h);
  for (let y = 0; y < h; y += 1) {
    raw[y * (stride + 1)] = 0;
    raw.set(rgba.subarray(y * stride, (y + 1) * stride), y * (stride + 1) + 1);
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8; // 8-bit
  ihdr[9] = 6; // RGBA
  ihdr[10] = 0; ihdr[11] = 0; ihdr[12] = 0;
  const idat = zlib.deflateSync(raw, { level: 6 });
  const sig = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  return Buffer.concat([sig, pngChunk("IHDR", ihdr), pngChunk("IDAT", idat), pngChunk("IEND", Buffer.alloc(0))]);
}

function paeth(a, b, c) {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  return pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
}

function decodePngToRgba(filePath) {
  const buf = fs.readFileSync(filePath);
  assert.equal(buf[0], 137); assert.equal(buf[1], 80); assert.equal(buf[2], 78); assert.equal(buf[3], 71);
  let pos = 8;
  let w = 0; let h = 0; let bitDepth = 0; let colorType = 0;
  const idats = [];
  while (pos < buf.length) {
    const len = buf.readUInt32BE(pos);
    const type = buf.subarray(pos + 4, pos + 8).toString("ascii");
    const data = buf.subarray(pos + 8, pos + 8 + len);
    pos += 12 + len;
    if (type === "IHDR") {
      w = data.readUInt32BE(0);
      h = data.readUInt32BE(4);
      bitDepth = data[8];
      colorType = data[9];
    } else if (type === "IDAT") {
      idats.push(data);
    } else if (type === "IEND") {
      break;
    }
  }
  assert.equal(bitDepth, 8, `Unsupported PNG bit depth ${bitDepth}`);
  const bpp = colorType === 6 ? 4 : colorType === 2 ? 3 : 0;
  assert.ok(bpp === 3 || bpp === 4, `Unsupported PNG colorType ${colorType}`);
  const raw = zlib.inflateSync(Buffer.concat(idats));
  const stride = w * bpp;
  const recon = new Uint8Array(h * stride);
  for (let y = 0; y < h; y += 1) {
    const f = raw[y * (stride + 1)];
    const rowOff = y * stride;
    const prevOff = (y - 1) * stride;
    for (let x = 0; x < stride; x += 1) {
      const xVal = raw[y * (stride + 1) + 1 + x];
      const a = x >= bpp ? recon[rowOff + x - bpp] : 0;
      const b = y > 0 ? recon[prevOff + x] : 0;
      const c = (x >= bpp && y > 0) ? recon[prevOff + x - bpp] : 0;
      let val = xVal;
      if (f === 1) val = (xVal + a) & 0xff;
      else if (f === 2) val = (xVal + b) & 0xff;
      else if (f === 3) val = (xVal + ((a + b) >> 1)) & 0xff;
      else if (f === 4) val = (xVal + paeth(a, b, c)) & 0xff;
      recon[rowOff + x] = val;
    }
  }
  if (bpp === 4) return { w, h, rgba: recon };
  const rgba = new Uint8Array(w * h * 4);
  for (let i = 0; i < w * h; i += 1) {
    rgba[i * 4] = recon[i * 3];
    rgba[i * 4 + 1] = recon[i * 3 + 1];
    rgba[i * 4 + 2] = recon[i * 3 + 2];
    rgba[i * 4 + 3] = 255;
  }
  return { w, h, rgba };
}

function makeSideBySideRgba(leftRgba, rightRgba, w, h, gap = 6) {
  const outW = w * 2 + gap;
  const out = new Uint8Array(outW * h * 4);
  for (let y = 0; y < h; y += 1) {
    for (let x = 0; x < w; x += 1) {
      const s = (y * w + x) * 4;
      const dL = (y * outW + x) * 4;
      const dR = (y * outW + (w + gap + x)) * 4;
      out[dL] = leftRgba[s]; out[dL + 1] = leftRgba[s + 1]; out[dL + 2] = leftRgba[s + 2]; out[dL + 3] = 255;
      out[dR] = rightRgba[s]; out[dR + 1] = rightRgba[s + 1]; out[dR + 2] = rightRgba[s + 2]; out[dR + 3] = 255;
    }
    for (let g = 0; g < gap; g += 1) {
      const dg = (y * outW + (w + g)) * 4;
      out[dg] = 24; out[dg + 1] = 28; out[dg + 2] = 36; out[dg + 3] = 255;
    }
  }
  return { w: outW, h, rgba: out };
}

function dropPct(before, after) {
  if (before <= 1e-9) return 100.0;
  return ((before - after) / before) * 100.0;
}

async function main() {
  fs.mkdirSync(RENDERS_DIR, { recursive: true });
  const wasmBytes = fs.readFileSync(WASM_PATH);
  const wasmSha256 = crypto.createHash("sha256").update(wasmBytes).digest("hex");
  const bov2 = await createBloodOpticsV2(wasmBytes);
  assert.equal(bov2.importsCount, 0);
  assert.deepEqual(bov2.exportNames, [...EXPECTED_EXPORTS].sort());

  const home = os.homedir();
  const path30b = path.join(home, "projects", "teleion-blood-engine-and-bloodgl-20261231", "blood_gl_webgl_runtime", "renders", "blood_gl_pure_software_render.png");
  const path31b = path.join(home, "projects", "teleion-blood-os-full-rebuild-20261231", "blood_photon_and_materials_science", "renders", "blood_photon_materials_pathtrace.png");

  const results = [];

  // 1. Wave 30B Pure-Blood Software Render -> AP-R17 AR Edge-Feather + Shadow-Preserving Mist Pass
  const img30b = decodePngToRgba(path30b);
  const m30bBefore = bov2.measureEdgeGlare(img30b.rgba, img30b.w, img30b.h);
  const t0 = performance.now();
  const after30b = bov2.applyArEdgeFeather(img30b.rgba, img30b.w, img30b.h, {
    arDamp: 0.85,
    featherStrength: 0.85,
    knee: 0.76,
    ceiling: 0.872,
    halation: 0.34,
    atmMist: 0.22,
  });
  const ms30b = performance.now() - t0;
  const m30bAfter = bov2.measureEdgeGlare(after30b, img30b.w, img30b.h);
  fs.writeFileSync(path.join(RENDERS_DIR, "s1_bloodgl_30b_after.png"), encodePngRgba(after30b, img30b.w, img30b.h));
  const cmp30b = makeSideBySideRgba(img30b.rgba, after30b, img30b.w, img30b.h);
  fs.writeFileSync(path.join(RENDERS_DIR, "s1_bloodgl_30b_before_vs_after.png"), encodePngRgba(cmp30b.rgba, cmp30b.w, cmp30b.h));
  results.push({
    id: "s1_bloodgl_30b",
    title: "Wave 30B Zero-GPU BloodGL Software Render",
    width: img30b.w,
    height: img30b.h,
    wasm_ms: Number(ms30b.toFixed(2)),
    after_file: "renders/s1_bloodgl_30b_after.png",
    comparison_file: "renders/s1_bloodgl_30b_before_vs_after.png",
    before: m30bBefore,
    after: m30bAfter,
    glare_drop_pct: Number(dropPct(m30bBefore.edge_white_glare_ratio, m30bAfter.edge_white_glare_ratio).toFixed(2)),
  });

  // 2. Wave 31B Pure-Blood Spectral Photon Pathtrace -> AP-R17 AR Edge-Feather + Mist Pass
  const img31b = decodePngToRgba(path31b);
  const m31bBefore = bov2.measureEdgeGlare(img31b.rgba, img31b.w, img31b.h);
  const t1 = performance.now();
  const after31b = bov2.applyArEdgeFeather(img31b.rgba, img31b.w, img31b.h, {
    arDamp: 0.85,
    featherStrength: 0.85,
    knee: 0.76,
    ceiling: 0.872,
    halation: 0.42,
    atmMist: 0.34,
  });
  const ms31b = performance.now() - t1;
  const m31bAfter = bov2.measureEdgeGlare(after31b, img31b.w, img31b.h);
  fs.writeFileSync(path.join(RENDERS_DIR, "s2_photon_31b_after.png"), encodePngRgba(after31b, img31b.w, img31b.h));
  const cmp31b = makeSideBySideRgba(img31b.rgba, after31b, img31b.w, img31b.h);
  fs.writeFileSync(path.join(RENDERS_DIR, "s2_photon_31b_before_vs_after.png"), encodePngRgba(cmp31b.rgba, cmp31b.w, cmp31b.h));
  results.push({
    id: "s2_photon_31b",
    title: "Wave 31B Zero-GPU Spectral Photon Pathtrace",
    width: img31b.w,
    height: img31b.h,
    wasm_ms: Number(ms31b.toFixed(2)),
    after_file: "renders/s2_photon_31b_after.png",
    comparison_file: "renders/s2_photon_31b_before_vs_after.png",
    before: m31bBefore,
    after: m31bAfter,
    glare_drop_pct: Number(dropPct(m31bBefore.edge_white_glare_ratio, m31bAfter.edge_white_glare_ratio).toFixed(2)),
  });

  // 3. Brand-New 512x288 Pure-Blood Zero-GPU Volumetric "Atmospheric Mist & Soft-Edge Vaulted Monolith Sanctum"
  const mw = 512;
  const mh = 288;
  const t2a = performance.now();
  const monoBefore = bov2.renderMonolithTemple(mw, mh, { enableArOptics: 0, seed: 35 });
  const msMonoBefore = performance.now() - t2a;

  const t2b = performance.now();
  const monoAfterVol = bov2.renderMonolithTemple(mw, mh, { enableArOptics: 1, seed: 35 });
  const monoAfter = bov2.applyArEdgeFeather(monoAfterVol, mw, mh, {
    arDamp: 0.85,
    featherStrength: 0.82,
    knee: 0.76,
    ceiling: 0.872,
    halation: 0.42,
    atmMist: 0.14,
  });
  const msMonoAfter = performance.now() - t2b;

  const mMonoBefore = bov2.measureEdgeGlare(monoBefore, mw, mh);
  const mMonoAfter = bov2.measureEdgeGlare(monoAfter, mw, mh);
  fs.writeFileSync(path.join(RENDERS_DIR, "s3_monolith_temple_before.png"), encodePngRgba(monoBefore, mw, mh));
  fs.writeFileSync(path.join(RENDERS_DIR, "s3_monolith_temple_after.png"), encodePngRgba(monoAfter, mw, mh));
  const cmpMono = makeSideBySideRgba(monoBefore, monoAfter, mw, mh);
  fs.writeFileSync(path.join(RENDERS_DIR, "s3_monolith_temple_before_vs_after.png"), encodePngRgba(cmpMono.rgba, cmpMono.w, cmpMono.h));
  results.push({
    id: "s3_monolith_temple",
    title: "Wave 35C Pure-Blood Zero-GPU Atmospheric Mist & Soft-Edge Monolith Temple",
    width: mw,
    height: mh,
    wasm_before_ms: Number(msMonoBefore.toFixed(2)),
    wasm_after_ms: Number(msMonoAfter.toFixed(2)),
    before_file: "renders/s3_monolith_temple_before.png",
    after_file: "renders/s3_monolith_temple_after.png",
    comparison_file: "renders/s3_monolith_temple_before_vs_after.png",
    before: mMonoBefore,
    after: mMonoAfter,
    glare_drop_pct: Number(dropPct(mMonoBefore.edge_white_glare_ratio, mMonoAfter.edge_white_glare_ratio).toFixed(2)),
  });

  // Strict AP-R17 quantitative check: >= 75% reduction in edge_white_glare_ratio across ALL 3 targets!
  for (const r of results) {
    assert.ok(r.before.edge_white_count >= 10, `${r.id} before render must have measurable white edge glare (${r.before.edge_white_count})`);
    assert.ok(r.glare_drop_pct >= 75.0, `${r.id} glare drop ${r.glare_drop_pct}% < 75.0%`);
    assert.ok(r.after.edge_luma_p99 < 225.0, `${r.id} after edge_luma_p99=${r.after.edge_luma_p99} >= 225`);
  }

  const receipt = {
    schema_version: "teleion.blood_optics_v2_showcase.v1",
    self_test_ok: true,
    node_version: process.version,
    wasm_file: "build/blood_optics_v2.wasm",
    wasm_bytes: wasmBytes.length,
    wasm_sha256: wasmSha256,
    wasm_imports: bov2.importsCount,
    wasm_exports: bov2.exportNames,
    targets_verified: results.length,
    targets: results,
  };
  fs.writeFileSync(RECEIPT_PATH, JSON.stringify(receipt, null, 2) + "\n", "utf8");
  console.log(JSON.stringify(receipt, null, 2));
}

main().catch((err) => {
  console.error("OPTICS V2 SHOWCASE FAILED:", err);
  process.exit(1);
});
