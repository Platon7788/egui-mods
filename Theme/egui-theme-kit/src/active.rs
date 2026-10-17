//! Активная тема приложения: один объект на «выбрать → применить →
//! переключить».
//!
//! Без него хост повторяет одно и то же: найти пак по id из настроек,
//! применить `Visuals`, загрузить холст, собрать темы виджетов и при смене
//! пака не забыть ни один из шагов. [`ActiveTheme`] держит всё вместе и
//! переключается на лету, без перезапуска: прежняя текстура холста
//! освобождается (её `TextureHandle` уходит вместе со старым холстом), темы
//! виджетов пересобираются из новой палитры, перерисовка запрашивается
//! ровно один раз и только при реальной смене пака.
//!
//! Работает с любым циклом: eframe или свой winit + wgpu — нужен только
//! `egui::Context`.

use std::sync::Arc;

use egui_theme::{ThemePack, ThemePalette};

#[cfg(feature = "canvas")]
use egui_theme::Canvas;

use crate::widgets::WidgetThemes;

/// Правки потребителя поверх мостов ([`ActiveTheme::with_overrides`]).
type OverrideFn = dyn Fn(&ThemePalette, &mut WidgetThemes) + Send + Sync + 'static;

#[derive(Clone)]
struct Overrides(Arc<OverrideFn>);

impl std::fmt::Debug for Overrides {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Overrides(..)")
    }
}

/// Пак, применённый к контексту, его холст и темы виджетов.
///
/// ```no_run
/// # fn demo(ctx: &egui::Context, saved_id: Option<&str>) {
/// // Старт: id из настроек (неизвестный или `None` — пак по умолчанию).
/// let mut theme = egui_theme_kit::ActiveTheme::restore(ctx, saved_id);
///
/// // Каждый кадр: переключатель в меню, холст, виджеты.
/// # let ui: &mut egui::Ui = todo!();
/// ui.menu_button("Theme", |ui| {
///     if theme.picker(ui) {
///         // settings.theme_id = theme.id().to_owned();
///     }
/// });
/// # }
/// ```
#[derive(Debug)]
pub struct ActiveTheme {
    pack: &'static ThemePack,
    widgets: WidgetThemes,
    overrides: Option<Overrides>,
    #[cfg(feature = "canvas")]
    canvas: Option<Canvas>,
    #[cfg(feature = "canvas")]
    canvas_error: Option<String>,
    /// Куда класть тему значков при каждой пересборке тем виджетов.
    #[cfg(feature = "icons")]
    ctx: egui::Context,
}

impl ActiveTheme {
    /// Применить `pack` к контексту и подготовить холст и темы виджетов.
    pub fn new(ctx: &egui::Context, pack: &'static ThemePack) -> Self {
        pack.apply(ctx);
        let mut this = Self {
            pack,
            widgets: WidgetThemes::from_palette(&pack.palette),
            overrides: None,
            #[cfg(feature = "canvas")]
            canvas: None,
            #[cfg(feature = "canvas")]
            canvas_error: None,
            #[cfg(feature = "icons")]
            ctx: ctx.clone(),
        };
        #[cfg(feature = "icons")]
        this.widgets.icons.install(ctx);
        this.load_canvas(ctx);
        this
    }

    /// Восстановить выбор из настроек: пак с сохранённым id, иначе
    /// [`crate::default_pack`].
    ///
    /// # Panics
    /// Если kit собран без единого пака (см. [`crate::default_pack`]).
    pub fn restore(ctx: &egui::Context, saved_id: Option<&str>) -> Self {
        Self::new(ctx, crate::by_id_or_default(saved_id))
    }

