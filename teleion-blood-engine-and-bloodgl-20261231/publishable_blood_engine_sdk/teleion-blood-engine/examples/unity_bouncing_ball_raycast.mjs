#!/usr/bin/env node
/**
 * Example 1: Clean-Room Unity-API Bouncing Ball, Transform Hierarchy, MonoBehaviour Lifecycle,
 * Analytical Physics.Raycast & .bloodscene.json Round-Trip running 100% on compiled Blood v0.0.28
 * (`blood_unity_engine.wasm`, 0 Wasm imports).
 */
import assert from "node:assert/strict";
import {
  createEngineRuntime,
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
  Input,
  Vector3,
  ForceMode,
  SceneManager,
} from "../index.mjs";

class BounceMonitor extends MonoBehaviour {
  constructor() {
    super();
    this.events = [];
    this.fixedSteps = 0;
    this.updates = 0;
    this.lateUpdates = 0;
    this.groundHits = 0;
    this.audioTriggers = 0;
  }
  awake() { this.events.push("awake"); }
  start() { this.events.push("start"); }
  fixedUpdate(_fdt) {
    this.fixedSteps++;
    if (this.fixedSteps === 1 && Input.getKey("Jump")) {
      this.gameObject.getComponent(Rigidbody)?.addForce(new Vector3(0.9, 0.0, 0.0), ForceMode.Impulse);
    }
  }
  update(_dt) { this.updates++; }
  lateUpdate(_dt) { this.lateUpdates++; }
  onCollisionEnter(col) {
    if (col.isGround) this.groundHits++;
  }
  onAudioTrigger() { this.audioTriggers++; }
}

