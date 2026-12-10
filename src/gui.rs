use crate::i18n::{UiText, rich, tr};
use crate::memtest::{self, Pattern};
use crate::model::{Level, Report};
use crate::monitor;
use crate::sections;
use crate::theme::{
    self, Petal, bold, card, column, level_color, level_icon, pal, primary, subtitle,
};
use crate::tools::{self, Availability, Category};
use crate::util;
use eframe::egui::{self, Color32};
use egui_plot::{Bar, BarChart, Line, Plot, PlotPoints};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

#[derive(Clone, PartialEq)]
enum Page {
    Act,
    Summary,
    Fixes,
    Section(&'static str),
    Monitor,
    MemTest,
    GpuTest,
    CpuTest,
    Ports,
    Tools,
}

struct PortPoll {
    snap: Option<crate::ports::Snapshot>,
    log: Vec<String>,
    changed_at: std::time::Instant,
    changes: u64,
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Wizard {
    #[default]
    Ready,

    Wait1,

    Wait2 {
        since: u64,
    },
    Done,
}

type ActResult = (Report, Result<PathBuf, String>);

#[derive(Default)]
struct ActUi {
    job: crate::model::Job,
    quick: bool,

    progress: std::sync::Arc<std::sync::Mutex<Option<(u32, String)>>>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    result: std::sync::Arc<std::sync::Mutex<Option<ActResult>>>,

    adopted: bool,
}

type LivePower = std::sync::Arc<std::sync::Mutex<Option<crate::model::Section>>>;

fn spawn_live_power(ctx: egui::Context) -> LivePower {
    let h: LivePower = Default::default();
    let weak = std::sync::Arc::downgrade(&h);

    let pause = Duration::from_millis(if cfg!(windows) { 4000 } else { 1500 });
    std::thread::spawn(move || {
        while let Some(h) = weak.upgrade() {
            let s = sections::power::collect();
            *h.lock().unwrap() = Some(s);
            drop(h);
            ctx.request_repaint();
            std::thread::sleep(pause);
        }
    });
    h
}

struct FixDone {
    key: String,
    problem: String,
    result: Result<String, String>,

    before: String,
}

#[derive(Default)]
struct FixUi {
    asking: Option<(String, usize)>,
    running: Option<Receiver<FixDone>>,
    done: Vec<FixDone>,
    copied: String,
}

impl FixUi {
    fn busy(&self) -> bool {
        self.running.is_some()
    }
}

#[derive(Default)]
struct PortsUi {
    poll: Option<std::sync::Arc<std::sync::Mutex<PortPoll>>>,
    prev_connected: Vec<i64>,
    port: i64,
    wizard: Wizard,
    rec_a: Option<crate::ports::Port>,
    rec_b: Option<crate::ports::Port>,
}

fn spawn_port_poll(ctx: egui::Context) -> std::sync::Arc<std::sync::Mutex<PortPoll>> {
    let h = std::sync::Arc::new(std::sync::Mutex::new(PortPoll {
        snap: None,
        log: vec![],
        changed_at: std::time::Instant::now(),
        changes: 0,
    }));
    let weak = std::sync::Arc::downgrade(&h);
    std::thread::spawn(move || {
        loop {
            let cur = crate::ports::snapshot();
            let Some(h) = weak.upgrade() else { break };
            {
                let mut g = h.lock().unwrap();
                if let Some(prev) = &g.snap {
                    let d = crate::ports::diff(prev, &cur);
                    if !d.is_empty() {
                        g.changed_at = std::time::Instant::now();
                        g.changes += 1;
                        let t = chrono::Local::now().format("%H:%M:%S").to_string();
                        for l in d {
                            g.log.push(format!("{t}  {l}"));
                        }
                        let n = g.log.len();
                        if n > 300 {
                            g.log.drain(..n - 300);
                        }
                        ctx.request_repaint();
                    }
                }
                g.snap = Some(cur);
            }
            drop(h);
            std::thread::sleep(Duration::from_millis(250));
        }
    });
    h
}

struct CpuTestUi {
    threads: usize,
    duration: u64,
    run: Option<crate::cputest::Run>,
}

#[derive(Default)]
struct GpuTestUi {
    adapters: Option<Vec<crate::gputest::Adapter>>,
    sel: usize,
    size_mb: u32,
    passes: u32,
    fade: bool,
    fade_secs: u64,
    run: Option<crate::gputest::Run>,
}

struct MemTestUi {
    size_mb: u32,
    max_mb: u32,
    passes: u32,
    threads: usize,
    enabled: Vec<(Pattern, bool)>,
    fade_secs: u64,
    run: Option<memtest::Run>,
}

pub struct IrisApp {
    report: Option<Report>,
    rx: Option<Receiver<Report>>,
    page: Page,
    mon: monitor::Handle,
    mem: MemTestUi,
    gpu: GpuTestUi,
    cpu: CpuTestUi,
    ports: PortsUi,

    mon_window: u32,
    act: ActUi,
    fix: FixUi,

    live_power: Option<LivePower>,
    status: String,
    greeting: String,
    about: bool,
}

fn out_dir() -> PathBuf {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".into());
    let p = PathBuf::from(home).join("Iris Reports");
    let _ = std::fs::create_dir_all(&p);
    p
}

fn open_path(p: &std::path::Path) {
    let cmd = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(cmd).arg(p).spawn();
}

fn stamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

impl IrisApp {
    fn about_window(&mut self, ui: &egui::Ui) {
        let r = egui::Modal::new(egui::Id::unique("about")).show(ui.ctx(), |ui| {
            ui.set_width(380.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.horizontal(|ui| {
                theme::mark(ui, 34.0);
                ui.tlabel(
                    rich(concat!("Iris ", env!("CARGO_PKG_VERSION")))
                        .family(bold())
                        .size(20.0),
                );
            });
            ui.add_space(8.0);
            ui.tlabel(rich("Давно не виделись").color(pal().dim));
            ui.add_space(4.0);
            ui.tlabel("Copyright (C) 2021-2026 CamilaTokisaki");
            ui.hyperlink_to("github.com/CamilaTokisaki", "https://github.com/CamilaTokisaki");
            ui.add_space(6.0);
            ui.tlabel("Все права защищены. Пользоваться можно бесплатно, распространять и изменять - только с разрешения автора.");
            ui.add_space(8.0);
            egui::CollapsingHeader::new(rich("Лицензия")).show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {

                    ui.label(egui::RichText::new(include_str!("../LICENSE")).small());
                });
            });
            ui.add_space(8.0);
            ui.tbutton("Закрыть").clicked()
        });
        if r.inner || r.should_close() {
            self.about = false;
        }
    }

    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::build(&cc.egui_ctx)
    }

    fn build(ctx: &egui::Context) -> Self {
        crate::theme::init(ctx);
        let max_mb = (memtest::suggested_size() >> 20) as u32;
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        let mut app = Self {
            report: None,
            rx: None,
            page: Page::Act,
            mon: monitor::spawn(Duration::from_secs(1), 900),
            mem: MemTestUi {
                size_mb: (max_mb / 2).max(64),
                max_mb: max_mb.max(64),
                passes: 1,
                threads,
                enabled: Pattern::ALL
                    .iter()
                    .map(|p| (*p, *p != Pattern::BitFade))
                    .collect(),
                fade_secs: 300,
                run: None,
            },
            cpu: CpuTestUi {
                threads,
                duration: 120,
                run: None,
            },
            gpu: GpuTestUi {
                passes: 1,
                fade_secs: 120,
                ..Default::default()
            },
            ports: PortsUi {
                port: 1,
                ..Default::default()
            },
            mon_window: 120,
            act: ActUi {
                quick: true,
                ..Default::default()
            },
            fix: FixUi::default(),
            live_power: None,
            status: String::new(),
            greeting: greeting(),
            about: false,
        };
        app.refresh(ctx);
        app
    }

    fn refresh(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(sections::collect(&[]));
            ctx.request_repaint();
        });
        self.rx = Some(rx);
        self.status = "Собираю данные...".into();
    }

    fn export_html(&mut self) {
        let Some(r) = &self.report else { return };
        let path = out_dir().join(format!("iris-report-{}.html", stamp()));
        self.status = match std::fs::write(&path, crate::html::render(r)) {
            Ok(()) => {
                open_path(&path);
                format!("HTML-отчёт сохранён и открыт: {}", path.display())
            }
            Err(e) => format!("Не удалось сохранить: {e}"),
        };
    }

    fn export(&mut self) {
        let Some(r) = &self.report else { return };
        let path = out_dir().join(format!("iris-report-{}.json", stamp()));
        self.status = match serde_json::to_string_pretty(r)
            .map_err(|e| e.to_string())
            .and_then(|j| std::fs::write(&path, j).map_err(|e| e.to_string()))
        {
            Ok(()) => format!("Отчёт сохранён: {}", path.display()),
            Err(e) => format!("Не удалось сохранить: {e}"),
        };
    }
}

fn greeting() -> String {
    let user = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "друг".into());
    let list = [
        format!("Здравствуй, {user}, чего желаешь?"),
        format!("Приветик, {user}"),
        format!("Надеюсь, ты хорошо проводишь время, {user}"),
        "У тебя что-то случилось? Давай посмотрим.".into(),
    ];
    let i = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as usize)
        .unwrap_or(0);
    list[i % list.len()].clone()
}

impl eframe::App for IrisApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        #[cfg(windows)]
        {
            use std::sync::atomic::{AtomicU32, Ordering};
            static N: AtomicU32 = AtomicU32::new(0);
            match N.fetch_add(1, Ordering::Relaxed) {
                0 => {
                    crate::launch::note("графика готова, рисую первый кадр");
                    ui.ctx().request_repaint();
                }
                1 => crate::launch::first_frame(),
                _ => {}
            }
        }
        self.draw(ui);
    }
}

impl IrisApp {
    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if let Some(rx) = &self.rx
            && let Ok(r) = rx.try_recv()
        {
            self.report = Some(r);
            self.rx = None;
            self.status = "Данные обновлены".into();
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        self.poll_live_power(&ctx);
        self.poll_fixes(&ctx);

        egui::Panel::left("nav")
            .exact_size(216.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(pal().side)
                    .inner_margin(egui::Margin::symmetric(12, 16)),
            )
            .show(ui, |ui| self.nav(ui));

        if self.about {
            self.about_window(ui);
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(pal().bg)
                    .inner_margin(egui::Margin {
                        left: 28,
                        right: 16,
                        top: 24,
                        bottom: 0,
                    }),
            )
            .show(ui, |ui| {
                if self.page == Page::Fixes {
                    egui::Panel::bottom("fix-warning")
                        .show_separator_line(false)
                        .frame(egui::Frame::new().inner_margin(egui::Margin {
                            left: 0,
                            right: 12,
                            top: 8,
                            bottom: 14,
                        }))
                        .show(ui, |ui| theme::notice(ui, crate::fixes::WARNING));
                }
                egui::ScrollArea::vertical()
                    .id_salt(self.page_key())
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        ui.set_max_width((ui.available_width() - 12.0).min(1180.0));
                        match self.page.clone() {
                            Page::Summary => self.page_summary(ui),
                            Page::Fixes => self.page_fixes(ui),
                            Page::Act => self.page_act(ui),
                            Page::Section(id) => self.page_section(ui, id),
                            Page::Monitor => self.page_monitor(ui),
                            Page::MemTest => self.page_memtest(ui),
                            Page::Ports => self.page_ports(ui),
                            Page::GpuTest => self.page_gputest(ui),
                            Page::CpuTest => self.page_cputest(ui),
                            Page::Tools => page_tools(ui, &mut self.page),
                        }
                        ui.add_space(28.0);
                    });
            });
    }
}

