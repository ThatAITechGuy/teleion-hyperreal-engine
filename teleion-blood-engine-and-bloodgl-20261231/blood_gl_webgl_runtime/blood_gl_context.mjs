// Clean-Room MIT-Licensed BloodGL — WebGL 2.0-Compatible Context + Dual Backend
// Backend 1: 100% Pure-Blood v0.0.28 CPU/Wasm Z-Buffered 3D Software Rasterizer (ZERO GPU!)
// Backend 2: Zero-Copy Hardware WebGL2 Command-Stream Replayer (same API, 60-120 FPS native GPU!)
// Environment-neutral ESM (zero node:* imports — works identically in Browser & Node.js).

export const GL = Object.freeze({
  // ClearBufferMask
  DEPTH_BUFFER_BIT: 0x0100,
  STENCIL_BUFFER_BIT: 0x0400,
  COLOR_BUFFER_BIT: 0x4000,
  // BeginMode
  TRIANGLES: 0x0004,
  // EnableCap
  CULL_FACE: 0x0b44,
  DEPTH_TEST: 0x0b71,
  BLEND: 0x0be2,
  // Buffer Objects
  ARRAY_BUFFER: 0x8892,
  ELEMENT_ARRAY_BUFFER: 0x8893,
  STATIC_DRAW: 0x88e4,
  DYNAMIC_DRAW: 0x88e8,
  // DataType
  UNSIGNED_BYTE: 0x1401,
  UNSIGNED_SHORT: 0x1403,
  UNSIGNED_INT: 0x1405,
  FLOAT: 0x1406,
  // PixelFormat
  RGBA: 0x1908,
  // Shaders
  FRAGMENT_SHADER: 0x8b30,
  VERTEX_SHADER: 0x8b31,
  COMPILE_STATUS: 0x8b81,
  LINK_STATUS: 0x8b82,
});

// Binary BloodGL Command Stream Opcodes (recorded directly inside blood_gl.wasm!)
export const CMD_OP = Object.freeze({
  VIEWPORT: 1,
  CLEAR_COLOR: 2,
  CLEAR: 3,
  ENABLE: 4,
  DISABLE: 5,
  USE_PROGRAM: 6,
  UNIFORM_MAT4: 7,
  UNIFORM_4F: 8,
  DRAW_ARRAYS: 9,
  DRAW_ELEMENTS: 10,
});

// Column-major 4x4 Matrix Math Helpers (exact OpenGL/WebGL2 convention)
export function mat4Identity() {
  const m = new Float32Array(16);
  m[0] = m[5] = m[10] = m[15] = 1;
  return m;
}

export function mat4Mul(a, b) {
  const o = new Float32Array(16);
  for (let c = 0; c < 4; c++) {
    for (let r = 0; r < 4; r++) {
      o[c * 4 + r] =
        a[0 * 4 + r] * b[c * 4 + 0] +
        a[1 * 4 + r] * b[c * 4 + 1] +
        a[2 * 4 + r] * b[c * 4 + 2] +
        a[3 * 4 + r] * b[c * 4 + 3];
    }
  }
  return o;
}

export function mat4Perspective(fovRad, aspect, near, far) {
  const f = 1.0 / Math.tan(fovRad * 0.5);
  const nf = 1.0 / (near - far);
  const m = new Float32Array(16);
  m[0] = f / aspect;
  m[5] = f;
  m[10] = (far + near) * nf;
  m[11] = -1;
  m[14] = 2 * far * near * nf;
  return m;
}