async function main() {
  const runtime = await createEngineRuntime({ width: 320, height: 180 });
  try {
    assert.equal(runtime.unityWasm.importCount, 0, "Expected 0 Wasm imports (QV-09)");
    assert.equal(runtime.unityWasm.exportNames.length, 16, "Expected 16 bue_* exports");

    const scene = runtime.createScene("UnityBouncingBallDemo");
    Physics.gravity = new Vector3(0, -9.81, 0);
    Physics.groundY = 0;
    Physics.groundEnabled = true;
    Time.fixedDeltaTime = 1 / 60;
    Time.timeScale = 1.0;

    // Camera & Key Light
    const camObj = new GameObject("MainCamera", {
      position: new Vector3(0, 3.2, 8.5),
      eulerAngles: new Vector3(-12, 0, 0),
      tag: "MainCamera",
    });
    const cam = camObj.addComponent(Camera, { fieldOfView: 42, aspect: 16 / 9, nearClipPlane: 0.1, farClipPlane: 100 });
    const lightObj = new GameObject("SunLight", { position: new Vector3(4, 7, 5) });
    lightObj.addComponent(Light, { type: LightType.Directional, color: [1.0, 0.96, 0.9], intensity: 1.5 });

    // Parent -> Child Transform Hierarchy
    const pedestal = new GameObject("TargetPedestal", {
      position: new Vector3(2.2, 0.5, 0.0),
      eulerAngles: new Vector3(0, 90, 0),
      tag: "Floor",
      layer: 1,
      meshId: 1,
    });
    pedestal.addComponent(BoxCollider, { size: new Vector3(1.2, 1.0, 1.2) });
    const beacon = new GameObject("BeaconChild", {
      parent: pedestal,
      position: new Vector3(0, 1.0, 0.5),
      meshId: 2,
    });
    const beaconWorld = beacon.transform.position;
    assert.ok(Math.abs(beaconWorld.x - 2.7) < 1e-9 && Math.abs(beaconWorld.y - 1.5) < 1e-9);

    // Dynamic Bouncing Sphere with MonoBehaviour & AudioSource
    const ball = new GameObject("HeroBall", {
      position: new Vector3(-0.6, 4.5, 0.0),
      tag: "Player",
      layer: 2,
      meshId: 2,
      color: [0.72, 0.58, 0.38, 1.0],
      metallic: 0.72,
      roughness: 0.28,
    });
    const rb = ball.addComponent(Rigidbody, { mass: 1.0, restitution: 0.78, drag: 0.02, useGravity: true });
    ball.addComponent(SphereCollider, { radius: 0.5 });
    ball.addComponent(AudioSource, { clipId: 1, volume: 0.85, playOnAwake: true, playOnCollision: true });
    const monitor = ball.addComponent(new BounceMonitor());

    Input.setKey("Jump", true);
    let minY = Infinity;
    let maxUpVel = -Infinity;
    for (let f = 0; f < 120; f++) {
      scene.step(1 / 60);
      const y = ball.transform.position.y;
      if (y < minY) minY = y;
      if (rb.velocity.y > maxUpVel) maxUpVel = rb.velocity.y;
    }

    assert.deepEqual(monitor.events.slice(0, 2), ["awake", "start"]);
    assert.equal(monitor.fixedSteps, 120);
    assert.equal(monitor.updates, 120);
    assert.equal(monitor.lateUpdates, 120);
    assert.ok(monitor.groundHits >= 1, "Expected at least 1 ground collision");
    assert.ok(monitor.audioTriggers >= 2, "Expected awake + impact AudioSource triggers");
    assert.ok(maxUpVel > 5.0, `Expected rebound upward velocity > 5.0, got ${maxUpVel}`);

    // Analytical Physics.Raycast against both the bouncing ball and the static pedestal box
    const bp = ball.transform.position;
    const hitBall = Physics.Raycast(new Vector3(bp.x, bp.y + 5.0, bp.z), Vector3.down, 20.0, 1 << 2, false);
    assert.ok(hitBall && hitBall.hit && hitBall.gameObject.name === "HeroBall");
    assert.ok(Math.abs(hitBall.distance - 4.5) < 1e-6, `Ball raycast distance error: ${hitBall.distance}`);

    const hitBox = Physics.Raycast(new Vector3(2.2, 5.0, 0.0), Vector3.down, 20.0, 1 << 1, false);
    assert.ok(hitBox && hitBox.hit && hitBox.gameObject.name === "TargetPedestal");
    assert.ok(Math.abs(hitBox.distance - 4.0) < 1e-6, `Box raycast distance error: ${hitBox.distance}`);

    // Camera matrices + JSON Round-trip + State Hash
    const mats = cam.getMatrices();
    assert.equal(mats.viewF32.length, 16);
    assert.equal(mats.projectionF32.length, 16);

    const hashBefore = scene.stateHash();
    const exportedJson = scene.toJSON();
    assert.equal(exportedJson.schema_version, "teleion.bloodscene.v1");
    assert.equal(exportedJson.entities.length, 5);

    const reloaded = SceneManager.loadScene(runtime.unityWasm, JSON.stringify(exportedJson));
    const reloadedBall = reloaded.find("HeroBall");
    assert.ok(reloadedBall);
    const posDrift = Vector3.distance(bp, reloadedBall.transform.position);
    assert.ok(posDrift < 1e-12, `Expected 0 JSON round-trip drift, got ${posDrift}`);

    reloaded.dispose();
    scene.dispose();

    console.log(JSON.stringify({
      example: "unity_bouncing_ball_raycast",
      ok: true,
      wasm_imports: runtime.unityWasm.importCount,
      wasm_bytes: runtime.unityWasm.wasmBytes,
      steps: 120,
      lifecycle_order: monitor.events.slice(0, 2),
      physics: {
        minY: Number(minY.toFixed(4)),
        maxBounceVelY: Number(maxUpVel.toFixed(4)),
        finalBallPos: bp.toArray().map((n) => Number(n.toFixed(4))),
        groundHits: monitor.groundHits,
        audioTriggers: monitor.audioTriggers,
      },
      raycasts: {
        ballHit: hitBall.gameObject.name,
        ballDistance: Number(hitBall.distance.toFixed(6)),
        boxHit: hitBox.gameObject.name,
        boxDistance: Number(hitBox.distance.toFixed(6)),
      },
      scene_roundtrip: {
        entities: exportedJson.entities.length,
        posDrift,
        stateHash: hashBefore,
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
