# Audit of `egui-host` (`egui-custom-mods-vectre`, 216f582)

This was a read-only pass. Nothing was built or run, so every measurement below is still to be made.

I read the vectre-branch code. I first read `AGENTS.md` and the two 2026-10-11 docs from the sibling checkout, then diffed them: they are identical to the vectre copies.

Host paths are relative to `D:/GitHub/Rust_Projects/egui-custom-mods-vectre/egui-host/`. Dependency sources are in `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/`.

## Findings, most important first

### 1. HIGH: a GPU failure while drawing panics out of `Host::run` instead of recovering
`src/render.rs:1364`, `src/render.rs:1514`, `src/host.rs:421`

**CONFIRMED: the escape path**
- `draw` and `draw_offscreen` call `egui_wgpu::Renderer::update_buffers`. It panics if `queue.write_buffer_with` returns `None` ("Failed to create staging buffer for index data", `egui-wgpu-0.38.1/src/renderer.rs`, around lines 1086 and 1132).
- `None` is returned when the device is already invalid, or when staging allocation fails through device removal or out-of-memory (`wgpu-core-30.0.2/src/device/queue.rs`, `create_staging_buffer`).
- The host only catches panics from application callbacks (`guarded`, `src/driver.rs:114`). Neither `paint` nor `run_app` is wrapped.
- winit catches the panic and re-raises it from `run_app`. `runner.teardown()` on the next lines never runs, so there is no `on_exit` and no `HostError::Panicked { app }`, and the application state is lost.

**PLAUSIBLE: an ordinary device removal takes this path**
- Example: a driver update or GPU reset while the window is idle.
- On DX12, `acquire_texture` only waits on the frame-latency object and reads the back-buffer index, so it does not notice the removal. The first call that does is the staging allocation.
- By then `draw_or_skip` has already called `health.reset()` (`src/host.rs:929`), which also clears the device-recreation budget.
- Recovery works only if wgpu noticed the loss earlier. README promises "A device loss always recreates the device", and K13 lists real device loss as a manual check only.

**Fix** (small to medium, no API break)
- Catch panics around the GPU phase and treat one as a lost device: mark it dead, recreate it, requeue screenshots and clear `TexturesDelta`. Its `Drop` has a `debug_assert`, so an uncleared delta during unwinding would abort a debug build.
- Move `health.reset()` to after a successful present.
- Add a backstop catch around `run_app` that still runs `teardown` and returns `HostError::Panicked`.

**Test**
- Use an ignored window test that calls `ID3D12Device5::RemoveDevice` through `Device::as_hal` and `raw_device()`, then requests a changed frame.
- `wgpu::Device::destroy()` is not a substitute: it invalidates the device inside wgpu, so acquire fails first and the panic is never reached.
- Add a unit test with an injected draw panic for the backstop.

### 2. MEDIUM: a failed `Surface::configure` is never retried, and on a new surface it panics
`src/render.rs:191`, `1093`, `1174`, `753`; `src/host.rs:974-1040`

**CONFIRMED: the consequence**
- wgpu-core drops the old surface configuration before calling the backend, and does not restore it on failure (`device/resource.rs`, `configure_surface`).
- `resize`, `recover` and `configure_gpu` ignore the failure. The next acquire returns `Validation`, which `status_of` maps to `Other`, and the recovery ladder answers `RetryNextSlot`. It never tries `Reconfigure`.
- Each failure is counted twice: once by the acquire result and once by the `fault` flag on the next pass. With `MAX_FAILURES = 3`, the window goes `Broken` after about two frames.
- Later focus or redraw events repeat the cycle. Only a resize to a different size configures again.
- If the first configure of a new surface fails (boot, `RecreateSurface`, `RecreateDevice`), wgpu has no error handler attached to it yet. The next `get_current_texture` then takes `handle_error_fatal`, a panic that escapes as in finding 1.

**PLAUSIBLE: how often it happens**
- The DX12 backend reports every `ResizeBuffers` error as "window is in use" (`wgpu-hal-30.0.2/src/dx12/mod.rs:1516`). Low memory during a resize would do it.
- Most device removals are caught by an earlier wait, so I expect this to be rare.

**Fix** (small, no API break)
- Map `Validation` to `Reconfigure`, then `RecreateSurface`.
- Check each configure with `device.push_error_scope(..)` and `pop()`, and drop the surface if it failed.
- Count each failure once.

**Test:** `SurfaceHealth` unit tests for `Validation` escalation and for one configure error counting once.

### 3. MEDIUM: the window stops updating while it is dragged or a menu is open
`src/host.rs:1700` (`about_to_wait`), `src/host.rs:1676` (`Moved`)

**CONFIRMED by code**
- Frames are scheduled only in `about_to_wait`. winit emits that event from its own wait step, which does not run while Windows is inside a move/size or menu loop.
- Worker wakeups still arrive and `on_message` still runs, but nobody calls `request_redraw`. Only `Resized` paints directly.

**Scenario:** the user holds the title bar, holds a window edge still, or leaves the tray menu open. Progress bars, animations, live data and `wake_after` deadlines freeze until release. README does not list this limitation.

**Fix** (medium, no API break)
- Track `WM_ENTERSIZEMOVE`/`WM_EXITSIZEMOVE` and `WM_ENTERMENULOOP`/`WM_EXITMENULOOP` in the existing window subclass.
- While inside such a loop, run the scheduling step after each event. Use a `SetTimer` only for pending deadlines and only for that duration, so idle stays timer-free.
- The tray menu belongs to `tray-icon`'s own hidden window, so it needs a flag around its events or a separate hook.

