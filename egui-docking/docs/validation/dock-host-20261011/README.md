# DOCK-1 / HOST-1 validation — 2026-10-11

Windows, Rust 1.99.0, egui 0.36.2, 16 logical processors; hardware DX12 adapter
NVIDIA GeForce RTX 3060; forced WARP adapter Microsoft Basic Render Driver.
The three dependent repositories are on master; useful-lib and xshm are clean.
The exact source snapshot is recorded in [source-hashes.json](source-hashes.json).
No tests, native timeouts or debug assertions were weakened.

## Gates

<!-- gate-summary -->
The final full `bash scripts/check.sh` completed with exit code **0**.
Fmt, strict Clippy in three feature modes, strict rustdoc, the theme-kit feature
matrix, isolated `system-fonts` and `egui-window` persistence checks passed.
Workspace test totals: all features **2574 passed / 35 ignored**, defaults
**2474 passed / 34 ignored**, no defaults **2468 passed / 34 ignored**; zero
failures. Ignored native tests are exercised separately where noted below.
Raw final output: [completion-gate.log](completion-gate.log).
<!-- /gate-summary -->

Additional targeted checks: standalone splitter **12 passed**, theme-kit
`--no-default-features --test t04_splitter` **1 passed**, host
`--no-default-features --features system-fonts --lib` **251 passed / 1 ignored**.
The host feature contract was red before the change: `cargo check -p egui-host
--no-default-features --features system-fonts` exited 1 because the feature did
not exist. It is green after feature extraction. Dependency checks show that
host's direct `skrifa 0.48.0` dependency exists only with `system-fonts`.
Other `skrifa` versions used by epaint are unrelated to the fallback loader.

The added fast-release test first failed (200 px instead of 300 px): a press
must be remembered before egui's drag threshold because first movement and
release may arrive together. It passes after preserving proven Primary press
ownership. An entirely unowned press/release batch is ignored, retaining egui's
overlay and input ownership rules.

The initial baseline failed the cold native `drop_unrun` timeout with 10.8148 s
under concurrent builds. The isolated all-feature rerun passed in 1.49 s.
The initial gate was superseded after the fast-release fix. A demo-only compile
error from using the removed `Context::style()` API was corrected to `style_of`.
Only the final gate below counts as completion evidence.

## Native visual checks

Both demos were built with `cargo build -p egui-docking --release --example
fixed_splitter`, then exited successfully with `--seconds`.

- [dark.png](dark.png), [light.png](light.png): real eframe/GL framebuffer
  captures from the final release binary (`--capture frame.ppm`, lossless PNG
  conversion). Both images were opened and inspected.
- [native-window.png](native-window.png): a real OS window capture using
  PrintWindow (`capture-window.ps1`), also opened and inspected.
- The light snapshot initially exposed an unpainted root background, corrected
  before the final build/captures. The three content rectangles are clipped,
  the fixed pixel sizes match their two divider lines, and no tab bars appear.

Reproduce: `cargo run -p egui-docking --release --example fixed_splitter --
--seconds 10 --capture frame.ppm` (add `--light` for light mode).
`capture-window.ps1 -ProcessId <pid> -OutputPath <absolute.png>` captures the OS
window. These scripts are QA tools; the widget requests no timer or repaint in
idle. The demo's one-shot exit/capture requests are explicitly diagnostic.

## Native host probes

Build: `cargo build -p egui-host --release --features system-fonts --example demo`.
Run [probe-host.ps1](probe-host.ps1) with `-Scenario idle|data`, optional `-Warp`,
`-Minimized` or `-Background`. It waits for the DEMO readiness line, then samples
process CPU over four seconds after three seconds of warm-up. Background mode
opens the fixed layout demo to transfer focus. Hidden mode minimizes at t=2 s
and restores at t=8 s. Every host run lasts ten seconds and exits 0.

[CSV](native-cpu.csv) reports process CPU as a percentage of **all 16 logical
processors**, calculated as `100 * CPU_seconds / elapsed_seconds / processors`.
The latest measurement per scenario is retained; raw corresponding stdout and
stderr files are adjacent. These are short diagnostic samples on a busy
interactive desktop, not isolated production benchmarks or causal comparisons.
Native input events occurred in active and second DX12 idle runs; no strict
no-mouse claim is inferred from those runs. The shared Rig/Host Harness tests
verify data-driven wakes without any input.

