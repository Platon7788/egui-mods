# Воспроизведение файлов assets/

Все файлы, кроме перечисленных в разделах 2–4, — **байт-в-байт копии файлов официальных релизов**
(SHA-256 в `../NOTICE` совпадает с файлом из архива/URL). Подмножества для них не делались намеренно:
- самый крупный латинский/кириллический файл — 0,42 МБ (Inter), экономия подмножеством меньше 0,1 МБ на файл;
- OFL-шрифты с Reserved Font Name (IBM Plex, Source Code Pro, Cascadia Code) нельзя изменять и
  распространять под прежним именем — они положены как есть;
- встроенные TrueType-подсказки (hinting) остаются: egui 0.37 включает hinting по умолчанию
  (`TextOptions::font_hinting = true`, на всех платформах; для шрифтов без инструкций работает автоподсказчик
  skrifa, для CFF — подсказки CFF). `--no-hinting` дал бы ~15 % экономии на CJK (1,92 -> 1,63 МБ для SC) и
  ничего на Nerd (замер на версии с `md`: 1,9653 -> 1,9655 МБ), поэтому подсказки сохранены.

Инструменты: Python 3.15, `fonttools 4.68.0`, `brotli 1.2.1` в изолированном `venv` (вне проекта),
запуск `python -I`. Байты воспроизведённых файлов отличаются от лежащих в репозитории только
временной меткой `head.modified` (fontTools ставит текущее время); таблицы глифов совпадают.

## 1. Скачивание (curl, каждый архив в свою пустую папку)

| Что | URL |
|---|---|
| Inter 4.1 | https://github.com/rsms/inter/releases/download/v4.1/Inter-4.1.zip (`extras/ttf/`) |
| JetBrains Mono 2.304 | https://github.com/JetBrains/JetBrainsMono/releases/download/v2.304/JetBrainsMono-2.304.zip (`fonts/ttf/`) |
| Fira Code 6.2 | https://github.com/tonsky/FiraCode/releases/download/6.2/Fira_Code_v6.2.zip (`ttf/`) |
| IBM Plex Sans 1.1.0 / Mono 2.5.0 | релизы `@ibm/plex-sans@1.1.0`, `@ibm/plex-mono@2.5.0` репозитория IBM/plex (`fonts/complete/ttf/`) |
| Source Code Pro 2.042 | релиз `2.042R-u/1.062R-i/1.026R-vf` adobe-fonts/source-code-pro, `TTF-source-code-pro-2.042R-u_1.062R-i.zip` |
| Cascadia Code 2407.24 | https://github.com/microsoft/cascadia-code/releases/download/v2407.24/CascadiaCode-2407.24.zip (`ttf/static/`, 150 МБ архив) |
| Roboto 3.016 | https://github.com/googlefonts/roboto-3-classic/releases/download/v3.016/Roboto_v3.016.zip (`unhinted/static/`) |
| Noto Sans, Hebrew, Arabic, … Symbols, Math | `https://raw.githubusercontent.com/notofonts/notofonts.github.io/cfa91e36c7240b622fa7fcd3a90eeff15e28ae1c/fonts/<Family>/full/ttf/<Family>-<Weight>.ttf` |
| Noto Sans CJK (SubsetOTF, Regular) | `https://raw.githubusercontent.com/notofonts/noto-cjk/f8d157532fbfaeda587e826d4cd5b21a49186f7c/Sans/SubsetOTF/<SC\|TC\|JP\|KR>/NotoSans<..>-Regular.otf` |
| Noto Color Emoji COLRv1 | `https://raw.githubusercontent.com/googlefonts/noto-emoji/99701e07d3d1fe1bdbcdb14964547f0fd592966f/2D/fonts/Noto-COLRv1.ttf` и `-noflags.ttf` |
| Noto Emoji (монохромный, переменный) | `https://raw.githubusercontent.com/google/fonts/cc39c4c2c304bc368c9b7c311ea2bcc6013299fe/ofl/notoemoji/NotoEmoji%5Bwght%5D.ttf` |
| Symbols Nerd Font Mono 3.5.1 | https://github.com/ryanoasis/nerd-fonts/releases/download/v3.5.1/NerdFontsSymbolsOnly.zip |

Хэши скачанных Noto-файлов по закреплённым SHA совпали с файлами, взятыми из `main` (проверено повторной загрузкой).
Лицензии скачаны из репозиториев проектов (`OFL.txt`/`LICENSE`), см. `<семейство>/LICENSE.txt`.
Официальные статические `ttf` есть у всех шрифтов, кроме Noto Emoji (только переменный, см. раздел 4).

## 2. Подмножества CJK (Noto Sans CJK, региональные SubsetOTF, вес Regular)

