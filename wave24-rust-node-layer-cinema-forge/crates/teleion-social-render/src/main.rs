//! teleion-social-render-rs: Multi-Threaded Zero-Dependency Rust Social Cinema Renderer
//! Executes the exact same 22-node OmniNode DAG & Kodak 2383 / OmniLayer v2.1 optical engine
//! to render:
//!   1. `--mode reel`: Multi-shot 9:16 / 16:9 cinema reels piped directly to ffmpeg RGB24 stdin
//!      in memory-safe parallel mini-batches (6 frames/batch, < 400 MB RAM on M2 8GB),
//!      with Frame-0 immediate luminance, 0.35s crossfades, animated kinetic word captions,
//!      SRT + WebVTT caption files (<= 165 WPM, <= 2 lines/cue), and 4x2 8-frame contact sheet.
//!   2. `--mode carousel`: 5 high-res 1080x1350 (4:5) photographic editorial slides +
//!      5-up overview proof sheet PNG + social caption/hashtag metadata JSON.
//!   3. `--mode split-sheet`: 2x2 Before/After optical comparison proof sheet PNG.
//!   4. `--self-test`: Fast in-memory verification of all 3 pipelines + AP-R14 chroma guard.

use std::collections::{BTreeMap, HashMap};
use std::env;
use std::f32::consts::{PI, TAU};
use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Instant;

use teleion_core::color::{
    agx_tonemap_linear, apply_oklab_chroma_ceiling, kodak_2383_grade, linear_to_oklab,
    luma_rec709, oklab_chroma, oklab_to_srgb, srgb_to_linear, srgb_to_oklab,
};
use teleion_core::json::{parse_json, JsonValue};
use teleion_core::optics::{
    apply_anamorphic_streak, apply_chromatic_edge, apply_film_grain_35mm, apply_film_halation,
    apply_guided_detail_restore, apply_optical_dof_band, apply_vignette, box_blur_plane,
    guided_filter_plane,
};
use teleion_core::png_io::{load_image, save_png, ImageBuf};
use teleion_core::sha256::sha256_hex;
use teleion_core::typography::{
    draw_kinetic_caption, draw_rounded_rect, draw_text_sdf, draw_vertical_scrim, measure_text_px,
};

// =========================================================================
// Shared Helpers & Path Resolution (Zero /Users/<name>/ in JSON outputs!)
// =========================================================================

fn sanitize_path_for_json(p: &str) -> String {
    if p.contains("/Users/") || p.starts_with('/') {
        Path::new(p)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("asset")
            .to_string()
    } else {
        p.to_string()
    }
}

fn resolve_asset_path(raw: &str, base_dir: Option<&Path>) -> PathBuf {
    let direct = PathBuf::from(raw);
    if direct.exists() {
        return direct;
    }
    if let Some(dir) = base_dir {
        let rel = dir.join(raw);
        if rel.exists() {
            return rel;
        }
        // Try parent of spec dir (e.g. project root when spec is inside specs/)
        if let Some(parent) = dir.parent() {
            let up = parent.join(raw);
            if up.exists() {
                return up;
            }
        }
    }
    direct
}

#[inline]
fn ease_out_expo(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t >= 1.0 {
        1.0
    } else {
        1.0 - 2.0f32.powf(-10.0 * t)
    }
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let denom = edge1 - edge0;
    if denom.abs() < 1e-6 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / denom).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn angle_diff_deg(a: f32, b: f32) -> f32 {
    let d = (a - b + 180.0).rem_euclid(360.0) - 180.0;
    d.abs()
}

fn param_f32(params: &BTreeMap<String, JsonValue>, key: &str, default: f32) -> f32 {
    params.get(key).and_then(|v| v.as_f64()).map(|v| v as f32).unwrap_or(default)
}

fn param_usize(params: &BTreeMap<String, JsonValue>, key: &str, default: usize) -> usize {
    params
        .get(key)
        .and_then(|v| v.as_f64())
        .map(|v| v.max(0.0).round() as usize)
        .unwrap_or(default)
}

fn param_i64(params: &BTreeMap<String, JsonValue>, key: &str, default: i64) -> i64 {
    params.get(key).and_then(|v| v.as_i64()).unwrap_or(default)
}

fn param_bool(params: &BTreeMap<String, JsonValue>, key: &str, default: bool) -> bool {
    params.get(key).and_then(|v| v.as_bool()).unwrap_or(default)
}

fn param_str<'a>(params: &'a BTreeMap<String, JsonValue>, key: &str, default: &'a str) -> &'a str {
    params.get(key).and_then(|v| v.as_str()).unwrap_or(default)
}

fn param_rgb(params: &BTreeMap<String, JsonValue>, key: &str, default: [f32; 3]) -> [f32; 3] {
    parse_rgb_array_norm(params.get(key), default)
}

fn parse_rgb_array_norm(val: Option<&JsonValue>, default: [f32; 3]) -> [f32; 3] {
    if let Some(arr) = val.and_then(|v| v.as_array()) {
        if arr.len() >= 3 {
            let mut r = arr[0].as_f64().unwrap_or(default[0] as f64) as f32;
            let mut g = arr[1].as_f64().unwrap_or(default[1] as f64) as f32;
            let mut b = arr[2].as_f64().unwrap_or(default[2] as f64) as f32;
            if r > 1.0 || g > 1.0 || b > 1.0 {
                r /= 255.0;
                g /= 255.0;
                b /= 255.0;
            }
            return [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)];
        }
    }
    default
}

fn param_words(params: &BTreeMap<String, JsonValue>) -> Vec<String> {
    if let Some(arr) = params.get("words").and_then(|v| v.as_array()) {
        let out: Vec<String> = arr
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.to_string()))
            .filter(|s| !s.is_empty())
            .collect();
        if !out.is_empty() {
            return out;
        }
    }
    if let Some(text) = params.get("text").and_then(|v| v.as_str()) {
        let out: Vec<String> = text.split_whitespace().map(|s| s.to_string()).collect();
        if !out.is_empty() {
            return out;
        }
    }
    vec!["RUST".into(), "35MM".into(), "KODAK".into(), "2383".into()]
}

// =========================================================================
// Embedded 22-Node OmniNode DAG Engine (exact parity with teleion-nodegraph-rs)
// =========================================================================

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Ident(String),
    Seq,
    Par,
    Merge,
    LParen,
    RParen,
}

fn tokenize_composition(src: &str) -> Result<Vec<Token>, String> {
    let bytes = src.as_bytes();
    let mut i = 0usize;
    let mut out = Vec::new();
    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b' ' | b'\t' | b'\r' | b'\n' => i += 1,
            b'(' => {
                out.push(Token::LParen);
                i += 1;
            }
            b')' => {
                out.push(Token::RParen);
                i += 1;
            }
            b'|' => {
                out.push(Token::Merge);
                i += 1;
            }
            b'>' if i + 1 < bytes.len() && bytes[i + 1] == b'>' => {
                out.push(Token::Seq);
                i += 2;
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => {
                out.push(Token::Par);
                i += 2;
            }
            c if c.is_ascii_alphanumeric() || c == b'_' || c == b'-' => {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'-')
                {
                    i += 1;
                }
                let s = std::str::from_utf8(&bytes[start..i]).map_err(|_| "UTF-8 error")?;
                out.push(Token::Ident(s.to_string()));
            }
            other => {
                return Err(format!("Unexpected char '{}' in composition", other as char));
            }
        }
    }
    Ok(out)
}

#[derive(Debug, Clone)]
enum Expr {
    Node(String),
    Seq(Box<Expr>, Box<Expr>),
    Par(Box<Expr>, Box<Expr>),
    Merge(Box<Expr>, Box<Expr>),
}

struct CompParser {
    tokens: Vec<Token>,
    pos: usize,
}

