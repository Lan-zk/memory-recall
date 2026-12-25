#!/usr/bin/env python3
"""Generate Kinetic M-Fold (折翼书签 M · 霜银金属底) app & tray icons for Memory Recall.

Produces:
  - packaging/assets/icon.png                     (1024x1024 RGBA master, Apple HIG squircle)
  - packaging/assets/AppIcon.icns                 (macOS iconset via sips + iconutil)
  - packaging/assets/AppIcon.ico                  (Windows multi-size PNG-in-ICO: 16..256 px)
  - crates/memory-gui/assets/tray_template_44.rgba (44x44 raw RGBA black silhouette for macOS template icon)
  - crates/memory-gui/assets/tray_color_32.rgba    (32x32 raw RGBA full-color icon for Windows system tray)
"""

from __future__ import annotations

import math
import struct
import subprocess
import tempfile
from io import BytesIO
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

REPO_ROOT = Path(__file__).resolve().parents[2]
ASSETS_DIR = REPO_ROOT / "packaging" / "assets"
TRAY_ASSETS_DIR = REPO_ROOT / "crates" / "memory-gui" / "assets"

# Supersample 2x for silky anti-aliased curves and edges.
MASTER = 1024
SCALE = 2
CANVAS = MASTER * SCALE  # 2048

# Apple HIG squircle occupies ~80.5% of the canvas (safe margin ~100px at 1x).
BODY_SIZE = int(824 * SCALE)
BODY_HALF = BODY_SIZE / 2.0
SQUIRCLE_EXP = 5.2

# Frost-silver metallic plate tones
SILVER_TL = (243, 246, 251)  # #f3f6fb
SILVER_MID = (220, 228, 239)  # #dce4ef
SILVER_BR = (197, 210, 227)  # #c5d2e3

# Deep slate-ink left fold
INK_TOP = (51, 65, 85)     # #334155
INK_BOT = (15, 23, 42)     # #0f172a

# Electric indigo -> sky right wing & forward chevron
WING_INDIGO = (79, 70, 229)  # #4f46e5
WING_SKY = (14, 165, 233)    # #0ea5e9
CHEVRON_SKY = (14, 165, 233) # #0ea5e9


def clamp(value: float, lo: float = 0.0, hi: float = 1.0) -> float:
    return lo if value < lo else (hi if value > hi else value)


def lerp(a: float, b: float, t: float) -> float:
    return a + (b - a) * t


def lerp_rgb(c0: tuple[int, int, int], c1: tuple[int, int, int], t: float) -> tuple[int, int, int]:
    return (
        int(round(lerp(c0[0], c1[0], t))),
        int(round(lerp(c0[1], c1[1], t))),
        int(round(lerp(c0[2], c1[2], t))),
    )


def cubic_bezier(
    p0: tuple[float, float],
    p1: tuple[float, float],
    p2: tuple[float, float],
    p3: tuple[float, float],
    steps: int = 24,
) -> list[tuple[float, float]]:
    pts: list[tuple[float, float]] = []
    for i in range(1, steps + 1):
        t = i / float(steps)
        mt = 1.0 - t
        x = mt**3 * p0[0] + 3 * mt**2 * t * p1[0] + 3 * mt * t**2 * p2[0] + t**3 * p3[0]
        y = mt**3 * p0[1] + 3 * mt**2 * t * p1[1] + 3 * mt * t**2 * p2[1] + t**3 * p3[1]
        pts.append((x, y))
    return pts


def build_squircle_mask(size: int, body_half: float, exponent: float) -> Image.Image:
    """Analytical anti-aliased superellipse mask mirrored from one quadrant."""
    half = size // 2
    quad = bytearray(half * half)
    inv_a = 1.0 / body_half

    for py in range(half):
        y = (half - py) - 0.5
        yn = y * inv_a
        yp = yn ** exponent
        yp_m1 = yn ** (exponent - 1.0) if yn > 0.0 else 0.0
        row_off = py * half
        for px in range(half):
            x = (half - px) - 0.5
            xn = x * inv_a
            xp = xn ** exponent
            f = xp + yp - 1.0
            if f <= -0.06:
                quad[row_off + px] = 255
                continue
            if f >= 0.06:
                quad[row_off + px] = 0
                continue
            xp_m1 = xn ** (exponent - 1.0) if xn > 0.0 else 0.0
            gx = exponent * inv_a * xp_m1
            gy = exponent * inv_a * yp_m1
            grad = math.hypot(gx, gy)
            sd = f / grad if grad > 1e-9 else (1.0 if f > 0 else -1.0)
            cov = clamp(0.5 - sd)
            quad[row_off + px] = int(round(cov * 255.0))

    q_img = Image.frombytes("L", (half, half), bytes(quad))
    mask = Image.new("L", (size, size), 0)
    mask.paste(q_img, (0, 0))
    mask.paste(q_img.transpose(Image.Transpose.FLIP_LEFT_RIGHT), (half, 0))
    mask.paste(q_img.transpose(Image.Transpose.FLIP_TOP_BOTTOM), (0, half))
    mask.paste(
        q_img.transpose(Image.Transpose.FLIP_LEFT_RIGHT).transpose(Image.Transpose.FLIP_TOP_BOTTOM),
        (half, half),
    )
    return mask


