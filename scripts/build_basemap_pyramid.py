#!/usr/bin/env python3
"""
Google-Maps-style Sparse Multi-Level Static Basemap Pyramid Builder for 《奇點世界・銀鷗島》.

Architecture:
  - Beneath the transparent 5m×5m coordinate grid = Pure Static Multi-Level Basemap (`z/x/y.webp`).
  - Above the transparent 5m×5m coordinate grid = Discrete & Dynamic Objects (roofs, walls, piers,
    trees, 3-tier mountain peaks, boulders, stone pillars, live farmland, vehicles, residents, player).
  - Every tile (z, tx, ty) is rendered onto a (512 + 2*GUTTER) canvas using exact continuous
    world coordinates (0..38425) + 32px Google Buffer Gutter cropped to exact 512×512:
      -> Mathematically 0.00px horizontal seams across every river, road, coast & hillshade.
      -> Mathematically 0.00px vertical alignment across z=0..8 & the transparent 5m coordinate grid.
"""

import json
import math
import os
import sys
import time
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

ROOT = Path("/home/tanger/Projects/singularity_world")
WORLD_JSON = ROOT / "web/data/island-5m-world.json"
TILES5M_DIR = ROOT / "web/maps/tiles5m"
OUT_DIR = ROOT / "web/maps/basemap"

TILE_SIZE = 512
GUTTER = 32
PAD_SIZE = TILE_SIZE + GUTTER * 2

# Exact LUT class constants matching island-5m-engine.js
LUT_DEEP_SEA = 0
LUT_SHALLOW_SEA = 1
LUT_SAND = 2
LUT_GRASS = 3
LUT_FOREST = 4
LUT_HIGHLAND = 5
LUT_MOUNTAIN = 6
LUT_RIVER = 7

# Worker globals (initialized once per worker process via fork/init)
G_WORLD = None
G_LUT_CLS = None
G_LUT_ELEV = None
G_LUT_SIZE = 512
G_WORLD_TILES = 38425
G_TEX = {}
G_RIVERS = []
G_HIGHWAYS = []
G_TOWNS = []


def _hash2_vec(ix: np.ndarray, iy: np.ndarray, seed: int) -> np.ndarray:
    """Fast deterministic continuous 2D hash matching JS smoothNoise character."""
    x = ix.astype(np.int64)
    y = iy.astype(np.int64)
    h = (x * 374761393 + y * 668265263 + seed * 1442695041) & 0xFFFFFFFF
    h = ((h ^ (h >> 13)) * 1274126177) & 0xFFFFFFFF
    h = (h ^ (h >> 16)) & 0xFFFFFFFF
    return h.astype(np.float32) * (1.0 / 4294967296.0)


def smooth_noise_vec(wx: np.ndarray, wy: np.ndarray, scale: float, seed: int) -> np.ndarray:
    """Vectorized bilinear smoothstep value noise in world coordinates."""
    sx = wx / scale
    sy = wy / scale
    x0 = np.floor(sx).astype(np.int64)
    y0 = np.floor(sy).astype(np.int64)
    fx = (sx - x0).astype(np.float32)
    fy = (sy - y0).astype(np.float32)
    ux = fx * fx * (3.0 - 2.0 * fx)
    uy = fy * fy * (3.0 - 2.0 * fy)
    n00 = _hash2_vec(x0, y0, seed)
    n10 = _hash2_vec(x0 + 1, y0, seed)
    n01 = _hash2_vec(x0, y0 + 1, seed)
    n11 = _hash2_vec(x0 + 1, y0 + 1, seed)
    return (
        n00 * (1.0 - ux) * (1.0 - uy)
        + n10 * ux * (1.0 - uy)
        + n01 * (1.0 - ux) * uy
        + n11 * ux * uy
    )