struct Trace<'a> {
    name: &'a str,
    now: String,
    pts: Vec<[f64; 2]>,
    color: Color32,
}

fn chart(
    ui: &mut egui::Ui,
    id: &str,
    name: &str,
    note: &str,
    traces: Vec<Trace>,
    y_max: Option<f64>,
    win: f64,
) {
    card()
        .inner_margin(egui::Margin {
            left: 14,
            right: 12,
            top: 11,
            bottom: 6,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.tlabel(rich(name).size(13.0).color(pal().dim));
                if !note.is_empty() {
                    ui.tlabel(rich(note).small().color(pal().warn));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for t in traces.iter().rev() {
                        ui.tlabel(rich(&t.now).family(bold()).size(15.0));
                        if !t.name.is_empty() {
                            ui.tlabel(rich(t.name).small().color(pal().dim));
                            theme::dot(ui, t.color);
                        }
                        ui.add_space(6.0);
                    }
                });
            });
            ui.visuals_mut().override_text_color = Some(pal().faint);
            for st in ui.style_mut().text_styles.values_mut() {
                st.size = 11.0;
            }
            let mut p = Plot::new(id)
                .x_grid_spacer(egui_plot::uniform_grid_spacer(move |_| {
                    [win, win / 2.0, win / 4.0]
                }))
                .set_margin_fraction(egui::vec2(0.0, 0.08))
                .height(118.0)
                .show_background(false)
                .allow_drag(false)
                .allow_zoom(false)
                .allow_scroll(false)
                .allow_double_click_reset(false)
                .include_y(0.0)
                .include_x(-win)
                .include_x(0.0)
                .x_axis_formatter(move |m, _| {
                    if m.value.abs() < 0.5 {
                        tr("сейчас")
                    } else if win > 120.0 {
                        tr(&format!("{:.1} мин", m.value / 60.0).replace(".0 ", " "))
                    } else {
                        tr(&format!("{:.0} с", m.value))
                    }
                })
                .show_x(false);
            if let Some(m) = y_max {
                p = p.include_y(m);
            }
            p.show(ui, |pu| {
                for t in traces {
                    if !t.pts.is_empty() {
                        pu.line(
                            Line::new(t.name, PlotPoints::from(t.pts))
                                .color(t.color)
                                .width(1.8),
                        );
                    }
                }
            });
        });
}

fn charts(ui: &mut egui::Ui, hist: &[monitor::Sample], win: f64, only: &[&str]) {
    let Some(last) = hist.last() else { return };
    let series = |f: &dyn Fn(&monitor::Sample) -> Option<f64>| monitor::window(hist, win, f);
    let gap = 14.0;

    let cols = if ui.available_width() < 760.0 { 1 } else { 2 };
    let w = (ui.available_width() - gap * (cols - 1) as f32) / cols as f32;
    let pl = pal();
    let opt = |v: Option<f32>, unit: &str| v.map(|x| format!("{x:.0}{unit}")).unwrap_or("-".into());
    let mb = |v: f64| format!("{:.1} МБ/с", v / 1e6);
    let thermal = last
        .thermal_pressure
        .and_then(|p| ["", "", "троттлинг", "перегрев"].get(p as usize).copied())
        .unwrap_or("");
    let pressure = match last.mem_pressure {
        Some(2) => "давление повышено",
        Some(4) => "давление критическое",
        _ => "",
    };
    #[allow(clippy::type_complexity)]
    let charts: Vec<(&str, &str, &str, Vec<Trace>, Option<f64>)> = vec![
        (
            "cpu",
            "Процессор и графика",
            "",
            vec![
                Trace {
                    name: "CPU",
                    now: format!("{:.0}%", last.cpu),
                    pts: series(&|s| Some(s.cpu as f64)),
                    color: pl.accent,
                },
                Trace {
                    name: "GPU",
                    now: opt(last.gpu, "%"),
                    pts: series(&|s| s.gpu.map(f64::from)),
                    color: pl.ok,
                },
            ],
            Some(100.0),
        ),
        (
            "mem",
            "Память",
            pressure,
            vec![
                Trace {
                    name: "Занято",
                    now: format!("{:.0}%", last.mem_pct),
                    pts: series(&|s| Some(s.mem_pct as f64)),
                    color: pl.accent,
                },
                Trace {
                    name: "Своп",
                    now: util::bytes(last.swap_bytes),
                    pts: vec![],
                    color: pl.faint,
                },
            ],
            Some(100.0),
        ),
        (
            "temp",
            "Температура, °C",
            thermal,
            vec![
                Trace {
                    name: "SoC",
                    now: opt(last.soc_temp, "°"),
                    pts: series(&|s| s.soc_temp.map(f64::from)),
                    color: pl.crit,
                },
                Trace {
                    name: "SSD",
                    now: opt(last.ssd_temp, "°"),
                    pts: series(&|s| s.ssd_temp.map(f64::from)),
                    color: pl.warn,
                },
                Trace {
                    name: "Батарея",
                    now: opt(last.battery_temp, "°"),
                    pts: series(&|s| s.battery_temp.map(f64::from)),
                    color: pl.ok,
                },
            ],
            None,
        ),
        (
            "power",
            "Батарея: заряд + / разряд -",
            "",
            vec![Trace {
                name: "",
                now: last
                    .power_w
                    .map(|p| format!("{p:+.1} Вт"))
                    .unwrap_or("-".into()),
                pts: series(&|s| s.power_w.map(f64::from)),
                color: pl.warn,
            }],
            None,
        ),
        (
            "disk",
            "Накопитель",
            "",
            vec![
                Trace {
                    name: "Чтение",
                    now: mb(last.disk_read_bps),
                    pts: series(&|s| Some(s.disk_read_bps / 1e6)),
                    color: pl.accent,
                },
                Trace {
                    name: "Запись",
                    now: mb(last.disk_write_bps),
                    pts: series(&|s| Some(s.disk_write_bps / 1e6)),
                    color: pl.crit,
                },
            ],
            Some(1.0),
        ),
        (
            "net",
            "Сеть",
            "",
            vec![
                Trace {
                    name: "Приём",
                    now: mb(last.net_rx_bps),
                    pts: series(&|s| Some(s.net_rx_bps / 1e6)),
                    color: pl.ok,
                },
                Trace {
                    name: "Передача",
                    now: mb(last.net_tx_bps),
                    pts: series(&|s| Some(s.net_tx_bps / 1e6)),
                    color: pl.warn,
                },
            ],
            Some(1.0),
        ),
    ];

    let mut it = charts
        .into_iter()
        .filter(|c| {
            (only.is_empty() || only.contains(&c.0)) && c.3.iter().any(|t| !t.pts.is_empty())
        })
        .peekable();
    while it.peek().is_some() {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (id, t, note, traces, y) in it.by_ref().take(cols) {
                column(ui, w, |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    chart(ui, id, t, note, traces, y, win);
                });
            }
        });
        ui.add_space(gap - 6.0);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum NavMark {
    None,
    Level(Level),
    Busy,
}

impl IrisApp {
    fn page_key(&self) -> String {
        match &self.page {
            Page::Section(id) => format!("s-{id}"),
            Page::Act => "act".into(),
            Page::Summary => "summary".into(),
            Page::Fixes => "fixes".into(),
            Page::Monitor => "monitor".into(),
            Page::MemTest => "ram".into(),
            Page::GpuTest => "gpu".into(),
            Page::CpuTest => "cpu".into(),
            Page::Ports => "ports".into(),
            Page::Tools => "tools".into(),
        }
    }

