// teleion-guard-rs: Zero-dependency Multi-Threaded Rust Directed Anti-Cartoon Guarding Loop
// Full 6-Node DAG rewrite of anti_cartoon_guard_graph.py + HumanLang (.humanlang) contract engine.
// Nodes:
//   N1_GEOMETRY_SILHOUETTE      : 12-bin & 8-bin Sobel orientation entropy + cardinal-axis box ratio
//   N2_MULTISCALE_TEXTURE_SPEC  : Exact 8-bit Shannon entropy, 2D Radix-2 FFT 1/f^beta radial PSD,
//                                 3-octave Macro/Meso/Micro Laplacian RMS via teleion_core::optics
//   N3_BLOCKY_FLAT_DETECTOR     : Local variance flat-blocky & plastic ratios + tile color diversity
//   N4_OKLAB_CHROMA_OPTICS      : Exact OKLab P50/P90/P99 chroma via teleion_core::color,
//                                 specular P99/P50 dynamic tail, filmic toe/highlight anchor
//   N5_CONTACT_OCCLUSION        : Lower-half crevice/shadow grounding contrast + Sobel edge density
//   N6_GUARD_ROUTER             : Calibrated composite 0..100, 6 critical flags, PASS/WARN/REJECT,
//                                 prescriptive mutation edges, HumanLang contract & ledger rollback.

use std::collections::{BTreeMap, HashMap};
use std::env;
use std::f64::consts::PI;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::process;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use teleion_core::color::{luma_rec709, oklab_chroma, srgb_to_oklab};
use teleion_core::json::JsonValue;
use teleion_core::optics::box_blur_plane;
use teleion_core::png_io::{decode_png_bytes, encode_png_bytes, load_image, ImageBuf};

const DEFAULT_MAX_WIDTH: usize = 768;

// ---------------------------------------------------------------------------
// Utility Helpers
// ---------------------------------------------------------------------------

#[inline]
fn clamp01(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}

#[inline]
fn round_n(v: f64, places: i32) -> f64 {
    let f = 10f64.powi(places);
    (v * f).round() / f
}

fn utc_iso8601_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    // Civil date from Unix days (Howard Hinnant algorithm)
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let yr = if m <= 2 { y + 1 } else { y };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}+00:00", yr, m, d, hh, mm, ss)
}

/// Sanitizer-safe portable path: emit basename only (never leaks user home directories).
fn portable_image_name(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown.png")
        .to_string()
}

fn portable_label(path: &Path, explicit: Option<&str>) -> String {
    if let Some(l) = explicit {
        return l.to_string();
    }
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("frame")
        .to_string()
}

/// Exact O(N) linear-interpolated percentile matching numpy.percentile(a, q).
/// Computes multiple percentiles in a single descending-order partition pass.
fn percentiles_f64(data: &[f64], qs: &[f64]) -> Vec<f64> {
    if data.is_empty() {
        return vec![0.0; qs.len()];
    }
    let mut buf = data.to_vec();
    let n = buf.len();
    let mut indexed: Vec<(usize, f64)> = qs.iter().copied().enumerate().collect();
    // Process highest percentile first so each subsequent select works on a smaller prefix!
    indexed.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut out = vec![0.0f64; qs.len()];
    let mut upper_bound = n;
    for (orig_idx, q) in indexed {
        let pos = (q.clamp(0.0, 100.0) / 100.0) * ((n - 1) as f64);
        let lo = (pos.floor() as usize).min(n - 1);
        let hi = (pos.ceil() as usize).min(n - 1);
        let frac = pos - (lo as f64);
        let slice_end = upper_bound.max(hi + 1).min(n);
        let slice = &mut buf[..slice_end];
        let (_, lo_val_ref, after_lo) = slice.select_nth_unstable_by(lo, |a, b| a.total_cmp(b));
        let lo_val = *lo_val_ref;
        let val = if hi == lo {
            lo_val
        } else {
            let hi_val = after_lo
                .iter()
                .copied()
                .fold(f64::INFINITY, f64::min);
            lo_val + (hi_val - lo_val) * frac
        };
        out[orig_idx] = val;
        upper_bound = lo + 1;
    }
    out
}

// ---------------------------------------------------------------------------
// Separable Multi-Threaded Lanczos-3 Resizer (matches PIL LANCZOS)
// ---------------------------------------------------------------------------

#[inline]
fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        1.0
    } else {
        let px = PI * x;
        px.sin() / px
    }
}

#[inline]
fn lanczos3(x: f64) -> f64 {
    let ax = x.abs();
    if ax < 3.0 {
        sinc(ax) * sinc(ax / 3.0)
    } else {
        0.0
    }
}

struct TapWeights {
    start: usize,
    weights: Vec<f32>,
}

fn build_lanczos_taps(src_len: usize, dst_len: usize) -> Vec<TapWeights> {
    let scale = (src_len as f64) / (dst_len as f64);
    let filter_scale = scale.max(1.0);
    let support = 3.0 * filter_scale;
    let mut taps = Vec::with_capacity(dst_len);

    for dst_i in 0..dst_len {
        let center = (dst_i as f64 + 0.5) * scale - 0.5;
        let left = (center - support).floor().max(0.0) as isize;
        let right = (center + support).ceil().min((src_len - 1) as f64) as isize;
        let mut w_sum = 0.0f64;
        let mut raw = Vec::with_capacity((right - left + 1).max(1) as usize);
        for s in left..=right {
            let w = lanczos3((s as f64 - center) / filter_scale);
            raw.push(w);
            w_sum += w;
        }
        let inv = if w_sum.abs() > 1e-12 { 1.0 / w_sum } else { 1.0 };
        let weights = raw.into_iter().map(|w| (w * inv) as f32).collect();
        taps.push(TapWeights {
            start: left as usize,
            weights,
        });
    }
    taps
}

fn resize_lanczos3(src: &ImageBuf, dst_w: usize, dst_h: usize, parallel: bool) -> ImageBuf {
    if src.width == dst_w && src.height == dst_h {
        return src.clone();
    }
    let threads = if parallel {
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .min(8)
    } else {
        1
    };

    // Horizontal pass: src (src_w x src_h) -> tmp (dst_w x src_h)
    let h_taps = build_lanczos_taps(src.width, dst_w);
    let mut tmp = vec![0.0f32; dst_w * src.height * 3];
    let rows_per_h = (src.height + threads - 1) / threads;
    let src_w = src.width;
    let src_data = &src.data;
    let h_taps_ref = &h_taps;

    std::thread::scope(|s| {
        for (ti, chunk) in tmp.chunks_mut(rows_per_h * dst_w * 3).enumerate() {
            let y0 = ti * rows_per_h;
            s.spawn(move || {
                let rows = chunk.len() / (dst_w * 3);
                for ly in 0..rows {
                    let sy = y0 + ly;
                    let src_row = &src_data[sy * src_w * 3..(sy + 1) * src_w * 3];
                    let dst_row = &mut chunk[ly * dst_w * 3..(ly + 1) * dst_w * 3];
                    for (dx, tap) in h_taps_ref.iter().enumerate() {
                        let mut r = 0.0f32;
                        let mut g = 0.0f32;
                        let mut b = 0.0f32;
                        let base = tap.start * 3;
                        for (k, &w) in tap.weights.iter().enumerate() {
                            let off = base + k * 3;
                            r += src_row[off] * w;
                            g += src_row[off + 1] * w;
                            b += src_row[off + 2] * w;
                        }
                        let doff = dx * 3;
                        dst_row[doff] = r.clamp(0.0, 1.0);
                        dst_row[doff + 1] = g.clamp(0.0, 1.0);
                        dst_row[doff + 2] = b.clamp(0.0, 1.0);
                    }
                }
            });
        }
    });

    // Vertical pass: tmp (dst_w x src_h) -> out (dst_w x dst_h)
    let v_taps = build_lanczos_taps(src.height, dst_h);
    let mut out = ImageBuf::new(dst_w, dst_h);
    let rows_per_v = (dst_h + threads - 1) / threads;
    let tmp_ref = &tmp;
    let v_taps_ref = &v_taps;

    std::thread::scope(|s| {
        for (ti, chunk) in out.data.chunks_mut(rows_per_v * dst_w * 3).enumerate() {
            let y0 = ti * rows_per_v;
            s.spawn(move || {
                let rows = chunk.len() / (dst_w * 3);
                for ly in 0..rows {
                    let dy = y0 + ly;
                    let tap = &v_taps_ref[dy];
                    let dst_row = &mut chunk[ly * dst_w * 3..(ly + 1) * dst_w * 3];
                    for dx in 0..dst_w {
                        let mut r = 0.0f32;
                        let mut g = 0.0f32;
                        let mut b = 0.0f32;
                        let x3 = dx * 3;
                        for (k, &w) in tap.weights.iter().enumerate() {
                            let off = (tap.start + k) * dst_w * 3 + x3;
                            r += tmp_ref[off] * w;
                            g += tmp_ref[off + 1] * w;
                            b += tmp_ref[off + 2] * w;
                        }
                        dst_row[x3] = r.clamp(0.0, 1.0);
                        dst_row[x3 + 1] = g.clamp(0.0, 1.0);
                        dst_row[x3 + 2] = b.clamp(0.0, 1.0);
                    }
                }
            });
        }
    });

    out
}

// ---------------------------------------------------------------------------
// 2D Radix-2 Cooley-Tukey FFT & Radial 1/f^beta PSD Slope
// ---------------------------------------------------------------------------

fn fft_1d_radix2(buf: &mut [(f64, f64)], bitrev: &[usize], twiddles: &[(f64, f64)], inverse: bool) {
    let n = buf.len();
    debug_assert!(n.is_power_of_two());
    if n <= 1 {
        return;
    }

    for i in 0..n {
        let j = bitrev[i];
        if i < j {
            buf.swap(i, j);
        }
    }

    let mut len = 2usize;
    let mut tw_off = 0usize;
    while len <= n {
        let half = len >> 1;
        let tw = &twiddles[tw_off..tw_off + half];
        let mut i = 0usize;
        while i < n {
            for k in 0..half {
                let u = buf[i + k];
                let v = buf[i + k + half];
                let (wr, wi) = tw[k];
                let vr = v.0 * wr - v.1 * wi;
                let vi = v.0 * wi + v.1 * wr;
                buf[i + k] = (u.0 + vr, u.1 + vi);
                buf[i + k + half] = (u.0 - vr, u.1 - vi);
            }
            i += len;
        }
        tw_off += half;
        len <<= 1;
    }

    if inverse {
        let inv_n = 1.0 / (n as f64);
        for c in buf.iter_mut() {
            c.0 *= inv_n;
            c.1 *= inv_n;
        }
    }
}

