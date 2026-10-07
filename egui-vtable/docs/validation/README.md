# Modernization evidence

`checks.json` records the final production source, test/config SHA-256 inventory,
workspace feature matrix, consumer compatibility and standalone build/oracles.
The compressed `.log.gz` files preserve the actual logs, including ignored tests.
Counts across feature modes overlap; they are not counts of unique tests.

`measurement-index.json` names accepted ordinary, streaming, ingress and memory
runs. Each ordinary and streaming scene has its own paired/reference-reference control and
compiler observer; scenes were run in separate quiet windows. Do not pool their
tails into one benchmark. Metadata retains original execution paths and hashes;
the CSV/analysis files beside it are durable copies with LF line endings.
`SHA256.json` covers the
stored artifacts (excluding itself).

`pre-retention-optimization/` preserves the first accepted source snapshot,
including the tree regression that triggered the bounded-heap and single-pass
fix. Its hashes and results are historical evidence; the top-level inventory
and checks describe the final implementation.

Recalculate a paired summary from its stored stem:

```powershell
python egui-vtable/benches/summarize_results.py --stem egui-vtable/docs/validation/<stem> --format markdown
# Add --ordinary for the ordinary old/current renderer run.
```

See [benchmark instructions](../../benches/README.md) for rebuilding the frozen
baseline and running new measurements. Recorded metadata describes the original
run, not a certificate for a later build. Ratios are paired measurements on one
machine with the stated synthetic payload; noise bounds are a conservative
heuristic, not statistical confidence intervals. Ordinary observations average
frames; streaming percentiles and observed worst frames use individual samples.
No result establishes native latency, attained rows/s, universal FPS or RSS.

Memory CSV measures net live System Layout requested bytes, observed between
frames. It excludes allocator bookkeeping and transient peaks. Ingress queue lag
comes from one synchronous artificial burst, including manually driven earlier
frames and diagnostic output; it does not model real worker contention.

Scale-pilot artifacts cover one retained source with one visible widget.
The multi-tab configurations are not measured in this delivery.
Metadata-only and owned-payload runs are separate. The 16/17/17 offer pattern
models 1,000 items per tab per virtual second; it does not measure attained
network throughput. Percentiles use individual ticks within one scene run;
preparation rows have one sample. FIFO and payload ownership oracles run outside
timing. The count guard scales with tab count and does not establish overload
fairness or a fixed application-wide frame budget. No RSS is measured.

Two unchanged core/rig manifests had CRLF in the executed Windows worktree
and LF in Git. `checks.config_line_endings` records both byte hashes and
their identical parsed TOML values; `executed-config-*.gz` preserves the
executed bytes. Source and test hashes match Git bytes exactly. The original
metadata keeps the executed hashes rather than rewriting measurement history.