    fn nav_item(&mut self, ui: &mut egui::Ui, page: Page, label: &str, mark: NavMark) {
        let on = self.page == page;
        let (r, resp) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 29.0), egui::Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tr(label)));
        let p = ui.painter();
        if on {
            p.rect_filled(r, 7, pal().accent.gamma_multiply(0.18));
        } else if resp.hovered() || resp.has_focus() {
            p.rect_filled(r, 7, pal().line.gamma_multiply(0.6));
        }
        let fam = if on {
            bold()
        } else {
            egui::FontFamily::Proportional
        };
        let col = if on || resp.hovered() {
            pal().text
        } else {
            pal().dim
        };
        p.text(
            r.left_center() + egui::vec2(10.0, 0.0),
            egui::Align2::LEFT_CENTER,
            tr(label),
            egui::FontId::new(13.5, fam),
            col,
        );
        let at = r.right_center() - egui::vec2(12.0, 0.0);
        match mark {
            NavMark::Level(l) if l >= Level::Warn => {
                p.circle_filled(at, 3.5, level_color(l));
            }
            NavMark::Busy => {
                let k = (ui.input(|i| i.time) * 4.0).sin() as f32 * 0.35 + 0.65;
                p.circle_filled(at, 4.0, pal().accent.gamma_multiply(k));
            }
            _ => {}
        }
        if resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            self.page = page;
        }
    }

    fn nav(&mut self, ui: &mut egui::Ui) {
        let busy = |b: bool| if b { NavMark::Busy } else { NavMark::None };
        let act = self.act.progress.lock().unwrap().is_some();
        let cpu = self.cpu.run.as_ref().is_some_and(|r| {
            matches!(
                r.snapshot().state,
                crate::cputest::State::Running | crate::cputest::State::Preparing
            )
        });
        let gpu = self.gpu.run.as_ref().is_some_and(|r| {
            matches!(
                r.snapshot().state,
                crate::gputest::State::Running | crate::gputest::State::Preparing
            )
        });
        let ram = self.mem.run.as_ref().is_some_and(|r| {
            matches!(
                r.snapshot().state,
                memtest::State::Running | memtest::State::Preparing | memtest::State::Waiting
            )
        });
        let ctx = ui.ctx().clone();

        egui::Panel::bottom("nav-foot")
            .show_separator_line(false)
            .frame(egui::Frame::new().inner_margin(egui::Margin {
                left: 10,
                right: 4,
                top: 10,
                bottom: 0,
            }))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                if let Some(r) = &self.report {
                    ui.add(egui::Label::new(rich(&r.host).size(12.5).family(bold())).truncate());
                    ui.tlabel(rich(&r.os).small().color(pal().faint));
                }
                let collecting = self.rx.is_some();
                let status = if collecting {
                    "Собираю данные..."
                } else {
                    self.status.as_str()
                };
                if !status.is_empty() {
                    ui.add(egui::Label::new(rich(status).small().color(pal().dim)).wrap());
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().button_padding = egui::vec2(9.0, 4.0);
                    if ui
                        .add_enabled(!collecting, egui::Button::new(rich("Обновить").size(12.5)))
                        .clicked()
                    {
                        self.refresh(&ctx);
                    }
                    ui.menu_button(rich("Ещё").size(12.5), |ui| {
                        if ui.tbutton("Отчёт HTML").clicked() {
                            self.export_html();
                            ui.close();
                        }
                        if ui.tbutton("Снимок JSON").clicked() {
                            self.export();
                            ui.close();
                        }
                        if ui
                            .tbutton("Отчёт для разработчика")
                            .on_hover_text(tr("Файл на рабочий стол, без серийных номеров и имён"))
                            .clicked()
                        {
                            if let Some(r) = &self.report {
                                self.status = match crate::share::save(r) {
                                    Ok(p) => format!(
                                        "На рабочем столе: {}",
                                        p.file_name().unwrap_or_default().to_string_lossy()
                                    ),
                                    Err(e) => format!("Не удалось сохранить: {e}"),
                                };
                            } else {
                                self.status = "Дождитесь конца проверки".into();
                            }
                            ui.close();
                        }
                        ui.menu_button(tr("Язык"), |ui| {
                            for l in crate::i18n::LANGS {
                                if ui.radio(crate::i18n::lang() == l, l.title()).clicked() {
                                    crate::i18n::save(l);
                                    ui.close();
                                }
                            }
                        });
                        ui.separator();
                        if ui
                            .tbutton(if theme::is_light() {
                                "Тема: ночь"
                            } else {
                                "Тема: мастерская"
                            })
                            .clicked()
                        {
                            theme::toggle(&ctx);
                            ui.close();
                        }
                        ui.separator();
                        if ui.tbutton("О программе").clicked() {
                            self.about = true;
                            ui.close();
                        }
                    });
                });
            });

        ui.horizontal(|ui| {
            ui.add_space(6.0);
            theme::mark(ui, 26.0);
            ui.tlabel(rich("Iris").family(bold()).size(20.0));
        });
        ui.add_space(10.0);

        egui::ScrollArea::vertical().id_salt("nav").show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let caption = |ui: &mut egui::Ui, t: &str| {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    ui.tlabel(rich(t).small().color(pal().faint));
                });
                ui.add_space(2.0);
            };
            self.nav_item(ui, Page::Act, "Приёмка и акт", busy(act));
            self.nav_item(ui, Page::Summary, "Сводка", NavMark::None);
            self.nav_item(ui, Page::Fixes, "Исправления", busy(self.fix.busy()));
            self.nav_item(ui, Page::Monitor, "Мониторинг", NavMark::None);
            caption(ui, "Устройство");
            let items: Vec<(&'static str, &'static str, Level)> = self
                .report
                .iter()
                .flat_map(|r| r.sections.iter())
                .filter(|s| {
                    !matches!(s.id, "complaint" | "verdict" | "ports") && !s.id.starts_with("test_")
                })
                .map(|s| (s.id, s.title, s.worst()))
                .collect();
            for (id, t, l) in items {
                self.nav_item(ui, Page::Section(id), t, NavMark::Level(l));
            }
            caption(ui, "Тесты");
            self.nav_item(ui, Page::Ports, "Порты USB-C", NavMark::None);
            self.nav_item(ui, Page::MemTest, "Оперативная память", busy(ram));
            self.nav_item(ui, Page::GpuTest, "Видеопамять", busy(gpu));
            self.nav_item(ui, Page::CpuTest, "Процессор", busy(cpu));
            ui.add_space(12.0);
            self.nav_item(ui, Page::Tools, "Все инструменты", NavMark::None);
        });
    }

    fn page_summary(&mut self, ui: &mut egui::Ui) {
        let Some(r) = &self.report else {
            theme::title(ui, "Сводка", "Собираю данные об устройстве...");
            ui.spinner();
            return;
        };
        theme::title(
            ui,
            "Сводка",
            &format!("{}, данные от {}", r.os, r.generated_at),
        );
        match r.sections.iter().find(|s| s.id == "verdict") {
            Some(v) => theme::verdict(ui, v),
            None => theme::verdict(ui, &crate::verdict::verdict(r)),
        }
        let mut goto = None;
        let mut to_fixes = false;
        let all: Vec<_> = r
            .all_findings()
            .into_iter()
            .filter(|(sec, f)| {
                *sec != "Вердикт по узлам" && !f.title.contains("функциональная проверка")
            })
            .collect();
        let mut list = |ui: &mut egui::Ui, main: bool| {
            for (sec, f) in all
                .iter()
                .filter(|(_, f)| (f.level >= Level::Warn) == main && f.level != Level::Ok)
            {
                if theme::finding(ui, f, Some(sec)) {
                    goto = r.sections.iter().find(|s| s.title == *sec).map(|s| s.id);
                }
            }
        };
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.tlabel(subtitle("Что требует внимания"));
            if ui.tbutton("Как исправить").clicked() {
                to_fixes = true;
            }
        });
        list(ui, true);
        let notes = all.iter().filter(|(_, f)| f.level == Level::Info).count();
        if notes > 0 {
            ui.add_space(8.0);
            egui::CollapsingHeader::new(subtitle(&format!("Заметки: {notes}")))
                .id_salt("notes")
                .show_unindented(ui, |ui| list(ui, false));
        }
        if to_fixes {
            self.page = Page::Fixes;
        }
        if let Some(id) = goto {
            self.page = match id {
                "ports" => Page::Ports,
                _ => Page::Section(id),
            };
        }
    }

    fn page_section(&mut self, ui: &mut egui::Ui, id: &'static str) {
        let Some(s) = self
            .report
            .as_ref()
            .and_then(|r| r.sections.iter().find(|s| s.id == id))
        else {
            ui.spinner();
            return;
        };
        let live = id == "power" && self.live_power.is_some();
        theme::title(
            ui,
            s.title,
            if live {
                "Обновляется само, пока раздел открыт"
            } else {
                ""
            },
        );
        if live {
            let hist: Vec<monitor::Sample> =
                self.mon.lock().unwrap().history.iter().cloned().collect();
            charts(ui, &hist, self.mon_window as f64, &["temp", "power"]);
        }
        for f in &s.findings {
            theme::finding(ui, f, None);
        }
        for e in &s.errors {
            ui.tlabel(rich(format!("Не удалось собрать: {e}")).color(pal().dim));
        }
        if !s.findings.is_empty() {
            ui.add_space(6.0);
        }

        let gap = 14.0;
        let groups: Vec<_> = s.groups.iter().filter(|g| !g.rows.is_empty()).collect();
        let full = ui.available_width();
        if full < 760.0 || groups.len() < 2 {
            for g in groups {
                theme::facts(ui, &g.title, &g.rows);
                ui.add_space(gap - 6.0);
            }
            return;
        }
        let w = (full - gap) / 2.0;
        let chars = (w / 12.5) as usize;
        let height = |g: &crate::model::Group| {
            3 + g
                .rows
                .iter()
                .map(|x| 1 + x.value.chars().count() / chars.max(1))
                .sum::<usize>()
        };
        let (mut cols, mut h) = ([vec![], vec![]], [0usize; 2]);
        for (i, g) in groups.into_iter().enumerate() {
            let k = if live {
                i % 2
            } else {
                usize::from(h[1] < h[0])
            };
            h[k] += height(g);
            cols[k].push(g);
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for col in cols {
                column(ui, w, |ui| {
                    ui.spacing_mut().item_spacing.y = gap;
                    for g in col {
                        theme::facts(ui, &g.title, &g.rows);
                    }
                });
            }
        });
    }

    fn poll_live_power(&mut self, ctx: &egui::Context) {
        if self.page != Page::Section("power") {
            self.live_power = None;
            return;
        }
        let live = self
            .live_power
            .get_or_insert_with(|| spawn_live_power(ctx.clone()));
        if let Some(new) = live.lock().unwrap().take()
            && let Some(slot) = self
                .report
                .as_mut()
                .and_then(|r| r.sections.iter_mut().find(|s| s.id == new.id))
        {
            *slot = new;
        }
    }

    fn poll_fixes(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.fix.running else { return };
        match rx.try_recv() {
            Ok(d) => {
                self.fix.running = None;
                self.fix.done.insert(0, d);
                self.refresh(ctx);
            }
            Err(mpsc::TryRecvError::Disconnected) => self.fix.running = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn page_fixes(&mut self, ui: &mut egui::Ui) {
        use crate::fixes::{self, Act};
        theme::title(
            ui,
            "Исправления",
            "Что можно сделать с найденными проблемами. Без подтверждения Iris ничего не меняет.",
        );
        let Some(r) = &self.report else {
            ui.spinner();
            return;
        };
        let list = fixes::suggest(r);
        let checking = self.rx.is_some();
        let busy = self.fix.busy();

        for d in &self.fix.done {
            let (lvl, text) = match &d.result {
                Err(e) => (Level::Crit, format!("Не получилось. {e}")),
                Ok(m) if checking || d.before == r.generated_at => {
                    (Level::Info, format!("{m}. Проверяю, помогло ли..."))
                }
                Ok(m) if list.iter().any(|f| f.key() == d.key) => (
                    Level::Warn,
                    format!(
                        "{m}. Проблема пока осталась: попробуйте следующий шаг или покажите мастеру."
                    ),
                ),
                Ok(m) => (
                    Level::Ok,
                    format!(
                        "{m}. При повторной проверке проблема не найдена. Понаблюдайте: она может вернуться."
                    ),
                ),
            };
            theme::finding(
                ui,
                &crate::model::Finding {
                    level: lvl,
                    title: d.problem.clone(),
                    detail: text,
                },
                None,
            );
        }

        let mut start: Option<(usize, usize)> = None;
        for (fi, f) in list.iter().enumerate() {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    theme::badge(ui, f.level);
                    let w = ui.available_width();
                    column(ui, w, |ui| {
                        ui.add(egui::Label::new(rich(&f.problem).family(bold()).size(15.0)).wrap());
                        for (i, st) in f.steps.iter().enumerate() {
                            ui.add(
                                egui::Label::new(
                                    rich(format!("{}. {st}", i + 1)).size(13.5).color(pal().dim),
                                )
                                .wrap(),
                            );
                        }
                        if f.acts.is_empty() {
                            return;
                        }
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            for (ai, a) in f.acts.iter().enumerate() {
                                if matches!(a, Act::Copy { .. }) {
                                    continue;
                                }
                                if ui
                                    .add_enabled(!busy, egui::Button::new(rich(a.label())))
                                    .clicked()
                                {
                                    if a.confirm().is_some() {
                                        self.fix.asking = Some((f.key(), ai));
                                    } else {
                                        start = Some((fi, ai));
                                    }
                                }
                            }
                        });
                        for a in &f.acts {
                            let Act::Copy { label, cmd } = a else {
                                continue;
                            };
                            ui.add_space(4.0);
                            ui.tlabel(
                                rich(format!(
                                    "{label}. Нужны права администратора, запустите команду сами:"
                                ))
                                .small()
                                .color(pal().dim),
                            );
                            ui.horizontal_wrapped(|ui| {
                                ui.add(
                                    egui::Label::new(egui::RichText::new(cmd).monospace())
                                        .wrap()
                                        .selectable(true),
                                );
                                let done = self.fix.copied == *cmd;
                                if ui
                                    .tbutton(if done {
                                        "Скопировано"
                                    } else {
                                        "Скопировать"
                                    })
                                    .clicked()
                                {
                                    ui.ctx().copy_text(cmd.clone());
                                    self.fix.copied = cmd.clone();
                                }
                            });
                        }

                        if let Some((k, ai)) = self.fix.asking.clone()
                            && k == f.key()
                            && let Some(q) = f.acts.get(ai).and_then(Act::confirm)
                        {
                            ui.add_space(6.0);
                            theme::notice(ui, &format!("{q}\n{}", fixes::WARNING));
                            ui.horizontal(|ui| {
                                if primary(ui, "Выполнить").clicked() {
                                    start = Some((fi, ai));
                                    self.fix.asking = None;
                                }
                                if ui
                                    .add(
                                        egui::Button::new(rich("Отмена"))
                                            .min_size(egui::vec2(0.0, 38.0)),
                                    )
                                    .clicked()
                                {
                                    self.fix.asking = None;
                                }
                            });
                        }
                    });
                });
            });
        }
        if list.is_empty() {
            ui.tlabel(rich("Исправлять нечего: проблем с готовым решением нет.").color(pal().dim));
        }
        let left = fixes::unsolved(r);
        if !left.is_empty() {
            ui.add_space(8.0);
            ui.tlabel(subtitle("Готового решения нет"));
            for t in left {
                ui.tlabel(rich(t).color(pal().dim));
            }
        }
        let before = r.generated_at.clone();

        let parked = fixes::parked();
        if !parked.is_empty() {
            ui.add_space(14.0);
            ui.tlabel(subtitle("Отключено раньше"));
            for p in parked {
                ui.horizontal(|ui| {
                    ui.tlabel(p.file_name().unwrap_or_default().to_string_lossy());
                    if ui.tbutton("Вернуть").clicked() {
                        self.status = fixes::restore(&p)
                            .unwrap_or_else(|e| format!("Не удалось вернуть: {e}"));
                    }
                });
            }
        }

        if let Some((fi, ai)) = start {
            let f = list[fi].clone();
            let act = f.acts[ai].clone();
            if act.confirm().is_none() {
                if let Err(e) = fixes::perform(&act) {
                    self.status = e;
                }
            } else {
                let (tx, rx) = mpsc::channel();
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let result = fixes::perform(&act);
                    let _ = tx.send(FixDone {
                        key: f.key(),
                        problem: f.problem,
                        result,
                        before,
                    });
                    ctx.request_repaint();
                });
                self.fix.running = Some(rx);
            }
        }
    }

    fn page_monitor(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.tlabel(rich("Мониторинг").text_style(egui::TextStyle::Heading));
            ui.add_space(14.0);
            for (secs, label) in [
                (30, "30 с"),
                (60, "1 мин"),
                (120, "2 мин"),
                (300, "5 мин"),
                (900, "15 мин"),
            ] {
                ui.tselect(&mut self.mon_window, secs, rich(label).size(13.0));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut g = self.mon.lock().unwrap();
                if let Some((p, _)) = &g.recording {
                    let p = p.clone();
                    if ui.tbutton("Остановить запись").clicked() {
                        g.recording = None;
                        self.status = format!("Запись сохранена: {}", p.display());
                    }
                    ui.tlabel(rich("идёт запись").color(pal().crit));
                } else if ui.tbutton("Записать в CSV").clicked() {
                    let p = out_dir().join(format!("iris-monitor-{}.csv", stamp()));
                    self.status = match g.start_recording(p.clone()) {
                        Ok(()) => format!("Пишу в {}", p.display()),
                        Err(e) => format!("Не удалось начать запись: {e}"),
                    };
                }
            });
        });
        ui.add_space(12.0);
        let hist: Vec<monitor::Sample> = self.mon.lock().unwrap().history.iter().cloned().collect();
        let Some(last) = hist.last() else {
            ui.spinner();
            return;
        };
        let pl = pal();
        charts(ui, &hist, self.mon_window as f64, &[]);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.tlabel(subtitle("Ядра"));

            let n = last.cores.len().clamp(1, 8);
            let full = ui.available_width();
            let bw = (full - 8.0 * (n as f32 - 1.0)) / n as f32 - 0.5;
            ui.horizontal_wrapped(|ui| {
                for (i, v) in last.cores.iter().enumerate() {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(bw, 34.0), egui::Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(r, 5, pl.line.gamma_multiply(0.6));
                    let mut f = r;
                    f.set_width(r.width() * (v / 100.0).clamp(0.0, 1.0));
                    p.rect_filled(f, 5, pl.accent.gamma_multiply(0.45));
                    p.text(
                        r.left_center() + egui::vec2(9.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        format!("{i}"),
                        egui::FontId::proportional(12.0),
                        pl.dim,
                    );
                    p.text(
                        r.right_center() - egui::vec2(9.0, 0.0),
                        egui::Align2::RIGHT_CENTER,
                        format!("{v:.0}%"),
                        egui::FontId::new(13.0, bold()),
                        pl.text,
                    );
                }
            });
        });
    }

    fn page_memtest(&mut self, ui: &mut egui::Ui) {
        theme::title(
            ui,
            "Тест оперативной памяти",
            "Паттерны уровня memtest: ищет залипшие биты, ошибки адресации и ячейки, теряющие заряд.",
        );
        let av = tools::catalog()
            .into_iter()
            .find(|t| t.id == "test_ram")
            .map(|t| t.availability);
        if let Some(a @ Availability::Limited(_)) = &av {
            ui.tlabel(rich(a.note()).small().color(pal().faint));
            ui.add_space(6.0);
        }
        let snap = self.mem.run.as_ref().map(|r| r.snapshot());
        let running = snap.as_ref().is_some_and(|s| {
            matches!(
                s.state,
                memtest::State::Running | memtest::State::Preparing | memtest::State::Waiting
            )
        });

        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add_enabled_ui(!running, |ui| {
                ui.horizontal(|ui| {
                    ui.tlabel("Объём:");
                    ui.add(
                        egui::Slider::new(&mut self.mem.size_mb, 64..=self.mem.max_mb)
                            .suffix(tr(" МБ")),
                    );
                    ui.tlabel(
                        rich(format!("(доступно для теста ~{} МБ)", self.mem.max_mb))
                            .color(pal().dim),
                    );
                });
                ui.horizontal(|ui| {
                    ui.tlabel("Проходов:");
                    ui.add(egui::DragValue::new(&mut self.mem.passes).range(1..=100));
                    ui.tlabel("Потоков:");
                    ui.add(egui::DragValue::new(&mut self.mem.threads).range(1..=256));
                });
                ui.add_space(8.0);
                ui.tlabel(subtitle("Что проверять"));
                let w = ui.available_width() / 2.0 - 8.0;
                let secs = &mut self.mem.fade_secs;
                for pair in self.mem.enabled.chunks_mut(2) {
                    ui.horizontal_top(|ui| {
                        for (p, on) in pair {
                            column(ui, w, |ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.horizontal(|ui| {
                                    ui.tcheckbox(on, p.title());
                                    if *p == Pattern::BitFade && *on {
                                        ui.add(
                                            egui::DragValue::new(secs)
                                                .range(10..=7200)
                                                .prefix(tr("пауза "))
                                                .suffix(tr(" с")),
                                        );
                                    }
                                });
                                ui.add(
                                    egui::Label::new(
                                        rich(p.description()).small().color(pal().dim),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(6.0);
                            });
                        }
                    });
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if running {
                    if ui.tbutton(rich("Остановить").family(bold())).clicked()
                        && let Some(r) = &self.mem.run
                    {
                        r.stop();
                    }
                } else if primary(ui, "Запустить тест").clicked() {
                    let patterns: Vec<Pattern> = self
                        .mem
                        .enabled
                        .iter()
                        .filter(|(_, on)| *on)
                        .map(|(p, _)| *p)
                        .collect();
                    if !patterns.is_empty() {
                        self.mem.run = Some(memtest::start(memtest::Config {
                            size_bytes: (self.mem.size_mb as usize) << 20,
                            passes: self.mem.passes,
                            threads: self.mem.threads,
                            patterns,
                            bit_fade_secs: self.mem.fade_secs,
                        }));
                    }
                }
            });
        });

        let Some(s) = snap else { return };
        ui.add_space(8.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (color, head) = match (s.state, s.total_errors) {
                (_, n) if n > 0 => (level_color(Level::Crit), format!("Ошибок: {n}")),
                (memtest::State::Done, _) => (level_color(Level::Ok), "Ошибок не найдено".into()),
                (memtest::State::Failed, _) => {
                    (level_color(Level::Crit), "Тест не запустился".into())
                }
                (memtest::State::Cancelled, _) => (pal().dim, "Остановлен".into()),
                _ => (pal().accent, "Идёт тест...".into()),
            };
            ui.tlabel(rich(head).size(20.0).family(bold()).color(color));
            ui.tlabel(rich(&s.message).color(pal().dim));
            if let Some(p) = s.pattern {
                ui.tlabel(format!(
                    "Проход {}/{}, паттерн {}/{}: {}, прошло {}",
                    s.pass,
                    s.config.passes,
                    s.pattern_index + 1,
                    s.config.patterns.len(),
                    p.title(),
                    util::duration(s.elapsed_secs as u64)
                ));
            }
            if running {
                ui.add(
                    egui::ProgressBar::new(s.fraction)
                        .show_percentage()
                        .animate(true),
                );
            }
            if !s.results.is_empty() {
                ui.add_space(6.0);
                egui::Grid::new("mt_res")
                    .striped(true)
                    .num_columns(5)
                    .show(ui, |ui| {
                        for h in ["Проход", "Паттерн", "Ошибок", "Время", "Скорость"]
                        {
                            ui.tlabel(rich(h).color(pal().dim));
                        }
                        ui.end_row();
                        for r in &s.results {
                            ui.tlabel(r.pass.to_string());
                            ui.tlabel(r.pattern.title());
                            ui.tlabel(rich(r.errors.to_string()).color(level_color(
                                if r.errors > 0 { Level::Crit } else { Level::Ok },
                            )));
                            ui.tlabel(format!("{:.1} с", r.secs));
                            ui.tlabel(if r.gb_per_s > 0.0 {
                                format!("{:.1} ГБ/с", r.gb_per_s)
                            } else {
                                "-".into()
                            });
                            ui.end_row();
                        }
                    });
            }
        });

        if s.total_errors > 0 {
            ui.add_space(8.0);
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.tlabel(rich("Карта сбойных битов (линии данных 0-63)").family(bold()));
                let bars: Vec<Bar> = s
                    .bit_histogram
                    .iter()
                    .enumerate()
                    .map(|(i, n)| Bar::new(i as f64, *n as f64).width(0.8))
                    .collect();
                Plot::new("bits")
                    .height(160.0)
                    .allow_drag(false)
                    .allow_zoom(false)
                    .allow_scroll(false)
                    .show(ui, |pu| {
                        pu.bar_chart(
                            BarChart::new("ошибок на бит", bars).color(level_color(Level::Crit)),
                        );
                    });
                for line in memtest::analyze(&s.bit_histogram) {
                    ui.tlabel(line);
                }
                ui.add_space(4.0);
                ui.tlabel(
                    rich(format!(
                        "Первые ошибки (сохранено {} из {})",
                        s.errors.len(),
                        s.total_errors
                    ))
                    .family(bold()),
                );
                egui::Grid::new("mt_err")
                    .striped(true)
                    .num_columns(5)
                    .show(ui, |ui| {
                        for h in ["Паттерн", "Смещение", "Ожидалось", "Прочитано", "XOR"]
                        {
                            ui.tlabel(rich(h).color(pal().dim));
                        }
                        ui.end_row();
                        for e in s.errors.iter().take(40) {
                            ui.tlabel(e.pattern.title());
                            ui.monospace(format!("0x{:010x}", e.offset));
                            ui.monospace(format!("{:016x}", e.expected));
                            ui.monospace(format!("{:016x}", e.actual));
                            ui.monospace(format!("{:016x}", e.expected ^ e.actual));
                            ui.end_row();
                        }
                    });
            });
        }
    }
}