fn build_fft_tables(n: usize, inverse: bool) -> (Vec<usize>, Vec<(f64, f64)>) {
    let mut bitrev = vec![0usize; n];
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while (j & bit) != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        bitrev[i] = j;
    }
    let sign = if inverse { 1.0 } else { -1.0 };
    let mut twiddles = Vec::with_capacity(n);
    let mut len = 2usize;
    while len <= n {
        let half = len >> 1;
        let ang_step = sign * 2.0 * PI / (len as f64);
        for k in 0..half {
            let a = ang_step * (k as f64);
            twiddles.push((a.cos(), a.sin()));
        }
        len <<= 1;
    }
    (bitrev, twiddles)
}

fn fft_2d_radix2(grid: &mut [(f64, f64)], n: usize, inverse: bool, parallel: bool) {
    debug_assert!(n.is_power_of_two() && grid.len() == n * n);
    let (bitrev, twiddles) = build_fft_tables(n, inverse);
    let bitrev_ref = &bitrev;
    let tw_ref = &twiddles;
    let threads = if parallel { 2usize } else { 1usize };
    let rows_per = (n + threads - 1) / threads;

    // 1. Row FFTs
    if threads == 1 {
        for row in grid.chunks_exact_mut(n) {
            fft_1d_radix2(row, bitrev_ref, tw_ref, inverse);
        }
    } else {
        std::thread::scope(|s| {
            for chunk in grid.chunks_mut(rows_per * n) {
                s.spawn(move || {
                    for row in chunk.chunks_exact_mut(n) {
                        fft_1d_radix2(row, bitrev_ref, tw_ref, inverse);
                    }
                });
            }
        });
    }

    // 2. Cache-blocked in-place transpose (32x32 tiles)
    const TILE: usize = 32;
    let mut ty = 0;
    while ty < n {
        let ty_end = (ty + TILE).min(n);
        let mut tx = ty;
        while tx < n {
            let tx_end = (tx + TILE).min(n);
            if ty == tx {
                for y in ty..ty_end {
                    for x in (y + 1)..tx_end {
                        grid.swap(y * n + x, x * n + y);
                    }
                }
            } else {
                for y in ty..ty_end {
                    for x in tx..tx_end {
                        grid.swap(y * n + x, x * n + y);
                    }
                }
            }
            tx += TILE;
        }
        ty += TILE;
    }

    // 3. Column FFTs (now contiguous rows)
    if threads == 1 {
        for row in grid.chunks_exact_mut(n) {
            fft_1d_radix2(row, bitrev_ref, tw_ref, inverse);
        }
    } else {
        std::thread::scope(|s| {
            for chunk in grid.chunks_mut(rows_per * n) {
                s.spawn(move || {
                    for row in chunk.chunks_exact_mut(n) {
                        fft_1d_radix2(row, bitrev_ref, tw_ref, inverse);
                    }
                });
            }
        });
    }

    // 4. Transpose back only when spatial layout matters (inverse FFT)
    if inverse {
        for y in 0..n {
            for x in (y + 1)..n {
                grid.swap(y * n + x, x * n + y);
            }
        }
    }
}

/// Radial 2D Radix-2 FFT 1/f^beta spectral slope on central Hann-windowed square crop.
fn compute_spectral_beta(luma01: &[f64], w: usize, h: usize, parallel: bool) -> f64 {
    let side = h.min(w).min(512);
    if side < 32 {
        return 2.0;
    }
    let y0 = (h - side) / 2;
    let x0 = (w - side) / 2;

    let mut mean = 0.0f64;
    for dy in 0..side {
        let row = (y0 + dy) * w + x0;
        for dx in 0..side {
            mean += luma01[row + dx];
        }
    }
    mean /= (side * side) as f64;

    let mut hann = vec![0.0f64; side];
    let denom = (side - 1).max(1) as f64;
    for i in 0..side {
        hann[i] = 0.5 * (1.0 - (2.0 * PI * (i as f64) / denom).cos());
    }

    // Next power of 2 up to 512 (exact 512x512 Radix-2 for 432x432 or 512x512 crops)
    let fft_n = side.next_power_of_two().min(512);
    let mut grid = vec![(0.0f64, 0.0f64); fft_n * fft_n];
    for dy in 0..side {
        let wy = hann[dy];
        let src_row = (y0 + dy) * w + x0;
        let dst_row = dy * fft_n;
        for dx in 0..side {
            let val = (luma01[src_row + dx] - mean) * wy * hann[dx];
            grid[dst_row + dx] = (val, 0.0);
        }
    }

    fft_2d_radix2(&mut grid, fft_n, false, parallel);

    let r_min = 4usize;
    let r_max = (side / 2).saturating_sub(4);
    if r_max <= r_min + 2 {
        return 2.0;
    }
    let mut radial_sum = vec![0.0f64; side];
    let mut radial_cnt = vec![0u64; side];
    let freq_scale = (side as f64) / (fft_n as f64);
    let half_fft = (fft_n / 2) as isize;

    for ky in 0..fft_n {
        let sy = if (ky as isize) <= half_fft {
            ky as isize
        } else {
            (ky as isize) - (fft_n as isize)
        };
        let sy2 = (sy * sy) as f64;
        let row_off = ky * fft_n;
        for kx in 0..fft_n {
            let sx = if (kx as isize) <= half_fft {
                kx as isize
            } else {
                (kx as isize) - (fft_n as isize)
            };
            let r = ((sy2 + (sx * sx) as f64).sqrt() * freq_scale) as usize;
            if r >= r_min && r < r_max {
                let c = grid[row_off + kx];
                let psd = c.0 * c.0 + c.1 * c.1 + 1e-12;
                radial_sum[r] += psd;
                radial_cnt[r] += 1;
            }
        }
    }

    // Ordinary least squares regression of log10(power) vs log10(radius)
    let mut sum_x = 0.0f64;
    let mut sum_y = 0.0f64;
    let mut sum_xx = 0.0f64;
    let mut sum_xy = 0.0f64;
    let mut n_pts = 0.0f64;
    for r in r_min..r_max {
        if radial_cnt[r] > 0 {
            let power = (radial_sum[r] / (radial_cnt[r] as f64)).max(1e-12);
            let lx = (r as f64).log10();
            let ly = power.log10();
            sum_x += lx;
            sum_y += ly;
            sum_xx += lx * lx;
            sum_xy += lx * ly;
            n_pts += 1.0;
        }
    }
    if n_pts < 2.0 {
        return 2.0;
    }
    let denom_ls = n_pts * sum_xx - sum_x * sum_x;
    if denom_ls.abs() < 1e-12 {
        return 2.0;
    }
    let slope = (n_pts * sum_xy - sum_x * sum_y) / denom_ls;
    -slope
}

// ---------------------------------------------------------------------------
// Node N1 + N5: Sobel Gradients, Orientation Entropy, Contact Occlusion
// ---------------------------------------------------------------------------

struct N1N5Metrics {
    orientation_entropy_bits: f64,
    orientation_entropy_8bin_bits: f64,
    cardinal_axis_ratio: f64,
    sobel_edge_density: f64,
    sobel_mean_grad: f64,
    contact_contrast: f64,
    lower_p10: f64,
    lower_edge_density: f64,
}

fn compute_n1_n5(luma01: &[f64], luma255: &[f64], w: usize, h: usize, parallel: bool) -> N1N5Metrics {
    let n = w * h;
    let mut gx = vec![0.0f64; n];
    let mut gy = vec![0.0f64; n];
    let mut mag = vec![0.0f64; n];

    let threads = if parallel { 2usize } else { 1usize };
    let rows_per = (h + threads - 1) / threads;

    std::thread::scope(|s| {
        let mut gx_rem = gx.as_mut_slice();
        let mut gy_rem = gy.as_mut_slice();
        let mut mag_rem = mag.as_mut_slice();
        for ti in 0..threads {
            let y0 = ti * rows_per;
            if y0 >= h {
                break;
            }
            let take_rows = rows_per.min(h - y0);
            let take_len = take_rows * w;
            let (gx_c, gx_rest) = gx_rem.split_at_mut(take_len);
            let (gy_c, gy_rest) = gy_rem.split_at_mut(take_len);
            let (mag_c, mag_rest) = mag_rem.split_at_mut(take_len);
            gx_rem = gx_rest;
            gy_rem = gy_rest;
            mag_rem = mag_rest;

            s.spawn(move || {
                for ly in 0..take_rows {
                    let y = y0 + ly;
                    let ym = y.saturating_sub(1);
                    let yp = (y + 1).min(h - 1);
                    let r_m = ym * w;
                    let r_0 = y * w;
                    let r_p = yp * w;
                    let dst_row = ly * w;
                    for x in 0..w {
                        let xm = x.saturating_sub(1);
                        let xp = (x + 1).min(w - 1);
                        let p00 = luma01[r_m + xm];
                        let p01 = luma01[r_m + x];
                        let p02 = luma01[r_m + xp];
                        let p10 = luma01[r_0 + xm];
                        let p12 = luma01[r_0 + xp];
                        let p20 = luma01[r_p + xm];
                        let p21 = luma01[r_p + x];
                        let p22 = luma01[r_p + xp];

                        let dx = (-p00 + p02 - 2.0 * p10 + 2.0 * p12 - p20 + p22) * 0.25;
                        let dy = (-p00 - 2.0 * p01 - p02 + p20 + 2.0 * p21 + p22) * 0.25;
                        let m = (dx * dx + dy * dy).sqrt();
                        gx_c[dst_row + x] = dx;
                        gy_c[dst_row + x] = dy;
                        mag_c[dst_row + x] = m;
                    }
                }
            });
        }
    });

    let thr = percentiles_f64(&mag, &[80.0])[0].max(0.025);
    let mut hist12 = [0u64; 12];
    let mut hist8 = [0u64; 8];
    let mut strong_cnt = 0u64;
    let mut cardinal_cnt = 0u64;
    let mut edge_cnt = 0u64;
    let mut sum_mag = 0.0f64;

    for i in 0..n {
        let m = mag[i];
        sum_mag += m;
        if m > 0.045 {
            edge_cnt += 1;
        }
        if m >= thr {
            strong_cnt += 1;
            let deg = gy[i].atan2(gx[i]).to_degrees().rem_euclid(180.0);
            let b12 = ((deg / 15.0) as usize).min(11);
            let b8 = ((deg / 22.5) as usize).min(7);
            hist12[b12] += 1;
            hist8[b8] += 1;
            if deg <= 7.5 || deg >= 172.5 || (deg >= 82.5 && deg <= 97.5) {
                cardinal_cnt += 1;
            }
        }
    }

    let (orient_h12, orient_h8, cardinal_ratio, sobel_edge_density) = if strong_cnt < 50 {
        (0.0, 0.0, 1.0, 0.0)
    } else {
        let sc = strong_cnt as f64;
        let h12: f64 = hist12
            .iter()
            .filter(|&&c| c > 0)
            .map(|&c| {
                let p = (c as f64) / sc;
                -p * p.log2()
            })
            .sum();
        let h8: f64 = hist8
            .iter()
            .filter(|&&c| c > 0)
            .map(|&c| {
                let p = (c as f64) / sc;
                -p * p.log2()
            })
            .sum();
        (
            h12,
            h8,
            (cardinal_cnt as f64) / sc,
            (edge_cnt as f64) / (n.max(1) as f64),
        )
    };

    // Lower-half contact occlusion & crevice grounding (y >= h / 2)
    let lower_start = (h / 2) * w;
    let lower_luma = &luma255[lower_start..];
    let lower_mag = &mag[lower_start..];
    let lp = percentiles_f64(lower_luma, &[10.0, 90.0]);
    let lower_p10 = lp[0];
    let lower_p90 = lp[1];
    let contact_contrast = (lower_p90 - lower_p10) / 255.0;
    let lower_edge_cnt = lower_mag.iter().filter(|&&m| m > 0.04).count();
    let lower_edge_density = (lower_edge_cnt as f64) / (lower_mag.len().max(1) as f64);

    N1N5Metrics {
        orientation_entropy_bits: orient_h12,
        orientation_entropy_8bin_bits: orient_h8,
        cardinal_axis_ratio: cardinal_ratio,
        sobel_edge_density,
        sobel_mean_grad: sum_mag / (n.max(1) as f64),
        contact_contrast,
        lower_p10,
        lower_edge_density,
    }
}

