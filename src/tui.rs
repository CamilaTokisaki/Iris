use crate::i18n::tr;
use crate::model::{Level, Report, Section};
use crate::sections;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Tabs, Wrap};
use ratatui::{DefaultTerminal, Frame};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

enum Msg {
    Full(Report),
    Live(Section),
}

struct App {
    report: Option<Report>,
    tab: usize,
    scroll: u16,
    status: String,
    greeting: String,
    loading: bool,
    tx: Sender<Msg>,
}

fn color(l: Level) -> Color {
    match l {
        Level::Ok => Color::Green,
        Level::Info => Color::Cyan,
        Level::Warn => Color::Yellow,
        Level::Crit => Color::Red,
    }
}

fn mark(l: Level) -> Span<'static> {
    let s = match l {
        Level::Ok => "✓",
        Level::Info => "•",
        Level::Warn => "!",
        Level::Crit => "✗",
    };
    Span::styled(
        s,
        Style::default().fg(color(l)).add_modifier(Modifier::BOLD),
    )
}

fn greeting() -> String {
    let user = std::env::var("USER").unwrap_or_else(|_| "друг".into());
    let list = [
        format!("Здравствуй, {user}, чего желаешь?"),
        format!("Приветик, {user}"),
        format!("Надеюсь, ты хорошо проводишь время, {user}"),
        "У тебя что-то случилось? Давай посмотрим.".to_string(),
    ];
    let i = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as usize)
        .unwrap_or(0);
    list[i % list.len()].clone()
}

impl App {
    fn refresh(&mut self) {
        self.loading = true;
        self.status = "Собираю данные...".into();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Full(sections::collect(&[])));
        });
    }

    fn tab_count(&self) -> usize {
        1 + self.report.as_ref().map_or(0, |r| r.sections.len())
    }

    fn apply(&mut self, m: Msg) {
        match m {
            Msg::Full(r) => {
                self.report = Some(r);
                self.loading = false;
                self.status = "Готово".into();
            }
            Msg::Live(s) => {
                if let Some(r) = &mut self.report
                    && let Some(slot) = r.sections.iter_mut().find(|x| x.id == s.id)
                {
                    *slot = s;
                }
            }
        }
    }

    fn export(&mut self) {
        let Some(r) = &self.report else { return };
        let name = format!(
            "iris-report-{}.json",
            chrono::Local::now().format("%Y%m%d-%H%M%S")
        );
        self.status = match serde_json::to_string_pretty(r)
            .map_err(|e| e.to_string())
            .and_then(|j| std::fs::write(&name, j).map_err(|e| e.to_string()))
        {
            Ok(()) => format!("Отчёт сохранён: {name}"),
            Err(e) => format!("Не удалось сохранить: {e}"),
        };
    }
}

pub fn run() -> std::io::Result<()> {
    let (tx, rx) = mpsc::channel();

    let live_tx = tx.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(3));
            if live_tx.send(Msg::Live(sections::power::collect())).is_err() {
                break;
            }
        }
    });

    let mut app = App {
        report: None,
        tab: 0,
        scroll: 0,
        status: String::new(),
        greeting: greeting(),
        loading: false,
        tx,
    };
    app.refresh();

    let mut terminal = ratatui::init();
    let res = main_loop(&mut terminal, &mut app, rx);
    ratatui::restore();
    res
}

fn main_loop(t: &mut DefaultTerminal, app: &mut App, rx: Receiver<Msg>) -> std::io::Result<()> {
    let mut last_draw = Instant::now() - Duration::from_secs(1);
    loop {
        while let Ok(m) = rx.try_recv() {
            app.apply(m);
        }
        if last_draw.elapsed() > Duration::from_millis(50) {
            t.draw(|f| draw(f, app))?;
            last_draw = Instant::now();
        }
        if !event::poll(Duration::from_millis(200))? {
            continue;
        }
        let Event::Key(k) = event::read()? else {
            continue;
        };
        if k.kind != KeyEventKind::Press {
            continue;
        }
        let n = app.tab_count();
        match k.code {
            KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
            KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => return Ok(()),
            KeyCode::Right | KeyCode::Tab | KeyCode::Char('l') => {
                app.tab = (app.tab + 1) % n;
                app.scroll = 0;
            }
            KeyCode::Left | KeyCode::BackTab | KeyCode::Char('h') => {
                app.tab = (app.tab + n - 1) % n;
                app.scroll = 0;
            }
            KeyCode::Char(c @ '1'..='9') => {
                let i = c as usize - '1' as usize;
                if i < n {
                    app.tab = i;
                    app.scroll = 0;
                }
            }
            KeyCode::Down | KeyCode::Char('j') => app.scroll = app.scroll.saturating_add(1),
            KeyCode::Up | KeyCode::Char('k') => app.scroll = app.scroll.saturating_sub(1),
            KeyCode::PageDown | KeyCode::Char(' ') => app.scroll = app.scroll.saturating_add(15),
            KeyCode::PageUp => app.scroll = app.scroll.saturating_sub(15),
            KeyCode::Home | KeyCode::Char('g') => app.scroll = 0,
            KeyCode::Char('r') if !app.loading => app.refresh(),
            KeyCode::Char('e') => app.export(),
            _ => {}
        }
        last_draw = Instant::now() - Duration::from_secs(1);
    }
}

fn span(s: impl Into<String>) -> Span<'static> {
    Span::raw(tr(&s.into()))
}

fn styled(s: impl Into<String>, st: Style) -> Span<'static> {
    Span::styled(tr(&s.into()), st)
}

