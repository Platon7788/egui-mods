//! Кадр окна: ввод, согласованная геометрия, содержимое и сохранение.

use super::*;

/// Что пользователь изменил в этом кадре — сохраняется только это:
/// перетаскивание не фиксирует ширину, урезанную под маленький экран, а
/// `auto_height` не трогает ничего, кроме высоты.
#[derive(Default)]
struct Effects {
    moved: bool,
    resized_by_user: bool,
    resized_axes: egui::Vec2b,
    reset_size: bool,
    auto_h: Option<f32>,
    close_clicked: bool,
    /// Пользователь свернул / развернул / восстановил окно.
    toggled: bool,
    /// Окно закрыто × или Esc в этом кадре.
    closed: bool,
}

impl<'a> WindowPanel<'a> {
    /// Показать. `content` рисует произвольное содержимое внутри окна.
    /// Если `.open(&mut bool)` был вызван и bool == false — окно не рисуется.
    pub fn show<R>(self, ctx: &Context, content: impl FnOnce(&mut Ui) -> R) -> WindowResponse<R> {
        let Self {
            id,
            title,
            icon,
            icon_font,
            title_font,
            open,
            theme,
            labels,
            title_bar_extra,
            draggable,
            resizable,
            collapsible,
            closable,
            maximizable,
            close_on_escape,
            auto_height,
            scroll,
            open_expanded,
            snap,
            default_size,
            min_size,
            max_size,
            default_pos,
            center_default,
            constrain,
            shadow,
            body_margin,
            body_frame,
            fit_restored,
        } = self;
        let logical_id = id;
        let layer_id = layer_of(ctx, id);
        let id = layer_id.id;
        snap::snapshot_escape_route(ctx);
        let is_open = open.as_deref().copied().unwrap_or(true);
        // Скрытие читает snapshot и снимает transient/registry под одной
        // блокировкой. was_closed не доказывает отсутствие живого окна:
        // приложение могло импортировать этот флаг через set_state.
        let (stored, cancelled) = if is_open {
            (
                state::load(ctx, logical_id).map(WindowState::sanitized),
                gesture::Outcome::default(),
            )
        } else {
            let registry_key = snap::key(ctx);
            let result = ctx.data_mut(|d| {
                let stored = state::load_in(d, id).map(WindowState::sanitized);
                let cancelled = gesture::cancel_in(d, id);
                snap::unregister_in(d, registry_key, id);
                let mut closed = stored.unwrap_or_default();
                if !closed.was_closed {
                    closed.was_closed = true;
                    state::store_in(d, id, closed);
                }
                (Some(closed), cancelled)
            });
            // Публичный Popup API имеет отдельную внутреннюю блокировку.
            egui::Popup::close_id(ctx, id.with("overflow").with("popup"));
            result
        };

        let mut out = WindowResponse {
            still_open: is_open,
            collapsed: stored.is_some_and(|s| s.collapsed),
            maximized: stored.is_some_and(|s| s.maximized),
            rect: Rect::ZERO,
            dragged: false,
            resized: false,
            drag_finished: false,
            resize_finished: false,
            drag_cancelled: false,
            resize_cancelled: false,
            layout_changed: false,
            requested_state: stored.unwrap_or_default(),
            hovered: false,
            is_top: false,
            title: None,
            inner: None,
        };
        if !is_open {
            out.drag_cancelled = cancelled.drag_cancelled;
            out.resize_cancelled = cancelled.resize_cancelled;
            out.layout_changed = out.drag_cancelled || out.resize_cancelled;
            return out;
        }
        let (min_size, max_size) = sanitize_limits(min_size, max_size, DEFAULT_MIN_SIZE);
        let default_size = clamp_size(
            sanitize_size(default_size, DEFAULT_SIZE),
            min_size,
            max_size,
        );
        let normalize_font = |mut font: FontId, fallback| {
            font.size =
                egui_mods_core::sanitize::positive_or(font.size, fallback).clamp(1.0, 128.0);
            font
        };
        let title_font = normalize_font(title_font, 13.5);
        let icon_font = normalize_font(icon_font, 15.0);
        snap::register(ctx, id);
        if ctx
            .data_mut(|d| d.remove_temp::<bool>(front_key(id)))
            .unwrap_or(false)
        {
            ctx.move_to_top(layer_id);
        }

        // Область окна. `content_rect` — экран минус safe-area; панели он
        // НЕ вычитает — для этого `.constrain_to(ui.available_rect_before_wrap())`.
        // Кламп ниже — единственный источник правды о позиции: `Area`
        // работает с `constrain(false)`, иначе её кламп «целиком внутрь»
        // расходился бы с нашим «частично за краем».
        let bounds = constrain
            .filter(|r| {
                r.is_finite() && r.size().is_finite() && r.width() >= 0.0 && r.height() >= 0.0
            })
            .unwrap_or_else(|| ctx.content_rect());

        // ── State ───────────────────────────────────────────────
        let first_show = stored.is_none();
        let mut state = Geom::resolve(stored, default_size, || {
            default_pos.unwrap_or_else(|| {
                if center_default {
                    (bounds.center() - default_size * 0.5).round()
                } else {
                    DEFAULT_POS
                }
            })
        });
        // Повторное открытие — развернуть.
        if state.was_closed {
            state.was_closed = false;
            if open_expanded {
                state.collapsed = false;
            }
        }
        state.maximized &= maximizable;
        // Запрошенный размер — под min/max. Под область клампим только
        // «картинку» (draw): иначе окно, впервые показанное на маленьком
        // экране, урезано навсегда.
        state.size = clamp_size(state.size, min_size, max_size);
        // Подгонка восстановленного окна: метку ставит `set_state`, снимает
        // первое движение пользователя; при выключенной опции метка сбрасывается.
        let fit_active = ctx.data_mut(|d| {
            let on = d.get_temp::<bool>(fit_key(id)).unwrap_or(false);
            if on && !fit_restored {
                d.remove::<bool>(fit_key(id));
            }
            on && fit_restored
        });
        let refit = |mut g: Geom| {
            if fit_active && !g.maximized {
                let h = if g.collapsed { TITLE_H } else { g.size.y };
                g.pos = geom::fit_pos_inside(g.pos, Vec2::new(g.size.x, h), bounds);
            }
            g
        };
        let mut draw = refit(state.for_drawing(bounds, auto_height));
        let mut fx = Effects::default();

        let fixed_x = max_size.is_some_and(|m| (m.x - min_size.x).abs() < 0.5);
        let fixed_y = auto_height || max_size.is_some_and(|m| (m.y - min_size.y).abs() < 0.5);
        let theme = theme.unwrap_or(&WindowTheme::DEFAULT);
        let labels = labels.unwrap_or(&DEFAULT_LABELS);
        let show_close = closable && open.is_some();
        let requested_h = state.size.y;
        let action = |name| {
            ctx.read_response(id.with(name))
                .is_some_and(|r| r.clicked())
        };
        if collapsible
            && (action("collapse")
                || ctx
                    .read_response(id.with("drag"))
                    .is_some_and(|r| r.double_clicked()))
        {
            draw.collapsed = !draw.collapsed;
            fx.toggled = true;
            // Развёрнутое окно выше свёрнутого: подгонка `fit_restored` —
            // в этом же кадре, без скачка на следующем.
            draw = refit(draw);
        }
        if maximizable && action("maximize") {
            state.collapsed = draw.collapsed;
            state.maximized = !state.maximized;
            fx.toggled = true;
            draw = refit(state.for_drawing(bounds, auto_height));
        }
        state.collapsed = draw.collapsed;
        fx.close_clicked = show_close && action("close");
        if let Some(response) = ctx.read_response(id.with("overflow")) {
            egui::Popup::menu(&response).show(|ui| {
                if show_close && ui.button(labels.close.as_ref()).clicked() {
                    fx.close_clicked = true;
                    ui.close();
                }
                if maximizable
                    && ui
                        .button(if state.maximized {
                            labels.restore.as_ref()
                        } else {
                            labels.maximize.as_ref()
                        })
                        .clicked()
                {
                    state.maximized = !state.maximized;
                    fx.toggled = true;
                    ui.close();
                }
                if collapsible
                    && ui
                        .button(if state.collapsed {
                            labels.expand.as_ref()
                        } else {
                            labels.collapse.as_ref()
                        })
                        .clicked()
                {
                    state.collapsed = !state.collapsed;
                    fx.toggled = true;
                    ui.close();
                }
            });
            draw = refit(state.for_drawing(bounds, auto_height));
        }
        let can_move = draggable && !draw.maximized;
        let can_resize = resizable && !draw.maximized && !(fixed_x && fixed_y);
        let input = gesture::step(
            ctx,
            &gesture::Params {
                id,
                bounds,
                snap,
                min: min_size,
                max: max_size,
                movable: can_move && !fx.close_clicked,
                resizable: can_resize && !fx.close_clicked,
                fixed_x,
                fixed_y,
            },
            &mut draw,
        );
        fx.moved = input.moved;
        fx.resized_by_user = input.resized;
        fx.resized_axes = input.resized_axes;
        out.dragged = input.dragging;
        out.resized = input.resizing;
        out.drag_finished = input.drag_finished;
        out.resize_finished = input.resize_finished;
        out.drag_cancelled = input.drag_cancelled;
        out.resize_cancelled = input.resize_cancelled;
        if can_resize
            && !draw.collapsed
            && ctx
                .read_response(id.with(("resize", "se")))
                .is_some_and(|r| r.double_clicked_by(PointerButton::Primary))
        {
            fx.reset_size = true;
            fx.toggled = true;
            draw.size = fit_to_viewport(default_size, bounds);
        }

        // Поднимать наверх по нажатию `Area` умеет сама
        // (`pointer_pressed_on_area` в egui).
        egui::Area::new(id)
            .order(Order::Middle)
            .fixed_pos(draw.pos)
            .movable(false)
            // `constrain_to` — ради клипа рисования по области; сам кламп
            // выключаем следующим вызовом (см. выше).
            .constrain_to(bounds)
            .constrain(false)
            .show(ctx, |ui| {
                // AccessKit: окно — узел Role::Window с заголовком. Свой
                // виджет `Area` регистрирует под `id.with("move")`
                // (egui, `Area::begin`).
                ui.ctx().accesskit_node_builder(id.with("move"), |n| {
                    n.set_role(egui::accesskit::Role::Window);
                    n.set_label(title.as_ref());
                });
                let pal = Palette::resolve(theme, ui.visuals());
                let painter = ui.painter().clone();
                let visible_h = if draw.collapsed { TITLE_H } else { draw.size.y };
                let mut rect =
                    Rect::from_min_size(ui.max_rect().min, Vec2::new(draw.size.x, visible_h));

                // Фон/тень/обводка рисуются ПОСЛЕ содержимого (высота при
                // auto_height известна только тогда) — резервируем слоты.
                let shadow_slot =
                    (shadow && pal.shadow.color.a() > 0).then(|| painter.add(egui::Shape::Noop));
                let body_slot = painter.add(egui::Shape::Noop);

                // ── Title bar ───────────────────────────────────
                let title_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), TITLE_H));
                egui_mods_core::chrome::paint_title_bar(
                    &painter,
                    title_rect,
                    pal.corner_radius,
                    pal.title_bg,
                    (!draw.collapsed).then_some(pal.title_separator),
                );