def sample_lut_weights(wx: np.ndarray, wy: np.ndarray):
    """Exact parity with island-5m-engine.js sampleLutBiomeWeights() + elevation."""
    assert G_LUT_CLS is not None and G_LUT_ELEV is not None
    ls = G_LUT_SIZE
    wt = G_WORLD_TILES
    fx = (wx + 0.5) / wt * ls - 0.5
    fy = (wy + 0.5) / wt * ls - 0.5
    x0 = np.floor(fx).astype(np.int32)
    y0 = np.floor(fy).astype(np.int32)
    ux = (fx - x0).astype(np.float32)
    uy = (fy - y0).astype(np.float32)
    ux = ux * ux * (3.0 - 2.0 * ux)
    uy = uy * uy * (3.0 - 2.0 * uy)

    x0c = np.clip(x0, 0, ls - 1)
    x1c = np.clip(x0 + 1, 0, ls - 1)
    y0c = np.clip(y0, 0, ls - 1)
    y1c = np.clip(y0 + 1, 0, ls - 1)

    c00 = G_LUT_CLS[y0c, x0c]
    c10 = G_LUT_CLS[y0c, x1c]
    c01 = G_LUT_CLS[y1c, x0c]
    c11 = G_LUT_CLS[y1c, x1c]

    w00 = (1.0 - ux) * (1.0 - uy)
    w10 = ux * (1.0 - uy)
    w01 = (1.0 - ux) * uy
    w11 = ux * uy

    deep_w = (
        np.where(c00 == LUT_DEEP_SEA, w00, 0.0)
        + np.where(c10 == LUT_DEEP_SEA, w10, 0.0)
        + np.where(c01 == LUT_DEEP_SEA, w01, 0.0)
        + np.where(c11 == LUT_DEEP_SEA, w11, 0.0)
    )
    shal_w = (
        np.where(c00 == LUT_SHALLOW_SEA, w00, 0.0)
        + np.where(c10 == LUT_SHALLOW_SEA, w10, 0.0)
        + np.where(c01 == LUT_SHALLOW_SEA, w01, 0.0)
        + np.where(c11 == LUT_SHALLOW_SEA, w11, 0.0)
    )
    sand_w = (
        np.where(c00 == LUT_SAND, w00, 0.0)
        + np.where(c10 == LUT_SAND, w10, 0.0)
        + np.where(c01 == LUT_SAND, w01, 0.0)
        + np.where(c11 == LUT_SAND, w11, 0.0)
    )
    forest_w = (
        np.where(c00 == LUT_FOREST, w00, 0.0)
        + np.where(c10 == LUT_FOREST, w10, 0.0)
        + np.where(c01 == LUT_FOREST, w01, 0.0)
        + np.where(c11 == LUT_FOREST, w11, 0.0)
    )
    mtn_w = (
        np.where(c00 == LUT_MOUNTAIN, w00, np.where(c00 == LUT_HIGHLAND, w00 * 0.52, 0.0))
        + np.where(c10 == LUT_MOUNTAIN, w10, np.where(c10 == LUT_HIGHLAND, w10 * 0.52, 0.0))
        + np.where(c01 == LUT_MOUNTAIN, w01, np.where(c01 == LUT_HIGHLAND, w01 * 0.52, 0.0))
        + np.where(c11 == LUT_MOUNTAIN, w11, np.where(c11 == LUT_HIGHLAND, w11 * 0.52, 0.0))
    )
    elev = (
        G_LUT_ELEV[y0c, x0c] * w00
        + G_LUT_ELEV[y0c, x1c] * w10
        + G_LUT_ELEV[y1c, x0c] * w01
        + G_LUT_ELEV[y1c, x1c] * w11
    ) * (1.0 / 255.0)

    water_w = np.minimum(1.0, deep_w + shal_w)

    # Exact C-infinity harbor bay coves matching island-5m-engine.js!
    # 1. White Gull Harbor (east bay)
    wgh_dx = wx - 28558.0
    wgh_dy = wy - 18199.0
    m_wgh = (wgh_dx > 9.0) & (wgh_dx < 96.0) & (np.abs(wgh_dy) < 68.0)
    if np.any(m_wgh):
        cove_y = np.exp(-(wgh_dy[m_wgh] ** 2) / (2.0 * 22.0 * 22.0))
        cove_x = np.clip((wgh_dx[m_wgh] - 11.2) / 5.5, 0.0, 1.0)
        cove_w = cove_y * cove_x * 0.94
        shal_w[m_wgh] = np.maximum(shal_w[m_wgh], np.minimum(1.0, cove_w))
        water_w[m_wgh] = np.minimum(1.0, deep_w[m_wgh] + shal_w[m_wgh])

    # 2. Gull Tail Port (S), West Strait Ferry (W), North Cape Beacon (N)
    port_coves = (
        (20226.0, 19625.0, 0.0, 1.0, 11.6),
        (6867.0, 10544.0, -1.0, 0.0, 13.6),
        (17749.0, 4165.0, 0.0, -1.0, 11.6),
    )
    for pcx, pcy, ddx, ddy, off0 in port_coves:
        pdx = wx - pcx
        pdy = wy - pcy
        fwd = pdx * ddx + pdy * ddy
        lat = np.abs(pdx * ddy - pdy * ddx)
        mp = (fwd > off0 - 6.0) & (fwd < 238.0) & (lat < 110.0)
        if np.any(mp):
            fm = fwd[mp]
            lm = lat[mp]
            sig = 16.5 + np.maximum(0.0, fm - off0) * 0.24
            lat_g = np.exp(-(lm * lm) / (2.0 * sig * sig))
            fwd_r = np.clip((fm - off0) / 4.8, 0.0, 1.0)
            pcove = lat_g * fwd_r * 0.95
            shal_w[mp] = np.maximum(shal_w[mp], np.minimum(1.0, pcove))
            water_w[mp] = np.minimum(1.0, deep_w[mp] + shal_w[mp])
            sand_sig = sig * 1.48
            sapron = (
                np.exp(-(lm * lm) / (2.0 * sand_sig * sand_sig))
                * np.clip((fm - (off0 - 3.5)) / 5.5, 0.0, 1.0)
                * 0.85
            )
            sand_w[mp] = np.maximum(sand_w[mp], np.minimum(1.0, sapron))

    return deep_w, shal_w, water_w, sand_w, forest_w, mtn_w, elev


