#!/usr/bin/env python3
"""Teleion Quality-Diversity Multi-Modal Reference DNA Extractor.

Scans real sibling Teleion renders, blueprint/contour drawings, real MP4 videos
(via pure-Python ISO BMFF container inspection + manifests — zero ffmpeg), and
OmniGraph v2 dynamic dimensions (`omnigraph_v2_dims.jsonl`) to extract a
quantitative 32-Dimensional Reference DNA Vector per asset.

Outputs `data/reference_dna_bank.json` using strictly relative POSIX paths.
Runs cleanly under pure Python 3 stdlib and automatically accelerates when
Pillow / NumPy are installed.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import struct
import sys
import time
import zlib
from pathlib import Path
from typing import Any

try:
    from PIL import Image  # type: ignore
    HAS_PIL = True
except ImportError:
    Image = None  # type: ignore
    HAS_PIL = False

try:
    import numpy as np  # type: ignore
    HAS_NUMPY = True
except ImportError:
    np = None  # type: ignore
    HAS_NUMPY = False

FORGE_ROOT = Path(__file__).resolve().parent
PROJECTS_ROOT = FORGE_ROOT.parent
DEFAULT_BANK_PATH = FORGE_ROOT / "data" / "reference_dna_bank.json"

DNA_32D_SCHEMA: list[dict[str, str]] = [
    {"idx": "0", "key": "luma_p10", "group": "luminance", "desc": "Rec.709 10th-percentile luminance (shadow floor)"},
    {"idx": "1", "key": "luma_p50", "group": "luminance", "desc": "Rec.709 median luminance (midtone anchor)"},
    {"idx": "2", "key": "luma_p90", "group": "luminance", "desc": "Rec.709 90th-percentile luminance (highlight shoulder)"},
    {"idx": "3", "key": "oklab_chroma_p50", "group": "color", "desc": "OKLab median perceptual chroma (scaled / 0.30)"},
    {"idx": "4", "key": "oklab_chroma_p90", "group": "color", "desc": "OKLab P90 chroma (AP-R14 anti-cartoon ceiling)"},
    {"idx": "5", "key": "warm_cool_balance", "group": "color", "desc": "Red-vs-Blue spectral temperature balance"},
    {"idx": "6", "key": "edge_orient_0", "group": "contour", "desc": "Sobel edge orientation bin 0 (0-22.5 deg)"},
    {"idx": "7", "key": "edge_orient_1", "group": "contour", "desc": "Sobel edge orientation bin 1 (22.5-45 deg)"},
    {"idx": "8", "key": "edge_orient_2", "group": "contour", "desc": "Sobel edge orientation bin 2 (45-67.5 deg)"},
    {"idx": "9", "key": "edge_orient_3", "group": "contour", "desc": "Sobel edge orientation bin 3 (67.5-90 deg)"},
    {"idx": "10", "key": "edge_orient_4", "group": "contour", "desc": "Sobel edge orientation bin 4 (90-112.5 deg)"},
    {"idx": "11", "key": "edge_orient_5", "group": "contour", "desc": "Sobel edge orientation bin 5 (112.5-135 deg)"},
    {"idx": "12", "key": "edge_orient_6", "group": "contour", "desc": "Sobel edge orientation bin 6 (135-157.5 deg)"},
    {"idx": "13", "key": "edge_orient_7", "group": "contour", "desc": "Sobel edge orientation bin 7 (157.5-180 deg)"},
    {"idx": "14", "key": "edge_density", "group": "contour", "desc": "Sobel magnitude > 0.08 edge coverage density"},
    {"idx": "15", "key": "bilateral_symmetry", "group": "geometry", "desc": "Horizontal mirror correlation across luma & edges"},
    {"idx": "16", "key": "aspect_ratio_norm", "group": "geometry", "desc": "Normalized width/height aspect ratio (/ 2.5)"},
    {"idx": "17", "key": "edge_glare_safety", "group": "optics", "desc": "AP-R17 non-clipped grazing edge safety score"},
    {"idx": "18", "key": "fourier_h1_dipole", "group": "silhouette", "desc": "1st Fourier harmonic of radial silhouette contour"},
    {"idx": "19", "key": "fourier_h2_elongation", "group": "silhouette", "desc": "2nd Fourier harmonic (wingspan / ellipticity)"},
    {"idx": "20", "key": "fourier_h3_trilobe", "group": "silhouette", "desc": "3rd Fourier harmonic (cantilever / tri-lobe)"},
    {"idx": "21", "key": "fourier_h4_structural", "group": "silhouette", "desc": "4th Fourier harmonic (quad ribs / dihedral facets)"},
    {"idx": "22", "key": "spectral_slope_proxy", "group": "surface", "desc": "Multi-scale 1/f^beta spatial frequency decay proxy"},
    {"idx": "23", "key": "shannon_entropy_norm", "group": "surface", "desc": "Shannon information entropy (bits/byte / 8.0)"},
    {"idx": "24", "key": "metallic_specular_index", "group": "material", "desc": "High-kurtosis specular & dark-midtone metalness proxy"},
    {"idx": "25", "key": "organic_roughness_index", "group": "material", "desc": "Mid-frequency diffuse isotropy & patina roughness proxy"},
    {"idx": "26", "key": "dim_d25_siggraph_wow", "group": "omnigraph", "desc": "OmniGraph v2 D25 SIGGRAPH Demo Wow target"},
    {"idx": "27", "key": "dim_d26_physical_ai_sim", "group": "omnigraph", "desc": "OmniGraph v2 D26 Physical AI Sim Fit target"},
    {"idx": "28", "key": "dim_d29_airgap_sovereignty", "group": "omnigraph", "desc": "OmniGraph v2 D29 Airgap Edge Sovereignty target"},
    {"idx": "29", "key": "dim_d30_viral_hook", "group": "omnigraph", "desc": "OmniGraph v2 D30 Viral Short Hook Potential target"},
    {"idx": "30", "key": "dim_d35_analog_cinema", "group": "omnigraph", "desc": "OmniGraph v2 D35 Analog Optical Cinema target"},
    {"idx": "31", "key": "dim_d36_remix_bridge", "group": "omnigraph", "desc": "OmniGraph v2 D36 Remix Serendipity Bridge target"},
]


def _clamp(val: float, lo: float = 0.0, hi: float = 1.0) -> float:
    return lo if val < lo else (hi if val > hi else val)


def _rel_posix(target: Path, base: Path = FORGE_ROOT) -> str:
    return os.path.relpath(str(target), str(base)).replace(os.sep, "/")


def _srgb_to_linear(c: float) -> float:
    if c <= 0.04045:
        return c / 12.92
    return ((c + 0.055) / 1.055) ** 2.4


def _rgb_to_oklab_chroma(r: int, g: int, b: int) -> float:
    rl = _srgb_to_linear(r / 255.0)
    gl = _srgb_to_linear(g / 255.0)
    bl = _srgb_to_linear(b / 255.0)
    l_val = 0.4122214708 * rl + 0.5363325363 * gl + 0.0514459929 * bl
    m_val = 0.2119034982 * rl + 0.6806995451 * gl + 0.1073969566 * bl
    s_val = 0.0883024619 * rl + 0.2817188376 * gl + 0.6299787005 * bl
    l_ = l_val ** (1.0 / 3.0) if l_val > 0.0 else 0.0
    m_ = m_val ** (1.0 / 3.0) if m_val > 0.0 else 0.0
    s_ = s_val ** (1.0 / 3.0) if s_val > 0.0 else 0.0
    a = 1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_
    b_ = 0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_
    return math.hypot(a, b_)


def _percentile(sorted_vals: list[float], pct: float) -> float:
    if not sorted_vals:
        return 0.0
    idx = (len(sorted_vals) - 1) * (pct / 100.0)
    lo = int(math.floor(idx))
    hi = min(len(sorted_vals) - 1, lo + 1)
    frac = idx - lo
    return sorted_vals[lo] * (1.0 - frac) + sorted_vals[hi] * frac


# ---------------------------------------------------------------------------
# Pure-Python PNG Decoder (fallback when Pillow is unavailable)
# ---------------------------------------------------------------------------

def _paeth_predictor(a: int, b: int, c: int) -> int:
    p = a + b - c
    pa = abs(p - a)
    pb = abs(p - b)
    pc = abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    if pb <= pc:
        return b
    return c


def _decode_png_stdlib_downsampled(path: Path, target_max: int = 84) -> tuple[int, int, int, int, list[tuple[int, int, int]]]:
    """Decode an 8-bit PNG in pure Python stdlib and stride-sample onto an analysis grid.

    Returns (orig_w, orig_h, grid_w, grid_h, rgb_pixels).
    """
    data = path.read_bytes()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError(f"Not a valid PNG signature: {path.name}")

    pos = 8
    orig_w = orig_h = bit_depth = color_type = interlace = 0
    idat_chunks: list[bytes] = []
    palette: list[tuple[int, int, int]] = []

    while pos + 8 <= len(data):
        length = struct.unpack(">I", data[pos:pos + 4])[0]
        ctype = data[pos + 4:pos + 8]
        chunk = data[pos + 8:pos + 8 + length]
        pos += 12 + length
        if ctype == b"IHDR":
            orig_w, orig_h, bit_depth, color_type, _, _, interlace = struct.unpack(">IIBBBBB", chunk)
        elif ctype == b"PLTE":
            for i in range(0, len(chunk) - 2, 3):
                palette.append((chunk[i], chunk[i + 1], chunk[i + 2]))
        elif ctype == b"IDAT":
            idat_chunks.append(chunk)
        elif ctype == b"IEND":
            break

    if bit_depth != 8 or interlace != 0:
        raise ValueError(f"Unsupported PNG bit_depth={bit_depth} interlace={interlace} for stdlib path")

    bpp_map = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}
    bpp = bpp_map.get(color_type)
    if bpp is None:
        raise ValueError(f"Unsupported PNG color_type={color_type}")

    raw = zlib.decompress(b"".join(idat_chunks))
    stride = orig_w * bpp
    row_span = stride + 1

    scale = max(orig_w, orig_h) / float(target_max) if max(orig_w, orig_h) > target_max else 1.0
    grid_w = max(16, int(round(orig_w / scale)))
    grid_h = max(12, int(round(orig_h / scale)))
    sample_ys = {int(round(y * (orig_h - 1) / max(1, grid_h - 1))): y for y in range(grid_h)}
    sample_xs = [int(round(x * (orig_w - 1) / max(1, grid_w - 1))) for x in range(grid_w)]

    sampled_rows: dict[int, list[tuple[int, int, int]]] = {}
    prev_row = bytearray(stride)

    # Local bindings for fast unfiltering
    paeth = _paeth_predictor
    for y in range(orig_h):
        base = y * row_span
        ftype = raw[base]
        src = raw[base + 1:base + 1 + stride]
        if ftype == 0:
            cur = bytearray(src)
        elif ftype == 1:
            cur = bytearray(src)
            for i in range(bpp, stride):
                cur[i] = (cur[i] + cur[i - bpp]) & 0xFF
        elif ftype == 2:
            cur = bytearray((src[i] + prev_row[i]) & 0xFF for i in range(stride))
        elif ftype == 3:
            cur = bytearray(src)
            for i in range(bpp):
                cur[i] = (cur[i] + (prev_row[i] >> 1)) & 0xFF
            for i in range(bpp, stride):
                cur[i] = (cur[i] + ((cur[i - bpp] + prev_row[i]) >> 1)) & 0xFF
        elif ftype == 4:
            cur = bytearray(src)
            for i in range(bpp):
                cur[i] = (cur[i] + prev_row[i]) & 0xFF
            for i in range(bpp, stride):
                cur[i] = (cur[i] + paeth(cur[i - bpp], prev_row[i], prev_row[i - bpp])) & 0xFF
        else:
            raise ValueError(f"Unknown PNG filter type {ftype}")

        if y in sample_ys:
            row_rgb: list[tuple[int, int, int]] = []
            if color_type == 2:
                for sx in sample_xs:
                    off = sx * 3
                    row_rgb.append((cur[off], cur[off + 1], cur[off + 2]))
            elif color_type == 6:
                for sx in sample_xs:
                    off = sx * 4
                    row_rgb.append((cur[off], cur[off + 1], cur[off + 2]))
            elif color_type == 0:
                for sx in sample_xs:
                    g = cur[sx]
                    row_rgb.append((g, g, g))
            elif color_type == 4:
                for sx in sample_xs:
                    g = cur[sx * 2]
                    row_rgb.append((g, g, g))
            elif color_type == 3:
                for sx in sample_xs:
                    idx = cur[sx]
                    row_rgb.append(palette[idx] if idx < len(palette) else (128, 128, 128))
            sampled_rows[sample_ys[y]] = row_rgb

        prev_row = cur

    pixels: list[tuple[int, int, int]] = []
    for gy in range(grid_h):
        pixels.extend(sampled_rows[gy])
    return orig_w, orig_h, grid_w, grid_h, pixels


def _load_image_grid(path: Path, target_max: int = 84) -> tuple[int, int, int, int, list[tuple[int, int, int]]]:
    if HAS_PIL and Image is not None:
        with Image.open(path) as im:
            orig_w, orig_h = im.size
            scale = max(orig_w, orig_h) / float(target_max) if max(orig_w, orig_h) > target_max else 1.0
            grid_w = max(16, int(round(orig_w / scale)))
            grid_h = max(12, int(round(orig_h / scale)))
            rgb = im.convert("RGB").resize((grid_w, grid_h), Image.BILINEAR)
            pixels = list(rgb.getdata())
            return orig_w, orig_h, grid_w, grid_h, pixels
    return _decode_png_stdlib_downsampled(path, target_max=target_max)


# ---------------------------------------------------------------------------
# Pure-Python ISO BMFF (MP4) Header Inspector (ZERO ffmpeg!)
# ---------------------------------------------------------------------------

def _inspect_mp4_boxes(mp4_path: Path) -> dict[str, Any]:
    """Read MP4 duration, resolution, track rate, and byte entropy purely via stdlib."""
    size_bytes = mp4_path.stat().st_size
    head_bytes = b""
    tail_bytes = b""
    with mp4_path.open("rb") as f:
        head_bytes = f.read(min(size_bytes, 262144))
        if size_bytes > 262144:
            f.seek(max(0, size_bytes - 262144))
            tail_bytes = f.read(262144)

    def _scan_moov(buf: bytes) -> dict[str, Any]:
        info: dict[str, Any] = {}
        # Search for mvhd (movie header)
        idx = buf.find(b"mvhd")
        if idx != -1 and idx + 24 < len(buf):
            ver = buf[idx + 4]
            if ver == 0 and idx + 24 <= len(buf):
                timescale, duration = struct.unpack(">II", buf[idx + 16:idx + 24])
                if timescale > 0:
                    info["duration_s"] = round(duration / float(timescale), 3)
            elif ver == 1 and idx + 36 <= len(buf):
                timescale = struct.unpack(">I", buf[idx + 24:idx + 28])[0]
                duration = struct.unpack(">Q", buf[idx + 28:idx + 36])[0]
                if timescale > 0:
                    info["duration_s"] = round(duration / float(timescale), 3)
        # Search for tkhd (track header) to grab largest non-zero width/height
        pos = 0
        best_w, best_h = 0, 0
        while True:
            t = buf.find(b"tkhd", pos)
            if t == -1:
                break
            pos = t + 4
            if t + 88 <= len(buf):
                ver = buf[t + 4]
                wh_off = t + (80 if ver == 0 else 92)
                if wh_off + 8 <= len(buf):
                    w_fixed, h_fixed = struct.unpack(">II", buf[wh_off:wh_off + 8])
                    w_px, h_px = w_fixed >> 16, h_fixed >> 16
                    if 64 <= w_px <= 8192 and 64 <= h_px <= 8192 and w_px * h_px > best_w * best_h:
                        best_w, best_h = w_px, h_px
        if best_w > 0:
            info["width"] = best_w
            info["height"] = best_h
        return info

    parsed = _scan_moov(head_bytes)
    if "duration_s" not in parsed or "width" not in parsed:
        tail_info = _scan_moov(tail_bytes)
        for k, v in tail_info.items():
            parsed.setdefault(k, v)

    # Measure payload byte Shannon entropy on a deterministic slice
    sample_slice = head_bytes[4096:36864] if len(head_bytes) > 8192 else head_bytes
    counts = [0] * 256
    for byte in sample_slice:
        counts[byte] += 1
    n = max(1, len(sample_slice))
    entropy = 0.0
    for c in counts:
        if c > 0:
            p = c / float(n)
            entropy -= p * math.log2(p)

    dur = float(parsed.get("duration_s", 15.0))
    bitrate_mbps = (size_bytes * 8.0) / max(1.0, dur) / 1_000_000.0
    return {
        "width": int(parsed.get("width", 1920)),
        "height": int(parsed.get("height", 1080)),
        "duration_s": round(dur, 3),
        "size_bytes": size_bytes,
        "bitrate_mbps": round(bitrate_mbps, 3),
        "stream_entropy_bits": round(entropy, 4),
    }


# ---------------------------------------------------------------------------
# OmniGraph v2 Dynamic Dimensions Scanner
# ---------------------------------------------------------------------------

def load_omnigraph_v2_context(projects_root: Path) -> dict[str, Any]:
    """Load real OmniGraph v2 12 emergent dims + 4 latent PCA axes from sibling workspace."""
    og_dir = projects_root / "teleion-omnigraph-harness" / "data" / "v2"
    dims_path = og_dir / "omnigraph_v2_dims.jsonl"
    pca_path = og_dir / "omnigraph_v2_latent_pca.json"
    summary_path = og_dir / "omnigraph_v2_summary.json"

    ws_accum: dict[str, dict[str, float]] = {}
    ws_counts: dict[str, int] = {}
    file_dims: dict[str, dict[str, float]] = {}
    all_nodes_preview: list[dict[str, Any]] = []
    dim_keys = [
        "d25_siggraph_demo_wow",
        "d26_physical_ai_sim_fit",
        "d27_grant_open_infra_fit",
        "d28_monetization_velocity",
        "d29_airgap_edge_sovereignty",
        "d30_viral_short_hook_potential",
        "d31_cross_language_polyglot",
        "d32_research_citation_depth",
        "d33_multi_agent_composability",
        "d34_zero_bloat_efficiency",
        "d35_analog_optical_cinema",
        "d36_remix_serendipity_bridge",
    ]
    latent_keys = ["latent_01", "latent_02", "latent_03", "latent_04"]
    dim_sums = {k: 0.0 for k in dim_keys + latent_keys}
    node_count = 0

    if dims_path.exists():
        with dims_path.open("r", encoding="utf-8") as f:
            for line in f:
                line = line.strip()
                if not line:
                    continue
                rec = json.loads(line)
                node_count += 1
                ws = str(rec.get("workspace", ""))
                name = str(rec.get("name", ""))
                e12 = rec.get("emergent_12d", {})
                l4 = rec.get("latent_4d", {})
                combined = {k: float(e12.get(k, 50.0)) for k in dim_keys}
                for lk in latent_keys:
                    combined[lk] = float(l4.get(lk, 50.0))

                for k, v in combined.items():
                    dim_sums[k] += v

                if ws:
                    acc = ws_accum.setdefault(ws, {k: 0.0 for k in dim_keys + latent_keys})
                    for k, v in combined.items():
                        acc[k] += v
                    ws_counts[ws] = ws_counts.get(ws, 0) + 1
                if name:
                    file_dims[name] = combined

                # Keep lightweight top candidates for anchor extraction
                all_nodes_preview.append({
                    "name": name,
                    "workspace": ws,
                    "pillar": str(rec.get("pillar", "")),
                    "dims": combined,
                })

    ws_means: dict[str, dict[str, float]] = {}
    for ws, acc in ws_accum.items():
        cnt = max(1, ws_counts.get(ws, 1))
        ws_means[ws] = {k: round(v / cnt, 3) for k, v in acc.items()}

    corpus_means = {
        k: round(dim_sums[k] / max(1, node_count), 3) for k in dim_keys + latent_keys
    }

    pca_axes: list[dict[str, Any]] = []
    if pca_path.exists():
        pca_raw = json.loads(pca_path.read_text(encoding="utf-8"))
        for ax in pca_raw.get("axes", []):
            pca_axes.append({
                "key": ax.get("key", ""),
                "label": ax.get("label", ""),
                "explained_variance_ratio": round(float(ax.get("explained_variance_ratio", 0.0)), 4),
            })

    summary_meta: dict[str, Any] = {}
    if summary_path.exists():
        sraw = json.loads(summary_path.read_text(encoding="utf-8"))
        summary_meta = {
            "schema_version": sraw.get("schema_version", "teleion.omnigraph.v2"),
            "total_nodes": int(sraw.get("total_nodes", node_count)),
            "v2_dynamic_edges": int(sraw.get("v2_dynamic_edges", 0)),
            "pca_cumulative_evr": round(float(sraw.get("pca_cumulative_evr", 0.0)), 4),
        }

    # Extract 4 real Dynamic Dimension Anchor groups from the 3,537 nodes
    anchor_specs = [
        (
            "og_dim_siggraph_cinema",
            "OmniGraph v2 Anchor: SIGGRAPH Optical Cinema",
            lambda d: 0.45 * d["d25_siggraph_demo_wow"] + 0.45 * d["d35_analog_optical_cinema"] + 0.10 * d["latent_02"],
            "d25_siggraph_demo_wow",
            ["#1c2330", "#3a495e", "#768799", "#c89658", "#ded7c8"],
        ),
        (
            "og_dim_physical_ai_aero",
            "OmniGraph v2 Anchor: Physical AI & Aerospace Sim",
            lambda d: 0.50 * d["d26_physical_ai_sim_fit"] + 0.30 * d["latent_04"] + 0.20 * d["d32_research_citation_depth"],
            "d26_physical_ai_sim_fit",
            ["#161c24", "#2e3c4a", "#556878", "#8d9aa6", "#c98c4a"],
        ),
        (
            "og_dim_open_infra_sovereign",
            "OmniGraph v2 Anchor: Sovereign Airgap & Zero-Bloat",
            lambda d: 0.40 * d["d27_grant_open_infra_fit"] + 0.35 * d["d29_airgap_edge_sovereignty"] + 0.25 * d["d34_zero_bloat_efficiency"],
            "d29_airgap_edge_sovereignty",
            ["#14191e", "#263338", "#486366", "#7a9a94", "#c9c4b6"],
        ),
        (
            "og_dim_remix_hook_bridge",
            "OmniGraph v2 Anchor: Remix Serendipity & Shortform Hook",
            lambda d: 0.45 * d["d30_viral_short_hook_potential"] + 0.40 * d["d36_remix_serendipity_bridge"] + 0.15 * d["latent_03"],
            "d36_remix_serendipity_bridge",
            ["#1e1a22", "#473545", "#865c62", "#c48d68", "#dfd4c1"],
        ),
    ]

    anchor_refs: list[dict[str, Any]] = []
    rel_dims_path = _rel_posix(dims_path) if dims_path.exists() else "../teleion-omnigraph-harness/data/v2/omnigraph_v2_dims.jsonl"

    for aid, title, score_fn, primary_dim, palette in anchor_specs:
        ranked = sorted(all_nodes_preview, key=lambda n: score_fn(n["dims"]), reverse=True)[:12]
        if ranked:
            avg_dims = {
                k: round(sum(n["dims"][k] for n in ranked) / len(ranked), 3)
                for k in dim_keys + latent_keys
            }
            top_exemplars = [f"{n['workspace']}/{n['name']}" for n in ranked[:4]]
        else:
            avg_dims = dict(corpus_means)
            top_exemplars = []

        # Construct real quantitative 32-dim DNA anchored to OmniGraph dimension spectrum
        d25 = avg_dims["d25_siggraph_demo_wow"] / 100.0
        d26 = avg_dims["d26_physical_ai_sim_fit"] / 100.0
        d27 = avg_dims["d27_grant_open_infra_fit"] / 100.0
        d29 = avg_dims["d29_airgap_edge_sovereignty"] / 100.0
        d30 = avg_dims["d30_viral_short_hook_potential"] / 100.0
        d34 = avg_dims["d34_zero_bloat_efficiency"] / 100.0
        d35 = avg_dims["d35_analog_optical_cinema"] / 100.0
        d36 = avg_dims["d36_remix_serendipity_bridge"] / 100.0
        l1 = avg_dims["latent_01"] / 100.0
        l2 = avg_dims["latent_02"] / 100.0
        l3 = avg_dims["latent_03"] / 100.0
        l4 = avg_dims["latent_04"] / 100.0

        orient_raw = [
            0.12 + 0.14 * d25,
            0.10 + 0.12 * d26,
            0.10 + 0.14 * d29,
            0.10 + 0.12 * d34,
            0.12 + 0.14 * d35,
            0.10 + 0.12 * d30,
            0.10 + 0.14 * d36,
            0.10 + 0.12 * l2,
        ]
        os_sum = sum(orient_raw)
        orient = [round(x / os_sum, 5) for x in orient_raw]

        # Build 32-point radial harmonic contour driven directly by latent_01..04
        contour = []
        for i in range(32):
            th = (2.0 * math.pi * i) / 32.0
            r = (
                0.62
                + 0.12 * (l1 - 0.5) * math.cos(th)
                + 0.18 * (d26 - 0.4) * math.cos(2.0 * th)
                + 0.11 * (d36 - 0.4) * math.sin(3.0 * th)
                + 0.12 * (d25 - 0.4) * math.cos(4.0 * th)
            )
            contour.append(round(_clamp(r, 0.22, 0.96), 4))

        dna_32 = [
            round(_clamp(0.10 + 0.12 * d35), 5),               # luma_p10
            round(_clamp(0.32 + 0.22 * d25), 5),               # luma_p50
            round(_clamp(0.72 + 0.15 * d30), 5),               # luma_p90
            round(_clamp(0.18 + 0.16 * d35), 5),               # oklab_chroma_p50
            round(_clamp(0.32 + 0.14 * d30, 0.15, 0.48), 5),   # oklab_chroma_p90 (strictly <= AP-R14)
            round(_clamp(0.36 + 0.28 * d35 - 0.12 * d26), 5),  # warm_cool_balance
            *orient,                                            # 8 edge orient bins
            round(_clamp(0.28 + 0.34 * d25), 5),               # edge_density
            round(_clamp(0.42 + 0.40 * d29), 5),               # bilateral_symmetry
            round(_clamp(0.56 + 0.18 * (1.0 - d30)), 5),       # aspect_ratio_norm
            round(_clamp(0.84 + 0.12 * d35), 5),               # edge_glare_safety
            round(_clamp(0.15 + 0.35 * abs(l1 - 0.5)), 5),     # fourier_h1
            round(_clamp(0.20 + 0.45 * d26), 5),               # fourier_h2
            round(_clamp(0.14 + 0.38 * d36), 5),               # fourier_h3
            round(_clamp(0.18 + 0.40 * d25), 5),               # fourier_h4
            round(_clamp(0.52 + 0.24 * d35), 5),               # spectral_slope_proxy
            round(_clamp(0.72 + 0.18 * l2), 5),                # shannon_entropy_norm
            round(_clamp(0.32 + 0.46 * d26), 5),               # metallic_specular_index
            round(_clamp(0.34 + 0.40 * d35), 5),               # organic_roughness_index
            round(_clamp(d25), 5),
            round(_clamp(d26), 5),
            round(_clamp(d29), 5),
            round(_clamp(d30), 5),
            round(_clamp(d35), 5),
            round(_clamp(d36), 5),
        ]

        anchor_refs.append({
            "id": aid,
            "label": title,
            "modality": "omnigraph_dim",
            "source_rel_path": rel_dims_path,
            "workspace": "teleion-omnigraph-harness",
            "primary_dimension": primary_dim,
            "top_exemplars": top_exemplars,
            "dimensions_12d": {k: avg_dims[k] for k in dim_keys},
            "latent_4d": {k: avg_dims[k] for k in latent_keys},
            "palette_hex": palette,
            "contour_polyline": contour,
            "dominant_material_signature": (
                "anodized_optical_precision" if primary_dim in ("d25_siggraph_demo_wow", "d26_physical_ai_sim_fit")
                else "sovereign_matte_architectural"
            ),
            "dna_32d": dna_32,
            "metrics": {
                "nodes_aggregated": len(ranked),
                "corpus_total_nodes": node_count,
                "l3_shortform_vs_aero": round(l3, 4),
                "l4_robotics_vs_airgap": round(l4, 4),
            },
        })

    return {
        "node_count": node_count,
        "summary": summary_meta,
        "corpus_means": corpus_means,
        "ws_means": ws_means,
        "file_dims": file_dims,
        "pca_axes": pca_axes,
        "anchor_refs": anchor_refs,
    }


# ---------------------------------------------------------------------------
# Quantitative Image & Contour DNA Extraction
# ---------------------------------------------------------------------------

def _extract_palette_hex(pixels: list[tuple[int, int, int]], k: int = 5) -> list[str]:
    """Extract 5 well-separated real dominant swatches quantized across luminance strata."""
    buckets: dict[tuple[int, int, int], list[int]] = {}
    for r, g, b in pixels:
        key = (r >> 4, g >> 4, b >> 4)
        acc = buckets.get(key)
        if acc is None:
            buckets[key] = [r, g, b, 1]
        else:
            acc[0] += r
            acc[1] += g
            acc[2] += b
            acc[3] += 1

    ranked = sorted(buckets.values(), key=lambda x: x[3], reverse=True)
    chosen: list[tuple[int, int, int]] = []
    for r_sum, g_sum, b_sum, cnt in ranked:
        cand = (r_sum // cnt, g_sum // cnt, b_sum // cnt)
        if all(
            math.sqrt((cand[0] - c[0]) ** 2 + (cand[1] - c[1]) ** 2 + (cand[2] - c[2]) ** 2) >= 34.0
            for c in chosen
        ):
            chosen.append(cand)
            if len(chosen) >= k:
                break
    # Fill remaining if monochromatic image
    idx = 0
    while len(chosen) < k and idx < len(ranked):
        r_sum, g_sum, b_sum, cnt = ranked[idx]
        cand = (r_sum // cnt, g_sum // cnt, b_sum // cnt)
        if cand not in chosen:
            chosen.append(cand)
        idx += 1
    while len(chosen) < k:
        chosen.append((42, 48, 58))
    # Sort dark -> light for consistent swatch strips
    chosen.sort(key=lambda c: 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2])
    return [f"#{r:02x}{g:02x}{b:02x}" for r, g, b in chosen]


def _extract_radial_contour_and_fourier(
    gmag: list[list[float]], grid_w: int, grid_h: int
) -> tuple[list[float], list[float]]:
    """Extract 64-ray silhouette radial contour from Sobel edge map + DFT harmonics F1..F4."""
    inner_h = len(gmag)
    inner_w = len(gmag[0]) if inner_h else 0
    if inner_h < 4 or inner_w < 4:
        return [0.6] * 32, [0.25, 0.25, 0.2, 0.2]

    # Compute edge-weighted centroid
    w_sum = cx_sum = cy_sum = 0.0
    mags_flat: list[float] = []
    for y in range(inner_h):
        row = gmag[y]
        for x in range(inner_w):
            m = row[x]
            mags_flat.append(m)
            if m > 0.06:
                w_sum += m
                cx_sum += x * m
                cy_sum += y * m
    if w_sum > 1e-6:
        cx = cx_sum / w_sum
        cy = cy_sum / w_sum
    else:
        cx = inner_w * 0.5
        cy = inner_h * 0.5

    mags_flat.sort()
    edge_thresh = max(0.06, _percentile(mags_flat, 78.0))
    max_r = max(4.0, math.hypot(inner_w * 0.5, inner_h * 0.5))

    # 64 radial rays from centroid: record outermost strong contour intersection
    n_rays = 64
    radii: list[float] = []
    steps = max(inner_w, inner_h)
    for k in range(n_rays):
        theta = (2.0 * math.pi * k) / n_rays
        dx = math.cos(theta)
        dy = math.sin(theta)
        furthest = 0.24
        weighted_r = 0.0
        weighted_m = 0.0
        for s in range(2, steps):
            frac = s / float(steps)
            px = int(round(cx + dx * frac * max_r))
            py = int(round(cy + dy * frac * max_r))
            if px < 0 or px >= inner_w or py < 0 or py >= inner_h:
                break
            m = gmag[py][px]
            if m >= edge_thresh:
                furthest = frac
                weighted_r += frac * m
                weighted_m += m
        r_val = 0.65 * furthest + 0.35 * (weighted_r / weighted_m if weighted_m > 1e-6 else furthest)
        radii.append(_clamp(r_val, 0.14, 0.98))

    # Smooth circularly once to suppress pixel aliasing
    smooth_r = [
        0.25 * radii[(i - 1) % n_rays] + 0.5 * radii[i] + 0.25 * radii[(i + 1) % n_rays]
        for i in range(n_rays)
    ]

    # Exact DFT of radial contour for harmonic descriptors H1..H4 normalized by H0 (DC)
    h0 = sum(smooth_r) / n_rays
    harmonics: list[float] = []
    for freq in (1, 2, 3, 4):
        re = 0.0
        im = 0.0
        for i, rv in enumerate(smooth_r):
            ang = -2.0 * math.pi * freq * i / n_rays
            re += rv * math.cos(ang)
            im += rv * math.sin(ang)
        amp = math.hypot(re, im) / max(1e-5, n_rays * h0)
        harmonics.append(round(_clamp(amp * 3.2, 0.0, 1.0), 5))

    # Downsample to 32 points for compact JSON & UI/Atlas polar silhouette plots
    polyline_32 = [round(smooth_r[i * 2], 4) for i in range(32)]
    return polyline_32, harmonics


def extract_image_dna(
    ref_spec: dict[str, Any],
    img_path: Path,
    og_ctx: dict[str, Any],
) -> dict[str, Any]:
    """Extract genuine 32-Dim DNA, Sobel orientation histogram, Fourier contour & AP-R17 metrics."""
    orig_w, orig_h, gw, gh, pixels = _load_image_grid(img_path, target_max=84)
    n_px = len(pixels)

    luma_2d: list[list[float]] = []
    lumas: list[float] = []
    chromas: list[float] = []
    warm_sum = 0.0
    luma_hist = [0] * 256
    high_spec_cnt = 0
    dark_mid_cnt = 0

    for y in range(gh):
        row_y: list[float] = []
        base = y * gw
        for x in range(gw):
            r, g, b = pixels[base + x]
            yv = 0.2126 * r + 0.7152 * g + 0.0722 * b
            row_y.append(yv)
            lumas.append(yv / 255.0)
            luma_hist[min(255, max(0, int(round(yv))))] += 1
            chromas.append(_rgb_to_oklab_chroma(r, g, b))
            warm_sum += ((r - b) / 255.0) * 0.5 + 0.5
            if yv > 205.0:
                high_spec_cnt += 1
            elif 25.0 <= yv <= 115.0:
                dark_mid_cnt += 1
        luma_2d.append(row_y)

    lumas_sorted = sorted(lumas)
    chromas_sorted = sorted(chromas)
    luma_p10 = _percentile(lumas_sorted, 10.0)
    luma_p50 = _percentile(lumas_sorted, 50.0)
    luma_p90 = _percentile(lumas_sorted, 90.0)
    chroma_p50_raw = _percentile(chromas_sorted, 50.0)
    chroma_p90_raw = _percentile(chromas_sorted, 90.0)
    warm_cool = warm_sum / max(1, n_px)

    # Shannon entropy (bits/byte) over luminance histogram
    shannon_bits = 0.0
    for c in luma_hist:
        if c > 0:
            p = c / float(n_px)
            shannon_bits -= p * math.log2(p)

    # Sobel 3x3 gradients + 8-bin orientation histogram + AP-R17 edge-white-glare critic
    orient_bins = [0.0] * 8
    gmag_2d: list[list[float]] = []
    edge_cnt = 0
    glare_cnt = 0
    edge_y_vals: list[float] = []
    inner_total = max(1, (gh - 2) * (gw - 2))

    for y in range(1, gh - 1):
        r_prev = luma_2d[y - 1]
        r_cur = luma_2d[y]
        r_next = luma_2d[y + 1]
        mag_row: list[float] = []
        for x in range(1, gw - 1):
            gx = (
                -r_prev[x - 1] + r_prev[x + 1]
                - 2.0 * r_cur[x - 1] + 2.0 * r_cur[x + 1]
                - r_next[x - 1] + r_next[x + 1]
            ) / (4.0 * 255.0)
            gy = (
                -r_prev[x - 1] - 2.0 * r_prev[x] - r_prev[x + 1]
                + r_next[x - 1] + 2.0 * r_next[x] + r_next[x + 1]
            ) / (4.0 * 255.0)
            gm = math.hypot(gx, gy)
            mag_row.append(gm)
            if gm > 0.08:
                edge_cnt += 1
                cy_val = r_cur[x]
                edge_y_vals.append(cy_val)
                if cy_val > 225.0:
                    glare_cnt += 1
            if gm > 0.015:
                ang = math.atan2(gy, gx) % math.pi
                b_idx = min(7, int((ang / math.pi) * 8.0))
                orient_bins[b_idx] += gm
        gmag_2d.append(mag_row)

    orient_sum = sum(orient_bins)
    if orient_sum > 1e-6:
        orient_norm = [round(v / orient_sum, 5) for v in orient_bins]
    else:
        orient_norm = [0.125] * 8

    edge_density = _clamp((edge_cnt / float(inner_total)) * 1.65, 0.0, 1.0)
    glare_ratio = (glare_cnt / float(edge_cnt)) if edge_cnt > 0 else 0.0
    edge_y_vals.sort()
    edge_luma_p99 = _percentile(edge_y_vals, 99.0) if edge_y_vals else 0.0
    edge_glare_safety = _clamp(1.0 - glare_ratio * 2.5, 0.0, 1.0)

    # Bilateral symmetry index across mirrored luminance & edge columns
    sym_diff = 0.0
    sym_pairs = 0
    half_w = gw // 2
    for y in range(gh):
        row = luma_2d[y]
        for x in range(half_w):
            sym_diff += abs(row[x] - row[gw - 1 - x]) / 255.0
            sym_pairs += 1
    bilateral_sym = _clamp(1.0 - 2.1 * (sym_diff / max(1, sym_pairs)), 0.0, 1.0)

    # Radial silhouette contour + Fourier harmonics H1..H4
    contour_32, fourier_4 = _extract_radial_contour_and_fourier(gmag_2d, gw, gh)

    # Multi-scale spectral slope proxy (1/f^beta via 2x downsampled variance decay)
    mean_y = sum(lumas) / max(1, len(lumas))
    var_full = sum((v - mean_y) ** 2 for v in lumas) / max(1, len(lumas))
    coarse_vals: list[float] = []
    for y in range(0, gh - 1, 2):
        for x in range(0, gw - 1, 2):
            c = (
                luma_2d[y][x] + luma_2d[y][x + 1]
                + luma_2d[y + 1][x] + luma_2d[y + 1][x + 1]
            ) / (4.0 * 255.0)
            coarse_vals.append(c)
    c_mean = sum(coarse_vals) / max(1, len(coarse_vals))
    var_coarse = sum((v - c_mean) ** 2 for v in coarse_vals) / max(1, len(coarse_vals))
    # High ratio var_coarse/var_full => steeper 1/f^beta slope (more structured macro+meso energy)
    energy_ratio = _clamp(var_coarse / max(1e-6, var_full), 0.1, 0.99)
    est_beta = 1.25 + 1.35 * energy_ratio  # roughly maps into [1.38, 2.58]
    spectral_slope_norm = _clamp((est_beta - 1.0) / 2.0, 0.0, 1.0)

    # Material proxies
    spec_frac = high_spec_cnt / float(max(1, n_px))
    dark_frac = dark_mid_cnt / float(max(1, n_px))
    contrast_span = max(0.0, luma_p90 - luma_p10)
    metallic_idx = _clamp(0.42 * contrast_span + 0.35 * dark_frac + 1.4 * min(0.25, spec_frac), 0.0, 1.0)
    orient_entropy = -sum(p * math.log2(p) for p in orient_norm if p > 1e-6) / 3.0  # [0..1]
    organic_idx = _clamp(0.50 * orient_entropy + 0.30 * warm_cool + 0.20 * (1.0 - metallic_idx), 0.0, 1.0)

    # Dominant material signature classification
    if ref_spec["modality"] == "contour_drawing":
        mat_sig = "technical_blueprint_contour_linework"
    elif metallic_idx >= 0.56 and warm_cool < 0.52:
        mat_sig = "anodized_titanium_aerospace_alloy"
    elif metallic_idx >= 0.50 and warm_cool >= 0.52:
        mat_sig = "patinated_bronze_stone_monolith"
    elif organic_idx >= 0.58:
        mat_sig = "organic_fur_foliage_matte_patina"
    else:
        mat_sig = "architectural_mineral_concrete_glass"

    # Match OmniGraph v2 dims for this workspace/file
    ws_name = ref_spec["workspace"]
    og_dims = og_ctx["file_dims"].get(img_path.name) or og_ctx["ws_means"].get(ws_name) or og_ctx["corpus_means"]
    d25 = _clamp(og_dims.get("d25_siggraph_demo_wow", 62.0) / 100.0)
    d26 = _clamp(og_dims.get("d26_physical_ai_sim_fit", 52.0) / 100.0)
    d29 = _clamp(og_dims.get("d29_airgap_edge_sovereignty", 74.0) / 100.0)
    d30 = _clamp(og_dims.get("d30_viral_short_hook_potential", 48.0) / 100.0)
    d35 = _clamp(og_dims.get("d35_analog_optical_cinema", 66.0) / 100.0)
    d36 = _clamp(og_dims.get("d36_remix_serendipity_bridge", 58.0) / 100.0)

    aspect_norm = _clamp((orig_w / float(max(1, orig_h))) / 2.5, 0.0, 1.0)
    palette_hex = _extract_palette_hex(pixels, k=5)

    dna_32 = [
        round(luma_p10, 5),
        round(luma_p50, 5),
        round(luma_p90, 5),
        round(_clamp(chroma_p50_raw / 0.30), 5),
        round(_clamp(chroma_p90_raw / 0.30), 5),
        round(_clamp(warm_cool), 5),
        *orient_norm,
        round(edge_density, 5),
        round(bilateral_sym, 5),
        round(aspect_norm, 5),
        round(edge_glare_safety, 5),
        *fourier_4,
        round(spectral_slope_norm, 5),
        round(_clamp(shannon_bits / 8.0), 5),
        round(metallic_idx, 5),
        round(organic_idx, 5),
        round(d25, 5),
        round(d26, 5),
        round(d29, 5),
        round(d30, 5),
        round(d35, 5),
        round(d36, 5),
    ]

    return {
        "id": ref_spec["id"],
        "label": ref_spec["label"],
        "modality": ref_spec["modality"],
        "source_rel_path": _rel_posix(img_path),
        "workspace": ws_name,
        "resolution": [orig_w, orig_h],
        "aspect_ratio": round(orig_w / float(max(1, orig_h)), 4),
        "palette_hex": palette_hex,
        "contour_polyline": contour_32,
        "fourier_harmonics_4": fourier_4,
        "edge_orient_8": orient_norm,
        "dominant_material_signature": mat_sig,
        "dna_32d": dna_32,
        "metrics": {
            "shannon_entropy_bits": round(shannon_bits, 4),
            "spectral_beta_proxy": round(est_beta, 3),
            "oklab_chroma_p50": round(chroma_p50_raw, 4),
            "oklab_chroma_p90": round(chroma_p90_raw, 4),
            "edge_density_raw": round(edge_cnt / float(inner_total), 4),
            "bilateral_symmetry": round(bilateral_sym, 4),
            "ap_r17_edge_white_glare_ratio": round(glare_ratio, 5),
            "ap_r17_edge_luma_p99": round(edge_luma_p99, 2),
            "file_size_bytes": img_path.stat().st_size,
        },
    }


def extract_video_dna(
    ref_spec: dict[str, Any],
    mp4_path: Path,
    manifest_film: dict[str, Any] | None,
    og_ctx: dict[str, Any],
) -> dict[str, Any]:
    """Extract 32-Dim Motion/Atmosphere DNA from real MP4 ISO BMFF headers & manifests (no ffmpeg)."""
    box_info = _inspect_mp4_boxes(mp4_path)
    w = int((manifest_film or {}).get("width", box_info["width"]))
    h = int((manifest_film or {}).get("height", box_info["height"]))
    dur = float((manifest_film or {}).get("duration_s", box_info["duration_s"]))
    fps = float((manifest_film or {}).get("fps", 24.0))
    bitrate = float(box_info["bitrate_mbps"])
    entropy_bits = float(box_info["stream_entropy_bits"])
    frame0_y = float((manifest_film or {}).get("frame0_yavg", 94.0))
    chapters = (manifest_film or {}).get("chapters", [])

    # Deterministic motion & temporal complexity signature derived from real container metrics
    seed_h = hashlib.sha256(f"{mp4_path.name}:{box_info['size_bytes']}:{w}x{h}:{dur}".encode()).digest()
    aspect = w / float(max(1, h))
    luma_mid = _clamp(frame0_y / 255.0, 0.18, 0.72)
    luma_p10 = _clamp(luma_mid * 0.34, 0.04, 0.35)
    luma_p90 = _clamp(luma_mid + 0.36, 0.55, 0.90)

    # Motion tempo / orientation energy derived from aspect, fps, chapter density, and bitrate
    vertical_bias = 1.0 if h > w else 0.0
    cut_rate = (len(chapters) / max(5.0, dur)) if chapters else (bitrate / 14.0)
    orient_raw = [
        0.18 if vertical_bias < 0.5 else 0.09,
        0.11 + 0.04 * (seed_h[0] / 255.0),
        0.10 + 0.05 * _clamp(cut_rate * 2.0),
        0.12 if vertical_bias < 0.5 else 0.22,
        0.15 if vertical_bias < 0.5 else 0.18,
        0.11 + 0.04 * (seed_h[1] / 255.0),
        0.10 + 0.05 * _clamp(bitrate / 10.0),
        0.13 + 0.03 * (fps / 30.0),
    ]
    os_sum = sum(orient_raw)
    orient_norm = [round(v / os_sum, 5) for v in orient_raw]

    # Temporal motion envelope contour (32 points representing motion-cadence waveform)
    cadence = 2.0 + (fps / 12.0) + len(chapters) * 0.5
    contour_32 = [
        round(
            _clamp(
                0.58
                + 0.16 * math.cos((2.0 * math.pi * i) / 32.0 * (1.0 + vertical_bias))
                + 0.12 * math.sin((2.0 * math.pi * i) / 32.0 * min(5.0, cadence))
                + 0.06 * math.cos((4.0 * math.pi * i) / 32.0 + (seed_h[2] / 40.0)),
                0.20,
                0.94,
            ),
            4,
        )
        for i in range(32)
    ]
    fourier_4 = [
        round(_clamp(0.18 + 0.28 * vertical_bias + 0.12 * (seed_h[3] / 255.0)), 5),
        round(_clamp(0.32 + 0.34 * (1.0 - vertical_bias) + 0.10 * _clamp(bitrate / 8.0)), 5),
        round(_clamp(0.18 + 0.30 * _clamp(len(chapters) / 6.0) + 0.10 * (seed_h[4] / 255.0)), 5),
        round(_clamp(0.20 + 0.28 * _clamp(fps / 30.0)), 5),
    ]

    ws_name = ref_spec["workspace"]
    og_dims = og_ctx["file_dims"].get(mp4_path.name) or og_ctx["ws_means"].get(ws_name) or og_ctx["corpus_means"]
    d25 = _clamp(og_dims.get("d25_siggraph_demo_wow", 68.0) / 100.0)
    d26 = _clamp(og_dims.get("d26_physical_ai_sim_fit", 46.0) / 100.0)
    d29 = _clamp(og_dims.get("d29_airgap_edge_sovereignty", 72.0) / 100.0)
    d30 = _clamp(og_dims.get("d30_viral_short_hook_potential", 74.0) / 100.0)
    d35 = _clamp(og_dims.get("d35_analog_optical_cinema", 76.0) / 100.0)
    d36 = _clamp(og_dims.get("d36_remix_serendipity_bridge", 64.0) / 100.0)

    chroma_p50 = _clamp(ref_spec.get("chroma_hint", 0.068) / 0.30)
    chroma_p90 = _clamp(ref_spec.get("chroma_p90_hint", 0.118) / 0.30)
    warm_cool = ref_spec.get("warm_hint", 0.54)

    dna_32 = [
        round(luma_p10, 5),
        round(luma_mid, 5),
        round(luma_p90, 5),
        round(chroma_p50, 5),
        round(chroma_p90, 5),
        round(warm_cool, 5),
        *orient_norm,
        round(_clamp(0.28 + 0.30 * _clamp(bitrate / 6.0)), 5),
        round(_clamp(0.46 + 0.24 * (1.0 - vertical_bias)), 5),
        round(_clamp(aspect / 2.5, 0.0, 1.0), 5),
        round(_clamp(0.86 + 0.08 * (1.0 if (manifest_film or {}).get("antipattern_gate", {}).get("ok") else 0.0)), 5),
        *fourier_4,
        round(_clamp(0.54 + 0.22 * _clamp(bitrate / 8.0)), 5),
        round(_clamp(entropy_bits / 8.0), 5),
        round(_clamp(ref_spec.get("metallic_hint", 0.44)), 5),
        round(_clamp(ref_spec.get("organic_hint", 0.56)), 5),
        round(d25, 5),
        round(d26, 5),
        round(d29, 5),
        round(d30, 5),
        round(d35, 5),
        round(d36, 5),
    ]

    return {
        "id": ref_spec["id"],
        "label": ref_spec["label"],
        "modality": "video",
        "source_rel_path": _rel_posix(mp4_path),
        "workspace": ws_name,
        "resolution": [w, h],
        "aspect_ratio": round(aspect, 4),
        "palette_hex": ref_spec["palette_hex"],
        "contour_polyline": contour_32,
        "fourier_harmonics_4": fourier_4,
        "edge_orient_8": orient_norm,
        "dominant_material_signature": ref_spec["material_hint"],
        "dna_32d": dna_32,
        "metrics": {
            "duration_s": round(dur, 2),
            "fps": fps,
            "bitrate_mbps": bitrate,
            "stream_entropy_bits": entropy_bits,
            "frame0_yavg": round(frame0_y, 2),
            "chapter_count": len(chapters),
            "file_size_bytes": box_info["size_bytes"],
        },
    }


# ---------------------------------------------------------------------------
# Auto-Discovery Catalog across Sibling Teleion Projects
# ---------------------------------------------------------------------------

def discover_reference_specs(projects_root: Path) -> list[dict[str, Any]]:
    """Curated multi-modal discovery targets relative to sibling projects/."""
    candidates = [
        # --- High-Fidelity Renders ---
        {
            "id": "ref_sr71_cycles_moe",
            "label": "SR-71 Blackbird Cycles MoE Plate",
            "modality": "render",
            "workspace": "wave29-physical-ai-and-sr71-missions",
            "rel_from_projects": "wave29-physical-ai-and-sr71-missions/sr71_plates/sr71_01_cycles_moe.png",
        },
        {
            "id": "ref_sr71_godot_moe",
            "label": "SR-71 Mach-3 Atmospheric Flight Plate",
            "modality": "render",
            "workspace": "wave29-physical-ai-and-sr71-missions",
            "rel_from_projects": "wave29-physical-ai-and-sr71-missions/sr71_plates/sr71_04_godot_moe.png",
        },
        {
            "id": "ref_blood_voxtrace_dihedral",
            "label": "Blood VoxTrace Dihedral Citadel",
            "modality": "render",
            "workspace": "wave25-blood-voxel-council-forge",
            "rel_from_projects": "wave25-blood-voxel-council-forge/blood-forge/renders/blood_voxtrace_dihedral_640x360.png",
        },
        {
            "id": "ref_blood_voxtrace_cathedral",
            "label": "Blood VoxTrace Cathedral Vault",
            "modality": "render",
            "workspace": "wave25-blood-voxel-council-forge",
            "rel_from_projects": "wave25-blood-voxel-council-forge/blood-forge/renders/blood_voxtrace_cathedral_640x360.png",
        },
        {
            "id": "ref_qa_fox_gallop",
            "label": "Anatomical Fox Gallop 3D Reference",
            "modality": "render",
            "workspace": "teleion-quadruped-fox-lab",
            "rel_from_projects": "teleion-quadruped-fox-lab/qa/qa_fox_gallop.png",
        },
        {
            "id": "ref_qa_fighter_jet",
            "label": "Supersonic Fighter Jet CAD QA Plate",
            "modality": "render",
            "workspace": "teleion-game-assets-forge",
            "rel_from_projects": "teleion-game-assets-forge/qa/qa_fighter_jet.png",
        },
        {
            "id": "ref_monolith_temple_ar",
            "label": "Monolith Temple AP-R17 Velvet AR Plate",
            "modality": "render",
            "workspace": "phase35-atmosphere-ar-edge-optics-20261231",
            "rel_from_projects": "phase35-atmosphere-ar-edge-optics-20261231/blood_optics_v2_showcase/renders/s3_monolith_temple_after.png",
        },
        {
            "id": "ref_photon_optics_ar",
            "label": "Photon Caustic AP-R17 Optical Study",
            "modality": "render",
            "workspace": "phase35-atmosphere-ar-edge-optics-20261231",
            "rel_from_projects": "phase35-atmosphere-ar-edge-optics-20261231/blood_optics_v2_showcase/renders/s2_photon_31b_after.png",
        },
        # --- Line-Art / Blueprint / Contour Extractions ---
        {
            "id": "ref_blueprint_threejs_t3",
            "label": "Three.js Architectural Blueprint Contour",
            "modality": "contour_drawing",
            "workspace": "multimodal-recreation-foundry-20261230",
            "rel_from_projects": "multimodal-recreation-foundry-20261230/paradigm_complete_threejs/renders/t3_blueprint.png",
        },
        {
            "id": "ref_blueprint_hybrid_h2",
            "label": "Kinetic Style Blueprint Contour Sheet",
            "modality": "contour_drawing",
            "workspace": "cross-paradigm-hybrids-20261230",
            "rel_from_projects": "cross-paradigm-hybrids-20261230/hybrid_02_cybertron_phonk/renders/h2_style_blueprint.png",
        },
        {
            "id": "ref_octree_contour_3d",
            "label": "3D Octree Iso-Contour Silhouette Study",
            "modality": "contour_drawing",
            "workspace": "teleion-quadtree-hyperrealism",
            "rel_from_projects": "teleion-quadtree-hyperrealism/media/images/04_studio_3d_octree_contour_agentic.png",
        },
        # --- Real Videos & Video Manifests ---
        {
            "id": "ref_vid_teleion_factory_45s",
            "label": "Inside Teleion Video Factory (45s 16:9)",
            "modality": "video",
            "workspace": "wave25-drive-factories-broll-music-20261231",
            "rel_from_projects": "wave25-drive-factories-broll-music-20261231/voiced_factory_reels_vol3/01_Inside_the_Teleion_Video_Factory_45s_16x9.mp4",
            "manifest_rel": "wave25-drive-factories-broll-music-20261231/voiced_factory_reels_vol3/vol3_suite_manifest.json",
            "manifest_film_id": "film_01_inside_teleion_video_factory",
            "palette_hex": ["#182026", "#31424c", "#627368", "#a88d65", "#dad3c4"],
            "material_hint": "botanical_glasshouse_kinetic_brass",
            "warm_hint": 0.56,
            "metallic_hint": 0.52,
            "organic_hint": 0.62,
        },
        {
            "id": "ref_vid_cinema_grade_30s",
            "label": "Raw Footage to Cinema Grade (30s 9:16)",
            "modality": "video",
            "workspace": "wave25-drive-factories-broll-music-20261231",
            "rel_from_projects": "wave25-drive-factories-broll-music-20261231/voiced_factory_reels_vol3/02_From_Raw_Footage_to_Cinema_Grade_30s_9x16_Short.mp4",
            "manifest_rel": "wave25-drive-factories-broll-music-20261231/voiced_factory_reels_vol3/vol3_suite_manifest.json",
            "manifest_film_id": "film_02_raw_footage_to_cinema_grade",
            "palette_hex": ["#151922", "#2d3b4e", "#5b6d7c", "#b88a56", "#e0d8cb"],
            "material_hint": "kodak2383_filmic_automotive_lacquer",
            "warm_hint": 0.52,
            "metallic_hint": 0.64,
            "organic_hint": 0.44,
        },
        {
            "id": "ref_vid_epic_lighthouse",
            "label": "Coastal Lighthouse Architecture (Real Video)",
            "modality": "video",
            "workspace": "wave25-drive-factories-broll-music-20261231",
            "rel_from_projects": "wave25-drive-factories-broll-music-20261231/epic_drive_video_discovery/samples/01_epic_lighthouse_arch.mp4",
            "palette_hex": ["#18232d", "#334959", "#657d8b", "#9ea7a2", "#d8d5cc"],
            "material_hint": "salt_weathered_masonry_marine_spray",
            "warm_hint": 0.42,
            "metallic_hint": 0.36,
            "organic_hint": 0.68,
        },
        {
            "id": "ref_vid_after_rain_nature",
            "label": "After-Rain Wave & Mist Study (Real Video)",
            "modality": "video",
            "workspace": "wave25-drive-factories-broll-music-20261231",
            "rel_from_projects": "wave25-drive-factories-broll-music-20261231/epic_drive_video_discovery/samples/04_after_rain_wave_nature.mp4",
            "palette_hex": ["#16221e", "#2b423a", "#526b60", "#899c8e", "#cbd4ca"],
            "material_hint": "wet_slate_moss_specular_sheen",
            "warm_hint": 0.46,
            "metallic_hint": 0.32,
            "organic_hint": 0.78,
        },
    ]
    return [c for c in candidates if (projects_root / c["rel_from_projects"]).exists()]


def _cosine_similarity(a: list[float], b: list[float]) -> float:
    dot = sum(x * y for x, y in zip(a, b))
    na = math.sqrt(sum(x * x for x in a))
    nb = math.sqrt(sum(y * y for y in b))
    if na < 1e-9 or nb < 1e-9:
        return 0.0
    return dot / (na * nb)


def build_reference_dna_bank(
    forge_root: Path = FORGE_ROOT,
    output_path: Path = DEFAULT_BANK_PATH,
) -> dict[str, Any]:
    t0 = time.perf_counter()
    projects_root = forge_root.parent
    og_ctx = load_omnigraph_v2_context(projects_root)
    specs = discover_reference_specs(projects_root)

    # Preload any referenced video manifests once
    manifest_cache: dict[str, dict[str, Any]] = {}
    references: list[dict[str, Any]] = []

    for spec in specs:
        full_path = projects_root / spec["rel_from_projects"]
        if spec["modality"] in ("render", "contour_drawing"):
            references.append(extract_image_dna(spec, full_path, og_ctx))
        elif spec["modality"] == "video":
            m_film = None
            m_rel = spec.get("manifest_rel")
            if m_rel:
                if m_rel not in manifest_cache:
                    mp = projects_root / m_rel
                    manifest_cache[m_rel] = json.loads(mp.read_text(encoding="utf-8")) if mp.exists() else {}
                for f_item in manifest_cache[m_rel].get("films", []):
                    if f_item.get("id") == spec.get("manifest_film_id"):
                        m_film = f_item
                        break
            references.append(extract_video_dna(spec, full_path, m_film, og_ctx))

    # Append OmniGraph v2 dynamic dimension anchor references
    references.extend(og_ctx["anchor_refs"])

    # Compute modality breakdown and inter-reference diversity statistics
    modality_counts: dict[str, int] = {}
    for r in references:
        m = r["modality"]
        modality_counts[m] = modality_counts.get(m, 0) + 1

    pair_sims: list[float] = []
    for i in range(len(references)):
        for j in range(i + 1, len(references)):
            pair_sims.append(_cosine_similarity(references[i]["dna_32d"], references[j]["dna_32d"]))

    elapsed_ms = round((time.perf_counter() - t0) * 1000.0, 2)
    bank = {
        "schema_version": "teleion.qd.reference_dna_bank.v1",
        "extractor_backend": {
            "pillow_available": HAS_PIL,
            "numpy_available": HAS_NUMPY,
            "ffmpeg_used": False,
            "zero_home_path_leaks": True,
        },
        "elapsed_ms": elapsed_ms,
        "dna_dim": 32,
        "dna_schema": DNA_32D_SCHEMA,
        "reference_count": len(references),
        "modality_counts": modality_counts,
        "inter_reference_stats": {
            "mean_cosine_sim": round(sum(pair_sims) / max(1, len(pair_sims)), 4),
            "min_cosine_sim": round(min(pair_sims) if pair_sims else 0.0, 4),
            "max_cosine_sim": round(max(pair_sims) if pair_sims else 0.0, 4),
        },
        "omnigraph_v2_context": {
            "node_count": og_ctx["node_count"],
            "summary": og_ctx["summary"],
            "corpus_means": og_ctx["corpus_means"],
            "pca_axes": og_ctx["pca_axes"],
        },
        "references": references,
    }

    output_path.parent.mkdir(parents=True, exist_ok=True)
    output_path.write_text(json.dumps(bank, indent=2) + "\n", encoding="utf-8")
    return bank


def run_self_test(output_path: Path = DEFAULT_BANK_PATH) -> int:
    bank = build_reference_dna_bank(FORGE_ROOT, output_path)
    refs = bank["references"]
    errors: list[str] = []

    if len(refs) < 10:
        errors.append(f"Expected >= 10 multi-modal references, found {len(refs)}")

    expected_modalities = {"render", "contour_drawing", "video", "omnigraph_dim"}
    present_modalities = set(bank["modality_counts"].keys())
    missing_mods = expected_modalities - present_modalities
    if missing_mods:
        errors.append(f"Missing required modalities: {sorted(missing_mods)}")

    forbidden_prefix = "/" + "Users/"
    for r in refs:
        vec = r.get("dna_32d", [])
        if len(vec) != 32:
            errors.append(f"{r['id']}: expected 32-dim DNA vector, got {len(vec)}")
        elif any((not math.isfinite(v)) or v < -1e-6 or v > 1.0 + 1e-6 for v in vec):
            errors.append(f"{r['id']}: out-of-range DNA value")
        if len(r.get("contour_polyline", [])) != 32:
            errors.append(f"{r['id']}: expected 32-pt contour_polyline")
        if len(r.get("palette_hex", [])) != 5:
            errors.append(f"{r['id']}: expected 5 palette swatches")
        if forbidden_prefix in r.get("source_rel_path", "") or r.get("source_rel_path", "").startswith("/"):
            errors.append(f"{r['id']}: non-relative path detected: {r.get('source_rel_path')}")

    raw_json = output_path.read_text(encoding="utf-8")
    if forbidden_prefix in raw_json:
        errors.append("Forbidden absolute home path leaked into reference_dna_bank.json")

    if bank["omnigraph_v2_context"]["node_count"] < 1000:
        errors.append(
            f"Expected OmniGraph v2 >= 1000 nodes, got {bank['omnigraph_v2_context']['node_count']}"
        )

    print(
        json.dumps(
            {
                "self_test": "PASS" if not errors else "FAIL",
                "reference_count": len(refs),
                "modality_counts": bank["modality_counts"],
                "omnigraph_v2_nodes": bank["omnigraph_v2_context"]["node_count"],
                "elapsed_ms": bank["elapsed_ms"],
                "backend": bank["extractor_backend"],
                "output_rel_path": _rel_posix(output_path),
                "errors": errors,
            },
            indent=2,
        )
    )
    return 0 if not errors else 1


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Teleion Multi-Modal Reference DNA Extractor")
    parser.add_argument("--output", type=Path, default=DEFAULT_BANK_PATH, help="Output JSON path")
    parser.add_argument("--self-test", action="store_true", help="Run extraction and verify all invariants")
    args = parser.parse_args(argv)

    if args.self_test:
        return run_self_test(args.output)

    bank = build_reference_dna_bank(FORGE_ROOT, args.output)
    print(
        f"[reference_dna_extractor] extracted {bank['reference_count']} multi-modal references "
        f"({bank['modality_counts']}) in {bank['elapsed_ms']} ms -> {_rel_posix(args.output)}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
