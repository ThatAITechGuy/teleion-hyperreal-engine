//! Combinatorial Watertight High-Poly 3D Geometry Builders, Topology/Curvature Auditor,
//! Bilateral C_2 Semi-Symmetric Rigged Sentinel (11-bone GLB 2.0 skeleton + 4s loop animation),
//! and D_8 Dihedral Brutalist Cathedral Sanctuary.

use std::collections::{BTreeMap, HashMap};
use std::f32::consts::PI;
use teleion_core::json::JsonValue;

use crate::glb_writer::{
    AnimOutput, AnimTrack, AnimationClip, BoneDef, MeshData, PbrMaterialSpec, SkinRig,
};

// =========================================================================
// Vector Math Helpers
// =========================================================================

#[inline]
pub fn v3_add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
pub fn v3_sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
pub fn v3_scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
pub fn v3_dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
pub fn v3_cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
pub fn v3_len(a: [f32; 3]) -> f32 {
    v3_dot(a, a).sqrt()
}

#[inline]
pub fn v3_norm(a: [f32; 3]) -> [f32; 3] {
    let l = v3_len(a);
    if l > 1e-12 {
        [a[0] / l, a[1] / l, a[2] / l]
    } else {
        [0.0, 1.0, 0.0]
    }
}

#[inline]
fn rot_y(p: [f32; 3], angle: f32) -> [f32; 3] {
    let (s, c) = angle.sin_cos();
    [p[0] * c + p[2] * s, p[1], -p[0] * s + p[2] * c]
}

#[inline]
fn rot_x(p: [f32; 3], angle: f32) -> [f32; 3] {
    let (s, c) = angle.sin_cos();
    [p[0], p[1] * c - p[2] * s, p[1] * s + p[2] * c]
}

#[inline]
fn rot_z(p: [f32; 3], angle: f32) -> [f32; 3] {
    let (s, c) = angle.sin_cos();
    [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]]
}

#[inline]
fn quat_from_euler_xyz(rx: f32, ry: f32, rz: f32) -> [f32; 4] {
    let (sx, cx) = (rx * 0.5).sin_cos();
    let (sy, cy) = (ry * 0.5).sin_cos();
    let (sz, cz) = (rz * 0.5).sin_cos();
    let qx = sx * cy * cz + cx * sy * sz;
    let qy = cx * sy * cz - sx * cy * sz;
    let qz = cx * cy * sz + sx * sy * cz;
    let qw = cx * cy * cz - sx * sy * sz;
    let len = (qx * qx + qy * qy + qz * qz + qw * qw).sqrt().max(1e-12);
    [qx / len, qy / len, qz / len, qw / len]
}

#[inline]
fn spow(v: f32, p: f32) -> f32 {
    v.signum() * v.abs().max(1e-7).powf(p)
}

// =========================================================================
// Watertight Manifold Component Builder
// =========================================================================

#[derive(Clone, Debug)]
pub struct ManifoldPart {
    pub positions: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub base_tint: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
    /// Optional region hint for anatomically clean skeletal skinning.
    pub region_tag: u8,
}

impl ManifoldPart {
    /// Enforce positive signed volume so all triangles are strictly outward-facing!
    pub fn ensure_outward_winding(&mut self) {
        let mut vol6 = 0.0f64;
        for tri in self.indices.chunks_exact(3) {
            let a = self.positions[tri[0] as usize];
            let b = self.positions[tri[1] as usize];
            let c = self.positions[tri[2] as usize];
            let cx = (b[1] as f64) * (c[2] as f64) - (b[2] as f64) * (c[1] as f64);
            let cy = (b[2] as f64) * (c[0] as f64) - (b[0] as f64) * (c[2] as f64);
            let cz = (b[0] as f64) * (c[1] as f64) - (b[1] as f64) * (c[0] as f64);
            vol6 += (a[0] as f64) * cx + (a[1] as f64) * cy + (a[2] as f64) * cz;
        }
        if vol6 < 0.0 {
            for tri in self.indices.chunks_exact_mut(3) {
                tri.swap(1, 2);
            }
        }
    }

    pub fn mirror_x(&self, new_region_tag: u8) -> Self {
        let positions = self
            .positions
            .iter()
            .map(|&[x, y, z]| [-x, y, z])
            .collect();
        let mut indices = self.indices.clone();
        // Reflection reverses orientation -> swap winding on every triangle!
        for tri in indices.chunks_exact_mut(3) {
            tri.swap(1, 2);
        }
        Self {
            positions,
            uvs: self.uvs.clone(),
            base_tint: self.base_tint.clone(),
            indices,
            region_tag: new_region_tag,
        }
    }

    pub fn rotated_y(&self, angle: f32) -> Self {
        let positions = self.positions.iter().map(|&p| rot_y(p, angle)).collect();
        Self {
            positions,
            uvs: self.uvs.clone(),
            base_tint: self.base_tint.clone(),
            indices: self.indices.clone(),
            region_tag: self.region_tag,
        }
    }
}

/// Build a closed watertight spherical/superellipsoidal/lofted manifold (topologically S^2).
/// `n_u` azimuth segments (>= 8), `n_v` latitude intervals (>= 4).
/// Produces exactly `2 * n_u * (n_v - 1)` triangles with 0 boundary & 0 non-manifold edges!
pub fn build_closed_parametric_shell<F>(
    n_u: usize,
    n_v: usize,
    tint: [f32; 3],
    region_tag: u8,
    eval: F,
) -> ManifoldPart
where
    F: Fn(f32, f32) -> [f32; 3], // (u in [0,1), v in [0,1] from south pole to north pole)
{
    let n_rings = n_v - 1;
    let total_verts = 2 + n_rings * n_u;
    let mut positions = Vec::with_capacity(total_verts);
    let mut uvs = Vec::with_capacity(total_verts);
    let mut base_tint = Vec::with_capacity(total_verts);

    // South pole (index 0)
    positions.push(eval(0.0, 0.0));
    uvs.push([0.5, 0.0]);
    base_tint.push(tint);

    // Latitude rings r = 0..n_rings (v = (r+1)/n_v)
    for r in 0..n_rings {
        let v = (r + 1) as f32 / n_v as f32;
        for u_i in 0..n_u {
            let u = u_i as f32 / n_u as f32;
            positions.push(eval(u, v));
            uvs.push([u, v]);
            base_tint.push(tint);
        }
    }

    // North pole
    let north_idx = positions.len() as u32;
    positions.push(eval(0.0, 1.0));
    uvs.push([0.5, 1.0]);
    base_tint.push(tint);

    let mut indices = Vec::with_capacity(n_u * (n_v - 1) * 6);

    // South cap
    for u_i in 0..n_u {
        let a = 1 + u_i as u32;
        let b = 1 + ((u_i + 1) % n_u) as u32;
        indices.extend_from_slice(&[0, a, b]);
    }
    // Middle quads
    for r in 0..(n_rings - 1) {
        let r0 = 1 + (r * n_u) as u32;
        let r1 = 1 + ((r + 1) * n_u) as u32;
        for u_i in 0..n_u {
            let u_n = (u_i + 1) % n_u;
            let a0 = r0 + u_i as u32;
            let b0 = r0 + u_n as u32;
            let a1 = r1 + u_i as u32;
            let b1 = r1 + u_n as u32;
            indices.extend_from_slice(&[a0, a1, b0]);
            indices.extend_from_slice(&[a1, b1, b0]);
        }
    }
    // North cap
    let last_ring = 1 + ((n_rings - 1) * n_u) as u32;
    for u_i in 0..n_u {
        let a = last_ring + u_i as u32;
        let b = last_ring + ((u_i + 1) % n_u) as u32;
        indices.extend_from_slice(&[a, north_idx, b]);
    }

    let mut part = ManifoldPart {
        positions,
        uvs,
        base_tint,
        indices,
        region_tag,
    };
    part.ensure_outward_winding();
    part
}

/// Build a closed periodic toroidal manifold (periodic in both `u` and `v`, topologically T^2).
/// Produces exactly `2 * n_u * n_v` triangles with 0 boundary & 0 non-manifold edges!
pub fn build_closed_toroidal_shell<F>(
    n_u: usize,
    n_v: usize,
    tint: [f32; 3],
    region_tag: u8,
    eval: F,
) -> ManifoldPart
where
    F: Fn(f32, f32) -> [f32; 3],
{
    let total_verts = n_u * n_v;
    let mut positions = Vec::with_capacity(total_verts);
    let mut uvs = Vec::with_capacity(total_verts);
    let mut base_tint = Vec::with_capacity(total_verts);

    for v_i in 0..n_v {
        let v = v_i as f32 / n_v as f32;
        for u_i in 0..n_u {
            let u = u_i as f32 / n_u as f32;
            positions.push(eval(u, v));
            uvs.push([u, v]);
            base_tint.push(tint);
        }
    }

    let mut indices = Vec::with_capacity(total_verts * 6);
    for v_i in 0..n_v {
        let v_n = (v_i + 1) % n_v;
        for u_i in 0..n_u {
            let u_n = (u_i + 1) % n_u;
            let a0 = (v_i * n_u + u_i) as u32;
            let b0 = (v_i * n_u + u_n) as u32;
            let a1 = (v_n * n_u + u_i) as u32;
            let b1 = (v_n * n_u + u_n) as u32;
            indices.extend_from_slice(&[a0, a1, b0]);
            indices.extend_from_slice(&[a1, b1, b0]);
        }
    }

    let mut part = ManifoldPart {
        positions,
        uvs,
        base_tint,
        indices,
        region_tag,
    };
    part.ensure_outward_winding();
    part
}