    /// Правки потребителя поверх мостов: `f` вызывается с палитрой текущего
    /// пака и свежесобранными [`WidgetThemes`] сразу и **после каждой
    /// пересборки** тем виджетов — при [`Self::switch`] / `switch_to_id` /
    /// [`Self::toggle_dark_light`] и в [`Self::picker`]. Для восстановления из
    /// настроек цепочка та же: `ActiveTheme::restore(ctx, id).with_overrides(f)`.
    /// Так шапка таблицы на `well`, шрифт, `seam` или `dot_dirty` живут в одной
    /// функции и не теряются при смене пака. `Visuals` правки не касаются
    /// (для них — `egui_theme::style_onto` на своей стороне).
    ///
    /// `f` — любое замыкание `Fn + Send + Sync + 'static` (может захватывать
    /// настройки хоста, например `Arc<AtomicBool>` «компактный режим»).
    /// Повторный вызов заменяет прежнюю функцию ([`Self::set_overrides`] — то
    /// же без `self`-цепочки). Изменился захваченный параметр — вызовите
    /// [`Self::refresh_widgets`]. Тот же пак (no-op [`Self::switch`]) темы не
    /// пересобирает.
    ///
    /// **Вложенные темы.** `WidgetThemes` строит `w.tabs` мостом
    /// [`crate::widgets::tab_theme_for`] с `TabControlConfig::default()`, а тема дока несёт свою
    /// копию: `w.dock.tabs` (при включённой `dock`).
    /// Хост с `TabControlConfig::compact()` (цветная заливка) должен
    /// переопределить **обе** копии, иначе дочерние ленты останутся с
    /// «IDE»-парой:
    ///
    /// ```ignore
    /// let cfg = egui_tabs::TabControlConfig::compact();
    /// let theme = ActiveTheme::restore(ctx, saved).with_overrides(move |p, w| {
    ///     let t = egui_theme_kit::widgets::tab_theme_for(p, &cfg);
    ///     w.tabs = t.clone();
    ///     w.dock.tabs = t;         // feature "dock"
    /// });
    /// ```
    ///
    /// ```no_run
    /// # fn demo(ctx: &egui::Context) {
    /// use egui_theme::ThemePalette;
    /// use egui_theme_kit::{ActiveTheme, widgets::WidgetThemes};
    /// fn tweak(_p: &ThemePalette, _w: &mut WidgetThemes) {
    ///     // например: #[cfg(feature = "tabs")] _w.tabs.dot_dirty = ...;
    /// }
    /// let theme = ActiveTheme::restore(ctx, None).with_overrides(tweak);
    /// # let _ = theme;
    /// # }
    /// ```
    #[must_use]
    pub fn with_overrides(
        mut self,
        f: impl Fn(&ThemePalette, &mut WidgetThemes) + Send + Sync + 'static,
    ) -> Self {
        self.set_overrides(f);
        self
    }

    /// То же, что [`Self::with_overrides`], на месте: заменяет правки и
    /// сразу пересобирает темы виджетов.
    pub fn set_overrides(
        &mut self,
        f: impl Fn(&ThemePalette, &mut WidgetThemes) + Send + Sync + 'static,
    ) {
        self.overrides = Some(Overrides(Arc::new(f)));
        self.rebuild_widgets();
    }

    /// Пересобрать темы виджетов из палитры пака и заново наложить правки —
    /// когда поменялась настройка хоста, которую читают правки. Стиль
    /// `egui` (`Visuals`) и холст не трогает; перерисовку не запрашивает.
    pub fn refresh_widgets(&mut self) {
        self.rebuild_widgets();
    }

    /// Пересобрать темы виджетов из палитры пака и наложить правки.
    fn rebuild_widgets(&mut self) {
        self.widgets = WidgetThemes::from_palette(&self.pack.palette);
        if let Some(f) = &self.overrides {
            (f.0)(&self.pack.palette, &mut self.widgets);
        }
        // Значки читают цвета ролей из контекста: правки и смена пака
        // доходят до них без перерисовки по просьбе хоста.
        #[cfg(feature = "icons")]
        self.widgets.icons.install(&self.ctx);
    }

