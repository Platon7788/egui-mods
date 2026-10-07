# Paired table/tree resource measurements

The same release binary compares immutable git baseline `57b927f` and the
current widgets. Both use exact egui `0.36.2`, the same core and shared rig.
The setup verifies every baseline source file on each invocation. Keep the
baseline commit available in shallow clones.

Current read-only widgets reuse their parent Ui for header/body and restore
the narrowed clip even during unwinding. AccessKit retains separate containers;
editable configurations retain an isolated body Ui because an editor may open
during the same draw loop. Skipped children still consume their auto-ID slot,
so changing these branches preserves subsequent host widgets' identities.
This removes two UiStack blocks from the measured
idle path. Allocation parity does not establish CPU parity or zero allocations.

From the workspace root after correctness gates and other Cargo jobs finish:

```powershell
python egui-vtable/benches/setup_quality_bench.py
cargo build --release --locked --offline --manifest-path .git/vtable-vtree-bench/Cargo.toml --target-dir target/quality-bench
pwsh -File egui-vtable/benches/run_quality_bench.ps1 -Label final
# Shorter independently controlled interval for one declared scene:
pwsh -File egui-vtable/benches/run_quality_bench.ps1 -Label one -Scene unfocused-table-short
```

The measured lockgraph is `quality-bench.lock`. CPU timing and allocation
counters run separately. Scenes are 100,000 rows/nodes, two columns, short
Unicode text, long truncated Unicode text, and filtered descending sort.
Both focused and unfocused idle widgets are measured. Each arm warms for 10 frames, then alternates AB/BA for 12 repetitions of
1000 CPU frames and 50 allocator frames. A baseline/baseline run uses the
same observer to estimate noise. Repetition averages are not per-frame p95.
Each selected scene retains its own baseline/baseline control and all 12
repetitions. The summarizer checks the declared subset against the binary's
12-scene inventory and both CSV files. A combined report must verify all 12
distinct scenes share source/executable hashes and sample budgets; it must not
pool repetition means into per-frame tail percentiles.

CPU includes `Rig.frame` and output destruction. It excludes source/context
construction, first rebuild, tessellation, GPU and native event handling.
Allocator counters include `alloc`, `alloc_zeroed` and `realloc`; bytes measure
gross requested allocation traffic rather than retained memory or RSS.
The narrowly scoped unsafe allocator delegates unchanged contracts to System
and exists only in this standalone instrumentation, never the widgets.

The runner records observed competing compiler processes and rejects a run
if one is present. Its finite sampling and process CPU metadata cannot prove
absence of every short external workload. Differences inside the control
noise are treated as ties. Results do not justify universal FPS claims or
claim the cost of application callbacks, native DPI/IME or real renderer work.

## Streaming end-to-end candidate

The separate `stream-bench` binary compares **two current renderers**:
`StreamSource`/`virtual_table_source` versus a correct materialized slice.
The reference owns the same core `RingBuffer`, drains the same reusable ingress
Vec, clones the retained rows into a fresh Vec each tick, explicitly remaps
selection after prefix eviction, and increments `rows_version`. It also
preserves viewport intent: an unfiltered/unsorted view subtracts the evicted
prefix from the logical scroll position; a filtered/sorted view captures the
old top object's source index and fractional row offset, rebuilds the new
view, and restores the surviving object at its new display position with the
same fraction. If that object is evicted or absent from the new view, a sorted
view preserves the numeric display scroll; a filter-only view starts at the
new visible prefix with the fractional offset retained.
The reference's rebuild and lookup are included in its measured frame. This reference
is a correctness/complexity baseline, not a claim that every existing consumer
uses this deliberately expensive adapter. The historical old widget is not an
arm of this experiment. Setup copies the streaming harness into the standalone
directory without changing the immutable git source baseline.