impl IrisApp {
    fn page_ports(&mut self, ui: &mut egui::Ui) {
        use crate::ports::{self, Support};
        const SETTLE: Duration = Duration::from_millis(2000);
        let ctx = ui.ctx().clone();
        let st = &mut self.ports;
        let poll = st
            .poll
            .get_or_insert_with(|| spawn_port_poll(ctx.clone()))
            .clone();
        let (snap, log, since_change, changes) = {
            let g = poll.lock().unwrap();
            (
                g.snap.clone(),
                g.log.clone(),
                g.changed_at.elapsed(),
                g.changes,
            )
        };
        let Some(snap) = snap else {
            ui.spinner();
            return;
        };

        theme::title(
            ui,
            "Тестер портов USB-C",
            "Ищет обрывы и КЗ через контроллер порта. Это функциональная проверка, не измерение.",
        );
        match &snap.support {
            Support::None(why) => {
                ui.add_space(8.0);
                ui.tlabel(
                    rich(format!(
                        "Извините, на этом устройстве проверка портов недоступна. {why}"
                    ))
                    .color(level_color(Level::Warn)),
                );
                ui.tlabel("Используйте внешний тестер порта.");
                return;
            }
            Support::Limited(why) => {
                ui.tlabel(rich(why).color(level_color(Level::Info)));
            }
            Support::Full(_) => {}
        }

        let usbc: Vec<ports::Port> = snap
            .ports
            .iter()
            .filter(|p| p.kind == "USB-C")
            .cloned()
            .collect();
        let busy = matches!(st.wizard, Wizard::Wait1 | Wizard::Wait2 { .. });

        let now_conn: Vec<i64> = usbc
            .iter()
            .filter(|p| p.connected)
            .map(|p| p.number)
            .collect();
        if !busy
            && let Some(p) = usbc
                .iter()
                .find(|p| p.connected && !st.prev_connected.contains(&p.number))
        {
            st.port = p.number;
        }
        st.prev_connected = now_conn;
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.tlabel(rich("Порт Mac:").family(bold()));
            for p in &usbc {
                let label = format!(
                    "{}{}{}",
                    p.number,
                    if p.transports_supported.iter().any(|t| t == "USB3") {
                        " (USB 3)"
                    } else {
                        " (USB 2)"
                    },
                    if p.connected {
                        " - подключено"
                    } else {
                        ""
                    }
                );
                ui.add_enabled_ui(!busy, |ui| ui.tradio(&mut st.port, p.number, label));
            }
        });
        let Some(port) = usbc.iter().find(|p| p.number == st.port).cloned() else {
            return;
        };
        let stable = since_change >= SETTLE;

        match st.wizard {
            Wizard::Wait1 if stable && port.connected => {
                st.rec_a = Some(port.clone());
                st.wizard = Wizard::Wait2 { since: changes };
            }
            Wizard::Wait2 { since } if changes > since && stable => {
                st.rec_b = Some(port.clone());
                st.wizard = Wizard::Done;
            }
            _ => {}
        }
        if busy {
            ctx.request_repaint_after(Duration::from_millis(250));
        }

        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            let device_view = st.rec_a.is_some();
            let pins = if device_view { ports::device_map(st.rec_a.as_ref(), st.rec_b.as_ref()) } else { ports::pin_map(&port) };
            card().show(ui, |ui| {
                ui.vertical(|ui| {
                    let title = if device_view { "Разъём устройства, Type-C 24 pin".to_string() } else { format!("Порт {} Mac, Type-C 24 pin", port.number) };
                    ui.tlabel(rich(title).family(bold()).size(16.0));
                    if device_view {
                        ui.tlabel(rich("Сторона A - ряд шага 1, сторона B - ряд шага 2 (условно)").small().color(pal().dim));
                    }
                    pin_diagram(ui, &pins);
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for (s, t) in [(ports::PinState::Ok, "работает"), (ports::PinState::Fail, "не работает"), (ports::PinState::Short, "возможно КЗ"), (ports::PinState::NotTestable, "не проверить"), (ports::PinState::Idle, "ждёт шага")] {
                            theme::dot(ui, pin_color(s));
                            ui.tlabel(rich(t).small().color(pal().dim));
                        }
                    });
                    let reasons = ports::untestable_reasons(&pins);
                    if !reasons.is_empty() {
                        ui.add_space(4.0);
                        ui.tlabel(rich("Почему «?»:").small().family(bold()).color(pal().dim));
                        for r in reasons {
                            ui.add(egui::Label::new(rich(format!("• {r}")).small().color(pal().dim)).wrap());
                        }
                    }
                });
            });

            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical(|ui| {
                ui.tlabel(rich("Быстрый тест разъёма устройства").family(bold()).size(17.0));
                let big = |t: &str| rich(t).size(15.0).family(bold());
                match st.wizard {
                    Wizard::Ready => {
                        ui.tlabel(rich("Подключите устройство к выбранному порту исправным кабелем и нажмите «Начать». Дальше Iris сама дождётся стабильного подключения и переворота штекера.").color(pal().dim));
                        ui.add_space(6.0);
                        if primary(ui, "Начать быстрый тест").clicked() {
                            st.rec_a = None;
                            st.rec_b = None;
                            st.wizard = Wizard::Wait1;
                        }
                    }
                    Wizard::Wait1 => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.tlabel(big(if port.connected { "Шаг 1: жду стабильного подключения..." } else { "Шаг 1: подключите устройство к порту" }));
                        });
                        if port.connected {
                            ui.add(egui::ProgressBar::new((since_change.as_secs_f32() / SETTLE.as_secs_f32()).min(1.0)).desired_width(260.0));
                        }
                    }
                    Wizard::Wait2 { since } => {
                        ui.tlabel(rich("Шаг 1 записан").color(level_color(Level::Ok)));
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.tlabel(big(if changes == since { "Шаг 2: переверните штекер В УСТРОЙСТВЕ" } else { "Шаг 2: жду, пока устройство переподключится..." }));
                        });
                        if changes > since {
                            ui.add(egui::ProgressBar::new((since_change.as_secs_f32() / SETTLE.as_secs_f32()).min(1.0)).desired_width(260.0));
                        }
                        ui.tlabel(rich("Mac этот переворот не видит напрямую - Iris ловит отключение и повторное подключение. Если устройство так и не определится, это тоже результат: шаг запишется как «не определилось».").small().color(pal().dim));
                        if ui.tsmall_button("Записать шаг 2 вручную").clicked() {
                            st.rec_b = Some(port.clone());
                            st.wizard = Wizard::Done;
                        }
                    }
                    Wizard::Done => {
                        if let (Some(a), Some(b)) = (&st.rec_a, &st.rec_b) {
                            ui.tlabel(rich("Итог").family(bold()).size(16.0));
                            for (l, t) in ports::compare_steps(a, b) {
                                ui.add(egui::Label::new(rich(format!("{} {t}", level_icon(l))).color(level_color(l))).wrap());
                            }
                            ui.tlabel(rich("Не измерение: Iris видит, работают ли линии, но не их сопротивление. Для замеров - внешний тестер.").small().italics().color(pal().dim));
                        }
                        ui.add_space(6.0);
                        if primary(ui, "Проверить ещё раз").clicked() {
                            st.rec_a = None;
                            st.rec_b = None;
                            st.wizard = Wizard::Wait1;
                        }
                    }
                }
                if busy && ui.tsmall_button("Отменить").clicked() {
                    st.wizard = Wizard::Ready;
                    st.rec_a = None;
                    st.rec_b = None;
                }
                ui.add_space(8.0);
                ui.separator();
                ui.tlabel(rich(format!("Сейчас на порту {}: {}", port.number, if port.connected { format!("подключено, {}", port.transports_active.join(", ")) } else { "пусто".into() })).color(pal().dim));
                });
            });
        });

        ui.add_space(8.0);
        egui::CollapsingHeader::new(subtitle("Подробности: порты, питание, журнал"))
            .default_open(false)
            .show(ui, |ui| {
                ui.tlabel(rich(format!("Живая схема порта {} Mac:", port.number)).family(bold()));
                pin_diagram(ui, &ports::pin_map(&port));
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for p in &usbc {
                        card().show(ui, |ui| {
                            ui.set_width(300.0);
                            ui.tlabel(rich(&p.name).family(bold()));
                            ui.tlabel(if p.connected {
                                "подключено"
                            } else {
                                "свободен"
                            });
                            if p.connected {
                                ui.tlabel(ports::orientation_text(p.orientation));
                                if let Some(r) = ports::routed_pairs(p) {
                                    ui.tlabel(format!("Пара: {r}"));
                                }
                                ui.tlabel(format!("Линии: {}", p.transports_active.join(", ")));
                                ui.tlabel(format!(
                                    "PD: {}",
                                    if p.pd_partner {
                                        format!("есть, {}.0", p.pd_revision.unwrap_or(0))
                                    } else {
                                        "нет".into()
                                    }
                                ));
                                ui.tlabel(format!(
                                    "E-marker кабеля: {}",
                                    if p.cable_emarker {
                                        "есть"
                                    } else {
                                        "нет"
                                    }
                                ));
                            }
                            ui.tlabel(
                                rich(format!("Умеет: {}", p.transports_supported.join(", ")))
                                    .color(pal().dim),
                            );
                            let oc = p.overcurrent_count.unwrap_or(0);
                            ui.tlabel(
                                rich(format!("Перегрузок по току: {oc}")).color(level_color(
                                    if oc > 0 { Level::Warn } else { Level::Ok },
                                )),
                            );
                            let wet = p.liquid == Some(true);
                            ui.tlabel(
                                rich(if wet {
                                    "ЖИДКОСТЬ В РАЗЪЁМЕ"
                                } else {
                                    "Жидкости нет"
                                })
                                .color(level_color(if wet {
                                    Level::Crit
                                } else {
                                    Level::Ok
                                })),
                            );
                            ui.tlabel(
                                rich(format!(
                                    "Подключений за всё время: {}",
                                    p.plug_events.unwrap_or(0)
                                ))
                                .color(pal().dim),
                            );
                        });
                    }
                });
                let pw = &snap.power;
                if pw.connected {
                    ui.add_space(6.0);
                    ui.tlabel(rich("Входящее питание").family(bold()));
                    if let (Some(v), Some(a), Some(w)) = (pw.contract_v, pw.contract_a, pw.watts) {
                        ui.tlabel(format!("Контракт PD: {v:.1} В × {a:.2} А (блок {w} Вт)"));
                    }
                    ui.tlabel(
                        rich(format!(
                            "Профили источника: {}",
                            pw.source_pdos
                                .iter()
                                .map(|p| format!("{:.0}В×{:.1}А", p.volts, p.amps))
                                .collect::<Vec<_>>()
                                .join(", ")
                        ))
                        .color(pal().dim),
                    );
                    if let (Some(v), Some(a)) = (pw.measured_v, pw.measured_a) {
                        ui.tlabel(format!("Фактически: {v:.2} В × {a:.2} А = {:.1} Вт", v * a));
                    }
                    if let Some(r) = pw.path_resistance() {
                        let lvl = if r > 0.6 { Level::Warn } else { Level::Ok };
                        ui.tlabel(
                            rich(format!(
                                "Сопротивление силовой цепи ~{:.0} мОм (оценка)",
                                r * 1000.0
                            ))
                            .color(level_color(lvl)),
                        );
                    }
                }
                ui.add_space(6.0);
                ui.tlabel(rich("Журнал событий (опрос каждые 0.25 с, в фоне)").family(bold()));
                if log.is_empty() {
                    ui.tlabel(rich("Пока тихо.").color(pal().dim));
                }
                for l in log.iter().rev().take(40) {
                    ui.monospace(l);
                }
            });
    }
}