/// Helper: sculpted superellipsoid with optional surface relief & rotation/translation.
fn build_superellipsoid<M>(
    n_u: usize,
    n_v: usize,
    center: [f32; 3],
    radii: [f32; 3],
    exp_e: f32, // equatorial squareness (1.0 = sphere, 0.45 = chamfered armor block)
    exp_n: f32, // polar squareness
    euler_xyz: [f32; 3],
    tint: [f32; 3],
    region_tag: u8,
    modulate: M,
) -> ManifoldPart
where
    M: Fn(f32, f32, [f32; 3]) -> [f32; 3], // (theta, phi, local_pt) -> displaced_local_pt
{
    build_closed_parametric_shell(n_u, n_v, tint, region_tag, |u, v| {
        let theta = u * 2.0 * PI;
        let phi = (1.0 - v) * PI; // pi (south) -> 0 (north)
        let sp = phi.sin();
        let cp = phi.cos();
        let ct = theta.cos();
        let st = theta.sin();

        let lx = radii[0] * spow(sp, exp_n) * spow(ct, exp_e);
        let ly = radii[1] * spow(cp, exp_n);
        let lz = radii[2] * spow(sp, exp_n) * spow(st, exp_e);

        let mut p = modulate(theta, phi, [lx, ly, lz]);
        if euler_xyz[0].abs() > 1e-6 {
            p = rot_x(p, euler_xyz[0]);
        }
        if euler_xyz[1].abs() > 1e-6 {
            p = rot_y(p, euler_xyz[1]);
        }
        if euler_xyz[2].abs() > 1e-6 {
            p = rot_z(p, euler_xyz[2]);
        }
        v3_add(p, center)
    })
}

/// Helper: closed swept tube along an arbitrary 3D spine curve `spine(t)` with beveled hemispherical end caps!
fn build_capped_sweep<S, R>(
    n_u: usize,
    n_v: usize,
    tint: [f32; 3],
    region_tag: u8,
    spine: S,
    cross_section: R, // (theta, t_along_spine) -> (local_x, local_z)
) -> ManifoldPart
where
    S: Fn(f32) -> [f32; 3],
    R: Fn(f32, f32) -> (f32, f32),
{
    // Precompute smooth parallel-transport (Bishop) frames along spine so sweeps NEVER twist!
    let samples = n_v + 1;
    let mut pts = Vec::with_capacity(samples);
    let mut tangents = Vec::with_capacity(samples);
    for i in 0..samples {
        let t = i as f32 / n_v as f32;
        pts.push(spine(t));
    }
    for i in 0..samples {
        let p_prev = pts[i.saturating_sub(1)];
        let p_next = pts[(i + 1).min(samples - 1)];
        tangents.push(v3_norm(v3_sub(p_next, p_prev)));
    }
    let mut normals = vec![[1.0f32, 0.0, 0.0]; samples];
    let mut binormals = vec![[0.0f32, 0.0, 1.0]; samples];
    let t0 = tangents[0];
    let up = if t0[1].abs() < 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    normals[0] = v3_norm(v3_cross(up, t0));
    binormals[0] = v3_norm(v3_cross(t0, normals[0]));
    for i in 1..samples {
        let ti = tangents[i];
        let prev_n = normals[i - 1];
        let proj = v3_sub(prev_n, v3_scale(ti, v3_dot(prev_n, ti)));
        normals[i] = if v3_len(proj) > 1e-6 {
            v3_norm(proj)
        } else {
            v3_norm(v3_cross(binormals[i - 1], ti))
        };
        binormals[i] = v3_norm(v3_cross(ti, normals[i]));
    }

    build_closed_parametric_shell(n_u, n_v, tint, region_tag, |u, v| {
        let theta = u * 2.0 * PI;
        // Map v in [0, 1] -> smooth end-cap bevel taper at the first/last 6% of v
        let cap_band = 0.06f32;
        let (spine_t, cap_scale, cap_push) = if v < cap_band {
            let s = (v / cap_band).clamp(0.0, 1.0);
            let ang = s * PI * 0.5;
            (0.0, ang.sin(), -(1.0 - ang.cos()) * 0.014)
        } else if v > 1.0 - cap_band {
            let s = ((1.0 - v) / cap_band).clamp(0.0, 1.0);
            let ang = s * PI * 0.5;
            (1.0, ang.sin(), (1.0 - ang.cos()) * 0.014)
        } else {
            ((v - cap_band) / (1.0 - 2.0 * cap_band), 1.0, 0.0)
        };

        let f_idx = (spine_t * n_v as f32).clamp(0.0, (n_v - 1) as f32);
        let i0 = f_idx.floor() as usize;
        let i1 = (i0 + 1).min(n_v);
        let frac = f_idx - i0 as f32;

        let p = v3_add(v3_scale(pts[i0], 1.0 - frac), v3_scale(pts[i1], frac));
        let t_dir = v3_norm(v3_add(
            v3_scale(tangents[i0], 1.0 - frac),
            v3_scale(tangents[i1], frac),
        ));
        let n_dir = v3_norm(v3_add(
            v3_scale(normals[i0], 1.0 - frac),
            v3_scale(normals[i1], frac),
        ));
        let b_dir = v3_norm(v3_cross(t_dir, n_dir));

        let (cx, cz) = cross_section(theta, spine_t);
        let rx = cx * cap_scale;
        let rz = cz * cap_scale;

        v3_add(
            v3_add(p, v3_scale(t_dir, cap_push)),
            v3_add(v3_scale(n_dir, rx), v3_scale(b_dir, rz)),
        )
    })
}

// =========================================================================
// Shared Smooth Normals, Discrete Curvature (H & K), Topology & Entropy Audit
// =========================================================================

pub fn compute_smooth_normals(positions: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    let mut acc = vec![[0.0f64; 3]; positions.len()];
    for tri in indices.chunks_exact(3) {
        let i0 = tri[0] as usize;
        let i1 = tri[1] as usize;
        let i2 = tri[2] as usize;
        let a = positions[i0];
        let b = positions[i1];
        let c = positions[i2];
        let e1 = [
            (b[0] - a[0]) as f64,
            (b[1] - a[1]) as f64,
            (b[2] - a[2]) as f64,
        ];
        let e2 = [
            (c[0] - a[0]) as f64,
            (c[1] - a[1]) as f64,
            (c[2] - a[2]) as f64,
        ];
        let fnx = e1[1] * e2[2] - e1[2] * e2[1];
        let fny = e1[2] * e2[0] - e1[0] * e2[2];
        let fnz = e1[0] * e2[1] - e1[1] * e2[0];
        for &idx in &[i0, i1, i2] {
            acc[idx][0] += fnx;
            acc[idx][1] += fny;
            acc[idx][2] += fnz;
        }
    }
    acc.into_iter()
        .map(|n| {
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if l > 1e-12 {
                [(n[0] / l) as f32, (n[1] / l) as f32, (n[2] / l) as f32]
            } else {
                [0.0, 1.0, 0.0]
            }
        })
        .collect()
}

pub fn compute_discrete_curvature(
    positions: &[[f32; 3]],
    indices: &[u32],
    normals: &[[f32; 3]],
) -> (Vec<f32>, Vec<f32>) {
    let n = positions.len();
    let mut v_area = vec![0.0f64; n];
    let mut angle_sum = vec![0.0f64; n];
    let mut lap = vec![[0.0f64; 3]; n];

    let angle_between = |u: [f64; 3], v: [f64; 3]| -> f64 {
        let lu = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt().max(1e-12);
        let lv = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-12);
        let d = ((u[0] * v[0] + u[1] * v[1] + u[2] * v[2]) / (lu * lv)).clamp(-1.0, 1.0);
        d.acos()
    };

    for tri in indices.chunks_exact(3) {
        let i0 = tri[0] as usize;
        let i1 = tri[1] as usize;
        let i2 = tri[2] as usize;
        let p0 = [positions[i0][0] as f64, positions[i0][1] as f64, positions[i0][2] as f64];
        let p1 = [positions[i1][0] as f64, positions[i1][1] as f64, positions[i1][2] as f64];
        let p2 = [positions[i2][0] as f64, positions[i2][1] as f64, positions[i2][2] as f64];

        let e01 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
        let e12 = [p2[0] - p1[0], p2[1] - p1[1], p2[2] - p1[2]];
        let e20 = [p0[0] - p2[0], p0[1] - p2[1], p0[2] - p2[2]];

        let cx = e01[1] * (-e20[2]) - e01[2] * (-e20[1]);
        let cy = e01[2] * (-e20[0]) - e01[0] * (-e20[2]);
        let cz = e01[0] * (-e20[1]) - e01[1] * (-e20[0]);
        let area = 0.5 * (cx * cx + cy * cy + cz * cz).sqrt();
        let third = area / 3.0;
        v_area[i0] += third;
        v_area[i1] += third;
        v_area[i2] += third;

        let a0 = angle_between(e01, [-e20[0], -e20[1], -e20[2]]);
        let a1 = angle_between([-e01[0], -e01[1], -e01[2]], e12);
        let a2 = angle_between([-e12[0], -e12[1], -e12[2]], e20);
        angle_sum[i0] += a0;
        angle_sum[i1] += a1;
        angle_sum[i2] += a2;

        let cot0 = (1.0 / a0.tan().max(1e-4)).clamp(-40.0, 40.0);
        let cot1 = (1.0 / a1.tan().max(1e-4)).clamp(-40.0, 40.0);
        let cot2 = (1.0 / a2.tan().max(1e-4)).clamp(-40.0, 40.0);

        for k in 0..3 {
            let d12 = p2[k] - p1[k];
            let d20 = p0[k] - p2[k];
            let d01 = p1[k] - p0[k];
            lap[i1][k] += cot0 * d12;
            lap[i2][k] -= cot0 * d12;
            lap[i2][k] += cot1 * d20;
            lap[i0][k] -= cot1 * d20;
            lap[i0][k] += cot2 * d01;
            lap[i1][k] -= cot2 * d01;
        }
    }

    let mut mean_h = vec![0.0f32; n];
    let mut gauss_k = vec![0.0f32; n];
    for i in 0..n {
        let a = v_area[i].max(1e-9);
        gauss_k[i] = ((2.0 * std::f64::consts::PI - angle_sum[i]) / a) as f32;
        let dot = lap[i][0] * normals[i][0] as f64
            + lap[i][1] * normals[i][1] as f64
            + lap[i][2] * normals[i][2] as f64;
        mean_h[i] = (-0.25 * dot / a) as f32;
    }
    (mean_h, gauss_k)
}