// ---------------------------------------------------------------------------
// Node N2: Exact 8-bit Shannon Entropy & 3-Octave Laplacian RMS
// ---------------------------------------------------------------------------

fn compute_shannon_entropy_bits(luma255: &[f64]) -> f64 {
    if luma255.is_empty() {
        return 0.0;
    }
    let mut hist = [0u64; 256];
    for &v in luma255 {
        let bin = (v.floor() as isize).clamp(0, 255) as usize;
        hist[bin] += 1;
    }
    let n = luma255.len() as f64;
    let mut h = 0.0f64;
    for &c in &hist {
        if c > 0 {
            let p = (c as f64) / n;
            h -= p * p.log2();
        }
    }
    h
}

/// 3-octave Macro/Meso/Micro Laplacian RMS using teleion_core::optics::box_blur_plane.
fn compute_multiscale_laplacian_bands(
    luma255: &[f64],
    w: usize,
    h: usize,
    parallel: bool,
) -> (f64, f64, f64) {
    let n = w * h;
    // Match PIL uint8 gray quantization for exact parity with anti_cartoon_guard_graph.py
    let mut base = vec![0.0f32; n];
    for i in 0..n {
        let q = luma255[i].clamp(0.0, 255.0) as u8;
        base[i] = (q as f32) / 255.0;
    }
    let base_ref = &base;
    let (b_micro, b_meso, b_macro) = if parallel {
        std::thread::scope(|s| {
            let h_micro = s.spawn(|| {
                let a = box_blur_plane(base_ref, w, h, 1);
                box_blur_plane(&a, w, h, 1)
            });
            let h_meso = s.spawn(|| {
                let a = box_blur_plane(base_ref, w, h, 3);
                let b = box_blur_plane(&a, w, h, 3);
                box_blur_plane(&b, w, h, 3)
            });
            let h_macro = s.spawn(|| {
                let a = box_blur_plane(base_ref, w, h, 10);
                let b = box_blur_plane(&a, w, h, 9);
                box_blur_plane(&b, w, h, 9)
            });
            (
                h_micro.join().unwrap(),
                h_meso.join().unwrap(),
                h_macro.join().unwrap(),
            )
        })
    } else {
        let m1 = box_blur_plane(base_ref, w, h, 1);
        let b_micro = box_blur_plane(&m1, w, h, 1);
        let me1 = box_blur_plane(base_ref, w, h, 3);
        let me2 = box_blur_plane(&me1, w, h, 3);
        let b_meso = box_blur_plane(&me2, w, h, 3);
        let ma1 = box_blur_plane(base_ref, w, h, 10);
        let ma2 = box_blur_plane(&ma1, w, h, 9);
        let b_macro = box_blur_plane(&ma2, w, h, 9);
        (b_micro, b_meso, b_macro)
    };

    let mut s_micro = 0.0f64;
    let mut s_meso = 0.0f64;
    let mut s_macro = 0.0f64;
    for i in 0..n {
        let d1 = (base[i] - b_micro[i]) as f64;
        let d2 = (b_micro[i] - b_meso[i]) as f64;
        let d3 = (b_meso[i] - b_macro[i]) as f64;
        s_micro += d1 * d1;
        s_meso += d2 * d2;
        s_macro += d3 * d3;
    }
    let nf = n.max(1) as f64;
    ((s_micro / nf).sqrt(), (s_meso / nf).sqrt(), (s_macro / nf).sqrt())
}

// ---------------------------------------------------------------------------
// Node N3: Blocky / Flat-Shaded Region Detector & Tile Color Diversity
// ---------------------------------------------------------------------------

/// Separable O(N) cache-friendly row-major f64 edge-padded box mean (immune to f32 cancellation).
fn box_mean_f64(src: &[f64], w: usize, h: usize, k: usize) -> Vec<f64> {
    let pad = k / 2;
    let r = pad as isize;
    let inv_diam = 1.0 / ((2 * pad + 1) as f64);
    let mut tmp = vec![0.0f64; w * h];
    let mut dst = vec![0.0f64; w * h];

    // Horizontal pass via O(N) sliding window in f64
    for y in 0..h {
        let row = &src[y * w..(y + 1) * w];
        let out_row = &mut tmp[y * w..(y + 1) * w];
        let mut acc = 0.0f64;
        for dx in -r..=r {
            let sx = dx.clamp(0, (w - 1) as isize) as usize;
            acc += row[sx];
        }
        out_row[0] = acc * inv_diam;
        for x in 1..w {
            let rem_x = (x as isize - 1 - r).clamp(0, (w - 1) as isize) as usize;
            let add_x = (x as isize + r).clamp(0, (w - 1) as isize) as usize;
            acc += row[add_x] - row[rem_x];
            out_row[x] = acc * inv_diam;
        }
    }

    // Vertical pass in row-major order (100% sequential L1 cache access, SIMD-friendly)
    let mut acc = vec![0.0f64; w];
    for dy in -r..=r {
        let sy = dy.clamp(0, (h - 1) as isize) as usize;
        let row = &tmp[sy * w..(sy + 1) * w];
        for x in 0..w {
            acc[x] += row[x];
        }
    }
    for x in 0..w {
        dst[x] = acc[x] * inv_diam;
    }
    for y in 1..h {
        let rem_y = (y as isize - 1 - r).clamp(0, (h - 1) as isize) as usize;
        let add_y = (y as isize + r).clamp(0, (h - 1) as isize) as usize;
        let rem_row = &tmp[rem_y * w..(rem_y + 1) * w];
        let add_row = &tmp[add_y * w..(add_y + 1) * w];
        let dst_row = &mut dst[y * w..(y + 1) * w];
        for x in 0..w {
            acc[x] += add_row[x] - rem_row[x];
            dst_row[x] = acc[x] * inv_diam;
        }
    }
    dst
}

struct N3Metrics {
    flat_blocky_ratio: f64,
    flat_blocky_ratio_15x15: f64,
    plastic_patch_ratio: f64,
    mean_local_luma_std: f64,
    mean_tile_color_diversity: f64,
}

