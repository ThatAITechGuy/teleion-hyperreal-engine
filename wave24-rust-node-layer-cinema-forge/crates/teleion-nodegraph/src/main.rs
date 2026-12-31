//! teleion-nodegraph-rs: 22-Node Multi-Threaded Rust Cinema Compositor
//! Unifies:
//!   - OmniNode DAG algebra (`>>` sequential, `//` parallel fork, `|` composite/merge + SHA-256 canonical digest)
//!   - OmniLayer v2.1 guided edge-preserving selective OKLab color layers & preset importer
//!   - Teleion Cinema Core v2 optics (AgX, Kodak 2383, halation, anamorphic, DOF, 35mm grain, LEADR, AP-R14 chroma clamp)
//!   - Analytical SDF broadcast typography (Title-Safe 5%, WCAG >= 7:1 scrims, kinetic hook captions, retention pulse)

use std::collections::{BTreeMap, HashMap};
use std::env;
use std::f32::consts::{PI, TAU};
use std::fs;
use std::path::{Path, PathBuf};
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
// Helpers & Parameter Extraction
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
    if let Some(arr) = params.get(key).and_then(|v| v.as_array()) {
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

fn parse_override_value(raw: &str) -> JsonValue {
    let trimmed = raw.trim();
    if trimmed == "true" {
        return JsonValue::Bool(true);
    }
    if trimmed == "false" {
        return JsonValue::Bool(false);
    }
    if trimmed.starts_with('[') || trimmed.starts_with('{') || trimmed.starts_with('"') {
        if let Ok(v) = parse_json(trimmed) {
            return v;
        }
    }
    if let Ok(n) = trimmed.parse::<f64>() {
        if n.is_finite() {
            return JsonValue::Number(n);
        }
    }
    JsonValue::Str(trimmed.to_string())
}

// =========================================================================
// OmniNode Composition Algebra Parser (`>>`, `//`, `|`)
// =========================================================================

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Ident(String),
    Seq,   // >>
    Par,   // //
    Merge, // |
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
                return Err(format!(
                    "Unexpected character '{}' in composition at offset {}",
                    other as char, i
                ));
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
                    _ => Err("Expected ')' in composition expression".into()),
                }
            }
            other => Err(format!("Unexpected token {:?} in composition expression", other)),
        }
    }
}

fn parse_composition(src: &str) -> Result<Expr, String> {
    let tokens = tokenize_composition(src)?;
    if tokens.is_empty() {
        return Err("Empty composition expression".into());
    }
    let mut p = CompParser { tokens, pos: 0 };
    let expr = p.parse_expr()?;
    if p.pos != p.tokens.len() {
        return Err(format!("Trailing tokens in composition at index {}", p.pos));
    }
    Ok(expr)
}

// =========================================================================
// Graph Model & Canonical Digest
// =========================================================================

#[derive(Debug, Clone)]
struct GraphNode {
    id: String,
    kind: String,
    x: f64,
    y: f64,
    params: BTreeMap<String, JsonValue>,
}

#[derive(Debug, Clone)]
struct NodeGraph {
    schema: String,
    name: String,
    description: String,
    composition: String,
    nodes: Vec<GraphNode>,
    node_map: HashMap<String, usize>,
    raw_sha256: String,
}

impl NodeGraph {
    fn from_json_str(src: &str) -> Result<Self, String> {
        let val = parse_json(src)?;
        Self::from_json_value(&val)
    }

    fn from_json_value(val: &JsonValue) -> Result<Self, String> {
        let canonical = val.to_json_string();
        let raw_sha256 = sha256_hex(canonical.as_bytes());
        let schema = val
            .get_str("schema")
            .unwrap_or("teleion.rust.nodegraph.v1")
            .to_string();
        let name = val.get_str("name").unwrap_or("Unnamed Graph").to_string();
        let description = val.get_str("description").unwrap_or("").to_string();
        let nodes_arr = val
            .get("nodes")
            .and_then(|v| v.as_array())
            .ok_or_else(|| "Graph JSON missing 'nodes' array".to_string())?;

        let mut nodes = Vec::with_capacity(nodes_arr.len());
        let mut node_map = HashMap::new();
        for n in nodes_arr {
            let id = n
                .get_str("id")
                .ok_or_else(|| "Node missing 'id'".to_string())?
                .to_string();
            let kind = n
                .get_str("kind")
                .ok_or_else(|| format!("Node '{}' missing 'kind'", id))?
                .to_string();
            let x = n.get_f64("x").unwrap_or(0.0);
            let y = n.get_f64("y").unwrap_or(0.0);
            let params = n
                .get("params")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
            if node_map.contains_key(&id) {
                return Err(format!("Duplicate node id '{}'", id));
            }
            node_map.insert(id.clone(), nodes.len());
            nodes.push(GraphNode { id, kind, x, y, params });
        }

        let composition = if let Some(c) = val.get_str("composition") {
            c.to_string()
        } else {
            nodes.iter().map(|n| n.id.as_str()).collect::<Vec<_>>().join(" >> ")
        };
        let _ = parse_composition(&composition)?;

        Ok(Self {
            schema,
            name,
            description,
            composition,
            nodes,
            node_map,
            raw_sha256,
        })
    }

    fn apply_override(&mut self, key: &str, value: JsonValue) -> Result<(), String> {
        if let Some((node_id, param_name)) = key.split_once('.') {
            if let Some(&idx) = self.node_map.get(node_id) {
                self.nodes[idx].params.insert(param_name.to_string(), value);
                return Ok(());
            }
            // Fallback: match by node kind if node_id wasn't found directly
            let mut matched = false;
            for node in &mut self.nodes {
                if node.kind.eq_ignore_ascii_case(node_id) {
                    node.params.insert(param_name.to_string(), value.clone());
                    matched = true;
                }
            }
            if matched {
                return Ok(());
            }
            return Err(format!("Override target '{}' not found in graph", node_id));
        } else {
            let mut matched = false;
            for node in &mut self.nodes {
                if node.params.contains_key(key) {
                    node.params.insert(key.to_string(), value.clone());
                    matched = true;
                }
            }
            if !matched {
                // Allow setting crop or global keys cleanly
                if let Some(crop) = self.nodes.iter_mut().find(|n| n.kind == "SmartAspectCrop") {
                    crop.params.insert(key.to_string(), value);
                }
            }
            Ok(())
        }
    }

    fn to_json_value(&self) -> JsonValue {
        let mut root = BTreeMap::new();
        root.insert("schema".into(), JsonValue::Str(self.schema.clone()));
        root.insert("name".into(), JsonValue::Str(self.name.clone()));
        if !self.description.is_empty() {
            root.insert("description".into(), JsonValue::Str(self.description.clone()));
        }
        root.insert("composition".into(), JsonValue::Str(self.composition.clone()));
        let mut arr = Vec::with_capacity(self.nodes.len());
        for n in &self.nodes {
            let mut nm = BTreeMap::new();
            nm.insert("id".into(), JsonValue::Str(n.id.clone()));
            nm.insert("kind".into(), JsonValue::Str(n.kind.clone()));
            nm.insert("x".into(), JsonValue::Number(n.x));
            nm.insert("y".into(), JsonValue::Number(n.y));
            nm.insert("params".into(), JsonValue::Object(n.params.clone()));
            arr.push(JsonValue::Object(nm));
        }
        root.insert("nodes".into(), JsonValue::Array(arr));
        JsonValue::Object(root)
    }

    fn effective_sha256(&self, t: f32) -> String {
        let mut canonical = self.to_json_value().to_json_string();
        canonical.push_str(&format!("|t={:.5}", t));
        sha256_hex(canonical.as_bytes())
    }
}

// =========================================================================
// 22-Node Optical & Compositing Implementations
// =========================================================================

fn apply_agx_node(img: &mut ImageBuf, exposure_ev: f32, blend: f32) {
    let b = blend.clamp(0.0, 1.0);
    if b <= 0.0001 {
        return;
    }
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(8);
    let chunk_floats = ((img.data.len() / 3 + threads - 1) / threads).max(1) * 3;
    std::thread::scope(|s| {
        for chunk in img.data.chunks_mut(chunk_floats) {
            s.spawn(move || {
                for px in chunk.chunks_exact_mut(3) {
                    let srgb = [px[0], px[1], px[2]];
                    let lin = srgb_to_linear(srgb);
                    let agx = agx_tonemap_linear(lin, exposure_ev);
                    px[0] = (srgb[0] + (agx[0] - srgb[0]) * b).clamp(0.0, 1.0);
                    px[1] = (srgb[1] + (agx[1] - srgb[1]) * b).clamp(0.0, 1.0);
                    px[2] = (srgb[2] + (agx[2] - srgb[2]) * b).clamp(0.0, 1.0);
                }
            });
        }
    });
}

