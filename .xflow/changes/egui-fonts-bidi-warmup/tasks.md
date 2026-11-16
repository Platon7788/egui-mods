# Задачи

## A. Слой bidi
- [x] A1 Эксперимент по `Galley`: как egui формирует направление и прогоны (B1)
- [x] A2 Фича `bidi`, `unicode-bidi` 0.3.18, ноль зависимостей без фичи (проверено `cargo tree`)
- [x] A3 Таблица зеркал из BidiMirroring 16.0 (`tools/gen_bidi_mirror.py`)
- [x] A4 `visual`/`visual_in`/`base_direction`, `Cow::Borrowed` для LTR, абзацы, управляющие
- [x] A5 Тесты: BidiCharacterTest (выборка + полный файл), примеры, случайные строки, враждебный ввод
- [x] A6 Главный тест по позициям глифов `Galley`
- [x] A7 Сцена Bidi в демо, скриншот `docs/assets/bidi.png` просмотрен
- [x] A8 README, CHANGELOG, NEXT, INVENTORY, AGENTS, check.sh

## B. Прогрев
- [x] B1 Замер до/после (release и debug), пробник `size-probe` с режимами
- [x] B2 Ruling B5: API не вводится; README и NEXT обновлены

## C. Живая проверка
- [x] C1 Пример `fonts_live`, ppp 1,0 / 1,5 / 2,0, PNG просмотрены
- [x] C2 Ruling B6, NEXT