def build_silver_plate(size: int) -> Image.Image:
    """Satin frost-silver metallic diagonal gradient with subtle upper-left sheen."""
    grid = 512
    buf = bytearray(grid * grid * 4)
    g_span = float(grid - 1)
    margin_norm = (size - BODY_SIZE) / (2.0 * size)
    body_span = 1.0 - 2.0 * margin_norm

    for y in range(grid):
        ny = ((y / g_span) - margin_norm) / body_span
        for x in range(grid):
            nx = ((x / g_span) - margin_norm) / body_span
            t = clamp(0.56 * nx + 0.52 * ny - 0.04)
            if t < 0.5:
                r, g, b = lerp_rgb(SILVER_TL, SILVER_MID, t * 2.0)
            else:
                r, g, b = lerp_rgb(SILVER_MID, SILVER_BR, (t - 0.5) * 2.0)

            # Soft brushed specular highlight top-left
            dist_tl = math.hypot(nx - 0.24, ny - 0.16)
            sheen = clamp(1.0 - dist_tl / 0.72) ** 2.1 * 18.0
            # Subtle cool ambient depth bottom-right
            dist_br = math.hypot(nx - 0.85, ny - 0.88)
            shade = clamp(1.0 - dist_br / 0.70) ** 2.0 * 10.0

            off = (y * grid + x) * 4
            buf[off] = int(clamp((r + sheen - shade) / 255.0) * 255)
            buf[off + 1] = int(clamp((g + sheen - shade) / 255.0) * 255)
            buf[off + 2] = int(clamp((b + sheen - shade * 0.6) / 255.0) * 255)
            buf[off + 3] = 255

    small = Image.frombytes("RGBA", (grid, grid), bytes(buf))
    return small.resize((size, size), Image.Resampling.BICUBIC)


def build_linear_gradient_img(
    size: int,
    c0: tuple[int, int, int],
    c1: tuple[int, int, int],
    angle_deg: float,
    x0_norm: float,
    y0_norm: float,
    x1_norm: float,
    y1_norm: float,
) -> Image.Image:
    """Fast smooth RGB gradient image covering the given normalized span."""
    grid = 256
    buf = bytearray(grid * grid * 4)
    dx = x1_norm - x0_norm
    dy = y1_norm - y0_norm
    denom = dx * dx + dy * dy if abs(dx) + abs(dy) > 1e-6 else 1.0
    _ = angle_deg
    for y in range(grid):
        ny = y / float(grid - 1)
        for x in range(grid):
            nx = x / float(grid - 1)
            t = clamp(((nx - x0_norm) * dx + (ny - y0_norm) * dy) / denom)
            r, g, b = lerp_rgb(c0, c1, t)
            off = (y * grid + x) * 4
            buf[off] = r
            buf[off + 1] = g
            buf[off + 2] = b
            buf[off + 3] = 255
    small = Image.frombytes("RGBA", (grid, grid), bytes(buf))
    return small.resize((size, size), Image.Resampling.BICUBIC)


