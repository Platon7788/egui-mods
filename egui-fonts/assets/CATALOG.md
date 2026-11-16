# Каталог шрифтов egui-fonts

Файл создан скриптом по cmap реальных файлов (fontTools), не вручную: кодпоинты считаются из таблиц
шрифтов, блоки — по `fontTools.unicodedata.block`. Числа — количество кодпоинтов шрифта в блоке.
Лицензии и SHA-256 — в `../NOTICE`; воспроизведение подмножеств — `SUBSETS.md`.

Предлагаемые имена cargo-фич — в столбце «Фича». Группы фич: ui, mono, script, symbols, emoji.

## ui — шрифты интерфейса (пропорциональные)

| Фича | Файлы | Размер, МиБ | Роль | Лицензия |
|---|---|---|---|---|
| `ui-inter` | `inter/`: Inter-Regular.ttf, Inter-Medium.ttf, Inter-Bold.ttf, Inter-Italic.ttf | 1.59 | UI sans (default recommendation) | OFL-1.1 |
| `ui-roboto` | `roboto/`: Roboto-Regular.ttf, Roboto-Medium.ttf, Roboto-Bold.ttf | 1.14 | UI sans | OFL-1.1 |
| `ui-plex-sans` | `plex-sans/`: IBMPlexSans-Regular.ttf, IBMPlexSans-Medium.ttf, IBMPlexSans-Bold.ttf | 0.58 | UI sans | OFL-1.1 (Reserved Font Name "Plex") |
| `ui-noto-sans` | `noto-sans/`: NotoSans-Regular.ttf, NotoSans-Bold.ttf | 1.59 | UI sans | OFL-1.1 |

## mono — моноширинные

| Фича | Файлы | Размер, МиБ | Роль | Лицензия |
|---|---|---|---|---|
| `mono-jetbrains` | `jetbrains-mono/`: JetBrainsMono-Regular.ttf, JetBrainsMono-Bold.ttf | 0.53 | monospace (default recommendation) | OFL-1.1 |
| `mono-fira-code` | `fira-code/`: FiraCode-Regular.ttf, FiraCode-Bold.ttf | 0.58 | monospace with ligatures | OFL-1.1 |
| `mono-plex` | `plex-mono/`: IBMPlexMono-Regular.ttf, IBMPlexMono-Bold.ttf | 0.33 | monospace | OFL-1.1 (Reserved Font Name "Plex") |
| `mono-source-code` | `source-code-pro/`: SourceCodePro-Regular.ttf, SourceCodePro-Bold.ttf | 0.40 | monospace | OFL-1.1 (Reserved Font Name "Source") |
| `mono-cascadia` | `cascadia-code/`: CascadiaCode-Regular.ttf, CascadiaCode-Bold.ttf | 1.15 | monospace with ligatures | OFL-1.1 (Reserved Font Name "Cascadia Code") |

## script — письменности (каждая отдельным файлом)

| Фича | Файлы | Размер, МиБ | Роль | Лицензия |
|---|---|---|---|---|
| `script-hebrew` | `noto-sans-hebrew/`: NotoSansHebrew-Regular.ttf, NotoSansHebrew-Bold.ttf | 0.13 | script | OFL-1.1 |
| `script-arabic` | `noto-sans-arabic/`: NotoSansArabic-Regular.ttf, NotoSansArabic-Bold.ttf | 0.54 | script | OFL-1.1 |
| `script-devanagari` | `noto-sans-devanagari/`: NotoSansDevanagari-Regular.ttf, NotoSansDevanagari-Bold.ttf | 0.53 | script | OFL-1.1 |
| `script-thai` | `noto-sans-thai/`: NotoSansThai-Regular.ttf, NotoSansThai-Bold.ttf | 0.14 | script | OFL-1.1 |
| `script-armenian` | `noto-sans-armenian/`: NotoSansArmenian-Regular.ttf | 0.07 | script | OFL-1.1 |
| `script-georgian` | `noto-sans-georgian/`: NotoSansGeorgian-Regular.ttf | 0.08 | script | OFL-1.1 |
| `script-bengali` | `noto-sans-bengali/`: NotoSansBengali-Regular.ttf | 0.17 | script | OFL-1.1 |
| `script-tamil` | `noto-sans-tamil/`: NotoSansTamil-Regular.ttf | 0.11 | script | OFL-1.1 |
| `cjk-sc` | `noto-sans-cjk-sc/`: NotoSansSC-GB2312-Regular.otf | 1.83 | CJK (simplified Chinese), GB 2312 (6763 hanzi + symbols) | OFL-1.1 |
| `cjk-tc` | `noto-sans-cjk-tc/`: NotoSansTC-Big5L1-Regular.otf | 1.63 | CJK (traditional Chinese), Big5 level 1 (5401 hanzi) + Big5 symbols | OFL-1.1 |
| `cjk-jp` | `noto-sans-cjk-jp/`: NotoSansJP-JISX0208-Regular.otf | 1.78 | CJK (Japanese), JIS X 0208 level 1+2 (6355 kanji) + kana + symbols | OFL-1.1 |
| `cjk-kr` | `noto-sans-cjk-kr/`: NotoSansKR-KSX1001-Regular.otf | 1.68 | CJK (Korean), KS X 1001 (2350 hangul + 4888 hanja) + symbols | OFL-1.1 |