impl CompParser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }
    fn next(&mut self) -> Option<Token> {
        if self.pos < self.tokens.len() {
            let t = self.tokens[self.pos].clone();
            self.pos += 1;
            Some(t)
        } else {
            None
        }
    }
    fn parse_expr(&mut self) -> Result<Expr, String> {
        self.parse_merge()
    }
    fn parse_merge(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_par()?;
        while matches!(self.peek(), Some(Token::Merge)) {
            self.next();
            let rhs = self.parse_par()?;
            lhs = Expr::Merge(Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }
    fn parse_par(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_seq()?;
        while matches!(self.peek(), Some(Token::Par)) {
            self.next();
            let rhs = self.parse_seq()?;
            lhs = Expr::Par(Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }
    fn parse_seq(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_atom()?;
        while matches!(self.peek(), Some(Token::Seq)) {
            self.next();
            let rhs = self.parse_atom()?;
            lhs = Expr::Seq(Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }
    fn parse_atom(&mut self) -> Result<Expr, String> {
        match self.next() {
            Some(Token::Ident(id)) => Ok(Expr::Node(id)),
            Some(Token::LParen) => {
                let inner = self.parse_expr()?;
                match self.next() {
                    Some(Token::RParen) => Ok(inner),
                    _ => Err("Expected ')' in composition".into()),
                }
            }
            other => Err(format!("Unexpected token {:?} in composition", other)),
        }
    }
}

fn parse_composition(src: &str) -> Result<Expr, String> {
    let tokens = tokenize_composition(src)?;
    if tokens.is_empty() {
        return Err("Empty composition".into());
    }
    let mut p = CompParser { tokens, pos: 0 };
    let expr = p.parse_expr()?;
    if p.pos != p.tokens.len() {
        return Err("Trailing tokens in composition".into());
    }
    Ok(expr)
}

#[derive(Debug, Clone)]
struct GraphNode {
    id: String,
    kind: String,
    params: BTreeMap<String, JsonValue>,
}

#[derive(Debug, Clone)]
struct NodeGraph {
    ast: Expr,
    nodes: Vec<GraphNode>,
    node_map: HashMap<String, usize>,
    has_split_node: bool,
}

impl NodeGraph {
    fn from_json_str(src: &str) -> Result<Self, String> {
        let val = parse_json(src)?;
        let nodes_arr = val
            .get("nodes")
            .and_then(|v| v.as_array())
            .ok_or_else(|| "Graph JSON missing 'nodes'".to_string())?;
        let mut nodes = Vec::with_capacity(nodes_arr.len());
        let mut node_map = HashMap::new();
        let mut has_split_node = false;
        for n in nodes_arr {
            let id = n.get_str("id").ok_or("Node missing 'id'")?.to_string();
            let kind = n.get_str("kind").ok_or("Node missing 'kind'")?.to_string();
            if kind == "BeforeAfterSplit" {
                has_split_node = true;
            }
            let params = n
                .get("params")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
            node_map.insert(id.clone(), nodes.len());
            nodes.push(GraphNode { id, kind, params });
        }
        let composition = val
            .get_str("composition")
            .map(|s| s.to_string())
            .unwrap_or_else(|| nodes.iter().map(|n| n.id.as_str()).collect::<Vec<_>>().join(" >> "));
        let ast = parse_composition(&composition)?;
        Ok(Self {
            ast,
            nodes,
            node_map,
            has_split_node,
        })
    }

    fn default_kodak2383() -> Self {
        let src = r#"{
          "schema": "teleion.rust.nodegraph.v1",
          "name": "Default Kodak 2383 Optics",
          "composition": "in_src >> crop >> agx >> kodak >> guided_detail >> halation >> grain >> vignette >> chroma_clamp",
          "nodes": [
            {"id":"in_src","kind":"InputSource","x":0,"y":0,"params":{"exposure_gain":1.0}},
            {"id":"crop","kind":"SmartAspectCrop","x":1,"y":0,"params":{"aspect":"preserve","cx":0.5,"cy":0.5,"zoom_start":1.0,"zoom_end":1.06}},
            {"id":"agx","kind":"AgxToneMap","x":2,"y":0,"params":{"exposure_ev":0.05,"blend":0.58}},
            {"id":"kodak","kind":"Kodak2383PrintLut","x":3,"y":0,"params":{"strength":0.80,"warmth":0.88,"shadow_cyan":0.74,"contrast":1.12}},
            {"id":"guided_detail","kind":"GuidedDetailRestore","x":4,"y":0,"params":{"radius":6,"eps":0.014,"boost":0.36}},
            {"id":"halation","kind":"FilmHalation","x":5,"y":0,"params":{"threshold":0.76,"strength":0.26,"radius":10}},
            {"id":"grain","kind":"FilmGrain35mm","x":6,"y":0,"params":{"amount":0.019,"seed_offset":2383}},
            {"id":"vignette","kind":"VignetteOptics","x":7,"y":0,"params":{"strength":0.15}},
            {"id":"chroma_clamp","kind":"OklabChromaClamp","x":8,"y":0,"params":{"soft_cap":0.118,"hard_cap":0.142}}
          ]
        }"#;
        Self::from_json_str(src).unwrap()
    }

    fn apply_crop_motion(
        &mut self,
        cx: f32,
        cy: f32,
        zoom_start: f32,
        zoom_end: f32,
        pan_x_start: f32,
        pan_x_end: f32,
        pan_y_start: f32,
        pan_y_end: f32,
    ) {
        if let Some(crop) = self.nodes.iter_mut().find(|n| n.kind == "SmartAspectCrop") {
            crop.params.insert("cx".into(), JsonValue::Number(cx as f64));
            crop.params.insert("cy".into(), JsonValue::Number(cy as f64));
            crop.params.insert("zoom_start".into(), JsonValue::Number(zoom_start as f64));
            crop.params.insert("zoom_end".into(), JsonValue::Number(zoom_end as f64));
            crop.params.insert("pan_x_start".into(), JsonValue::Number(pan_x_start as f64));
            crop.params.insert("pan_x_end".into(), JsonValue::Number(pan_x_end as f64));
            crop.params.insert("pan_y_start".into(), JsonValue::Number(pan_y_start as f64));
            crop.params.insert("pan_y_end".into(), JsonValue::Number(pan_y_end as f64));
        }
    }
}

fn ensure_matching_size(img: &ImageBuf, w: usize, h: usize) -> ImageBuf {
    if img.width == w && img.height == h {
        img.clone()
    } else {
        img.crop_resize(0.0, 0.0, img.width as f32, img.height as f32, w, h)
    }
}

fn cover_crop_resize(img: &ImageBuf, dst_w: usize, dst_h: usize, cx: f32, cy: f32, zoom: f32) -> ImageBuf {
    let in_w = img.width.max(1) as f32;
    let in_h = img.height.max(1) as f32;
    let target_aspect = dst_w as f32 / dst_h as f32;
    let src_aspect = in_w / in_h;
    let (base_w, base_h) = if src_aspect > target_aspect {
        (in_h * target_aspect, in_h)
    } else {
        (in_w, in_w / target_aspect)
    };
    let z = zoom.max(1.0);
    let cw = (base_w / z).clamp(4.0, in_w);
    let ch = (base_h / z).clamp(4.0, in_h);
    let sx = (cx * in_w - cw * 0.5).clamp(0.0, (in_w - cw).max(0.0));
    let sy = (cy * in_h - ch * 0.5).clamp(0.0, (in_h - ch).max(0.0));
    img.crop_resize(sx, sy, cw, ch, dst_w, dst_h)
}

fn apply_agx_node(img: &mut ImageBuf, exposure_ev: f32, blend: f32) {
    let b = blend.clamp(0.0, 1.0);
    if b <= 0.0001 {
        return;
    }
    for px in img.data.chunks_exact_mut(3) {
        let srgb = [px[0], px[1], px[2]];
        let agx = agx_tonemap_linear(srgb_to_linear(srgb), exposure_ev);
        px[0] = (srgb[0] + (agx[0] - srgb[0]) * b).clamp(0.0, 1.0);
        px[1] = (srgb[1] + (agx[1] - srgb[1]) * b).clamp(0.0, 1.0);
        px[2] = (srgb[2] + (agx[2] - srgb[2]) * b).clamp(0.0, 1.0);
    }
}

fn apply_kodak2383_node(img: &mut ImageBuf, strength: f32, warmth: f32, shadow_cyan: f32, contrast: f32) {
    for px in img.data.chunks_exact_mut(3) {
        let out = kodak_2383_grade([px[0], px[1], px[2]], strength, warmth, shadow_cyan, contrast);
        px[0] = out[0];
        px[1] = out[1];
        px[2] = out[2];
    }
}

fn apply_smart_aspect_crop(
    img: &ImageBuf,
    params: &BTreeMap<String, JsonValue>,
    t: f32,
    override_w: Option<usize>,
    override_h: Option<usize>,
) -> ImageBuf {
    let in_w = img.width.max(1);
    let in_h = img.height.max(1);
    let aspect_str = param_str(params, "aspect", "preserve");
    let param_w = param_usize(params, "width", 0);
    let param_h = param_usize(params, "height", 0);

    let (dst_w, dst_h) = if let (Some(ow), Some(oh)) = (override_w, override_h) {
        (ow.max(16), oh.max(16))
    } else if param_w > 0 && param_h > 0 {
        (param_w.max(16), param_h.max(16))
    } else {
        match aspect_str {
            "9:16" => {
                let h = in_h;
                let w = ((h as f32 * 9.0 / 16.0).round() as usize).max(16).min(in_w);
                (w, ((w as f32 * 16.0 / 9.0).round() as usize).max(16).min(in_h))
            }
            "4:5" => {
                let h = in_h;
                let w = ((h as f32 * 4.0 / 5.0).round() as usize).max(16).min(in_w);
                (w, ((w as f32 * 5.0 / 4.0).round() as usize).max(16).min(in_h))
            }
            "1:1" => {
                let s = in_w.min(in_h);
                (s, s)
            }
            "16:9" => {
                let w = in_w;
                let h = ((w as f32 * 9.0 / 16.0).round() as usize).max(16).min(in_h);
                (((h as f32 * 16.0 / 9.0).round() as usize).max(16).min(in_w), h)
            }
            _ => (in_w, in_h),
        }
    };

    let target_aspect = dst_w as f32 / dst_h as f32;
    let src_aspect = in_w as f32 / in_h as f32;
    let (base_w, base_h) = if src_aspect > target_aspect {
        (in_h as f32 * target_aspect, in_h as f32)
    } else {
        (in_w as f32, in_w as f32 / target_aspect)
    };

    let e = ease_out_expo(t);
    let z0 = param_f32(params, "zoom_start", 1.0).max(1.0);
    let z1 = param_f32(params, "zoom_end", z0).max(1.0);
    let zoom = z0 + (z1 - z0) * e;

    let cx = param_f32(params, "cx", 0.5).clamp(0.0, 1.0);
    let cy = param_f32(params, "cy", 0.5).clamp(0.0, 1.0);
    let px0 = param_f32(params, "pan_x_start", 0.0);
    let px1 = param_f32(params, "pan_x_end", 0.0);
    let py0 = param_f32(params, "pan_y_start", 0.0);
    let py1 = param_f32(params, "pan_y_end", 0.0);
    let pan_x = px0 + (px1 - px0) * e;
    let pan_y = py0 + (py1 - py0) * e;

    let crop_w = (base_w / zoom).clamp(4.0, in_w as f32);
    let crop_h = (base_h / zoom).clamp(4.0, in_h as f32);
    let center_x = (cx + pan_x) * in_w as f32;
    let center_y = (cy + pan_y) * in_h as f32;
    let src_x = (center_x - crop_w * 0.5).clamp(0.0, (in_w as f32 - crop_w).max(0.0));
    let src_y = (center_y - crop_h * 0.5).clamp(0.0, (in_h as f32 - crop_h).max(0.0));

    img.crop_resize(src_x, src_y, crop_w, crop_h, dst_w, dst_h)
}

fn apply_oklab_selective_grade(
    img: &mut ImageBuf,
    target_hue_deg: f32,
    hue_width_deg: f32,
    min_chroma: f32,
    tint_rgb: [f32; 3],
    strength: f32,
    luminance_lock: f32,
    guided_radius: usize,
) {
    let str_c = strength.clamp(0.0, 1.0);
    if str_c <= 0.001 {
        return;
    }
    let w = img.width;
    let h = img.height;
    let n = w * h;
    let tint_lab = srgb_to_oklab(tint_rgb);
    let mut luma = vec![0.0f32; n];
    let mut raw_mask = vec![0.0f32; n];
    let mut labs = vec![[0.0f32; 3]; n];
    let target_h = target_hue_deg.rem_euclid(360.0);
    let width_h = hue_width_deg.clamp(5.0, 180.0);

    for i in 0..n {
        let rgb = [img.data[i * 3], img.data[i * 3 + 1], img.data[i * 3 + 2]];
        luma[i] = luma_rec709(rgb);
        let lab = srgb_to_oklab(rgb);
        labs[i] = lab;
        let c = oklab_chroma(lab);
        let h_deg = lab[2].atan2(lab[1]).to_degrees().rem_euclid(360.0);
        let hue_w = if width_h >= 179.0 {
            1.0
        } else {
            1.0 - smoothstep(width_h * 0.25, width_h, angle_diff_deg(h_deg, target_h))
        };
        let chroma_w = if min_chroma <= 0.0001 {
            1.0
        } else {
            smoothstep(min_chroma * 0.4, min_chroma * 1.6, c)
        };
        let lum_w = smoothstep(0.04, 0.14, lab[0]) * (1.0 - smoothstep(0.88, 0.98, lab[0]));
        raw_mask[i] = (hue_w * chroma_w * lum_w).clamp(0.0, 1.0);
    }

    let mask = if guided_radius > 0 {
        guided_filter_plane(&luma, &raw_mask, w, h, guided_radius.min(18), 0.012)
    } else {
        raw_mask
    };

    let lum_lock = luminance_lock.clamp(0.0, 1.0);
    for i in 0..n {
        let m = mask[i] * str_c;
        if m <= 0.0005 {
            continue;
        }
        let lab = labs[i];
        let nl = lab[0] + (tint_lab[0] - lab[0]) * (m * (1.0 - lum_lock));
        let na = lab[1] + (tint_lab[1] - lab[1]) * m;
        let nb = lab[2] + (tint_lab[2] - lab[2]) * m;
        let out = oklab_to_srgb([nl.clamp(0.0, 1.0), na, nb]);
        img.data[i * 3] = out[0];
        img.data[i * 3 + 1] = out[1];
        img.data[i * 3 + 2] = out[2];
    }
}

fn apply_micro_contrast_leadr(
    img: &mut ImageBuf,
    fine_radius: usize,
    coarse_radius: usize,
    fine_boost: f32,
    coarse_boost: f32,
    shadow_protect: f32,
    highlight_protect: f32,
) {
    let w = img.width;
    let h = img.height;
    let n = w * h;
    let mut luma = vec![0.0f32; n];
    for i in 0..n {
        luma[i] = luma_rec709([img.data[i * 3], img.data[i * 3 + 1], img.data[i * 3 + 2]]);
    }
    let fine_blur = box_blur_plane(&luma, w, h, fine_radius.max(1));
    let coarse_blur = box_blur_plane(&luma, w, h, coarse_radius.max(2));
    let sp = shadow_protect.clamp(0.02, 0.45);
    let hp = highlight_protect.clamp(0.55, 0.98);
    for i in 0..n {
        let l = luma[i];
        let fine = l - fine_blur[i];
        let coarse = fine_blur[i] - coarse_blur[i];
        let env = smoothstep(sp * 0.35, sp, l) * (1.0 - smoothstep(hp, (hp + 0.14).min(0.995), l));
        let delta = (fine * fine_boost + coarse * coarse_boost) * env;
        if delta.abs() < 1e-5 {
            continue;
        }
        let scale = if l > 0.02 {
            ((l + delta) / l).clamp(0.70, 1.35)
        } else {
            1.0
        };
        for c in 0..3 {
            let v = img.data[i * 3 + c];
            img.data[i * 3 + c] = (v * 0.5 * scale + (v + delta) * 0.5).clamp(0.0, 1.0);
        }
    }
}

fn apply_blend_layer(base: &ImageBuf, layer_in: &ImageBuf, mode: &str, opacity: f32) -> ImageBuf {
    let op = opacity.clamp(0.0, 1.0);
    if op <= 0.0001 {
        return base.clone();
    }
    let layer_owned;
    let layer = if layer_in.width == base.width && layer_in.height == base.height {
        layer_in
    } else {
        layer_owned = ensure_matching_size(layer_in, base.width, base.height);
        &layer_owned
    };
    let mut out = base.clone();
    let mode_id: u8 = match mode {
        "screen" => 1,
        "soft_light" => 2,
        "multiply" => 3,
        "luminosity_lock" => 4,
        _ => 0,
    };
    for i in (0..out.data.len()).step_by(3) {
        let a = [base.data[i], base.data[i + 1], base.data[i + 2]];
        let b = [layer.data[i], layer.data[i + 1], layer.data[i + 2]];
        let res = match mode_id {
            1 => [
                1.0 - (1.0 - a[0]) * (1.0 - b[0]),
                1.0 - (1.0 - a[1]) * (1.0 - b[1]),
                1.0 - (1.0 - a[2]) * (1.0 - b[2]),
            ],
            2 => [
                (1.0 - 2.0 * b[0]) * a[0] * a[0] + 2.0 * b[0] * a[0],
                (1.0 - 2.0 * b[1]) * a[1] * a[1] + 2.0 * b[1] * a[1],
                (1.0 - 2.0 * b[2]) * a[2] * a[2] + 2.0 * b[2] * a[2],
            ],
            3 => [a[0] * b[0], a[1] * b[1], a[2] * b[2]],
            4 => {
                let la = srgb_to_oklab(a);
                let lb = srgb_to_oklab(b);
                oklab_to_srgb([la[0], lb[1], lb[2]])
            }
            _ => b,
        };
        out.data[i] = (a[0] + (res[0] - a[0]) * op).clamp(0.0, 1.0);
        out.data[i + 1] = (a[1] + (res[1] - a[1]) * op).clamp(0.0, 1.0);
        out.data[i + 2] = (a[2] + (res[2] - a[2]) * op).clamp(0.0, 1.0);
    }
    out
}

fn apply_before_after_split_direct(
    left_in: &ImageBuf,
    right_in: &ImageBuf,
    split_norm: f32,
    line_w: usize,
    show_badges: bool,
    left_label: &str,
    right_label: &str,
) -> ImageBuf {
    let w = right_in.width;
    let h = right_in.height;
    let left_owned;
    let left = if left_in.width == w && left_in.height == h {
        left_in
    } else {
        left_owned = ensure_matching_size(left_in, w, h);
        &left_owned
    };

    let split_x = (split_norm.clamp(0.05, 0.95) * w as f32).round() as usize;
    let mut out = ImageBuf::new(w, h);
    for y in 0..h {
        let row = y * w * 3;
        let sb = split_x.min(w) * 3;
        out.data[row..row + sb].copy_from_slice(&left.data[row..row + sb]);
        out.data[row + sb..row + w * 3].copy_from_slice(&right_in.data[row + sb..row + w * 3]);
    }

    let lw_px = line_w.clamp(1, 6);
    let x_start = split_x.saturating_sub(lw_px / 2);
    let x_end = (x_start + lw_px).min(w);
    let halo_l = x_start.saturating_sub(1);
    let halo_r = (x_end + 1).min(w);
    for y in 0..h {
        if halo_l < x_start {
            let idx = (y * w + halo_l) * 3;
            for c in 0..3 {
                out.data[idx + c] = out.data[idx + c] * 0.45 + 0.02;
            }
        }
        if x_end < halo_r {
            let idx = (y * w + x_end) * 3;
            for c in 0..3 {
                out.data[idx + c] = out.data[idx + c] * 0.45 + 0.02;
            }
        }
        for x in x_start..x_end {
            let idx = (y * w + x) * 3;
            out.data[idx] = out.data[idx] * 0.08 + 0.95 * 0.92;
            out.data[idx + 1] = out.data[idx + 1] * 0.08 + 0.94 * 0.92;
            out.data[idx + 2] = out.data[idx + 2] * 0.08 + 0.90 * 0.92;
        }
    }

    let notch_h = ((h as f32 * 0.036).round() as usize).clamp(16, 40);
    let ny0 = (h / 2).saturating_sub(notch_h / 2);
    draw_rounded_rect(
        &mut out,
        (split_x as f32) - (lw_px as f32 * 1.3),
        ny0 as f32,
        (lw_px as f32 * 2.6).max(5.0),
        notch_h as f32,
        2.5,
        [0.85, 0.70, 0.44],
        0.92,
    );

    if show_badges {
        let min_dim = w.min(h) as f32;
        let font_px = (min_dim * 0.022).clamp(10.0, 22.0);
        let tracking = 0.08;
        let pad_x = font_px * 0.56;
        let pad_y = font_px * 0.34;
        let pill_h = font_px + pad_y * 2.0;
        let badge_y = (h as f32 * 0.115).round();
        let safe_margin = (w as f32 * 0.055).round();

        let lw = measure_text_px(left_label, font_px, tracking);
        let l_pill_w = lw + pad_x * 2.0;
        if (split_x as f32) > safe_margin + l_pill_w + 12.0 {
            let lx = (split_x as f32 - 12.0 - l_pill_w).max(safe_margin);
            draw_rounded_rect(&mut out, lx, badge_y, l_pill_w, pill_h, 5.0, [0.05, 0.055, 0.068], 0.76);
            draw_text_sdf(
                &mut out,
                left_label,
                lx + pad_x,
                badge_y + pad_y,
                font_px,
                0.11,
                tracking,
                [0.88, 0.89, 0.90],
                0.95,
                0.45,
            );
        }

        let rw = measure_text_px(right_label, font_px, tracking);
        let r_pill_w = rw + pad_x * 2.0;
        if (split_x as f32) + 12.0 + r_pill_w < (w as f32 - safe_margin) {
            let rx = (split_x as f32 + 12.0).min(w as f32 - safe_margin - r_pill_w);
            draw_rounded_rect(&mut out, rx, badge_y, r_pill_w, pill_h, 5.0, [0.06, 0.065, 0.078], 0.80);
            draw_rounded_rect(&mut out, rx, badge_y, 3.0, pill_h, 1.5, [0.85, 0.70, 0.44], 0.94);
            draw_text_sdf(
                &mut out,
                right_label,
                rx + pad_x,
                badge_y + pad_y,
                font_px,
                0.115,
                tracking,
                [0.97, 0.95, 0.91],
                0.98,
                0.50,
            );
        }
    }
    out
}

fn draw_lower_third_direct(
    img: &mut ImageBuf,
    title: &str,
    subtitle: &str,
    accent: [f32; 3],
    y_norm: f32,
    scale: f32,
) {
    if title.is_empty() && subtitle.is_empty() {
        return;
    }
    let w = img.width as f32;
    let h = img.height as f32;
    let min_dim = w.min(h);
    let safe_x = (w * 0.058).round();
    let max_text_w = (w * 0.86 - 24.0).max(100.0);

    let mut title_px = (min_dim * 0.036 * scale).clamp(14.0, 46.0);
    let tracking_t = 0.07;
    let tw = measure_text_px(title, title_px, tracking_t);
    if tw > max_text_w && tw > 1.0 {
        title_px *= max_text_w / tw;
    }

    let mut sub_px = (title_px * 0.54).clamp(9.0, 23.0);
    let tracking_s = 0.09;
    let sw = measure_text_px(subtitle, sub_px, tracking_s);
    if sw > max_text_w && sw > 1.0 {
        sub_px *= max_text_w / sw;
    }

    let gap = title_px * 0.36;
    let total_h = title_px + if subtitle.is_empty() { 0.0 } else { gap + sub_px };
    let y_top = (h * y_norm - total_h * 0.5).clamp(h * 0.06, h * 0.942 - total_h);
    let bar_w = (title_px * 0.14).clamp(3.0, 6.0);
    let text_x = safe_x + bar_w + (title_px * 0.42).max(10.0);

    draw_rounded_rect(img, safe_x, y_top - 2.0, bar_w, total_h + 4.0, bar_w * 0.5, accent, 0.94);
    if !title.is_empty() {
        draw_text_sdf(img, title, text_x, y_top, title_px, 0.12, tracking_t, [0.97, 0.96, 0.93], 0.98, 0.78);
    }
    if !subtitle.is_empty() {
        draw_text_sdf(
            img,
            subtitle,
            text_x,
            y_top + title_px + gap,
            sub_px,
            0.105,
            tracking_s,
            [0.82, 0.84, 0.86],
            0.92,
            0.70,
        );
    }
}

fn draw_telemetry_badge_direct(img: &mut ImageBuf, text: &str, corner: &str, accent: [f32; 3], opacity: f32) {
    if text.is_empty() || opacity <= 0.01 {
        return;
    }
    let w = img.width as f32;
    let h = img.height as f32;
    let min_dim = w.min(h);
    let safe_x = (w * 0.055).round();
    let safe_y = (h * 0.050).round();

    let mut font_px = (min_dim * 0.0185).clamp(9.0, 21.0);
    let tracking = 0.08;
    let max_pill_w = w * 0.84;
    let tw0 = measure_text_px(text, font_px, tracking);
    if tw0 + 44.0 > max_pill_w && tw0 > 1.0 {
        font_px *= (max_pill_w - 44.0) / tw0;
    }
    let tw = measure_text_px(text, font_px, tracking);
    let dot_d = (font_px * 0.44).clamp(4.0, 9.0);
    let pad_x = (font_px * 0.65).max(8.0);
    let pad_y = (font_px * 0.42).max(5.0);
    let pill_w = pad_x + dot_d + font_px * 0.46 + tw + pad_x;
    let pill_h = font_px + pad_y * 2.0;

    let x0 = if corner == "top_right" {
        (w - safe_x - pill_w).max(safe_x)
    } else {
        safe_x
    };
    draw_rounded_rect(img, x0, safe_y, pill_w, pill_h, pill_h * 0.28, [0.05, 0.056, 0.070], 0.72 * opacity);
    draw_rounded_rect(
        img,
        x0 + pad_x,
        safe_y + (pill_h - dot_d) * 0.5,
        dot_d,
        dot_d,
        dot_d * 0.5,
        accent,
        0.95 * opacity,
    );
    draw_text_sdf(
        img,
        text,
        x0 + pad_x + dot_d + font_px * 0.46,
        safe_y + pad_y,
        font_px,
        0.105,
        tracking,
        [0.94, 0.94, 0.92],
        0.96 * opacity,
        0.45 * opacity,
    );
}

fn draw_pulse_bar_direct(img: &mut ImageBuf, progress: f32, height_px: usize, accent: [f32; 3]) {
    let hp = height_px.clamp(2, 16);
    let y0 = img.height.saturating_sub(hp);
    let fill_x = ((progress.clamp(0.02, 1.0) * img.width as f32).round() as usize).min(img.width);
    for y in y0..img.height {
        for x in 0..img.width {
            let idx = (y * img.width + x) * 3;
            if x < fill_x {
                img.data[idx] = img.data[idx] * 0.10 + accent[0] * 0.90;
                img.data[idx + 1] = img.data[idx + 1] * 0.10 + accent[1] * 0.90;
                img.data[idx + 2] = img.data[idx + 2] * 0.10 + accent[2] * 0.90;
            } else {
                img.data[idx] = img.data[idx] * 0.72 + 0.04 * 0.28;
                img.data[idx + 1] = img.data[idx + 1] * 0.72 + 0.045 * 0.28;
                img.data[idx + 2] = img.data[idx + 2] * 0.72 + 0.055 * 0.28;
            }
        }
    }
}

fn rgb_to_oklab_hue_deg(rgb: [f32; 3]) -> f32 {
    let lab = linear_to_oklab(srgb_to_linear(rgb));
    lab[2].atan2(lab[1]).to_degrees().rem_euclid(360.0)
}

fn soften_filmic_tint(rgb: [f32; 3]) -> [f32; 3] {
    let mut lab = srgb_to_oklab(rgb);
    let c = oklab_chroma(lab);
    if c > 0.125 {
        let s = 0.125 / c;
        lab[1] *= s;
        lab[2] *= s;
        oklab_to_srgb(lab)
    } else {
        rgb
    }
}

fn apply_omnilayer_preset_node(
    img: &mut ImageBuf,
    base_snapshot: &ImageBuf,
    params: &BTreeMap<String, JsonValue>,
    graph_dir: Option<&Path>,
) {
    let mut clothes_enabled = param_bool(params, "clothes_enabled", false);
    let mut clothes_tint = param_rgb(params, "clothes_tint_rgb", [0.18, 0.56, 0.42]);
    let mut clothes_str = param_f32(params, "clothes_strength", 0.34);
    let mut clothes_lock = param_f32(params, "clothes_lab_lum_lock", 0.72);
    let mut clothes_rad = param_usize(params, "clothes_guided_radius", 8);

    let mut hair_enabled = param_bool(params, "hair_enabled", false);
    let mut hair_tint = param_rgb(params, "hair_tint_rgb", [0.54, 0.34, 0.68]);
    let mut hair_str = param_f32(params, "hair_strength", 0.28);
    let mut hair_lock = param_f32(params, "hair_lab_lum_lock", 0.74);
    let mut hair_rad = param_usize(params, "hair_guided_radius", 9);

    let mut detail_rad = param_usize(params, "guided_radius", 8);
    let mut detail_boost = param_f32(params, "detail_restore", 0.36);
    let mut vig_str = param_f32(params, "vignette", 0.14);
    let mut orig_mix = param_f32(params, "global_original_mix", 0.15);

    if let Some(pp) = params.get("preset_path").and_then(|v| v.as_str()) {
        if !pp.is_empty() {
            let resolved = resolve_asset_path(pp, graph_dir);
            if let Ok(text) = fs::read_to_string(&resolved) {
                if let Ok(v) = parse_json(&text) {
                    if let Some(c) = v.get("clothes") {
                        clothes_enabled = c.get_bool("enabled").unwrap_or(false);
                        clothes_tint = soften_filmic_tint(parse_rgb_array_norm(c.get("tint_rgb"), clothes_tint));
                        clothes_str = (c.get_f64("strength").unwrap_or(0.5) as f32 * 0.42).clamp(0.0, 0.45);
                        clothes_lock = c.get_f64("lab_lum_lock").unwrap_or(0.70) as f32;
                        clothes_rad = c.get_f64("guided_radius").unwrap_or(8.0) as usize;
                    }
                    if let Some(h) = v.get("hair") {
                        hair_enabled = h.get_bool("enabled").unwrap_or(false);
                        hair_tint = soften_filmic_tint(parse_rgb_array_norm(h.get("tint_rgb"), hair_tint));
                        hair_str = (h.get_f64("strength").unwrap_or(0.4) as f32 * 0.38).clamp(0.0, 0.40);
                        hair_lock = h.get_f64("lab_lum_lock").unwrap_or(0.72) as f32;
                        hair_rad = h.get_f64("guided_radius").unwrap_or(9.0) as usize;
                    }
                    if let Some(fg) = v.get("fidelity_guard") {
                        detail_rad = fg.get_f64("guided_fg_radius").unwrap_or(8.0) as usize;
                        detail_boost = (fg.get_f64("detail_restore").unwrap_or(0.6) as f32 * 0.50).clamp(0.0, 0.55);
                        orig_mix = fg.get_f64("global_original_mix").unwrap_or(0.14) as f32;
                    }
                    if let Some(g) = v.get("grade") {
                        vig_str = (g.get_f64("vignette").unwrap_or(0.14) as f32).clamp(0.0, 0.25);
                    }
                }
            }
        }
    }

    if clothes_enabled {
        let hue = rgb_to_oklab_hue_deg(clothes_tint);
        apply_oklab_selective_grade(img, hue, 65.0, 0.02, clothes_tint, clothes_str, clothes_lock, clothes_rad);
    }
    if hair_enabled {
        let hue = rgb_to_oklab_hue_deg(hair_tint);
        apply_oklab_selective_grade(img, hue, 58.0, 0.02, hair_tint, hair_str, hair_lock, hair_rad);
    }
    if detail_boost > 0.01 {
        apply_guided_detail_restore(img, detail_rad.clamp(2, 16), 0.014, detail_boost);
    }
    if vig_str > 0.005 {
        apply_vignette(img, vig_str.clamp(0.0, 0.25));
    }
    if orig_mix > 0.005 {
        *img = apply_blend_layer(img, base_snapshot, "normal", orig_mix.clamp(0.0, 0.5));
    }
    apply_oklab_chroma_ceiling(img, 0.118, 0.142);
}

enum Signal {
    Single(ImageBuf),
    Pair(ImageBuf, ImageBuf),
}

impl Signal {
    fn into_single(self) -> ImageBuf {
        match self {
            Signal::Single(img) => img,
            Signal::Pair(a, b) => apply_blend_layer(&a, &b, "normal", 0.5),
        }
    }
}

struct EvalContext<'a> {
    graph: &'a NodeGraph,
    t: f32,
    global_t: f32,
    frame_idx: u64,
    override_w: Option<usize>,
    override_h: Option<usize>,
    graph_dir: Option<&'a Path>,
    skip_hud: bool,
    base_frame: Mutex<ImageBuf>,
}

impl<'a> EvalContext<'a> {
    fn get_base(&self) -> ImageBuf {
        self.base_frame.lock().unwrap().clone()
    }
    fn set_base(&self, img: &ImageBuf) {
        *self.base_frame.lock().unwrap() = img.clone();
    }
}

fn eval_node(ctx: &EvalContext<'_>, node_id: &str, input: Signal) -> Result<Signal, String> {
    if node_id == "original" {
        return Ok(Signal::Single(ctx.get_base()));
    }
    let &idx = ctx
        .graph
        .node_map
        .get(node_id)
        .ok_or_else(|| format!("Unknown node '{}'", node_id))?;
    let node = &ctx.graph.nodes[idx];
    let params = &node.params;

    if ctx.skip_hud
        && matches!(
            node.kind.as_str(),
            "ProtectedScrim" | "BroadcastLowerThird" | "KineticHookCaption" | "TelemetryBadge" | "RetentionPulseBar"
        )
    {
        return Ok(Signal::Single(input.into_single()));
    }

    let out = match node.kind.as_str() {
        "InputSource" => {
            let mut img = input.into_single();
            let gain = param_f32(params, "exposure_gain", 1.0);
            if (gain - 1.0).abs() > 1e-4 {
                for v in &mut img.data {
                    *v = (*v * gain).clamp(0.0, 1.0);
                }
            }
            ctx.set_base(&img);
            Signal::Single(img)
        }
        "SmartAspectCrop" => {
            let img = input.into_single();
            let cropped = apply_smart_aspect_crop(&img, params, ctx.t, ctx.override_w, ctx.override_h);
            ctx.set_base(&cropped);
            Signal::Single(cropped)
        }
        "AgxToneMap" => {
            let mut img = input.into_single();
            apply_agx_node(&mut img, param_f32(params, "exposure_ev", 0.0), param_f32(params, "blend", 0.60));
            Signal::Single(img)
        }
        "Kodak2383PrintLut" => {
            let mut img = input.into_single();
            apply_kodak2383_node(
                &mut img,
                param_f32(params, "strength", 0.80),
                param_f32(params, "warmth", 0.85),
                param_f32(params, "shadow_cyan", 0.75),
                param_f32(params, "contrast", 1.12),
            );
            Signal::Single(img)
        }
        "GuidedDetailRestore" => {
            let mut img = input.into_single();
            apply_guided_detail_restore(
                &mut img,
                param_usize(params, "radius", 6).clamp(1, 20),
                param_f32(params, "eps", 0.015).clamp(0.0005, 0.25),
                param_f32(params, "boost", 0.38).clamp(-1.0, 1.5),
            );
            Signal::Single(img)
        }
        "OklabSelectiveGrade" => {
            let mut img = input.into_single();
            apply_oklab_selective_grade(
                &mut img,
                param_f32(params, "target_hue_deg", 155.0),
                param_f32(params, "hue_width_deg", 55.0),
                param_f32(params, "min_chroma", 0.025),
                param_rgb(params, "tint_rgb", [0.22, 0.62, 0.48]),
                param_f32(params, "strength", 0.42),
                param_f32(params, "luminance_lock", 0.76),
                param_usize(params, "guided_radius", 6),
            );
            Signal::Single(img)
        }
        "FilmHalation" => {
            let mut img = input.into_single();
            apply_film_halation(
                &mut img,
                param_f32(params, "threshold", 0.76).clamp(0.2, 0.99),
                param_f32(params, "strength", 0.26).clamp(0.0, 0.85),
                param_usize(params, "radius", 10).clamp(1, 32),
            );
            Signal::Single(img)
        }
        "AnamorphicStreak" => {
            let mut img = input.into_single();
            apply_anamorphic_streak(
                &mut img,
                param_f32(params, "threshold", 0.85).clamp(0.3, 0.99),
                param_f32(params, "strength", 0.18).clamp(0.0, 0.65),
                param_usize(params, "radius_x", 36).clamp(2, 120),
            );
            Signal::Single(img)
        }
        "OpticalDofBand" => {
            let mut img = input.into_single();
            apply_optical_dof_band(
                &mut img,
                param_f32(params, "focus_y", 0.50).clamp(0.0, 1.0),
                param_f32(params, "band_half", 0.20).clamp(0.02, 0.60),
                param_usize(params, "radius", 5).clamp(0, 20),
                param_f32(params, "mix", 0.42).clamp(0.0, 1.0),
            );
            Signal::Single(img)
        }
        "ChromaticMicroEdge" => {
            let mut img = input.into_single();
            apply_chromatic_edge(&mut img, param_f32(params, "shift_px", 0.80).clamp(-4.0, 4.0));
            Signal::Single(img)
        }
        "FilmGrain35mm" => {
            let mut img = input.into_single();
            let seed_off = param_i64(params, "seed_offset", 0) as u64;
            apply_film_grain_35mm(
                &mut img,
                param_f32(params, "amount", 0.020).clamp(0.0, 0.09),
                ctx.frame_idx.wrapping_mul(31).wrapping_add(seed_off).wrapping_add(17),
            );
            Signal::Single(img)
        }
        "VignetteOptics" => {
            let mut img = input.into_single();
            apply_vignette(&mut img, param_f32(params, "strength", 0.16).clamp(0.0, 0.25));
            Signal::Single(img)
        }
        "OklabChromaClamp" => {
            let mut img = input.into_single();
            let sc = param_f32(params, "soft_cap", 0.118).clamp(0.05, 0.125);
            let hc = param_f32(params, "hard_cap", 0.142).clamp(sc + 0.005, 0.145);
            apply_oklab_chroma_ceiling(&mut img, sc, hc);
            Signal::Single(img)
        }
        "BeforeAfterSplit" => {
            let (left, right) = match input {
                Signal::Pair(a, b) => (a, b),
                Signal::Single(graded) => (ctx.get_base(), graded),
            };
            let animate = param_bool(params, "animate", true);
            let pos = if let Some(sp) = params.get("pos").and_then(|v| v.as_f64()) {
                sp as f32
            } else if animate {
                let p0 = param_f32(params, "pos_start", 0.22);
                let p1 = param_f32(params, "pos_end", 0.78);
                let phase = if param_bool(params, "ping_pong", true) {
                    0.5 - 0.5 * (ctx.t * TAU).cos()
                } else {
                    0.5 - 0.5 * (ctx.t * PI).cos()
                };
                p0 + (p1 - p0) * phase
            } else {
                0.50
            };
            Signal::Single(apply_before_after_split_direct(
                &left,
                &right,
                pos,
                param_usize(params, "line_width", 2),
                param_bool(params, "show_badges", true),
                param_str(params, "left_label", "RAW"),
                param_str(params, "right_label", "RUST 2383"),
            ))
        }
        "BlendLayer" => {
            let (a, b) = match input {
                Signal::Pair(p, s) => (p, s),
                Signal::Single(cur) => (cur, ctx.get_base()),
            };
            Signal::Single(apply_blend_layer(
                &a,
                &b,
                param_str(params, "mode", "normal"),
                param_f32(params, "opacity", 0.50),
            ))
        }
        "ProtectedScrim" => {
            let mut img = input.into_single();
            let top_a = param_f32(params, "top_alpha", 0.0).clamp(0.0, 0.78);
            let top_h = param_f32(params, "top_height", 0.20).clamp(0.02, 0.50);
            let bot_a = param_f32(params, "bottom_alpha", 0.48).clamp(0.0, 0.80);
            let bot_h = param_f32(params, "bottom_height", 0.32).clamp(0.02, 0.60);
            let tint = param_rgb(params, "tint_rgb", [0.025, 0.03, 0.04]);
            if top_a > 0.005 {
                draw_vertical_scrim(&mut img, top_h, 0.0, top_a, tint);
            }
            if bot_a > 0.005 {
                draw_vertical_scrim(&mut img, 1.0 - bot_h, 1.0, bot_a, tint);
            }
            Signal::Single(img)
        }
        "BroadcastLowerThird" => {
            let mut img = input.into_single();
            draw_lower_third_direct(
                &mut img,
                param_str(params, "title", ""),
                param_str(params, "subtitle", ""),
                param_rgb(params, "accent_rgb", [0.84, 0.70, 0.44]),
                param_f32(params, "y_norm", 0.86),
                param_f32(params, "scale", 1.0),
            );
            Signal::Single(img)
        }
        "KineticHookCaption" => {
            let mut img = input.into_single();
            let words = param_words(params);
            let refs: Vec<&str> = words.iter().map(|s| s.as_str()).collect();
            let idx = ((ctx.t.clamp(0.0, 0.9999) * refs.len() as f32).floor() as usize)
                .min(refs.len().saturating_sub(1));
            let min_dim = img.width.min(img.height) as f32;
            let font_px = (min_dim * 0.044 * param_f32(params, "font_scale", 1.0)).clamp(16.0, 62.0);
            draw_kinetic_caption(
                &mut img,
                &refs,
                idx,
                param_f32(params, "center_y_norm", 0.72),
                font_px,
                param_rgb(params, "accent_rgb", [0.86, 0.72, 0.44]),
            );
            Signal::Single(img)
        }
        "TelemetryBadge" => {
            let mut img = input.into_single();
            draw_telemetry_badge_direct(
                &mut img,
                param_str(params, "text", ""),
                param_str(params, "corner", "top_left"),
                param_rgb(params, "accent_rgb", [0.84, 0.70, 0.44]),
                param_f32(params, "opacity", 0.88),
            );
            Signal::Single(img)
        }
        "RetentionPulseBar" => {
            let mut img = input.into_single();
            draw_pulse_bar_direct(
                &mut img,
                ctx.global_t,
                param_usize(params, "height_px", 4),
                param_rgb(params, "accent_rgb", [0.85, 0.70, 0.44]),
            );
            Signal::Single(img)
        }
        "MicroContrastLEADR" => {
            let mut img = input.into_single();
            apply_micro_contrast_leadr(
                &mut img,
                param_usize(params, "fine_radius", 2).clamp(1, 8),
                param_usize(params, "coarse_radius", 10).clamp(3, 32),
                param_f32(params, "fine_boost", 0.24).clamp(-0.6, 1.0),
                param_f32(params, "coarse_boost", 0.14).clamp(-0.6, 1.0),
                param_f32(params, "shadow_protect", 0.18),
                param_f32(params, "highlight_protect", 0.84),
            );
            Signal::Single(img)
        }
        "OmniLayerPresetImport" => {
            let mut img = input.into_single();
            let base = ctx.get_base();
            apply_omnilayer_preset_node(&mut img, &base, params, ctx.graph_dir);
            Signal::Single(img)
        }
        other => return Err(format!("Unknown node kind '{}'", other)),
    };
    Ok(out)
}

fn eval_expr(ctx: &EvalContext<'_>, expr: &Expr, input: Signal) -> Result<Signal, String> {
    match expr {
        Expr::Node(id) => eval_node(ctx, id, input),
        Expr::Seq(lhs, rhs) => {
            let mid = eval_expr(ctx, lhs, input)?;
            eval_expr(ctx, rhs, mid)
        }
        Expr::Par(lhs, rhs) => {
            let a_in = input.into_single();
            let b_in = a_in.clone();
            // Run sequentially per-frame when already parallelized across batch frames to avoid thread thrashing
            let out_a = eval_expr(ctx, lhs, Signal::Single(a_in))?.into_single();
            let out_b = eval_expr(ctx, rhs, Signal::Single(b_in))?.into_single();
            Ok(Signal::Pair(out_a, out_b))
        }
        Expr::Merge(lhs, rhs) => {
            let left_sig = eval_expr(ctx, lhs, input)?;
            match left_sig {
                Signal::Pair(a, b) => eval_expr(ctx, rhs, Signal::Pair(a, b)),
                Signal::Single(a) => {
                    let is_bin = matches!(
                        rhs.as_ref(),
                        Expr::Node(id) if ctx.graph.node_map.get(id).map(|&i| {
                            let k = ctx.graph.nodes[i].kind.as_str();
                            k == "BlendLayer" || k == "BeforeAfterSplit"
                        }).unwrap_or(false)
                    );
                    if is_bin {
                        eval_expr(ctx, rhs, Signal::Single(a))
                    } else {
                        let base = ctx.get_base();
                        let b = eval_expr(ctx, rhs, Signal::Single(base))?.into_single();
                        Ok(Signal::Single(apply_blend_layer(&a, &b, "normal", 0.5)))
                    }
                }
            }
        }
    }
}

fn evaluate_graph_with_base(
    graph: &NodeGraph,
    input: &ImageBuf,
    t: f32,
    global_t: f32,
    frame_idx: u64,
    override_w: Option<usize>,
    override_h: Option<usize>,
    graph_dir: Option<&Path>,
    skip_hud: bool,
) -> Result<(ImageBuf, ImageBuf), String> {
    let ctx = EvalContext {
        graph,
        t: t.clamp(0.0, 1.0),
        global_t: global_t.clamp(0.0, 1.0),
        frame_idx,
        override_w,
        override_h,
        graph_dir,
        skip_hud,
        base_frame: Mutex::new(input.clone()),
    };
    let out = eval_expr(&ctx, &graph.ast, Signal::Single(input.clone()))?.into_single();
    let aligned_base = ctx.base_frame.into_inner().unwrap();
    Ok((out, aligned_base))
}

// =========================================================================
// Metrics & Image Composition Helpers
// =========================================================================

struct QuickMetrics {
    mean_luma: f64,
    oklab_chroma_p90: f64,
    shannon_entropy_bits: f64,
}

fn compute_quick_metrics(img: &ImageBuf) -> QuickMetrics {
    let n = img.width * img.height;
    let stride = if n > 200_000 { 4 } else { 1 };
    let mut chromas = Vec::with_capacity(n / stride + 1);
    let mut hist = [0u64; 256];
    let mut l_sum = 0.0f64;
    let mut cnt = 0usize;
    for i in (0..n).step_by(stride) {
        let rgb = [img.data[i * 3], img.data[i * 3 + 1], img.data[i * 3 + 2]];
        let l = luma_rec709(rgb).clamp(0.0, 1.0);
        l_sum += l as f64;
        hist[((l * 255.0 + 0.5) as usize).min(255)] += 1;
        chromas.push(oklab_chroma(srgb_to_oklab(rgb)));
        cnt += 1;
    }
    chromas.sort_by(|a, b| a.total_cmp(b));
    let p90 = chromas[((chromas.len() as f64 * 0.90) as usize).min(chromas.len().saturating_sub(1))] as f64;
    let cf = cnt.max(1) as f64;
    let mut ent = 0.0f64;
    for &h in &hist {
        if h > 0 {
            let p = h as f64 / cf;
            ent -= p * p.log2();
        }
    }
    QuickMetrics {
        mean_luma: l_sum / cf,
        oklab_chroma_p90: p90,
        shannon_entropy_bits: ent,
    }
}

fn fill_solid(img: &mut ImageBuf, rgb: [f32; 3]) {
    for px in img.data.chunks_exact_mut(3) {
        px[0] = rgb[0];
        px[1] = rgb[1];
        px[2] = rgb[2];
    }
}

fn blit_image(dst: &mut ImageBuf, src: &ImageBuf, dx: usize, dy: usize) {
    let copy_w = src.width.min(dst.width.saturating_sub(dx));
    let copy_h = src.height.min(dst.height.saturating_sub(dy));
    for y in 0..copy_h {
        let dst_off = ((dy + y) * dst.width + dx) * 3;
        let src_off = (y * src.width) * 3;
        dst.data[dst_off..dst_off + copy_w * 3]
            .copy_from_slice(&src.data[src_off..src_off + copy_w * 3]);
    }
}

fn crossfade_frames(a: &ImageBuf, b: &ImageBuf, alpha: f32) -> ImageBuf {
    let t = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    let mut out = ImageBuf::new(a.width, a.height);
    for i in 0..out.data.len() {
        out.data[i] = a.data[i] * inv + b.data[i] * t;
    }
    out
}

// =========================================================================
// Caption Formatter (SRT + WebVTT, <= 165 WPM, <= 2 lines/cue)
// =========================================================================

struct CaptionCue {
    start_sec: f64,
    end_sec: f64,
    lines: Vec<String>,
    word_count: usize,
}

fn wrap_caption_two_lines(words: &[String], max_chars_per_line: usize) -> Vec<String> {
    if words.is_empty() {
        return Vec::new();
    }
    let full = words.join(" ");
    if full.len() <= max_chars_per_line {
        return vec![full];
    }
    // Split cleanly near midpoint for balanced 2-line readability
    let mut best_split = words.len() / 2;
    let mut best_diff = usize::MAX;
    for split in 1..words.len() {
        let l1 = words[..split].join(" ").len();
        let l2 = words[split..].join(" ").len();
        let diff = l1.abs_diff(l2) + if l1 > max_chars_per_line || l2 > max_chars_per_line { 100 } else { 0 };
        if diff < best_diff {
            best_diff = diff;
            best_split = split;
        }
    }
    let l1 = words[..best_split].join(" ");
    let l2 = words[best_split..].join(" ");
    if l2.is_empty() {
        vec![l1]
    } else {
        vec![l1, l2]
    }
}

fn format_srt_ts(sec: f64) -> String {
    let ms_total = (sec.max(0.0) * 1000.0).round() as u64;
    let ms = ms_total % 1000;
    let s_total = ms_total / 1000;
    let s = s_total % 60;
    let m = (s_total / 60) % 60;
    let h = s_total / 3600;
    format!("{:02}:{:02}:{:02},{:03}", h, m, s, ms)
}

fn format_vtt_ts(sec: f64) -> String {
    let ms_total = (sec.max(0.0) * 1000.0).round() as u64;
    let ms = ms_total % 1000;
    let s_total = ms_total / 1000;
    let s = s_total % 60;
    let m = (s_total / 60) % 60;
    let h = s_total / 3600;
    format!("{:02}:{:02}:{:02}.{:03}", h, m, s, ms)
}

fn build_srt_vtt(cues: &[CaptionCue]) -> (String, String, f64) {
    let mut srt = String::new();
    let mut vtt = String::from("WEBVTT\n\n");
    let mut total_words = 0usize;
    let mut total_sec = 0.0f64;

    for (idx, cue) in cues.iter().enumerate() {
        if cue.lines.is_empty() {
            continue;
        }
        let body = cue.lines.join("\n");
        srt.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            idx + 1,
            format_srt_ts(cue.start_sec),
            format_srt_ts(cue.end_sec),
            body
        ));
        vtt.push_str(&format!(
            "{} --> {}\n{}\n\n",
            format_vtt_ts(cue.start_sec),
            format_vtt_ts(cue.end_sec),
            body
        ));
        total_words += cue.word_count;
        total_sec += (cue.end_sec - cue.start_sec).max(0.05);
    }

    let wpm = if total_sec > 0.05 {
        (total_words as f64 / total_sec) * 60.0
    } else {
        0.0
    };
    (srt, vtt, wpm)
}

// =========================================================================
// MODE 1: REEL RENDERER (`--mode reel`)
// =========================================================================

#[derive(Clone)]
struct ReelShot {
    image_path: String,
    duration_sec: f64,
    graph_path: String,
    zoom_start: f32,
    zoom_end: f32,
    pan_x_start: f32,
    pan_x_end: f32,
    pan_y_start: f32,
    pan_y_end: f32,
    focus_x: f32,
    focus_y: f32,
    caption_words: Vec<String>,
    lower_third_title: String,
    lower_third_sub: String,
    split_wipe: bool,
    split_left_label: String,
    split_right_label: String,
    split_pos_start: f32,
    split_pos_end: f32,
    caption_y_norm: f32,
}

struct ReelSpec {
    title: String,
    width: usize,
    height: usize,
    fps: usize,
    crossfade_sec: f64,
    badge_text: String,
    accent_rgb: [f32; 3],
    show_pulse_bar: bool,
    show_lower_third: bool,
    show_kinetic_caption: bool,
    shots: Vec<ReelShot>,
}

fn parse_reel_spec(val: &JsonValue) -> Result<ReelSpec, String> {
    let title = val.get_str("title").unwrap_or("RUST 35MM CINEMA FORGE").to_string();
    let width = val.get_f64("width").unwrap_or(1080.0).max(64.0) as usize;
    let height = val.get_f64("height").unwrap_or(1920.0).max(64.0) as usize;
    let fps = val.get_f64("fps").unwrap_or(30.0).clamp(10.0, 60.0) as usize;
    let crossfade_sec = val.get_f64("crossfade_sec").unwrap_or(0.35).clamp(0.0, 1.0);
    let badge_text = val
        .get_str("badge_text")
        .unwrap_or("RUST FORGE · 35MM KODAK 2383")
        .to_string();
    let accent_rgb = parse_rgb_array_norm(val.get("accent_rgb"), [0.85, 0.70, 0.44]);
    let show_pulse_bar = val.get_bool("show_pulse_bar").unwrap_or(true);
    let show_lower_third = val.get_bool("show_lower_third").unwrap_or(true);
    let show_kinetic_caption = val.get_bool("show_kinetic_caption").unwrap_or(true);

    let shots_arr = val
        .get("shots")
        .and_then(|v| v.as_array())
        .ok_or("Reel spec missing 'shots' array")?;
    if shots_arr.is_empty() {
        return Err("Reel spec 'shots' array is empty".into());
    }

    let default_cap_y = if height > width { 0.71 } else { 0.72 };
    let mut shots = Vec::with_capacity(shots_arr.len());
    for s in shots_arr {
        let image_path = s
            .get_str("image_path")
            .ok_or("Shot missing 'image_path'")?
            .to_string();
        let duration_sec = s.get_f64("duration_sec").unwrap_or(3.0).clamp(0.4, 30.0);
        let graph_path = s.get_str("graph_path").unwrap_or("").to_string();
        let zoom_start = s.get_f64("zoom_start").unwrap_or(1.0) as f32;
        let zoom_end = s.get_f64("zoom_end").unwrap_or(1.08) as f32;
        let pan_x_start = s.get_f64("pan_x_start").unwrap_or(0.0) as f32;
        let pan_x_end = s.get_f64("pan_x_end").unwrap_or(0.0) as f32;
        let pan_y_start = s.get_f64("pan_y_start").unwrap_or(0.0) as f32;
        let pan_y_end = s.get_f64("pan_y_end").unwrap_or(0.0) as f32;
        let focus_x = s
            .get_f64("focus_x")
            .or_else(|| s.get_f64("cx"))
            .unwrap_or(0.5) as f32;
        let focus_y = s
            .get_f64("focus_y")
            .or_else(|| s.get_f64("cy"))
            .unwrap_or(0.5) as f32;

        let mut caption_words = Vec::new();
        if let Some(arr) = s.get("caption_words").and_then(|v| v.as_array()) {
            for w in arr {
                if let Some(ws) = w.as_str() {
                    if !ws.is_empty() {
                        caption_words.push(ws.to_string());
                    }
                }
            }
        } else if let Some(cap) = s.get_str("caption") {
            caption_words = cap.split_whitespace().map(|w| w.to_string()).collect();
        }
        // Enforce <= 165 WPM softly per shot cue
        let max_words = ((duration_sec / 60.0) * 165.0).floor().max(2.0) as usize;
        if caption_words.len() > max_words {
            caption_words.truncate(max_words);
        }

        let lower_third_title = s.get_str("lower_third_title").unwrap_or("").to_string();
        let lower_third_sub = s.get_str("lower_third_sub").unwrap_or("").to_string();
        let split_wipe = s.get_bool("split_wipe").unwrap_or(false);
        let split_left_label = s.get_str("split_left_label").unwrap_or("RAW").to_string();
        let split_right_label = s.get_str("split_right_label").unwrap_or("RUST 2383").to_string();
        let split_pos_start = s.get_f64("split_pos_start").unwrap_or(0.22) as f32;
        let split_pos_end = s.get_f64("split_pos_end").unwrap_or(0.78) as f32;
        let caption_y_norm = s.get_f64("caption_y_norm").unwrap_or(default_cap_y) as f32;

        shots.push(ReelShot {
            image_path,
            duration_sec,
            graph_path,
            zoom_start,
            zoom_end,
            pan_x_start,
            pan_x_end,
            pan_y_start,
            pan_y_end,
            focus_x,
            focus_y,
            caption_words,
            lower_third_title,
            lower_third_sub,
            split_wipe,
            split_left_label,
            split_right_label,
            split_pos_start,
            split_pos_end,
            caption_y_norm,
        });
    }

    Ok(ReelSpec {
        title,
        width,
        height,
        fps,
        crossfade_sec,
        badge_text,
        accent_rgb,
        show_pulse_bar,
        show_lower_third,
        show_kinetic_caption,
        shots,
    })
}

struct PreparedShot {
    shot: ReelShot,
    image_idx: usize,
    graph: NodeGraph,
    graph_dir: Option<PathBuf>,
    nom_start: usize,
    nom_end: usize,
    active_start: usize,
}

fn render_single_shot_frame(
    prep: &PreparedShot,
    src_img: &ImageBuf,
    frame_idx: usize,
    global_t: f32,
    width: usize,
    height: usize,
) -> Result<ImageBuf, String> {
    let span = prep.nom_end.saturating_sub(prep.active_start).max(1) as f32;
    let local_t = ((frame_idx.saturating_sub(prep.active_start)) as f32 / span).clamp(0.0, 1.0);
    let (mut graded, aligned_base) = evaluate_graph_with_base(
        &prep.graph,
        src_img,
        local_t,
        global_t,
        frame_idx as u64,
        Some(width),
        Some(height),
        prep.graph_dir.as_deref(),
        true,
    )?;
    if graded.width != width || graded.height != height {
        graded = ensure_matching_size(&graded, width, height);
    }
    if prep.shot.split_wipe && !prep.graph.has_split_node {
        let phase = 0.5 - 0.5 * (local_t * TAU).cos();
        let pos = prep.shot.split_pos_start + (prep.shot.split_pos_end - prep.shot.split_pos_start) * phase;
        graded = apply_before_after_split_direct(
            &aligned_base,
            &graded,
            pos,
            2,
            true,
            &prep.shot.split_left_label,
            &prep.shot.split_right_label,
        );
    }
    Ok(graded)
}

fn render_reel_frame(
    spec: &ReelSpec,
    preps: &[PreparedShot],
    images: &[ImageBuf],
    frame_idx: usize,
    total_frames: usize,
    xfade_frames: usize,
) -> Result<ImageBuf, String> {
    let global_t = if total_frames > 1 {
        frame_idx as f32 / (total_frames - 1) as f32
    } else {
        0.0
    };

    // Find nominal shot index covering frame_idx
    let mut active_idx = preps.len() - 1;
    for (si, p) in preps.iter().enumerate() {
        if frame_idx >= p.nom_start && frame_idx < p.nom_end {
            active_idx = si;
            break;
        }
    }

    let cur = &preps[active_idx];
    let mut frame = render_single_shot_frame(
        cur,
        &images[cur.image_idx],
        frame_idx,
        global_t,
        spec.width,
        spec.height,
    )?;

    // Smooth 0.35s crossfade into next shot during tail of current shot (never on Frame 0!)
    if xfade_frames > 0 && active_idx + 1 < preps.len() {
        let xfade_start = cur.nom_end.saturating_sub(xfade_frames);
        if frame_idx >= xfade_start {
            let next_p = &preps[active_idx + 1];
            let next_frame = render_single_shot_frame(
                next_p,
                &images[next_p.image_idx],
                frame_idx,
                global_t,
                spec.width,
                spec.height,
            )?;
            let u = ((frame_idx - xfade_start + 1) as f32 / (xfade_frames + 1) as f32).clamp(0.0, 1.0);
            let alpha = u * u * (3.0 - 2.0 * u);
            frame = crossfade_frames(&frame, &next_frame, alpha);
        }
    }

    // Unified post-crossfade broadcast HUD (WCAG >= 7:1 scrims, Title-Safe 5% margins)
    draw_vertical_scrim(&mut frame, 0.16, 0.0, 0.22, [0.02, 0.025, 0.035]);
    draw_vertical_scrim(&mut frame, 0.64, 1.0, 0.56, [0.02, 0.025, 0.035]);

    if spec.show_lower_third && (!cur.shot.lower_third_title.is_empty() || !cur.shot.lower_third_sub.is_empty()) {
        let y_norm = if spec.height > spec.width { 0.875 } else { 0.86 };
        draw_lower_third_direct(
            &mut frame,
            &cur.shot.lower_third_title,
            &cur.shot.lower_third_sub,
            spec.accent_rgb,
            y_norm,
            1.0,
        );
    }

    if spec.show_kinetic_caption && !cur.shot.caption_words.is_empty() {
        let shot_span = (cur.nom_end - cur.nom_start).max(1) as f32;
        let shot_t = ((frame_idx.saturating_sub(cur.nom_start)) as f32 / shot_span).clamp(0.0, 0.9999);
        let word_idx = ((shot_t * cur.shot.caption_words.len() as f32).floor() as usize)
            .min(cur.shot.caption_words.len().saturating_sub(1));
        let refs: Vec<&str> = cur.shot.caption_words.iter().map(|s| s.as_str()).collect();
        let min_dim = spec.width.min(spec.height) as f32;
        let font_px = (min_dim * 0.045).clamp(16.0, 56.0);
        draw_kinetic_caption(
            &mut frame,
            &refs,
            word_idx,
            cur.shot.caption_y_norm,
            font_px,
            spec.accent_rgb,
        );
    }

    if !spec.badge_text.is_empty() {
        draw_telemetry_badge_direct(&mut frame, &spec.badge_text, "top_left", spec.accent_rgb, 0.88);
    }

    if spec.show_pulse_bar {
        draw_pulse_bar_direct(&mut frame, global_t, 4, spec.accent_rgb);
    }

    // Final AP-R14 anti-cartoon safety ceiling
    apply_oklab_chroma_ceiling(&mut frame, 0.120, 0.144);
    Ok(frame)
}

fn build_contact_sheet_4x2(
    title: &str,
    tiles: &[(usize, f64, ImageBuf)],
    fps: usize,
    total_frames: usize,
) -> ImageBuf {
    let cols = 4usize;
    let rows = 2usize;
    let tw = tiles.first().map(|(_, _, i)| i.width).unwrap_or(270);
    let th = tiles.first().map(|(_, _, i)| i.height).unwrap_or(480);
    let pad = 16usize;
    let header_h = 56usize;
    let canvas_w = cols * tw + (cols + 1) * pad;
    let canvas_h = header_h + rows * th + (rows + 1) * pad;

    let mut sheet = ImageBuf::new(canvas_w, canvas_h);
    fill_solid(&mut sheet, [0.055, 0.060, 0.072]);

    let hdr = format!(
        "{} · 4X2 PROOF · {} FPS · {:.1}S",
        title,
        fps,
        total_frames as f64 / fps.max(1) as f64
    );
    draw_text_sdf(&mut sheet, &hdr, pad as f32, 18.0, 20.0, 0.11, 0.08, [0.94, 0.93, 0.90], 0.96, 0.5);

    for (idx, (fnum, tsec, tile)) in tiles.iter().take(cols * rows).enumerate() {
        let r = idx / cols;
        let c = idx % cols;
        let x = pad + c * (tw + pad);
        let y = header_h + pad + r * (th + pad);
        blit_image(&mut sheet, tile, x, y);
        let tag = format!("F{:03} · {:.2}S", fnum, tsec);
        let font_px = (tw as f32 * 0.048).clamp(10.0, 15.0);
        let tag_w = measure_text_px(&tag, font_px, 0.07) + 14.0;
        draw_rounded_rect(
            &mut sheet,
            x as f32 + 8.0,
            y as f32 + 8.0,
            tag_w,
            font_px + 10.0,
            4.0,
            [0.04, 0.045, 0.055],
            0.78,
        );
        draw_text_sdf(
            &mut sheet,
            &tag,
            x as f32 + 15.0,
            y as f32 + 13.0,
            font_px,
            0.105,
            0.07,
            [0.95, 0.93, 0.88],
            0.95,
            0.35,
        );
    }
    sheet
}

fn run_mode_reel(
    spec_path: &Path,
    out_mp4: &Path,
    wav_path: Option<&Path>,
    out_srt: Option<&Path>,
    out_vtt: Option<&Path>,
    out_contact: Option<&Path>,
    out_meta: Option<&Path>,
) -> Result<(), String> {
    let t_start = Instant::now();
    let raw_spec = fs::read_to_string(spec_path).map_err(|e| format!("Failed reading spec: {}", e))?;
    let spec_val = parse_json(&raw_spec)?;
    let spec = parse_reel_spec(&spec_val)?;
    let spec_dir = spec_path.parent();

    // Load & cache source images + graphs once
    let mut img_cache: HashMap<PathBuf, usize> = HashMap::new();
    let mut images: Vec<ImageBuf> = Vec::new();
    let mut dur_frames: Vec<usize> = Vec::with_capacity(spec.shots.len());
    for s in &spec.shots {
        dur_frames.push(((s.duration_sec * spec.fps as f64).round() as usize).max(4));
    }
    let min_dur = dur_frames.iter().copied().min().unwrap_or(30);
    let xfade_frames = ((spec.crossfade_sec * spec.fps as f64).round() as usize).min(min_dur / 3);

    let mut preps: Vec<PreparedShot> = Vec::with_capacity(spec.shots.len());
    let mut cues: Vec<CaptionCue> = Vec::new();
    let mut cursor = 0usize;

    for (si, shot) in spec.shots.iter().enumerate() {
        let img_p = resolve_asset_path(&shot.image_path, spec_dir);
        let img_idx = if let Some(&existing) = img_cache.get(&img_p) {
            existing
        } else {
            let loaded = load_image(&img_p)?;
            let idx = images.len();
            images.push(loaded);
            img_cache.insert(img_p, idx);
            idx
        };

        let (mut graph, gdir) = if shot.graph_path.is_empty() {
            (NodeGraph::default_kodak2383(), None)
        } else {
            let gp = resolve_asset_path(&shot.graph_path, spec_dir);
            let gsrc = fs::read_to_string(&gp)
                .map_err(|e| format!("Failed reading shot graph {}: {}", gp.display(), e))?;
            (NodeGraph::from_json_str(&gsrc)?, gp.parent().map(|p| p.to_path_buf()))
        };
        graph.apply_crop_motion(
            shot.focus_x,
            shot.focus_y,
            shot.zoom_start,
            shot.zoom_end,
            shot.pan_x_start,
            shot.pan_x_end,
            shot.pan_y_start,
            shot.pan_y_end,
        );

        let nom_start = cursor;
        let nom_end = cursor + dur_frames[si];
        let active_start = if si == 0 {
            0
        } else {
            nom_start.saturating_sub(xfade_frames)
        };
        cursor = nom_end;

        if !shot.caption_words.is_empty() {
            let max_chars = if spec.height > spec.width { 22 } else { 32 };
            let lines = wrap_caption_two_lines(&shot.caption_words, max_chars);
            cues.push(CaptionCue {
                start_sec: nom_start as f64 / spec.fps as f64,
                end_sec: nom_end as f64 / spec.fps as f64,
                lines,
                word_count: shot.caption_words.len(),
            });
        }

        preps.push(PreparedShot {
            shot: shot.clone(),
            image_idx: img_idx,
            graph,
            graph_dir: gdir,
            nom_start,
            nom_end,
            active_start,
        });
    }

    let total_frames = cursor.max(1);
    let (srt_text, vtt_text, caption_wpm) = build_srt_vtt(&cues);
    if let Some(sp) = out_srt {
        if let Some(p) = sp.parent() {
            let _ = fs::create_dir_all(p);
        }
        fs::write(sp, &srt_text).map_err(|e| format!("Failed writing SRT: {}", e))?;
    }
    if let Some(vp) = out_vtt {
        if let Some(p) = vp.parent() {
            let _ = fs::create_dir_all(p);
        }
        fs::write(vp, &vtt_text).map_err(|e| format!("Failed writing VTT: {}", e))?;
    }

    // Pick 8 evenly spaced frames for 4x2 contact sheet (always includes Frame 0 and final frame!)
    let mut sample_frames = Vec::with_capacity(8);
    for k in 0..8usize {
        let f = if total_frames <= 1 {
            0
        } else {
            ((k as f64 * (total_frames - 1) as f64) / 7.0).round() as usize
        };
        sample_frames.push(f);
    }
    let thumb_w = 320usize;
    let thumb_h = ((thumb_w as f64 * spec.height as f64 / spec.width as f64).round() as usize).max(64);
    let mut contact_tiles: Vec<(usize, f64, ImageBuf)> = Vec::with_capacity(8);

    // Spawn ffmpeg receiving raw RGB24 directly on stdin
    if let Some(parent) = out_mp4.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-y",
        "-loglevel",
        "error",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-s",
        &format!("{}x{}", spec.width, spec.height),
        "-r",
        &format!("{}", spec.fps),
        "-i",
        "-",
    ]);
    if let Some(wp) = wav_path {
        cmd.arg("-i").arg(wp).args([
            "-map", "0:v:0", "-map", "1:a:0", "-c:v", "libx264", "-preset", "medium", "-crf", "18",
            "-pix_fmt", "yuv420p", "-color_range", "tv", "-movflags", "+faststart", "-c:a", "aac",
            "-b:a", "192k", "-shortest",
        ]);
    } else {
        cmd.args([
            "-c:v", "libx264", "-preset", "medium", "-crf", "18", "-pix_fmt", "yuv420p",
            "-color_range", "tv", "-movflags", "+faststart",
        ]);
    }
    cmd.arg(out_mp4);
    cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::inherit());

    let mut child = cmd.spawn().map_err(|e| format!("Failed spawning ffmpeg: {}", e))?;
    let mut stdin_writer = BufWriter::with_capacity(
        spec.width * spec.height * 3,
        child.stdin.take().ok_or("Failed opening ffmpeg stdin")?,
    );

    // Render in parallel mini-batches of 6 frames to keep RAM strictly < 400 MB on M2 8GB!
    const BATCH_SIZE: usize = 6;
    let mut frame0_mean_luma = 0.0f64;
    let mut max_chroma_p90 = 0.0f64;
    let mut min_entropy = 99.0f64;

    let mut batch_start = 0usize;
    while batch_start < total_frames {
        let batch_end = (batch_start + BATCH_SIZE).min(total_frames);
        let batch_res: Vec<Result<ImageBuf, String>> = std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(batch_end - batch_start);
            for f in batch_start..batch_end {
                let spec_r = &spec;
                let preps_r = &preps;
                let imgs_r = &images;
                handles.push(s.spawn(move || {
                    render_reel_frame(spec_r, preps_r, imgs_r, f, total_frames, xfade_frames)
                }));
            }
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });

        for (offset, res) in batch_res.into_iter().enumerate() {
            let f = batch_start + offset;
            let frame = res?;
            if f == 0 || sample_frames.contains(&f) {
                let m = compute_quick_metrics(&frame);
                if f == 0 {
                    frame0_mean_luma = m.mean_luma;
                }
                if m.oklab_chroma_p90 > max_chroma_p90 {
                    max_chroma_p90 = m.oklab_chroma_p90;
                }
                if m.shannon_entropy_bits < min_entropy {
                    min_entropy = m.shannon_entropy_bits;
                }
            }
            if out_contact.is_some() {
                for &sf in &sample_frames {
                    if sf == f && contact_tiles.len() < 8 {
                        let thumb = frame.crop_resize(
                            0.0,
                            0.0,
                            frame.width as f32,
                            frame.height as f32,
                            thumb_w,
                            thumb_h,
                        );
                        contact_tiles.push((f, f as f64 / spec.fps as f64, thumb));
                        break;
                    }
                }
            }
            let rgb = frame.to_rgb_u8();
            stdin_writer
                .write_all(&rgb)
                .map_err(|e| format!("Failed piping frame {} to ffmpeg: {}", f, e))?;
        }
        batch_start = batch_end;
    }

    stdin_writer.flush().map_err(|e| format!("Flush failed: {}", e))?;
    drop(stdin_writer);
    let status = child.wait().map_err(|e| format!("ffmpeg wait failed: {}", e))?;
    if !status.success() {
        return Err(format!("ffmpeg exited with status {}", status));
    }

    if let Some(cp) = out_contact {
        let sheet = build_contact_sheet_4x2(&spec.title, &contact_tiles, spec.fps, total_frames);
        save_png(cp, &sheet)?;
    }

    let elapsed_ms = t_start.elapsed().as_secs_f64() * 1000.0;
    let ms_per_frame = elapsed_ms / total_frames as f64;
    let mp4_sha = fs::read(out_mp4).map(|b| sha256_hex(&b)).unwrap_or_default();

    if let Some(mp) = out_meta {
        let mut root = BTreeMap::new();
        root.insert("schema".into(), JsonValue::Str("teleion.rust.social.reel.meta.v1".into()));
        root.insert("title".into(), JsonValue::Str(spec.title.clone()));
        root.insert("output_mp4".into(), JsonValue::Str(sanitize_path_for_json(&out_mp4.display().to_string())));
        root.insert("output_sha256".into(), JsonValue::Str(mp4_sha.clone()));
        root.insert("width".into(), JsonValue::Number(spec.width as f64));
        root.insert("height".into(), JsonValue::Number(spec.height as f64));
        root.insert("fps".into(), JsonValue::Number(spec.fps as f64));
        root.insert("total_frames".into(), JsonValue::Number(total_frames as f64));
        root.insert("duration_sec".into(), JsonValue::Number(total_frames as f64 / spec.fps as f64));
        root.insert("shot_count".into(), JsonValue::Number(spec.shots.len() as f64));
        root.insert("crossfade_sec".into(), JsonValue::Number(spec.crossfade_sec));
        root.insert("caption_wpm".into(), JsonValue::Number(caption_wpm));
        root.insert("caption_wpm_pass".into(), JsonValue::Bool(caption_wpm <= 165.0));
        root.insert("frame0_mean_luma".into(), JsonValue::Number(frame0_mean_luma));
        root.insert("frame0_immediate_hook_pass".into(), JsonValue::Bool(frame0_mean_luma >= 0.08));
        root.insert("oklab_chroma_p90_max".into(), JsonValue::Number(max_chroma_p90));
        root.insert("ap_r14_chroma_pass".into(), JsonValue::Bool(max_chroma_p90 <= 0.15));
        root.insert("min_shannon_entropy_bits".into(), JsonValue::Number(min_entropy));
        root.insert("render_ms".into(), JsonValue::Number(elapsed_ms));
        root.insert("ms_per_frame".into(), JsonValue::Number(ms_per_frame));
        root.insert(
            "contact_sample_frames".into(),
            JsonValue::Array(sample_frames.iter().map(|&f| JsonValue::Number(f as f64)).collect()),
        );
        if let Some(p) = mp.parent() {
            let _ = fs::create_dir_all(p);
        }
        fs::write(mp, format!("{}\n", JsonValue::Object(root).to_json_pretty()))
            .map_err(|e| format!("Failed writing meta JSON: {}", e))?;
    }

    println!(
        "[reel] OK: {} ({}x{} @{}fps, {} frames) | {:.1}ms/frame | frame0_luma={:.3} | chroma_p90={:.4} | wpm={:.1}",
        spec.title, spec.width, spec.height, spec.fps, total_frames, ms_per_frame, frame0_mean_luma, max_chroma_p90, caption_wpm
    );
    Ok(())
}

