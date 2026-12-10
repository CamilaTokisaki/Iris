mod compare;
mod complaint;
mod cputest;
mod fixes;
mod fulltest;
mod gputest;
mod gui;
mod html;
mod i18n;
#[cfg(windows)]
mod launch;
mod memtest;
mod model;
mod monitor;
mod ports;
mod sections;
mod share;
mod text;
mod theme;
mod tools;
mod tui;
mod util;
mod verdict;
#[cfg(any(windows, test))]
mod win;

#[cfg(target_os = "macos")]
mod macos;

macro_rules! println {
    () => { std::println!() };
    ($($a:tt)*) => { std::println!("{}", i18n::tr(&format!($($a)*))) };
}
macro_rules! eprintln {
    ($($a:tt)*) => { std::eprintln!("{}", i18n::tr(&format!($($a)*))) };
}

use clap::{Parser, Subcommand};
use std::io::IsTerminal;

#[derive(Parser)]
#[command(
    name = "iris",
    version,
    author = "CamilaTokisaki",
    after_help = "Copyright (C) 2021-2026 CamilaTokisaki. All rights reserved.",
    about = "Iris - глубокая диагностика системы"
)]
struct Cli {
    /// Язык: ru, en, uwu-ru, uwu-en
    #[arg(long, global = true, value_name = "LANG")]
    #[allow(dead_code)]
    lang: Option<String>,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Графический интерфейс (по умолчанию)
    Gui,
    /// Интерфейс в терминале
    Tui,
    /// Тест оперативной памяти без интерфейса
    Memtest {
        /// Объём в мегабайтах (по умолчанию - почти вся доступная память)
        #[arg(short, long)]
        size_mb: Option<usize>,
        /// Число проходов
        #[arg(short, long, default_value_t = 1)]
        passes: u32,
        /// Включить тест удержания заряда с паузой N секунд
        #[arg(long)]
        bit_fade: Option<u64>,
    },
    /// Тест видеопамяти (в духе MATS) через вычислительные шейдеры
    Gputest {
        /// Номер GPU из списка (по умолчанию - первый аппаратный)
        #[arg(short, long)]
        gpu: Option<usize>,
        /// Объём в мегабайтах
        #[arg(short, long)]
        size_mb: Option<u32>,
        /// Число проходов
        #[arg(short, long, default_value_t = 1)]
        passes: u32,
        /// Тест удержания заряда с паузой N секунд
        #[arg(long)]
        fade: Option<u64>,
        /// Только показать список GPU
        #[arg(long)]
        list: bool,
    },
    /// Тест стабильности CPU с проверкой результатов вычислений
    Cputest {
        /// Длительность, секунд
        #[arg(short, long, default_value_t = 60)]
        duration: u64,
        /// Потоков (по умолчанию - все логические ядра)
        #[arg(short, long)]
        threads: Option<usize>,
    },
    /// Сравнить два JSON-снимка «до/после» (iris report --json -o снимок.json)
    Compare {
        before: std::path::PathBuf,
        after: std::path::PathBuf,
        /// Вывести HTML
        #[arg(long)]
        html: bool,
        /// Записать в файл
        #[arg(short = 'o', long)]
        out: Option<std::path::PathBuf>,
    },
    /// Полная диагностика для сервиса: все разделы + тесты ОЗУ, видеопамяти и CPU -> акт (HTML + JSON)
    Fulltest {
        /// Номер заказа
        #[arg(long, default_value = "")]
        order: String,
        /// Клиент
        #[arg(long, default_value = "")]
        client: String,
        /// Заявленная неисправность
        #[arg(long, default_value = "")]
        complaint: String,
        /// Мастер
        #[arg(long, default_value = "")]
        tech: String,
        /// Быстрый режим: короткие тесты (~2 мин вместо ~6)
        #[arg(long)]
        quick: bool,
        /// Куда сохранить акт (.html; рядом будет .json для сравнения «до/после»)
        #[arg(short = 'o', long)]
        out: Option<std::path::PathBuf>,
    },
    /// Что можно исправить и как
    Fix,
    /// Отчёт для разработчика на рабочий стол, без личных данных
    Share,
    /// Каталог инструментов и их доступность на этой системе
    Tools,
    /// Функциональная проверка портов USB-C
    Ports {
        /// Следить за изменениями (подключение, ориентация, линии, PD)
        #[arg(short, long)]
        watch: bool,
    },
    /// Отчёт в терминал или файл
    Report {
        /// Модули через запятую: system, storage, crashes, power, startup (по умолчанию все)
        #[arg(short = 'm', long, value_delimiter = ',')]
        only: Vec<String>,
        /// Вывести JSON вместо текста
        #[arg(long)]
        json: bool,
        /// HTML-отчёт для клиента (удобно с -o отчёт.html)
        #[arg(long, conflicts_with = "json")]
        html: bool,
        /// Записать в файл вместо стандартного вывода
        #[arg(short = 'o', long)]
        out: Option<std::path::PathBuf>,
    },
    /// Список доступных модулей
    Modules,
}

