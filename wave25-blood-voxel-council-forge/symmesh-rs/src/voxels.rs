//! Multi-Voxel Representation Benchmark on a Real 128x128x128 (2,097,152-voxel)
//! D_8-Symmetric Brutalist Cathedral + Dihedral Arch Volume.
//!
//! Compares 5 concrete voxel representations on build latency, memory footprint,
//! compression ratio vs DenseGrid_128, and 10,000-ray 3D DDA / hierarchical traversal speedup:
//!   1. DenseGrid_128
//!   2. SVO_Octree
//!   3. SVDAG_Compressed (Merkle content-hash subtree deduplication)
//!   4. Brickmap_8x8x8_Bitmask (u64 slice bitmasks + 16^3 coarse skip grid)
//!   5. OVoxel_SLAT_Linear (Morton-ordered active surface tokens with octahedral normal + PBR latent)

use std::collections::{BTreeMap, HashMap};
use std::time::Instant;
use teleion_core::json::JsonValue;

pub const GRID_N: usize = 128;
pub const TOTAL_VOXELS: usize = GRID_N * GRID_N * GRID_N; // 2,097,152
const COARSE_N: usize = GRID_N / 8; // 16

#[derive(Clone, Copy, Debug)]
struct Ray {
    orig: [f32; 3],
    dir: [f32; 3],
    inv_dir: [f32; 3],
}

impl Ray {
    fn new(orig: [f32; 3], dir_raw: [f32; 3]) -> Self {
        let len = (dir_raw[0] * dir_raw[0] + dir_raw[1] * dir_raw[1] + dir_raw[2] * dir_raw[2])
            .sqrt()
            .max(1e-12);
        let dir = [dir_raw[0] / len, dir_raw[1] / len, dir_raw[2] / len];
        let safe_inv = |d: f32| if d.abs() < 1e-9 { 1e9f32.copysign(d) } else { 1.0 / d };
        Self {
            orig,
            dir,
            inv_dir: [safe_inv(dir[0]), safe_inv(dir[1]), safe_inv(dir[2])],
        }
    }
}

/// D_8 symmetric brutalist cathedral + dihedral arch SDF in normalized [-1, 1]^3 space.
/// Negative = solid interior, Positive = empty air.
#[inline]
pub fn cathedral_sdf(x: f32, y: f32, z: f32) -> f32 {
    // 1. Fold (x, z) into the fundamental sector of D_8 (angle in [0, pi/8])
    let r = (x * x + z * z).sqrt();
    let mut theta = z.abs().atan2(x.abs());
    let sector = std::f32::consts::FRAC_PI_4; // 45 deg
    theta = theta % sector;
    if theta > sector * 0.5 {
        theta = sector - theta;
    }
    let fx = r * theta.cos();
    let fz = r * theta.sin();

    // 2. Tiered brutalist stepped plinth (y in [-0.94, -0.70])
    let step1 = (r - 0.90).max((y + 0.88).abs() - 0.06);
    let step2 = (r - 0.80).max((y + 0.77).abs() - 0.05);
    let mut d = step1.min(step2);

    // 3. 8 symmetric outer buttress piers along sector edges (fz ~ 0) + recessed dihedral arches
    let pier_r = (fx - 0.72).abs() - 0.075;
    let pier_w = fz - 0.065;
    let pier_h = (y + 0.05).abs() - 0.66;
    let pier = pier_r.max(pier_w).max(pier_h);
    d = d.min(pier);

    // 4. Outer fluted drum wall with pointed dihedral lancet arch cutouts
    let wall_shell = ((r - 0.69).abs() - 0.048).max((y + 0.14).abs() - 0.56);
    // Pointed arch void centered mid-sector (theta near pi/8, i.e., fz ~ fx * tan(pi/8))
    let arch_u = (theta - sector * 0.5).abs() * 0.69;
    let arch_y = (y + 0.20) * 0.72;
    let arch_void = (arch_u * arch_u + arch_y * arch_y).sqrt() - 0.135;
    let wall_with_arches = wall_shell.max(-arch_void);
    d = d.min(wall_with_arches);

    // 5. Vaulted oculus dome shell (y in [0.22, 0.86]) with circular oculus aperture (r > 0.17)
    let dome_c_y = 0.20;
    let dome_rad = (r * r + (y - dome_c_y) * (y - dome_c_y)).sqrt();
    let dome_shell = ((dome_rad - 0.66).abs() - 0.042)
        .max(0.24 - y)
        .max(0.17 - r);
    d = d.min(dome_shell);

    // 6. Swept dihedral vault ribs climbing along fz = 0 to the oculus ring
    let rib_dist = ((dome_rad - 0.67).abs() - 0.055)
        .max(fz - 0.042)
        .max(0.16 - y)
        .max(0.15 - r);
    d = d.min(rib_dist);

    // 7. Oculus crown compression ring (torus at y = 0.83, R = 0.19)
    let qx = r - 0.19;
    let qy = y - 0.83;
    let oculus_ring = (qx * qx + qy * qy).sqrt() - 0.045;
    d = d.min(oculus_ring);

    // 8. Central sanctuary altar pedestal + acoustic ring
    let altar = (r - 0.16).max((y + 0.52).abs() - 0.20);
    let ring_qx = r - 0.36;
    let ring_qy = y + 0.18;
    let inner_ring = (ring_qx * ring_qx + ring_qy * ring_qy).sqrt() - 0.032;
    d = d.min(altar).min(inner_ring);

    d
}

#[inline]
fn voxel_to_world(x: usize, y: usize, z: usize) -> [f32; 3] {
    let inv = 2.0 / GRID_N as f32;
    [
        (x as f32 + 0.5) * inv - 1.0,
        (y as f32 + 0.5) * inv - 1.0,
        (z as f32 + 0.5) * inv - 1.0,
    ]
}

#[inline]
fn cathedral_normal(p: [f32; 3]) -> [f32; 3] {
    let e = 0.008f32;
    let gx = cathedral_sdf(p[0] + e, p[1], p[2]) - cathedral_sdf(p[0] - e, p[1], p[2]);
    let gy = cathedral_sdf(p[0], p[1] + e, p[2]) - cathedral_sdf(p[0], p[1] - e, p[2]);
    let gz = cathedral_sdf(p[0], p[1], p[2] + e) - cathedral_sdf(p[0], p[1], p[2] - e);
    let l = (gx * gx + gy * gy + gz * gz).sqrt().max(1e-8);
    [gx / l, gy / l, gz / l]
}

#[inline]
fn ray_aabb_intersect(ray: &Ray, bmin: [f32; 3], bmax: [f32; 3]) -> Option<(f32, f32)> {
    let mut tmin = 0.0f32;
    let mut tmax = 1e9f32;
    for k in 0..3 {
        let t0 = (bmin[k] - ray.orig[k]) * ray.inv_dir[k];
        let t1 = (bmax[k] - ray.orig[k]) * ray.inv_dir[k];
        let (lo, hi) = if t0 < t1 { (t0, t1) } else { (t1, t0) };
        tmin = tmin.max(lo);
        tmax = tmax.min(hi);
        if tmax < tmin {
            return None;
        }
    }
    Some((tmin, tmax))
}

// =========================================================================
// 1. DenseGrid_128
// =========================================================================

pub struct DenseGrid128 {
    pub data: Vec<u8>, // 128^3 bytes
    pub occupied_voxels: usize,
}

impl DenseGrid128 {
    pub fn build() -> Self {
        let mut data = vec![0u8; TOTAL_VOXELS];
        let mut occupied = 0usize;
        for z in 0..GRID_N {
            for y in 0..GRID_N {
                let row_off = (z * GRID_N + y) * GRID_N;
                for x in 0..GRID_N {
                    let p = voxel_to_world(x, y, z);
                    if cathedral_sdf(p[0], p[1], p[2]) <= 0.0 {
                        // Material class 1..4 based on elevation & radius
                        let r = (p[0] * p[0] + p[2] * p[2]).sqrt();
                        let mat = if p[1] < -0.68 {
                            1 // marble plinth
                        } else if p[1] > 0.24 {
                            2 // vaulted dome travertine
                        } else if r < 0.42 {
                            3 // bronze altar & acoustic ring
                        } else {
                            4 // cast brutalist pier concrete
                        };
                        data[row_off + x] = mat;
                        occupied += 1;
                    }
                }
            }
        }
        Self {
            data,
            occupied_voxels: occupied,
        }
    }

