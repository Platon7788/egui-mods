#!/usr/bin/env bash
# Полная проверка workspace перед коммитом. Любой сбой — ненулевой код выхода.
#
#   bash scripts/check.sh          # всё
#   bash scripts/check.sh --quick  # fmt + clippy + тесты (без doc и матрицы фич)
#   CHECK_EXCLUDE="egui-prof" bash scripts/check.sh  # временно исключить крейты в работе
#   CHECK_TARGET_LIMIT_GB=40 bash scripts/check.sh   # target больше лимита — clean перед гейтом
set -euo pipefail
cd "$(dirname "$0")/.."

quick=false
[[ "${1:-}" == "--quick" ]] && quick=true

ws=(--workspace)
for c in ${CHECK_EXCLUDE:-}; do ws+=(--exclude "$c"); done

step() { printf '\n\033[1;36m==> %s\033[0m\n' "$*"; }

# Проверки графа ниже — `rg -q` в условиях `if`. Без rg в PATH команда «не
# найдена» (код 127) молча делает условие ложным, и проверка проходит, ничего
# не проверив (так было в Git Bash без rg). Нет rg — та же форма через grep -E.
if ! command -v rg >/dev/null; then
    rg() {
        if [[ "${1:-}" != -q ]]; then
            echo "check.sh: замена rg понимает только 'rg -q ШАБЛОН [ПУТЬ...]'" >&2
            exit 2
        fi
        shift
        local pattern=$1
        shift
        if (($#)); then grep -rqE -- "$pattern" "$@"; else grep -qE -- "$pattern"; fi
    }
fi

# Диск общий с другими проектами: target не должен расти без предела.
# Инкрементальные кэши гейту не нужны (у каждой конфигурации фич свои копии),
# а устаревшие артефакты cargo сам не удаляет: при превышении лимита — clean.
export CARGO_INCREMENTAL=0

# prof-shm → xshm 2.0 собирает общее C-ядро xipc 3.x: нужен ровно один из
# XIPC_SOURCE_DIR / XIPC_SDK_PREFIX. Не задано — соседний checkout xhook.
if [[ -z "${XIPC_SOURCE_DIR:-}" && -z "${XIPC_SDK_PREFIX:-}" ]]; then
    xipc_src="$(cd .. && pwd)/../VsProjects/xhook/ipc"
    if [[ -f "$xipc_src/CMakeLists.txt" ]]; then
        export XIPC_SOURCE_DIR="$xipc_src"
    else
        echo "нет C-ядра xipc: задайте XIPC_SOURCE_DIR или XIPC_SDK_PREFIX (prof-shm, xshm README)" >&2
        exit 1
    fi
fi

target_mb() { if [[ -d target ]]; then du -sm target | cut -f1; else echo 0; fi; }
limit_gb=${CHECK_TARGET_LIMIT_GB:-40}
size_mb=$(target_mb)
if (( size_mb > limit_gb * 1024 )); then
    step "target ${size_mb} МБ больше ${limit_gb} ГБ — cargo clean"
    # Запущенный exe держит файл в target (Windows): не валим гейт, сообщаем.
    cargo clean || echo "cargo clean не удался (файл занят?) — продолжаю" >&2
fi
trap 'echo "target: $(target_mb) МБ"' EXIT

step "rustfmt"
if [[ -z "${CHECK_EXCLUDE:-}" ]]; then
    cargo fmt --all --check
else
    fmt_pkgs=()
    for p in $(cargo metadata --no-deps --format-version 1 |
        python -c "import json,sys; print(' '.join(p['name'] for p in json.load(sys.stdin)['packages']))"); do
        [[ " $CHECK_EXCLUDE " == *" $p "* ]] || fmt_pkgs+=(-p "$p")
    done
    cargo fmt "${fmt_pkgs[@]}" --check
fi

step "egui-radial и egui-nav независимы (ни прямо, ни через фичи и dev)"
# Граф со всеми фичами и всеми видами рёбер; плюс объявление зависимости в
# Cargo.toml и путь в исходниках (комментарии с «egui-nav» не мешают).
# Вывод `cargo tree` — сначала в переменную: в конвейере `rg -q` выходит на
# первом совпадении, `cargo tree` получает SIGPIPE, и с `pipefail` условие
# ложно — зависимость не ловилась бы. Сбой самого `cargo tree` (set -e) —
# сбой гейта.
tree_radial=$(cargo tree -p egui-radial --all-features -e normal,build,dev)
tree_nav=$(cargo tree -p egui-nav --all-features -e normal,build,dev)
if rg -q 'egui-nav' <<<"$tree_radial"; then
    echo "egui-radial зависит от egui-nav" >&2
    exit 1
fi
if rg -q 'egui-radial' <<<"$tree_nav"; then
    echo "egui-nav зависит от egui-radial" >&2
    exit 1
fi
if rg -q '^\s*egui-nav\s*=' egui-radial/Cargo.toml || rg -q 'egui_nav::' egui-radial/src \
    || rg -q '^\s*egui-radial\s*=' egui-nav/Cargo.toml || rg -q 'egui_radial::' egui-nav/src; then
    echo "egui-radial и egui-nav ссылаются друг на друга" >&2
    exit 1
fi

step "clippy (все фичи)"
cargo clippy "${ws[@]}" --all-targets --all-features -- -D warnings

step "clippy (фичи по умолчанию)"
cargo clippy "${ws[@]}" --all-targets -- -D warnings

step "clippy (без фич по умолчанию)"
cargo clippy "${ws[@]}" --all-targets --no-default-features -- -D warnings

step "тесты (все фичи)"
cargo test "${ws[@]}" --all-features

$quick && { step "OK (quick)"; exit 0; }

step "тесты (фичи по умолчанию)"
cargo test "${ws[@]}"

step "тесты (без фич по умолчанию)"
cargo test "${ws[@]}" --no-default-features

step "rustdoc без предупреждений"
RUSTDOCFLAGS="-D warnings" cargo doc "${ws[@]}" --no-deps --all-features

step "egui-theme-kit: каждая фича отдельно"
cargo check -p egui-theme-kit --no-default-features
for f in packs night-rider dark-outlet slate-rider day-rider canvas hex listing graph vtable tabs window modal toast nav radial prof dock code-editor icons overlay widgets; do
    echo "  -- $f"
    cargo check -p egui-theme-kit --no-default-features --features "$f"
done

step "egui-fonts: матрица фич (без фич, все, каждая отдельно)"
# Ни одного байта шрифта без фич; каждая фича собирается и проходит clippy сама
# по себе. Список фич — из секции [features] Cargo.toml крейта (новая фича
# попадает в матрицу сама); разбор awk, без python/tomllib. Пустой или
# неполный список — сбой гейта, а не молча пропущенная матрица.
cargo clippy -p egui-fonts --all-targets -- -D warnings
cargo clippy -p egui-fonts --all-targets --all-features -- -D warnings
mapfile -t fonts_features < <(awk '
    { sub(/\r$/, "") }
    /^\[features\]/ { in_features = 1; next }
    /^\[/ { in_features = 0 }
    in_features && /^[a-z0-9_-]+[[:space:]]*=/ { sub(/[[:space:]]*=.*/, ""); if ($0 != "default") print }
' egui-fonts/Cargo.toml)
if [[ " ${fonts_features[*]} " != *" ui-inter "* || " ${fonts_features[*]} " != *" demo "* ]]; then
    echo "egui-fonts: список фич из Cargo.toml не разобран (${#fonts_features[@]}: ${fonts_features[*]})" >&2
    exit 1
fi
for f in "${fonts_features[@]}"; do
    echo "  -- $f"
    cargo clippy -p egui-fonts --all-targets --features "$f" -- -D warnings
done
cargo test -p egui-fonts
cargo test -p egui-fonts --all-features
RUSTDOCFLAGS="-D warnings" cargo doc -p egui-fonts --no-deps
RUSTDOCFLAGS="-D warnings" cargo doc -p egui-fonts --no-deps --all-features
# egui-fonts объявляет skrifa сам (cmap файлов) той же версии, что у epaint:
# после обновления egui второй skrifa/read-fonts в графе потребителя сломал бы
# его cargo deny (multiple-versions = "deny"). Вывод — в переменную (SIGPIPE).
tree_fonts=$(cargo tree -d -e normal -p egui-fonts --all-features)
if rg -q '^(skrifa|read-fonts) ' <<<"$tree_fonts"; then
    echo "egui-fonts: второй skrifa/read-fonts в графе — выровнять версию с epaint" >&2
    exit 1
fi
# Фича `bidi` (слой UAX #9) — единственная причина `unicode-bidi` в графе: без неё
# ни зависимости, ни кода; с ней — одна копия. Тесты слоя идут в `--all-features` выше,
# сквозные тесты по глифам `Galley` (строка `visual` и слой `layout`, включая `TextEdit` через
# egui-test-rig) — при четырёх фичах ниже.
tree_bidi_off=$(cargo tree -e normal -p egui-fonts)
if rg -q 'unicode-bidi' <<<"$tree_bidi_off"; then
    echo "egui-fonts без фичи bidi подключает unicode-bidi" >&2
    exit 1
fi
cargo test -p egui-fonts --features bidi,ui-inter,script-hebrew,script-arabic --test fonts bidi_

step "egui-host: фича fonts (egui-fonts) и нулевое влияние без неё"
cargo clippy -p egui-host --all-targets --features fonts,testing -- -D warnings
cargo test -p egui-host --features fonts,testing --lib --test driver
# Вывод `cargo tree` — в переменную (см. выше про SIGPIPE и pipefail).
tree_host=$(cargo tree -p egui-host --edges normal)
if rg -q 'egui-fonts' <<<"$tree_host"; then
    echo "egui-host без фичи fonts подключает egui-fonts" >&2
    exit 1
fi

step "egui-host: отдельная фича системных шрифтов"
cargo check -p egui-host --no-default-features --features system-fonts
cargo test -p egui-host --no-default-features --features system-fonts --lib
cargo test -p egui-host --no-default-features --doc
cargo test -p egui-theme-kit --no-default-features --test t04_splitter
tree_host=$(cargo tree -p egui-host --no-default-features --edges normal)
if rg -q 'egui_system_font_provider|fontique' <<<"$tree_host"; then
    echo "egui-host без system-fonts подключает поиск системных шрифтов" >&2
    exit 1
fi
# Провайдер системных шрифтов не должен приносить второй skrifa/read-fonts
# рядом с epaint: у потребителей (VectRE) cargo deny с multiple-versions = "deny".
for feats in system-fonts tray,system-fonts; do
    tree_dups=$(cargo tree -d -e normal -p egui-host --no-default-features --features "$feats")
    if rg -q '^(skrifa|read-fonts) ' <<<"$tree_dups"; then
        echo "egui-host ($feats): второй skrifa/read-fonts в графе" >&2
        exit 1
    fi
done

step "egui-window с egui/persistence (фичи egui объединяются по дереву)"
cargo check -p egui-window --features egui/persistence
cargo check -p egui-window --features serde,egui/persistence

if [[ -f deny.toml ]] && command -v cargo-deny >/dev/null; then
    step "cargo deny"
    cargo deny check
fi

step "OK"
