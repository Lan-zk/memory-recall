#!/usr/bin/env python3
"""Generate Mica Quiet Retina DMG background artwork for Memory Recall (macOS).

Produces:
  - packaging/assets/dmg-background.tiff  (multi-resolution 1x 660x420 @72dpi + 2x 1320x840 @144dpi)

Optional:
  --preview <path.png>  Also save the 2x PNG preview for visual inspection.
"""

from __future__ import annotations

import argparse
import math
import subprocess
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

REPO_ROOT = Path(__file__).resolve().parents[2]
OUT_TIFF = REPO_ROOT / "packaging" / "assets" / "dmg-background.tiff"

# Logical points (Finder icon view window content area)
LOGICAL_W = 660
LOGICAL_H = 420
SCALE = 2
W = LOGICAL_W * SCALE  # 1320
H = LOGICAL_H * SCALE  # 840


def load_font(candidates: list[tuple[str, int]], size_pt: float) -> ImageFont.FreeTypeFont:
    px = int(round(size_pt * SCALE))
    for path, idx in candidates:
        if Path(path).is_file():
            try:
                return ImageFont.truetype(path, px, index=idx)
            except OSError:
                continue
    return ImageFont.load_default()


def try_set_weight(font: ImageFont.FreeTypeFont, weight: int) -> None:
    try:
        axes = font.get_variation_axes()
    except Exception:
        return
    if not axes:
        return
    vals = []
    for axis in axes:
        name = axis.get("name", b"")
        if isinstance(name, bytes):
            name = name.decode("utf-8", errors="ignore")
        if name.lower() in ("weight", "wght"):
            vals.append(max(axis["minimum"], min(axis["maximum"], weight)))
        else:
            vals.append(axis.get("default", axis["minimum"]))
    try:
        font.set_variation_by_axes(vals)
    except Exception:
        pass


def vertical_gradient(w: int, h: int, top_rgb: tuple[int, int, int], bot_rgb: tuple[int, int, int]) -> Image.Image:
    col = Image.new("RGBA", (1, h))
    px = col.load()
    for y in range(h):
        t = y / float(max(h - 1, 1))
        r = int(round(top_rgb[0] + (bot_rgb[0] - top_rgb[0]) * t))
        g = int(round(top_rgb[1] + (bot_rgb[1] - top_rgb[1]) * t))
        b = int(round(top_rgb[2] + (bot_rgb[2] - top_rgb[2]) * t))
        px[0, y] = (r, g, b, 255)
    return col.resize((w, h), Image.Resampling.NEAREST)


def radial_glow(
    w: int,
    h: int,
    cx_pt: float,
    cy_pt: float,
    radius_pt: float,
    color_rgb: tuple[int, int, int],
    max_alpha: float,
) -> Image.Image:
    """Smooth radial atmospheric glow rendered cleanly in low-res and bicubic-upscaled."""
    ds = 4
    gw, gh = w // ds, h // ds
    cx, cy = (cx_pt * SCALE) / ds, (cy_pt * SCALE) / ds
    rad = (radius_pt * SCALE) / ds
    inv_r = 1.0 / max(rad, 1e-6)
    img = Image.new("RGBA", (gw, gh), (0, 0, 0, 0))
    px = img.load()
    for y in range(gh):
        dy = (y - cy) * inv_r
        dy2 = dy * dy
        for x in range(gw):
            dx = (x - cx) * inv_r
            d2 = dx * dx + dy2
            if d2 >= 1.0:
                continue
            d = math.sqrt(d2)
            # Soft quartic falloff for zero banding
            falloff = (1.0 - d) ** 2.6
            a = int(round(max_alpha * 255.0 * falloff))
            if a > 0:
                px[x, y] = (color_rgb[0], color_rgb[1], color_rgb[2], a)
    return img.resize((w, h), Image.Resampling.BICUBIC)