fn apply_kodak2383_node(
    img: &mut ImageBuf,
    strength: f32,
    warmth: f32,
    shadow_cyan: f32,
    contrast: f32,
) {
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(8);
    let chunk_floats = ((img.data.len() / 3 + threads - 1) / threads).max(1) * 3;
    std::thread::scope(|s| {
        for chunk in img.data.chunks_mut(chunk_floats) {
            s.spawn(move || {
                for px in chunk.chunks_exact_mut(3) {
                    let out = kodak_2383_grade([px[0], px[1], px[2]], strength, warmth, shadow_cyan, contrast);
                    px[0] = out[0];
                    px[1] = out[1];
                    px[2] = out[2];
                }
            });
        }
    });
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
                let h2 = ((w as f32 * 16.0 / 9.0).round() as usize).max(16).min(in_h);
                (w, h2)
            }
            "4:5" => {
                let h = in_h;
                let w = ((h as f32 * 4.0 / 5.0).round() as usize).max(16).min(in_w);
                let h2 = ((w as f32 * 5.0 / 4.0).round() as usize).max(16).min(in_h);
                (w, h2)
            }
            "1:1" => {
                let side = in_w.min(in_h);
                (side, side)
            }
            "16:9" => {
                let w = in_w;
                let h = ((w as f32 * 9.0 / 16.0).round() as usize).max(16).min(in_h);
                let w2 = ((h as f32 * 16.0 / 9.0).round() as usize).max(16).min(in_w);
                (w2, h)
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
    let zoom_start = param_f32(params, "zoom_start", 1.0).max(1.0);
    let zoom_end = param_f32(params, "zoom_end", zoom_start).max(1.0);
    let zoom = zoom_start + (zoom_end - zoom_start) * e;

    let cx = param_f32(params, "cx", 0.5).clamp(0.0, 1.0);
    let cy = param_f32(params, "cy", 0.5).clamp(0.0, 1.0);
    let pan_x = param_f32(params, "pan_x_start", 0.0)
        + (param_f32(params, "pan_x_end", 0.0) - param_f32(params, "pan_x_start", 0.0)) * e;
    let pan_y = param_f32(params, "pan_y_start", 0.0)
        + (param_f32(params, "pan_y_end", 0.0) - param_f32(params, "pan_y_start", 0.0)) * e;

    let crop_w = (base_w / zoom).clamp(4.0, in_w as f32);
    let crop_h = (base_h / zoom).clamp(4.0, in_h as f32);

    // Fast path: identity crop + resize
    if dst_w == in_w
        && dst_h == in_h
        && (crop_w - in_w as f32).abs() < 0.5
        && (crop_h - in_h as f32).abs() < 0.5
        && pan_x.abs() < 1e-4
        && pan_y.abs() < 1e-4
    {
        return img.clone();
    }

    let center_x = (cx + pan_x) * in_w as f32;
    let center_y = (cy + pan_y) * in_h as f32;
    let src_x = (center_x - crop_w * 0.5).clamp(0.0, (in_w as f32 - crop_w).max(0.0));
    let src_y = (center_y - crop_h * 0.5).clamp(0.0, (in_h as f32 - crop_h).max(0.0));

    img.crop_resize(src_x, src_y, crop_w, crop_h, dst_w, dst_h)
}

/// OmniLayer v2.1 port: guided edge-snapped selective OKLab grading with perceptual luminance lock.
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
    let str_clamped = strength.clamp(0.0, 1.0);
    if str_clamped <= 0.001 {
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
            let d = angle_diff_deg(h_deg, target_h);
            1.0 - smoothstep(width_h * 0.25, width_h, d)
        };
        let chroma_w = if min_chroma <= 0.0001 {
            1.0
        } else {
            smoothstep(min_chroma * 0.4, min_chroma * 1.6, c)
        };
        // Protect pure blacks & specular whites from unnatural color cast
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
        let m = mask[i] * str_clamped;
        if m <= 0.0005 {
            continue;
        }
        let lab = labs[i];
        let mixed_l = lab[0] + (tint_lab[0] - lab[0]) * (m * (1.0 - lum_lock));
        let mixed_a = lab[1] + (tint_lab[1] - lab[1]) * m;
        let mixed_b = lab[2] + (tint_lab[2] - lab[2]) * m;
        let out = oklab_to_srgb([mixed_l.clamp(0.0, 1.0), mixed_a, mixed_b]);
        img.data[i * 3] = out[0];
        img.data[i * 3 + 1] = out[1];
        img.data[i * 3 + 2] = out[2];
    }
}

/// Multi-scale local texture contrast boost (LEADR-style) with shadow/highlight rolloff protection.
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
    let (fine_blur, coarse_blur) = std::thread::scope(|s| {
        let h1 = s.spawn(|| box_blur_plane(&luma, w, h, fine_radius.max(1)));
        let h2 = s.spawn(|| box_blur_plane(&luma, w, h, coarse_radius.max(2)));
        (h1.join().unwrap(), h2.join().unwrap())
    });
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