    /// Текущий пак.
    #[must_use]
    pub fn pack(&self) -> &'static ThemePack {
        self.pack
    }

    /// Id текущего пака — это и сохраняйте в настройках (строка стабильна
    /// между версиями; восстановление — [`Self::restore`]).
    #[must_use]
    pub fn id(&self) -> &'static str {
        self.pack.id
    }

    /// Палитра текущего пака.
    #[must_use]
    pub fn palette(&self) -> &ThemePalette {
        &self.pack.palette
    }

    #[must_use]
    pub fn is_dark(&self) -> bool {
        self.pack.palette.is_dark
    }

    /// Смысловые токены текущего пака (категории, `special`) — см.
    /// [`crate::semantic_of`].
    #[must_use]
    pub fn semantic(&self) -> egui_theme::SemanticTokens {
        crate::semantic_of(self.pack)
    }

    /// Темы всех включённых мостов из текущей палитры.
    #[must_use]
    pub fn widgets(&self) -> &WidgetThemes {
        &self.widgets
    }

    /// Переключиться на `pack`. Тот же пак — ничего не делает и возвращает
    /// `false` (ни применения стиля, ни перезагрузки текстуры, ни
    /// перерисовки). Иначе применяет палитру, меняет холст (прежняя
    /// текстура освобождается), пересобирает темы виджетов и один раз
    /// запрашивает перерисовку.
    pub fn switch(&mut self, ctx: &egui::Context, pack: &'static ThemePack) -> bool {
        if *pack == *self.pack {
            return false;
        }
        self.pack = pack;
        pack.apply(ctx);
        self.rebuild_widgets();
        self.load_canvas(ctx);
        ctx.request_repaint();
        true
    }

    /// Переключиться по id. Неизвестный id — `false`, тема не меняется.
    pub fn switch_to_id(&mut self, ctx: &egui::Context, id: &str) -> bool {
        crate::by_id(id).is_some_and(|p| self.switch(ctx, p))
    }

    /// Переключиться на первый пак противоположной светлоты (тёмный ↔
    /// светлый). `false`, если такого пака в сборке нет.
    pub fn toggle_dark_light(&mut self, ctx: &egui::Context) -> bool {
        crate::opposite(self.pack).is_some_and(|p| self.switch(ctx, p))
    }

    /// Переключатель тем: по `selectable_label` на каждый пак из
    /// [`crate::packs`]. Возвращает `true`, если тема сменилась (пора
    /// сохранить [`Self::id`]). Годится в `ui.menu_button` и в панель.
    pub fn picker(&mut self, ui: &mut egui::Ui) -> bool {
        let mut chosen = None;
        for &pack in crate::packs() {
            if ui.selectable_label(pack == self.pack, pack.name).clicked() {
                chosen = Some(pack);
            }
        }
        chosen.is_some_and(|p| self.switch(ui.ctx(), p))
    }

    /// Холст текущего пака, если он есть и загрузился.
    #[cfg(feature = "canvas")]
    #[must_use]
    pub fn canvas(&self) -> Option<&Canvas> {
        self.canvas.as_ref()
    }

    /// Ошибка декодирования холста текущего пака.
    #[cfg(feature = "canvas")]
    #[must_use]
    pub fn canvas_error(&self) -> Option<&str> {
        self.canvas_error.as_deref()
    }

    /// Нарисовать холст 1:1 на `rect`; без холста — залить `ground`.
    #[cfg(feature = "canvas")]
    pub fn paint_backdrop(&self, painter: &egui::Painter, rect: egui::Rect) {
        match &self.canvas {
            Some(c) => c.paint(painter, rect),
            None => {
                painter.rect_filled(rect, 0.0, self.pack.palette.ground.to_color32());
            }
        }
    }

    #[cfg(feature = "canvas")]
    fn load_canvas(&mut self, ctx: &egui::Context) {
        // Старый холст уходит до загрузки нового: две картинки паков
        // (Day Rider — 1920×1200) не живут одновременно.
        self.canvas = None;
        self.canvas_error = None;
        match Canvas::from_pack(ctx, self.pack) {
            Some(Ok(c)) => self.canvas = Some(c),
            Some(Err(e)) => self.canvas_error = Some(e),
            None => {}
        }
    }

    #[cfg(not(feature = "canvas"))]
    #[allow(clippy::unused_self)]
    fn load_canvas(&mut self, _ctx: &egui::Context) {}
}

#[cfg(all(
    test,
    any(
        feature = "night-rider",
        feature = "dark-outlet",
        feature = "slate-rider",
        feature = "day-rider"
    )
))]
mod tests {
    use super::*;