                // Полоса заголовка кликается всегда (контекстное меню через
                // `WindowResponse::title`), тянется — если можно. Не
                // фокусируемая: Tab не должен останавливаться на ней.
                let sense = if can_move {
                    Sense::CLICK | Sense::DRAG
                } else {
                    Sense::CLICK
                };
                let title_resp = ui.interact(title_rect, id.with("drag"), sense);
                title_resp.widget_info(|| {
                    WidgetInfo::labeled(Role::TitleBar, ui.is_enabled(), title.as_ref())
                });
                // ── Кнопки справа налево: [collapse] [maximize] [close] ─
                let cy = title_rect.center().y;
                let buttons = header::layout(
                    title_rect.intersect(bounds),
                    show_close,
                    maximizable,
                    collapsible,
                );
                let close_rect = buttons.close;
                let max_rect = buttons.maximize;
                let collapse_rect = buttons.collapse;
                let text_left = buttons.text_left;
                let mut text_right = buttons.text_right;

                // ── Свои виджеты заголовка ─────────────────────
                if let Some(extra) = title_bar_extra {
                    let slot = Rect::from_min_max(
                        Pos2::new(text_left, title_rect.top()),
                        Pos2::new(text_right, title_rect.bottom()),
                    );
                    if slot.width() > 0.0 {
                        let mut child = ui.new_child(
                            UiBuilder::new()
                                .scope_id(id.with("title-extra"))
                                .max_rect(slot)
                                .layout(egui::Layout::right_to_left(egui::Align::Center)),
                        );
                        child.set_clip_rect(slot.intersect(ui.clip_rect()));
                        extra(&mut child);
                        let used = child.min_rect();
                        if used.width() > 0.0 {
                            text_right = used.left() - BTN_GAP;
                        }
                    }
                }

