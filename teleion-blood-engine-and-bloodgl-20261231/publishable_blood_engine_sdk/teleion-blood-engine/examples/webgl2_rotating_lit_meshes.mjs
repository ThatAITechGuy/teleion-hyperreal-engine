#!/usr/bin/env node
/**
 * Example 2: Clean-Room WebGL 2.0-Compatible Rotating Lit Beveled Cube & Geodesic Icosahedron
 * imported via unified `@teleionlabs/blood-engine` (`../index.mjs`) and executed 100% inside
 * compiled Blood v0.0.28 (`blood_gl.wasm`, 0 imports, ZERO GPU!) + Hardware WebGL2 Command-Stream Parity.
 */
import assert from "node:assert/strict";
import {
  GL,
  CMD_OP,
  createEngineRuntime,
  mat4Perspective,
  mat4LookAt,
  mat4Mul,
  mat4TRS,
  HARDWARE_VERT_GLSL,
  HARDWARE_FRAG_GLSL,
  buildBeveledCube,
  buildGeodesicIcosahedron,
} from "../index.mjs";

async function main() {
  const width = 320;
  const height = 180;
  const runtime = await createEngineRuntime({
    width,
    height,
    backend: "blood-software",
    skyBackdrop: true,
  });
  const gl = runtime.gl;

  try {
    assert.equal(gl.wasmImports, 0, "Expected 0 Wasm imports (QV-09)");

    // Standard WebGL2 shader/program setup
    const vs = gl.createShader(GL.VERTEX_SHADER);
    gl.shaderSource(vs, HARDWARE_VERT_GLSL);
    gl.compileShader(vs);
    const fsSh = gl.createShader(GL.FRAGMENT_SHADER);
    gl.shaderSource(fsSh, HARDWARE_FRAG_GLSL);
    gl.compileShader(fsSh);
    const prog = gl.createProgram();
    gl.attachShader(prog, vs);
    gl.attachShader(prog, fsSh);
    gl.linkProgram(prog);
    assert.equal(gl.getProgramParameter(prog, GL.LINK_STATUS), true);

    const uMvp = gl.getUniformLocation(prog, "uMvp");
    const uModel = gl.getUniformLocation(prog, "uModel");
    const uAlbedo = gl.getUniformLocation(prog, "uAlbedo");
    const uMatParams = gl.getUniformLocation(prog, "uMatParams");
    const uLightDir = gl.getUniformLocation(prog, "uLightDir");
    const uCamPos = gl.getUniformLocation(prog, "uCamPos");

    const cube = buildBeveledCube(0.68, 0.11);
    const ico = buildGeodesicIcosahedron(0.72, 2);

    const cubeVb = gl.createBuffer();
    gl.bindBuffer(GL.ARRAY_BUFFER, cubeVb);
    gl.bufferData(GL.ARRAY_BUFFER, cube.vertices, GL.STATIC_DRAW);
    const cubeIb = gl.createBuffer();
    gl.bindBuffer(GL.ELEMENT_ARRAY_BUFFER, cubeIb);
    gl.bufferData(GL.ELEMENT_ARRAY_BUFFER, cube.indices, GL.STATIC_DRAW);

    const icoVb = gl.createBuffer();
    gl.bindBuffer(GL.ARRAY_BUFFER, icoVb);
    gl.bufferData(GL.ARRAY_BUFFER, ico.vertices, GL.STATIC_DRAW);
    const icoIb = gl.createBuffer();
    gl.bindBuffer(GL.ELEMENT_ARRAY_BUFFER, icoIb);
    gl.bufferData(GL.ELEMENT_ARRAY_BUFFER, ico.indices, GL.STATIC_DRAW);

    const eye = [0.0, 1.55, 4.4];
    const proj = mat4Perspective((40 * Math.PI) / 180, width / height, 0.1, 60.0);
    const view = mat4LookAt(eye, [0, 0.1, 0]);
    const vp = mat4Mul(proj, view);

    const frameChecksums = [];
    let finalStats = null;
    let finalStream = null;

    for (let frame = 0; frame < 3; frame++) {
      const t = frame * 0.55;
      gl.resetCommandStream();
      gl.viewport(0, 0, width, height);
      gl.clearColor(0.05, 0.07, 0.10, 1.0);
      gl.clear(GL.COLOR_BUFFER_BIT | GL.DEPTH_BUFFER_BIT);
      gl.enable(GL.DEPTH_TEST);
      gl.enable(GL.CULL_FACE);
      gl.useProgram(prog);
      gl.uniform4f(uLightDir, 0.62, 0.78, 0.42, 1.55);
      gl.uniform4f(uCamPos, eye[0], eye[1], eye[2], 0.0);

      const cubeModel = mat4TRS(-1.15, 0.1, 0.0, t * 0.7, t * 1.1, 0.2, 1, 1, 1);
      gl.uniformMatrix4fv(uModel, false, cubeModel);
      gl.uniformMatrix4fv(uMvp, false, mat4Mul(vp, cubeModel));
      gl.uniform4f(uAlbedo, 0.66, 0.54, 0.38, 0.72);
      gl.uniform4f(uMatParams, 0.30, 0.36, 0.135, 0.20);
      gl.bindBuffer(GL.ARRAY_BUFFER, cubeVb);
      gl.bindBuffer(GL.ELEMENT_ARRAY_BUFFER, cubeIb);
      gl.drawElements(GL.TRIANGLES, cube.iCount, GL.UNSIGNED_INT, 0);

      const icoModel = mat4TRS(1.15, 0.15, 0.0, -t * 0.4, -t * 0.9, 0.0, 1, 1, 1);
      gl.uniformMatrix4fv(uModel, false, icoModel);
      gl.uniformMatrix4fv(uMvp, false, mat4Mul(vp, icoModel));
      gl.uniform4f(uAlbedo, 0.54, 0.62, 0.70, 0.55);
      gl.uniform4f(uMatParams, 0.26, 0.42, 0.135, 0.20);
      gl.bindBuffer(GL.ARRAY_BUFFER, icoVb);
      gl.bindBuffer(GL.ELEMENT_ARRAY_BUFFER, icoIb);
      gl.drawElements(GL.TRIANGLES, ico.iCount, GL.UNSIGNED_INT, 0);

      finalStats = gl.getFrameStats();
      finalStream = gl.getCommandStreamSummary();
      const pixels = new Uint8Array(width * height * 4);
      gl.readPixels(0, 0, width, height, GL.RGBA, GL.UNSIGNED_BYTE, pixels);

      let h = 2166136261 >>> 0;
      for (let i = 0; i < pixels.length; i += 17) {
        h ^= pixels[i];
        h = Math.imul(h, 16777619) >>> 0;
      }
      frameChecksums.push(h.toString(16).padStart(8, "0"));
    }

    assert.equal(finalStats.drawCalls, 2);
    assert.ok(finalStats.drawnTris > 50);
    assert.ok(finalStats.pixelsShaded > 2000);
    assert.equal(new Set(frameChecksums).size, 3);

    let hwDraws = 0;
    const mockHwGl = {
      viewport() {},
      clearColor() {},
      clear() {},
      enable() {},
      disable() {},
      useProgram() {},
      getUniformLocation(_p, name) { return name; },
      uniformMatrix4fv() {},
      uniform4f() {},
      drawArrays() { hwDraws++; },
      drawElements() { hwDraws++; },
    };
    const replay = gl.replayOnHardwareWebGL2(mockHwGl, { id: 1 });
    assert.equal(replay.drawCalls, 2);
    assert.equal(hwDraws, 2);
    assert.ok(finalStream.ops.some((o) => o.opcode === CMD_OP.DRAW_ELEMENTS));

    console.log(JSON.stringify({
      example: "webgl2_rotating_lit_meshes",
      ok: true,
      wasm_imports: gl.wasmImports,
      resolution: [width, height],
      meshes: {
        beveled_cube_tris: cube.triCount,
        geodesic_icosahedron_tris: ico.triCount,
      },
      frame_stats: finalStats,
      frame_checksums: frameChecksums,
      command_stream: {
        words: finalStream.words,
        commandCount: finalStream.commandCount,
        checksumHex: finalStream.checksumHex,
        hwReplayDraws: hwDraws,
      },
    }, null, 2));
  } finally {
    runtime.dispose();
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
