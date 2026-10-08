# Profiler C validation evidence — 2026-10-08

`evidence.zip` preserves the raw validation logs, paired benchmark CSVs and
runners, the immutable legacy source used by the pilot, QA fixtures/scripts,
and screenshots before the temporary E: directories were removed.
`MANIFEST.json` inside the archive records the size and SHA-256 of every file;
all entries were read back and verified before cleanup. Compiled EXE/PDB files
and build directories are excluded. Historical E: paths in reports map directly
to the archive entries. The runners retain their historical absolute dependency
paths; unpack and adjust those paths before repeating an experiment.

The mandatory full workspace gate is `egui-prof-c-full-check-final.log`:
all/default/no-default tests, strict Clippy, rustdoc, theme matrix and window
persistence passed. Native final build/run logs and five final PNGs are under
`egui-prof-c-qa/`. These results describe the verified implementation commits
`645a650` (egui-custom-mods) and `fbaf184` (useful-lib). Integration changed
only documentation/evidence; it did not change their Rust implementation.
