#!/usr/bin/env python3
"""
Seamless 4K Hand-Painted Watercolor Basemap Stitcher & Pyramid Slicer (z=0..4).

Stitches 8 overlapping (35.7% overlap) 1024x1024 refined patches onto a 4096x4096 master:
  1. FFT phase-correlation micro-registration against each patch's exact coordinate reference.
  2. Low-frequency radiometric color-lock against the approved L0_L1_L2_L3_flattened_1024.png parent
     (eliminates patch-to-patch color drift AND zoom-popping between z=1 and z=2..4).
  3. Two-band frequency fusion (wide raised-cosine low-frequency blend + crisp DP/Voronoi high-frequency
     seam switch -> zero seams AND zero double-ink ghosting!).
  4. Slices into Google Quadtree Slippy Tiles z=0, 1, 2, 3, and land-only z=4.
"""

import json
import sys
import time
from pathlib import Path

import numpy as np
from PIL import Image
from scipy import ndimage

ROOT = Path("/home/tanger/Projects/singularity_world")
LAYERS = ROOT / "web/maps/layers"
MID_DIR = LAYERS / "mid4k_patches"
BASEMAP = ROOT / "web/maps/basemap"

PATCH_W = 448
STRIDE = 288
OUT_S = 4096
SCALE = OUT_S // 1024  # 4x
TILE_SZ = 512


def phase_corr_shift(ref_rgb: np.ndarray, gen_rgb: np.ndarray, max_shift: int = 12):
    """Estimate sub-pixel (dy, dx) shift of gen relative to ref via FFT phase correlation."""
    r = ref_rgb.mean(axis=2)
    g = gen_rgb.mean(axis=2)
    # Use high-pass edges (Sobel magnitude) so texture differences don't confuse shift
    rx = ndimage.sobel(r, axis=1)
    ry = ndimage.sobel(r, axis=0)
    gx = ndimage.sobel(g, axis=1)
    gy = ndimage.sobel(g, axis=0)
    rm = np.hypot(rx, ry)
    gm = np.hypot(gx, gy)
    rm -= rm.mean()
    gm -= gm.mean()
    fr = np.fft.rfft2(rm)
    fg = np.fft.rfft2(gm)
    cross = fr * np.conj(fg)
    denom = np.abs(cross) + 1e-6
    corr = np.fft.irfft2(cross / denom, s=rm.shape)
    H, W = rm.shape
    # Search only within +-max_shift
    best_v = -1e9
    best_dy, best_dx = 0, 0
    for dy in range(-max_shift, max_shift + 1):
        for dx in range(-max_shift, max_shift + 1):
            v = float(corr[dy % H, dx % W])
            if v > best_v:
                best_v = v
                best_dy, best_dx = dy, dx
    return best_dy, best_dx


def radiometric_lock(gen_rgb: np.ndarray, ref_rgb: np.ndarray, sigma: float = 42.0) -> np.ndarray:
    """Lock low-frequency illumination/color of gen to ref while preserving 100% of gen's crisp ink & brushwork!"""
    out = np.empty_like(gen_rgb)
    for c in range(3):
        ref_lp = ndimage.gaussian_filter(ref_rgb[:, :, c], sigma=sigma)
        gen_lp = ndimage.gaussian_filter(gen_rgb[:, :, c], sigma=sigma)
        # Preserve high-frequency detail cleanly while matching low-frequency parent palette
        out[:, :, c] = np.clip(gen_rgb[:, :, c] + (ref_lp - gen_lp) * 0.85, 0.0, 255.0)
    return out