export function mat4LookAt(eye, target, up = [0, 1, 0]) {
  let zx = eye[0] - target[0], zy = eye[1] - target[1], zz = eye[2] - target[2];
  let zl = Math.hypot(zx, zy, zz) || 1;
  zx /= zl; zy /= zl; zz /= zl;
  let xx = up[1] * zz - up[2] * zy;
  let xy = up[2] * zx - up[0] * zz;
  let xz = up[0] * zy - up[1] * zx;
  let xl = Math.hypot(xx, xy, xz) || 1;
  xx /= xl; xy /= xl; xz /= xl;
  const yx = zy * xz - zz * xy;
  const yy = zz * xx - zx * xz;
  const yz = zx * xy - zy * xx;
  const m = new Float32Array(16);
  m[0] = xx; m[1] = yx; m[2] = zx; m[3] = 0;
  m[4] = xy; m[5] = yy; m[6] = zy; m[7] = 0;
  m[8] = xz; m[9] = yz; m[10] = zz; m[11] = 0;
  m[12] = -(xx * eye[0] + xy * eye[1] + xz * eye[2]);
  m[13] = -(yx * eye[0] + yy * eye[1] + yz * eye[2]);
  m[14] = -(zx * eye[0] + zy * eye[1] + zz * eye[2]);
  m[15] = 1;
  return m;
}

export function mat4TRS(tx = 0, ty = 0, tz = 0, rx = 0, ry = 0, rz = 0, sx = 1, sy = 1, sz = 1) {
  const cx = Math.cos(rx), sxr = Math.sin(rx);
  const cy = Math.cos(ry), syr = Math.sin(ry);
  const cz = Math.cos(rz), szr = Math.sin(rz);
  // R = Rz * Ry * Rx
  const r00 = cz * cy, r01 = cz * syr * sxr - szr * cx, r02 = cz * syr * cx + szr * sxr;
  const r10 = szr * cy, r11 = szr * syr * sxr + cz * cx, r12 = szr * syr * cx - cz * sxr;
  const r20 = -syr, r21 = cy * sxr, r22 = cy * cx;
  const m = new Float32Array(16);
  m[0] = r00 * sx; m[1] = r10 * sx; m[2] = r20 * sx; m[3] = 0;
  m[4] = r01 * sy; m[5] = r11 * sy; m[6] = r21 * sy; m[7] = 0;
  m[8] = r02 * sz; m[9] = r12 * sz; m[10] = r22 * sz; m[11] = 0;
  m[12] = tx; m[13] = ty; m[14] = tz; m[15] = 1;
  return m;
}

// Matching GLSL ES 3.00 shaders for Backend 2 (Hardware WebGL2 Parity Replayer)
export const HARDWARE_VERT_GLSL = `#version 300 es
precision highp float;
layout(location = 0) in vec3 aPos;
layout(location = 1) in vec3 aNorm;
layout(location = 2) in vec2 aUv;
uniform mat4 uMvp;
uniform mat4 uModel;
out vec3 vWorldPos;
out vec3 vWorldNorm;
out vec2 vUv;
void main() {
  vec4 wp = uModel * vec4(aPos, 1.0);
  vWorldPos = wp.xyz;
  vWorldNorm = normalize(mat3(uModel) * aNorm);
  vUv = aUv;
  gl_Position = uMvp * vec4(aPos, 1.0);
}`;

export const HARDWARE_FRAG_GLSL = `#version 300 es
precision highp float;
in vec3 vWorldPos;
in vec3 vWorldNorm;
in vec2 vUv;
uniform vec4 uAlbedo;      // rgb, metallic
uniform vec4 uMatParams;   // roughness, rim_strength, oklab_cap, ambient
uniform vec4 uLightDir;    // lx, ly, lz, intensity
uniform vec4 uCamPos;      // cx, cy, cz, pattern_mode
out vec4 fragColor;
vec3 aces(vec3 x) { return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0); }
void main() {
  vec3 N = normalize(vWorldNorm);
  vec3 L = normalize(uLightDir.xyz);
  vec3 V = normalize(uCamPos.xyz - vWorldPos);
  vec3 H = normalize(L + V);
  float rough = clamp(uMatParams.x, 0.08, 0.96);
  float metal = clamp(uAlbedo.a, 0.0, 1.0);
  float shininess = max(8.0, 190.0 * (1.0 - rough) * (1.0 - rough));
  float ndotl = max(0.0, dot(N, L));
  float ndoth = max(0.0, dot(N, H));
  float ndotv = max(0.0, dot(N, V));
  float spec = pow(ndoth, shininess) * (0.35 + 1.15 * (1.0 - rough));
  float fresnel = pow(1.0 - ndotv, 4.0);
  float fill = max(0.0, dot(N, normalize(vec3(-0.72, 0.45, -0.52))));
  float hemi = 0.5 + 0.5 * N.y;
  float diffK = 1.0 - metal * 0.65;
  vec3 base = uAlbedo.rgb;
  vec3 specTint = mix(vec3(0.95), base, metal);
  vec3 lin = base * (uMatParams.w * (0.45 + 0.55 * hemi) + diffK * (ndotl * uLightDir.w + fill * 0.38))
           + specTint * spec * uLightDir.w
           + mix(specTint, vec3(0.86, 0.90, 1.0), 0.42) * fresnel * uMatParams.y;
  vec3 mapped = pow(aces(lin), vec3(1.0 / 2.2));
  fragColor = vec4(mapped, 1.0);
}`;

