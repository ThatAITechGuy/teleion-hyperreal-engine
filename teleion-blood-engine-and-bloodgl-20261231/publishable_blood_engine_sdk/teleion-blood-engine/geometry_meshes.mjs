/**
 * Clean-room zero-dependency procedural 3D mesh helpers for `@teleionlabs/blood-engine` (`Wave 30C`).
 *
 * Emits exact 8-float interleaved vertices `[px, py, pz, nx, ny, nz, u, v]` (`Float32Array`)
 * and `Uint32Array` triangle indices matching `BloodGL` (`aPos(3), aNorm(3), aUv(2)` + `GL.UNSIGNED_INT`),
 * usable identically in Backend 1 (Pure-Blood Software Rasterizer) and Backend 2 (Hardware WebGL2).
 */

function packInterleaved8(positions, normals, uvs, indices) {
  const vCount = positions.length / 3;
  const vertices = new Float32Array(vCount * 8);
  for (let i = 0; i < vCount; i++) {
    vertices[i * 8 + 0] = positions[i * 3 + 0];
    vertices[i * 8 + 1] = positions[i * 3 + 1];
    vertices[i * 8 + 2] = positions[i * 3 + 2];
    vertices[i * 8 + 3] = normals[i * 3 + 0];
    vertices[i * 8 + 4] = normals[i * 3 + 1];
    vertices[i * 8 + 5] = normals[i * 3 + 2];
    vertices[i * 8 + 6] = uvs[i * 2 + 0];
    vertices[i * 8 + 7] = uvs[i * 2 + 1];
  }
  return {
    vertices,
    indices: new Uint32Array(indices),
    vCount,
    iCount: indices.length,
    triCount: indices.length / 3,
  };
}

export function buildBeveledCube(halfExtent = 0.5, bevel = 0.085) {
  const s = Math.max(0.05, halfExtent);
  const b = Math.min(Math.max(0.01, bevel), s * 0.4);
  const i = s - b;
  const positions = [];
  const normals = [];
  const uvs = [];
  const indices = [];

  function pushQuad(v0, v1, v2, v3, n) {
    const base = positions.length / 3;
    const len = Math.hypot(n[0], n[1], n[2]) || 1;
    const nx = n[0] / len, ny = n[1] / len, nz = n[2] / len;
    const qUvs = [[0, 0], [1, 0], [1, 1], [0, 1]];
    const verts = [v0, v1, v2, v3];
    for (let k = 0; k < 4; k++) {
      positions.push(verts[k][0], verts[k][1], verts[k][2]);
      normals.push(nx, ny, nz);
      uvs.push(qUvs[k][0], qUvs[k][1]);
    }
    indices.push(base, base + 1, base + 2, base, base + 2, base + 3);
  }

  function pushTri(v0, v1, v2, n) {
    const base = positions.length / 3;
    const len = Math.hypot(n[0], n[1], n[2]) || 1;
    const nx = n[0] / len, ny = n[1] / len, nz = n[2] / len;
    const tUvs = [[0, 0], [1, 0], [0.5, 1]];
    const verts = [v0, v1, v2];
    for (let k = 0; k < 3; k++) {
      positions.push(verts[k][0], verts[k][1], verts[k][2]);
      normals.push(nx, ny, nz);
      uvs.push(tUvs[k][0], tUvs[k][1]);
    }
    indices.push(base, base + 1, base + 2);
  }

  // 6 inset main faces (CCW outward winding)
  pushQuad([-i, -i, s], [i, -i, s], [i, i, s], [-i, i, s], [0, 0, 1]);
  pushQuad([i, -i, -s], [-i, -i, -s], [-i, i, -s], [i, i, -s], [0, 0, -1]);
  pushQuad([s, -i, i], [s, -i, -i], [s, i, -i], [s, i, i], [1, 0, 0]);
  pushQuad([-s, -i, -i], [-s, -i, i], [-s, i, i], [-s, i, -i], [-1, 0, 0]);
  pushQuad([-i, s, i], [i, s, i], [i, s, -i], [-i, s, -i], [0, 1, 0]);
  pushQuad([-i, -s, -i], [i, -s, -i], [i, -s, i], [-i, -s, i], [0, -1, 0]);

  // 12 chamfered edge bevel strips
  pushQuad([-i, i, s], [i, i, s], [i, s, i], [-i, s, i], [0, 1, 1]);
  pushQuad([i, i, -s], [-i, i, -s], [-i, s, -i], [i, s, -i], [0, 1, -1]);
  pushQuad([-i, -s, i], [i, -s, i], [i, -i, s], [-i, -i, s], [0, -1, 1]);
  pushQuad([i, -s, -i], [-i, -s, -i], [-i, -i, -s], [i, -i, -s], [0, -1, -1]);

  pushQuad([i, -i, s], [s, -i, i], [s, i, i], [i, i, s], [1, 0, 1]);
  pushQuad([-s, -i, i], [-i, -i, s], [-i, i, s], [-s, i, i], [-1, 0, 1]);
  pushQuad([s, -i, -i], [i, -i, -s], [i, i, -s], [s, i, -i], [1, 0, -1]);
  pushQuad([-i, -i, -s], [-s, -i, -i], [-s, i, -i], [-i, i, -s], [-1, 0, -1]);

  pushQuad([s, i, i], [s, i, -i], [i, s, -i], [i, s, i], [1, 1, 0]);
  pushQuad([-s, i, -i], [-s, i, i], [-i, s, i], [-i, s, -i], [-1, 1, 0]);
  pushQuad([i, -s, i], [i, -s, -i], [s, -i, -i], [s, -i, i], [1, -1, 0]);
  pushQuad([-i, -s, -i], [-i, -s, i], [-s, -i, i], [-s, -i, -i], [-1, -1, 0]);

  // 8 corner bevel triangles
  for (const sx of [-1, 1]) {
    for (const sy of [-1, 1]) {
      for (const sz of [-1, 1]) {
        const vx = [sx * s, sy * i, sz * i];
        const vy = [sx * i, sy * s, sz * i];
        const vz = [sx * i, sy * i, sz * s];
        if (sx * sy * sz > 0) pushTri(vx, vy, vz, [sx, sy, sz]);
        else pushTri(vx, vz, vy, [sx, sy, sz]);
      }
    }
  }
  return packInterleaved8(positions, normals, uvs, indices);
}