```powershell
python egui-vtable/benches/setup_quality_bench.py
cargo build --release --locked --offline --manifest-path .git/vtable-vtree-bench/Cargo.toml --target-dir target/quality-bench --bin stream-bench
pwsh -File egui-vtable/benches/run_stream_bench.ps1 -Label stream-final
# Standalone correctness-only run of all 19 scenes (no timing/allocator samples):
& target/quality-bench/release/stream-bench.exe --oracle-only
# Optional exact scene selection; unknown names fail before measurement:
pwsh -File egui-vtable/benches/run_stream_bench.ps1 -Label stream-small -Scenes c100000-b1667-focused-short
```

The standalone lock must include the root package's direct `egui-mods-core`
dependency before a locked build; updating the published lock is a coordinator
step after dependency verification. Setup does not silently update a lock.

There are 19 declared scenes. Twelve combine capacities 100,000/1,000,000,
batch sizes 1,667/8,333/16,667, and actual focused/unfocused raw input. Six more
use capacity 100,000, batch 1,667, both focus states, and respectively an even-key
filter, descending sort (full fallback), or long truncated Unicode text. The
last uses capacity 100,000, batch 8,333, focused, initially all rows selected.
Other scenes start with two selected stable keys. No edit, clipboard, external
mask, tree-retention, application producer mutex, GPU or native platform work is
measured here. Tree-retention batch correctness has separate tests; this binary
does not establish its throughput.

Batch names describe offered work at a *hypothetical* 60 ticks/s (approximately
100k/500k/1m offered rows/s). The harness does not run a real-time producer or
measure attained rows/s. Rows share an immutable Arc text payload: the short
Unicode phrase, or a 100-times-repeated phrase in the long scene. Ingress row
construction and Arc traffic are included; per-row unique text production is
outside this synthetic model.

Each scene first compares full retained identity/content, selected keys, and
actual visible text geometry and scroll against the slice reference over
all 20 updates of a measured arm. A separate fractional-scroll fixture
checks deletion of the top object for identity, filter and sort policies.
Each AB/BA pair starts from the same full initial window, with construction,
initial index/font/focus warm-up and full oracles outside the timer. The timed
pipeline includes ingress generation, bounded `StreamQueue::send`,
coalesced repaint and `drain_into` into a reused Vec, `push_batch_from` or ring drain,
eviction/remap/materialization, state/index/widget work, `Rig.frame`, and frame
output destruction. It includes an O(1) shown-count assertion.

The current ordinary rendering path reuses the body Ui with a temporary
per-row clip and explicit interaction/editor IDs instead of allocating a
child Ui for every row. When AccessKit is active, row children and their
accessibility hierarchy are retained. Cell controls still keep their own
explicit IDs and clipped input. This is an implementation change whose
resource effect must be established by a fresh paired/control run. In
particular, any benefit for long truncated text remains unmeasured until
those new artifacts are validated; earlier runs do not establish it.

Eight repetitions collect 16 **individual** CPU frames and four separate
allocator frames per arm. Each arm receives identical updates; allocation
frames continue the same stream after CPU frames. The control repeats the
materialized reference in both arms. CSV summaries use nearest-rank p50/p95/p99
over 128 individual CPU observations per arm, not percentiles of repetition
averages. Raw repetitions remain available for paired analysis and noise
comparison. Near-control differences do not establish a speedup.

When unrelated compilation leaves only short quiet windows, a scene may be
measured independently with `-Scenes`. Each accepted scene must retain its
own reference/reference control, source/binary hashes and compiler inventory.
Combine verdicts by scene; do not pool different scenes into one latency tail
or claim they ran as a single uninterrupted stage.

The runner validates exact scene/rep/arm/order/kind/frame coverage and finite
positive CPU samples, freezes source/copied-harness/lock/binary hashes, and
rejects observed cargo/rustc/rustdoc/clippy activity before or during stages.
The same 250ms observer runs for control and paired stages. Sampled process
working set includes construction/oracles and is Windows working set, **not
retained heap**. Allocation bytes are gross requested traffic, including
realloc's full requested size. Whole-stage competing-process CPU uses elapsed
stage time times logical processor count as its denominator; it is context,
not a per-frame CPU utilization measurement. Finite sampling cannot exclude
every short-lived external workload. No results are claimed until the runner
produces valid artifacts after correctness gates.