fn pin_color(s: crate::ports::PinState) -> Color32 {
    use crate::ports::PinState::*;
    match s {
        Ok => pal().ok,
        Fail => pal().warn,
        Short => pal().crit,
        Idle => pal().faint.gamma_multiply(0.55),
        NotTestable => pal().line,
        Off => pal().line.gamma_multiply(0.5),
    }
}

fn pin_diagram(ui: &mut egui::Ui, pins: &[crate::ports::Pin]) {
    use crate::ports::PinState;
    let find = |id: &str| pins.iter().find(|p| p.id == id);
    let cell = |ui: &mut egui::Ui, p: Option<&crate::ports::Pin>| {
        let Some(p) = p else { return };
        let txt = match p.state {
            PinState::Ok => "OK",
            PinState::Idle => "-",
            PinState::Fail => "НЕТ",
            PinState::Short => "КЗ?",
            PinState::Off => "·",
            PinState::NotTestable => "?",
        };
        let fg = if matches!(p.state, PinState::Ok | PinState::Fail | PinState::Short) {
            pal().card
        } else {
            pal().text
        };
        egui::Frame::new()
            .fill(pin_color(p.state))
            .corner_radius(3)
            .inner_margin(egui::Margin::symmetric(4, 1))
            .show(ui, |ui| {
                ui.set_min_width(54.0);
                ui.vertical_centered(|ui| {
                    ui.tlabel(rich(txt).family(bold()).size(12.0).color(fg));
                });
            })
            .response
            .on_hover_text(tr(&format!("{} {} - {}", p.id, p.name, p.note)));
    };
    ui.spacing_mut().interact_size.y = 20.0;
    egui::Grid::new("pin_grid")
        .num_columns(6)
        .spacing([6.0, 3.0])
        .show(ui, |ui| {
            for i in 0..12 {
                let b = format!("B{}", 12 - i);
                let a = format!("A{}", i + 1);
                let pb = find(&b);
                let pa = find(&a);
                ui.tlabel(
                    rich(pb.map(|p| p.name).unwrap_or(""))
                        .monospace()
                        .color(pal().text),
                );
                cell(ui, pb);
                ui.tlabel(rich(format!("{b:>3}")).monospace().small().color(pal().dim));
                ui.tlabel(rich(format!("{a:<3}")).monospace().small().color(pal().dim));
                cell(ui, pa);
                ui.tlabel(
                    rich(pa.map(|p| p.name).unwrap_or(""))
                        .monospace()
                        .color(pal().text),
                );
                ui.end_row();
            }
        });
}