export function buildGeodesicIcosahedron(radius = 0.55, subdivisions = 2) {
  const t = (1 + Math.sqrt(5)) / 2;
  const verts = [
    [-1, t, 0], [1, t, 0], [-1, -t, 0], [1, -t, 0],
    [0, -1, t], [0, 1, t], [0, -1, -t], [0, 1, -t],
    [t, 0, -1], [t, 0, 1], [-t, 0, -1], [-t, 0, 1],
  ].map((v) => {
    const l = Math.hypot(v[0], v[1], v[2]);
    return [v[0] / l, v[1] / l, v[2] / l];
  });

  let faces = [
    [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11],
    [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
    [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9],
    [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1],
  ];

  const midCache = new Map();
  function midpoint(a, b) {
    const key = a < b ? `${a}_${b}` : `${b}_${a}`;
    if (midCache.has(key)) return midCache.get(key);
    const va = verts[a], vb = verts[b];
    const mx = (va[0] + vb[0]) * 0.5;
    const my = (va[1] + vb[1]) * 0.5;
    const mz = (va[2] + vb[2]) * 0.5;
    const l = Math.hypot(mx, my, mz) || 1;
    const idx = verts.length;
    verts.push([mx / l, my / l, mz / l]);
    midCache.set(key, idx);
    return idx;
  }

  for (let s = 0; s < subdivisions; s++) {
    const next = [];
    for (const [a, b, c] of faces) {
      const ab = midpoint(a, b);
      const bc = midpoint(b, c);
      const ca = midpoint(c, a);
      next.push([a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]);
    }
    faces = next;
  }

  const positions = [];
  const normals = [];
  const uvs = [];
  const indices = [];
  for (const v of verts) {
    positions.push(v[0] * radius, v[1] * radius, v[2] * radius);
    normals.push(v[0], v[1], v[2]);
    const u = 0.5 + Math.atan2(v[2], v[0]) / (2 * Math.PI);
    const vv = 0.5 - Math.asin(Math.max(-1, Math.min(1, v[1]))) / Math.PI;
    uvs.push(u, vv);
  }
  for (const [a, b, c] of faces) {
    indices.push(a, b, c);
  }
  return packInterleaved8(positions, normals, uvs, indices);
}

export function buildBeveledFloorSlab(width = 7.5, thickness = 0.24, depth = 7.5) {
  const hw = width * 0.5;
  const hh = thickness * 0.5;
  const hd = depth * 0.5;
  const base = buildBeveledCube(1.0, 0.08);
  const out = new Float32Array(base.vertices.length);
  for (let i = 0; i < base.vertices.length; i += 8) {
    out[i + 0] = base.vertices[i + 0] * hw;
    out[i + 1] = base.vertices[i + 1] * hh - hh;
    out[i + 2] = base.vertices[i + 2] * hd;
    const nx = base.vertices[i + 3] / hw;
    const ny = base.vertices[i + 4] / hh;
    const nz = base.vertices[i + 5] / hd;
    const l = Math.hypot(nx, ny, nz) || 1;
    out[i + 3] = nx / l;
    out[i + 4] = ny / l;
    out[i + 5] = nz / l;
    out[i + 6] = base.vertices[i + 6] * 4.0;
    out[i + 7] = base.vertices[i + 7] * 4.0;
  }
  return {
    vertices: out,
    indices: base.indices,
    vCount: base.vCount,
    iCount: base.iCount,
    triCount: base.triCount,
  };
}
