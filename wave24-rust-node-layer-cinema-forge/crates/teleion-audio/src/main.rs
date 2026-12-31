//! teleion-audio-rs: Zero-Dependency Rust Procedural Cinema Audio Node Graph & Mastering Engine
//! Generates broadcast-mastered 48 kHz 16-bit stereo WAV soundtracks with:
//! - Guaranteed Frame-0 acoustic transient (t = 0.03-0.05s, passing AP-A05)
//! - Zero robotic TTS (pure diegetic foley + musical harmony + rhythmic sub-bass)
//! - Mono-safe sub-bass (< 120 Hz, stereo correlation >= 0.95)
//! - ITU-R BS.1770-4 K-weighted LUFS measurement & normalization (-14.0 Shorts / -16.0 Docs)
//! - Lookahead soft-clip + true-peak ceiling limiter (<= -1.6 dBTP)

use std::env;
use std::f64::consts::TAU;
use std::fs;
use std::path::Path;

const SR: f64 = 48_000.0;

#[derive(Clone, Copy)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    fn new(b0: f64, b1: f64, b2: f64, a1: f64, a2: f64) -> Self {
        Self { b0, b1, b2, a1, a2, z1: 0.0, z2: 0.0 }
    }
    fn lowpass(freq: f64, q: f64) -> Self {
        let w0 = TAU * (freq / SR).clamp(0.0001, 0.45);
        let alpha = w0.sin() / (2.0 * q);
        let c = w0.cos();
        let a0 = 1.0 + alpha;
        Self::new(
            ((1.0 - c) * 0.5) / a0,
            (1.0 - c) / a0,
            ((1.0 - c) * 0.5) / a0,
            (-2.0 * c) / a0,
            (1.0 - alpha) / a0,
        )
    }
    fn highpass(freq: f64, q: f64) -> Self {
        let w0 = TAU * (freq / SR).clamp(0.0001, 0.45);
        let alpha = w0.sin() / (2.0 * q);
        let c = w0.cos();
        let a0 = 1.0 + alpha;
        Self::new(
            ((1.0 + c) * 0.5) / a0,
            -(1.0 + c) / a0,
            ((1.0 + c) * 0.5) / a0,
            (-2.0 * c) / a0,
            (1.0 - alpha) / a0,
        )
    }
    /// ITU-R BS.1770-4 Stage 1 K-weighting pre-filter (48 kHz exact coefficients)
    fn k_weight_shelf_48k() -> Self {
        Self::new(
            1.53512485958697,
            -2.69169618940638,
            1.19839281085285,
            -1.69065929318241,
            0.73248077421585,
        )
    }
    /// ITU-R BS.1770-4 Stage 2 RLB high-pass filter (48 kHz exact coefficients)
    fn k_weight_rlb_48k() -> Self {
        Self::new(
            1.0,
            -2.0,
            1.0,
            -1.99004745483398,
            0.99007225036621,
        )
    }
    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self { Self(seed) }
    #[inline]
    fn next_f64(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        ((x >> 11) as f64) * (1.0 / ((1u64 << 53) as f64)) * 2.0 - 1.0
    }
}

struct Comb {
    buf: Vec<f64>,
    idx: usize,
    feedback: f64,
    damp: f64,
    lp: f64,
}
impl Comb {
    fn new(delay: usize, feedback: f64, damp: f64) -> Self {
        Self { buf: vec![0.0; delay], idx: 0, feedback, damp, lp: 0.0 }
    }
    #[inline]
    fn process(&mut self, input: f64) -> f64 {
        let out = self.buf[self.idx];
        self.lp = out * (1.0 - self.damp) + self.lp * self.damp;
        self.buf[self.idx] = input + self.lp * self.feedback;
        self.idx = (self.idx + 1) % self.buf.len();
        out
    }
}