fn main() {
    #[cfg(windows)]
    launch::install();
    i18n::init();
    let cmd = i18n::command(<Cli as clap::CommandFactory>::command());
    let cli = <Cli as clap::FromArgMatches>::from_arg_matches(&cmd.get_matches())
        .unwrap_or_else(|e| e.exit());
    let default = if gui_available() { Cmd::Gui } else { Cmd::Tui };
    match cli.cmd.unwrap_or(default) {
        Cmd::Gui => {
            #[cfg(windows)]
            launch::gui();
            #[cfg(not(windows))]
            if let Err(e) = gui::run(false) {
                eprintln!("Графический интерфейс недоступен ({e}), запускаю терминальный.");
                let _ = tui::run();
            }
        }
        Cmd::Ports { watch } => ports_cli(watch),
        Cmd::Fulltest {
            order,
            client,
            complaint,
            tech,
            quick,
            out,
        } => fulltest_cli(
            model::Job {
                order,
                client,
                complaint,
                technician: tech,
            },
            quick,
            out,
        ),
        Cmd::Compare {
            before,
            after,
            html,
            out,
        } => compare_cli(&before, &after, html, out),
        Cmd::Cputest { duration, threads } => cputest_cli(duration, threads),
        Cmd::Gputest {
            gpu,
            size_mb,
            passes,
            fade,
            list,
        } => gputest_cli(gpu, size_mb, passes, fade, list),
        Cmd::Fix => println!("{}", fixes::render(&sections::collect(&[]))),
        Cmd::Share => match share::save(&sections::collect(&[])) {
            Ok(p) => println!("Сохранён {}", p.display()),
            Err(e) => {
                eprintln!("Не удалось сохранить: {e}");
                std::process::exit(1);
            }
        },
        Cmd::Tools => {
            for t in tools::catalog() {
                println!(
                    "[{}] {} - {}{}",
                    t.category.title(),
                    i18n::tr(t.title),
                    t.availability.label(),
                    if t.availability.note().is_empty() {
                        String::new()
                    } else {
                        format!(": {}", i18n::tr(t.availability.note()))
                    }
                );
            }
        }
        Cmd::Memtest {
            size_mb,
            passes,
            bit_fade,
        } => memtest_cli(size_mb, passes, bit_fade),
        Cmd::Tui => {
            if let Err(e) = tui::run() {
                eprintln!("Ошибка интерфейса: {e}");
                std::process::exit(1);
            }
        }
        Cmd::Modules => {
            for id in sections::ids() {
                println!("{id}");
            }
        }
        Cmd::Report {
            only,
            json,
            html,
            out,
        } => {
            let unknown: Vec<_> = only
                .iter()
                .filter(|o| !sections::ids().contains(&o.as_str()))
                .collect();
            if !unknown.is_empty() {
                eprintln!(
                    "Неизвестные модули: {unknown:?}. Доступны: {}",
                    sections::ids().join(", ")
                );
                std::process::exit(2);
            }
            let r = sections::collect(&only);
            let color = out.is_none() && std::io::stdout().is_terminal();
            let body = if json {
                serde_json::to_string_pretty(&r).unwrap()
            } else if html {
                html::render(&r)
            } else {
                text::render(&r, color)
            };
            match out {
                Some(p) => {
                    if let Err(e) = std::fs::write(&p, body) {
                        eprintln!("Не удалось записать {}: {e}", p.display());
                        std::process::exit(1);
                    }
                    eprintln!("Отчёт сохранён: {}", p.display());
                }
                None => std::println!("{body}"),
            }
        }
    }
}

fn gui_available() -> bool {
    if cfg!(target_os = "linux") {
        std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some()
    } else {
        std::env::var_os("SSH_CONNECTION").is_none()
    }
}