                // ── Иконка + заголовок (обрезаются до кнопок) ──
                let text_painter = painter.with_clip_rect(Rect::from_min_max(
                    title_rect.min,
                    Pos2::new(text_right, title_rect.bottom()),
                ));
                let mut cursor_x = text_left;
                if let Some(icon) = icon {
                    let g = text_painter.layout_no_wrap(icon.into_owned(), icon_font, pal.text);
                    let gw = g.rect.width();
                    // Иконка — по видимым пикселям глифа (mesh_bounds).
                    let y = cy - text::ink_center_y(&g);
                    text_painter.galley(Pos2::new(cursor_x, y), g, pal.text);
                    cursor_x += gw + ICON_GAP;
                }
                let title_w = text_right - cursor_x;
                if !title.is_empty() && title_w > 0.0 {
                    let mut job = text::elided_job(
                        title.into_owned(),
                        TextFormat::simple(title_font, pal.text),
                        title_w,
                    );
                    // Заголовок обрывается на первом `\n` (второй ряд не
                    // влезает в `max_rows = 1` и уходит в многоточие) — так
                    // было и до перехода на общий `elided_job`.
                    job.break_on_newline = true;
                    let g = text_painter.layout_job(job);
                    // Текст — по метрикам шрифта (высота строки), не по
                    // mesh_bounds: иначе «Graph» и «Запросы» (с выносными
                    // элементами и без) стояли бы на разных базовых линиях.
                    let y = cy - text::line_center_y(&g);
                    text_painter.galley(Pos2::new(cursor_x, y), g, pal.text);
                }

