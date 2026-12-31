/**
 * TeleionBloodEngine — Clean-Room MIT-Licensed Unity-API-Compatible Runtime Shim
 * Backed 100% by zero-import `build/blood_unity_engine.wasm` compiled from Blood v0.0.28.
 * Dual Browser + Node ESM (zero top-level Node-only imports).
 */

export const MAX_ENTITIES = 64;
export const WORLD_F64_LEN = 32;
export const WORLD_I32_LEN = 16;
export const ENTITY_F64_STRIDE = 96;
export const ENTITY_I32_STRIDE = 16;
export const MAX_EVENTS = 512;

export const Flags = Object.freeze({
  RIGIDBODY: 1,
  COLLIDER: 2,
  CAMERA: 4,
  LIGHT: 8,
  AUDIO: 16,
  AWAKE_CALLED: 32,
  START_CALLED: 64,
  DESTROY_PENDING: 128,
  RB_GRAVITY: 256,
  RB_KINEMATIC: 512,
  COL_TRIGGER: 1024,
  AUDIO_ON_AWAKE: 2048,
  AUDIO_ON_COLLISION: 4096,
  AUDIO_PLAYING: 8192,
});

export const EventType = Object.freeze({
  AWAKE: 1,
  START: 2,
  FIXED_UPDATE: 3,
  UPDATE: 4,
  LATE_UPDATE: 5,
  ON_COLLISION_ENTER: 6,
  AUDIO_TRIGGER: 7,
  ON_DESTROY: 8,
});

export const ForceMode = Object.freeze({
  Force: 0,
  Impulse: 1,
});

export const ColliderType = Object.freeze({
  None: 0,
  Sphere: 1,
  Box: 2,
});

export const LightType = Object.freeze({
  Directional: 0,
  Point: 1,
  Spot: 2,
});

export const KeyBit = Object.freeze({
  KeyW: 1, W: 1,
  KeyS: 2, S: 2,
  KeyA: 4, A: 4,
  KeyD: 8, D: 8,
  Space: 16, Jump: 16,
  ShiftLeft: 32, Shift: 32,
  Fire1: 64, Mouse0: 64,
  Fire2: 128, Mouse1: 128,
});

export const REQUIRED_EXPORTS = Object.freeze([
  "bue_init_world",
  "bue_create_entity",
  "bue_instantiate",
  "bue_destroy_entity",
  "bue_set_parent",
  "bue_euler_to_quat",
  "bue_quat_to_euler",
  "bue_update_transforms",
  "bue_transform_point",
  "bue_inverse_transform_point",
  "bue_add_force",
  "bue_step_frame",
  "bue_physics_raycast",
  "bue_camera_matrices",
  "bue_trigger_audio",
  "bue_state_hash",
]);

export class Vector3 {
  constructor(x = 0, y = 0, z = 0) {
    this.x = Number(x);
    this.y = Number(y);
    this.z = Number(z);
  }
  static get zero() { return new Vector3(0, 0, 0); }
  static get one() { return new Vector3(1, 1, 1); }
  static get up() { return new Vector3(0, 1, 0); }
  static get down() { return new Vector3(0, -1, 0); }
  static get forward() { return new Vector3(0, 0, 1); }
  static get back() { return new Vector3(0, 0, -1); }
  static get right() { return new Vector3(1, 0, 0); }
  static get left() { return new Vector3(-1, 0, 0); }
  clone() { return new Vector3(this.x, this.y, this.z); }
  add(o) { return new Vector3(this.x + o.x, this.y + o.y, this.z + o.z); }
  sub(o) { return new Vector3(this.x - o.x, this.y - o.y, this.z - o.z); }
  scale(s) { return new Vector3(this.x * s, this.y * s, this.z * s); }
  get magnitude() { return Math.hypot(this.x, this.y, this.z); }
  get normalized() {
    const m = this.magnitude;
    return m > 1e-12 ? new Vector3(this.x / m, this.y / m, this.z / m) : Vector3.zero;
  }
  static distance(a, b) { return Math.hypot(a.x - b.x, a.y - b.y, a.z - b.z); }
  static dot(a, b) { return a.x * b.x + a.y * b.y + a.z * b.z; }
  toArray() { return [this.x, this.y, this.z]; }
}

export class Quaternion {
  constructor(x = 0, y = 0, z = 0, w = 1) {
    this.x = Number(x);
    this.y = Number(y);
    this.z = Number(z);
    this.w = Number(w);
  }
  static get identity() { return new Quaternion(0, 0, 0, 1); }
  clone() { return new Quaternion(this.x, this.y, this.z, this.w); }
  toArray() { return [this.x, this.y, this.z, this.w]; }
}

async function resolveWasmBytes(source) {
  if (source instanceof Uint8Array) return source;
  if (source instanceof ArrayBuffer) return new Uint8Array(source);
  if (ArrayBuffer.isView(source)) return new Uint8Array(source.buffer, source.byteOffset, source.byteLength);
  if (typeof source === "string" || source instanceof URL) {
    const str = String(source);
    const isBrowser = typeof window !== "undefined" && typeof document !== "undefined";
    if (typeof fetch === "function" && (str.startsWith("http://") || str.startsWith("https://") || (isBrowser && str.startsWith("/")))) {
      const resp = await fetch(str);
      if (!resp.ok) throw new Error(`Failed to fetch Blood Wasm (${resp.status}): ${str}`);
      return new Uint8Array(await resp.arrayBuffer());
    }
    const { readFile } = await import("node:fs/promises");
    const urlOrPath = source instanceof URL ? source : str.startsWith("file://") ? new URL(str) : str;
    return new Uint8Array(await readFile(urlOrPath));
  }
  throw new TypeError("loadBloodUnityEngine expects a path, URL, ArrayBuffer, or Uint8Array");
}

/**
 * Load and validate the zero-import Blood v0.0.28 `blood_unity_engine.wasm` runtime.
 */
export async function loadBloodUnityEngine(source = new URL("./build/blood_unity_engine.wasm", import.meta.url)) {
  const bytes = await resolveWasmBytes(source);
  const mod = await WebAssembly.compile(bytes);
  const imports = WebAssembly.Module.imports(mod);
  if (imports.length !== 0) {
    throw new Error(`Expected zero-import Blood Wasm, found ${imports.length} imports`);
  }
  const inst = await WebAssembly.instantiate(mod, {});
  const ex = inst.exports;
  for (const name of REQUIRED_EXPORTS) {
    if (typeof ex[name] !== "function") {
      throw new Error(`Missing Blood Unity Engine export: ${name}`);
    }
  }
  if (!(ex.memory instanceof WebAssembly.Memory) || typeof ex.blood_alloc !== "function" || typeof ex.blood_free !== "function") {
    throw new Error("Blood Wasm missing memory / blood_alloc / blood_free exports");
  }
  return {
    module: mod,
    instance: inst,
    exports: ex,
    wasmBytes: bytes.byteLength,
    importCount: imports.length,
    exportNames: REQUIRED_EXPORTS.slice(),
    alloc(byteLen, align = 16) {
      const ptr = ex.blood_alloc(byteLen, align) >>> 0;
      if (!ptr) throw new Error(`blood_alloc(${byteLen}, ${align}) failed`);
      return ptr;
    },
    free(ptr, byteLen) {
      if (ptr) ex.blood_free(ptr >>> 0, byteLen);
    },
    f64View(ptr, len) { return new Float64Array(ex.memory.buffer, ptr, len); },
    i32View(ptr, len) { return new Int32Array(ex.memory.buffer, ptr, len); },
    dv() { return new DataView(ex.memory.buffer); },
  };
}