fn compute_n3_blocky(img: &ImageBuf, luma255: &[f64], parallel: bool) -> N3Metrics {
    let w = img.width;
    let h = img.height;
    let n = w * h;

    let mut l2 = vec![0.0f64; n];
    let mut rg = vec![0.0f64; n];
    let mut rg2 = vec![0.0f64; n];
    let mut yb = vec![0.0f64; n];
    let mut yb2 = vec![0.0f64; n];

    for i in 0..n {
        let l = luma255[i];
        l2[i] = l * l;
        let r = (img.data[i * 3] as f64) * 255.0;
        let g = (img.data[i * 3 + 1] as f64) * 255.0;
        let b = (img.data[i * 3 + 2] as f64) * 255.0;
        let drg = r - g;
        let dyb = 0.5 * (r + g) - b;
        rg[i] = drg;
        rg2[i] = drg * drg;
        yb[i] = dyb;
        yb2[i] = dyb * dyb;
    }

    let (ml, ml2, mrg, mrg2, myb, myb2, ml15, ml2_15) = if parallel {
        std::thread::scope(|s| {
            let h1 = s.spawn(|| {
                (
                    box_mean_f64(luma255, w, h, 9),
                    box_mean_f64(&l2, w, h, 9),
                    box_mean_f64(luma255, w, h, 15),
                    box_mean_f64(&l2, w, h, 15),
                )
            });
            let h2 = s.spawn(|| {
                (
                    box_mean_f64(&rg, w, h, 9),
                    box_mean_f64(&rg2, w, h, 9),
                    box_mean_f64(&yb, w, h, 9),
                    box_mean_f64(&yb2, w, h, 9),
                )
            });
            let (a, b, c, d) = h1.join().unwrap();
            let (e, f, g, hh) = h2.join().unwrap();
            (a, b, e, f, g, hh, c, d)
        })
    } else {
        (
            box_mean_f64(luma255, w, h, 9),
            box_mean_f64(&l2, w, h, 9),
            box_mean_f64(&rg, w, h, 9),
            box_mean_f64(&rg2, w, h, 9),
            box_mean_f64(&yb, w, h, 9),
            box_mean_f64(&yb2, w, h, 9),
            box_mean_f64(luma255, w, h, 15),
            box_mean_f64(&l2, w, h, 15),
        )
    };

    let mut vis_cnt = 0u64;
    let mut flat_cnt = 0u64;
    let mut flat15_cnt = 0u64;
    let mut plastic_cnt = 0u64;
    let mut sum_std_l = 0.0f64;

    for i in 0..n {
        let l = luma255[i];
        if l >= 8.0 {
            vis_cnt += 1;
            let std_l = (ml2[i] - ml[i] * ml[i]).max(0.0).sqrt();
            let std_rg = (mrg2[i] - mrg[i] * mrg[i]).max(0.0).sqrt();
            let std_yb = (myb2[i] - myb[i] * myb[i]).max(0.0).sqrt();
            let std_c = 0.5 * (std_rg + std_yb);
            sum_std_l += std_l;
            if std_l < 3.5 && std_c < 2.5 {
                flat_cnt += 1;
            }
            if l >= 24.0 && std_l < 2.2 && std_c < 1.8 {
                plastic_cnt += 1;
            }
            let std_l15 = (ml2_15[i] - ml15[i] * ml15[i]).max(0.0).sqrt();
            if std_l15 < 3.5 && std_c < 2.5 {
                flat15_cnt += 1;
            }
        }
    }

    let vc = vis_cnt.max(1) as f64;
    let flat_blocky_ratio = (flat_cnt as f64) / vc;
    let flat_blocky_ratio_15x15 = (flat15_cnt as f64) / vc;
    let plastic_patch_ratio = (plastic_cnt as f64) / vc;
    let mean_local_luma_std = if vis_cnt > 0 { sum_std_l / vc } else { 0.0 };

    // 24x24 tile quantized 5-bit RGB color diversity (O(1) generation stamp array)
    let tile = 24usize;
    let mut seen = vec![0u32; 32768];
    let mut gen = 0u32;
    let mut div_sum = 0u64;
    let mut tile_cnt = 0u64;

    if h >= tile && w >= tile {
        let mut y = 0usize;
        while y + tile <= h {
            let mut x = 0usize;
            while x + tile <= w {
                let mut tile_luma = 0.0f64;
                for dy in 0..tile {
                    let row = (y + dy) * w + x;
                    for dx in 0..tile {
                        tile_luma += luma255[row + dx];
                    }
                }
                if tile_luma / ((tile * tile) as f64) >= 10.0 {
                    gen = gen.wrapping_add(1);
                    if gen == 0 {
                        seen.fill(0);
                        gen = 1;
                    }
                    let mut uniq = 0u64;
                    for dy in 0..tile {
                        let row = (y + dy) * w + x;
                        for dx in 0..tile {
                            let idx = (row + dx) * 3;
                            let r5 = (((img.data[idx].clamp(0.0, 1.0) * 255.0 + 0.5) as usize).min(255)) >> 3;
                            let g5 = (((img.data[idx + 1].clamp(0.0, 1.0) * 255.0 + 0.5) as usize).min(255)) >> 3;
                            let b5 = (((img.data[idx + 2].clamp(0.0, 1.0) * 255.0 + 0.5) as usize).min(255)) >> 3;
                            let code = (r5 << 10) | (g5 << 5) | b5;
                            if seen[code] != gen {
                                seen[code] = gen;
                                uniq += 1;
                            }
                        }
                    }
                    div_sum += uniq;
                    tile_cnt += 1;
                }
                x += tile;
            }
            y += tile;
        }
    }

    let mean_tile_color_diversity = if tile_cnt > 0 {
        (div_sum as f64) / (tile_cnt as f64)
    } else {
        0.0
    };

    N3Metrics {
        flat_blocky_ratio,
        flat_blocky_ratio_15x15,
        plastic_patch_ratio,
        mean_local_luma_std,
        mean_tile_color_diversity,
    }
}

// ---------------------------------------------------------------------------
// Node N4: Exact OKLab Chroma & Filmic Dynamic Range
// ---------------------------------------------------------------------------

struct N4Metrics {
    yavg_bt709: f64,
    luma_p05: f64,
    luma_p50: f64,
    luma_p99: f64,
    specular_p99_over_p50: f64,
    oklab_chroma_p50: f64,
    oklab_chroma_p90: f64,
    oklab_chroma_p99: f64,
}

fn compute_n4_oklab(img: &ImageBuf, luma255: &[f64], parallel: bool) -> N4Metrics {
    let n = img.width * img.height;
    let mut chroma = vec![0.0f64; n];
    let threads = if parallel { 2usize } else { 1usize };
    let chunk_px = (n + threads - 1) / threads;
    let rgb_data = &img.data;

    if threads == 1 {
        for (i, out_c) in chroma.iter_mut().enumerate() {
            let off = i * 3;
            let lab = srgb_to_oklab([rgb_data[off], rgb_data[off + 1], rgb_data[off + 2]]);
            *out_c = oklab_chroma(lab) as f64;
        }
    } else {
        std::thread::scope(|s| {
            for (ti, c_chunk) in chroma.chunks_mut(chunk_px).enumerate() {
                let px0 = ti * chunk_px;
                s.spawn(move || {
                    for (i, out_c) in c_chunk.iter_mut().enumerate() {
                        let off = (px0 + i) * 3;
                        let lab =
                            srgb_to_oklab([rgb_data[off], rgb_data[off + 1], rgb_data[off + 2]]);
                        *out_c = oklab_chroma(lab) as f64;
                    }
                });
            }
        });
    }

    let cp = percentiles_f64(&chroma, &[50.0, 90.0, 99.0]);
    let lp = percentiles_f64(luma255, &[5.0, 50.0, 99.0]);
    let yavg = luma255.iter().sum::<f64>() / (n.max(1) as f64);
    let spec_ratio = lp[2] / lp[1].max(12.0);

    N4Metrics {
        yavg_bt709: yavg,
        luma_p05: lp[0],
        luma_p50: lp[1],
        luma_p99: lp[2],
        specular_p99_over_p50: spec_ratio,
        oklab_chroma_p50: cp[0],
        oklab_chroma_p90: cp[1],
        oklab_chroma_p99: cp[2],
    }
}

// ---------------------------------------------------------------------------
// HumanLang (.humanlang) Contract Parser & Evaluator
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct HumanRule {
    kind: String, // REQUIRE | BAN
    key: String,
    op: String,
    target: String,
}

#[derive(Debug, Clone)]
struct HumanContract {
    name: String,
    rules: Vec<HumanRule>,
    max_passes: usize,
    rollback_on_regression: bool,
    ledger_path: String,
}

#[derive(Debug, Clone)]
struct RuleOutcome {
    kind: String,
    key: String,
    op: String,
    target: String,
    measured: f64,
    passed: bool,
}

#[derive(Debug, Clone)]
struct ContractOutcome {
    contract_name: String,
    passed: bool,
    rules_passed: usize,
    rules_total: usize,
    max_passes: usize,
    rollback_on_regression: bool,
    ledger_path: String,
    outcomes: Vec<RuleOutcome>,
}

fn parse_humanlang(src: &str) -> HumanContract {
    let mut name = String::from("Unnamed HumanLang Contract");
    let mut rules = Vec::new();
    let mut max_passes = 10usize;
    let mut rollback = true;
    let mut ledger = String::from("state/guard_ratchet_ledger.jsonl");

    for raw in src.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("CONTRACT ") {
            name = rest.trim().trim_matches('"').to_string();
        } else if let Some(rest) = line.strip_prefix("REQUIRE ") {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.len() >= 3 {
                rules.push(HumanRule {
                    kind: "REQUIRE".into(),
                    key: parts[0].to_string(),
                    op: parts[1].to_string(),
                    target: parts[2].to_string(),
                });
            }
        } else if let Some(rest) = line.strip_prefix("BAN ") {
            let key = rest.split_whitespace().next().unwrap_or("").to_string();
            if !key.is_empty() {
                rules.push(HumanRule {
                    kind: "BAN".into(),
                    key,
                    op: "==".into(),
                    target: "0".into(),
                });
            }
        } else if let Some(rest) = line.strip_prefix("RATCHET ") {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            let mut i = 0;
            while i + 1 < parts.len() {
                match parts[i] {
                    "max_passes" => {
                        max_passes = parts[i + 1].parse().unwrap_or(10);
                    }
                    "rollback_on_regression" => {
                        rollback = parts[i + 1] == "true";
                    }
                    "ledger" => {
                        ledger = parts[i + 1].trim_matches('"').to_string();
                    }
                    _ => {}
                }
                i += 2;
            }
        }
    }

    HumanContract {
        name,
        rules,
        max_passes,
        rollback_on_regression: rollback,
        ledger_path: ledger,
    }
}

fn evaluate_contract(contract: &HumanContract, metric_map: &HashMap<String, f64>) -> ContractOutcome {
    let mut outcomes = Vec::with_capacity(contract.rules.len());
    let mut passed_cnt = 0usize;

    for r in &contract.rules {
        let measured = *metric_map.get(&r.key).unwrap_or(&0.0);
        let target = if r.target == "true" {
            1.0
        } else if r.target == "false" {
            0.0
        } else {
            r.target.parse::<f64>().unwrap_or(0.0)
        };
        let ok = match r.op.as_str() {
            ">=" => measured >= target,
            "<=" => measured <= target,
            ">" => measured > target,
            "<" => measured < target,
            "==" => (measured - target).abs() < 1e-6,
            "!=" => (measured - target).abs() >= 1e-6,
            _ => false,
        };
        if ok {
            passed_cnt += 1;
        }
        outcomes.push(RuleOutcome {
            kind: r.kind.clone(),
            key: r.key.clone(),
            op: r.op.clone(),
            target: r.target.clone(),
            measured,
            passed: ok,
        });
    }

    ContractOutcome {
        contract_name: contract.name.clone(),
        passed: passed_cnt == contract.rules.len(),
        rules_passed: passed_cnt,
        rules_total: contract.rules.len(),
        max_passes: contract.max_passes,
        rollback_on_regression: contract.rollback_on_regression,
        ledger_path: contract.ledger_path.clone(),
        outcomes,
    }
}

// ---------------------------------------------------------------------------
// Node N6: Full Evaluation & Directed Guarding Loop Report
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct MutationEdge {
    source_node: String,
    target_action: String,
    severity: String,
    reason: String,
    parameter_delta: String,
}

#[derive(Debug, Clone)]
struct GuardEvaluation {
    label: String,
    image_path: String,
    timestamp_utc: String,
    verdict: String,
    composite_score: f64,
    elapsed_ms: f64,
    decode_ms: f64,
    analysis_ms: f64,
    orig_w: usize,
    orig_h: usize,
    node_scores: BTreeMap<String, f64>,
    metrics: BTreeMap<String, f64>,
    critical_flags: Vec<String>,
    warning_flags: Vec<String>,
    mutation_edges: Vec<MutationEdge>,
    contract_outcome: Option<ContractOutcome>,
    rollback_triggered: Option<String>,
}

