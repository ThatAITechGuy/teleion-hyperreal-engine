#!/usr/bin/env node
// Wave 30B — BloodGL Self-Test + 100% Pure-Blood CPU/Wasm 640x360 3D Showcase PNG Renderer (ZERO GPU!)
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';
import {
  GL,
  createBloodGLContext,
  mat4Identity,
  mat4Mul,
  mat4Perspective,
  mat4LookAt,
  mat4TRS,
} from './blood_gl_context.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WASM_PATH = path.join(__dirname, 'build', 'blood_gl.wasm');
const RENDERS_DIR = path.join(__dirname, 'renders');
const OUT_PNG = path.join(RENDERS_DIR, 'blood_gl_pure_software_render.png');
const RECEIPT_PATH = path.join(__dirname, 'build', 'blood_gl_selftest_receipt.json');

// Minimal pure-Node lossless RGBA PNG encoder (zero external packages)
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
  const tb = Buffer.from(type, 'ascii');
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([tb, data])), 0);
  return Buffer.concat([len, tb, data, crc]);
}

function encodePngRgba(rgba, width, height) {
  const raw = Buffer.alloc(height * (1 + width * 4));
  for (let y = 0; y < height; y++) {
    const rowStart = y * (1 + width * 4);
    raw[rowStart] = 0; // filter None
    const srcOff = y * width * 4;
    raw.set(rgba.subarray(srcOff, srcOff + width * 4), rowStart + 1);
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  const idat = zlib.deflateSync(raw, { level: 9 });
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    pngChunk('IHDR', ihdr),
    pngChunk('IDAT', idat),
    pngChunk('IEND', Buffer.alloc(0)),
  ]);
}

const t0 = performance.now();
const wasmBytes = fs.readFileSync(WASM_PATH);

// ============================================================================
// TEST 1: Depth Occlusion + Backface Culling + readPixels Verification (64x64)
// ============================================================================
const glUnit = await createBloodGLContext(wasmBytes, { width: 64, height: 64, skyBackdrop: false });
if (glUnit.wasmImports !== 0) throw new Error('Expected 0 Wasm imports');

const progU = glUnit.createProgram();
glUnit.useProgram(progU);
glUnit.viewport(0, 0, 64, 64);
glUnit.clearColor(0.05, 0.05, 0.08, 1.0);
glUnit.enable(GL.DEPTH_TEST);
glUnit.enable(GL.CULL_FACE);

const uMvpU = glUnit.getUniformLocation(progU, 'uMvp');
const uModelU = glUnit.getUniformLocation(progU, 'uModel');
const uAlbU = glUnit.getUniformLocation(progU, 'uAlbedo');
const uMatU = glUnit.getUniformLocation(progU, 'uMatParams');
const uLightU = glUnit.getUniformLocation(progU, 'uLightDir');
const uCamU = glUnit.getUniformLocation(progU, 'uCamPos');

const projU = mat4Perspective((45 * Math.PI) / 180, 1.0, 0.5, 20.0);
const viewU = mat4LookAt([0, 0, 4], [0, 0, 0], [0, 1, 0]);
const vpU = mat4Mul(projU, viewU);
glUnit.uniformMatrix4fv(uMvpU, false, vpU);
glUnit.uniformMatrix4fv(uModelU, false, mat4Identity());
glUnit.uniform4f(uMatU, 0.94, 0.0, 0.145, 0.25);
glUnit.uniform4f(uLightU, 0.35, 0.45, 0.82, 0.78);
glUnit.uniform4f(uCamU, 0.0, 0.0, 4.0, 0.0);

function makeQuadVerts(z, cw = false) {
  // 2 triangles covering center of NDC at world z
  const v = [
    [-0.9, -0.9, z, 0, 0, 1, 0, 0],
    [ 0.9, -0.9, z, 0, 0, 1, 1, 0],
    [ 0.9,  0.9, z, 0, 0, 1, 1, 1],
    [-0.9, -0.9, z, 0, 0, 1, 0, 0],
    [ 0.9,  0.9, z, 0, 0, 1, 1, 1],
    [-0.9,  0.9, z, 0, 0, 1, 0, 1],
  ];
  if (cw) {
    return new Float32Array([...v[0], ...v[2], ...v[1], ...v[3], ...v[5], ...v[4]]);
  }
  return new Float32Array(v.flat());
}