function hasBit(flags, bit) { return (flags & bit) !== 0; }

export class Transform {
  constructor(gameObject) {
    this.gameObject = gameObject;
    this._scene = gameObject._scene;
  }
  get _id() { return this.gameObject.id; }
  get _fb() { return this._id * ENTITY_F64_STRIDE; }
  get _ib() { return this._id * ENTITY_I32_STRIDE; }

  _markDirty() {
    this._scene._ei()[this._ib + 11] = 1;
    this._scene._transformsDirty = true;
  }

  get localPosition() {
    const ef = this._scene._ef();
    const b = this._fb;
    return new Vector3(ef[b + 0], ef[b + 1], ef[b + 2]);
  }
  set localPosition(v) {
    const ef = this._scene._ef();
    const b = this._fb;
    ef[b + 0] = Number(v.x);
    ef[b + 1] = Number(v.y);
    ef[b + 2] = Number(v.z);
    this._markDirty();
  }

  get localRotation() {
    const ef = this._scene._ef();
    const b = this._fb;
    return new Quaternion(ef[b + 3], ef[b + 4], ef[b + 5], ef[b + 6]);
  }
  set localRotation(q) {
    const ef = this._scene._ef();
    const b = this._fb;
    const n = Math.hypot(q.x, q.y, q.z, q.w) || 1;
    ef[b + 3] = q.x / n;
    ef[b + 4] = q.y / n;
    ef[b + 5] = q.z / n;
    ef[b + 6] = q.w / n;
    this._markDirty();
  }

  get localEulerAngles() {
    const q = this.localRotation;
    return this._scene.quatToEuler(q);
  }
  set localEulerAngles(e) {
    this.localRotation = this._scene.eulerToQuat(e.x, e.y, e.z);
  }

  get localScale() {
    const ef = this._scene._ef();
    const b = this._fb;
    return new Vector3(ef[b + 7], ef[b + 8], ef[b + 9]);
  }
  set localScale(v) {
    const ef = this._scene._ef();
    const b = this._fb;
    ef[b + 7] = Number(v.x);
    ef[b + 8] = Number(v.y);
    ef[b + 9] = Number(v.z);
    this._markDirty();
  }

  get position() {
    this._scene.syncTransforms();
    const ef = this._scene._ef();
    const b = this._fb;
    return new Vector3(ef[b + 10], ef[b + 11], ef[b + 12]);
  }
  set position(v) {
    const parent = this.parent;
    if (!parent) {
      this.localPosition = v;
    } else {
      this._scene.syncTransforms();
      this.localPosition = parent.inverseTransformPoint(v);
    }
    this._scene.syncTransforms();
  }

  get rotation() {
    this._scene.syncTransforms();
    const ef = this._scene._ef();
    const b = this._fb;
    return new Quaternion(ef[b + 13], ef[b + 14], ef[b + 15], ef[b + 16]);
  }

  get lossyScale() {
    this._scene.syncTransforms();
    const ef = this._scene._ef();
    const b = this._fb;
    return new Vector3(ef[b + 17], ef[b + 18], ef[b + 19]);
  }

  get localToWorldMatrix() {
    this._scene.syncTransforms();
    const ef = this._scene._ef();
    const b = this._fb + 20;
    return new Float64Array(ef.subarray(b, b + 16));
  }

  get worldToLocalMatrix() {
    this._scene.syncTransforms();
    const ef = this._scene._ef();
    const b = this._fb + 36;
    return new Float64Array(ef.subarray(b, b + 16));
  }

  get parent() {
    const pid = this._scene._ei()[this._ib + 3];
    return pid >= 0 ? (this._scene.getById(pid)?.transform ?? null) : null;
  }
  set parent(p) {
    this.setParent(p, true);
  }

  setParent(parentTransformOrGo, worldPositionStays = true) {
    let pid = -1;
    if (parentTransformOrGo) {
      pid = parentTransformOrGo instanceof Transform
        ? parentTransformOrGo.gameObject.id
        : parentTransformOrGo.id;
    }
    const rc = this._scene._wasm.exports.bue_set_parent(
      this._scene._efPtr, MAX_ENTITIES * ENTITY_F64_STRIDE,
      this._scene._eiPtr, MAX_ENTITIES * ENTITY_I32_STRIDE,
      this._id, pid, worldPositionStays ? 1 : 0
    );
    if (rc < 0) throw new Error(`setParent(${this._id}, ${pid}) failed with code ${rc}`);
    this._scene._transformsDirty = false;
  }

  get children() {
    const out = [];
    const ei = this._scene._ei();
    for (let i = 0; i < MAX_ENTITIES; i++) {
      const ib = i * ENTITY_I32_STRIDE;
      if (ei[ib] !== 0 && ei[ib + 3] === this._id) {
        const go = this._scene.getById(i);
        if (go) out.push(go.transform);
      }
    }
    return out;
  }
  get childCount() { return this.children.length; }

  transformPoint(localVec) {
    this._scene.syncTransforms();
    const s = this._scene;
    const rc = s._wasm.exports.bue_transform_point(
      s._efPtr, MAX_ENTITIES * ENTITY_F64_STRIDE,
      s._eiPtr, MAX_ENTITIES * ENTITY_I32_STRIDE,
      this._id, localVec.x, localVec.y, localVec.z, s._vec3Ptr
    );
    if (rc < 0) throw new Error(`transformPoint failed (${rc})`);
    const v = s._wasm.f64View(s._vec3Ptr, 3);
    return new Vector3(v[0], v[1], v[2]);
  }

  inverseTransformPoint(worldVec) {
    this._scene.syncTransforms();
    const s = this._scene;
    const rc = s._wasm.exports.bue_inverse_transform_point(
      s._efPtr, MAX_ENTITIES * ENTITY_F64_STRIDE,
      s._eiPtr, MAX_ENTITIES * ENTITY_I32_STRIDE,
      this._id, worldVec.x, worldVec.y, worldVec.z, s._vec3Ptr
    );
    if (rc < 0) throw new Error(`inverseTransformPoint failed (${rc})`);
    const v = s._wasm.f64View(s._vec3Ptr, 3);
    return new Vector3(v[0], v[1], v[2]);
  }

  get right() {
    const m = this.localToWorldMatrix;
    return new Vector3(m[0], m[1], m[2]).normalized;
  }
  get up() {
    const m = this.localToWorldMatrix;
    return new Vector3(m[4], m[5], m[6]).normalized;
  }
  get forward() {
    const m = this.localToWorldMatrix;
    return new Vector3(m[8], m[9], m[10]).normalized;
  }
}