### Whole-frame tree retention

`tree-stream-bench` is a separate current/current comparison using the same
observer, CSV schema and AB/BA/control protocol:

```powershell
python egui-vtable/benches/setup_quality_bench.py
cargo build --release --locked --offline --manifest-path .git/vtable-vtree-bench/Cargo.toml --target-dir target/quality-bench --bin tree-stream-bench
pwsh -File egui-vtable/benches/run_stream_bench.ps1 -Domain tree -Label tree-stream-final
```

Four scenes combine 10,000/100,000 retained roots with one/three nodes per
root, admitting 100 whole root subtrees per synthetic tick. All roots with
children are expanded; node capacity is root count times group size. Both
arms start with roots sorted in reverse data order while FIFO arrival order
remains unchanged. This catches accidental eviction by current UI order.
Both use the current arena/widget, a focused shared rig and one Unicode
column. One retained stable root is selected.

The candidate builds one `TreeSubtree` batch, calls `admit_roots`, applies its
qualified retention report to `TreeState`, then renders. The reference keeps
creation-order root IDs in a VecDeque, removes the oldest 100 whole subtrees
one by one, explicitly remaps state to still-live IDs, adds the same groups,
then renders. The reverse initial order places the oldest root at the vector
tail, favoring the reference's individual removal. Results therefore expose
the candidate's preflight/state-sync overhead rather than establishing a win
for batching in every root order. The candidate uses a deficit-bounded heap,
hashed victim membership and one cached-row synchronization pass; it still
scans the retained roots and rows. Incoming group generation, staging conversion, subtree destruction,
admission/removal, state updates, flattened-view rebuild, rendering and output
destruction are in the timed pipeline. Seed, root sorting, warm-up and full
oracles are excluded. This is **not** a retention-only microbenchmark.

Before timing, full live root/data/child-parent membership, creation-FIFO
victims and selection are checked against the reference. Visible text,
position, clip, color, galley geometry/elision and scroll are compared
through all 20 updates of the measured arm.
Each measured arm repeats full membership/selection checks outside its CPU
and allocator intervals. Four scenes give 1,280 CSV rows per stage. The same
eight repetitions and 16 CPU/four allocator frames apply. Rendering/view
rebuild may dominate retention, so a tie or slowdown must be reported as such.
These small wide-subtree scenes establish nothing about deep-tree throughput,
arbitrary protected-root policies, user destructors or application callbacks.

`vtable-vtree-bench --layout` records target-specific `size_of` for the fixture
row, public arena node and widget state (baseline/current). These are struct
layouts, not total retained heap: Vec capacities, strings, caches, allocator
bookkeeping and transient staging need separate accounting.

The standalone manifest also has `row-metadata-tests`. Run
`cargo test --release --offline --locked --manifest-path .git/vtable-vtree-bench/Cargo.toml --target-dir target/quality-bench --test row-metadata-tests`
to exercise the release metadata fast path with the same three Rig oracles
used by the widget's unit tests: click, new focus and value change, plus idle.

### Finite ingress burst and draft recovery

After the same standalone locked release build, run
`pwsh -File egui-vtable/benches/run_ingress_probe.ps1`.
The separate `ingress-probe` executable checks 64/1024-item bursts with
16/128-item drain budgets, focused and unfocused Rig frames, bounded queue
occupancy, exact FIFO delivery, coalesced wake without input, and ownership
returned by `Full`. An edited seed row is evicted by the final batch; its
draft must be recoverable exactly once. Cold, steady editing and full drain
frame timings are reported alongside send-to-drain p50/p95/p99 lag.
This is one synchronous artificial burst per scene, including earlier manual
frames and diagnostic output in lag. It measures neither native event-loop
latency nor worker contention, attained throughput or a paired speedup.
The runner rejects observed compilation and source/binary drift.

