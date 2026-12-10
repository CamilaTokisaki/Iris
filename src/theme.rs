use crate::model::{Finding, Level, Section};
use eframe::egui::{self, Color32, FontFamily, FontId, RichText, Shape, Stroke, TextStyle};
use std::sync::atomic::{AtomicBool, Ordering};

pub struct Pal {
    pub bg: Color32,
    pub side: Color32,
    pub card: Color32,
    pub line: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub ok: Color32,
    pub info: Color32,
    pub warn: Color32,
    pub crit: Color32,
}

const fn c(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

const NIGHT: Pal = Pal {
    bg: c(0x0b0d17),
    side: c(0x10131f),
    card: c(0x151927),
    line: c(0x262b40),
    text: c(0xe9eaf4),
    dim: c(0x9aa0c0),
    faint: c(0x646b8f),
    accent: c(0x9187ff),
    on_accent: c(0x0b0d17),
    ok: c(0x4cc38a),
    info: c(0x5aa9f7),
    warn: c(0xf2b544),
    crit: c(0xf2555a),
};

const DAY: Pal = Pal {
    bg: c(0xf4f5fa),
    side: c(0xe9eaf3),
    card: c(0xffffff),
    line: c(0xd9dbe8),
    text: c(0x181a29),
    dim: c(0x5a6080),
    faint: c(0x868ca8),
    accent: c(0x5a4ee0),
    on_accent: c(0xffffff),
    ok: c(0x178052),
    info: c(0x1f6fc4),
    warn: c(0xa56800),
    crit: c(0xc92c36),
};

static LIGHT: AtomicBool = AtomicBool::new(false);

pub fn is_light() -> bool {
    LIGHT.load(Ordering::Relaxed)
}

pub fn pal() -> &'static Pal {
    if is_light() { &DAY } else { &NIGHT }
}

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn level_color(l: Level) -> Color32 {
    match l {
        Level::Ok => pal().ok,
        Level::Info => pal().info,
        Level::Warn => pal().warn,
        Level::Crit => pal().crit,
    }
}

pub fn level_icon(l: Level) -> &'static str {
    match l {
        Level::Ok => "✓",
        Level::Info => "i",
        Level::Warn => "!",
        Level::Crit => "×",
    }
}