fn memtest_cli(size_mb: Option<usize>, passes: u32, bit_fade: Option<u64>) {
    use memtest::{Pattern, State};
    let size = size_mb
        .map(|m| m << 20)
        .unwrap_or_else(memtest::suggested_size);
    let mut patterns: Vec<Pattern> = Pattern::ALL
        .iter()
        .copied()
        .filter(|p| *p != Pattern::BitFade)
        .collect();
    if bit_fade.is_some() {
        patterns.push(Pattern::BitFade);
    }
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    println!(
        "Тест памяти: {} МБ, проходов {passes}, потоков {threads}",
        size >> 20
    );
    let run = memtest::start(memtest::Config {
        size_bytes: size,
        passes,
        threads,
        patterns,
        bit_fade_secs: bit_fade.unwrap_or(0),
    });
    let mut shown = 0;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let s = run.snapshot();
        while shown < s.results.len() {
            let r = &s.results[shown];
            println!(
                "  проход {}, {:<28} ошибок: {:<6} {:>6.1} с  {}",
                r.pass,
                r.pattern.title(),
                r.errors,
                r.secs,
                if r.gb_per_s > 0.0 {
                    format!("{:.1} ГБ/с", r.gb_per_s)
                } else {
                    String::new()
                }
            );
            shown += 1;
        }
        if matches!(s.state, State::Done | State::Cancelled | State::Failed) {
            println!("{}", s.message);
            for l in memtest::analyze(&s.bit_histogram) {
                println!("  {l}");
            }
            if s.total_errors > 0 {
                std::process::exit(3);
            }
            if s.state == State::Failed {
                std::process::exit(1);
            }
            break;
        }
    }
}

fn ports_cli(watch: bool) {
    let color = std::io::stdout().is_terminal();
    let one = |color: bool| {
        let r = model::Report {
            iris_version: env!("CARGO_PKG_VERSION"),
            generated_at: util::now(),
            host: sysinfo::System::host_name().unwrap_or_default(),
            os: sysinfo::System::long_os_version().unwrap_or_default(),
            job: None,
            sections: vec![ports::section()],
        };
        text::render(&r, color)
    };
    println!("{}", one(color));
    if !watch {
        return;
    }
    println!(
        "Слежу за портами (Ctrl+C - выход). Подключайте, отключайте, переворачивайте штекер..."
    );
    let mut prev = ports::snapshot();
    loop {
        std::thread::sleep(std::time::Duration::from_millis(400));
        let cur = ports::snapshot();
        for line in ports::diff(&prev, &cur) {
            println!("[{}] {line}", chrono::Local::now().format("%H:%M:%S"));
        }
        prev = cur;
    }
}

fn gputest_cli(
    gpu: Option<usize>,
    size_mb: Option<u32>,
    passes: u32,
    fade: Option<u64>,
    list: bool,
) {
    use gputest::State;
    let adapters = gputest::adapters();
    for a in &adapters {
        println!(
            "[{}] {}, {}, {}, {}, драйвер: {}",
            a.index,
            a.name,
            a.kind,
            a.vendor,
            a.backend,
            if a.driver.is_empty() { "-" } else { &a.driver }
        );
    }
    if list {
        return;
    }
    let Some(a) = gpu
        .and_then(|i| adapters.get(i))
        .or_else(|| adapters.iter().find(|a| a.kind != "программная (CPU)"))
    else {
        eprintln!("GPU не найден");
        std::process::exit(1);
    };
    let size = size_mb.unwrap_or_else(|| gputest::suggested_mb(a));
    println!(
        "Тест видеопамяти: {}, {} МБ, проходов {passes}",
        a.name, size
    );
    let run = gputest::start(gputest::Config {
        adapter: a.index,
        size_mb: size,
        passes,
        fade_secs: fade.unwrap_or(0),
    });
    let mut shown = 0;
    let mut said_selftest = false;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(300));
        let s = run.snapshot();
        if !said_selftest && let Some(ok) = s.selftest {
            println!(
                "  {} (выделено {} МБ в {} блоках)",
                if ok {
                    "Самопроверка детектора: OK"
                } else {
                    "Самопроверка детектора: НЕ ПРОЙДЕНА"
                },
                s.allocated_mb,
                s.blocks
            );
            said_selftest = true;
        }
        while shown < s.results.len() {
            let r = &s.results[shown];
            println!(
                "  проход {}, {:<22} ошибок: {:<6} {:>6.1} с  {}",
                r.pass,
                r.name,
                r.errors,
                r.secs,
                if r.gb_per_s > 0.0 {
                    format!("{:.0} ГБ/с", r.gb_per_s)
                } else {
                    String::new()
                }
            );
            shown += 1;
        }
        if matches!(s.state, State::Done | State::Cancelled | State::Failed) {
            println!("{}", s.message);
            for l in gputest::analyze(&s) {
                println!("  {l}");
            }
            std::process::exit(match (s.state, s.total_errors) {
                (State::Failed, _) => 1,
                (_, n) if n > 0 => 3,
                _ => 0,
            });
        }
    }
}