Наборы символов берутся из таблиц кодеков Python (`gb2312`, `big5`, `shift_jis`, `euc_kr`) плюс общие
знаки CJK (U+3000–30FF, U+FE30–FE4F, U+FF00–FFEF, кавычки и многоточие). Результат — OpenType/CFF (`.otf`),
epaint 0.37 читает CFF через skrifa. Измерено (до сжатия, как они вшиваются в бинарник):

| Файл | Набор | Размер, МБ |
|---|---|---|
| NotoSansSC-GB2312-Regular.otf | GB 2312: 6763 ханьцзы + символы | 1,92 |
| NotoSansTC-Big5L1-Regular.otf | Big5 уровень 1 (5401) + символы | 1,71 |
| NotoSansJP-JISX0208-Regular.otf | JIS X 0208 L1+L2 (6356) + кана | 1,86 |
| NotoSansKR-KSX1001-Regular.otf | KS X 1001: 2350 хангыль + 4885 ханча | 1,77 |
| (не включён) Big5 целиком, 13 061 ханьцзы | `big5_all` | 3,97 |

Не нашлось в исходных шрифтах (из заказанных): неназначенные U+3040, U+3097–3098, U+FF00, U+FFA0 и др.
(их нет и в Unicode); у KR — 3 ханчи U+9699, U+F95F, U+F9AA и ряд латинских/дробных знаков KS X 1001
(U+0126…U+25C8, 34 шт.); у TC — U+02CD, U+203E, U+223C, U+2252.

Команды (скрипты ниже лежат в репозитории только в этом файле):

```
python -I cjk_sets.py cjk_sets.json
python -I cjk_subset.py NotoSansSC-Regular.otf NotoSansSC-GB2312-Regular.otf cjk_sets.json gb2312
python -I cjk_subset.py NotoSansTC-Regular.otf NotoSansTC-Big5L1-Regular.otf cjk_sets.json big5_l1
python -I cjk_subset.py NotoSansJP-Regular.otf NotoSansJP-JISX0208-Regular.otf cjk_sets.json jisx0208
python -I cjk_subset.py NotoSansKR-Regular.otf NotoSansKR-KSX1001-Regular.otf cjk_sets.json ksx1001
```

`cjk_sets.py`:

```python
"""Наборы символов CJK из таблиц кодеков Python -> файлы со списком кодпоинтов."""
import codecs, sys, json

def enum(codec, lead_ranges, trail=range(0x40, 0xFF)):
    out = set()
    for lead in lead_ranges:
        for t in trail:
            try:
                s = bytes([lead, t]).decode(codec)
            except UnicodeDecodeError:
                continue
            if len(s) == 1:
                out.add(ord(s))
    return out

sets = {}
sets["gb2312"] = enum("gb2312", range(0xA1, 0xF8), range(0xA1, 0xFF))
# Big5: уровень 1 (частые, A440-C67E) и весь Big5 (до F9D5).
b5_all = enum("big5", range(0xA1, 0xFA))
b5_l1 = enum("big5", range(0xA4, 0xC7))
b5_l1 = {c for c in b5_l1 if 0x4E00 <= c <= 0x9FFF}
b5_other = {c for c in b5_all if not (0x4E00 <= c <= 0x9FFF)}
sets["big5_l1"] = b5_l1 | b5_other
sets["big5_all"] = b5_all
sets["jisx0208"] = enum("shift_jis", range(0x81, 0xEF)) | {c for c in range(0xFF61, 0xFFA0)}
sets["ksx1001"] = enum("euc_kr", range(0xA1, 0xFE), range(0xA1, 0xFF))
# Общие знаки CJK: CJK Symbols and Punctuation, Hiragana, Katakana, Fullwidth/Halfwidth forms, Bopomofo, CJK compat forms
common = set(range(0x3000, 0x3100)) | set(range(0xFF00, 0xFFF0)) | set(range(0xFE30, 0xFE50)) | {0x2018,0x2019,0x201C,0x201D,0x2026,0x2014,0x00B7,0xA0}
sets["common"] = common
sets_json = {k: sorted(v) for k, v in sets.items()}
json.dump(sets_json, open(sys.argv[1], "w"))
for k, v in sets.items():
    han = [c for c in v if 0x4E00 <= c <= 0x9FFF]
    print(k, len(v), "han", len(han))
```

`cjk_subset.py` (через API fontTools.subset: те же настройки, что у `pyftsubset --layout-features=kern,vert,vrt2,vkrn,locl,ccmp,liga,calt,mark,mkmk,halt,vhal,palt,vpal --notdef-outline --name-IDs=* --name-languages=*`; подсказки сохранены):