def make_m_fold_polygons(size: int, pad_ratio: float = 0.0) -> tuple[list[tuple[float, float]], list[tuple[float, float]], list[tuple[float, float]], list[tuple[float, float]]]:
    """Compute the 4 sculptural polygons of E · 折翼书签 M in a 0..100 design box mapped into the squircle."""
    body_left = (size - BODY_SIZE) / 2.0 if pad_ratio == 0.0 else size * pad_ratio
    span = BODY_SIZE if pad_ratio == 0.0 else size * (1.0 - 2.0 * pad_ratio)

    def pt(x: float, y: float) -> tuple[float, float]:
        return (body_left + (x / 100.0) * span, body_left + (y / 100.0) * span)

    # 1. Solid left vertical pillar with softly rounded bottom foot (deep slate-ink)
    poly_stem = [pt(20.5, 31), pt(35.5, 45), pt(35.5, 71)]
    poly_stem.extend(cubic_bezier(pt(35.5, 71), pt(35.5, 75.5), pt(32.0, 76.5), pt(28.0, 76.5), steps=14))
    poly_stem.extend(cubic_bezier(pt(28.0, 76.5), pt(24.0, 76.5), pt(20.5, 75.5), pt(20.5, 71), steps=14))

    # 2. Upper-left diagonal ribbon crown sweeping cleanly into center valley (folded slate-ink)
    poly_fold_top = [pt(20.5, 31)]
    poly_fold_top.extend(cubic_bezier(pt(20.5, 31), pt(20.5, 20.5), pt(27.5, 16.0), pt(34.5, 22.0), steps=20))
    poly_fold_top.extend([pt(61.5, 47.0), pt(48.5, 61.0), pt(20.5, 35.0)])

    # 3. Right ascending wing overlapping the center fold (electric indigo -> sky)
    poly_wing = [pt(41.5, 53.5), pt(70.5, 24.5)]
    poly_wing.extend(cubic_bezier(pt(70.5, 24.5), pt(76.2, 18.8), pt(83.2, 24.0), pt(78.8, 32.2), steps=22))
    poly_wing.extend([pt(56.0, 64.5)])
    poly_wing.extend(cubic_bezier(pt(56.0, 64.5), pt(52.5, 69.2), pt(47.2, 68.5), pt(43.5, 64.2), steps=14))

    # 4. Grounded forward bookmark chevron aligned parallel to the wing's trailing edge (sky)
    poly_chev = [pt(61.5, 75.5), pt(79.2, 50.5)]
    poly_chev.extend(cubic_bezier(pt(79.2, 50.5), pt(79.5, 50.0), pt(79.5, 50.5), pt(79.5, 52.0), steps=6))
    poly_chev.extend([pt(79.5, 71.0)])
    poly_chev.extend(cubic_bezier(pt(79.5, 71.0), pt(79.5, 75.0), pt(76.8, 76.2), pt(73.5, 76.2), steps=10))
    poly_chev.extend([pt(63.2, 76.2)])
    poly_chev.extend(cubic_bezier(pt(63.2, 76.2), pt(61.2, 76.2), pt(60.8, 76.5), pt(61.5, 75.5), steps=6))

    return poly_stem, poly_fold_top, poly_wing, poly_chev


def rasterize_polygon_mask(size: int, poly: list[tuple[float, float]]) -> Image.Image:
    mask = Image.new("L", (size, size), 0)
    draw = ImageDraw.Draw(mask)
    draw.polygon(poly, fill=255)
    return mask


def fill_polygon_with_img(dst: Image.Image, poly: list[tuple[float, float]], fill_img: Image.Image) -> None:
    mask = rasterize_polygon_mask(dst.size[0], poly)
    layer = Image.new("RGBA", dst.size, (0, 0, 0, 0))
    layer.paste(fill_img, (0, 0), mask)
    dst.alpha_composite(layer)