                // ── Кнопки ─────────────────────────────────────
                let enabled = ui.is_enabled();
                let button = |r: Rect, name: &str, label: &str| {
                    let resp = ui.interact(r, id.with(name), Sense::click());
                    resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
                    if resp.has_focus() {
                        paint::focus_ring(&painter, r, pal.focus);
                    }
                    resp
                };
                let mut btns_hovered = false;
                if let Some(br) = close_rect {
                    let r = button(br, "close", &labels.close);
                    btns_hovered |= r.hovered();
                    paint::close_btn(&painter, br.center(), r.hovered(), pal.close);
                }
                if let Some(br) = max_rect {
                    let label = if draw.maximized {
                        &labels.restore
                    } else {
                        &labels.maximize
                    };
                    let r = button(br, "maximize", label);
                    btns_hovered |= r.hovered();
                    let color = if r.hovered() {
                        pal.maximize_hover
                    } else {
                        pal.maximize
                    };
                    paint::maximize_btn(&painter, br.center(), draw.maximized, r.hovered(), color);
                }
                if let Some(br) = collapse_rect {
                    let label = if draw.collapsed {
                        &labels.expand
                    } else {
                        &labels.collapse
                    };
                    let r = button(br, "collapse", label);
                    btns_hovered |= r.hovered();
                    let color = if r.hovered() {
                        pal.collapse_hover
                    } else {
                        pal.collapse
                    };
                    paint::collapse_btn(&painter, br.center(), draw.collapsed, r.hovered(), color);
                }
                if let Some(br) = buttons.overflow {
                    let response = button(br, "overflow", &labels.overflow);
                    btns_hovered |= response.hovered();
                    let galley =
                        painter.layout_no_wrap("…".into(), FontId::proportional(13.5), pal.text);
                    painter.with_clip_rect(br).galley(
                        br.center() - galley.rect.size() * 0.5,
                        galley,
                        pal.text,
                    );
                }
                if btns_hovered {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
                } else if out.dragged {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                } else if can_move && title_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }

                // ── Body ────────────────────────────────────────
                if !draw.collapsed {
                    let body_top = rect.top() + TITLE_H;
                    let body_bottom = if auto_height {
                        // Высота заранее неизвестна — даём телу место до
                        // низа области (и не больше max_size): бесконечный
                        // max_rect отдавал содержимому `available_height()
                        // == ∞`, и растягивающиеся виджеты ломали раскладку.
                        let mut b = bounds.bottom() - VIEWPORT_MARGIN;
                        if let Some(m) = max_size {
                            b = b.min(rect.top() + m.y);
                        }
                        b.max(body_top)
                    } else {
                        rect.bottom()
                    };
                    let body_rect = Rect::from_min_max(
                        Pos2::new(rect.left(), body_top),
                        Pos2::new(rect.right(), body_bottom),
                    );
                    let mut body_ui = ui.new_child(
                        UiBuilder::new()
                            .scope_id(id.with("body"))
                            .max_rect(body_rect)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    // Содержимое режется по телу: `new_child` наследует clip
                    // всей Area, и широкая таблица заезжала бы на соседей.
                    body_ui.set_clip_rect(body_rect.intersect(ui.clip_rect()));
                    let mut frame = egui::Frame::new().inner_margin(body_margin);
                    if body_frame {
                        let nonnegative = |value, fallback| {
                            egui_mods_core::sanitize::non_negative_or(value, fallback)
                        };
                        let mut stroke = theme
                            .body_frame_stroke
                            .unwrap_or(Stroke::new(1.0, pal.border));
                        stroke.width = nonnegative(stroke.width, 1.0)
                            .min(8.0)
                            .min(body_rect.width().max(0.0) * 0.5)
                            .min(body_rect.height().max(0.0) * 0.5);
                        let inset = nonnegative(theme.body_frame_inset, 6.0)
                            .min(64.0)
                            .min((body_rect.width() * 0.5 - stroke.width).max(0.0))
                            .min((body_rect.height() * 0.5 - stroke.width).max(0.0))
                            .floor();
                        let padding = nonnegative(theme.body_frame_padding, 6.0).min(64.0);
                        let inner_width =
                            (body_rect.width() - (inset + stroke.width) * 2.0).max(0.0);
                        let inner_height =
                            (body_rect.height() - (inset + stroke.width) * 2.0).max(0.0);
                        let margin = |value: i8, budget: f32| {
                            (f32::from(value) + padding)
                                .clamp(0.0, budget.min(127.0))
                                .floor() as i8
                        };
                        frame = frame
                            .outer_margin(Margin::same(inset as i8))
                            .inner_margin(Margin {
                                left: margin(body_margin.left, inner_width * 0.5),
                                right: margin(body_margin.right, inner_width * 0.5),
                                top: margin(body_margin.top, inner_height * 0.5),
                                bottom: margin(body_margin.bottom, inner_height * 0.5),
                            })
                            .fill(theme.body_frame_fill.unwrap_or(pal.body_bg))
                            .stroke(stroke)
                            .corner_radius(theme.body_frame_corner_radius);
                    }
                    let mut auto_content = None;
                    let inner_frame = frame.show(&mut body_ui, |ui| {
                        if body_frame {
                            // Произвольный painter содержимого не перекрывает padding/рамку.
                            ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                            ui.set_min_width(ui.available_width().max(0.0));
                            if !auto_height {
                                ui.set_min_height(ui.available_height().max(0.0));
                            }
                        }
                        let layer = ui.layer_id();
                        let content_start = auto_height.then(|| {
                            ui.ctx().graphics(|graphics| {
                                graphics.get(layer).map_or(0, |list| list.next_idx().0)
                            })
                        });
                        let result = if scroll {
                            egui::ScrollArea::both()
                                .id_salt(id.with("scroll"))
                                .auto_shrink([false, auto_height])
                                .show(ui, content)
                                .inner
                        } else {
                            content(ui)
                        };
                        if let Some(start) = content_start {
                            let end = ui.ctx().graphics(|graphics| {
                                graphics.get(layer).map_or(start, |list| list.next_idx().0)
                            });
                            auto_content =
                                Some((layer, start, end, ui.min_rect().intersect(ui.clip_rect())));
                        }
                        result
                    });
                    out.inner = Some(inner_frame.inner);

                    // auto_height: этот кадр рисуем по фактической высоте
                    // содержимого, чтобы рамка не отставала от него.
                    if auto_height {
                        let h = inner_frame.response.rect.height();
                        let requested =
                            clamp_size(Vec2::new(draw.size.x, TITLE_H + h), min_size, max_size).y;
                        let shown = requested.min(max_visible(bounds).y);
                        rect.max.y = rect.min.y + shown;
                        draw.size.y = shown;
                        // Перерисовка — только если сменилась запрошенная
                        // высота; сравниваем с сохранённой, а не с экранной,
                        // поэтому на крошечном экране цикла нет.
                        if (requested_h - requested).abs() > 0.5 {
                            ui.ctx().request_repaint();
                        }
                        fx.auto_h = Some(requested);
                        if let Some((layer, start, end, measured)) = auto_content {
                            let final_body =
                                Rect::from_min_max(Pos2::new(rect.left(), body_top), rect.max)
                                    .intersect(body_rect)
                                    .intersect(body_ui.clip_rect());
                            // Рамка ограничивает content её измеренной внутренней областью;
                            // без рамки сохраняем доступ к обычному padding тела.
                            let clip = if body_frame {
                                measured.intersect(final_body)
                            } else {
                                final_body
                            };
                            paint::clip_content_range(ctx, layer, start, end, clip);
                        }
                    }
                }

                // ── Resize ──────────────────────────────────────
                if can_resize && !draw.collapsed {
                    resize::interact(ui, id, rect, &pal, fixed_x, fixed_y);
                }

                // ── Отложенные фон/тень/обводка по итоговому rect ──
                let final_rect = if draw.collapsed {
                    Rect::from_min_size(rect.min, Vec2::new(rect.width(), TITLE_H))
                } else {
                    rect
                };
                if let Some(slot) = shadow_slot {
                    painter.set(
                        slot,
                        paint::shadow(final_rect, pal.shadow, pal.corner_radius),
                    );
                }
                painter.set(
                    body_slot,
                    egui::Shape::rect_filled(
                        final_rect,
                        CornerRadius::same(pal.corner_radius),
                        pal.body_bg,
                    ),
                );
                painter.rect_stroke(
                    final_rect,
                    CornerRadius::same(pal.corner_radius),
                    Stroke::new(1.0, pal.border),
                    StrokeKind::Inside,
                );
                // Размер `Area` берётся из `min_rect` Ui — подгоняем его под
                // итоговую рамку: hit-test, подъём по нажатию и соседи по
                // прилипанию видят то же, что нарисовано (в т.ч. при росте
                // auto_height в этом же кадре).
                ui.expand_to_include_rect(final_rect);
                out.rect = final_rect;
                out.hovered = ui.rect_contains_pointer(final_rect);
                out.title = Some(title_resp);
            });

        // ── Закрытие: × или Esc — после содержимого. ─────────────
        // Esc, отменивший перенос или ресайз, на этом заканчивается.
        let escape = close_on_escape
            && open.as_deref() == Some(&true)
            && escape_requested(ctx, layer_id)
            && !(out.drag_cancelled || out.resize_cancelled);
        if fx.close_clicked || escape {
            if let Some(o) = open {
                *o = false;
            }
            out.still_open = false;
            state.was_closed = true;
            fx.closed = true;
            let cancelled = gesture::cancel(ctx, id);
            out.drag_cancelled |= cancelled.drag_cancelled;
            out.resize_cancelled |= cancelled.resize_cancelled;
            snap::unregister(ctx, id);
            egui::Popup::close_id(ctx, id.with("overflow").with("popup"));
        }
        state::note_text_focus(ctx);

        // ── Пост-обработка: сохраняем ЗАПРОШЕННОЕ состояние. ───
        if fx.moved || fx.resized_by_user {
            // Ресайз меняет только свои оси: вторая на экране может быть
            // урезана областью, и эта картинка не должна стать запрошенной.
            // Подогнанное `fit_restored` окно сохраняет место целиком: метка
            // снимается, и старая координата увела бы его прыжком.
            for axis in 0..2 {
                if fx.moved || fx.resized_axes[axis] || fit_active {
                    state.pos[axis] = draw.pos[axis];
                }
                if fx.resized_axes[axis] {
                    state.size[axis] = draw.size[axis];
                }
            }
            if fit_active {
                ctx.data_mut(|d| d.remove::<bool>(fit_key(id)));
            }
        }
        if fx.reset_size {
            state.size = default_size;
        }
        let by_user = fx.moved || fx.resized_by_user || fx.reset_size;
        if by_user {
            // Место выбрал пользователь — возвращать больше некуда.
            ctx.data_mut(|d| d.remove::<f32>(lift_key(id)));
        }
        if let Some(h) = fx.auto_h {
            state.size.y = h;
            // `fit_restored` и «во весь экран» держат окно внутри сами.
            if !by_user && !fit_active && !draw.maximized {
                let stored = ctx.data(|d| d.get_temp::<f32>(lift_key(id)));
                let mut lift = stored.unwrap_or(0.0);
                // При первом показе прежней высоты нет: окно открывается
                // внутри области целиком.
                let before = if first_show {
                    0.0
                } else {
                    requested_h.min(max_visible(bounds).y)
                };
                if let Some(top) =
                    state::follow_growth(&mut lift, draw.pos.y, before, draw.size.y, bounds)
                {
                    state.pos.y = top;
                    ctx.data_mut(|d| d.insert_temp(lift_key(id), lift));
                }
            }
        }
        state.collapsed = draw.collapsed;
        state.size = clamp_size(state.size, min_size, max_size);
        let new = WindowState::from(state);
        // Пишем только изменения: `insert_*` на каждом кадре — лишние
        // аллокации в `IdTypeMap`.
        if stored != Some(new) {
            state::store(ctx, logical_id, new);
        }
        out.layout_changed = out.drag_finished
            || out.resize_finished
            || out.drag_cancelled
            || out.resize_cancelled
            || fx.toggled
            || fx.closed;
        out.requested_state = new;
        out.collapsed = state.collapsed;
        out.maximized = state.maximized;
        out.is_top = snap::is_top_layer(ctx, layer_id);
        out
    }
}

/// Закрыть ли адресата `Esc` (вызывается после содержимого).
fn escape_requested(ctx: &Context, layer: LayerId) -> bool {
    ctx.input(|i| i.key_pressed(Key::Escape))
        // Модалка (`egui::Modal`, `egui-modal`) сверху — её `Esc`.
        && ctx.memory(|m| m.top_modal_layer()).is_none()
        // Первый `Esc` из поля ввода только снимает фокус (egui снимает
        // его ещё в `begin_pass`, поэтому смотрим на прошлый кадр).
        && !state::text_focused_last_pass(ctx)
        && !ctx.text_edit_focused()
        && !stack::egui_popup_open(ctx)
        // Панель (`egui-popup`) выше любого окна, где бы её ни рисовали.
        && !stack::any_panel(ctx)
        && snap::is_escape_target(ctx, layer)
        && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
}