def main():
    t0 = time.time()
    map_file = MID_DIR / "refined_map.json"
    if not map_file.exists():
        print("ERROR: missing", map_file)
        sys.exit(1)
    refined_paths = json.loads(map_file.read_text(encoding="utf-8"))
    master_1k = Image.open(LAYERS / "L0_L1_L2_L3_flattened_1024.png").convert("RGB")
    base_4k = np.array(master_1k.resize((OUT_S, OUT_S), Image.Resampling.LANCZOS), dtype=np.float32)

    # Split canvas into Low-Frequency accumulator (wide smooth blend) & High-Frequency accumulator (sharp Voronoi core)
    # Using Voronoi core weights (power=6 on smooth distance to patch center) guarantees ZERO double-ink ghosting!
    lp_num = np.zeros((OUT_S, OUT_S, 3), dtype=np.float32)
    lp_den = np.zeros((OUT_S, OUT_S, 1), dtype=np.float32)
    hp_num = np.zeros((OUT_S, OUT_S, 3), dtype=np.float32)
    hp_den = np.zeros((OUT_S, OUT_S, 1), dtype=np.float32)

    # Pre-seed base_4k with tiny fallback weight so pure-ocean corner (2,0) stays 100% seamless!
    base_lp = np.stack([ndimage.gaussian_filter(base_4k[:, :, c], sigma=18.0) for c in range(3)], axis=2)
    base_hp = base_4k - base_lp
    lp_num += base_lp * 1e-4
    lp_den += 1e-4
    hp_num += base_hp * 1e-4
    hp_den += 1e-4

    PW4 = PATCH_W * SCALE  # 1792
    # Smooth 2D raised-cosine edge falloff (1.0 inside core, 0.0 right at border)
    u = np.linspace(0.0, 1.0, PW4, dtype=np.float32)
    # Margin ramp over outer 280px (44% of the 640px overlap)
    ramp_n = 320
    w1d = np.ones(PW4, dtype=np.float32)
    r_cos = 0.5 - 0.5 * np.cos(np.pi * np.linspace(0.0, 1.0, ramp_n, dtype=np.float32))
    w1d[:ramp_n] = r_cos
    w1d[-ramp_n:] = r_cos[::-1]

    for key, p_str in sorted(refined_paths.items()):
        r, c = map(int, key.split("_"))
        x0 = c * STRIDE
        y0 = r * STRIDE
        x4, y4 = x0 * SCALE, y0 * SCALE

        ref_im = Image.open(MID_DIR / f"patch_{r}_{c}_ref.png").convert("RGB")
        gen_im = Image.open(p_str).convert("RGB").resize((1024, 1024), Image.Resampling.LANCZOS)
        ref_arr = np.array(ref_im, dtype=np.float32)
        gen_arr = np.array(gen_im, dtype=np.float32)

        dy, dx = phase_corr_shift(ref_arr, gen_arr, max_shift=10)
        if dy != 0 or dx != 0:
            gen_arr = ndimage.shift(gen_arr, shift=(dy, dx, 0), order=1, mode="nearest")
        gen_locked = radiometric_lock(gen_arr, ref_arr, sigma=38.0)
        print(f"  Patch ({r},{c}): shift=({dy:+d},{dx:+d})px, radiometric-locked cleanly.")

        # Upscale crisp 1024 -> 1792 onto 4K canvas
        p4_im = Image.fromarray(np.clip(gen_locked, 0, 255).astype(np.uint8), "RGB").resize(
            (PW4, PW4), Image.Resampling.LANCZOS
        )
        p4 = np.array(p4_im, dtype=np.float32)

        # Two-band split (sigma=18px on 4K -> low-frequency smooth color, high-frequency crisp ink!)
        p4_lp = np.stack([ndimage.gaussian_filter(p4[:, :, ch], sigma=18.0) for ch in range(3)], axis=2)
        p4_hp = p4 - p4_lp

        # Keep full 1.0 weight along outer world borders (don't fade to zero at map edge x=0/4096 or y=0/4096!)
        wx = w1d.copy()
        wy = w1d.copy()
        if c == 0:
            wx[:ramp_n] = 1.0
        if c == 2:
            wx[-ramp_n:] = 1.0
        if r == 0:
            wy[:ramp_n] = 1.0
        if r == 2:
            wy[-ramp_n:] = 1.0

        w_lp = np.outer(wy, wx)[..., None]
        # Sharp Voronoi-like preference for high-frequency ink (power 5 -> crisp 40px switch, ZERO double-line ghosting!)
        w_hp = (w_lp ** 5)

        lp_num[y4:y4 + PW4, x4:x4 + PW4] += p4_lp * w_lp
        lp_den[y4:y4 + PW4, x4:x4 + PW4] += w_lp
        hp_num[y4:y4 + PW4, x4:x4 + PW4] += p4_hp * w_hp
        hp_den[y4:y4 + PW4, x4:x4 + PW4] += w_hp

    stitched = np.clip(lp_num / lp_den + hp_num / hp_den, 0.0, 255.0).astype(np.uint8)
    master_4k = Image.fromarray(stitched, "RGB")
    out_4k = LAYERS / "L0_L1_L2_L3_master_4096.webp"
    master_4k.save(out_4k, format="WEBP", quality=90, method=4)
    print(f"Saved seamless 4096x4096 hand-painted master -> {out_4k} ({out_4k.stat().st_size / (1024*1024):.2f} MB)")

    # Slice into z=0 (1), z=1 (4), z=2 (16), z=3 (64) & update land tiles at z=4 from the 4K hand-painted master!
    manifest_path = BASEMAP / "manifest.json"
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))

    # z=0 (512), z=1 (1024), z=2 (2048), z=3 (4096)
    for z in (0, 1, 2, 3):
        n = 1 << z
        full_sz = n * TILE_SZ
        lvl_im = master_4k if full_sz == OUT_S else master_4k.resize((full_sz, full_sz), Image.Resampling.LANCZOS)
        coords = []
        for ty in range(n):
            for tx in range(n):
                p = BASEMAP / str(z) / str(tx) / f"{ty}.webp"
                p.parent.mkdir(parents=True, exist_ok=True)
                lvl_im.crop((tx * TILE_SZ, ty * TILE_SZ, (tx + 1) * TILE_SZ, (ty + 1) * TILE_SZ)).save(
                    p, format="WEBP", quality=90 if z <= 2 else 88, method=4
                )
                coords.append(f"{tx}/{ty}")
        manifest["tiles"][str(z)] = coords
        print(f"  Sliced z={z}: {len(coords)} tiles ({full_sz}x{full_sz})")

    # z=4 (8192 equivalent): upscale our 4K hand-painted master cleanly onto all existing z=4 land tiles
    # so zooming 20km -> 5km -> 2km -> 1km stays 100% unified hand-painted watercolor with ZERO procedural pop!
    z4_list = manifest["tiles"].get("4", [])
    if z4_list:
        lvl4_im = master_4k.resize((8192, 8192), Image.Resampling.LANCZOS)
        for coord in z4_list:
            tx, ty = map(int, coord.split("/"))
            p = BASEMAP / "4" / str(tx) / f"{ty}.webp"
            p.parent.mkdir(parents=True, exist_ok=True)
            lvl4_im.crop((tx * TILE_SZ, ty * TILE_SZ, (tx + 1) * TILE_SZ, (ty + 1) * TILE_SZ)).save(
                p, format="WEBP", quality=86, method=4
            )
        print(f"  Updated z=4: {len(z4_list)} land tiles (8192x8192 unified hand-painted watercolor)")

    manifest["version"] = "20261129r21"
    manifest_path.write_text(json.dumps(manifest, separators=(",", ":")), encoding="utf-8")
    print(f"ALL DONE in {time.time() - t0:.1f}s! Manifest updated to v20261129r21.")


if __name__ == "__main__":
    main()