fn install_fonts(ctx: &egui::Context) {
    use egui::epaint::text::{FontTweak, VariationCoords};
    use egui::{FontData, FontDefinitions};
    let mut f = FontDefinitions::default();
    let fallback = f.families[&FontFamily::Proportional].clone();
    let mut add = |name: &str, paths: &[&str], weight: Option<f32>| -> bool {
        let Some(bytes) = paths.iter().find_map(|p| std::fs::read(p).ok()) else {
            return false;
        };
        let mut data = FontData::from_owned(bytes);
        if let Some(w) = weight {
            data = data.tweak(FontTweak {
                coords: VariationCoords::new([(b"wght", w)]),
                ..Default::default()
            });
        }
        f.font_data.insert(name.into(), data.into());
        true
    };
    let (regular, semibold): (&[&str], &[&str]) = if cfg!(target_os = "macos") {
        (
            &["/System/Library/Fonts/SFNS.ttf"],
            &["/System/Library/Fonts/SFNS.ttf"],
        )
    } else if cfg!(windows) {
        (
            &["C:/Windows/Fonts/segoeui.ttf"],
            &[
                "C:/Windows/Fonts/seguisb.ttf",
                "C:/Windows/Fonts/segoeuib.ttf",
            ],
        )
    } else {
        (
            &[
                "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            ],
            &[
                "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
                "/usr/share/fonts/noto/NotoSans-Bold.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            ],
        )
    };
    let variable = cfg!(target_os = "macos");
    let has_r = add("iris", regular, variable.then_some(400.0));
    let has_b = add("iris-bold", semibold, variable.then_some(640.0));
    let chain = |first: Option<&str>| {
        let mut v: Vec<String> = first.map(str::to_string).into_iter().collect();
        v.extend(fallback.clone());
        v
    };
    f.families
        .insert(FontFamily::Proportional, chain(has_r.then_some("iris")));
    f.families.insert(
        bold(),
        chain(has_b.then_some("iris-bold").or(has_r.then_some("iris"))),
    );
    ctx.set_fonts(f);
}

fn theme_file() -> std::path::PathBuf {
    crate::fulltest::default_dir().join(".iris-theme")
}

pub fn init(ctx: &egui::Context) {
    LIGHT.store(
        std::fs::read_to_string(theme_file()).is_ok_and(|t| t.trim() == "light"),
        Ordering::Relaxed,
    );
    install_fonts(ctx);
    apply(ctx);
}

pub fn toggle(ctx: &egui::Context) {
    set_light(ctx, !is_light());
    let _ = std::fs::write(theme_file(), if is_light() { "light" } else { "night" });
}

pub fn set_light(ctx: &egui::Context, light: bool) {
    LIGHT.store(light, Ordering::Relaxed);
    apply(ctx);
}

fn apply(ctx: &egui::Context) {
    let p = pal();
    ctx.set_theme(if is_light() {
        egui::Theme::Light
    } else {
        egui::Theme::Dark
    });
    let mut v = if is_light() {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    v.panel_fill = p.bg;
    v.window_fill = p.card;
    v.extreme_bg_color = if is_light() { c(0xeff0f7) } else { c(0x0e111c) };
    v.faint_bg_color = p.bg;
    v.override_text_color = Some(p.text);
    v.selection.bg_fill = p.accent.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.hyperlink_color = p.accent;
    v.window_stroke = Stroke::new(1.0, p.line);
    let w = &mut v.widgets;
    for (st, fill) in [
        (&mut w.inactive, p.line.gamma_multiply(0.75)),
        (&mut w.hovered, p.line),
        (&mut w.active, p.accent.gamma_multiply(0.45)),
        (&mut w.open, p.line),
    ] {
        st.bg_fill = fill;
        st.weak_bg_fill = fill;
        st.corner_radius = 7.into();
        st.bg_stroke = Stroke::new(1.0, p.line);
        st.fg_stroke.color = p.text;
        st.expansion = 0.0;
    }
    w.hovered.bg_stroke = Stroke::new(1.0, p.faint);
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
    ctx.set_visuals(v);

    let mut s = (*ctx.global_style()).clone();
    s.spacing.item_spacing = egui::vec2(8.0, 6.0);
    s.spacing.button_padding = egui::vec2(12.0, 6.0);
    s.spacing.interact_size.y = 28.0;
    s.text_styles = [
        (TextStyle::Heading, FontId::new(24.0, bold())),
        (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
        (
            TextStyle::Button,
            FontId::new(14.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Small,
            FontId::new(12.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Monospace,
            FontId::new(12.5, FontFamily::Monospace),
        ),
    ]
    .into();
    ctx.set_global_style(s);
}

pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(pal().card)
        .corner_radius(10)
        .inner_margin(16)
}

pub fn title(ui: &mut egui::Ui, text: &str, sub: &str) {
    ui.label(crate::i18n::rich(text).text_style(TextStyle::Heading));
    if !sub.is_empty() {
        ui.set_max_width(ui.available_width());
        ui.add(egui::Label::new(crate::i18n::rich(sub).color(pal().dim)).wrap());
    }
    ui.add_space(12.0);
}

pub fn subtitle(text: &str) -> RichText {
    crate::i18n::rich(text).family(bold()).size(15.0)
}

pub fn primary(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let p = pal();
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for (st, k) in [
            (&mut w.inactive, 1.0),
            (&mut w.hovered, 0.88),
            (&mut w.active, 0.75),
        ] {
            st.weak_bg_fill = p.accent.gamma_multiply(k);
            st.bg_stroke = Stroke::NONE;
        }
        ui.add(
            egui::Button::new(
                crate::i18n::rich(text)
                    .family(bold())
                    .size(15.0)
                    .color(p.on_accent),
            )
            .min_size(egui::vec2(0.0, 38.0)),
        )
    })
    .inner
}

pub fn column<R>(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(
        egui::vec2(width, 0.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_width(width);
            add(ui)
        },
    )
    .inner
}

pub fn dot(ui: &mut egui::Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 18.0), egui::Sense::hover());
    ui.painter().circle_filled(r.center(), 4.0, color);
}

pub fn badge(ui: &mut egui::Ui, l: Level) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
    let (c, col) = (r.center(), level_color(l));
    let p = ui.painter();
    match l {
        Level::Warn => {
            let t = vec![
                c + egui::vec2(0.0, -9.0),
                c + egui::vec2(9.5, 8.0),
                c + egui::vec2(-9.5, 8.0),
            ];
            p.add(Shape::convex_polygon(t, col, Stroke::NONE));
        }
        Level::Crit => {
            p.rect_filled(
                egui::Rect::from_center_size(c, egui::vec2(17.0, 17.0)),
                4,
                col,
            );
        }
        _ => {
            p.circle_filled(c, 8.5, col);
        }
    }
    let off = if l == Level::Warn { 2.0 } else { 0.0 };
    p.text(
        c + egui::vec2(0.0, off),
        egui::Align2::CENTER_CENTER,
        level_icon(l),
        FontId::new(12.0, bold()),
        pal().card,
    );
}

