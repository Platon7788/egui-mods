//! События томов (`WM_DEVICECHANGE` с `DBT_DEVTYP_VOLUME`) для `HostApp::on_volume`.
//! Чистая логика без Win32: разбор полей `DEV_BROADCAST_VOLUME` приходит
//! аргументами, поэтому проверяется модульными тестами.

/// Биты `A..=Z` маски дисков.
const LETTERS: u32 = (1 << 26) - 1;

/// Набор букв дисков (бит 0 — `A`, бит 25 — `Z`), как `dbcv_unitmask`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Drives(u32);

impl Drives {
    /// Из маски `dbcv_unitmask`; биты выше `Z` отбрасываются.
    pub fn from_mask(mask: u32) -> Self {
        Self(mask & LETTERS)
    }

    /// Из букв дисков (регистр не важен; не буквы пропускаются).
    pub fn from_letters(letters: impl IntoIterator<Item = char>) -> Self {
        letters.into_iter().fold(Self(0), |d, l| {
            let u = l.to_ascii_uppercase();
            if u.is_ascii_uppercase() {
                Self(d.0 | 1 << (u as u32 - 'A' as u32))
            } else {
                d
            }
        })
    }

    /// Битовая маска (бит 0 — `A`).
    pub fn mask(self) -> u32 {
        self.0
    }

    /// Есть ли диск с этой буквой (без учёта регистра); не буква — `false`.
    pub fn contains(self, letter: char) -> bool {
        let l = letter.to_ascii_uppercase();
        l.is_ascii_uppercase() && self.0 & (1 << (l as u32 - 'A' as u32)) != 0
    }

    /// Нет ни одной буквы.
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Буквы по возрастанию, заглавные.
    pub fn iter(self) -> impl Iterator<Item = char> {
        (0..26u8)
            .filter(move |i| self.0 & (1 << i) != 0)
            .map(|i| char::from(b'A' + i))
    }
}

/// Что случилось с томом.
///
/// Порядок событий для одного съёма не гарантирован и не обязательно полон:
/// после `RemovePending` может прийти `RemoveCancelled` (если это был
/// запрос `DBT_DEVICEQUERYREMOVE`, который кто-то отклонил) или `Removed`;
/// `Removed` может прийти и без предшествующего `RemovePending` (система
/// вправе снять устройство без запроса).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum VolumeKind {
    /// Том появился и доступен (`DBT_DEVICEARRIVAL`).
    Arrived,
    /// Съём запрошен или неизбежен: `DBT_DEVICEQUERYREMOVE` (отменяемый:
    /// дальше возможен `RemoveCancelled`) либо `DBT_DEVICEREMOVEPENDING`
    /// (окончательный, отказать нельзя). Различить их по этому значению
    /// нельзя; приложению пора закрыть свои дескрипторы.
    RemovePending,
    /// Запрошенный съём отменён (`DBT_DEVICEQUERYREMOVEFAILED`): дескрипторы
    /// можно открыть заново.
    RemoveCancelled,
    /// Том исчез (`DBT_DEVICEREMOVECOMPLETE`).
    Removed,
}

/// Изменение тома, доставляемое `HostApp::on_volume`. Создаётся хостом;
/// тестам приложения — `VolumeChange::new` (структура `#[non_exhaustive]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct VolumeChange {
    pub kind: VolumeKind,
    /// Затронутые буквы дисков (может быть несколько в одном сообщении).
    pub drives: Drives,
    /// Сетевой том (`DBTF_NET`).
    pub network: bool,
}

impl VolumeChange {
    /// Для тестов приложений (`testing::Harness::volume_change`).
    pub fn new(kind: VolumeKind, drives: Drives, network: bool) -> Self {
        Self {
            kind,
            drives,
            network,
        }
    }
}