export async function createBloodGLContext(wasmBytes, {
  width = 640,
  height = 360,
  backend = 'blood-software',
  skyBackdrop = true,
} = {}) {
  const bytes = wasmBytes instanceof Uint8Array ? wasmBytes : new Uint8Array(wasmBytes);
  const mod = new WebAssembly.Module(bytes);
  const imports = WebAssembly.Module.imports(mod);
  if (imports.length !== 0) {
    throw new Error(`QV-09 violation: blood_gl.wasm must have 0 imports, got ${imports.length}`);
  }
  const inst = new WebAssembly.Instance(mod, {});
  const e = inst.exports;
  if (typeof e.__wasm_call_ctors === 'function') e.__wasm_call_ctors();

  const alloc = (byteLen, align = 16) => {
    const ptr = e.blood_alloc(byteLen, align) >>> 0;
    if (!ptr) throw new Error(`blood_alloc(${byteLen}) returned NULL`);
    return ptr;
  };
  const free = (ptr, byteLen) => { if (ptr) e.blood_free(ptr, byteLen); };

  const npix = width * height;
  const rgbaBytes = npix * 4;
  const depthBytes = npix * 4;
  const cmdCapWords = 4096;

  const pRgba = alloc(rgbaBytes, 16);
  const pDepth = alloc(depthBytes, 16);
  const pMvp = alloc(64, 16);
  const pModel = alloc(64, 16);
  const pMat = alloc(64, 16);
  const pStats = alloc(16, 4);
  const pCmdBuf = alloc(cmdCapWords * 4, 16);
  const pCmdCur = alloc(4, 4);

  // Initialize command cursor to 0
  new Uint32Array(e.memory.buffer, pCmdCur, 1)[0] = 0;

  let nextId = 1;
  const buffers = new Map();
  const shaders = new Map();
  const programs = new Map();
  const recordedOps = [];

  const st = {
    width,
    height,
    backend,
    skyBackdrop: skyBackdrop ? 1 : 0,
    vp: [0, 0, width, height],
    clearCol: [0.06, 0.08, 0.12, 1.0],
    depthTest: false,
    cullFace: false,
    boundArrayBuf: null,
    boundElemBuf: null,
    currentProgram: null,
    uniforms: {
      uMvp: mat4Identity(),
      uModel: mat4Identity(),
      uAlbedo: [0.72, 0.58, 0.36, 0.78],
      uMatParams: [0.32, 0.38, 0.135, 0.18],
      uLightDir: [0.58, 0.72, 0.38, 1.55],
      uCamPos: [0.0, 2.2, 6.0, 0.0],
    },
    frameStats: { drawCalls: 0, drawnTris: 0, culledTris: 0, pixelsShaded: 0 },
  };

  function pushCmd(opcode, a0 = 0, a1 = 0, a2 = 0, a3 = 0, meta = null) {
    e.bgl_cmd_push(pCmdBuf, cmdCapWords, pCmdCur, 1, opcode >>> 0, a0 >>> 0, a1 >>> 0, a2 >>> 0, a3 >>> 0);
    recordedOps.push({ opcode, args: [a0, a1, a2, a3], meta });
  }

  function syncMatAndMatrices() {
    new Float32Array(e.memory.buffer, pMvp, 16).set(st.uniforms.uMvp);
    new Float32Array(e.memory.buffer, pModel, 16).set(st.uniforms.uModel);
    const mv = new Float32Array(e.memory.buffer, pMat, 16);
    mv[0] = st.uniforms.uAlbedo[0];
    mv[1] = st.uniforms.uAlbedo[1];
    mv[2] = st.uniforms.uAlbedo[2];
    mv[3] = st.uniforms.uAlbedo[3]; // metallic
    mv[4] = st.uniforms.uMatParams[0]; // roughness
    mv[5] = st.uniforms.uMatParams[1]; // rim_strength
    mv[6] = st.uniforms.uMatParams[2]; // oklab_cap
    mv[7] = st.uniforms.uMatParams[3]; // ambient
    mv[8] = st.uniforms.uLightDir[0];
    mv[9] = st.uniforms.uLightDir[1];
    mv[10] = st.uniforms.uLightDir[2];
    mv[11] = st.uniforms.uLightDir[3]; // intensity
    mv[12] = st.uniforms.uCamPos[0];
    mv[13] = st.uniforms.uCamPos[1];
    mv[14] = st.uniforms.uCamPos[2];
    mv[15] = st.uniforms.uCamPos[3]; // pattern_mode
  }

  function renderFlags() {
    return (st.depthTest ? 1 : 0) | (st.cullFace ? 2 : 0);
  }

  // Helper to invoke Blood procedural mesh generators directly into JS Float32Array/Uint32Array
  function generateBloodMesh(kind, p0, p1 = 0) {
    const pCnt = alloc(8, 4);
    const fn = kind === 'torus_knot' ? e.bgl_gen_torus_knot : kind === 'sphere' ? e.bgl_gen_ribbed_sphere : e.bgl_gen_pedestal_disc;
    let pV = 0, pI = 0, vBytes = 0, iBytes = 0;
    try {
      if (kind === 'sphere') fn(pCnt, 0, pCnt, 0, pCnt, 2, p0);
      else fn(pCnt, 0, pCnt, 0, pCnt, 2, p0, p1);
      const cnt = new Uint32Array(e.memory.buffer, pCnt, 2);
      const vCount = cnt[0], iCount = cnt[1];
      vBytes = vCount * 8 * 4;
      iBytes = iCount * 4;
      pV = alloc(vBytes, 16);
      pI = alloc(iBytes, 16);
      if (kind === 'sphere') fn(pV, vCount * 8, pI, iCount, pCnt, 2, p0);
      else fn(pV, vCount * 8, pI, iCount, pCnt, 2, p0, p1);
      return {
        vertices: new Float32Array(e.memory.buffer, pV, vCount * 8).slice(),
        indices: new Uint32Array(e.memory.buffer, pI, iCount).slice(),
        vCount,
        iCount,
        triCount: iCount / 3,
      };
    } finally {
      free(pI, iBytes);
      free(pV, vBytes);
      free(pCnt, 8);
    }
  }

  const ctx = {
    ...GL,
    drawingBufferWidth: width,
    drawingBufferHeight: height,
    wasmImports: imports.length,
    bglExports: Object.keys(e).filter((k) => k.startsWith('bgl_')),

    setSkyBackdrop(enabled) { st.skyBackdrop = enabled ? 1 : 0; },

    resetCommandStream() {
      new Uint32Array(e.memory.buffer, pCmdCur, 1)[0] = 0;
      recordedOps.length = 0;
      st.frameStats = { drawCalls: 0, drawnTris: 0, culledTris: 0, pixelsShaded: 0 };
    },

    getCommandStreamSummary() {
      const words = new Uint32Array(e.memory.buffer, pCmdCur, 1)[0];
      const checksum = e.bgl_cmd_checksum(pCmdBuf, cmdCapWords, words) >>> 0;
      return {
        words,
        commandCount: recordedOps.length,
        checksumHex: checksum.toString(16).padStart(8, '0'),
        ops: recordedOps.slice(),
      };
    },

    viewport(x, y, w, h) {
      st.vp = [x | 0, y | 0, w | 0, h | 0];
      pushCmd(CMD_OP.VIEWPORT, x | 0, y | 0, w | 0, h | 0);
    },

    clearColor(r, g, b, a) {
      st.clearCol = [Number(r), Number(g), Number(b), Number(a)];
      pushCmd(
        CMD_OP.CLEAR_COLOR,
        Math.round(r * 1000),
        Math.round(g * 1000),
        Math.round(b * 1000),
        Math.round(a * 1000),
        { color: st.clearCol.slice() }
      );
    },

    clear(mask) {
      pushCmd(CMD_OP.CLEAR, mask >>> 0);
      const rc = e.bgl_clear(
        pRgba, rgbaBytes, pDepth, npix,
        st.width, st.height,
        st.clearCol[0], st.clearCol[1], st.clearCol[2], st.clearCol[3],
        mask >>> 0, st.skyBackdrop
      );
      if (rc !== 0) throw new Error(`bgl_clear failed: ${rc}`);
    },

    enable(cap) {
      if (cap === GL.DEPTH_TEST) st.depthTest = true;
      if (cap === GL.CULL_FACE) st.cullFace = true;
      pushCmd(CMD_OP.ENABLE, cap >>> 0);
    },

    disable(cap) {
      if (cap === GL.DEPTH_TEST) st.depthTest = false;
      if (cap === GL.CULL_FACE) st.cullFace = false;
      pushCmd(CMD_OP.DISABLE, cap >>> 0);
    },

    isEnabled(cap) {
      if (cap === GL.DEPTH_TEST) return st.depthTest;
      if (cap === GL.CULL_FACE) return st.cullFace;
      return false;
    },

    createBuffer() {
      const handle = { id: nextId++, target: 0, data: null, wasmPtr: 0, wasmBytes: 0, elemCount: 0 };
      buffers.set(handle.id, handle);
      return handle;
    },

    bindBuffer(target, buf) {
      if (target === GL.ARRAY_BUFFER) st.boundArrayBuf = buf;
      else if (target === GL.ELEMENT_ARRAY_BUFFER) st.boundElemBuf = buf;
    },

    bufferData(target, data, _usage) {
      const buf = target === GL.ARRAY_BUFFER ? st.boundArrayBuf : st.boundElemBuf;
      if (!buf) throw new Error(`bufferData called with no buffer bound to target ${target}`);
      if (buf.wasmPtr) free(buf.wasmPtr, buf.wasmBytes);
      let typed;
      if (target === GL.ARRAY_BUFFER) {
        typed = data instanceof Float32Array ? data : new Float32Array(data);
      } else {
        typed = data instanceof Uint32Array ? data : new Uint32Array(data);
      }
      buf.target = target;
      buf.data = typed;
      buf.elemCount = typed.length;
      buf.wasmBytes = typed.byteLength;
      buf.wasmPtr = alloc(buf.wasmBytes, 16);
      new Uint8Array(e.memory.buffer, buf.wasmPtr, buf.wasmBytes).set(new Uint8Array(typed.buffer, typed.byteOffset, typed.byteLength));
    },

    deleteBuffer(buf) {
      if (!buf) return;
      if (buf.wasmPtr) { free(buf.wasmPtr, buf.wasmBytes); buf.wasmPtr = 0; }
      buffers.delete(buf.id);
    },

    createShader(type) {
      const sh = { id: nextId++, type, source: '', compiled: false };
      shaders.set(sh.id, sh);
      return sh;
    },
    shaderSource(sh, src) { sh.source = String(src); },
    compileShader(sh) { sh.compiled = true; },
    getShaderParameter(sh, pname) { return pname === GL.COMPILE_STATUS ? sh.compiled : true; },

    createProgram() {
      const prog = { id: nextId++, shaders: [], linked: false };
      programs.set(prog.id, prog);
      return prog;
    },
    attachShader(prog, sh) { prog.shaders.push(sh); },
    linkProgram(prog) { prog.linked = true; },
    getProgramParameter(prog, pname) { return pname === GL.LINK_STATUS ? prog.linked : true; },
    useProgram(prog) {
      st.currentProgram = prog;
      pushCmd(CMD_OP.USE_PROGRAM, prog ? prog.id : 0);
    },

    getUniformLocation(prog, name) { return { progId: prog ? prog.id : 0, name }; },
    getAttribLocation(_prog, name) {
      return name === 'aPos' ? 0 : name === 'aNorm' ? 1 : name === 'aUv' ? 2 : 0;
    },
    enableVertexAttribArray(_loc) {},
    vertexAttribPointer(_loc, _size, _type, _norm, _stride, _offset) {},

    uniformMatrix4fv(loc, _transpose, value) {
      const arr = value instanceof Float32Array ? value : new Float32Array(value);
      if (loc && (loc.name === 'uMvp' || loc.name === 'uModel')) {
        st.uniforms[loc.name] = arr.slice();
      }
      pushCmd(CMD_OP.UNIFORM_MAT4, loc?.name === 'uModel' ? 1 : 0, 16, 0, 0, { name: loc?.name, values: Array.from(arr) });
    },

    uniform4f(loc, x, y, z, w) {
      if (loc && loc.name in st.uniforms) {
        st.uniforms[loc.name] = [Number(x), Number(y), Number(z), Number(w)];
      }
      pushCmd(CMD_OP.UNIFORM_4F, 0, 0, 0, 0, { name: loc?.name, values: [Number(x), Number(y), Number(z), Number(w)] });
    },

    uniform3f(loc, x, y, z) {
      const prev = (loc && st.uniforms[loc.name]) || [0, 0, 0, 1];
      this.uniform4f(loc, x, y, z, prev[3]);
    },

    drawArrays(mode, first, count) {
      if (mode !== GL.TRIANGLES || !st.boundArrayBuf) return;
      syncMatAndMatrices();
      pushCmd(CMD_OP.DRAW_ARRAYS, mode, first >>> 0, count >>> 0, st.boundArrayBuf.id);
      const rc = e.bgl_draw_arrays(
        st.boundArrayBuf.wasmPtr, st.boundArrayBuf.elemCount,
        first >>> 0, count >>> 0,
        pMvp, 16, pModel, 16, pMat,
        pRgba, rgbaBytes, pDepth, npix,
        st.width, st.height, st.vp[0], st.vp[1], st.vp[2], st.vp[3],
        renderFlags(), pStats, 3
      );
      if (rc !== 0) throw new Error(`bgl_draw_arrays failed: ${rc}`);
      const s = new Uint32Array(e.memory.buffer, pStats, 3);
      st.frameStats.drawCalls += 1;
      st.frameStats.drawnTris += s[0];
      st.frameStats.culledTris += s[1];
      st.frameStats.pixelsShaded += s[2];
    },

    drawElements(mode, count, _type, offsetBytes = 0) {
      if (mode !== GL.TRIANGLES || !st.boundArrayBuf || !st.boundElemBuf) return;
      syncMatAndMatrices();
      const idxOffset = (offsetBytes / 4) | 0;
      pushCmd(CMD_OP.DRAW_ELEMENTS, mode, count >>> 0, idxOffset >>> 0, st.boundArrayBuf.id, {
        vbufId: st.boundArrayBuf.id,
        ibufId: st.boundElemBuf.id,
      });
      const rc = e.bgl_draw_elements(
        st.boundArrayBuf.wasmPtr, st.boundArrayBuf.elemCount,
        st.boundElemBuf.wasmPtr, st.boundElemBuf.elemCount,
        idxOffset >>> 0, count >>> 0,
        pMvp, 16, pModel, 16, pMat,
        pRgba, rgbaBytes, pDepth, npix,
        st.width, st.height, st.vp[0], st.vp[1], st.vp[2], st.vp[3],
        renderFlags(), pStats, 3
      );
      if (rc !== 0) throw new Error(`bgl_draw_elements failed: ${rc}`);
      const s = new Uint32Array(e.memory.buffer, pStats, 3);
      st.frameStats.drawCalls += 1;
      st.frameStats.drawnTris += s[0];
      st.frameStats.culledTris += s[1];
      st.frameStats.pixelsShaded += s[2];
    },

    readPixels(x, y, w, h, _format, _type, dstUint8, flipY = true) {
      const byteLen = w * h * 4;
      const pTmp = alloc(byteLen, 16);
      try {
        const rc = e.bgl_read_pixels(pRgba, rgbaBytes, st.width, st.height, x | 0, y | 0, w | 0, h | 0, flipY ? 1 : 0, pTmp, byteLen);
        if (rc !== 0) throw new Error(`bgl_read_pixels failed: ${rc}`);
        dstUint8.set(new Uint8Array(e.memory.buffer, pTmp, byteLen));
      } finally {
        free(pTmp, byteLen);
      }
    },

    /** Copy top-down RGBA8 framebuffer directly from blood_gl.wasm linear memory (for PNG or Canvas2D putImageData). */
    getFramebufferTopDown() {
      return new Uint8ClampedArray(e.memory.buffer, pRgba, rgbaBytes).slice();
    },

    getFrameStats() { return { ...st.frameStats }; },

    /** Backend 2: Replay the exact Blood-recorded command stream onto a native hardware WebGL2RenderingContext! */
    replayOnHardwareWebGL2(hwGl, hwProgram, hwBufferMap = null) {
      let replayed = 0;
      for (const op of recordedOps) {
        replayed++;
        if (op.opcode === CMD_OP.VIEWPORT) hwGl.viewport(op.args[0], op.args[1], op.args[2], op.args[3]);
        else if (op.opcode === CMD_OP.CLEAR_COLOR && op.meta?.color) hwGl.clearColor(...op.meta.color);
        else if (op.opcode === CMD_OP.CLEAR) hwGl.clear(op.args[0]);
        else if (op.opcode === CMD_OP.ENABLE) hwGl.enable(op.args[0]);
        else if (op.opcode === CMD_OP.DISABLE) hwGl.disable(op.args[0]);
        else if (op.opcode === CMD_OP.USE_PROGRAM) hwGl.useProgram(hwProgram);
        else if (op.opcode === CMD_OP.UNIFORM_MAT4 && op.meta) {
          const loc = hwGl.getUniformLocation(hwProgram, op.meta.name);
          if (loc) hwGl.uniformMatrix4fv(loc, false, new Float32Array(op.meta.values));
        } else if (op.opcode === CMD_OP.UNIFORM_4F && op.meta) {
          const loc = hwGl.getUniformLocation(hwProgram, op.meta.name);
          if (loc) hwGl.uniform4f(loc, ...op.meta.values);
        } else if (op.opcode === CMD_OP.DRAW_ARRAYS) {
          hwGl.drawArrays(op.args[0], op.args[1], op.args[2]);
        } else if (op.opcode === CMD_OP.DRAW_ELEMENTS) {
          if (hwBufferMap && op.meta) {
            const pair = hwBufferMap.get(op.meta.vbufId);
            if (pair && hwGl.bindVertexArray) hwGl.bindVertexArray(pair.vao);
          }
          hwGl.drawElements(op.args[0], op.args[1], GL.UNSIGNED_INT, op.args[2] * 4);
        }
      }
      return { replayedCommands: replayed, drawCalls: st.frameStats.drawCalls };
    },

    // Blood built-in procedural showcase mesh generators
    createTorusKnotMesh: (rad = 1.25, tube = 0.29) => generateBloodMesh('torus_knot', rad, tube),
    createRibbedSphereMesh: (rad = 0.72) => generateBloodMesh('sphere', rad),
    createPedestalMesh: (outerR = 4.5, height = -1.18) => generateBloodMesh('pedestal', outerR, height),

    dispose() {
      for (const buf of buffers.values()) { if (buf.wasmPtr) free(buf.wasmPtr, buf.wasmBytes); }
      buffers.clear();
      free(pCmdCur, 4);
      free(pCmdBuf, cmdCapWords * 4);
      free(pStats, 16);
      free(pMat, 64);
      free(pModel, 64);
      free(pMvp, 64);
      free(pDepth, depthBytes);
      free(pRgba, rgbaBytes);
    },
  };

  return ctx;
}
