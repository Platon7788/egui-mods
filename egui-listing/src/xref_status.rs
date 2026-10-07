//! Явная готовность xref-данных и защищенные ответы на асинхронные запросы.

use crate::types::Xref;
use std::sync::Arc;

/// Быстрый ответ источника о готовности xref-данных, без их построения.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum XrefAvailability {
    /// Совместимый синхронный путь; пустая from-секция дополняется токенами.
    #[default]
    Legacy,
    /// Данные еще не готовы: потребитель получает токен запроса.
    Pending,
    /// Данные готовы; пустой результат подтвержден источником.
    Ready,
}

/// Состояние управляемой панели. Прямой публичный XrefPopup работает без него.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum XrefStatus {
    Loading,
    Ready,
    Error(String),
    Stale,
}

/// Полный ответ: обе секции применяются одной операцией без копирования.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct XrefReply {
    pub to: Vec<Xref>,
    pub from: Vec<Xref>,
}

/// Неподделываемая в безопасном коде принадлежность запросу конкретного
/// ListingState/документа. Клонируйте исходный токен для worker; при сетевом
/// обмене храните его в таблице запросов, не восстанавливайте из чисел.
/// Reset создает новую область; старые токены удерживают прежнюю allocation.
#[derive(Clone)]
pub struct XrefRequestToken {
    scope: Arc<()>,
    address: u64,
    source_version: u64,
    generation: u64,
}

impl XrefRequestToken {
    pub(crate) fn new(scope: Arc<()>, address: u64, source_version: u64, generation: u64) -> Self {
        Self {
            scope,
            address,
            source_version,
            generation,
        }
    }

    #[must_use]
    pub fn address(&self) -> u64 {
        self.address
    }
    #[must_use]
    pub fn source_version(&self) -> u64 {
        self.source_version
    }
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn belongs_to(&self, scope: &Arc<()>) -> bool {
        Arc::ptr_eq(&self.scope, scope)
    }
}

impl PartialEq for XrefRequestToken {
    fn eq(&self, other: &Self) -> bool {
        // Arc<()> сравнивает значения () равными: важна именно allocation.
        Arc::ptr_eq(&self.scope, &other.scope)
            && self.address == other.address
            && self.source_version == other.source_version
            && self.generation == other.generation
    }
}
impl Eq for XrefRequestToken {}

impl std::fmt::Debug for XrefRequestToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("XrefRequestToken")
            .field("address", &self.address)
            .field("source_version", &self.source_version)
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

/// Отказ в создании запроса; счетчик никогда не оборачивается.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XrefRequestError {
    NoPopup,
    GenerationExhausted,
}

/// Ответ не принадлежит текущему активному запросу либо документ изменился.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XrefReplyError {
    ScopeMismatch,
    NoActiveRequest,
    AddressMismatch,
    GenerationMismatch,
    SourceChanged,
}