def sample_world_tex(tex_arr: np.ndarray, wx: np.ndarray, wy: np.ndarray, repeat_tiles: float, seed: int = 19) -> np.ndarray:
    """Sample a seamless hand-painted watercolor texture with dual-scale rotated + noise-warped blending (ZERO wallpaper repetition!)."""
    th, tw, _ = tex_arr.shape
    # Gentle continuous world-space domain warp breaks all periodic wallpaper grids while staying 100% continuous across tile seams!
    warp_s = repeat_tiles * 1.7
    dw_x = (smooth_noise_vec(wx, wy, warp_s, seed) - 0.5) * (repeat_tiles * 0.42)
    dw_y = (smooth_noise_vec(wx, wy, warp_s, seed + 17) - 0.5) * (repeat_tiles * 0.42)

    def _sample(sx: np.ndarray, sy: np.ndarray, rep: float) -> np.ndarray:
        u = np.mod(sx / rep, 1.0) * tw
        v = np.mod(sy / rep, 1.0) * th
        x0 = np.floor(u).astype(np.int32) % tw
        y0 = np.floor(v).astype(np.int32) % th
        x1 = (x0 + 1) % tw
        y1 = (y0 + 1) % th
        fx = (u - np.floor(u)).astype(np.float32)[..., None]
        fy = (v - np.floor(v)).astype(np.float32)[..., None]
        return (
            tex_arr[y0, x0] * (1.0 - fx) * (1.0 - fy)
            + tex_arr[y0, x1] * fx * (1.0 - fy)
            + tex_arr[y1, x0] * (1.0 - fx) * fy
            + tex_arr[y1, x1] * fx * fy
        )

    a = _sample(wx + dw_x, wy + dw_y, repeat_tiles)
    # Second layer rotated 37 deg at golden-ratio scale (1.618x) -> completely eliminates visible tiling periodicity!
    rx = wx * 0.7986 - wy * 0.6018 + dw_y * 0.7
    ry = wx * 0.6018 + wy * 0.7986 - dw_x * 0.7
    b = _sample(rx, ry, repeat_tiles * 1.618)
    mix_w = (0.35 + 0.30 * smooth_noise_vec(wx, wy, repeat_tiles * 2.3, seed + 41))[..., None]
    return a * (1.0 - mix_w) + b * mix_w


def _dist_seg_sq_grid(wx: np.ndarray, wy: np.ndarray, ax: float, ay: float, bx: float, by: float) -> np.ndarray:
    abx = bx - ax
    aby = by - ay
    ab2 = abx * abx + aby * aby
    if ab2 < 1e-6:
        return (wx - ax) ** 2 + (wy - ay) ** 2
    t = np.clip(((wx - ax) * abx + (wy - ay) * aby) / ab2, 0.0, 1.0)
    dx = wx - (ax + abx * t)
    dy = wy - (ay + aby * t)
    return dx * dx + dy * dy