pub fn compute_geometric_entropy_bits(normals: &[[f32; 3]], mean_h: &[f32]) -> f64 {
    // 256-bin joint normal-octahedral (16x8 = 128) x curvature-sign/magnitude (2) -> 256 bins (max 8.0 bits)
    let mut hist = [0u64; 256];
    let n = normals.len().min(mean_h.len());
    if n == 0 {
        return 0.0;
    }
    for i in 0..n {
        let nor = normals[i];
        let az = ((nor[2].atan2(nor[0]) + PI) / (2.0 * PI)).clamp(0.0, 0.9999);
        let el = ((nor[1] * 0.5 + 0.5)).clamp(0.0, 0.9999);
        let h_norm = (0.5 + 0.5 * (mean_h[i] * 0.08).tanh()).clamp(0.0, 0.9999);
        let bx = (az * 16.0) as usize;
        let by = (el * 8.0) as usize;
        let bc = (h_norm * 2.0) as usize;
        let bin = ((by * 16 + bx) * 2 + bc).min(255);
        hist[bin] += 1;
    }
    let nf = n as f64;
    let mut ent = 0.0f64;
    for &c in &hist {
        if c > 0 {
            let p = c as f64 / nf;
            ent -= p * p.log2();
        }
    }
    ent
}

#[derive(Clone, Debug)]
pub struct TopologyAudit {
    pub vertices: usize,
    pub triangles: usize,
    pub edges: usize,
    pub watertight: bool,
    pub boundary_edges: usize,
    pub non_manifold_edges: usize,
    pub inconsistent_orientation_edges: usize,
    pub degenerate_triangles: usize,
    pub zero_nans: bool,
    pub connected_components: usize,
    pub surface_area_m2: f64,
    pub bbox_min: [f32; 3],
    pub bbox_max: [f32; 3],
    pub mean_curvature_h_p10_p90: [f32; 2],
    pub gaussian_curvature_k_p10_p90: [f32; 2],
    pub geometric_entropy_bits: f64,
}

impl TopologyAudit {
    pub fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        m.insert("vertices".into(), JsonValue::Number(self.vertices as f64));
        m.insert("triangles".into(), JsonValue::Number(self.triangles as f64));
        m.insert("edges".into(), JsonValue::Number(self.edges as f64));
        m.insert("watertight".into(), JsonValue::Bool(self.watertight));
        m.insert("boundary_edges".into(), JsonValue::Number(self.boundary_edges as f64));
        m.insert(
            "non_manifold_edges".into(),
            JsonValue::Number(self.non_manifold_edges as f64),
        );
        m.insert(
            "inconsistent_orientation_edges".into(),
            JsonValue::Number(self.inconsistent_orientation_edges as f64),
        );
        m.insert(
            "degenerate_triangles".into(),
            JsonValue::Number(self.degenerate_triangles as f64),
        );
        m.insert("zero_nans".into(), JsonValue::Bool(self.zero_nans));
        m.insert(
            "connected_components".into(),
            JsonValue::Number(self.connected_components as f64),
        );
        m.insert(
            "surface_area_m2".into(),
            JsonValue::Number((self.surface_area_m2 * 1000.0).round() / 1000.0),
        );
        m.insert(
            "bbox_min".into(),
            JsonValue::Array(
                self.bbox_min
                    .iter()
                    .map(|&v| JsonValue::Number(((v as f64) * 10000.0).round() / 10000.0))
                    .collect(),
            ),
        );
        m.insert(
            "bbox_max".into(),
            JsonValue::Array(
                self.bbox_max
                    .iter()
                    .map(|&v| JsonValue::Number(((v as f64) * 10000.0).round() / 10000.0))
                    .collect(),
            ),
        );
        m.insert(
            "mean_curvature_h_p10_p90".into(),
            JsonValue::Array(
                self.mean_curvature_h_p10_p90
                    .iter()
                    .map(|&v| JsonValue::Number(((v as f64) * 1000.0).round() / 1000.0))
                    .collect(),
            ),
        );
        m.insert(
            "gaussian_curvature_k_p10_p90".into(),
            JsonValue::Array(
                self.gaussian_curvature_k_p10_p90
                    .iter()
                    .map(|&v| JsonValue::Number(((v as f64) * 1000.0).round() / 1000.0))
                    .collect(),
            ),
        );
        m.insert(
            "geometric_entropy_bits".into(),
            JsonValue::Number((self.geometric_entropy_bits * 1000.0).round() / 1000.0),
        );
        JsonValue::Object(m)
    }
}

fn uf_find(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}

fn uf_union(parent: &mut [usize], a: usize, b: usize) {
    let ra = uf_find(parent, a);
    let rb = uf_find(parent, b);
    if ra != rb {
        parent[ra] = rb;
    }
}

fn percentile_pair(vals: &[f32]) -> [f32; 2] {
    if vals.is_empty() {
        return [0.0, 0.0];
    }
    let mut s: Vec<f32> = vals.iter().copied().filter(|v| v.is_finite()).collect();
    if s.is_empty() {
        return [0.0, 0.0];
    }
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let i10 = (s.len() * 10) / 100;
    let i90 = ((s.len() * 90) / 100).min(s.len() - 1);
    [s[i10], s[i90]]
}

pub fn audit_mesh_topology(mesh: &MeshData) -> TopologyAudit {
    let n_verts = mesh.positions.len();
    let n_tris = mesh.indices.len() / 3;
    let mut zero_nans = true;
    let mut bbox_min = [f32::INFINITY; 3];
    let mut bbox_max = [f32::NEG_INFINITY; 3];
    for (&p, &nor) in mesh.positions.iter().zip(mesh.normals.iter()) {
        for k in 0..3 {
            if !p[k].is_finite() || !nor[k].is_finite() {
                zero_nans = false;
            } else {
                bbox_min[k] = bbox_min[k].min(p[k]);
                bbox_max[k] = bbox_max[k].max(p[k]);
            }
        }
    }

    let mut undirected: HashMap<u64, u32> = HashMap::with_capacity(n_tris * 2);
    let mut directed: HashMap<u64, u32> = HashMap::with_capacity(n_tris * 3);
    let mut uf: Vec<usize> = (0..n_verts).collect();
    let mut degen_tris = 0usize;
    let mut total_area = 0.0f64;

    let nv64 = n_verts as u64;
    for tri in mesh.indices.chunks_exact(3) {
        let i0 = tri[0] as usize;
        let i1 = tri[1] as usize;
        let i2 = tri[2] as usize;
        let a = mesh.positions[i0];
        let b = mesh.positions[i1];
        let c = mesh.positions[i2];
        let e1 = v3_sub(b, a);
        let e2 = v3_sub(c, a);
        let area = 0.5 * v3_len(v3_cross(e1, e2)) as f64;
        if area < 1e-11 || !area.is_finite() {
            degen_tris += 1;
        } else {
            total_area += area;
        }

        uf_union(&mut uf, i0, i1);
        uf_union(&mut uf, i1, i2);

        for &(u, v) in &[(i0, i1), (i1, i2), (i2, i0)] {
            let lo = u.min(v) as u64;
            let hi = u.max(v) as u64;
            *undirected.entry(lo * nv64 + hi).or_insert(0) += 1;
            *directed.entry((u as u64) * nv64 + (v as u64)).or_insert(0) += 1;
        }
    }

    let mut boundary = 0usize;
    let mut non_manifold = 0usize;
    for &cnt in undirected.values() {
        if cnt == 1 {
            boundary += 1;
        } else if cnt > 2 {
            non_manifold += 1;
        }
    }
    let inconsistent = directed.values().filter(|&&c| c > 1).count();

    let mut roots: HashMap<usize, ()> = HashMap::new();
    for i in 0..n_verts {
        roots.insert(uf_find(&mut uf, i), ());
    }

    let (mean_h, gauss_k) = compute_discrete_curvature(&mesh.positions, &mesh.indices, &mesh.normals);
    let entropy = compute_geometric_entropy_bits(&mesh.normals, &mean_h);

    TopologyAudit {
        vertices: n_verts,
        triangles: n_tris,
        edges: undirected.len(),
        watertight: boundary == 0 && non_manifold == 0 && inconsistent == 0,
        boundary_edges: boundary,
        non_manifold_edges: non_manifold,
        inconsistent_orientation_edges: inconsistent,
        degenerate_triangles: degen_tris,
        zero_nans,
        connected_components: roots.len(),
        surface_area_m2: total_area,
        bbox_min,
        bbox_max,
        mean_curvature_h_p10_p90: percentile_pair(&mean_h),
        gaussian_curvature_k_p10_p90: percentile_pair(&gauss_k),
        geometric_entropy_bits: entropy,
    }
}

fn assemble_parts(parts: &[ManifoldPart]) -> (Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<[f32; 3]>, Vec<u32>, Vec<u8>) {
    let total_v: usize = parts.iter().map(|p| p.positions.len()).sum();
    let total_i: usize = parts.iter().map(|p| p.indices.len()).sum();
    let mut positions = Vec::with_capacity(total_v);
    let mut uvs = Vec::with_capacity(total_v);
    let mut tints = Vec::with_capacity(total_v);
    let mut indices = Vec::with_capacity(total_i);
    let mut regions = Vec::with_capacity(total_v);

    for part in parts {
        let base = positions.len() as u32;
        positions.extend_from_slice(&part.positions);
        uvs.extend_from_slice(&part.uvs);
        tints.extend_from_slice(&part.base_tint);
        regions.resize(positions.len(), part.region_tag);
        for &idx in &part.indices {
            indices.push(base + idx);
        }
    }
    (positions, uvs, tints, indices, regions)
}

/// Ground a vertex array so min_y == 0.0 exactly.
pub fn ground_to_y_zero(positions: &mut [[f32; 3]]) -> f32 {
    let min_y = positions
        .iter()
        .map(|p| p[1])
        .fold(f32::INFINITY, f32::min);
    if min_y.is_finite() {
        for p in positions.iter_mut() {
            p[1] -= min_y;
        }
        min_y
    } else {
        0.0
    }
}

// =========================================================================
// HERO 1: Sentinel-Bilateral-Rigged.glb (>= 90,000 tris, C_2 + Delta(x), 11 Bones, 4s Anim)
// =========================================================================

pub struct SentinelBuildResult {
    pub mesh: MeshData,
    pub audit: TopologyAudit,
    pub sub_assemblies: usize,
    pub delta_rms_mm: f64,
    pub delta_max_mm: f64,
}

// Region tags for clean anatomical joint assignment
const REG_PELVIS: u8 = 0;
const REG_SPINE: u8 = 1;
const REG_CHEST: u8 = 2;
const REG_NECK: u8 = 3;
const REG_HEAD: u8 = 4;
const REG_UPPER_ARM_L: u8 = 5;
const REG_FOREARM_L: u8 = 6;
const REG_UPPER_ARM_R: u8 = 7;
const REG_FOREARM_R: u8 = 8;
const REG_LEG_L: u8 = 9;
const REG_LEG_R: u8 = 10;

