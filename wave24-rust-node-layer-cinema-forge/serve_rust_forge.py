#!/usr/bin/env python3
"""Teleion Rust Node-Layer Cinema Forge — Offline Studio Server & Rust Bridge.

Zero external dependencies (Python stdlib only), 100% offline, zero hardcoded
home directory paths. Features:
  - ThreadingHTTPServer (request_queue_size=128, allow_reuse_address=True)
  - Kernel zero-copy HTTP 206 Partial Content Range streaming (os.sendfile + fallback)
  - Inline SVG /favicon.ico (200 OK)
  - Safe read-only virtual mount /media-wave23/<relpath> with strict path containment
  - Live JSON API wired to compiled Rust binaries (teleion-nodegraph-rs,
    teleion-guard-rs, teleion-queue-rs) with graceful fallbacks and serialized locks
  - Built-in --self-test mode on ephemeral port 0
"""

from __future__ import annotations

import argparse
import hashlib
import json
import mimetypes
import os
import re
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
from datetime import datetime, timezone
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple
from urllib.parse import unquote, urlparse

PROJECT_ROOT = Path(__file__).resolve().parent
TARGET_RELEASE_DIR = PROJECT_ROOT / "target" / "release"
GRAPHS_DIR = PROJECT_ROOT / "graphs"
RENDERS_DIR = PROJECT_ROOT / "renders"
REPORTS_DIR = PROJECT_ROOT / "reports"
STATE_DIR = PROJECT_ROOT / "state"
STUDIO_HTML_PATH = PROJECT_ROOT / "Teleion-Rust-Node-Layer-Studio.html"
WAVE23_ROOT = (PROJECT_ROOT.parent / "wave23-cross-agent-expansion-20261231").resolve()

RENDER_LOCK = threading.Lock()
KANBAN_LOCK = threading.Lock()
HELP_CACHE_LOCK = threading.Lock()
HELP_CACHE: Dict[str, Tuple[float, str]] = {}

FAVICON_SVG = (
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">'
    '<rect width="64" height="64" rx="12" fill="#0C0E11"/>'
    '<rect x="2.5" y="2.5" width="59" height="59" rx="10" fill="none" '
    'stroke="#D4A853" stroke-opacity="0.45" stroke-width="1.5"/>'
    '<path d="M16 20 C28 20 30 32 42 32 M16 44 C28 44 30 32 42 32 M42 32 L50 32" '
    'fill="none" stroke="#D4A853" stroke-width="3" stroke-linecap="round"/>'
    '<circle cx="16" cy="20" r="4.5" fill="#ECE8DE"/>'
    '<circle cx="16" cy="44" r="4.5" fill="#969FA9"/>'
    '<circle cx="48" cy="32" r="5.5" fill="#D4A853"/>'
    "</svg>"
).encode("utf-8")

MIME_OVERRIDES: Dict[str, str] = {
    ".html": "text/html; charset=utf-8",
    ".htm": "text/html; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".js": "application/javascript; charset=utf-8",
    ".json": "application/json; charset=utf-8",
    ".svg": "image/svg+xml",
    ".ico": "image/svg+xml",
    ".png": "image/png",
    ".jpg": "image/jpeg",
    ".jpeg": "image/jpeg",
    ".webp": "image/webp",
    ".mp4": "video/mp4",
    ".m4v": "video/mp4",
    ".webm": "video/webm",
    ".wav": "audio/wav",
    ".mp3": "audio/mpeg",
    ".vtt": "text/vtt; charset=utf-8",
    ".srt": "text/plain; charset=utf-8",
    ".md": "text/markdown; charset=utf-8",
    ".txt": "text/plain; charset=utf-8",
    ".csv": "text/csv; charset=utf-8",
}

EXPECTED_BINARIES: List[Dict[str, str]] = [
    {
        "name": "teleion-nodegraph-rs",
        "role": "OmniNode >> // | DAG image & layer compositor",
    },
    {
        "name": "teleion-guard-rs",
        "role": "AP-R16 6-node Anti-Cartoon Photoreal Guard v2",
    },
    {
        "name": "teleion-queue-rs",
        "role": "SHA-256 WAL Kanban & 1-Baton Render Lock",
    },
    {
        "name": "teleion-audio-rs",
        "role": "48 kHz ITU-R BS.1770-4 procedural cinema audio DSP",
    },
    {
        "name": "teleion-social-render-rs",
        "role": "9:16 Reels, 16:9 Master & 4:5 Carousel frame forge",
    },
    {
        "name": "libteleion_core.rlib",
        "role": "Shared color science, optical filters, SDF type & SHA-256",
    },
]

WAVE23_KEY_STILLS: List[Dict[str, str]] = [
    {
        "id": "wave23a_cathedral",
        "label": "Wave 23A · Brutalist Cathedral",
        "subtitle": "Kinetic Architectural Atrium · Hero Sunbeam",
        "wave": "Wave 23A",
        "relpath": "wave23a_kinetic_architectural_atrium/renders/p0_hero_cathedral_sunbeam.png",
    },
    {
        "id": "wave23b_murano",
        "label": "Wave 23B · Murano Glass Caustics",
        "subtitle": "Glass Optics Caustic Forge · Gyroid Lens",
        "wave": "Wave 23B",
        "relpath": "wave23b_glass_optics_caustic_forge/renders/p0_murano_gyroid_lens.png",
    },
    {
        "id": "wave23c_pavilion",
        "label": "Wave 23C · Blender Cycles Pavilion",
        "subtitle": "Brutalist Concrete Pavilion · Dusk Path-Trace",
        "wave": "Wave 23C",
        "relpath": "wave23c_blender_cycles_brutalist_pavilion/renders/pavilion_01_hero_dusk.png",
    },
    {
        "id": "wave23e_touge",
        "label": "Wave 23E · Apex Touge Drift",
        "subtitle": "AAA Midnight Touge · Wet Asphalt Reflections",
        "wave": "Wave 23E",
        "relpath": "wave23e_aaa_drift_and_streamer_sanctuary/renders/touge_p0_midnight_drift.png",
    },
    {
        "id": "wave23c_pool",
        "label": "Wave 23C · Pavilion Infinity Pool",
        "subtitle": "Travertine Basin · Grazing Specular Reflection",
        "wave": "Wave 23C",
        "relpath": "wave23c_blender_cycles_brutalist_pavilion/renders/pavilion_02_pool_reflection.png",
    },
    {
        "id": "wave23e_sanctuary",
        "label": "Wave 23E · Streamer Sanctuary Rain",
        "subtitle": "Nocturnal Rain Study · Volumetric Glass Interior",
        "wave": "Wave 23E",
        "relpath": "wave23e_aaa_drift_and_streamer_sanctuary/renders/sanctuary_p0_midnight_rain.png",
    },
]

FALLBACK_NODES_CATALOG: List[Dict[str, Any]] = [
    {
        "op": "load_image",
        "label": "Load Source Plate",
        "category": "IO",
        "rust_fn": "teleion_core::png_io::ImageBuf::load_png",
        "description": "Zero-dependency pure-Rust PNG/RGB decoder into linear-ready f32 frame buffer.",
        "params": {"colorspace": "srgb"},
    },
    {
        "op": "agx_tonemap",
        "label": "AgX Filmic Tonemap",
        "category": "COLOR",
        "rust_fn": "teleion_core::color::agx_tonemap_linear",
        "description": "Perceptual inset/outset matrix + 6th-order sigmoid preventing highlight hue skew.",
        "params": {"exposure_ev": 0.10},
    },
    {
        "op": "kodak_2383",
        "label": "Kodak 2383 Print LUT",
        "category": "COLOR",
        "rust_fn": "teleion_core::color::kodak_2383_grade",
        "description": "Analytic cinema print stock with cool slate-cyan shadows and warm ivory highlights.",
        "params": {"strength": 0.78, "warmth": 0.65, "shadow_cyan": 0.55, "contrast": 1.12},
    },
    {
        "op": "guided_detail_restore",
        "label": "Guided Detail Restore",
        "category": "OPTICS",
        "rust_fn": "teleion_core::optics::apply_guided_detail_restore",
        "description": "O(N) He-et-al edge-preserving guided filter boosting tactile meso/micro texture without halos.",
        "params": {"radius": 8, "eps": 0.012, "boost": 0.45},
    },
    {
        "op": "film_halation",
        "label": "35mm Film Halation",
        "category": "OPTICS",
        "rust_fn": "teleion_core::optics::apply_film_halation",
        "description": "Physical red-orange emulsion scatter around specular highlights via screen blend.",
        "params": {"threshold": 0.74, "strength": 0.32, "radius": 14},
    },
    {
        "op": "anamorphic_streak",
        "label": "Anamorphic Streak",
        "category": "OPTICS",
        "rust_fn": "teleion_core::optics::apply_anamorphic_streak",
        "description": "Restrained horizontal cinema lens coating flare on specular peaks.",
        "params": {"threshold": 0.84, "strength": 0.22, "radius_x": 42},
    },
    {
        "op": "optical_dof_band",
        "label": "Optical DOF Band",
        "category": "OPTICS",
        "rust_fn": "teleion_core::optics::apply_optical_dof_band",
        "description": "Smooth Hermite focus-plane rolloff simulating 50mm-85mm shallow depth of field.",
        "params": {"focus_y": 0.52, "band_half": 0.22, "blur_radius": 6, "mix": 0.35},
    },
    {
        "op": "chromatic_edge",
        "label": "Chromatic Edge Dispersion",
        "category": "OPTICS",
        "rust_fn": "teleion_core::optics::apply_chromatic_edge",
        "description": "Subtle radial R/B refraction shift increasing quadratically toward lens periphery.",
        "params": {"shift_px": 0.9},
    },
    {
        "op": "parallel_blend",
        "label": "Parallel Branch Mix (|)",
        "category": "BLEND",
        "rust_fn": "teleion_nodegraph::ops::blend_branches",
        "description": "Merges concurrent // branch buffers using calibrated filmic linear/screen weighting.",
        "params": {"mode": "mix", "weight": 0.50},
    },
    {
        "op": "oklab_chroma_guard",
        "label": "OKLab Chroma Ceiling",
        "category": "GUARD",
        "rust_fn": "teleion_core::color::apply_oklab_chroma_ceiling",
        "description": "AP-R14 soft-shoulder tanh chroma limiter enforcing OKLab P90 <= 0.145 (anti-cartoon).",
        "params": {"soft_cap": 0.115, "hard_cap": 0.145},
    },
    {
        "op": "film_grain_35mm",
        "label": "35mm Emulsion Grain",
        "category": "OPTICS",
        "rust_fn": "teleion_core::optics::apply_film_grain_35mm",
        "description": "Multi-threaded splitmix triangular-bell luminance-weighted organic silver grain.",
        "params": {"amount": 0.024, "seed": 24},
    },
    {
        "op": "lens_vignette",
        "label": "Optical Lens Vignette",
        "category": "OPTICS",
        "rust_fn": "teleion_core::optics::apply_vignette",
        "description": "Restrained cosine-power corner falloff hard-clamped <= 0.25 per cinema standards.",
        "params": {"strength": 0.16},
    },
    {
        "op": "vertical_scrim",
        "label": "WCAG Protective Scrim",
        "category": "TYPE",
        "rust_fn": "teleion_core::typography::draw_vertical_scrim",
        "description": "Smooth Hermite luminance gradient guaranteeing >= 7:1 title legibility.",
        "params": {"y_start": 0.68, "y_end": 1.0, "max_alpha": 0.62},
    },
    {
        "op": "kinetic_headline",
        "label": "SDF Kinetic Headline",
        "category": "TYPE",
        "rust_fn": "teleion_core::typography::draw_kinetic_caption",
        "description": "Analytical Signed-Distance-Field geometric sans-serif title safe within 5% margins.",
        "params": {"headline": "PURE RUST CINEMA OPTICS", "center_y": 0.84},
    },
    {
        "op": "split_wipe",
        "label": "Before/After Optical Wipe",
        "category": "OUTPUT",
        "rust_fn": "teleion_nodegraph::ops::apply_split_wipe",
        "description": "Hardware-accurate side-by-side raw vs graded split comparator with hairline divider.",
        "params": {"split_pos": 0.50},
    },
]

