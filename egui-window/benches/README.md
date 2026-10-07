# Window resource measurements

The standalone harness compares the immutable source baseline at
`92b6f494521c9402e1acf9516e81425771eabc1b` with the current window source.
It uses the same exact egui version and the shared `egui-test-rig` in one
release binary, alternating old/current order between repetitions.

From the workspace root, after other Cargo jobs have finished:

```powershell
python egui-window/benches/setup_window_bench.py
cargo build --release --locked --manifest-path .git/window-bench/Cargo.toml --target-dir target/window-bench
target/window-bench/release/window-bench.exe > .git/window-bench-results.csv
target/window-bench/release/window-bench.exe --old-old > .git/window-bench-control.csv
```

Setup verifies the baseline files against the specified git commit on every
invocation. Only the current probe is refreshed; production source is not
instrumented. Keep this baseline commit available when cloning with limited
history. The harness is outside the workspace and uses a narrowly scoped
allocator implementation solely to count allocations.

The CPU measurement includes `Rig.run` and destruction of frame output,
but excludes tessellation, GPU rendering and native event handling. Allocation
counts cover `alloc`/`alloc_zeroed`/`realloc`; requested bytes are gross
allocation traffic, **not retained memory or RSS**. Counters run separately
from CPU timing. `p95_rep_ns` is the p95 of repetition averages, not the p95
of individual frames.

Scenes include 1/10/50/100 windows, shadows on/off, actual focused/unfocused
input, hidden windows, active snapping, ordinary Areas and changing window
IDs. Warm-up checks repaint scheduling; focus and active-drag oracles prevent
measuring an unintended idle scene. The primitive tests check window z-order
against the same correctness oracle before timing it.

These measurements do not establish native DPI/IME/accessibility behavior
or GPU cost. Results depend on the host and should be repeated on the
consumer's actual renderer and workload.