    #[inline]
    pub fn is_solid(&self, x: usize, y: usize, z: usize) -> bool {
        self.data[(z * GRID_N + y) * GRID_N + x] != 0
    }

    pub fn memory_bytes(&self) -> usize {
        self.data.len()
    }

    /// Standard 3D Amanatides & Woo DDA in voxel coordinates [0, 128]^3.
    fn trace_ray(&self, ray: &Ray) -> Option<u32> {
        let (t_enter, t_exit) = ray_aabb_intersect(ray, [0.0; 3], [GRID_N as f32; 3])?;
        let t_start = (t_enter + 1e-4).max(0.0);
        if t_start >= t_exit {
            return None;
        }
        let px = ray.orig[0] + ray.dir[0] * t_start;
        let py = ray.orig[1] + ray.dir[1] * t_start;
        let pz = ray.orig[2] + ray.dir[2] * t_start;

        let mut ix = (px.floor() as i32).clamp(0, GRID_N as i32 - 1);
        let mut iy = (py.floor() as i32).clamp(0, GRID_N as i32 - 1);
        let mut iz = (pz.floor() as i32).clamp(0, GRID_N as i32 - 1);

        let step_x = if ray.dir[0] >= 0.0 { 1 } else { -1 };
        let step_y = if ray.dir[1] >= 0.0 { 1 } else { -1 };
        let step_z = if ray.dir[2] >= 0.0 { 1 } else { -1 };

        let next_bx = if step_x > 0 { (ix + 1) as f32 } else { ix as f32 };
        let next_by = if step_y > 0 { (iy + 1) as f32 } else { iy as f32 };
        let next_bz = if step_z > 0 { (iz + 1) as f32 } else { iz as f32 };

        let mut t_max_x = (next_bx - ray.orig[0]) * ray.inv_dir[0];
        let mut t_max_y = (next_by - ray.orig[1]) * ray.inv_dir[1];
        let mut t_max_z = (next_bz - ray.orig[2]) * ray.inv_dir[2];

        let t_delta_x = ray.inv_dir[0].abs();
        let t_delta_y = ray.inv_dir[1].abs();
        let t_delta_z = ray.inv_dir[2].abs();

        loop {
            if self.is_solid(ix as usize, iy as usize, iz as usize) {
                return Some(((iz as u32) << 14) | ((iy as u32) << 7) | (ix as u32));
            }
            if t_max_x < t_max_y {
                if t_max_x < t_max_z {
                    ix += step_x;
                    if ix < 0 || ix >= GRID_N as i32 {
                        return None;
                    }
                    t_max_x += t_delta_x;
                } else {
                    iz += step_z;
                    if iz < 0 || iz >= GRID_N as i32 {
                        return None;
                    }
                    t_max_z += t_delta_z;
                }
            } else if t_max_y < t_max_z {
                iy += step_y;
                if iy < 0 || iy >= GRID_N as i32 {
                    return None;
                }
                t_max_y += t_delta_y;
            } else {
                iz += step_z;
                if iz < 0 || iz >= GRID_N as i32 {
                    return None;
                }
                t_max_z += t_delta_z;
            }
        }
    }
}

// =========================================================================
// 2. SVO_Octree (Sparse Voxel Octree, compact 8-byte internal nodes)
// =========================================================================

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct SvoNode {
    /// Bit `c` set if octant `c` is non-empty.
    child_mask: u8,
    /// Bit `c` set if octant `c` is completely solid (or at leaf depth, occupied voxel!).
    solid_mask: u8,
    _pad: u16,
    /// Index of first child node in `nodes` (for non-empty, non-solid children in bit order).
    first_child: u32,
}

pub struct SvoOctree {
    nodes: Vec<SvoNode>,
    root: u32,
}

impl SvoOctree {
    pub fn build(dense: &DenseGrid128) -> Self {
        let mut nodes = Vec::with_capacity(65536);
        // Reserve root slot 0
        nodes.push(SvoNode {
            child_mask: 0,
            solid_mask: 0,
            _pad: 0,
            first_child: 0,
        });
        let (root_empty, root_solid, root_node) = Self::build_rec(dense, 0, 0, 0, GRID_N, &mut nodes);
        if root_empty {
            nodes[0] = SvoNode {
                child_mask: 0,
                solid_mask: 0,
                _pad: 0,
                first_child: 0,
            };
        } else if root_solid {
            nodes[0] = SvoNode {
                child_mask: 0xFF,
                solid_mask: 0xFF,
                _pad: 0,
                first_child: 0,
            };
        } else {
            nodes[0] = root_node;
        }
        Self { nodes, root: 0 }
    }

