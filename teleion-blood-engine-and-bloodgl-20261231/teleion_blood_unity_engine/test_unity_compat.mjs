#!/usr/bin/env node
/**
 * Wave 30A — TeleionBloodEngine Unity-API Compatibility & 10,000-Step Determinism Self-Test.
 * Exercises zero-import `build/blood_unity_engine.wasm` via `blood_unity_shim.mjs` and writes:
 *   - `build/unity_compat_receipt.json`
 *   - `sample_scene.bloodscene.json`
 */

import { writeFile } from "node:fs/promises";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import {
  loadBloodUnityEngine,
  SceneManager,
  GameObject,
  Transform,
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
  Input,
  Vector3,
  ForceMode,
} from "./blood_unity_shim.mjs";

function assert(cond, msg) {
  if (!cond) throw new Error(`ASSERTION FAILED: ${msg}`);
}

function approx(a, b, tol = 1e-6) {
  return Math.abs(a - b) <= tol;
}

class LifecycleProbe extends MonoBehaviour {
  constructor(log) {
    super();
    this.log = log;
    this.awakeCount = 0;
    this.startCount = 0;
    this.fixedCount = 0;
    this.updateCount = 0;
    this.lateCount = 0;
    this.collisions = [];
    this.audioEvents = [];
    this.destroyed = false;
  }
  awake() { this.awakeCount++; this.log.push(`awake:${this.gameObject.name}`); }
  start() { this.startCount++; this.log.push(`start:${this.gameObject.name}`); }
  fixedUpdate(fdt) {
    this.fixedCount++;
    if (Input.getKey("Jump") && this.fixedCount === 1) {
      this.gameObject.getComponent(Rigidbody)?.addForce(new Vector3(1.5, 0, 0), ForceMode.Impulse);
    }
    this.lastFdt = fdt;
  }
  update(dt) { this.updateCount++; this.lastDt = dt; }
  lateUpdate(_dt) { this.lateCount++; }
  onCollisionEnter(col) { this.collisions.push(col); }
  onAudioTrigger(evt) { this.audioEvents.push(evt); }
  onDestroy() { this.destroyed = true; this.log.push(`destroy:${this.gameObject.name}`); }
}

