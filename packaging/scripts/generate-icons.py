#!/usr/bin/env python3
"""Generate Nordic Mist app icons for Memory Recall.

Produces:
  - packaging/assets/icon.png     (1024x1024 RGBA master, Apple HIG squircle)
  - packaging/assets/AppIcon.icns (macOS iconset via sips + iconutil)
  - packaging/assets/AppIcon.ico  (Windows multi-size PNG-in-ICO: 16..256 px)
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

# Supersample 2x for silky anti-aliased curves and edges.
MASTER = 1024
SCALE = 2
CANVAS = MASTER * SCALE  # 2048
HALF = CANVAS / 2.0

# Apple HIG squircle occupies ~80.5% of the canvas (safe margin ~100px at 1x).
BODY_SIZE = int(824 * SCALE)
BODY_HALF = BODY_SIZE / 2.0
SQUIRCLE_EXP = 5.2

# Nordic Mist brand gradient: calm indigo (#4f46e5) -> teal (#0d9488).
COLOR_INDIGO = (79, 70, 229)
COLOR_MID = (44, 112, 198)
COLOR_TEAL = (13, 148, 136)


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


def brand_gradient_rgb(t: float) -> tuple[int, int, int]:
    t = clamp(t)
    if t < 0.5:
        return lerp_rgb(COLOR_INDIGO, COLOR_MID, t * 2.0)
    return lerp_rgb(COLOR_MID, COLOR_TEAL, (t - 0.5) * 2.0)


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
            # Approximate Euclidean signed distance via gradient magnitude.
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


def build_diagonal_gradient(size: int) -> Image.Image:
    """Create a smooth indigo-to-teal diagonal gradient with subtle upper-left glow."""
    buf_unused = None
    _ = buf_unused
    # Build smoothly on a 512x512 grid and upscale with BICUBIC (band-free and fast).
    grid = 512
    g_buf = bytearray(grid * grid * 4)
    g_span = float(grid - 1)
    margin_norm = (size - BODY_SIZE) / (2.0 * size)
    body_span = 1.0 - 2.0 * margin_norm

    for y in range(grid):
        ny = ((y / g_span) - margin_norm) / body_span
        dy_glow = ny - 0.14
        dy_vig = ny - 0.90
        row_off = y * grid * 4
        for x in range(grid):
            nx = ((x / g_span) - margin_norm) / body_span
            # Calm diagonal blend from top-left indigo to bottom-right teal.
            t = clamp(0.54 * nx + 0.46 * ny)
            r, g, b = brand_gradient_rgb(t)

            # Gentle luminous bloom in upper-left for Apple glass depth.
            dist_glow = math.hypot(nx - 0.18, dy_glow)
            glow = max(0.0, 1.0 - dist_glow / 0.78)
            glow = glow * glow * 0.16
            r = int(round(lerp(r, 186, glow)))
            g = int(round(lerp(g, 198, glow)))
            b = int(round(lerp(b, 255, glow)))

            # Subtle cool deep-teal anchor in bottom-right corner.
            dist_vig = math.hypot(nx - 0.88, dy_vig)
            vig = max(0.0, 1.0 - dist_vig / 0.65)
            vig = vig * vig * 0.14
            r = int(round(lerp(r, 7, vig)))
            g = int(round(lerp(g, 66, vig)))
            b = int(round(lerp(b, 74, vig)))

            idx = row_off + x * 4
            g_buf[idx] = r
            g_buf[idx + 1] = g
            g_buf[idx + 2] = b
            g_buf[idx + 3] = 255

    small = Image.frombytes("RGBA", (grid, grid), bytes(g_buf))
    return small.resize((size, size), Image.Resampling.BICUBIC)


def build_rim_highlight(squircle_mask: Image.Image, size: int) -> Image.Image:
    """Delicate 1px inner rim highlight along the top-left fading down-right."""
    eroded = squircle_mask.filter(ImageFilter.MinFilter(5))  # ~2px inset at 2x
    ring = ImageChops.subtract(squircle_mask, eroded)

    # Diagonal opacity falloff: brighter on top/left, softer on bottom/right.
    grid = 256
    grad_buf = bytearray(grid * grid)
    g_span = float(grid - 1)
    for y in range(grid):
        ny = y / g_span
        row = y * grid
        for x in range(grid):
            nx = x / g_span
            top_light = clamp(1.0 - (0.55 * ny + 0.45 * nx))
            alpha = 0.08 + 0.30 * (top_light ** 1.35)
            grad_buf[row + x] = int(round(alpha * 255.0))
    falloff = Image.frombytes("L", (grid, grid), bytes(grad_buf)).resize(
        (size, size), Image.Resampling.BICUBIC
    )
    rim_alpha = ImageChops.multiply(ring, falloff)
    rim = Image.new("RGBA", (size, size), (255, 255, 255, 0))
    rim.putalpha(rim_alpha)
    return rim


def rounded_square_points(corner_r: float = 0.24, samples_per_arc: int = 24) -> list[tuple[float, float]]:
    """Return dense clockwise points of a rounded square in [-1, 1]^2."""
    c = 1.0 - corner_r
    corners = [
        (c, -c, -math.pi / 2.0, 0.0),
        (c, c, 0.0, math.pi / 2.0),
        (-c, c, math.pi / 2.0, math.pi),
        (-c, -c, math.pi, 3.0 * math.pi / 2.0),
    ]
    pts: list[tuple[float, float]] = []
    for cx, cy, a0, a1 in corners:
        for i in range(samples_per_arc + 1):
            ang = lerp(a0, a1, i / samples_per_arc)
            pts.append((cx + corner_r * math.cos(ang), cy + corner_r * math.sin(ang)))
    return pts


def iso_project(u: float, v: float, cx: float, cy: float, half_span: float, aspect: float) -> tuple[float, float]:
    """Project canonical square coordinates (u, v) into isometric 2D screen space."""
    # Rotate 45 deg so corners align cleanly with compass axes.
    x = cx + (u - v) * half_span
    y = cy + (u + v) * half_span * aspect
    return (x, y)


def build_linear_rgba_fill(
    size: int,
    p0: tuple[float, float],
    p1: tuple[float, float],
    c0: tuple[int, int, int, int],
    c1: tuple[int, int, int, int],
) -> Image.Image:
    """Create a smooth linear RGBA gradient across the image."""
    grid = 256
    scale = grid / float(size)
    x0, y0 = p0[0] * scale, p0[1] * scale
    dx = (p1[0] - p0[0]) * scale
    dy = (p1[1] - p0[1]) * scale
    denom = dx * dx + dy * dy
    buf = bytearray(grid * grid * 4)
    for y in range(grid):
        vy = y - y0
        row = y * grid * 4
        for x in range(grid):
            vx = x - x0
            t = clamp((vx * dx + vy * dy) / denom) if denom > 1e-6 else 0.0
            idx = row + x * 4
            buf[idx] = int(round(lerp(c0[0], c1[0], t)))
            buf[idx + 1] = int(round(lerp(c0[1], c1[1], t)))
            buf[idx + 2] = int(round(lerp(c0[2], c1[2], t)))
            buf[idx + 3] = int(round(lerp(c0[3], c1[3], t)))
    return Image.frombytes("RGBA", (grid, grid), bytes(buf)).resize((size, size), Image.Resampling.BICUBIC)


def composite_slab(
    canvas: Image.Image,
    *,
    cx: float,
    cy: float,
    half_span: float,
    aspect: float,
    thickness: float,
    top_c0: tuple[int, int, int, int],
    top_c1: tuple[int, int, int, int],
    side_left_c: tuple[int, int, int, int],
    side_right_c: tuple[int, int, int, int],
    rim_c: tuple[int, int, int, int],
    shadow_alpha: int,
    shadow_blur: float,
    shadow_dy: float,
) -> None:
    """Composite an extruded isometric rounded-square memory slab onto canvas."""
    sq_pts = rounded_square_points(corner_r=0.28, samples_per_arc=24)
    top_poly = [iso_project(u, v, cx, cy, half_span, aspect) for u, v in sq_pts]
    bot_poly = [(x, y + thickness) for x, y in top_poly]

    # Soft cast shadow beneath slab.
    sh_mask = Image.new("L", canvas.size, 0)
    sh_draw = ImageDraw.Draw(sh_mask)
    sh_draw.polygon([(x, y + shadow_dy) for x, y in bot_poly], fill=shadow_alpha)
    sh_mask = sh_mask.filter(ImageFilter.GaussianBlur(radius=shadow_blur))
    sh_layer = Image.new("RGBA", canvas.size, (12, 24, 52, 0))
    sh_layer.putalpha(sh_mask)
    canvas.alpha_composite(sh_layer)

    # Extruded side wall split along center X (left indigo-tinted, right teal-tinted).
    # Draw full silhouette offset down, then tint left/right faces cleanly.
    wall_mask = Image.new("L", canvas.size, 0)
    wall_draw = ImageDraw.Draw(wall_mask)
    # Build convex envelope via drawing consecutive thickness steps (crisp & exact).
    steps = max(2, int(math.ceil(thickness / 2.0)))
    for i in range(steps, 0, -1):
        dy = thickness * (i / steps)
        wall_draw.polygon([(x, y + dy) for x, y in top_poly], fill=255)

    # Subtract top face so side wall doesn't double-alpha translucent slabs.
    top_mask = Image.new("L", canvas.size, 0)
    ImageDraw.Draw(top_mask).polygon(top_poly, fill=255)
    side_only_mask = ImageChops.subtract(wall_mask, top_mask)

    side_fill = build_linear_rgba_fill(
        canvas.size[0],
        (cx - half_span * 1.4, cy),
        (cx + half_span * 1.4, cy),
        side_left_c,
        side_right_c,
    )
    side_alpha = ImageChops.multiply(side_only_mask, side_fill.getchannel("A"))
    side_fill.putalpha(side_alpha)
    canvas.alpha_composite(side_fill)

    # Top face with subtle directional sheen.
    top_fill = build_linear_rgba_fill(
        canvas.size[0],
        (cx - half_span * 1.1, cy - half_span * aspect * 1.6),
        (cx + half_span * 1.1, cy + half_span * aspect * 1.6),
        top_c0,
        top_c1,
    )
    top_alpha = ImageChops.multiply(top_mask, top_fill.getchannel("A"))
    top_fill.putalpha(top_alpha)
    canvas.alpha_composite(top_fill)

    # Crisp edge highlight along the top bevel.
    edge_layer = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    edge_draw = ImageDraw.Draw(edge_layer)
    edge_draw.line(top_poly + [top_poly[0]], fill=rim_c, width=3, joint="curve")
    canvas.alpha_composite(edge_layer)


def draw_recall_mark_on_top_slab(
    canvas: Image.Image,
    *,
    cx: float,
    cy: float,
    half_span: float,
    aspect: float,
) -> None:
    """Inlay a crisp indigo->teal recall arc + arrowhead + center dot in plane space."""
    # Render emblem mask at high resolution in canonical square space (u, v in [-1, 1]).
    hi = 1024
    mask = Image.new("L", (hi, hi), 0)
    draw = ImageDraw.Draw(mask)
    m_c = hi / 2.0

    def to_px(u: float, v: float) -> tuple[float, float]:
        return (m_c + u * (hi / 2.0), m_c + v * (hi / 2.0))

    # Bold counter-clockwise recall arc (~265 deg sweep) with rounded tail & crisp chevron tip.
    r_outer = 0.56
    r_inner = 0.34
    r_mid = (r_outer + r_inner) / 2.0
    stroke_r = (r_outer - r_inner) / 2.0

    # In isometric space: right=-45 deg, top=-135 deg, left=-225 deg, bottom=+45 deg.
    # Sweep CCW (decreasing angle) from lower-right (+10 deg) around top & left to bottom-left (-250 deg).
    start_deg = 10.0
    end_deg = -250.0
    arc_steps = 180
    outer_pts = []
    inner_pts = []
    for i in range(arc_steps + 1):
        ang = math.radians(lerp(start_deg, end_deg, i / arc_steps))
        outer_pts.append(to_px(r_outer * math.cos(ang), r_outer * math.sin(ang)))
        inner_pts.append(to_px(r_inner * math.cos(ang), r_inner * math.sin(ang)))

    ring_poly = outer_pts + list(reversed(inner_pts))
    draw.polygon(ring_poly, fill=255)

    # Rounded cap on the tail (start_deg).
    t_ang = math.radians(start_deg)
    tx, ty = to_px(r_mid * math.cos(t_ang), r_mid * math.sin(t_ang))
    cap_px = stroke_r * (hi / 2.0)
    draw.ellipse((tx - cap_px, ty - cap_px, tx + cap_px, ty + cap_px), fill=255)

    # Crisp triangular arrowhead at end_deg pointing CCW (decreasing angle tangent).
    e_ang = math.radians(end_deg)
    rad_u, rad_v = math.cos(e_ang), math.sin(e_ang)
    tan_u, tan_v = math.sin(e_ang), -math.cos(e_ang)
    head_len = 0.34
    head_half_w = 0.25
    tip = to_px(r_mid * rad_u + head_len * tan_u, r_mid * rad_v + head_len * tan_v)
    base_l = to_px((r_mid - head_half_w) * rad_u - 0.02 * tan_u, (r_mid - head_half_w) * rad_v - 0.02 * tan_v)
    base_r = to_px((r_mid + head_half_w) * rad_u - 0.02 * tan_u, (r_mid + head_half_w) * rad_v - 0.02 * tan_v)
    draw.polygon([tip, base_l, base_r], fill=255)

    # Center anchor dot representing the recalled memory core.
    dot_px = 0.145 * (hi / 2.0)
    draw.ellipse((m_c - dot_px, m_c - dot_px, m_c + dot_px, m_c + dot_px), fill=255)

    # Build rich indigo->teal gradient tightly across the mark bounding box.
    mark_rgba = build_linear_rgba_fill(
        hi,
        (int(hi * 0.22), int(hi * 0.22)),
        (int(hi * 0.78), int(hi * 0.78)),
        (79, 70, 229, 255),   # #4f46e5
        (13, 148, 136, 255),  # #0d9488
    )
    mark_rgba.putalpha(mask)

    # Affine-warp mark_rgba from canonical (u, v) in [-1, 1]^2 onto the isometric plane!
    # Forward mapping:
    #   x = cx + (u - v) * half_span
    #   y = cy + (u + v) * half_span * aspect
    # Solve inverse for Pillow Image.transform(AFFINE): src = A*x + B*y + C, D*x + E*y + F
    #   u - v = (x - cx) / half_span
    #   u + v = (y - cy) / (half_span * aspect)
    #   u = 0.5 * ((x - cx)/half_span + (y - cy)/(half_span * aspect))
    #   v = 0.5 * ((y - cy)/(half_span * aspect) - (x - cx)/half_span)
    # Convert (u, v) in [-1, 1] -> source px in [0, hi]: src = (u + 1) * (hi / 2)
    s_half = hi / 2.0
    inv_hx = 0.5 / half_span * s_half
    inv_hy = 0.5 / (half_span * aspect) * s_half

    a = inv_hx
    b = inv_hy
    c = s_half - inv_hx * cx - inv_hy * cy

    d = -inv_hx
    e = inv_hy
    f = s_half + inv_hx * cx - inv_hy * cy

    warped = mark_rgba.transform(
        canvas.size,
        Image.Transform.AFFINE,
        (a, b, c, d, e, f),
        resample=Image.Resampling.BICUBIC,
    )
    canvas.alpha_composite(warped)


def generate_master_icon() -> Image.Image:
    canvas = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
    sq_mask = build_squircle_mask(CANVAS, BODY_HALF, SQUIRCLE_EXP)

    # 1. Soft outer drop shadow + tight contact shadow beneath the squircle.
    for dy, blur, alpha in ((28, 44, 68), (10, 14, 42)):
        sh_mask = Image.new("L", (CANVAS, CANVAS), 0)
        sh_mask.paste(sq_mask, (0, dy))
        sh_mask = sh_mask.filter(ImageFilter.GaussianBlur(radius=blur))
        sh_mask = sh_mask.point(lambda p, a=alpha: (p * a) // 255)
        sh_layer = Image.new("RGBA", (CANVAS, CANVAS), (15, 23, 42, 0))
        sh_layer.putalpha(sh_mask)
        canvas.alpha_composite(sh_layer)

    # 2. Calm indigo-to-teal Nordic Mist squircle body.
    body = build_diagonal_gradient(CANVAS)
    body.putalpha(sq_mask)
    canvas.alpha_composite(body)

    # 3. Delicate inner rim light along the squircle edge.
    rim = build_rim_highlight(sq_mask, CANVAS)
    canvas.alpha_composite(rim)

    # 4. Layered isometric memory emblem (L2 Archive -> L1 Curated -> L0 Hot Brief).
    # Note: iso_project spans [-2*half_span, +2*half_span], so half_span=268 -> ~990px visual width (~60% of squircle).
    cx = HALF
    half_span = 268.0
    aspect = 0.54
    emblem = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))

    # Bottom slab (L2 Full Archive) — soft frosted glass.
    composite_slab(
        emblem,
        cx=cx,
        cy=HALF + 190.0,
        half_span=half_span,
        aspect=aspect,
        thickness=44.0,
        top_c0=(255, 255, 255, 96),
        top_c1=(214, 238, 245, 72),
        side_left_c=(224, 231, 255, 62),
        side_right_c=(153, 246, 228, 56),
        rim_c=(255, 255, 255, 118),
        shadow_alpha=60,
        shadow_blur=28.0,
        shadow_dy=24.0,
    )

    # Middle slab (L1 Curated Memory) — brighter frosted glass.
    composite_slab(
        emblem,
        cx=cx,
        cy=HALF - 22.0,
        half_span=half_span,
        aspect=aspect,
        thickness=46.0,
        top_c0=(255, 255, 255, 178),
        top_c1=(232, 241, 252, 144),
        side_left_c=(199, 210, 246, 140),
        side_right_c=(153, 224, 216, 132),
        rim_c=(255, 255, 255, 180),
        shadow_alpha=72,
        shadow_blur=24.0,
        shadow_dy=22.0,
    )

    # Top slab (L0 Hot Brief) — crisp porcelain white.
    top_cy = HALF - 234.0
    composite_slab(
        emblem,
        cx=cx,
        cy=top_cy,
        half_span=half_span,
        aspect=aspect,
        thickness=50.0,
        top_c0=(255, 255, 255, 254),
        top_c1=(237, 244, 253, 250),
        side_left_c=(182, 196, 240, 246),
        side_right_c=(134, 208, 201, 244),
        rim_c=(255, 255, 255, 250),
        shadow_alpha=82,
        shadow_blur=24.0,
        shadow_dy=22.0,
    )

    # Inlaid indigo-to-teal recall arc + dot on the top porcelain plane.
    draw_recall_mark_on_top_slab(
        emblem,
        cx=cx,
        cy=top_cy,
        half_span=half_span,
        aspect=aspect,
    )

    # Clip emblem cleanly to squircle interior (guaranteed no overhang).
    emblem_alpha = ImageChops.multiply(emblem.getchannel("A"), sq_mask)
    emblem.putalpha(emblem_alpha)
    canvas.alpha_composite(emblem)

    # Downsample 2x -> 1024x1024 master RGBA PNG.
    return canvas.resize((MASTER, MASTER), Image.Resampling.LANCZOS)


def build_icns(master_png: Path, out_icns: Path) -> None:
    """Create macOS AppIcon.icns using sips + iconutil."""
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
    """Write a valid multi-resolution Windows ICO embedding PNG slices."""
    sizes = [16, 24, 32, 48, 64, 128, 256]

    # Crop gently to tighten macOS's shadow margin (~80% fill -> ~90% fill on Windows taskbar).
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
    master_png = ASSETS_DIR / "icon.png"
    out_icns = ASSETS_DIR / "AppIcon.icns"
    out_ico = ASSETS_DIR / "AppIcon.ico"

    img = generate_master_icon()
    img.save(master_png, format="PNG", optimize=True)

    # Also copy out old icns/ico cleanly before regenerating.
    for p in (out_icns, out_ico):
        if p.exists():
            p.unlink()

    build_icns(master_png, out_icns)
    build_ico(img, out_ico)

    print(f"Generated: {master_png} ({master_png.stat().st_size} bytes)")
    print(f"Generated: {out_icns} ({out_icns.stat().st_size} bytes)")
    print(f"Generated: {out_ico} ({out_ico.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