def generate_master_icon() -> Image.Image:
    canvas = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
    sq_mask = build_squircle_mask(CANVAS, BODY_HALF, SQUIRCLE_EXP)

    # Soft macOS HIG drop shadow behind the frost-silver squircle
    shadow_alpha = sq_mask.filter(ImageFilter.GaussianBlur(radius=38.0 * SCALE))
    shadow_alpha = shadow_alpha.point(lambda a: int(a * 0.24))
    shadow_layer = Image.new("RGBA", (CANVAS, CANVAS), (15, 23, 42, 0))
    shadow_layer.putalpha(shadow_alpha)
    shifted = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
    shifted.alpha_composite(shadow_layer, (0, int(18 * SCALE)))
    canvas.alpha_composite(shifted)

    # Frost-silver metallic plate
    plate = build_silver_plate(CANVAS)
    plate.putalpha(sq_mask)
    canvas.alpha_composite(plate)

    # Subtle top-left specular inner rim (2px crisp edge)
    inner_mask = build_squircle_mask(CANVAS, BODY_HALF - 3.0 * SCALE, SQUIRCLE_EXP)
    rim_mask = ImageChops.subtract(sq_mask, inner_mask)
    rim_grad = build_linear_gradient_img(
        CANVAS, (255, 255, 255), (148, 163, 184), 135.0, 0.12, 0.12, 0.88, 0.88
    )
    rim_alpha = rim_mask.point(lambda a: int(a * 0.78))
    rim_grad.putalpha(rim_alpha)
    canvas.alpha_composite(rim_grad)

    # Build M-Fold ribbon polygons
    poly_stem, poly_fold_top, poly_wing, poly_chev = make_m_fold_polygons(CANVAS)

    # Combined soft cast shadow onto silver plate
    emblem_shadow_mask = Image.new("L", (CANVAS, CANVAS), 0)
    sd = ImageDraw.Draw(emblem_shadow_mask)
    for poly in (poly_stem, poly_fold_top, poly_wing, poly_chev):
        sd.polygon(poly, fill=255)
    emblem_shadow_blur = emblem_shadow_mask.filter(ImageFilter.GaussianBlur(radius=18.0 * SCALE))
    emblem_shadow_blur = emblem_shadow_blur.point(lambda a: int(a * 0.22))
    es_layer = Image.new("RGBA", (CANVAS, CANVAS), (15, 23, 42, 0))
    es_layer.putalpha(emblem_shadow_blur)
    es_shifted = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
    es_shifted.alpha_composite(es_layer, (0, int(14 * SCALE)))
    es_shifted.putalpha(ImageChops.multiply(es_shifted.getchannel("A"), sq_mask))
    canvas.alpha_composite(es_shifted)

    # Paint ribbon emblem cleanly
    emblem = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
    grad_ink = build_linear_gradient_img(CANVAS, INK_TOP, INK_BOT, 90.0, 0.30, 0.20, 0.30, 0.78)
    grad_ink_top = build_linear_gradient_img(CANVAS, (65, 82, 108), INK_BOT, 125.0, 0.22, 0.18, 0.62, 0.58)
    grad_wing = build_linear_gradient_img(CANVAS, WING_INDIGO, WING_SKY, 45.0, 0.44, 0.24, 0.78, 0.62)
    grad_chev = build_linear_gradient_img(CANVAS, (30, 178, 240), (2, 132, 199), 135.0, 0.62, 0.50, 0.80, 0.75)

    # Draw stem first, then top fold over it (subtle crease depth), then wing, then chevron
    fill_polygon_with_img(emblem, poly_stem, grad_ink)

    # Soft crease shadow cast by right wing over center fold
    wing_shadow = Image.new("L", (CANVAS, CANVAS), 0)
    ImageDraw.Draw(wing_shadow).polygon(poly_wing, fill=255)
    wing_shadow = wing_shadow.filter(ImageFilter.GaussianBlur(radius=9.0 * SCALE))
    wing_shadow = wing_shadow.point(lambda a: int(a * 0.28))
    ws_layer = Image.new("RGBA", (CANVAS, CANVAS), (15, 23, 42, 0))
    ws_layer.putalpha(wing_shadow)

    fill_polygon_with_img(emblem, poly_fold_top, grad_ink_top)

    # Clip wing drop shadow to existing ink ribbon so it creates a real paper-fold illusion
    ws_clipped_alpha = ImageChops.multiply(ws_layer.getchannel("A"), emblem.getchannel("A"))
    ws_layer.putalpha(ws_clipped_alpha)
    emblem.alpha_composite(ws_layer)

    fill_polygon_with_img(emblem, poly_wing, grad_wing)
    fill_polygon_with_img(emblem, poly_chev, grad_chev)

    # Clip emblem cleanly inside the squircle
    emblem.putalpha(ImageChops.multiply(emblem.getchannel("A"), sq_mask))
    canvas.alpha_composite(emblem)

    return canvas.resize((MASTER, MASTER), Image.Resampling.LANCZOS)