| Scenario | CPU, all cores | Native result |
| --- | ---: | --- |
| DX12 idle, focused | 0.0244% | 4 presents; input/focus UI passes skipped GPU present; timer_wakes=0 |
| WARP idle, focused | 0% measured | 4 startup presents, cause_input=0, timer_wakes=0 |
| DX12 data, focused | 0.7801% | ~1000 publications/s, 877 wake-caused frames, timer_wakes=0 |
| DX12 data, background | 0.6326% | final Presence=Background, 809 wake-caused frames, timer_wakes=0 |
| DX12 data, minimized | 0.0974% | 6064 ms hidden, **0 frames while hidden**, data continues |
| WARP data, focused | 42.7414% | ~975 publications/s, 533 presents, timer_wakes=0 |

Zero is the measured CPU counter delta at this sampling resolution, not a claim
of mathematically zero CPU cost. WARP is a functioning software fallback and
has high active rendering cost in this synthetic workload; hardware DX12
remains the normal path. No production performance ceiling is claimed.

Actual hardware device loss, RDP/adapter migration, Narrator, DPI/IME and the
VectRE-side migration were not performed. Existing SurfaceHealth/Driver tests
cover recovery budgets, callbacks and event-driven lifecycle; forced WARP
proves the software adapter path, not physical device-loss recovery.

## WARP correction after the CPU finding

The original active measurement (42.7414% of all 16 logical processors) is
preserved in [native-cpu-before.csv](native-cpu-before.csv). A process-thread
sample found 16 workers consuming roughly 1.3–2 CPU seconds each during four
wall seconds; the main UI thread consumed about 0.28 CPU seconds.
WPR/xperf with Microsoft symbols identified the rasterization call chain:
`D3D10Warp!ThreadPool::WorkCallBack -> Task::ExecuteTask -> Task_Rasterize ->
RasterizationStage::Rasterize_TRIANGLE -> PixelJITRasterizeTriangleT ->
ProcessorThreadSpecificData::ExecuteProgram_JIT -> PixelJITProcessor::ExecuteJIT`.
The generated pixel code appears as an unknown module. Stack reports included
several event types, so their hit percentages are not reported as CPU percentages.
The raw system-wide ETL stays outside the repository.

Disabling dithering experimentally reduced a repeat sample from 26.1875 to
17.96875 process CPU seconds per four wall seconds, still excessive and with a
quality tradeoff. That experiment was reverted. The final implementation keeps
the original renderer options and frame pacing, retaining an image only on WARP
and rasterizing a conservative damage rectangle. All overlapping layers are
redrawn in order. A complete image is copied to the swapchain; flip-discard
buffers are not assumed to retain pixels. Two additional textures cost eight
bytes per window pixel. Full-window animation can still require a full render.

The damage contract was red before implementation (missing DamageMemo). Six
unit tests cover moved/old bounds, nesting, physical rounding, clipping,
invalidation, texture/key/count/callback changes and unsupported/nonfinite cases.
[Native pixel oracle](warp-pixel-oracle.log): **144 frames match a full redraw
byte for byte**, including 48 partial frames, two sizes and DPI 1/1.5/2, text,
alpha blending, overlapping shapes, deletion, clip/atlas/clear changes.
Run: `cargo test -p egui-host --lib native_warp_damage_matches_full_pixels --
--ignored --nocapture`. It uses the shared Rig and production scissor/copy helpers.
The [real WARP window](warp-retained-window.png) was captured and inspected.

Final CPU/FPS comparisons are recorded after the workspace gate to avoid build
contention. Earlier A/B trials during compilation varied from 20 to 92 FPS and
are not used as an isolated performance claim. Initial post-change measurement:
1.09375 process CPU seconds / 4 wall seconds / 16 processors = **1.71%**, with
1178 presents / 10 s versus roughly 533–573 presents before the change.


## Modern display and consumer audit

The expanded [pixel oracle](warp-expanded-oracle.log) passed **384 exact frames,
80 partial**, sizes 256×160 / 800×500, scale 1/1.25/1.5/1.75/2/2.5/3/4,
live scale changes, striped function grid and changing progress. This is a
synthetic consumer-like grid, not actual App VectRE frames or physical display
migration. The earlier 144-frame result remains preserved above.

