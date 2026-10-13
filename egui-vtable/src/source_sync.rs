//! Единственное применение сертификата FIFO к пользовательским intents.
use crate::{CellEditInterruptionReason, TableSource, TableState};
/// Причина явного сброса source identity; черновик сохраняется.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceResetReason {
    IdentityChanged,
    InvalidWindow,
    NonMonotonicWindow,
}
/// Синхронизация источника за кадр. Позиционная маска после eviction
/// fail-closed до явного set_row_mask; это не скрытая смена её identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceSync {
    Reset(SourceResetReason),
    Fifo {
        appended: u64,
        evicted: u64,
        mask_requires_remap: bool,
    },
}
impl TableState {
    pub(crate) fn prepare_source<S: TableSource + ?Sized>(&mut self, rows: &S) {
        let identity = rows.source_id();
        if self.source_bound && self.source_identity != identity {
            self.reset_source(SourceResetReason::IdentityChanged);
        }
        self.source_bound = true;
        self.source_identity = identity;
        let next = rows.fifo_window();
        if let Some(next) = next {
            if next.checked_len() != Some(rows.len()) || identity != Some(next.source_id) {
                self.reset_source(SourceResetReason::InvalidWindow);
                self.fifo_window = None;
                return;
            }
            if let Some(old) = self.fifo_window {
                if old.source_id != next.source_id
                    || next.first_sequence < old.first_sequence
                    || next.next_sequence < old.next_sequence
                {
                    self.reset_source(SourceResetReason::NonMonotonicWindow);
                } else {
                    let evicted = next.first_sequence - old.first_sequence;
                    let appended = next.next_sequence - old.next_sequence;
                    let prefix = usize::try_from(evicted)
                        .unwrap_or(usize::MAX)
                        .min(old.checked_len().unwrap_or(0));
                    let mask_requires_remap = prefix > 0 && self.row_mask.is_some();
                    if prefix > 0 {
                        self.shift_fifo_intents(prefix);
                        if mask_requires_remap {
                            self.row_mask = Some(std::sync::Arc::from([]));
                            self.index.invalidate();
                        }
                    }
                    if next.content_revision != old.content_revision {
                        self.index.invalidate();
                    }
                    if evicted > 0 || appended > 0 {
                        self.queue_source_sync(SourceSync::Fifo {
                            appended,
                            evicted,
                            mask_requires_remap,
                        });
                    }
                }
            }
            self.fifo_window = Some(next);
        } else if self.fifo_window.take().is_some() {
            self.reset_source(SourceResetReason::InvalidWindow);
        }
    }
    fn reset_source(&mut self, reason: SourceResetReason) {
        self.interrupt_edit(CellEditInterruptionReason::IdentityChanged);
        self.selection.clear();
        self.cursor = None;
        self.cursor_disp = None;
        self.scroll_row = 0.0;
        self.scroll_to = None;
        self.scroll_anchor = None;
        self.sel_keys.clear();
        self.cursor_key = None;
        self.sel_keys_gen = None;
        self.seen_version = None;
        self.last_row_count = 0;
        self.at_bottom = false;
        if self.row_mask.is_some() {
            self.row_mask = Some(std::sync::Arc::from([]));
        }
        self.index.invalidate();
        self.fifo_window = None;
        self.pending_source_sync = Some(SourceSync::Reset(reason));
    }
    fn shift_fifo_intents(&mut self, prefix: usize) {
        // В FIFO-filter view удалённая верхняя строка означает, что весь
        // предшествующий visible-префикс тоже ушёл. Старое display-число
        // нельзя оставить: большой входящий хвост уже заполнит viewport.
        let top = self.scroll_row.max(0.0).floor() as usize;
        let deleted_fifo_top = matches!(self.index.view_ref(), crate::index::ViewRef::Fifo(..))
            && self
                .scroll_anchor
                .or_else(|| {
                    if self.index.is_invalidated() {
                        None
                    } else {
                        self.index.view_ref().get(top)
                    }
                })
                .is_some_and(|src| src < prefix);
        if deleted_fifo_top {
            self.scroll_row = self.scroll_row.max(0.0).fract();
            self.scroll_anchor = None;
        } else {
            self.shift_scroll_for_eviction(|top| top.min(prefix), |src| src.checked_sub(prefix));
        }
        self.selection.retain_prefix_shift(prefix);
        self.cursor = self.cursor.and_then(|i| i.checked_sub(prefix));
        self.cursor_disp = None;
        // Удерживаемый черновик (ещё не забранный `take_edit_draft`) едет вместе
        // со своей строкой; у выселенной строки индекс остаётся прежним —
        // identity несёт `key` (sequence). До `remap_editor`: черновик, который
        // он сам создаст для выселенной строки, сдвигать нельзя.
        if let Some(draft) = self.pending_edit.as_mut()
            && let Some(row) = draft.row.checked_sub(prefix)
        {
            draft.row = row;
        }
        self.remap_editor(|i| i.checked_sub(prefix));
        self.scroll_to = self.scroll_to.and_then(|i| i.checked_sub(prefix));
        self.last_row_count = self.last_row_count.saturating_sub(prefix);
        self.sel_keys.clear();
        self.sel_keys_gen = None;
    }
    fn queue_source_sync(&mut self, next: SourceSync) {
        self.pending_source_sync = Some(match (self.pending_source_sync, next) {
            (Some(SourceSync::Reset(reason)), _) => SourceSync::Reset(reason),
            (
                Some(SourceSync::Fifo {
                    appended: a,
                    evicted: e,
                    mask_requires_remap: m,
                }),
                SourceSync::Fifo {
                    appended,
                    evicted,
                    mask_requires_remap,
                },
            ) => SourceSync::Fifo {
                appended: a.saturating_add(appended),
                evicted: e.saturating_add(evicted),
                mask_requires_remap: m || mask_requires_remap,
            },
            (_, next) => next,
        });
    }
}