export class Rigidbody {
  constructor(gameObject, opts = {}) {
    this.gameObject = gameObject;
    this._scene = gameObject._scene;
    const ei = this._scene._ei();
    const ib = this._ib;
    ei[ib + 6] |= Flags.RIGIDBODY;
    if (opts.useGravity !== false) ei[ib + 6] |= Flags.RB_GRAVITY;
    if (opts.isKinematic) ei[ib + 6] |= Flags.RB_KINEMATIC;
    if (opts.mass !== undefined) this.mass = opts.mass;
    if (opts.drag !== undefined) this.drag = opts.drag;
    if (opts.angularDrag !== undefined) this.angularDrag = opts.angularDrag;
    if (opts.restitution !== undefined) this.restitution = opts.restitution;
    if (opts.friction !== undefined) this.friction = opts.friction;
    if (opts.velocity) this.velocity = opts.velocity;
    if (opts.angularVelocity) this.angularVelocity = opts.angularVelocity;
  }
  get _id() { return this.gameObject.id; }
  get _fb() { return this._id * ENTITY_F64_STRIDE; }
  get _ib() { return this._id * ENTITY_I32_STRIDE; }

  get mass() { return this._scene._ef()[this._fb + 64]; }
  set mass(m) {
    const v = Math.max(1e-6, Number(m));
    const ef = this._scene._ef();
    ef[this._fb + 64] = v;
    ef[this._fb + 65] = this.isKinematic ? 0.0 : 1.0 / v;
  }
  get drag() { return this._scene._ef()[this._fb + 66]; }
  set drag(v) { this._scene._ef()[this._fb + 66] = Math.max(0, Number(v)); }
  get angularDrag() { return this._scene._ef()[this._fb + 67]; }
  set angularDrag(v) { this._scene._ef()[this._fb + 67] = Math.max(0, Number(v)); }
  get restitution() { return this._scene._ef()[this._fb + 68]; }
  set restitution(v) { this._scene._ef()[this._fb + 68] = Math.min(1, Math.max(0, Number(v))); }
  get friction() { return this._scene._ef()[this._fb + 69]; }
  set friction(v) { this._scene._ef()[this._fb + 69] = Math.min(1, Math.max(0, Number(v))); }

  get useGravity() { return hasBit(this._scene._ei()[this._ib + 6], Flags.RB_GRAVITY); }
  set useGravity(b) {
    const ei = this._scene._ei();
    ei[this._ib + 6] = b ? (ei[this._ib + 6] | Flags.RB_GRAVITY) : (ei[this._ib + 6] & ~Flags.RB_GRAVITY);
  }
  get isKinematic() { return hasBit(this._scene._ei()[this._ib + 6], Flags.RB_KINEMATIC); }
  set isKinematic(b) {
    const ei = this._scene._ei();
    ei[this._ib + 6] = b ? (ei[this._ib + 6] | Flags.RB_KINEMATIC) : (ei[this._ib + 6] & ~Flags.RB_KINEMATIC);
    this._scene._ef()[this._fb + 65] = b ? 0.0 : 1.0 / Math.max(1e-6, this.mass);
  }

  get velocity() {
    const ef = this._scene._ef();
    const b = this._fb + 52;
    return new Vector3(ef[b], ef[b + 1], ef[b + 2]);
  }
  set velocity(v) {
    const ef = this._scene._ef();
    const b = this._fb + 52;
    ef[b] = Number(v.x); ef[b + 1] = Number(v.y); ef[b + 2] = Number(v.z);
  }

  get angularVelocity() {
    const ef = this._scene._ef();
    const b = this._fb + 55;
    return new Vector3(ef[b], ef[b + 1], ef[b + 2]);
  }
  set angularVelocity(v) {
    const ef = this._scene._ef();
    const b = this._fb + 55;
    ef[b] = Number(v.x); ef[b + 1] = Number(v.y); ef[b + 2] = Number(v.z);
  }

  addForce(vec, mode = ForceMode.Force) {
    const s = this._scene;
    return s._wasm.exports.bue_add_force(
      s._efPtr, MAX_ENTITIES * ENTITY_F64_STRIDE,
      s._eiPtr, MAX_ENTITIES * ENTITY_I32_STRIDE,
      this._id, Number(vec.x), Number(vec.y), Number(vec.z),
      mode === ForceMode.Impulse ? 1 : 0
    );
  }
}

export class Collider {
  constructor(gameObject, opts = {}) {
    this.gameObject = gameObject;
    this._scene = gameObject._scene;
    const ei = this._scene._ei();
    const ib = this._ib;
    ei[ib + 6] |= Flags.COLLIDER;
    const t = opts.type ?? ColliderType.Sphere;
    ei[ib + 7] = t;
    if (opts.center) this.center = opts.center;
    if (opts.radius !== undefined) this.radius = opts.radius;
    if (opts.size) this.size = opts.size;
    if (opts.isTrigger !== undefined) this.isTrigger = opts.isTrigger;
  }
  get _id() { return this.gameObject.id; }
  get _fb() { return this._id * ENTITY_F64_STRIDE; }
  get _ib() { return this._id * ENTITY_I32_STRIDE; }

  get type() { return this._scene._ei()[this._ib + 7]; }
  set type(t) { this._scene._ei()[this._ib + 7] = t | 0; }
  get isTrigger() { return hasBit(this._scene._ei()[this._ib + 6], Flags.COL_TRIGGER); }
  set isTrigger(b) {
    const ei = this._scene._ei();
    ei[this._ib + 6] = b ? (ei[this._ib + 6] | Flags.COL_TRIGGER) : (ei[this._ib + 6] & ~Flags.COL_TRIGGER);
  }
  get center() {
    const ef = this._scene._ef();
    const b = this._fb + 70;
    return new Vector3(ef[b], ef[b + 1], ef[b + 2]);
  }
  set center(v) {
    const ef = this._scene._ef();
    const b = this._fb + 70;
    ef[b] = Number(v.x); ef[b + 1] = Number(v.y); ef[b + 2] = Number(v.z);
  }
  get radius() { return this._scene._ef()[this._fb + 73]; }
  set radius(r) { this._scene._ef()[this._fb + 73] = Math.max(1e-6, Number(r)); }
  get size() {
    const ef = this._scene._ef();
    const b = this._fb + 74;
    return new Vector3(ef[b] * 2, ef[b + 1] * 2, ef[b + 2] * 2);
  }
  set size(v) {
    const ef = this._scene._ef();
    const b = this._fb + 74;
    ef[b] = Math.max(1e-6, Number(v.x) * 0.5);
    ef[b + 1] = Math.max(1e-6, Number(v.y) * 0.5);
    ef[b + 2] = Math.max(1e-6, Number(v.z) * 0.5);
  }
}

export class SphereCollider extends Collider {
  constructor(gameObject, opts = {}) {
    super(gameObject, { ...opts, type: ColliderType.Sphere });
  }
}

export class BoxCollider extends Collider {
  constructor(gameObject, opts = {}) {
    super(gameObject, { ...opts, type: ColliderType.Box });
  }
}

export class Camera {
  constructor(gameObject, opts = {}) {
    this.gameObject = gameObject;
    this._scene = gameObject._scene;
    this._scene._ei()[this._ib + 6] |= Flags.CAMERA;
    if (opts.fieldOfView !== undefined) this.fieldOfView = opts.fieldOfView;
    if (opts.aspect !== undefined) this.aspect = opts.aspect;
    if (opts.nearClipPlane !== undefined) this.nearClipPlane = opts.nearClipPlane;
    if (opts.farClipPlane !== undefined) this.farClipPlane = opts.farClipPlane;
  }
  get _id() { return this.gameObject.id; }
  get _fb() { return this._id * ENTITY_F64_STRIDE; }
  get _ib() { return this._id * ENTITY_I32_STRIDE; }

