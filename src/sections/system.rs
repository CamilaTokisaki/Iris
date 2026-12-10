use crate::model::{Level, Section};
use crate::util;
use sysinfo::{ProcessStatus, ProcessesToUpdate, System};

pub fn collect() -> Section {
    let mut s = Section::new("system", "Система");
    let mut sys = match System::new_all() {
        Ok(sys) => sys,
        Err(e) => {
            s.error(format!("sysinfo: {e}"));
            return s;
        }
    };
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    sys.refresh_cpu_usage();
    sys.refresh_processes(ProcessesToUpdate::All, true);

    let g = s.group("Общее");
    g.row("Компьютер", System::host_name().unwrap_or_default());
    g.row("ОС", System::long_os_version().unwrap_or_default());
    g.row("Ядро", System::kernel_version().unwrap_or_default());
    g.row("Архитектура", System::cpu_arch());
    g.row("Аптайм", util::duration(System::uptime().unwrap_or(0)));
    g.row(
        "Загружена",
        util::local_time(System::boot_time().unwrap_or(0) as i64),
    );

    #[cfg(target_os = "macos")]
    mac_extras(&mut s);

    let cpus = sys.cpus();
    let brand = cpus
        .first()
        .map(|c| c.brand().to_string())
        .unwrap_or_default();
    let load = System::load_average().unwrap_or(sysinfo::LoadAvg {
        one: 0.0,
        five: 0.0,
        fifteen: 0.0,
    });
    let g = s.group("Процессор");
    g.row("Модель", brand);
    g.row("Логических ядер", cpus.len());
    g.row("Загрузка", format!("{:.1}%", sys.global_cpu_usage()));

    #[cfg(not(windows))]
    g.row(
        "Load average",
        format!("{:.2} / {:.2} / {:.2}", load.one, load.five, load.fifteen),
    );
    if load.five > cpus.len() as f64 * 1.5 {
        s.find(
            Level::Warn,
            "Очередь на процессор переполнена",
            format!(
                "Load average за 5 минут {:.1} при {} ядрах: задачи ждут процессорного времени.",
                load.five,
                cpus.len()
            ),
        );
    }

    let total = sys.total_memory();
    let used = sys.used_memory();
    let g = s.group("Память");
    g.row("Всего", util::bytes(total));
    g.row(
        "Используется",
        format!(
            "{} ({:.0}%)",
            util::bytes(used),
            util::pct(used as f64, total as f64)
        ),
    );
    g.row("Доступно", util::bytes(sys.available_memory()));
    #[cfg(not(target_os = "macos"))]
    {
        let swap_used = sys.used_swap();
        g.row(
            "Своп",
            format!(
                "{} из {}",
                util::bytes(swap_used),
                util::bytes(sys.total_swap())
            ),
        );
    }
    #[cfg(target_os = "macos")]
    mac_memory(&mut s, total);

    let me = sysinfo::get_current_pid().ok();
    let procs: Vec<_> = sys
        .processes()
        .values()
        .filter(|p| Some(p.pid()) != me)
        .collect();
    let zombies = procs
        .iter()
        .filter(|p| p.status() == ProcessStatus::Zombie)
        .count();

    let mut by_mem = procs.clone();
    by_mem.sort_by_key(|p| std::cmp::Reverse(p.memory()));
    let g = s.group("Больше всего памяти");
    for p in by_mem.iter().take(8) {
        g.row(
            format!("{} [{}]", p.name().to_string_lossy(), p.pid()),
            format!(
                "{} ({:.1}%)",
                util::bytes(p.memory()),
                util::pct(p.memory() as f64, total as f64)
            ),
        );
    }
    if let Some(top) = by_mem.first() {
        let share = util::pct(top.memory() as f64, total as f64);
        if share > 25.0 {
            s.find(
                Level::Info,
                format!(
                    "{} занимает {:.0}% памяти",
                    top.name().to_string_lossy(),
                    share
                ),
                format!(
                    "PID {}, {}. Если это не ожидаемо - возможна утечка памяти.",
                    top.pid(),
                    util::bytes(top.memory())
                ),
            );
        }
    }

    let mut by_cpu = procs.clone();
    by_cpu.sort_by(|a, b| b.cpu_usage().total_cmp(&a.cpu_usage()));
    let g = s.group("Больше всего процессора");
    for p in by_cpu.iter().take(8) {
        g.row(
            format!("{} [{}]", p.name().to_string_lossy(), p.pid()),
            format!("{:.1}%", p.cpu_usage()),
        );
    }

    let g = s.group("Процессы");
    g.row("Всего", procs.len());
    g.row_lvl(
        "Зомби",
        zombies,
        if zombies > 5 { Level::Warn } else { Level::Ok },
    );
    if zombies > 5 {
        s.find(
            Level::Warn,
            format!("{zombies} зомби-процессов"),
            "Завершённые процессы, которых не забрал родитель. Обычно признак бага в приложении-родителе.",
        );
    }
    s
}