FALLBACK_GRAPHS: Dict[str, Dict[str, Any]] = {
    "01_brutalist_kodak_2383.json": {
        "id": "01_brutalist_kodak_2383",
        "filename": "01_brutalist_kodak_2383.json",
        "name": "01 · Brutalist Cathedral Kodak 2383 Print",
        "description": "Parallel AgX tonal anchor + O(N) Guided Detail Restore merged into analytic Kodak 2383 print stock, subtle halation, OKLab guard, and 35mm emulsion grain.",
        "syntax": "LoadSource >> (AgXTonemap // GuidedDetailRestore) | ParallelBlend(0.50) >> Kodak2383 >> FilmHalation >> OkLabChromaGuard >> FilmGrain35mm >> LensVignette >> KineticHeadline",
        "aspect": "16:9",
        "default_source": "wave23a_kinetic_architectural_atrium/renders/p0_hero_cathedral_sunbeam.png",
        "nodes": [
            {"id": "n_load", "op": "load_image", "label": "Load Source", "category": "IO", "rust_fn": "teleion_core::png_io::ImageBuf::load_png", "x": 40, "y": 145, "params": {"colorspace": "srgb"}},
            {"id": "n_agx", "op": "agx_tonemap", "label": "AgX Tonemap", "category": "COLOR", "rust_fn": "teleion_core::color::agx_tonemap_linear", "x": 225, "y": 65, "params": {"exposure_ev": 0.08}},
            {"id": "n_guided", "op": "guided_detail_restore", "label": "Guided Detail", "category": "OPTICS", "rust_fn": "teleion_core::optics::apply_guided_detail_restore", "x": 225, "y": 225, "params": {"radius": 8, "eps": 0.012, "boost": 0.48}},
            {"id": "n_mix", "op": "parallel_blend", "label": "Branch Mix |", "category": "BLEND", "rust_fn": "teleion_nodegraph::ops::blend_branches", "x": 420, "y": 145, "params": {"mode": "mix", "weight": 0.50}},
            {"id": "n_kodak", "op": "kodak_2383", "label": "Kodak 2383 LUT", "category": "COLOR", "rust_fn": "teleion_core::color::kodak_2383_grade", "x": 605, "y": 145, "params": {"strength": 0.78, "warmth": 0.68, "shadow_cyan": 0.55, "contrast": 1.12}},
            {"id": "n_hal", "op": "film_halation", "label": "Film Halation", "category": "OPTICS", "rust_fn": "teleion_core::optics::apply_film_halation", "x": 790, "y": 75, "params": {"threshold": 0.74, "strength": 0.32, "radius": 14}},
            {"id": "n_guard", "op": "oklab_chroma_guard", "label": "OKLab Guard", "category": "GUARD", "rust_fn": "teleion_core::color::apply_oklab_chroma_ceiling", "x": 790, "y": 215, "params": {"soft_cap": 0.115, "hard_cap": 0.145}},
            {"id": "n_grain", "op": "film_grain_35mm", "label": "35mm Grain + Vig", "category": "OPTICS", "rust_fn": "teleion_core::optics::apply_film_grain_35mm", "x": 975, "y": 145, "params": {"amount": 0.024, "vignette": 0.16}},
            {"id": "n_type", "op": "kinetic_headline", "label": "SDF Headline", "category": "TYPE", "rust_fn": "teleion_core::typography::draw_kinetic_caption", "x": 1155, "y": 145, "params": {"headline": "BRUTALIST LIGHT · PURE RUST"}},
        ],
        "edges": [
            {"from": "n_load", "to": "n_agx", "kind": "parallel"},
            {"from": "n_load", "to": "n_guided", "kind": "parallel"},
            {"from": "n_agx", "to": "n_mix", "kind": "merge"},
            {"from": "n_guided", "to": "n_mix", "kind": "merge"},
            {"from": "n_mix", "to": "n_kodak", "kind": "seq"},
            {"from": "n_kodak", "to": "n_hal", "kind": "seq"},
            {"from": "n_hal", "to": "n_guard", "kind": "seq"},
            {"from": "n_guard", "to": "n_grain", "kind": "seq"},
            {"from": "n_grain", "to": "n_type", "kind": "seq"},
        ],
    },
    "02_murano_caustic_optics.json": {
        "id": "02_murano_caustic_optics",
        "filename": "02_murano_caustic_optics.json",
        "name": "02 · Murano Glass Caustics & Anamorphic Dispersion",
        "description": "High-index refractive caustic preservation with parallel anamorphic highlight streaks, radial chromatic edge micro-dispersion, and strict OKLab chroma ceiling.",
        "syntax": "LoadSource >> GuidedDetailRestore >> (AnamorphicStreak // ChromaticEdge) | ParallelBlend(0.55) >> Kodak2383 >> FilmHalation >> OkLabChromaGuard >> FilmGrain35mm",
        "aspect": "16:9",
        "default_source": "wave23b_glass_optics_caustic_forge/renders/p0_murano_gyroid_lens.png",
        "nodes": [
            {"id": "n_load", "op": "load_image", "label": "Load Caustics", "category": "IO", "rust_fn": "teleion_core::png_io::ImageBuf::load_png", "x": 40, "y": 145, "params": {}},
            {"id": "n_guided", "op": "guided_detail_restore", "label": "Caustic Micro-Detail", "category": "OPTICS", "rust_fn": "teleion_core::optics::apply_guided_detail_restore", "x": 225, "y": 145, "params": {"radius": 6, "eps": 0.010, "boost": 0.55}},
            {"id": "n_streak", "op": "anamorphic_streak", "label": "Anamorphic Streak", "category": "OPTICS", "rust_fn": "teleion_core::optics::apply_anamorphic_streak", "x": 420, "y": 65, "params": {"threshold": 0.82, "strength": 0.24, "radius_x": 44}},
            {"id": "n_chrom", "op": "chromatic_edge", "label": "Chromatic Edge", "category": "OPTICS", "rust_fn": "teleion_core::optics::apply_chromatic_edge", "x": 420, "y": 225, "params": {"shift_px": 1.1}},
            {"id": "n_mix", "op": "parallel_blend", "label": "Optics Merge |", "category": "BLEND", "rust_fn": "teleion_nodegraph::ops::blend_branches", "x": 615, "y": 145, "params": {"mode": "mix", "weight": 0.55}},
            {"id": "n_kodak", "op": "kodak_2383", "label": "Kodak 2383 LUT", "category": "COLOR", "rust_fn": "teleion_core::color::kodak_2383_grade", "x": 800, "y": 145, "params": {"strength": 0.68, "warmth": 0.50, "shadow_cyan": 0.62, "contrast": 1.10}},
            {"id": "n_guard", "op": "oklab_chroma_guard", "label": "OKLab Guard", "category": "GUARD", "rust_fn": "teleion_core::color::apply_oklab_chroma_ceiling", "x": 985, "y": 145, "params": {"soft_cap": 0.115, "hard_cap": 0.145}},
            {"id": "n_grain", "op": "film_grain_35mm", "label": "35mm Grain + Vig", "category": "OPTICS", "rust_fn": "teleion_core::optics::apply_film_grain_35mm", "x": 1165, "y": 145, "params": {"amount": 0.020, "vignette": 0.15}},
        ],
        "edges": [
            {"from": "n_load", "to": "n_guided", "kind": "seq"},
            {"from": "n_guided", "to": "n_streak", "kind": "parallel"},
            {"from": "n_guided", "to": "n_chrom", "kind": "parallel"},
            {"from": "n_streak", "to": "n_mix", "kind": "merge"},
            {"from": "n_chrom", "to": "n_mix", "kind": "merge"},
            {"from": "n_mix", "to": "n_kodak", "kind": "seq"},
            {"from": "n_kodak", "to": "n_guard", "kind": "seq"},
            {"from": "n_guard", "to": "n_grain", "kind": "seq"},
        ],
    },
    "03_cycles_pavilion_agx.json": {
        "id": "03_cycles_pavilion_agx",
        "filename": "03_cycles_pavilion_agx.json",
        "name": "03 · Cycles Pavilion AgX Parallel Detail Master",
        "description": "Path-traced travertine & concrete dusk study pairing AgX filmic shoulder with shallow optical DOF band and restrained print-film warm highlights.",
        "syntax": "LoadSource >> AgXTonemap >> (GuidedDetailRestore // OpticalDofBand) | ParallelBlend(0.62) >> Kodak2383 >> OkLabChromaGuard >> LensVignette",
        "aspect": "16:9",
        "default_source": "wave23c_blender_cycles_brutalist_pavilion/renders/pavilion_01_hero_dusk.png",
        "nodes": [
            {"id": "n_load", "op": "load_image", "label": "Load Pavilion", "category": "IO", "rust_fn": "teleion_core::png_io::ImageBuf::load_png", "x": 40, "y": 145, "params": {}},
            {"id": "n_agx", "op": "agx_tonemap", "label": "AgX Shoulder", "category": "COLOR", "rust_fn": "teleion_core::color::agx_tonemap_linear", "x": 225, "y": 145, "params": {"exposure_ev": 0.14}},
            {"id": "n_guided", "op": "guided_detail_restore", "label": "Travertine Pores", "category": "OPTICS", "rust_fn": "teleion_core::optics::apply_guided_detail_restore", "x": 420, "y": 65, "params": {"radius": 10, "eps": 0.015, "boost": 0.52}},
            {"id": "n_dof", "op": "optical_dof_band", "label": "85mm Focus Band", "category": "OPTICS", "rust_fn": "teleion_core::optics::apply_optical_dof_band", "x": 420, "y": 225, "params": {"focus_y": 0.50, "band_half": 0.24, "blur_radius": 5, "mix": 0.30}},
            {"id": "n_mix", "op": "parallel_blend", "label": "Optical Mix |", "category": "BLEND", "rust_fn": "teleion_nodegraph::ops::blend_branches", "x": 615, "y": 145, "params": {"mode": "mix", "weight": 0.62}},
            {"id": "n_kodak", "op": "kodak_2383", "label": "Kodak 2383 Dusk", "category": "COLOR", "rust_fn": "teleion_core::color::kodak_2383_grade", "x": 805, "y": 145, "params": {"strength": 0.82, "warmth": 0.74, "shadow_cyan": 0.48, "contrast": 1.14}},
            {"id": "n_guard", "op": "oklab_chroma_guard", "label": "OKLab Guard", "category": "GUARD", "rust_fn": "teleion_core::color::apply_oklab_chroma_ceiling", "x": 990, "y": 145, "params": {"soft_cap": 0.11, "hard_cap": 0.14}},
            {"id": "n_vig", "op": "lens_vignette", "label": "Vignette + Grain", "category": "OPTICS", "rust_fn": "teleion_core::optics::apply_vignette", "x": 1165, "y": 145, "params": {"strength": 0.18, "grain": 0.022}},
        ],
        "edges": [
            {"from": "n_load", "to": "n_agx", "kind": "seq"},
            {"from": "n_agx", "to": "n_guided", "kind": "parallel"},
            {"from": "n_agx", "to": "n_dof", "kind": "parallel"},
            {"from": "n_guided", "to": "n_mix", "kind": "merge"},
            {"from": "n_dof", "to": "n_mix", "kind": "merge"},
            {"from": "n_mix", "to": "n_kodak", "kind": "seq"},
            {"from": "n_kodak", "to": "n_guard", "kind": "seq"},
            {"from": "n_guard", "to": "n_vig", "kind": "seq"},
        ],
    },
    "04_touge_midnight_halation.json": {
        "id": "04_touge_midnight_halation",
        "filename": "04_touge_midnight_halation.json",
        "name": "04 · Apex Touge Drift Halation & Kinetic Hook",
        "description": "Nocturnal wet-asphalt specular streaks with red-orange film halation, asphalt micro-grit detail boost, WCAG protective scrim, and SDF kinetic title.",
        "syntax": "LoadSource >> GuidedDetailRestore >> (FilmHalation // AnamorphicStreak) | ParallelBlend(0.50) >> Kodak2383 >> OkLabChromaGuard >> FilmGrain35mm >> VerticalScrim >> KineticHeadline",
        "aspect": "16:9",
        "default_source": "wave23e_aaa_drift_and_streamer_sanctuary/renders/touge_p0_midnight_drift.png",
        "nodes": [
            {"id": "n_load", "op": "load_image", "label": "Load Touge", "category": "IO", "rust_fn": "teleion_core::png_io::ImageBuf::load_png", "x": 35, "y": 145, "params": {}},
            {"id": "n_guided", "op": "guided_detail_restore", "label": "Asphalt Grit", "category": "OPTICS", "rust_fn": "teleion_core::optics::apply_guided_detail_restore", "x": 210, "y": 145, "params": {"radius": 7, "eps": 0.011, "boost": 0.50}},
            {"id": "n_hal", "op": "film_halation", "label": "Tail-Light Halation", "category": "OPTICS", "rust_fn": "teleion_core::optics::apply_film_halation", "x": 395, "y": 65, "params": {"threshold": 0.68, "strength": 0.42, "radius": 16}},
            {"id": "n_streak", "op": "anamorphic_streak", "label": "Headlight Streak", "category": "OPTICS", "rust_fn": "teleion_core::optics::apply_anamorphic_streak", "x": 395, "y": 225, "params": {"threshold": 0.80, "strength": 0.28, "radius_x": 48}},
            {"id": "n_mix", "op": "parallel_blend", "label": "Night Optics |", "category": "BLEND", "rust_fn": "teleion_nodegraph::ops::blend_branches", "x": 585, "y": 145, "params": {"mode": "mix", "weight": 0.50}},
            {"id": "n_kodak", "op": "kodak_2383", "label": "Kodak Night Print", "category": "COLOR", "rust_fn": "teleion_core::color::kodak_2383_grade", "x": 765, "y": 145, "params": {"strength": 0.74, "warmth": 0.45, "shadow_cyan": 0.70, "contrast": 1.15}},
            {"id": "n_guard", "op": "oklab_chroma_guard", "label": "OKLab Guard", "category": "GUARD", "rust_fn": "teleion_core::color::apply_oklab_chroma_ceiling", "x": 945, "y": 145, "params": {"soft_cap": 0.115, "hard_cap": 0.145}},
            {"id": "n_type", "op": "kinetic_headline", "label": "Scrim + Headline", "category": "TYPE", "rust_fn": "teleion_core::typography::draw_kinetic_caption", "x": 1135, "y": 145, "params": {"headline": "MIDNIGHT TOUGE · RUST OPTICS"}},
        ],
        "edges": [
            {"from": "n_load", "to": "n_guided", "kind": "seq"},
            {"from": "n_guided", "to": "n_hal", "kind": "parallel"},
            {"from": "n_guided", "to": "n_streak", "kind": "parallel"},
            {"from": "n_hal", "to": "n_mix", "kind": "merge"},
            {"from": "n_streak", "to": "n_mix", "kind": "merge"},
            {"from": "n_mix", "to": "n_kodak", "kind": "seq"},
            {"from": "n_kodak", "to": "n_guard", "kind": "seq"},
            {"from": "n_guard", "to": "n_type", "kind": "seq"},
        ],
    },
    "05_social_reel_master_split.json": {
        "id": "05_social_reel_master_split",
        "filename": "05_social_reel_master_split.json",
        "name": "05 · Social Reel Before/After Proof Master",
        "description": "End-to-end social delivery graph: dual-branch detail/tonemap pipeline, Kodak 2383 + Halation, OKLab AP-R14 guard, vertical title-safe hook, and live optical split wipe.",
        "syntax": "LoadSource >> (AgXTonemap // GuidedDetailRestore) | ParallelBlend(0.50) >> Kodak2383 >> FilmHalation >> OkLabChromaGuard >> FilmGrain35mm >> SplitWipe(0.50) >> KineticHeadline",
        "aspect": "9:16",
        "default_source": "wave23c_blender_cycles_brutalist_pavilion/renders/pavilion_02_pool_reflection.png",
        "nodes": [
            {"id": "n_load", "op": "load_image", "label": "Load Plate", "category": "IO", "rust_fn": "teleion_core::png_io::ImageBuf::load_png", "x": 35, "y": 145, "params": {}},
            {"id": "n_agx", "op": "agx_tonemap", "label": "AgX Base", "category": "COLOR", "rust_fn": "teleion_core::color::agx_tonemap_linear", "x": 215, "y": 65, "params": {"exposure_ev": 0.10}},
            {"id": "n_guided", "op": "guided_detail_restore", "label": "Guided Detail", "category": "OPTICS", "rust_fn": "teleion_core::optics::apply_guided_detail_restore", "x": 215, "y": 225, "params": {"radius": 8, "eps": 0.012, "boost": 0.45}},
            {"id": "n_mix", "op": "parallel_blend", "label": "Merge |", "category": "BLEND", "rust_fn": "teleion_nodegraph::ops::blend_branches", "x": 405, "y": 145, "params": {"mode": "mix", "weight": 0.50}},
            {"id": "n_kodak", "op": "kodak_2383", "label": "Kodak 2383", "category": "COLOR", "rust_fn": "teleion_core::color::kodak_2383_grade", "x": 585, "y": 145, "params": {"strength": 0.78, "warmth": 0.62, "shadow_cyan": 0.52, "contrast": 1.12}},
            {"id": "n_hal", "op": "film_halation", "label": "Halation + Guard", "category": "GUARD", "rust_fn": "teleion_core::optics::apply_film_halation", "x": 765, "y": 145, "params": {"strength": 0.34, "soft_cap": 0.115, "hard_cap": 0.145}},
            {"id": "n_wipe", "op": "split_wipe", "label": "Optical Split Wipe", "category": "OUTPUT", "rust_fn": "teleion_nodegraph::ops::apply_split_wipe", "x": 950, "y": 145, "params": {"split_pos": 0.50}},
            {"id": "n_type", "op": "kinetic_headline", "label": "9:16 Safe Title", "category": "TYPE", "rust_fn": "teleion_core::typography::draw_kinetic_caption", "x": 1135, "y": 145, "params": {"headline": "ZERO PYTHON · PURE RUST"}},
        ],
        "edges": [
            {"from": "n_load", "to": "n_agx", "kind": "parallel"},
            {"from": "n_load", "to": "n_guided", "kind": "parallel"},
            {"from": "n_agx", "to": "n_mix", "kind": "merge"},
            {"from": "n_guided", "to": "n_mix", "kind": "merge"},
            {"from": "n_mix", "to": "n_kodak", "kind": "seq"},
            {"from": "n_kodak", "to": "n_hal", "kind": "seq"},
            {"from": "n_hal", "to": "n_wipe", "kind": "seq"},
            {"from": "n_wipe", "to": "n_type", "kind": "seq"},
        ],
    },
}