def render_tile(args):
    z, tx, ty = args
    n = 1 << z
    wt = float(G_WORLD_TILES)
    tile_span_w = wt / n
    px_step_w = tile_span_w / TILE_SIZE

    w0x = tx * tile_span_w - GUTTER * px_step_w
    w0y = ty * tile_span_w - GUTTER * px_step_w

    xs = w0x + (np.arange(PAD_SIZE, dtype=np.float32) + 0.5) * px_step_w
    ys = w0y + (np.arange(PAD_SIZE, dtype=np.float32) + 0.5) * px_step_w
    wx, wy = np.meshgrid(xs, ys)

    deep_w, shal_w, water_w, sand_w, forest_w, mtn_w, elev = sample_lut_weights(wx, wy)

    # Exact shoreline modulation matching island-5m-engine.js
    coast_wave = (
        (smooth_noise_vec(wx, wy, 42.0, 173) - 0.5) * 0.22
        + (smooth_noise_vec(wx, wy, 15.0, 211) - 0.5) * 0.08
    )
    water_field = water_w + coast_wave
    deep_field = deep_w + coast_wave * 0.55

    # Choose world-space texture repeat scale by zoom so textures stay painterly without moire
    tex_scale = max(6.0, px_step_w * 54.0) if z <= 5 else max(3.8, px_step_w * 60.0)

    tex_grass = sample_world_tex(G_TEX["grass"], wx, wy, tex_scale, 19)
    tex_sand = sample_world_tex(G_TEX["sand"], wx, wy, tex_scale * 0.92, 37)
    tex_sea = sample_world_tex(G_TEX["sea"], wx, wy, tex_scale * 1.35, 53)
    tex_mtn = sample_world_tex(G_TEX["mtn"], wx, wy, tex_scale * 1.25, 71)
    tex_forest = sample_world_tex(G_TEX["forest"], wx, wy, tex_scale * 1.15, 89)

    # Subtle watercolor paper & macro landscape wash (makes large meadows look hand-painted, never flat!)
    macro_wash = (smooth_noise_vec(wx, wy, 480.0, 311) - 0.5) * 16.0 + (
        smooth_noise_vec(wx, wy, 120.0, 317) - 0.5
    ) * 9.0

    # --- 1. Base Meadow Land ---
    rgb = tex_grass.copy()
    rgb[..., 0] = np.clip(rgb[..., 0] + macro_wash * 0.80, 0, 255)
    rgb[..., 1] = np.clip(rgb[..., 1] + macro_wash * 0.65, 0, 255)
    rgb[..., 2] = np.clip(rgb[..., 2] + macro_wash * 0.30, 0, 255)

    # --- 2. Coastal Sand Beaches (normalized by land fraction -> zero green slivers along wet beaches) ---
    land_frac = np.maximum(0.25, 1.0 - water_w)
    sand_score = (sand_w / land_frac) + coast_wave * 0.55
    sand_alpha = np.clip((sand_score - 0.34) / 0.24, 0.0, 1.0)[..., None]
    rgb = rgb * (1.0 - sand_alpha) + tex_sand * sand_alpha

    # --- 3. Woodland Canopy Bed (organic watercolor pine/oak canopy at macro z<=4, softly opening to forest floor at z>=6) ---
    f_noise = smooth_noise_vec(wx, wy, 11.0, 83) * 0.44 + smooth_noise_vec(wx, wy, 4.8, 91) * 0.28
    forest_score = forest_w * 0.68 + f_noise
    forest_mask = np.clip((forest_score - 0.48) / 0.20, 0.0, 1.0)
    canopy_strength = 0.88 if z <= 4 else (0.58 if z <= 6 else (0.38 if z == 7 else 0.26))
    forest_a = (forest_mask * canopy_strength)[..., None]
    # Organic painterly woodland shade (multi-scale canopy dappling instead of grid repeats!)
    f_dapple = (smooth_noise_vec(wx, wy, 22.0 if z >= 5 else max(12.0, px_step_w * 9.0), 401) - 0.5) * 26.0
    forest_col = (
        tex_forest * 0.48
        + np.array([72.0, 102.0, 48.0], dtype=np.float32) * 0.52
        + f_dapple[..., None] * np.array([0.7, 0.9, 0.45], dtype=np.float32)
    )
    forest_col = np.clip(forest_col, 0, 255)
    if z <= 6:
        _, _, _, _, fw_nw, _, _ = sample_lut_weights(wx - max(6.0, px_step_w * 2.2), wy - max(6.0, px_step_w * 2.2))
        edge_sh = np.clip((fw_nw - forest_w) * 1.6, 0.0, 0.36)[..., None]
        forest_col = forest_col * (1.0 - edge_sh * 0.48)
    rgb = rgb * (1.0 - forest_a) + forest_col * forest_a

    # --- 4. Sculpted 3D Watercolor Mountain Relief (Warm Granite Ridges + Cool Slate-Indigo SE Shadows, ZERO chalk whiteout!) ---
    m_noise = (smooth_noise_vec(wx, wy, 11.0, 71) - 0.5) * 0.44 + (
        smooth_noise_vec(wx, wy, 4.8, 72) - 0.5
    ) * 0.22
    rock_score = mtn_w + m_noise
    rock_mask = np.clip((rock_score - 0.30) / 0.24, 0.0, 1.0)
    if np.any(rock_mask > 0.01):
        def ridge_h(rx, ry):
            r1 = 1.0 - np.abs(smooth_noise_vec(rx, ry, 520.0, 501) * 2.0 - 1.0)
            r2 = 1.0 - np.abs(smooth_noise_vec(rx, ry, 180.0, 503) * 2.0 - 1.0)
            r3 = 1.0 - np.abs(smooth_noise_vec(rx, ry, 54.0, 509) * 2.0 - 1.0)
            return r1 * r1 * 0.46 + r2 * r2 * 0.36 + r3 * r3 * 0.18

        eps = max(5.0, px_step_w * 1.8)
        _, _, _, _, _, m_e, e_e = sample_lut_weights(wx + eps, wy)
        _, _, _, _, _, m_w, e_w = sample_lut_weights(wx - eps, wy)
        _, _, _, _, _, m_s, e_s = sample_lut_weights(wx, wy + eps)
        _, _, _, _, _, m_n, e_n = sample_lut_weights(wx, wy - eps)

        h_c = elev * 1.2 + mtn_w * 0.70 + ridge_h(wx, wy) * (0.35 + 0.65 * mtn_w)
        h_dx = ((e_e - e_w) * 1.2 + (m_e - m_w) * 0.70 + (ridge_h(wx + eps, wy) - ridge_h(wx - eps, wy)) * (0.35 + 0.65 * mtn_w)) / (2.0 * eps)
        h_dy = ((e_s - e_n) * 1.2 + (m_s - m_n) * 0.70 + (ridge_h(wx, wy + eps) - ridge_h(wx, wy - eps)) * (0.35 + 0.65 * mtn_w)) / (2.0 * eps)

        # Crisp NW (315 deg) sunlight -> rich cartographic physical relief shading (matched across z=5..6 for 0.00 seam!)
        slope_gain = 260.0 if z <= 3 else (150.0 if z <= 6 else (112.0 if z == 7 else 88.0))
        shade = np.clip((-h_dx * 0.707 - h_dy * 0.707) * slope_gain, -0.78, 0.78)
        # Base warm alpine granite stone (midtone ~142, never chalk white!)
        stone_base = tex_mtn * 0.42 + np.array([148.0, 138.0, 122.0], dtype=np.float32) * 0.58
        lit = np.maximum(0.0, shade)[..., None]
        shd = np.maximum(0.0, -shade)[..., None]
        crest_tint = np.clip((h_c - 1.72) * 1.1, 0.0, 0.28)[..., None]
        mtn_col = (
            stone_base * (1.0 - shd * 0.46 - lit * 0.12)
            + np.array([218.0, 206.0, 182.0], dtype=np.float32) * (lit * 0.46)
            + np.array([70.0, 78.0, 94.0], dtype=np.float32) * (shd * 0.44)
            + np.array([235.0, 232.0, 224.0], dtype=np.float32) * (crest_tint * 0.45)
        )
        mtn_col = np.clip(mtn_col, 0, 255)
        mtn_strength = 0.95 if z <= 6 else 0.86
        ma = (rock_mask * mtn_strength)[..., None]
        rgb = rgb * (1.0 - ma) + mtn_col * ma

    # --- 5. Major Town Interior Ground Footprints (pure flat ground under the transparent grid!) ---
    wgh_in = (wx >= 28558 - 14.5) & (wx <= 28558 + 10.5) & (wy >= 18199 - 15.5) & (wy <= 18199 + 16.5)
    if np.any(wgh_in):
        rgb[wgh_in] = tex_sand[wgh_in]
    wgh_farm = (wx >= 28558 - 25.5) & (wx <= 28558 - 16.5) & (wy >= 18199 - 6.5) & (wy <= 18199 + 1.5)
    if np.any(wgh_farm):
        tex_farm = sample_world_tex(G_TEX["farmland"], wx, wy, max(3.5, tex_scale * 0.85), 103)
        rgb[wgh_farm] = tex_farm[wgh_farm]

    # --- 6. Ocean, Turquoise Shallows, Bathymetry Contours & Coastal Surf Foam ---
    water_alpha = np.clip((water_field - 0.46) / 0.08, 0.0, 1.0)
    deep_alpha = np.clip((deep_field - 0.38) / 0.28, 0.0, 1.0)

    # Organic ocean watercolor swell (soften texture weight at macro so ocean looks velvety painted, never tiled!)
    sea_tex_w = 0.34 if z <= 4 else 0.56
    sea_swell = (smooth_noise_vec(wx, wy, max(24.0, px_step_w * 18.0), 613) - 0.5) * 14.0
    shallow_col = tex_sea * sea_tex_w + np.array([136.0, 206.0, 210.0], dtype=np.float32) * (1.0 - sea_tex_w) + sea_swell[..., None] * 0.5
    deep_col = tex_sea * (sea_tex_w * 0.65) + np.array([78.0, 138.0, 156.0], dtype=np.float32) * (1.0 - sea_tex_w * 0.65) + sea_swell[..., None] * 0.65
    bath_ring = (np.sin(water_field * 24.0) * 0.5 + 0.5) * np.clip(1.0 - deep_alpha * 1.4, 0.0, 1.0) * water_alpha
    sea_col = shallow_col * (1.0 - deep_alpha[..., None]) + deep_col * deep_alpha[..., None]
    sea_col = np.clip(sea_col + bath_ring[..., None] * 7.0, 0, 255)

    # Luminous coastal surf foam right along the shoreline (water_field ~ 0.49..0.55)
    foam = np.exp(-((water_field - 0.515) ** 2) / (2.0 * 0.024 * 0.024))
    sea_col = sea_col * (1.0 - foam[..., None] * 0.55) + np.array([242.0, 250.0, 248.0], dtype=np.float32) * (foam[..., None] * 0.55)

    # Subtle shoreline wet-sand darkening right on the land side of the surf
    wet_shore = np.exp(-((water_field - 0.44) ** 2) / (2.0 * 0.032 * 0.032)) * (1.0 - water_alpha)
    rgb = rgb * (1.0 - wet_shore[..., None] * 0.14)
    rgb = rgb * (1.0 - water_alpha[..., None]) + sea_col * water_alpha[..., None]

    # --- 7. Vector Rivers, Riparian Fertile Banks & Anti-Aliased Highways (with 32px Buffer Gutter -> 0.00px Seam!) ---
    # First check bounding box against tile padded extent
    min_wx, max_wx = float(xs[0]) - 24.0, float(xs[-1]) + 24.0
    min_wy, max_wy = float(ys[0]) - 24.0, float(ys[-1]) + 24.0

    # Natural fertile riparian grass banks along rivers (exact parity with island-5m-engine.js getChunk)
    for rv in G_RIVERS:
        pts = rv["points"]
        bb = rv["bbox"]
        if bb[2] < min_wx or bb[0] > max_wx or bb[3] < min_wy or bb[1] > max_wy:
            continue
        rw = float(rv.get("width_tiles", 3))
        rip_r2 = (rw + 7.5) ** 2
        min_d2 = np.full(wx.shape, 1e12, dtype=np.float32)
        for i in range(len(pts) - 1):
            ax, ay = pts[i]
            bx, by = pts[i + 1]
            if max(ax, bx) < min_wx - 20 or min(ax, bx) > max_wx + 20 or max(ay, by) < min_wy - 20 or min(ay, by) > max_wy + 20:
                continue
            d2 = _dist_seg_sq_grid(wx, wy, ax, ay, bx, by)
            min_d2 = np.minimum(min_d2, d2)
        rip_a = np.clip((rip_r2 - min_d2) / (rip_r2 * 0.55), 0.0, 1.0) * (1.0 - water_alpha)
        if np.any(rip_a > 0.01):
            rgb = rgb * (1.0 - rip_a[..., None] * 0.78) + tex_grass * (rip_a[..., None] * 0.78)

    img = Image.fromarray(np.clip(rgb, 0, 255).astype(np.uint8), mode="RGB")

    # Supersampled 2x vector overlay for silky smooth anti-aliased rivers & highways!
    def w2p(ptx: float, pty: float, scale2: float = 2.0):
        return ((ptx - w0x) / px_step_w * scale2, (pty - w0y) / px_step_w * scale2)

    has_vec = False
    active_rivers = []
    for rv in G_RIVERS:
        bb = rv["bbox"]
        if not (bb[2] < min_wx or bb[0] > max_wx or bb[3] < min_wy or bb[1] > max_wy):
            active_rivers.append(rv)
            has_vec = True
    # Static wilderness highways intentionally excluded (dynamic tread traces only)
    # White Gull Harbor canal check
    wgh_canal_in = not (28558 + 16 < min_wx or 28558 - 18 > max_wx or 18199 + 10 < min_wy or 18199 + 2 > max_wy)
    if wgh_canal_in:
        has_vec = True

    if has_vec:
        ov = Image.new("RGBA", (PAD_SIZE * 2, PAD_SIZE * 2), (0, 0, 0, 0))
        dr = ImageDraw.Draw(ov)

        # 7a. Rivers (3 combined passes -> ZERO internal rounded vertex caps!)
        rv_polylines = []
        for rv in active_rivers:
            pts_px = [w2p(p[0], p[1]) for p in rv["points"]]
            rw_px = max(3.0, (float(rv.get("width_tiles", 3)) * 1.9 / px_step_w) * 2.0)
            rv_polylines.append((pts_px, rw_px))
        if wgh_canal_in:
            # Smooth city canal connecting West Watergate (28541.5, 18204.5) straight to east bay (28571.5, 18205.0)
            cpts = [w2p(28541.5, 18204.6), w2p(28545.0, 18204.8), w2p(28558.0, 18204.9), w2p(28572.0, 18205.0)]
            cw_px = max(2.5, (2.2 / px_step_w) * 2.0)
            rv_polylines.append((cpts, cw_px))

        # Pass 1: bank embankment
        for pts_px, rw_px in rv_polylines:
            w1 = max(4, int(round(rw_px + 4.5)))
            dr.line(pts_px, fill=(72, 120, 128, 125), width=w1, joint="curve")
        # Pass 2: opaque turquoise river water
        for pts_px, rw_px in rv_polylines:
            w2 = max(3, int(round(rw_px)))
            dr.line(pts_px, fill=(126, 200, 216, 255), width=w2, joint="curve")
            # Round endcaps cleanly on start/end
            r2 = w2 * 0.5
            for ex, ey in (pts_px[0], pts_px[-1]):
                dr.ellipse((ex - r2, ey - r2, ex + r2, ey + r2), fill=(126, 200, 216, 255))
        # Pass 3: luminous river sheen
        for pts_px, rw_px in rv_polylines:
            w3 = max(1, int(round(rw_px * 0.34)))
            dr.line(pts_px, fill=(224, 248, 255, 78), width=w3, joint="curve")

        # 7b. Static wilderness highways intentionally disabled (v20261130r24/r25):
        # Wilderness paths are exclusively rendered dynamically from real resident/carriage tread heat,
        # NEVER pre-baked into static basemap tiles.

        ov_small = ov.resize((PAD_SIZE, PAD_SIZE), Image.Resampling.LANCZOS)
        img = Image.alpha_composite(img.convert("RGBA"), ov_small).convert("RGB")

    # Crop exact 512×512 center (discarding the 32px Buffer Gutter -> mathematically 0.00px seam!)
    out_img = img.crop((GUTTER, GUTTER, GUTTER + TILE_SIZE, GUTTER + TILE_SIZE))

    out_path = OUT_DIR / str(z) / str(tx) / f"{ty}.webp"
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_img.save(out_path, format="WEBP", quality=86, method=4)
    return (z, tx, ty)