const bNear = glUnit.createBuffer();
glUnit.bindBuffer(GL.ARRAY_BUFFER, bNear);
glUnit.bufferData(GL.ARRAY_BUFFER, makeQuadVerts(1.2, false), GL.STATIC_DRAW);

const bFar = glUnit.createBuffer();
glUnit.bindBuffer(GL.ARRAY_BUFFER, bFar);
glUnit.bufferData(GL.ARRAY_BUFFER, makeQuadVerts(-1.2, false), GL.STATIC_DRAW);

const bBackface = glUnit.createBuffer();
glUnit.bindBuffer(GL.ARRAY_BUFFER, bBackface);
glUnit.bufferData(GL.ARRAY_BUFFER, makeQuadVerts(1.4, true), GL.STATIC_DRAW);

// Draw NEAR bright warm-gold quad FIRST, then FAR dark cobalt quad SECOND -> Z-buffer must keep warm-gold!
glUnit.clear(GL.COLOR_BUFFER_BIT | GL.DEPTH_BUFFER_BIT);
glUnit.uniform4f(uAlbU, 0.92, 0.68, 0.25, 0.15);
glUnit.bindBuffer(GL.ARRAY_BUFFER, bNear);
glUnit.drawArrays(GL.TRIANGLES, 0, 6);

glUnit.uniform4f(uAlbU, 0.12, 0.24, 0.68, 0.15);
glUnit.bindBuffer(GL.ARRAY_BUFFER, bFar);
glUnit.drawArrays(GL.TRIANGLES, 0, 6);

const pxDepthOn = new Uint8Array(4);
glUnit.readPixels(32, 32, 1, 1, GL.RGBA, GL.UNSIGNED_BYTE, pxDepthOn);
const depthOcclusionPass = pxDepthOn[0] > pxDepthOn[2] + 25;
if (!depthOcclusionPass) throw new Error(`Depth occlusion failed! Center pixel=${Array.from(pxDepthOn)}`);

// Draw CW backface quad over everything with CULL_FACE enabled -> MUST cull both triangles!
const statsBeforeCull = glUnit.getFrameStats();
glUnit.uniform4f(uAlbU, 0.1, 0.9, 0.1, 0.0);
glUnit.bindBuffer(GL.ARRAY_BUFFER, bBackface);
glUnit.drawArrays(GL.TRIANGLES, 0, 6);
const statsAfterCull = glUnit.getFrameStats();
const backfaceCullPass = (statsAfterCull.culledTris - statsBeforeCull.culledTris === 2) && (statsAfterCull.drawnTris === statsBeforeCull.drawnTris);
if (!backfaceCullPass) throw new Error(`Backface culling failed! ${JSON.stringify({ statsBeforeCull, statsAfterCull })}`);

// Disable DEPTH_TEST and draw FAR cobalt quad -> painter's overwrite MUST turn center bluish!
glUnit.disable(GL.DEPTH_TEST);
glUnit.uniform4f(uAlbU, 0.12, 0.24, 0.68, 0.15);
glUnit.bindBuffer(GL.ARRAY_BUFFER, bFar);
glUnit.drawArrays(GL.TRIANGLES, 0, 6);
const pxDepthOff = new Uint8Array(4);
glUnit.readPixels(32, 32, 1, 1, GL.RGBA, GL.UNSIGNED_BYTE, pxDepthOff);
const depthDisableOverwritePass = pxDepthOff[2] > pxDepthOff[0] + 15;
if (!depthDisableOverwritePass) throw new Error(`Depth disable overwrite test failed! ${Array.from(pxDepthOff)}`);
glUnit.dispose();