    /// Returns `(is_all_empty, is_all_solid, node_if_mixed)`.
    fn build_rec(
        dense: &DenseGrid128,
        x0: usize,
        y0: usize,
        z0: usize,
        size: usize,
        nodes: &mut Vec<SvoNode>,
    ) -> (bool, bool, SvoNode) {
        if size == 2 {
            let mut mask = 0u8;
            for oct in 0..8usize {
                let dx = oct & 1;
                let dy = (oct >> 1) & 1;
                let dz = (oct >> 2) & 1;
                if dense.is_solid(x0 + dx, y0 + dy, z0 + dz) {
                    mask |= 1u8 << oct;
                }
            }
            if mask == 0 {
                return (
                    true,
                    false,
                    SvoNode { child_mask: 0, solid_mask: 0, _pad: 0, first_child: 0 },
                );
            }
            if mask == 0xFF {
                return (
                    false,
                    true,
                    SvoNode { child_mask: 0xFF, solid_mask: 0xFF, _pad: 0, first_child: 0 },
                );
            }
            return (
                false,
                false,
                SvoNode { child_mask: mask, solid_mask: mask, _pad: 0, first_child: 0 },
            );
        }

        let half = size >> 1;
        let mut child_mask = 0u8;
        let mut solid_mask = 0u8;
        let mut mixed_children: [Option<SvoNode>; 8] = [None; 8];
        let mut mixed_count = 0usize;

        for oct in 0..8usize {
            let cx = x0 + if (oct & 1) != 0 { half } else { 0 };
            let cy = y0 + if (oct & 2) != 0 { half } else { 0 };
            let cz = z0 + if (oct & 4) != 0 { half } else { 0 };
            let (empty, solid, node) = Self::build_rec(dense, cx, cy, cz, half, nodes);
            if !empty {
                child_mask |= 1u8 << oct;
                if solid {
                    solid_mask |= 1u8 << oct;
                } else {
                    mixed_children[oct] = Some(node);
                    mixed_count += 1;
                }
            }
        }

        if child_mask == 0 {
            return (
                true,
                false,
                SvoNode { child_mask: 0, solid_mask: 0, _pad: 0, first_child: 0 },
            );
        }
        if solid_mask == 0xFF {
            return (
                false,
                true,
                SvoNode { child_mask: 0xFF, solid_mask: 0xFF, _pad: 0, first_child: 0 },
            );
        }

        let first_child = if mixed_count > 0 {
            let base = nodes.len() as u32;
            for oct in 0..8usize {
                if let Some(ch) = mixed_children[oct] {
                    nodes.push(ch);
                }
            }
            base
        } else {
            0
        };

        (
            false,
            false,
            SvoNode {
                child_mask,
                solid_mask,
                _pad: 0,
                first_child,
            },
        )
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn memory_bytes(&self) -> usize {
        self.nodes.len() * std::mem::size_of::<SvoNode>()
    }

    fn trace_ray(&self, ray: &Ray) -> Option<u32> {
        let mut a = 0usize;
        let mut ox = ray.orig[0];
        let mut oy = ray.orig[1];
        let mut oz = ray.orig[2];
        let mut dx = ray.dir[0];
        let mut dy = ray.dir[1];
        let mut dz = ray.dir[2];

        let gn = GRID_N as f32;
        if dx < 0.0 {
            ox = gn - ox;
            dx = -dx;
            a |= 1;
        }
        if dy < 0.0 {
            oy = gn - oy;
            dy = -dy;
            a |= 2;
        }
        if dz < 0.0 {
            oz = gn - oz;
            dz = -dz;
            a |= 4;
        }
        let inv_x = 1.0 / dx.max(1e-7);
        let inv_y = 1.0 / dy.max(1e-7);
        let inv_z = 1.0 / dz.max(1e-7);

        let tx0 = (0.0 - ox) * inv_x;
        let tx1 = (gn - ox) * inv_x;
        let ty0 = (0.0 - oy) * inv_y;
        let ty1 = (gn - oy) * inv_y;
        let tz0 = (0.0 - oz) * inv_z;
        let tz1 = (gn - oz) * inv_z;

        let t_en = tx0.max(ty0).max(tz0);
        let t_ex = tx1.min(ty1).min(tz1);
        if t_en >= t_ex || t_ex <= 0.0 {
            return None;
        }
        self.trace_revelles(ray, self.root, tx0, ty0, tz0, tx1, ty1, tz1, 0, 0, 0, GRID_N, a)
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn trace_revelles(
        &self,
        ray: &Ray,
        node_idx: u32,
        tx0: f32,
        ty0: f32,
        tz0: f32,
        tx1: f32,
        ty1: f32,
        tz1: f32,
        x0: usize,
        y0: usize,
        z0: usize,
        size: usize,
        a: usize,
    ) -> Option<u32> {
        if tx1 < 0.0 || ty1 < 0.0 || tz1 < 0.0 {
            return None;
        }
        let node = self.nodes[node_idx as usize];
        let half = size >> 1;
        let txm = 0.5 * (tx0 + tx1);
        let tym = 0.5 * (ty0 + ty1);
        let tzm = 0.5 * (tz0 + tz1);

        // First entered sub-octant in reflected (positive-dir) coordinates
        let mut curr = if tx0 >= ty0 && tx0 >= tz0 {
            (if tym < tx0 { 2usize } else { 0 }) | (if tzm < tx0 { 4usize } else { 0 })
        } else if ty0 >= tz0 {
            (if txm < ty0 { 1usize } else { 0 }) | (if tzm < ty0 { 4usize } else { 0 })
        } else {
            (if txm < tz0 { 1usize } else { 0 }) | (if tym < tz0 { 2usize } else { 0 })
        };

        let mixed_mask = node.child_mask & !node.solid_mask;

        while curr < 8 {
            let (cx0, cx1) = if (curr & 1) == 0 { (tx0, txm) } else { (txm, tx1) };
            let (cy0, cy1) = if (curr & 2) == 0 { (ty0, tym) } else { (tym, ty1) };
            let (cz0, cz1) = if (curr & 4) == 0 { (tz0, tzm) } else { (tzm, tz1) };

            let oct = curr ^ a;
            if (node.child_mask & (1u8 << oct)) != 0 {
                let bx = x0 + if (oct & 1) != 0 { half } else { 0 };
                let by = y0 + if (oct & 2) != 0 { half } else { 0 };
                let bz = z0 + if (oct & 4) != 0 { half } else { 0 };

                if (node.solid_mask & (1u8 << oct)) != 0 {
                    let t_en = cx0.max(cy0).max(cz0);
                    let t_ex = cx1.min(cy1).min(cz1);
                    if t_ex > t_en.max(0.0) + 1e-6 {
                        let t = (t_en + 1e-4).max(0.0);
                        let vx = ((ray.orig[0] + ray.dir[0] * t).floor() as i32)
                            .clamp(bx as i32, (bx + half - 1) as i32) as u32;
                        let vy = ((ray.orig[1] + ray.dir[1] * t).floor() as i32)
                            .clamp(by as i32, (by + half - 1) as i32) as u32;
                        let vz = ((ray.orig[2] + ray.dir[2] * t).floor() as i32)
                            .clamp(bz as i32, (bz + half - 1) as i32) as u32;
                        return Some((vz << 14) | (vy << 7) | vx);
                    }
                } else {
                    let lower_bits = mixed_mask & ((1u8 << oct) - 1);
                    let child_idx = node.first_child + lower_bits.count_ones();
                    if let Some(hit) = self.trace_revelles(
                        ray, child_idx, cx0, cy0, cz0, cx1, cy1, cz1, bx, by, bz, half, a,
                    ) {
                        return Some(hit);
                    }
                }
            }

            // Advance to next sub-octant across nearest exit plane
            if cx1 <= cy1 && cx1 <= cz1 {
                curr = if (curr & 1) == 0 { curr | 1 } else { 8 };
            } else if cy1 <= cz1 {
                curr = if (curr & 2) == 0 { curr | 2 } else { 8 };
            } else {
                curr = if (curr & 4) == 0 { curr | 4 } else { 8 };
            }
        }
        None
    }
}

// =========================================================================
// 3. SVDAG_Compressed (Merkle Content-Hash Subtree Deduplication)
// =========================================================================

#[derive(Clone, PartialEq, Eq, Hash)]
struct DagKey {
    child_mask: u8,
    solid_mask: u8,
    children: [u32; 8], // 0 for absent/solid slots, canonical child DAG node offset for mixed slots
}

/// Compact variable-length packed DAG pool:
/// Each node at `offset` stores:
///   `pool[offset] = (child_mask as u32) | ((solid_mask as u32) << 8)`
///   followed by `popcount(child_mask & !solid_mask)` u32 child offsets!
pub struct SvdagCompressed {
    pool: Vec<u32>,
    root_offset: u32,
    pub unique_nodes: usize,
    pub svo_nodes_before_dedup: usize,
}

impl SvdagCompressed {
    pub fn build(svo: &SvoOctree) -> Self {
        let mut pool = Vec::with_capacity(svo.node_count());
        let mut dedup: HashMap<DagKey, u32> = HashMap::with_capacity(svo.node_count() / 2);
        let root_offset = Self::compress_rec(svo, svo.root, &mut pool, &mut dedup);
        let unique_nodes = dedup.len();
        Self {
            pool,
            root_offset,
            unique_nodes,
            svo_nodes_before_dedup: svo.node_count(),
        }
    }

    fn compress_rec(
        svo: &SvoOctree,
        node_idx: u32,
        pool: &mut Vec<u32>,
        dedup: &mut HashMap<DagKey, u32>,
    ) -> u32 {
        let node = svo.nodes[node_idx as usize];
        let mixed_mask = node.child_mask & !node.solid_mask;
        let mut children = [0u32; 8];
        let mut c_off = 0u32;
        for oct in 0..8usize {
            if (mixed_mask & (1u8 << oct)) != 0 {
                let child_dag = Self::compress_rec(svo, node.first_child + c_off, pool, dedup);
                children[oct] = child_dag;
                c_off += 1;
            }
        }
        let key = DagKey {
            child_mask: node.child_mask,
            solid_mask: node.solid_mask,
            children,
        };
        if let Some(&existing) = dedup.get(&key) {
            return existing;
        }
        let offset = pool.len() as u32;
        pool.push((node.child_mask as u32) | ((node.solid_mask as u32) << 8));
        for oct in 0..8usize {
            if (mixed_mask & (1u8 << oct)) != 0 {
                pool.push(children[oct]);
            }
        }
        dedup.insert(key, offset);
        offset
    }

    pub fn memory_bytes(&self) -> usize {
        self.pool.len() * std::mem::size_of::<u32>()
    }

    fn trace_ray(&self, ray: &Ray) -> Option<u32> {
        let mut a = 0usize;
        let mut ox = ray.orig[0];
        let mut oy = ray.orig[1];
        let mut oz = ray.orig[2];
        let mut dx = ray.dir[0];
        let mut dy = ray.dir[1];
        let mut dz = ray.dir[2];

        let gn = GRID_N as f32;
        if dx < 0.0 {
            ox = gn - ox;
            dx = -dx;
            a |= 1;
        }
        if dy < 0.0 {
            oy = gn - oy;
            dy = -dy;
            a |= 2;
        }
        if dz < 0.0 {
            oz = gn - oz;
            dz = -dz;
            a |= 4;
        }
        let inv_x = 1.0 / dx.max(1e-7);
        let inv_y = 1.0 / dy.max(1e-7);
        let inv_z = 1.0 / dz.max(1e-7);

        let tx0 = (0.0 - ox) * inv_x;
        let tx1 = (gn - ox) * inv_x;
        let ty0 = (0.0 - oy) * inv_y;
        let ty1 = (gn - oy) * inv_y;
        let tz0 = (0.0 - oz) * inv_z;
        let tz1 = (gn - oz) * inv_z;

        let t_en = tx0.max(ty0).max(tz0);
        let t_ex = tx1.min(ty1).min(tz1);
        if t_en >= t_ex || t_ex <= 0.0 {
            return None;
        }
        self.trace_revelles(
            ray,
            self.root_offset,
            tx0,
            ty0,
            tz0,
            tx1,
            ty1,
            tz1,
            0,
            0,
            0,
            GRID_N,
            a,
        )
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn trace_revelles(
        &self,
        ray: &Ray,
        offset: u32,
        tx0: f32,
        ty0: f32,
        tz0: f32,
        tx1: f32,
        ty1: f32,
        tz1: f32,
        x0: usize,
        y0: usize,
        z0: usize,
        size: usize,
        a: usize,
    ) -> Option<u32> {
        if tx1 < 0.0 || ty1 < 0.0 || tz1 < 0.0 {
            return None;
        }
        let header = self.pool[offset as usize];
        let child_mask = (header & 0xFF) as u8;
        let solid_mask = ((header >> 8) & 0xFF) as u8;
        let half = size >> 1;
        let txm = 0.5 * (tx0 + tx1);
        let tym = 0.5 * (ty0 + ty1);
        let tzm = 0.5 * (tz0 + tz1);

        let mut curr = if tx0 >= ty0 && tx0 >= tz0 {
            (if tym < tx0 { 2usize } else { 0 }) | (if tzm < tx0 { 4usize } else { 0 })
        } else if ty0 >= tz0 {
            (if txm < ty0 { 1usize } else { 0 }) | (if tzm < ty0 { 4usize } else { 0 })
        } else {
            (if txm < tz0 { 1usize } else { 0 }) | (if tym < tz0 { 2usize } else { 0 })
        };

        let mixed_mask = child_mask & !solid_mask;

        while curr < 8 {
            let (cx0, cx1) = if (curr & 1) == 0 { (tx0, txm) } else { (txm, tx1) };
            let (cy0, cy1) = if (curr & 2) == 0 { (ty0, tym) } else { (tym, ty1) };
            let (cz0, cz1) = if (curr & 4) == 0 { (tz0, tzm) } else { (tzm, tz1) };

            let oct = curr ^ a;
            if (child_mask & (1u8 << oct)) != 0 {
                let bx = x0 + if (oct & 1) != 0 { half } else { 0 };
                let by = y0 + if (oct & 2) != 0 { half } else { 0 };
                let bz = z0 + if (oct & 4) != 0 { half } else { 0 };

                if (solid_mask & (1u8 << oct)) != 0 {
                    let t_en = cx0.max(cy0).max(cz0);
                    let t_ex = cx1.min(cy1).min(cz1);
                    if t_ex > t_en.max(0.0) + 1e-6 {
                        let t = (t_en + 1e-4).max(0.0);
                        let vx = ((ray.orig[0] + ray.dir[0] * t).floor() as i32)
                            .clamp(bx as i32, (bx + half - 1) as i32) as u32;
                        let vy = ((ray.orig[1] + ray.dir[1] * t).floor() as i32)
                            .clamp(by as i32, (by + half - 1) as i32) as u32;
                        let vz = ((ray.orig[2] + ray.dir[2] * t).floor() as i32)
                            .clamp(bz as i32, (bz + half - 1) as i32) as u32;
                        return Some((vz << 14) | (vy << 7) | vx);
                    }
                } else {
                    let lower_bits = mixed_mask & ((1u8 << oct) - 1);
                    let child_slot = offset as usize + 1 + lower_bits.count_ones() as usize;
                    let child_offset = self.pool[child_slot];
                    if let Some(hit) = self.trace_revelles(
                        ray, child_offset, cx0, cy0, cz0, cx1, cy1, cz1, bx, by, bz, half, a,
                    ) {
                        return Some(hit);
                    }
                }
            }

            if cx1 <= cy1 && cx1 <= cz1 {
                curr = if (curr & 1) == 0 { curr | 1 } else { 8 };
            } else if cy1 <= cz1 {
                curr = if (curr & 2) == 0 { curr | 2 } else { 8 };
            } else {
                curr = if (curr & 4) == 0 { curr | 4 } else { 8 };
            }
        }
        None
    }
}

// =========================================================================
// 4. Brickmap_8x8x8_Bitmask (16^3 coarse skip grid + u64 8x8x8 bitmasks)
// =========================================================================

pub struct Brickmap8x8x8 {
    /// -1 = empty brick, -2 = fully solid brick, >= 0 = index into `bricks`
    coarse: Vec<i16>, // 16^3 = 4096 entries (8 KiB)
    /// Each active brick stores 8 x u64 (64 bytes = 512 occupancy bits, one u64 per z-slice).
    bricks: Vec<[u64; 8]>,
    pub solid_bricks: usize,
}

impl Brickmap8x8x8 {
    pub fn build(dense: &DenseGrid128) -> Self {
        let mut coarse = vec![-1i16; COARSE_N * COARSE_N * COARSE_N];
        let mut bricks = Vec::with_capacity(1024);
        let mut solid_bricks = 0usize;

        for bz in 0..COARSE_N {
            for by in 0..COARSE_N {
                for bx in 0..COARSE_N {
                    let mut mask = [0u64; 8];
                    let mut any = false;
                    let mut all = true;
                    for lz in 0..8usize {
                        let gz = bz * 8 + lz;
                        let mut slice_bits = 0u64;
                        for ly in 0..8usize {
                            let gy = by * 8 + ly;
                            let row_off = (gz * GRID_N + gy) * GRID_N + bx * 8;
                            for lx in 0..8usize {
                                if dense.data[row_off + lx] != 0 {
                                    slice_bits |= 1u64 << (ly * 8 + lx);
                                    any = true;
                                } else {
                                    all = false;
                                }
                            }
                        }
                        mask[lz] = slice_bits;
                    }
                    let c_idx = (bz * COARSE_N + by) * COARSE_N + bx;
                    if !any {
                        coarse[c_idx] = -1;
                    } else if all {
                        coarse[c_idx] = -2;
                        solid_bricks += 1;
                    } else {
                        coarse[c_idx] = bricks.len() as i16;
                        bricks.push(mask);
                    }
                }
            }
        }
        Self {
            coarse,
            bricks,
            solid_bricks,
        }
    }

    pub fn active_bricks(&self) -> usize {
        self.bricks.len()
    }

    pub fn memory_bytes(&self) -> usize {
        self.coarse.len() * std::mem::size_of::<i16>()
            + self.bricks.len() * std::mem::size_of::<[u64; 8]>()
    }

    /// 2-Level Hierarchical 3D DDA (coarse 16^3 skip + fast u64 inner 8^3 bitmask DDA).
    fn trace_ray(&self, ray: &Ray) -> Option<u32> {
        let (t_enter, t_exit) = ray_aabb_intersect(ray, [0.0; 3], [GRID_N as f32; 3])?;
        let t_start = (t_enter + 1e-4).max(0.0);
        if t_start >= t_exit {
            return None;
        }
        let inv8 = 0.125f32;
        let ox = ray.orig[0] * inv8;
        let oy = ray.orig[1] * inv8;
        let oz = ray.orig[2] * inv8;
        let px = ox + ray.dir[0] * inv8 * t_start;
        let py = oy + ray.dir[1] * inv8 * t_start;
        let pz = oz + ray.dir[2] * inv8 * t_start;

        let mut bx = (px.floor() as i32).clamp(0, COARSE_N as i32 - 1);
        let mut by = (py.floor() as i32).clamp(0, COARSE_N as i32 - 1);
        let mut bz = (pz.floor() as i32).clamp(0, COARSE_N as i32 - 1);

        let step_x = if ray.dir[0] >= 0.0 { 1 } else { -1 };
        let step_y = if ray.dir[1] >= 0.0 { 1 } else { -1 };
        let step_z = if ray.dir[2] >= 0.0 { 1 } else { -1 };

        let next_bx = if step_x > 0 { (bx + 1) as f32 } else { bx as f32 };
        let next_by = if step_y > 0 { (by + 1) as f32 } else { by as f32 };
        let next_bz = if step_z > 0 { (bz + 1) as f32 } else { bz as f32 };

        let mut t_max_x = (next_bx * 8.0 - ray.orig[0]) * ray.inv_dir[0];
        let mut t_max_y = (next_by * 8.0 - ray.orig[1]) * ray.inv_dir[1];
        let mut t_max_z = (next_bz * 8.0 - ray.orig[2]) * ray.inv_dir[2];

        let t_delta_x = ray.inv_dir[0].abs() * 8.0;
        let t_delta_y = ray.inv_dir[1].abs() * 8.0;
        let t_delta_z = ray.inv_dir[2].abs() * 8.0;
        let mut t_cur = t_start;

        loop {
            let cell = self.coarse[(bz as usize * COARSE_N + by as usize) * COARSE_N + bx as usize];
            if cell == -2 {
                let x0 = (bx * 8) as i32;
                let y0 = (by * 8) as i32;
                let z0 = (bz * 8) as i32;
                let t = t_cur + 1e-4;
                let vx = ((ray.orig[0] + ray.dir[0] * t).floor() as i32).clamp(x0, x0 + 7) as u32;
                let vy = ((ray.orig[1] + ray.dir[1] * t).floor() as i32).clamp(y0, y0 + 7) as u32;
                let vz = ((ray.orig[2] + ray.dir[2] * t).floor() as i32).clamp(z0, z0 + 7) as u32;
                return Some((vz << 14) | (vy << 7) | vx);
            } else if cell >= 0 {
                let brick = &self.bricks[cell as usize];
                let x0 = bx * 8;
                let y0 = by * 8;
                let z0 = bz * 8;
                let t = t_cur + 1e-4;
                let mut lx = ((ray.orig[0] + ray.dir[0] * t).floor() as i32 - x0).clamp(0, 7);
                let mut ly = ((ray.orig[1] + ray.dir[1] * t).floor() as i32 - y0).clamp(0, 7);
                let mut lz = ((ray.orig[2] + ray.dir[2] * t).floor() as i32 - z0).clamp(0, 7);

                let n_lx = if step_x > 0 { (x0 + lx + 1) as f32 } else { (x0 + lx) as f32 };
                let n_ly = if step_y > 0 { (y0 + ly + 1) as f32 } else { (y0 + ly) as f32 };
                let n_lz = if step_z > 0 { (z0 + lz + 1) as f32 } else { (z0 + lz) as f32 };

                let mut lt_x = (n_lx - ray.orig[0]) * ray.inv_dir[0];
                let mut lt_y = (n_ly - ray.orig[1]) * ray.inv_dir[1];
                let mut lt_z = (n_lz - ray.orig[2]) * ray.inv_dir[2];

                let ld_x = ray.inv_dir[0].abs();
                let ld_y = ray.inv_dir[1].abs();
                let ld_z = ray.inv_dir[2].abs();

                loop {
                    if ((brick[lz as usize] >> (ly * 8 + lx)) & 1) != 0 {
                        let gx = (x0 + lx) as u32;
                        let gy = (y0 + ly) as u32;
                        let gz = (z0 + lz) as u32;
                        return Some((gz << 14) | (gy << 7) | gx);
                    }
                    if lt_x < lt_y {
                        if lt_x < lt_z {
                            lx += step_x;
                            if lx < 0 || lx >= 8 {
                                break;
                            }
                            lt_x += ld_x;
                        } else {
                            lz += step_z;
                            if lz < 0 || lz >= 8 {
                                break;
                            }
                            lt_z += ld_z;
                        }
                    } else if lt_y < lt_z {
                        ly += step_y;
                        if ly < 0 || ly >= 8 {
                            break;
                        }
                        lt_y += ld_y;
                    } else {
                        lz += step_z;
                        if lz < 0 || lz >= 8 {
                            break;
                        }
                        lt_z += ld_z;
                    }
                }
            }

            if t_max_x < t_max_y {
                if t_max_x < t_max_z {
                    t_cur = t_max_x;
                    bx += step_x;
                    if bx < 0 || bx >= COARSE_N as i32 {
                        return None;
                    }
                    t_max_x += t_delta_x;
                } else {
                    t_cur = t_max_z;
                    bz += step_z;
                    if bz < 0 || bz >= COARSE_N as i32 {
                        return None;
                    }
                    t_max_z += t_delta_z;
                }
            } else if t_max_y < t_max_z {
                t_cur = t_max_y;
                by += step_y;
                if by < 0 || by >= COARSE_N as i32 {
                    return None;
                }
                t_max_y += t_delta_y;
            } else {
                t_cur = t_max_z;
                bz += step_z;
                if bz < 0 || bz >= COARSE_N as i32 {
                    return None;
                }
                t_max_z += t_delta_z;
            }
        }
    }
}

// =========================================================================
// 5. OVoxel_SLAT_Linear (Sparse Active Surface Tokens: Normal + PBR Latent)
// =========================================================================

#[inline]
fn part1by2(mut n: u32) -> u32 {
    n &= 0x0000_03FF;
    n = (n ^ (n << 16)) & 0xFF00_00FF;
    n = (n ^ (n << 8)) & 0x0300_F00F;
    n = (n ^ (n << 4)) & 0x030C_30C3;
    n = (n ^ (n << 2)) & 0x0924_9249;
    n
}

#[inline]
fn morton3d(x: u32, y: u32, z: u32) -> u32 {
    part1by2(x) | (part1by2(y) << 1) | (part1by2(z) << 2)
}

#[inline]
fn oct_encode_normal(n: [f32; 3]) -> [i16; 2] {
    let sum = n[0].abs() + n[1].abs() + n[2].abs();
    let inv = if sum > 1e-8 { 1.0 / sum } else { 1.0 };
    let mut ox = n[0] * inv;
    let mut oy = n[1] * inv;
    if n[2] < 0.0 {
        let tx = (1.0 - oy.abs()).copysign(ox);
        let ty = (1.0 - ox.abs()).copysign(oy);
        ox = tx;
        oy = ty;
    }
    [
        (ox.clamp(-1.0, 1.0) * 32767.0) as i16,
        (oy.clamp(-1.0, 1.0) * 32767.0) as i16,
    ]
}

/// 16-byte sparse active surface token storing 3D Morton coordinate, octahedral normal,
/// and 8-byte PBR albedo/roughness/metallic/AO/curvature latent vector (TRELLIS.2 / NanoVDB style).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct OVoxelToken {
    /// Bottom 21 bits = Morton3D(x,y,z), top 11 bits = material ID + flags.
    pub morton_and_mat: u32,
    /// Octahedral normal encoding (2 x i16).
    pub normal_oct: [i16; 2],
    /// [albedo_r, albedo_g, albedo_b, roughness, metallic, ao, curvature, cavity]
    pub pbr_latent: [u8; 8],
}

/// Coarse 16^3 directory pointing into the Morton-sorted sequential OVoxelToken stream
/// plus an active brick surface-mask index for O(1) bit-test inner DDA before latent fetch.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct SlatBrickRange {
    start: u32,
    count: u16,
    mask_idx: u16,
}

pub struct OVoxelSlatLinear {
    coarse: Vec<SlatBrickRange>, // 16^3 = 4096 * 8 = 32 KiB
    surface_masks: Vec<[u64; 8]>, // Compact NanoVDB-style leaf occupancy bitmask per surface brick
    pub tokens: Vec<OVoxelToken>,
}

impl OVoxelSlatLinear {
    pub fn build(dense: &DenseGrid128) -> Self {
        let mut coarse = vec![SlatBrickRange::default(); COARSE_N * COARSE_N * COARSE_N];
        let mut surface_masks = Vec::with_capacity(1536);
        let mut tokens = Vec::with_capacity(96_000);

        for bz in 0..COARSE_N {
            for by in 0..COARSE_N {
                for bx in 0..COARSE_N {
                    let start = tokens.len() as u32;
                    let mut local_tokens: Vec<(u32, OVoxelToken)> = Vec::new();
                    let mut smask = [0u64; 8];
                    for lz in 0..8usize {
                        let z = bz * 8 + lz;
                        for ly in 0..8usize {
                            let y = by * 8 + ly;
                            for lx in 0..8usize {
                                let x = bx * 8 + lx;
                                let mat = dense.data[(z * GRID_N + y) * GRID_N + x];
                                if mat == 0 {
                                    continue;
                                }
                                // Active boundary surface check (6-connected neighbor empty or domain border)
                                let is_surface = x == 0
                                    || x + 1 == GRID_N
                                    || y == 0
                                    || y + 1 == GRID_N
                                    || z == 0
                                    || z + 1 == GRID_N
                                    || !dense.is_solid(x - 1, y, z)
                                    || !dense.is_solid(x + 1, y, z)
                                    || !dense.is_solid(x, y - 1, z)
                                    || !dense.is_solid(x, y + 1, z)
                                    || !dense.is_solid(x, y, z - 1)
                                    || !dense.is_solid(x, y, z + 1);
                                if !is_surface {
                                    continue;
                                }
                                smask[lz] |= 1u64 << (ly * 8 + lx);
                                let wp = voxel_to_world(x, y, z);
                                let n = cathedral_normal(wp);
                                let mcode = morton3d(x as u32, y as u32, z as u32);
                                let (albedo, rough, metal) = match mat {
                                    1 => ([188u8, 182, 174], 78u8, 12u8),  // honed marble
                                    2 => ([168u8, 162, 152], 142u8, 8u8),  // travertine vault
                                    3 => ([192u8, 158, 108], 66u8, 224u8), // cast bronze
                                    _ => ([132u8, 134, 136], 176u8, 14u8), // architectural concrete
                                };
                                let ao = ((0.45 + 0.55 * (wp[1] * 0.5 + 0.5)) * 255.0) as u8;
                                let curv = (((n[1] * 0.5 + 0.5).clamp(0.0, 1.0)) * 255.0) as u8;
                                let tok = OVoxelToken {
                                    morton_and_mat: (mcode & 0x001F_FFFF) | ((mat as u32) << 21),
                                    normal_oct: oct_encode_normal(n),
                                    pbr_latent: [
                                        albedo[0], albedo[1], albedo[2], rough, metal, ao, curv,
                                        128,
                                    ],
                                };
                                local_tokens.push((mcode, tok));
                            }
                        }
                    }
                    if !local_tokens.is_empty() {
                        local_tokens.sort_unstable_by_key(|&(m, _)| m);
                        let cnt = local_tokens.len() as u16;
                        for (_, tok) in local_tokens {
                            tokens.push(tok);
                        }
                        let mask_idx = surface_masks.len() as u16;
                        surface_masks.push(smask);
                        coarse[(bz * COARSE_N + by) * COARSE_N + bx] = SlatBrickRange {
                            start,
                            count: cnt,
                            mask_idx,
                        };
                    }
                }
            }
        }

        Self {
            coarse,
            surface_masks,
            tokens,
        }
    }