pub fn notice(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .fill(pal().warn.gamma_multiply(0.14))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                badge(ui, Level::Warn);
                let w = ui.available_width();
                column(ui, w, |ui| {
                    ui.add(egui::Label::new(crate::i18n::rich(text).size(13.5)).wrap())
                });
            });
        });
}

pub fn finding(ui: &mut egui::Ui, f: &Finding, section: Option<&str>) -> bool {
    let r = card()
        .inner_margin(egui::Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                badge(ui, f.level);
                ui.add_space(2.0);
                let w = ui.available_width();
                column(ui, w, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.spacing_mut().interact_size.y = 20.0;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(crate::i18n::rich(&f.title).family(bold()));
                        if let Some(s) = section {
                            ui.label(crate::i18n::rich(s).small().color(pal().faint));
                        }
                    });
                    if !f.detail.is_empty() {
                        ui.add(
                            egui::Label::new(
                                crate::i18n::rich(&f.detail).size(13.0).color(pal().dim),
                            )
                            .wrap(),
                        );
                    }
                });
            });
        })
        .response;
    if section.is_none() {
        return false;
    }
    let r = r
        .interact(egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if r.hovered() {
        ui.painter().rect_stroke(
            r.rect,
            10,
            Stroke::new(1.0, pal().faint),
            egui::StrokeKind::Inside,
        );
    }
    r.clicked()
}

pub fn facts(ui: &mut egui::Ui, title: &str, rows: &[crate::model::Row]) {
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(subtitle(title));
        ui.add_space(2.0);
        let full = ui.available_width();

        let long = rows.iter().any(|r| r.key.chars().count() > 38);
        let key_w = if long {
            full * 0.62
        } else {
            (full * 0.4).min(260.0)
        };
        ui.spacing_mut().item_spacing = egui::vec2(12.0, 5.0);
        for row in rows {
            let (y0, x0) = (ui.cursor().top(), ui.cursor().left());
            ui.painter().hline(
                x0..=x0 + full,
                y0,
                Stroke::new(1.0, pal().line.gamma_multiply(0.7)),
            );
            ui.add_space(5.0);
            ui.horizontal_top(|ui| {
                column(ui, key_w, |ui| {
                    ui.add(
                        egui::Label::new(crate::i18n::rich(&row.key).size(13.0).color(pal().dim))
                            .wrap(),
                    );
                });
                let w = ui.available_width();
                column(ui, w, |ui| {
                    let mut t = crate::i18n::rich(&row.value).size(13.0);
                    if let Some(l @ (Level::Warn | Level::Crit)) = row.level {
                        t = t.color(level_color(l)).family(bold());
                    }
                    ui.add(egui::Label::new(t).wrap().selectable(true));
                });
            });
        }
    });
}

#[derive(Clone, Copy)]
pub enum Petal {
    Empty,
    Progress(f32),
    Lit(Level),
}

pub const UNITS: usize = 9;

fn petal_points(c: egui::Pos2, angle: f32, r0: f32, r1: f32, half: f32) -> Vec<egui::Pos2> {
    let (dir, nrm) = (
        egui::vec2(angle.cos(), angle.sin()),
        egui::vec2(-angle.sin(), angle.cos()),
    );
    const N: usize = 18;
    let side = |s: f32, i: usize| {
        let t = i as f32 / N as f32;

        let w = half * (std::f32::consts::PI * t.powf(1.25)).sin();
        c + dir * (r0 + (r1 - r0) * t) + nrm * (w * s)
    };
    let mut v: Vec<_> = (0..=N).map(|i| side(1.0, i)).collect();
    v.extend((1..N).rev().map(|i| side(-1.0, i)));
    v
}