def draw_dashed_rounded_rect(
    draw: ImageDraw.ImageDraw,
    box: tuple[float, float, float, float],
    radius: float,
    color: tuple[int, int, int, int],
    width: int,
    dash_len: float,
    gap_len: float,
) -> None:
    """Sample the rounded-rectangle perimeter uniformly and stroke clean rounded dashes."""
    x0, y0, x1, y1 = box
    r = min(radius, (x1 - x0) * 0.5, (y1 - y0) * 0.5)
    pts: list[tuple[float, float]] = []

    def add_line(ax: float, ay: float, bx: float, by: float) -> None:
        dist = math.hypot(bx - ax, by - ay)
        steps = max(2, int(math.ceil(dist / 2.0)))
        for i in range(steps):
            t = i / float(steps)
            pts.append((ax + (bx - ax) * t, ay + (by - ay) * t))

    def add_arc(cx: float, cy: float, start_deg: float, end_deg: float) -> None:
        arc_len = abs(end_deg - start_deg) * math.pi / 180.0 * r
        steps = max(8, int(math.ceil(arc_len / 2.0)))
        for i in range(steps):
            ang = math.radians(start_deg + (end_deg - start_deg) * (i / float(steps)))
            pts.append((cx + math.cos(ang) * r, cy + math.sin(ang) * r))

    add_line(x0 + r, y0, x1 - r, y0)
    add_arc(x1 - r, y0 + r, -90, 0)
    add_line(x1, y0 + r, x1, y1 - r)
    add_arc(x1 - r, y1 - r, 0, 90)
    add_line(x1 - r, y1, x0 + r, y1)
    add_arc(x0 + r, y1 - r, 90, 180)
    add_line(x0, y1 - r, x0, y0 + r)
    add_arc(x0 + r, y0 + r, 180, 270)

    # Accumulate arc length
    acc = [0.0]
    total = 0.0
    for i in range(1, len(pts)):
        total += math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1])
        acc.append(total)
    total += math.hypot(pts[0][0] - pts[-1][0], pts[0][1] - pts[-1][1])

    period = dash_len + gap_len
    n = max(1, int(round(total / period)))
    eff_period = total / n
    eff_dash = eff_period * (dash_len / period)

    def sample_at(s: float) -> tuple[float, float]:
        s = s % total
        lo, hi = 0, len(acc) - 1
        while lo < hi:
            mid = (lo + hi + 1) // 2
            if acc[mid] <= s:
                lo = mid
            else:
                hi = mid - 1
        p0 = pts[lo]
        p1 = pts[(lo + 1) % len(pts)]
        seg_len = math.hypot(p1[0] - p0[0], p1[1] - p0[1])
        if seg_len < 1e-6:
            return p0
        t = (s - acc[lo]) / seg_len
        return (p0[0] + (p1[0] - p0[0]) * t, p0[1] + (p1[1] - p0[1]) * t)

    for k in range(n):
        s0 = k * eff_period
        s1 = s0 + eff_dash
        steps = max(4, int(math.ceil(eff_dash / 3.0)))
        seg_pts = [sample_at(s0 + (s1 - s0) * (i / float(steps))) for i in range(steps + 1)]
        draw.line(seg_pts, fill=color, width=width, joint="curve")


def draw_flow_arrow(base: Image.Image) -> None:
    """Centered horizontal Indigo -> Sky optical flow arrow between the two pedestals."""
    layer = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    glow_layer = Image.new("RGBA", (W, H), (0, 0, 0, 0))

    cy = 180 * SCALE
    x_start = 286 * SCALE
    x_end = 374 * SCALE
    shaft_h = 3.2 * SCALE
    shaft_r = shaft_h * 0.5

    # Soft trailing signal dots on the left of the shaft
    gdraw = ImageDraw.Draw(glow_layer)
    ldraw = ImageDraw.Draw(layer)
    for ox_pt, rad_pt, col_rgb, alpha in [
        (286, 2.5, (79, 70, 229), 95),
        (298, 2.5, (67, 94, 232), 140),
        (310, 2.5, (42, 128, 233), 185),
    ]:
        cx = ox_pt * SCALE
        r = rad_pt * SCALE
        gdraw.ellipse((cx - r * 2.5, cy - r * 2.5, cx + r * 2.5, cy + r * 2.5), fill=(*col_rgb, int(alpha * 0.30)))
        ldraw.ellipse((cx - r, cy - r, cx + r, cy + r), fill=(*col_rgb, alpha))

    # Gradient shaft from x=322 to x=371
    sx0 = 322 * SCALE
    sx1 = 371 * SCALE
    ind = (79, 70, 229)
    sky = (14, 165, 233)
    shaft_len = sx1 - sx0
    for x in range(int(sx0), int(sx1) + 1):
        t = (x - sx0) / float(max(shaft_len, 1))
        c = tuple(int(round(ind[i] + (sky[i] - ind[i]) * t)) for i in range(3))
        alpha = int(round(205 + 50 * t))
        ldraw.line((x, cy - shaft_r, x, cy + shaft_r), fill=(*c, alpha), width=1)
        gdraw.line((x, cy - shaft_r * 2.1, x, cy + shaft_r * 2.1), fill=(*c, 36), width=1)

    # Rounded left cap
    ldraw.ellipse((sx0 - shaft_r, cy - shaft_r, sx0 + shaft_r, cy + shaft_r), fill=(*ind, 210))

    # Chevron tip pointing right
    tip_x = x_end
    wing_dx = 10.5 * SCALE
    wing_dy = 9.5 * SCALE
    pts = [(tip_x - wing_dx, cy - wing_dy), (tip_x, cy), (tip_x - wing_dx, cy + wing_dy)]
    stroke_w = int(round(3.4 * SCALE))
    ldraw.line(pts, fill=(*sky, 255), width=stroke_w, joint="curve")
    gdraw.line(pts, fill=(*sky, 52), width=int(round(7.0 * SCALE)), joint="curve")

    # Round caps at chevron ends & apex
    cap_r = stroke_w * 0.5
    for px, py in pts:
        ldraw.ellipse((px - cap_r, py - cap_r, px + cap_r, py + cap_r), fill=(*sky, 255))

    glow_layer = glow_layer.filter(ImageFilter.GaussianBlur(radius=4.0 * SCALE))
    base.alpha_composite(glow_layer)
    base.alpha_composite(layer)