// ============================================================================
// TEST 2: Real 640x360 100% Pure-Blood CPU/Wasm 3D Multi-Mesh Showcase (ZERO GPU!)
// ============================================================================
const W = 640, H = 360;
const gl = await createBloodGLContext(wasmBytes, { width: W, height: H, skyBackdrop: true });
const prog = gl.createProgram();
gl.useProgram(prog);
gl.viewport(0, 0, W, H);
gl.clearColor(0.08, 0.10, 0.14, 1.0);
gl.enable(GL.DEPTH_TEST);
gl.enable(GL.CULL_FACE);

const uMvp = gl.getUniformLocation(prog, 'uMvp');
const uModel = gl.getUniformLocation(prog, 'uModel');
const uAlbedo = gl.getUniformLocation(prog, 'uAlbedo');
const uMatParams = gl.getUniformLocation(prog, 'uMatParams');
const uLightDir = gl.getUniformLocation(prog, 'uLightDir');
const uCamPos = gl.getUniformLocation(prog, 'uCamPos');

const camEye = [0.25, 2.35, 6.25];
const proj = mat4Perspective((36 * Math.PI) / 180, W / H, 0.25, 45.0);
const view = mat4LookAt(camEye, [0.0, 0.12, 0.0], [0, 1, 0]);
const vp = mat4Mul(proj, view);

// Generate all 3 rich parametric meshes straight out of blood_gl.wasm
const meshKnot = gl.createTorusKnotMesh(1.22, 0.28);
const meshOrb = gl.createRibbedSphereMesh(0.72);
const meshPed = gl.createPedestalMesh(4.65, -1.16);

function uploadMesh(m) {
  const vb = gl.createBuffer();
  gl.bindBuffer(GL.ARRAY_BUFFER, vb);
  gl.bufferData(GL.ARRAY_BUFFER, m.vertices, GL.STATIC_DRAW);
  const ib = gl.createBuffer();
  gl.bindBuffer(GL.ELEMENT_ARRAY_BUFFER, ib);
  gl.bufferData(GL.ELEMENT_ARRAY_BUFFER, m.indices, GL.STATIC_DRAW);
  return { vb, ib, iCount: m.iCount, triCount: m.triCount };
}

const gpuPed = uploadMesh(meshPed);
const gpuKnot = uploadMesh(meshKnot);
const gpuOrb = uploadMesh(meshOrb);

const tRender0 = performance.now();
gl.resetCommandStream();
gl.viewport(0, 0, W, H);
gl.clearColor(0.09, 0.11, 0.15, 1.0);
gl.enable(GL.DEPTH_TEST);
gl.enable(GL.CULL_FACE);
gl.useProgram(prog);
gl.clear(GL.COLOR_BUFFER_BIT | GL.DEPTH_BUFFER_BIT);
gl.uniform4f(uLightDir, 0.62, 0.78, 0.48, 1.75);

function drawObject(obj, modelMat, albedo, matParams, patternMode = 0.0) {
  const mvp = mat4Mul(vp, modelMat);
  gl.uniformMatrix4fv(uMvp, false, mvp);
  gl.uniformMatrix4fv(uModel, false, modelMat);
  gl.uniform4f(uAlbedo, ...albedo);
  gl.uniform4f(uMatParams, ...matParams);
  gl.uniform4f(uCamPos, camEye[0], camEye[1], camEye[2], patternMode);
  gl.bindBuffer(GL.ARRAY_BUFFER, obj.vb);
  gl.bindBuffer(GL.ELEMENT_ARRAY_BUFFER, obj.ib);
  gl.drawElements(GL.TRIANGLES, obj.iCount, GL.UNSIGNED_INT, 0);
}

