"""Подготовка одинакового standalone-стенда; baseline берётся только из git."""
from pathlib import Path
import hashlib
import json
import subprocess

ROOT = Path(__file__).resolve().parents[2]
BASE = "92b6f494521c9402e1acf9516e81425771eabc1b"
FILES = ("lib.rs", "geom.rs", "paint.rs", "resize.rs", "snap.rs", "state.rs", "theme.rs")
WRAPPER = """
// Только копия для benchmark: production API не меняется.
#[doc(hidden)]
pub fn bench_register(ctx: &egui::Context, id: egui::Id) { snap::register(ctx, id); }
#[doc(hidden)]
pub fn bench_is_top(ctx: &egui::Context, layer: egui::LayerId) -> bool { snap::is_top_layer(ctx, layer) }
"""

def manifest(name):
    core = (ROOT / "egui-mods-core").as_posix()
    return f'''[package]
name = "{name}"
version = "0.1.0"
edition = "2024"
rust-version = "1.99"
publish = false
[workspace]
[dependencies]
egui = "=0.36.2"
epaint = "=0.36.2"
emath = "=0.36.2"
egui-mods-core = {{ path = "{core}" }}
serde = {{ version = "1.0.229", features = ["derive"], optional = true }}
[features]
serde = ["dep:serde", "egui/serde"]
'''

baseline = ROOT / ".git/window-baseline"
if not baseline.exists():
    (baseline / "src").mkdir(parents=True)
    hashes = {}
    for name in FILES:
        blob = subprocess.check_output(["git", "show", f"{BASE}:egui-window/src/{name}"], cwd=ROOT)
        hashes[name] = hashlib.sha256(blob).hexdigest()
        if name == "lib.rs":
            blob += WRAPPER.encode()
        (baseline / "src" / name).write_bytes(blob)
    (baseline / "Cargo.toml").write_text(manifest("egui-window-baseline"), encoding="utf-8")
    (baseline / "baseline.json").write_text(json.dumps({"commit": BASE, "sha256": hashes}, indent=2), encoding="utf-8")
else:
    record = json.loads((baseline / "baseline.json").read_text(encoding="utf-8"))
    assert record["commit"] == BASE
    assert set(record["sha256"]) == set(FILES)
    for name, digest in record["sha256"].items():
        original = subprocess.check_output(["git", "show", f"{BASE}:egui-window/src/{name}"], cwd=ROOT)
        assert hashlib.sha256(original).hexdigest() == digest, f"git provenance: {name}"
        blob = (baseline / "src" / name).read_bytes()
        if name == "lib.rs":
            assert blob.endswith(WRAPPER.encode())
            blob = blob[:-len(WRAPPER.encode())]
        assert hashlib.sha256(blob).hexdigest() == digest, name

# Current probe обновляется только между сборками; baseline не переписывается.
probe = ROOT / ".git/window-current-probe"
(probe / "src").mkdir(parents=True, exist_ok=True)
hashes = {}
for path in sorted((ROOT / "egui-window/src").rglob("*.rs")):
    rel = path.relative_to(ROOT / "egui-window/src")
    blob = path.read_bytes()
    hashes[str(rel)] = hashlib.sha256(blob).hexdigest()
    if str(rel) == "lib.rs":
        blob += WRAPPER.encode()
    target = probe / "src" / rel
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(blob)
(probe / "Cargo.toml").write_text(manifest("egui-window-current-probe"), encoding="utf-8")
(probe / "current.json").write_text(json.dumps(hashes, indent=2), encoding="utf-8")

standalone = ROOT / ".git/window-bench"
standalone.mkdir(exist_ok=True)
(standalone / "Cargo.toml").write_text(f'''[package]
name = "window-bench"
version = "0.1.0"
edition = "2024"
publish = false
[workspace]
[[bin]]
name = "window-bench"
path = "{(ROOT / 'egui-window/benches/support/window_bench.rs').as_posix()}"
[dependencies]
egui = "=0.36.2"
egui-test-rig = {{ path = "{(ROOT / 'egui-test-rig').as_posix()}" }}
old = {{ package = "egui-window-baseline", path = "{baseline.as_posix()}" }}
current = {{ package = "egui-window", path = "{(ROOT / 'egui-window').as_posix()}" }}
probe = {{ package = "egui-window-current-probe", path = "{probe.as_posix()}" }}
[profile.release]
debug = 0
strip = "none"
incremental = false
''', encoding="utf-8")
# Измеренный lockgraph хранится рядом со стендом: fresh clone собирается с --locked.
measured_lock = ROOT / "egui-window/benches/window-bench.lock"
standalone_lock = standalone / "Cargo.lock"
if standalone_lock.exists():
    assert standalone_lock.read_bytes() == measured_lock.read_bytes(), "standalone Cargo.lock drift"
else:
    standalone_lock.write_bytes(measured_lock.read_bytes())
print(f"baseline={BASE}; immutable={baseline}; current_files={len(hashes)}")
print(f"manifest={standalone / 'Cargo.toml'}; source=egui-window/benches/support/window_bench.rs")