[Contrast red](contrast-red.log), [localized labels red](chrome-labels-red.log)
and [refresh red](refresh-red.log) reproduced the defects before fixes.
Targeted green: host library 261 passed / 2 ignored; theme splitter 3 passed
including every shipped pack. The final gate verifies all feature combinations.
The host now accepts refresh rates through 1000 Hz; scheduling tests cannot
prove native smoothness on a monitor that was not attached.
Architecture and integration requirements, primary Windows/wgpu sources and
explicit native coverage boundaries: [display audit](../../../../docs/HOST-DISPLAY-AUDIT-2026-10-11.md).


## Final optimization and regression coverage

Specialized hashing/cache research led to a confirmed atlas invalidation defect:
[red](atlas-red.log) / [green](atlas-green.log). The retained probe now tracks
held Galley identity and an opaque generation, not just the same Latin UV hash.
Font recreation with identical probe UV changes the bitmap at retained Cyrillic
UV; native scale, hinting and a new context also invalidate the generation.

Early damage clipping uses epaint coarse tessellation culling. Full damage
renders directly to saved and uses one output copy. [Full-target red](full-target-red.log)
caught the invalid same-texture copy before adapting the resolve path.
The earlier [culled oracle](warp-culled-oracle.log) passed 384 exact / 70 partial
frames and 740054 full / 675094 damage vertices in its sequence.

A further [underline red](underline-clip-red.log) caught **48 differing color
components** when clipping only the overhanging underline. The final path retains
original pre-tessellation text clip for external underline, including nested Vec.
[Final native oracle](warp-final-oracle.log): **384 exact / 44 partial**, full
616742 / damage 603750 vertices, fractional/live scale through 400%, rotation,
thick outside stroke, negative coordinates and underline-only damage. The
sequence changed, so the two vertex totals are not an A/B runtime benchmark.

[Worker storm red](message-fairness-red.log) delivered all 10000 messages in one
turn. Bounded cooperative FIFO delivery now yields after 256 messages or the
smaller of 2 ms and one quarter refresh interval. Tests verify all 10001 messages
including a nested publication, rearm every remaining tail and shutdown release.
The queue remains lossless and unbounded; one callback cannot be preempted.

## Final native paired measurement (after the full gate)

Same 760×520 physical window, `data --no-panel`, default shader/dithering and
120 Hz display policy; no cargo/rustc process was running. ABBA order, 3 s warm-up,
4 s process CPU sample; FPS is presents / the complete 10 s run, not a sampled
instantaneous FPS. Normal Windows desktop activity remains a measurement limit.

| Run | CPU across all 16 logical processors | Presents/s |
| --- | ---: | ---: |
| Baseline A | 47.0229% | 59.94 |
| Retained A | 0.6587% | 117.80 |
| Retained B | 1.2890% | 117.90 |
| Baseline B | 47.4738% | 59.94 |

[Paired CPU CSV](paired/native-cpu.csv), raw per-run stdout/stderr in `paired/`;
[binary hashes](binary-hashes.json) identify the saved baseline and final release.
This is the small-damage data demo, not VectRE or a full-window animation SLA.
Pixel identity comes from the independent 384-frame GPU oracle, not this timing
probe. Larger physical windows add copy/memory cost and large damage adds raster
cost; the two retained textures consume 8 bytes per physical pixel.

Final scenarios: [CSV](final-scenarios/native-cpu.csv). DX12 and WARP idle each
recorded zero process CPU delta in the 4 s sample (measurement resolution, not a
claim of mathematically zero work). Minimized DX12 recorded 0.0486% CPU,
6035 ms hidden and **0 frames while hidden**. Focused DX12: 0.8026% CPU; focused
WARP: 1.0732% CPU and 1178 presents / 10.01 s (117.68/s).
The row requested as `background` **remained Focused** according to STATS;
0.4635% / 1196 presents is not a background-mode result. Native focus transfer
was unsuccessful; pacing policy is covered by logical tests, genuine native
background behavior needs a successful focus transfer in further QA.
Text logs preserve diagnostic content; terminal empty lines are trimmed for
Git whitespace checks.