fn mirror_region(tag: u8) -> u8 {
    match tag {
        REG_UPPER_ARM_L => REG_UPPER_ARM_R,
        REG_FOREARM_L => REG_FOREARM_R,
        REG_LEG_L => REG_LEG_R,
        other => other,
    }
}

/// Bounded semi-symmetric residual field Delta(x) breaking pure C_2 mirror perfection:
/// Asymmetric battle-wear scuff troughs, subtle cast-armor micro-grain & hydraulic seam asymmetry.
#[inline]
fn sentinel_residual_delta(p: [f32; 3]) -> (f32, f32) {
    let [x, y, z] = p;
    // Asymmetric multi-frequency micro-forged alloy ripple (odd + even phase terms)
    let grain = 0.0011 * (19.0 * x + 13.0 * y - 17.0 * z).sin() * (11.0 * y + 23.0 * z).cos()
        + 0.0007 * (31.0 * x - 29.0 * z + 7.0 * y).sin();

    // Localized battle-wear diagonal slash across left pauldron (x ~ -0.37, y ~ 1.72, z ~ 0.08)
    let s1x = x + 0.36;
    let s1y = y - 1.71;
    let s1z = z - 0.06;
    let slash1_line = (s1x * 0.72 + s1y * 0.69).abs();
    let slash1_env = (-(s1x * s1x + s1y * s1y + s1z * s1z) / 0.014).exp();
    let slash1 = -0.0034 * slash1_env * (-slash1_line * slash1_line / 0.00035).exp();

    // Localized asymmetric impact dent on right chest plate (x ~ +0.14, y ~ 1.54, z ~ 0.17)
    let d2x = x - 0.14;
    let d2y = y - 1.54;
    let d2z = z - 0.17;
    let dent2 = -0.0028 * (-(d2x * d2x + d2y * d2y + d2z * d2z) / 0.0045).exp();

    // Localized asymmetric scuff ridge on left shin greave (x ~ -0.18, y ~ 0.38, z ~ 0.09)
    let d3x = x + 0.18;
    let d3y = y - 0.38;
    let d3z = z - 0.09;
    let scuff3 = -0.0022 * (-(d3x * d3x + d3y * d3y + d3z * d3z) / 0.006).exp();

    let disp = (grain + slash1 + dent2 + scuff3).clamp(-0.0045, 0.0045);
    let wear_mask = (slash1_env * 0.9 + (dent2.abs() + scuff3.abs()) * 220.0).clamp(0.0, 1.0);
    (disp, wear_mask)
}