impl GuardEvaluation {
    fn to_json_value(&self) -> JsonValue {
        let mut root = BTreeMap::new();
        root.insert("label".into(), JsonValue::Str(self.label.clone()));
        root.insert("image_path".into(), JsonValue::Str(self.image_path.clone()));
        root.insert("timestamp_utc".into(), JsonValue::Str(self.timestamp_utc.clone()));
        root.insert("verdict".into(), JsonValue::Str(self.verdict.clone()));
        root.insert("composite_score".into(), JsonValue::Number(self.composite_score));
        root.insert("elapsed_ms".into(), JsonValue::Number(round_n(self.elapsed_ms, 3)));
        root.insert("decode_ms".into(), JsonValue::Number(round_n(self.decode_ms, 3)));
        root.insert("analysis_ms".into(), JsonValue::Number(round_n(self.analysis_ms, 3)));

        let mut ns = BTreeMap::new();
        for (k, v) in &self.node_scores {
            ns.insert(k.clone(), JsonValue::Number(*v));
        }
        root.insert("node_scores".into(), JsonValue::Object(ns));

        let mut ms = BTreeMap::new();
        ms.insert(
            "resolution".into(),
            JsonValue::Array(vec![
                JsonValue::Number(self.orig_w as f64),
                JsonValue::Number(self.orig_h as f64),
            ]),
        );
        for (k, v) in &self.metrics {
            ms.insert(k.clone(), JsonValue::Number(*v));
        }
        root.insert("metrics".into(), JsonValue::Object(ms));

        root.insert(
            "critical_flags".into(),
            JsonValue::Array(
                self.critical_flags
                    .iter()
                    .map(|s| JsonValue::Str(s.clone()))
                    .collect(),
            ),
        );
        root.insert(
            "warning_flags".into(),
            JsonValue::Array(
                self.warning_flags
                    .iter()
                    .map(|s| JsonValue::Str(s.clone()))
                    .collect(),
            ),
        );
        root.insert(
            "mutation_edges".into(),
            JsonValue::Array(
                self.mutation_edges
                    .iter()
                    .map(|e| {
                        let mut o = BTreeMap::new();
                        o.insert("source_node".into(), JsonValue::Str(e.source_node.clone()));
                        o.insert("target_action".into(), JsonValue::Str(e.target_action.clone()));
                        o.insert("severity".into(), JsonValue::Str(e.severity.clone()));
                        o.insert("reason".into(), JsonValue::Str(e.reason.clone()));
                        o.insert(
                            "parameter_delta".into(),
                            JsonValue::Str(e.parameter_delta.clone()),
                        );
                        JsonValue::Object(o)
                    })
                    .collect(),
            ),
        );

        if let Some(co) = &self.contract_outcome {
            let mut cm = BTreeMap::new();
            cm.insert("contract_name".into(), JsonValue::Str(co.contract_name.clone()));
            cm.insert("passed".into(), JsonValue::Bool(co.passed));
            cm.insert("rules_passed".into(), JsonValue::Number(co.rules_passed as f64));
            cm.insert("rules_total".into(), JsonValue::Number(co.rules_total as f64));
            cm.insert("max_passes".into(), JsonValue::Number(co.max_passes as f64));
            cm.insert(
                "rollback_on_regression".into(),
                JsonValue::Bool(co.rollback_on_regression),
            );
            cm.insert("ledger_path".into(), JsonValue::Str(co.ledger_path.clone()));
            let rules_arr = co
                .outcomes
                .iter()
                .map(|r| {
                    let mut ro = BTreeMap::new();
                    ro.insert("kind".into(), JsonValue::Str(r.kind.clone()));
                    ro.insert("key".into(), JsonValue::Str(r.key.clone()));
                    ro.insert("op".into(), JsonValue::Str(r.op.clone()));
                    ro.insert("target".into(), JsonValue::Str(r.target.clone()));
                    ro.insert("measured".into(), JsonValue::Number(round_n(r.measured, 5)));
                    ro.insert("passed".into(), JsonValue::Bool(r.passed));
                    JsonValue::Object(ro)
                })
                .collect();
            cm.insert("rules".into(), JsonValue::Array(rules_arr));
            root.insert("contract_evaluation".into(), JsonValue::Object(cm));
        }

        if let Some(rb) = &self.rollback_triggered {
            root.insert("rollback_triggered".into(), JsonValue::Str(rb.clone()));
        } else {
            root.insert("rollback_triggered".into(), JsonValue::Null);
        }

        JsonValue::Object(root)
    }
}