  get fieldOfView() { return this._scene._ef()[this._fb + 77]; }
  set fieldOfView(v) { this._scene._ef()[this._fb + 77] = Number(v); }
  get aspect() { return this._scene._ef()[this._fb + 78]; }
  set aspect(v) { this._scene._ef()[this._fb + 78] = Number(v); }
  get nearClipPlane() { return this._scene._ef()[this._fb + 79]; }
  set nearClipPlane(v) { this._scene._ef()[this._fb + 79] = Number(v); }
  get farClipPlane() { return this._scene._ef()[this._fb + 80]; }
  set farClipPlane(v) { this._scene._ef()[this._fb + 80] = Number(v); }

  getMatrices() {
    const s = this._scene;
    s.syncTransforms();
    const rc = s._wasm.exports.bue_camera_matrices(
      s._efPtr, MAX_ENTITIES * ENTITY_F64_STRIDE,
      s._eiPtr, MAX_ENTITIES * ENTITY_I32_STRIDE,
      this._id, s._matViewPtr, 16, s._matProjPtr, 16
    );
    if (rc < 0) throw new Error(`camera_matrices failed (${rc})`);
    const view = new Float64Array(s._wasm.f64View(s._matViewPtr, 16));
    const projection = new Float64Array(s._wasm.f64View(s._matProjPtr, 16));
    return {
      view,
      projection,
      viewF32: new Float32Array(view),
      projectionF32: new Float32Array(projection),
    };
  }
  get worldToCameraMatrix() { return this.getMatrices().view; }
  get projectionMatrix() { return this.getMatrices().projection; }
}

export class Light {
  constructor(gameObject, opts = {}) {
    this.gameObject = gameObject;
    this._scene = gameObject._scene;
    this._scene._ei()[this._ib + 6] |= Flags.LIGHT;
    if (opts.type !== undefined) this.type = opts.type;
    if (opts.color) this.color = opts.color;
    if (opts.intensity !== undefined) this.intensity = opts.intensity;
    if (opts.range !== undefined) this.range = opts.range;
  }
  get _id() { return this.gameObject.id; }
  get _fb() { return this._id * ENTITY_F64_STRIDE; }
  get _ib() { return this._id * ENTITY_I32_STRIDE; }

  get type() { return this._scene._ei()[this._ib + 8]; }
  set type(t) { this._scene._ei()[this._ib + 8] = t | 0; }
  get color() {
    const ef = this._scene._ef();
    const b = this._fb + 81;
    return [ef[b], ef[b + 1], ef[b + 2]];
  }
  set color(rgb) {
    const ef = this._scene._ef();
    const b = this._fb + 81;
    ef[b] = Number(rgb[0]); ef[b + 1] = Number(rgb[1]); ef[b + 2] = Number(rgb[2]);
  }
  get intensity() { return this._scene._ef()[this._fb + 84]; }
  set intensity(v) { this._scene._ef()[this._fb + 84] = Number(v); }
  get range() { return this._scene._ef()[this._fb + 85]; }
  set range(v) { this._scene._ef()[this._fb + 85] = Number(v); }
}

export class AudioSource {
  constructor(gameObject, opts = {}) {
    this.gameObject = gameObject;
    this._scene = gameObject._scene;
    const ei = this._scene._ei();
    ei[this._ib + 6] |= Flags.AUDIO;
    if (opts.clipId !== undefined) this.clipId = opts.clipId;
    if (opts.volume !== undefined) this.volume = opts.volume;
    if (opts.pitch !== undefined) this.pitch = opts.pitch;
    if (opts.playOnAwake) this.playOnAwake = true;
    if (opts.playOnCollision) this.playOnCollision = true;
  }
  get _id() { return this.gameObject.id; }
  get _fb() { return this._id * ENTITY_F64_STRIDE; }
  get _ib() { return this._id * ENTITY_I32_STRIDE; }

  get clipId() { return this._scene._ei()[this._ib + 9]; }
  set clipId(v) { this._scene._ei()[this._ib + 9] = v | 0; }
  get volume() { return this._scene._ef()[this._fb + 86]; }
  set volume(v) { this._scene._ef()[this._fb + 86] = Number(v); }
  get pitch() { return this._scene._ef()[this._fb + 87]; }
  set pitch(v) { this._scene._ef()[this._fb + 87] = Number(v); }
  get lastTriggerTime() { return this._scene._ef()[this._fb + 88]; }
  get isPlaying() { return hasBit(this._scene._ei()[this._ib + 6], Flags.AUDIO_PLAYING); }
  get playOnAwake() { return hasBit(this._scene._ei()[this._ib + 6], Flags.AUDIO_ON_AWAKE); }
  set playOnAwake(b) {
    const ei = this._scene._ei();
    ei[this._ib + 6] = b ? (ei[this._ib + 6] | Flags.AUDIO_ON_AWAKE) : (ei[this._ib + 6] & ~Flags.AUDIO_ON_AWAKE);
  }
  get playOnCollision() { return hasBit(this._scene._ei()[this._ib + 6], Flags.AUDIO_ON_COLLISION); }
  set playOnCollision(b) {
    const ei = this._scene._ei();
    ei[this._ib + 6] = b ? (ei[this._ib + 6] | Flags.AUDIO_ON_COLLISION) : (ei[this._ib + 6] & ~Flags.AUDIO_ON_COLLISION);
  }
  play() {
    const s = this._scene;
    const n = s._wasm.exports.bue_trigger_audio(
      s._wfPtr, WORLD_F64_LEN,
      s._wiPtr, WORLD_I32_LEN,
      s._efPtr, MAX_ENTITIES * ENTITY_F64_STRIDE,
      s._eiPtr, MAX_ENTITIES * ENTITY_I32_STRIDE,
      this._id, s._evPtr, MAX_EVENTS * 4, 0
    );
    if (n > 0) s._dispatchEvents(n);
    return n > 0;
  }
}

export class MonoBehaviour {
  constructor() {
    this.gameObject = null;
    this.transform = null;
    this.enabled = true;
  }
  awake() {}
  start() {}
  fixedUpdate(_fixedDeltaTime) {}
  update(_deltaTime) {}
  lateUpdate(_deltaTime) {}
  onCollisionEnter(_collision) {}
  onAudioTrigger(_event) {}
  onDestroy() {}
}