pub fn build_sentinel_bilateral_rigged() -> SentinelBuildResult {
    let mut parts: Vec<ManifoldPart> = Vec::with_capacity(64);

    // Muted photoreal metallic palette (OKLab anti-cartoon compliant)
    let armor_gunmetal = [0.64, 0.67, 0.71];
    let armor_titanium = [0.76, 0.78, 0.80];
    let armor_bronze = [0.78, 0.66, 0.50];
    let frame_graphite = [0.42, 0.44, 0.47];
    let visor_amber = [0.82, 0.64, 0.42];

    // =========================================================================
    // A. AXIAL SYMMETRIC ASSEMBLIES (centered on X = 0)
    // =========================================================================

    // 1. Cranium & Armored Brow Dome (56 x 40 => 4,368 tris)
    parts.push(build_superellipsoid(
        56,
        40,
        [0.0, 2.02, 0.0],
        [0.118, 0.145, 0.142],
        0.72,
        0.76,
        [0.06, 0.0, 0.0],
        armor_titanium,
        REG_HEAD,
        |th, ph, mut p| {
            // Sculpted brow crest + recessed temple cheeks + sagittal crown ridge
            let ridge = 0.014 * (-((th - PI * 0.5).sin().powi(2) * 0.0 + (p[0] / 0.04).powi(2))).exp()
                * (1.0 - (ph / PI)).powf(0.8);
            let temple = -0.012 * ((p[0].abs() - 0.085).max(0.0) / 0.04).min(1.0) * (ph.sin()).powi(2);
            let flutes = 0.0025 * (8.0 * th).cos() * ph.sin();
            p[1] += ridge;
            p[0] += p[0].signum() * temple;
            p[2] += flutes;
            p
        },
    ));

    // 2. Swept Optical Visor Crest & Chin Mandible Shield (48 x 32 => 2,976 tris)
    parts.push(build_capped_sweep(
        48,
        32,
        visor_amber,
        REG_HEAD,
        |t| {
            let a = (t - 0.5) * 1.95;
            [0.112 * a.sin(), 2.015 - 0.018 * a.cos(), 0.032 + 0.112 * a.cos()]
        },
        |th, t| {
            let bevel = 1.0 - 0.25 * (2.0 * th).cos().abs();
            let taper = 0.72 + 0.28 * (t * PI).sin();
            (0.022 * taper * th.cos() * bevel, 0.030 * taper * th.sin() * bevel)
        },
    ));

    // 3. Sculpted Chin Guard / Respirator Collar (40 x 26 => 2,000 tris)
    parts.push(build_superellipsoid(
        40,
        26,
        [0.0, 1.90, 0.068],
        [0.086, 0.048, 0.082],
        0.52,
        0.65,
        [0.18, 0.0, 0.0],
        armor_gunmetal,
        REG_HEAD,
        |th, _ph, mut p| {
            let louver = 0.003 * (12.0 * th).sin();
            p[2] += louver;
            p
        },
    ));

    // 4. Articulated Cervical Spine Column + 4 Stacked Hydraulic Neck Rings (4,480 tris)
    parts.push(build_superellipsoid(
        36,
        24,
        [0.0, 1.80, -0.008],
        [0.068, 0.115, 0.072],
        0.85,
        0.55,
        [0.0, 0.0, 0.0],
        frame_graphite,
        REG_NECK,
        |th, ph, mut p| {
            let rib = 0.004 * (6.0 * ph).sin() + 0.002 * (10.0 * th).cos();
            p[0] *= 1.0 + rib * 4.0;
            p[2] *= 1.0 + rib * 4.0;
            p
        },
    ));
    for ri in 0..4 {
        let ry = 1.73 + ri as f32 * 0.042;
        let rad = 0.088 - ri as f32 * 0.005;
        parts.push(build_closed_toroidal_shell(
            32,
            16,
            if ri % 2 == 0 { armor_bronze } else { armor_gunmetal },
            REG_NECK,
            |u, v| {
                let a = u * 2.0 * PI;
                let b = v * 2.0 * PI;
                let tube = 0.013 * (1.0 + 0.14 * (4.0 * b).cos());
                let rr = rad + tube * b.cos();
                [rr * a.cos(), ry + tube * b.sin() * 0.8, rr * a.sin() - 0.008]
            },
        ));
    }

    // 5. Sculpted Armored Cuirass / Chest Shell (72 x 52 => 7,344 tris)
    parts.push(build_superellipsoid(
        72,
        52,
        [0.0, 1.54, 0.008],
        [0.258, 0.245, 0.182],
        0.56,
        0.64,
        [0.04, 0.0, 0.0],
        armor_titanium,
        REG_CHEST,
        |th, ph, mut p| {
            // V-taper heroic chest silhouette + pectoral cleft + sculpted sternum bevel
            let y_norm = (p[1] / 0.245).clamp(-1.0, 1.0);
            let taper = 0.84 + 0.24 * (y_norm * 0.5 + 0.5);
            p[0] *= taper;
            let pec_shelf = 0.022 * (-((y_norm - 0.25) / 0.42).powi(2)).exp()
                * (1.0 - (-((p[0] / 0.045).powi(2))).exp())
                * if p[2] > 0.0 { 1.0 } else { 0.3 };
            let panel_seam = -0.004 * (6.0 * ph).cos().powi(12)
                - 0.003 * (8.0 * th).cos().powi(14);
            p[2] += pec_shelf + panel_seam * p[2].signum();
            p[0] += panel_seam * p[0].signum() * 0.6;
            p
        },
    ));

    // 6. Sternal Reactor Bezel Ring + Inner Recessed Optical Core (2,560 tris)
    parts.push(build_closed_toroidal_shell(
        48,
        20,
        armor_bronze,
        REG_CHEST,
        |u, v| {
            let a = u * 2.0 * PI;
            let b = v * 2.0 * PI;
            let r_maj = 0.068;
            let r_min = 0.016 * (1.0 + 0.15 * (6.0 * a).cos());
            let rr = r_maj + r_min * b.cos();
            [rr * a.cos(), 1.56 + rr * a.sin(), 0.184 + r_min * b.sin()]
        },
    ));
    parts.push(build_superellipsoid(
        32,
        20,
        [0.0, 1.56, 0.172],
        [0.052, 0.052, 0.028],
        0.9,
        0.8,
        [0.0, 0.0, 0.0],
        visor_amber,
        REG_CHEST,
        |th, ph, mut p| {
            p[2] += 0.003 * (10.0 * th).cos() * ph.sin();
            p
        },
    ));

    // 7. Dorsal Spine Exoskeleton Fin & Twin Cooling Thrusters (4,800 tris)
    parts.push(build_capped_sweep(
        32,
        44,
        armor_gunmetal,
        REG_CHEST,
        |t| {
            let y = 1.18 + t * 0.62;
            let z = -0.175 - 0.055 * (t * PI).sin();
            [0.0, y, z]
        },
        |th, t| {
            let w = 0.056 * (0.65 + 0.45 * (t * PI).sin());
            let d = 0.044 * (0.8 + 0.35 * (t * 2.0 * PI).cos().abs());
            let flute = 1.0 + 0.12 * (6.0 * th).cos();
            (w * spow(th.cos(), 0.55) * flute, d * spow(th.sin(), 0.55) * flute)
        },
    ));

    // 8. 5 Sculpted Ribbed Abdominal Armor Plates (5 x 1,152 = 5,760 tris)
    for ri in 0..5 {
        let t = ri as f32 / 4.0;
        let ry = 1.14 + t * 0.24;
        let rx = 0.168 + t * 0.042;
        let rz = 0.132 + t * 0.024;
        parts.push(build_superellipsoid(
            36,
            17,
            [0.0, ry, 0.004],
            [rx, 0.032, rz],
            0.50,
            0.58,
            [0.08, 0.0, 0.0],
            if ri % 2 == 0 { armor_gunmetal } else { frame_graphite },
            REG_SPINE,
            |th, _ph, mut p| {
                // Ribbed biomechanical chevron curve downward in front
                p[1] -= 0.016 * (p[2] / rz.max(0.01)).max(0.0) * (1.0 - (p[0] / rx).powi(2)).max(0.0);
                p[0] *= 1.0 + 0.018 * (8.0 * th).cos();
                p
            },
        ));
    }

    // 9. Sculpted Pelvic Armor Belt, Codpiece & Hip Actuator Gimbal (5,920 tris)
    parts.push(build_superellipsoid(
        52,
        36,
        [0.0, 1.02, 0.004],
        [0.212, 0.118, 0.156],
        0.52,
        0.56,
        [0.0, 0.0, 0.0],
        armor_titanium,
        REG_PELVIS,
        |th, ph, mut p| {
            // T-shaped codpiece taper toward bottom center
            if p[1] < -0.02 {
                let f = ((-p[1] - 0.02) / 0.10).clamp(0.0, 1.0);
                p[0] *= 1.0 - 0.42 * f;
                p[2] += 0.022 * f * (p[2] / 0.156).max(0.0);
            }
            p[0] *= 1.0 + 0.015 * (10.0 * th).cos() * ph.sin();
            p
        },
    ));
    parts.push(build_closed_toroidal_shell(
        40,
        16,
        armor_bronze,
        REG_PELVIS,
        |u, v| {
            let a = u * 2.0 * PI;
            let b = v * 2.0 * PI;
            let rr = 0.205 + 0.016 * b.cos();
            [rr * a.cos() * 1.06, 1.095 + 0.016 * b.sin(), rr * a.sin() * 0.78]
        },
    ));

    // =========================================================================
    // B. BILATERAL C_2 LEFT-SIDE ASSEMBLIES (mirrored to +X with winding flip!)
    // =========================================================================
    let mut left_parts: Vec<ManifoldPart> = Vec::with_capacity(24);

    // 10. Multi-Layered Chamfered Pauldron Mantle (Outer + Sub-Plate + Trim Rib)
    left_parts.push(build_superellipsoid(
        52,
        36,
        [-0.365, 1.695, -0.005],
        [0.148, 0.132, 0.152],
        0.54,
        0.58,
        [0.06, 0.08, 0.26],
        armor_titanium,
        REG_UPPER_ARM_L,
        |th, ph, mut p| {
            // Swept wing flare outward & scalloped lower edge
            let flare = 0.028 * (-p[0] / 0.148).max(0.0).powf(1.4);
            p[1] += flare;
            p[0] -= flare * 0.4;
            let ridges = 0.005 * (6.0 * ph).sin() + 0.003 * (12.0 * th).cos();
            p[2] += ridges;
            p
        },
    ));
    left_parts.push(build_superellipsoid(
        36,
        24,
        [-0.345, 1.605, 0.0],
        [0.116, 0.072, 0.122],
        0.58,
        0.60,
        [0.0, 0.0, 0.18],
        armor_bronze,
        REG_UPPER_ARM_L,
        |th, _ph, mut p| {
            p[0] *= 1.0 + 0.02 * (8.0 * th).cos();
            p
        },
    ));
    // Dorsal Collar Guard Wing + Reactor Vent
    left_parts.push(build_superellipsoid(
        32,
        22,
        [-0.145, 1.68, -0.175],
        [0.068, 0.112, 0.066],
        0.48,
        0.54,
        [-0.22, -0.18, 0.15],
        armor_gunmetal,
        REG_CHEST,
        |th, ph, mut p| {
            p[2] += 0.004 * (8.0 * ph).sin() * th.cos();
            p
        },
    ));

    // 11. Multi-Ring Articulated Shoulder Ball-Socket & Piston Rings
    for ri in 0..2 {
        let off = ri as f32 * 0.032;
        left_parts.push(build_closed_toroidal_shell(
            32,
            16,
            if ri == 0 { frame_graphite } else { armor_bronze },
            REG_UPPER_ARM_L,
            |u, v| {
                let a = u * 2.0 * PI;
                let b = v * 2.0 * PI;
                let r_maj = 0.076 - ri as f32 * 0.008;
                let r_min = 0.015;
                let rr = r_maj + r_min * b.cos();
                let local = [r_min * b.sin(), rr * a.cos(), rr * a.sin()];
                let tilted = rot_z(local, 0.25);
                v3_add(tilted, [-0.295 - off, 1.62 - off * 0.5, 0.0])
            },
        ));
    }

    // 12. Sculpted Upper Arm / Bicep Armor + Dual-Ring Elbow Articulation Drum
    left_parts.push(build_capped_sweep(
        40,
        34,
        armor_gunmetal,
        REG_UPPER_ARM_L,
        |t| [-0.365 - 0.115 * t, 1.61 - 0.295 * t, 0.012 * t],
        |th, t| {
            let bulge = 1.0 + 0.18 * (t * PI).sin();
            let bevel = 1.0 + 0.06 * (4.0 * th).cos();
            (0.064 * bulge * spow(th.cos(), 0.68) * bevel, 0.070 * bulge * spow(th.sin(), 0.68) * bevel)
        },
    ));
    for ei in 0..2 {
        left_parts.push(build_closed_toroidal_shell(
            32,
            16,
            if ei == 0 { armor_bronze } else { frame_graphite },
            REG_FOREARM_L,
            |u, v| {
                let a = u * 2.0 * PI;
                let b = v * 2.0 * PI;
                let r_maj = 0.056 + ei as f32 * 0.011;
                let r_min = 0.013;
                let rr = r_maj + r_min * b.cos();
                [-0.485 + r_min * b.sin() * 1.4, 1.315 + rr * a.cos(), 0.014 + rr * a.sin()]
            },
        ));
    }

    // 13. Beveled Forearm Gauntlet + Wrist Cuff + Articulated Hand/Fist Assembly
    left_parts.push(build_capped_sweep(
        44,
        38,
        armor_titanium,
        REG_FOREARM_L,
        |t| [-0.49 - 0.085 * t, 1.30 - 0.32 * t, 0.015 + 0.065 * t],
        |th, t| {
            // Armored vambrace fin along outer edge
            let taper = 1.05 - 0.24 * t;
            let fin = 0.014 * (-((th - PI).abs() / 0.45).powi(2)).exp();
            (
                (0.066 * taper + fin) * spow(th.cos(), 0.56),
                0.068 * taper * spow(th.sin(), 0.58),
            )
        },
    ));
    // Sculpted Armored Gauntlet Fist + Thumb Guard
    left_parts.push(build_superellipsoid(
        36,
        24,
        [-0.582, 0.935, 0.088],
        [0.052, 0.068, 0.058],
        0.52,
        0.58,
        [0.12, 0.15, -0.14],
        armor_gunmetal,
        REG_FOREARM_L,
        |th, ph, mut p| {
            // Articulated knuckle ridge grooves
            p[1] += 0.004 * (8.0 * ph).sin() * th.cos();
            p
        },
    ));

    // 14. Sculpted Armored Thigh Greave + Hip Joint Ring
    left_parts.push(build_capped_sweep(
        48,
        40,
        armor_titanium,
        REG_LEG_L,
        |t| [-0.168 - 0.032 * t, 0.955 - 0.44 * t, 0.015 * (t * PI).sin()],
        |th, t| {
            let quad = 1.08 - 0.20 * t + 0.14 * (t * PI).sin();
            let seam = 1.0 + 0.045 * (6.0 * th).cos();
            (
                0.098 * quad * spow(th.cos(), 0.62) * seam,
                0.112 * quad * spow(th.sin(), 0.62) * seam,
            )
        },
    ));

    // 15. Articulated Dual-Ring Knee Hinge & Sculpted Patella Shield
    left_parts.push(build_superellipsoid(
        36,
        26,
        [-0.202, 0.515, 0.062],
        [0.072, 0.088, 0.074],
        0.48,
        0.52,
        [0.10, 0.0, 0.0],
        armor_bronze,
        REG_LEG_L,
        |th, ph, mut p| {
            p[2] += 0.008 * (1.0 - (p[0] / 0.072).powi(2)).max(0.0) * ph.sin();
            p[0] += 0.003 * (8.0 * th).cos();
            p
        },
    ));
    left_parts.push(build_closed_toroidal_shell(
        32,
        16,
        frame_graphite,
        REG_LEG_L,
        |u, v| {
            let a = u * 2.0 * PI;
            let b = v * 2.0 * PI;
            let rr = 0.064 + 0.015 * b.cos();
            [-0.202 + 0.018 * b.sin(), 0.515 + rr * a.cos(), -0.008 + rr * a.sin()]
        },
    ));

    // 16. Tapered Shin Greave & Calf Thruster Housing
    left_parts.push(build_capped_sweep(
        48,
        40,
        armor_gunmetal,
        REG_LEG_L,
        |t| [-0.202 - 0.014 * t, 0.495 - 0.39 * t, -0.012 + 0.022 * t],
        |th, t| {
            let shin = 0.96 - 0.22 * t + 0.14 * ((1.0 - t) * PI).sin();
            let crest = 0.014 * (-((th - PI * 0.5).abs() / 0.42).powi(2)).exp();
            (
                0.082 * shin * spow(th.cos(), 0.56),
                (0.094 * shin + crest) * spow(th.sin(), 0.56),
            )
        },
    ));

    // 17. Mechanical Armored Boots (Ankle Collar + Sculpted Toe Armor + Heel Stabilizer Spur)
    left_parts.push(build_closed_toroidal_shell(
        32,
        16,
        armor_bronze,
        REG_LEG_L,
        |u, v| {
            let a = u * 2.0 * PI;
            let b = v * 2.0 * PI;
            let rr = 0.068 + 0.014 * b.cos();
            [-0.216 + rr * a.cos(), 0.115 + 0.016 * b.sin(), 0.012 + rr * a.sin()]
        },
    ));
    left_parts.push(build_superellipsoid(
        44,
        28,
        [-0.218, 0.056, 0.062],
        [0.088, 0.058, 0.148],
        0.46,
        0.48,
        [0.0, 0.08, 0.0],
        armor_titanium,
        REG_LEG_L,
        |th, _ph, mut p| {
            // Flat grounded sole profile + armored toe bevel + tread channels
            if p[1] < -0.022 {
                p[1] = -0.052 + 0.004 * (14.0 * p[2]).sin();
            }
            p[0] *= 1.0 + 0.025 * (8.0 * th).cos();
            p
        },
    ));
    left_parts.push(build_superellipsoid(
        28,
        20,
        [-0.218, 0.054, -0.072],
        [0.064, 0.052, 0.062],
        0.48,
        0.50,
        [0.0, 0.08, 0.0],
        frame_graphite,
        REG_LEG_L,
        |_th, _ph, mut p| {
            if p[1] < -0.022 {
                p[1] = -0.050;
            }
            p
        },
    ));

    // Mirror every left-side assembly with exact winding flip to +X!
    for lp in left_parts {
        let rp = lp.mirror_x(mirror_region(lp.region_tag));
        parts.push(lp);
        parts.push(rp);
    }

    let sub_assemblies = parts.len();
    let (mut positions, uvs, tints, indices, regions) = assemble_parts(&parts);
    ground_to_y_zero(&mut positions);

    // Compute initial smooth normals on exact C_2 mirror mesh, then apply bounded semi-symmetric Delta(x)!
    let base_normals = compute_smooth_normals(&positions, &indices);
    let mut sum_sq = 0.0f64;
    let mut max_abs = 0.0f64;
    let mut wear_masks = vec![0.0f32; positions.len()];
    for i in 0..positions.len() {
        let (disp, wear) = sentinel_residual_delta(positions[i]);
        // Keep bottom boot soles strictly grounded (>= 0.0)
        let ground_fade = (positions[i][1] / 0.04).clamp(0.0, 1.0);
        let d = disp * ground_fade;
        let n = base_normals[i];
        positions[i][0] += n[0] * d;
        positions[i][1] += n[1] * d;
        positions[i][2] += n[2] * d;
        wear_masks[i] = wear;
        sum_sq += (d as f64) * (d as f64);
        max_abs = max_abs.max((d as f64).abs());
    }
    ground_to_y_zero(&mut positions);

    let delta_rms_mm = (sum_sq / positions.len().max(1) as f64).sqrt() * 1000.0;
    let delta_max_mm = max_abs * 1000.0;

    // Recompute welded smooth normals & discrete curvature AFTER Delta(x) modulation!
    let normals = compute_smooth_normals(&positions, &indices);
    let (mean_h, _gauss_k) = compute_discrete_curvature(&positions, &indices, &normals);

    // Synthesize photorealistic AO + Curvature + Asymmetric Patina COLOR_0 attributes
    let mut colors = Vec::with_capacity(positions.len());
    for i in 0..positions.len() {
        let p = positions[i];
        let n = normals[i];
        let tint = tints[i];
        let h_sig = (mean_h[i] * 0.045).tanh(); // [-1, 1]: +1 convex crest, -1 concave crevice
        let sky_ao = (0.58 + 0.24 * (n[1] * 0.5 + 0.5) + 0.18 * (p[1] / 2.2).clamp(0.0, 1.0))
            .clamp(0.38, 1.0);
        let cavity_dark = (1.0 + 0.14 * h_sig).clamp(0.76, 1.14);
        // Battle-wear metallic sheen reveals brighter bare titanium edge on scuffs
        let wear = wear_masks[i];
        let r = (tint[0] * sky_ao * cavity_dark * (1.0 - 0.18 * wear) + 0.16 * wear).clamp(0.18, 0.96);
        let g = (tint[1] * sky_ao * cavity_dark * (1.0 - 0.18 * wear) + 0.14 * wear).clamp(0.18, 0.96);
        let b = (tint[2] * sky_ao * cavity_dark * (1.0 - 0.22 * wear) + 0.11 * wear).clamp(0.18, 0.96);
        let a = (0.5 + 0.5 * h_sig).clamp(0.0, 1.0);
        colors.push([r, g, b, a]);
    }

    // =========================================================================
    // C. 11-BONE SKELETAL RIG + SMOOTH NORMALIZED WEIGHTS + 4s LOOP ANIMATION
    // =========================================================================
    let bones = vec![
        BoneDef { name: "Pelvis".into(),     parent: None,    world_pos: [0.0,   1.02,  0.0] }, // 0
        BoneDef { name: "Spine".into(),      parent: Some(0), world_pos: [0.0,   1.26,  0.0] }, // 1
        BoneDef { name: "Chest".into(),      parent: Some(1), world_pos: [0.0,   1.54,  0.0] }, // 2
        BoneDef { name: "Neck".into(),       parent: Some(2), world_pos: [0.0,   1.79,  0.0] }, // 3
        BoneDef { name: "Head".into(),       parent: Some(3), world_pos: [0.0,   1.96,  0.0] }, // 4
        BoneDef { name: "UpperArm_L".into(), parent: Some(2), world_pos: [-0.36, 1.64,  0.0] }, // 5
        BoneDef { name: "Forearm_L".into(),  parent: Some(5), world_pos: [-0.49, 1.31,  0.015] }, // 6
        BoneDef { name: "UpperArm_R".into(), parent: Some(2), world_pos: [0.36,  1.64,  0.0] }, // 7
        BoneDef { name: "Forearm_R".into(),  parent: Some(7), world_pos: [0.49,  1.31,  0.015] }, // 8
        BoneDef { name: "Leg_L".into(),      parent: Some(0), world_pos: [-0.18, 0.94,  0.0] }, // 9
        BoneDef { name: "Leg_R".into(),      parent: Some(0), world_pos: [0.18,  0.94,  0.0] }, // 10
    ];

    // Assign smooth anatomically-coupled weights per vertex (strictly sum == 1.0!)
    let mut joints = Vec::with_capacity(positions.len());
    let mut weights = Vec::with_capacity(positions.len());
    let smoothstep = |e0: f32, e1: f32, x: f32| -> f32 {
        let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };

    for i in 0..positions.len() {
        let p = positions[i];
        let tag = regions[i];
        let (j4, mut w4): ([u16; 4], [f32; 4]) = match tag {
            REG_PELVIS => {
                let b_spine = 0.25 * smoothstep(1.06, 1.18, p[1]);
                ([0, 1, 0, 0], [1.0 - b_spine, b_spine, 0.0, 0.0])
            }
            REG_SPINE => {
                let t = smoothstep(1.10, 1.44, p[1]);
                let w_pelvis = (1.0 - t) * 0.45;
                let w_chest = t * 0.45;
                let w_spine = 1.0 - w_pelvis - w_chest;
                ([1, 0, 2, 0], [w_spine, w_pelvis, w_chest, 0.0])
            }
            REG_CHEST => {
                let w_spine = 0.20 * (1.0 - smoothstep(1.34, 1.54, p[1]));
                let w_neck = 0.14 * smoothstep(1.70, 1.82, p[1]);
                ([2, 1, 3, 0], [1.0 - w_spine - w_neck, w_spine, w_neck, 0.0])
            }
            REG_NECK => {
                let t = smoothstep(1.72, 1.90, p[1]);
                let w_chest = (1.0 - t) * 0.35;
                let w_head = t * 0.35;
                ([3, 2, 4, 0], [1.0 - w_chest - w_head, w_chest, w_head, 0.0])
            }
            REG_HEAD => {
                let w_neck = 0.12 * (1.0 - smoothstep(1.88, 1.98, p[1]));
                ([4, 3, 0, 0], [1.0 - w_neck, w_neck, 0.0, 0.0])
            }
            REG_UPPER_ARM_L => {
                let w_chest = 0.28 * (1.0 - smoothstep(0.28, 0.40, -p[0]));
                let w_fore = 0.22 * (1.0 - smoothstep(1.28, 1.42, p[1]));
                ([5, 2, 6, 0], [1.0 - w_chest - w_fore, w_chest, w_fore, 0.0])
            }
            REG_FOREARM_L => {
                let w_up = 0.32 * smoothstep(1.22, 1.36, p[1]);
                ([6, 5, 0, 0], [1.0 - w_up, w_up, 0.0, 0.0])
            }
            REG_UPPER_ARM_R => {
                let w_chest = 0.28 * (1.0 - smoothstep(0.28, 0.40, p[0]));
                let w_fore = 0.22 * (1.0 - smoothstep(1.28, 1.42, p[1]));
                ([7, 2, 8, 0], [1.0 - w_chest - w_fore, w_chest, w_fore, 0.0])
            }
            REG_FOREARM_R => {
                let w_up = 0.32 * smoothstep(1.22, 1.36, p[1]);
                ([8, 7, 0, 0], [1.0 - w_up, w_up, 0.0, 0.0])
            }
            REG_LEG_L => {
                let w_pelvis = 0.26 * smoothstep(0.84, 0.98, p[1]);
                ([9, 0, 0, 0], [1.0 - w_pelvis, w_pelvis, 0.0, 0.0])
            }
            _ => {
                let w_pelvis = 0.26 * smoothstep(0.84, 0.98, p[1]);
                ([10, 0, 0, 0], [1.0 - w_pelvis, w_pelvis, 0.0, 0.0])
            }
        };
        // Strict non-negative normalization to sum == 1.0
        for w in &mut w4 {
            *w = w.max(0.0);
        }
        let s: f32 = w4.iter().sum();
        if s > 1e-8 {
            for w in &mut w4 {
                *w /= s;
            }
        } else {
            w4 = [1.0, 0.0, 0.0, 0.0];
        }
        joints.push(j4);
        weights.push(w4);
    }

    // 4-second periodic looping animation: "Sentinel_Inspect_Breathing_Turn" (33 keyframes, 0.0..=4.0s)
    const N_KEYS: usize = 33;
    const DURATION: f32 = 4.0;
    let mut times = Vec::with_capacity(N_KEYS);
    let mut pelvis_pos = Vec::with_capacity(N_KEYS);
    let mut pelvis_rot = Vec::with_capacity(N_KEYS);
    let mut spine_rot = Vec::with_capacity(N_KEYS);
    let mut chest_rot = Vec::with_capacity(N_KEYS);
    let mut neck_rot = Vec::with_capacity(N_KEYS);
    let mut head_rot = Vec::with_capacity(N_KEYS);
    let mut uarm_l_rot = Vec::with_capacity(N_KEYS);
    let mut farm_l_rot = Vec::with_capacity(N_KEYS);
    let mut uarm_r_rot = Vec::with_capacity(N_KEYS);
    let mut farm_r_rot = Vec::with_capacity(N_KEYS);
    let mut leg_l_rot = Vec::with_capacity(N_KEYS);
    let mut leg_r_rot = Vec::with_capacity(N_KEYS);

    for k in 0..N_KEYS {
        let t = DURATION * (k as f32) / ((N_KEYS - 1) as f32);
        let ph = 2.0 * PI * (t / DURATION); // 0 -> 2*pi exact periodic loop
        let breath = (2.0 * ph).sin(); // 2 breath cycles per 4s loop
        let sway = ph.sin();
        let sway_c = ph.cos() - 1.0;

        times.push(t);
        // Pelvis subtle breathing heave + inspection yaw
        pelvis_pos.push([0.0, 1.02 + 0.012 * breath, 0.005 * sway_c]);
        pelvis_rot.push(quat_from_euler_xyz(0.015 * breath, 0.24 * sway, 0.012 * sway));
        // Spine counter-balance + thoracic expansion
        spine_rot.push(quat_from_euler_xyz(-0.025 * breath, 0.14 * sway, -0.010 * sway));
        // Chest heroic breathing pitch + subtle scan turn
        chest_rot.push(quat_from_euler_xyz(0.042 * breath, 0.16 * sway, 0.008 * sway));
        // Neck & Head alert tactical horizon scan
        neck_rot.push(quat_from_euler_xyz(-0.022 * breath, 0.18 * sway, 0.0));
        head_rot.push(quat_from_euler_xyz(
            0.035 * (ph + 0.4).sin(),
            0.28 * (ph + 0.35).sin() - 0.28 * 0.35f32.sin(),
            0.025 * sway,
        ));
        // Arms ready-guard sway (slightly asymmetric phase)
        uarm_l_rot.push(quat_from_euler_xyz(0.06 * sway, 0.03 * breath, 0.055 * breath));
        farm_l_rot.push(quat_from_euler_xyz(-0.14 - 0.05 * breath, 0.0, 0.04 * sway));
        uarm_r_rot.push(quat_from_euler_xyz(-0.05 * sway, -0.03 * breath, -0.055 * breath));
        farm_r_rot.push(quat_from_euler_xyz(-0.12 + 0.05 * breath, 0.0, -0.04 * sway));
        // Legs subtle compensating stance shift
        leg_l_rot.push(quat_from_euler_xyz(-0.022 * breath, -0.06 * sway, 0.0));
        leg_r_rot.push(quat_from_euler_xyz(-0.022 * breath, -0.06 * sway, 0.0));
    }

    let anim = AnimationClip {
        name: "Sentinel_Inspect_Breathing_Turn".into(),
        times,
        tracks: vec![
            AnimTrack { bone_index: 0,  output: AnimOutput::Translation(pelvis_pos) },
            AnimTrack { bone_index: 0,  output: AnimOutput::Rotation(pelvis_rot) },
            AnimTrack { bone_index: 1,  output: AnimOutput::Rotation(spine_rot) },
            AnimTrack { bone_index: 2,  output: AnimOutput::Rotation(chest_rot) },
            AnimTrack { bone_index: 3,  output: AnimOutput::Rotation(neck_rot) },
            AnimTrack { bone_index: 4,  output: AnimOutput::Rotation(head_rot) },
            AnimTrack { bone_index: 5,  output: AnimOutput::Rotation(uarm_l_rot) },
            AnimTrack { bone_index: 6,  output: AnimOutput::Rotation(farm_l_rot) },
            AnimTrack { bone_index: 7,  output: AnimOutput::Rotation(uarm_r_rot) },
            AnimTrack { bone_index: 8,  output: AnimOutput::Rotation(farm_r_rot) },
            AnimTrack { bone_index: 9,  output: AnimOutput::Rotation(leg_l_rot) },
            AnimTrack { bone_index: 10, output: AnimOutput::Rotation(leg_r_rot) },
        ],
    };

    let mesh = MeshData {
        name: "Sentinel_Bilateral_Rigged".into(),
        positions,
        normals,
        uvs,
        colors,
        indices,
        material: PbrMaterialSpec {
            name: "Sentinel_BrushedTitanium_PBR".into(),
            base_color: [0.90, 0.91, 0.93, 1.0],
            metallic: 0.84,
            roughness: 0.28,
            emissive: [0.0, 0.0, 0.0],
            double_sided: false,
        },
        skin: Some(SkinRig {
            name: "Sentinel_11Bone_Skeleton".into(),
            bones,
            joints,
            weights,
            animations: vec![anim],
        }),
    };

    let audit = audit_mesh_topology(&mesh);
    SentinelBuildResult {
        mesh,
        audit,
        sub_assemblies,
        delta_rms_mm,
        delta_max_mm,
    }
}