fn ensure_matching_size(img: &ImageBuf, w: usize, h: usize) -> ImageBuf {
    if img.width == w && img.height == h {
        img.clone()
    } else {
        img.crop_resize(0.0, 0.0, img.width as f32, img.height as f32, w, h)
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
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(8);
    let chunk_floats = ((out.data.len() / 3 + threads - 1) / threads).max(1) * 3;
    let mode_id: u8 = match mode {
        "screen" => 1,
        "soft_light" => 2,
        "multiply" => 3,
        "luminosity_lock" => 4,
        _ => 0, // normal
    };

    std::thread::scope(|s| {
        for (ci, out_chunk) in out.data.chunks_mut(chunk_floats).enumerate() {
            let start = ci * chunk_floats;
            let end = start + out_chunk.len();
            let b_slice = &base.data[start..end];
            let l_slice = &layer.data[start..end];
            s.spawn(move || {
                for i in (0..out_chunk.len()).step_by(3) {
                    let a = [b_slice[i], b_slice[i + 1], b_slice[i + 2]];
                    let b = [l_slice[i], l_slice[i + 1], l_slice[i + 2]];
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
                    out_chunk[i] = (a[0] + (res[0] - a[0]) * op).clamp(0.0, 1.0);
                    out_chunk[i + 1] = (a[1] + (res[1] - a[1]) * op).clamp(0.0, 1.0);
                    out_chunk[i + 2] = (a[2] + (res[2] - a[2]) * op).clamp(0.0, 1.0);
                }
            });
        }
    });
    out
}

fn apply_before_after_split(
    left_in: &ImageBuf,
    right_in: &ImageBuf,
    params: &BTreeMap<String, JsonValue>,
    t: f32,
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

    let animate = param_bool(params, "animate", true);
    let split_norm = if let Some(static_p) = params.get("pos").and_then(|v| v.as_f64()) {
        if !animate {
            static_p as f32
        } else {
            static_p as f32
        }
    } else if animate {
        let p0 = param_f32(params, "pos_start", 0.20).clamp(0.08, 0.92);
        let p1 = param_f32(params, "pos_end", 0.80).clamp(0.08, 0.92);
        let ping_pong = param_bool(params, "ping_pong", true);
        let phase = if ping_pong {
            0.5 - 0.5 * (t.clamp(0.0, 1.0) * TAU).cos()
        } else {
            0.5 - 0.5 * (t.clamp(0.0, 1.0) * PI).cos()
        };
        p0 + (p1 - p0) * phase
    } else {
        0.50
    }
    .clamp(0.05, 0.95);

    let split_x = (split_norm * w as f32).round() as usize;
    let mut out = ImageBuf::new(w, h);
    for y in 0..h {
        let row = y * w * 3;
        let split_b = split_x.min(w) * 3;
        out.data[row..row + split_b].copy_from_slice(&left.data[row..row + split_b]);
        out.data[row + split_b..row + w * 3].copy_from_slice(&right_in.data[row + split_b..row + w * 3]);
    }

    // Crisp 2px optical hairline with subtle 1px contrast border
    let line_w = param_usize(params, "line_width", 2).clamp(1, 6);
    let x_start = split_x.saturating_sub(line_w / 2);
    let x_end = (x_start + line_w).min(w);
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

    // Subtle optical midpoint alignment notch
    let notch_h = ((h as f32 * 0.036).round() as usize).clamp(18, 42);
    let ny0 = (h / 2).saturating_sub(notch_h / 2);
    draw_rounded_rect(
        &mut out,
        (split_x as f32) - (line_w as f32 * 1.3),
        ny0 as f32,
        (line_w as f32 * 2.6).max(5.0),
        notch_h as f32,
        2.5,
        [0.85, 0.70, 0.44],
        0.92,
    );

    if param_bool(params, "show_badges", true) {
        let left_label = param_str(params, "left_label", "RAW");
        let right_label = param_str(params, "right_label", "RUST 2383");
        let min_dim = w.min(h) as f32;
        let font_px = (min_dim * 0.019).clamp(11.0, 22.0);
        let tracking = 0.08;
        let pad_x = font_px * 0.58;
        let pad_y = font_px * 0.36;
        let pill_h = font_px + pad_y * 2.0;
        let badge_y = (h as f32 * 0.115).round();
        let safe_margin = (w as f32 * 0.055).round();

        let lw = measure_text_px(left_label, font_px, tracking);
        let l_pill_w = lw + pad_x * 2.0;
        if (split_x as f32) > safe_margin + l_pill_w + 14.0 {
            let lx = (split_x as f32 - 14.0 - l_pill_w).max(safe_margin);
            draw_rounded_rect(&mut out, lx, badge_y, l_pill_w, pill_h, 5.0, [0.05, 0.055, 0.068], 0.74);
            draw_text_sdf(
                &mut out,
                left_label,
                lx + pad_x,
                badge_y + pad_y,
                font_px,
                0.11,
                tracking,
                [0.86, 0.87, 0.89],
                0.94,
                0.45,
            );
        }

        let rw = measure_text_px(right_label, font_px, tracking);
        let r_pill_w = rw + pad_x * 2.0;
        if (split_x as f32) + 14.0 + r_pill_w < (w as f32 - safe_margin) {
            let rx = (split_x as f32 + 14.0).min(w as f32 - safe_margin - r_pill_w);
            draw_rounded_rect(&mut out, rx, badge_y, r_pill_w, pill_h, 5.0, [0.06, 0.065, 0.078], 0.78);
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

fn apply_broadcast_lower_third(img: &mut ImageBuf, params: &BTreeMap<String, JsonValue>) {
    let title = param_str(params, "title", "KODAK 2383 OPTICS");
    let subtitle = param_str(params, "subtitle", "PURE RUST · ZERO DEPENDENCIES");
    let accent = param_rgb(params, "accent_rgb", [0.84, 0.70, 0.44]);
    let y_norm = param_f32(params, "y_norm", 0.86).clamp(0.68, 0.91);
    let scale = param_f32(params, "scale", 1.0).clamp(0.5, 1.6);
    let opacity = param_f32(params, "opacity", 1.0).clamp(0.0, 1.0);
    if opacity <= 0.01 || (title.is_empty() && subtitle.is_empty()) {
        return;
    }

    let w = img.width as f32;
    let h = img.height as f32;
    let min_dim = w.min(h);
    let safe_x = (w * 0.058).round();
    let max_text_w = (w * 0.86 - 24.0).max(120.0);

    let mut title_px = (min_dim * 0.034 * scale).clamp(16.0, 44.0);
    let tracking_t = 0.07;
    let tw = measure_text_px(title, title_px, tracking_t);
    if tw > max_text_w && tw > 1.0 {
        title_px *= max_text_w / tw;
    }

    let mut sub_px = (title_px * 0.54).clamp(10.0, 22.0);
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

    draw_rounded_rect(img, safe_x, y_top - 2.0, bar_w, total_h + 4.0, bar_w * 0.5, accent, 0.94 * opacity);
    if !title.is_empty() {
        draw_text_sdf(
            img,
            title,
            text_x,
            y_top,
            title_px,
            0.12,
            tracking_t,
            [0.97, 0.96, 0.93],
            0.98 * opacity,
            0.78 * opacity,
        );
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
            0.92 * opacity,
            0.70 * opacity,
        );
    }
}

fn apply_telemetry_badge(img: &mut ImageBuf, params: &BTreeMap<String, JsonValue>) {
    let text = param_str(params, "text", "RUST FORGE · 35MM KODAK 2383");
    if text.is_empty() {
        return;
    }
    let corner = param_str(params, "corner", "top_left");
    let accent = param_rgb(params, "accent_rgb", [0.84, 0.70, 0.44]);
    let opacity = param_f32(params, "opacity", 0.88).clamp(0.0, 1.0);
    if opacity <= 0.01 {
        return;
    }

    let w = img.width as f32;
    let h = img.height as f32;
    let min_dim = w.min(h);
    let safe_x = (w * 0.055).round();
    let safe_y = (h * 0.052).round();

    let mut font_px = (min_dim * 0.0175).clamp(10.0, 21.0);
    let tracking = 0.08;
    let max_pill_w = w * 0.84;
    let tw0 = measure_text_px(text, font_px, tracking);
    if tw0 + 48.0 > max_pill_w && tw0 > 1.0 {
        font_px *= (max_pill_w - 48.0) / tw0;
    }
    let tw = measure_text_px(text, font_px, tracking);
    let dot_d = (font_px * 0.44).clamp(5.0, 9.0);
    let pad_x = (font_px * 0.68).max(9.0);
    let pad_y = (font_px * 0.44).max(6.0);
    let pill_w = pad_x + dot_d + font_px * 0.48 + tw + pad_x;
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
        x0 + pad_x + dot_d + font_px * 0.48,
        safe_y + pad_y,
        font_px,
        0.105,
        tracking,
        [0.94, 0.94, 0.92],
        0.96 * opacity,
        0.45 * opacity,
    );
}

fn apply_retention_pulse_bar(img: &mut ImageBuf, params: &BTreeMap<String, JsonValue>, default_t: f32) {
    let height_px = param_usize(params, "height_px", 4).clamp(2, 16);
    let accent = param_rgb(params, "accent_rgb", [0.85, 0.70, 0.44]);
    let bg_alpha = param_f32(params, "bg_alpha", 0.28).clamp(0.0, 0.85);
    let opacity = param_f32(params, "opacity", 0.90).clamp(0.0, 1.0);
    let progress = params
        .get("progress")
        .and_then(|v| v.as_f64())
        .map(|v| v as f32)
        .unwrap_or(default_t)
        .clamp(0.02, 1.0);

    let y0 = img.height.saturating_sub(height_px);
    let fill_x = ((progress * img.width as f32).round() as usize).min(img.width);
    for y in y0..img.height {
        for x in 0..img.width {
            let idx = (y * img.width + x) * 3;
            if x < fill_x {
                let a = opacity;
                img.data[idx] = img.data[idx] * (1.0 - a) + accent[0] * a;
                img.data[idx + 1] = img.data[idx + 1] * (1.0 - a) + accent[1] * a;
                img.data[idx + 2] = img.data[idx + 2] * (1.0 - a) + accent[2] * a;
            } else {
                let a = bg_alpha;
                img.data[idx] = img.data[idx] * (1.0 - a) + 0.04 * a;
                img.data[idx + 1] = img.data[idx + 1] * (1.0 - a) + 0.045 * a;
                img.data[idx + 2] = img.data[idx + 2] * (1.0 - a) + 0.055 * a;
            }
        }
    }
}

fn rgb_to_oklab_hue_deg(rgb: [f32; 3]) -> f32 {
    let lab = linear_to_oklab(srgb_to_linear(rgb));
    lab[2].atan2(lab[1]).to_degrees().rem_euclid(360.0)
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

/// Soften overly neon RGB tints into photorealistic filmic chroma before selective grading.
fn soften_filmic_tint(rgb: [f32; 3]) -> [f32; 3] {
    let mut lab = srgb_to_oklab(rgb);
    let c = oklab_chroma(lab);
    if c > 0.125 {
        let scale = 0.125 / c;
        lab[1] *= scale;
        lab[2] *= scale;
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
            let candidate = PathBuf::from(pp);
            let resolved = if candidate.exists() {
                candidate
            } else if let Some(dir) = graph_dir {
                dir.join(pp)
            } else {
                candidate
            };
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
        let pulled = apply_blend_layer(img, base_snapshot, "normal", orig_mix.clamp(0.0, 0.5));
        *img = pulled;
    }
    apply_oklab_chroma_ceiling(img, 0.118, 0.142);
}

// =========================================================================
// DAG Evaluator
// =========================================================================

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
    frame_seed_base: u64,
    override_w: Option<usize>,
    override_h: Option<usize>,
    graph_dir: Option<&'a Path>,
    base_frame: Mutex<ImageBuf>,
    timings: Mutex<Vec<(String, String, f64)>>,
}

impl<'a> EvalContext<'a> {
    fn get_base(&self) -> ImageBuf {
        self.base_frame.lock().unwrap().clone()
    }
    fn set_base(&self, img: &ImageBuf) {
        *self.base_frame.lock().unwrap() = img.clone();
    }
    fn record_timing(&self, id: &str, kind: &str, ms: f64) {
        self.timings.lock().unwrap().push((id.to_string(), kind.to_string(), ms));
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
        .ok_or_else(|| format!("Composition references unknown node '{}'", node_id))?;
    let node = &ctx.graph.nodes[idx];
    let params = &node.params;
    let t0 = Instant::now();

    let out = match node.kind.as_str() {
        "InputSource" => {
            let mut img = input.into_single();
            if img.width <= 1 || img.height <= 1 {
                let path = param_str(params, "path", "");
                if !path.is_empty() {
                    let p = PathBuf::from(path);
                    let resolved = if p.exists() {
                        p
                    } else if let Some(d) = ctx.graph_dir {
                        d.join(path)
                    } else {
                        p
                    };
                    img = load_image(&resolved)?;
                }
            }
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
            let ev = param_f32(params, "exposure_ev", 0.0);
            let blend = param_f32(params, "blend", 0.60);
            apply_agx_node(&mut img, ev, blend);
            Signal::Single(img)
        }
        "Kodak2383PrintLut" => {
            let mut img = input.into_single();
            let strength = param_f32(params, "strength", 0.80);
            let warmth = param_f32(params, "warmth", 0.85);
            let shadow_cyan = param_f32(params, "shadow_cyan", 0.75);
            let contrast = param_f32(params, "contrast", 1.12);
            apply_kodak2383_node(&mut img, strength, warmth, shadow_cyan, contrast);
            Signal::Single(img)
        }
        "GuidedDetailRestore" => {
            let mut img = input.into_single();
            let radius = param_usize(params, "radius", 6).clamp(1, 20);
            let eps = param_f32(params, "eps", 0.015).clamp(0.0005, 0.25);
            let boost = param_f32(params, "boost", 0.38).clamp(-1.0, 1.5);
            apply_guided_detail_restore(&mut img, radius, eps, boost);
            Signal::Single(img)
        }
        "OklabSelectiveGrade" => {
            let mut img = input.into_single();
            let hue = param_f32(params, "target_hue_deg", 155.0);
            let width = param_f32(params, "hue_width_deg", 55.0);
            let min_c = param_f32(params, "min_chroma", 0.025);
            let tint = param_rgb(params, "tint_rgb", [0.22, 0.62, 0.48]);
            let strength = param_f32(params, "strength", 0.42);
            let lum_lock = param_f32(params, "luminance_lock", 0.76);
            let g_rad = param_usize(params, "guided_radius", 6);
            apply_oklab_selective_grade(&mut img, hue, width, min_c, tint, strength, lum_lock, g_rad);
            Signal::Single(img)
        }
        "FilmHalation" => {
            let mut img = input.into_single();
            let threshold = param_f32(params, "threshold", 0.76).clamp(0.2, 0.99);
            let strength = param_f32(params, "strength", 0.26).clamp(0.0, 0.85);
            let radius = param_usize(params, "radius", 10).clamp(1, 32);
            apply_film_halation(&mut img, threshold, strength, radius);
            Signal::Single(img)
        }
        "AnamorphicStreak" => {
            let mut img = input.into_single();
            let threshold = param_f32(params, "threshold", 0.85).clamp(0.3, 0.99);
            let strength = param_f32(params, "strength", 0.18).clamp(0.0, 0.65);
            let radius_x = param_usize(params, "radius_x", 36).clamp(2, 120);
            apply_anamorphic_streak(&mut img, threshold, strength, radius_x);
            Signal::Single(img)
        }
        "OpticalDofBand" => {
            let mut img = input.into_single();
            let focus_y = param_f32(params, "focus_y", 0.50).clamp(0.0, 1.0);
            let band_half = param_f32(params, "band_half", 0.20).clamp(0.02, 0.60);
            let radius = param_usize(params, "radius", 5).clamp(0, 20);
            let mix = param_f32(params, "mix", 0.42).clamp(0.0, 1.0);
            apply_optical_dof_band(&mut img, focus_y, band_half, radius, mix);
            Signal::Single(img)
        }
        "ChromaticMicroEdge" => {
            let mut img = input.into_single();
            let shift_px = param_f32(params, "shift_px", 0.80).clamp(-4.0, 4.0);
            apply_chromatic_edge(&mut img, shift_px);
            Signal::Single(img)
        }
        "FilmGrain35mm" => {
            let mut img = input.into_single();
            let amount = param_f32(params, "amount", 0.020).clamp(0.0, 0.09);
            let seed_off = param_i64(params, "seed_offset", 0) as u64;
            let seed = ctx.frame_seed_base.wrapping_add(seed_off).wrapping_add(17);
            apply_film_grain_35mm(&mut img, amount, seed);
            Signal::Single(img)
        }
        "VignetteOptics" => {
            let mut img = input.into_single();
            let strength = param_f32(params, "strength", 0.16).clamp(0.0, 0.25);
            apply_vignette(&mut img, strength);
            Signal::Single(img)
        }
        "OklabChromaClamp" => {
            let mut img = input.into_single();
            let soft_cap = param_f32(params, "soft_cap", 0.118).clamp(0.05, 0.125);
            let hard_cap = param_f32(params, "hard_cap", 0.142).clamp(soft_cap + 0.005, 0.145);
            apply_oklab_chroma_ceiling(&mut img, soft_cap, hard_cap);
            Signal::Single(img)
        }
        "BeforeAfterSplit" => {
            let (left, right) = match input {
                Signal::Pair(a, b) => (a, b),
                Signal::Single(graded) => (ctx.get_base(), graded),
            };
            Signal::Single(apply_before_after_split(&left, &right, params, ctx.t))
        }
        "BlendLayer" => {
            let mode = param_str(params, "mode", "normal");
            let opacity = param_f32(params, "opacity", 0.50);
            let (a, b) = match input {
                Signal::Pair(p, s) => (p, s),
                Signal::Single(cur) => (cur, ctx.get_base()),
            };
            Signal::Single(apply_blend_layer(&a, &b, mode, opacity))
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
            apply_broadcast_lower_third(&mut img, params);
            Signal::Single(img)
        }
        "KineticHookCaption" => {
            let mut img = input.into_single();
            let t_start = param_f32(params, "t_start", 0.0);
            let t_end = param_f32(params, "t_end", 1.0);
            if ctx.t >= t_start && ctx.t <= t_end {
                let words = param_words(params);
                let word_refs: Vec<&str> = words.iter().map(|s| s.as_str()).collect();
                let active_override = param_i64(params, "active_index", -1);
                let active_idx = if active_override >= 0 {
                    (active_override as usize).min(word_refs.len().saturating_sub(1))
                } else {
                    let span = (t_end - t_start).max(1e-4);
                    let local = ((ctx.t - t_start) / span).clamp(0.0, 0.9999);
                    ((local * word_refs.len() as f32).floor() as usize)
                        .min(word_refs.len().saturating_sub(1))
                };
                let center_y = param_f32(params, "center_y_norm", 0.72).clamp(0.18, 0.86);
                let font_scale = param_f32(params, "font_scale", 1.0).clamp(0.5, 1.6);
                let min_dim = img.width.min(img.height) as f32;
                let font_px = (min_dim * 0.044 * font_scale).clamp(16.0, 62.0);
                let accent = param_rgb(params, "accent_rgb", [0.86, 0.72, 0.44]);
                draw_kinetic_caption(&mut img, &word_refs, active_idx, center_y, font_px, accent);
            }
            Signal::Single(img)
        }
        "TelemetryBadge" => {
            let mut img = input.into_single();
            apply_telemetry_badge(&mut img, params);
            Signal::Single(img)
        }
        "RetentionPulseBar" => {
            let mut img = input.into_single();
            apply_retention_pulse_bar(&mut img, params, ctx.global_t);
            Signal::Single(img)
        }
        "MicroContrastLEADR" => {
            let mut img = input.into_single();
            let fine_r = param_usize(params, "fine_radius", 2).clamp(1, 8);
            let coarse_r = param_usize(params, "coarse_radius", 10).clamp(3, 32);
            let fine_b = param_f32(params, "fine_boost", 0.24).clamp(-0.6, 1.0);
            let coarse_b = param_f32(params, "coarse_boost", 0.14).clamp(-0.6, 1.0);
            let sp = param_f32(params, "shadow_protect", 0.18);
            let hp = param_f32(params, "highlight_protect", 0.84);
            apply_micro_contrast_leadr(&mut img, fine_r, coarse_r, fine_b, coarse_b, sp, hp);
            Signal::Single(img)
        }
        "OmniLayerPresetImport" => {
            let mut img = input.into_single();
            let base = ctx.get_base();
            apply_omnilayer_preset_node(&mut img, &base, params, ctx.graph_dir);
            Signal::Single(img)
        }
        unknown => return Err(format!("Unknown node kind '{}' for node '{}'", unknown, node.id)),
    };

    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    ctx.record_timing(&node.id, &node.kind, ms);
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
            let single_in = input.into_single();
            let clone_r = single_in.clone();
            let (res_l, res_r) = std::thread::scope(|s| {
                let h_l = s.spawn(|| eval_expr(ctx, lhs, Signal::Single(single_in)));
                let h_r = s.spawn(|| eval_expr(ctx, rhs, Signal::Single(clone_r)));
                (h_l.join().unwrap(), h_r.join().unwrap())
            });
            Ok(Signal::Pair(res_l?.into_single(), res_r?.into_single()))
        }
        Expr::Merge(lhs, rhs) => {
            let left_sig = eval_expr(ctx, lhs, input)?;
            match left_sig {
                Signal::Pair(a, b) => eval_expr(ctx, rhs, Signal::Pair(a, b)),
                Signal::Single(a) => {
                    // Check if rhs head is a binary consumer (BlendLayer / BeforeAfterSplit)
                    let is_binary_consumer = matches!(
                        rhs.as_ref(),
                        Expr::Node(id) if ctx.graph.node_map.get(id).map(|&i| {
                            let k = ctx.graph.nodes[i].kind.as_str();
                            k == "BlendLayer" || k == "BeforeAfterSplit"
                        }).unwrap_or(false)
                    );
                    if is_binary_consumer {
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

fn evaluate_graph(
    graph: &NodeGraph,
    input: ImageBuf,
    t: f32,
    global_t: f32,
    override_w: Option<usize>,
    override_h: Option<usize>,
    graph_dir: Option<&Path>,
) -> Result<(ImageBuf, Vec<(String, String, f64)>), String> {
    let ast = parse_composition(&graph.composition)?;
    let frame_seed = (t.clamp(0.0, 1.0) * 10_000.0).round() as u64;
    let ctx = EvalContext {
        graph,
        t: t.clamp(0.0, 1.0),
        global_t: global_t.clamp(0.0, 1.0),
        frame_seed_base: frame_seed,
        override_w,
        override_h,
        graph_dir,
        base_frame: Mutex::new(input.clone()),
        timings: Mutex::new(Vec::new()),
    };
    let out = eval_expr(&ctx, &ast, Signal::Single(input))?.into_single();
    let timings = ctx.timings.into_inner().unwrap();
    Ok((out, timings))
}

// =========================================================================
// Optical Telemetry Metrics (AP-R09 Entropy + AP-R14 OKLab Chroma Guard)
// =========================================================================

struct FrameMetrics {
    mean_luma: f64,
    p05_luma: f64,
    p95_luma: f64,
    oklab_chroma_mean: f64,
    oklab_chroma_p90: f64,
    oklab_chroma_max: f64,
    shannon_entropy_bits: f64,
}

fn compute_frame_metrics(img: &ImageBuf) -> FrameMetrics {
    let n = img.width * img.height;
    let stride = if n > 400_000 { 2 } else { 1 };
    let mut lumas = Vec::with_capacity(n / stride + 1);
    let mut chromas = Vec::with_capacity(n / stride + 1);
    let mut hist = [0u64; 256];
    let mut l_sum = 0.0f64;
    let mut c_sum = 0.0f64;
    let mut c_max = 0.0f64;

    for i in (0..n).step_by(stride) {
        let rgb = [img.data[i * 3], img.data[i * 3 + 1], img.data[i * 3 + 2]];
        let l = luma_rec709(rgb).clamp(0.0, 1.0);
        let bin = ((l * 255.0 + 0.5) as usize).min(255);
        hist[bin] += 1;
        l_sum += l as f64;
        lumas.push(l);

        let c = oklab_chroma(srgb_to_oklab(rgb)) as f64;
        c_sum += c;
        if c > c_max {
            c_max = c;
        }
        chromas.push(c as f32);
    }

    let count = lumas.len().max(1) as f64;
    lumas.sort_by(|a, b| a.total_cmp(b));
    chromas.sort_by(|a, b| a.total_cmp(b));

    let p05_luma = lumas[((lumas.len() as f64 * 0.05) as usize).min(lumas.len().saturating_sub(1))] as f64;
    let p95_luma = lumas[((lumas.len() as f64 * 0.95) as usize).min(lumas.len().saturating_sub(1))] as f64;
    let oklab_chroma_p90 =
        chromas[((chromas.len() as f64 * 0.90) as usize).min(chromas.len().saturating_sub(1))] as f64;

    let mut entropy = 0.0f64;
    for &h in &hist {
        if h > 0 {
            let p = (h as f64) / count;
            entropy -= p * p.log2();
        }
    }

    FrameMetrics {
        mean_luma: l_sum / count,
        p05_luma,
        p95_luma,
        oklab_chroma_mean: c_sum / count,
        oklab_chroma_p90,
        oklab_chroma_max: c_max,
        shannon_entropy_bits: entropy,
    }
}

// =========================================================================
// OmniLayer v2.1 Preset -> Teleion Rust NodeGraph Importer
// =========================================================================

fn import_omnilayer_preset_to_graph(preset_path: &Path) -> Result<JsonValue, String> {
    let raw = fs::read_to_string(preset_path)
        .map_err(|e| format!("Failed reading OmniLayer preset: {}", e))?;
    let v = parse_json(&raw)?;

    let preset_name = v.get_str("name").unwrap_or("Imported OmniLayer v2.1 Preset");
    let subtitle = v
        .get_str("subtitle")
        .unwrap_or("Translated from OmniLayer v2.1 fidelity preset into Teleion Rust NodeGraph.");

    let mut nodes: Vec<JsonValue> = Vec::new();
    let mut x = 60.0f64;

    let mk_node = |id: &str, kind: &str, nx: f64, ny: f64, params: BTreeMap<String, JsonValue>| -> JsonValue {
        let mut m = BTreeMap::new();
        m.insert("id".into(), JsonValue::Str(id.into()));
        m.insert("kind".into(), JsonValue::Str(kind.into()));
        m.insert("x".into(), JsonValue::Number(nx));
        m.insert("y".into(), JsonValue::Number(ny));
        m.insert("params".into(), JsonValue::Object(params));
        JsonValue::Object(m)
    };

    // 1. InputSource + SmartAspectCrop
    let mut p_in = BTreeMap::new();
    let exposure = v.get("grade").and_then(|g| g.get_f64("exposure")).unwrap_or(1.0);
    p_in.insert("exposure_gain".into(), JsonValue::Number(exposure));
    nodes.push(mk_node("in_src", "InputSource", x, 240.0, p_in));
    x += 240.0;

    let mut p_crop = BTreeMap::new();
    p_crop.insert("aspect".into(), JsonValue::Str("preserve".into()));
    p_crop.insert("cx".into(), JsonValue::Number(0.5));
    p_crop.insert("cy".into(), JsonValue::Number(0.5));
    p_crop.insert("zoom_start".into(), JsonValue::Number(1.0));
    p_crop.insert("zoom_end".into(), JsonValue::Number(1.04));
    nodes.push(mk_node("crop", "SmartAspectCrop", x, 240.0, p_crop));
    x += 240.0;

    let mut grade_ids: Vec<String> = Vec::new();

    // 2. Clothes -> OklabSelectiveGrade
    if let Some(c) = v.get("clothes") {
        if c.get_bool("enabled").unwrap_or(false) {
            let tint = soften_filmic_tint(parse_rgb_array_norm(c.get("tint_rgb"), [0.16, 0.56, 0.42]));
            let hue = rgb_to_oklab_hue_deg(tint);
            let strength = (c.get_f64("strength").unwrap_or(0.6) * 0.42).clamp(0.05, 0.45);
            let lum_lock = c.get_f64("lab_lum_lock").unwrap_or(0.68).clamp(0.3, 0.95);
            let grad = c.get_f64("guided_radius").unwrap_or(8.0).clamp(2.0, 16.0);
            let mut p = BTreeMap::new();
            p.insert("target_hue_deg".into(), JsonValue::Number(hue as f64));
            p.insert("hue_width_deg".into(), JsonValue::Number(62.0));
            p.insert("min_chroma".into(), JsonValue::Number(0.02));
            p.insert(
                "tint_rgb".into(),
                JsonValue::Array(vec![
                    JsonValue::Number(tint[0] as f64),
                    JsonValue::Number(tint[1] as f64),
                    JsonValue::Number(tint[2] as f64),
                ]),
            );
            p.insert("strength".into(), JsonValue::Number(strength));
            p.insert("luminance_lock".into(), JsonValue::Number(lum_lock));
            p.insert("guided_radius".into(), JsonValue::Number(grad));
            nodes.push(mk_node("omnilayer_clothes", "OklabSelectiveGrade", x, 160.0, p));
            grade_ids.push("omnilayer_clothes".into());
            x += 240.0;
        }
    }

    // 3. Hair -> OklabSelectiveGrade
    if let Some(h) = v.get("hair") {
        if h.get_bool("enabled").unwrap_or(false) {
            let tint = soften_filmic_tint(parse_rgb_array_norm(h.get("tint_rgb"), [0.52, 0.34, 0.66]));
            let hue = rgb_to_oklab_hue_deg(tint);
            let strength = (h.get_f64("strength").unwrap_or(0.5) * 0.38).clamp(0.05, 0.40);
            let lum_lock = h.get_f64("lab_lum_lock").unwrap_or(0.72).clamp(0.3, 0.95);
            let grad = h.get_f64("guided_radius").unwrap_or(10.0).clamp(2.0, 16.0);
            let mut p = BTreeMap::new();
            p.insert("target_hue_deg".into(), JsonValue::Number(hue as f64));
            p.insert("hue_width_deg".into(), JsonValue::Number(56.0));
            p.insert("min_chroma".into(), JsonValue::Number(0.02));
            p.insert(
                "tint_rgb".into(),
                JsonValue::Array(vec![
                    JsonValue::Number(tint[0] as f64),
                    JsonValue::Number(tint[1] as f64),
                    JsonValue::Number(tint[2] as f64),
                ]),
            );
            p.insert("strength".into(), JsonValue::Number(strength));
            p.insert("luminance_lock".into(), JsonValue::Number(lum_lock));
            p.insert("guided_radius".into(), JsonValue::Number(grad));
            nodes.push(mk_node("omnilayer_hair", "OklabSelectiveGrade", x, 160.0, p));
            grade_ids.push("omnilayer_hair".into());
            x += 240.0;
        }
    }

    // 4. Background bokeh -> OpticalDofBand
    if let Some(bg) = v.get("background") {
        if bg.get_bool("enabled").unwrap_or(false) {
            let rad = (bg.get_f64("bokeh_radius").unwrap_or(10.0) * 0.5).clamp(2.0, 9.0).round();
            let mix = (bg.get_f64("strength").unwrap_or(0.4) * 0.65).clamp(0.10, 0.55);
            let mut p = BTreeMap::new();
            p.insert("focus_y".into(), JsonValue::Number(0.46));
            p.insert("band_half".into(), JsonValue::Number(0.24));
            p.insert("radius".into(), JsonValue::Number(rad));
            p.insert("mix".into(), JsonValue::Number(mix));
            nodes.push(mk_node("omnilayer_bokeh", "OpticalDofBand", x, 160.0, p));
            grade_ids.push("omnilayer_bokeh".into());
            x += 240.0;
        }
    }

    // 5. Fidelity Guard -> GuidedDetailRestore
    let fg = v.get("fidelity_guard");
    let detail_rad = fg.and_then(|f| f.get_f64("guided_fg_radius")).unwrap_or(9.0).clamp(2.0, 16.0);
    let detail_boost = (fg.and_then(|f| f.get_f64("detail_restore")).unwrap_or(0.65) * 0.52).clamp(0.1, 0.55);
    let mut p_det = BTreeMap::new();
    p_det.insert("radius".into(), JsonValue::Number(detail_rad));
    p_det.insert("eps".into(), JsonValue::Number(0.014));
    p_det.insert("boost".into(), JsonValue::Number(detail_boost));
    nodes.push(mk_node("guided_detail", "GuidedDetailRestore", x, 160.0, p_det));
    grade_ids.push("guided_detail".into());
    x += 240.0;

    // 6. Grade contrast -> Kodak2383 subtle polish + VignetteOptics
    let contrast = v.get("grade").and_then(|g| g.get_f64("contrast")).unwrap_or(1.04).clamp(0.9, 1.25);
    let mut p_k = BTreeMap::new();
    p_k.insert("strength".into(), JsonValue::Number(0.42));
    p_k.insert("warmth".into(), JsonValue::Number(0.65));
    p_k.insert("shadow_cyan".into(), JsonValue::Number(0.55));
    p_k.insert("contrast".into(), JsonValue::Number(contrast));
    nodes.push(mk_node("filmic_polish", "Kodak2383PrintLut", x, 160.0, p_k));
    grade_ids.push("filmic_polish".into());
    x += 240.0;

    let orig_mix = fg
        .and_then(|f| f.get_f64("global_original_mix"))
        .unwrap_or(0.14)
        .clamp(0.05, 0.45);
    let mut p_pull = BTreeMap::new();
    p_pull.insert("mode".into(), JsonValue::Str("normal".into()));
    p_pull.insert("opacity".into(), JsonValue::Number(orig_mix));
    nodes.push(mk_node("fidelity_pullback", "BlendLayer", x, 240.0, p_pull));
    x += 240.0;

    let vig = v
        .get("grade")
        .and_then(|g| g.get_f64("vignette"))
        .unwrap_or(0.14)
        .clamp(0.0, 0.25);
    let mut p_vig = BTreeMap::new();
    p_vig.insert("strength".into(), JsonValue::Number(vig));
    nodes.push(mk_node("vignette", "VignetteOptics", x, 240.0, p_vig));
    x += 240.0;

    let mut p_clamp = BTreeMap::new();
    p_clamp.insert("soft_cap".into(), JsonValue::Number(0.118));
    p_clamp.insert("hard_cap".into(), JsonValue::Number(0.142));
    nodes.push(mk_node("chroma_clamp", "OklabChromaClamp", x, 240.0, p_clamp));

    let grade_chain = grade_ids.join(" >> ");
    let composition = format!(
        "in_src >> crop >> (({} // original) | fidelity_pullback) >> vignette >> chroma_clamp",
        grade_chain
    );

    let mut root = BTreeMap::new();
    root.insert("schema".into(), JsonValue::Str("teleion.rust.nodegraph.v1".into()));
    root.insert("name".into(), JsonValue::Str(format!("OmniLayer Import · {}", preset_name)));
    root.insert("description".into(), JsonValue::Str(subtitle.into()));
    root.insert("source_preset_file".into(), JsonValue::Str(sanitize_path_for_json(&preset_path.display().to_string())));
    root.insert("version".into(), JsonValue::Str("1.0.0".into()));
    root.insert("recommended_aspect".into(), JsonValue::Str("preserve".into()));
    root.insert("composition".into(), JsonValue::Str(composition));
    root.insert("nodes".into(), JsonValue::Array(nodes));
    Ok(JsonValue::Object(root))
}

// =========================================================================
// 22-Node Catalog JSON (`--list-nodes`)
// =========================================================================

fn build_node_catalog_json() -> JsonValue {
    let specs: &[(&str, &str, &str, &[(&str, &str, &str)])] = &[
        ("InputSource", "io", "Loads PNG/PPM or accepts piped frame with optional exposure gain.", &[("path", "string", ""), ("exposure_gain", "f32", "1.0")]),
        ("SmartAspectCrop", "transform", "Crops/resizes to 9:16, 4:5, 1:1, 16:9, or preserve with focus (cx,cy) and easeOutExpo Ken Burns zoom/pan at t.", &[("aspect", "string", "preserve"), ("width", "usize", "0"), ("height", "usize", "0"), ("cx", "f32", "0.5"), ("cy", "f32", "0.5"), ("zoom_start", "f32", "1.0"), ("zoom_end", "f32", "1.08"), ("pan_x_start", "f32", "0.0"), ("pan_x_end", "f32", "0.0"), ("pan_y_start", "f32", "0.0"), ("pan_y_end", "f32", "0.0")]),
        ("AgxToneMap", "color", "Blender 4/5 perceptual AgX inset/outset filmic tone mapper with exposure EV and blend.", &[("exposure_ev", "f32", "0.0"), ("blend", "f32", "0.60")]),
        ("Kodak2383PrintLut", "color", "Analytic Kodak 2383 print film LUT: cool slate-cyan shadows, warm ivory highlights, toe-anchored S-curve.", &[("strength", "f32", "0.80"), ("warmth", "f32", "0.85"), ("shadow_cyan", "f32", "0.75"), ("contrast", "f32", "1.12")]),
        ("GuidedDetailRestore", "detail", "O(N) He et al. guided edge-preserving micro-detail restoration with zero ringing halos.", &[("radius", "usize", "6"), ("eps", "f32", "0.015"), ("boost", "f32", "0.38")]),
        ("OklabSelectiveGrade", "color", "OmniLayer v2.1 selective OKLab hue grading with guided edge mask and perceptual luminance lock.", &[("target_hue_deg", "f32", "155.0"), ("hue_width_deg", "f32", "55.0"), ("min_chroma", "f32", "0.025"), ("tint_rgb", "f32[3]", "[0.22,0.62,0.48]"), ("strength", "f32", "0.42"), ("luminance_lock", "f32", "0.76"), ("guided_radius", "usize", "6")]),
        ("FilmHalation", "optics", "Physical 35mm red-orange emulsion highlight scatter.", &[("threshold", "f32", "0.76"), ("strength", "f32", "0.26"), ("radius", "usize", "10")]),
        ("AnamorphicStreak", "optics", "Restrained horizontal cinema anamorphic highlight coating streak.", &[("threshold", "f32", "0.85"), ("strength", "f32", "0.18"), ("radius_x", "usize", "36")]),
        ("OpticalDofBand", "optics", "Optical tilt/focus-band depth-of-field bokeh falloff.", &[("focus_y", "f32", "0.50"), ("band_half", "f32", "0.20"), ("radius", "usize", "5"), ("mix", "f32", "0.42")]),
        ("ChromaticMicroEdge", "optics", "Subtle radial lens lateral chromatic micro-dispersion near corners.", &[("shift_px", "f32", "0.80")]),
        ("FilmGrain35mm", "optics", "Luminance-bell weighted 35mm organic emulsion grain with deterministic seed_offset.", &[("amount", "f32", "0.020"), ("seed_offset", "i64", "0")]),
        ("VignetteOptics", "optics", "Physical lens edge falloff strictly clamped <= 0.25.", &[("strength", "f32", "0.16")]),
        ("OklabChromaClamp", "guard", "Hard AP-R14 anti-cartoon OKLab chroma soft/hard ceiling (soft <= 0.125, hard <= 0.145).", &[("soft_cap", "f32", "0.118"), ("hard_cap", "f32", "0.142")]),
        ("BeforeAfterSplit", "composite", "Animated raw vs graded optical split wipe with 2px crisp hairline and RAW / RUST 2383 SDF badges.", &[("animate", "bool", "true"), ("ping_pong", "bool", "true"), ("pos_start", "f32", "0.20"), ("pos_end", "f32", "0.80"), ("line_width", "usize", "2"), ("show_badges", "bool", "true"), ("left_label", "string", "RAW"), ("right_label", "string", "RUST 2383")]),
        ("BlendLayer", "composite", "Composites two parallel DAG branches with normal, screen, soft_light, multiply, or luminosity_lock.", &[("mode", "string", "normal"), ("opacity", "f32", "0.50")]),
        ("ProtectedScrim", "hud", "Smooth vertical S-curve top/bottom scrim ensuring WCAG >= 7:1 text legibility without flat boxes.", &[("top_alpha", "f32", "0.0"), ("top_height", "f32", "0.20"), ("bottom_alpha", "f32", "0.48"), ("bottom_height", "f32", "0.32"), ("tint_rgb", "f32[3]", "[0.025,0.03,0.04]")]),
        ("BroadcastLowerThird", "hud", "5% Title-Safe editorial lower-third with rounded accent bar + SDF title and subtitle.", &[("title", "string", "KODAK 2383 OPTICS"), ("subtitle", "string", "PURE RUST · ZERO DEPENDENCIES"), ("accent_rgb", "f32[3]", "[0.84,0.70,0.44]"), ("y_norm", "f32", "0.86"), ("scale", "f32", "1.0"), ("opacity", "f32", "1.0")]),
        ("KineticHookCaption", "hud", "Frame-0 centered <=2-line SDF kinetic caption with active word highlight pill driven by t.", &[("words", "string[]", "[\"RUST\",\"35MM\",\"KODAK\",\"2383\"]"), ("center_y_norm", "f32", "0.72"), ("font_scale", "f32", "1.0"), ("accent_rgb", "f32[3]", "[0.86,0.72,0.44]"), ("t_start", "f32", "0.0"), ("t_end", "f32", "1.0")]),
        ("TelemetryBadge", "hud", "Restrained Title-Safe top-left/top-right tabular-nums optical telemetry chip.", &[("text", "string", "RUST FORGE · 35MM KODAK 2383"), ("corner", "string", "top_left"), ("accent_rgb", "f32[3]", "[0.84,0.70,0.44]"), ("opacity", "f32", "0.88")]),
        ("RetentionPulseBar", "hud", "Subtle 4px bottom-edge progress bar animated by timeline progress t.", &[("height_px", "usize", "4"), ("accent_rgb", "f32[3]", "[0.85,0.70,0.44]"), ("bg_alpha", "f32", "0.28"), ("opacity", "f32", "0.90")]),
        ("MicroContrastLEADR", "detail", "Multi-scale fine+coarse texture contrast boost with shadow and highlight protection.", &[("fine_radius", "usize", "2"), ("coarse_radius", "usize", "10"), ("fine_boost", "f32", "0.24"), ("coarse_boost", "f32", "0.14"), ("shadow_protect", "f32", "0.18"), ("highlight_protect", "f32", "0.84")]),
        ("OmniLayerPresetImport", "import", "Loads and translates an OmniLayer v2.1 JSON preset into fidelity-guarded OKLab + guided detail + vignette stack.", &[("preset_path", "string", ""), ("guided_radius", "usize", "8"), ("detail_restore", "f32", "0.36"), ("vignette", "f32", "0.14"), ("global_original_mix", "f32", "0.15")]),
    ];

    let mut nodes_arr = Vec::with_capacity(specs.len());
    for (idx, (kind, cat, summary, params)) in specs.iter().enumerate() {
        let mut nm = BTreeMap::new();
        nm.insert("index".into(), JsonValue::Number((idx + 1) as f64));
        nm.insert("kind".into(), JsonValue::Str((*kind).into()));
        nm.insert("category".into(), JsonValue::Str((*cat).into()));
        nm.insert("summary".into(), JsonValue::Str((*summary).into()));
        let mut parr = Vec::new();
        for (pname, ptype, pdef) in *params {
            let mut pm = BTreeMap::new();
            pm.insert("name".into(), JsonValue::Str((*pname).into()));
            pm.insert("type".into(), JsonValue::Str((*ptype).into()));
            pm.insert("default".into(), JsonValue::Str((*pdef).into()));
            parr.push(JsonValue::Object(pm));
        }
        nm.insert("params".into(), JsonValue::Array(parr));
        nodes_arr.push(JsonValue::Object(nm));
    }

    let mut root = BTreeMap::new();
    root.insert("schema".into(), JsonValue::Str("teleion.rust.nodegraph.catalog.v1".into()));
    root.insert("node_count".into(), JsonValue::Number(specs.len() as f64));
    root.insert("operators".into(), JsonValue::Array(vec![
        JsonValue::Str(">> (sequential chain)".into()),
        JsonValue::Str("// (parallel multi-threaded branch)".into()),
        JsonValue::Str("| (composite / merge)".into()),
    ]));
    root.insert("nodes".into(), JsonValue::Array(nodes_arr));
    JsonValue::Object(root)
}

// =========================================================================
// Self-Test (Exercises ALL 22 Nodes + >> // | Algebra + AP-R14 Chroma Guard)
// =========================================================================

fn make_synthetic_test_frame(w: usize, h: usize) -> ImageBuf {
    let mut img = ImageBuf::new(w, h);
    for y in 0..h {
        let ny = y as f32 / (h.max(1) as f32);
        for x in 0..w {
            let nx = x as f32 / (w.max(1) as f32);
            // Photoreal multi-frequency stone + warm sunbeam + harsh neon test patch to prove AP-R14 clamping
            let tex = ((x as f32 * 0.27).sin() * (y as f32 * 0.31).cos()) * 0.08
                + ((x as f32 * 0.07 + y as f32 * 0.05).sin()) * 0.06;
            let sun = (-(nx - 0.65).powi(2) * 14.0 - (ny - 0.30).powi(2) * 14.0).exp();
            let mut r = (0.28 + 0.30 * nx + 0.52 * sun + tex).clamp(0.0, 1.0);
            let mut g = (0.24 + 0.22 * (1.0 - ny) + 0.44 * sun + tex * 0.8).clamp(0.0, 1.0);
            let mut b = (0.22 + 0.25 * ny + 0.24 * sun - tex * 0.5).clamp(0.0, 1.0);
            // Inject deliberate neon test patch in center-left to verify OklabChromaClamp
            if nx > 0.15 && nx < 0.35 && ny > 0.35 && ny < 0.65 {
                r = 0.02;
                g = 0.98;
                b = 0.95;
            }
            img.set_rgb(x, y, [r, g, b]);
        }
    }
    img
}

fn run_self_test() -> Result<(), String> {
    let t0 = Instant::now();
    let catalog = build_node_catalog_json();
    let count = catalog.get_f64("node_count").unwrap_or(0.0) as usize;
    if count != 22 {
        return Err(format!("Expected 22 catalog nodes, found {}", count));
    }

    // Graph exercising ALL 22 node kinds + >>, //, | algebra
    let test_graph_json = r#"{
      "schema": "teleion.rust.nodegraph.v1",
      "name": "Self-Test 22-Node Verification DAG",
      "composition": "n01 >> n02 >> ((n03 >> n04 >> n05 >> n06 >> n07 >> n08 >> n09 >> n10 >> n21 >> n22 // original) | n15) >> ((original // n11 >> n12) | n14) >> n13 >> n16 >> n17 >> n18 >> n19 >> n20",
      "nodes": [
        {"id":"n01","kind":"InputSource","x":0,"y":0,"params":{"exposure_gain":1.0}},
        {"id":"n02","kind":"SmartAspectCrop","x":1,"y":0,"params":{"aspect":"preserve","cx":0.5,"cy":0.5,"zoom_start":1.0,"zoom_end":1.08}},
        {"id":"n03","kind":"AgxToneMap","x":2,"y":0,"params":{"exposure_ev":0.05,"blend":0.6}},
        {"id":"n04","kind":"Kodak2383PrintLut","x":3,"y":0,"params":{"strength":0.8,"warmth":0.9,"shadow_cyan":0.8,"contrast":1.12}},
        {"id":"n05","kind":"GuidedDetailRestore","x":4,"y":0,"params":{"radius":4,"eps":0.015,"boost":0.35}},
        {"id":"n06","kind":"OklabSelectiveGrade","x":5,"y":0,"params":{"target_hue_deg":160.0,"hue_width_deg":60.0,"tint_rgb":[0.2,0.58,0.44],"strength":0.35,"luminance_lock":0.75,"guided_radius":3}},
        {"id":"n07","kind":"FilmHalation","x":6,"y":0,"params":{"threshold":0.72,"strength":0.25,"radius":6}},
        {"id":"n08","kind":"AnamorphicStreak","x":7,"y":0,"params":{"threshold":0.80,"strength":0.18,"radius_x":16}},
        {"id":"n09","kind":"OpticalDofBand","x":8,"y":0,"params":{"focus_y":0.5,"band_half":0.2,"radius":3,"mix":0.35}},
        {"id":"n10","kind":"ChromaticMicroEdge","x":9,"y":0,"params":{"shift_px":0.7}},
        {"id":"n11","kind":"FilmGrain35mm","x":10,"y":0,"params":{"amount":0.018,"seed_offset":42}},
        {"id":"n12","kind":"VignetteOptics","x":11,"y":0,"params":{"strength":0.22}},
        {"id":"n13","kind":"OklabChromaClamp","x":12,"y":0,"params":{"soft_cap":0.118,"hard_cap":0.142}},
        {"id":"n14","kind":"BeforeAfterSplit","x":13,"y":0,"params":{"animate":true,"pos_start":0.25,"pos_end":0.75,"left_label":"RAW","right_label":"RUST 2383"}},
        {"id":"n15","kind":"BlendLayer","x":14,"y":0,"params":{"mode":"soft_light","opacity":0.25}},
        {"id":"n16","kind":"ProtectedScrim","x":15,"y":0,"params":{"top_alpha":0.15,"bottom_alpha":0.40}},
        {"id":"n17","kind":"BroadcastLowerThird","x":16,"y":0,"params":{"title":"RUST FORGE","subtitle":"22 NODE SELF TEST"}},
        {"id":"n18","kind":"KineticHookCaption","x":17,"y":0,"params":{"words":["PURE","RUST","OPTICS","2383"]}},
        {"id":"n19","kind":"TelemetryBadge","x":18,"y":0,"params":{"text":"RUST FORGE · 35MM KODAK 2383"}},
        {"id":"n20","kind":"RetentionPulseBar","x":19,"y":0,"params":{"height_px":4}},
        {"id":"n21","kind":"MicroContrastLEADR","x":20,"y":0,"params":{"fine_radius":2,"coarse_radius":6,"fine_boost":0.22,"coarse_boost":0.12}},
        {"id":"n22","kind":"OmniLayerPresetImport","x":21,"y":0,"params":{"clothes_enabled":true,"clothes_strength":0.25,"guided_radius":3,"detail_restore":0.20,"vignette":0.12,"global_original_mix":0.10}}
      ]
    }"#;

    let mut graph = NodeGraph::from_json_str(test_graph_json)?;
    let sha_a = graph.raw_sha256.clone();
    let sha_b = NodeGraph::from_json_str(test_graph_json)?.raw_sha256;
    if sha_a != sha_b || sha_a.len() != 64 {
        return Err("SHA-256 canonical graph digest determinism check failed".into());
    }
    graph.apply_override("n04.strength", JsonValue::Number(0.82))?;

    let src = make_synthetic_test_frame(320, 180);
    let (out, timings) = evaluate_graph(&graph, src, 0.35, 0.35, None, None, None)?;
    if out.width != 320 || out.height != 180 {
        return Err(format!("Unexpected output dims {}x{}", out.width, out.height));
    }
    if timings.len() != 22 {
        return Err(format!("Expected 22 executed nodes, got {}", timings.len()));
    }

    let metrics = compute_frame_metrics(&out);
    if metrics.oklab_chroma_p90 > 0.146 {
        return Err(format!(
            "AP-R14 OklabChromaClamp failed: P90={:.4} > 0.146",
            metrics.oklab_chroma_p90
        ));
    }
    if metrics.mean_luma < 0.08 || metrics.mean_luma > 0.92 {
        return Err(format!("Abnormal output luma: {:.4}", metrics.mean_luma));
    }

    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    println!(
        "[self-test] PASS: teleion-nodegraph-rs | 22/22 nodes | >> // | DAG OK | sha256={}.. | chroma_p90={:.4} (<=0.145) | entropy={:.2} bits | {:.1} ms",
        &sha_a[..12],
        metrics.oklab_chroma_p90,
        metrics.shannon_entropy_bits,
        ms
    );
    Ok(())
}

// =========================================================================
// CLI Main
// =========================================================================

fn print_usage() {
    eprintln!("teleion-nodegraph-rs — 22-Node Multi-Threaded Rust Cinema Compositor");
    eprintln!("Usage:");
    eprintln!("  teleion-nodegraph-rs --graph <graph.json> --input <in.png> --output <out.png> [--t 0.5] [--width W --height H] [--override key=val ...] [--telemetry-json <out.json>]");
    eprintln!("  teleion-nodegraph-rs --import-omnilayer <preset.json> --out-graph <graph.json>");
    eprintln!("  teleion-nodegraph-rs --list-nodes");
    eprintln!("  teleion-nodegraph-rs --self-test");
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        print_usage();
        std::process::exit(1);
    }

    let mut graph_path: Option<PathBuf> = None;
    let mut input_path: Option<PathBuf> = None;
    let mut output_path: Option<PathBuf> = None;
    let mut telemetry_path: Option<PathBuf> = None;
    let mut import_omnilayer: Option<PathBuf> = None;
    let mut out_graph_path: Option<PathBuf> = None;
    let mut t_val: f32 = 0.0;
    let mut global_t_opt: Option<f32> = None;
    let mut width_opt: Option<usize> = None;
    let mut height_opt: Option<usize> = None;
    let mut overrides: Vec<(String, String)> = Vec::new();
    let mut list_nodes = false;
    let mut self_test = false;

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--self-test" => {
                self_test = true;
                i += 1;
            }
            "--list-nodes" => {
                list_nodes = true;
                i += 1;
            }
            "--graph" if i + 1 < args.len() => {
                graph_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--input" if i + 1 < args.len() => {
                input_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--output" if i + 1 < args.len() => {
                output_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--telemetry-json" if i + 1 < args.len() => {
                telemetry_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--import-omnilayer" if i + 1 < args.len() => {
                import_omnilayer = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--out-graph" if i + 1 < args.len() => {
                out_graph_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--t" if i + 1 < args.len() => {
                t_val = args[i + 1].parse().unwrap_or(0.0);
                i += 2;
            }
            "--global-t" if i + 1 < args.len() => {
                global_t_opt = args[i + 1].parse().ok();
                i += 2;
            }
            "--width" if i + 1 < args.len() => {
                width_opt = args[i + 1].parse().ok();
                i += 2;
            }
            "--height" if i + 1 < args.len() => {
                height_opt = args[i + 1].parse().ok();
                i += 2;
            }
            "--override" if i + 1 < args.len() => {
                if let Some((k, v)) = args[i + 1].split_once('=') {
                    overrides.push((k.to_string(), v.to_string()));
                }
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

    if list_nodes {
        println!("{}", build_node_catalog_json().to_json_pretty());
        return;
    }

    if let Some(preset) = import_omnilayer {
        match import_omnilayer_preset_to_graph(&preset) {
            Ok(graph_val) => {
                let pretty = graph_val.to_json_pretty();
                if let Some(out_p) = out_graph_path {
                    if let Some(parent) = out_p.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    if let Err(e) = fs::write(&out_p, format!("{}\n", pretty)) {
                        eprintln!("Failed writing output graph: {}", e);
                        std::process::exit(1);
                    }
                    let digest = sha256_hex(graph_val.to_json_string().as_bytes());
                    println!(
                        "[import-omnilayer] Wrote {} (sha256={}..)",
                        out_p.display(),
                        &digest[..12]
                    );
                } else {
                    println!("{}", pretty);
                }
            }
            Err(e) => {
                eprintln!("[import-omnilayer] ERROR: {}", e);
                std::process::exit(1);
            }
        }
        return;
    }

    let gpath = match graph_path {
        Some(p) => p,
        None => {
            eprintln!("Error: --graph <graph.json> is required");
            print_usage();
            std::process::exit(2);
        }
    };
    let ipath = match input_path {
        Some(p) => p,
        None => {
            eprintln!("Error: --input <in.png> is required");
            print_usage();
            std::process::exit(2);
        }
    };
    let opath = match output_path {
        Some(p) => p,
        None => {
            eprintln!("Error: --output <out.png> is required");
            print_usage();
            std::process::exit(2);
        }
    };

    let t_total = Instant::now();
    let graph_src = fs::read_to_string(&gpath).unwrap_or_else(|e| {
        eprintln!("Failed reading graph {}: {}", gpath.display(), e);
        std::process::exit(1);
    });
    let mut graph = NodeGraph::from_json_str(&graph_src).unwrap_or_else(|e| {
        eprintln!("Invalid graph JSON: {}", e);
        std::process::exit(1);
    });
    for (k, v) in &overrides {
        if let Err(e) = graph.apply_override(k, parse_override_value(v)) {
            eprintln!("Override error '{}={}': {}", k, v, e);
            std::process::exit(1);
        }
    }

    let t_load = Instant::now();
    let input_img = load_image(&ipath).unwrap_or_else(|e| {
        eprintln!("Failed loading input image: {}", e);
        std::process::exit(1);
    });
    let load_ms = t_load.elapsed().as_secs_f64() * 1000.0;

    let t_eval = Instant::now();
    let global_t = global_t_opt.unwrap_or(t_val);
    let (out_img, timings) = evaluate_graph(
        &graph,
        input_img,
        t_val,
        global_t,
        width_opt,
        height_opt,
        gpath.parent(),
    )
    .unwrap_or_else(|e| {
        eprintln!("Graph evaluation failed: {}", e);
        std::process::exit(1);
    });
    let eval_ms = t_eval.elapsed().as_secs_f64() * 1000.0;

    let t_save = Instant::now();
    if let Err(e) = save_png(&opath, &out_img) {
        eprintln!("Failed saving output PNG: {}", e);
        std::process::exit(1);
    }
    let save_ms = t_save.elapsed().as_secs_f64() * 1000.0;

    let metrics = compute_frame_metrics(&out_img);
    let total_ms = t_total.elapsed().as_secs_f64() * 1000.0;
    let eff_sha = graph.effective_sha256(t_val);

    if let Some(tpath) = telemetry_path {
        let mut root = BTreeMap::new();
        root.insert("schema".into(), JsonValue::Str("teleion.rust.nodegraph.telemetry.v1".into()));
        root.insert("graph_name".into(), JsonValue::Str(graph.name.clone()));
        root.insert("graph_file".into(), JsonValue::Str(sanitize_path_for_json(&gpath.display().to_string())));
        root.insert("input_file".into(), JsonValue::Str(sanitize_path_for_json(&ipath.display().to_string())));
        root.insert("output_file".into(), JsonValue::Str(sanitize_path_for_json(&opath.display().to_string())));
        root.insert("composition".into(), JsonValue::Str(graph.composition.clone()));
        root.insert("graph_sha256".into(), JsonValue::Str(graph.raw_sha256.clone()));
        root.insert("effective_sha256".into(), JsonValue::Str(eff_sha.clone()));
        root.insert("width".into(), JsonValue::Number(out_img.width as f64));
        root.insert("height".into(), JsonValue::Number(out_img.height as f64));
        root.insert("t".into(), JsonValue::Number(t_val as f64));
        root.insert("load_ms".into(), JsonValue::Number(load_ms));
        root.insert("eval_ms".into(), JsonValue::Number(eval_ms));
        root.insert("save_ms".into(), JsonValue::Number(save_ms));
        root.insert("total_ms".into(), JsonValue::Number(total_ms));

        let mut exec_arr = Vec::with_capacity(timings.len());
        for (nid, nkind, nms) in &timings {
            let mut m = BTreeMap::new();
            m.insert("id".into(), JsonValue::Str(nid.clone()));
            m.insert("kind".into(), JsonValue::Str(nkind.clone()));
            m.insert("ms".into(), JsonValue::Number(*nms));
            exec_arr.push(JsonValue::Object(m));
        }
        root.insert("executed_nodes".into(), JsonValue::Array(exec_arr));

        let mut mm = BTreeMap::new();
        mm.insert("mean_luma".into(), JsonValue::Number(metrics.mean_luma));
        mm.insert("p05_luma".into(), JsonValue::Number(metrics.p05_luma));
        mm.insert("p95_luma".into(), JsonValue::Number(metrics.p95_luma));
        mm.insert("oklab_chroma_mean".into(), JsonValue::Number(metrics.oklab_chroma_mean));
        mm.insert("oklab_chroma_p90".into(), JsonValue::Number(metrics.oklab_chroma_p90));
        mm.insert("oklab_chroma_max".into(), JsonValue::Number(metrics.oklab_chroma_max));
        mm.insert("shannon_entropy_bits".into(), JsonValue::Number(metrics.shannon_entropy_bits));
        mm.insert("ap_r14_chroma_pass".into(), JsonValue::Bool(metrics.oklab_chroma_p90 <= 0.15));
        root.insert("metrics".into(), JsonValue::Object(mm));

        if let Some(parent) = tpath.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Err(e) = fs::write(&tpath, format!("{}\n", JsonValue::Object(root).to_json_pretty())) {
            eprintln!("Failed writing telemetry JSON: {}", e);
            std::process::exit(1);
        }
    }

    println!(
        "[nodegraph] OK: {} ({}x{}) | {} nodes | eval={:.1}ms total={:.1}ms | chroma_p90={:.4} | entropy={:.2}b | sha256={}..",
        graph.name,
        out_img.width,
        out_img.height,
        timings.len(),
        eval_ms,
        total_ms,
        metrics.oklab_chroma_p90,
        metrics.shannon_entropy_bits,
        &eff_sha[..12]
    );
}
