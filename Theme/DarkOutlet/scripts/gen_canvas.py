#!/usr/bin/env python3
"""Generate Theme/DarkOutlet/assets/canvas.png (charcoal micro-texture).

Reproducible production asset for the Dark Outlet egui theme pack. The
shipped tile predates this script; the script reproduces it pixel for pixel
(4 x 4 cell, reverse-engineered and checked by the pack's tests).

  python Theme/DarkOutlet/scripts/gen_canvas.py

Parameters (locked):
  - 4 x 4 cell of three greys, repeated to a 128 x 128 tile (period 4 on
    both axes, so any multiple of 4 is seamless):
        , , . ,        ,  = #0C0C0C  (shadow)
        , # . #        .  = #101010  (base)
        . . . .        #  = #242424  (highlight)
        , # . #
  - mean of the cell ~ #141414 = ground: from afar the canvas reads as
    the flat panel color
"""

from __future__ import annotations

from pathlib import Path

from PIL import Image

SHADOW = (0x0C, 0x0C, 0x0C)
BASE = (0x10, 0x10, 0x10)
LIGHT = (0x24, 0x24, 0x24)
CELL = [
    [SHADOW, SHADOW, BASE, SHADOW],
    [SHADOW, LIGHT, BASE, LIGHT],
    [BASE, BASE, BASE, BASE],
    [SHADOW, LIGHT, BASE, LIGHT],
]
TILE = 128


def generate() -> Image.Image:
    img = Image.new("RGB", (TILE, TILE))
    px = img.load()
    for y in range(TILE):
        for x in range(TILE):
            px[x, y] = CELL[y % 4][x % 4]
    return img


def main() -> None:
    here = Path(__file__).resolve().parent
    out = here.parent / "assets" / "canvas.png"
    img = generate()
    out.parent.mkdir(parents=True, exist_ok=True)
    img.save(out, "PNG", optimize=True)
    print(f"wrote {out} size={img.size} mode={img.mode}")


if __name__ == "__main__":
    main()