impl IrisApp {
    fn page_gputest(&mut self, ui: &mut egui::Ui) {
        use crate::gputest::{self, State};
        let g = &mut self.gpu;
        theme::title(
            ui,
            "Тест видеопамяти",
            "Заполняет память графики паттернами и проверяет каждое слово на самом GPU. Перед тестом детектор проверяет сам себя.",
        );
        if g.adapters.is_none() {
            let list = gputest::adapters();
            g.sel = list
                .iter()
                .position(|a| a.kind != "программная (CPU)")
                .unwrap_or(0);
            g.size_mb = list.get(g.sel).map(gputest::suggested_mb).unwrap_or(512);
            g.adapters = Some(list);
        }
        let adapters = g.adapters.clone().unwrap_or_default();
        if adapters.is_empty() {
            ui.tlabel(
                rich("GPU не найден: нет драйвера Metal/Vulkan/DX12.")
                    .color(level_color(Level::Warn)),
            );
            return;
        }
        let snap = g.run.as_ref().map(|r| r.snapshot());
        let running = snap
            .as_ref()
            .is_some_and(|s| matches!(s.state, State::Running | State::Preparing));

        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add_enabled_ui(!running, |ui| {
                ui.tlabel(rich("Видеокарта").family(bold()));
                for a in &adapters {
                    ui.tradio(&mut g.sel, a.index, format!("{}, {}, {}, {}", a.name, a.kind, a.vendor, a.backend));
                }
                let max = (if adapters.get(g.sel).is_some_and(|a| a.kind == "дискретная") { 48 * 1024 } else { (sysinfo::System::new_all().ok().map(|s| s.total_memory()).unwrap_or(8 << 30) >> 20) * 7 / 10 }) as u32;
                ui.horizontal(|ui| {
                    ui.tlabel("Объём:");
                    ui.add(egui::Slider::new(&mut g.size_mb, 64..=max.max(128)).suffix(tr(" МБ")));
                });
                ui.tlabel(rich("Если драйвер не даст столько памяти, Iris протестирует всё, что удалось выделить, и покажет фактический объём.").small().color(pal().dim));
                ui.horizontal(|ui| {
                    ui.tlabel("Проходов:");
                    ui.add(egui::DragValue::new(&mut g.passes).range(1..=100));
                    ui.tcheckbox(&mut g.fade, "Удержание заряда, пауза с:");
                    ui.add_enabled(g.fade, egui::DragValue::new(&mut g.fade_secs).range(10..=3600));
                });
            });
            ui.add_space(6.0);
            if running {
                if ui.tbutton(rich("Остановить").family(bold())).clicked()
                    && let Some(r) = &g.run {
                        r.stop();
                    }
            } else if primary(ui, "Запустить тест видеопамяти").clicked() {
                g.run = Some(gputest::start(gputest::Config { adapter: g.sel, size_mb: g.size_mb, passes: g.passes, fade_secs: if g.fade { g.fade_secs } else { 0 } }));
            }
        });

        let Some(s) = snap else { return };
        ui.add_space(8.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (color, head) = match (s.state, s.total_errors) {
                (_, n) if n > 0 => (level_color(Level::Crit), format!("Ошибок видеопамяти: {n}")),
                (State::Done, _) => (level_color(Level::Ok), "Ошибок не найдено".into()),
                (State::Failed, _) => (level_color(Level::Crit), "Тест не выполнен".into()),
                (State::Cancelled, _) => (pal().dim, "Остановлен".into()),
                _ => (pal().accent, "Идёт тест...".into()),
            };
            ui.tlabel(rich(head).size(20.0).family(bold()).color(color));
            ui.tlabel(rich(&s.message).color(pal().dim));
            match s.selftest {
                Some(true) => ui.tlabel(
                    rich("Самопроверка детектора пройдена: подложенная ошибка найдена")
                        .color(level_color(Level::Ok)),
                ),
                Some(false) => ui.tlabel(
                    rich("Самопроверка не пройдена - результатам на этом GPU доверять нельзя")
                        .color(level_color(Level::Crit)),
                ),
                None => ui.tlabel(""),
            };
            if running {
                ui.tlabel(format!(
                    "Шаг: {}, прошло {}",
                    s.step,
                    util::duration(s.elapsed_secs as u64)
                ));
                ui.add(
                    egui::ProgressBar::new(s.fraction)
                        .show_percentage()
                        .animate(true),
                );
                ui.ctx().request_repaint_after(Duration::from_millis(200));
            }
            if !s.results.is_empty() {
                egui::Grid::new("gt_res")
                    .striped(true)
                    .num_columns(5)
                    .show(ui, |ui| {
                        for h in ["Проход", "Паттерн", "Ошибок", "Время", "Скорость"]
                        {
                            ui.tlabel(rich(h).color(pal().dim));
                        }
                        ui.end_row();
                        for r in &s.results {
                            ui.tlabel(r.pass.to_string());
                            ui.tlabel(&r.name);
                            ui.tlabel(rich(r.errors.to_string()).color(level_color(
                                if r.errors > 0 { Level::Crit } else { Level::Ok },
                            )));
                            ui.tlabel(format!("{:.1} с", r.secs));
                            ui.tlabel(if r.gb_per_s > 0.0 {
                                format!("{:.0} ГБ/с", r.gb_per_s)
                            } else {
                                "-".into()
                            });
                            ui.end_row();
                        }
                    });
            }
        });
        if s.total_errors > 0 {
            ui.add_space(8.0);
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.tlabel(rich("Карта сбойных битов (32-битное слово GPU)").family(bold()));
                let bars: Vec<Bar> = s
                    .bit_histogram
                    .iter()
                    .enumerate()
                    .map(|(i, n)| Bar::new(i as f64, *n as f64).width(0.8))
                    .collect();
                Plot::new("gbits")
                    .height(150.0)
                    .allow_drag(false)
                    .allow_zoom(false)
                    .allow_scroll(false)
                    .show(ui, |pu| {
                        pu.bar_chart(
                            BarChart::new("ошибок на бит", bars).color(level_color(Level::Crit)),
                        );
                    });
                for line in gputest::analyze(&s) {
                    ui.tlabel(line);
                }
                egui::Grid::new("gt_err")
                    .striped(true)
                    .num_columns(5)
                    .show(ui, |ui| {
                        for h in ["Шаг", "Блок", "Смещение", "Ожидалось", "Прочитано"]
                        {
                            ui.tlabel(rich(h).color(pal().dim));
                        }
                        ui.end_row();
                        for e in s.errors.iter().take(40) {
                            ui.tlabel(&e.step);
                            ui.tlabel(e.block.to_string());
                            ui.monospace(format!("0x{:09x}", e.offset));
                            ui.monospace(format!("{:08x}", e.expected));
                            ui.monospace(format!("{:08x}", e.actual));
                            ui.end_row();
                        }
                    });
            });
        }
    }
}