fn draw(f: &mut Frame, app: &App) {
    let [head, tabs, body, foot] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(2),
        Constraint::Min(1),
        Constraint::Length(1),
    ])
    .areas(f.area());

    let host = app
        .report
        .as_ref()
        .map(|r| format!("{}, {}", r.host, r.os))
        .unwrap_or_default();
    f.render_widget(
        Paragraph::new(Line::from(vec![
            styled(
                format!(" Iris {} ", env!("CARGO_PKG_VERSION")),
                Style::default().bg(Color::Magenta).fg(Color::Black).bold(),
            ),
            span(format!("  {}  ", app.greeting)),
            styled(host, Style::default().fg(Color::DarkGray)),
        ])),
        head,
    );

    let Some(r) = &app.report else {
        f.render_widget(
            Paragraph::new(tr("\n  Собираю данные о системе...")).fg(Color::Magenta),
            body,
        );
        return;
    };

    let mut titles: Vec<Line> = vec![];
    let worst_all = r
        .sections
        .iter()
        .map(Section::worst)
        .max()
        .unwrap_or(Level::Ok);
    titles.push(Line::from(vec![mark(worst_all), span(" Сводка")]));
    for s in &r.sections {
        titles.push(Line::from(vec![
            mark(s.worst()),
            span(format!(" {}", s.title)),
        ]));
    }
    f.render_widget(
        Tabs::new(titles)
            .select(app.tab)
            .block(
                Block::default()
                    .borders(Borders::BOTTOM)
                    .border_style(Style::default().fg(Color::DarkGray)),
            )
            .highlight_style(Style::default().fg(Color::Magenta).bold().underlined())
            .divider(" │ "),
        tabs,
    );

    let lines = if app.tab == 0 {
        summary_lines(r)
    } else {
        section_lines(&r.sections[app.tab - 1])
    };
    f.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .scroll((app.scroll, 0)),
        body,
    );

    let live = if app.tab > 0 && r.sections[app.tab - 1].id == "power" {
        ", датчики обновляются"
    } else {
        ""
    };
    f.render_widget(
        Paragraph::new(Line::from(vec![
            styled(" ←/→ 1-9", Style::default().fg(Color::Magenta)),
            span(" разделы  "),
            styled("↑/↓ PgUp/PgDn", Style::default().fg(Color::Magenta)),
            span(" прокрутка  "),
            styled("r", Style::default().fg(Color::Magenta)),
            span(" обновить  "),
            styled("e", Style::default().fg(Color::Magenta)),
            span(" JSON  "),
            styled("q", Style::default().fg(Color::Magenta)),
            span(" выход   "),
            styled(
                format!("{}{live}", app.status),
                Style::default().fg(Color::DarkGray),
            ),
        ])),
        foot,
    );
}

fn summary_lines(r: &Report) -> Vec<Line<'static>> {
    let mut v = vec![Line::from("")];
    let all = r.all_findings();
    let count = |l: Level| all.iter().filter(|(_, f)| f.level == l).count();
    v.push(Line::from(vec![
        span("  Найдено: "),
        styled(
            format!("{} критичных", count(Level::Crit)),
            Style::default().fg(Color::Red).bold(),
        ),
        span(", "),
        styled(
            format!("{} предупреждений", count(Level::Warn)),
            Style::default().fg(Color::Yellow).bold(),
        ),
        span(", "),
        styled(
            format!("{} заметок", count(Level::Info)),
            Style::default().fg(Color::Cyan),
        ),
        styled(
            format!("   (отчёт от {})", r.generated_at),
            Style::default().fg(Color::DarkGray),
        ),
    ]));
    v.push(Line::from(""));
    if all.is_empty() {
        v.push(Line::from(vec![
            span("  "),
            mark(Level::Ok),
            span(" Проблем не найдено. Система в порядке."),
        ]));
    }
    for (sec, f) in all {
        v.push(Line::from(vec![
            span("  "),
            mark(f.level),
            span(" "),
            styled(f.title.clone(), Style::default().bold()),
            styled(format!(" , {sec}"), Style::default().fg(Color::DarkGray)),
        ]));
        v.push(Line::from(styled(
            format!("      {}", f.detail),
            Style::default().fg(Color::Gray),
        )));
    }
    v
}

fn section_lines(s: &Section) -> Vec<Line<'static>> {
    let mut v = vec![Line::from("")];
    for f in &s.findings {
        v.push(Line::from(vec![
            span("  "),
            mark(f.level),
            span(" "),
            styled(f.title.clone(), Style::default().bold()),
        ]));
        v.push(Line::from(styled(
            format!("      {}", f.detail),
            Style::default().fg(Color::Gray),
        )));
    }
    for e in &s.errors {
        v.push(Line::from(styled(
            format!("  ошибка сбора: {e}"),
            Style::default().fg(Color::DarkGray),
        )));
    }
    for g in &s.groups {
        v.push(Line::from(""));
        v.push(Line::from(styled(
            format!("  {}", g.title),
            Style::default().fg(Color::Magenta).bold(),
        )));
        let w = g
            .rows
            .iter()
            .map(|r| tr(&r.key).chars().count())
            .max()
            .unwrap_or(0)
            .min(44);
        for row in &g.rows {
            let key = tr(&row.key);
            let pad = w.saturating_sub(key.chars().count());
            let m = row.level.map(mark).unwrap_or_else(|| span(" "));
            let val_style = match row.level {
                Some(Level::Warn) => Style::default().fg(Color::Yellow),
                Some(Level::Crit) => Style::default().fg(Color::Red),
                _ => Style::default(),
            };
            v.push(Line::from(vec![
                span("   "),
                m,
                span(" "),
                styled(
                    format!("{key}{}  ", " ".repeat(pad)),
                    Style::default().fg(Color::Gray),
                ),
                styled(row.value.clone(), val_style),
            ]));
        }
    }
    v
}