export class GameObject {
  constructor(name = "GameObject", opts = {}) {
    const scene = opts.scene ?? SceneManager.activeScene;
    if (!scene) throw new Error("No active Scene in SceneManager; pass { scene } or call SceneManager.createScene()");
    this._scene = scene;
    this.name = String(name);
    this._behaviours = [];
    this._components = new Map();

    if (opts._existingId !== undefined) {
      this.id = opts._existingId;
    } else {
      const parentId = opts.parent
        ? (opts.parent instanceof Transform ? opts.parent.gameObject.id : opts.parent.id)
        : -1;
      const tagId = scene._internTag(opts.tag ?? "Untagged");
      const layer = opts.layer ?? 0;
      const eid = scene._wasm.exports.bue_create_entity(
        scene._wfPtr, WORLD_F64_LEN,
        scene._wiPtr, WORLD_I32_LEN,
        scene._efPtr, MAX_ENTITIES * ENTITY_F64_STRIDE,
        scene._eiPtr, MAX_ENTITIES * ENTITY_I32_STRIDE,
        parentId, tagId, layer
      );
      if (eid < 0) throw new Error("Entity capacity exhausted (MAX_ENTITIES = 64)");
      this.id = eid;
    }
    this.generation = scene._ei()[this.id * ENTITY_I32_STRIDE + 2];
    this.transform = new Transform(this);
    scene._registerObject(this);

    if (opts.position) this.transform.localPosition = opts.position;
    if (opts.eulerAngles) this.transform.localEulerAngles = opts.eulerAngles;
    if (opts.scale) this.transform.localScale = opts.scale;
    if (opts.meshId !== undefined) this.meshId = opts.meshId;
    if (opts.color) this.color = opts.color;
    if (opts.metallic !== undefined) this.metallic = opts.metallic;
    if (opts.roughness !== undefined) this.roughness = opts.roughness;
  }

  get _ib() { return this.id * ENTITY_I32_STRIDE; }
  get _fb() { return this.id * ENTITY_F64_STRIDE; }
  get isAlive() {
    const ei = this._scene._ei();
    return ei[this._ib + 0] !== 0 && ei[this._ib + 2] === this.generation;
  }
  get activeSelf() { return this.isAlive && this._scene._ei()[this._ib + 1] !== 0; }
  set activeSelf(v) { if (this.isAlive) this._scene._ei()[this._ib + 1] = v ? 1 : 0; }
  get activeInHierarchy() {
    if (!this.activeSelf) return false;
    const p = this.transform.parent;
    return p ? p.gameObject.activeInHierarchy : true;
  }
  setActive(v) { this.activeSelf = Boolean(v); }

  get tag() { return this._scene._tagName(this._scene._ei()[this._ib + 4]); }
  set tag(t) { this._scene._ei()[this._ib + 4] = this._scene._internTag(String(t)); }
  get layer() { return this._scene._ei()[this._ib + 5]; }
  set layer(l) { this._scene._ei()[this._ib + 5] = Math.max(0, Math.min(30, l | 0)); }
  get meshId() { return this._scene._ei()[this._ib + 10]; }
  set meshId(v) { this._scene._ei()[this._ib + 10] = v | 0; }
  get color() {
    const ef = this._scene._ef();
    const b = this._fb + 89;
    return [ef[b], ef[b + 1], ef[b + 2], ef[b + 3]];
  }
  set color(rgba) {
    const ef = this._scene._ef();
    const b = this._fb + 89;
    ef[b] = Number(rgba[0]);
    ef[b + 1] = Number(rgba[1]);
    ef[b + 2] = Number(rgba[2]);
    ef[b + 3] = rgba[3] !== undefined ? Number(rgba[3]) : 1.0;
  }
  get metallic() { return this._scene._ef()[this._fb + 93]; }
  set metallic(v) { this._scene._ef()[this._fb + 93] = Number(v); }
  get roughness() { return this._scene._ef()[this._fb + 94]; }
  set roughness(v) { this._scene._ef()[this._fb + 94] = Number(v); }

  addComponent(ComponentCtor, opts = {}) {
    if (ComponentCtor === Transform) return this.transform;
    if (ComponentCtor === Rigidbody || ComponentCtor === Collider || ComponentCtor === SphereCollider ||
        ComponentCtor === BoxCollider || ComponentCtor === Camera || ComponentCtor === Light ||
        ComponentCtor === AudioSource) {
      const comp = new ComponentCtor(this, opts);
      this._components.set(ComponentCtor === SphereCollider || ComponentCtor === BoxCollider ? Collider : ComponentCtor, comp);
      return comp;
    }
    const inst = ComponentCtor instanceof MonoBehaviour ? ComponentCtor : new ComponentCtor(opts);
    inst.gameObject = this;
    inst.transform = this.transform;
    this._behaviours.push(inst);
    return inst;
  }

  getComponent(ComponentCtor) {
    if (ComponentCtor === Transform) return this.transform;
    const key = (ComponentCtor === SphereCollider || ComponentCtor === BoxCollider) ? Collider : ComponentCtor;
    if (this._components.has(key)) return this._components.get(key);
    for (const b of this._behaviours) {
      if (b instanceof ComponentCtor) return b;
    }
    return null;
  }

  getComponents(ComponentCtor) {
    return this._behaviours.filter((b) => b instanceof ComponentCtor);
  }

  destroy(immediate = false) {
    return this._scene.destroy(this, immediate);
  }

  static Instantiate(original, parent = null, deepClone = true) {
    return original._scene.instantiate(original, parent, deepClone);
  }
  static Destroy(obj, immediate = false) {
    const go = obj instanceof Transform ? obj.gameObject : obj;
    return go._scene.destroy(go, immediate);
  }
  static Find(name) { return SceneManager.activeScene?.find(name) ?? null; }
  static FindWithTag(tag) { return SceneManager.activeScene?.findWithTag(tag) ?? null; }
}

export class Scene {
  constructor(wasm, name = "MainScene") {
    this._wasm = wasm;
    this.name = String(name);
    this._disposed = false;
    this._transformsDirty = true;
    this._objects = new Map();
    this._tags = ["Untagged", "Player", "MainCamera", "Enemy", "Floor", "Projectile"];
    this._tagToId = new Map(this._tags.map((t, idx) => [t, idx]));
    this.audioLog = [];

    this._wfBytes = WORLD_F64_LEN * 8;
    this._wiBytes = WORLD_I32_LEN * 4;
    this._efBytes = MAX_ENTITIES * ENTITY_F64_STRIDE * 8;
    this._eiBytes = MAX_ENTITIES * ENTITY_I32_STRIDE * 4;
    this._evBytes = MAX_EVENTS * 4 * 4;

    this._wfPtr = wasm.alloc(this._wfBytes, 16);
    this._wiPtr = wasm.alloc(this._wiBytes, 16);
    this._efPtr = wasm.alloc(this._efBytes, 16);
    this._eiPtr = wasm.alloc(this._eiBytes, 16);
    this._evPtr = wasm.alloc(this._evBytes, 16);
    this._vec3Ptr = wasm.alloc(24, 16);
    this._quatPtr = wasm.alloc(32, 16);
    this._hitPtr = wasm.alloc(64, 16);
    this._matViewPtr = wasm.alloc(16 * 8, 16);
    this._matProjPtr = wasm.alloc(16 * 8, 16);
    this._hashPtr = wasm.alloc(8, 16);

    const rc = wasm.exports.bue_init_world(
      this._wfPtr, WORLD_F64_LEN,
      this._wiPtr, WORLD_I32_LEN,
      this._efPtr, MAX_ENTITIES * ENTITY_F64_STRIDE,
      this._eiPtr, MAX_ENTITIES * ENTITY_I32_STRIDE
    );
    if (rc !== 0) throw new Error(`bue_init_world failed (${rc})`);
  }

