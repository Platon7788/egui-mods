"""Воссоздать guarded source только в новом ignored snapshot, без working-tree apply."""
from pathlib import Path
import ast
import hashlib
import json
import re
import subprocess

ROOT = Path(__file__).resolve().parents[2]
DATA = Path(__file__).parent
ALLOWED = {"gesture.rs", "show.rs", "snap.rs", "state.rs"}
record = json.loads((DATA / "guarded-intermediate.json").read_text(encoding="utf-8"))
patch = DATA / "guarded-intermediate.patch"
assert hashlib.sha256(patch.read_bytes()).hexdigest() == record["patch_sha256"]
assert set(record["allowed_paths"]) == ALLOWED
patch_text = patch.read_text(encoding="utf-8")
headers = re.findall(r"^diff --git a/src/(\S+) b/src/(\S+)$", patch_text, re.M)
assert len(headers) == 4 and {a for a, b in headers if a == b} == ALLOWED
before = re.findall(r"^--- a/src/(\S+)$", patch_text, re.M)
after = re.findall(r"^\+\+\+ b/src/(\S+)$", patch_text, re.M)
assert before == after and len(before) == 4 and set(before) == ALLOWED
assert not re.search(r"^(rename |copy |Binary files|GIT binary)", patch_text, re.M)
# Snapshot создаётся один раз; никаких recursive delete/move или production apply.
target = ROOT / ".git/window-guarded-reconstructed"
assert target.resolve().is_relative_to((ROOT / ".git").resolve())
target.mkdir()
(target / "src").mkdir()
for name, guard_hash in record["guarded_all_source_sha256"].items():
    assert Path(name).name == name and name.endswith(".rs")
    source = ROOT / "egui-window/src" / name
    assert source.resolve().is_relative_to((ROOT / "egui-window/src").resolve())
    # Git checkout может использовать CRLF; patch/provenance фиксируют LF.
    blob = source.read_bytes().replace(b"\r\n", b"\n")
    expected = record["files"][name]["final_source_sha256"] if name in ALLOWED else guard_hash
    assert hashlib.sha256(blob).hexdigest() == expected, name
    (target / "src" / name).write_bytes(blob)
# --unsafe-paths нужен для isolated .git child, но все пути выше проверены.
subprocess.run(["git", "-c", "core.autocrlf=false", "-c", "core.eol=lf", "-C", str(target),
                "apply", "--no-index", "--unsafe-paths", str(patch)], check=True)
for name, digest in record["guarded_all_source_sha256"].items():
    assert hashlib.sha256((target / "src" / name).read_bytes()).hexdigest() == digest, name
# Те же private wrappers, что использует неизменённый главный стенд.
tree = ast.parse((DATA / "setup_window_bench.py").read_text(encoding="utf-8"))
wrapper = next(ast.literal_eval(n.value) for n in tree.body if isinstance(n, ast.Assign)
               and any(isinstance(t, ast.Name) and t.id == "WRAPPER" for t in n.targets))
with (target / "src/lib.rs").open("ab") as stream:
    stream.write(wrapper.encode("utf-8"))
manifest = (ROOT / ".git/window-current-probe/Cargo.toml").read_text(encoding="utf-8")
manifest = manifest.replace('name = "egui-window-current-probe"', 'name = "egui-window-guarded-snapshot"')
(target / "Cargo.toml").write_text(manifest, encoding="utf-8", newline="\n")
print(f"Verified guarded source reconstructed at {target}; production unchanged")
