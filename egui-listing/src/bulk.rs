//! Кооперативные массовые действия. Источник остается на UI-потоке;
//! время проверяется между строками, а не прерывает внешний callback.
//! Ни выделение, ни адреса не усекаются молча. Большая строка источника
//! может сама стоить дорого: до построения Line ее размер неизвестен.

use crate::clipboard::{CopyCursor, CopyRow, CopyWriter};
use crate::compose::{CodeText, bytes_width_chars, compose_code, format_address, format_bytes};
use crate::config::{CopyFormat, ListingConfig};
use crate::events::{ListingEvents, MarkChange};
use crate::source::ListingSource;
use crate::state::{ListingState, MarkPopup};
use crate::types::{Line, Mark};
use egui_mods_core::sanitize::clamp_or;
use std::collections::HashSet;
use std::ops::Range;
use std::time::{Duration, Instant};

/// Бюджеты порции и полного результата. Время кооперативное: callback
/// источника и одна ограниченная строка не прерываются посередине.
/// Байт-бюджет ограничивает текст и адресный payload порции; служебные
/// структуры дедупликации отдельно ограничены max_addresses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BulkLimits {
    pub rows_per_frame: usize,
    pub millis_per_frame: f32,
    pub bytes_per_frame: usize,
    pub max_output_bytes: usize,
    pub max_addresses: usize,
    pub max_ranges: usize,
}

impl Default for BulkLimits {
    fn default() -> Self {
        Self {
            rows_per_frame: 256,
            millis_per_frame: 2.0,
            bytes_per_frame: 256 * 1024,
            max_output_bytes: 64 * 1024 * 1024,
            max_addresses: 1_000_000,
            max_ranges: 65_536,
        }
    }
}

