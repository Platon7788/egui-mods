//! Внешняя маска строк/узлов (`Arc<[bool]>`): сравнение по указателю.
//!
//! Маска неизменяема, её смена узнаётся по `Arc`: тот же указатель — та же
//! маска. Нужна индексу таблицы и плоскому виду дерева.
use std::sync::Arc;

/// Та же ли маска: обе отсутствуют либо один и тот же `Arc`.
#[must_use]
pub fn same_mask(a: Option<&Arc<[bool]>>, b: Option<&Arc<[bool]>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// Идентичность маски в отметках актуальности: `Arc` держится в отметке,
/// поэтому адрес не может быть переиспользован другой маской (нет ABA);
/// сравнение — [`Arc::ptr_eq`].
#[derive(Clone)]
pub struct MaskIdentity(Arc<[bool]>);

impl MaskIdentity {
    /// Запомнить маску.
    #[must_use]
    pub fn new(mask: &Arc<[bool]>) -> Self {
        Self(Arc::clone(mask))
    }
}

impl PartialEq for MaskIdentity {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for MaskIdentity {}

impl std::fmt::Debug for MaskIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "MaskIdentity({:p}, len {})",
            self.0.as_ptr(),
            self.0.len()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_is_pointer_equality_not_content_equality() {
        let a: Arc<[bool]> = Arc::from([true, false]);
        let b: Arc<[bool]> = Arc::from([true, false]);
        assert!(same_mask(None, None));
        assert!(same_mask(Some(&a), Some(&a.clone())));
        assert!(!same_mask(Some(&a), Some(&b)));
        assert!(!same_mask(Some(&a), None));
        assert!(!same_mask(None, Some(&a)));
        assert_eq!(MaskIdentity::new(&a), MaskIdentity::new(&a));
        assert_ne!(MaskIdentity::new(&a), MaskIdentity::new(&b));
    }
}