impl IrisApp {
    fn page_cputest(&mut self, ui: &mut egui::Ui) {
        use crate::cputest::{self, State};
        let c = &mut self.cpu;
        theme::title(
            ui,
            "Стабильность процессора",
            "Все ядра считают задачи с известным ответом. Ошибка означает, что процессор считает неверно под нагрузкой.",
        );
        if let Some(a @ Availability::Limited(_)) = tools::catalog()
            .into_iter()
            .find(|t| t.id == "test_cpu")
            .map(|t| t.availability)
        {
            ui.tlabel(rich(a.note()).small().color(pal().faint));
            ui.add_space(6.0);
        }
        let snap = c.run.as_ref().map(|r| r.snapshot());
        let running = snap
            .as_ref()
            .is_some_and(|s| matches!(s.state, State::Running | State::Preparing));
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add_enabled_ui(!running, |ui| {
                ui.horizontal(|ui| {
                    ui.tlabel("Длительность:");
                    ui.add(
                        egui::Slider::new(&mut c.duration, 10..=3600)
                            .suffix(tr(" с"))
                            .logarithmic(true),
                    );
                    ui.tlabel("Потоков:");
                    ui.add(egui::DragValue::new(&mut c.threads).range(1..=512));
                });
            });
            ui.add_space(6.0);
            if running {
                if ui.tbutton(rich("Остановить").family(bold())).clicked()
                    && let Some(r) = &c.run
                {
                    r.stop();
                }
            } else if primary(ui, "Запустить тест процессора").clicked() {
                c.run = Some(cputest::start(cputest::Config {
                    threads: c.threads,
                    duration_secs: c.duration,
                    loads: vec![],
                }));
            }
        });
        let Some(s) = snap else { return };
        ui.add_space(8.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (color, head) = match (s.state, s.total_errors) {
                (_, n) if n > 0 => (level_color(Level::Crit), format!("Ошибок вычислений: {n}")),
                (State::Done, _) if s.selftest == Some(false) => {
                    (level_color(Level::Crit), "Эталоны не совпали".into())
                }
                (State::Done, _) => (level_color(Level::Ok), "Процессор стабилен".into()),
                (State::Cancelled, _) => (pal().dim, "Остановлен".into()),
                _ => (pal().accent, "Идёт нагрузка...".into()),
            };
            ui.tlabel(rich(head).size(20.0).family(bold()).color(color));
            ui.tlabel(rich(&s.message).color(pal().dim));
            if running {
                ui.add(
                    egui::ProgressBar::new((s.elapsed_secs / s.duration_secs.max(1) as f64) as f32)
                        .show_percentage()
                        .animate(true),
                );
                ui.ctx().request_repaint_after(Duration::from_millis(300));
            }
            ui.tlabel(format!(
                "Итераций всего: {}, прошло {}",
                s.total_iterations,
                util::duration(s.elapsed_secs as u64)
            ));
            let pts: Vec<[f64; 2]> = s
                .thermal
                .iter()
                .filter_map(|(t, c, _)| c.map(|c| [*t, c as f64]))
                .collect();
            if !pts.is_empty() {
                ui.tlabel(rich("Температура кристалла под нагрузкой, °C").family(bold()));
                Plot::new("cpu_temp")
                    .height(140.0)
                    .allow_drag(false)
                    .allow_zoom(false)
                    .allow_scroll(false)
                    .include_y(30.0)
                    .show(ui, |pu| {
                        pu.line(
                            Line::new("SoC", PlotPoints::from(pts))
                                .color(level_color(Level::Warn))
                                .width(1.8),
                        );
                    });
            }
            ui.horizontal_wrapped(|ui| {
                for t in &s.threads {
                    let col = if t.errors > 0 {
                        level_color(Level::Crit)
                    } else {
                        level_color(Level::Ok)
                    };
                    egui::Frame::new()
                        .fill(pal().bg)
                        .corner_radius(6)
                        .inner_margin(6)
                        .show(ui, |ui| {
                            ui.tlabel(
                                rich(format!(
                                    "поток {}, {} ит., {} ош.",
                                    t.thread, t.iterations, t.errors
                                ))
                                .color(col)
                                .small(),
                            );
                        });
                }
            });
            for l in cputest::analyze(&s) {
                ui.tlabel(l);
            }
        });
    }
}

pub const COMPLAINTS: &[&str] = &[
    "быстро разряжается",
    "не заряжается",
    "зависает",
    "вылетают программы",
    "греется",
    "тормозит",
    "плохой Wi-Fi",
];

impl IrisApp {
    fn start_act(&mut self, ctx: &egui::Context) {
        let a = &mut self.act;
        a.cancel.store(false, std::sync::atomic::Ordering::Relaxed);
        *a.progress.lock().unwrap() = Some((1, "Запуск...".into()));
        *a.result.lock().unwrap() = None;
        a.adopted = false;
        let (job, quick, prog, cancel, result, ctx) = (
            a.job.clone(),
            a.quick,
            a.progress.clone(),
            a.cancel.clone(),
            a.result.clone(),
            ctx.clone(),
        );
        std::thread::spawn(move || {
            let r = crate::fulltest::run(job.clone(), quick, &cancel, &|n, t| {
                *prog.lock().unwrap() = Some((n, t));
                ctx.request_repaint();
            });
            let path = crate::fulltest::default_dir()
                .join(format!("{}.html", crate::fulltest::file_stem(&job)));
            let saved = crate::fulltest::save(&r, &path).map_err(|e| e.to_string());
            if let Ok(p) = &saved {
                open_path(p);
            }
            *result.lock().unwrap() = Some((r, saved));
            *prog.lock().unwrap() = None;
            ctx.request_repaint();
        });
    }

