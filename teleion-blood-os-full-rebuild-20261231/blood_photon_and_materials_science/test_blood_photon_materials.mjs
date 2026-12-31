// Wave 31B — Node.js Self-Test & Pure-Blood Multi-Bounce Spectral Pathtracer Proof Runner
// Verifies all physical materials-science invariants inside compiled `blood_photon_materials.wasm`
// and renders a real 512x288 PNG directly out of Blood Wasm (ZERO GPU!).

import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';
import {
  loadPhotonMaterialsWasm,
  CONDUCTOR_METALS,
  SELLMEIER_DIELECTRICS,
} from './blood_photon_bridge.mjs';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

function assert(cond, msg) {
  if (!cond) throw new Error(`ASSERTION FAILED: ${msg}`);
}

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c ^= buf[i];
    for (let k = 0; k < 8; k++) {
      c = (c >>> 1) ^ (0xedb88320 & -(c & 1));
    }
  }
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(typeStr, data) {
  const typeBuf = Buffer.from(typeStr, 'ascii');
  const lenBuf = Buffer.alloc(4);
  lenBuf.writeUInt32BE(data.length, 0);
  const crcBuf = Buffer.alloc(4);
  const body = Buffer.concat([typeBuf, data]);
  crcBuf.writeUInt32BE(crc32(body), 0);
  return Buffer.concat([lenBuf, body, crcBuf]);
}

function encodePngRGBA(width, height, rgba) {
  const stride = width * 4;
  const raw = Buffer.alloc((stride + 1) * height);
  for (let y = 0; y < height; y++) {
    const rowOut = y * (stride + 1);
    raw[rowOut] = 0; // filter None
    Buffer.from(rgba.buffer, rgba.byteOffset + y * stride, stride).copy(raw, rowOut + 1);
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;
  const compressed = zlib.deflateSync(raw, { level: 6 });
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    pngChunk('IHDR', ihdr),
    pngChunk('IDAT', compressed),
    pngChunk('IEND', Buffer.alloc(0)),
  ]);
}

