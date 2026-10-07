"""Воспроизводимый paired-стенд; неизменяемый baseline читается только из git."""
from pathlib import Path
import hashlib
import json
import subprocess

ROOT = Path(__file__).resolve().parents[2]
BASE = "57b927f00ce1d02edc5b16f6dc6675849aa0afcd"
STAND = ROOT / ".git/vtable-vtree-bench"
STAND.mkdir(exist_ok=True)
record = {}
for crate in ("egui-vtable", "egui-vtree"):
    dest = STAND / f"{crate}-baseline"
    names = subprocess.check_output(["git", "ls-tree", "-r", "--name-only", BASE, f"{crate}/src"], cwd=ROOT, text=True).splitlines()
    for name in names:
        blob = subprocess.check_output(["git", "show", f"{BASE}:{name}"], cwd=ROOT)
        record[name] = hashlib.sha256(blob).hexdigest()
        path = dest / Path(name).relative_to(crate)
        path.parent.mkdir(parents=True, exist_ok=True)
        if path.exists():
            assert path.read_bytes() == blob, f"baseline drift: {name}"
        else:
            path.write_bytes(blob)
    tree_dep = f'egui-vtable = {{ package = "egui-vtable-baseline", path = "{(STAND / "egui-vtable-baseline").as_posix()}" }}\n' if crate == "egui-vtree" else ""
    (dest / "Cargo.toml").write_text(f'''[package]
name = "{crate}-baseline"
version = "0.1.0"
edition = "2024"
rust-version = "1.99"
publish = false
[workspace]
[dependencies]
egui = "=0.36.2"
foldhash = "0.2.0"
egui-mods-core = {{ path = "{(ROOT / 'egui-mods-core').as_posix()}" }}
{tree_dep}''', encoding="utf-8")
(STAND / "baseline.json").write_text(json.dumps({"commit": BASE, "sha256": record}, indent=2), encoding="utf-8")
stream_source = ROOT / "egui-vtable/benches/support/stream_bench.rs"
stream_copy = STAND / "stream_bench.rs"
stream_copy.write_bytes(stream_source.read_bytes())
(STAND / "tree_stream_bench.rs").write_bytes(
    (ROOT / "egui-vtable/benches/support/tree_stream_bench.rs").read_bytes()
)
(STAND / "Cargo.toml").write_text(f'''[package]
name = "vtable-vtree-bench"
version = "0.1.0"
edition = "2024"
publish = false
[workspace]
exclude = ["egui-vtable-baseline", "egui-vtree-baseline"]
[[bin]]
name = "vtable-vtree-bench"
path = "{(ROOT / 'egui-vtable/benches/support/quality_bench.rs').as_posix()}"
[[bin]]
name = "stream-bench"
path = "stream_bench.rs"
[[bin]]
name = "tree-stream-bench"
path = "tree_stream_bench.rs"
[[bin]]
name = "ingress-probe"
path = "{(ROOT / 'egui-vtable/benches/support/ingress_probe.rs').as_posix()}"
[[bin]]
name = "scale-pilot"
path = "{(ROOT / 'egui-vtable/benches/support/scale_pilot.rs').as_posix()}"
[[test]]
name = "row-metadata-tests"
path = "{(ROOT / 'egui-vtable/benches/support/row_metadata_tests.rs').as_posix()}"
[dependencies]
egui = "=0.36.2"
egui-mods-core = {{ path = "{(ROOT / 'egui-mods-core').as_posix()}" }}
egui-test-rig = {{ path = "{(ROOT / 'egui-test-rig').as_posix()}" }}
old_table = {{ package = "egui-vtable-baseline", path = "{(STAND / 'egui-vtable-baseline').as_posix()}" }}
old_tree = {{ package = "egui-vtree-baseline", path = "{(STAND / 'egui-vtree-baseline').as_posix()}" }}
current_table = {{ package = "egui-vtable", path = "{(ROOT / 'egui-vtable').as_posix()}" }}
current_tree = {{ package = "egui-vtree", path = "{(ROOT / 'egui-vtree').as_posix()}" }}
[profile.release]
debug = 0
incremental = false
''', encoding="utf-8")
lock = ROOT / "egui-vtable/benches/quality-bench.lock"
if lock.exists():
    target = STAND / "Cargo.lock"
    if target.exists():
        assert target.read_bytes() == lock.read_bytes(), "benchmark lock drift"
    else:
        target.write_bytes(lock.read_bytes())
print(f"baseline={BASE}; files={len(record)}; manifest={STAND / 'Cargo.toml'}")