#[derive(Debug)]
pub(crate) struct ManagedXrefs {
    pub address: u64,
    pub source_version: u64,
    pub status: XrefStatus,
    pub request: Option<XrefRequestToken>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ListingState, XrefPopup};

    fn begin(state: &mut ListingState) -> XrefRequestToken {
        state.begin_xrefs_request(0x1000, "name".into(), 0).unwrap()
    }

    #[test]
    fn identical_numeric_tokens_from_different_states_cannot_cross_panels() {
        let mut a = ListingState::new();
        let mut b = ListingState::new();
        let ta = begin(&mut a);
        let tb = begin(&mut b);
        assert_eq!(
            (ta.address(), ta.source_version(), ta.generation()),
            (tb.address(), tb.source_version(), tb.generation())
        );
        assert_ne!(ta, tb);
        assert_eq!(
            b.apply_xrefs_reply(&ta, 0, Ok(XrefReply::default())),
            Err(XrefReplyError::ScopeMismatch)
        );
        assert_eq!(b.xrefs_request(), Some(&tb));
        assert_eq!(
            b.apply_xrefs_reply(&tb.clone(), 0, Ok(XrefReply::default())),
            Ok(())
        );
        assert_eq!(b.xrefs_status(), Some(&XrefStatus::Ready));
        assert_eq!(
            b.apply_xrefs_reply(&tb, 0, Ok(XrefReply::default())),
            Err(XrefReplyError::NoActiveRequest)
        );
    }

    #[test]
    fn reset_close_reopen_and_address_aba_reject_old_replies() {
        let mut state = ListingState::new();
        let original = begin(&mut state);
        assert!(state.reset_document().is_none());
        let reset = begin(&mut state);
        assert_eq!(reset.generation(), original.generation());
        assert_eq!(
            state.apply_xrefs_reply(&original, 0, Ok(XrefReply::default())),
            Err(XrefReplyError::ScopeMismatch)
        );
        state.close_xrefs();
        assert_eq!(
            state.apply_xrefs_reply(&reset, 0, Ok(XrefReply::default())),
            Err(XrefReplyError::NoActiveRequest)
        );
        let reopened = begin(&mut state);
        assert_eq!(
            state.apply_xrefs_reply(&reset, 0, Ok(XrefReply::default())),
            Err(XrefReplyError::GenerationMismatch)
        );
        state.begin_xrefs_request(0x2000, String::new(), 0).unwrap();
        begin(&mut state);
        assert_eq!(
            state.apply_xrefs_reply(&reopened, 0, Ok(XrefReply::default())),
            Err(XrefReplyError::GenerationMismatch)
        );
    }

    #[test]
    fn source_changes_retire_loading_ready_and_error_states_and_refresh_is_new_request() {
        let mut state = ListingState::new();
        let token = begin(&mut state);
        assert_eq!(
            state.apply_xrefs_reply(&token, 1, Ok(XrefReply::default())),
            Err(XrefReplyError::SourceChanged)
        );
        assert_eq!(state.xrefs_status(), Some(&XrefStatus::Stale));
        assert!(state.xrefs_request().is_none());
        let refreshed = state.refresh_xrefs_request(1).unwrap();
        state
            .apply_xrefs_reply(&refreshed, 1, Err("failed".into()))
            .unwrap();
        assert_eq!(
            state.xrefs_status(),
            Some(&XrefStatus::Error("failed".into()))
        );
        assert_eq!(
            state.apply_xrefs_reply(&refreshed, 1, Ok(XrefReply::default())),
            Err(XrefReplyError::NoActiveRequest)
        );
        state.invalidate_xrefs(2);
        assert_eq!(state.xrefs_status(), Some(&XrefStatus::Stale));
        state.set_xrefs_ready(
            XrefPopup {
                addr: 0x1000,
                title: "ready".into(),
                to: Vec::new(),
                from: Vec::new(),
            },
            2,
        );
        assert_eq!(state.xrefs_status(), Some(&XrefStatus::Ready));
        state.invalidate_xrefs(3);
        assert_eq!(state.xrefs_status(), Some(&XrefStatus::Stale));
    }

    #[test]
    fn direct_legacy_popup_and_different_address_replacement_do_not_accept_managed_reply() {
        let mut state = ListingState::new();
        assert_eq!(
            state.refresh_xrefs_request(0),
            Err(XrefRequestError::NoPopup)
        );
        state.xref_popup = Some(XrefPopup {
            addr: 3,
            title: String::new(),
            to: Vec::new(),
            from: Vec::new(),
        });
        assert!(state.xrefs_status().is_none());
        let token = begin(&mut state);
        state.xref_popup.as_mut().unwrap().addr = 4;
        assert!(state.xrefs_status().is_none());
        assert!(state.xrefs_request().is_none());
        assert_eq!(
            state.apply_xrefs_reply(&token, 0, Ok(XrefReply::default())),
            Err(XrefReplyError::AddressMismatch)
        );
        state.invalidate_xrefs(0);
        assert!(state.xrefs_status().is_none());
    }

    #[test]
    fn replies_transfer_both_sections_and_stale_preserves_last_visible_data() {
        fn send_sync<T: Send + Sync>() {}
        send_sync::<XrefRequestToken>();
        let mut state = ListingState::new();
        let token = begin(&mut state);
        let incoming = crate::Xref {
            addr: 1,
            kind: crate::XrefKind::Call,
            label: "to".into(),
        };
        let outgoing = crate::Xref {
            addr: 2,
            kind: crate::XrefKind::Read,
            label: "from".into(),
        };
        let reply = XrefReply {
            to: vec![incoming],
            from: vec![outgoing],
        };
        state
            .apply_xrefs_reply(&token, 0, Ok(reply.clone()))
            .unwrap();
        assert_eq!(state.xref_popup.as_ref().unwrap().to, reply.to);
        assert_eq!(state.xref_popup.as_ref().unwrap().from, reply.from);
        let refreshed = state.refresh_xrefs_request(1).unwrap();
        assert_eq!(state.xrefs_status(), Some(&XrefStatus::Loading));
        assert_eq!(state.xref_popup.as_ref().unwrap().title, "name");
        assert_eq!(state.xref_popup.as_ref().unwrap().to, reply.to);
        assert_eq!(state.xref_popup.as_ref().unwrap().from, reply.from);
        state
            .apply_xrefs_reply(&refreshed, 1, Err("retry failed".into()))
            .unwrap();
        assert_eq!(state.xref_popup.as_ref().unwrap().to, reply.to);
        assert_eq!(state.xref_popup.as_ref().unwrap().from, reply.from);
        state.invalidate_xrefs(2);
        assert_eq!(state.xrefs_status(), Some(&XrefStatus::Stale));
        assert_eq!(state.xref_popup.as_ref().unwrap().to, reply.to);
        assert_eq!(state.xref_popup.as_ref().unwrap().from, reply.from);
        state.close_overlays();
        assert!(state.xref_popup.is_none());
        assert!(state.xrefs_request().is_none());
        assert!(state.xrefs_status().is_none());
    }
}
