# Design

- Порядок: свежие пункты (10–12.10) раньше старых; внутри — сначала то, что
  ломает «из коробки» (конфликт Ctrl+цифра), потом зависимые темы, потом
  крупные (профайлер, RV-F4 в useful-lib).
- Исполнение: Sonnet пишет, одно ревью Opus, правки сам, гейты
  (`cargo test` default / `--all-features` / `--no-default-features`, `--doc`,
  clippy `-D warnings` по всем целям, `cargo fmt --check`), коммит и push.
- Breaking-изменения допустимы только с записью в CHANGELOG/MIGRATION.