fn evaluate_image_buf(
    img_orig: &ImageBuf,
    label: &str,
    image_name: &str,
    max_width: usize,
    contract: Option<&HumanContract>,
    decode_ms: f64,
    parallel_inner: bool,
    t0: Instant,
) -> GuardEvaluation {
    let t_analysis = Instant::now();
    let orig_w = img_orig.width;
    let orig_h = img_orig.height;
    let img_eval = if orig_w > max_width {
        let scale = (max_width as f64) / (orig_w as f64);
        let new_h = ((orig_h as f64) * scale).round().max(64.0) as usize;
        resize_lanczos3(img_orig, max_width, new_h, parallel_inner)
    } else {
        img_orig.clone()
    };

    let w = img_eval.width;
    let h = img_eval.height;
    let n = w * h;
    let mut luma01 = vec![0.0f64; n];
    let mut luma255 = vec![0.0f64; n];
    for i in 0..n {
        let off = i * 3;
        let l = luma_rec709([
            img_eval.data[off],
            img_eval.data[off + 1],
            img_eval.data[off + 2],
        ]) as f64;
        luma01[i] = l;
        luma255[i] = l * 255.0;
    }

    // Run independent DAG critic nodes concurrently when single-image, or cache-hot sequential in batch!
    let img_ref = &img_eval;
    let l01_ref = &luma01;
    let l255_ref = &luma255;

    let (n1n5, entropy, beta, bands, n3, n4) = if parallel_inner {
        std::thread::scope(|s| {
            let h_n1n5 = s.spawn(|| compute_n1_n5(l01_ref, l255_ref, w, h, true));
            let h_ent = s.spawn(|| compute_shannon_entropy_bits(l255_ref));
            let h_beta = s.spawn(|| compute_spectral_beta(l01_ref, w, h, true));
            let h_bands = s.spawn(|| compute_multiscale_laplacian_bands(l255_ref, w, h, true));
            let h_n3 = s.spawn(|| compute_n3_blocky(img_ref, l255_ref, true));
            let h_n4 = s.spawn(|| compute_n4_oklab(img_ref, l255_ref, true));
            (
                h_n1n5.join().unwrap(),
                h_ent.join().unwrap(),
                h_beta.join().unwrap(),
                h_bands.join().unwrap(),
                h_n3.join().unwrap(),
                h_n4.join().unwrap(),
            )
        })
    } else {
        (
            compute_n1_n5(l01_ref, l255_ref, w, h, false),
            compute_shannon_entropy_bits(l255_ref),
            compute_spectral_beta(l01_ref, w, h, false),
            compute_multiscale_laplacian_bands(l255_ref, w, h, false),
            compute_n3_blocky(img_ref, l255_ref, false),
            compute_n4_oklab(img_ref, l255_ref, false),
        )
    };

    let (micro_rms, meso_rms, macro_rms) = bands;

    // ------------------------------------------------------------------
    // NODE N1: Geometry & Silhouette Organic Complexity (AP-R01, AP-R13)
    // ------------------------------------------------------------------
    let s_orient = clamp01((n1n5.orientation_entropy_bits - 2.20) / 1.15);
    let s_non_cardinal = clamp01((0.56 - n1n5.cardinal_axis_ratio) / 0.30);
    let s_edge = clamp01((n1n5.sobel_edge_density - 0.06) / 0.22);
    let n1_score = 100.0 * (0.42 * s_orient + 0.30 * s_non_cardinal + 0.28 * s_edge);

    // ------------------------------------------------------------------
    // NODE N2: Multi-Scale Texture & 1/f^beta Spectral Richness (AP-R09, AP-R15)
    // ------------------------------------------------------------------
    let s_ent = clamp01((entropy - 5.0) / 2.0);
    let beta_err = (beta - 2.12).abs();
    let s_beta = clamp01(1.0 - (beta_err - 0.32).max(0.0) / 0.75);
    let s_micro = clamp01((micro_rms - 0.005) / 0.030);
    let s_meso = clamp01((meso_rms - 0.008) / 0.035);
    let n2_score = 100.0 * (0.35 * s_ent + 0.30 * s_beta + 0.20 * s_micro + 0.15 * s_meso);

    // ------------------------------------------------------------------
    // NODE N3: Anti-Blocky / Anti-Flat-Shaded Region Detector (AP-R13, AP-R14)
    // ------------------------------------------------------------------
    let is_dark_noir = n4.yavg_bt709 < 58.0;
    let flat_cap = if is_dark_noir { 0.24 } else { 0.18 };
    let s_flat = clamp01(1.0 - (n3.flat_blocky_ratio - flat_cap * 0.55).max(0.0) / 0.38);
    let s_plastic = clamp01(1.0 - (n3.plastic_patch_ratio - 0.04).max(0.0) / 0.24);
    let s_tile_div = clamp01((n3.mean_tile_color_diversity - 10.0) / 48.0);
    let n3_score = 100.0 * (0.45 * s_flat + 0.30 * s_plastic + 0.25 * s_tile_div);

    // ------------------------------------------------------------------
    // NODE N4: OKLab Anti-Cartoon Chromaticity & Filmic Optics (AP-R14)
    // ------------------------------------------------------------------
    let s_chroma = clamp01(1.0 - (n4.oklab_chroma_p90 - 0.115).max(0.0) / 0.095);
    let s_spec = if n4.specular_p99_over_p50 <= 11.0 {
        clamp01((n4.specular_p99_over_p50 - 1.55) / 2.2)
    } else {
        clamp01(1.0 - (n4.specular_p99_over_p50 - 11.0) / 8.0)
    };
    let s_toe = clamp01((45.0 - n4.luma_p05) / 30.0);
    let s_hi = clamp01((n4.luma_p99 - 125.0) / 85.0);
    let n4_score = 100.0 * (0.45 * s_chroma + 0.25 * s_spec + 0.15 * s_toe + 0.15 * s_hi);

    // ------------------------------------------------------------------
    // NODE N5: Contact Occlusion, Grounding & Micro-Contrast (AP-R14, AP-R15)
    // ------------------------------------------------------------------
    let s_contact = clamp01((n1n5.contact_contrast - 0.18) / 0.42);
    let s_low_edge = clamp01((n1n5.lower_edge_density - 0.08) / 0.22);
    let s_anchor_dark = clamp01((38.0 - n1n5.lower_p10) / 26.0);
    let n5_score = 100.0 * (0.40 * s_contact + 0.35 * s_low_edge + 0.25 * s_anchor_dark);

    // ------------------------------------------------------------------
    // NODE N6: Guard Router, Flags & Directed Mutation Edges (AP-R16)
    // ------------------------------------------------------------------
    let composite = 0.20 * n1_score
        + 0.20 * n2_score
        + 0.22 * n3_score
        + 0.20 * n4_score
        + 0.18 * n5_score;

    let mut critical_flags = Vec::new();
    let mut warning_flags = Vec::new();
    let mut mutation_edges = Vec::new();

    if n4.oklab_chroma_p90 > 0.155 {
        critical_flags.push("NEON_CARTOON_CHROMA".to_string());
        mutation_edges.push(MutationEdge {
            source_node: "N4_OKLAB_CHROMA_OPTICS".into(),
            target_action: "M_APPLY_REAL_HDRI_AND_KODAK2383_DESATURATION".into(),
            severity: "CRITICAL".into(),
            reason: format!(
                "OKLab chroma P90={:.4} exceeds anti-cartoon cap 0.155",
                n4.oklab_chroma_p90
            ),
            parameter_delta: "replace neon emissives with real 32-bit .hdr IBL; clamp albedo saturation <=0.78; apply Kodak2383 LUT".into(),
        });
    } else if n4.oklab_chroma_p90 > 0.14 {
        warning_flags.push("ELEVATED_CHROMA_P90".to_string());
    }

    if n3.flat_blocky_ratio > (flat_cap + 0.06) || n3.plastic_patch_ratio > 0.18 {
        critical_flags.push("BLOCKY_FLAT_REGIONS".to_string());
        mutation_edges.push(MutationEdge {
            source_node: "N3_BLOCKY_FLAT_DETECTOR".into(),
            target_action: "M_INJECT_10CH_PBR_DISPLACEMENT_AND_MICRO_NORMAL".into(),
            severity: "CRITICAL".into(),
            reason: format!(
                "Flat/blocky region ratio={:.3} (plastic={:.3})",
                n3.flat_blocky_ratio, n3.plastic_patch_ratio
            ),
            parameter_delta: "layer Macro grime mask + 2K scanned Poly Haven Normal/Roughness/Disp + 16x micro-normal + LEADR; subdivide flat meshes".into(),
        });
    } else if n3.flat_blocky_ratio > flat_cap {
        warning_flags.push("MODERATE_FLAT_PATCHES".to_string());
    }

    if entropy < 5.85 || micro_rms < 0.007 {
        critical_flags.push("LOW_ENTROPY_SURFACE".to_string());
        mutation_edges.push(MutationEdge {
            source_node: "N2_MULTISCALE_TEXTURE_SPEC".into(),
            target_action: "M_ESCALATE_MULTISCALE_TEXTURE_AND_DETAIL_FLOOR".into(),
            severity: "CRITICAL".into(),
            reason: format!(
                "Shannon entropy={:.3}b, micro_rms={:.4}",
                entropy, micro_rms
            ),
            parameter_delta: "add multi-frequency scanned PBR + cavity AO + curvature edge wear + 35mm optical micro-grain".into(),
        });
    } else if entropy < 6.20 {
        warning_flags.push("BELOW_FLAGSHIP_ENTROPY_6_2".to_string());
    }

    if n1n5.cardinal_axis_ratio > 0.51 || n1n5.orientation_entropy_bits < 2.55 {
        critical_flags.push("CARDINAL_BOX_SILHOUETTE".to_string());
        mutation_edges.push(MutationEdge {
            source_node: "N1_GEOMETRY_SILHOUETTE".into(),
            target_action: "M_REPLACE_PRIMITIVES_WITH_CAD_PHOTOGRAMMETRY".into(),
            severity: "CRITICAL".into(),
            reason: format!(
                "Cardinal 0/90 edge dominance={:.3}, orient_H={:.2}b",
                n1n5.cardinal_axis_ratio, n1n5.orientation_entropy_bits
            ),
            parameter_delta: "ban bare BoxGeometry/CylinderGeometry; swap in real CAD/photogrammetry .glb/.gltf + height-displaced >=256x256 terrain".into(),
        });
    }

    if n1n5.sobel_edge_density < 0.12 {
        critical_flags.push("LOW_SILHOUETTE_COMPLEXITY".to_string());
        mutation_edges.push(MutationEdge {
            source_node: "N1_GEOMETRY_SILHOUETTE".into(),
            target_action: "M_INCREASE_POLYGON_AND_SUBASSEMBLY_DENSITY".into(),
            severity: "CRITICAL".into(),
            reason: format!(
                "Sobel edge density={:.3} < 0.12 floor",
                n1n5.sobel_edge_density
            ),
            parameter_delta: "add >=35 real structural sub-assemblies, photogrammetry clutter/foliage, and geometric bevels".into(),
        });
    }

    if n1n5.lower_p10 > 46.0 || n1n5.contact_contrast < 0.20 {
        critical_flags.push("FLOATING_NO_CONTACT_AO".to_string());
        mutation_edges.push(MutationEdge {
            source_node: "N5_CONTACT_OCCLUSION".into(),
            target_action: "M_ENABLE_GTAO_SHADOWS_AND_PLANAR_WET_REFLECTOR".into(),
            severity: "CRITICAL".into(),
            reason: format!(
                "Lower-half P10={:.1}, contact_contrast={:.3}",
                n1n5.lower_p10, n1n5.contact_contrast
            ),
            parameter_delta: "enable Hardware GTAOPass + PCFSoftShadowMap + tire/base contact AO decals + Reflector puddle mirror".into(),
        });
    }

    if beta < 1.55 || beta > 2.68 {
        warning_flags.push("SPECTRAL_BETA_DRIFT".to_string());
        mutation_edges.push(MutationEdge {
            source_node: "N2_MULTISCALE_TEXTURE_SPEC".into(),
            target_action: "M_REBALANCE_SPATIAL_FREQUENCY_SPECTRUM".into(),
            severity: "WARN".into(),
            reason: format!(
                "1/f^beta={:.3} outside real-photo envelope [1.65, 2.55]",
                beta
            ),
            parameter_delta: "increase mid-scale normal/displacement frequency if beta>2.55; soften aliasing/oversharpen if beta<1.65".into(),
        });
    }

    let verdict = if !critical_flags.is_empty() || composite < 72.0 {
        "REJECT".to_string()
    } else if composite >= 82.0 {
        "PASS".to_string()
    } else {
        "WARN".to_string()
    };

    let mut node_scores: BTreeMap<String, f64> = BTreeMap::new();
    node_scores.insert("N1_GEOMETRY_SILHOUETTE".into(), round_n(n1_score, 2));
    node_scores.insert("N2_MULTISCALE_TEXTURE_SPEC".into(), round_n(n2_score, 2));
    node_scores.insert("N3_BLOCKY_FLAT_DETECTOR".into(), round_n(n3_score, 2));
    node_scores.insert("N4_OKLAB_CHROMA_OPTICS".into(), round_n(n4_score, 2));
    node_scores.insert("N5_CONTACT_OCCLUSION".into(), round_n(n5_score, 2));

    let mut metrics: BTreeMap<String, f64> = BTreeMap::new();
    metrics.insert("yavg_bt709".into(), round_n(n4.yavg_bt709, 2));
    metrics.insert("luma_p05".into(), round_n(n4.luma_p05, 2));
    metrics.insert("luma_p50".into(), round_n(n4.luma_p50, 2));
    metrics.insert("luma_p99".into(), round_n(n4.luma_p99, 2));
    metrics.insert(
        "specular_p99_over_p50".into(),
        round_n(n4.specular_p99_over_p50, 3),
    );
    metrics.insert("oklab_chroma_p50".into(), round_n(n4.oklab_chroma_p50, 4));
    metrics.insert("oklab_chroma_p90".into(), round_n(n4.oklab_chroma_p90, 4));
    metrics.insert("oklab_chroma_p99".into(), round_n(n4.oklab_chroma_p99, 4));
    metrics.insert("shannon_entropy_bits".into(), round_n(entropy, 3));
    metrics.insert("spectral_beta".into(), round_n(beta, 3));
    metrics.insert("contact_contrast".into(), round_n(n1n5.contact_contrast, 4));
    metrics.insert("lower_p10".into(), round_n(n1n5.lower_p10, 2));
    metrics.insert(
        "lower_edge_density".into(),
        round_n(n1n5.lower_edge_density, 4),
    );
    metrics.insert(
        "orientation_entropy_bits".into(),
        round_n(n1n5.orientation_entropy_bits, 4),
    );
    metrics.insert(
        "orientation_entropy_8bin_bits".into(),
        round_n(n1n5.orientation_entropy_8bin_bits, 4),
    );
    metrics.insert(
        "cardinal_axis_ratio".into(),
        round_n(n1n5.cardinal_axis_ratio, 4),
    );
    metrics.insert(
        "sobel_edge_density".into(),
        round_n(n1n5.sobel_edge_density, 4),
    );
    metrics.insert("sobel_mean_grad".into(), round_n(n1n5.sobel_mean_grad, 5));
    metrics.insert("micro_rms".into(), round_n(micro_rms, 5));
    metrics.insert("meso_rms".into(), round_n(meso_rms, 5));
    metrics.insert("macro_rms".into(), round_n(macro_rms, 5));
    metrics.insert(
        "flat_blocky_ratio".into(),
        round_n(n3.flat_blocky_ratio, 4),
    );
    metrics.insert(
        "flat_blocky_ratio_15x15".into(),
        round_n(n3.flat_blocky_ratio_15x15, 4),
    );
    metrics.insert(
        "plastic_patch_ratio".into(),
        round_n(n3.plastic_patch_ratio, 4),
    );
    metrics.insert(
        "mean_local_luma_std".into(),
        round_n(n3.mean_local_luma_std, 3),
    );
    metrics.insert(
        "mean_tile_color_diversity".into(),
        round_n(n3.mean_tile_color_diversity, 2),
    );

    let contract_outcome = contract.map(|c| {
        let mut cmap: HashMap<String, f64> = HashMap::new();
        for (k, v) in &metrics {
            cmap.insert(k.clone(), *v);
        }
        cmap.insert("composite_score".into(), round_n(composite, 2));
        cmap.insert("n1_score".into(), round_n(n1_score, 2));
        cmap.insert("n2_score".into(), round_n(n2_score, 2));
        cmap.insert("n3_score".into(), round_n(n3_score, 2));
        cmap.insert("n4_score".into(), round_n(n4_score, 2));
        cmap.insert("n5_score".into(), round_n(n5_score, 2));
        cmap.insert("critical_flag_count".into(), critical_flags.len() as f64);
        cmap.insert("verdict_pass".into(), if verdict == "PASS" { 1.0 } else { 0.0 });
        for flag in [
            "NEON_CARTOON_CHROMA",
            "BLOCKY_FLAT_REGIONS",
            "LOW_ENTROPY_SURFACE",
            "FLOATING_NO_CONTACT_AO",
            "LOW_SILHOUETTE_COMPLEXITY",
            "CARDINAL_BOX_SILHOUETTE",
        ] {
            let present = critical_flags.iter().any(|f| f == flag);
            cmap.insert(flag.to_string(), if present { 1.0 } else { 0.0 });
        }
        evaluate_contract(c, &cmap)
    });

    let analysis_ms = t_analysis.elapsed().as_secs_f64() * 1000.0;
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

    GuardEvaluation {
        label: label.to_string(),
        image_path: image_name.to_string(),
        timestamp_utc: utc_iso8601_now(),
        verdict,
        composite_score: round_n(composite, 2),
        elapsed_ms,
        decode_ms,
        analysis_ms,
        orig_w,
        orig_h,
        node_scores,
        metrics,
        critical_flags,
        warning_flags,
        mutation_edges,
        contract_outcome,
        rollback_triggered: None,
    }
}