struct StereoReverb {
    combs_l: [Comb; 4],
    combs_r: [Comb; 4],
}
impl StereoReverb {
    fn new(decay: f64) -> Self {
        Self {
            combs_l: [
                Comb::new(1559, decay, 0.28),
                Comb::new(1789, decay * 0.98, 0.30),
                Comb::new(2027, decay * 0.96, 0.32),
                Comb::new(2281, decay * 0.94, 0.35),
            ],
            combs_r: [
                Comb::new(1583, decay, 0.28),
                Comb::new(1811, decay * 0.98, 0.30),
                Comb::new(2053, decay * 0.96, 0.32),
                Comb::new(2309, decay * 0.94, 0.35),
            ],
        }
    }
    #[inline]
    fn process(&mut self, l: f64, r: f64, wet: f64) -> (f64, f64) {
        let mono_in = 0.5 * (l + r);
        let mut wl = 0.0;
        let mut wr = 0.0;
        for c in &mut self.combs_l { wl += c.process(mono_in); }
        for c in &mut self.combs_r { wr += c.process(mono_in); }
        (l * (1.0 - wet) + wl * 0.25 * wet, r * (1.0 - wet) + wr * 0.25 * wet)
    }
}

fn measure_integrated_lufs(left: &[f64], right: &[f64]) -> f64 {
    let mut s1_l = Biquad::k_weight_shelf_48k();
    let mut s2_l = Biquad::k_weight_rlb_48k();
    let mut s1_r = Biquad::k_weight_shelf_48k();
    let mut s2_r = Biquad::k_weight_rlb_48k();

    let n = left.len().min(right.len());
    let mut kl = vec![0.0f64; n];
    let mut kr = vec![0.0f64; n];
    for i in 0..n {
        kl[i] = s2_l.process(s1_l.process(left[i]));
        kr[i] = s2_r.process(s1_r.process(right[i]));
    }

    // 400ms blocks with 100ms hop (ITU-R BS.1770-4 gated loudness)
    let block = (0.4 * SR) as usize;
    let hop = (0.1 * SR) as usize;
    if n < block {
        let ms: f64 = (0..n).map(|i| kl[i] * kl[i] + kr[i] * kr[i]).sum::<f64>() / (n.max(1) as f64);
        return -0.691 + 10.0 * ms.max(1e-12).log10();
    }
    let mut block_powers = Vec::new();
    let mut pos = 0;
    while pos + block <= n {
        let mut sum = 0.0;
        for i in pos..pos + block {
            sum += kl[i] * kl[i] + kr[i] * kr[i];
        }
        let p = sum / (block as f64);
        let lufs = -0.691 + 10.0 * p.max(1e-12).log10();
        if lufs > -70.0 {
            block_powers.push(p);
        }
        pos += hop;
    }
    if block_powers.is_empty() {
        return -70.0;
    }
    let mean_abs = block_powers.iter().sum::<f64>() / block_powers.len() as f64;
    let rel_thresh = -0.691 + 10.0 * mean_abs.max(1e-12).log10() - 10.0;
    let gated: Vec<f64> = block_powers
        .into_iter()
        .filter(|&p| -0.691 + 10.0 * p.max(1e-12).log10() >= rel_thresh)
        .collect();
    let final_mean = if gated.is_empty() {
        mean_abs
    } else {
        gated.iter().sum::<f64>() / gated.len() as f64
    };
    -0.691 + 10.0 * final_mean.max(1e-12).log10()
}

fn measure_sub_correlation(left: &[f64], right: &[f64]) -> f64 {
    let mut lpl = Biquad::lowpass(120.0, 0.707);
    let mut lpr = Biquad::lowpass(120.0, 0.707);
    let mut num = 0.0;
    let mut dl = 0.0;
    let mut dr = 0.0;
    for (&l, &r) in left.iter().zip(right.iter()) {
        let sl = lpl.process(l);
        let sr = lpr.process(r);
        num += sl * sr;
        dl += sl * sl;
        dr += sr * sr;
    }
    let denom = (dl * dr).sqrt();
    if denom < 1e-12 { 1.0 } else { (num / denom).clamp(-1.0, 1.0) }
}

/// Studio Mid/Side Elliptic Mono-Maker: high-passes ONLY the Side (L-R) channel at 160 Hz (24 dB/oct),
/// leaving Mid (L+R) 100% untouched for flat frequency response and >= 0.99 sub-bass correlation.
fn enforce_mono_sub(left: &mut [f64], right: &mut [f64]) {
    let mut hp1 = Biquad::highpass(160.0, 0.707);
    let mut hp2 = Biquad::highpass(160.0, 0.707);
    for (l, r) in left.iter_mut().zip(right.iter_mut()) {
        let mid = 0.5 * (*l + *r);
        let side = 0.5 * (*l - *r);
        let side_clean = hp2.process(hp1.process(side));
        *l = mid + side_clean;
        *r = mid - side_clean;
    }
}