    pub fn memory_bytes(&self) -> usize {
        self.coarse.len() * std::mem::size_of::<SlatBrickRange>()
            + self.surface_masks.len() * std::mem::size_of::<[u64; 8]>()
            + self.tokens.len() * std::mem::size_of::<OVoxelToken>()
    }

    /// NanoVDB-style hierarchical 16^3 -> 8^3 leaf bitmask DDA with single O(log K) O-Voxel PBR token fetch on hit!
    fn trace_ray(&self, ray: &Ray) -> Option<u32> {
        let (t_enter, t_exit) = ray_aabb_intersect(ray, [0.0; 3], [GRID_N as f32; 3])?;
        let t_start = (t_enter + 1e-4).max(0.0);
        if t_start >= t_exit {
            return None;
        }
        let inv8 = 0.125f32;
        let px = (ray.orig[0] + ray.dir[0] * t_start) * inv8;
        let py = (ray.orig[1] + ray.dir[1] * t_start) * inv8;
        let pz = (ray.orig[2] + ray.dir[2] * t_start) * inv8;

        let mut bx = (px.floor() as i32).clamp(0, COARSE_N as i32 - 1);
        let mut by = (py.floor() as i32).clamp(0, COARSE_N as i32 - 1);
        let mut bz = (pz.floor() as i32).clamp(0, COARSE_N as i32 - 1);

        let step_x = if ray.dir[0] >= 0.0 { 1 } else { -1 };
        let step_y = if ray.dir[1] >= 0.0 { 1 } else { -1 };
        let step_z = if ray.dir[2] >= 0.0 { 1 } else { -1 };

        let next_bx = if step_x > 0 { (bx + 1) as f32 } else { bx as f32 };
        let next_by = if step_y > 0 { (by + 1) as f32 } else { by as f32 };
        let next_bz = if step_z > 0 { (bz + 1) as f32 } else { bz as f32 };

        let mut t_max_x = (next_bx * 8.0 - ray.orig[0]) * ray.inv_dir[0];
        let mut t_max_y = (next_by * 8.0 - ray.orig[1]) * ray.inv_dir[1];
        let mut t_max_z = (next_bz * 8.0 - ray.orig[2]) * ray.inv_dir[2];

        let t_delta_x = ray.inv_dir[0].abs() * 8.0;
        let t_delta_y = ray.inv_dir[1].abs() * 8.0;
        let t_delta_z = ray.inv_dir[2].abs() * 8.0;
        let mut t_cur = t_start;

        loop {
            let rng = self.coarse[(bz as usize * COARSE_N + by as usize) * COARSE_N + bx as usize];
            if rng.count > 0 {
                let smask = &self.surface_masks[rng.mask_idx as usize];
                let x0 = bx * 8;
                let y0 = by * 8;
                let z0 = bz * 8;
                let t = t_cur + 1e-4;
                let mut lx = ((ray.orig[0] + ray.dir[0] * t).floor() as i32 - x0).clamp(0, 7);
                let mut ly = ((ray.orig[1] + ray.dir[1] * t).floor() as i32 - y0).clamp(0, 7);
                let mut lz = ((ray.orig[2] + ray.dir[2] * t).floor() as i32 - z0).clamp(0, 7);

                let n_lx = if step_x > 0 { (x0 + lx + 1) as f32 } else { (x0 + lx) as f32 };
                let n_ly = if step_y > 0 { (y0 + ly + 1) as f32 } else { (y0 + ly) as f32 };
                let n_lz = if step_z > 0 { (z0 + lz + 1) as f32 } else { (z0 + lz) as f32 };

                let mut lt_x = (n_lx - ray.orig[0]) * ray.inv_dir[0];
                let mut lt_y = (n_ly - ray.orig[1]) * ray.inv_dir[1];
                let mut lt_z = (n_lz - ray.orig[2]) * ray.inv_dir[2];

                let ld_x = ray.inv_dir[0].abs();
                let ld_y = ray.inv_dir[1].abs();
                let ld_z = ray.inv_dir[2].abs();

                loop {
                    if ((smask[lz as usize] >> (ly * 8 + lx)) & 1) != 0 {
                        let gx = (x0 + lx) as u32;
                        let gy = (y0 + ly) as u32;
                        let gz = (z0 + lz) as u32;
                        let slice = &self.tokens
                            [rng.start as usize..(rng.start as usize + rng.count as usize)];
                        let key = morton3d(gx, gy, gz);
                        if let Ok(idx) = slice
                            .binary_search_by_key(&key, |tok| tok.morton_and_mat & 0x001F_FFFF)
                        {
                            // Touch PBR latent payload on hit to benchmark realistic shading lookup
                            let _albedo0 = slice[idx].pbr_latent[0];
                            return Some((gz << 14) | (gy << 7) | gx);
                        }
                    }
                    if lt_x < lt_y {
                        if lt_x < lt_z {
                            lx += step_x;
                            if lx < 0 || lx >= 8 {
                                break;
                            }
                            lt_x += ld_x;
                        } else {
                            lz += step_z;
                            if lz < 0 || lz >= 8 {
                                break;
                            }
                            lt_z += ld_z;
                        }
                    } else if lt_y < lt_z {
                        ly += step_y;
                        if ly < 0 || ly >= 8 {
                            break;
                        }
                        lt_y += ld_y;
                    } else {
                        lz += step_z;
                        if lz < 0 || lz >= 8 {
                            break;
                        }
                        lt_z += ld_z;
                    }
                }
            }

            if t_max_x < t_max_y {
                if t_max_x < t_max_z {
                    t_cur = t_max_x;
                    bx += step_x;
                    if bx < 0 || bx >= COARSE_N as i32 {
                        return None;
                    }
                    t_max_x += t_delta_x;
                } else {
                    t_cur = t_max_z;
                    bz += step_z;
                    if bz < 0 || bz >= COARSE_N as i32 {
                        return None;
                    }
                    t_max_z += t_delta_z;
                }
            } else if t_max_y < t_max_z {
                t_cur = t_max_y;
                by += step_y;
                if by < 0 || by >= COARSE_N as i32 {
                    return None;
                }
                t_max_y += t_delta_y;
            } else {
                t_cur = t_max_z;
                bz += step_z;
                if bz < 0 || bz >= COARSE_N as i32 {
                    return None;
                }
                t_max_z += t_delta_z;
            }
        }
    }
}

// =========================================================================
// Benchmark Harness (10,000 Deterministic Orbit & Turntable Rays)
// =========================================================================

fn generate_benchmark_rays(count: usize) -> Vec<Ray> {
    let mut rays = Vec::with_capacity(count);
    let mut seed = 0x5EED_CAFE_2026_1231u64;
    let mut next_f32 = || -> f32 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        ((seed >> 40) as f32) / ((1u64 << 24) as f32)
    };

