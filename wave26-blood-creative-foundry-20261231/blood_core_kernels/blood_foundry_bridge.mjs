/**
 * Wave 26-Prep — Environment-Neutral Blood v0.0.28 Zero-Import Wasm Bridge (`blood_foundry_bridge.mjs`)
 * Works identically in Node.js and modern browsers with ZERO external dependencies or Wasm imports.
 */

export function createBloodFoundry(wasmBytes) {
  const mod = new WebAssembly.Module(wasmBytes);
  const imports = WebAssembly.Module.imports(mod);
  if (imports.length !== 0) {
    throw new Error(`Expected pure zero-import Blood Wasm module, got ${imports.length} imports`);
  }
  const instance = new WebAssembly.Instance(mod, {});
  const e = instance.exports;
  if (typeof e.__wasm_call_ctors === "function") {
    e.__wasm_call_ctors();
  }

  const exportedSymbols = Object.keys(e).filter((k) => k.startsWith("tf_")).sort();

  function alloc(bytes, align = 16) {
    const ptr = e.blood_alloc(bytes, align) >>> 0;
    if (!ptr) throw new Error(`blood_alloc(${bytes}, ${align}) returned NULL`);
    return ptr;
  }

  function free(ptr, bytes) {
    if (ptr) e.blood_free(ptr, bytes);
  }

  function withScratch(bytes, fn) {
    const ptr = alloc(bytes, 16);
    try {
      return fn(ptr);
    } finally {
      free(ptr, bytes);
    }
  }

  // Struct packing helpers matching `build/teleion_foundry.h` static_assert layouts
  function writeFactoryConfig(ptr, cfg) {
    const dv = new DataView(e.memory.buffer, ptr, 48);
    dv.setInt32(0, cfg.styleId ?? 0, true);
    dv.setInt32(4, cfg.fps ?? 24, true);
    dv.setInt32(8, cfg.width ?? 1920, true);
    dv.setInt32(12, cfg.height ?? 1080, true);
    dv.setFloat64(16, cfg.durationS ?? 12.0, true);
    dv.setFloat64(24, cfg.bpm ?? 132.0, true);
    dv.setFloat64(32, cfg.targetLufs ?? -16.0, true);
    dv.setFloat64(40, cfg.maxOklabC ?? 0.14, true);
  }

  function readFrameState(ptr) {
    const dv = new DataView(e.memory.buffer, ptr, 96);
    return {
      frameIdx: dv.getInt32(0, true),
      shotId: dv.getInt32(4, true),
      beatIdx: dv.getInt32(8, true),
      styleMode: dv.getInt32(12, true),
      captionActive: dv.getInt32(16, true),
      captionCueId: dv.getInt32(20, true),
      captionStartMs: dv.getInt32(24, true),
      captionEndMs: dv.getInt32(28, true),
      timeS: dv.getFloat64(32, true),
      beatPhase: dv.getFloat64(40, true),
      beatEnergy: dv.getFloat64(48, true),
      camX: dv.getFloat64(56, true),
      camY: dv.getFloat64(64, true),
      camZ: dv.getFloat64(72, true),
      camYaw: dv.getFloat64(80, true),
      guardTarget: dv.getFloat64(88, true),
    };
  }

  function writeLearner(ptr, st) {
    const dv = new DataView(e.memory.buffer, ptr, 72);
    dv.setFloat64(0, st.wExposure ?? 1.05, true);
    dv.setFloat64(8, st.wContrast ?? 1.12, true);
    dv.setFloat64(16, st.wChromaCap ?? 0.135, true);
    dv.setFloat64(24, st.wGrain ?? 0.032, true);
    dv.setFloat64(32, st.wLeadr ?? 0.56, true);
    dv.setFloat64(40, st.wTempoNorm ?? 0.55, true);
    dv.setFloat64(48, st.lastLoss ?? 1.0, true);
    dv.setFloat64(56, st.emaLoss ?? 1.0, true);
    dv.setInt32(64, st.steps ?? 0, true);
    dv.setInt32(68, 0, true);
  }

  function readLearner(ptr) {
    const dv = new DataView(e.memory.buffer, ptr, 72);
    return {
      wExposure: dv.getFloat64(0, true),
      wContrast: dv.getFloat64(8, true),
      wChromaCap: dv.getFloat64(16, true),
      wGrain: dv.getFloat64(24, true),
      wLeadr: dv.getFloat64(32, true),
      wTempoNorm: dv.getFloat64(40, true),
      lastLoss: dv.getFloat64(48, true),
      emaLoss: dv.getFloat64(56, true),
      steps: dv.getInt32(64, true),
    };
  }

  return Object.freeze({
    importCount: imports.length,
    exportedSymbols,
    exports: e,

    // 1. phonk_dsp.blood
    dspSample: (idx, sr = 48000, bpm = 132, drive = 2.4, cowbellGain = 0.55) =>
      e.tf_dsp_sample(idx, sr, bpm, drive, cowbellGain),
    dspBeatEnergy: (timeS, bpm = 132) => e.tf_dsp_beat_energy(timeS, bpm),
    dspRenderF32(numSamples, startSample = 0, sr = 48000, bpm = 132, drive = 2.4, cowbellGain = 0.55) {
      return withScratch(numSamples * 4, (ptr) => {
        const written = e.tf_dsp_render_f32(ptr, numSamples, startSample, sr, bpm, drive, cowbellGain);
        if (written !== numSamples) throw new Error(`tf_dsp_render_f32 returned ${written}`);
        return new Float32Array(e.memory.buffer.slice(ptr, ptr + numSamples * 4));
      });
    },
    dspRenderI16(numSamples, startSample = 0, sr = 48000, bpm = 132, drive = 2.4, cowbellGain = 0.55) {
      return withScratch(numSamples * 2, (ptr) => {
        const written = e.tf_dsp_render_i16(ptr, numSamples, startSample, sr, bpm, drive, cowbellGain);
        if (written !== numSamples) throw new Error(`tf_dsp_render_i16 returned ${written}`);
        return new Int16Array(e.memory.buffer.slice(ptr, ptr + numSamples * 2));
      });
    },

    // 2. phonk_3d_world.blood
    worldRoadX: (z) => e.tf_world_road_x(z),
    worldRoadY: (z) => e.tf_world_road_y(z),
    worldProject(cam, pt, beatEnergy = 0.5) {
      return withScratch(7 * 8, (ptr) => {
        const rc = e.tf_world_project(
          ptr, 7,
          cam.x, cam.y, cam.z, cam.yaw, cam.pitch, cam.fov, cam.width, cam.height,
          pt[0], pt[1], pt[2], beatEnergy
        );
        if (rc !== 1) return null;
        const v = new Float64Array(e.memory.buffer, ptr, 7);
        return { ndcX: v[0], ndcY: v[1], pxU: v[2], pxV: v[3], depth: v[4], fog: v[5], rimBoost: v[6] };
      });
    },
    worldGenerateArchMesh(archCount, segsPerArch, zStart, zStep, timeS, beatEnergy) {
      const totalVerts = archCount * (segsPerArch + 1);
      const floats = totalVerts * 8;
      return withScratch(floats * 4, (ptr) => {
        const count = e.tf_world_generate_arch_mesh(ptr, floats, archCount, segsPerArch, zStart, zStep, timeS, beatEnergy);
        if (count !== totalVerts) throw new Error(`tf_world_generate_arch_mesh returned ${count}`);
        return new Float32Array(e.memory.buffer.slice(ptr, ptr + floats * 4));
      });
    },
    worldWetSpecular(z, lateral, roughness, beatEnergy, timeS) {
      return withScratch(24, (ptr) => {
        const rc = e.tf_world_wet_specular(ptr, 3, z, lateral, roughness, beatEnergy, timeS);
        if (rc !== 0) throw new Error(`tf_world_wet_specular returned ${rc}`);
        return Array.from(new Float64Array(e.memory.buffer, ptr, 3));
      });
    },

    // 3. stylizer_oklab.blood
    rgbToOklab(r, g, b) {
      return withScratch(40, (ptr) => {
        const rc = e.tf_style_rgb_to_oklab(r, g, b, ptr, 5);
        if (rc !== 0) throw new Error(`tf_style_rgb_to_oklab returned ${rc}`);
        const v = new Float64Array(e.memory.buffer, ptr, 5);
        return { L: v[0], a: v[1], b: v[2], C: v[3], H: v[4] };
      });
    },
    oklabToRgb(L, a, b) {
      return withScratch(24, (ptr) => {
        const rc = e.tf_style_oklab_to_rgb(L, a, b, ptr, 3);
        if (rc !== 0) throw new Error(`tf_style_oklab_to_rgb returned ${rc}`);
        return Array.from(new Float64Array(e.memory.buffer, ptr, 3));
      });
    },
    clampChromaRgb(r, g, b, maxC = 0.145) {
      return withScratch(24, (ptr) => {
        const rc = e.tf_style_clamp_chroma_rgb(r, g, b, maxC, ptr, 3);
        if (rc !== 0) throw new Error(`tf_style_clamp_chroma_rgb returned ${rc}`);
        return Array.from(new Float64Array(e.memory.buffer, ptr, 3));
      });
    },
    processRgba(rgbaBytes, width, height, mode = 0, maxC = 0.14, contrast = 1.16, halation = 0.08) {
      return withScratch(rgbaBytes.length, (ptr) => {
        new Uint8Array(e.memory.buffer, ptr, rgbaBytes.length).set(rgbaBytes);
        const px = e.tf_style_process_rgba(ptr, rgbaBytes.length, width, height, mode, maxC, contrast, halation);
        if (px !== width * height) throw new Error(`tf_style_process_rgba returned ${px}`);
        return new Uint8Array(e.memory.buffer.slice(ptr, ptr + rgbaBytes.length));
      });
    },

    // 4. analyzer_learner.blood
    analyzeAudio(pcmF32) {
      const pcmPtr = alloc(pcmF32.length * 4, 16);
      const outPtr = alloc(40, 16);
      try {
        new Float32Array(e.memory.buffer, pcmPtr, pcmF32.length).set(pcmF32);
        const rc = e.tf_analyze_audio(pcmPtr, pcmF32.length, outPtr, 5);
        if (rc !== 0) throw new Error(`tf_analyze_audio returned ${rc}`);
        const v = new Float64Array(e.memory.buffer, outPtr, 5);
        return { rms: v[0], peakDbfs: v[1], estLufs: v[2], zcr: v[3], spectralFlux: v[4] };
      } finally {
        free(outPtr, 40);
        free(pcmPtr, pcmF32.length * 4);
      }
    },
    analyzeFrameRgba(rgbaBytes, width, height) {
      const imgPtr = alloc(rgbaBytes.length, 16);
      const outPtr = alloc(48, 16);
      try {
        new Uint8Array(e.memory.buffer, imgPtr, rgbaBytes.length).set(rgbaBytes);
        const rc = e.tf_analyze_frame_rgba(imgPtr, rgbaBytes.length, width, height, outPtr, 6);
        if (rc !== 0) throw new Error(`tf_analyze_frame_rgba returned ${rc}`);
        const v = new Float64Array(e.memory.buffer, outPtr, 6);
        const guardProxy = e.tf_learner_predict_guard_score(outPtr, 6);
        return {
          yavg255: v[0],
          lumaStd: v[1],
          sobelEdgeDensity: v[2],
          entropyBits: v[3],
          oklabMeanC: v[4],
          oklabP90C: v[5],
          guardProxy,
        };
      } finally {
        free(outPtr, 48);
        free(imgPtr, rgbaBytes.length);
      }
    },
    learnerStep(state, target6, lr = 0.12) {
      const stPtr = alloc(72, 16);
      const tgtPtr = alloc(48, 16);
      try {
        writeLearner(stPtr, state);
        new Float64Array(e.memory.buffer, tgtPtr, 6).set(target6);
        const loss = e.tf_learner_step(stPtr, tgtPtr, 6, lr);
        if (loss < 0) throw new Error(`tf_learner_step returned ${loss}`);
        return { loss, state: readLearner(stPtr) };
      } finally {
        free(tgtPtr, 48);
        free(stPtr, 72);
      }
    },

    // 5. content_factory.blood
    factoryPlanShots(cfg, maxShots = 16) {
      const cfgPtr = alloc(48, 16);
      const outPtr = alloc(maxShots * 16, 16);
      try {
        writeFactoryConfig(cfgPtr, cfg);
        const n = e.tf_factory_plan_shots(cfgPtr, outPtr, maxShots * 4);
        if (n < 1) throw new Error(`tf_factory_plan_shots returned ${n}`);
        const raw = new Int32Array(e.memory.buffer, outPtr, n * 4);
        const shots = [];
        for (let i = 0; i < n; i++) {
          shots.push({
            shotId: i,
            startFrame: raw[i * 4 + 0],
            endFrame: raw[i * 4 + 1],
            styleMode: raw[i * 4 + 2],
            camPreset: raw[i * 4 + 3],
          });
        }
        return shots;
      } finally {
        free(outPtr, maxShots * 16);
        free(cfgPtr, 48);
      }
    },
    factoryEvalFrame(cfg, frameIdx) {
      const cfgPtr = alloc(48, 16);
      const outPtr = alloc(96, 16);
      try {
        writeFactoryConfig(cfgPtr, cfg);
        const rc = e.tf_factory_eval_frame(cfgPtr, frameIdx, outPtr);
        if (rc !== 0) throw new Error(`tf_factory_eval_frame returned ${rc}`);
        return readFrameState(outPtr);
      } finally {
        free(outPtr, 96);
        free(cfgPtr, 48);
      }
    },
    factoryClosedLoopTick(cfg, frameIdx, learnerState) {
      const cfgPtr = alloc(48, 16);
      const outPtr = alloc(96, 16);
      const lrnPtr = alloc(72, 16);
      const rgbPtr = alloc(24, 16);
      try {
        writeFactoryConfig(cfgPtr, cfg);
        writeLearner(lrnPtr, learnerState);
        const loss = e.tf_factory_closed_loop_tick(cfgPtr, frameIdx, outPtr, lrnPtr, rgbPtr, 3);
        if (loss < 0) throw new Error(`tf_factory_closed_loop_tick returned ${loss}`);
        return {
          loss,
          frame: readFrameState(outPtr),
          learner: readLearner(lrnPtr),
          rgbPreview: Array.from(new Float64Array(e.memory.buffer, rgbPtr, 3)),
        };
      } finally {
        free(rgbPtr, 24);
        free(lrnPtr, 72);
        free(outPtr, 96);
        free(cfgPtr, 48);
      }
    },
  });
}
