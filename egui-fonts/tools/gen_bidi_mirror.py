BS = chr(92)
import re, sys
src, dst = sys.argv[1], sys.argv[2]
pairs = []
for line in open(src, encoding="utf-8"):
    m = re.match(r"([0-9A-F]{4,6});\s*([0-9A-F]{4,6})\s*#(.*)", line)
    if m:
        pairs.append((int(m.group(1), 16), int(m.group(2), 16), "BEST FIT" in m.group(3)))
pairs.sort()
assert len({p[0] for p in pairs}) == len(pairs)
with open(dst, "w", encoding="utf-8", newline="\n") as f:
    f.write("// Файл создан скриптом по BidiMirroring.txt (Unicode 16.0.0, 2024-01-30):\n")
    f.write("//   python tools/gen_bidi_mirror.py BidiMirroring.txt src/bidi/mirror.rs\n")
    f.write("// (строки `XXXX; YYYY # …`, включая «BEST FIT», в порядке кодпоинтов). Не править вручную:\n")
    f.write("// тест `mirror_table_is_sorted_and_symmetric` сверяет порядок и симметрию.\n\n")
    f.write("/// Пары (символ, зеркальный) — свойство Bidi_Mirroring_Glyph, %d записей.\n" % len(pairs))
    f.write("pub(super) static MIRROR: [(char, char); %d] = [\n" % len(pairs))
    for a, b, bf in pairs:
        f.write(("    ('" + BS + "u{%04X}', '" + BS + "u{%04X}'),%s") % (a, b, " // BEST FIT" if bf else ""))
        f.write(chr(10))
    f.write("];\n")
print(len(pairs))
