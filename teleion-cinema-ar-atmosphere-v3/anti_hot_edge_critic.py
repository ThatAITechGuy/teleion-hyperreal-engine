#!/usr/bin/env python3
"""
AP-R17 Optical Critic, Atmospheric AR Edge-Feathering Post-Pass & FFmpeg Filtergraph Emitter
=============================================================================================
Eliminates harsh bright-white reflections & clipping along 3D polygon and grazing silhouette
edges while adding volumetric cinema atmosphere, Mie forward-scatter warmth, breathable
shadow-floor depth, and soft-knee filmic highlight shoulder roll-off.

Features:
  - Quantitative `AP-R17` Optical Telemetry (`analyze_image`)
  - Real Atmospheric AR & Edge-Feathering Processor (`apply_ar_atmosphere_pass`)
  - Reusable Broadcast `ffmpeg` Filtergraph Generator (`get_ffmpeg_ar_atmosphere_filter`)
  - Auto-discovers 4 real Teleion flagship plates relative to sibling `projects/` (ZERO
    hardcoded user home paths anywhere in code, outputs, or JSON!)
  - Automatic fast Pillow (and optional NumPy) backend with full pure-Python stdlib PNG
    fallback so `python3 anti_hot_edge_critic.py --self-test` runs cleanly on ANY Python 3.9–3.15+.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import struct
import sys
import zlib
from pathlib import Path
from typing import Any, Dict, List, Optional, Sequence, Tuple, Union

try:
    from PIL import Image as _PILImage, ImageFilter as _PILFilter
    HAS_PIL = True
except Exception:
    _PILImage = None
    _PILFilter = None
    HAS_PIL = False

try:
    import numpy as _np
    HAS_NUMPY = True
except Exception:
    _np = None
    HAS_NUMPY = False

PROJECT_ROOT = Path(__file__).resolve().parent
PROJECTS_DIR = PROJECT_ROOT.parent
RENDERS_DIR = PROJECT_ROOT / "renders"
REPORTS_DIR = PROJECT_ROOT / "reports"

# Preset optical parameters aligned with cinema_atmosphere_ar_v3.js
AR_PRESETS: Dict[str, Dict[str, Any]] = {
    "cinema_velvet": {
        "label": "Cinema Velvet AR",
        "edge_luma_low": 180.0,
        "edge_luma_high": 226.0,
        "edge_grad_low": 14.0,
        "edge_grad_high": 48.0,
        "feather_strength": 0.86,
        "ar_rim_damp": 0.30,
        "shoulder_knee": 0.74,
        "shoulder_ceiling": 0.892,
        "shoulder_slope": 2.70,
        "final_ceiling": 0.904,
        "halation_threshold": 0.68,
        "halation_strength": 0.19,
        "halation_tint": (1.00, 0.54, 0.22),
        "mist_strength": 0.135,
        "mie_strength": 0.165,
        "mist_cool": (62.0, 82.0, 114.0),
        "mie_warm": (246.0, 200.0, 142.0),
        "shadow_floor": 11.5,
        "shadow_tint": (0.87, 0.94, 1.09),
        "highlight_tint": (1.038, 1.004, 0.946),
        "vignette_strength": 0.125,
        "grain_amp": 1.6,
    },
    "golden_mie_haze": {
        "label": "Golden Mie Atmosphere",
        "edge_luma_low": 178.0,
        "edge_luma_high": 222.0,
        "edge_grad_low": 13.0,
        "edge_grad_high": 46.0,
        "feather_strength": 0.88,
        "ar_rim_damp": 0.32,
        "shoulder_knee": 0.72,
        "shoulder_ceiling": 0.884,
        "shoulder_slope": 2.85,
        "final_ceiling": 0.898,
        "halation_threshold": 0.65,
        "halation_strength": 0.24,
        "halation_tint": (1.00, 0.55, 0.20),
        "mist_strength": 0.155,
        "mie_strength": 0.215,
        "mist_cool": (74.0, 86.0, 112.0),
        "mie_warm": (252.0, 202.0, 130.0),
        "shadow_floor": 12.0,
        "shadow_tint": (0.89, 0.95, 1.06),
        "highlight_tint": (1.052, 1.006, 0.928),
        "vignette_strength": 0.13,
        "grain_amp": 1.7,
    },
    "noir_stealth_ar": {
        "label": "Noir Stealth AR",
        "edge_luma_low": 176.0,
        "edge_luma_high": 220.0,
        "edge_grad_low": 13.0,
        "edge_grad_high": 45.0,
        "feather_strength": 0.90,
        "ar_rim_damp": 0.34,
        "shoulder_knee": 0.73,
        "shoulder_ceiling": 0.872,
        "shoulder_slope": 2.95,
        "final_ceiling": 0.890,
        "halation_threshold": 0.70,
        "halation_strength": 0.15,
        "halation_tint": (0.98, 0.58, 0.30),
        "mist_strength": 0.125,
        "mie_strength": 0.125,
        "mist_cool": (48.0, 68.0, 98.0),
        "mie_warm": (214.0, 196.0, 170.0),
        "shadow_floor": 11.0,
        "shadow_tint": (0.84, 0.93, 1.12),
        "highlight_tint": (1.020, 0.998, 0.968),
        "vignette_strength": 0.14,
        "grain_amp": 1.5,
    },
}

# Minimal crisp 5x7 ASCII pixel font for proof-sheet banners (zero external fonts required)
_FONT_5X7: Dict[str, Tuple[str, ...]] = {
    " ": ("00000", "00000", "00000", "00000", "00000", "00000", "00000"),
    "!": ("00100", "00100", "00100", "00100", "00100", "00000", "00100"),
    "%": ("11001", "11010", "00100", "01000", "10110", "00110", "00000"),
    "(": ("00010", "00100", "01000", "01000", "01000", "00100", "00010"),
    ")": ("01000", "00100", "00010", "00010", "00010", "00100", "01000"),
    "+": ("00000", "00100", "00100", "11111", "00100", "00100", "00000"),
    ",": ("00000", "00000", "00000", "00000", "00100", "00100", "01000"),
    "-": ("00000", "00000", "00000", "11111", "00000", "00000", "00000"),
    ".": ("00000", "00000", "00000", "00000", "00000", "01100", "01100"),
    "/": ("00001", "00010", "00100", "01000", "10000", "00000", "00000"),
    ":": ("00000", "00100", "00100", "00000", "00100", "00100", "00000"),
    "=": ("00000", "00000", "11111", "00000", "11111", "00000", "00000"),
    ">": ("01000", "00100", "00010", "00001", "00010", "00100", "01000"),
    "|": ("00100", "00100", "00100", "00100", "00100", "00100", "00100"),
    "0": ("01110", "10001", "10011", "10101", "11001", "10001", "01110"),
    "1": ("00100", "01100", "00100", "00100", "00100", "00100", "01110"),
    "2": ("01110", "10001", "00001", "00110", "01000", "10000", "11111"),
    "3": ("11110", "00001", "00001", "01110", "00001", "00001", "11110"),
    "4": ("00010", "00110", "01010", "10010", "11111", "00010", "00010"),
    "5": ("11111", "10000", "11110", "00001", "00001", "10001", "01110"),
    "6": ("01110", "10000", "11110", "10001", "10001", "10001", "01110"),
    "7": ("11111", "00001", "00010", "00100", "01000", "01000", "01000"),
    "8": ("01110", "10001", "10001", "01110", "10001", "10001", "01110"),
    "9": ("01110", "10001", "10001", "01111", "00001", "00010", "01100"),
    "A": ("01110", "10001", "10001", "11111", "10001", "10001", "10001"),
    "B": ("11110", "10001", "10001", "11110", "10001", "10001", "11110"),
    "C": ("01110", "10001", "10000", "10000", "10000", "10001", "01110"),
    "D": ("11100", "10010", "10001", "10001", "10001", "10010", "11100"),
    "E": ("11111", "10000", "10000", "11110", "10000", "10000", "11111"),
    "F": ("11111", "10000", "10000", "11110", "10000", "10000", "10000"),
    "G": ("01110", "10001", "10000", "10111", "10001", "10001", "01110"),
    "H": ("10001", "10001", "10001", "11111", "10001", "10001", "10001"),
    "I": ("01110", "00100", "00100", "00100", "00100", "00100", "01110"),
    "J": ("00111", "00010", "00010", "00010", "10010", "10010", "01100"),
    "K": ("10001", "10010", "10100", "11000", "10100", "10010", "10001"),
    "L": ("10000", "10000", "10000", "10000", "10000", "10000", "11111"),
    "M": ("10001", "11011", "10101", "10101", "10001", "10001", "10001"),
    "N": ("10001", "11001", "10101", "10011", "10001", "10001", "10001"),
    "O": ("01110", "10001", "10001", "10001", "10001", "10001", "01110"),
    "P": ("11110", "10001", "10001", "11110", "10000", "10000", "10000"),
    "Q": ("01110", "10001", "10001", "10001", "10101", "10010", "01101"),
    "R": ("11110", "10001", "10001", "11110", "10100", "10010", "10001"),
    "S": ("01111", "10000", "10000", "01110", "00001", "00001", "11110"),
    "T": ("11111", "00100", "00100", "00100", "00100", "00100", "00100"),
    "U": ("10001", "10001", "10001", "10001", "10001", "10001", "01110"),
    "V": ("10001", "10001", "10001", "10001", "10001", "01010", "00100"),
    "W": ("10001", "10001", "10001", "10101", "10101", "11011", "10001"),
    "X": ("10001", "10001", "01010", "00100", "01010", "10001", "10001"),
    "Y": ("10001", "10001", "01010", "00100", "00100", "00100", "00100"),
    "Z": ("11111", "00001", "00010", "00100", "01000", "10000", "11111"),
}


class RgbImage:
    """Lightweight backend-agnostic 8-bit RGB image container (PIL or pure stdlib PNG)."""

    __slots__ = ("width", "height", "data")

    def __init__(self, width: int, height: int, data: Optional[bytearray] = None):
        self.width = int(width)
        self.height = int(height)
        if data is None:
            self.data = bytearray(self.width * self.height * 3)
        elif isinstance(data, bytearray):
            self.data = data
        else:
            self.data = bytearray(data)

    def copy(self) -> "RgbImage":
        return RgbImage(self.width, self.height, bytearray(self.data))

    def to_pil(self):
        if not HAS_PIL:
            raise RuntimeError("Pillow is not available in this Python interpreter")
        return _PILImage.frombytes("RGB", (self.width, self.height), bytes(self.data))

    @classmethod
    def from_pil(cls, pil_img) -> "RgbImage":
        rgb = pil_img.convert("RGB")
        return cls(rgb.width, rgb.height, bytearray(rgb.tobytes()))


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


def _pure_read_png(path: Path) -> RgbImage:
    raw = path.read_bytes()
    if raw[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError(f"Not a valid PNG file: {path.name}")
    pos = 8
    width = height = bit_depth = color_type = 0
    idat_chunks: List[bytes] = []
    palette: bytes = b""
    while pos + 8 <= len(raw):
        length, ctype = struct.unpack(">I4s", raw[pos:pos + 8])
        cdata = raw[pos + 8:pos + 8 + length]
        pos += 12 + length
        if ctype == b"IHDR":
            width, height, bit_depth, color_type, comp, filt, interlace = struct.unpack(">IIBBBBB", cdata)
            if bit_depth != 8 or interlace != 0:
                raise ValueError(f"Unsupported PNG format (bit_depth={bit_depth}, interlace={interlace})")
        elif ctype == b"PLTE":
            palette = cdata
        elif ctype == b"IDAT":
            idat_chunks.append(cdata)
        elif ctype == b"IEND":
            break

    bpp_map = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}
    bpp = bpp_map.get(color_type)
    if bpp is None:
        raise ValueError(f"Unsupported PNG color type: {color_type}")

    decomp = zlib.decompress(b"".join(idat_chunks))
    stride = width * bpp
    recon = bytearray(height * stride)
    src_pos = 0
    for y in range(height):
        ftype = decomp[src_pos]
        src_pos += 1
        row_start = y * stride
        prev_start = (y - 1) * stride
        for x in range(stride):
            val = decomp[src_pos]
            src_pos += 1
            a = recon[row_start + x - bpp] if x >= bpp else 0
            b = recon[prev_start + x] if y > 0 else 0
            c = recon[prev_start + x - bpp] if (x >= bpp and y > 0) else 0
            if ftype == 0:
                rval = val
            elif ftype == 1:
                rval = (val + a) & 0xFF
            elif ftype == 2:
                rval = (val + b) & 0xFF
            elif ftype == 3:
                rval = (val + ((a + b) >> 1)) & 0xFF
            elif ftype == 4:
                rval = (val + _paeth_predictor(a, b, c)) & 0xFF
            else:
                raise ValueError(f"Unknown PNG filter type: {ftype}")
            recon[row_start + x] = rval

    if color_type == 2:
        return RgbImage(width, height, recon)
    out = bytearray(width * height * 3)
    if color_type == 6:
        for i in range(width * height):
            out[3 * i] = recon[4 * i]
            out[3 * i + 1] = recon[4 * i + 1]
            out[3 * i + 2] = recon[4 * i + 2]
    elif color_type == 0:
        for i in range(width * height):
            v = recon[i]
            out[3 * i] = v
            out[3 * i + 1] = v
            out[3 * i + 2] = v
    elif color_type == 4:
        for i in range(width * height):
            v = recon[2 * i]
            out[3 * i] = v
            out[3 * i + 1] = v
            out[3 * i + 2] = v
    elif color_type == 3:
        for i in range(width * height):
            idx = recon[i] * 3
            out[3 * i] = palette[idx]
            out[3 * i + 1] = palette[idx + 1]
            out[3 * i + 2] = palette[idx + 2]
    return RgbImage(width, height, out)


def _pure_write_png(img: RgbImage, path: Path) -> None:
    def chunk(ctype: bytes, payload: bytes) -> bytes:
        crc = zlib.crc32(ctype)
        crc = zlib.crc32(payload, crc) & 0xFFFFFFFF
        return struct.pack(">I", len(payload)) + ctype + payload + struct.pack(">I", crc)

    w, h = img.width, img.height
    stride = w * 3
    raw_rows = bytearray((stride + 1) * h)
    src = img.data
    for y in range(h):
        dst_off = y * (stride + 1)
        raw_rows[dst_off] = 0
        raw_rows[dst_off + 1:dst_off + 1 + stride] = src[y * stride:(y + 1) * stride]

    ihdr = struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)
    idat = zlib.compress(bytes(raw_rows), level=6)
    png_bytes = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", idat)
        + chunk(b"IEND", b"")
    )
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(png_bytes)


def load_image(path: Union[str, Path]) -> RgbImage:
    p = Path(path)
    if HAS_PIL:
        with _PILImage.open(p) as im:
            return RgbImage.from_pil(im)
    return _pure_read_png(p)


def save_image(img: RgbImage, path: Union[str, Path]) -> None:
    p = Path(path)
    p.parent.mkdir(parents=True, exist_ok=True)
    if HAS_PIL:
        img.to_pil().save(p, format="PNG", optimize=True)
    else:
        _pure_write_png(img, p)


def resize_image(img: RgbImage, new_w: int, new_h: int) -> RgbImage:
    if img.width == new_w and img.height == new_h:
        return img.copy()
    if HAS_PIL:
        resampling = getattr(_PILImage, "Resampling", _PILImage).LANCZOS
        return RgbImage.from_pil(img.to_pil().resize((new_w, new_h), resampling))
    # Pure Python bilinear resample
    sw, sh = img.width, img.height
    src = img.data
    out = bytearray(new_w * new_h * 3)
    xr = (sw - 1) / max(new_w - 1, 1)
    yr = (sh - 1) / max(new_h - 1, 1)
    for y in range(new_h):
        fy = y * yr
        y0 = int(fy)
        y1 = min(y0 + 1, sh - 1)
        wy = fy - y0
        iwy = 1.0 - wy
        r0 = y0 * sw * 3
        r1 = y1 * sw * 3
        row_out = y * new_w * 3
        for x in range(new_w):
            fx = x * xr
            x0 = int(fx)
            x1 = min(x0 + 1, sw - 1)
            wx = fx - x0
            iwx = 1.0 - wx
            p00 = r0 + x0 * 3
            p10 = r0 + x1 * 3
            p01 = r1 + x0 * 3
            p11 = r1 + x1 * 3
            o = row_out + x * 3
            w00 = iwx * iwy
            w10 = wx * iwy
            w01 = iwx * wy
            w11 = wx * wy
            out[o] = int(src[p00] * w00 + src[p10] * w10 + src[p01] * w01 + src[p11] * w11 + 0.5)
            out[o + 1] = int(src[p00 + 1] * w00 + src[p10 + 1] * w10 + src[p01 + 1] * w01 + src[p11 + 1] * w11 + 0.5)
            out[o + 2] = int(src[p00 + 2] * w00 + src[p10 + 2] * w10 + src[p01 + 2] * w01 + src[p11 + 2] * w11 + 0.5)
    return RgbImage(new_w, new_h, out)


def _smoothstep(e0: float, e1: float, x: float) -> float:
    if e1 <= e0:
        return 1.0 if x >= e1 else 0.0
    t = (x - e0) / (e1 - e0)
    if t <= 0.0:
        return 0.0
    if t >= 1.0:
        return 1.0
    return t * t * (3.0 - 2.0 * t)


def _box_blur_plane_pure(plane: bytearray, w: int, h: int, radius: int) -> bytearray:
    """Fast O(W*H) separable sliding-sum 2-pass box blur in pure Python."""
    if radius <= 0:
        return bytearray(plane)
    r = max(1, int(radius))
    cur = bytearray(plane)
    tmp = bytearray(w * h)
    for _ in range(2):
        # Horizontal pass
        diam = 2 * r + 1
        for y in range(h):
            row = y * w
            acc = cur[row] * (r + 1)
            for k in range(1, r + 1):
                acc += cur[row + (k if k < w else w - 1)]
            for x in range(w):
                tmp[row + x] = acc // diam
                rem_x = x - r
                add_x = x + r + 1
                acc += cur[row + (add_x if add_x < w else w - 1)] - cur[row + (rem_x if rem_x >= 0 else 0)]
        # Vertical pass
        for x in range(w):
            acc = tmp[x] * (r + 1)
            for k in range(1, r + 1):
                ky = k if k < h else h - 1
                acc += tmp[ky * w + x]
            for y in range(h):
                cur[y * w + x] = acc // diam
                rem_y = y - r
                add_y = y + r + 1
                acc += tmp[(add_y if add_y < h else h - 1) * w + x] - tmp[(rem_y if rem_y >= 0 else 0) * w + x]
    return cur


def _blur_rgb(img: RgbImage, radius: float) -> RgbImage:
    if radius <= 0.15:
        return img.copy()
    if HAS_PIL:
        return RgbImage.from_pil(img.to_pil().filter(_PILFilter.GaussianBlur(radius=radius)))
    w, h = img.width, img.height
    n = w * h
    src = img.data
    r_ch = bytearray(n)
    g_ch = bytearray(n)
    b_ch = bytearray(n)
    for i in range(n):
        r_ch[i] = src[3 * i]
        g_ch[i] = src[3 * i + 1]
        b_ch[i] = src[3 * i + 2]
    rad_i = max(1, int(round(radius)))
    rb = _box_blur_plane_pure(r_ch, w, h, rad_i)
    gb = _box_blur_plane_pure(g_ch, w, h, rad_i)
    bb = _box_blur_plane_pure(b_ch, w, h, rad_i)
    out = bytearray(n * 3)
    for i in range(n):
        out[3 * i] = rb[i]
        out[3 * i + 1] = gb[i]
        out[3 * i + 2] = bb[i]
    return RgbImage(w, h, out)


def _blur_gray(plane: bytearray, w: int, h: int, radius: float) -> bytearray:
    if radius <= 0.15:
        return bytearray(plane)
    if HAS_PIL:
        gim = _PILImage.frombytes("L", (w, h), bytes(plane))
        return bytearray(gim.filter(_PILFilter.GaussianBlur(radius=radius)).tobytes())
    return _box_blur_plane_pure(plane, w, h, max(1, int(round(radius))))


def _coerce_rgb_image(img_or_path: Union[str, Path, RgbImage, Any]) -> RgbImage:
    if isinstance(img_or_path, RgbImage):
        return img_or_path
    if isinstance(img_or_path, (str, Path)):
        return load_image(img_or_path)
    if HAS_PIL and isinstance(img_or_path, _PILImage.Image):
        return RgbImage.from_pil(img_or_path)
    raise TypeError(f"Unsupported image input type: {type(img_or_path)!r}")


def _compute_luma_chroma_sobel(img: RgbImage) -> Tuple[bytearray, bytearray, List[float], bytearray]:
    """Computes Rec.709 luma, chroma (max-min), Sobel gradient magnitude, and 3x3 max luma."""
    w, h = img.width, img.height
    n = w * h
    px = img.data
    luma = bytearray(n)
    chroma = bytearray(n)
    for i in range(n):
        o = i * 3
        r, g, b = px[o], px[o + 1], px[o + 2]
        y = int(0.2126 * r + 0.7152 * g + 0.0722 * b + 0.5)
        luma[i] = 255 if y > 255 else y
        mx = r if r >= g and r >= b else (g if g >= b else b)
        mn = r if r <= g and r <= b else (g if g <= b else b)
        chroma[i] = mx - mn

    edge_mag = [0.0] * n
    max3 = bytearray(luma)
    sqrt_fn = math.sqrt
    for yy in range(1, h - 1):
        r0 = (yy - 1) * w
        r1 = yy * w
        r2 = (yy + 1) * w
        for xx in range(1, w - 1):
            tl = luma[r0 + xx - 1]
            tc = luma[r0 + xx]
            tr = luma[r0 + xx + 1]
            ml = luma[r1 + xx - 1]
            mc = luma[r1 + xx]
            mr = luma[r1 + xx + 1]
            bl = luma[r2 + xx - 1]
            bc = luma[r2 + xx]
            br = luma[r2 + xx + 1]
            gx = -tl + tr - 2 * ml + 2 * mr - bl + br
            gy = -tl - 2 * tc - tr + bl + 2 * bc + br
            idx = r1 + xx
            edge_mag[idx] = sqrt_fn(gx * gx + gy * gy) * 0.25
            m = tl
            if tc > m: m = tc
            if tr > m: m = tr
            if ml > m: m = ml
            if mc > m: m = mc
            if mr > m: m = mr
            if bl > m: m = bl
            if bc > m: m = bc
            if br > m: m = br
            max3[idx] = m
    return luma, chroma, edge_mag, max3


def analyze_image(img_or_path: Union[str, Path, RgbImage, Any]) -> Dict[str, Any]:
    """
    Quantitative AP-R17 Optical Telemetry analyzer:
      - hot_edge_clip_ratio: % of strong Sobel edge pixels with luminance >= 230/255 and low chroma
      - specular_clip_245_ratio: % of pixels clipped >= 245/255
      - edge_contrast_spike_p99: P99 Sobel gradient on bright edges
      - atmospheric_depth_score: luminance/chroma tonal breadth & shadow-floor breathability (0-100)
      - ar_optics_score_0_100: composite AR optical craft score (0-100)
      - flags: explicit AP-R17 diagnostic flags (HOT_WHITE_EDGE_BLOWOUT, HARSH_SPECULAR_CLIP, FLAT_AIRLESS_CONTRAST)
    """
    img = _coerce_rgb_image(img_or_path)
    w, h = img.width, img.height
    n = max(w * h, 1)
    px = img.data

    luma, chroma, edge_mag, max3 = _compute_luma_chroma_sobel(img)

    hist = [0] * 256
    clip_245_count = 0
    clip_230_count = 0
    crushed_dark_count = 0
    rb_high_sum = 0.0
    rb_high_cnt = 0
    rb_low_sum = 0.0
    rb_low_cnt = 0
    top_luma_sum = 0.0
    bot_luma_sum = 0.0
    third_h = max(h // 3, 1)

    for i in range(n):
        o = i * 3
        r, g, b = px[o], px[o + 1], px[o + 2]
        y = luma[i]
        hist[y] += 1
        mx = r if r >= g and r >= b else (g if g >= b else b)
        if y >= 245 or mx >= 245:
            clip_245_count += 1
        if y >= 230:
            clip_230_count += 1
        if y <= 6:
            crushed_dark_count += 1
        if y >= 150:
            rb_high_sum += (r - b)
            rb_high_cnt += 1
        elif y <= 82:
            rb_low_sum += (r - b)
            rb_low_cnt += 1

    # Top third vs bottom third luminance progression (aerial gradient indicator)
    top_pixels = third_h * w
    for i in range(top_pixels):
        top_luma_sum += luma[i]
    bot_start = (h - third_h) * w
    for i in range(bot_start, n):
        bot_luma_sum += luma[i]
    top_mean = top_luma_sum / max(top_pixels, 1)
    bot_mean = bot_luma_sum / max(n - bot_start, 1)

    # Luminance percentiles + Shannon entropy
    def pct_from_hist(q: float) -> int:
        target = int(q * (n - 1))
        acc = 0
        for v, c in enumerate(hist):
            acc += c
            if acc > target:
                return v
        return 255

    p02 = pct_from_hist(0.02)
    p05 = pct_from_hist(0.05)
    p50 = pct_from_hist(0.50)
    p95 = pct_from_hist(0.95)
    p99 = pct_from_hist(0.99)
    luma_max = max(v for v, c in enumerate(hist) if c > 0)

    entropy = 0.0
    inv_n = 1.0 / n
    for c in hist:
        if c > 0:
            p = c * inv_n
            entropy -= p * math.log2(p)

    # Strong Sobel edge analysis
    strong_edges = 0
    hot_edges_230 = 0
    hot_rim_grazing = 0
    bright_grads: List[float] = []
    midtone_grad_sum = 0.0
    midtone_edge_cnt = 0

    for yy in range(1, h - 1):
        row = yy * w
        for xx in range(1, w - 1):
            idx = row + xx
            mag = edge_mag[idx]
            if mag >= 18.0:
                strong_edges += 1
                ym = max3[idx]
                ch = chroma[idx]
                # Hot white edge reflection: luminance >= 230/255 and low chroma
                if ym >= 230 and ch <= 55:
                    hot_edges_230 += 1
                # Grazing bright low-chroma rim with sharp contrast step
                if ym >= 205 and ch <= 55 and mag >= 42.0:
                    hot_rim_grazing += 1
                if ym >= 195:
                    bright_grads.append(mag)
                y_cur = luma[idx]
                if 42 <= y_cur <= 185:
                    midtone_grad_sum += mag
                    midtone_edge_cnt += 1

    bright_grads.sort()
    if bright_grads:
        edge_spike_p99 = bright_grads[min(len(bright_grads) - 1, int(0.99 * len(bright_grads)))]
    else:
        edge_spike_p99 = 0.0

    hot_edge_clip_pct = 100.0 * hot_edges_230 / max(strong_edges, 1)
    hot_rim_grazing_pct = 100.0 * hot_rim_grazing / max(strong_edges, 1)
    specular_clip_245_pct = 100.0 * clip_245_count / n
    crushed_dark_pct = 100.0 * crushed_dark_count / n
    midtone_sharpness = midtone_grad_sum / max(midtone_edge_cnt, 1)

    rb_high = rb_high_sum / max(rb_high_cnt, 1)
    rb_low = rb_low_sum / max(rb_low_cnt, 1)
    warm_cool_sep = rb_high - rb_low

    # Atmospheric depth score (0..100): shadow breathability + tonal breadth + atmospheric separation
    # 1) Shadow-floor breathability (0..34)
    shadow_score = 34.0
    if crushed_dark_pct > 1.2:
        shadow_score -= min(22.0, (crushed_dark_pct - 1.2) * 2.1)
    if p02 < 8:
        shadow_score -= min(10.0, (8 - p02) * 1.4)
    elif p02 > 62:
        shadow_score -= min(16.0, (p02 - 62) * 0.55)

    # 2) Tonal breadth & headroom (0..34)
    dyn_span = p95 - p05
    span_score = 18.0 * _smoothstep(45.0, 125.0, float(dyn_span)) * (1.0 - 0.25 * _smoothstep(215.0, 245.0, float(dyn_span)))
    ent_score = 16.0 * _smoothstep(4.6, 6.9, entropy)
    headroom_pen = max(0.0, (p99 - 226.0) * 0.55) + min(8.0, specular_clip_245_pct * 12.0)
    tonal_score = max(0.0, span_score + ent_score - headroom_pen)

    # 3) Warm-cool atmospheric separation & aerial depth (0..32)
    wc_score = 18.0 * _smoothstep(1.0, 14.0, warm_cool_sep) * (1.0 - 0.35 * _smoothstep(42.0, 75.0, warm_cool_sep))
    aerial_grad = abs(top_mean - bot_mean)
    aerial_score = 14.0 * _smoothstep(4.0, 32.0, aerial_grad)
    atm_sep_score = min(32.0, wc_score + aerial_score)

    atmospheric_depth_score = max(0.0, min(100.0, shadow_score + tonal_score + atm_sep_score))

    # Composite AR Optics Score (0..100)
    # A) Hot white edge reflection cleanliness (34 pts)
    hot_edge_score = 34.0 - min(24.0, hot_edge_clip_pct * 4.2) - min(10.0, max(0.0, hot_rim_grazing_pct - 2.0) * 0.85)
    # B) Specular clip & highlight shoulder ceiling (24 pts)
    spec_score = 24.0 - min(18.0, specular_clip_245_pct * 32.0) - min(6.0, max(0.0, (luma_max - 235.0) * 0.38))
    # C) Bright-edge feathering smoothness (17 pts)
    feather_score = 17.0 - min(17.0, max(0.0, (edge_spike_p99 - 142.0) * 0.24))
    # D) Atmospheric depth (25 pts)
    atm_contrib = 0.25 * atmospheric_depth_score

    ar_optics_score = max(0.0, min(100.0, hot_edge_score + spec_score + feather_score + atm_contrib))

    # Explicit AP-R17 flags
    flags: List[str] = []
    if hot_edge_clip_pct > 1.0 or (hot_rim_grazing_pct > 7.5 and edge_spike_p99 > 165.0):
        flags.append("HOT_WHITE_EDGE_BLOWOUT")
    if specular_clip_245_pct > 0.08:
        flags.append("HARSH_SPECULAR_CLIP")
    if atmospheric_depth_score < 70.0 or edge_spike_p99 > 175.0:
        flags.append("FLAT_AIRLESS_CONTRAST")

    return {
        "width": w,
        "height": h,
        "hot_edge_clip_ratio": round(hot_edge_clip_pct / 100.0, 6),
        "hot_edge_clip_ratio_pct": round(hot_edge_clip_pct, 3),
        "hot_rim_grazing_ratio_pct": round(hot_rim_grazing_pct, 3),
        "specular_clip_245_ratio": round(specular_clip_245_pct / 100.0, 6),
        "specular_clip_245_ratio_pct": round(specular_clip_245_pct, 3),
        "edge_contrast_spike_p99": round(edge_spike_p99, 2),
        "midtone_edge_sharpness": round(midtone_sharpness, 2),
        "atmospheric_depth_score": round(atmospheric_depth_score, 2),
        "ar_optics_score_0_100": round(ar_optics_score, 2),
        "flags": flags,
        "ap_r17_pass": len(flags) == 0 and ar_optics_score >= 82.0,
        "histogram_stats": {
            "p02": p02,
            "p05": p05,
            "p50": p50,
            "p95": p95,
            "p99": p99,
            "max_luma": luma_max,
            "shannon_entropy_bits": round(entropy, 3),
            "crushed_dark_pct": round(crushed_dark_pct, 3),
            "warm_cool_separation": round(warm_cool_sep, 2),
            "strong_edge_count": strong_edges,
        },
    }


def _shoulder_lut(knee: float, ceiling: float, slope: float) -> List[float]:
    """Precomputes 256-entry C1-smooth exponential highlight shoulder LUT in [0, 255]."""
    lut = [0.0] * 256
    norm = 1.0 - math.exp(-slope)
    span = max(ceiling - knee, 0.02)
    inv_top = 1.0 / max(1.0 - knee, 0.05)
    for v in range(256):
        x = v / 255.0
        if x <= knee:
            y = x
        else:
            t = (x - knee) * inv_top
            shaped = (1.0 - math.exp(-t * slope)) / norm
            y = knee + span * shaped
        lut[v] = y * 255.0
    return lut


def apply_ar_atmosphere_pass(
    img_or_path: Union[str, Path, RgbImage, Any],
    preset: str = "cinema_velvet",
    return_pil: bool = False,
) -> Union[RgbImage, Any]:
    """
    Applies the Cinema Atmosphere, Anti-Reflection & Edge-Feathering Optical Pass:
      1. Identifies hot bright silhouette edges (`edge_strength * smoothstep(luma_low, luma_high, max3)`)
         and applies anisotropic edge-only micro-feathering + AR grazing specular attenuation
         while keeping midtone textures sharp.
      2. Applies soft-knee filmic highlight shoulder roll-off (L > ~0.74-0.78 compressed smoothly
         so zero non-emissive speculars clip harsh white).
      3. Blends directional volumetric atmospheric mist + Mie forward-scatter warmth aligned to
         the frame's detected key-light centroid + warm amber-red optical halation bloom +
         breathable cinema shadow-floor lift.
    """
    src_img = _coerce_rgb_image(img_or_path)
    p = AR_PRESETS.get(preset, AR_PRESETS["cinema_velvet"])
    w, h = src_img.width, src_img.height
    n = w * h
    px = src_img.data
    res_scale = max(1.0, min(w, h) / 360.0)

    # 1. Analyze scene luminance, Sobel edges, 3x3 max luma & key-light centroid
    luma, chroma, edge_mag, max3 = _compute_luma_chroma_sobel(src_img)

    hist = [0] * 256
    for y in luma:
        hist[y] += 1

    def pct(q: float) -> int:
        target = int(q * (n - 1))
        acc = 0
        for v, c in enumerate(hist):
            acc += c
            if acc > target:
                return v
        return 255

    p05 = pct(0.05)
    p50 = pct(0.50)
    p92 = pct(0.92)
    key_thresh = max(165, p92)

    kx_sum = 0.0
    ky_sum = 0.0
    kw_sum = 0.0
    step = 4 if n > 400_000 else 2
    for yy in range(0, h, step):
        row = yy * w
        yn = yy / max(h - 1, 1)
        upper_bias = 1.35 - 0.55 * yn
        for xx in range(0, w, step):
            yv = luma[row + xx]
            if yv >= key_thresh:
                wt = (yv - key_thresh + 4.0) * upper_bias
                kx_sum += (xx / max(w - 1, 1)) * wt
                ky_sum += yn * wt
                kw_sum += wt
    if kw_sum > 0.0:
        kx = max(0.12, min(0.88, kx_sum / kw_sum))
        ky = max(0.06, min(0.55, ky_sum / kw_sum))
    else:
        kx, ky = 0.72, 0.22

    # 2. Build Hot Grazing Silhouette Edge Mask (active ONLY on bright low-chroma strong edges!)
    e_lo = p["edge_grad_low"]
    e_hi = p["edge_grad_high"]
    y_lo = p["edge_luma_low"]
    y_hi = p["edge_luma_high"]
    # For AgX-clamped scenes (like Cycles SR-71 where max luma is ~225), keep y_lo reactive around 184
    raw_mask = bytearray(n)
    for i in range(n):
        em = edge_mag[i]
        if em > e_lo:
            ym = max3[i]
            if ym > y_lo:
                ew = _smoothstep(e_lo, e_hi, em)
                bw = _smoothstep(y_lo, y_hi, float(ym))
                cw = 1.0 - 0.45 * _smoothstep(42.0, 118.0, float(chroma[i]))
                m = ew * bw * cw
                if m > 0.004:
                    raw_mask[i] = min(255, int(m * 255.0 + 0.5))

    # Feather the edge mask gently so transitions over 2-3px are seamlessly organic
    hot_mask = _blur_gray(raw_mask, w, h, radius=1.25 * res_scale)

    # Create optical edge-feathering blur (tight) and local ambient-bounce blur (medium)
    soft_img = _blur_rgb(src_img, radius=1.85 * res_scale)
    amb_img = _blur_rgb(src_img, radius=4.8 * res_scale)
    soft_px = soft_img.data
    amb_px = amb_img.data

    # 3. Apply Edge-Only Micro-Feathering + AR Grazing Attenuation + Soft-Knee Highlight Shoulder
    feather_str = p["feather_strength"]
    ar_damp = p["ar_rim_damp"]
    shoulder_lut = _shoulder_lut(p["shoulder_knee"], p["shoulder_ceiling"], p["shoulder_slope"])

    # Mild cinema shadow anchor on pale/high-key plates (p05 > 45) so shadows gain sculptural depth
    # while dark plates (p05 <= 25) keep rich deep velvet shadow separation
    pale_scene_anchor = _smoothstep(46.0, 102.0, float(p05))
    mid_stage = bytearray(n * 3)
    halo_src = bytearray(n * 3)
    halo_th = p["halation_threshold"] * 255.0
    halo_inv = 255.0 / max(255.0 - halo_th, 16.0)

    for i in range(n):
        o = i * 3
        r0, g0, b0 = float(px[o]), float(px[o + 1]), float(px[o + 2])
        mv = hot_mask[i] / 255.0
        if mv > 0.004:
            # Blend smoothly toward feathered neighborhood along hot bright rims ONLY
            blend = mv * feather_str
            if blend > 0.92:
                blend = 0.92
            ib = 1.0 - blend
            r = r0 * ib + soft_px[o] * blend
            g = g0 * ib + soft_px[o + 1] * blend
            b = b0 * ib + soft_px[o + 2] * blend

            # AR Grazing Specular Attenuation: pull harsh bright rim smoothly toward local ambient bounce
            y_loc = 0.2126 * r + 0.7152 * g + 0.0722 * b
            if y_loc > y_lo:
                rim_w = mv * ar_damp * _smoothstep(y_lo, 244.0, y_loc)
                amb_r = amb_px[o] * 0.87
                amb_g = amb_px[o + 1] * 0.87
                amb_b = amb_px[o + 2] * 0.89
                r = r * (1.0 - rim_w) + amb_r * rim_w
                g = g * (1.0 - rim_w) + amb_g * rim_w
                b = b * (1.0 - rim_w) + amb_b * rim_w
        else:
            r, g, b = r0, g0, b0

        # Pale daylight cinema shadow anchor: deepen washed-out pale floors (e.g. p02 ~ 95 -> ~55)
        # strictly in the lower/mid-shadow zone so sunlit highlights stay radiant
        if pale_scene_anchor > 0.01:
            y_pre = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0
            if y_pre > 0.001:
                shadow_focus = 1.0 - _smoothstep(0.32, 0.78, y_pre)
                gamma = 1.0 + 0.54 * pale_scene_anchor * (0.25 + 0.75 * shadow_focus)
                scale_g = (y_pre ** gamma) / y_pre
                r *= scale_g
                g *= scale_g
                b *= scale_g

        # Soft-knee filmic highlight shoulder compression (preserves chromaticity + warm ivory crest)
        ri = 0 if r < 0.0 else (255 if r > 255.0 else int(r + 0.5))
        gi = 0 if g < 0.0 else (255 if g > 255.0 else int(g + 0.5))
        bi = 0 if b < 0.0 else (255 if b > 255.0 else int(b + 0.5))

        sr = shoulder_lut[ri]
        sg = shoulder_lut[gi]
        sb = shoulder_lut[bi]

        # Subtle warm ivory desaturation right at top of highlight shoulder
        ys = 0.2126 * sr + 0.7152 * sg + 0.0722 * sb
        if ys > 188.0:
            crest = _smoothstep(188.0, 232.0, ys) * 0.20
            sr = sr * (1.0 - crest) + (ys * 1.015) * crest
            sg = sg * (1.0 - crest) + (ys * 0.998) * crest
            sb = sb * (1.0 - crest) + (ys * 0.962) * crest

        mid_stage[o] = 0 if sr < 0 else (255 if sr > 255 else int(sr + 0.5))
        mid_stage[o + 1] = 0 if sg < 0 else (255 if sg > 255 else int(sg + 0.5))
        mid_stage[o + 2] = 0 if sb < 0 else (255 if sb > 255 else int(sb + 0.5))

        # Populate highlight core buffer for warm amber-red halation bloom
        if ys > halo_th:
            ex = ((ys - halo_th) * halo_inv) / 255.0
            ex2 = ex * ex
            halo_src[o] = min(255, int(sr * ex2))
            halo_src[o + 1] = min(255, int(sg * ex2))
            halo_src[o + 2] = min(255, int(sb * ex2))

    # 4. Compute dual-radius warm amber-red halation bloom
    halo_img = RgbImage(w, h, halo_src)
    halo_tight = _blur_rgb(halo_img, radius=4.2 * res_scale).data
    halo_wide = _blur_rgb(halo_img, radius=13.5 * res_scale).data

    # 5. Composite Volumetric Atmospheric Mist + Directional Mie Shafts + Halation + Breathable Shadow Floor
    out = bytearray(n * 3)
    h_str = p["halation_strength"]
    ht_r, ht_g, ht_b = p["halation_tint"]
    mist_str = p["mist_strength"]
    mie_str = p["mie_strength"]
    mc_r, mc_g, mc_b = p["mist_cool"]
    mw_r, mw_g, mw_b = p["mie_warm"]
    s_floor = p["shadow_floor"]
    st_r, st_g, st_b = p["shadow_tint"]
    hi_r, hi_g, hi_b = p["highlight_tint"]
    vig_str = p["vignette_strength"]
    grain_amp = p["grain_amp"]

    final_lut = _shoulder_lut(0.82, p["final_ceiling"], 2.35)
    inv_wm1 = 1.0 / max(w - 1, 1)
    inv_hm1 = 1.0 / max(h - 1, 1)
    dark_scene_boost = _smoothstep(110.0, 48.0, float(p50))

    for yy in range(h):
        yn = yy * inv_hm1
        dy_c = yn - 0.5
        dy_k = yn - ky
        # Horizon/upper atmosphere mist profile
        horizon_env = math.exp(-((yn - 0.24) * 1.95) ** 2) * 0.65 + (1.0 - yn) * 0.35
        row = yy * w
        for xx in range(w):
            xn = xx * inv_wm1
            idx = row + xx
            o = idx * 3
            r = float(mid_stage[o])
            g = float(mid_stage[o + 1])
            b = float(mid_stage[o + 2])

            y_cur = 0.2126 * r + 0.7152 * g + 0.0722 * b

            # Directional Mie forward-scatter & soft atmospheric light shafts from detected key centroid
            dx_k = xn - kx
            dist_k2 = dx_k * dx_k * 0.80 + dy_k * dy_k * 1.20
            mie_lobe = math.exp(-dist_k2 * 2.75)
            ang = math.atan2(dy_k, dx_k)
            shaft = 0.82 + 0.18 * math.sin(ang * 7.0 + 0.6)
            # Protect foreground velvet blacks from milky haze while letting Mie bloom across mid/upper air
            air_allow = _smoothstep(18.0, 92.0, y_cur) * 0.75 + 0.25 * horizon_env
            mie_w = mie_lobe * shaft * mie_str * air_allow * (0.78 + 0.22 * (1.0 - y_cur / 255.0))

            # Volumetric depth mist: concentrated along horizon & upper depth layers, velvet-cool in deep air
            mist_w = mist_str * (0.68 * horizon_env + 0.32 * dark_scene_boost * (1.0 - yn * 0.65)) * (0.35 + 0.65 * air_allow)
            if mist_w > 0.20:
                mist_w = 0.20

            # Blend velvet-cool mist & warm Mie scatter smoothly into atmosphere
            atm_r = mc_r * (1.0 - mie_lobe * 0.72) + mw_r * (mie_lobe * 0.72)
            atm_g = mc_g * (1.0 - mie_lobe * 0.72) + mw_g * (mie_lobe * 0.72)
            atm_b = mc_b * (1.0 - mie_lobe * 0.72) + mw_b * (mie_lobe * 0.72)

            r = r * (1.0 - mist_w) + atm_r * mist_w
            g = g * (1.0 - mist_w) + atm_g * mist_w
            b = b * (1.0 - mist_w) + atm_b * mist_w

            # Additive Mie volumetric glow (screen-damped so it never clips)
            r += mw_r * mie_w * (1.0 - r / 270.0)
            g += mw_g * mie_w * (1.0 - g / 270.0)
            b += mw_b * mie_w * (1.0 - b / 270.0)

            # Warm 35mm amber-red halation bloom (tight + wide)
            hr = (halo_tight[o] * 0.56 + halo_wide[o] * 0.44) * ht_r * h_str
            hg = (halo_tight[o + 1] * 0.56 + halo_wide[o + 1] * 0.44) * ht_g * h_str
            hb = (halo_tight[o + 2] * 0.56 + halo_wide[o + 2] * 0.44) * ht_b * h_str
            r += hr * (1.0 - r / 260.0)
            g += hg * (1.0 - g / 260.0)
            b += hb * (1.0 - b / 260.0)

            # Breathable cinema shadow-floor lift: ONLY lifts crushed digital blacks (< 34) onto velvet floor (~11-14)
            y_atm = 0.2126 * r + 0.7152 * g + 0.0722 * b
            if y_atm < 34.0:
                lift_w = ((34.0 - y_atm) / 34.0) ** 1.75
                r += s_floor * st_r * lift_w
                g += s_floor * st_g * lift_w
                b += s_floor * st_b * lift_w

            # Subtle filmic split-tone: cool shadows vs warm sunlit highlights
            cool_w = _smoothstep(125.0, 20.0, y_atm) * 0.44
            warm_w = _smoothstep(118.0, 218.0, y_atm) * 0.56
            r *= (1.0 + (st_r - 1.0) * cool_w) * (1.0 + (hi_r - 1.0) * warm_w)
            g *= (1.0 + (st_g - 1.0) * cool_w) * (1.0 + (hi_g - 1.0) * warm_w)
            b *= (1.0 + (st_b - 1.0) * cool_w) * (1.0 + (hi_b - 1.0) * warm_w)

            # Subtle cinema lens vignette
            dx_c = xn - 0.5
            r2 = dx_c * dx_c + dy_c * dy_c
            vig = 1.0 - _smoothstep(0.18, 0.62, r2) * vig_str
            r *= vig
            g *= vig
            b *= vig

            # Final highlight shoulder safety guard (guarantees zero re-clipping after halation/Mie!)
            ri = 0 if r < 0.0 else (255 if r > 255.0 else int(r + 0.5))
            gi = 0 if g < 0.0 else (255 if g > 255.0 else int(g + 0.5))
            bi = 0 if b < 0.0 else (255 if b > 255.0 else int(b + 0.5))
            rf = final_lut[ri]
            gf = final_lut[gi]
            bf = final_lut[bi]

            # Deterministic subtle optical micro-grain in midtones (prevents 8-bit fog banding)
            if grain_amp > 0.0:
                hsh = ((xx * 374761393 + yy * 668265263) ^ (xx * yy)) & 0xFFFF
                gn = ((hsh / 65535.0) - 0.5) * 2.0 * grain_amp
                gm = _smoothstep(18.0, 62.0, y_atm) * (1.0 - _smoothstep(185.0, 232.0, y_atm))
                d = gn * gm
                rf += d
                gf += d
                bf += d

            out[o] = 0 if rf < 0.0 else (255 if rf > 255.0 else int(rf + 0.5))
            out[o + 1] = 0 if gf < 0.0 else (255 if gf > 255.0 else int(gf + 0.5))
            out[o + 2] = 0 if bf < 0.0 else (255 if bf > 255.0 else int(bf + 0.5))

    result = RgbImage(w, h, out)
    if return_pil and HAS_PIL:
        return result.to_pil()
    return result


def get_ffmpeg_ar_atmosphere_filter(preset: str = "cinema_velvet") -> Dict[str, Any]:
    """
    Exports a verified, drop-in FFmpeg complex filtergraph implementing:
      - Soft-knee highlight shoulder curve + breathable shadow-floor lift (`curves`)
      - Edge-aware hot highlight micro-feathering (`gblur` highlight pass + gentle darken/soft blend)
      - Warm amber-red optical halation + subtle volumetric atmospheric glow (`gblur` + `colorbalance` + `blend=screen`)
      - Cool-shadow / warm-highlight filmic split-tone + subtle cinema vignette
    Ready for `build_voiced_captioned_film.py` Pass-2 upgrades!
    """
    p = AR_PRESETS.get(preset, AR_PRESETS["cinema_velvet"])
    # Curves control points (breathable floor ~0.045, clean midtone, creamy shoulder ceiling <= 0.915)
    if preset == "golden_mie_haze":
        curve_master = "0/0.052 0.16/0.165 0.50/0.505 0.76/0.755 0.88/0.845 1/0.905"
        halo_op = 0.17
        cb = "rs=-0.025:gs=-0.008:bs=0.032:rh=0.040:gh=0.015:bh=-0.038"
    elif preset == "noir_stealth_ar":
        curve_master = "0/0.042 0.16/0.155 0.50/0.490 0.75/0.742 0.88/0.832 1/0.895"
        halo_op = 0.12
        cb = "rs=-0.042:gs=-0.012:bs=0.052:rh=0.018:gh=0.005:bh=-0.018"
    else:
        curve_master = "0/0.046 0.16/0.162 0.50/0.500 0.76/0.752 0.88/0.842 1/0.910"
        halo_op = 0.14
        cb = "rs=-0.032:gs=-0.010:bs=0.042:rh=0.030:gh=0.010:bh=-0.028"

    filter_complex = (
        "[0:v]format=gbrp,split=3[base][edge_src][halo_src];"
        # Branch 1: Soft-knee highlight shoulder + breathable shadow floor
        f"[base]curves=all='{curve_master}'[shouldered];"
        # Branch 2: Hot bright edge micro-feathering (softens >=205 bright rims without blurring midtones)
        "[edge_src]lutyuv=y='if(gt(val,200),val,0)':u=128:v=128,format=gbrp,gblur=sigma=1.8[edge_soft];"
        "[shouldered][edge_soft]blend=all_mode=darken:all_opacity=0.18[feathered];"
        # Branch 3: Warm amber-red halation + atmospheric Mie haze bloom
        "[halo_src]curves=all='0/0 0.70/0 0.86/0.35 1/0.82',gblur=sigma=14,"
        "colorbalance=rs=0.22:gs=0.04:bs=-0.18:rh=0.26:gh=0.06:bh=-0.22[warm_halo];"
        # Screen-blend halation + filmic split-tone + subtle cinema vignette + final shoulder clamp
        f"[feathered][warm_halo]blend=all_mode=screen:all_opacity={halo_op:.2f},"
        f"colorbalance={cb},"
        "curves=all='0/0.038 0.50/0.50 0.84/0.835 1/0.915',"
        "vignette=angle=PI/6.5,format=yuv420p[v_ar_out]"
    )

    return {
        "preset": preset,
        "label": p["label"],
        "input_pad": "[0:v]",
        "output_pad": "[v_ar_out]",
        "filter_complex": filter_complex,
        "cli_snippet": (
            f'ffmpeg -i input.mp4 -filter_complex "{filter_complex}" '
            '-map "[v_ar_out]" -map 0:a? -c:v libx264 -crf 17 -pix_fmt yuv420p -c:a copy output_ar_v3.mp4'
        ),
    }


def discover_flagship_plates() -> List[Dict[str, Any]]:
    """Auto-discovers the 4 real Teleion flagship plates relative to PROJECTS_DIR (zero hardcoded user paths)."""
    plate_specs = [
        {
            "id": "plate_01_blood_dihedral",
            "title": "Plate 1: Blood SSVDAG Dihedral",
            "subtitle": "Sunlit Limestone Rotunda & Grazing Buttress Edges",
            "candidates": [
                PROJECTS_DIR / "wave25-blood-voxel-council-forge" / "blood-forge" / "renders" / "blood_voxtrace_dihedral_640x360.png",
            ],
            "preset": "cinema_velvet",
        },
        {
            "id": "plate_02_sr71_cycles",
            "title": "Plate 2: Cycles SR-71 Blackbird",
            "subtitle": "Stealth Titanium Chine & Wing Trailing Rim Glare",
            "candidates": [
                PROJECTS_DIR / "wave29-physical-ai-and-sr71-missions" / "sr71_plates" / "sr71_01_cycles_moe.png",
            ],
            "preset": "cinema_velvet",
        },
        {
            "id": "plate_03_crystal_lattice",
            "title": "Plate 3: Crystal Lattice Thermal",
            "subtitle": "Metallic Sphere Specular Fireflies & Crushed Void",
            "candidates": [
                PROJECTS_DIR / "wave29-physical-ai-and-sr71-missions" / "renders" / "pai_02_crystal_lattice_thermal.png",
                PROJECTS_DIR / "wave24-rust-node-layer-cinema-forge" / "renders" / "live_preview.png",
            ],
            "preset": "cinema_velvet",
        },
        {
            "id": "plate_04_blood_cathedral",
            "title": "Plate 4: Blood SSVDAG Cathedral",
            "subtitle": "Clipped Vault Arches & Monolith Rim Blowout",
            "candidates": [
                PROJECTS_DIR / "wave25-blood-voxel-council-forge" / "blood-forge" / "renders" / "blood_voxtrace_cathedral_640x360.png",
            ],
            "preset": "golden_mie_haze",
        },
    ]
    found: List[Dict[str, Any]] = []
    for spec in plate_specs:
        match = next((p for p in spec["candidates"] if p.is_file()), None)
        if match is None:
            raise FileNotFoundError(f"Could not locate flagship plate {spec['id']} relative to sibling projects/")
        rel_portable = os.path.relpath(match, PROJECT_ROOT)
        found.append({
            "id": spec["id"],
            "title": spec["title"],
            "subtitle": spec["subtitle"],
            "path": match,
            "portable_source": rel_portable.replace("\\", "/"),
            "preset": spec["preset"],
        })
    return found


def _draw_rect(img: RgbImage, x0: int, y0: int, x1: int, y1: int, color: Tuple[int, int, int]) -> None:
    w, h = img.width, img.height
    x0 = max(0, min(w, x0))
    x1 = max(0, min(w, x1))
    y0 = max(0, min(h, y0))
    y1 = max(0, min(h, y1))
    r, g, b = color
    data = img.data
    row_bytes = bytes((r, g, b)) * max(0, x1 - x0)
    if not row_bytes:
        return
    for y in range(y0, y1):
        off = (y * w + x0) * 3
        data[off:off + len(row_bytes)] = row_bytes


def _draw_text(
    img: RgbImage,
    x: int,
    y: int,
    text: str,
    color: Tuple[int, int, int],
    scale: int = 2,
) -> None:
    w, h = img.width, img.height
    data = img.data
    r, g, b = color
    cx = x
    for ch in text.upper():
        glyph = _FONT_5X7.get(ch, _FONT_5X7[" "])
        for gy, row_str in enumerate(glyph):
            for gx, bit in enumerate(row_str):
                if bit == "1":
                    px0 = cx + gx * scale
                    py0 = y + gy * scale
                    for sy in range(scale):
                        py = py0 + sy
                        if 0 <= py < h:
                            row_off = py * w
                            for sx in range(scale):
                                px_i = px0 + sx
                                if 0 <= px_i < w:
                                    o = (row_off + px_i) * 3
                                    data[o] = r
                                    data[o + 1] = g
                                    data[o + 2] = b
        cx += 6 * scale


def _blit_rgb(dst: RgbImage, src: RgbImage, dx: int, dy: int) -> None:
    dw, dh = dst.width, dst.height
    sw, sh = src.width, src.height
    sdata = src.data
    ddata = dst.data
    copy_w = min(sw, dw - dx)
    copy_h = min(sh, dh - dy)
    if copy_w <= 0 or copy_h <= 0:
        return
    row_len = copy_w * 3
    for y in range(copy_h):
        so = y * sw * 3
        do = ((dy + y) * dw + dx) * 3
        ddata[do:do + row_len] = sdata[so:so + row_len]


def build_proof_sheet_4x2(
    entries: Sequence[Dict[str, Any]],
    out_path: Path,
    tile_w: int = 640,
    tile_h: int = 360,
) -> None:
    """Renders a crisp, labeled 4x2 Before vs After Optical Proof Sheet."""
    pad = 18
    header_h = 74
    label_h = 46
    row_h = label_h + tile_h + pad
    sheet_w = pad * 3 + tile_w * 2
    sheet_h = header_h + pad + row_h * len(entries)

    sheet = RgbImage(sheet_w, sheet_h)
    _draw_rect(sheet, 0, 0, sheet_w, sheet_h, (11, 14, 19))
    # Header bar
    _draw_rect(sheet, 0, 0, sheet_w, header_h, (16, 21, 29))
    _draw_rect(sheet, 0, header_h - 2, sheet_w, header_h, (212, 168, 83))
    _draw_text(sheet, pad, 16, "TELEION CINEMA AR ATMOSPHERE V3  |  AP-R17 OPTICAL PROOF SHEET", (240, 235, 224), scale=2)
    _draw_text(
        sheet,
        pad,
        44,
        "LEFT: RAW PLATE (HOT GRAZING WHITE EDGES / AIRLESS CONTRAST)    |    RIGHT: AR F90 + EDGE FEATHER + VOLUMETRIC MIE",
        (170, 184, 204),
        scale=1,
    )

    for row_idx, item in enumerate(entries):
        y_top = header_h + pad + row_idx * row_h
        x_left = pad
        x_right = pad * 2 + tile_w

        # Row title / metric banners
        _draw_rect(sheet, x_left, y_top, x_left + tile_w, y_top + label_h, (26, 22, 24))
        _draw_rect(sheet, x_right, y_top, x_right + tile_w, y_top + label_h, (18, 28, 25))
        _draw_rect(sheet, x_left, y_top, x_left + 5, y_top + label_h, (224, 98, 82))
        _draw_rect(sheet, x_right, y_top, x_right + 5, y_top + label_h, (82, 206, 152))

        b = item["before_metrics"]
        a = item["after_metrics"]
        title_short = item["title"]

        _draw_text(sheet, x_left + 14, y_top + 8, f"BEFORE  |  {title_short}", (242, 198, 190), scale=1)
        _draw_text(
            sheet,
            x_left + 14,
            y_top + 25,
            (
                f"HOT-EDGE {b['hot_edge_clip_ratio_pct']:.2f}%  |  CLIP245 {b['specular_clip_245_ratio_pct']:.2f}%  |  "
                f"SPIKE P99 {b['edge_contrast_spike_p99']:.0f}  |  SCORE {b['ar_optics_score_0_100']:.1f}"
            ),
            (215, 178, 174),
            scale=1,
        )

        _draw_text(sheet, x_right + 14, y_top + 8, f"AFTER AR V3 ({item['preset'].upper()})  |  {title_short}", (188, 242, 214), scale=1)
        _draw_text(
            sheet,
            x_right + 14,
            y_top + 25,
            (
                f"HOT-EDGE {a['hot_edge_clip_ratio_pct']:.2f}%  |  CLIP245 {a['specular_clip_245_ratio_pct']:.2f}%  |  "
                f"SPIKE P99 {a['edge_contrast_spike_p99']:.0f}  |  SCORE {a['ar_optics_score_0_100']:.1f}"
            ),
            (172, 224, 198),
            scale=1,
        )

        before_tile = resize_image(item["before_img"], tile_w, tile_h)
        after_tile = resize_image(item["after_img"], tile_w, tile_h)
        _blit_rgb(sheet, before_tile, x_left, y_top + label_h)
        _blit_rgb(sheet, after_tile, x_right, y_top + label_h)

        # Subtle frame border
        _draw_rect(sheet, x_left, y_top + label_h, x_left + tile_w, y_top + label_h + 1, (54, 62, 74))
        _draw_rect(sheet, x_right, y_top + label_h, x_right + tile_w, y_top + label_h + 1, (54, 78, 68))

    save_image(sheet, out_path)


def process_flagship_plates(preset_override: Optional[str] = None) -> Dict[str, Any]:
    """Runs AP-R17 analysis + AR Atmosphere v3 processing across all 4 real flagship plates."""
    RENDERS_DIR.mkdir(parents=True, exist_ok=True)
    REPORTS_DIR.mkdir(parents=True, exist_ok=True)

    plates = discover_flagship_plates()
    entries: List[Dict[str, Any]] = []
    report_plates: List[Dict[str, Any]] = []

    for spec in plates:
        preset = preset_override or spec["preset"]
        before_img = load_image(spec["path"])
        before_metrics = analyze_image(before_img)

        after_img = apply_ar_atmosphere_pass(before_img, preset=preset)
        after_metrics = analyze_image(after_img)

        before_out = RENDERS_DIR / f"{spec['id']}_before.png"
        after_out = RENDERS_DIR / f"{spec['id']}_after.png"
        save_image(before_img, before_out)
        save_image(after_img, after_out)

        mid_ret = (
            100.0 * after_metrics["midtone_edge_sharpness"] / max(before_metrics["midtone_edge_sharpness"], 1e-4)
        )

        entries.append({
            "id": spec["id"],
            "title": spec["title"],
            "preset": preset,
            "before_img": before_img,
            "after_img": after_img,
            "before_metrics": before_metrics,
            "after_metrics": after_metrics,
        })

        report_plates.append({
            "id": spec["id"],
            "title": spec["title"],
            "subtitle": spec["subtitle"],
            "preset": preset,
            "portable_source": spec["portable_source"],
            "before_render": f"renders/{before_out.name}",
            "after_render": f"renders/{after_out.name}",
            "before": before_metrics,
            "after": after_metrics,
            "deltas": {
                "hot_edge_clip_ratio_pct_delta": round(
                    after_metrics["hot_edge_clip_ratio_pct"] - before_metrics["hot_edge_clip_ratio_pct"], 3
                ),
                "hot_rim_grazing_ratio_pct_delta": round(
                    after_metrics["hot_rim_grazing_ratio_pct"] - before_metrics["hot_rim_grazing_ratio_pct"], 3
                ),
                "specular_clip_245_ratio_pct_delta": round(
                    after_metrics["specular_clip_245_ratio_pct"] - before_metrics["specular_clip_245_ratio_pct"], 3
                ),
                "edge_contrast_spike_p99_delta": round(
                    after_metrics["edge_contrast_spike_p99"] - before_metrics["edge_contrast_spike_p99"], 2
                ),
                "atmospheric_depth_score_delta": round(
                    after_metrics["atmospheric_depth_score"] - before_metrics["atmospheric_depth_score"], 2
                ),
                "ar_optics_score_delta": round(
                    after_metrics["ar_optics_score_0_100"] - before_metrics["ar_optics_score_0_100"], 2
                ),
                "midtone_sharpness_retention_pct": round(mid_ret, 2),
            },
        })

    proof_path = RENDERS_DIR / "before_after_ar_atmosphere_proof.png"
    build_proof_sheet_4x2(entries, proof_path)

    avg_before_score = sum(p["before"]["ar_optics_score_0_100"] for p in report_plates) / len(report_plates)
    avg_after_score = sum(p["after"]["ar_optics_score_0_100"] for p in report_plates) / len(report_plates)
    avg_before_hot = sum(p["before"]["hot_edge_clip_ratio_pct"] for p in report_plates) / len(report_plates)
    avg_after_hot = sum(p["after"]["hot_edge_clip_ratio_pct"] for p in report_plates) / len(report_plates)
    avg_before_clip = sum(p["before"]["specular_clip_245_ratio_pct"] for p in report_plates) / len(report_plates)
    avg_after_clip = sum(p["after"]["specular_clip_245_ratio_pct"] for p in report_plates) / len(report_plates)

    audit = {
        "schema": "teleion.ap_r17.ar_atmosphere_audit.v3",
        "backend": "pil" if HAS_PIL else "pure_python_stdlib",
        "proof_sheet": "renders/before_after_ar_atmosphere_proof.png",
        "summary": {
            "plates_processed": len(report_plates),
            "all_after_ap_r17_pass": all(p["after"]["ap_r17_pass"] for p in report_plates),
            "avg_hot_edge_clip_pct_before": round(avg_before_hot, 3),
            "avg_hot_edge_clip_pct_after": round(avg_after_hot, 3),
            "avg_specular_clip_245_pct_before": round(avg_before_clip, 3),
            "avg_specular_clip_245_pct_after": round(avg_after_clip, 3),
            "avg_ar_optics_score_before": round(avg_before_score, 2),
            "avg_ar_optics_score_after": round(avg_after_score, 2),
            "avg_ar_optics_score_delta": round(avg_after_score - avg_before_score, 2),
        },
        "ffmpeg_filters": {
            name: get_ffmpeg_ar_atmosphere_filter(name) for name in AR_PRESETS
        },
        "plates": report_plates,
    }

    audit_path = REPORTS_DIR / "ar_atmosphere_audit.json"
    audit_path.write_text(json.dumps(audit, indent=2) + "\n", encoding="utf-8")
    return audit


def _make_synthetic_hot_edge_plate(w: int = 160, h: int = 96) -> RgbImage:
    """Generates a deterministic synthetic 3D scene with harsh 255 white Fresnel rims & crushed shadows."""
    img = RgbImage(w, h)
    data = img.data
    cx, cy = w * 0.50, h * 0.54
    rad = min(w, h) * 0.34
    for y in range(h):
        yn = y / max(h - 1, 1)
        for x in range(w):
            xn = x / max(w - 1, 1)
            o = (y * w + x) * 3
            dx = x - cx
            dy = y - cy
            d = math.hypot(dx, dy)
            if d > rad + 1.5:
                # Upper sky gradient + crushed dark lower floor with grid seams
                if yn < 0.44:
                    sky = int(85 + 75 * (1.0 - yn / 0.44) + 18 * xn)
                    data[o] = min(230, sky - 6)
                    data[o + 1] = min(230, sky)
                    data[o + 2] = min(238, sky + 12)
                else:
                    tile = 18 if ((x // 12 + y // 8) & 1) == 0 else 2
                    floor_v = 1 if yn > 0.62 else int(3 + 38 * (0.62 - yn) / 0.18)
                    v = min(255, floor_v + (tile if floor_v > 6 else 0))
                    data[o] = v
                    data[o + 1] = v
                    data[o + 2] = min(255, v + 2)
            elif d >= rad - 2.0:
                # Harsh blown-out 255 white Fresnel silhouette rim (classic un-clamped F90=1.0 bug)
                data[o] = 255
                data[o + 1] = 255
                data[o + 2] = 255
            else:
                # 3D Lambertian-shaded textured metallic-stone hero sphere
                nx = dx / rad
                ny = dy / rad
                nz = math.sqrt(max(0.0, 1.0 - nx * nx - ny * ny))
                ndotl = max(0.0, nx * 0.55 - ny * 0.62 + nz * 0.56)
                tex = ((x * 3 ^ y * 5) & 15) - 7
                base = int(38 + 155 * ndotl + tex)
                # Specular hot spot clipping near 255
                spec = 95 if (ndotl > 0.88) else 0
                data[o] = max(0, min(255, base + spec + 8))
                data[o + 1] = max(0, min(255, base + spec + 2))
                data[o + 2] = max(0, min(255, base + spec - 8))
    return img


def run_self_test() -> int:
    """Self-test verifying AP-R17 detection, AR post-pass improvement, FFmpeg emitter, and zero leaks."""
    print(f"[AP-R17 self-test] backend={'pil' if HAS_PIL else 'pure_python_stdlib'} numpy={HAS_NUMPY}")

    # 1. Synthetic hot-edge & crushed-black stress test
    synth = _make_synthetic_hot_edge_plate(160, 96)
    m_before = analyze_image(synth)
    assert "HOT_WHITE_EDGE_BLOWOUT" in m_before["flags"], f"Expected HOT_WHITE_EDGE_BLOWOUT, got {m_before}"
    assert "HARSH_SPECULAR_CLIP" in m_before["flags"], f"Expected HARSH_SPECULAR_CLIP, got {m_before}"
    assert m_before["hot_edge_clip_ratio_pct"] > 5.0
    assert m_before["specular_clip_245_ratio_pct"] > 1.0

    synth_after = apply_ar_atmosphere_pass(synth, preset="cinema_velvet")
    m_after = analyze_image(synth_after)
    assert m_after["hot_edge_clip_ratio_pct"] < m_before["hot_edge_clip_ratio_pct"] * 0.15, (
        f"Hot-edge ratio did not drop sufficiently: {m_before['hot_edge_clip_ratio_pct']} -> {m_after['hot_edge_clip_ratio_pct']}"
    )
    assert m_after["specular_clip_245_ratio_pct"] == 0.0, f"Specular clip not eliminated: {m_after}"
    assert m_after["ar_optics_score_0_100"] > m_before["ar_optics_score_0_100"] + 25.0, (
        f"AR score did not improve strongly: {m_before['ar_optics_score_0_100']} -> {m_after['ar_optics_score_0_100']}"
    )
    assert m_after["ap_r17_pass"], f"After synthetic plate failed AP-R17 gate: {m_after}"

    # 2. Pure-stdlib PNG round-trip verification (always exercised!)
    scratch_png = RENDERS_DIR / ".selftest_tmp.png"
    try:
        _pure_write_png(synth_after, scratch_png)
        reloaded = _pure_read_png(scratch_png)
        assert reloaded.width == synth_after.width and reloaded.height == synth_after.height
        assert reloaded.data == synth_after.data, "Pure-stdlib PNG round-trip byte mismatch!"
    finally:
        if scratch_png.exists():
            scratch_png.unlink()

    home_prefix = "/" + "Users" + "/"
    # 3. FFmpeg filtergraph emitter validation
    for preset_name in AR_PRESETS:
        ff = get_ffmpeg_ar_atmosphere_filter(preset_name)
        fc = ff["filter_complex"]
        assert "[0:v]" in fc and "[v_ar_out]" in fc
        assert "curves=" in fc and "gblur=" in fc and "blend=" in fc
        assert home_prefix not in fc and home_prefix not in ff["cli_snippet"]

    # 4. Verify real-plate audit outputs if already generated
    audit_path = REPORTS_DIR / "ar_atmosphere_audit.json"
    proof_path = RENDERS_DIR / "before_after_ar_atmosphere_proof.png"
    if audit_path.is_file() and proof_path.is_file():
        raw_text = audit_path.read_text(encoding="utf-8")
        assert home_prefix not in raw_text, "Hardcoded home path leaked into ar_atmosphere_audit.json!"
        audit = json.loads(raw_text)
        assert audit["summary"]["plates_processed"] == 4
        assert audit["summary"]["all_after_ap_r17_pass"] is True, f"Audit plates did not all pass: {audit['summary']}"
        assert audit["summary"]["avg_ar_optics_score_after"] > audit["summary"]["avg_ar_optics_score_before"]
        print(
            f"[AP-R17 self-test] Real-plate audit verified: "
            f"hot_edge {audit['summary']['avg_hot_edge_clip_pct_before']:.2f}% -> {audit['summary']['avg_hot_edge_clip_pct_after']:.2f}%, "
            f"clip245 {audit['summary']['avg_specular_clip_245_pct_before']:.2f}% -> {audit['summary']['avg_specular_clip_245_pct_after']:.2f}%, "
            f"score {audit['summary']['avg_ar_optics_score_before']:.1f} -> {audit['summary']['avg_ar_optics_score_after']:.1f}"
        )

    print(
        f"[AP-R17 self-test] PASS! Synthetic hot_edge {m_before['hot_edge_clip_ratio_pct']:.2f}% -> "
        f"{m_after['hot_edge_clip_ratio_pct']:.2f}%, clip245 {m_before['specular_clip_245_ratio_pct']:.2f}% -> "
        f"{m_after['specular_clip_245_ratio_pct']:.2f}%, score {m_before['ar_optics_score_0_100']:.1f} -> "
        f"{m_after['ar_optics_score_0_100']:.1f}"
    )
    return 0


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description="AP-R17 Optical Critic & Cinema AR Atmosphere v3 Processor")
    parser.add_argument("--self-test", action="store_true", help="Run AP-R17 self-test & leak verification")
    parser.add_argument("--process-plates", action="store_true", help="Process 4 real Teleion flagship plates & proof sheet")
    parser.add_argument("--analyze", type=str, default=None, help="Analyze a single PNG image and print JSON")
    parser.add_argument("--preset", type=str, default=None, choices=list(AR_PRESETS.keys()), help="Override optical preset")
    parser.add_argument("--print-ffmpeg", action="store_true", help="Print reusable FFmpeg filtergraph JSON")
    args = parser.parse_args(argv)

    if args.self_test:
        return run_self_test()
    if args.print_ffmpeg:
        print(json.dumps(get_ffmpeg_ar_atmosphere_filter(args.preset or "cinema_velvet"), indent=2))
        return 0
    if args.analyze:
        print(json.dumps(analyze_image(args.analyze), indent=2))
        return 0

    audit = process_flagship_plates(preset_override=args.preset)
    print(json.dumps(audit["summary"], indent=2))
    for pl in audit["plates"]:
        b, a, d = pl["before"], pl["after"], pl["deltas"]
        print(
            f"  {pl['id']:25s} | hot_edge: {b['hot_edge_clip_ratio_pct']:5.2f}% -> {a['hot_edge_clip_ratio_pct']:5.2f}% | "
            f"clip245: {b['specular_clip_245_ratio_pct']:5.2f}% -> {a['specular_clip_245_ratio_pct']:5.2f}% | "
            f"spikeP99: {b['edge_contrast_spike_p99']:5.1f} -> {a['edge_contrast_spike_p99']:5.1f} | "
            f"atm: {b['atmospheric_depth_score']:5.1f} -> {a['atmospheric_depth_score']:5.1f} | "
            f"score: {b['ar_optics_score_0_100']:5.1f} -> {a['ar_optics_score_0_100']:5.1f} ({d['ar_optics_score_delta']:+5.1f}) | "
            f"midSharp: {d['midtone_sharpness_retention_pct']:5.1f}% | pass={a['ap_r17_pass']}"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
