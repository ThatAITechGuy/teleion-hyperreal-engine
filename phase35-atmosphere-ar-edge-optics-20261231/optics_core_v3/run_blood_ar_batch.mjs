// Wave 35A — Node.js Runner & Self-Test for `blood_ar_atmosphere.wasm` + `cinema_core_v3_optics.js`
// Mode 1: `--self-test` verifies Wasm 0-import ABI, synthetic glare reduction, and v3 Three.js optics exports.
// Mode 2: `--process <in.raw> <out.raw> <w> <h> <fog> <feather> <knee> <ceil> <hal> <oklab>` processes an RGBA buffer.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { loadArAtmosphereWasm } from './blood_ar_atmosphere_bridge.mjs';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

function assert(cond, msg) {
  if (!cond) throw new Error(`ASSERTION FAILED: ${msg}`);
}

async function runSelfTest() {
  const wasmPath = path.join(__dirname, 'build', 'blood_ar_atmosphere.wasm');
  const engine = await loadArAtmosphereWasm(fs.readFileSync(wasmPath));
  assert(engine.importsCount === 0, `Expected 0 imports, got ${engine.importsCount}`);
  assert(engine.exportsList.includes('baa_measure_edge_glare'), 'Missing baa_measure_edge_glare');
  assert(engine.exportsList.includes('baa_apply_ap_r17_optics'), 'Missing baa_apply_ap_r17_optics');

  // Verify cinema_core_v3_optics.js defines all required Wave 35A Three.js exports & GLSL hooks
  const v3Src = fs.readFileSync(path.join(__dirname, 'cinema_core_v3_optics.js'), 'utf-8');
  for (const sym of [
    'export function applyAntiReflectionGrazingPatch',
    'export class VolumetricAtmospherePass',
    'export class AntiGlareEdgeFeatherPass',
    'export function createAtmosphereArPostProcessing',
    'uArGrazingDamp',
    'uSpecAaStrength',
    'uMaxGrazingF0',
    'hgPhase',
    'softKnee',
    'uSplitWipeX',
  ]) {
    assert(v3Src.includes(sym), `cinema_core_v3_optics.js missing required symbol/hook: ${sym}`);
  }
  assert(!v3Src.includes('http://') && !v3Src.includes('https://'), 'cinema_core_v3_optics.js must have 0 external CDNs');

  // Synthetic 64x64 harsh white metallic edge stress test
  const w = 64;
  const h = 64;
  const raw = new Uint8Array(w * h * 4);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const o = (y * w + x) * 4;
      const isEdge = x === 31 || x === 32 || y === 31;
      const v = isEdge ? 255 : 24;
      raw[o] = v;
      raw[o + 1] = v;
      raw[o + 2] = v;
      raw[o + 3] = 255;
    }
  }
  const before = engine.measureEdgeGlare(raw, w, h);
  const res = engine.applyApR17Optics(raw, w, h, {
    fogStrength: 0.14,
    featherStrength: 0.85,
    knee: 0.72,
    ceiling: 0.865,
    halationStrength: 0.18,
    oklabCap: 0.140,
  });
  const after = engine.measureEdgeGlare(res.rgba, w, h);
  const dropPct = before.edge_white_glare_ratio > 0
    ? (1.0 - after.edge_white_glare_ratio / before.edge_white_glare_ratio) * 100.0
    : 100.0;
  assert(before.edge_white_glare_ratio > 0.20, `Synthetic test before glare too low: ${before.edge_white_glare_ratio}`);
  assert(dropPct >= 90.0, `Expected >= 90% glare drop on synthetic bevel, got ${dropPct.toFixed(2)}%`);
  assert(after.edge_luma_p99 < 224.0, `After edge P99 still clipped: ${after.edge_luma_p99}`);

  const receipt = {
    schema_version: 'teleion.optics_core_v3_selftest.v1',
    phase: '35A',
    ok: true,
    wasm_imports: engine.importsCount,
    wasm_exports: engine.exportsList,
    cinema_core_v3_exports_verified: [
      'applyAntiReflectionGrazingPatch',
      'VolumetricAtmospherePass',
      'AntiGlareEdgeFeatherPass',
      'createAtmosphereArPostProcessing',
    ],
    synthetic_bevel_test: {
      before_glare_ratio: Number(before.edge_white_glare_ratio.toFixed(5)),
      after_glare_ratio: Number(after.edge_white_glare_ratio.toFixed(5)),
      glare_reduction_pct: Number(dropPct.toFixed(2)),
      before_edge_p99: before.edge_luma_p99,
      after_edge_p99: after.edge_luma_p99,
      wasm_apply_ms: res.elapsed_ms,
    },
  };
  fs.writeFileSync(
    path.join(__dirname, 'build', 'optics_v3_node_selftest.json'),
    JSON.stringify(receipt, null, 2) + '\n'
  );
  console.log(JSON.stringify(receipt, null, 2));
}

async function runProcess(args) {
  const [inRaw, outRaw, wStr, hStr, fogStr, fthStr, kneeStr, ceilStr, halStr, capStr] = args;
  const w = Number(wStr);
  const h = Number(hStr);
  const wasmPath = path.join(__dirname, 'build', 'blood_ar_atmosphere.wasm');
  const engine = await loadArAtmosphereWasm(fs.readFileSync(wasmPath));
  const rgbaIn = new Uint8Array(fs.readFileSync(inRaw));
  const before = engine.measureEdgeGlare(rgbaIn, w, h);
  const out = engine.applyApR17Optics(rgbaIn, w, h, {
    fogStrength: Number(fogStr),
    featherStrength: Number(fthStr),
    knee: Number(kneeStr),
    ceiling: Number(ceilStr),
    halationStrength: Number(halStr),
    oklabCap: Number(capStr),
  });
  const after = engine.measureEdgeGlare(out.rgba, w, h);
  fs.writeFileSync(outRaw, out.rgba);
  console.log(JSON.stringify({
    ok: true,
    width: w,
    height: h,
    wasm_apply_ms: out.elapsed_ms,
    before,
    after,
  }));
}

async function main() {
  const args = process.argv.slice(2);
  if (args[0] === '--process') {
    await runProcess(args.slice(1));
  } else {
    await runSelfTest();
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