    /// Кадр без ввода; дельты текстур возвращаются, чтобы проверить
    /// освобождение, и очищаются (иначе `TexturesDelta::drop` паникует).
    fn frame(ctx: &egui::Context, mut f: impl FnMut(&mut egui::Ui)) -> Vec<egui::TextureId> {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| f(ui));
        let freed = std::mem::take(&mut out.textures_delta.free)
            .into_iter()
            .collect();
        out.drop_without_applying_deltas();
        freed
    }

    /// Прогнать пустые кадры, пока egui не перестанет просить перерисовку
    /// (первые кадры он просит сам: раскладка, загрузка шрифтов).
    fn settle(ctx: &egui::Context) {
        for _ in 0..10 {
            frame(ctx, |_| {});
            if !ctx.has_requested_repaint() {
                return;
            }
        }
        panic!("egui не успокоился за 10 кадров");
    }

    fn textures(ctx: &egui::Context) -> usize {
        ctx.tex_manager().read().num_allocated()
    }

    #[test]
    fn restore_falls_back_to_default() {
        let ctx = egui::Context::default();
        let t = ActiveTheme::restore(&ctx, Some("нет-такого"));
        assert_eq!(t.id(), crate::default_pack().id);
        let t = ActiveTheme::restore(&ctx, None);
        assert_eq!(t.id(), crate::default_pack().id);
        for p in crate::packs() {
            assert_eq!(ActiveTheme::restore(&ctx, Some(p.id)).id(), p.id);
        }
    }

    #[test]
    fn switching_applies_palette_and_widgets() {
        let ctx = egui::Context::default();
        let mut t = ActiveTheme::new(&ctx, crate::default_pack());
        for &p in crate::packs() {
            t.switch(&ctx, p);
            assert_eq!(t.pack(), p);
            assert_eq!(ctx.global_style().visuals, p.visuals());
            assert_eq!(ctx.theme() == egui::Theme::Dark, p.is_dark());
            assert_eq!(
                format!("{:?}", t.widgets()),
                format!("{:?}", WidgetThemes::from_palette(&p.palette))
            );
        }
        assert!(!t.switch_to_id(&ctx, "нет-такого"));
    }

    #[test]
    fn overrides_survive_pack_switch() {
        use std::sync::Mutex;
        // Видимые снаружи следы вызова: палитра, с которой звали последний раз.
        static SEEN: Mutex<Vec<bool>> = Mutex::new(Vec::new());
        fn tweak(p: &ThemePalette, _w: &mut WidgetThemes) {
            SEEN.lock().expect("lock").push(p.is_dark);
            #[cfg(feature = "tabs")]
            {
                _w.tabs.dot_dirty = egui::Color32::from_rgb(1, 2, 3);
            }
        }
        let ctx = egui::Context::default();
        let packs = crate::packs();
        let mut t = ActiveTheme::new(&ctx, packs[0]).with_overrides(tweak);
        let n = |k: usize| assert_eq!(SEEN.lock().expect("lock").len(), k);
        n(1); // сразу после with_overrides
        for &p in packs.iter().skip(1) {
            let before = SEEN.lock().expect("lock").len();
            assert!(t.switch(&ctx, p));
            n(before + 1);
            assert_eq!(SEEN.lock().expect("lock").last(), Some(&p.is_dark()));
            #[cfg(feature = "tabs")]
            assert_eq!(t.widgets().tabs.dot_dirty, egui::Color32::from_rgb(1, 2, 3));
        }
        // Тот же пак — без пересборки и без вызова.
        let before = SEEN.lock().expect("lock").len();
        assert!(!t.switch(&ctx, t.pack()));
        n(before);
        // Переключение светлый ↔ тёмный тоже применяет правки.
        #[cfg(all(feature = "night-rider", feature = "day-rider"))]
        {
            assert!(t.toggle_dark_light(&ctx));
            n(before + 1);
        }
    }

    /// Замыкание с захваченным состоянием хоста: `refresh_widgets` применяет
    /// новое значение без смены пака, `set_overrides` заменяет правки.
    #[cfg(feature = "tabs")]
    #[test]
    fn closure_overrides_refresh_and_set() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicU8, Ordering};
        let ctx = egui::Context::default();
        let level = Arc::new(AtomicU8::new(10));
        let cap = Arc::clone(&level);
        let mut t = ActiveTheme::new(&ctx, crate::packs()[0]).with_overrides(move |_p, w| {
            w.tabs.dot_dirty = egui::Color32::from_gray(cap.load(Ordering::Relaxed));
        });
        assert_eq!(t.widgets().tabs.dot_dirty, egui::Color32::from_gray(10));
        level.store(77, Ordering::Relaxed);
        // До `refresh_widgets` темы прежние.
        assert_eq!(t.widgets().tabs.dot_dirty, egui::Color32::from_gray(10));
        t.refresh_widgets();
        assert_eq!(t.widgets().tabs.dot_dirty, egui::Color32::from_gray(77));
        t.set_overrides(|_p, w| w.tabs.dot_dirty = egui::Color32::from_gray(5));
        assert_eq!(t.widgets().tabs.dot_dirty, egui::Color32::from_gray(5));
        // Правки живут при смене пака.
        if let Some(&other) = crate::packs().get(1) {
            assert!(t.switch(&ctx, other));
            assert_eq!(t.widgets().tabs.dot_dirty, egui::Color32::from_gray(5));
        }
    }

    #[test]
    fn same_pack_is_a_no_op() {
        let ctx = egui::Context::default();
        let pack = crate::default_pack();
        let mut t = ActiveTheme::new(&ctx, pack);
        settle(&ctx);
        let before = textures(&ctx);
        #[cfg(feature = "canvas")]
        let tex = t.canvas().map(|c| c.texture().id());
        assert!(!t.switch(&ctx, pack));
        assert!(!t.switch_to_id(&ctx, pack.id));
        assert_eq!(textures(&ctx), before);
        #[cfg(feature = "canvas")]
        assert_eq!(
            t.canvas().map(|c| c.texture().id()),
            tex,
            "холст не перезагружен"
        );
        assert!(!ctx.has_requested_repaint(), "лишняя перерисовка");
    }

    #[cfg(feature = "canvas")]
    #[test]
    fn repeated_switching_does_not_leak_textures() {
        let ctx = egui::Context::default();
        let packs = crate::packs();
        let mut t = ActiveTheme::new(&ctx, packs[0]);
        frame(&ctx, |_| {});
        let base = textures(&ctx);
        for i in 1..=3 * packs.len() {
            let next = packs[i % packs.len()];
            let old = t.canvas().map(|c| c.texture().id());
            let mut changed = false;
            let freed = frame(&ctx, |ui| changed = t.switch(ui.ctx(), next));
            if changed && let Some(old) = old {
                assert!(freed.contains(&old), "старая текстура холста освобождена");
            }
            // Число текстур не растёт: ровно одна текстура холста (или ни
            // одной, если у пака его нет).
            let with_canvas = usize::from(t.canvas().is_some());
            let had_canvas = usize::from(packs[0].canvas_png.is_some());
            assert_eq!(textures(&ctx), base - had_canvas + with_canvas);
        }
    }

    #[test]
    fn real_switch_requests_one_repaint() {
        let packs = crate::packs();
        if packs.len() < 2 {
            return;
        }
        let ctx = egui::Context::default();
        let mut t = ActiveTheme::new(&ctx, packs[0]);
        settle(&ctx);
        assert!(t.switch(&ctx, packs[1]));
        assert!(ctx.has_requested_repaint());
    }

    #[cfg(all(feature = "night-rider", feature = "day-rider"))]
    #[test]
    fn toggle_dark_light_flips_lightness() {
        let ctx = egui::Context::default();
        let mut t = ActiveTheme::new(&ctx, crate::first_dark().expect("тёмный"));
        assert!(t.toggle_dark_light(&ctx));
        assert!(!t.is_dark());
        assert!(t.toggle_dark_light(&ctx));
        assert!(t.is_dark());
    }
}