  _wf() { return this._wasm.f64View(this._wfPtr, WORLD_F64_LEN); }
  _wi() { return this._wasm.i32View(this._wiPtr, WORLD_I32_LEN); }
  _ef() { return this._wasm.f64View(this._efPtr, MAX_ENTITIES * ENTITY_F64_STRIDE); }
  _ei() { return this._wasm.i32View(this._eiPtr, MAX_ENTITIES * ENTITY_I32_STRIDE); }
  _ev() { return this._wasm.i32View(this._evPtr, MAX_EVENTS * 4); }

  _internTag(tag) {
    if (this._tagToId.has(tag)) return this._tagToId.get(tag);
    const id = this._tags.length;
    this._tags.push(tag);
    this._tagToId.set(tag, id);
    return id;
  }
  _tagName(id) { return this._tags[id] ?? `Tag_${id}`; }
  _registerObject(go) { this._objects.set(go.id, go); }
  getById(id) {
    const go = this._objects.get(id);
    return go && go.isAlive ? go : null;
  }

  get gameObjects() {
    const out = [];
    for (const go of this._objects.values()) {
      if (go.isAlive) out.push(go);
    }
    return out;
  }

  createGameObject(name, opts = {}) {
    return new GameObject(name, { ...opts, scene: this });
  }

  find(name) {
    for (const go of this._objects.values()) {
      if (go.isAlive && go.name === name) return go;
    }
    return null;
  }

  findWithTag(tag) {
    for (const go of this._objects.values()) {
      if (go.isAlive && go.tag === tag) return go;
    }
    return null;
  }

  eulerToQuat(rx, ry, rz) {
    this._wasm.exports.bue_euler_to_quat(Number(rx), Number(ry), Number(rz), this._quatPtr);
    const q = this._wasm.f64View(this._quatPtr, 4);
    return new Quaternion(q[0], q[1], q[2], q[3]);
  }

  quatToEuler(q) {
    this._wasm.exports.bue_quat_to_euler(Number(q.x), Number(q.y), Number(q.z), Number(q.w), this._vec3Ptr);
    const v = this._wasm.f64View(this._vec3Ptr, 3);
    return new Vector3(v[0], v[1], v[2]);
  }

  syncTransforms() {
    if (!this._transformsDirty) return;
    this._wasm.exports.bue_update_transforms(
      this._efPtr, MAX_ENTITIES * ENTITY_F64_STRIDE,
      this._eiPtr, MAX_ENTITIES * ENTITY_I32_STRIDE
    );
    this._transformsDirty = false;
  }

  _hydrateWrappersForId(id, nameHint) {
    const go = new GameObject(nameHint, { scene: this, _existingId: id });
    const ei = this._ei();
    const fl = ei[id * ENTITY_I32_STRIDE + 6];
    if (hasBit(fl, Flags.RIGIDBODY)) go._components.set(Rigidbody, Object.assign(Object.create(Rigidbody.prototype), { gameObject: go, _scene: this }));
    if (hasBit(fl, Flags.COLLIDER)) go._components.set(Collider, Object.assign(Object.create(Collider.prototype), { gameObject: go, _scene: this }));
    if (hasBit(fl, Flags.CAMERA)) go._components.set(Camera, Object.assign(Object.create(Camera.prototype), { gameObject: go, _scene: this }));
    if (hasBit(fl, Flags.LIGHT)) go._components.set(Light, Object.assign(Object.create(Light.prototype), { gameObject: go, _scene: this }));
    if (hasBit(fl, Flags.AUDIO)) go._components.set(AudioSource, Object.assign(Object.create(AudioSource.prototype), { gameObject: go, _scene: this }));
    return go;
  }

  instantiate(original, parent = null, deepClone = true) {
    const beforeAlive = new Set(this.gameObjects.map((g) => g.id));
    const pid = parent ? (parent instanceof Transform ? parent.gameObject.id : parent.id) : -1;
    const newId = this._wasm.exports.bue_instantiate(
      this._wfPtr, WORLD_F64_LEN,
      this._wiPtr, WORLD_I32_LEN,
      this._efPtr, MAX_ENTITIES * ENTITY_F64_STRIDE,
      this._eiPtr, MAX_ENTITIES * ENTITY_I32_STRIDE,
      original.id, pid, deepClone ? 1 : 0
    );
    if (newId < 0) throw new Error(`Instantiate(${original.name}) failed (${newId})`);
    this._transformsDirty = false;

    const ei = this._ei();
    let rootClone = null;
    for (let i = 0; i < MAX_ENTITIES; i++) {
      if (ei[i * ENTITY_I32_STRIDE + 0] !== 0 && !beforeAlive.has(i)) {
        const nameHint = i === newId ? `${original.name}(Clone)` : `${original.name}_Child_${i}(Clone)`;
        const cloned = this._hydrateWrappersForId(i, nameHint);
        if (i === newId) rootClone = cloned;
      }
    }
    return rootClone;
  }

  destroy(go, immediate = false) {
    const count = this._wasm.exports.bue_destroy_entity(
      this._wiPtr, WORLD_I32_LEN,
      this._eiPtr, MAX_ENTITIES * ENTITY_I32_STRIDE,
      go.id, immediate ? 1 : 0
    );
    if (immediate) {
      const ei = this._ei();
      for (const [id, obj] of this._objects.entries()) {
        if (ei[id * ENTITY_I32_STRIDE + 0] === 0) {
          for (const b of obj._behaviours) b.onDestroy();
          this._objects.delete(id);
        }
      }
    }
    return count;
  }

  _dispatchEvents(count) {
    const ev = this._ev();
    const wf = this._wf();
    const dt = wf[2];
    const fdt = wf[3];
    const dispatched = [];
    for (let k = 0; k < count; k++) {
      const base = k * 4;
      const type = ev[base + 0];
      const eid = ev[base + 1];
      const otherId = ev[base + 2];
      const extra = ev[base + 3];
      dispatched.push({ type, entityId: eid, otherId, extra });

      const go = this._objects.get(eid);
      if (!go) continue;

      if (type === EventType.AUDIO_TRIGGER) {
        const rec = { time: wf[0], entityId: eid, clipId: otherId, intensity: extra };
        this.audioLog.push(rec);
        for (const b of go._behaviours) if (b.enabled) b.onAudioTrigger(rec);
      } else if (type === EventType.AWAKE) {
        for (const b of go._behaviours) if (b.enabled) b.awake();
      } else if (type === EventType.START) {
        for (const b of go._behaviours) if (b.enabled) b.start();
      } else if (type === EventType.FIXED_UPDATE) {
        for (const b of go._behaviours) if (b.enabled) b.fixedUpdate(fdt);
      } else if (type === EventType.UPDATE) {
        for (const b of go._behaviours) if (b.enabled) b.update(dt);
      } else if (type === EventType.LATE_UPDATE) {
        for (const b of go._behaviours) if (b.enabled) b.lateUpdate(dt);
      } else if (type === EventType.ON_COLLISION_ENTER) {
        const other = otherId >= 0 ? this.getById(otherId) : null;
        const col = { gameObject: other, otherId, isGround: otherId === -1, isTrigger: extra === 1 };
        for (const b of go._behaviours) if (b.enabled) b.onCollisionEnter(col);
      } else if (type === EventType.ON_DESTROY) {
        for (const b of go._behaviours) b.onDestroy();
        this._objects.delete(eid);
      }
    }
    return dispatched;
  }