impl BulkLimits {
    /// Строки 1..=4096, время 0.1..=16 мс (NaN/∞ → 2), порция
    /// 1..=4 МиБ, результат 1..=256 МиБ, адреса 1..=4 млн,
    /// отрезки 1..=65536. Меньшие пользовательские бюджеты допустимы.
    #[must_use]
    pub fn normalized(self) -> Self {
        Self {
            rows_per_frame: self.rows_per_frame.clamp(1, 4096),
            millis_per_frame: clamp_or(self.millis_per_frame, 0.1, 16.0, 2.0),
            bytes_per_frame: self.bytes_per_frame.clamp(1, 4 * 1024 * 1024),
            max_output_bytes: self.max_output_bytes.clamp(1, 256 * 1024 * 1024),
            max_addresses: self.max_addresses.clamp(1, 4_000_000),
            max_ranges: self.max_ranges.clamp(1, 65_536),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BulkKind {
    Copy(CopyFormat),
    Mark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BulkStage {
    Copy,
    Gather,
    Apply,
    Remove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BulkFailure {
    Cancelled,
    Replaced,
    SourceChanged,
    ConfigChanged,
    OutputLimit,
    RowLimit,
    AddressLimit,
    RangeLimit,
    /// Логическое выделение нельзя достоверно восстановить.
    SelectionUnavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BulkOutcome {
    Completed,
    Failed(BulkFailure),
    Cancelled(BulkFailure),
    /// Часть маркеров уже изменена; потребитель получил их адреса порциями.
    Partial(BulkFailure),
}

/// Прогресс либо терминальный исход. processed — строки при сборке,
/// адреса при применении; applied — реально измененные уникальные адреса.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BulkStatus {
    pub kind: BulkKind,
    pub stage: BulkStage,
    pub processed: usize,
    pub total: usize,
    pub applied: usize,
    pub outcome: Option<BulkOutcome>,
}

#[derive(Debug)]
struct Rows {
    ranges: Vec<Range<usize>>,
    range: usize,
    next: usize,
}

impl Rows {
    fn new(ranges: Vec<Range<usize>>) -> Self {
        let next = ranges.first().map_or(0, |range| range.start);
        Self {
            ranges,
            range: 0,
            next,
        }
    }

    fn peek(&self) -> Option<usize> {
        self.ranges.get(self.range).map(|_| self.next)
    }

    fn advance(&mut self) {
        self.next += 1;
        if self.ranges[self.range].end == self.next {
            self.range += 1;
            self.next = self.ranges.get(self.range).map_or(0, |range| range.start);
        }
    }

    fn len(&self) -> usize {
        self.ranges
            .iter()
            .fold(0usize, |sum, range| sum.saturating_add(range.len()))
    }
}

#[derive(Debug)]
enum Phase {
    Copy {
        format: CopyFormat,
        output: String,
        cursor: CopyCursor,
        addr_w: usize,
        bytes_w: usize,
    },
    Gather {
        addresses: Vec<u64>,
        seen: HashSet<u64>,
    },
    Change {
        addresses: Vec<u64>,
        next: usize,
        seen: HashSet<u64>,
        mark: Option<Mark>,
    },
}

#[derive(Debug)]
pub(crate) struct Job {
    cfg: ListingConfig,
    version: u64,
    count: usize,
    key: u64,
    rows: Rows,
    phase: Phase,
    status: BulkStatus,
    line: Line,
    code: CodeText,
    addr: String,
    bytes: String,
}

impl Job {
    fn valid(&self, source: &dyn ListingSource, cfg: &ListingConfig) -> Result<(), BulkFailure> {
        if source.version() != self.version || source.line_count() != self.count {
            return Err(BulkFailure::SourceChanged);
        }
        if crate::state::layout_key(cfg) != self.key
            || cfg.bulk_limits != self.cfg.bulk_limits
            || (matches!(self.phase, Phase::Copy { .. }) && !cfg.copy_to_clipboard)
        {
            return Err(BulkFailure::ConfigChanged);
        }
        Ok(())
    }
}

fn status(kind: BulkKind, stage: BulkStage, total: usize) -> BulkStatus {
    BulkStatus {
        kind,
        stage,
        processed: 0,
        total,
        applied: 0,
        outcome: None,
    }
}

fn finish(state: &mut ListingState, mut status: BulkStatus, failure: Option<BulkFailure>) {
    status.outcome = Some(match failure {
        None => BulkOutcome::Completed,
        Some(reason) if status.applied > 0 => BulkOutcome::Partial(reason),
        Some(reason @ (BulkFailure::Cancelled | BulkFailure::Replaced)) => {
            BulkOutcome::Cancelled(reason)
        }
        Some(reason) => BulkOutcome::Failed(reason),
    });
    state.bulk_status = Some(status);
    state.bulk_events.push(status);
}

pub(crate) fn cancel(state: &mut ListingState, reason: BulkFailure) {
    if let Some(job) = state.bulk_job.take() {
        finish(state, job.status, Some(reason));
    }
}

fn selected_rows(
    state: &ListingState,
    count: usize,
    max_ranges: usize,
    mark: bool,
) -> Result<Rows, BulkFailure> {
    let mut ranges = Vec::new();
    if !state.selection.is_empty() && (!mark || state.selection.len() > 1) {
        for range in state.selection.ranges() {
            let range = range.start.min(count)..range.end.min(count);
            if range.is_empty() {
                continue;
            }
            if ranges.len() == max_ranges {
                return Err(BulkFailure::RangeLimit);
            }
            ranges.push(range);
        }
    } else if let Some(line) = state.cursor_line().filter(|&line| line < count) {
        ranges.push(line..line + 1);
    }
    Ok(Rows::new(ranges))
}

fn new_job(
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    rows: Rows,
    phase: Phase,
    kind: BulkKind,
    stage: BulkStage,
) -> Job {
    let total = rows.len();
    Job {
        cfg: cfg.clone(),
        version: source.version(),
        count: source.line_count(),
        key: crate::state::layout_key(cfg),
        rows,
        phase,
        status: status(kind, stage, total),
        line: Line::default(),
        code: CodeText::default(),
        addr: String::new(),
        bytes: String::new(),
    }
}

fn capture_request(
    source: &dyn ListingSource,
    state: &ListingState,
) -> Result<(u64, usize), BulkFailure> {
    let version = source.version();
    let count = source.line_count();
    if state.seen_version != Some(version) || state.last_line_count != count {
        return Err(BulkFailure::SourceChanged);
    }
    Ok((version, count))
}

fn selection_tuple(selection: crate::CharSelection) -> (usize, usize, usize) {
    (selection.line, selection.start, selection.end)
}

/// Вызывается до eviction/reflow и после настоящего изменения выделения.
/// Сохраняет только границы; не строит строки источника и не копирует текст.
pub(crate) fn capture_char_selection(
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &mut ListingState,
) {
    let Some(selection) = state.char_sel.filter(|selection| !selection.is_empty()) else {
        state.char_selection_origin = None;
        return;
    };
    if let Some(origin) = &mut state.char_selection_origin
        && origin.public == selection_tuple(selection)
    {
        if source.version() != origin.version || source.line_count() != origin.count {
            origin.failure = Some(BulkFailure::SourceChanged);
        } else if origin.columns != (cfg.mnemonic_width, cfg.comment_column) {
            origin.failure = Some(BulkFailure::ConfigChanged);
        }
        return;
    }
    let version = source.version();
    let count = source.line_count();
    // Новое public намерение связывается только с действительно свежим
    // кодом. Отказ тоже сохраняет baseline, чтобы reflow/version refresh
    // в том же кадре не переинтерпретировал прежние display offsets.
    let cached = state.cache.get(selection.line);
    let mut failure = if cached.is_none() {
        Some(BulkFailure::SelectionUnavailable)
    } else if state.seen_version != Some(version)
        || state.last_line_count != count
        || selection.line >= count
    {
        Some(BulkFailure::SourceChanged)
    } else if !state.cache.content_matches(version, cfg) {
        Some(BulkFailure::ConfigChanged)
    } else {
        None
    };
    let line_id = if failure.is_none() {
        source.line_id(selection.line)
    } else {
        None
    };
    if source.version() != version || source.line_count() != count {
        failure = Some(BulkFailure::SourceChanged);
    }
    let (range, address, kind) = cached.map_or_else(
        || (0..0, None, crate::LineKind::Blank),
        |(line, code, _, _)| {
            (
                code.logical_byte_range(selection.start, selection.end),
                line.address,
                line.kind,
            )
        },
    );
    state.char_selection_origin = Some(crate::state::CharSelectionOrigin {
        public: selection_tuple(selection),
        range,
        backward: selection.start > selection.end,
        version,
        count,
        columns: (cfg.mnemonic_width, cfg.comment_column),
        address,
        kind,
        line_id,
        presentation: None,
        failure,
    });
}

/// Автоматический remap версии не превращается в новое пользовательское
/// выделение. Следующий Copy явно сообщает потерю исходного снимка.
pub(crate) fn invalidate_char_selection(state: &mut ListingState) {
    if let Some(origin) = &mut state.char_selection_origin {
        origin.failure = Some(BulkFailure::SourceChanged);
    }
}

/// Обновить отображаемые границы после rewrap, сохранив направление drag.
/// Вне кэша границы ждут возвращения строки; логический anchor не теряется.
pub(crate) fn remap_char_selection(state: &mut ListingState) {
    let Some(selection) = state.char_sel else {
        state.char_selection_origin = None;
        return;
    };
    let Some(origin) = &mut state.char_selection_origin else {
        return;
    };
    if origin.failure.is_some() {
        origin.public = selection_tuple(selection);
        return;
    }
    // Отличающийся public literal — новое намерение, его связывает capture.
    if origin.public != selection_tuple(selection) {
        return;
    }
    let Some((_, code, _, _)) = state.cache.get(selection.line) else {
        return;
    };
    let Some(slot) = state.cache.slot(selection.line) else {
        return;
    };
    let presentation = (selection.line, state.cache.content_keys[slot][0]);
    if origin.presentation == Some(presentation) {
        return;
    }
    let Some(range) = code.display_char_range(origin.range.clone()) else {
        origin.failure = Some(BulkFailure::SelectionUnavailable);
        return;
    };
    origin.presentation = Some(presentation);
    // Raw непустой public диапазон может clamp-иться к пустому срезу.
    // Сохраняем его намерение: Copy завершается без текста, а не row fallback.
    if range.is_empty() {
        return;
    }
    let (start, end) = if origin.backward {
        (range.end, range.start)
    } else {
        (range.start, range.end)
    };
    let current = crate::CharSelection {
        line: selection.line,
        start,
        end,
    };
    origin.public = selection_tuple(current);
    state.char_sel = Some(current);
}

fn selected_text(
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &ListingState,
    selection: crate::CharSelection,
) -> Result<String, BulkFailure> {
    let origin = state
        .char_selection_origin
        .as_ref()
        .filter(|origin| origin.public == selection_tuple(selection))
        .ok_or(BulkFailure::SelectionUnavailable)?;
    if let Some(failure) = origin.failure {
        return Err(failure);
    }
    let valid = || {
        if source.version() != origin.version
            || source.line_count() != origin.count
            || selection.line >= origin.count
        {
            return Err(BulkFailure::SourceChanged);
        }
        if origin.columns != (cfg.mnemonic_width, cfg.comment_column) {
            return Err(BulkFailure::ConfigChanged);
        }
        if source.line_id(selection.line) != origin.line_id
            || source.version() != origin.version
            || source.line_count() != origin.count
        {
            return Err(BulkFailure::SourceChanged);
        }
        Ok(())
    };
    valid()?;
    let size = origin.range.len();
    if size > cfg.bulk_limits.max_output_bytes {
        return Err(BulkFailure::OutputLimit);
    }
    if size > cfg.bulk_limits.bytes_per_frame {
        return Err(BulkFailure::RowLimit);
    }
    let text = if let Some((line, code, _, _)) = state.cache.get(selection.line) {
        if line.address != origin.address || line.kind != origin.kind {
            return Err(BulkFailure::SourceChanged);
        }
        code.logical_slice_bytes(origin.range.clone())
            .ok_or(BulkFailure::SelectionUnavailable)?
            .into_owned()
    } else {
        // Только явный Copy строит невидимую строку; память compose ограничена
        // тем же консервативным input budget, что и обычный bulk copy.
        let mut line = Line::default();
        source.build_line(selection.line, &mut crate::LineBuilder::new(&mut line));
        valid()?;
        if line.address != origin.address || line.kind != origin.kind {
            return Err(BulkFailure::SourceChanged);
        }
        if copy_input_size(&line, cfg, CopyFormat::Code) > cfg.bulk_limits.bytes_per_frame {
            return Err(BulkFailure::RowLimit);
        }
        let mut code = CodeText::default();
        compose_code(&line, cfg, &mut code);
        code.logical_slice_bytes(origin.range.clone())
            .ok_or(BulkFailure::SelectionUnavailable)?
            .into_owned()
    };
    valid()?;
    Ok(text)
}

/// Готовый literal (например, token context action) не обходит общие
/// бюджеты/статусы и не зависит от текущего row/char выделения.
pub(crate) fn start_literal_copy(
    ui: &egui::Ui,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &mut ListingState,
    events: &mut ListingEvents,
    text: &str,
) {
    cancel(state, BulkFailure::Replaced);
    let mut initial = status(BulkKind::Copy(CopyFormat::Code), BulkStage::Copy, 1);
    let result = (|| {
        if !cfg.copy_to_clipboard {
            return Err(BulkFailure::ConfigChanged);
        }
        let (version, count) = capture_request(source, state)?;
        if text.len() > cfg.bulk_limits.max_output_bytes {
            return Err(BulkFailure::OutputLimit);
        }
        if text.len() > cfg.bulk_limits.bytes_per_frame {
            return Err(BulkFailure::RowLimit);
        }
        // Проверяем бюджет до выделения payload, затем снова cohort перед
        // публикацией. Исходный literal сохраняется без preview усечения.
        let payload = text.to_owned();
        if source.version() != version || source.line_count() != count {
            return Err(BulkFailure::SourceChanged);
        }
        if !payload.is_empty() {
            ui.ctx().copy_text(payload);
            events.copied = Some(CopyFormat::Code);
        }
        Ok(())
    })();
    if result.is_ok() {
        initial.processed = 1;
    }
    finish(state, initial, result.err());
    drain_events(state, events);
    ui.ctx().request_repaint();
}

pub(crate) fn start_copy(
    ui: &egui::Ui,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &mut ListingState,
    events: &mut ListingEvents,
    format: CopyFormat,
) {
    cancel(state, BulkFailure::Replaced);
    let initial = status(BulkKind::Copy(format), BulkStage::Copy, 1);
    if !cfg.copy_to_clipboard {
        finish(state, initial, Some(BulkFailure::ConfigChanged));
        drain_events(state, events);
        return;
    }
    let (version, count) = match capture_request(source, state) {
        Ok(snapshot) => snapshot,
        Err(reason) => {
            finish(state, initial, Some(reason));
            drain_events(state, events);
            return;
        }
    };
    // Непустое символьное выделение никогда не превращается в row-copy.
    capture_char_selection(source, cfg, state);
    if let Some(selection) = state.char_sel.filter(|selection| !selection.is_empty()) {
        match selected_text(source, cfg, state, selection) {
            Ok(text) => {
                if !text.is_empty() {
                    ui.ctx().copy_text(text);
                    events.copied = Some(format);
                }
                finish(
                    state,
                    BulkStatus {
                        processed: 1,
                        ..initial
                    },
                    None,
                );
            }
            Err(reason) => finish(state, initial, Some(reason)),
        }
        drain_events(state, events);
        return;
    }
    let rows = match selected_rows(state, count, cfg.bulk_limits.max_ranges, false) {
        Ok(rows) => rows,
        Err(reason) => {
            finish(state, initial, Some(reason));
            drain_events(state, events);
            return;
        }
    };
    let addr_w = state
        .addr_chars_hwm
        .clamp(4, ListingConfig::MAX_COLUMN_CHARS);
    let phase = Phase::Copy {
        format,
        output: String::new(),
        cursor: CopyCursor::default(),
        addr_w,
        bytes_w: bytes_width_chars(cfg.bytes_max),
    };
    let mut job = new_job(
        source,
        cfg,
        rows,
        phase,
        BulkKind::Copy(format),
        BulkStage::Copy,
    );
    job.version = version;
    job.count = count;
    state.bulk_status = Some(job.status);
    state.bulk_job = Some(job);
    run(ui, source, cfg, state, events);
}

pub(crate) fn start_gather(
    ui: &egui::Ui,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &mut ListingState,
    events: &mut ListingEvents,
) {
    cancel(state, BulkFailure::Replaced);
    state.mark_popup = None;
    state.mark_popup_source = None;
    state.mark_popup_original_color = None;
    state.mark_popup_original_index = None;
    let (version, count) = match capture_request(source, state) {
        Ok(snapshot) => snapshot,
        Err(reason) => {
            finish(
                state,
                status(BulkKind::Mark, BulkStage::Gather, 0),
                Some(reason),
            );
            drain_events(state, events);
            return;
        }
    };
    let rows = match selected_rows(state, count, cfg.bulk_limits.max_ranges, true) {
        Ok(rows) => rows,
        Err(reason) => {
            finish(
                state,
                status(BulkKind::Mark, BulkStage::Gather, 0),
                Some(reason),
            );
            drain_events(state, events);
            return;
        }
    };
    let mut job = new_job(
        source,
        cfg,
        rows,
        Phase::Gather {
            addresses: Vec::new(),
            seen: HashSet::new(),
        },
        BulkKind::Mark,
        BulkStage::Gather,
    );
    job.version = version;
    job.count = count;
    state.bulk_status = Some(job.status);
    state.bulk_job = Some(job);
    run(ui, source, cfg, state, events);
}

pub(crate) fn start_change(
    ui: &egui::Ui,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &mut ListingState,
    events: &mut ListingEvents,
    popup: MarkPopup,
    remove: bool,
) {
    cancel(state, BulkFailure::Replaced);
    let stage = if remove {
        BulkStage::Remove
    } else {
        BulkStage::Apply
    };
    let initial = status(BulkKind::Mark, stage, popup.addresses.len());
    let frozen = state.mark_popup_source.take();
    let original_index = state.mark_popup_original_index.take();
    let color_idx = popup.color_idx.min(state.mark_palette.len() - 1);
    let original_color = state
        .mark_popup_original_color
        .take()
        .filter(|_| frozen.is_some() && original_index == Some(popup.color_idx));
    let current = match capture_request(source, state) {
        Ok(snapshot) => snapshot,
        Err(reason) => {
            finish(state, initial, Some(reason));
            drain_events(state, events);
            return;
        }
    };
    let failure = if popup.addresses.len() > cfg.bulk_limits.max_addresses {
        Some(BulkFailure::AddressLimit)
    } else if !popup.addresses.is_empty()
        && (if remove {
            8
        } else {
            popup.label.trim().len().saturating_add(8)
        } > cfg.bulk_limits.bytes_per_frame)
    {
        Some(BulkFailure::RowLimit)
    } else {
        None
    };
    if let Some(reason) = failure {
        finish(state, initial, Some(reason));
        drain_events(state, events);
        return;
    }
    let mark = (!remove).then(|| Mark {
        color: original_color.unwrap_or(state.mark_palette[color_idx]),
        label: smol_str::SmolStr::new(popup.label.trim()),
    });
    let phase = Phase::Change {
        addresses: popup.addresses,
        next: 0,
        seen: HashSet::new(),
        mark,
    };
    let mut job = new_job(
        source,
        cfg,
        Rows::new(Vec::new()),
        phase,
        BulkKind::Mark,
        stage,
    );
    job.status = initial;
    job.version = current.0;
    job.count = current.1;
    if let Some((version, count, key)) = frozen {
        job.version = version;
        job.count = count;
        job.key = key;
    }
    state.bulk_status = Some(job.status);
    state.bulk_job = Some(job);
    run(ui, source, cfg, state, events);
}

pub(crate) fn drain_events(state: &mut ListingState, events: &mut ListingEvents) {
    events.bulk_completed.append(&mut state.bulk_events);
}

/// Публичный popup может быть вставлен потребителем напрямую. Ограничение
/// проверяется до TextEdit, чтобы большой черновик не попал в раскладку.
pub(crate) fn reject_oversized_popup(
    cfg: &ListingConfig,
    state: &mut ListingState,
    events: &mut ListingEvents,
) -> bool {
    let Some(popup) = state.mark_popup.as_ref() else {
        return false;
    };
    let failure = if popup.addresses.len() > cfg.bulk_limits.max_addresses {
        Some(BulkFailure::AddressLimit)
    } else if popup.label.len() > cfg.bulk_limits.bytes_per_frame {
        Some(BulkFailure::RowLimit)
    } else {
        None
    };
    let Some(reason) = failure else {
        return false;
    };
    let initial = status(BulkKind::Mark, BulkStage::Apply, popup.addresses.len());
    state.mark_popup = None;
    state.mark_popup_source = None;
    state.mark_popup_original_color = None;
    state.mark_popup_original_index = None;
    finish(state, initial, Some(reason));
    drain_events(state, events);
    true
}

/// Консервативная проверка ДО compose: ограничивает его дополнительную
/// память. Не относящиеся к формату поля (например комментарий Assembly)
/// не участвуют. На пределе отказ явный, а не усечение пользовательского текста.
fn address_input_size(line: &Line, cfg: &ListingConfig) -> usize {
    // Длина сегмента в байтах дает безопасную верхнюю оценку SegOffset;
    // Compact/Suffix полностью игнорируют сегмент, как сам форматтер.
    line.address.map_or(0, |address| {
        crate::compose::address_width_chars(line.segment.len(), cfg.addr_format, address)
    })
}

fn copy_input_size(line: &Line, cfg: &ListingConfig, format: CopyFormat) -> usize {
    match format {
        CopyFormat::Address => address_input_size(line, cfg),
        CopyFormat::Bytes => line.bytes.len().saturating_mul(3),
        CopyFormat::CArray => line.bytes.len().saturating_mul(6),
        _ => {
            let mut size: usize = if line.kind == crate::LineKind::Separator {
                62
            } else {
                0
            };
            if !matches!(
                line.kind,
                crate::LineKind::Separator | crate::LineKind::Blank
            ) {
                if line.prefix.is_some() {
                    size += 1;
                }
                if line.mnemonic.is_some() && !line.operands.is_empty() {
                    size = size.saturating_add(cfg.mnemonic_width.max(1));
                }
                size =
                    size.saturating_add(line.prefix.as_ref().map_or(0, |token| token.text.len()));
                size =
                    size.saturating_add(line.mnemonic.as_ref().map_or(0, |token| token.text.len()));
                for token in &line.operands {
                    size = size.saturating_add(token.text.len());
                }
                // Даже пустые токены создают спаны: ограничиваем дополнительную
                // память compose до его вызова, а не только итоговый текст.
                size = size.saturating_add(
                    line.operands
                        .len()
                        .saturating_sub(13)
                        .saturating_mul(std::mem::size_of::<crate::compose::TokenSpan>()),
                );
                if format != CopyFormat::Assembly && line.comment.is_some() {
                    size = size
                        .saturating_add(line.comment.as_ref().map_or(0, |token| token.text.len()));
                    let has_code = line.prefix.is_some()
                        || line.mnemonic.is_some()
                        || !line.operands.is_empty();
                    size = size.saturating_add(2);
                    if has_code {
                        size = size.saturating_add(cfg.comment_column.max(2));
                    }
                }
            }
            if matches!(format, CopyFormat::Line | CopyFormat::IdaLine) {
                size = size
                    .saturating_add(address_input_size(line, cfg))
                    .saturating_add(line.bytes.len().min(cfg.bytes_max).saturating_mul(3))
                    .saturating_add(18);
            }
            size
        }
    }
}

fn prepare_copy(job: &mut Job, format: CopyFormat) {
    job.code.clear();
    job.addr.clear();
    job.bytes.clear();
    if format == CopyFormat::Assembly {
        job.line.comment = None;
    }
    if !matches!(
        format,
        CopyFormat::Address | CopyFormat::Bytes | CopyFormat::CArray
    ) {
        compose_code(&job.line, &job.cfg, &mut job.code);
    }
    if matches!(
        format,
        CopyFormat::Line | CopyFormat::Address | CopyFormat::IdaLine
    ) && let Some(address) = job.line.address
    {
        format_address(
            &job.line.segment,
            address,
            job.cfg.addr_format,
            &mut job.addr,
        );
    }
    if matches!(format, CopyFormat::Line | CopyFormat::IdaLine) {
        format_bytes(&job.line.bytes, job.cfg.bytes_max, &mut job.bytes);
    }
}

fn rendered_size(
    job: &Job,
    format: CopyFormat,
    cursor: CopyCursor,
    addr_w: usize,
    bytes_w: usize,
    has_output: bool,
) -> usize {
    let code = job.code.text.trim_end();
    match format {
        CopyFormat::Line => {
            let (addr, bytes) = if job.line.address.is_some() {
                (job.addr.as_str(), job.bytes.as_str())
            } else {
                ("", "")
            };
            usize::from(cursor.rows > 0)
                + addr.len()
                + addr_w.saturating_sub(addr.chars().count())
                + bytes.len()
                + bytes_w.saturating_sub(bytes.chars().count())
                + 4
                + code.len()
        }
        CopyFormat::Address if job.line.address.is_some() => {
            job.addr.len() + usize::from(has_output)
        }
        CopyFormat::Bytes if !job.line.bytes.is_empty() => job
            .line
            .bytes
            .len()
            .saturating_mul(3)
            .saturating_sub(1)
            .saturating_add(usize::from(has_output)),
        CopyFormat::CArray => job.line.bytes.len().saturating_mul(6).saturating_sub(
            usize::from(cursor.carray_count == 0 && !job.line.bytes.is_empty()) * 2,
        ),
        CopyFormat::Code if job.line.has_code() || job.line.comment.is_some() => {
            code.len() + usize::from(has_output)
        }
        CopyFormat::IdaLine => {
            usize::from(cursor.rows > 0) + job.addr.len() + job.bytes.len() + 2 + code.len()
        }
        CopyFormat::Assembly if !job.code.code_only().is_empty() => {
            job.code.code_only().len() + usize::from(has_output)
        }
        _ => 0,
    }
}

pub(crate) fn run(
    ui: &egui::Ui,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &mut ListingState,
    events: &mut ListingEvents,
) {
    drain_events(state, events);
    let Some(mut job) = state.bulk_job.take() else {
        return;
    };
    let frame = ui.ctx().cumulative_frame_nr();
    if state.bulk_frame_seen == Some(frame) {
        state.bulk_job = Some(job);
        ui.ctx().request_repaint();
        return;
    }
    state.bulk_frame_seen = Some(frame);
    let limits = job.cfg.bulk_limits;
    let start = Instant::now();
    let deadline = Duration::from_secs_f64(f64::from(limits.millis_per_frame) / 1000.0);
    let mut work = 0usize;
    // Подпись разделяется всеми маркерами, но входит в payload одной
    // порции вместе с адресами; резервируем ее ровно один раз за кадр.
    let mut generated = match &job.phase {
        Phase::Change {
            mark: Some(mark), ..
        } => mark.label.len(),
        _ => 0,
    };
    let mut changed = Vec::new();
    let mut failure = job.valid(source, cfg).err();
    while failure.is_none()
        && work < limits.rows_per_frame
        && (work == 0 || start.elapsed() < deadline)
    {
        if matches!(&job.phase, Phase::Change { .. }) && events.mark_changed.is_some() {
            break;
        }
        if let Err(reason) = job.valid(source, cfg) {
            failure = Some(reason);
            break;
        }
        if let Phase::Change {
            addresses,
            next,
            seen,
            mark,
        } = &mut job.phase
        {
            if generated.saturating_add(8) > limits.bytes_per_frame {
                break;
            }
            let Some(&address) = addresses.get(*next) else {
                break;
            };
            *next += 1;
            work += 1;
            job.status.processed += 1;
            generated += 8;
            if seen.insert(address) {
                let did_change = match mark {
                    Some(mark) if state.marks.get(address) != Some(mark) => {
                        state.marks.set(address, mark.clone());
                        true
                    }
                    Some(_) => false,
                    None => state.marks.remove(address),
                };
                if did_change {
                    changed.push(address);
                    job.status.applied += 1;
                }
            }
            continue;
        }
        let Some(index) = job.rows.peek() else {
            break;
        };
        let format = match &job.phase {
            Phase::Copy { format, .. } => Some(*format),
            _ => None,
        };
        let address = if format.is_none() {
            let cheap = source.mark_address(index);
            if let Err(reason) = job.valid(source, cfg) {
                failure = Some(reason);
                break;
            }
            match cheap {
                Some(address) => address,
                None => {
                    source.build_line(index, &mut crate::LineBuilder::new(&mut job.line));
                    if let Err(reason) = job.valid(source, cfg) {
                        failure = Some(reason);
                        break;
                    }
                    job.line.address
                }
            }
        } else {
            source.build_line(index, &mut crate::LineBuilder::new(&mut job.line));
            if let Err(reason) = job.valid(source, cfg) {
                failure = Some(reason);
                break;
            }
            job.line.address
        };
        work += 1;
        if let Some(format) = format {
            if copy_input_size(&job.line, &job.cfg, format) > limits.bytes_per_frame {
                failure = Some(BulkFailure::RowLimit);
                break;
            }
            prepare_copy(&mut job, format);
            let (cursor, addr_w, bytes_w, has_output, output_len) = match &job.phase {
                Phase::Copy {
                    cursor,
                    addr_w,
                    bytes_w,
                    output,
                    ..
                } => (*cursor, *addr_w, *bytes_w, !output.is_empty(), output.len()),
                _ => unreachable!(),
            };
            let size = rendered_size(&job, format, cursor, addr_w, bytes_w, has_output);
            if size > limits.bytes_per_frame {
                failure = Some(BulkFailure::RowLimit);
                break;
            }
            if output_len.saturating_add(size) > limits.max_output_bytes {
                failure = Some(BulkFailure::OutputLimit);
                break;
            }
            if generated.saturating_add(size) > limits.bytes_per_frame {
                break;
            }
            if let Phase::Copy { output, cursor, .. } = &mut job.phase {
                let mut writer = CopyWriter::resume(format, addr_w, bytes_w, output, *cursor);
                writer.push(CopyRow {
                    line: &job.line,
                    code: &job.code,
                    addr: &job.addr,
                    bytes: &job.bytes,
                });
                *cursor = writer.cursor();
            }
            generated += size;
        } else if let Phase::Gather { addresses, seen } = &mut job.phase
            && let Some(address) = address
            && !seen.contains(&address)
        {
            if addresses.len() == limits.max_addresses {
                failure = Some(BulkFailure::AddressLimit);
                break;
            }
            if generated.saturating_add(8) > limits.bytes_per_frame {
                if generated == 0 {
                    failure = Some(BulkFailure::RowLimit);
                }
                break;
            }
            seen.insert(address);
            addresses.push(address);
            generated += 8;
        }
        job.rows.advance();
        job.status.processed += 1;
    }
    if failure.is_none() {
        failure = job.valid(source, cfg).err();
    }
    if !changed.is_empty()
        && let Phase::Change { mark, .. } = &job.phase
    {
        events.mark_changed = Some(MarkChange {
            addresses: changed,
            mark: mark.clone(),
        });
    }
    let completed = match &job.phase {
        Phase::Change {
            addresses, next, ..
        } => *next == addresses.len(),
        _ => job.rows.peek().is_none(),
    };
    if let Some(reason) = failure {
        finish(state, job.status, Some(reason));
    } else if completed {
        match &mut job.phase {
            Phase::Copy { output, format, .. } => {
                if !output.is_empty() {
                    ui.ctx().copy_text(std::mem::take(output));
                    events.copied = Some(*format);
                }
            }
            Phase::Gather { addresses, .. } if !addresses.is_empty() => {
                if state
                    .marks
                    .get(addresses[0])
                    .is_some_and(|mark| mark.label.len() > limits.bytes_per_frame)
                {
                    finish(state, job.status, Some(BulkFailure::RowLimit));
                    ui.ctx().request_repaint();
                    drain_events(state, events);
                    return;
                }
                let (color_idx, label) = state.marks.get(addresses[0]).map_or_else(
                    || (0, String::new()),
                    |mark| {
                        (
                            state
                                .mark_palette
                                .iter()
                                .position(|color| *color == mark.color)
                                .unwrap_or(0),
                            mark.label.to_string(),
                        )
                    },
                );
                // Исходный реальный цвет сохраняется и при совпадении со
                // слотом: смена темы не должна перекрасить label-only правку.
                state.mark_popup_original_color =
                    state.marks.get(addresses[0]).map(|mark| mark.color);
                state.mark_popup_original_index =
                    state.mark_popup_original_color.map(|_| color_idx);
                state.mark_popup = Some(MarkPopup {
                    addresses: std::mem::take(addresses),
                    color_idx,
                    label,
                    focus_pending: true,
                });
                state.mark_popup_source = Some((job.version, job.count, job.key));
            }
            _ => {}
        }
        finish(state, job.status, None);
    } else {
        state.bulk_status = Some(job.status);
        state.bulk_job = Some(job);
        ui.ctx().request_repaint();
    }
    // Статус/новое окно появились после обработки progress UI этого
    // кадра. Один завершающий repaint обновляет их без idle-цикла.
    if state.bulk_job.is_none() {
        ui.ctx().request_repaint();
    }
    drain_events(state, events);
}

/// Компактное состояние действия: без технических деталей алгоритма.
fn failure_text(reason: BulkFailure) -> &'static str {
    match reason {
        BulkFailure::Cancelled => "Действие отменено",
        BulkFailure::Replaced => "Начато новое действие",
        BulkFailure::SourceChanged => "Данные изменились — повторите действие",
        BulkFailure::ConfigChanged => "Настройки изменились — повторите действие",
        BulkFailure::RowLimit => "Слишком большой фрагмент текста или адресов",
        BulkFailure::OutputLimit => "Слишком большой результат копирования",
        BulkFailure::AddressLimit => "Слишком много адресов",
        BulkFailure::RangeLimit => "Слишком много отдельных областей",
        BulkFailure::SelectionUnavailable => "Выделение недоступно — выделите текст снова",
    }
}

pub(crate) fn show_progress(
    ui: &egui::Ui,
    id: egui::Id,
    g: &crate::widget::Geometry,
    theme: &crate::ListingTheme,
    state: &mut ListingState,
) {
    let Some(status) = state.bulk_status else {
        return;
    };
    if status.outcome == Some(BulkOutcome::Completed) {
        return;
    }
    let active = state.bulk_job.is_some();
    let name = match status.stage {
        BulkStage::Copy => "Копирование",
        BulkStage::Gather => "Выбор адресов",
        BulkStage::Apply => "Маркеры",
        BulkStage::Remove => "Снятие маркеров",
    };
    let mut cancel_requested = false;
    egui::Area::new(id.with("bulk_progress"))
        .order(egui::Order::Foreground)
        .fixed_pos(g.body.left_top() + egui::vec2(8.0, 8.0))
        .constrain_to(g.body)
        .show(ui.ctx(), |ui| {
            crate::theme::popup_style(ui.style_mut(), theme);
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(280.0);
                if active {
                    ui.colored_label(
                        theme.fg,
                        format!("{name}: {} / {}", status.processed, status.total),
                    );
                    if ui.button("Отменить").clicked() {
                        cancel_requested = true;
                    }
                } else {
                    let text = match status.outcome {
                        Some(BulkOutcome::Partial(reason)) => {
                            format!(
                                "Изменена часть маркеров: {}. {}",
                                status.applied,
                                failure_text(reason)
                            )
                        }
                        Some(BulkOutcome::Cancelled(reason) | BulkOutcome::Failed(reason)) => {
                            failure_text(reason).to_owned()
                        }
                        _ => String::new(),
                    };
                    let color = if matches!(
                        status.outcome,
                        Some(BulkOutcome::Failed(_) | BulkOutcome::Partial(_))
                    ) {
                        theme.error
                    } else {
                        theme.fg_dim
                    };
                    ui.colored_label(color, text);
                    if ui.button("Закрыть").clicked() {
                        state.bulk_status = None;
                    }
                }
            });
        });
    if cancel_requested {
        state.cancel_bulk();
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn address_budget_ignores_unused_segment_and_legacy_cap_is_reported() {
        let line = Line {
            address: Some(0x1234),
            segment: "Ж".repeat(8192).into(),
            ..Default::default()
        };
        for format in [crate::AddrFormat::Compact, crate::AddrFormat::Suffix] {
            let cfg = ListingConfig {
                addr_format: format,
                ..Default::default()
            };
            let mut actual = String::new();
            format_address(&line.segment, line.address.unwrap(), format, &mut actual);
            assert_eq!(
                copy_input_size(&line, &cfg, CopyFormat::Address),
                actual.len()
            );
        }
        let code = CodeText::default();
        let row = CopyRow {
            line: &line,
            code: &code,
            addr: "",
            bytes: "",
        };
        let mut output = String::new();
        let outcome = crate::render_copy(
            CopyFormat::Code,
            std::iter::repeat_n(row, crate::MAX_COPY_LINES + 1),
            0,
            0,
            &mut output,
        );
        assert_eq!(outcome.accepted, crate::MAX_COPY_LINES);
        assert!(outcome.truncated);
        assert!(output.is_empty());
    }

    struct Source {
        version: Cell<u64>,
        mutate: bool,
    }
    impl ListingSource for Source {
        fn line_count(&self) -> usize {
            5
        }
        fn version(&self) -> u64 {
            self.version.get()
        }
        fn find_by_address(&self, address: u64) -> Option<usize> {
            usize::try_from(address).ok().filter(|&index| index < 5)
        }
        fn build_line(&self, index: usize, out: &mut crate::LineBuilder<'_>) {
            match index {
                0 => {
                    out.address(0)
                        .bytes(&[0; 17])
                        .mnemonic("mov")
                        .register("Ж")
                        .comment("текст");
                }
                1 => {
                    out.kind(crate::LineKind::Blank);
                }
                2 => {
                    out.kind(crate::LineKind::Comment).comment("alone");
                }
                3 => {
                    out.address(3).bytes(&[255]).mnemonic("ret");
                }
                _ => {
                    out.kind(crate::LineKind::Separator);
                }
            }
            if self.mutate {
                self.version.set(self.version.get() + 1);
            }
        }
    }

    fn ready(source: &Source) -> ListingState {
        let mut state = ListingState::new();
        state.seen_version = Some(source.version());
        state.last_line_count = source.line_count();
        state
            .selection
            .replace_ranges(std::iter::once(0..source.line_count()));
        state
    }

    #[test]
    fn literal_copy_replaces_active_job_and_drains_both_terminal_events_once() {
        let source = Source {
            version: Cell::new(1),
            mutate: false,
        };
        let mut cfg = ListingConfig::default();
        cfg.bulk_limits.rows_per_frame = 1;
        let rig = egui_test_rig::Rig::new([400.0, 300.0]);
        let mut state = ready(&source);
        let mut events = ListingEvents::default();
        let output = rig.frame(vec![], |ui| {
            start_copy(ui, &source, &cfg, &mut state, &mut events, CopyFormat::Line);
            assert!(state.bulk_job.is_some(), "старый job действительно активен");
            start_literal_copy(ui, &source, &cfg, &mut state, &mut events, "literal 😀");
        });
        assert!(state.bulk_job.is_none());
        assert_eq!(output.copied_text().as_deref(), Some("literal 😀"));
        assert_eq!(events.copied, Some(CopyFormat::Code));
        assert_eq!(events.bulk_completed.len(), 2);
        assert_eq!(
            events.bulk_completed[0].kind,
            BulkKind::Copy(CopyFormat::Line)
        );
        assert_eq!(
            events.bulk_completed[0].outcome,
            Some(BulkOutcome::Cancelled(BulkFailure::Replaced))
        );
        assert_eq!(
            events.bulk_completed[1].kind,
            BulkKind::Copy(CopyFormat::Code)
        );
        assert_eq!(
            events.bulk_completed[1].outcome,
            Some(BulkOutcome::Completed)
        );
        assert_eq!(events.bulk_completed[1].processed, 1);
        let mut idle = ListingEvents::default();
        drain_events(&mut state, &mut idle);
        assert!(idle.bulk_completed.is_empty());
    }

    #[test]
    fn literal_copy_rejects_disabled_clipboard_and_stale_cohort() {
        let source = Source {
            version: Cell::new(1),
            mutate: false,
        };
        let rig = egui_test_rig::Rig::new([400.0, 300.0]);
        for reason in [BulkFailure::ConfigChanged, BulkFailure::SourceChanged] {
            let mut cfg = ListingConfig::default();
            let mut state = ready(&source);
            if reason == BulkFailure::ConfigChanged {
                cfg.copy_to_clipboard = false;
            } else {
                state.seen_version = Some(0);
            }
            let mut events = ListingEvents::default();
            let output = rig.frame(vec![], |ui| {
                start_literal_copy(ui, &source, &cfg, &mut state, &mut events, "literal");
            });
            assert!(output.copied_text().is_none());
            assert!(events.copied.is_none());
            assert_eq!(events.bulk_completed.len(), 1);
            assert_eq!(
                events.bulk_completed[0].outcome,
                Some(BulkOutcome::Failed(reason))
            );
        }
    }

    #[test]
    fn continued_formats_and_preappend_sizes_match_synchronous_oracle() {
        let source = Source {
            version: Cell::new(1),
            mutate: false,
        };
        let cfg = ListingConfig::default();
        for format in CopyFormat::ALL {
            let mut expected = String::new();
            let mut continued = String::new();
            let mut legacy = CopyWriter::new(format, 4, 23, &mut expected);
            let mut cursor = CopyCursor::default();
            let mut job = new_job(
                &source,
                &cfg,
                Rows::new(std::iter::once(0..5).collect()),
                Phase::Gather {
                    addresses: Vec::new(),
                    seen: HashSet::new(),
                },
                BulkKind::Copy(format),
                BulkStage::Copy,
            );
            for index in 0..5 {
                source.build_line(index, &mut crate::LineBuilder::new(&mut job.line));
                compose_code(&job.line, &cfg, &mut job.code);
                job.addr.clear();
                if let Some(address) = job.line.address {
                    format_address(&job.line.segment, address, cfg.addr_format, &mut job.addr);
                }
                format_bytes(&job.line.bytes, cfg.bytes_max, &mut job.bytes);
                legacy.push(CopyRow {
                    line: &job.line,
                    code: &job.code,
                    addr: &job.addr,
                    bytes: &job.bytes,
                });
                prepare_copy(&mut job, format);
                let predicted = rendered_size(&job, format, cursor, 4, 23, !continued.is_empty());
                let previous = continued.len();
                let mut writer = CopyWriter::resume(format, 4, 23, &mut continued, cursor);
                assert!(writer.push(CopyRow {
                    line: &job.line,
                    code: &job.code,
                    addr: &job.addr,
                    bytes: &job.bytes
                }));
                cursor = writer.cursor();
                assert_eq!(continued.len() - previous, predicted, "{format:?}, {index}");
            }
            assert_eq!(continued, expected, "{format:?}");
        }
    }

    #[test]
    fn one_byte_budget_is_valid_but_address_work_refuses_without_stalling() {
        let source = Source {
            version: Cell::new(1),
            mutate: false,
        };
        let mut cfg = ListingConfig::default();
        cfg.bulk_limits.bytes_per_frame = 1;
        let cfg = cfg.normalized();
        assert_eq!(cfg.bulk_limits.bytes_per_frame, 1);
        let rig = egui_test_rig::Rig::new([400.0, 300.0]);
        let mut state = ready(&source);
        let mut events = ListingEvents::default();
        rig.frame(vec![], |ui| {
            start_gather(ui, &source, &cfg, &mut state, &mut events)
        });
        assert!(state.bulk_job.is_none());
        assert_eq!(
            events.bulk_completed[0].outcome,
            Some(BulkOutcome::Failed(BulkFailure::RowLimit))
        );
        rig.frame(vec![], |ui| {
            start_change(
                ui,
                &source,
                &cfg,
                &mut state,
                &mut events,
                MarkPopup {
                    addresses: vec![0],
                    color_idx: 0,
                    label: String::new(),
                    focus_pending: false,
                },
                false,
            )
        });
        assert!(state.marks.is_empty());
        assert_eq!(events.bulk_completed.len(), 2);
        assert_eq!(
            events.bulk_completed[1].outcome,
            Some(BulkOutcome::Failed(BulkFailure::RowLimit))
        );
    }

    #[test]
    fn callback_version_change_and_stale_request_never_complete() {
        let source = Source {
            version: Cell::new(1),
            mutate: true,
        };
        let cfg = ListingConfig::default();
        let rig = egui_test_rig::Rig::new([400.0, 300.0]);
        let mut state = ready(&source);
        let mut events = ListingEvents::default();
        rig.frame(vec![], |ui| {
            start_copy(ui, &source, &cfg, &mut state, &mut events, CopyFormat::Code)
        });
        assert_eq!(events.copied, None);
        assert_eq!(events.bulk_completed[0].processed, 0);
        assert_eq!(
            events.bulk_completed[0].outcome,
            Some(BulkOutcome::Failed(BulkFailure::SourceChanged))
        );
        rig.frame(vec![], |ui| {
            start_copy(ui, &source, &cfg, &mut state, &mut events, CopyFormat::Code)
        });
        assert_eq!(events.bulk_completed.len(), 2);
        assert_eq!(
            events.bulk_completed[1].outcome,
            Some(BulkOutcome::Failed(BulkFailure::SourceChanged))
        );
    }

    #[test]
    fn workspace_guard_ignores_unused_comment_and_bounds_empty_token_spans() {
        let cfg = ListingConfig::default();
        let mut line = Line::default();
        crate::LineBuilder::new(&mut line)
            .mnemonic("ret")
            .comment(&"x".repeat(4096));
        assert_eq!(copy_input_size(&line, &cfg, CopyFormat::Assembly), 3);
        assert!(copy_input_size(&line, &cfg, CopyFormat::Code) > 4096);
        line.operands
            .extend((0..1000).map(|_| crate::Token::new("", crate::TokenClass::Plain)));
        assert!(copy_input_size(&line, &cfg, CopyFormat::Assembly) > 4096);
    }

    #[test]
    fn direct_popup_caps_and_replaced_events_are_explicit() {
        let source = Source {
            version: Cell::new(1),
            mutate: false,
        };
        let mut cfg = ListingConfig::default();
        cfg.bulk_limits.rows_per_frame = 1;
        cfg.bulk_limits.max_addresses = 1;
        let rig = egui_test_rig::Rig::new([400.0, 300.0]);
        let mut state = ready(&source);
        let mut events = ListingEvents::default();
        rig.frame(vec![], |ui| {
            start_copy(ui, &source, &cfg, &mut state, &mut events, CopyFormat::Code);
            start_change(
                ui,
                &source,
                &cfg,
                &mut state,
                &mut events,
                MarkPopup {
                    addresses: vec![0, 1],
                    color_idx: 0,
                    label: String::new(),
                    focus_pending: false,
                },
                false,
            );
        });
        assert_eq!(events.bulk_completed.len(), 2);
        assert_eq!(
            events.bulk_completed[0].outcome,
            Some(BulkOutcome::Cancelled(BulkFailure::Replaced))
        );
        assert_eq!(
            events.bulk_completed[1].outcome,
            Some(BulkOutcome::Failed(BulkFailure::AddressLimit))
        );
        assert!(state.marks.is_empty());
    }
}