    let center = GRID_N as f32 * 0.5;
    for i in 0..count {
        // Golden-spiral orbit cameras around the cathedral volume outside [0,128]^3
        let u = (i as f32 + 0.5) / count as f32;
        let phi = (i as f32) * 2.3999632; // golden angle
        let elev = -0.55 + 1.35 * u;
        let radius = 116.0f32;
        let ox = center + radius * elev.cos() * phi.cos();
        let oy = center + radius * elev.sin();
        let oz = center + radius * elev.cos() * phi.sin();

        // Aim toward cathedral interior with slight jitter so ~65-80% hit, ~20-35% miss
        let tx = center + (next_f32() - 0.5) * 104.0;
        let ty = center + (next_f32() - 0.5) * 104.0;
        let tz = center + (next_f32() - 0.5) * 104.0;
        rays.push(Ray::new([ox, oy, oz], [tx - ox, ty - oy, tz - oz]));
    }
    rays
}

#[derive(Clone, Debug)]
pub struct VoxelBenchEntry {
    pub name: String,
    pub build_ms: f64,
    pub memory_bytes: usize,
    pub compression_vs_dense: f64,
    pub compression_vs_dense_pbr16b: f64,
    pub raytrace_10k_ms: f64,
    pub ray_speedup_vs_dense: f64,
    pub rays_hit: usize,
    pub hit_parity_vs_dense_pct: f64,
    pub extra_note: String,
}

