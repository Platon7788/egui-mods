# Решение

Фикс принадлежит native eframe/glow, а не виджетам. Не переносить исходную эвристику single viewport и не обещать принятие по одному факту merge. Проверяем final surface/viewport tracking в конкретном stable-исходнике. Текущие release зависимости не заменяем moving main. Обновлены нормативный dependency audit и NEXT; будущие native correctness/CPU проверки остаются явно pending.

## Проверка

Primary PR/commit/release source + локальный eframe registry source; поиск renderer usage и собственных context hooks; независимое ревью текста; полный workspace gate. Gate сейчас проверяет прежнюю реализацию, не является native oracle unreleased GL fix.
