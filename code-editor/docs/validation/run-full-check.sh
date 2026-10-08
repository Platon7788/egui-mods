#!/usr/bin/env bash
set -euo pipefail
# PDB обязателен для тестов имён функций и source lines профайлера.
cargo() { command cargo --config 'profile.test.package.egui-prof.debug=2' "$@"; }
export -f cargo
bash scripts/check.sh