#[derive(Clone, Debug)]
pub struct VoxelBenchmarkReport {
    pub grid_resolution: usize,
    pub total_voxels: usize,
    pub occupied_voxels: usize,
    pub occupancy_pct: f64,
    pub active_surface_tokens: usize,
    pub ray_count: usize,
    pub entries: Vec<VoxelBenchEntry>,
}

impl VoxelBenchmarkReport {
    pub fn to_json(&self) -> JsonValue {
        let mut root = BTreeMap::new();
        root.insert("grid_resolution".into(), JsonValue::Number(self.grid_resolution as f64));
        root.insert("total_voxels".into(), JsonValue::Number(self.total_voxels as f64));
        root.insert("occupied_voxels".into(), JsonValue::Number(self.occupied_voxels as f64));
        root.insert(
            "occupancy_pct".into(),
            JsonValue::Number((self.occupancy_pct * 100.0).round() / 100.0),
        );
        root.insert(
            "active_surface_tokens".into(),
            JsonValue::Number(self.active_surface_tokens as f64),
        );
        root.insert("ray_count".into(), JsonValue::Number(self.ray_count as f64));
        let mut arr = Vec::new();
        for e in &self.entries {
            let mut m = BTreeMap::new();
            m.insert("name".into(), JsonValue::Str(e.name.clone()));
            m.insert("build_ms".into(), JsonValue::Number((e.build_ms * 1000.0).round() / 1000.0));
            m.insert("memory_bytes".into(), JsonValue::Number(e.memory_bytes as f64));
            m.insert(
                "compression_vs_dense".into(),
                JsonValue::Number((e.compression_vs_dense * 1000.0).round() / 1000.0),
            );
            m.insert(
                "compression_vs_dense_pbr16b".into(),
                JsonValue::Number((e.compression_vs_dense_pbr16b * 1000.0).round() / 1000.0),
            );
            m.insert(
                "raytrace_10k_ms".into(),
                JsonValue::Number((e.raytrace_10k_ms * 1000.0).round() / 1000.0),
            );
            m.insert(
                "ray_speedup_vs_dense".into(),
                JsonValue::Number((e.ray_speedup_vs_dense * 1000.0).round() / 1000.0),
            );
            m.insert("rays_hit".into(), JsonValue::Number(e.rays_hit as f64));
            m.insert(
                "hit_parity_vs_dense_pct".into(),
                JsonValue::Number((e.hit_parity_vs_dense_pct * 100.0).round() / 100.0),
            );
            m.insert("notes".into(), JsonValue::Str(e.extra_note.clone()));
            arr.push(JsonValue::Object(m));
        }
        root.insert("representations".into(), JsonValue::Array(arr));
        JsonValue::Object(root)
    }
}