#[cfg(target_os = "macos")]
fn mac_extras(s: &mut Section) {
    use crate::macos::sysctl;

    let g = s.groups.last_mut().unwrap();
    if let Some(m) = sysctl::string("hw.model") {
        g.row("Модель Mac", m);
    }
    if let Some(b) = sysctl::string("kern.osversion") {
        g.row("Сборка", b);
    }
    let p = sysctl::int("hw.perflevel0.physicalcpu");
    let e = sysctl::int("hw.perflevel1.physicalcpu");
    if let (Some(p), Some(e)) = (p, e) {
        g.row("Ядра P / E", format!("{p} / {e}"));
    }

    let g = s.group("Последний запуск и выключение");
    let boot = sysctl::string("kern.bootreason");
    let shut = sysctl::string("kern.shutdownreason");
    let wake = sysctl::string("kern.wakereason");
    if let Some(v) = &boot {
        g.row("Причина загрузки", v);
    }
    if let Some(v) = &shut {
        g.row("Причина прошлого выключения", v);
    }
    if let Some(v) = &wake {
        g.row("Причина последнего пробуждения", v);
    }
    if let Some(t) = sysctl::timeval("kern.sleeptime") {
        g.row("Последний сон", util::local_time(t));
    }
    if let Some(t) = sysctl::timeval("kern.waketime") {
        g.row("Последнее пробуждение", util::local_time(t));
    }

    if let Some(v) = shut {
        let l = v.to_lowercase();
        if l.contains("panic") {
            s.find(
                Level::Crit,
                "Прошлое выключение - паника ядра",
                format!("kern.shutdownreason = «{v}». Подробности в разделе «Сбои»."),
            );
        } else if l.contains("therm") {
            s.find(
                Level::Crit,
                "Прошлое выключение - перегрев",
                format!("kern.shutdownreason = «{v}»."),
            );
        } else if l.contains("uvlo") || l.contains("batt") || l.contains("brownout") {
            s.find(
                Level::Warn,
                "Прошлое выключение - пропало питание",
                format!("kern.shutdownreason = «{v}»: просадка напряжения или севшая батарея."),
            );
        } else if l.contains("wdog") {
            s.find(
                Level::Info,
                "Прошлый сброс выполнен через watchdog",
                format!(
                    "kern.shutdownreason = «{v}». На Apple Silicon сторожевой таймер используется и при обычной \
                     перезагрузке, но если рядом есть паника или зависание выключения (раздел «Сбои») - система зависала."
                ),
            );
        }
    }
}

#[cfg(target_os = "macos")]
fn mac_memory(s: &mut Section, total: u64) {
    use crate::macos::sysctl;

    let level = sysctl::int("kern.memorystatus_vm_pressure_level");
    let g = s.groups.last_mut().unwrap();
    if let Some(l) = level {
        let (txt, lvl) = match l {
            1 => ("нормальное", Level::Ok),
            2 => ("повышенное (warn)", Level::Warn),
            4 => ("критическое", Level::Crit),
            _ => ("неизвестно", Level::Info),
        };
        g.row_lvl("Давление памяти", txt, lvl);
        if lvl >= Level::Warn {
            s.find(
                lvl,
                format!("Давление памяти: {txt}"),
                "macOS сжимает память и выгружает её в своп. Это главный источник «тормозов» на Mac с малым объёмом ОЗУ. \
                 Закройте самые прожорливые процессы (список ниже).",
            );
        }
    }
    if let Some(sw) = sysctl::swap() {
        let g = s.groups.iter_mut().find(|g| g.title == "Память").unwrap();
        g.row(
            "Своп",
            format!(
                "{} из {}{}",
                util::bytes(sw.used),
                util::bytes(sw.total),
                if sw.encrypted {
                    " (зашифрован)"
                } else {
                    ""
                }
            ),
        );
        if sw.used > total / 2 {
            s.find(
                Level::Warn,
                "Своп больше половины ОЗУ",
                format!(
                    "Используется {} свопа. Это постоянная запись на SSD и износ накопителя.",
                    util::bytes(sw.used)
                ),
            );
        }
    }
}