fn evaluate_file(
    path: &Path,
    label: Option<&str>,
    contract: Option<&HumanContract>,
    parallel_inner: bool,
) -> Result<GuardEvaluation, String> {
    let t0 = Instant::now();
    let img = load_image(path)?;
    let decode_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let lbl = portable_label(path, label);
    let name = portable_image_name(path);
    Ok(evaluate_image_buf(
        &img,
        &lbl,
        &name,
        DEFAULT_MAX_WIDTH,
        contract,
        decode_ms,
        parallel_inner,
        t0,
    ))
}

fn read_best_ledger_score(ledger_path: &Path, label: &str) -> Option<f64> {
    let txt = fs::read_to_string(ledger_path).ok()?;
    let mut best: Option<f64> = None;
    for line in txt.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(val) = teleion_core::json::parse_json(trimmed) {
            if val.get_str("label") == Some(label) {
                if let Some(sc) = val.get_f64("composite_score") {
                    best = Some(best.map_or(sc, |b| b.max(sc)));
                }
            }
        }
    }
    best
}

fn append_ledger(ledger_path: &Path, ev: &mut GuardEvaluation) -> Result<(), String> {
    if let Some(parent) = ledger_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("Failed creating ledger dir: {}", e))?;
        }
    }
    if let Some(best) = read_best_ledger_score(ledger_path, &ev.label) {
        if ev.composite_score < best - 0.5 {
            ev.rollback_triggered = Some(format!(
                "ATOMIC_ROLLBACK: score {:.2} regressed below champion {:.2}",
                ev.composite_score, best
            ));
        }
    }
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(ledger_path)
        .map_err(|e| format!("Failed opening ledger: {}", e))?;
    writeln!(f, "{}", ev.to_json_value().to_json_string())
        .map_err(|e| format!("Failed writing ledger: {}", e))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Self-Test Suite (--self-test)
// ---------------------------------------------------------------------------

fn splitmix64(state: &mut u64) -> f64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    ((z >> 11) as f64) / ((1u64 << 53) as f64)
}

/// Synthesize a 2D spatial field with exact 1/f^target_beta power spectrum via inverse Radix-2 FFT.
fn synth_powerlaw_field(n: usize, target_beta: f64, seed: u64) -> Vec<f64> {
    let mut rng = seed;
    let mut grid = vec![(0.0f64, 0.0f64); n * n];
    let half = n / 2;

    // Populate conjugate-symmetric spectrum so inverse FFT is purely real
    for ky in 0..n {
        let sy = if ky <= half {
            ky as isize
        } else {
            ky as isize - n as isize
        };
        for kx in 0..=half {
            let sx = kx as isize;
            if sy == 0 && sx == 0 {
                continue;
            }
            if (kx == 0 || kx == half) && ky > half {
                continue;
            }
            let r = ((sy * sy + sx * sx) as f64).sqrt().max(1.0);
            let amp = r.powf(-0.5 * target_beta);
            let phase = if (ky == 0 || ky == half) && (kx == 0 || kx == half) {
                0.0
            } else {
                2.0 * PI * splitmix64(&mut rng)
            };
            let val = (amp * phase.cos(), amp * phase.sin());
            grid[ky * n + kx] = val;
            let conj_y = (n - ky) % n;
            let conj_x = (n - kx) % n;
            grid[conj_y * n + conj_x] = (val.0, -val.1);
        }
    }

    fft_2d_radix2(&mut grid, n, true, true);

    let mut out = vec![0.0f64; n * n];
    let mut mn = f64::INFINITY;
    let mut mx = f64::NEG_INFINITY;
    for (dst, &(re, _)) in out.iter_mut().zip(grid.iter()) {
        *dst = re;
        if re < mn {
            mn = re;
        }
        if re > mx {
            mx = re;
        }
    }
    let span = (mx - mn).max(1e-9);
    for v in out.iter_mut() {
        *v = (*v - mn) / span;
    }
    out
}

fn run_self_test() -> Result<(), String> {
    println!("[self-test] Running teleion-guard-rs 6-node DAG verification...");

    // Test 1: 2D Radix-2 FFT 1/f^beta radial PSD slope accuracy
    for &target_beta in &[1.6, 2.0, 2.4] {
        let field = synth_powerlaw_field(256, target_beta, 0xCAFE_BABE + (target_beta * 100.0) as u64);
        let measured = compute_spectral_beta(&field, 256, 256, true);
        let err = (measured - target_beta).abs();
        println!(
            "  [FFT 1/f^beta] target={:.2} measured={:.3} err={:.3}",
            target_beta, measured, err
        );
        if err > 0.22 {
            return Err(format!(
                "FFT 1/f^beta slope accuracy failed: target={:.2}, measured={:.3}",
                target_beta, measured
            ));
        }
    }

    // Test 2: Flat neon cartoon image MUST REJECT with critical anti-cartoon flags
    let mut neon = ImageBuf::new(512, 384);
    for y in 0..384 {
        for x in 0..512 {
            let rgb = if y < 180 {
                if x > 120 && x < 380 && y > 40 && y < 160 {
                    [1.0, 0.0, 0.95] // harsh neon magenta flat box
                } else {
                    [0.0, 0.98, 1.0] // harsh neon cyan flat sky
                }
            } else if x > 180 && x < 330 && y > 210 && y < 330 {
                [0.98, 0.95, 0.05] // neon yellow box
            } else {
                [0.45, 0.48, 0.52] // flat washed milky gray ground (no contact AO)
            };
            neon.set_rgb(x, y, rgb);
        }
    }
    let neon_png = encode_png_bytes(&neon);
    let neon_dec = decode_png_bytes(&neon_png)?;
    let ev_neon = evaluate_image_buf(
        &neon_dec,
        "synth_neon_cartoon",
        "synth_neon_cartoon.png",
        DEFAULT_MAX_WIDTH,
        None,
        0.0,
        true,
        Instant::now(),
    );
    println!(
        "  [Neon Cartoon] verdict={} score={:.2} flags={:?}",
        ev_neon.verdict, ev_neon.composite_score, ev_neon.critical_flags
    );
    if ev_neon.verdict != "REJECT" {
        return Err(format!("Expected REJECT for neon cartoon, got {}", ev_neon.verdict));
    }
    for req_flag in [
        "NEON_CARTOON_CHROMA",
        "BLOCKY_FLAT_REGIONS",
        "LOW_ENTROPY_SURFACE",
        "CARDINAL_BOX_SILHOUETTE",
    ] {
        if !ev_neon.critical_flags.iter().any(|f| f == req_flag) {
            return Err(format!(
                "Neon cartoon missing expected critical flag {} (got {:?})",
                req_flag, ev_neon.critical_flags
            ));
        }
    }

    // Test 3: Rich textured natural photoreal synthetic image MUST PASS cleanly
    let w = 512usize;
    let h = 512usize;
    let f_macro = synth_powerlaw_field(512, 2.05, 0x1337_0001);
    let f_warm = synth_powerlaw_field(512, 2.20, 0x1337_0002);
    let mut photo = ImageBuf::new(w, h);
    let mut rng = 0xDEAD_BEEF_9988u64;
    for y in 0..h {
        let ny = (y as f64) / (h as f64);
        for x in 0..w {
            let nx = (x as f64) / (w as f64);
            let idx = y * w + x;
            // Natural organic curvature + 1/f^2 rock/foliage micro-detail + grounded contact shadow
            let curve = ((nx * 7.3 + ny * 5.1).sin() * 0.5 + (nx * 13.0 - ny * 11.0).cos() * 0.5) * 0.14;
            let ring_dist = ((nx - 0.52).hypot(ny - 0.44) * 18.0).sin() * 0.10;
            // Grounded filmic lighting: dark contact shadow band near bottom, specular sun rim near top-right
            let ground_ao = if ny > 0.52 {
                let t = ((ny - 0.52) / 0.48).clamp(0.0, 1.0);
                let contact = (-((nx - 0.50).powi(2) * 18.0 + (ny - 0.72).powi(2) * 42.0)).exp();
                (1.0 - 0.62 * t) * (1.0 - 0.78 * contact)
            } else {
                1.0
            };
            let sun_spec = (-((nx - 0.74).powi(2) * 55.0 + (ny - 0.24).powi(2) * 55.0)).exp() * 0.72;
            let grain = (splitmix64(&mut rng) + splitmix64(&mut rng) - 1.0) * 0.045;
            let base_l = ((0.14 + 0.62 * f_macro[idx] + curve + ring_dist) * ground_ao + sun_spec + grain)
                .clamp(0.0, 1.0);

            // Subtle photoreal Kodak 2383 earth/slate palette (low OKLab chroma, zero neon)
            let warm_bias = (f_warm[idx] - 0.5) * 0.10;
            let r = (base_l * (1.04 + warm_bias) + 0.015 * sun_spec).clamp(0.0, 1.0) as f32;
            let g = (base_l * (0.99 + 0.3 * warm_bias)).clamp(0.0, 1.0) as f32;
            let b = (base_l * (0.93 - warm_bias) + 0.025 * (1.0 - base_l)).clamp(0.0, 1.0) as f32;
            photo.set_rgb(x, y, [r, g, b]);
        }
    }

    let sample_contract_src = r#"
CONTRACT "SelfTest_Photoreal_Contract"
REQUIRE composite_score >= 82.0
REQUIRE shannon_entropy_bits >= 6.20
REQUIRE oklab_chroma_p90 <= 0.145
REQUIRE spectral_beta >= 1.55
REQUIRE spectral_beta <= 2.68
BAN NEON_CARTOON_CHROMA
BAN BLOCKY_FLAT_REGIONS
BAN LOW_ENTROPY_SURFACE
BAN FLOATING_NO_CONTACT_AO
RATCHET max_passes 5 rollback_on_regression true ledger "state/selftest.jsonl"
"#;
    let contract = parse_humanlang(sample_contract_src);
    let ev_photo = evaluate_image_buf(
        &photo,
        "synth_photoreal",
        "synth_photoreal.png",
        DEFAULT_MAX_WIDTH,
        Some(&contract),
        0.0,
        true,
        Instant::now(),
    );
    println!(
        "  [Rich Photo]   verdict={} score={:.2} H={:.3} beta={:.3} chromaP90={:.4} flat={:.4} flags={:?}",
        ev_photo.verdict,
        ev_photo.composite_score,
        ev_photo.metrics["shannon_entropy_bits"],
        ev_photo.metrics["spectral_beta"],
        ev_photo.metrics["oklab_chroma_p90"],
        ev_photo.metrics["flat_blocky_ratio"],
        ev_photo.critical_flags
    );
    if ev_photo.verdict != "PASS" || !ev_photo.critical_flags.is_empty() {
        return Err(format!(
            "Rich photoreal synthetic image did not PASS cleanly: verdict={}, score={:.2}, flags={:?}, nodes={:?}",
            ev_photo.verdict, ev_photo.composite_score, ev_photo.critical_flags, ev_photo.node_scores
        ));
    }
    let co = ev_photo
        .contract_outcome
        .as_ref()
        .ok_or("Missing contract evaluation")?;
    if !co.passed {
        return Err(format!(
            "HumanLang contract failed on rich photoreal image: {}/{}",
            co.rules_passed, co.rules_total
        ));
    }
    // Verify the same contract REJECTS the neon cartoon
    let ev_neon_c = evaluate_image_buf(
        &neon_dec,
        "synth_neon_cartoon",
        "synth_neon_cartoon.png",
        DEFAULT_MAX_WIDTH,
        Some(&contract),
        0.0,
        true,
        Instant::now(),
    );
    if ev_neon_c.contract_outcome.as_ref().map(|c| c.passed).unwrap_or(true) {
        return Err("HumanLang contract should have failed on neon cartoon".into());
    }

    println!("[self-test] ALL teleion-guard-rs CHECKS PASSED (FFT, Neon Reject, Photoreal Pass, HumanLang Contract).");
    Ok(())
}