fn cputest_cli(duration: u64, threads: Option<usize>) {
    use cputest::State;
    let n = threads.unwrap_or_else(|| {
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
    });
    println!("Тест стабильности CPU: {n} потоков, {duration} с");
    let run = cputest::start(cputest::Config {
        threads: n,
        duration_secs: duration,
        loads: vec![],
    });
    let mut next = 5u64;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(250));
        let s = run.snapshot();
        let sec = s.elapsed_secs as u64;

        if sec >= next && s.state == State::Running {
            let t = s
                .thermal
                .last()
                .and_then(|x| x.1)
                .map(|t| format!(", {t:.0} °C"))
                .unwrap_or_default();
            println!(
                "  {next:>4} с, итераций {}, ошибок {}{t}",
                s.total_iterations, s.total_errors
            );
            next = sec / 5 * 5 + 5;
        }
        if matches!(s.state, State::Done | State::Cancelled) {
            if s.selftest == Some(false) {
                println!("  ВНИМАНИЕ: эталонные вычисления не совпали ещё до нагрузки");
            }
            println!("{}", s.message);
            for l in cputest::analyze(&s) {
                println!("  {l}");
            }
            std::process::exit(if s.total_errors > 0 || s.selftest == Some(false) {
                3
            } else {
                0
            });
        }
    }
}

fn compare_cli(
    before: &std::path::Path,
    after: &std::path::Path,
    html: bool,
    out: Option<std::path::PathBuf>,
) {
    let load = |p: &std::path::Path| -> serde_json::Value {
        let t = std::fs::read_to_string(p).unwrap_or_else(|e| {
            eprintln!("Не удалось прочитать {}: {e}", p.display());
            std::process::exit(2);
        });
        serde_json::from_str(&t).unwrap_or_else(|e| {
            eprintln!("{} - не JSON-отчёт Iris: {e}", p.display());
            std::process::exit(2);
        })
    };
    let r = compare::compare(&load(before), &load(after));
    let body = if html {
        html::render(&r)
    } else {
        text::render(&r, out.is_none() && std::io::stdout().is_terminal())
    };
    match out {
        Some(p) => {
            if let Err(e) = std::fs::write(&p, body) {
                eprintln!("Не удалось записать {}: {e}", p.display());
                std::process::exit(1);
            }
            eprintln!("Сравнение сохранено: {}", p.display());
        }
        None => std::println!("{body}"),
    }
}

fn fulltest_cli(job: model::Job, quick: bool, out: Option<std::path::PathBuf>) {
    let t0 = std::time::Instant::now();
    println!(
        "Iris, полная диагностика{}",
        if quick {
            " (быстрый режим)"
        } else {
            ""
        }
    );
    let last = std::sync::Mutex::new(0u32);
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let r = fulltest::run(job.clone(), quick, &cancel, &|n, t| {
        let mut l = last.lock().unwrap();
        if *l != n {
            println!("[{n}/{}] {t}", fulltest::STEPS);
            *l = n;
        }
    });
    let path = out.unwrap_or_else(|| {
        fulltest::default_dir().join(format!("{}.html", fulltest::file_stem(&job)))
    });
    if let Err(e) = fulltest::save(&r, &path) {
        eprintln!("Не удалось сохранить акт: {e}");
        std::process::exit(1);
    }
    if let Some(a) = r.sections.iter().find(|s| s.id == "complaint") {
        println!("\nОтвет на жалобу:");
        for f in &a.findings {
            println!("  {}\n    {}", f.title, f.detail);
        }
    }
    let v = r.sections.iter().find(|s| s.id == "verdict").unwrap();
    println!("\n{}", v.findings[0].title);
    for row in &v.groups[0].rows {
        println!("  {:<24} {}", row.key, row.value);
    }
    println!("\nАкт: {}", path.display());
    println!(
        "Снимок для сравнения: {}",
        path.with_extension("json").display()
    );
    println!("Время: {}", util::duration(t0.elapsed().as_secs()));
}