/// Разбор `WM_DEVICECHANGE`: `wparam` — событие, остальное — поля
/// `DEV_BROADCAST_VOLUME`, уже прочитанные из `lParam`. `None` — не наше
/// (другое событие, не том, пустая маска).
pub(crate) fn decode_volume(
    wparam: usize,
    devtype: u32,
    unitmask: u32,
    flags: u16,
) -> Option<VolumeChange> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DBT_DEVICEARRIVAL, DBT_DEVICEQUERYREMOVE, DBT_DEVICEQUERYREMOVEFAILED,
        DBT_DEVICEREMOVECOMPLETE, DBT_DEVICEREMOVEPENDING, DBT_DEVTYP_VOLUME, DBTF_NET,
    };
    if devtype != DBT_DEVTYP_VOLUME {
        return None;
    }
    let kind = match u32::try_from(wparam).ok()? {
        DBT_DEVICEARRIVAL => VolumeKind::Arrived,
        DBT_DEVICEQUERYREMOVE | DBT_DEVICEREMOVEPENDING => VolumeKind::RemovePending,
        DBT_DEVICEQUERYREMOVEFAILED => VolumeKind::RemoveCancelled,
        DBT_DEVICEREMOVECOMPLETE => VolumeKind::Removed,
        _ => return None,
    };
    let drives = Drives::from_mask(unitmask);
    (!drives.is_empty()).then_some(VolumeChange {
        kind,
        drives,
        network: flags & DBTF_NET != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DBT_DEVICEARRIVAL, DBT_DEVICEQUERYREMOVE, DBT_DEVICEQUERYREMOVEFAILED,
        DBT_DEVICEREMOVECOMPLETE, DBT_DEVICEREMOVEPENDING, DBT_DEVTYP_VOLUME, DBTF_MEDIA, DBTF_NET,
    };

    fn dec(w: u32, devtype: u32, mask: u32, flags: u16) -> Option<VolumeChange> {
        decode_volume(w as usize, devtype, mask, flags)
    }

    #[test]
    fn drives_follow_the_unit_mask() {
        let d = Drives::from_mask(0b101 | (1 << 25));
        assert_eq!(d.iter().collect::<Vec<_>>(), ['A', 'C', 'Z']);
        assert!(d.contains('c') && d.contains('C') && !d.contains('B'));
        assert!(!d.contains('1') && !d.contains('я'));
        assert!(!d.is_empty());
        assert!(Drives::from_mask(0).is_empty());
    }

    #[test]
    fn drives_from_letters_ignores_case_and_non_letters() {
        let d = Drives::from_letters(['c', 'E', '1', 'я', 'c']);
        assert_eq!(d.iter().collect::<Vec<_>>(), ['C', 'E']);
        assert_eq!(d, Drives::from_mask(0b10100));
    }

    #[test]
    fn drives_drop_bits_above_z() {
        let d = Drives::from_mask(1 << 26 | 1 << 31);
        assert!(d.is_empty(), "биты 26..31 не буквы");
        assert_eq!(Drives::from_mask(0xFFFF_FFFF).iter().count(), 26);
    }

    #[test]
    fn arrival_of_a_volume_decodes_drives_and_network_flag() {
        let c = dec(DBT_DEVICEARRIVAL, DBT_DEVTYP_VOLUME, 1 << 4, 0).unwrap();
        assert_eq!(c.kind, VolumeKind::Arrived);
        assert_eq!(c.drives.iter().collect::<Vec<_>>(), ['E']);
        assert!(!c.network);
        let n = dec(DBT_DEVICEARRIVAL, DBT_DEVTYP_VOLUME, 1 << 25, DBTF_NET).unwrap();
        assert!(n.network);
        let m = dec(DBT_DEVICEARRIVAL, DBT_DEVTYP_VOLUME, 1 << 3, DBTF_MEDIA).unwrap();
        assert!(!m.network, "DBTF_MEDIA — не сеть");
        let both = dec(
            DBT_DEVICEARRIVAL,
            DBT_DEVTYP_VOLUME,
            1,
            DBTF_NET | DBTF_MEDIA,
        )
        .unwrap();
        assert!(both.network);
    }

    #[test]
    fn every_documented_removal_event_maps_to_a_kind() {
        let k = |w| dec(w, DBT_DEVTYP_VOLUME, 1 << 6, 0).map(|c| c.kind);
        assert_eq!(k(DBT_DEVICEQUERYREMOVE), Some(VolumeKind::RemovePending));
        assert_eq!(k(DBT_DEVICEREMOVEPENDING), Some(VolumeKind::RemovePending));
        assert_eq!(
            k(DBT_DEVICEQUERYREMOVEFAILED),
            Some(VolumeKind::RemoveCancelled)
        );
        assert_eq!(k(DBT_DEVICEREMOVECOMPLETE), Some(VolumeKind::Removed));
    }

    #[test]
    fn other_events_other_device_types_and_empty_masks_are_ignored() {
        // DBT_DEVNODES_CHANGED, DBT_CONFIGCHANGED, DBT_CUSTOMEVENT.
        for w in [0x0007, 0x0018, 0x8006, 0] {
            assert_eq!(dec(w, DBT_DEVTYP_VOLUME, 1, 0), None, "wparam {w:#x}");
        }
        // DBT_DEVTYP_DEVICEINTERFACE (5), DBT_DEVTYP_HANDLE (6), PORT (3).
        for t in [3, 5, 6] {
            assert_eq!(dec(DBT_DEVICEARRIVAL, t, 1, 0), None, "devtype {t}");
        }
        assert_eq!(dec(DBT_DEVICEARRIVAL, DBT_DEVTYP_VOLUME, 0, 0), None);
        assert_eq!(
            dec(DBT_DEVICEARRIVAL, DBT_DEVTYP_VOLUME, 1 << 27, 0),
            None,
            "после отбрасывания старших битов маска пуста"
        );
    }

    #[test]
    // Старших битов у wparam нет, где usize — 32 бита.
    #[cfg(target_pointer_width = "64")]
    fn wparam_is_compared_in_full_width() {
        // Старшие биты wparam не должны обрезаться до совпадения.
        let w = (1usize << 32) | DBT_DEVICEARRIVAL as usize;
        assert_eq!(decode_volume(w, DBT_DEVTYP_VOLUME, 1, 0), None);
    }
}