async function main() {
  const t0 = performance.now();
  const wasmUrl = new URL("./build/blood_unity_engine.wasm", import.meta.url);
  const wasmBytes = await readFile(wasmUrl);
  const wasmSha256 = createHash("sha256").update(wasmBytes).digest("hex");
  const wasm = await loadBloodUnityEngine(wasmBytes);
  const checks = [];

  // 1. Zero-import Wasm + 16 exports
  assert(wasm.importCount === 0, "expected 0 Wasm imports");
  assert(wasm.exportNames.length === 16, "expected 16 bue_* exports");
  checks.push({
    name: "zero_import_wasm_16_exports",
    ok: true,
    detail: { wasmBytes: wasm.wasmBytes, importCount: wasm.importCount, exportCount: wasm.exportNames.length },
  });

  // 2. Parent / Child / Grandchild Transform TRS Inheritance + setParent(worldPositionStays)
  {
    const scene = SceneManager.createScene(wasm, "HierarchyTest");
    const root = new GameObject("Root", { position: new Vector3(10, 2, -4), eulerAngles: new Vector3(0, 90, 0), scale: new Vector3(2, 2, 2) });
    const child = new GameObject("Child", { parent: root, position: new Vector3(0, 1, 3) });
    const grand = new GameObject("Grandchild", { parent: child, position: new Vector3(1, 0, 0) });

    // Child local (0,1,3) -> rotY +90 -> (3,1,0) -> scale x2 -> (6,2,0) -> + root(10,2,-4) = (16,4,-4)
    const cw = child.transform.position;
    assert(approx(cw.x, 16, 1e-10) && approx(cw.y, 4, 1e-10) && approx(cw.z, -4, 1e-10), `child world pos mismatch: ${cw.toArray()}`);
    // Grandchild local (1,0,0) -> rotY +90 -> (0,0,-1) -> scale x2 -> (0,0,-2) + child(16,4,-4) = (16,4,-6)
    const gw = grand.transform.position;
    assert(approx(gw.x, 16, 1e-10) && approx(gw.y, 4, 1e-10) && approx(gw.z, -6, 1e-10), `grand world pos mismatch: ${gw.toArray()}`);

    // TransformPoint <-> InverseTransformPoint roundtrip
    const localProbe = new Vector3(2.5, -1.25, 0.75);
    const worldProbe = grand.transform.transformPoint(localProbe);
    const roundTrip = grand.transform.inverseTransformPoint(worldProbe);
    const rtErr = Vector3.distance(localProbe, roundTrip);
    assert(rtErr < 1e-10, `TransformPoint round-trip err ${rtErr}`);

    // Reparent grand to world with worldPositionStays=true -> world pos unchanged!
    grand.transform.setParent(null, true);
    const gwAfter = grand.transform.position;
    const stayErr = Vector3.distance(gw, gwAfter);
    assert(stayErr < 1e-10, `worldPositionStays drift ${stayErr}`);

    scene.dispose();
    checks.push({
      name: "transform_hierarchy_trs_and_reparent",
      ok: true,
      detail: { childWorld: cw.toArray(), grandWorld: gw.toArray(), roundTripErr: Number(rtErr.toExponential(3)), worldStayErr: Number(stayErr.toExponential(3)) },
    });
  }

  // 3. Rigid-Body Gravity Drop, Ground Bounce, Sphere-Sphere Impact & AudioSource Triggers
  {
    const scene = SceneManager.createScene(wasm, "PhysicsBounceTest");
    Physics.gravity = new Vector3(0, -9.81, 0);
    Physics.groundY = 0;
    Physics.groundEnabled = true;

    const ball = new GameObject("BounceBall", { position: new Vector3(0, 6.0, 0), tag: "Player", meshId: 2 });
    const rb = ball.addComponent(Rigidbody, { mass: 1.5, restitution: 0.82, drag: 0.0, useGravity: true });
    ball.addComponent(SphereCollider, { radius: 0.5 });
    ball.addComponent(AudioSource, { clipId: 2, volume: 0.9, playOnAwake: true, playOnCollision: true });

    const log = [];
    const probe = ball.addComponent(new LifecycleProbe(log));
    Input.setKey("Jump", true);
    Input.setAxis("Horizontal", 0.75);

    let minY = 999;
    let maxUpVel = -999;
    let peakAfterBounce = 0;
    let bounced = false;
    for (let f = 0; f < 100; f++) {
      scene.step(0.02);
      const y = ball.transform.position.y;
      const vy = rb.velocity.y;
      if (y < minY) minY = y;
      if (vy > maxUpVel) maxUpVel = vy;
      if (vy > 2.0) bounced = true;
      if (bounced && y > peakAfterBounce) peakAfterBounce = y;
    }

    assert(probe.awakeCount === 1 && probe.startCount === 1, "Awake/Start must fire exactly once");
    assert(log[0] === "awake:BounceBall" && log[1] === "start:BounceBall", `wrong lifecycle order: ${log.slice(0, 3)}`);
    assert(probe.fixedCount === 100 && probe.updateCount === 100 && probe.lateCount === 100, "Fixed/Update/LateUpdate counts mismatch");
    assert(bounced && maxUpVel > 7.0 && peakAfterBounce > 3.5, `bounce physics failed: maxUpVel=${maxUpVel}, peak=${peakAfterBounce}`);
    assert(probe.collisions.some((c) => c.isGround), "missing ground ON_COLLISION_ENTER");
    assert(probe.audioEvents.length >= 2, `expected awake + collision audio triggers, got ${probe.audioEvents.length}`);
    assert(ball.transform.position.x > 0.5, "Input Jump impulse on FixedUpdate #1 failed to move ball along +X");
    assert(approx(Time.time, 2.0, 1e-9) && Time.frameCount === 100 && Time.fixedStepCount === 100, "Time counters mismatch");
    assert(approx(Input.getAxis("Horizontal"), 0.75, 1e-9), "Input axis mismatch");

    scene.dispose();
    checks.push({
      name: "rigidbody_bounce_lifecycle_input_audio",
      ok: true,
      detail: {
        minY: Number(minY.toFixed(4)),
        maxBounceVelY: Number(maxUpVel.toFixed(4)),
        peakAfterBounceY: Number(peakAfterBounce.toFixed(4)),
        groundCollisions: probe.collisions.filter((c) => c.isGround).length,
        audioTriggers: probe.audioEvents.length,
        lifecycleOrder: log.slice(0, 2),
      },
    });
  }

  // 4. Exact Analytical Physics.Raycast Accuracy (< 1e-6, actually < 1e-12!) + LayerMask
  {
    const scene = SceneManager.createScene(wasm, "RaycastTest");
    const sphere = new GameObject("TargetSphere", { position: new Vector3(0, 2, -10), layer: 2 });
    sphere.addComponent(SphereCollider, { radius: 1.5 });
    const box = new GameObject("TargetBox", { position: new Vector3(0, 2, -16), layer: 3 });
    box.addComponent(BoxCollider, { size: new Vector3(4, 4, 4) });

    // Ray from (0,2,0) along (0,0,-1): hits sphere at z = -8.5 => exact distance = 8.5, normal = (0,0,1)
    const hSphere = Physics.Raycast(new Vector3(0, 2, 0), new Vector3(0, 0, -1), 100, -1, false);
    assert(hSphere && hSphere.gameObject === sphere, "expected sphere hit");
    const errSphere = Math.abs(hSphere.distance - 8.5) + Vector3.distance(hSphere.point, new Vector3(0, 2, -8.5)) + Vector3.distance(hSphere.normal, new Vector3(0, 0, 1));
    assert(errSphere < 1e-12, `sphere raycast error ${errSphere}`);

    // Layer mask selecting ONLY layer 3 (1 << 3 = 8) skips sphere and hits box front face at z = -14 => exact distance = 14.0!
    const hBox = Physics.Raycast(new Vector3(0, 2, 0), new Vector3(0, 0, -1), 100, 1 << 3, false);
    assert(hBox && hBox.gameObject === box, "expected layer-3 box hit");
    const errBox = Math.abs(hBox.distance - 14.0) + Vector3.distance(hBox.point, new Vector3(0, 2, -14.0)) + Vector3.distance(hBox.normal, new Vector3(0, 0, 1));
    assert(errBox < 1e-12, `box raycast error ${errBox}`);

    // Off-center oblique sphere raycast (exact analytical check: ray from (-3, 2, 0) dir (+3/5, 0, -4/5) misses or hits?)
    // Line passes through (0, 2, -4) -> closer: origin (0, 2.9, 0) dir (0,0,-1) intersects sphere radius 1.5 at offset dy=0.9 -> dz = sqrt(1.5^2 - 0.9^2) = 1.2 => exact distance = 10 - 1.2 = 8.8!
    const hObl = Physics.Raycast(new Vector3(0, 2.9, 0), new Vector3(0, 0, -1), 100, 1 << 2, false);
    assert(hObl && hObl.gameObject === sphere, "expected oblique sphere hit");
    const errObl = Math.abs(hObl.distance - 8.8) + Vector3.distance(hObl.normal, new Vector3(0, 0.9 / 1.5, 1.2 / 1.5));
    assert(errObl < 1e-12, `oblique sphere raycast error ${errObl}`);

    // Ground plane raycast
    const hGround = Physics.Raycast(new Vector3(5, 4, 5), new Vector3(0, -1, 0), 20, -1, true);
    assert(hGround && hGround.isGround && approx(hGround.distance, 4.0, 1e-12), "ground raycast mismatch");

    scene.dispose();
    checks.push({
      name: "physics_raycast_sub_1e12_accuracy_and_layermask",
      ok: true,
      detail: {
        sphereDistErr: Number(errSphere.toExponential(3)),
        boxDistErr: Number(errBox.toExponential(3)),
        obliqueSphereErr: Number(errObl.toExponential(3)),
        groundHitDist: hGround.distance,
      },
    });
  }

  // 5. Instantiate (Deep Clone), Deferred & Immediate Destroy, Camera Matrices, Light & .bloodscene.json Round-Trip
  {
    const scene = SceneManager.createScene(wasm, "PrefabAndSerializationTest");
    const camGo = new GameObject("MainCamera", { position: new Vector3(0, 4, 12), tag: "MainCamera" });
    const cam = camGo.addComponent(Camera, { fieldOfView: 45, aspect: 16 / 9, nearClipPlane: 0.1, farClipPlane: 500 });
    const sun = new GameObject("SunLight", { eulerAngles: new Vector3(45, -30, 0) });
    sun.addComponent(Light, { type: LightType.Directional, color: [1.0, 0.95, 0.88], intensity: 2.2 });

    const prefab = new GameObject("ViperPrefab", { position: new Vector3(0, 3, 0), tag: "Player", meshId: 5, color: [0.85, 0.87, 0.9, 1] });
    prefab.addComponent(Rigidbody, { mass: 2.0, restitution: 0.6 });
    prefab.addComponent(BoxCollider, { size: new Vector3(2, 1, 4) });
    const wing = new GameObject("WingCannon", { parent: prefab, position: new Vector3(1.5, 0, -1), meshId: 1 });

    // Deep-clone prefab + child wing
    const clone = GameObject.Instantiate(prefab, null, true);
    assert(clone && clone.id !== prefab.id && clone.transform.childCount === 1, "Instantiate deep clone failed");
    clone.transform.localPosition = new Vector3(5, 3, 0);

    // Deferred Destroy triggers onDestroy at end of next frame
    const dLog = [];
    const dProbe = clone.addComponent(new LifecycleProbe(dLog));
    GameObject.Destroy(clone, false);
    assert(clone.isAlive, "deferred destroy should wait until end of frame");
    scene.step(0.02);
    assert(!clone.isAlive && dProbe.destroyed && dLog.includes(`destroy:${clone.name}`), "deferred destroy flush failed");

    // Camera matrices sanity
    const mats = cam.getMatrices();
    assert(approx(mats.view[13], -4, 1e-10) && approx(mats.view[14], -12, 1e-10), "Camera view matrix mismatch");
    assert(approx(mats.projection[5], 1 / Math.tan((45 * Math.PI) / 360), 1e-10) && mats.projection[11] === -1, "Camera projection mismatch");

    // Serialize -> .bloodscene.json -> Load into a fresh Scene via SceneManager.loadScene!
    const exportedJson = scene.toJSON();
    await writeFile(new URL("./sample_scene.bloodscene.json", import.meta.url), JSON.stringify(exportedJson, null, 2) + "\n", "utf-8");

    const loaded = SceneManager.loadScene(wasm, JSON.stringify(exportedJson));
    assert(loaded.gameObjects.length === scene.gameObjects.length, "serialized entity count mismatch");
    const loadedWing = loaded.find("WingCannon");
    assert(loadedWing && loadedWing.transform.parent?.gameObject.name === "ViperPrefab", "parent-child lost on JSON round-trip");
    const posDiff = Vector3.distance(wing.transform.position, loadedWing.transform.position);
    assert(posDiff < 1e-10, `JSON round-trip world position drift ${posDiff}`);

    scene.dispose();
    loaded.dispose();
    checks.push({
      name: "instantiate_destroy_camera_and_bloodscene_json_roundtrip",
      ok: true,
      detail: {
        exportedEntities: exportedJson.entities.length,
        roundTripPosDiff: Number(posDiff.toExponential(3)),
        cameraFovProjY: Number(mats.projection[5].toFixed(6)),
      },
    });
  }

  // 6. 10,000-Step Deterministic Replay Hash Proof (Two Independent Worlds, 10,000 Fixed Steps Each!)
  function runDeterministic10kSim() {
    const scene = SceneManager.createScene(wasm, "Determinism10k");
    Physics.gravity = new Vector3(0, -9.81, 0);
    Physics.groundY = 0;

    const a = new GameObject("OrbA", { position: new Vector3(-2.5, 4.5, 0) });
    a.addComponent(Rigidbody, { mass: 1.2, restitution: 0.78, drag: 0.01, velocity: new Vector3(2.4, 1.1, 0.3), angularVelocity: new Vector3(0.5, 1.2, -0.4) });
    a.addComponent(SphereCollider, { radius: 0.6 });

    const b = new GameObject("OrbB", { position: new Vector3(2.5, 5.2, 0.1) });
    b.addComponent(Rigidbody, { mass: 1.8, restitution: 0.74, drag: 0.01, velocity: new Vector3(-2.1, 0.4, -0.2), angularVelocity: new Vector3(-0.3, 0.8, 0.6) });
    b.addComponent(SphereCollider, { radius: 0.65 });

    const crate = new GameObject("CrateC", { position: new Vector3(0, 3.0, 0) });
    crate.addComponent(Rigidbody, { mass: 2.5, restitution: 0.55, drag: 0.02 });
    crate.addComponent(BoxCollider, { size: new Vector3(1.2, 1.2, 1.2) });

    for (let step = 0; step < 10000; step++) {
      // Deterministic periodic impulses so bodies stay active over all 10,000 steps
      if (step % 500 === 250) {
        a.getComponent(Rigidbody).addForce(new Vector3(0.3, 6.5, -0.2), ForceMode.Impulse);
        b.getComponent(Rigidbody).addForce(new Vector3(-0.25, 5.8, 0.15), ForceMode.Impulse);
      }
      scene.step(0.02);
    }
    const hash = scene.stateHash();
    const snap = {
      hash,
      fixedSteps: Time.fixedStepCount,
      simTime: Number(Time.time.toFixed(4)),
      aPos: a.transform.position.toArray().map((n) => Number(n.toFixed(6))),
      bPos: b.transform.position.toArray().map((n) => Number(n.toFixed(6))),
      cratePos: crate.transform.position.toArray().map((n) => Number(n.toFixed(6))),
    };
    scene.dispose();
    return snap;
  }

  const tDet0 = performance.now();
  const run1 = runDeterministic10kSim();
  const run2 = runDeterministic10kSim();
  const detMs = performance.now() - tDet0;

  assert(run1.fixedSteps === 10000 && run2.fixedSteps === 10000, "expected exact 10,000 fixed steps");
  assert(run1.hash === run2.hash, `DETERMINISM FAILURE: ${run1.hash} !== ${run2.hash}`);
  assert(JSON.stringify(run1.aPos) === JSON.stringify(run2.aPos), "position mismatch across deterministic replay");

  checks.push({
    name: "deterministic_10000_step_replay_hash",
    ok: true,
    detail: {
      stepsPerRun: 10000,
      run1Hash: run1.hash,
      run2Hash: run2.hash,
      bitExactMatch: run1.hash === run2.hash,
      twoRunElapsedMs: Number(detMs.toFixed(2)),
      finalOrbAPos: run1.aPos,
      finalCratePos: run1.cratePos,
    },
  });

  const receipt = {
    schema_version: "teleion.blood_unity_compat_selftest.v1",
    self_test_ok: true,
    elapsed_ms: Number((performance.now() - t0).toFixed(2)),
    wasm_bytes: wasm.wasmBytes,
    wasm_sha256: wasmSha256,
    wasm_imports: wasm.importCount,
    wasm_exports: wasm.exportNames,
    checks,
  };
  await writeFile(new URL("./build/unity_compat_receipt.json", import.meta.url), JSON.stringify(receipt, null, 2) + "\n", "utf-8");
  console.log(JSON.stringify(receipt, null, 2));
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
