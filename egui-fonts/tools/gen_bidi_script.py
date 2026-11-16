# Диапазоны письма Common/Inherited внутри RTL-блоков `rtl_kind` (src/bidi/mod.rs) —
# таблица NEUTRAL_SCRIPT. Источник — Scripts.txt той же версии Unicode (16.0.0):
#   python tools/gen_bidi_script.py Scripts.txt
# Печатает строки для вставки в массив. Блоки ниже должны совпадать с `rtl_kind`.
import re
import sys

BLOCKS = [(0x590, 0x5FF), (0xFB1D, 0xFB4F), (0x600, 0x8FF), (0xFB50, 0xFDFF),
          (0xFE70, 0xFEFF), (0x10800, 0x10FFF), (0x1E800, 0x1EFFF)]

script = {}
for line in open(sys.argv[1], encoding="utf-8"):
    m = re.match(r"([0-9A-F]+)(?:\.\.([0-9A-F]+))?\s*;\s*(\w+)", line)
    if m:
        for c in range(int(m[1], 16), int(m[2] or m[1], 16) + 1):
            script[c] = m[3]

ranges = []
for a, b in BLOCKS:
    for c in range(a, b + 1):
        if script.get(c) in ("Common", "Inherited"):
            if ranges and ranges[-1][1] == c - 1:
                ranges[-1][1] = c
            else:
                ranges.append([c, c])
ranges.sort()
print("const NEUTRAL_SCRIPT: [(char, char); %d] = [" % len(ranges))
for a, b in ranges:
    print("    ('\\u{%04X}', '\\u{%04X}')," % (a, b))
print("];")