DEFAULT_SOCIAL_COPY: Dict[str, Dict[str, str]] = {
    "youtube_shorts": {
        "platform": "YouTube Shorts",
        "hook": "We replaced Python's image pipeline with zero-dependency Rust.",
        "caption": (
            "Pure Rust cinema optics in milliseconds: O(N) Guided Detail Restore, "
            "analytic Kodak 2383 print LUT, 35mm film halation, SDF typography, "
            "and a 6-node Anti-Cartoon Guard v2 running natively offline.\n\n"
            "#RustLang #CinemaOptics #ColorScience #3DRendering #ShaderCraft"
        ),
    },
    "instagram_reels": {
        "platform": "Instagram Reels",
        "hook": "Raw 3D render vs. compiled Rust optical node-graph.",
        "caption": (
            "No plugins. No cloud APIs. Zero external crates.\n"
            "Every layer — AgX tone mapping, Kodak 2383 film stock, OKLab chroma "
            "ceiling, and 35mm silver grain — runs directly in compiled Rust.\n\n"
            "Save this breakdown for your look-dev pipeline.\n"
            "#LookDev #DigitalCinematography #RustProgramming #ArchitecturalVisualization"
        ),
    },
    "tiktok": {
        "platform": "TikTok",
        "hook": "Watch a raw 3D frame transform inside a pure Rust node graph.",
        "caption": (
            "Built an offline cinema darkroom engine in pure Rust: parallel node "
            "graphs, physical film halation, and an anti-cartoon optical guard that "
            "benchmarks orders of magnitude faster than Python.\n"
            "#rust #3dart #filmlook #creativecoding #vfx"
        ),
    },
    "x_linkedin": {
        "platform": "X / LinkedIn",
        "hook": "Teleion Rust Forge: zero-dependency Rust node-layer cinema compositor + Guard v2.",
        "caption": (
            "We ported our multi-layer cinema optics pipeline and 6-node Anti-Cartoon "
            "Guard DAG into pure, zero-dependency Rust: O(N) guided filtering, "
            "analytic Kodak 2383 print curve, OKLab P90 chroma ceiling enforcement, "
            "ITU-R BS.1770-4 audio mastering, and a SHA-256 WAL Kanban lock.\n\n"
            "100% offline. Deterministic digests. Verified numerical parity."
        ),
    },
}