// =========================================================================
// HERO 2: Dihedral-SVDAG-Sanctuary.glb (>= 115,000 tris, D_8 Dihedral Cathedral)
// =========================================================================

pub struct SanctuaryBuildResult {
    pub mesh: MeshData,
    pub audit: TopologyAudit,
    pub sub_assemblies: usize,
}

/// Evaluate a smooth 2D closed architectural profile loop (r, y) for toroidal revolution!
fn sample_polyline_closed(pts: &[(f32, f32)], u: f32) -> (f32, f32) {
    let n = pts.len();
    let f = (u.rem_euclid(1.0)) * n as f32;
    let i0 = (f.floor() as usize) % n;
    let i1 = (i0 + 1) % n;
    let t = f - f.floor();
    let a = pts[i0];
    let b = pts[i1];
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

pub fn build_dihedral_svdag_sanctuary() -> SanctuaryBuildResult {
    let mut parts: Vec<ManifoldPart> = Vec::with_capacity(64);

    let marble_ivory = [0.80, 0.78, 0.74];
    let travertine_warm = [0.74, 0.70, 0.65];
    let concrete_slate = [0.56, 0.58, 0.60];
    let bronze_aged = [0.74, 0.60, 0.42];

    // 1. Tiered Beveled Marble Plinth (3 stepped octagonal-modulated beveled terraces, ~15,600 tris)
    for tier in 0..3usize {
        let r_base = 2.68 - tier as f32 * 0.30;
        let y0 = tier as f32 * 0.16;
        let h = 0.175;
        let tint = if tier == 1 { travertine_warm } else { marble_ivory };
        parts.push(build_closed_parametric_shell(
            96,
            28,
            tint,
            0,
            |u, v| {
                let th = u * 2.0 * PI;
                // D_8 octagonal dihedral corner accent + crisp drainage grooves
                let d8 = 1.0 + 0.048 * (8.0 * th).cos() + 0.008 * (16.0 * th).cos();
                // Profile from bottom center (v=0) -> beveled outer riser -> carved top molding -> top center (v=1)
                let (rad_f, y_f) = if v < 0.22 {
                    let s = v / 0.22;
                    (s * 0.96, 0.0)
                } else if v < 0.30 {
                    let s = (v - 0.22) / 0.08;
                    let ang = s * PI * 0.5;
                    (0.96 + 0.04 * ang.sin(), 0.12 * (1.0 - ang.cos()))
                } else if v < 0.68 {
                    let s = (v - 0.30) / 0.38;
                    let groove = -0.012 * (s * 3.0 * PI).sin().powi(2);
                    (1.0 + groove - 0.025 * s, 0.12 + 0.74 * s)
                } else if v < 0.78 {
                    let s = (v - 0.68) / 0.10;
                    let ang = s * PI * 0.5;
                    (0.975 - 0.045 * (1.0 - ang.cos()), 0.86 + 0.14 * ang.sin())
                } else {
                    let s = (v - 0.78) / 0.22;
                    (0.93 * (1.0 - s), 1.0)
                };
                let r = r_base * rad_f * d8;
                [r * th.cos(), y0 + y_f * h, r * th.sin()]
            },
        ));
    }

    // 2. Acoustic Wave-Fluted Inner Drum (Hollow thickened closed toroidal shell, 128 x 96 = 24,576 tris)
    let drum_profile: Vec<(f32, f32)> = vec![
        (1.42, 0.44), (1.46, 0.42), (1.68, 0.42), (1.72, 0.46), // beveled base plinth
        (1.72, 0.72), (1.69, 0.82), (1.69, 1.98), (1.74, 2.08), // outer fluted wall + cornice
        (1.76, 2.22), (1.70, 2.28), (1.48, 2.28), (1.42, 2.22), // stepped crown lip
        (1.42, 2.02), (1.45, 1.92), (1.45, 0.78), (1.42, 0.66), // inner acoustic wave wall
    ];
    parts.push(build_closed_toroidal_shell(
        96,
        128,
        concrete_slate,
        0,
        |u, v| {
            let th = v * 2.0 * PI;
            let (mut r, mut y) = sample_polyline_closed(&drum_profile, u);
            // Acoustic 64-flute sinusoidal wave modulation along both walls, damped at top/bottom caps
            let h_env = ((y - 0.48) / 0.25).clamp(0.0, 1.0) * ((2.22 - y) / 0.25).clamp(0.0, 1.0);
            let wave = 0.032 * (32.0 * th + 2.5 * (y * 2.4).sin()).cos()
                + 0.016 * (8.0 * th).cos();
            let dir = if r > 1.57 { 1.0 } else { -1.0 };
            r += dir * wave * h_env;
            // Subtle D_8 arched cornice swell
            y += 0.035 * (8.0 * th).cos() * ((y - 1.95) / 0.35).clamp(0.0, 1.0);
            [r * th.cos(), y, r * th.sin()]
        },
    ));

    // 3. Vaulted Oculus Dome Shell (Double-walled thickened ogival dome with circular oculus, 96 x 128 = 24,576 tris)
    // Closed meridional cross-section loop from base ring -> outer ogival curve -> oculus lip -> inner coffered curve
    let mut dome_loop: Vec<(f32, f32)> = Vec::with_capacity(44);
    for i in 0..=16 {
        let t = i as f32 / 16.0;
        let a = t * 1.18; // stops cleanly at oculus radius ~ 0.56
        let r = 1.92 * a.cos().powf(0.88);
        let y = 2.16 + 1.88 * a.sin().powf(0.92);
        dome_loop.push((r.max(0.54), y));
    }
    // Beveled oculus lip
    dome_loop.push((0.50, 3.86));
    dome_loop.push((0.46, 3.80));
    // Inner coffered vault curve descending back to drum crown
    for i in (0..=16).rev() {
        let t = i as f32 / 16.0;
        let a = t * 1.18;
        let r = 1.66 * a.cos().powf(0.88);
        let y = 2.14 + 1.68 * a.sin().powf(0.92);
        dome_loop.push((r.max(0.46), y));
    }
    dome_loop.push((1.78, 2.10));

    parts.push(build_closed_toroidal_shell(
        96,
        128,
        travertine_warm,
        0,
        |u, v| {
            let th = v * 2.0 * PI;
            let (mut r, mut y) = sample_polyline_closed(&dome_loop, u);
            // Coffered octagonal ribs + acoustic rings across dome shell
            let height_t = ((y - 2.15) / 1.72).clamp(0.0, 1.0);
            let coffer = 0.024 * (8.0 * th).cos() * (height_t * PI).sin()
                + 0.014 * (24.0 * th).cos() * (height_t * 4.0 * PI).sin().abs();
            r += coffer;
            y += 0.012 * (8.0 * th).cos() * (1.0 - height_t);
            [r * th.cos(), y, r * th.sin()]
        },
    ));

    // 4. Oculus Compression Ring + 8 Spire Lantern Finials
    parts.push(build_closed_toroidal_shell(
        64,
        28,
        bronze_aged,
        0,
        |u, v| {
            let a = u * 2.0 * PI;
            let b = v * 2.0 * PI;
            let r_maj = 0.56 + 0.018 * (8.0 * a).cos();
            let r_min = 0.095 * (1.0 + 0.14 * (4.0 * b).cos());
            let rr = r_maj + r_min * b.cos();
            [rr * a.cos(), 3.90 + r_min * b.sin() * 1.15, rr * a.sin()]
        },
    ));

    // 5. D_8 Symmetric Recessed Beveled Wall Piers (8 sectors x 2,944 tris = 23,552 tris)
    // Plus 8 Flying Buttress Struts (8 x 1,408 = 11,264 tris)
    let base_pier = build_capped_sweep(
        32,
        46,
        marble_ivory,
        0,
        |t| [2.04 - 0.18 * t * t, 0.38 + t * 2.08, 0.0],
        |th, t| {
            // Chamfered architectural pier with recessed vertical niche flutes & stepped capital
            let cap_flare = 1.0 + 0.24 * ((t - 0.88).max(0.0) / 0.12).powi(2)
                + 0.22 * ((0.14 - t).max(0.0) / 0.14).powi(2);
            let recess = 1.0 - 0.16 * (4.0 * th).cos().powi(6) * (t * PI).sin();
            let wx = 0.24 * cap_flare * spow(th.cos(), 0.44) * recess;
            let wz = 0.17 * cap_flare * spow(th.sin(), 0.44) * recess;
            (wx, wz)
        },
    );

    let base_buttress = build_capped_sweep(
        24,
        30,
        concrete_slate,
        0,
        |t| {
            let r = 2.48 - 0.62 * t;
            let y = 0.42 + 1.88 * t.powf(0.76) + 0.18 * (t * PI).sin();
            [r, y, 0.0]
        },
        |th, t| {
            let s = 1.05 - 0.25 * t;
            let fl = 1.0 + 0.10 * (4.0 * th).cos();
            (0.095 * s * spow(th.cos(), 0.48) * fl, 0.072 * s * spow(th.sin(), 0.48) * fl)
        },
    );

    // 6. 16 Combinatorial Swept Structural Vault Ribs (8 primary dihedral + 8 lierne diagonal arches)
    // Primary rib: 28 x 44 => 2,408 tris x 8 = 19,264 tris
    let primary_rib = build_capped_sweep(
        28,
        44,
        marble_ivory,
        0,
        |t| {
            let a = t * 1.18;
            let r = 2.02 * a.cos().powf(0.84) + 0.06 * (t * PI).sin();
            let y = 2.12 + 1.82 * a.sin().powf(0.90);
            [r.max(0.55), y, 0.0]
        },
        |th, t| {
            // Fluted Gothic-brutalist I-beam rib section tapering toward oculus crown
            let taper = 1.05 - 0.36 * t;
            let ibeam = 1.0 + 0.22 * (2.0 * th).cos() + 0.08 * (6.0 * th).cos();
            (0.082 * taper * spow(th.cos(), 0.52) * ibeam, 0.068 * taper * spow(th.sin(), 0.52) * ibeam)
        },
    );

    // Secondary diagonal lierne rib curving across sector angle (pi/8) (24 x 36 => 1,680 tris x 8 = 13,440 tris)
    let lierne_rib = build_capped_sweep(
        24,
        36,
        bronze_aged,
        0,
        |t| {
            let a = t * 1.14;
            let r = 1.82 * a.cos().powf(0.86);
            let y = 2.14 + 1.72 * a.sin().powf(0.90);
            let twist = (PI / 8.0) * (1.0 - 0.65 * t) + 0.14 * (t * PI).sin();
            [r.max(0.54) * twist.cos(), y, r.max(0.54) * twist.sin()]
        },
        |th, t| {
            let taper = 0.96 - 0.32 * t;
            (0.056 * taper * spow(th.cos(), 0.55), 0.048 * taper * spow(th.sin(), 0.55))
        },
    );

    // Lantern spire finial on oculus crown (8 x 720 = 5,760 tris)
    let spire_finial = build_superellipsoid(
        20,
        19,
        [0.58, 4.10, 0.0],
        [0.058, 0.24, 0.046],
        0.52,
        0.65,
        [0.0, 0.0, 0.18],
        bronze_aged,
        0,
        |th, ph, mut p| {
            let taper = 1.0 - 0.55 * ((p[1] + 0.24) / 0.48).clamp(0.0, 1.0);
            p[0] *= taper;
            p[2] *= taper * (1.0 + 0.12 * (4.0 * th).cos() * ph.sin());
            p
        },
    );

    for sector in 0..8usize {
        let ang = (sector as f32) * (PI * 0.25);
        parts.push(base_pier.rotated_y(ang));
        parts.push(base_buttress.rotated_y(ang));
        parts.push(primary_rib.rotated_y(ang));
        parts.push(lierne_rib.rotated_y(ang));
        parts.push(spire_finial.rotated_y(ang));
    }

    // 7. Central Sanctuary Altar Monolith + Suspended Acoustic Resonance Halo (~8,500 tris)
    parts.push(build_closed_parametric_shell(
        64,
        40,
        marble_ivory,
        0,
        |u, v| {
            let th = u * 2.0 * PI;
            // Hyperbolic fluted pedestal with beveled altar mensa slab
            let (r_base, y) = if v < 0.15 {
                let s = v / 0.15;
                (0.56 * s, 0.46)
            } else if v < 0.78 {
                let s = (v - 0.15) / 0.63;
                let waist = 0.56 - 0.22 * (s * PI).sin();
                (waist, 0.46 + 0.76 * s)
            } else if v < 0.88 {
                let s = (v - 0.78) / 0.10;
                (0.56 + 0.08 * (s * PI).sin(), 1.22 + 0.14 * s)
            } else {
                let s = (v - 0.88) / 0.12;
                (0.56 * (1.0 - s), 1.36)
            };
            let flutes = 1.0 + 0.06 * (16.0 * th).cos() * ((y - 0.52) / 0.65).clamp(0.0, 1.0);
            let r = r_base * flutes;
            [r * th.cos(), y, r * th.sin()]
        },
    ));
    parts.push(build_closed_toroidal_shell(
        72,
        24,
        bronze_aged,
        0,
        |u, v| {
            let a = u * 2.0 * PI;
            let b = v * 2.0 * PI;
            let r_maj = 0.92 + 0.025 * (8.0 * a).cos();
            let r_min = 0.055 * (1.0 + 0.16 * (6.0 * b).cos());
            let rr = r_maj + r_min * b.cos();
            [rr * a.cos(), 1.92 + r_min * b.sin(), rr * a.sin()]
        },
    ));

    let sub_assemblies = parts.len();
    let (mut positions, uvs, tints, indices, _) = assemble_parts(&parts);
    ground_to_y_zero(&mut positions);

    let normals = compute_smooth_normals(&positions, &indices);
    let (mean_h, _gauss_k) = compute_discrete_curvature(&positions, &indices, &normals);

    let mut colors = Vec::with_capacity(positions.len());
    for i in 0..positions.len() {
        let p = positions[i];
        let n = normals[i];
        let tint = tints[i];
        let h_sig = (mean_h[i] * 0.05).tanh();
        // Ground-contact AO darkening + sky-exposed travertine warmth + crevice patina
        let h_ao = (0.48 + 0.30 * (p[1] / 4.2).clamp(0.0, 1.0) + 0.22 * (n[1] * 0.5 + 0.5))
            .clamp(0.36, 1.0);
        let curv_mod = (1.0 + 0.16 * h_sig).clamp(0.74, 1.15);
        // Subtle architectural weathered stone variation
        let stone_var = 1.0 + 0.045 * (3.7 * p[0] + 5.1 * p[1] - 4.3 * p[2]).sin();
        let r = (tint[0] * h_ao * curv_mod * stone_var).clamp(0.18, 0.95);
        let g = (tint[1] * h_ao * curv_mod * stone_var).clamp(0.18, 0.95);
        let b = (tint[2] * h_ao * curv_mod * stone_var).clamp(0.18, 0.95);
        let a = (0.5 + 0.5 * h_sig).clamp(0.0, 1.0);
        colors.push([r, g, b, a]);
    }

    let mesh = MeshData {
        name: "Dihedral_SVDAG_Sanctuary".into(),
        positions,
        normals,
        uvs,
        colors,
        indices,
        material: PbrMaterialSpec {
            name: "Sanctuary_TravertineBronze_PBR".into(),
            base_color: [0.92, 0.91, 0.89, 1.0],
            metallic: 0.24,
            roughness: 0.52,
            emissive: [0.0, 0.0, 0.0],
            double_sided: false,
        },
        skin: None,
    };

    let audit = audit_mesh_topology(&mesh);
    SanctuaryBuildResult {
        mesh,
        audit,
        sub_assemblies,
    }
}
