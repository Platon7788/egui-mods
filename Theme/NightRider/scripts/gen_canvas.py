#!/usr/bin/env python3
"""Generate Theme/NightRider/assets/canvas.png (tileable pointy-top hex grid).

Reproducible production asset for the Night Rider egui theme pack.

  python Theme/NightRider/scripts/gen_canvas.py

Parameters (locked):
  - pointy-top regular hexagons (vertex angles 60*i - 30)
  - outer radius R = 4.5  (~8 x 9 px cell)
  - line color #3A4E68 @ alpha 150
  - 8x supersample + LANCZOS downscale for hairline strokes
  - seamless period: dx=sqrt(3)*R, dy=1.5*R  -> tile (round) 8 x 14
"""

from __future__ import annotations

import math
from pathlib import Path

from PIL import Image, ImageDraw

BG = (0x20, 0x20, 0x20, 255)  # Night Rider ground
LINE = (0x3A, 0x4E, 0x68, 150)
R = 4.5
SS = 8
OUT_SHEET_TARGET = (96, 56)


def pointy_hex(cx: float, cy: float, r: float) -> list[tuple[float, float]]:
    return [
        (
            cx + r * math.cos(math.radians(60 * i - 30)),
            cy + r * math.sin(math.radians(60 * i - 30)),
        )
        for i in range(6)
    ]


def assert_regular(r: float) -> None:
    pts = pointy_hex(0.0, 0.0, r)
    sides = [
        math.hypot(pts[(i + 1) % 6][0] - pts[i][0], pts[(i + 1) % 6][1] - pts[i][1])
        for i in range(6)
    ]
    if max(sides) - min(sides) > 1e-9:
        raise SystemExit(f"hex not regular: {sides}")


def generate() -> Image.Image:
    assert_regular(R)
    dx = math.sqrt(3.0) * R
    dy = 1.5 * R
    tile_w, tile_h = dx, 3.0 * R

    tw = int(round(tile_w * SS))
    th = int(round(tile_h * SS))
    pad = 3
    W = tw * (pad * 2 + 2)
    H = th * (pad * 2 + 2)

    Rs, dxs, dys = R * SS, dx * SS, dy * SS
    base = Image.new("RGBA", (W, H), BG)
    layer = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    draw = ImageDraw.Draw(layer)
    cols = int(W / dxs) + 4
    rows = int(H / dys) + 4
    for row in range(-2, rows):
        for col in range(-2, cols):
            cx = col * dxs + (0.5 * dxs if (row % 2) else 0.0)
            cy = row * dys
            pts = pointy_hex(cx, cy, Rs * 0.98)
            draw.line(pts + [pts[0]], fill=LINE, width=1, joint="curve")

    out = Image.alpha_composite(base, layer)
    ox, oy = tw * pad, th * pad
    tile_ss = out.crop((ox, oy, ox + tw, oy + th))
    out_w = max(1, int(round(tile_w)))
    out_h = max(1, int(round(tile_h)))
    tile = tile_ss.resize((out_w, out_h), Image.Resampling.LANCZOS)

    nx = max(2, int(math.ceil(OUT_SHEET_TARGET[0] / out_w)))
    ny = max(2, int(math.ceil(OUT_SHEET_TARGET[1] / out_h)))
    sheet = Image.new("RGBA", (out_w * nx, out_h * ny), BG)
    for yy in range(ny):
        for xx in range(nx):
            sheet.paste(tile, (xx * out_w, yy * out_h), tile)
    return sheet


def main() -> None:
    here = Path(__file__).resolve().parent
    out = here.parent / "assets" / "canvas.png"
    img = generate()
    out.parent.mkdir(parents=True, exist_ok=True)
    img.save(out, "PNG", optimize=True)
    print(f"wrote {out} size={img.size} mode={img.mode}")


if __name__ == "__main__":
    main()