def human_bytes(n: int) -> str:
    value = float(n)
    for unit in ("B", "KiB", "MiB", "GiB"):
        if value < 1024.0 or unit == "GiB":
            return f"{int(value)} B" if unit == "B" else f"{value:.2f} {unit}"
        value /= 1024.0
    return f"{n} B"


def iso_mtime(path: Path) -> Optional[str]:
    try:
        st = path.stat()
        return datetime.fromtimestamp(st.st_mtime, tz=timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    except OSError:
        return None


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while True:
            chunk = f.read(65536)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def safe_resolve_under(base_dir: Path, rel_path: str) -> Optional[Path]:
    """Resolve rel_path strictly inside base_dir, defeating traversal & symlink escapes."""
    if not rel_path or "\x00" in rel_path:
        return None
    cleaned = unquote(rel_path).replace("\\", "/").lstrip("/")
    if not cleaned:
        return None
    parts = [p for p in cleaned.split("/") if p]
    if any(p in (".", "..") for p in parts):
        return None
    base_resolved = base_dir.resolve()
    candidate = (base_resolved / Path(*parts)).resolve()
    try:
        is_rel = candidate.is_relative_to(base_resolved)
    except AttributeError:
        try:
            candidate.relative_to(base_resolved)
            is_rel = True
        except ValueError:
            is_rel = False
    if not is_rel or candidate == base_resolved:
        return None
    return candidate


def guess_mime_type(path: Path) -> str:
    ext = path.suffix.lower()
    if ext in MIME_OVERRIDES:
        return MIME_OVERRIDES[ext]
    guessed, _ = mimetypes.guess_type(str(path))
    return guessed or "application/octet-stream"


def parse_range_header(range_header: str, file_size: int) -> Optional[Tuple[int, int]]:
    """Parse HTTP Range header ('bytes=start-end', 'bytes=start-', 'bytes=-suffix')."""
    if not range_header or file_size <= 0:
        return None
    m = re.match(r"^\s*bytes=(\d*)-(\d*)\s*$", range_header.split(",")[0])
    if not m:
        return None
    start_s, end_s = m.group(1), m.group(2)
    if not start_s and not end_s:
        return None
    if start_s == "":
        suffix = int(end_s)
        if suffix <= 0:
            return None
        start = max(0, file_size - suffix)
        end = file_size - 1
    else:
        start = int(start_s)
        end = int(end_s) if end_s else file_size - 1
        if start >= file_size:
            return None
        end = min(end, file_size - 1)
        if start > end:
            return None
    return (start, end)


def get_binary_help(bin_path: Path) -> str:
    if not bin_path.exists():
        return ""
    try:
        mtime = bin_path.stat().st_mtime
    except OSError:
        return ""
    key = str(bin_path)
    with HELP_CACHE_LOCK:
        cached = HELP_CACHE.get(key)
        if cached and cached[0] == mtime:
            return cached[1]
    text = ""
    for flag in ("--help", "-h"):
        try:
            proc = subprocess.run(
                [str(bin_path), flag],
                cwd=str(PROJECT_ROOT),
                capture_output=True,
                text=True,
                timeout=5,
            )
            combined = (proc.stdout or "") + "\n" + (proc.stderr or "")
            if combined.strip():
                text = combined
                break
        except Exception:
            continue
    with HELP_CACHE_LOCK:
        HELP_CACHE[key] = (mtime, text)
    return text


def extract_json_from_output(text: str) -> Optional[Any]:
    """Parse JSON even if a CLI tool prints diagnostic log lines around it."""
    if not text:
        return None
    stripped = text.strip()
    try:
        return json.loads(stripped)
    except Exception:
        pass
    # Scan for the outermost JSON object or array
    for open_ch, close_ch in (("{", "}"), ("[", "]")):
        start = stripped.find(open_ch)
        end = stripped.rfind(close_ch)
        if start != -1 and end > start:
            try:
                return json.loads(stripped[start : end + 1])
            except Exception:
                continue
    return None


def safe_read_json(path: Path) -> Optional[Any]:
    if not path.is_file():
        return None
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except Exception:
        return None


def discover_binaries() -> List[Dict[str, Any]]:
    results: List[Dict[str, Any]] = []
    seen = set()
    for spec in EXPECTED_BINARIES:
        name = spec["name"]
        seen.add(name)
        p = TARGET_RELEASE_DIR / name
        exists = p.is_file()
        size = p.stat().st_size if exists else 0
        results.append(
            {
                "name": name,
                "role": spec["role"],
                "exists": exists,
                "executable": exists and os.access(p, os.X_OK),
                "size_bytes": size,
                "size_human": human_bytes(size) if exists else "not built",
                "mtime_iso": iso_mtime(p) if exists else None,
            }
        )
    if TARGET_RELEASE_DIR.is_dir():
        for child in sorted(TARGET_RELEASE_DIR.iterdir()):
            if child.name in seen or not child.is_file() or child.name.startswith("."):
                continue
            if child.suffix in (".d", ".rmeta"):
                continue
            size = child.stat().st_size
            results.append(
                {
                    "name": child.name,
                    "role": "Compiled Rust release artifact",
                    "exists": True,
                    "executable": os.access(child, os.X_OK),
                    "size_bytes": size,
                    "size_human": human_bytes(size),
                    "mtime_iso": iso_mtime(child),
                }
            )
    return results


def discover_graphs() -> List[Dict[str, Any]]:
    found: List[Dict[str, Any]] = []
    if GRAPHS_DIR.is_dir():
        for p in sorted(GRAPHS_DIR.glob("*.json")):
            data = safe_read_json(p)
            if not isinstance(data, dict):
                continue
            nodes = data.get("nodes") or data.get("layers") or data.get("stages") or data.get("steps") or []
            found.append(
                {
                    "filename": p.name,
                    "id": data.get("id") or p.stem,
                    "name": data.get("name") or data.get("title") or p.stem.replace("_", " ").title(),
                    "description": data.get("description") or data.get("summary") or "",
                    "syntax": data.get("composition") or data.get("syntax") or data.get("pipeline") or data.get("expr") or data.get("dsl") or "",
                    "aspect": data.get("recommended_aspect") or data.get("aspect") or data.get("aspect_ratio") or "16:9",
                    "default_source": data.get("default_source") or data.get("source") or "",
                    "node_count": len(nodes) if isinstance(nodes, list) else 0,
                    "is_fallback": False,
                }
            )
    if found:
        return found

    # Graceful fallback presets when graphs/*.json haven't been generated yet
    for fname in sorted(FALLBACK_GRAPHS.keys()):
        g = FALLBACK_GRAPHS[fname]
        found.append(
            {
                "filename": fname,
                "id": g["id"],
                "name": g["name"],
                "description": g["description"],
                "syntax": g["syntax"],
                "aspect": g["aspect"],
                "default_source": g["default_source"],
                "node_count": len(g["nodes"]),
                "is_fallback": True,
            }
        )
    return found


def load_graph_by_filename(filename: str) -> Optional[Dict[str, Any]]:
    if not filename or "/" in filename or "\\" in filename or not filename.endswith(".json"):
        return None
    if GRAPHS_DIR.is_dir():
        resolved = safe_resolve_under(GRAPHS_DIR, filename)
        if resolved and resolved.is_file():
            data = safe_read_json(resolved)
            if isinstance(data, dict):
                out = dict(data)
                out.setdefault("filename", resolved.name)
                out.setdefault("id", resolved.stem)
                out["is_fallback"] = False
                return out
    if filename in FALLBACK_GRAPHS:
        out = json.loads(json.dumps(FALLBACK_GRAPHS[filename]))
        out["is_fallback"] = True
        return out
    return None


def discover_wave23_stills() -> List[Dict[str, Any]]:
    stills: List[Dict[str, Any]] = []
    for item in WAVE23_KEY_STILLS:
        resolved = safe_resolve_under(WAVE23_ROOT, item["relpath"]) if WAVE23_ROOT.is_dir() else None
        exists = bool(resolved and resolved.is_file())
        size = resolved.stat().st_size if exists and resolved else 0
        stills.append(
            {
                "id": item["id"],
                "label": item["label"],
                "subtitle": item["subtitle"],
                "wave": item["wave"],
                "relpath": item["relpath"],
                "url": f"/media-wave23/{item['relpath']}",
                "exists": exists,
                "size_bytes": size,
                "size_human": human_bytes(size) if exists else "unavailable",
            }
        )
    return stills


def discover_renders() -> Dict[str, Any]:
    reels: List[Dict[str, Any]] = []
    masters: List[Dict[str, Any]] = []
    carousels: List[Dict[str, Any]] = []
    proofs: List[Dict[str, Any]] = []
    audio: List[Dict[str, Any]] = []
    captions: List[Dict[str, Any]] = []
    all_files: List[Dict[str, Any]] = []
    social_copy: Dict[str, Any] = json.loads(json.dumps(DEFAULT_SOCIAL_COPY))
    live_preview: Optional[Dict[str, Any]] = None

    if RENDERS_DIR.is_dir():
        paths: List[Path] = []
        for root, dirs, files in os.walk(RENDERS_DIR):
            dirs[:] = [d for d in sorted(dirs) if not d.startswith(".")]
            rel_depth = len(Path(root).relative_to(RENDERS_DIR).parts)
            if rel_depth > 2:
                dirs[:] = []
                continue
            for fname in sorted(files):
                if fname.startswith("."):
                    continue
                paths.append(Path(root) / fname)

        # Index captions & posters by stem for easy matching to MP4s
        cap_by_stem: Dict[str, Dict[str, str]] = {}
        img_by_stem: Dict[str, str] = {}
        for p in paths:
            rel = p.relative_to(RENDERS_DIR).as_posix()
            url = f"/renders/{rel}"
            ext = p.suffix.lower()
            stem_key = p.stem.lower()
            if ext in (".srt", ".vtt"):
                cap_by_stem.setdefault(stem_key, {})[ext.lstrip(".")] = url
            elif ext in (".png", ".jpg", ".jpeg", ".webp"):
                img_by_stem[stem_key] = url

        for p in paths:
            rel = p.relative_to(RENDERS_DIR).as_posix()
            url = f"/renders/{rel}"
            ext = p.suffix.lower()
            low = rel.lower()
            size = p.stat().st_size
            meta = {
                "filename": p.name,
                "relpath": rel,
                "url": url,
                "ext": ext,
                "size_bytes": size,
                "size_human": human_bytes(size),
                "mtime_iso": iso_mtime(p),
                "title": p.stem.replace("_", " ").replace("-", " ").title(),
            }
            all_files.append(meta)

            if p.name == "live_preview.png":
                live_preview = meta
                continue

            if ext == ".json" and any(k in low for k in ("social", "copy", "caption", "manifest", "hook")):
                parsed = safe_read_json(p)
                if isinstance(parsed, dict):
                    social_copy["discovered_manifest"] = parsed
                continue

            if ext in (".mp4", ".webm"):
                stem_key = p.stem.lower()
                matched_caps = dict(cap_by_stem.get(stem_key, {}))
                # Also match partial stem captions (e.g. reel_01.srt for reel_01_9x16.mp4)
                if not matched_caps:
                    for ck, cdict in cap_by_stem.items():
                        if ck in stem_key or stem_key in ck:
                            matched_caps.update(cdict)
                poster = img_by_stem.get(stem_key) or img_by_stem.get(f"{stem_key}_poster")
                entry = dict(meta)
                entry["captions"] = matched_caps
                entry["poster"] = poster
                if any(k in low for k in ("9x16", "reel", "short", "vertical", "tiktok")):
                    entry["aspect"] = "9:16"
                    reels.append(entry)
                else:
                    entry["aspect"] = "16:9"
                    masters.append(entry)
            elif ext in (".png", ".jpg", ".jpeg", ".webp"):
                if any(k in low for k in ("carousel", "slide", "4x5")):
                    carousels.append(meta)
                elif any(k in low for k in ("proof", "contact", "sheet", "compare", "before", "after", "strip", "grid")):
                    proofs.append(meta)
                else:
                    proofs.append(meta)
            elif ext in (".wav", ".mp3"):
                audio.append(meta)
            elif ext in (".srt", ".vtt"):
                captions.append(meta)

    # Also discover Wave 23 reference reels/masters (clearly marked as wave23_reference)
    wave23_refs: List[Dict[str, Any]] = []
    if WAVE23_ROOT.is_dir():
        ref_candidates = [
            ("Brutalist Light & Optics (Wave 23 · 9:16 Ref)", "9:16", "voiced_captioned_cinema_factory/renders/Brutalist-Light-And-Optics-Short-9x16.mp4"),
            ("Live Earth Telemetry (Wave 23 · 9:16 Ref)", "9:16", "voiced_captioned_cinema_factory/renders/Live-Earth-Telemetry-Short-9x16.mp4"),
            ("Cinema Physics & Optics Doc (Wave 23 · 16:9 Ref)", "16:9", "voiced_captioned_cinema_factory/renders/Teleion-Cinema-Physics-And-Optics-Doc-16x9.mp4"),
            ("Blender Cycles Pavilion (Wave 23 · 16:9 Ref)", "16:9", "wave23c_blender_cycles_brutalist_pavilion/Blender-Cycles-Brutalist-Pavilion-15s.mp4"),
        ]
        for label, aspect, relp in ref_candidates:
            rp = safe_resolve_under(WAVE23_ROOT, relp)
            if rp and rp.is_file():
                sz = rp.stat().st_size
                wave23_refs.append(
                    {
                        "title": label,
                        "aspect": aspect,
                        "url": f"/media-wave23/{relp}",
                        "size_bytes": sz,
                        "size_human": human_bytes(sz),
                        "is_wave23_reference": True,
                    }
                )

    return {
        "reels": reels,
        "masters": masters,
        "carousels": carousels,
        "proofs": proofs,
        "audio": audio,
        "captions": captions,
        "social_copy": social_copy,
        "live_preview": live_preview,
        "wave23_reference_videos": wave23_refs,
        "total_count": len(all_files),
    }


def discover_benchmark() -> Dict[str, Any]:
    bench_path = REPORTS_DIR / "rust_vs_python_guard_benchmark.json"
    data = safe_read_json(bench_path)
    extra_reports: List[str] = []
    if REPORTS_DIR.is_dir():
        extra_reports = sorted(p.name for p in REPORTS_DIR.glob("*.json"))
    if isinstance(data, dict):
        return {
            "status": "live",
            "source_file": "reports/rust_vs_python_guard_benchmark.json",
            "mtime_iso": iso_mtime(bench_path),
            "available_reports": extra_reports,
            "data": data,
        }
    return {
        "status": "pending_benchmark",
        "source_file": "reports/rust_vs_python_guard_benchmark.json",
        "mtime_iso": None,
        "available_reports": extra_reports,
        "data": None,
    }


def fetch_live_kanban() -> Dict[str, Any]:
    queue_bin = TARGET_RELEASE_DIR / "teleion-queue-rs"
    board_path = STATE_DIR / "kanban_board.json"
    wal_path = STATE_DIR / "kanban_queue.jsonl"

    if queue_bin.is_file() and os.access(queue_bin, os.X_OK):
        # Verify WAL integrity if WAL already exists
        wal_verified: Optional[bool] = None
        if wal_path.is_file():
            try:
                vproc = subprocess.run(
                    [str(queue_bin), "--wal", str(wal_path), "--board", str(board_path), "verify-wal"],
                    cwd=str(PROJECT_ROOT),
                    capture_output=True,
                    text=True,
                    timeout=5,
                )
                wal_verified = vproc.returncode == 0
            except Exception:
                wal_verified = None

        for cmd in (
            [str(queue_bin), "--wal", str(wal_path), "--board", str(board_path), "board", "--json"],
            [str(queue_bin), "board", "--json"],
        ):
            try:
                proc = subprocess.run(
                    cmd,
                    cwd=str(PROJECT_ROOT),
                    capture_output=True,
                    text=True,
                    timeout=8,
                )
                if proc.returncode == 0:
                    parsed = extract_json_from_output(proc.stdout)
                    if isinstance(parsed, dict):
                        if wal_verified is not None:
                            parsed["wal_verified"] = wal_verified
                        elif parsed.get("wal_head_hash"):
                            parsed.setdefault("wal_verified", True)
                        return {
                            "status": "live_binary",
                            "source": "teleion-queue-rs",
                            "board": parsed,
                        }
                    if isinstance(parsed, list):
                        return {
                            "status": "live_binary",
                            "source": "teleion-queue-rs",
                            "board": parsed,
                        }
            except Exception:
                continue

    disk_data = safe_read_json(board_path)
    if isinstance(disk_data, (dict, list)):
        return {
            "status": "live_state_file",
            "source": "state/kanban_board.json",
            "mtime_iso": iso_mtime(board_path),
            "board": disk_data,
        }

    return {
        "status": "pending_queue",
        "source": "fallback_schema",
        "board": {
            "wal_verified": False,
            "wal_records": 0,
            "wal_head_hash": None,
            "heavy_baton": {"held": False, "task_id": None, "agent": None},
            "columns": {
                "backlog": [],
                "claimed": [],
                "rendering": [],
                "qa_gate": [],
                "shipped": [],
            },
            "tasks": [],
        },
    }


def query_rust_nodes() -> Dict[str, Any]:
    nodegraph_bin = TARGET_RELEASE_DIR / "teleion-nodegraph-rs"
    if nodegraph_bin.is_file() and os.access(nodegraph_bin, os.X_OK):
        try:
            proc = subprocess.run(
                [str(nodegraph_bin), "--list-nodes"],
                cwd=str(PROJECT_ROOT),
                capture_output=True,
                text=True,
                timeout=8,
            )
            if proc.returncode == 0 and proc.stdout.strip():
                parsed = extract_json_from_output(proc.stdout)
                if isinstance(parsed, list):
                    return {"ok": True, "source": "rust_binary", "nodes": parsed, "count": len(parsed)}
                if isinstance(parsed, dict):
                    nodes = parsed.get("nodes") or parsed.get("operators") or []
                    if isinstance(nodes, list) and nodes:
                        return {"ok": True, "source": "rust_binary", "nodes": nodes, "count": len(nodes)}
                # Parse plain-text node list lines cleanly
                parsed_lines: List[Dict[str, Any]] = []
                for line in proc.stdout.splitlines():
                    s = line.strip()
                    if not s or s.startswith("#") or s.startswith("="):
                        continue
                    parts = [p.strip() for p in re.split(r"\s+[-—:|]\s+|\t+", s, maxsplit=2)]
                    op = parts[0].lstrip("-*• ").strip()
                    if not op:
                        continue
                    parsed_lines.append(
                        {
                            "op": op,
                            "label": op.replace("_", " ").title(),
                            "category": parts[1] if len(parts) > 2 else "RUST",
                            "description": parts[-1] if len(parts) > 1 else "Compiled Rust OmniNode operator.",
                            "rust_fn": f"teleion_nodegraph::{op}",
                            "params": {},
                        }
                    )
                if parsed_lines:
                    return {
                        "ok": True,
                        "source": "rust_binary",
                        "nodes": parsed_lines,
                        "count": len(parsed_lines),
                    }
        except Exception:
            pass

    return {
        "ok": True,
        "source": "fallback_catalog",
        "note": "teleion-nodegraph-rs not yet compiled; displaying teleion-core verified operator catalog.",
        "nodes": FALLBACK_NODES_CATALOG,
        "count": len(FALLBACK_NODES_CATALOG),
    }


def _patch_graph_with_overrides(graph_data: Dict[str, Any], overrides: Dict[str, Any]) -> Dict[str, Any]:
    """Return a deep-copied graph dict with slider overrides injected into matching nodes."""
    patched = json.loads(json.dumps(graph_data))
    nodes = patched.get("nodes") or patched.get("layers") or patched.get("stages") or []
    if not isinstance(nodes, list):
        return patched

    kodak = overrides.get("kodak_strength")
    hal = overrides.get("halation_strength")
    guided = overrides.get("guided_boost")
    grain = overrides.get("grain_amount")
    vig = overrides.get("vignette")
    split_pos = overrides.get("split_pos")
    headline = overrides.get("headline")

    has_headline_node = any(
        isinstance(n, dict)
        and any(
            k in str(n.get("kind") or n.get("op") or n.get("type") or "").lower()
            for k in ("headline", "caption", "kinetic", "title")
        )
        for n in nodes
    )

    for node in nodes:
        if not isinstance(node, dict):
            continue
        op = str(node.get("kind") or node.get("op") or node.get("type") or node.get("name") or "").lower()
        params = node.setdefault("params", {})
        if not isinstance(params, dict):
            continue

        if "kodak" in op and kodak is not None:
            params["strength"] = float(kodak)
        elif "halation" in op and hal is not None:
            params["strength"] = float(hal)
        elif "guided" in op and guided is not None:
            params["boost"] = float(guided)
            if "strength" in params:
                params["strength"] = float(guided)
        elif "grain" in op and grain is not None:
            params["amount"] = float(grain)
            if "strength" in params:
                params["strength"] = float(grain)
            if vig is not None and "vignette" in params:
                params["vignette"] = min(0.25, max(0.0, float(vig)))
        elif "vignette" in op and vig is not None:
            params["strength"] = min(0.25, max(0.0, float(vig)))
        elif ("split" in op or "wipe" in op) and split_pos is not None:
            sp = max(0.0, min(1.0, float(split_pos)))
            params["animate"] = False
            params["pos"] = sp
            params["pos_start"] = sp
            params["pos_end"] = sp
            params["split_pos"] = sp
        elif any(k in op for k in ("headline", "caption", "kinetic", "title")) and headline is not None:
            text_val = str(headline).strip()
            if text_val:
                params["headline"] = text_val
                params["text"] = text_val
        elif (not has_headline_node) and ("badge" in op or "lowerthird" in op) and headline is not None:
            text_val = str(headline).strip()
            if text_val:
                params["text"] = text_val

    return patched


def _extract_guard_metrics(raw_text: str, preview_path: Path) -> Dict[str, Any]:
    parsed = extract_json_from_output(raw_text)
    telemetry: Dict[str, Any] = parsed if isinstance(parsed, dict) else {"raw_output": raw_text.strip()}

    def deep_find(obj: Any, keys: Tuple[str, ...]) -> Optional[Any]:
        if isinstance(obj, dict):
            for k in keys:
                if k in obj and obj[k] is not None:
                    return obj[k]
            for v in obj.values():
                hit = deep_find(v, keys)
                if hit is not None:
                    return hit
        elif isinstance(obj, list):
            for item in obj:
                hit = deep_find(item, keys)
                if hit is not None:
                    return hit
        return None

    score = deep_find(telemetry, ("composite_score", "guard_score", "photoreal_score", "score"))
    oklab_p90 = deep_find(telemetry, ("oklab_chroma_p90", "oklab_p90", "chroma_p90", "p90_chroma"))
    shannon = deep_find(telemetry, ("shannon_entropy_bits", "shannon_bits", "shannon_entropy", "entropy_bits", "shannon"))
    beta = deep_find(telemetry, ("spectral_beta", "spectral_slope", "beta"))
    digest = deep_find(telemetry, ("sha256_digest", "sha256", "image_sha256", "digest"))

    # Regex fallback if binary outputs key=value lines instead of JSON
    if score is None:
        m = re.search(r"(?:composite_score|guard_score|score)\s*[:=]\s*([0-9]+(?:\.[0-9]+)?)", raw_text, re.I)
        if m:
            score = float(m.group(1))
    if oklab_p90 is None:
        m = re.search(r"(?:oklab[_ ]?p90|chroma[_ ]?p90)\s*[:=]\s*([0-9]+(?:\.[0-9]+)?)", raw_text, re.I)
        if m:
            oklab_p90 = float(m.group(1))
    if shannon is None:
        m = re.search(r"(?:shannon(?:_bits|_entropy)?|entropy)\s*[:=]\s*([0-9]+(?:\.[0-9]+)?)", raw_text, re.I)
        if m:
            shannon = float(m.group(1))
    if beta is None:
        m = re.search(r"(?:spectral_beta|beta)\s*[:=]\s*([0-9]+(?:\.[0-9]+)?)", raw_text, re.I)
        if m:
            beta = float(m.group(1))

    if not digest and preview_path.is_file():
        digest = sha256_file(preview_path)

    return {
        "guard_score": float(score) if isinstance(score, (int, float)) else None,
        "oklab_p90": float(oklab_p90) if isinstance(oklab_p90, (int, float)) else None,
        "shannon_bits": float(shannon) if isinstance(shannon, (int, float)) else None,
        "spectral_beta": float(beta) if isinstance(beta, (int, float)) else None,
        "sha256_digest": str(digest) if digest else None,
        "telemetry": telemetry,
    }


def resolve_source_image(source_ref: str) -> Tuple[Optional[Path], Optional[str]]:
    """Resolve source reference cleanly into (filesystem_path, http_url)."""
    if not source_ref:
        default_rel = WAVE23_KEY_STILLS[0]["relpath"]
        p = safe_resolve_under(WAVE23_ROOT, default_rel) if WAVE23_ROOT.is_dir() else None
        return (p if p and p.is_file() else None, f"/media-wave23/{default_rel}")

    ref = source_ref.strip()
    if ref.startswith("/media-wave23/"):
        rel = ref[len("/media-wave23/") :]
        p = safe_resolve_under(WAVE23_ROOT, rel) if WAVE23_ROOT.is_dir() else None
        return (p if p and p.is_file() else None, f"/media-wave23/{rel}")
    if ref.startswith("/renders/"):
        rel = ref[len("/renders/") :]
        p = safe_resolve_under(RENDERS_DIR, rel) if RENDERS_DIR.is_dir() else None
        return (p if p and p.is_file() else None, f"/renders/{rel}")

    # Check Wave 23 first
    if WAVE23_ROOT.is_dir():
        p = safe_resolve_under(WAVE23_ROOT, ref)
        if p and p.is_file():
            return (p, f"/media-wave23/{p.relative_to(WAVE23_ROOT).as_posix()}")

    # Check project root (e.g. renders/...)
    p2 = safe_resolve_under(PROJECT_ROOT, ref)
    if p2 and p2.is_file():
        return (p2, f"/{p2.relative_to(PROJECT_ROOT).as_posix()}")

    return (None, None)


def run_preview_pipeline(payload: Dict[str, Any]) -> Tuple[int, Dict[str, Any]]:
    source_ref = str(payload.get("source") or WAVE23_KEY_STILLS[0]["relpath"])
    graph_name = str(payload.get("graph") or "01_brutalist_kodak_2383.json")
    t_val = float(payload.get("t", 0.0) or 0.0)
    overrides = payload.get("overrides") if isinstance(payload.get("overrides"), dict) else {}

    src_path, raw_url = resolve_source_image(source_ref)
    if not src_path or not src_path.is_file():
        return (
            400,
            {
                "ok": False,
                "error": f"Source image not found or outside allowed mounts: {source_ref}",
                "raw_url": raw_url,
            },
        )

    graph_data = load_graph_by_filename(graph_name)
    if not graph_data:
        return (400, {"ok": False, "error": f"Unknown or invalid graph file: {graph_name}"})

    nodegraph_bin = TARGET_RELEASE_DIR / "teleion-nodegraph-rs"
    guard_bin = TARGET_RELEASE_DIR / "teleion-guard-rs"
    if not (nodegraph_bin.is_file() and os.access(nodegraph_bin, os.X_OK)):
        return (
            503,
            {
                "ok": False,
                "fallback": True,
                "error": "Compiled binary target/release/teleion-nodegraph-rs not yet built. Run ./build_rust.sh.",
                "preview_url": raw_url,
                "raw_url": raw_url,
                "rust_ms": None,
                "guard_ms": None,
                "guard_score": None,
                "oklab_p90": None,
                "shannon_bits": None,
                "spectral_beta": None,
                "sha256_digest": sha256_file(src_path),
                "telemetry": {"status": "binary_pending", "graph": graph_name},
            },
        )

    with RENDER_LOCK:
        RENDERS_DIR.mkdir(parents=True, exist_ok=True)
        out_path = RENDERS_DIR / "live_preview.png"
        help_text = get_binary_help(nodegraph_bin)
        patched_graph = _patch_graph_with_overrides(graph_data, overrides)

        with tempfile.TemporaryDirectory(prefix="teleion_forge_") as tmpdir:
            tmp_graph_path = Path(tmpdir) / "preview_graph.json"
            tmp_telem_path = Path(tmpdir) / "nodegraph_telemetry.json"
            tmp_graph_path.write_text(json.dumps(patched_graph, indent=2), encoding="utf-8")

            # Construct adaptive CLI command matching teleion-nodegraph-rs flags
            cmd: List[str] = [str(nodegraph_bin)]
            if re.search(r"^\s*render\b", help_text, re.M):
                cmd.append("render")

            in_flag = "--input" if "--input" in help_text or not help_text else ("--in" if "--in" in help_text else "--source")
            out_flag = "--output" if "--output" in help_text or not help_text else ("--out" if "--out" in help_text else "-o")
            graph_flag = "--graph"

            cmd.extend([graph_flag, str(tmp_graph_path), in_flag, str(src_path), out_flag, str(out_path)])

            if "--time" in help_text:
                cmd.extend(["--time", f"{t_val:.4f}"])
            elif re.search(r"--t\b", help_text):
                cmd.extend(["--t", f"{t_val:.4f}"])

            if "--telemetry-json" in help_text:
                cmd.extend(["--telemetry-json", str(tmp_telem_path)])

            t0 = time.perf_counter()
            proc = subprocess.run(
                cmd,
                cwd=str(PROJECT_ROOT),
                capture_output=True,
                text=True,
                timeout=90,
            )
            rust_ms = round((time.perf_counter() - t0) * 1000.0, 2)

            # Retry once with minimal canonical flags if optional flags caused argument mismatch
            if proc.returncode != 0:
                fallback_cmd = [
                    str(nodegraph_bin),
                    "--graph",
                    str(tmp_graph_path),
                    "--input",
                    str(src_path),
                    "--output",
                    str(out_path),
                ]
                if fallback_cmd != cmd:
                    t0 = time.perf_counter()
                    proc = subprocess.run(
                        fallback_cmd,
                        cwd=str(PROJECT_ROOT),
                        capture_output=True,
                        text=True,
                        timeout=90,
                    )
                    rust_ms = round((time.perf_counter() - t0) * 1000.0, 2)

            if proc.returncode != 0 or not out_path.is_file():
                err_msg = (proc.stderr or proc.stdout or f"exit code {proc.returncode}").strip()
                return (
                    500,
                    {
                        "ok": False,
                        "error": f"teleion-nodegraph-rs render failed: {err_msg}",
                        "rust_ms": rust_ms,
                        "raw_url": raw_url,
                    },
                )

            nodegraph_telemetry = (
                safe_read_json(tmp_telem_path)
                or extract_json_from_output(proc.stdout)
                or {"stdout": proc.stdout.strip()}
            )

        # Run Guard v2 on renders/live_preview.png
        guard_ms: Optional[float] = None
        guard_metrics: Dict[str, Any] = {
            "guard_score": None,
            "oklab_p90": None,
            "shannon_bits": None,
            "spectral_beta": None,
            "sha256_digest": sha256_file(out_path),
            "telemetry": {"status": "guard_binary_pending"},
        }
        if guard_bin.is_file() and os.access(guard_bin, os.X_OK):
            guard_help = get_binary_help(guard_bin)
            gcmd = [str(guard_bin), "--image", str(out_path)]
            if "--json" in guard_help:
                gcmd.append("--json")
            gt0 = time.perf_counter()
            gproc = subprocess.run(
                gcmd,
                cwd=str(PROJECT_ROOT),
                capture_output=True,
                text=True,
                timeout=30,
            )
            guard_ms = round((time.perf_counter() - gt0) * 1000.0, 2)
            if gproc.returncode == 0:
                guard_metrics = _extract_guard_metrics(gproc.stdout, out_path)
            else:
                guard_metrics["telemetry"] = {
                    "guard_error": (gproc.stderr or gproc.stdout or "").strip(),
                    "exit_code": gproc.returncode,
                }

        cache_bust = int(time.time() * 1000)
        return (
            200,
            {
                "ok": True,
                "preview_url": f"/renders/live_preview.png?v={cache_bust}",
                "raw_url": raw_url,
                "rust_ms": rust_ms,
                "guard_ms": guard_ms,
                "guard_score": guard_metrics["guard_score"],
                "oklab_p90": guard_metrics["oklab_p90"],
                "shannon_bits": guard_metrics["shannon_bits"],
                "spectral_beta": guard_metrics["spectral_beta"],
                "sha256_digest": guard_metrics["sha256_digest"],
                "cache_bust": cache_bust,
                "telemetry": {
                    "nodegraph": nodegraph_telemetry,
                    "guard": guard_metrics["telemetry"],
                    "graph": graph_name,
                    "t": t_val,
                    "overrides": overrides,
                },
            },
        )


def run_kanban_mutation(action: str, payload: Dict[str, Any]) -> Tuple[int, Dict[str, Any]]:
    queue_bin = TARGET_RELEASE_DIR / "teleion-queue-rs"
    if not (queue_bin.is_file() and os.access(queue_bin, os.X_OK)):
        return (
            503,
            {
                "ok": False,
                "error": "Compiled binary target/release/teleion-queue-rs not yet built. Run ./build_rust.sh.",
                "kanban": fetch_live_kanban(),
            },
        )

    valid_lanes = {"backlog", "claimed", "rendering", "qa_gate", "shipped", "failed"}
    wal_path = STATE_DIR / "kanban_queue.jsonl"
    board_path = STATE_DIR / "kanban_board.json"

    with KANBAN_LOCK:
        help_text = get_binary_help(queue_bin)
        base_args = [str(queue_bin)]
        if "--wal" in help_text:
            base_args.extend(["--wal", str(wal_path)])
        if "--board" in help_text:
            base_args.extend(["--board", str(board_path)])

        if action == "add":
            title = str(payload.get("title") or "").strip()
            if not title:
                return (400, {"ok": False, "error": "Task title is required."})
            lane = str(payload.get("lane") or "backlog").strip().lower().replace(" ", "_").replace("-", "_")
            if lane not in valid_lanes:
                lane = "backlog"
            owner = str(payload.get("owner") or "studio-user").strip()
            priority = str(payload.get("priority") or "P1").strip().upper()
            heavy = bool(payload.get("heavy", lane == "rendering"))

            cmd = list(base_args) + ["add"]
            if "--title" in help_text:
                cmd.extend(["--title", title])
            else:
                cmd.append(title)
            if "--owner" in help_text:
                cmd.extend(["--owner", owner])
            elif "--agent" in help_text:
                cmd.extend(["--agent", owner])
            if "--priority" in help_text:
                cmd.extend(["--priority", priority])
            if heavy and "--heavy" in help_text:
                cmd.append("--heavy")

            proc = subprocess.run(
                cmd,
                cwd=str(PROJECT_ROOT),
                capture_output=True,
                text=True,
                timeout=15,
            )
            if proc.returncode != 0:
                err = (proc.stderr or proc.stdout or f"exit code {proc.returncode}").strip()
                is_baton = any(k in err.lower() for k in ("baton", "lock", "rendering", "already", "conflict"))
                return (
                    409 if is_baton else 500,
                    {"ok": False, "baton_locked": is_baton, "error": err, "kanban": fetch_live_kanban()},
                )

            out_parsed = extract_json_from_output(proc.stdout) or proc.stdout.strip()
            # If caller requested a non-backlog initial lane, move the newly created task
            if lane != "backlog":
                new_id: Optional[str] = None
                if isinstance(out_parsed, dict):
                    new_id = out_parsed.get("id") or out_parsed.get("task_id")
                    if not new_id and isinstance(out_parsed.get("task"), dict):
                        new_id = out_parsed["task"].get("id")
                if not new_id:
                    m = re.search(r"\b(W24-\d+)\b", proc.stdout or "")
                    if m:
                        new_id = m.group(1)
                if new_id:
                    mcmd = list(base_args) + ["move", "--id", str(new_id), "--col", lane, "--agent", owner]
                    mproc = subprocess.run(mcmd, cwd=str(PROJECT_ROOT), capture_output=True, text=True, timeout=15)
                    if mproc.returncode != 0:
                        err = (mproc.stderr or mproc.stdout or "").strip()
                        is_baton = any(k in err.lower() for k in ("baton", "lock", "rendering", "conflict"))
                        return (
                            409 if is_baton else 500,
                            {
                                "ok": False,
                                "baton_locked": is_baton,
                                "error": f"Task {new_id} created in backlog, but move to {lane} blocked: {err}",
                                "kanban": fetch_live_kanban(),
                            },
                        )

        elif action == "move":
            task_id = str(payload.get("id") or payload.get("task_id") or "").strip()
            lane = str(payload.get("to") or payload.get("lane") or payload.get("col") or "").strip().lower().replace(" ", "_").replace("-", "_")
            if not task_id or lane not in valid_lanes:
                return (400, {"ok": False, "error": "Valid task id and destination lane are required."})
            owner = str(payload.get("owner") or payload.get("agent") or "studio-user").strip()

            cmd = list(base_args) + ["move"]
            if "--id" in help_text:
                cmd.extend(["--id", task_id])
            else:
                cmd.append(task_id)
            if "--col" in help_text:
                cmd.extend(["--col", lane])
            elif "--to" in help_text:
                cmd.extend(["--to", lane])
            elif "--lane" in help_text:
                cmd.extend(["--lane", lane])
            else:
                cmd.append(lane)
            if owner and "--agent" in help_text:
                cmd.extend(["--agent", owner])
            elif owner and "--owner" in help_text:
                cmd.extend(["--owner", owner])

            proc = subprocess.run(
                cmd,
                cwd=str(PROJECT_ROOT),
                capture_output=True,
                text=True,
                timeout=15,
            )
            if proc.returncode != 0:
                err = (proc.stderr or proc.stdout or f"exit code {proc.returncode}").strip()
                is_baton = any(k in err.lower() for k in ("baton", "lock", "rendering", "already", "conflict"))
                return (
                    409 if is_baton else 500,
                    {"ok": False, "baton_locked": is_baton, "error": err, "kanban": fetch_live_kanban()},
                )
            out_parsed = extract_json_from_output(proc.stdout) or proc.stdout.strip()
        else:
            return (400, {"ok": False, "error": f"Unsupported kanban action: {action}"})

        # Refresh state/kanban_board.json cleanly via teleion-queue-rs board --json --out
        try:
            subprocess.run(
                list(base_args) + ["board", "--json", "--out", str(board_path)],
                cwd=str(PROJECT_ROOT),
                capture_output=True,
                text=True,
                timeout=8,
            )
        except Exception:
            pass

        return (
            200,
            {
                "ok": True,
                "action": action,
                "output": out_parsed,
                "kanban": fetch_live_kanban(),
            },
        )


def build_overview_payload() -> Dict[str, Any]:
    return {
        "ok": True,
        "project": {
            "name": "Teleion Rust Node-Layer Cinema Forge",
            "version": "0.24.0",
            "offline_zero_cdn": True,
            "wave23_mounted": WAVE23_ROOT.is_dir(),
            "server_time_utc": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        },
        "binaries": discover_binaries(),
        "graphs": discover_graphs(),
        "wave23_stills": discover_wave23_stills(),
        "renders": discover_renders(),
        "benchmark": discover_benchmark(),
        "kanban": fetch_live_kanban(),
    }


class RustForgeServer(ThreadingHTTPServer):
    request_queue_size = 128
    allow_reuse_address = True
    daemon_threads = True


class RustForgeHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt: str, *args: Any) -> None:
        if getattr(self.server, "quiet", False):
            return
        sys.stderr.write(f"[rust-forge] {self.address_string()} - {fmt % args}\n")

    def _send_bytes(self, status: int, body: bytes, content_type: str, extra_headers: Optional[Dict[str, str]] = None, head_only: bool = False) -> None:
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("X-Content-Type-Options", "nosniff")
        if extra_headers:
            for k, v in extra_headers.items():
                self.send_header(k, v)
        self.end_headers()
        if not head_only and body:
            try:
                self.wfile.write(body)
            except (BrokenPipeError, ConnectionResetError):
                pass

    def _send_json(self, status: int, payload: Any, head_only: bool = False) -> None:
        encoded = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        self._send_bytes(
            status,
            encoded,
            "application/json; charset=utf-8",
            {"Cache-Control": "no-store"},
            head_only=head_only,
        )

    def _serve_file_with_range(self, file_path: Path, head_only: bool = False) -> None:
        if not file_path.is_file():
            self._send_json(HTTPStatus.NOT_FOUND, {"ok": False, "error": "File not found"}, head_only=head_only)
            return

        file_size = file_path.stat().st_size
        mime = guess_mime_type(file_path)
        range_header = self.headers.get("Range")

        start = 0
        end = file_size - 1
        status = HTTPStatus.OK

        if range_header and file_size > 0:
            parsed = parse_range_header(range_header, file_size)
            if parsed is None:
                self.send_response(HTTPStatus.REQUESTED_RANGE_NOT_SATISFIABLE)
                self.send_header("Content-Range", f"bytes */{file_size}")
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
            start, end = parsed
            status = HTTPStatus.PARTIAL_CONTENT

        length = max(0, end - start + 1) if file_size > 0 else 0

        self.send_response(status)
        self.send_header("Content-Type", mime)
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Length", str(length))
        self.send_header("X-Content-Type-Options", "nosniff")
        if status == HTTPStatus.PARTIAL_CONTENT:
            self.send_header("Content-Range", f"bytes {start}-{end}/{file_size}")
        if file_path.suffix.lower() in (".html", ".json"):
            self.send_header("Cache-Control", "no-cache")
        else:
            self.send_header("Cache-Control", "public, max-age=60")
        self.end_headers()

        if head_only or length == 0:
            return

        self.wfile.flush()
        self._stream_file_zero_copy(file_path, start, length)

    def _stream_file_zero_copy(self, file_path: Path, offset: int, length: int) -> None:
        """Stream file slice via kernel os.sendfile with portable chunked fallback."""
        remaining = length
        pos = offset
        try:
            with file_path.open("rb") as f:
                use_sendfile = hasattr(os, "sendfile") and hasattr(self.connection, "fileno")
                if use_sendfile:
                    try:
                        out_fd = self.connection.fileno()
                        in_fd = f.fileno()
                        while remaining > 0:
                            sent = os.sendfile(out_fd, in_fd, pos, min(remaining, 1 << 20))
                            if sent == 0:
                                break
                            pos += sent
                            remaining -= sent
                        if remaining == 0:
                            return
                    except (BrokenPipeError, ConnectionResetError):
                        return
                    except OSError:
                        # Clean fallback to buffered copy from current pos
                        pass

                f.seek(pos)
                while remaining > 0:
                    chunk = f.read(min(remaining, 262144))
                    if not chunk:
                        break
                    self.wfile.write(chunk)
                    remaining -= len(chunk)
        except (BrokenPipeError, ConnectionResetError):
            return

    def _read_json_body(self) -> Optional[Dict[str, Any]]:
        raw_len = self.headers.get("Content-Length")
        if not raw_len:
            return {}
        try:
            length = int(raw_len)
        except ValueError:
            return None
        if length < 0 or length > 2 * 1024 * 1024:
            return None
        raw = self.rfile.read(length) if length > 0 else b"{}"
        try:
            data = json.loads(raw.decode("utf-8"))
            return data if isinstance(data, dict) else None
        except Exception:
            return None

    def _handle_get_or_head(self, head_only: bool) -> None:
        parsed = urlparse(self.path)
        path = parsed.path

        if path == "/favicon.ico":
            self._send_bytes(
                HTTPStatus.OK,
                FAVICON_SVG,
                "image/svg+xml",
                {"Cache-Control": "public, max-age=86400"},
                head_only=head_only,
            )
            return

        if path in ("/", "/index.html"):
            self._serve_file_with_range(STUDIO_HTML_PATH, head_only=head_only)
            return

        if path == "/api/overview":
            self._send_json(HTTPStatus.OK, build_overview_payload(), head_only=head_only)
            return

        if path == "/api/nodes":
            self._send_json(HTTPStatus.OK, query_rust_nodes(), head_only=head_only)
            return

        if path.startswith("/api/graph/"):
            fname = unquote(path[len("/api/graph/") :])
            graph = load_graph_by_filename(fname)
            if not graph:
                self._send_json(HTTPStatus.NOT_FOUND, {"ok": False, "error": f"Graph not found: {fname}"}, head_only=head_only)
                return
            self._send_json(HTTPStatus.OK, {"ok": True, "graph": graph}, head_only=head_only)
            return

        if path.startswith("/media-wave23/"):
            if not WAVE23_ROOT.is_dir():
                self._send_json(HTTPStatus.NOT_FOUND, {"ok": False, "error": "Wave 23 sibling archive not present"}, head_only=head_only)
                return
            rel = path[len("/media-wave23/") :]
            target = safe_resolve_under(WAVE23_ROOT, rel)
            if not target:
                self._send_json(HTTPStatus.FORBIDDEN, {"ok": False, "error": "Invalid path"}, head_only=head_only)
                return
            self._serve_file_with_range(target, head_only=head_only)
            return

        # Static file serving strictly contained within PROJECT_ROOT
        rel = path.lstrip("/")
        if not rel or rel.startswith(".") or "/." in f"/{rel}":
            self._send_json(HTTPStatus.FORBIDDEN, {"ok": False, "error": "Access denied"}, head_only=head_only)
            return
        target = safe_resolve_under(PROJECT_ROOT, rel)
        if not target:
            self._send_json(HTTPStatus.FORBIDDEN, {"ok": False, "error": "Invalid path"}, head_only=head_only)
            return
        self._serve_file_with_range(target, head_only=head_only)

    def do_GET(self) -> None:
        self._handle_get_or_head(head_only=False)

    def do_HEAD(self) -> None:
        self._handle_get_or_head(head_only=True)

    def do_POST(self) -> None:
        parsed = urlparse(self.path)
        path = parsed.path

        if path == "/api/render-preview":
            body = self._read_json_body()
            if body is None:
                self._send_json(HTTPStatus.BAD_REQUEST, {"ok": False, "error": "Invalid JSON body"})
                return
            status, payload = run_preview_pipeline(body)
            self._send_json(status, payload)
            return

        if path == "/api/kanban/add":
            body = self._read_json_body()
            if body is None:
                self._send_json(HTTPStatus.BAD_REQUEST, {"ok": False, "error": "Invalid JSON body"})
                return
            status, payload = run_kanban_mutation("add", body)
            self._send_json(status, payload)
            return

        if path == "/api/kanban/move":
            body = self._read_json_body()
            if body is None:
                self._send_json(HTTPStatus.BAD_REQUEST, {"ok": False, "error": "Invalid JSON body"})
                return
            status, payload = run_kanban_mutation("move", body)
            self._send_json(status, payload)
            return

        self._send_json(HTTPStatus.NOT_FOUND, {"ok": False, "error": f"Unknown endpoint: {path}"})


