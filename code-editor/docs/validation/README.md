# Validation

`performance-debug.csv` — итоговый парный AB/BA замер headless-пути
(`cargo test -p code-editor --test performance -- --ignored --nocapture`)
против штатного TextEdit, 2026-10-08, debug-профиль; это не release, GPU, RSS
или IME гарантия. Интерпретация — в [IMPLEMENTATION.md](../IMPLEMENTATION.md).

Логи, архивы полного gate и микро-зонд лексеров 2026-10-08 удалены как
устаревшие: gate воспроизводится командой `bash scripts/check.sh` из корня
репозитория, пропускная способность лексеров —

```bash
cargo test -p code-editor --release --test lexer_throughput -- --ignored --nocapture
```

Нативные снимки (`../assets/`) охватывают dark/light, перенос строк, русскую
панель поиска, read-only, пустой документ и переход по 1000-строчному файлу.
