# Joint vtable / vtree audit probes

These tests assert intended correctness and deliberately fail on the audited
baseline `57b927f00ce1d02edc5b16f6dc6675849aa0afcd`. They are a separate
workspace, outside the production test gate, and use `egui-test-rig`.

From the repository root in PowerShell:

```powershell
$env:CARGO_TARGET_DIR = Join-Path (Get-Location) 'target'
cargo test --manifest-path egui-vtable/docs/audit-probes/Cargo.toml --locked
```

The local lockfile fixes the minimal dependency graph of this probe package.
The root Cargo.lock is unchanged. Results and interpretation are in
[the joint audit](../AUDIT-2026-10-07.md); do not treat the expected nonzero
exit code as a broken production gate. After implementation, transfer suitable
oracles into the widget integration tests and verify their Red–Green cycle.