  step(dt = 1 / 60) {
    this.syncTransforms();
    const n = this._wasm.exports.bue_step_frame(
      this._wfPtr, WORLD_F64_LEN,
      this._wiPtr, WORLD_I32_LEN,
      this._efPtr, MAX_ENTITIES * ENTITY_F64_STRIDE,
      this._eiPtr, MAX_ENTITIES * ENTITY_I32_STRIDE,
      Number(dt), this._evPtr, MAX_EVENTS * 4
    );
    if (n < 0) throw new Error(`bue_step_frame failed (${n})`);
    this._transformsDirty = false;
    return this._dispatchEvents(n);
  }

  raycast(origin, direction, maxDist = 1000, layerMask = -1, includeGround = false) {
    this.syncTransforms();
    const hitFlag = this._wasm.exports.bue_physics_raycast(
      this._wfPtr, WORLD_F64_LEN,
      this._wiPtr, WORLD_I32_LEN,
      this._efPtr, MAX_ENTITIES * ENTITY_F64_STRIDE,
      this._eiPtr, MAX_ENTITIES * ENTITY_I32_STRIDE,
      Number(origin.x), Number(origin.y), Number(origin.z),
      Number(direction.x), Number(direction.y), Number(direction.z),
      Number(maxDist), layerMask | 0, includeGround ? 1 : 0,
      this._hitPtr
    );
    if (!hitFlag) return null;
    const dv = this._wasm.dv();
    const p = this._hitPtr;
    const entityId = dv.getInt32(p + 4, true);
    const go = entityId >= 0 ? this.getById(entityId) : null;
    return {
      hit: true,
      entityId,
      isGround: entityId === -1,
      gameObject: go,
      transform: go?.transform ?? null,
      collider: go?.getComponent(Collider) ?? null,
      distance: dv.getFloat64(p + 8, true),
      point: new Vector3(dv.getFloat64(p + 16, true), dv.getFloat64(p + 24, true), dv.getFloat64(p + 32, true)),
      normal: new Vector3(dv.getFloat64(p + 40, true), dv.getFloat64(p + 48, true), dv.getFloat64(p + 56, true)),
    };
  }

  stateHash() {
    this.syncTransforms();
    this._wasm.exports.bue_state_hash(
      this._wfPtr, WORLD_F64_LEN,
      this._wiPtr, WORLD_I32_LEN,
      this._efPtr, MAX_ENTITIES * ENTITY_F64_STRIDE,
      this._eiPtr, MAX_ENTITIES * ENTITY_I32_STRIDE,
      this._hashPtr, 2
    );
    const h = this._wasm.i32View(this._hashPtr, 2);
    const hi = (h[0] >>> 0).toString(16).padStart(8, "0");
    const lo = (h[1] >>> 0).toString(16).padStart(8, "0");
    return `${hi}${lo}`;
  }

  toJSON() {
    this.syncTransforms();
    const wf = this._wf();
    const wi = this._wi();
    const ef = this._ef();
    const ei = this._ei();
    const entities = [];
    for (const go of this.gameObjects) {
      const ib = go.id * ENTITY_I32_STRIDE;
      const fb = go.id * ENTITY_F64_STRIDE;
      const fl = ei[ib + 6];
      const rec = {
        id: go.id,
        name: go.name,
        active: go.activeSelf,
        parentId: ei[ib + 3],
        tag: go.tag,
        layer: go.layer,
        meshId: go.meshId,
        color: go.color,
        metallic: go.metallic,
        roughness: go.roughness,
        transform: {
          localPosition: [ef[fb + 0], ef[fb + 1], ef[fb + 2]],
          localRotation: [ef[fb + 3], ef[fb + 4], ef[fb + 5], ef[fb + 6]],
          localScale: [ef[fb + 7], ef[fb + 8], ef[fb + 9]],
        },
        components: {},
      };
      if (hasBit(fl, Flags.RIGIDBODY)) {
        rec.components.rigidbody = {
          mass: ef[fb + 64], drag: ef[fb + 66], angularDrag: ef[fb + 67],
          restitution: ef[fb + 68], friction: ef[fb + 69],
          useGravity: hasBit(fl, Flags.RB_GRAVITY),
          isKinematic: hasBit(fl, Flags.RB_KINEMATIC),
          velocity: [ef[fb + 52], ef[fb + 53], ef[fb + 54]],
          angularVelocity: [ef[fb + 55], ef[fb + 56], ef[fb + 57]],
        };
      }
      if (hasBit(fl, Flags.COLLIDER)) {
        rec.components.collider = {
          type: ei[ib + 7],
          isTrigger: hasBit(fl, Flags.COL_TRIGGER),
          center: [ef[fb + 70], ef[fb + 71], ef[fb + 72]],
          radius: ef[fb + 73],
          size: [ef[fb + 74] * 2, ef[fb + 75] * 2, ef[fb + 76] * 2],
        };
      }
      if (hasBit(fl, Flags.CAMERA)) {
        rec.components.camera = {
          fieldOfView: ef[fb + 77], aspect: ef[fb + 78],
          nearClipPlane: ef[fb + 79], farClipPlane: ef[fb + 80],
        };
      }
      if (hasBit(fl, Flags.LIGHT)) {
        rec.components.light = {
          type: ei[ib + 8],
          color: [ef[fb + 81], ef[fb + 82], ef[fb + 83]],
          intensity: ef[fb + 84], range: ef[fb + 85],
        };
      }
      if (hasBit(fl, Flags.AUDIO)) {
        rec.components.audioSource = {
          clipId: ei[ib + 9], volume: ef[fb + 86], pitch: ef[fb + 87],
          playOnAwake: hasBit(fl, Flags.AUDIO_ON_AWAKE),
          playOnCollision: hasBit(fl, Flags.AUDIO_ON_COLLISION),
        };
      }
      entities.push(rec);
    }
    return {
      schema_version: "teleion.bloodscene.v1",
      name: this.name,
      world: {
        time: wf[0], fixedTime: wf[1], fixedDeltaTime: wf[3], timeScale: wf[4],
        gravity: [wf[6], wf[7], wf[8]],
        groundY: wf[9], groundRestitution: wf[10], groundFriction: wf[11],
        groundEnabled: wi[4] !== 0,
      },
      entities,
    };
  }