    fn page_act(&mut self, ui: &mut egui::Ui) {
        let res = self.act.result.lock().unwrap().clone();
        if let Some((r, saved)) = res {
            self.act_result(ui, &r, &saved);
            if !self.act.adopted {
                self.act.adopted = true;
                self.report = Some(r);
            }
            return;
        }
        let progress = self.act.progress.lock().unwrap().clone();
        let running = progress.is_some();
        theme::title(ui, "Приёмка", &self.greeting);

        let gap = 18.0;
        let full = ui.available_width();
        let left = (full * 0.5).clamp(380.0, 520.0);
        let mut start = false;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            column(ui, left, |ui| {
                card().inner_margin(20).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let w = ui.available_width();
                    let a = &mut self.act;
                    let field =
                        |ui: &mut egui::Ui, w: f32, name: &str, v: &mut String, rows: usize| {
                            column(ui, w, |ui| {
                                let l = ui.tlabel(rich(name).size(13.0).color(pal().dim)).id;
                                let e = if rows > 1 {
                                    egui::TextEdit::multiline(v).desired_rows(rows)
                                } else {
                                    egui::TextEdit::singleline(v)
                                };
                                ui.add(e.desired_width(w).margin(egui::Margin::symmetric(10, 7)))
                                    .labelled_by(l);
                            });
                        };
                    ui.add_enabled_ui(!running, |ui| {
                        ui.horizontal_top(|ui| {
                            field(ui, 110.0, "Заказ №", &mut a.job.order, 1);
                            field(ui, w - 118.0, "Клиент", &mut a.job.client, 1);
                        });
                        ui.add_space(6.0);
                        field(ui, w, "На что жалуется", &mut a.job.complaint, 3);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().button_padding = egui::vec2(9.0, 3.0);
                            ui.spacing_mut().interact_size.y = 24.0;
                            for t in COMPLAINTS {
                                let label = rich(*t);
                                let t = crate::i18n::tr_plain(t);
                                let t = t.as_str();
                                let on = a.job.complaint.contains(t);
                                if ui
                                    .add(
                                        egui::Button::selectable(on, label.size(12.5))
                                            .frame_when_inactive(true),
                                    )
                                    .clicked()
                                {
                                    if on {
                                        let rest: Vec<String> = a
                                            .job
                                            .complaint
                                            .split(", ")
                                            .filter(|x| *x != t)
                                            .map(str::to_string)
                                            .collect();
                                        a.job.complaint = rest.join(", ");
                                    } else {
                                        if !a.job.complaint.trim().is_empty() {
                                            a.job.complaint.push_str(", ");
                                        }
                                        a.job.complaint.push_str(t);
                                    }
                                }
                            }
                        });
                        ui.add_space(6.0);
                        field(ui, w, "Мастер", &mut a.job.technician, 1);
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.tselect(&mut a.quick, true, "Быстро, 1 мин");
                            ui.tselect(&mut a.quick, false, "Глубоко, 5 мин");
                        });
                    });
                    ui.add_space(8.0);
                    if running {
                        if ui.tbutton("Остановить тесты").clicked() {
                            a.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                    } else {
                        start = primary(ui, "Начать диагностику").clicked();
                    }
                });
            });
            let right = full - left - gap;
            column(ui, right, |ui| {
                ui.vertical_centered(|ui| {
                    let size = right.min(350.0);
                    match &progress {
                        Some((n, _)) => {
                            let steps = crate::fulltest::STEPS as f32;

                            let wave = (ui.input(|i| i.time) * 2.2).sin() as f32 * 0.5 + 0.5;
                            let k = ((*n as f32 - 1.0) + wave * 0.6) / steps * theme::UNITS as f32;
                            let petals = std::array::from_fn(|i| {
                                Petal::Progress((k - i as f32).clamp(0.0, 1.0))
                            });
                            theme::flower(
                                ui,
                                size,
                                &petals,
                                &format!("{n} из {}", crate::fulltest::STEPS),
                                "проверяю",
                            );
                        }
                        None => {
                            theme::flower(ui, size, &[Petal::Empty; theme::UNITS], "Iris", "готова")
                        }
                    }
                });
                ui.add_space(10.0);
                if let Some((n, text)) = &progress {
                    for (i, name) in [
                        "Диагностика узлов",
                        "Оперативная память",
                        "Видеопамять",
                        "Процессор под нагрузкой",
                        "Вердикт и акт",
                    ]
                    .iter()
                    .enumerate()
                    {
                        let k = i as u32 + 1;
                        ui.horizontal(|ui| {
                            ui.add_space((right - 290.0).max(0.0) / 2.0);
                            theme::dot(
                                ui,
                                if k < *n {
                                    pal().ok
                                } else if k == *n {
                                    pal().accent
                                } else {
                                    pal().line
                                },
                            );
                            let t = rich(*name);
                            ui.tlabel(if k == *n {
                                t.family(bold())
                            } else {
                                t.color(pal().dim)
                            });
                            if k == *n
                                && let Some(d) = text.split_once(": ")
                            {
                                ui.add(
                                    egui::Label::new(rich(d.1).small().color(pal().dim)).truncate(),
                                );
                            }
                        });
                    }
                    ui.ctx().request_repaint_after(Duration::from_millis(40));
                } else if let Some(hw) = self
                    .report
                    .as_ref()
                    .and_then(|r| r.sections.iter().find(|s| s.id == "hardware"))
                {
                    let get = |g: &str, k: &str| {
                        hw.groups
                            .iter()
                            .find(|x| x.title == g)
                            .and_then(|x| x.rows.iter().find(|y| y.key == k))
                            .map(|y| y.value.clone())
                    };
                    ui.vertical_centered(|ui| {
                        if let Some(m) = get("Устройство", "Модель") {
                            ui.tlabel(rich(m).family(bold()).size(18.0));
                        }
                        let line: Vec<String> = [
                            get("Процессор (SoC)", "Чип"),
                            get("Оперативная память", "Объём"),
                            get("Устройство", "Серийный номер").map(|s| format!("S/N {s}")),
                        ]
                        .into_iter()
                        .flatten()
                        .collect();
                        ui.tlabel(rich(line.join(" ,  ")).size(13.0).color(pal().dim));
                    });
                }
            });
        });
        if start {
            self.start_act(ui.ctx());
        }
    }

    fn act_result(&mut self, ui: &mut egui::Ui, r: &Report, saved: &Result<PathBuf, String>) {
        let j = r.job.clone().unwrap_or_default();
        let name = if j.order.is_empty() {
            "Диагностика завершена".to_string()
        } else {
            format!("Заказ № {}", j.order)
        };
        let sub = [j.client, j.complaint]
            .into_iter()
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        theme::title(ui, &name, &sub);
        ui.horizontal(|ui| {
            match saved {
                Ok(p) => {
                    if primary(ui, "Открыть акт").clicked() {
                        open_path(p);
                    }
                }
                Err(e) => {
                    ui.tlabel(rich(format!("Акт не сохранён: {e}")).color(pal().crit));
                }
            }
            if ui
                .add(egui::Button::new(rich("Новый заказ")).min_size(egui::vec2(0.0, 38.0)))
                .clicked()
            {
                *self.act.result.lock().unwrap() = None;
                let tech = self.act.job.technician.clone();
                self.act.job = crate::model::Job {
                    technician: tech,
                    ..Default::default()
                };
            }
        });
        ui.add_space(12.0);
        if let Some(a) = r.sections.iter().find(|s| s.id == "complaint") {
            ui.tlabel(subtitle("Ответ клиенту"));
            for f in &a.findings {
                theme::finding(ui, f, None);
            }
            ui.add_space(8.0);
        }
        if let Some(v) = r.sections.iter().find(|s| s.id == "verdict") {
            theme::verdict(ui, v);
        }
    }
}

fn page_tools(ui: &mut egui::Ui, page: &mut Page) {
    theme::title(
        ui,
        "Все инструменты",
        "Набор одинаков на любой системе. Если здесь что-то недоступно, рядом написано почему.",
    );
    let cat = tools::catalog();
    let mut current: Option<Category> = None;
    for t in &cat {
        if current != Some(t.category) {
            if current.is_some() {
                ui.add_space(16.0);
            }
            current = Some(t.category);
            ui.tlabel(subtitle(t.category.title()));
        }
        let c = match &t.availability {
            Availability::Ready => pal().ok,
            Availability::Limited(_) => pal().info,
            Availability::NeedsRoot(_) | Availability::NeedsDevice(_) => pal().warn,
            Availability::NotOnPlatform(_) | Availability::Planned(_) => pal().faint,
        };
        let target = match t.id {
            "monitor" => Some(Page::Monitor),
            "ports" => Some(Page::Ports),
            "fixes" => Some(Page::Fixes),
            "test_vram" => Some(Page::GpuTest),
            "test_cpu" => Some(Page::CpuTest),
            "test_ram" => Some(Page::MemTest),
            "hardware" | "system" | "storage" | "crashes" | "power" | "startup" | "network"
            | "sleep" => Some(Page::Section(t.id)),
            "fw_versions" => Some(Page::Section("hardware")),
            _ => None,
        }
        .filter(|_| t.availability.usable());
        let dead = target.is_none();
        card()
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    theme::dot(ui, c);
                    let w = ui.available_width() - 250.0;
                    column(ui, w, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let n = rich(t.title).family(bold());
                        ui.tlabel(if dead { n.color(pal().dim) } else { n });
                        ui.add(
                            egui::Label::new(rich(t.description).size(13.0).color(pal().dim))
                                .wrap(),
                        );
                        if !t.availability.note().is_empty() {
                            ui.add(
                                egui::Label::new(
                                    rich(t.availability.note()).small().color(pal().faint),
                                )
                                .wrap(),
                            );
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                        if let Some(p) = target
                            && ui.tbutton("Открыть").clicked()
                        {
                            *page = p;
                        }
                        ui.add_space(6.0);
                        if t.availability != Availability::Ready {
                            ui.tlabel(rich(t.availability.label()).size(12.5).color(c));
                        }
                    });
                });
            });
    }
}

pub fn run(glow: bool) -> Result<(), String> {
    let opts = eframe::NativeOptions {
        renderer: if glow {
            eframe::Renderer::Glow
        } else {
            eframe::Renderer::Wgpu
        },
        viewport: egui::ViewportBuilder::default()
            .with_title("Iris")
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
                    .unwrap_or_default(),
            )
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native("Iris", opts, Box::new(|cc| Ok(Box::new(IrisApp::new(cc)))))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod shots {
    use super::*;

    #[test]
    #[ignore]
    fn icon() {
        let mut h = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1024.0, 1024.0))
            .wgpu()
            .build_ui(|ui| {
                theme::app_icon(&ui.ctx().layer_painter(egui::LayerId::background()), 1024.0);
            });
        std::fs::create_dir_all("assets").unwrap();
        h.render().unwrap().save("assets/icon.png").unwrap();
    }

    use egui_kittest::Harness;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    #[test]
    #[ignore]
    fn shots() {
        crate::i18n::init();
        let dir = PathBuf::from(std::env::var("IRIS_SHOTS").expect("IRIS_SHOTS"));
        let size = std::env::var("IRIS_SIZE").unwrap_or_else(|_| "1280x820".into());
        let (w, hgt) = size
            .split_once('x')
            .map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap()))
            .unwrap();
        let pages = [
            ("act", Page::Act),
            ("act-run", Page::Act),
            ("act-done", Page::Act),
            ("summary", Page::Summary),
            ("fixes", Page::Fixes),
            ("power", Page::Section("power")),
            ("fixes-ask", Page::Fixes),
            ("about", Page::Summary),
            ("hardware", Page::Section("hardware")),
            ("sleep", Page::Section("sleep")),
            ("monitor", Page::Monitor),
            ("ports", Page::Ports),
            ("ram", Page::MemTest),
            ("gpu", Page::GpuTest),
            ("cpu", Page::CpuTest),
            ("tools", Page::Tools),
        ];
        let now = Rc::new(RefCell::new(("act", Page::Act)));
        let ready = Rc::new(Cell::new(false));
        let (want, seen) = (now.clone(), ready.clone());
        let mut app: Option<IrisApp> = None;
        let mut h = Harness::builder()
            .with_size(egui::vec2(w, hgt))
            .with_pixels_per_point(1.5)
            .wgpu()
            .build_ui(move |ui| {
                let a = app.get_or_insert_with(|| {
                    let a = IrisApp::build(ui.ctx());
                    theme::set_light(ui.ctx(), std::env::var("IRIS_LIGHT").is_ok());
                    a
                });
                let (name, page) = want.borrow().clone();
                a.page = page;
                if std::env::var("IRIS_DEMO").is_ok()
                    && let Some(r) = &mut a.report
                {
                    r.host = "MacBook".into();
                    for x in &mut r.sections {
                        x.findings.retain(|f| !f.title.contains("блокируют"));
                    }
                }
                a.about = name == "about";
                *a.act.progress.lock().unwrap() =
                    (name == "act-run").then(|| (3, "Тест видеопамяти: Шахматка (40%)".into()));
                if name == "nav-low" {
                    a.status =
                        "Отчёт сохранён: ~/Iris Reports/iris-report-20261210-120000.html".into();
                }
                let mut res = a.act.result.lock().unwrap();
                *res = (name == "act-done")
                    .then(|| a.report.clone())
                    .flatten()
                    .map(|mut r| {
                        r.sections
                            .retain(|s| s.id != "verdict" && s.id != "complaint");
                        let v = crate::verdict::verdict(&r);
                        let c = crate::complaint::answer(&r, "быстро разряжается").unwrap();
                        r.sections.insert(0, v);
                        r.sections.insert(0, c);
                        r.job = Some(crate::model::Job {
                            order: "1042".into(),
                            client: "Пробный клиент".into(),
                            complaint: "быстро разряжается".into(),
                            technician: String::new(),
                        });
                        (r, Ok(PathBuf::from("akt.html")))
                    });
                drop(res);
                a.act.adopted = true;
                a.draw(ui);
                seen.set(a.report.is_some());
            });
        for _ in 0..150 {
            h.step();
            if ready.get() {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        std::thread::sleep(Duration::from_secs(10));
        for p in pages {
            *now.borrow_mut() = p.clone();
            for _ in 0..6 {
                h.step();
                std::thread::sleep(Duration::from_millis(120));
            }
            h.render()
                .unwrap()
                .save(dir.join(format!("{}.png", p.0)))
                .unwrap();
        }
    }
}