def init_worker():
    global G_WORLD, G_LUT_CLS, G_LUT_ELEV, G_LUT_SIZE, G_WORLD_TILES, G_TEX, G_RIVERS, G_HIGHWAYS, G_TOWNS
    with open(WORLD_JSON, "r", encoding="utf-8") as f:
        G_WORLD = json.load(f)
    G_WORLD_TILES = int(G_WORLD["world_tiles"])
    lut_img = Image.open(TILES5M_DIR / "terrain_lut.png").convert("RGBA")
    lut_arr = np.array(lut_img)
    G_LUT_CLS = lut_arr[:, :, 0]
    G_LUT_ELEV = lut_arr[:, :, 1].astype(np.float32)
    G_LUT_SIZE = lut_arr.shape[0]

    for k, fname in (
        ("grass", "grass.webp"),
        ("sand", "sand.webp"),
        ("sea", "sea.webp"),
        ("forest", "forest.webp"),
        ("mtn", "mountain_strata.webp"),
        ("farmland", "farmland.webp"),
    ):
        G_TEX[k] = np.array(Image.open(TILES5M_DIR / fname).convert("RGB"), dtype=np.float32)

    G_RIVERS = []
    for rv in G_WORLD.get("rivers", []):
        pts = rv.get("points", [])
        if len(pts) < 2:
            continue
        xs = [p[0] for p in pts]
        ys = [p[1] for p in pts]
        G_RIVERS.append({**rv, "bbox": (min(xs) - 20, min(ys) - 20, max(xs) + 20, max(ys) + 20)})

    G_HIGHWAYS = []
    for hw in G_WORLD.get("highways", []):
        pts = hw.get("points", [])
        if len(pts) < 2:
            continue
        xs = [p[0] for p in pts]
        ys = [p[1] for p in pts]
        G_HIGHWAYS.append({**hw, "bbox": (min(xs) - 10, min(ys) - 10, max(xs) + 10, max(ys) + 10)})

    G_TOWNS = G_WORLD.get("towns", [])


