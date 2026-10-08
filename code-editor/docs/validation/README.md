# Validation artifacts, 2026-10-08

`performance-debug.log` and `performance-debug.csv` record the final paired
AB/BA headless pilot against plain egui TextEdit. Run it with:

```bash
cargo test -p code-editor --test performance -- --ignored --nocapture
```

The measurements use the unoptimized test profile, debug assertions enabled,
`CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0`,
`CARGO_INCREMENTAL=0` and `CARGO_BUILD_JOBS=4` on Windows. These settings reduce
build artifacts without removing debug checks. Toolchain: rustc 1.99.0
(`b940084d7`, x86_64-pc-windows-msvc); CPU: Intel Core i7-11700.
Other project builds may have
been active. The results are not release-performance, GPU, RSS or IME guarantees.

The full workspace gate is run by `run-full-check.sh`, which delegates to
`bash scripts/check.sh`. It adds only
`--config 'profile.test.package.egui-prof.debug=2'` to Cargo calls: profiler
symbol/source tests need a PDB even when other build artifacts use `debug=0`.
The repository's normal profiles are unchanged. Without that override, the
reduced-debug gate correctly failed 8 existing symbol tests; restoring their
debug data passed all 10 (`symbols-profile-check.log`). No assertions or checks
were disabled. To reproduce this space-saving gate from bash:

```bash
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0 \
CARGO_BUILD_JOBS=4 bash code-editor/docs/validation/run-full-check.sh
```

Native PNGs in `../assets/` cover dark/light themes, wrapped logical lines,
Russian find/replace labels, read-only mode, an empty document and navigation
in a 1,000-line document. Screenshot mode is confined to the demo.

Architecture, remaining costs and interpretation of the pilot:
[IMPLEMENTATION.md](../IMPLEMENTATION.md).

The final complete gate passed with exit 0: all features 2,357 passed / 34
ignored; default 2,264 / 33; no-default 2,258 / 33; zero failures. Formatting,
three strict Clippy runs, strict rustdoc, the theme feature matrix and window
persistence checks passed. Full output: `full-check.zip` contains `full-check.log`; machine-readable
totals: `full-check-summary.json`. The editor contributes 258 unit tests,
18 headless UI tests, one deterministic lexer stress test and one doctest.
The paired performance pilot is intentionally ignored in the ordinary gate
and was run separately. All seven native captures were inspected;
`native-captures.log` records their exit codes and file sizes.