## symbols — спецсимволы и значки

| Фича | Файлы | Размер, МиБ | Роль | Лицензия |
|---|---|---|---|---|
| `symbols` | `noto-sans-symbols/`: NotoSansSymbols-Regular.ttf | 0.25 | symbols (arrows, technical, geometric) | OFL-1.1 |
| `symbols2` | `noto-sans-symbols2/`: NotoSansSymbols2-Regular.ttf | 1.18 | symbols (games, braille, legacy computing) | OFL-1.1 |
| `math` | `noto-sans-math/`: NotoSansMath-Regular.ttf | 0.97 | mathematical symbols and alphanumerics | OFL-1.1 |
| `nerd` | `nerd-symbols/`: SymbolsNerdFontMono-Subset.ttf | 0.60 | developer icons (Private Use Area) | MIT AND OFL-1.1 (retained glyph sets: MIT, OFL-1.1) |

## emoji

| Фича | Файлы | Размер, МиБ | Роль | Лицензия |
|---|---|---|---|---|
| `emoji-mono` | `noto-emoji/`: NotoEmoji-Regular.ttf | 0.85 | monochrome emoji (outlines, tinted by the text colour) | OFL-1.1 |
| `emoji-color` | `noto-color-emoji/`: Noto-COLRv1-noflags.ttf | 2.90 | colour emoji without flags (COLRv1; the feature enables epaint `color_fonts`) | OFL-1.1 |
| `emoji-color-flags` | `noto-color-emoji/`: Noto-COLRv1.ttf | 4.80 | colour emoji with flags (COLRv1; enables epaint `color_fonts`) | OFL-1.1 |

Итого шрифтовых файлов: 29463820 байт (28.10 МиБ).

## Проверка покрытия основных шрифтов (ui, mono)

Сколько кодпоинтов набора есть в cmap (набор: RU — А–я и Ёё, 66; EL — греческие буквы U+0391–03C9, 56;
0-9; стрелки U+2190–2195; рамки U+2500–257F, 128; знаки — NBSP, «», тире, кавычки, …, €, №, 12).

| Каталог | RU | EL | 0-9 | стрелки | рамки | знаки |
|---|---|---|---|---|---|---|
| `inter` | 66/66 | 56/56 | 10/10 | 6/6 | 0/128 | 12/12 |
| `roboto` | 66/66 | 56/56 | 10/10 | 2/6 | 0/128 | 12/12 |
| `plex-sans` | 66/66 | 56/56 | 10/10 | 6/6 | 0/128 | 12/12 |
| `noto-sans` | 66/66 | 56/56 | 10/10 | 0/6 | 0/128 | 12/12 |
| `jetbrains-mono` | 66/66 | 56/56 | 10/10 | 6/6 | 128/128 | 12/12 |
| `fira-code` | 66/66 | 56/56 | 10/10 | 6/6 | 128/128 | 12/12 |
| `plex-mono` | 66/66 | 1/56 | 10/10 | 6/6 | 128/128 | 12/12 |
| `source-code-pro` | 66/66 | 56/56 | 10/10 | 6/6 | 128/128 | 12/12 |
| `cascadia-code` | 66/66 | 56/56 | 10/10 | 6/6 | 128/128 | 12/12 |

## Покрытие по каталогам