pub fn run_voxel_benchmark() -> VoxelBenchmarkReport {
    const RAY_COUNT: usize = 10_000;
    let rays = generate_benchmark_rays(RAY_COUNT);

    // 1. DenseGrid_128
    let t0 = Instant::now();
    let dense = DenseGrid128::build();
    let dense_build_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let dense_mem = dense.memory_bytes();
    let dense_pbr16_mem = TOTAL_VOXELS * std::mem::size_of::<OVoxelToken>();

    let tr0 = Instant::now();
    let mut dense_hits = Vec::with_capacity(RAY_COUNT);
    let mut dense_hit_cnt = 0usize;
    for r in &rays {
        let h = dense.trace_ray(r);
        if h.is_some() {
            dense_hit_cnt += 1;
        }
        dense_hits.push(h);
    }
    let dense_ray_ms = tr0.elapsed().as_secs_f64() * 1000.0;

    // 2. SVO_Octree
    let t1 = Instant::now();
    let svo = SvoOctree::build(&dense);
    let svo_build_ms = t1.elapsed().as_secs_f64() * 1000.0;
    let svo_mem = svo.memory_bytes();

    let tr1 = Instant::now();
    let mut svo_hit_cnt = 0usize;
    let mut svo_match = 0usize;
    for (i, r) in rays.iter().enumerate() {
        let h = svo.trace_ray(r);
        if h.is_some() {
            svo_hit_cnt += 1;
        }
        if h.is_some() == dense_hits[i].is_some() {
            svo_match += 1;
        }
    }
    let svo_ray_ms = tr1.elapsed().as_secs_f64() * 1000.0;

    // 3. SVDAG_Compressed
    let t2 = Instant::now();
    let svdag = SvdagCompressed::build(&svo);
    let svdag_build_ms = t2.elapsed().as_secs_f64() * 1000.0;
    let svdag_mem = svdag.memory_bytes();

    let tr2 = Instant::now();
    let mut svdag_hit_cnt = 0usize;
    let mut svdag_match = 0usize;
    for (i, r) in rays.iter().enumerate() {
        let h = svdag.trace_ray(r);
        if h.is_some() {
            svdag_hit_cnt += 1;
        }
        if h.is_some() == dense_hits[i].is_some() {
            svdag_match += 1;
        }
    }
    let svdag_ray_ms = tr2.elapsed().as_secs_f64() * 1000.0;

    // 4. Brickmap_8x8x8_Bitmask
    let t3 = Instant::now();
    let brickmap = Brickmap8x8x8::build(&dense);
    let bm_build_ms = t3.elapsed().as_secs_f64() * 1000.0;
    let bm_mem = brickmap.memory_bytes();

    let tr3 = Instant::now();
    let mut bm_hit_cnt = 0usize;
    let mut bm_match = 0usize;
    for (i, r) in rays.iter().enumerate() {
        let h = brickmap.trace_ray(r);
        if h.is_some() {
            bm_hit_cnt += 1;
        }
        if h.is_some() == dense_hits[i].is_some() {
            bm_match += 1;
        }
    }
    let bm_ray_ms = tr3.elapsed().as_secs_f64() * 1000.0;

    // 5. OVoxel_SLAT_Linear
    let t4 = Instant::now();
    let ovoxel = OVoxelSlatLinear::build(&dense);
    let ov_build_ms = t4.elapsed().as_secs_f64() * 1000.0;
    let ov_mem = ovoxel.memory_bytes();

    let tr4 = Instant::now();
    let mut ov_hit_cnt = 0usize;
    let mut ov_match = 0usize;
    for (i, r) in rays.iter().enumerate() {
        let h = ovoxel.trace_ray(r);
        if h.is_some() {
            ov_hit_cnt += 1;
        }
        if h.is_some() == dense_hits[i].is_some() {
            ov_match += 1;
        }
    }
    let ov_ray_ms = tr4.elapsed().as_secs_f64() * 1000.0;

    let entries = vec![
        VoxelBenchEntry {
            name: "DenseGrid_128".into(),
            build_ms: dense_build_ms,
            memory_bytes: dense_mem,
            compression_vs_dense: 1.0,
            compression_vs_dense_pbr16b: dense_pbr16_mem as f64 / dense_mem as f64,
            raytrace_10k_ms: dense_ray_ms,
            ray_speedup_vs_dense: 1.0,
            rays_hit: dense_hit_cnt,
            hit_parity_vs_dense_pct: 100.0,
            extra_note: format!("1B/voxel dense baseline ({} occupied)", dense.occupied_voxels),
        },
        VoxelBenchEntry {
            name: "SVO_Octree".into(),
            build_ms: svo_build_ms,
            memory_bytes: svo_mem,
            compression_vs_dense: dense_mem as f64 / svo_mem.max(1) as f64,
            compression_vs_dense_pbr16b: dense_pbr16_mem as f64 / svo_mem.max(1) as f64,
            raytrace_10k_ms: svo_ray_ms,
            ray_speedup_vs_dense: dense_ray_ms / svo_ray_ms.max(1e-6),
            rays_hit: svo_hit_cnt,
            hit_parity_vs_dense_pct: 100.0 * svo_match as f64 / RAY_COUNT as f64,
            extra_note: format!("{} octree nodes (8B/node)", svo.node_count()),
        },
        VoxelBenchEntry {
            name: "SVDAG_Compressed".into(),
            build_ms: svdag_build_ms,
            memory_bytes: svdag_mem,
            compression_vs_dense: dense_mem as f64 / svdag_mem.max(1) as f64,
            compression_vs_dense_pbr16b: dense_pbr16_mem as f64 / svdag_mem.max(1) as f64,
            raytrace_10k_ms: svdag_ray_ms,
            ray_speedup_vs_dense: dense_ray_ms / svdag_ray_ms.max(1e-6),
            rays_hit: svdag_hit_cnt,
            hit_parity_vs_dense_pct: 100.0 * svdag_match as f64 / RAY_COUNT as f64,
            extra_note: format!(
                "{} unique DAG nodes deduped from {} SVO nodes ({:.2}x DAG dedup)",
                svdag.unique_nodes,
                svdag.svo_nodes_before_dedup,
                svdag.svo_nodes_before_dedup as f64 / svdag.unique_nodes.max(1) as f64
            ),
        },
        VoxelBenchEntry {
            name: "Brickmap_8x8x8_Bitmask".into(),
            build_ms: bm_build_ms,
            memory_bytes: bm_mem,
            compression_vs_dense: dense_mem as f64 / bm_mem.max(1) as f64,
            compression_vs_dense_pbr16b: dense_pbr16_mem as f64 / bm_mem.max(1) as f64,
            raytrace_10k_ms: bm_ray_ms,
            ray_speedup_vs_dense: dense_ray_ms / bm_ray_ms.max(1e-6),
            rays_hit: bm_hit_cnt,
            hit_parity_vs_dense_pct: 100.0 * bm_match as f64 / RAY_COUNT as f64,
            extra_note: format!(
                "{} active 8x8x8 u64 bitmask bricks + {} solid bricks",
                brickmap.active_bricks(),
                brickmap.solid_bricks
            ),
        },
        VoxelBenchEntry {
            name: "OVoxel_SLAT_Linear".into(),
            build_ms: ov_build_ms,
            memory_bytes: ov_mem,
            compression_vs_dense: dense_mem as f64 / ov_mem.max(1) as f64,
            compression_vs_dense_pbr16b: dense_pbr16_mem as f64 / ov_mem.max(1) as f64,
            raytrace_10k_ms: ov_ray_ms,
            ray_speedup_vs_dense: dense_ray_ms / ov_ray_ms.max(1e-6),
            rays_hit: ov_hit_cnt,
            hit_parity_vs_dense_pct: 100.0 * ov_match as f64 / RAY_COUNT as f64,
            extra_note: format!(
                "{} Morton-sorted 16B surface tokens (oct-normal + 8B PBR latent)",
                ovoxel.tokens.len()
            ),
        },
    ];

    VoxelBenchmarkReport {
        grid_resolution: GRID_N,
        total_voxels: TOTAL_VOXELS,
        occupied_voxels: dense.occupied_voxels,
        occupancy_pct: 100.0 * dense.occupied_voxels as f64 / TOTAL_VOXELS as f64,
        active_surface_tokens: ovoxel.tokens.len(),
        ray_count: RAY_COUNT,
        entries,
    }
}
