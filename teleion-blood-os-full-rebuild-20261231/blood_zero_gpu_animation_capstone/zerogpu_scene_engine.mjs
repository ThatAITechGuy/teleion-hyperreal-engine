/**
 * Wave 32A — Environment-Neutral Triple-Blood-Wasm Zero-GPU 3D Animation Engine (`zerogpu_scene_engine.mjs`)
 * Orchestrates THREE genuine compiled Blood v0.0.28 zero-import .wasm engines with ZERO GPU & ZERO Three.js:
 *   1. `blood_unity_engine.wasm` (30A): Deterministic 3D rigid-body physics, parent/child transforms, MonoBehaviour & Physics.Raycast
 *   2. `blood_gl.wasm`           (30B): 100% Pure-Blood CPU/Wasm Z-buffered 3D software rasterizer + Blinn-Phong/Fresnel/OKLab
 *   3. `blood_phonk_synth.wasm`  (26A): Multi-bar arranged 48 kHz stereo Phonk PCM synthesis
 *
 * Works identically in Node.js and modern browsers (zero Node-only top-level imports).
 */

export const ACT_META = Object.freeze([
  { id: 1, name: "Act I · Orbital Drop & Gravity Resonance", startFrame: 0, endFrame: 120 },
  { id: 2, name: "Act II · Kinetic Raycast Telemetry Sweep", startFrame: 120, endFrame: 240 },
  { id: 3, name: "Act III · Precision Harmonic Convergence", startFrame: 240, endFrame: 360 },
]);

// Build a slender closed cylinder beam mesh along +Y [0..1] for visible Physics.Raycast laser strikes
function createLaserBeamMesh(radius = 0.032, segs = 12) {
  const verts = [];
  const indices = [];
  for (let iy = 0; iy <= 1; iy++) {
    const y = iy;
    for (let i = 0; i <= segs; i++) {
      const a = (i / segs) * Math.PI * 2;
      const ca = Math.cos(a);
      const sa = Math.sin(a);
      verts.push(ca * radius, y, sa * radius, ca, 0, sa, i / segs, y);
    }
  }
  const stride = segs + 1;
  for (let i = 0; i < segs; i++) {
    const a = i;
    const b = i + 1;
    const c = stride + i;
    const d = stride + i + 1;
    indices.push(a, b, d, a, d, c);
  }
  return {
    vertices: new Float32Array(verts),
    indices: new Uint32Array(indices),
    iCount: indices.length,
    triCount: indices.length / 3,
  };
}

// Build a column-major 4x4 matrix aligning unit +Y [0..1] segment from p0 to p1
function mat4Segment(p0, p1) {
  const dx = p1[0] - p0[0];
  const dy = p1[1] - p0[1];
  const dz = p1[2] - p0[2];
  const len = Math.hypot(dx, dy, dz) || 1e-4;
  const uyx = dx / len, uyy = dy / len, uyz = dz / len;
  // Pick non-parallel helper axis
  const hx = Math.abs(uyy) < 0.9 ? 0 : 1;
  const hy = Math.abs(uyy) < 0.9 ? 1 : 0;
  const hz = 0;
  // ux = normalize(cross(h, uy))
  let uxx = hy * uyz - hz * uyy;
  let uxy = hz * uyx - hx * uyz;
  let uxz = hx * uyy - hy * uyx;
  const uxl = Math.hypot(uxx, uxy, uxz) || 1;
  uxx /= uxl; uxy /= uxl; uxz /= uxl;
  // uz = cross(ux, uy)
  const uzx = uxy * uyz - uxz * uyy;
  const uzy = uxz * uyx - uxx * uyz;
  const uzz = uxx * uyy - uxy * uyx;

  const m = new Float32Array(16);
  m[0] = uxx; m[1] = uxy; m[2] = uxz; m[3] = 0;
  m[4] = uyx * len; m[5] = uyy * len; m[6] = uyz * len; m[7] = 0;
  m[8] = uzx; m[9] = uzy; m[10] = uzz; m[11] = 0;
  m[12] = p0[0]; m[13] = p0[1]; m[14] = p0[2]; m[15] = 1;
  return m;
}

function mat4ScaleVec(mat16, sx, sy, sz) {
  const o = new Float32Array(mat16);
  o[0] *= sx; o[1] *= sx; o[2] *= sx;
  o[4] *= sy; o[5] *= sy; o[6] *= sy;
  o[8] *= sz; o[9] *= sz; o[10] *= sz;
  return o;
}

