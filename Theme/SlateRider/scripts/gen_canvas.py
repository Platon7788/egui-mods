#!/usr/bin/env python3
"""Generate Theme/SlateRider/assets/canvas.png (seamless dot grid).

Reproducible production asset for the Slate Rider egui theme pack.

  python Theme/SlateRider/scripts/gen_canvas.py

Parameters (locked):
  - tile 64 x 64 px, background = ground #2F343E
  - 1 px dot every 8 px on the lattice x % 8 == 0, y % 8 == 0
    (dot column 56 -> next tile's column 0 is exactly 8 px: no seam)
  - one small plus per tile (every 64 px) at the lattice node (32, 32),
    arms +-2 px (5 x 5 px), fully inside the tile -> no wrap-around
  - colors are the hair tone #3F4654 blended over ground:
      dot   t = 0.75 -> #3B424E  (dL* ~ 6)
      cross t = 1.50 -> #474F5F  (dL* ~ 12, extrapolated along ground->hair)
  - hard pixels, no anti-aliasing: meant to be drawn at 1:1 (UV repeat)
"""

from __future__ import annotations

from pathlib import Path

from PIL import Image

GROUND = (0x2F, 0x34, 0x3E)
HAIR = (0x3F, 0x46, 0x54)
TILE = 64
STEP = 8
CROSS_AT = (32, 32)
ARM = 2
T_DOT = 0.75
T_CROSS = 1.5


def toward_hair(t: float) -> tuple[int, int, int]:
    return tuple(round(g + (h - g) * t) for g, h in zip(GROUND, HAIR))  # type: ignore[return-value]


def lstar(rgb: tuple[int, int, int]) -> float:
    def lin(c: int) -> float:
        v = c / 255
        return v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4

    r, g, b = (lin(c) for c in rgb)
    y = 0.2126 * r + 0.7152 * g + 0.0722 * b
    return 116 * y ** (1 / 3) - 16 if y > 0.008856 else 903.3 * y


def generate() -> Image.Image:
    dot, cross = toward_hair(T_DOT), toward_hair(T_CROSS)
    img = Image.new("RGB", (TILE, TILE), GROUND)
    px = img.load()
    for y in range(0, TILE, STEP):
        for x in range(0, TILE, STEP):
            px[x, y] = dot
    cx, cy = CROSS_AT
    assert cx % STEP == 0 and cy % STEP == 0, "cross must sit on a lattice node"
    assert ARM < cx < TILE - ARM and ARM < cy < TILE - ARM, "cross must not wrap"
    for d in range(-ARM, ARM + 1):
        px[cx + d, cy] = cross
        px[cx, cy + d] = cross
    return img


def main() -> None:
    here = Path(__file__).resolve().parent
    out = here.parent / "assets" / "canvas.png"
    img = generate()
    out.parent.mkdir(parents=True, exist_ok=True)
    img.save(out, "PNG", optimize=True)
    g = lstar(GROUND)
    print(
        f"wrote {out} size={img.size} mode={img.mode} "
        f"dot=#{''.join(f'{c:02X}' for c in toward_hair(T_DOT))} dL*={lstar(toward_hair(T_DOT)) - g:.1f} "
        f"cross=#{''.join(f'{c:02X}' for c in toward_hair(T_CROSS))} dL*={lstar(toward_hair(T_CROSS)) - g:.1f}"
    )


if __name__ == "__main__":
    main()
