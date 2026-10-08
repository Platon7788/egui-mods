//! Ленивые цвета видимых колсайтов без чтения всех имён при открытии источника.
use std::collections::HashMap;

use prof_core::{Capture, LocationId};

use crate::state::{LocInfo, loc_colors};
use crate::theme::ProfTheme;

/// Хранит только ID и RGBA; не удерживает определения или снимок Capture.
/// Число известных слотов отдельно от числа действительно вычисленных цветов.
#[derive(Debug, Default)]
pub(crate) struct LocationColors {
    known: usize,
    colors: HashMap<LocationId, LocInfo>,
}

impl LocationColors {
    pub(crate) fn len(&self) -> usize {
        self.known
    }

    pub(crate) fn set_len(&mut self, known: usize) {
        self.known = known;
    }

    pub(crate) fn clear(&mut self) {
        self.known = 0;
        self.clear_colors();
    }

    pub(crate) fn clear_colors(&mut self) {
        // Capacity переиспользуется; данные цветов не содержат heap owner.
        self.colors.clear();
    }

    pub(crate) fn get(
        &mut self,
        cap: &Capture,
        theme: &ProfTheme,
        id: LocationId,
    ) -> Option<&LocInfo> {
        let location = cap.location(id)?;
        Some(self.colors.entry(id).or_insert_with(|| {
            let [color, dim, ink, dim_ink] = loc_colors(Some(location), theme);
            LocInfo {
                color,
                dim,
                ink,
                dim_ink,
                #[cfg(test)]
                hay: String::new(),
            }
        }))
    }

    #[cfg(test)]
    pub(crate) fn cached_len(&self) -> usize {
        self.colors.len()
    }

    #[cfg(test)]
    pub(crate) fn capacity(&self) -> usize {
        self.colors.capacity()
    }
}