  static fromJSON(wasm, dataOrStr) {
    const data = typeof dataOrStr === "string" ? JSON.parse(dataOrStr) : dataOrStr;
    const scene = new Scene(wasm, data.name ?? "LoadedScene");
    const wf = scene._wf();
    const wi = scene._wi();
    if (data.world) {
      if (data.world.fixedDeltaTime !== undefined) wf[3] = Number(data.world.fixedDeltaTime);
      if (data.world.timeScale !== undefined) wf[4] = Number(data.world.timeScale);
      if (Array.isArray(data.world.gravity)) {
        wf[6] = Number(data.world.gravity[0]);
        wf[7] = Number(data.world.gravity[1]);
        wf[8] = Number(data.world.gravity[2]);
      }
      if (data.world.groundY !== undefined) wf[9] = Number(data.world.groundY);
      if (data.world.groundRestitution !== undefined) wf[10] = Number(data.world.groundRestitution);
      if (data.world.groundFriction !== undefined) wf[11] = Number(data.world.groundFriction);
      if (data.world.groundEnabled !== undefined) wi[4] = data.world.groundEnabled ? 1 : 0;
    }

    const idMap = new Map();
    for (const rec of data.entities ?? []) {
      const go = scene.createGameObject(rec.name ?? "Entity", {
        tag: rec.tag ?? "Untagged",
        layer: rec.layer ?? 0,
        meshId: rec.meshId ?? 0,
        color: rec.color,
        metallic: rec.metallic,
        roughness: rec.roughness,
      });
      go.activeSelf = rec.active !== false;
      if (rec.transform) {
        const lp = rec.transform.localPosition;
        const lr = rec.transform.localRotation;
        const ls = rec.transform.localScale;
        if (lp) go.transform.localPosition = new Vector3(lp[0], lp[1], lp[2]);
        if (lr) go.transform.localRotation = new Quaternion(lr[0], lr[1], lr[2], lr[3]);
        if (ls) go.transform.localScale = new Vector3(ls[0], ls[1], ls[2]);
      }
      const c = rec.components ?? {};
      if (c.rigidbody) {
        go.addComponent(Rigidbody, {
          ...c.rigidbody,
          velocity: c.rigidbody.velocity ? new Vector3(...c.rigidbody.velocity) : undefined,
          angularVelocity: c.rigidbody.angularVelocity ? new Vector3(...c.rigidbody.angularVelocity) : undefined,
        });
      }
      if (c.collider) {
        go.addComponent(Collider, {
          ...c.collider,
          center: c.collider.center ? new Vector3(...c.collider.center) : undefined,
          size: c.collider.size ? new Vector3(...c.collider.size) : undefined,
        });
      }
      if (c.camera) go.addComponent(Camera, c.camera);
      if (c.light) go.addComponent(Light, c.light);
      if (c.audioSource) go.addComponent(AudioSource, c.audioSource);
      idMap.set(rec.id, go);
    }

    // Wire parent/child hierarchy preserving exact saved local TRS
    for (const rec of data.entities ?? []) {
      if (rec.parentId !== undefined && rec.parentId >= 0 && idMap.has(rec.parentId)) {
        const child = idMap.get(rec.id);
        const parent = idMap.get(rec.parentId);
        child.transform.setParent(parent.transform, false);
      }
    }
    scene.syncTransforms();
    return scene;
  }

  dispose() {
    if (this._disposed) return;
    this._disposed = true;
    const w = this._wasm;
    w.free(this._wfPtr, this._wfBytes);
    w.free(this._wiPtr, this._wiBytes);
    w.free(this._efPtr, this._efBytes);
    w.free(this._eiPtr, this._eiBytes);
    w.free(this._evPtr, this._evBytes);
    w.free(this._vec3Ptr, 24);
    w.free(this._quatPtr, 32);
    w.free(this._hitPtr, 64);
    w.free(this._matViewPtr, 16 * 8);
    w.free(this._matProjPtr, 16 * 8);
    w.free(this._hashPtr, 8);
    this._objects.clear();
  }
}

export const SceneManager = {
  activeScene: null,
  createScene(wasm, name = "MainScene") {
    const s = new Scene(wasm, name);
    this.activeScene = s;
    return s;
  },
  loadScene(wasm, jsonOrObj) {
    const s = Scene.fromJSON(wasm, jsonOrObj);
    this.activeScene = s;
    return s;
  },
};

export const Time = {
  get time() { return SceneManager.activeScene?._wf()[0] ?? 0; },
  get fixedTime() { return SceneManager.activeScene?._wf()[1] ?? 0; },
  get deltaTime() { return SceneManager.activeScene?._wf()[2] ?? 0; },
  get fixedDeltaTime() { return SceneManager.activeScene?._wf()[3] ?? 0.02; },
  set fixedDeltaTime(v) { if (SceneManager.activeScene) SceneManager.activeScene._wf()[3] = Math.max(1e-4, Number(v)); },
  get timeScale() { return SceneManager.activeScene?._wf()[4] ?? 1; },
  set timeScale(v) { if (SceneManager.activeScene) SceneManager.activeScene._wf()[4] = Math.max(0, Number(v)); },
  get frameCount() { return SceneManager.activeScene?._wi()[2] ?? 0; },
  get fixedStepCount() { return SceneManager.activeScene?._wi()[3] ?? 0; },
};

export const Input = {
  setKey(name, pressed) {
    const s = SceneManager.activeScene;
    const bit = KeyBit[name];
    if (!s || !bit) return;
    const wi = s._wi();
    wi[5] = pressed ? (wi[5] | bit) : (wi[5] & ~bit);
  },
  getKey(name) {
    const s = SceneManager.activeScene;
    const bit = KeyBit[name];
    return Boolean(s && bit && (s._wi()[5] & bit));
  },
  get buttonsMask() { return SceneManager.activeScene?._wi()[5] ?? 0; },
  setAxis(name, val) {
    const s = SceneManager.activeScene;
    if (!s) return;
    const wf = s._wf();
    if (name === "Horizontal") wf[12] = Number(val);
    else if (name === "Vertical") wf[13] = Number(val);
    else if (name === "Mouse X") wf[14] = Number(val);
    else if (name === "Mouse Y") wf[15] = Number(val);
  },
  getAxis(name) {
    const s = SceneManager.activeScene;
    if (!s) return 0;
    const wf = s._wf();
    if (name === "Horizontal") return wf[12];
    if (name === "Vertical") return wf[13];
    if (name === "Mouse X") return wf[14];
    if (name === "Mouse Y") return wf[15];
    return 0;
  },
  reset() {
    const s = SceneManager.activeScene;
    if (!s) return;
    s._wi()[5] = 0;
    const wf = s._wf();
    wf[12] = wf[13] = wf[14] = wf[15] = 0;
  },
};

export const Physics = {
  get gravity() {
    const wf = SceneManager.activeScene?._wf();
    return wf ? new Vector3(wf[6], wf[7], wf[8]) : new Vector3(0, -9.81, 0);
  },
  set gravity(v) {
    const wf = SceneManager.activeScene?._wf();
    if (!wf) return;
    wf[6] = Number(v.x); wf[7] = Number(v.y); wf[8] = Number(v.z);
  },
  get groundY() { return SceneManager.activeScene?._wf()[9] ?? 0; },
  set groundY(y) { if (SceneManager.activeScene) SceneManager.activeScene._wf()[9] = Number(y); },
  get groundEnabled() { return (SceneManager.activeScene?._wi()[4] ?? 1) !== 0; },
  set groundEnabled(b) { if (SceneManager.activeScene) SceneManager.activeScene._wi()[4] = b ? 1 : 0; },
  Raycast(origin, direction, maxDist = 1000, layerMask = -1, includeGround = false) {
    const s = SceneManager.activeScene;
    if (!s) return null;
    return s.raycast(origin, direction, maxDist, layerMask, includeGround);
  },
};
