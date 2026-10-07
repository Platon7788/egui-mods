# Audit probes (2026-10-07)

Diagnostic scenarios for the [audit](../AUDIT-2026-10-07.md), kept outside
the workspace gate. They assert proposed invariants against the original
implementation. **Expected result at the audited HEAD: 1 pass, 14 failures.**
Several failures share a cause; the same-frame geometry assertion is a proposed
improvement beyond the current documented drawn-rectangle contract.

After modernization these sources are **historical diagnostic material**.
Their expected failures and some proposed expectations no longer describe
the current API: completion is separate from active `resized`, narrow headers
use an overflow menu, and cancellation has explicit metadata. Acceptance now
lives in `egui-window/tests/{modernization,contracts}.rs` and
`egui-dock-lite/tests/window_contract.rs`, exercised by `scripts/check.sh`.
Do not use this standalone crate as the current acceptance gate.

The original command, run against the audited source and original dependency
graph in a separate build directory, was:

```powershell
$env:CARGO_TARGET_DIR = "$PWD/target/window-audit-probes"
cargo test --locked --manifest-path egui-window/docs/audit-probes/Cargo.toml -- --nocapture
```

The shared `egui-test-rig` clears texture deltas before assertions. There is
no custom input loop. The ordinary resize/idle test is a positive control.
Original execution logs are local `.git/window-audit-probes-final.log`; the
source is retained here so the scenarios survive repository clones.

These are not native DPI, IME, capture, accessibility or performance tests.
The relevant scenarios have been moved into the regular regression suites,
with expectations matched to the final documented contract.