def build_sparse_tile_list():
    with open(WORLD_JSON, "r", encoding="utf-8") as f:
        world = json.load(f)
    wt = float(world["world_tiles"])
    lut = np.array(Image.open(TILES5M_DIR / "terrain_lut.png").convert("RGBA"))
    cls = lut[:, :, 0]
    H, W = cls.shape

    tasks = []
    manifest_levels = {}

    def add_tile(z, tx, ty):
        n = 1 << z
        if 0 <= tx < n and 0 <= ty < n:
            manifest_levels.setdefault(z, set()).add((tx, ty))

    # z=0, 1: full coverage (always loaded fallback)
    for z in (0, 1):
        n = 1 << z
        for ty in range(n):
            for tx in range(n):
                add_tile(z, tx, ty)

    # z=2, 3, 4: all tiles touching land or shallow sea (+1 tile coastal halo)
    for z in (2, 3, 4):
        n = 1 << z
        for ty in range(n):
            y0 = max(0, int((ty - 0.15) * H / n))
            y1 = min(H, max(y0 + 1, int((ty + 1.15) * H / n)))
            for tx in range(n):
                x0 = max(0, int((tx - 0.15) * W / n))
                x1 = min(W, max(x0 + 1, int((tx + 1.15) * W / n)))
                if np.any(cls[y0:y1, x0:x1] != LUT_DEEP_SEA):
                    add_tile(z, tx, ty)

    # z=5: full land + coastal halo coverage so 1km / 500m views across the entire island stay razor-sharp (ZERO static highways!)
    n5 = 1 << 5
    for ty in range(n5):
        y0 = max(0, int((ty - 0.15) * H / n5))
        y1 = min(H, max(y0 + 1, int((ty + 1.15) * H / n5)))
        for tx in range(n5):
            x0 = max(0, int((tx - 0.15) * W / n5))
            x1 = min(W, max(x0 + 1, int((tx + 1.15) * W / n5)))
            if np.any(cls[y0:y1, x0:x1] != LUT_DEEP_SEA):
                add_tile(5, tx, ty)

    # z=6, 7, 8: ultra-sharp insets covering the 5 major towns + surrounding harbor bays + mountain pass!
    major_spots = [(t["tile"][0], t["tile"][1]) for t in world["towns"] if t.get("major")]
    major_spots.append((25732, 18213))  # Central mountain pass
    for z, rad in ((6, 1), (7, 1), (8, 1)):
        nz = 1 << z
        for wx, wy in major_spots:
            cx = int(wx / wt * nz)
            cy = int(wy / wt * nz)
            for dy in range(-rad, rad + 1):
                for dx in range(-rad, rad + 1):
                    add_tile(z, cx + dx, cy + dy)

    for z in sorted(manifest_levels.keys()):
        for tx, ty in sorted(manifest_levels[z]):
            tasks.append((z, tx, ty))
    return tasks, manifest_levels, world["world_tiles"]