// ---------------------------------------------------------------------------
// CLI Entrypoint
// ---------------------------------------------------------------------------

fn print_usage() {
    eprintln!(
        "teleion-guard-rs: Multi-threaded Rust Anti-Cartoon Guarding Loop (6-Node DAG + HumanLang)\n\
         Usage:\n\
           teleion-guard-rs --image <path.png> [--label <name>] [--out-json <file>] [--ledger <file.jsonl>] [--contract <file.humanlang>] [--strict-gate]\n\
           teleion-guard-rs --batch <img1.png> <img2.png> ... [--out-json <file>] [--ledger <file.jsonl>] [--contract <file.humanlang>] [--strict-gate]\n\
           teleion-guard-rs --self-test"
    );
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        print_usage();
        process::exit(1);
    }

    let mut image_path: Option<String> = None;
    let mut batch_paths: Vec<String> = Vec::new();
    let mut label: Option<String> = None;
    let mut out_json: Option<String> = None;
    let mut ledger_path: Option<String> = None;
    let mut contract_path: Option<String> = None;
    let mut strict_gate = false;
    let mut self_test = false;

    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--self-test" => {
                self_test = true;
                i += 1;
            }
            "--strict-gate" => {
                strict_gate = true;
                i += 1;
            }
            "--image" if i + 1 < args.len() => {
                image_path = Some(args[i + 1].clone());
                i += 2;
            }
            "--label" if i + 1 < args.len() => {
                label = Some(args[i + 1].clone());
                i += 2;
            }
            "--out-json" if i + 1 < args.len() => {
                out_json = Some(args[i + 1].clone());
                i += 2;
            }
            "--ledger" if i + 1 < args.len() => {
                ledger_path = Some(args[i + 1].clone());
                i += 2;
            }
            "--contract" if i + 1 < args.len() => {
                contract_path = Some(args[i + 1].clone());
                i += 2;
            }
            "--batch" => {
                i += 1;
                while i < args.len() && !args[i].starts_with("--") {
                    batch_paths.push(args[i].clone());
                    i += 1;
                }
            }
            "--help" | "-h" => {
                print_usage();
                return;
            }
            other => {
                eprintln!("Unknown argument: {}", other);
                print_usage();
                process::exit(1);
            }
        }
    }

    if self_test {
        if let Err(e) = run_self_test() {
            eprintln!("[self-test] FAILED: {}", e);
            process::exit(2);
        }
        return;
    }

    let contract = match &contract_path {
        Some(cp) => match fs::read_to_string(cp) {
            Ok(src) => Some(parse_humanlang(&src)),
            Err(e) => {
                eprintln!("Failed reading contract {}: {}", cp, e);
                process::exit(1);
            }
        },
        None => None,
    };

    if let Some(img_p) = image_path {
        let mut ev = match evaluate_file(Path::new(&img_p), label.as_deref(), contract.as_ref(), true) {
            Ok(e) => e,
            Err(e) => {
                eprintln!("Evaluation failed: {}", e);
                process::exit(1);
            }
        };
        if let Some(lp) = &ledger_path {
            if let Err(e) = append_ledger(Path::new(lp), &mut ev) {
                eprintln!("Ledger write failed: {}", e);
                process::exit(1);
            }
        }
        let pretty = ev.to_json_value().to_json_pretty();
        if let Some(oj) = &out_json {
            let op = Path::new(oj);
            if let Some(parent) = op.parent() {
                if !parent.as_os_str().is_empty() {
                    let _ = fs::create_dir_all(parent);
                }
            }
            if let Err(e) = fs::write(op, &pretty) {
                eprintln!("Failed writing {}: {}", oj, e);
                process::exit(1);
            }
        }
        println!("{}", pretty);
        let contract_failed = ev
            .contract_outcome
            .as_ref()
            .map(|c| !c.passed)
            .unwrap_or(false);
        if strict_gate && (ev.verdict == "REJECT" || contract_failed) {
            process::exit(2);
        }
        return;
    }

    if !batch_paths.is_empty() {
        let t_batch = Instant::now();
        let contract_ref = contract.as_ref();
        // Evaluate batch images in parallel across available cores without inner thread oversubscription
        let inner_par = batch_paths.len() <= 1;
        let results: Vec<Result<GuardEvaluation, String>> = std::thread::scope(|s| {
            let handles: Vec<_> = batch_paths
                .iter()
                .map(|p| s.spawn(move || evaluate_file(Path::new(p), None, contract_ref, inner_par)))
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });

        let mut evals = Vec::with_capacity(results.len());
        let mut any_failed = false;
        for r in results {
            match r {
                Ok(mut ev) => {
                    if let Some(lp) = &ledger_path {
                        if let Err(e) = append_ledger(Path::new(lp), &mut ev) {
                            eprintln!("Ledger write failed: {}", e);
                            process::exit(1);
                        }
                    }
                    let c_fail = ev
                        .contract_outcome
                        .as_ref()
                        .map(|c| !c.passed)
                        .unwrap_or(false);
                    if ev.verdict == "REJECT" || c_fail {
                        any_failed = true;
                    }
                    evals.push(ev);
                }
                Err(e) => {
                    eprintln!("Batch evaluation failed: {}", e);
                    process::exit(1);
                }
            }
        }

        let batch_wall_ms = t_batch.elapsed().as_secs_f64() * 1000.0;
        let pass_cnt = evals.iter().filter(|e| e.verdict == "PASS").count();
        let warn_cnt = evals.iter().filter(|e| e.verdict == "WARN").count();
        let reject_cnt = evals.iter().filter(|e| e.verdict == "REJECT").count();
        let mean_score = if evals.is_empty() {
            0.0
        } else {
            evals.iter().map(|e| e.composite_score).sum::<f64>() / (evals.len() as f64)
        };

        let mut root = BTreeMap::new();
        root.insert("timestamp_utc".into(), JsonValue::Str(utc_iso8601_now()));
        root.insert("images_evaluated".into(), JsonValue::Number(evals.len() as f64));
        root.insert("pass_count".into(), JsonValue::Number(pass_cnt as f64));
        root.insert("warn_count".into(), JsonValue::Number(warn_cnt as f64));
        root.insert("reject_count".into(), JsonValue::Number(reject_cnt as f64));
        root.insert("mean_composite_score".into(), JsonValue::Number(round_n(mean_score, 2)));
        root.insert("batch_wall_ms".into(), JsonValue::Number(round_n(batch_wall_ms, 3)));
        root.insert(
            "results".into(),
            JsonValue::Array(evals.iter().map(|e| e.to_json_value()).collect()),
        );
        let pretty = JsonValue::Object(root).to_json_pretty();

        if let Some(oj) = &out_json {
            let op = Path::new(oj);
            if let Some(parent) = op.parent() {
                if !parent.as_os_str().is_empty() {
                    let _ = fs::create_dir_all(parent);
                }
            }
            if let Err(e) = fs::write(op, &pretty) {
                eprintln!("Failed writing {}: {}", oj, e);
                process::exit(1);
            }
        }
        println!("{}", pretty);
        if strict_gate && any_failed {
            process::exit(2);
        }
        return;
    }

    print_usage();
    process::exit(1);
}