def generate_tray_template_rgba(out_path: Path, target: int = 44) -> None:
    """Crisp solid-black M-Fold silhouette on transparent canvas for macOS template menu bar icon."""
    hi = target * 8
    img = Image.new("RGBA", (hi, hi), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    # Use clean padding so mark sits centered at ~72% of the 22pt slot
    poly_stem, poly_fold_top, poly_wing, poly_chev = make_m_fold_polygons(hi, pad_ratio=-0.04)
    # Slightly thicker silhouette by drawing the 4 shapes cleanly in solid black
    for poly in (poly_stem, poly_fold_top, poly_wing, poly_chev):
        draw.polygon(poly, fill=(0, 0, 0, 255))
    small = img.resize((target, target), Image.Resampling.LANCZOS)
    # Ensure pure black RGB with anti-aliased alpha for Apple template rendering
    a = small.getchannel("A")
    out = Image.new("RGBA", (target, target), (0, 0, 0, 0))
    out.putalpha(a)
    out_path.write_bytes(out.tobytes())


def generate_tray_color_rgba(master_img: Image.Image, out_path: Path, target: int = 32) -> None:
    """Tightly cropped color frost-silver M-Fold icon for Windows system tray."""
    crop_pad = 72
    cropped = master_img.crop((crop_pad, crop_pad, MASTER - crop_pad, MASTER - crop_pad))
    small = cropped.resize((target, target), Image.Resampling.LANCZOS)
    out_path.write_bytes(small.tobytes())


def build_icns(master_png: Path, out_icns: Path) -> None:
    entries = [
        ("icon_16x16.png", 16),
        ("icon_16x16@2x.png", 32),
        ("icon_32x32.png", 32),
        ("icon_32x32@2x.png", 64),
        ("icon_128x128.png", 128),
        ("icon_128x128@2x.png", 256),
        ("icon_256x256.png", 256),
        ("icon_256x256@2x.png", 512),
        ("icon_512x512.png", 512),
        ("icon_512x512@2x.png", 1024),
    ]
    with tempfile.TemporaryDirectory(prefix="mrecall-iconset-") as tmp:
        iconset_dir = Path(tmp) / "AppIcon.iconset"
        iconset_dir.mkdir(parents=True, exist_ok=True)
        for name, px in entries:
            dst = iconset_dir / name
            subprocess.run(
                ["sips", "-z", str(px), str(px), str(master_png), "--out", str(dst)],
                check=True,
                stdout=subprocess.DEVNULL,
            )
        subprocess.run(
            ["iconutil", "-c", "icns", str(iconset_dir), "-o", str(out_icns)],
            check=True,
        )


def build_ico(master_img: Image.Image, out_ico: Path) -> None:
    sizes = [16, 24, 32, 48, 64, 128, 256]
    crop_pad = 64
    win_src = master_img.crop((crop_pad, crop_pad, MASTER - crop_pad, MASTER - crop_pad))
    blobs: list[bytes] = []
    for sz in sizes:
        resized = win_src.resize((sz, sz), Image.Resampling.LANCZOS)
        bio = BytesIO()
        resized.save(bio, format="PNG", optimize=True)
        blobs.append(bio.getvalue())

    header = struct.pack("<HHH", 0, 1, len(sizes))
    dir_entries = bytearray()
    offset = 6 + 16 * len(sizes)
    for sz, blob in zip(sizes, blobs):
        dim = 0 if sz == 256 else sz
        dir_entries.extend(struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(blob), offset))
        offset += len(blob)

    out_ico.write_bytes(header + bytes(dir_entries) + b"".join(blobs))


def main() -> None:
    ASSETS_DIR.mkdir(parents=True, exist_ok=True)
    TRAY_ASSETS_DIR.mkdir(parents=True, exist_ok=True)

    master_png = ASSETS_DIR / "icon.png"
    out_icns = ASSETS_DIR / "AppIcon.icns"
    out_ico = ASSETS_DIR / "AppIcon.ico"
    out_tray_tpl = TRAY_ASSETS_DIR / "tray_template_44.rgba"
    out_tray_col = TRAY_ASSETS_DIR / "tray_color_32.rgba"

    img = generate_master_icon()
    img.save(master_png, format="PNG", optimize=True)

    for p in (out_icns, out_ico):
        if p.exists():
            p.unlink()

    build_icns(master_png, out_icns)
    build_ico(img, out_ico)
    generate_tray_template_rgba(out_tray_tpl, 44)
    generate_tray_color_rgba(img, out_tray_col, 32)

    print(f"Generated: {master_png} ({master_png.stat().st_size} bytes)")
    print(f"Generated: {out_icns} ({out_icns.stat().st_size} bytes)")
    print(f"Generated: {out_ico} ({out_ico.stat().st_size} bytes)")
    print(f"Generated: {out_tray_tpl} ({out_tray_tpl.stat().st_size} bytes)")
    print(f"Generated: {out_tray_col} ({out_tray_col.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