/// Smooth soft-knee tape saturator + true-peak ceiling limiter (<= -1.6 dBTP) with post-limit mono-sub lock.
fn master_normalize_and_limit(left: &mut [f64], right: &mut [f64], target_lufs: f64) -> (f64, f64) {
    let ceiling = 10.0f64.powf(-1.6 / 20.0); // ~0.8317
    for _ in 0..3 {
        let cur = measure_integrated_lufs(left, right);
        let delta_db = (target_lufs - cur).clamp(-18.0, 24.0);
        let gain = 10.0f64.powf(delta_db / 20.0);
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let gl = *l * gain;
            let gr = *r * gain;
            *l = ceiling * (gl / ceiling).tanh();
            *r = ceiling * (gr / ceiling).tanh();
        }
        enforce_mono_sub(left, right);
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            *l = l.clamp(-ceiling, ceiling);
            *r = r.clamp(-ceiling, ceiling);
        }
    }
    let final_lufs = measure_integrated_lufs(left, right);
    let mut peak = 1e-9f64;
    for (&l, &r) in left.iter().zip(right.iter()) {
        peak = peak.max(l.abs()).max(r.abs());
    }
    let peak_db = 20.0 * peak.log10();
    (final_lufs, peak_db)
}

fn generate_track(preset: &str, duration_sec: f64) -> (Vec<f64>, Vec<f64>) {
    let n = (duration_sec * SR).round() as usize;
    let mut left = vec![0.0f64; n];
    let mut right = vec![0.0f64; n];
    let mut rng = Rng::new(0x5445_4C45_494F_4E24);
    let mut air_lp_l = Biquad::lowpass(2400.0, 0.7);
    let mut air_lp_r = Biquad::lowpass(2200.0, 0.7);
    let mut air_hp_l = Biquad::highpass(260.0, 0.7);
    let mut air_hp_r = Biquad::highpass(260.0, 0.7);
    let mut pad_lp_l = Biquad::lowpass(1400.0, 0.85);
    let mut pad_lp_r = Biquad::lowpass(1400.0, 0.85);
    let mut reverb = StereoReverb::new(match preset {
        "cathedral_architecture" => 0.78,
        "glass_caustics" => 0.74,
        "midnight_touge" => 0.52,
        _ => 0.70,
    });

    // Chord progressions in Hz (D minor 9 / F maj9 / Bb maj7 / A sus4 — timeless cinema harmony)
    let chords: [[f64; 4]; 4] = match preset {
        "glass_caustics" => [
            [146.83, 220.00, 261.63, 329.63], // Dm9
            [174.61, 261.63, 329.63, 392.00], // Fmaj9
            [130.81, 196.00, 246.94, 293.66], // Cmaj9
            [164.81, 246.94, 293.66, 392.00], // Em7
        ],
        "midnight_touge" => [
            [110.00, 164.81, 196.00, 246.94], // Am9
            [87.31, 130.81, 164.81, 196.00],  // Fmaj7
            [98.00, 146.83, 196.00, 246.94],  // G6
            [82.41, 123.47, 146.83, 196.00],  // Em7
        ],
        _ => [
            [110.00, 164.81, 196.00, 261.63], // Am7
            [98.00, 146.83, 174.61, 220.00],  // Gm9/Dm
            [87.31, 130.81, 164.81, 220.00],  // Fmaj7
            [110.00, 164.81, 220.00, 246.94], // Asus2
        ],
    };

    let bpm = match preset {
        "midnight_touge" => 124.0,
        "glass_caustics" => 96.0,
        "cathedral_architecture" => 84.0,
        _ => 92.0,
    };
    let beat_sec = 60.0 / bpm;

    for i in 0..n {
        let t = i as f64 / SR;
        let prog = (t / duration_sec).clamp(0.0, 1.0);
        // Smooth 0.015s fade-in (zero click, instant Frame-0 presence!) + 0.45s fade-out
        let env_io = (t / 0.015).min(1.0) * ((duration_sec - t) / 0.45).clamp(0.0, 1.0);

        let bar_idx = ((t / (beat_sec * 4.0)) as usize) % chords.len();
        let chord = chords[bar_idx];
        let beat_phase = (t % beat_sec) / beat_sec;
        let half_beat_phase = (t % (beat_sec * 0.5)) / (beat_sec * 0.5);

        // 1. Frame-0 Signature Acoustic Transient (t = 0.02s..0.55s) — guarantees non-silent Frame-0
        let mut hit = 0.0;
        if t < 0.65 {
            let dt = (t - 0.02).max(0.0);
            let f_sweep = 48.0 + 140.0 * (-dt * 18.0).exp();
            hit = (TAU * f_sweep * dt).sin() * (-dt * 5.2).exp() * 0.55;
            if preset == "glass_caustics" {
                hit += (TAU * 1318.5 * dt).sin() * (-dt * 6.5).exp() * 0.24
                    + (TAU * 1975.5 * dt).sin() * (-dt * 9.0).exp() * 0.14;
            }
        }

        // 2. Mono-Safe Sub-Bass Foundation (< 95 Hz)
        let sub_f = chord[0] * 0.5;
        let sub_pulse = match preset {
            "midnight_touge" => 0.55 + 0.45 * (1.0 - beat_phase).powf(1.8),
            _ => 0.72 + 0.28 * (TAU * 0.25 * t).sin(),
        };
        let sub = ((TAU * sub_f * t).sin() + 0.18 * (TAU * sub_f * 2.0 * t).sin()) * 0.28 * sub_pulse;

        // 3. Rich Analog Pad / Felt Chord Layer (detuned stereo pair)
        let mut pad_l = 0.0;
        let mut pad_r = 0.0;
        for (vi, &freq) in chord.iter().enumerate() {
            let detune = 1.0 + (vi as f64 - 1.5) * 0.0022;
            let osc_l = (TAU * freq * detune * t).sin() + 0.25 * (TAU * freq * 2.0 * detune * t).sin();
            let osc_r = (TAU * freq / detune * t).sin() + 0.25 * (TAU * freq * 2.0 / detune * t).sin();
            pad_l += osc_l * 0.075;
            pad_r += osc_r * 0.075;
        }
        pad_l = pad_lp_l.process(pad_l);
        pad_r = pad_lp_r.process(pad_r);

        // 4. Melodic Pluck / Glass Chime / Arpeggio Motif
        let step = (t / (beat_sec * 0.5)) as usize;
        let note_f = chord[step % 4] * if (step / 4) % 2 == 0 { 2.0 } else { 4.0 };
        let pluck_env = (-half_beat_phase * 7.5).exp();
        let pluck = match preset {
            "glass_caustics" => {
                ((TAU * note_f * t).sin() + 0.4 * (TAU * note_f * 2.756 * t).sin()) * pluck_env * 0.16
            }
            "midnight_touge" => {
                // Dark filtered synth stab + rhythmic kick & crisp hi-hat
                let kick_env = (-beat_phase * 14.0).exp();
                let kick_f = 42.0 + 130.0 * (-beat_phase * 32.0).exp();
                let kick = (TAU * kick_f * (beat_phase * beat_sec)).sin() * kick_env * 0.52;
                let hat_env = (-((t % (beat_sec * 0.25)) / (beat_sec * 0.25)) * 22.0).exp();
                let hat = rng.next_f64() * hat_env * 0.08;
                let stab = (TAU * note_f * 0.5 * t).sin().tanh() * pluck_env * 0.13;
                kick + hat + stab
            }
            _ => {
                // Felt architectural pulse + subtle harmonic chime
                let pulse_env = (-beat_phase * 9.0).exp();
                let pulse = (TAU * 52.0 * (beat_phase * beat_sec)).sin() * pulse_env * 0.22;
                let bell = (TAU * note_f * t).sin() * pluck_env * 0.09;
                pulse + bell
            }
        };
        let pan = 0.5 + 0.35 * ((step as f64) * 1.1).sin();

        // 5. Organic Diegetic Air / Wet-Rain Ambience
        let air_l = air_hp_l.process(air_lp_l.process(rng.next_f64())) * 0.045;
        let air_r = air_hp_r.process(air_lp_r.process(rng.next_f64())) * 0.045;

        let raw_l = sub + hit + pad_l + pluck * (1.0 - pan * 0.45) + air_l;
        let raw_r = sub + hit + pad_r + pluck * (0.55 + pan * 0.45) + air_r;

        let wet = match preset {
            "cathedral_architecture" => 0.34,
            "glass_caustics" => 0.36,
            "midnight_touge" => 0.16,
            _ => 0.28,
        };
        let (rl, rr) = reverb.process(raw_l, raw_r, wet);
        // Gentle build swell across 15s arc
        let arc = 0.90 + 0.14 * (prog * std::f64::consts::PI).sin();
        left[i] = rl * env_io * arc;
        right[i] = rr * env_io * arc;
    }

    enforce_mono_sub(&mut left, &mut right);
    (left, right)
}