Блоки Unicode с числом кодпоинтов (по Regular-файлу; вес Bold/Medium имеет тот же cmap, если не указано иное).

- `inter` (2852 кодпоинтов): Basic Latin 95; Latin-1 Supplement 95; Latin Extended-A 127; Latin Extended-B 207; IPA Extensions 90; Spacing Modifier Letters 80; Combining Diacritical Marks 66; Greek and Coptic 105; Cyrillic 248; Cyrillic Supplement 1; Thai 1; Phonetic Extensions 19; Phonetic Extensions Supplement 4; Combining Diacritical Marks Supplement 58; ещё блоков: 31 (cmap разных файлов различается)
- `roboto` (2796 кодпоинтов): Basic Latin 95; Latin-1 Supplement 96; Latin Extended-A 128; Latin Extended-B 208; IPA Extensions 96; Spacing Modifier Letters 80; Combining Diacritical Marks 112; Greek and Coptic 121; Cyrillic 256; Cyrillic Supplement 48; Combining Diacritical Marks Extended 15; Phonetic Extensions 128; Phonetic Extensions Supplement 64; Combining Diacritical Marks Supplement 58; ещё блоков: 28
- `plex-sans` (895 кодпоинтов): Basic Latin 95; Latin-1 Supplement 96; Latin Extended-A 128; Latin Extended-B 33; IPA Extensions 1; Spacing Modifier Letters 10; Combining Diacritical Marks 19; Greek and Coptic 73; Cyrillic 192; Cyrillic Supplement 2; Thai 1; Latin Extended Additional 97; General Punctuation 39; Superscripts and Subscripts 17; ещё блоков: 12
- `noto-sans` (3094 кодпоинтов): Basic Latin 95; Latin-1 Supplement 96; Latin Extended-A 128; Latin Extended-B 208; IPA Extensions 96; Spacing Modifier Letters 80; Combining Diacritical Marks 112; Greek and Coptic 121; Cyrillic 256; Cyrillic Supplement 48; Devanagari 128; Georgian 1; Combining Diacritical Marks Extended 26; Cyrillic Extended-C 9; ещё блоков: 29
- `jetbrains-mono` (1363 кодпоинтов): Basic Latin 95; Latin-1 Supplement 96; Latin Extended-A 126; Latin Extended-B 34; IPA Extensions 1; Spacing Modifier Letters 14; Combining Diacritical Marks 23; Greek and Coptic 79; Cyrillic 122; Gujarati 1; Latin Extended Additional 97; General Punctuation 32; Superscripts and Subscripts 19; Currency Symbols 6; ещё блоков: 24
- `fira-code` (1586 кодпоинтов): Basic Latin 95; Latin-1 Supplement 96; Latin Extended-A 127; Latin Extended-B 10; Spacing Modifier Letters 12; Combining Diacritical Marks 21; Greek and Coptic 121; Cyrillic 240; Cyrillic Supplement 48; Unified Canadian Aboriginal Syllabics 2; Latin Extended Additional 9; Greek Extended 233; General Punctuation 24; Superscripts and Subscripts 28; ещё блоков: 24
- `plex-mono` (1049 кодпоинтов): Basic Latin 95; Latin-1 Supplement 96; Latin Extended-A 128; Latin Extended-B 33; IPA Extensions 1; Spacing Modifier Letters 10; Combining Diacritical Marks 22; Greek and Coptic 1; Cyrillic 192; Cyrillic Supplement 2; Thai 1; Latin Extended Additional 125; General Punctuation 41; Superscripts and Subscripts 17; ещё блоков: 16
- `source-code-pro` (1335 кодпоинтов): Basic Latin 95; Latin-1 Supplement 96; Latin Extended-A 128; Latin Extended-B 48; IPA Extensions 73; Spacing Modifier Letters 32; Combining Diacritical Marks 54; Greek and Coptic 84; Cyrillic 150; Phonetic Extensions 12; Phonetic Extensions Supplement 3; Latin Extended Additional 171; Greek Extended 16; General Punctuation 34; ещё блоков: 19
- `cascadia-code` (2426 кодпоинтов): Basic Latin 95; Latin-1 Supplement 96; Latin Extended-A 128; Latin Extended-B 50; IPA Extensions 21; Spacing Modifier Letters 15; Combining Diacritical Marks 26; Greek and Coptic 77; Cyrillic 126; Hebrew 39; Arabic 217; Arabic Supplement 48; Arabic Extended-A 26; Thai 1; ещё блоков: 26
- `noto-sans-hebrew` (464 кодпоинтов): Basic Latin 95; Latin-1 Supplement 84; Latin Extended-A 89; Latin Extended-B 5; Spacing Modifier Letters 9; Combining Diacritical Marks 15; Hebrew 88; Latin Extended Additional 9; General Punctuation 17; Currency Symbols 2; Letterlike Symbols 1; Mathematical Operators 1; Geometric Shapes 1; Alphabetic Presentation Forms 46
- `noto-sans-arabic` (1551 кодпоинтов): Basic Latin 95; Latin-1 Supplement 84; Latin Extended-A 89; Latin Extended-B 5; Spacing Modifier Letters 9; Combining Diacritical Marks 15; Arabic 256; Arabic Supplement 48; Arabic Extended-B 41; Arabic Extended-A 96; Latin Extended Additional 9; General Punctuation 21; Currency Symbols 1; Letterlike Symbols 1; ещё блоков: 6
- `noto-sans-devanagari` (551 кодпоинтов): Basic Latin 95; Latin-1 Supplement 85; Latin Extended-A 89; Latin Extended-B 5; Spacing Modifier Letters 10; Combining Diacritical Marks 14; Devanagari 128; Vedic Extensions 41; Latin Extended Additional 9; General Punctuation 16; Currency Symbols 2; Combining Diacritical Marks for Symbols 1; Letterlike Symbols 1; Mathematical Operators 1; ещё блоков: 4
- `noto-sans-thai` (426 кодпоинтов): Basic Latin 95; Latin-1 Supplement 84; Latin Extended-A 97; Latin Extended-B 5; Spacing Modifier Letters 11; Combining Diacritical Marks 16; Thai 87; Latin Extended Additional 9; General Punctuation 16; Currency Symbols 1; Letterlike Symbols 1; Mathematical Operators 1; Geometric Shapes 1
- `noto-sans-armenian` (430 кодпоинтов): Basic Latin 95; Latin-1 Supplement 84; Latin Extended-A 97; Latin Extended-B 5; Spacing Modifier Letters 9; Combining Diacritical Marks 15; Armenian 91; Latin Extended Additional 9; General Punctuation 14; Currency Symbols 1; Letterlike Symbols 1; Mathematical Operators 1; Geometric Shapes 1; Alphabetic Presentation Forms 5
- `noto-sans-georgian` (509 кодпоинтов): Basic Latin 95; Latin-1 Supplement 84; Latin Extended-A 97; Latin Extended-B 5; Spacing Modifier Letters 9; Combining Diacritical Marks 15; Armenian 1; Georgian 88; Georgian Extended 46; Latin Extended Additional 9; General Punctuation 13; Currency Symbols 2; Letterlike Symbols 2; Mathematical Operators 1; ещё блоков: 1
- `noto-sans-bengali` (444 кодпоинтов): Basic Latin 95; Latin-1 Supplement 84; Latin Extended-A 89; Latin Extended-B 5; Spacing Modifier Letters 10; Combining Diacritical Marks 16; Devanagari 4; Bengali 96; Vedic Extensions 12; Latin Extended Additional 9; General Punctuation 16; Currency Symbols 2; Letterlike Symbols 1; Mathematical Operators 1; ещё блоков: 2
- `noto-sans-tamil` (428 кодпоинтов): Basic Latin 95; Latin-1 Supplement 87; Latin Extended-A 99; Latin Extended-B 5; Spacing Modifier Letters 9; Combining Diacritical Marks 15; Devanagari 4; Tamil 72; Vedic Extensions 1; Latin Extended Additional 9; General Punctuation 16; Superscripts and Subscripts 4; Currency Symbols 2; Letterlike Symbols 1; ещё блоков: 4
- `noto-sans-symbols` (1107 кодпоинтов): Basic Latin 95; Latin-1 Supplement 84; Latin Extended-A 99; Latin Extended-B 5; Spacing Modifier Letters 9; Combining Diacritical Marks 15; Latin Extended Additional 9; General Punctuation 12; Currency Symbols 1; Combining Diacritical Marks for Symbols 7; Letterlike Symbols 1; Number Forms 42; Arrows 10; Mathematical Operators 1; ещё блоков: 10
- `noto-sans-symbols2` (2955 кодпоинтов): Basic Latin 96; Latin-1 Supplement 84; Latin Extended-A 97; Latin Extended-B 5; Spacing Modifier Letters 9; Combining Diacritical Marks 15; Latin Extended Additional 9; General Punctuation 12; Currency Symbols 1; Combining Diacritical Marks for Symbols 2; Letterlike Symbols 1; Arrows 13; Mathematical Operators 7; Miscellaneous Technical 37; ещё блоков: 33
- `noto-sans-math` (3033 кодпоинтов): Basic Latin 95; Latin-1 Supplement 23; Latin Extended-A 1; Latin Extended-B 3; Spacing Modifier Letters 4; Combining Diacritical Marks 34; Greek and Coptic 59; Cyrillic 64; Arabic 62; Phonetic Extensions 1; General Punctuation 42; Currency Symbols 1; Combining Diacritical Marks for Symbols 30; Letterlike Symbols 53; ещё блоков: 21
- `nerd-symbols` (1560 кодпоинтов): диапазоны 23FB-23FE 2665 26A1 2B58 E0A0-E0A3 E0B0-E0C8 E0CA E0CC-E0D2 E0D4 E0D6-E0D7 E200-E2A9 E300-E3E3 E5FA-E6BB E700-E958 EE00-EE0B F400-F533
- `noto-emoji` (1489 кодпоинтов): Basic Latin 13; Latin-1 Supplement 2; General Punctuation 3; Combining Diacritical Marks for Symbols 1; Letterlike Symbols 2; Arrows 8; Miscellaneous Technical 18; Enclosed Alphanumerics 1; Geometric Shapes 8; Miscellaneous Symbols 83; Dingbats 33; Supplemental Arrows-B 2; Miscellaneous Symbols and Arrows 7; CJK Symbols and Punctuation 2; ещё блоков: 14
- `noto-color-emoji` (1472 кодпоинтов): Basic Latin 13; Latin-1 Supplement 2; General Punctuation 3; Combining Diacritical Marks for Symbols 1; Letterlike Symbols 2; Arrows 8; Miscellaneous Technical 18; Enclosed Alphanumerics 1; Geometric Shapes 8; Miscellaneous Symbols 83; Dingbats 33; Supplemental Arrows-B 2; Miscellaneous Symbols and Arrows 7; CJK Symbols and Punctuation 2; ещё блоков: 13 (cmap разных файлов различается)
- `noto-sans-cjk-sc` (7671 кодпоинтов; иероглифов 6763, кана 189, хангыль 0): Latin-1 Supplement 21; Latin Extended-A 6; Latin Extended-B 8; Spacing Modifier Letters 2; Greek and Coptic 48; Cyrillic 66; General Punctuation 12; Letterlike Symbols 2; Number Forms 12; Arrows 4; Mathematical Operators 31; Miscellaneous Technical 1; ещё блоков: 12
- `noto-sans-cjk-tc` (6236 кодпоинтов; иероглифов 5403, кана 189, хангыль 0): Latin-1 Supplement 10; Spacing Modifier Letters 5; Greek and Coptic 48; Cyrillic 56; General Punctuation 12; Letterlike Symbols 3; Number Forms 10; Arrows 8; Mathematical Operators 19; Enclosed Alphanumerics 20; Box Drawing 23; Block Elements 17; ещё блоков: 13
- `noto-sans-cjk-jp` (7099 кодпоинтов; иероглифов 6356, кана 189, хангыль 0): Latin-1 Supplement 13; Greek and Coptic 48; Cyrillic 66; General Punctuation 16; Letterlike Symbols 2; Arrows 6; Mathematical Operators 31; Miscellaneous Technical 1; Box Drawing 32; Geometric Shapes 12; Miscellaneous Symbols 7; CJK Symbols and Punctuation 64; ещё блоков: 5
- `noto-sans-cjk-kr` (8414 кодпоинтов; иероглифов 4885, кана 189, хангыль 2350): Latin-1 Supplement 33; Latin Extended-A 3; Spacing Modifier Letters 2; Greek and Coptic 48; Cyrillic 66; General Punctuation 14; Superscripts and Subscripts 1; Currency Symbols 1; Letterlike Symbols 8; Number Forms 20; Arrows 12; Mathematical Operators 35; ещё блоков: 17
