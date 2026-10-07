## ADDED Requirements

### Requirement: Проверяемый совместный аудит без production реализации

#### Scenario: Отчет
- **WHEN** архитектура, реальные потребители и границы обоих крейтов изучены
- **THEN** отчет содержит оценки, severity, места кода, доказательства и последовательность улучшений; runtime дефекты отделены от статических рисков

#### Scenario: Воспроизведение
- **WHEN** запускается отдельный audit-probes workspace на зафиксированном baseline
- **THEN** control scenarios проходят, defect oracles ожидаемо падают; production workspace gate и намеренно красные probes описаны отдельно

#### Scenario: Сохранность
- **WHEN** аудит завершен
- **THEN** production код, root lockfile и чужие изменения сохраняются; отчет ревьюится, change не архивируется автоматически