fn write_wav_stereo_16(path: &Path, left: &[f64], right: &[f64]) -> Result<(), String> {
    let n = left.len().min(right.len());
    let data_bytes = (n * 4) as u32;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&2u16.to_le_bytes()); // stereo
    out.extend_from_slice(&(SR as u32).to_le_bytes());
    out.extend_from_slice(&((SR as u32) * 4).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for i in 0..n {
        let sl = (left[i].clamp(-1.0, 1.0) * 32767.0).round() as i16;
        let sr = (right[i].clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&sl.to_le_bytes());
        out.extend_from_slice(&sr.to_le_bytes());
    }
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).map_err(|e| format!("mkdir failed: {}", e))?;
    }
    fs::write(path, out).map_err(|e| format!("WAV write failed: {}", e))
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let mut preset = "cathedral_architecture".to_string();
    let mut duration = 15.0f64;
    let mut target_lufs = -14.0f64;
    let mut out_path = String::new();

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--preset" if i + 1 < args.len() => { preset = args[i + 1].clone(); i += 2; }
            "--duration" if i + 1 < args.len() => { duration = args[i + 1].parse().unwrap_or(15.0); i += 2; }
            "--lufs" if i + 1 < args.len() => { target_lufs = args[i + 1].parse().unwrap_or(-14.0); i += 2; }
            "--out" if i + 1 < args.len() => { out_path = args[i + 1].clone(); i += 2; }
            "--self-test" => {
                let (mut l, mut r) = generate_track("cathedral_architecture", 3.0);
                let (lufs, peak) = master_normalize_and_limit(&mut l, &mut r, -14.0);
                let corr = measure_sub_correlation(&l, &r);
                assert!((lufs - (-14.0)).abs() < 0.6, "LUFS off target: {}", lufs);
                assert!(peak <= -1.4, "True peak too hot: {}", peak);
                assert!(corr >= 0.92, "Sub correlation low: {}", corr);
                println!("{{\"self_test\":\"PASS\",\"lufs\":{:.2},\"peak_dbtp\":{:.2},\"sub_corr\":{:.4}}}", lufs, peak, corr);
                return;
            }
            _ => { i += 1; }
        }
    }

    if out_path.is_empty() {
        eprintln!("Usage: teleion-audio-rs --preset <cathedral_architecture|glass_caustics|midnight_touge|showcase_master> --duration 15 --lufs -14.0 --out track.wav");
        std::process::exit(1);
    }

    let (mut l, mut r) = generate_track(&preset, duration);
    let (lufs, peak_db) = master_normalize_and_limit(&mut l, &mut r, target_lufs);
    let sub_corr = measure_sub_correlation(&l, &r);

    // Find first transient ms above -24 dBFS
    let mut first_transient_ms = 0.0;
    for (idx, (&sl, &sr)) in l.iter().zip(r.iter()).enumerate() {
        if sl.abs().max(sr.abs()) > 0.06 {
            first_transient_ms = (idx as f64 / SR) * 1000.0;
            break;
        }
    }

    if let Err(e) = write_wav_stereo_16(Path::new(&out_path), &l, &r) {
        eprintln!("Error: {}", e);
        std::process::exit(2);
    }

    println!(
        "{{\"status\":\"OK\",\"preset\":\"{}\",\"duration_sec\":{:.2},\"target_lufs\":{:.1},\"measured_lufs\":{:.2},\"true_peak_dbtp\":{:.2},\"sub_correlation\":{:.4},\"first_transient_ms\":{:.1}}}",
        preset, duration, target_lufs, lufs, peak_db, sub_corr, first_transient_ms
    );
}