**Test:** run `demo --scenario anim`, hold the title bar for 5 seconds and compare `HostStats::frames` before and after.

### 4. MEDIUM: sign-out, restart and shutdown skip `on_exit`
`src/platform/win32.rs:292` (`subclass_proc`), `src/app.rs:115`

**CONFIRMED that it is unhandled**
- Neither the host nor winit 0.30.13 handles `WM_QUERYENDSESSION` or `WM_ENDSESSION` (no match for `ENDSESSION` in either).
- `on_exit` is documented as "the last call", but Windows may end the process once `WM_ENDSESSION` returns.

**Scenario:** an app sits in the tray for days and saves its settings in `on_exit`. Windows Update restarts the machine and the changes are lost.

**Fix** (medium; additive if done as a new default-method hook)
- On `WM_ENDSESSION` with a true `wparam`, run the exit path synchronously.
- The subclass callback only queues events today, so this needs a guarded re-entry point.

**Test:** in an ignored window test, send both messages to the window and assert that `on_exit` ran before the second returns.

### 5. MEDIUM: the GPU allocator reserves game-sized memory blocks
`src/render.rs:480`

**CONFIRMED: the block sizes**
- The host asks for `MemoryHints::Performance`. On DX12 the first block is 128 MB for device memory and 64 MB for upload memory.
- `MemoryHints::MemoryUsage` starts at 8 MB and 4 MB (`wgpu-hal-30.0.2/src/lib.rs:445-456`).
- Blocks are allocated whole through `CreateHeap`. Older "heap tier 1" GPUs keep separate blocks for buffers and textures.
- An egui window needs a font atlas and a few small buffers. The crate already cut the descriptor heap from 32 MB to 2 MB for the same reason. I found no note explaining this choice.

**PLAUSIBLE: the process-level saving**
- It could approach 180 MB of committed memory per app. That matters most on integrated GPUs, which the default `LowPower` setting prefers.

**Fix:** a one-line change with no API break. Large textures still get dedicated blocks.

**Measure:** private bytes, `startup` time and frame p99 of `demo` under each hint, on integrated, discrete and WARP adapters.

### 6. LOW: windows wider or taller than 8192 px cannot be configured
`src/render.rs:441`

- **CONFIRMED:** `device_limits()` keeps wgpu's default `max_texture_dimension_2d` of 8192, so configure rejects larger sizes. Example: a window spanning three 4K monitors.
- **PLAUSIBLE:** the old, smaller surface stays configured while the host draws at the new size, giving validation errors each frame and then `Broken`.
- **Fix:** request the smaller of `adapter.limits().max_texture_dimension_2d` and 16384. Update the test at `src/render.rs:1742`, which pins the default. Small, no API break.

### 7. LOW: README contradicts itself on frame order
`README.md`, CONFIRMED. The GPU section says "Frame acquisition happens before the UI pass". "When input is sampled" and the code (`src/host.rs`, `paint`) say after. Fix the first one.

## By category
- **Outdated approaches, API, accessibility:** nothing I could support with evidence, apart from the additive hook in finding 4.
- **Tests:** I found no test for a failure during drawing, a failed configure, a modal loop or session end. The device-loss tests cover the `SurfaceHealth` state machine only.

## Earlier fixes that still hold
- Message delivery is limited to 256 messages or 2 ms per pass (`src/driver.rs:310-311`).
- Damage rectangles round outward and are clamped to the surface (`src/damage.rs:69-72`).
- Frame pacing up to 1000 Hz is present and tested (`src/pacing.rs:938`).
- Normal teardown order is correct: subclass, then renderer, then egui state, then window (`src/host.rs:674`).
- I found no fault in wake coalescing, the subclass lifetime and its panic containment, or the clipboard and IME paths.

## Coverage
- **Read completely:** `render.rs`, `platform/win32.rs`, `ctl.rs`, `tray.rs`, `session.rs`, `damage.rs`, `app.rs`, `lib.rs`, `info.rs`, `volume.rs`, `fonts.rs`, `fonts_tests.rs`, `config.rs`, `tests/window.rs`, `tests/unchanged.rs`, and both 2026-10-11 docs.
- **Read in part:**
  - Non-test code only: `driver.rs`, `host.rs`, `pacing.rs`, `memo.rs`, `chrome.rs`.
  - Most of the file: `wake.rs`, `testing.rs`, `README.md`, `CHANGELOG.md`, `MIGRATION.md`.
  - Test names only: `tests/driver.rs`. Searches only: `docs/NEXT.md`.
- **Not read:** the other files in `tests/`, all of `examples/`, `chrome_input_tests.rs`, `render_damage_tests.rs`, `driver_metadata_tests.rs`, `driver_shutdown_tests.rs`, `pacing_limits_tests.rs`, `wake_queue_tests.rs`.

## Larger redesigns
1. **One GPU fault boundary.** Acquire, draw, present and configure all return a single `Result<_, GpuFault>` that feeds one recovery ladder.
   - Buys: fixes 1 and 2 together, removes the double counting and allows fault injection without a GPU.
   - Costs: a medium rewrite of `render.rs` and `draw_or_skip`, plus retesting on hardware and WARP.
2. **A scheduling step independent of `about_to_wait`.** One `pump(now)` is called from winit's idle event, from user events and from modal-loop messages.
   - Buys: fixes 3 and gives 4 a safe synchronous entry point.
   - Costs: careful re-entrancy rules and new window tests.
3. **Release GPU memory while hidden for a long time.** Drop the swapchain, WARP copies and capture texture after some time in the tray, and rebuild on show.
   - Buys: lower memory for tray apps.
   - Costs: a slower first frame on show and one more recovery path. Measure finding 5 first; it may be enough.