def render_background() -> Image.Image:
    # 1. Luminous Mica Quiet Light (Nordic Fog Blue) base gradient
    # Ensures crisp ~15:1 contrast for macOS Finder black icon labels in Light & Dark Mode.
    img = vertical_gradient(W, H, (244, 247, 252), (229, 237, 247))

    # 2. Subtle atmospheric glows (Indigo left, Sky right)
    img.alpha_composite(radial_glow(W, H, 185, 196, 230, (79, 70, 229), 0.085))
    img.alpha_composite(radial_glow(W, H, 475, 196, 230, (14, 165, 233), 0.085))

    # 3. Ultra-subtle cool-slate dot-grid texture for workbench craft feel
    grid = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    gd = ImageDraw.Draw(grid)
    step = 24 * SCALE
    for gy in range(step // 2, H, step):
        for gx in range(step // 2, W, step):
            gd.ellipse((gx - 1, gy - 1, gx + 1, gy + 1), fill=(100, 116, 139, 36))
    img.alpha_composite(grid)

    # 4. Left & right frosted pedestals framing Memory Recall.app & Applications
    lx0, ly0, lx1, ly1 = (99 * SCALE, 108 * SCALE, 271 * SCALE, 286 * SCALE)
    rx0, ry0, rx1, ry1 = (389 * SCALE, 108 * SCALE, 561 * SCALE, 286 * SCALE)

    # Soft ambient shadow halo under left pedestal
    shadow = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    sd = ImageDraw.Draw(shadow)
    sd.rounded_rectangle(
        (lx0, ly0 + 4 * SCALE, lx1, ly1 + 4 * SCALE),
        radius=18 * SCALE,
        fill=(15, 23, 42, 18),
    )
    img.alpha_composite(shadow.filter(ImageFilter.GaussianBlur(radius=9 * SCALE)))

    ped = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    pd = ImageDraw.Draw(ped)

    # Left crisp white frosted pedestal
    pd.rounded_rectangle(
        (lx0, ly0, lx1, ly1),
        radius=18 * SCALE,
        fill=(255, 255, 255, 235),
        outline=(203, 213, 225, 230),
        width=SCALE,
    )

    # Right soft indigo-tinted dashed drop-target pedestal
    pd.rounded_rectangle(
        (rx0, ry0, rx1, ry1),
        radius=18 * SCALE,
        fill=(224, 231, 255, 140),
    )
    draw_dashed_rounded_rect(
        pd,
        (rx0, ry0, rx1, ry1),
        radius=18 * SCALE,
        color=(79, 70, 229, 115),
        width=int(round(1.5 * SCALE)),
        dash_len=7 * SCALE,
        gap_len=5 * SCALE,
    )
    img.alpha_composite(ped)

    # 5. Optical flow arrow between pedestals
    draw_flow_arrow(img)

    # 6. Typography: Header title & drag subtitle
    title_font = load_font(
        [
            ("/System/Library/Fonts/SFNS.ttf", 0),
            ("/System/Library/Fonts/HelveticaNeue.ttc", 1),
        ],
        22.5,
    )
    try_set_weight(title_font, 650)

    cjk_font = load_font(
        [
            ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
            ("/System/Library/Fonts/STHeiti Medium.ttc", 0),
            ("/System/Library/Fonts/STHeiti Light.ttc", 0),
        ],
        12.5,
    )
    hint_cjk_font = load_font(
        [
            ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
            ("/System/Library/Fonts/STHeiti Medium.ttc", 0),
        ],
        11.2,
    )
    hint_mono_font = load_font(
        [
            ("/System/Library/Fonts/SFNSMono.ttf", 0),
            ("/System/Library/Fonts/Menlo.ttc", 0),
        ],
        11.0,
    )

    draw = ImageDraw.Draw(img)

    title_text = "Memory Recall"
    tb = draw.textbbox((0, 0), title_text, font=title_font)
    tw, th = tb[2] - tb[0], tb[3] - tb[1]
    draw.text(((W - tw) * 0.5 - tb[0], 30 * SCALE - tb[1]), title_text, font=title_font, fill=(15, 23, 42, 255))

    sub_text = "拖入右侧「应用程序」完成安装"
    sb = draw.textbbox((0, 0), sub_text, font=cjk_font)
    sw = sb[2] - sb[0]
    draw.text(((W - sw) * 0.5 - sb[0], 64 * SCALE - sb[1]), sub_text, font=cjk_font, fill=(75, 91, 112, 255))

    # 7. Subtle micro-captions below pedestals inside the quiet lower band
    cap_font = load_font(
        [
            ("/System/Library/Fonts/SFNS.ttf", 0),
            ("/System/Library/Fonts/HelveticaNeue.ttc", 0),
        ],
        10.5,
    )
    for cx_pt, label in [(185, "DRAG TO INSTALL"), (475, "APPLICATIONS")]:
        cb = draw.textbbox((0, 0), label, font=cap_font)
        cw = cb[2] - cb[0]
        draw.text((cx_pt * SCALE - cw * 0.5 - cb[0], 296 * SCALE - cb[1]), label, font=cap_font, fill=(100, 116, 139, 230))

    # 8. Crisp frosted white footer Gatekeeper hint pill (replaces loose 安装说明.txt)
    footer = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    fd = ImageDraw.Draw(footer)
    fx0, fy0, fx1, fy1 = (36 * SCALE, 342 * SCALE, 624 * SCALE, 382 * SCALE)
    fd.rounded_rectangle(
        (fx0, fy0, fx1, fy1),
        radius=10 * SCALE,
        fill=(255, 255, 255, 220),
        outline=(203, 213, 225, 230),
        width=SCALE,
    )

    prefix = "首次打开若提示无法验证，终端执行："
    cmd = 'xattr -cr "/Applications/Memory Recall.app"'
    pb = fd.textbbox((0, 0), prefix, font=hint_cjk_font)
    cb = fd.textbbox((0, 0), cmd, font=hint_mono_font)
    pw, ph = pb[2] - pb[0], pb[3] - pb[1]
    cw, ch = cb[2] - cb[0], cb[3] - cb[1]
    code_pad_x = 8 * SCALE
    code_pad_y = 5 * SCALE
    gap = 4 * SCALE
    total_w = pw + gap + cw + code_pad_x * 2
    start_x = (W - total_w) * 0.5
    mid_y = (fy0 + fy1) * 0.5

    # Recessed #eef3f8 inline code pill behind the terminal command
    code_x0 = start_x + pw + gap
    code_x1 = code_x0 + cw + code_pad_x * 2
    code_y0 = mid_y - ch * 0.5 - code_pad_y
    code_y1 = mid_y + ch * 0.5 + code_pad_y
    fd.rounded_rectangle(
        (code_x0, code_y0, code_x1, code_y1),
        radius=4 * SCALE,
        fill=(238, 243, 248, 255),
    )

    img.alpha_composite(footer)

    draw = ImageDraw.Draw(img)
    draw.text(
        (start_x - pb[0], mid_y - ph * 0.5 - pb[1]),
        prefix,
        font=hint_cjk_font,
        fill=(75, 91, 112, 255),
    )
    draw.text(
        (code_x0 + code_pad_x - cb[0], mid_y - ch * 0.5 - cb[1] + 0.5 * SCALE),
        cmd,
        font=hint_mono_font,
        fill=(15, 23, 42, 255),
    )

    return img


def main() -> None:
    parser = argparse.ArgumentParser(description="Generate Retina DMG background TIFF for Memory Recall")
    parser.add_argument("--preview", type=Path, default=None, help="Optional path to save 2x PNG preview")
    args = parser.parse_args()

    img_2x = render_background()
    img_1x = img_2x.resize((LOGICAL_W, LOGICAL_H), Image.Resampling.LANCZOS)

    if args.preview:
        args.preview.parent.mkdir(parents=True, exist_ok=True)
        img_2x.convert("RGB").save(args.preview, format="PNG")
        print(f"Wrote preview: {args.preview}")

    OUT_TIFF.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="mr-dmg-bg-") as tmp:
        p1 = Path(tmp) / "bg.png"
        p2 = Path(tmp) / "bg@2x.png"
        img_1x.convert("RGB").save(p1, format="PNG", dpi=(72, 72))
        img_2x.convert("RGB").save(p2, format="PNG", dpi=(144, 144))
        subprocess.run(
            ["tiffutil", "-cathidpicheck", str(p1), str(p2), "-out", str(OUT_TIFF)],
            check=True,
        )
    print(f"Wrote HiDPI TIFF: {OUT_TIFF} ({OUT_TIFF.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
