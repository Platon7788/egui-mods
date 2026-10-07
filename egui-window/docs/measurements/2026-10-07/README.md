# egui-window headless CPU and allocation measurements

Baseline: commit `92b6f494521c9402e1acf9516e81425771eabc1b`. The immutable baseline is extracted from an explicit seven-file allowlist, with SHA-256 checked against Git on every setup. Current source and private primitive wrappers are copied into a separate probe crate. The measured lockgraph is stored in `egui-window/benches/window-bench.lock`; setup initializes the standalone lock from it and rejects drift, so the locked command also works in a fresh clone. Both versions use the same exact egui 0.36.2 graph, host, release profile and harness binary for each comparison.

## Reproduce one bounded chunk

Run from the repository root on Windows with Rust 1.99.0:

```powershell
python egui-window/benches/setup_window_bench.py
$env:CARGO_TARGET_DIR="$PWD/target/window-bench"
$env:CARGO_BUILD_JOBS='2'
$env:CARGO_INCREMENTAL='0'
$env:CARGO_PROFILE_RELEASE_DEBUG='0'
$env:CARGO_PROFILE_RELEASE_STRIP='none'
cargo build --manifest-path .git/window-bench/Cargo.toml --release --locked
& ./target/window-bench/release/window-bench.exe --oracle-only
pwsh -NoProfile -File egui-window/benches/run_window_bench.ps1 -Filter n100-shadow0-focus0-hidden0-drag0-plain0-dynamic0 -Label n100-idle -Phase final
pwsh -NoProfile -File egui-window/benches/run_window_bench.ps1 -Filter primitive:n100-plain0-hot-order -Label n100-primitive -Phase final
```

The coordinator runs baseline/baseline first, then baseline/current, and records pre/post CPU samples plus a 250 ms compiler inventory. It rejects a chunk for compiler presence in preflight or while either benchmark process is alive. The original policy also rejected any compiler present in the two-second postflight. Before subsequent chunks, this was narrowed: a compiler whose kernel creation timestamp is strictly after the final benchmark process exit is informational, because it cannot affect completed arms; earlier or unknown creation timestamps still reject. Each newer metadata record states this policy. Canonical, guarded-intermediate, the first final hidden/visible chunks and the guarded/final comparator retain the original stricter postflight policy; later final chunks use the explicitly recorded creation-time rule. `provenance.json` preserves historical helper hashes separately from the hashes of the delivered reproduction helpers. Previously rejected chunks are not retrospectively salvaged. Keep rejected artifacts for diagnosis and repeat only that chunk. Use a new label for each attempt. A quiet preflight does not guarantee a quiet run. Full-monolithic attempts on this host were aborted when other projects started compiling; their partial results are excluded from this report.

`--filter primitive` runs all primitive scenes. `--filter primitive:n100-plain500-hot-order-middle-above` selects exactly one. Whole-scene filters select the matching scene name. Omit the filter to run every scene, or use `--old-old` / `--oracle-only` directly for positive controls / timer-free correctness checks.

## What is measured

Every arm warms 200 frames and runs ten AB/BA repetitions. Whole-frame repetitions time 200 `Rig.run` calls including output destruction; allocation counters run a separate 200-frame pass. Primitive repetitions make 2000 batches of queries over all selected windows, with setup and actual `end_pass` ordering updates outside the timer. Reported primitive values are per query. Input clocks, viewport focus, body content, sizes and options match. New opt-in palette/body-frame behavior is disabled.

The median and p95 are over ten **repetition means**, not individual-frame latency percentiles. For an even repetition count, the harness CPU field `median_ns` selects the upper central observation; the paired-ratio median in the summary instead averages the two central ratios. Reported CPU values follow the harness CSV definition. The `raw` rows contain scene, repetition, old/current CPU ns, old/current allocation calls, and old/current requested bytes. Calls include allocation, zeroed allocation and reallocation; bytes are gross requested bytes. These are not retained heap, RSS or GPU measurements. The narrowly scoped system allocator counter is enabled only for the separate allocation pass.

Headless execution excludes native window management, rendering, tessellation and GPU work. Correctness oracles verify actual focused/unfocused input, nonzero idle repaint delay, real snapped drag movement, registered child sublayer ordering and all 500 plain Areas physically above every window in the mixed-stack cases. A primitive speedup alone does not imply an equivalent whole-widget or native-app improvement.

## Results and limitations

[summary.csv](summary.csv) and [summary.json](summary.json) contain completed scene chunks. Individual raw CSVs and source/binary hashes are included alongside per-chunk metadata. All published CPU-load percentages use **all 16 logical processors** as the denominator. CPU observations are finite samples of the reported top twelve processes, include the observer, and omit processes that exited between samples; they do not prove complete isolation. No unrelated process names or command lines are published.