async function main() {
  const wasmPath = path.join(__dirname, 'build', 'blood_photon_materials.wasm');
  const wasmBytes = fs.readFileSync(wasmPath);
  const engine = await loadPhotonMaterialsWasm(wasmBytes);

  assert(engine.importsCount === 0, `expected 0 imports, got ${engine.importsCount}`);
  for (const req of [
    'bpm_eval_conductor',
    'bpm_eval_thin_film',
    'bpm_eval_sellmeier',
    'bpm_eval_cie1931',
    'bpm_xyz_to_srgb_oklab',
    'bpm_render_pathtrace',
    'bpm_bilateral_denoise',
  ]) {
    assert(engine.exportsList.includes(req), `missing export ${req}`);
  }

  // 1. Complex Conductor Fresnel F(theta, n+ik) across all 5 metals
  const auRed = engine.evalConductor(CONDUCTOR_METALS.GOLD_24K, 650, 1.0, 0.15, 0.01);
  const auBlue = engine.evalConductor(CONDUCTOR_METALS.GOLD_24K, 450, 1.0, 0.15, 0.01);
  const auGrazing = engine.evalConductor(CONDUCTOR_METALS.GOLD_24K, 450, 0.05, 0.15, 0.01);
  assert(auRed.fresnel > 0.90 && auBlue.fresnel < 0.48, `Au Fresnel invalid: red=${auRed.fresnel}, blue=${auBlue.fresnel}`);
  assert(auGrazing.fresnel > 0.85, `Au grazing Fresnel must approach 1: ${auGrazing.fresnel}`);

  const cuRed = engine.evalConductor(CONDUCTOR_METALS.COPPER, 660, 1.0, 0.19, 0.01);
  const cuGreen = engine.evalConductor(CONDUCTOR_METALS.COPPER, 510, 1.0, 0.19, 0.01);
  assert(cuRed.fresnel > 0.88 && cuRed.fresnel > cuGreen.fresnel + 0.25, `Cu edge invalid: ${cuRed.fresnel} vs ${cuGreen.fresnel}`);

  const ag550 = engine.evalConductor(CONDUCTOR_METALS.SILVER, 550, 1.0, 0.08, 0.005);
  assert(ag550.fresnel > 0.93, `Ag reflectance invalid: ${ag550.fresnel}`);

  const ti550 = engine.evalConductor(CONDUCTOR_METALS.TITANIUM, 550, 1.0, 0.18, 0.015);
  assert(ti550.fresnel > 0.48 && ti550.fresnel < 0.68, `Ti reflectance invalid: ${ti550.fresnel}`);

  const bluedBlue = engine.evalConductor(CONDUCTOR_METALS.HEAT_BLUED_STEEL, 460, 1.0, 0.16, 0.01);
  const bluedYellow = engine.evalConductor(CONDUCTOR_METALS.HEAT_BLUED_STEEL, 580, 1.0, 0.16, 0.01);
  assert(Math.abs(bluedBlue.fresnel - bluedYellow.fresnel) > 0.05, 'Heat-blued steel must exhibit oxide interference');

  // 2. Exact Airy Thin-Film Optical Interference (MgF2 AR on sapphire + TiO2 iridescent shift)
  const bareSapphire = Math.pow((1.0 - 1.77) / (1.0 + 1.77), 2);
  const arMgF2 = engine.evalThinFilm(1.0, 550.0, 550.0 / (4.0 * 1.38), 1.38, 1.77, 0.0);
  assert(arMgF2 < bareSapphire * 0.25, `Quarter-wave MgF2 AR failed: ${arMgF2} vs bare ${bareSapphire}`);

  const tio2Thin = engine.evalThinFilm(0.95, 520.0, 110.0, 2.38, ti550.ior_n, ti550.extinction_k);
  const tio2Thick = engine.evalThinFilm(0.95, 520.0, 165.0, 2.38, ti550.ior_n, ti550.extinction_k);
  assert(Math.abs(tio2Thin - tio2Thick) > 0.12, `TiO2 interference phase shift too weak: ${tio2Thin} vs ${tio2Thick}`);

  // 3. Exact Sellmeier Optical Dispersion n(lambda)
  const nBk7 = engine.evalSellmeier(SELLMEIER_DIELECTRICS.BK7_CROWN_GLASS, 587.6);
  const nQtz = engine.evalSellmeier(SELLMEIER_DIELECTRICS.OPTICAL_QUARTZ, 587.6);
  const nRuby = engine.evalSellmeier(SELLMEIER_DIELECTRICS.SYNTHETIC_RUBY, 587.6);
  const nDia = engine.evalSellmeier(SELLMEIER_DIELECTRICS.CVD_DIAMOND, 587.6);
  assert(Math.abs(nBk7 - 1.5168) < 0.002, `BK7 n_d mismatch: ${nBk7}`);
  assert(Math.abs(nQtz - 1.4585) < 0.002, `Quartz n_d mismatch: ${nQtz}`);
  assert(Math.abs(nRuby - 1.7682) < 0.003, `Ruby n_d mismatch: ${nRuby}`);
  assert(Math.abs(nDia - 2.4173) < 0.005, `Diamond n_d mismatch: ${nDia}`);

  const diaDisp =
    engine.evalSellmeier(SELLMEIER_DIELECTRICS.CVD_DIAMOND, 430.0) -
    engine.evalSellmeier(SELLMEIER_DIELECTRICS.CVD_DIAMOND, 680.0);
  const bk7Disp =
    engine.evalSellmeier(SELLMEIER_DIELECTRICS.BK7_CROWN_GLASS, 430.0) -
    engine.evalSellmeier(SELLMEIER_DIELECTRICS.BK7_CROWN_GLASS, 680.0);
  assert(diaDisp > 0.035 && diaDisp > bk7Disp * 2.5, `Diamond fire dispersion invalid: ${diaDisp} vs BK7 ${bk7Disp}`);

  // 4. Dupuy LEADR broadening, GGX NDF, Smith G2, CIE 1931 & OKLab clamp
  assert(Math.abs(auRed.leadr_alpha - Math.sqrt(0.15 * 0.15 + 0.01)) < 1e-6, 'LEADR roughness mismatch');
  assert(auRed.ggx_d > 0 && Number.isFinite(auRed.ggx_d), 'GGX NDF invalid');
  assert(auRed.smith_g2 > 0 && auRed.smith_g2 <= 1.0, 'Smith G2 invalid');
  const cie555 = engine.evalCIE1931(555.0);
  assert(cie555.y > 0.92 && cie555.y < 1.06, `CIE 1931 y(555nm) invalid: ${cie555.y}`);
  const neonClamped = engine.xyzToSrgbOklab(0.12, 0.04, 1.85, 0.145);
  assert(neonClamped.r >= 0 && neonClamped.b > neonClamped.r, 'OKLab clamped RGB invalid');

  // 5. Render full 512x288 multi-bounce 8-wavelength spectral raytraced PNG directly inside Blood Wasm!
  const render = engine.renderSpectralPathtrace(512, 288, 6, 0.132);
  let sumLuma = 0;
  let nonDark = 0;
  for (let i = 0; i < render.rgba.length; i += 4) {
    const l = 0.2126 * render.rgba[i] + 0.7152 * render.rgba[i + 1] + 0.0722 * render.rgba[i + 2];
    sumLuma += l;
    if (l > 12) nonDark++;
  }
  const meanLuma = sumLuma / (render.width * render.height);
  const nonDarkRatio = nonDark / (render.width * render.height);
  assert(meanLuma > 18 && meanLuma < 200, `Rendered luma out of bounds: ${meanLuma}`);
  assert(nonDarkRatio > 0.40, `Rendered frame too empty: ${nonDarkRatio}`);

  const rendersDir = path.join(__dirname, 'renders');
  fs.mkdirSync(rendersDir, { recursive: true });
  const pngPath = path.join(rendersDir, 'blood_photon_materials_pathtrace.png');
  const pngBuf = encodePngRGBA(render.width, render.height, render.rgba);
  fs.writeFileSync(pngPath, pngBuf);

  const rgbaHash = crypto.createHash('sha256').update(render.rgba).digest('hex').slice(0, 16);
  const receipt = {
    schema_version: 'teleion.blood_photon_materials_selftest.v1',
    phase: '31B',
    ok: true,
    wasm_imports: engine.importsCount,
    wasm_exports_count: engine.exportsList.length,
    physics_verified: {
      au_fresnel_650nm: Number(auRed.fresnel.toFixed(5)),
      au_fresnel_450nm: Number(auBlue.fresnel.toFixed(5)),
      au_fresnel_grazing: Number(auGrazing.fresnel.toFixed(5)),
      cu_fresnel_660nm: Number(cuRed.fresnel.toFixed(5)),
      cu_fresnel_510nm: Number(cuGreen.fresnel.toFixed(5)),
      ag_fresnel_550nm: Number(ag550.fresnel.toFixed(5)),
      ti_fresnel_550nm: Number(ti550.fresnel.toFixed(5)),
      heat_blued_steel_delta_460_580: Number(Math.abs(bluedBlue.fresnel - bluedYellow.fresnel).toFixed(5)),
      airy_ar_mgf2_sapphire_550nm: Number(arMgF2.toFixed(5)),
      bare_sapphire_550nm: Number(bareSapphire.toFixed(5)),
      airy_tio2_shift_110_to_165nm: Number(Math.abs(tio2Thin - tio2Thick).toFixed(5)),
      sellmeier_nd_bk7: Number(nBk7.toFixed(5)),
      sellmeier_nd_quartz: Number(nQtz.toFixed(5)),
      sellmeier_nd_ruby: Number(nRuby.toFixed(5)),
      sellmeier_nd_diamond: Number(nDia.toFixed(5)),
      diamond_dispersion_430_680nm: Number(diaDisp.toFixed(5)),
      leadr_alpha_eff: Number(auRed.leadr_alpha.toFixed(5)),
      cie1931_y_555nm: Number(cie555.y.toFixed(5)),
    },
    pathtrace_render: {
      png_file: 'renders/blood_photon_materials_pathtrace.png',
      width: render.width,
      height: render.height,
      wavelengths: 8,
      passes_per_wl: render.passesPerWl,
      total_spp: render.spp,
      elapsed_ms: Number(render.elapsedMs.toFixed(2)),
      png_bytes: pngBuf.length,
      mean_luma: Number(meanLuma.toFixed(2)),
      non_dark_ratio: Number(nonDarkRatio.toFixed(4)),
      rgba_sha256_prefix: rgbaHash,
    },
  };

  fs.writeFileSync(
    path.join(__dirname, 'build', 'photon_materials_selftest_receipt.json'),
    JSON.stringify(receipt, null, 2) + '\n'
  );
  console.log(JSON.stringify(receipt, null, 2));
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
