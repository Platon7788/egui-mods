#!/usr/bin/env python3
"""Day Rider canvas — full-form continuous hex network at fixed pixel size (R=10). LOCKED design — do not change R/sheet without approval.

Drawn in the demo at 1:1 UV with LINEAR_REPEAT so cells never scale with the window.
"""

from __future__ import annotations

import math
import random
from pathlib import Path

from PIL import Image, ImageDraw

R = 10.0
SS = 4
W, H = 1920, 1200
SEED = 20260925

PALETTE = [
    (145, 175, 215, 90),
    (155, 165, 215, 75),
    (130, 160, 205, 100),
    (170, 175, 225, 65),
    (140, 150, 205, 85),
    (160, 185, 220, 70),
    (125, 155, 200, 110),
    (175, 180, 230, 55),
]


def axial_to_pixel(q: float, r: float, radius: float) -> tuple[float, float]:
    x = radius * math.sqrt(3) * (q + r / 2.0)
    y = radius * 1.5 * r
    return x, y


def hex_corners(cx: float, cy: float, radius: float) -> list[tuple[float, float]]:
    pts = []
    for i in range(6):
        angle = math.radians(60 * i - 30)
        pts.append((cx + radius * math.cos(angle), cy + radius * math.sin(angle)))
    return pts


def neighbors(q: int, r: int) -> list[tuple[int, int]]:
    return [
        (q + 1, r),
        (q + 1, r - 1),
        (q, r - 1),
        (q - 1, r),
        (q - 1, r + 1),
        (q, r + 1),
    ]


def main() -> None:
    rng = random.Random(SEED)
    assets = Path(__file__).resolve().parent.parent / "assets"
    assets.mkdir(parents=True, exist_ok=True)

    q_min, q_max = -75, 75
    r_min, r_max = -55, 55
    cells: set[tuple[int, int]] = set()
    for q in range(q_min, q_max + 1):
        for r in range(r_min, r_max + 1):
            x, y = axial_to_pixel(q, r, R)
            if abs(x) > W / 2 + 40 or abs(y) > H / 2 + 40:
                continue
            nx = x / (W / 2)
            ny = y / (H / 2)
            wave = 0.55 + 0.45 * math.sin(nx * 2.4 + 0.7) * math.cos(ny * 2.1 - 0.4)
            edge = max(abs(nx), abs(ny))
            keep_p = 0.72 + 0.28 * edge + 0.08 * wave
            if rng.random() < keep_p:
                cells.add((q, r))

    for q in range(q_min, q_max + 1, 2):
        for r in range(r_min, r_max + 1, 2):
            x, y = axial_to_pixel(q, r, R)
            if abs(x) > W / 2 + 20 or abs(y) > H / 2 + 20:
                continue
            if (q, r) not in cells and sum(1 for n in neighbors(q, r) if n in cells) < 2:
                cells.add((q, r))

    def components(s: set[tuple[int, int]]) -> list[set[tuple[int, int]]]:
        seen: set[tuple[int, int]] = set()
        comps: list[set[tuple[int, int]]] = []
        for start in s:
            if start in seen:
                continue
            stack = [start]
            comp: set[tuple[int, int]] = set()
            while stack:
                cur = stack.pop()
                if cur in seen:
                    continue
                seen.add(cur)
                comp.add(cur)
                for n in neighbors(*cur):
                    if n in s and n not in seen:
                        stack.append(n)
            comps.append(comp)
        comps.sort(key=len, reverse=True)
        return comps

    comps = components(cells)
    main_c = comps[0]
    for comp in comps[1:]:
        best = None
        best_d = 1e18
        sample_a = list(comp)[:: max(1, len(comp) // 80)]
        sample_b = list(main_c)[:: max(1, len(main_c) // 200)]
        for a in sample_a:
            ax, ay = axial_to_pixel(*a, R)
            for b in sample_b:
                bx, by = axial_to_pixel(*b, R)
                d = (ax - bx) ** 2 + (ay - by) ** 2
                if d < best_d:
                    best_d = d
                    best = (a, b)
        if best is None:
            continue
        a, b = best
        steps = max(abs(a[0] - b[0]), abs(a[1] - b[1]), 1)
        for t in range(steps + 1):
            q = int(round(a[0] + (b[0] - a[0]) * t / steps))
            r = int(round(a[1] + (b[1] - a[1]) * t / steps))
            main_c.add((q, r))
        main_c |= comp
    cells = main_c

    edges: set[tuple[tuple[int, int], tuple[int, int]]] = set()
    for c in cells:
        for n in neighbors(*c):
            if n in cells:
                a, b = (c, n) if c < n else (n, c)
                edges.add((a, b))

    cell_list = list(cells)
    extra: list[tuple[tuple[float, float], tuple[float, float], tuple]] = []
    for _ in range(len(cells) // 14):
        a = rng.choice(cell_list)
        b = rng.choice(cell_list)
        if a == b:
            continue
        ax, ay = axial_to_pixel(*a, R)
        bx, by = axial_to_pixel(*b, R)
        dist = math.hypot(ax - bx, ay - by)
        if 2.5 * R < dist < 6.0 * R:
            extra.append(((ax, ay), (bx, by), rng.choice(PALETTE)))

    sw, sh = W * SS, H * SS
    radius = R * SS
    img = Image.new("RGBA", (sw, sh), (247, 249, 252, 255))
    draw = ImageDraw.Draw(img)
    ox, oy = sw / 2.0, sh / 2.0

    def to_screen(q: float, r: float) -> tuple[float, float]:
        x, y = axial_to_pixel(q, r, radius)
        return ox + x, oy + y

    for a, b in edges:
        ax, ay = to_screen(*a)
        bx, by = to_screen(*b)
        draw.line([(ax, ay), (bx, by)], fill=rng.choice(PALETTE), width=max(1, SS // 2))

    for (ax, ay), (bx, by), col in extra:
        draw.line(
            [(ox + ax * SS, oy + ay * SS), (ox + bx * SS, oy + by * SS)],
            fill=col,
            width=max(1, SS // 2),
        )

    for q, r in cells:
        cx, cy = to_screen(q, r)
        rr = radius * (0.94 + 0.12 * rng.random())
        col = rng.choice(PALETTE)
        if rng.random() < 0.2:
            col = (col[0], col[1], col[2], max(35, col[3] // 2))
        draw.polygon(hex_corners(cx, cy, rr), outline=col)
        if rng.random() < 0.12:
            c2 = rng.choice(PALETTE)
            draw.polygon(
                hex_corners(cx, cy, rr * 0.52),
                outline=(c2[0], c2[1], c2[2], max(30, c2[3] // 2)),
            )

    out = img.resize((W, H), Image.Resampling.LANCZOS)
    paper = Image.new("RGBA", (W, H), (247, 249, 252, 255))
    paper = Image.alpha_composite(paper, out)
    dst = assets / "canvas.png"
    paper.save(dst, "PNG", optimize=True)
    print(f"wrote {dst} {W}x{H} cells={len(cells)} edges={len(edges)} R={R} bytes={dst.stat().st_size}")


if __name__ == "__main__":
    main()