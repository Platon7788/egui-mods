# Real-window acceptance scripts (egui-radial)

PowerShell helpers used for the real-window acceptance of `egui-radial`
(the release demo `radial-demo`): start the demo with environment variables,
drive it with real mouse and keyboard input, and capture the client area.

> **These scripts move the real mouse and send real key presses.** Do not
> touch the mouse or keyboard while a script runs, and close other
> always-on-top windows first.

| Script | What it does |
|---|---|
| `shot.ps1` | Starts the demo, sizes its client area, runs an action list, saves screenshots, closes the demo |
| `crop.ps1` | Cuts a rectangle out of a screenshot and enlarges it without smoothing (nearest neighbour) |
| `px.ps1` | Prints the colour of given pixels of a screenshot |
| `perf.ps1` | Real-window measurement (`RADIAL_DEMO_PERF`): CPU as % of **all** cores (like Task Manager), memory, handles, the demo's frame report; runs interleaved, with / without panels |

## Usage

```powershell
taskkill /F /IM radial-demo.exe          # before every rebuild
$env:CARGO_INCREMENTAL = "0"
cargo build --release -p egui-radial --example radial-demo

# From the repository root; paths are relative to the current PowerShell folder.
.\scripts\radial-acceptance\shot.ps1 `
    -Env "RADIAL_DEMO_TAB=wheel;RADIAL_DEMO_SHOWCASE=1;RADIAL_DEMO_WHEEL_AT=700,400;RADIAL_DEMO_NOANIM=1" `
    -Actions "w:400;c:629,330;w:300;m:1000,700;w:300;s:wheel.png"
.\scripts\radial-acceptance\crop.ps1 -In wheel.png -Out wheel_x2.png -X0 560 -Y0 260 -X1 840 -Y1 540 -F 2
.\scripts\radial-acceptance\px.ps1 -In wheel.png -Points "700,400;640,330"
```

`shot.ps1` parameters: `-Exe` (default `target\release\examples\radial-demo.exe`,
relative to the repository root), `-Env` (`NAME=value;NAME=value`, the demo's
variables are listed in the header of `egui-radial/examples/demo/main.rs`; `RADIAL_DEMO_PPP=1.25` or `1.5` runs the
demo at a fractional pixels-per-point to check 1 px outlines and seams), `-Actions`, `-W` / `-Height` (client
area, default 1280 x 820), `-Boot` (ms to wait after start, default 2500).

Actions (separated by `;`, coordinates are client-area pixels of the demo
window):

| Action | Meaning |
|---|---|
| `m:x,y` | move the pointer |
| `M:x,y,steps` | move smoothly from the current position in `steps` frames |
| `d:l\|r\|m` / `u:l\|r\|m` | press / release a mouse button |
| `c:x,y` / `r:x,y` | left / right click at a point |
| `a:x,y` | left click, then require that the demo has the keyboard focus |
| `f` | bring the demo window to the front |
| `blur` | bring a helper window of the script to the front: the demo loses focus (`WindowFocused(false)`) while mouse buttons stay as they are — focus loss in the middle of a wheel gesture |
| `k:VK` / `kd:VK` / `ku:VK` | tap / press / release a virtual key (`0x..` hex or decimal) |
| `w:ms` | wait |
| `s:path` | save a PNG of the client area |
| `sz:w,h` | resize the client area |

Focus loss in the middle of a wheel gesture (with `RADIAL_DEMO_TRACE` the
frame log shows the panel events; expected: no `Action`; the popup stays open by
default and closes with `RADIAL_DEMO_WHEEL_BLUR=gesture` or `close`):

```powershell
.\scripts\radial-acceptance\shot.ps1 `
    -Env "RADIAL_DEMO_TAB=wheel;RADIAL_DEMO_NOANIM=1;RADIAL_DEMO_TRACE=$PWD\trace.txt" `
    -Actions "w:400;m:640,400;d:r;M:708,468,10;w:300;s:mid.png;blur;w:400;u:r;w:300;s:after.png"
```

`perf.ps1` (no mouse input except parking the cursor in the bottom-right
corner of the screen before each start; close other heavy processes first):

```powershell
.\scripts\radial-acceptance\perf.ps1 -Scenarios "idle@wheel,idle@fan,wheelhover,wheelhud,fanhover,hover" -Repeats 3
```

Parameters: `-Scenarios` (comma-separated; `idle@<tab>` — idle of a tab,
`orbit` is the default tab; other names are `RADIAL_DEMO_PERF` scenarios, each
also run with `RADIAL_DEMO_PERF_NOPANEL=1` unless `-NoBase`), `-Repeats`,
`-From` / `-To` (CPU window in seconds after start, default 8..18), `-Secs`
(scenario length, default 20), `-OutDir` (demo reports).

## Guards

- Every pointer move checks that the target point is over the demo window
  (`WindowFromPoint`); otherwise input stops with an error instead of clicking
  some other window.
- Every key press (`k`, `kd`) and the `a` action check that the demo window has
  the foreground focus; a key release (`ku`) does not, so a key pressed by the
  script is always released.
- The demo window is made topmost while the script runs.
- On exit (also on error) all buttons pressed by the script are released and
  the demo process is killed.
- The process is made DPI-aware, so coordinates are physical pixels; the
  acceptance so far ran at 100 % scaling (125 % / 150 % are open, see
  `docs/NEXT.md`).