export async function createZeroGpuCapstoneRuntime({
  unityMod,
  bloodGlMod,
  phonkMod,
  unityWasmBytes,
  bloodGlWasmBytes,
  phonkWasmBytes,
  width = 640,
  height = 360,
}) {
  const {
    loadBloodUnityEngine,
    SceneManager,
    GameObject,
    Rigidbody,
    SphereCollider,
    BoxCollider,
    Camera,
    Light,
    LightType,
    AudioSource,
    MonoBehaviour,
    Physics,
    Time,
    Vector3,
    ForceMode,
  } = unityMod;

  const {
    GL,
    createBloodGLContext,
    mat4Mul,
    mat4Perspective,
    mat4LookAt,
    mat4TRS,
  } = bloodGlMod;

  const { createBloodPhonkSynth } = phonkMod;

  // 1. Instantiate all 3 real Blood v0.0.28 zero-import Wasm engines
  const unityWasm = await loadBloodUnityEngine(unityWasmBytes);
  const gl = await createBloodGLContext(bloodGlWasmBytes, { width, height, skyBackdrop: true });
  const phonk = createBloodPhonkSynth(phonkWasmBytes);

  if (unityWasm.importCount !== 0 || gl.wasmImports !== 0 || phonk.importCount !== 0) {
    throw new Error(
      `QV-09 violation: expected 0 imports across all 3 Blood Wasm modules, got (${unityWasm.importCount}, ${gl.wasmImports}, ${phonk.importCount})`
    );
  }

  // Setup BloodGL program & uniforms
  const prog = gl.createProgram();
  gl.useProgram(prog);
  const uMvp = gl.getUniformLocation(prog, "uMvp");
  const uModel = gl.getUniformLocation(prog, "uModel");
  const uAlbedo = gl.getUniformLocation(prog, "uAlbedo");
  const uMatParams = gl.getUniformLocation(prog, "uMatParams");
  const uLightDir = gl.getUniformLocation(prog, "uLightDir");
  const uCamPos = gl.getUniformLocation(prog, "uCamPos");

  function uploadMesh(m) {
    const vb = gl.createBuffer();
    gl.bindBuffer(GL.ARRAY_BUFFER, vb);
    gl.bufferData(GL.ARRAY_BUFFER, m.vertices, GL.STATIC_DRAW);
    const ib = gl.createBuffer();
    gl.bindBuffer(GL.ELEMENT_ARRAY_BUFFER, ib);
    gl.bufferData(GL.ELEMENT_ARRAY_BUFFER, m.indices, GL.STATIC_DRAW);
    return { vb, ib, iCount: m.iCount, triCount: m.triCount };
  }

  const meshPed = uploadMesh(gl.createPedestalMesh(4.75, -1.16));
  const meshKnot = uploadMesh(gl.createTorusKnotMesh(1.18, 0.27));
  const meshOrb = uploadMesh(gl.createRibbedSphereMesh(0.68));
  const meshBeam = uploadMesh(createLaserBeamMesh(0.026, 12));

  const phonkCfg = phonk.defaultParams(0); // 132 BPM Drift Phonk (-14 LUFS)
  let oklabCap = 0.132;
  let scene = null;
  let entities = null;
  let currentFrame = 0;
  let lastTelemetry = null;
  let totalBounces = 0;

  // Custom MonoBehaviour driving harmonic pulses & logging ground impacts inside Blood ECS
  class KineticOrbController extends MonoBehaviour {
    constructor(phaseOffset) {
      super();
      this.phaseOffset = phaseOffset;
      this.bounces = 0;
    }
    onCollisionEnter(col) {
      if (col.isGround) {
        this.bounces += 1;
        totalBounces += 1;
      }
    }
    fixedUpdate(_fdt) {
      const rb = this.gameObject.getComponent(Rigidbody);
      if (!rb) return;
      const pos = this.gameObject.transform.position;
      // Strong radial centering spring keeps all 3 dynamic bouncing orbs richly framed across all 360 frames!
      const r = Math.hypot(pos.x, pos.z);
      if (r > 1.75) {
        const pull = -7.2 * (r - 1.75);
        rb.addForce(new Vector3((pos.x / r) * pull, 0, (pos.z / r) * pull), ForceMode.Force);
      } else if (r < 0.95 && r > 0.05) {
        const push = 4.5 * (0.95 - r);
        rb.addForce(new Vector3((pos.x / r) * push, 0, (pos.z / r) * push), ForceMode.Force);
      }
      // Smooth orbital swirl so spheres dance organically around the brass knot without flying off-stage
      const swirl = 0.45;
      rb.addForce(new Vector3(-pos.z * swirl, 0, pos.x * swirl), ForceMode.Force);
      // Beat-synced rebound pulse when resting low
      if (pos.y < -0.35 && Math.abs(rb.velocity.y) < 0.85) {
        rb.addForce(new Vector3(0, 4.4 + 0.6 * Math.sin(this.phaseOffset), 0), ForceMode.Impulse);
      }
    }
  }

  function buildScene() {
    if (scene) scene.dispose();
    totalBounces = 0;
    currentFrame = 0;

    scene = SceneManager.createScene(unityWasm, "BloodZeroGpuCapstone");
    Physics.gravity = new Vector3(0, -8.2, 0);
    Physics.groundY = -1.16;
    Physics.groundEnabled = true;
    Time.fixedDeltaTime = 1 / 48;
    Time.timeScale = 1.0;

    const camObj = new GameObject("MainCamera", {
      position: new Vector3(0.25, 2.35, 6.25),
      tag: "MainCamera",
    });
    const cam = camObj.addComponent(Camera, {
      fieldOfView: 36,
      aspect: width / height,
      nearClipPlane: 0.25,
      farClipPlane: 45.0,
    });

    const keyLightObj = new GameObject("KeyLight", { position: new Vector3(4.5, 6.5, 3.8) });
    keyLightObj.addComponent(Light, { type: LightType.Directional, color: [1.0, 0.95, 0.88], intensity: 1.75 });

    // Static Basalt Pedestal collider
    const pedObj = new GameObject("BasaltPedestal", {
      position: new Vector3(0, -1.66, 0),
      tag: "Floor",
      layer: 1,
    });
    pedObj.addComponent(BoxCollider, { size: new Vector3(9.5, 1.0, 9.5) });

    // Central Horological Brushed-Brass Torus Knot (Parent of orbiting satellites!)
    const knotObj = new GameObject("HorologicalKnot", {
      position: new Vector3(0, 0.30, 0),
      eulerAngles: new Vector3(28, 35, 12),
      tag: "Hero",
      layer: 3,
    });
    knotObj.addComponent(SphereCollider, { radius: 0.92 });

    // 2 Parent->Child Orbiting Satellites attached directly to HorologicalKnot via Blood ECS hierarchy!
    const satA = new GameObject("SatelliteBrass", {
      parent: knotObj,
      position: new Vector3(1.52, 0.52, 0.0),
      scale: new Vector3(0.36, 0.36, 0.36),
      layer: 2,
    });
    const satB = new GameObject("SatelliteTitanium", {
      parent: knotObj,
      position: new Vector3(-1.46, -0.34, 0.38),
      scale: new Vector3(0.32, 0.32, 0.32),
      layer: 2,
    });

    // 3 Dynamic Rigid-Body Bouncing Planetary Orbs (real gravity + bounce + orbital swirl!)
    const orb1 = new GameObject("TitaniumOrb", {
      position: new Vector3(1.68, 1.45, 0.48),
      layer: 2,
    });
    const rb1 = orb1.addComponent(Rigidbody, { mass: 1.1, restitution: 0.86, drag: 0.10, useGravity: true });
    orb1.addComponent(SphereCollider, { radius: 0.62 });
    orb1.addComponent(AudioSource, { clipId: 1, volume: 0.85, playOnAwake: true, playOnCollision: true });
    orb1.addComponent(new KineticOrbController(0.0));
    rb1.addForce(new Vector3(-0.25, 0.2, 0.45), ForceMode.Impulse);

    const orb2 = new GameObject("BronzeOrb", {
      position: new Vector3(-1.68, 1.85, -0.38),
      layer: 2,
    });
    const rb2 = orb2.addComponent(Rigidbody, { mass: 1.0, restitution: 0.85, drag: 0.10, useGravity: true });
    orb2.addComponent(SphereCollider, { radius: 0.56 });
    orb2.addComponent(AudioSource, { clipId: 2, volume: 0.8, playOnCollision: true });
    orb2.addComponent(new KineticOrbController(2.1));
    rb2.addForce(new Vector3(0.30, 0.0, -0.40), ForceMode.Impulse);

    const orb3 = new GameObject("CopperOrb", {
      position: new Vector3(0.18, 2.25, -1.58),
      layer: 2,
    });
    const rb3 = orb3.addComponent(Rigidbody, { mass: 0.9, restitution: 0.86, drag: 0.10, useGravity: true });
    orb3.addComponent(SphereCollider, { radius: 0.50 });
    orb3.addComponent(AudioSource, { clipId: 3, volume: 0.78, playOnCollision: true });
    orb3.addComponent(new KineticOrbController(4.2));
    rb3.addForce(new Vector3(0.42, -0.15, 0.24), ForceMode.Impulse);

    entities = { camObj, cam, pedObj, knotObj, satA, satB, orb1, orb2, orb3 };
  }

  buildScene();

  function actForFrame(fi) {
    if (fi < 120) return 1;
    if (fi < 240) return 2;
    return 3;
  }

  function stepAndRenderFrame(targetFrameIdx = null) {
    if (targetFrameIdx !== null && targetFrameIdx < currentFrame) {
      buildScene();
    }
    const desired = targetFrameIdx === null ? currentFrame + 1 : targetFrameIdx;
    const stepsNeeded = Math.max(1, desired - currentFrame);

    const tPhys0 = performance.now();
    let act = actForFrame(currentFrame);
    for (let s = 0; s < stepsNeeded; s++) {
      const fi = currentFrame;
      const tSec = fi / 24.0;
      act = actForFrame(fi);

      // Beat energy straight from compiled blood_phonk_synth.wasm!
      const beatE = phonk.beatEnergy(tSec, phonkCfg.bpm);

      // Smooth sculptural rotation & subtle beat breathing on HorologicalKnot parent
      const knotY = 0.28 + 0.14 * Math.sin(tSec * 1.35) + beatE * 0.05;
      entities.knotObj.transform.localPosition = new Vector3(0, knotY, 0);
      entities.knotObj.transform.localEulerAngles = new Vector3(
        26 + 14 * Math.sin(tSec * 0.62),
        tSec * 38.0,
        10 + 10 * Math.cos(tSec * 0.48)
      );

      // Act II rhythmic kinetic impulse on frame 124 and frame 184
      if (fi === 124) {
        entities.orb1.getComponent(Rigidbody)?.addForce(new Vector3(-1.4, 5.2, 1.1), ForceMode.Impulse);
        entities.orb2.getComponent(Rigidbody)?.addForce(new Vector3(1.2, 4.6, -1.2), ForceMode.Impulse);
      } else if (fi === 184) {
        entities.orb3.getComponent(Rigidbody)?.addForce(new Vector3(-0.9, 5.4, 1.3), ForceMode.Impulse);
      }

      // Step 2 fixed physics substeps (1/48s each = 1/24s frame) inside blood_unity_engine.wasm!
      scene.step(1 / 24);
      currentFrame += 1;
    }

    const tSec = (currentFrame - 1) / 24.0;
    act = actForFrame(currentFrame - 1);
    const beatE = phonk.beatEnergy(tSec, phonkCfg.bpm);

    // 3-Act Smooth Telephoto Camera Choreography
    let az, rad, camY, lookY;
    if (act === 1) {
      az = 0.08 + tSec * 0.34;
      rad = 6.35 - tSec * 0.14;
      camY = 2.45 - tSec * 0.06;
      lookY = 0.18;
    } else if (act === 2) {
      const lt = tSec - 5.0;
      az = 1.78 + lt * 0.42;
      rad = 5.65 + 0.35 * Math.sin(lt * 0.7);
      camY = 1.85 + 0.45 * Math.sin(lt * 0.55);
      lookY = 0.16;
    } else {
      const lt = tSec - 10.0;
      az = 3.88 + lt * 0.32;
      rad = 5.95 + lt * 0.12;
      camY = 2.15 + lt * 0.12;
      lookY = 0.18;
    }
    const camEye = [Math.sin(az) * rad, camY, Math.cos(az) * rad];
    entities.camObj.transform.localPosition = new Vector3(camEye[0], camEye[1], camEye[2]);
    // Also exercise Blood Camera matrix export
    entities.cam.getMatrices();

    // Analytical Physics.Raycast from overhead laser scanner targeting dynamic orb1 / Hero core!
    const targetOrbPos = act === 2 ? entities.orb2.transform.position : entities.orb1.transform.position;
    const scanOrigin = new Vector3(Math.sin(tSec * 1.1) * 1.4, 3.65, Math.cos(tSec * 1.1) * 1.4);
    const rayDir = targetOrbPos.sub(scanOrigin).normalized;
    const rayHit = Physics.Raycast(scanOrigin, rayDir, 18.0, (1 << 2) | (1 << 3), false);
    const stateHash = scene.stateHash();
    const physicsMs = performance.now() - tPhys0;

    // ---------------------------------------------------------------------
    // Pure-Blood Zero-GPU Software Rasterization via `blood_gl.wasm` (30B)
    // ---------------------------------------------------------------------
    const tRast0 = performance.now();
    const proj = mat4Perspective((36 * Math.PI) / 180, width / height, 0.25, 45.0);
    const view = mat4LookAt(camEye, [0.0, lookY, 0.0], [0, 1, 0]);
    const vp = mat4Mul(proj, view);

    gl.resetCommandStream();
    gl.viewport(0, 0, width, height);
    gl.clearColor(0.085, 0.105, 0.145, 1.0);
    gl.enable(GL.DEPTH_TEST);
    gl.enable(GL.CULL_FACE);
    gl.useProgram(prog);
    gl.clear(GL.COLOR_BUFFER_BIT | GL.DEPTH_BUFFER_BIT);
    gl.uniform4f(uLightDir, 0.62, 0.78, 0.48, 1.75 + beatE * 0.18);

    const cap = Math.min(0.145, Math.max(0.04, oklabCap));
    function drawObj(mesh, modelMat, albedo, matParams, patternMode = 0.0) {
      const mvp = mat4Mul(vp, modelMat);
      gl.uniformMatrix4fv(uMvp, false, mvp);
      gl.uniformMatrix4fv(uModel, false, modelMat);
      gl.uniform4f(uAlbedo, ...albedo);
      gl.uniform4f(uMatParams, matParams[0], matParams[1], cap, matParams[3]);
      gl.uniform4f(uCamPos, camEye[0], camEye[1], camEye[2], patternMode);
      gl.bindBuffer(GL.ARRAY_BUFFER, mesh.vb);
      gl.bindBuffer(GL.ELEMENT_ARRAY_BUFFER, mesh.ib);
      gl.drawElements(GL.TRIANGLES, mesh.iCount, GL.UNSIGNED_INT, 0);
    }

    // 1. Carved dark basalt turntable plinth (patternMode=1.0 contact AO!)
    drawObj(meshPed, mat4TRS(0, 0, 0, 0, tSec * 0.18, 0, 1, 1, 1), [0.065, 0.075, 0.095, 0.35], [0.46, 0.26, cap, 0.08], 1.0);

    // 2. Central Horological Brushed-Brass Torus Knot driven by Blood ECS localToWorldMatrix!
    const knotMat = mat4ScaleVec(entities.knotObj.transform.localToWorldMatrix, 0.94, 0.94, 0.94);
    drawObj(meshKnot, knotMat, [0.78, 0.56, 0.26, 0.88], [0.18, 0.58, cap, 0.10], 0.0);

    // 3-5. Three Dynamic Bouncing Planetary Orbs (exact Blood Rigidbody localToWorldMatrix!)
    const o1Mat = mat4ScaleVec(entities.orb1.transform.localToWorldMatrix, 0.91, 0.91, 0.91);
    drawObj(meshOrb, o1Mat, [0.34, 0.42, 0.52, 0.86], [0.20, 0.62, cap, 0.09], 0.0);

    const o2Mat = mat4ScaleVec(entities.orb2.transform.localToWorldMatrix, 0.82, 0.82, 0.82);
    drawObj(meshOrb, o2Mat, [0.48, 0.30, 0.20, 0.80], [0.24, 0.54, cap, 0.09], 0.0);

    const o3Mat = mat4ScaleVec(entities.orb3.transform.localToWorldMatrix, 0.74, 0.74, 0.74);
    drawObj(meshOrb, o3Mat, [0.64, 0.44, 0.26, 0.84], [0.22, 0.56, cap, 0.09], 0.0);

    // 6-7. Two Parent->Child Orbiting Satellites (exact Blood ECS hierarchy localToWorldMatrix!)
    drawObj(meshOrb, new Float32Array(entities.satA.transform.localToWorldMatrix), [0.80, 0.62, 0.34, 0.90], [0.18, 0.60, cap, 0.10], 0.0);
    drawObj(meshOrb, new Float32Array(entities.satB.transform.localToWorldMatrix), [0.40, 0.48, 0.56, 0.88], [0.20, 0.58, cap, 0.10], 0.0);

    // 8. Visible Physics.Raycast Laser Telemetry Beam (rendered whenever raycast strikes a collider!)
    if (rayHit && rayHit.hit && rayHit.point) {
      const hp = [rayHit.point.x, rayHit.point.y, rayHit.point.z];
      const beamMat = mat4Segment([scanOrigin.x, scanOrigin.y, scanOrigin.z], hp);
      drawObj(meshBeam, beamMat, [0.86, 0.66, 0.32, 0.65], [0.22, 0.75, cap, 0.32], 0.0);
    }

    const rgbaTopDown = gl.getFramebufferTopDown();
    const frameStats = gl.getFrameStats();
    const cmdSummary = gl.getCommandStreamSummary();
    const rasterMs = performance.now() - tRast0;

    lastTelemetry = {
      frameIdx: currentFrame - 1,
      timeS: Number(tSec.toFixed(3)),
      act,
      actName: ACT_META[act - 1].name,
      physicsMs: Number(physicsMs.toFixed(2)),
      rasterMs: Number(rasterMs.toFixed(2)),
      totalMs: Number((physicsMs + rasterMs).toFixed(2)),
      drawCalls: frameStats.drawCalls,
      drawnTris: frameStats.drawnTris,
      culledTris: frameStats.culledTris,
      pixelsShaded: frameStats.pixelsShaded,
      cmdWords: cmdSummary.words,
      cmdChecksumHex: cmdSummary.checksumHex,
      stateHash,
      raycastHit: Boolean(rayHit && rayHit.hit),
      raycastEntity: rayHit && rayHit.hit ? rayHit.gameObject?.name || "Collider" : "none",
      raycastDist: rayHit && rayHit.hit ? Number(rayHit.distance.toFixed(3)) : null,
      totalBounces,
      beatEnergy: Number(beatE.toFixed(3)),
      oklabCap: cap,
      wasmImportsTotal: unityWasm.importCount + gl.wasmImports + phonk.importCount,
    };

    return { rgbaTopDown, width, height, telemetry: lastTelemetry };
  }

  function renderPhonkStereoF32(durationSec = 15.0, sampleRate = 48000, styleId = 0) {
    const totalFrames = Math.round(durationSec * sampleRate);
    const cfg = phonk.defaultParams(styleId);
    const chunkFrames = 48000;
    const left = new Float32Array(totalFrames);
    const right = new Float32Array(totalFrames);
    for (let offset = 0; offset < totalFrames; offset += chunkFrames) {
      const n = Math.min(chunkFrames, totalFrames - offset);
      const res = phonk.renderStereoF32(n, offset, sampleRate, cfg);
      left.set(res.left, offset);
      right.set(res.right, offset);
    }
    return { left, right, sampleRate, totalFrames, bpm: cfg.bpm, styleId };
  }

  return {
    width,
    height,
    wasmInfo: {
      unityImports: unityWasm.importCount,
      unityExports: unityWasm.exportNames.length,
      bloodGlImports: gl.wasmImports,
      bloodGlExports: gl.bglExports.length,
      phonkImports: phonk.importCount,
      phonkExports: phonk.exportedSymbols.length,
    },
    setOklabCap(v) {
      oklabCap = Math.min(0.145, Math.max(0.04, Number(v)));
    },
    getOklabCap() {
      return oklabCap;
    },
    reset() {
      buildScene();
    },
    jumpToAct(actNum) {
      const meta = ACT_META[Math.max(0, Math.min(2, actNum - 1))];
      const target = meta.startFrame + 24;
      buildScene();
      return stepAndRenderFrame(target);
    },
    stepAndRenderFrame,
    renderPhonkStereoF32,
    getLastTelemetry: () => lastTelemetry,
    dispose() {
      if (scene) scene.dispose();
      gl.dispose();
    },
  };
}