### Quiescent live requested bytes

Both streaming binaries also accept `--memory` (with optional `--scene=...`
and `--control`) in a **dedicated process**, separately from the CPU/traffic
runner. After setup/build above, for example:

```powershell
& target/quality-bench/release/stream-bench.exe --memory --scene=c100000-b1667-focused-short
& target/quality-bench/release/tree-stream-bench.exe --memory --scene=tree-r10000-g3-b100
```

The separate CSV schema is
`scene,arm,seed_live_bytes,steady_live_bytes,observed_frame_peak_bytes,after_drop_delta`.
The requested-byte ledger starts before any fixture/context construction.
Each arm is constructed and warmed alone, then advances 20 whole frames;
frame outputs are destroyed before each live observation. Seed and steady
values subtract the pre-fixture live baseline. The peak is the maximum of
seed and those 20 quiescent observations, **not** transient allocation peaks.
The final column subtracts the same baseline after fixture destruction;
zero shows no net additional live requested bytes above that baseline after
Drop. It does not prove object-level release or exclude offsetting global-cache
changes. Nonzero values must be reported and investigated as retained process/cache blocks,
not silently subtracted from the result.

The first baseline fixture can retain 24 requested bytes after Drop on Win64.
Source inspection explains this as `ahash 0.8.12`'s process-wide
`RAND_SOURCE: OnceBox<Box<dyn RandomSource>>`: initialization retains an
8-byte `DefaultRandomSource` and a 16-byte outer box holding its fat pointer.
`Context::default` reaches it through epaint's `TextureManager` default hash
map. The standalone lock graph uses `ahash` with `std/no-rng`; its runtime
seed dependency is absent. This attribution is based on source and the
first-fixture pattern, not an allocation stack trace. Keep the observed
24-byte CSV delta visible; do not subtract it or claim object-level leak freedom.

Arguments and scene storage created before ledger activation remain alive
until it is disabled; stdout is warmed before fixture baselines. No pre-ledger
fixture is constructed or destroyed during this mode. Allocation/reallocation
failure leaves the live ledger unchanged; deallocation subtracts the original
Layout size. Live-counter updates are disabled in the CPU/traffic modes; an atomic
mode guard remains in allocator callbacks, equally in paired and control
measurements. Thus old binaries and these binaries do not have identical
observer cost. These are requested live block bytes, excluding
allocator metadata, fragmentation, RSS and GPU storage. The table's immutable
Arc text payload is shared within each arm: unique per-row text is outside
this synthetic domain. Do not combine this CSV with CPU/traffic sample rows.

Run the validated dedicated memory process after the same source build:

```powershell
pwsh -File egui-vtable/benches/run_memory_bench.ps1 -Domain table
pwsh -File egui-vtable/benches/run_memory_bench.ps1 -Domain tree
```

The runner checks full scene/arm inventory, source/executable stability and
compiler absence. Raw net after-Drop deltas remain visible, including caches.

## Multiple packet tabs

The fifth standalone executable, `scale-pilot`, checks one source at
22,000/100,000 retained rows by default. Multiple sources require explicit CLI
selection; the delivery stress run uses one source as requested. See
[its workload and limits](SCALE-PILOT.md). Run the default metadata inventory or
explicitly choose payload sizes; those runs are separate from paired old/current
widget measurements and do not establish attained network throughput.

```powershell
target/quality-bench/release/scale-pilot.exe
target/quality-bench/release/scale-pilot.exe --tabs 1 --capacity 22000 --payload-bytes 1024
pwsh -File egui-vtable/benches/run_scale_pilot.ps1 -Label scale-compact
pwsh -File egui-vtable/benches/run_scale_pilot.ps1 -Label scale-payload -TabCount 1 -Capacity 22000 -PayloadBytes 1024
```