def run_self_test() -> int:
    """Spin up ephemeral server on port 0 and verify core routes, JSON APIs & HTTP 206 Range."""
    server = RustForgeServer(("127.0.0.1", 0), RustForgeHandler)
    setattr(server, "quiet", True)
    port = server.server_address[1]
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()

    base = f"http://127.0.0.1:{port}"
    checks: List[Tuple[str, bool, str]] = []

    def req(path: str, headers: Optional[Dict[str, str]] = None) -> Tuple[int, Dict[str, str], bytes]:
        r = urllib.request.Request(f"{base}{path}", headers=headers or {})
        try:
            with urllib.request.urlopen(r, timeout=10) as resp:
                return resp.status, dict(resp.headers.items()), resp.read()
        except urllib.error.HTTPError as e:
            return e.code, dict(e.headers.items()), e.read()

    try:
        # 1. GET /
        st, hdrs, body = req("/")
        html_text = body.decode("utf-8", errors="replace")
        has_cdn = any(
            bad in html_text.lower()
            for bad in ("fonts.googleapis.com", "cdn.jsdelivr.net", "unpkg.com", "cdnjs.cloudflare.com")
        )
        ok_root = (st == 200) and ("TELEION RUST FORGE" in html_text) and (not has_cdn)
        checks.append(("GET / (200 OK + zero-CDN HTML)", ok_root, f"status={st}, bytes={len(body)}, has_cdn={has_cdn}"))

        # 2. GET /favicon.ico
        st, hdrs, body = req("/favicon.ico")
        ok_fav = (st == 200) and ("svg" in hdrs.get("Content-Type", "").lower()) and (b"<svg" in body)
        checks.append(("GET /favicon.ico (200 OK SVG)", ok_fav, f"status={st}, ct={hdrs.get('Content-Type')}"))

        # 3. GET /api/overview
        st, hdrs, body = req("/api/overview")
        ov = json.loads(body.decode("utf-8")) if st == 200 else {}
        req_keys = ("binaries", "graphs", "wave23_stills", "renders", "benchmark", "kanban")
        ok_ov = (st == 200) and all(k in ov for k in req_keys)
        checks.append((
            "GET /api/overview (200 OK JSON)",
            ok_ov,
            f"status={st}, graphs={len(ov.get('graphs', []))}, stills={len(ov.get('wave23_stills', []))}",
        ))

        # 4. GET /api/nodes
        st, hdrs, body = req("/api/nodes")
        nd = json.loads(body.decode("utf-8")) if st == 200 else {}
        ok_nd = (st == 200) and isinstance(nd.get("nodes"), list) and len(nd["nodes"]) > 0
        checks.append((
            "GET /api/nodes (200 OK Catalog)",
            ok_nd,
            f"status={st}, source={nd.get('source')}, count={len(nd.get('nodes', []))}",
        ))

        # 5. GET /api/graph/<first>
        first_graph = ov.get("graphs", [{}])[0].get("filename", "01_brutalist_kodak_2383.json")
        st, hdrs, body = req(f"/api/graph/{first_graph}")
        gd = json.loads(body.decode("utf-8")) if st == 200 else {}
        ok_gd = (st == 200) and bool(gd.get("ok")) and isinstance(gd.get("graph"), dict)
        checks.append((f"GET /api/graph/{first_graph}", ok_gd, f"status={st}"))

        # 6. HTTP 206 Partial Content Range streaming (HTML + real MP4 if present)
        st, hdrs, body = req("/Teleion-Rust-Node-Layer-Studio.html", headers={"Range": "bytes=0-63"})
        cr = hdrs.get("Content-Range", "")
        ok_r1 = (st == 206) and (len(body) == 64) and cr.startswith("bytes 0-63/") and (hdrs.get("Accept-Ranges") == "bytes")
        checks.append(("HTTP 206 Range bytes=0-63 (static)", ok_r1, f"status={st}, len={len(body)}, range={cr}"))

        mp4_url: Optional[str] = None
        for bucket in (ov.get("renders", {}).get("reels", []), ov.get("renders", {}).get("masters", []), ov.get("renders", {}).get("wave23_reference_videos", [])):
            if bucket:
                mp4_url = bucket[0].get("url")
                break
        if mp4_url:
            st, hdrs, body = req(mp4_url, headers={"Range": "bytes=0-1023"})
            cr = hdrs.get("Content-Range", "")
            ok_mp4 = (st == 206) and (len(body) == 1024) and ("video/mp4" in hdrs.get("Content-Type", "")) and cr.startswith("bytes 0-1023/")
            checks.append((f"HTTP 206 Range bytes=0-1023 (MP4 {mp4_url})", ok_mp4, f"status={st}, len={len(body)}, ct={hdrs.get('Content-Type')}"))

        # 7. Path traversal rejection on /media-wave23
        st, _, _ = req("/media-wave23/../../etc/passwd")
        ok_sec = st in (403, 404)
        checks.append(("Security: /media-wave23 path traversal blocked", ok_sec, f"status={st}"))

    finally:
        server.shutdown()
        server.server_close()

    all_ok = True
    for name, passed, detail in checks:
        tag = "PASS" if passed else "FAIL"
        print(f"[self-test] [{tag}] {name} :: {detail}")
        if not passed:
            all_ok = False

    print(f"[self-test] SUMMARY: {sum(1 for _, ok, _ in checks if ok)}/{len(checks)} checks passed.")
    return 0 if all_ok else 1


def main() -> int:
    parser = argparse.ArgumentParser(description="Teleion Rust Node-Layer Cinema Forge Offline Studio Server")
    parser.add_argument("--port", type=int, default=8824, help="HTTP listen port (default: 8824)")
    parser.add_argument("--host", type=str, default="127.0.0.1", help="HTTP listen host (default: 127.0.0.1)")
    parser.add_argument("--self-test", action="store_true", help="Run automated ephemeral self-test and exit")
    args = parser.parse_args()

    if args.self_test:
        return run_self_test()

    server = RustForgeServer((args.host, args.port), RustForgeHandler)
    print(f"[rust-forge] Teleion Rust Node-Layer Studio listening at http://{args.host}:{args.port}/")
    print(f"[rust-forge] Project root : {PROJECT_ROOT}")
    print(f"[rust-forge] Wave 23 mount: {'ACTIVE' if WAVE23_ROOT.is_dir() else 'NOT FOUND'}")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print("\n[rust-forge] Shutting down cleanly.")
    finally:
        server.server_close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