// =========================================================================
// MODE 2: 4:5 CAROUSEL RENDERER (`--mode carousel`)
// =========================================================================

struct CarouselSlide {
    filename: String,
    image_path: String,
    graph_path: String,
    focus_x: f32,
    focus_y: f32,
    zoom: f32,
    eyebrow: String,
    headline: String,
    subline: String,
    split_wipe: bool,
}

fn render_carousel_slides(
    spec_val: &JsonValue,
    spec_dir: Option<&Path>,
    out_dir: Option<&Path>,
    out_sheet: Option<&Path>,
    out_meta: Option<&Path>,
    override_dims: Option<(usize, usize)>,
) -> Result<(Vec<ImageBuf>, ImageBuf), String> {
    let t0 = Instant::now();
    let title = spec_val
        .get_str("title")
        .unwrap_or("RUST NODE-LAYER CINEMA FORGE")
        .to_string();
    let (width, height) = override_dims.unwrap_or_else(|| {
        (
            spec_val.get_f64("width").unwrap_or(1080.0).max(64.0) as usize,
            spec_val.get_f64("height").unwrap_or(1350.0).max(64.0) as usize,
        )
    });
    let default_graph_path = spec_val.get_str("graph_path").unwrap_or("").to_string();
    let accent = parse_rgb_array_norm(spec_val.get("accent_rgb"), [0.84, 0.70, 0.44]);
    let social_caption = spec_val
        .get_str("social_caption")
        .unwrap_or("Zero-dependency Rust 22-node cinema compositor: AgX + Kodak 2383 + OKLab anti-cartoon guard.")
        .to_string();
    let hashtags: Vec<String> = spec_val
        .get("hashtags")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_else(|| {
            vec![
                "#RustLang".into(),
                "#ColorScience".into(),
                "#ComputerGraphics".into(),
                "#Kodak2383".into(),
            ]
        });

    let slides_arr = spec_val
        .get("slides")
        .and_then(|v| v.as_array())
        .ok_or("Carousel spec missing 'slides' array")?;
    if slides_arr.is_empty() {
        return Err("Carousel spec 'slides' is empty".into());
    }

    let mut slides = Vec::with_capacity(slides_arr.len());
    for (idx, s) in slides_arr.iter().enumerate() {
        slides.push(CarouselSlide {
            filename: s
                .get_str("filename")
                .map(|v| v.to_string())
                .unwrap_or_else(|| format!("slide_{:02}.png", idx + 1)),
            image_path: s.get_str("image_path").unwrap_or("").to_string(),
            graph_path: s
                .get_str("graph_path")
                .map(|v| v.to_string())
                .unwrap_or_else(|| default_graph_path.clone()),
            focus_x: s.get_f64("focus_x").or_else(|| s.get_f64("cx")).unwrap_or(0.5) as f32,
            focus_y: s.get_f64("focus_y").or_else(|| s.get_f64("cy")).unwrap_or(0.48) as f32,
            zoom: s.get_f64("zoom").unwrap_or(1.03) as f32,
            eyebrow: s
                .get_str("eyebrow")
                .map(|v| v.to_string())
                .unwrap_or_else(|| format!("{:02} / {:02} · RUST FORGE", idx + 1, slides_arr.len())),
            headline: s.get_str("headline").unwrap_or("").to_string(),
            subline: s.get_str("subline").unwrap_or("").to_string(),
            split_wipe: s.get_bool("split_wipe").unwrap_or(false),
        });
    }

    let slide_count = slides.len();
    let slides_slice = slides.as_slice();
    let rendered: Vec<Result<(ImageBuf, QuickMetrics, String), String>> = std::thread::scope(|sc| {
        let mut handles = Vec::with_capacity(slide_count);
        for (si, sl) in slides_slice.iter().enumerate() {
            handles.push(sc.spawn(move || {
                let src_img = if sl.image_path.is_empty() {
                    make_synthetic_test_frame(width, height, si as u32)
                } else {
                    load_image(&resolve_asset_path(&sl.image_path, spec_dir))?
                };
                let (mut graph, gdir) = if sl.graph_path.is_empty() {
                    (NodeGraph::default_kodak2383(), None)
                } else {
                    let gp = resolve_asset_path(&sl.graph_path, spec_dir);
                    let gsrc = fs::read_to_string(&gp)
                        .map_err(|e| format!("Failed reading slide graph {}: {}", gp.display(), e))?;
                    (NodeGraph::from_json_str(&gsrc)?, gp.parent().map(|p| p.to_path_buf()))
                };
                graph.apply_crop_motion(sl.focus_x, sl.focus_y, sl.zoom, sl.zoom, 0.0, 0.0, 0.0, 0.0);

                let (mut img, base) = evaluate_graph_with_base(
                    &graph,
                    &src_img,
                    0.5,
                    (si + 1) as f32 / slide_count as f32,
                    (si as u64 + 1) * 97,
                    Some(width),
                    Some(height),
                    gdir.as_deref(),
                    true,
                )?;
                if img.width != width || img.height != height {
                    img = ensure_matching_size(&img, width, height);
                }
                if sl.split_wipe {
                    img = apply_before_after_split_direct(&base, &img, 0.50, 2, true, "RAW", "RUST 2383");
                }
                draw_vertical_scrim(&mut img, 0.16, 0.0, 0.24, [0.02, 0.025, 0.035]);
                draw_vertical_scrim(&mut img, 0.62, 1.0, 0.60, [0.02, 0.025, 0.035]);
                draw_telemetry_badge_direct(&mut img, &sl.eyebrow, "top_left", accent, 0.90);
                draw_lower_third_direct(&mut img, &sl.headline, &sl.subline, accent, 0.855, 1.05);
                apply_oklab_chroma_ceiling(&mut img, 0.118, 0.142);

                let m = compute_quick_metrics(&img);
                let sha = sha256_hex(&img.to_rgb_u8());
                Ok((img, m, sha))
            }));
        }
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    let mut slide_imgs = Vec::with_capacity(slides.len());
    let mut slide_metas = Vec::with_capacity(slides.len());
    for (idx, res) in rendered.into_iter().enumerate() {
        let (img, m, sha) = res?;
        if let Some(dir) = out_dir {
            fs::create_dir_all(dir).map_err(|e| format!("mkdir failed: {}", e))?;
            save_png(&dir.join(&slides[idx].filename), &img)?;
        }
        let mut sm = BTreeMap::new();
        sm.insert("index".into(), JsonValue::Number((idx + 1) as f64));
        sm.insert("filename".into(), JsonValue::Str(slides[idx].filename.clone()));
        sm.insert("eyebrow".into(), JsonValue::Str(slides[idx].eyebrow.clone()));
        sm.insert("headline".into(), JsonValue::Str(slides[idx].headline.clone()));
        sm.insert("subline".into(), JsonValue::Str(slides[idx].subline.clone()));
        sm.insert("width".into(), JsonValue::Number(img.width as f64));
        sm.insert("height".into(), JsonValue::Number(img.height as f64));
        sm.insert("oklab_chroma_p90".into(), JsonValue::Number(m.oklab_chroma_p90));
        sm.insert("shannon_entropy_bits".into(), JsonValue::Number(m.shannon_entropy_bits));
        sm.insert("rgb_sha256".into(), JsonValue::Str(sha));
        slide_metas.push(JsonValue::Object(sm));
        slide_imgs.push(img);
    }

    // Build N-up (5-up) editorial overview proof sheet
    let n = slide_imgs.len().max(1);
    let tw = (360usize).min(width);
    let th = ((tw as f64 * height as f64 / width as f64).round() as usize).max(64);
    let pad = 16usize;
    let header_h = 56usize;
    let sheet_w = n * tw + (n + 1) * pad;
    let sheet_h = header_h + th + pad * 2;
    let mut sheet = ImageBuf::new(sheet_w, sheet_h);
    fill_solid(&mut sheet, [0.055, 0.060, 0.072]);
    let hdr = format!("{} · {}-UP 4:5 CAROUSEL PROOF ({}X{})", title, n, width, height);
    draw_text_sdf(&mut sheet, &hdr, pad as f32, 18.0, 20.0, 0.11, 0.08, [0.95, 0.94, 0.90], 0.96, 0.5);

    for (i, img) in slide_imgs.iter().enumerate() {
        let thumb = img.crop_resize(0.0, 0.0, img.width as f32, img.height as f32, tw, th);
        let x = pad + i * (tw + pad);
        let y = header_h + pad;
        blit_image(&mut sheet, &thumb, x, y);
    }
    if let Some(sp) = out_sheet {
        save_png(sp, &sheet)?;
    }

    let mut meta = BTreeMap::new();
    meta.insert("schema".into(), JsonValue::Str("teleion.rust.social.carousel.meta.v1".into()));
    meta.insert("title".into(), JsonValue::Str(title.clone()));
    meta.insert("width".into(), JsonValue::Number(width as f64));
    meta.insert("height".into(), JsonValue::Number(height as f64));
    meta.insert("slide_count".into(), JsonValue::Number(slide_imgs.len() as f64));
    meta.insert("social_caption".into(), JsonValue::Str(social_caption));
    meta.insert(
        "hashtags".into(),
        JsonValue::Array(hashtags.into_iter().map(JsonValue::Str).collect()),
    );
    meta.insert("slides".into(), JsonValue::Array(slide_metas));
    meta.insert("render_ms".into(), JsonValue::Number(t0.elapsed().as_secs_f64() * 1000.0));
    let meta_json = format!("{}\n", JsonValue::Object(meta).to_json_pretty());

    if let Some(dir) = out_dir {
        let _ = fs::write(dir.join("carousel_metadata.json"), &meta_json);
    }
    if let Some(mp) = out_meta {
        if let Some(p) = mp.parent() {
            let _ = fs::create_dir_all(p);
        }
        fs::write(mp, &meta_json).map_err(|e| format!("Failed writing carousel meta: {}", e))?;
    }

    if out_dir.is_some() || out_sheet.is_some() {
        println!(
            "[carousel] OK: {} | {} slides ({}x{}) | {:.1} ms",
            title,
            slide_imgs.len(),
            width,
            height,
            t0.elapsed().as_secs_f64() * 1000.0
        );
    }
    Ok((slide_imgs, sheet))
}

// =========================================================================
// MODE 3: BEFORE / AFTER 2x2 SPLIT PROOF SHEET (`--mode split-sheet`)
// =========================================================================

fn render_split_sheet(
    pairs_val: &JsonValue,
    pairs_dir: Option<&Path>,
    out_sheet: Option<&Path>,
    override_tile: Option<(usize, usize)>,
) -> Result<ImageBuf, String> {
    let t0 = Instant::now();
    let title = pairs_val
        .get_str("title")
        .unwrap_or("BEFORE / AFTER · RUST 2383 OPTICAL PROOF")
        .to_string();
    let (tw, th) = override_tile.unwrap_or_else(|| {
        (
            pairs_val.get_f64("tile_width").unwrap_or(960.0).max(64.0) as usize,
            pairs_val.get_f64("tile_height").unwrap_or(540.0).max(64.0) as usize,
        )
    });
    let cols = pairs_val.get_f64("columns").unwrap_or(2.0).clamp(1.0, 4.0) as usize;
    let pairs_arr = pairs_val
        .get("pairs")
        .and_then(|v| v.as_array())
        .ok_or("Pairs JSON missing 'pairs' array")?;
    if pairs_arr.is_empty() {
        return Err("Pairs JSON 'pairs' array is empty".into());
    }

    let tiles_res: Vec<Result<ImageBuf, String>> = std::thread::scope(|sc| {
        let mut handles = Vec::with_capacity(pairs_arr.len());
        for (pi, item) in pairs_arr.iter().enumerate() {
            handles.push(sc.spawn(move || {
                let label = item.get_str("label").unwrap_or("").to_string();
                let raw_path = item.get_str("raw_path").unwrap_or("");
                let graded_path = item.get_str("graded_path").unwrap_or("");
                let graph_path = item.get_str("graph_path").unwrap_or("");
                let split_pos = item.get_f64("split_pos").unwrap_or(0.50) as f32;
                let left_badge = item.get_str("left_badge").unwrap_or("RAW");
                let right_badge = item.get_str("right_badge").unwrap_or("RUST 2383");

                let raw_full = if raw_path.is_empty() {
                    make_synthetic_test_frame(tw, th, pi as u32)
                } else {
                    load_image(&resolve_asset_path(raw_path, pairs_dir))?
                };
                let raw_tile = cover_crop_resize(&raw_full, tw, th, 0.5, 0.5, 1.0);

                let graded_tile = if !graded_path.is_empty() && resolve_asset_path(graded_path, pairs_dir).exists() {
                    let g_full = load_image(&resolve_asset_path(graded_path, pairs_dir))?;
                    cover_crop_resize(&g_full, tw, th, 0.5, 0.5, 1.0)
                } else {
                    let (graph, gdir) = if graph_path.is_empty() {
                        (NodeGraph::default_kodak2383(), None)
                    } else {
                        let gp = resolve_asset_path(graph_path, pairs_dir);
                        let gsrc = fs::read_to_string(&gp)
                            .map_err(|e| format!("Failed reading pair graph {}: {}", gp.display(), e))?;
                        (NodeGraph::from_json_str(&gsrc)?, gp.parent().map(|p| p.to_path_buf()))
                    };
                    let (g, _) = evaluate_graph_with_base(
                        &graph,
                        &raw_tile,
                        0.5,
                        0.5,
                        (pi as u64 + 1) * 53,
                        Some(tw),
                        Some(th),
                        gdir.as_deref(),
                        true,
                    )?;
                    ensure_matching_size(&g, tw, th)
                };

                let mut split = apply_before_after_split_direct(
                    &raw_tile,
                    &graded_tile,
                    split_pos,
                    2,
                    true,
                    left_badge,
                    right_badge,
                );
                if !label.is_empty() {
                    draw_vertical_scrim(&mut split, 0.78, 1.0, 0.48, [0.02, 0.025, 0.035]);
                    let fpx = (tw.min(th) as f32 * 0.036).clamp(11.0, 22.0);
                    draw_text_sdf(
                        &mut split,
                        &label,
                        (tw as f32 * 0.035).round(),
                        th as f32 - fpx - 14.0,
                        fpx,
                        0.11,
                        0.08,
                        [0.95, 0.94, 0.91],
                        0.96,
                        0.65,
                    );
                }
                apply_oklab_chroma_ceiling(&mut split, 0.120, 0.144);
                Ok(split)
            }));
        }
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    let mut tiles = Vec::with_capacity(tiles_res.len());
    for r in tiles_res {
        tiles.push(r?);
    }

    let rows = (tiles.len() + cols - 1) / cols;
    let pad = 16usize;
    let header_h = 56usize;
    let sheet_w = cols * tw + (cols + 1) * pad;
    let sheet_h = header_h + rows * th + (rows + 1) * pad;
    let mut sheet = ImageBuf::new(sheet_w, sheet_h);
    fill_solid(&mut sheet, [0.055, 0.060, 0.072]);
    draw_text_sdf(&mut sheet, &title, pad as f32, 18.0, 20.0, 0.11, 0.08, [0.95, 0.94, 0.90], 0.96, 0.5);

    for (idx, tile) in tiles.iter().enumerate() {
        let r = idx / cols;
        let c = idx % cols;
        blit_image(&mut sheet, tile, pad + c * (tw + pad), header_h + pad + r * (th + pad));
    }

    if let Some(sp) = out_sheet {
        save_png(sp, &sheet)?;
        println!(
            "[split-sheet] OK: {} | {} pairs ({}x{} grid, {}x{}) | {:.1} ms",
            title,
            tiles.len(),
            cols,
            rows,
            sheet.width,
            sheet.height,
            t0.elapsed().as_secs_f64() * 1000.0
        );
    }
    Ok(sheet)
}

// =========================================================================
// Synthetic Verification Frame & Self-Test
// =========================================================================

fn make_synthetic_test_frame(w: usize, h: usize, variant: u32) -> ImageBuf {
    let mut img = ImageBuf::new(w, h);
    let shift = (variant as f32) * 0.17;
    for y in 0..h {
        let ny = y as f32 / h.max(1) as f32;
        for x in 0..w {
            let nx = x as f32 / w.max(1) as f32;
            let tex = ((x as f32 * 0.25 + shift * 5.0).sin() * (y as f32 * 0.29).cos()) * 0.08
                + ((x as f32 * 0.06 - y as f32 * 0.05).cos()) * 0.06;
            let sun = (-(nx - (0.35 + 0.35 * ((variant % 3) as f32 / 2.0))).powi(2) * 12.0
                - (ny - 0.32).powi(2) * 12.0)
                .exp();
            let r = (0.26 + 0.28 * nx + 0.54 * sun + tex).clamp(0.0, 1.0);
            let g = (0.23 + 0.24 * (1.0 - ny) + 0.44 * sun + tex * 0.8).clamp(0.0, 1.0);
            let b = (0.22 + 0.26 * ny + 0.22 * sun - tex * 0.4).clamp(0.0, 1.0);
            img.set_rgb(x, y, [r, g, b]);
        }
    }
    img
}

fn run_self_test() -> Result<(), String> {
    let t0 = Instant::now();

    // 1. Test reel pipeline frame synthesis + crossfade + Frame-0 luminance + 4x2 contact sheet + SRT/VTT
    let reel_spec = ReelSpec {
        title: "SELF TEST REEL".into(),
        width: 180,
        height: 320,
        fps: 30,
        crossfade_sec: 0.35,
        badge_text: "RUST FORGE · 35MM KODAK 2383".into(),
        accent_rgb: [0.85, 0.70, 0.44],
        show_pulse_bar: true,
        show_lower_third: true,
        show_kinetic_caption: true,
        shots: vec![
            ReelShot {
                image_path: "".into(),
                duration_sec: 2.0,
                graph_path: "".into(),
                zoom_start: 1.0,
                zoom_end: 1.08,
                pan_x_start: -0.01,
                pan_x_end: 0.01,
                pan_y_start: 0.0,
                pan_y_end: 0.0,
                focus_x: 0.5,
                focus_y: 0.48,
                caption_words: vec!["PURE".into(), "RUST".into(), "35MM".into(), "OPTICS".into()],
                lower_third_title: "SHOT ONE".into(),
                lower_third_sub: "AGX + KODAK 2383".into(),
                split_wipe: false,
                split_left_label: "RAW".into(),
                split_right_label: "RUST 2383".into(),
                split_pos_start: 0.22,
                split_pos_end: 0.78,
                caption_y_norm: 0.70,
            },
            ReelShot {
                image_path: "".into(),
                duration_sec: 2.0,
                graph_path: "".into(),
                zoom_start: 1.02,
                zoom_end: 1.10,
                pan_x_start: 0.0,
                pan_x_end: 0.0,
                pan_y_start: 0.0,
                pan_y_end: 0.0,
                focus_x: 0.5,
                focus_y: 0.5,
                caption_words: vec!["BEFORE".into(), "AFTER".into(), "SPLIT".into(), "WIPE".into()],
                lower_third_title: "SHOT TWO".into(),
                lower_third_sub: "OPTICAL SPLIT PROOF".into(),
                split_wipe: true,
                split_left_label: "RAW".into(),
                split_right_label: "RUST 2383".into(),
                split_pos_start: 0.22,
                split_pos_end: 0.78,
                caption_y_norm: 0.70,
            },
        ],
    };
    let imgs = vec![
        make_synthetic_test_frame(320, 180, 0),
        make_synthetic_test_frame(320, 180, 1),
    ];
    let preps = vec![
        PreparedShot {
            shot: reel_spec.shots[0].clone(),
            image_idx: 0,
            graph: NodeGraph::default_kodak2383(),
            graph_dir: None,
            nom_start: 0,
            nom_end: 60,
            active_start: 0,
        },
        PreparedShot {
            shot: reel_spec.shots[1].clone(),
            image_idx: 1,
            graph: NodeGraph::default_kodak2383(),
            graph_dir: None,
            nom_start: 60,
            nom_end: 120,
            active_start: 50,
        },
    ];
    let f0 = render_reel_frame(&reel_spec, &preps, &imgs, 0, 120, 10)?;
    let f_xfade = render_reel_frame(&reel_spec, &preps, &imgs, 55, 120, 10)?;
    let f_split = render_reel_frame(&reel_spec, &preps, &imgs, 90, 120, 10)?;
    let m0 = compute_quick_metrics(&f0);
    let ms = compute_quick_metrics(&f_split);
    if m0.mean_luma < 0.12 {
        return Err(format!("Frame-0 failed immediate luminance check: {:.4}", m0.mean_luma));
    }
    if m0.oklab_chroma_p90 > 0.146 || ms.oklab_chroma_p90 > 0.146 {
        return Err("Reel AP-R14 chroma cap violated".into());
    }
    let tiles: Vec<(usize, f64, ImageBuf)> = (0..8)
        .map(|k| (k * 15, k as f64 * 0.5, f_xfade.clone()))
        .collect();
    let contact = build_contact_sheet_4x2("SELF TEST", &tiles, 30, 120);
    if contact.width < 700 || contact.height < 600 {
        return Err("Unexpected 4x2 contact sheet dimensions".into());
    }
    let cues = vec![
        CaptionCue {
            start_sec: 0.0,
            end_sec: 2.0,
            lines: wrap_caption_two_lines(&reel_spec.shots[0].caption_words, 22),
            word_count: 4,
        },
        CaptionCue {
            start_sec: 2.0,
            end_sec: 4.0,
            lines: wrap_caption_two_lines(&reel_spec.shots[1].caption_words, 22),
            word_count: 4,
        },
    ];
    let (srt, vtt, wpm) = build_srt_vtt(&cues);
    if !srt.contains("00:00:00,000 --> 00:00:02,000") || !vtt.starts_with("WEBVTT") || wpm > 165.0 {
        return Err(format!("Caption validation failed (wpm={:.1})", wpm));
    }

    // 2. Test 5-slide 4:5 carousel + 5-up overview proof sheet
    let car_spec = parse_json(
        r#"{
          "title":"CAROUSEL SELF TEST",
          "slides":[
            {"eyebrow":"01 / 05","headline":"SLIDE ONE","subline":"PURE RUST"},
            {"eyebrow":"02 / 05","headline":"SLIDE TWO","subline":"AGX TONE"},
            {"eyebrow":"03 / 05","headline":"SLIDE THREE","subline":"KODAK 2383"},
            {"eyebrow":"04 / 05","headline":"SLIDE FOUR","subline":"SPLIT PROOF","split_wipe":true},
            {"eyebrow":"05 / 05","headline":"SLIDE FIVE","subline":"OKLAB GUARD"}
          ]
        }"#,
    )?;
    let (slides, car_sheet) = render_carousel_slides(&car_spec, None, None, None, None, Some((160, 200)))?;
    if slides.len() != 5 || car_sheet.width < 800 {
        return Err("Carousel 5-slide self-test failed".into());
    }

    // 3. Test 2x2 split-sheet proof
    let pairs_spec = parse_json(
        r#"{
          "title":"SPLIT SHEET SELF TEST",
          "columns":2,
          "pairs":[
            {"label":"01 · CATHEDRAL","split_pos":0.50},
            {"label":"02 · CAUSTIC","split_pos":0.50},
            {"label":"03 · NOCTURNE","split_pos":0.50},
            {"label":"04 · EDITORIAL","split_pos":0.50}
          ]
        }"#,
    )?;
    let split_sheet = render_split_sheet(&pairs_spec, None, None, Some((200, 120)))?;
    if split_sheet.width < 420 || split_sheet.height < 280 {
        return Err("Split-sheet 2x2 self-test failed".into());
    }

    println!(
        "[self-test] PASS: teleion-social-render-rs | reel(xfade+4x2+SRT/VTT wpm={:.0}) + carousel(5-up) + split-sheet(2x2) | frame0_luma={:.3} | chroma_p90={:.4} | {:.1} ms",
        wpm,
        m0.mean_luma,
        m0.oklab_chroma_p90.max(ms.oklab_chroma_p90),
        t0.elapsed().as_secs_f64() * 1000.0
    );
    Ok(())
}

// =========================================================================
// CLI Entrypoint
// =========================================================================

fn print_usage() {
    eprintln!("teleion-social-render-rs — Multi-Threaded Rust Social Cinema Renderer");
    eprintln!("Usage:");
    eprintln!("  teleion-social-render-rs --mode reel --spec <spec.json> --out-mp4 <out.mp4> [--wav <audio.wav>] [--out-srt <out.srt>] [--out-vtt <out.vtt>] [--out-contact <contact_4x2.png>] [--out-meta <meta.json>]");
    eprintln!("  teleion-social-render-rs --mode carousel --spec <carousel_spec.json> --out-dir <dir> --out-sheet <sheet.png> [--out-meta <meta.json>]");
    eprintln!("  teleion-social-render-rs --mode split-sheet --pairs <pairs.json> --out-sheet <proof_2x2.png>");
    eprintln!("  teleion-social-render-rs --self-test");
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        print_usage();
        std::process::exit(1);
    }

    let mut mode = String::new();
    let mut spec_path: Option<PathBuf> = None;
    let mut pairs_path: Option<PathBuf> = None;
    let mut out_mp4: Option<PathBuf> = None;
    let mut wav_path: Option<PathBuf> = None;
    let mut out_srt: Option<PathBuf> = None;
    let mut out_vtt: Option<PathBuf> = None;
    let mut out_contact: Option<PathBuf> = None;
    let mut out_meta: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut out_sheet: Option<PathBuf> = None;
    let mut self_test = false;

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--self-test" => {
                self_test = true;
                i += 1;
            }
            "--mode" if i + 1 < args.len() => {
                mode = args[i + 1].clone();
                i += 2;
            }
            "--spec" if i + 1 < args.len() => {
                spec_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--pairs" if i + 1 < args.len() => {
                pairs_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--out-mp4" if i + 1 < args.len() => {
                out_mp4 = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--wav" if i + 1 < args.len() => {
                wav_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--out-srt" if i + 1 < args.len() => {
                out_srt = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--out-vtt" if i + 1 < args.len() => {
                out_vtt = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--out-contact" if i + 1 < args.len() => {
                out_contact = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--out-meta" if i + 1 < args.len() => {
                out_meta = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--out-dir" if i + 1 < args.len() => {
                out_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--out-sheet" if i + 1 < args.len() => {
                out_sheet = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--help" | "-h" => {
                print_usage();
                return;
            }
            other => {
                eprintln!("Unknown argument: {}", other);
                print_usage();
                std::process::exit(2);
            }
        }
    }

    if self_test {
        if let Err(e) = run_self_test() {
            eprintln!("[self-test] FAIL: {}", e);
            std::process::exit(1);
        }
        return;
    }

    match mode.as_str() {
        "reel" => {
            let sp = spec_path.unwrap_or_else(|| {
                eprintln!("Error: --spec required for --mode reel");
                std::process::exit(2);
            });
            let mp4 = out_mp4.unwrap_or_else(|| {
                eprintln!("Error: --out-mp4 required for --mode reel");
                std::process::exit(2);
            });
            if let Err(e) = run_mode_reel(
                &sp,
                &mp4,
                wav_path.as_deref(),
                out_srt.as_deref(),
                out_vtt.as_deref(),
                out_contact.as_deref(),
                out_meta.as_deref(),
            ) {
                eprintln!("[reel] ERROR: {}", e);
                std::process::exit(1);
            }
        }
        "carousel" => {
            let sp = spec_path.unwrap_or_else(|| {
                eprintln!("Error: --spec required for --mode carousel");
                std::process::exit(2);
            });
            let raw = fs::read_to_string(&sp).unwrap_or_else(|e| {
                eprintln!("Failed reading carousel spec: {}", e);
                std::process::exit(1);
            });
            let val = parse_json(&raw).unwrap_or_else(|e| {
                eprintln!("Invalid carousel spec JSON: {}", e);
                std::process::exit(1);
            });
            if let Err(e) = render_carousel_slides(
                &val,
                sp.parent(),
                out_dir.as_deref(),
                out_sheet.as_deref(),
                out_meta.as_deref(),
                None,
            ) {
                eprintln!("[carousel] ERROR: {}", e);
                std::process::exit(1);
            }
        }
        "split-sheet" => {
            let pp = pairs_path.or(spec_path).unwrap_or_else(|| {
                eprintln!("Error: --pairs required for --mode split-sheet");
                std::process::exit(2);
            });
            let raw = fs::read_to_string(&pp).unwrap_or_else(|e| {
                eprintln!("Failed reading pairs JSON: {}", e);
                std::process::exit(1);
            });
            let val = parse_json(&raw).unwrap_or_else(|e| {
                eprintln!("Invalid pairs JSON: {}", e);
                std::process::exit(1);
            });
            if let Err(e) = render_split_sheet(&val, pp.parent(), out_sheet.as_deref(), None) {
                eprintln!("[split-sheet] ERROR: {}", e);
                std::process::exit(1);
            }
        }
        other => {
            eprintln!("Unknown or missing --mode '{}'", other);
            print_usage();
            std::process::exit(2);
        }
    }
}