def main():
    import argparse
    ap = argparse.ArgumentParser()
    ap.add_argument("--min-z", type=int, default=0, help="Only render tiles with z >= min-z (preserves hand-painted z=0..4)")
    ap.add_argument("--version", type=str, default="20261130r25", help="Manifest version string")
    args = ap.parse_args()

    t0 = time.time()
    all_tasks, manifest_levels, world_tiles = build_sparse_tile_list()
    tasks = [t for t in all_tasks if t[0] >= args.min_z]
    print(f"Building clean road-free sparse basemap pyramid: {len(tasks)} tiles (min_z={args.min_z}..{max(manifest_levels)})")
    for z in sorted(manifest_levels):
        if z >= args.min_z:
            print(f"  z={z}: {len(manifest_levels[z])} tiles")

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    workers = min(12, os.cpu_count() or 4)
    done = 0
    with ProcessPoolExecutor(max_workers=workers, initializer=init_worker) as pool:
        for _ in pool.map(render_tile, tasks, chunksize=4):
            done += 1
            if done % 60 == 0 or done == len(tasks):
                print(f"  rendered {done}/{len(tasks)} ({time.time() - t0:.1f}s)", flush=True)

    manifest_path = OUT_DIR / "manifest.json"
    existing_tiles = {}
    if args.min_z > 0 and manifest_path.exists():
        with open(manifest_path, "r", encoding="utf-8") as f:
            existing_tiles = json.load(f).get("tiles", {})

    merged_tiles = {}
    for z in range(0, max(manifest_levels.keys()) + 1):
        sz = str(z)
        if z < args.min_z and sz in existing_tiles:
            merged_tiles[sz] = existing_tiles[sz]
        elif z in manifest_levels:
            merged_tiles[sz] = [f"{tx}/{ty}" for (tx, ty) in sorted(manifest_levels[z])]

    manifest = {
        "version": args.version,
        "tile_size": TILE_SIZE,
        "world_tiles": world_tiles,
        "min_z": 0,
        "max_z": max(manifest_levels.keys()),
        "tiles": merged_tiles,
    }
    with open(manifest_path, "w", encoding="utf-8") as f:
        json.dump(manifest, f, separators=(",", ":"))

    total_bytes = sum(p.stat().st_size for p in OUT_DIR.rglob("*.webp"))
    print(f"DONE in {time.time() - t0:.1f}s! rendered {len(tasks)} tiles, total pyramid {total_bytes / (1024*1024):.2f} MB -> {manifest_path}")


if __name__ == "__main__":
    main()