```python
import json, sys
from fontTools import subset
from fontTools.ttLib import TTFont
src, dst, sets_json, *names = sys.argv[1:]
sets = json.load(open(sets_json))
cps = set(sets["common"])
for n in names:
    cps |= set(sets[n])
opts = subset.Options()
opts.layout_features = ["kern", "vert", "vrt2", "vkrn", "locl", "ccmp", "liga", "calt", "mark", "mkmk", "halt", "vhal", "palt", "vpal"]
opts.hinting = True
opts.notdef_outline = True
opts.name_IDs = ["*"]
opts.name_languages = ["*"]
opts.glyph_names = False
opts.drop_tables += ["DSIG"]
f = TTFont(src)
s = subset.Subsetter(opts)
s.populate(unicodes=sorted(cps))
s.subset(f)
f.save(dst)
g = TTFont(dst)
cm = g.getBestCmap()
miss = [c for c in cps if c not in cm]
print(dst.split("/")[-1], "glyphs", len(g.getGlyphOrder()), "cmap", len(cm), "requested", len(cps), "missing", len(miss))
```

## 3. Symbols Nerd Font Mono

Из `SymbolsNerdFontMono-Regular.ttf` убраны наборы под CC BY 4.0 (Font Awesome, Codicons), без лицензии
(Font Logos), OFL с Reserved Font Name (Pomicons), Material Design Icons и 7 глифов неясного происхождения;
набор определяется префиксом имени глифа (`fa-`, `cod-`, `linux-`, `pom-`, `md-`). Осталось 1560 кодпоинтов
(проверено по префиксам: dev 601, fae 170, oct 310, seti 160, custom 33, indentation 1, pl 7, ple 33, iec 5,
extra 12, weather 228). Лицензии оставшихся наборов — `nerd-symbols/LICENSE-COMPONENTS.txt`.

Набор `md` (Material Design Icons, 6896 глифов U+F0001–F1AF0) исключён ревью (Ruling A5 в design.md):
Pictogrammers Free License называет шрифты Apache 2.0, но про значки говорит «all other icons are either
redistributed under their respective licenses or are distributed under the Apache 2.0 license» — лицензия
отдельного значка не названа, а правило проекта — только OFL/Apache/MIT с известной лицензией каждого глифа.
Проверка воспроизводимости: скрипт без `md` в `DROP` даёт файл прежней ревизии (8456 кодпоинтов, 1 965 320 Б),
таблицы которого совпадают с прежним файлом репозитория, кроме `head`.

```
python -I nerd_subset.py SymbolsNerdFontMono-Regular.ttf SymbolsNerdFontMono-Subset.ttf
```

`nerd_subset.py`:

```python
"""Подмножество Symbols Nerd Font Mono: оставляет только наборы с лицензией MIT/Apache/OFL (без RFN).
Использование: python -I nerd_subset.py <SymbolsNerdFontMono-Regular.ttf> <выход.ttf>"""
import re, sys
from fontTools import subset
from fontTools.ttLib import TTFont

src, dst = sys.argv[1:3]
# Префикс имени глифа = набор значков. Удаляются: cod (Codicons, CC BY 4.0), fa (Font Awesome, CC BY 4.0),
# linux (Font Logos, без лицензии), md (Material Design Icons: лицензия отдельного значка не названа),
# pom (Pomicons, OFL с Reserved Font Name), uni (7 глифов неясного происхождения).
DROP = {"cod", "fa", "linux", "md", "pom", "uni"}
font = TTFont(src)
keep = []
for cp, name in font.getBestCmap().items():
    m = re.match(r"([a-z]+)[-_]", name)
    prefix = m.group(1) if m else "uni"
    if prefix not in DROP:
        keep.append(cp)
opts = subset.Options()
opts.glyph_names = True
opts.layout_features = ["*"]
opts.hinting = True
opts.drop_tables += ["PfEd"]
s = subset.Subsetter(opts)
s.populate(unicodes=keep)
s.subset(font)
font.save(dst)
print(len(keep), "code points kept")
```

## 4. Noto Emoji (монохромный)

Исходный шрифт переменный (`wght` 300–700, по умолчанию 400). Статический инстанс по умолчанию:

```
python -I -m fontTools.varLib.instancer "NotoEmoji[wght].ttf" wght=400 --update-name-table -o NotoEmoji-Regular.ttf
```

Размер 1,98 -> 0,89 МБ. Цветные `Noto-COLRv1*.ttf` — без изменений. Более новый «Noto Color Emoji» из репозитория
google/fonts (25 МБ, COLRv1 + SVG) не взят: в 3–5 раз тяжелее, SVG-таблицу epaint не использует.