// 1. Stepped architectural dark carved basalt turntable plinth (with grounded contact AO!)
drawObject(gpuPed, mat4TRS(0, 0, 0, 0, 0.25, 0, 1, 1, 1), [0.065, 0.075, 0.095, 0.35], [0.46, 0.26, 0.125, 0.08], 1.0);
// 2. Sculpted Horological Brushed-Brass Torus Knot centerpiece (twist-free!)
drawObject(gpuKnot, mat4TRS(0.0, 0.24, 0.0, 0.52, 0.65, 0.22, 0.95, 0.95, 0.95), [0.78, 0.56, 0.26, 0.88], [0.18, 0.58, 0.135, 0.10], 0.0);
// 3. Orbiting Anodized Gunmetal Titanium Ribbed Planetary Sphere (right foreground)
drawObject(gpuOrb, mat4TRS(1.82, -0.44, 0.58, 0.22, 0.85, 0.12, 0.92, 0.92, 0.92), [0.34, 0.42, 0.52, 0.86], [0.20, 0.62, 0.125, 0.09], 0.0);
// 4. Sculpted Oxidized Bronze Companion Orb (left midground)
drawObject(gpuOrb, mat4TRS(-1.92, -0.34, -0.45, -0.25, 0.40, 0.30, 0.82, 0.82, 0.82), [0.46, 0.28, 0.19, 0.78], [0.24, 0.52, 0.130, 0.09], 0.0);

const renderMs = Number((performance.now() - tRender0).toFixed(2));
const frameStats = gl.getFrameStats();
const cmdSummary = gl.getCommandStreamSummary();

// Verify Backend 2 Hardware WebGL2 Command-Stream Replay Parity against a mock WebGL2 context spy
const hwCalls = { viewport: 0, clear: 0, drawElements: 0, uniformMatrix4fv: 0, uniform4f: 0 };
const mockHwGl = {
  viewport() { hwCalls.viewport++; },
  clearColor() {},
  clear() { hwCalls.clear++; },
  enable() {},
  disable() {},
  useProgram() {},
  getUniformLocation(_p, n) { return { n }; },
  uniformMatrix4fv() { hwCalls.uniformMatrix4fv++; },
  uniform4f() { hwCalls.uniform4f++; },
  drawArrays() {},
  drawElements() { hwCalls.drawElements++; },
};
const replayRes = gl.replayOnHardwareWebGL2(mockHwGl, { id: 1 });
const cmdParityPass = replayRes.drawCalls === 4 && hwCalls.drawElements === 4 && hwCalls.uniformMatrix4fv === 8 && hwCalls.clear === 1;
if (!cmdParityPass) throw new Error(`Command-stream parity mismatch: ${JSON.stringify({ replayRes, hwCalls })}`);

// Save pure-Blood 640x360 RGBA8 render directly to PNG
fs.mkdirSync(RENDERS_DIR, { recursive: true });
const rgbaTopDown = gl.getFramebufferTopDown();
const pngBuf = encodePngRgba(rgbaTopDown, W, H);
fs.writeFileSync(OUT_PNG, pngBuf);

gl.dispose();

const receipt = {
  self_test_ok: true,
  phase: '30B',
  wasm_imports: gl.wasmImports,
  bgl_export_count: gl.bglExports.length,
  bgl_exports: gl.bglExports,
  unit_checks: {
    depth_occlusion_pass: depthOcclusionPass,
    depth_on_center_rgba: Array.from(pxDepthOn),
    depth_disable_overwrite_pass: depthDisableOverwritePass,
    depth_off_center_rgba: Array.from(pxDepthOff),
    backface_culling_pass: backfaceCullPass,
    command_stream_replay_parity_pass: cmdParityPass,
    command_stream_words: cmdSummary.words,
    command_stream_count: cmdSummary.commandCount,
    command_stream_checksum_hex: cmdSummary.checksumHex,
  },
  software_render: {
    file: 'renders/blood_gl_pure_software_render.png',
    resolution: [W, H],
    png_bytes: pngBuf.length,
    render_ms: renderMs,
    draw_calls: frameStats.drawCalls,
    drawn_triangles: frameStats.drawnTris,
    culled_triangles: frameStats.culledTris,
    pixels_shaded: frameStats.pixelsShaded,
  },
  elapsed_ms: Number((performance.now() - t0).toFixed(2)),
};

fs.writeFileSync(RECEIPT_PATH, JSON.stringify(receipt, null, 2) + '\n', 'utf8');
console.log(JSON.stringify(receipt, null, 2));