The pre-optimization canonical-current measurements show overlapping control/comparison CPU distributions, so they establish no CPU improvement. Primitive allocation counters are zero for both versions. Whole-frame allocation call counts match; current gross requested bytes increase by 16 bytes per shown window per frame in the selected idle scenes. This bounded difference is reported without attributing it to a specific source allocation or making a retained-memory claim.

The guarded physical-last **intermediate** candidate reduces the isolated 100-window query median from 1029.65 ns to 69.06 ns (about 14.9×). Its paired repetition ratios are 0.0653–0.0708, compared with 0.9904–1.0452 in the baseline/baseline control. Whole-widget changes are much smaller and affected by control noise; no equivalent native-frame speedup is claimed. The guarded candidate remains intermediate because the benchmark also exposed repeated hidden-window cleanup: 100 hidden windows increase from 10.47 µs to 26.28 µs per forced headless frame (about 2.4×), with unchanged allocation counts/bytes. The corrected final source is measured separately below.

Final corrected-source priority chunks are complete. Visible100 medians are 767.21 → 699.57 µs; paired ratios 0.874–0.993 overlap the control range 0.926–1.052, so this does not establish a robust whole-frame speedup. Hidden100 is 6.99 → 15.49 µs versus the original baseline, with paired ratios 1.388–3.970 outside the control range 0.955–1.084: a residual hidden-frame cost remains. Allocation counts and requested bytes stay 15 / 8246 for this hidden scene. All eleven selected final timing chunks are complete, each with its own baseline/baseline control. Final isolated100-window queries are 1080.78 → 72.67 ns (about 14.9×), with paired ratios 0.0604–0.0784 versus control 0.8841–1.0107 and zero counted allocations. Small n1/n10 whole-frame comparisons and the focused/shadow/drag scenes overlap their control ranges. Mixed500-above whole frames also overlap controls (medians about +2–3%); they establish no uniform whole-widget speedup. The Middle500-above primitive is 915.4 → 836.45 ns, while Foreground500-above is 327.75 → 349.05 ns with a broad paired range: report the latter potential fallback cost rather than claiming every stack benefits. Workspace correctness gates are reported separately by the project maintainer.

## Correct guarded candidate versus corrected final source

The optional cleanup comparator uses the **same unchanged main harness**, with its `old` alias redirected to the correct guarded intermediate snapshot and its `current`/`probe` aliases redirected to corrected final source. Its static `baseline=92b6f49` config header is a historical harness label, **not the old-source identity for this comparator**. Separate comparator metadata identifies both source sets by SHA-256; keep those results separate from the main baseline/final series.

The completed same-build hidden100 comparator measures correct guarded source at 20.35 µs and corrected final source at 15.91 µs. Paired ratios are 0.709–0.864 against control 0.863–1.018; the cleanup reduces this candidate cost, while the baseline/final series above still shows a residual regression. Both arms request 8246 bytes in 15 allocation calls per forced frame.

The intermediate source is not maintained as a second production tree. The compact [guarded source patch](../../../benches/guarded-intermediate.patch) reconstructs it from final source; [hash provenance](../../../benches/guarded-intermediate.json) records the four allowed files and exact before/after hashes. From a checkout matching final-source hashes, run main setup first, then:

```powershell
python egui-window/benches/recreate_guarded_probe.py
```

The helper refuses an existing destination, validates the patch and source hashes, copies only the known Rust files into `.git/window-guarded-reconstructed`, and applies the patch **only there** with Git `--no-index`. It normalizes LF in that isolated copy and verifies all guarded hashes before adding the private benchmark wrappers. Git's process-local `core.autocrlf=false` / `core.eol=lf` settings prevent hash-changing CRLF conversion; no repository or global configuration changes. The validated path allowlist is required because Git's `--unsafe-paths` is used for this ignored `.git` child. Never apply this patch to production source.

The standalone comparator manifest should reuse the main manifest/profile/lockgraph with package `window-bench-guard-vs-final`, redirect `old` to package `egui-window-guarded-snapshot` in the reconstructed directory, and retain final `current`/`probe` paths. Replace the two corresponding path-package names in the standalone lockgraph before a locked build. Measure only the exact hidden100 scene, with baseline/baseline positive control and ten 200-frame repetitions, and publish explicitly as guarded-intermediate → corrected-final, never as original baseline → final.

The historical canonical phase is also reproducible from the reconstructed guard source: [guard → canonical patch](../../../benches/guarded-to-canonical.patch) removes only the physical-last fast path and its empty-registry unit test from `snap.rs`. [SHA provenance](../../../benches/guarded-to-canonical.json) identifies the exact measured canonical bytes. Apply only in a separate ignored snapshot after validating the single `snap.rs` path, with process-local LF settings as above; never apply to production source. Verify the resulting SHA-256 before compiling. All other canonical and guarded source hashes match.
