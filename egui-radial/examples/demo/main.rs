//! Демо egui-radial: орбита во вкладке (U1/U2), орбита из сот, сотовое
//! поле, веер, колесо (жест и режим «щелчком»), HUD над «радаром» (U8:
//! автобой с быстрыми действиями, веер или колесо), палитра по Ctrl+Space
//! (U3: орбита, веер или колесо), узкая док-панель с классами размера у всех
//! пяти видов (U7), панели во вкладке-родителе (рамка `Host::Rect`, перенос,
//! закрепление у якорей, две вкладки со своими положениями). Слева — пульт
//! (тема и кнопка светлой/тёмной, подписи, ёмкости, размер, `fill_opacity`,
//! подложка, анимация, веер и колесо, HUD и палитра, группа «Дополнительно»
//! с `Focus`/`enabled`/`align`/`order`/`offset`/`placement`/`memory_ttl`/
//! `forget`, путеводитель «Что где смотреть»), живое событие «+1 загрузка,
//! профайлер +17 %», счётчик кадров (демо само кадров не просит — в покое он
//! стоит) и журнал `RadialEvent`. AccessKit включён (фича `accesskit` eframe):
//! экранный диктор читает панели. Всё ниже доступно и с пульта; переменные —
//! для воспроизводимых снимков.
//!
//! ```text
//! cargo run --release -p egui-radial --example radial-demo
//! ```
//!
//! Переменные окружения (для воспроизводимых скриншотов):
//! `RADIAL_DEMO_PPP=<0.5..4>` (дробный масштаб, например `1.25` или `1.5`),
//! `RADIAL_DEMO_TAB=hud|popup|dock|host|tabs`, `RADIAL_DEMO_PACK=<id пака>`,
//! `RADIAL_DEMO_LIGHT=1` (первый светлый пак), `RADIAL_DEMO_FILTER=<строка>`,
//! `RADIAL_DEMO_COLLAPSED=1`, `RADIAL_DEMO_OPEN=<id узла>` (раскрытые чипы,
//! например `memory`), `RADIAL_DEMO_SELECT=<id узла>`, `RADIAL_DEMO_SIZE=<pt>`,
//! `RADIAL_DEMO_DOCK=<pt>`, `RADIAL_DEMO_LABELS=always|none`,
//! `RADIAL_DEMO_CAPACITY=<n>`, `RADIAL_DEMO_OPACITY=<0..1>`,
//! `RADIAL_DEMO_BACKDROP=1`, `RADIAL_DEMO_NOANIM=1`, `RADIAL_DEMO_POPUP=1`
//! (палитра открыта), `RADIAL_DEMO_HUD_COLLAPSED=1`,
//! `RADIAL_DEMO_HUD_OPEN=b.mode`, `RADIAL_DEMO_BATTLE=1` (автобой идёт),
//! `RADIAL_DEMO_SPEED=<0.25..4>` (скорость анимаций), `RADIAL_DEMO_SLOW=1` (×0.25),
//! `RADIAL_DEMO_HOST_W=<0.3..1>` / `RADIAL_DEMO_HOST_H=<0.3..1>` (размер рамки
//! вкладки-родителя), `RADIAL_DEMO_INNER=2` (вторая внутренняя вкладка),
//! `RADIAL_DEMO_PINMODE=off|corners|grid` (по умолчанию магнит к 9 якорям),
//! `RADIAL_DEMO_LIVE=1` (живой радар: мир HUD перерисовывается каждый кадр),
//! `RADIAL_DEMO_DOCK_OPEN=q.bag` / `RADIAL_DEMO_TAB_OPEN=q.bag` (раскрыть «Сумку» —
//! 14 детей, в классе `Tiny` список), `RADIAL_DEMO_TAB_D=<pt>` и
//! `RADIAL_DEMO_TAB_PIN=tl|tr|bl|br` (размер и угол HUD вкладки-родителя),
//! `RADIAL_DEMO_HUD_D=<pt>` (размер HUD автобоя), `RADIAL_DEMO_DOCK_FOCUS=1` (фокус
//! клавиатуры у док-панели в первом кадре). Соты: `RADIAL_DEMO_TAB=hexorbit|hexfield`,
//! `RADIAL_DEMO_SLOTS=1`, `RADIAL_DEMO_PAN=1` (тяга поля), `RADIAL_DEMO_HEX_PAN=x,y`
//! (начальный сдвиг поля, pt при 480), `RADIAL_DEMO_LENS=0`, `RADIAL_DEMO_PARALLAX=0`,
//! `RADIAL_DEMO_HUD_HEX=1` (автобой над радаром — `HexOrbit`),
//! `RADIAL_DEMO_DOCK_VIEW=hexorbit|hexfield|fan|wheel` (вид узкой док-панели). Веер:
//! `RADIAL_DEMO_TAB=fan`, `RADIAL_DEMO_CORNER=tl|tr|bl|br|auto`,
//! `RADIAL_DEMO_FAN_KIDS=row|plates|auto` (вид детей; `plates` — у профайлера
//! 5 детей, иначе 3), `RADIAL_DEMO_FAN_OPEN=<id>` / `RADIAL_DEMO_FAN_SELECT=<id>`
//! (`profiler`, `overview`, …), `RADIAL_DEMO_FAN_CAPACITY=<3..7>`,
//! `RADIAL_DEMO_FAN_W` / `RADIAL_DEMO_FAN_H` (окно сцены, по умолчанию 480 × 480),
//! `RADIAL_DEMO_FAN_FOCUS=1` (фокус клавиатуры вееру в первом кадре). Колесо:
//! `RADIAL_DEMO_TAB=wheel`, `RADIAL_DEMO_WHEEL_AT=x,y` (открыть сразу в этой
//! точке окна),
//! `RADIAL_DEMO_WHEEL_MANY=1` (7 детей у профайлера), `RADIAL_DEMO_WHEEL_HUD=1`
//! (HUD-колесо над радаром вкладки `hud` вместо автобоя),
//! `RADIAL_DEMO_WHEEL_KIDS_N=<3..10>` (детей профайлера колеса; больше 7 —
//! 6 плиток + «ещё…»), `RADIAL_DEMO_WHEEL_CAPACITY=<1..8>`,
//! `RADIAL_DEMO_WHEEL_BUTTON=left|right|middle` (кнопка жеста по миру),
//! `RADIAL_DEMO_WHEEL_BLUR=keep|gesture|close` (popup колеса при потере
//! фокуса окна: остаётся / закрывается посреди жеста / закрывается всегда),
//! `RADIAL_DEMO_WHEEL_PLATE=0` (колесо без подложки),
//! `RADIAL_DEMO_WHEEL_HUB=<pt>`, `RADIAL_DEMO_WHEEL_TILE=<pt>` (апофема центра и
//! глубина плиток колеса при масштабе 1), `RADIAL_DEMO_WHEEL_PIN=1` (колесо
//! вкладки «Колесо» закреплено на экране — HUD вместо popup).
//! Веер, дополнительно: `RADIAL_DEMO_FAN_MANY=1` (5 детей профайлера при любом
//! виде), `RADIAL_DEMO_FAN_KIDS_N=<3..10>` (больше 6 — страница «ещё…»),
//! `RADIAL_DEMO_SHOWCASE=1` (веер и колесо с узлами шаг/переключатель/
//! индикатор/удержание и «Витриной» — 13 узлов), `RADIAL_DEMO_FAN_HUD=1` (HUD
//! веера над радаром), `RADIAL_DEMO_FAN_MOVE=0` (без переноса всех HUD),
//! `RADIAL_DEMO_FAN_PIN=off|nine|corners|grid`, `RADIAL_DEMO_FAN_AT=x,y` (хаб
//! HUD веера от левого верхнего угла радара). Палитра: `RADIAL_DEMO_POPUP_FAN=1`
//! / `RADIAL_DEMO_POPUP_WHEEL=1` (веер / колесо вместо орбиты),
//! `RADIAL_DEMO_POPUP_AT=x,y` (точка открытия). Соты: `RADIAL_DEMO_HEX_OPEN=<id>`,
//! `RADIAL_DEMO_HEX_SELECT=<id>`, `RADIAL_DEMO_HEX_CAPACITY=<1..12>`,
//! `RADIAL_DEMO_FIELD_OPEN=<id>`, `RADIAL_DEMO_FIELD_SELECT=<id>`,
//! `RADIAL_DEMO_FIELD_CAPACITY=<1..37>` (id полные, например `hex.showcase`).
//! Вкладки (`RADIAL_DEMO_TAB=tabs`): `RADIAL_DEMO_TABS_N=<1..200>` (вкладок,
//! по умолчанию 12), `RADIAL_DEMO_TABS_CHURN=1` (карусель: создание, закрытие
//! и переключение каждый кадр), `RADIAL_DEMO_TABS_OPEN=1` (колесо открыто у
//! каждой третьей), `RADIAL_DEMO_TABS_ANTI=1` (антишаблон: свой `Id` у вкладки).
//! Язык: `RADIAL_DEMO_EN=1` (служебные тексты панелей по-английски).
//! Данные: `RADIAL_DEMO_STEP=<доля>` (шаг прогресса кнопки «Событие», по
//! умолчанию 0,17), `RADIAL_DEMO_PROFILER=<0..1>` (начальный прогресс).
//!
//! Приёмка (Task 19): `RADIAL_DEMO_TRACE=<файл>` — покадровый журнал
//! (`pointer_over`, `is_pointer_over_egui`, фокус, счётчики мира, события),
//! см. `trace.rs`.
//!
//! Замер (Task 18, `docs/RADIAL-PERF.md`): `RADIAL_DEMO_PERF=idle|hud|hover|anim|filter|soak`,
//! `hexhover|hexpan|hexsoak`, `fanhover|fansoak|fanhud`, `wheelhover|wheelsoak|wheelhud`,
//! `RADIAL_DEMO_PERF_NOPANEL=1`, `RADIAL_DEMO_PERF_SECS`, `RADIAL_DEMO_PERF_OUT` —
//! см. `perf.rs`.

mod app;
mod model;
mod perf;
mod tabs;
mod trace;

use egui::Ui;

impl eframe::App for app::App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if let Some(p) = &mut self.perf {
            p.input(raw_input);
        }
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 820.0]),
        ..Default::default()
    };
    eframe::run_native(
        "egui-radial demo",
        opts,
        Box::new(|cc| Ok(Box::new(app::App::new(&cc.egui_ctx)))),
    )
}
