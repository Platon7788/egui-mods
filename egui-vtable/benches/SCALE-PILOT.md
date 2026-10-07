# Table scale pilot (headless)

This standalone program uses the
production table, shared Rig, and one egui Context. The default inventory is
one source at each retention capacity of 22,000 and 100,000 rows.
Multiple sources require an explicit `--tabs` argument; the delivery stress run
uses one source as requested.
Exactly one widget is rendered per frame; every hidden source receives and drains
its own finite queue outside rendering. Hidden states catch up when activated.

The deterministic offer pattern is 16/17/17 items over three virtual 60 Hz ticks:
1,000 offered packets **per tab per virtual second**, without sleeping. Thus the
100-tab case models 100,000 aggregate offers per virtual second. This is an
assumption for the pilot, not confirmation of the user's aggregate/per-tab rate.
It does not demonstrate achieved network throughput, native wake latency, native
frame rate, worker contention, or RSS. CPU samples include sequential production,
queue transfer, source admission/eviction, a single headless UI frame, and output
destruction. Callback counters and ownership accounting add instrumentation cost.

Queues have 1,024 items each, drains have a per-tab limit of 64 and an overall
64 * tab_count transferred-item guard. This overall bound scales with the number
of tabs; it is not a fixed application-wide budget. This inventory does not reach overflow
and does not prove overload fairness or scheduler behavior.
Queue overflow/retry/drop policy and real time-budget fairness are separate
consumer responsibilities. Items, not payload bytes, are bounded by these APIs.

The default inventory has 22 CSV rows (two scenarios × 11 phases).

`active_identity` has 600 samples (10 virtual seconds, 10,000 arrivals per tab).
Cold source/queue seeding is reported separately on stderr, followed by warm-up
frames outside timing. Idle/active filtering and sorting have 60 samples each;
their initial cache preparation is a separate one-sample CSV row. Quantiles are
nearest-rank statistics of the actual individual samples, not repetition means.
The maximum is only the worst observed sample. All-row FIFO oracles, selection
catch-up, and teardown ownership checks run outside timing.

Rows contain sequence/time surrogate, byte size, protocol/direction surrogate,
flags and an optional pointer to an owned payload. Four columns display synthetic
time, RX/TX direction, data preview, and integer size. `row_bytes` is the actual
`size_of::<PacketRow>()`; metadata mode has no payload allocation. It does not
model parsing, packet capture, real timestamps or large data copies. Displaying
payload materializes at most the first 32 bytes as a hex preview.
The filter checks sequence parity; sorting compares byte size and then sequence.
These bounded metadata callbacks do not model full-payload search or a bytewise
payload comparator. The integrating application must budget those separately.

Optional owned-payload runs require explicitly chosen limits:

```
scale-pilot --tabs 1 --capacity 22000 --payload-bytes 1024
scale-pilot --tabs 1 --capacity 1000 --payload-bytes 65536
```

Review available memory before selecting larger payload cases. Payload bytes alone
at 22,000 * 65,536 bytes are 1.343 GiB per tab and 134.277 GiB for 100 tabs. At
100,000 rows they are 6.104 GiB and 610.352 GiB respectively. Row slots, queues,
temporary ingress, allocator overhead and UI caches are additional. The program
never runs a payload inventory implicitly and does not allocate those analytic
maximum cases by default.

Payload contents are initialized, retained length and first/last sentinels are
verified, and safe atomic owner counters check created minus dropped equals
retained rows. After every tab is destroyed, every payload owner must be dropped.
The hidden-callback assertions apply between initial identity binding and activation,
and separately during each measured phase; hidden tabs are deliberately rendered
one at a time outside timing to test catch-up.
This proves tested payload ownership accounting, not absence of unrelated leaks.
No allocator hooks, unsafe code, or native memory measurements are used.

API considerations: hidden ingestion requires `StreamQueue::drain_into` and
`StreamSource::push_batch_from` independent of `show`. Public state accessors may
contain old positional indices until `virtual_table_source_with` or
`filtered_len_source_with` synchronizes the source. The latter also updates the
index, so calling it on hidden sorted tabs can trigger full sorting. This pilot
binds initially through the cheap identity path and leaves hidden state untouched
until activation. Keep rows_version constant for unchanged contextual predicates;
the FIFO certificate describes append/eviction. Do not manually shift indices as
well. An evicted edit draft can be recovered on activation or proactively extracted
with `take_edit_draft`; tab closing must also stop producers and release queue
clones. An external Arc owner can retain packet data beyond FIFO eviction.