fn paint_flower(
    p: &egui::Painter,
    c: egui::Pos2,
    radius: f32,
    petals: &[Petal; UNITS],
    detail: bool,
) {
    let pl = pal();
    let (r0, r1) = (
        radius * if detail { 0.40 } else { 0.20 },
        radius * if detail { 0.86 } else { 1.0 },
    );
    let half = radius * if detail { 0.145 } else { 0.21 };
    if detail {
        for i in 0..UNITS * 8 {
            let a =
                i as f32 / (UNITS * 8) as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            let d = egui::vec2(a.cos(), a.sin());
            let len = if i % 8 == 0 { 0.07 } else { 0.03 };
            p.line_segment(
                [c + d * radius * (1.0 - len), c + d * radius],
                Stroke::new(1.0, if i % 8 == 0 { pl.faint } else { pl.line }),
            );
        }
        p.circle_stroke(c, radius * 0.36, Stroke::new(1.0, pl.line));
    }
    for (i, st) in petals.iter().enumerate() {
        let a = i as f32 / UNITS as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        match *st {
            Petal::Empty => {
                p.add(Shape::closed_line(
                    petal_points(c, a, r0, r1, half),
                    Stroke::new(1.2, pl.faint.gamma_multiply(0.6)),
                ));
            }
            Petal::Progress(k) => {
                p.add(Shape::closed_line(
                    petal_points(c, a, r0, r1, half),
                    Stroke::new(1.2, pl.faint.gamma_multiply(0.6)),
                ));
                if k > 0.02 {
                    let k = k.min(1.0);
                    p.add(Shape::convex_polygon(
                        petal_points(c, a, r0, r0 + (r1 - r0) * k, half * k),
                        pl.accent,
                        Stroke::NONE,
                    ));
                }
            }
            Petal::Lit(l) => {
                p.add(Shape::convex_polygon(
                    petal_points(c, a, r0, r1, half),
                    level_color(l),
                    Stroke::NONE,
                ));
            }
        }
    }
}

pub fn mark(ui: &mut egui::Ui, size: f32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    paint_flower(
        ui.painter(),
        r.center(),
        size / 2.0,
        &[Petal::Progress(1.0); UNITS],
        false,
    );
}

pub fn flower(ui: &mut egui::Ui, size: f32, petals: &[Petal; UNITS], big: &str, small: &str) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let (p, c) = (ui.painter(), r.center());
    paint_flower(p, c, size / 2.0, petals, true);
    p.text(
        c + egui::vec2(0.0, -8.0),
        egui::Align2::CENTER_CENTER,
        crate::i18n::tr(big),
        FontId::new(size * 0.085, bold()),
        pal().text,
    );
    p.text(
        c + egui::vec2(0.0, size * 0.06),
        egui::Align2::CENTER_CENTER,
        crate::i18n::tr(small),
        FontId::new((size * 0.042).max(10.5), FontFamily::Proportional),
        pal().dim,
    );
}

fn unit_level(l: Level) -> Level {
    if l == Level::Info { Level::Ok } else { l }
}

#[cfg(test)]
pub fn app_icon(p: &egui::Painter, size: f32) {
    let c = egui::pos2(size / 2.0, size / 2.0);
    let r = egui::Rect::from_center_size(c, egui::Vec2::splat(size * 0.80));
    p.rect_filled(r, (size * 0.18) as u8, NIGHT.card);
    paint_flower(p, c, size * 0.31, &[Petal::Progress(1.0); UNITS], false);
}

pub fn verdict(ui: &mut egui::Ui, v: &Section) {
    let rows = &v.groups[0].rows;
    let mut petals = [Petal::Empty; UNITS];
    for (p, r) in petals.iter_mut().zip(rows) {
        if let Some(l) = r.level {
            *p = Petal::Lit(unit_level(l));
        }
    }
    let bad = rows.iter().filter(|r| r.level >= Some(Level::Warn)).count();
    let done = rows.iter().filter(|r| r.level.is_some()).count();
    let (big, small) = if bad == 0 {
        (format!("{done} из {}", rows.len()), "исправны".to_string())
    } else {
        let w = crate::util::plural(bad as u64, "узел", "узла", "узлов");
        (
            bad.to_string(),
            w.split_once(' ').map_or("", |x| x.1).to_string(),
        )
    };
    card().inner_margin(20).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            column(ui, 250.0, |ui| flower(ui, 250.0, &petals, &big, &small));
            ui.add_space(20.0);
            let w = ui.available_width();
            column(ui, w, |ui| {
                if let Some(f) = v.findings.first() {
                    ui.add(
                        egui::Label::new(crate::i18n::rich(&f.title).family(bold()).size(19.0))
                            .wrap(),
                    );
                    ui.add_space(6.0);
                }
                for r in rows {
                    ui.horizontal_top(|ui| {
                        dot(
                            ui,
                            r.level
                                .map(|l| level_color(unit_level(l)))
                                .unwrap_or(pal().line),
                        );
                        column(ui, 168.0, |ui| {
                            ui.label(crate::i18n::rich(&r.key).family(bold()).size(13.0))
                        });
                        let w = ui.available_width();
                        column(ui, w, |ui| {
                            let t = crate::i18n::rich(&r.value).size(13.0);
                            let t = match r.level {
                                Some(l @ (Level::Warn | Level::Crit)) => t.color(level_color(l)),
                                _ => t.color(pal().dim),
                            };
                            ui.add(egui::Label::new(t).wrap());
                        });
                    });
                }
            });
        });
    });
}
