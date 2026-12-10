#[allow(unused_imports)]
use crate::model::{Level, Section};

#[cfg(windows)]
pub fn collect() -> Section {
    crate::win::section(
        "crashes",
        "Сбои и паники",
        crate::win::CRASHES,
        crate::win::crashes,
    )
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn collect() -> Section {
    Section::unsupported("crashes", "Сбои и паники")
}

#[cfg(target_os = "macos")]
pub fn collect() -> Section {
    mac::collect()
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use crate::util;
    use serde_json::Value;
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::Read;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    const WINDOW_DAYS: u64 = 30;

    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    enum Kind {
        Panic,
        ShutdownStall,
        Jetsam,
        Crash,
        Hang,
        Resource,
        Other,
    }

    impl Kind {
        fn title(self) -> &'static str {
            match self {
                Kind::Panic => "Паники ядра",
                Kind::ShutdownStall => "Зависания при выключении",
                Kind::Jetsam => "Нехватка памяти (jetsam)",
                Kind::Crash => "Падения приложений",
                Kind::Hang => "Зависания приложений",
                Kind::Resource => "Превышение лимитов ресурсов",
                Kind::Other => "Прочие отчёты",
            }
        }
    }

    struct Report {
        kind: Kind,
        process: String,
        when: i64,
        detail: String,
        path: PathBuf,
    }

    fn read_head(p: &Path, max: usize) -> Option<String> {
        let mut f = fs::File::open(p).ok()?;
        let mut buf = vec![];
        f.by_ref().take(max as u64).read_to_end(&mut buf).ok()?;
        Some(String::from_utf8_lossy(&buf).into_owned())
    }

    fn header_field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
        text.lines().take(80).find_map(|l| {
            l.strip_prefix(key)
                .map(|v| v.trim_start_matches(':').trim())
        })
    }

    fn process_from_name(file: &str) -> String {
        let stem = file.split('.').next().unwrap_or(file);
        let bytes = stem.as_bytes();
        for i in 0..bytes.len().saturating_sub(5) {
            if (bytes[i] == b'_' || bytes[i] == b'-')
                && bytes[i + 1..i + 5].iter().all(u8::is_ascii_digit)
                && bytes.get(i + 5) == Some(&b'-')
            {
                return stem[..i].to_string();
            }
        }
        stem.to_string()
    }

    fn time_from_name(file: &str) -> Option<i64> {
        use chrono::{Local, NaiveDateTime, TimeZone};
        let b = file.as_bytes();
        (0..b.len().saturating_sub(17)).find_map(|i| {
            let cand = file.get(i..i + 17)?;

            let ok = cand.bytes().enumerate().all(|(j, c)| {
                if [4, 7, 10].contains(&j) {
                    c == b'-'
                } else {
                    c.is_ascii_digit()
                }
            });
            if !ok {
                return None;
            }
            let dt = NaiveDateTime::parse_from_str(cand, "%Y-%m-%d-%H%M%S").ok()?;
            Local
                .from_local_datetime(&dt)
                .earliest()
                .map(|t| t.timestamp())
        })
    }

    fn parse(path: &Path, mtime: i64) -> Option<Report> {
        let name = path.file_name()?.to_string_lossy().to_string();
        let when = time_from_name(&name).unwrap_or(mtime);
        let mut r = Report {
            kind: Kind::Other,
            process: process_from_name(&name),
            when,
            detail: String::new(),
            path: path.to_path_buf(),
        };

        if name.ends_with(".shutdownStall") {
            r.kind = Kind::ShutdownStall;
            r.process = "выключение системы".into();
            r.detail =
                "Процессы не завершились вовремя при выключении/перезагрузке (бинарный spindump)."
                    .into();
        } else if name.ends_with(".panic") {
            r.kind = Kind::Panic;
            let t = read_head(path, 64 * 1024)?;
            r.detail = t
                .lines()
                .find(|l| l.contains("panic("))
                .unwrap_or("")
                .trim()
                .to_string();
        } else if name.ends_with(".ips") {
            let t = read_head(path, 4 * 1024 * 1024)?;
            let (head, body) = t.split_once('\n').unwrap_or((&t, ""));
            let h: Value = serde_json::from_str(head).unwrap_or(Value::Null);
            let b: Value = serde_json::from_str(body).unwrap_or(Value::Null);
            if let Some(n) = h["app_name"]
                .as_str()
                .or(h["name"].as_str())
                .or(b["procName"].as_str())
            {
                r.process = n.to_string();
            }
            let bug = h["bug_type"].as_str().unwrap_or("");
            r.kind = match bug {
                "210" => Kind::Panic,
                "309" | "109" => Kind::Crash,
                "298" => Kind::Jetsam,
                "288" | "228" | "409" => Kind::Hang,
                "385" | "202" | "142" => Kind::Resource,
                _ => Kind::Other,
            };
            r.detail = match r.kind {
                Kind::Panic => {
                    if r.process.is_empty() || r.process == name {
                        r.process = "ядро".into();
                    }
                    b["panicString"]
                        .as_str()
                        .or(h["panicString"].as_str())
                        .unwrap_or("")
                        .lines()
                        .next()
                        .unwrap_or("")
                        .to_string()
                }
                Kind::Crash => {
                    let e = &b["exception"];
                    let term = b["termination"]["indicator"].as_str().unwrap_or("");
                    let ver = h["app_version"].as_str().unwrap_or("");
                    format!(
                        "{} {} {}{}{}",
                        e["type"].as_str().unwrap_or(""),
                        e["signal"].as_str().unwrap_or(""),
                        e["subtype"].as_str().unwrap_or(""),
                        if term.is_empty() {
                            String::new()
                        } else {
                            format!(" - {term}")
                        },
                        if ver.is_empty() {
                            String::new()
                        } else {
                            format!(" (версия {ver})")
                        },
                    )
                    .trim()
                    .to_string()
                }
                Kind::Jetsam => {
                    let largest = b["largestProcess"].as_str().unwrap_or("?");
                    r.process = "система".into();
                    format!("Самый крупный процесс в момент нехватки памяти: {largest}")
                }
                _ => format!("bug_type {bug}"),
            };
        } else if name.ends_with(".diag") || name.ends_with(".spin") || name.ends_with(".hang") {
            let t = read_head(path, 16 * 1024)?;
            if let Some(c) = header_field(&t, "Command")
                && !c.is_empty()
            {
                r.process = c.to_string();
            }
            let event = header_field(&t, "Event").unwrap_or("");
            r.kind = if event.contains("hang") || name.ends_with(".hang") || name.ends_with(".spin")
            {
                Kind::Hang
            } else {
                Kind::Resource
            };
            let amount = ["Writes", "CPU", "Wakeups"]
                .iter()
                .find_map(|k| header_field(&t, k))
                .unwrap_or("");
            let amount = amount.split(", exceeding").next().unwrap_or(amount);
            let action = header_field(&t, "Action taken").unwrap_or("");
            r.detail = format!(
                "{}{}{}",
                event,
                if amount.is_empty() {
                    String::new()
                } else {
                    format!(": {amount}")
                },
                if action.is_empty() || action == "none" {
                    String::new()
                } else {
                    format!(", меры: {action}")
                }
            );
        } else {
            return None;
        }
        Some(r)
    }

    fn scan(dirs: &[PathBuf], since: i64) -> (Vec<Report>, Vec<String>) {
        let mut out = vec![];
        let mut errs = vec![];
        for d in dirs {
            let rd = match fs::read_dir(d) {
                Ok(rd) => rd,
                Err(e) => {
                    if d.exists() {
                        errs.push(format!("{}: {e}", d.display()));
                    }
                    continue;
                }
            };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    continue;
                }
                let mtime = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                if let Some(r) = parse(&p, mtime).filter(|r| r.when >= since) {
                    out.push(r);
                }
            }
        }
        out.sort_by_key(|r| std::cmp::Reverse(r.when));
        (out, errs)
    }

    pub fn collect() -> Section {
        let mut s = Section::new("crashes", "Сбои и паники");
        let home = std::env::var("HOME").unwrap_or_default();
        let dirs = [
            PathBuf::from("/Library/Logs/DiagnosticReports"),
            PathBuf::from("/Library/Logs/DiagnosticReports/Retired"),
            PathBuf::from(format!("{home}/Library/Logs/DiagnosticReports")),
            PathBuf::from(format!("{home}/Library/Logs/DiagnosticReports/Retired")),
        ];
        let since = SystemTime::now()
            .checked_sub(Duration::from_secs(WINDOW_DAYS * 86400))
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let (reports, errs) = scan(&dirs, since);
        for e in errs {
            s.error(e);
        }

        let g = s.group(format!("Отчёты за {WINDOW_DAYS} дней"));
        let mut counts: BTreeMap<Kind, usize> = BTreeMap::new();
        for r in &reports {
            *counts.entry(r.kind).or_default() += 1;
        }
        if counts.is_empty() {
            g.row("Отчётов нет", "-");
        }
        for (k, n) in &counts {
            let lvl = match k {
                Kind::Panic => Level::Crit,
                Kind::ShutdownStall | Kind::Jetsam => Level::Warn,
                Kind::Crash if *n >= 3 => Level::Warn,
                _ => Level::Ok,
            };
            g.row_lvl(k.title(), n, lvl);
        }

        let boot = crate::macos::sysctl::timeval("kern.boottime").unwrap_or(0);
        if let Some(r) = reports
            .iter()
            .find(|r| r.kind == Kind::ShutdownStall && (boot - r.when).abs() < 15 * 60)
        {
            s.find(
                Level::Warn,
                "Последнее выключение перед загрузкой зависло",
                format!(
                    "Отчёт о зависании выключения создан {} - за {} до текущей загрузки. Какой-то процесс не завершался, \
                     и система выключилась принудительно. Расшифровать: sudo spindump -i \"{}\"",
                    util::local_time(r.when),
                    util::duration((boot - r.when).max(0) as u64),
                    r.path.display()
                ),
            );
        }

        for stall in reports.iter().filter(|r| r.kind == Kind::ShutdownStall) {
            let suspects: Vec<String> = reports
                .iter()
                .filter(|r| {
                    matches!(r.kind, Kind::Crash | Kind::Hang)
                        && r.when <= stall.when
                        && stall.when - r.when < 10 * 60
                })
                .map(|r| format!("{} ({})", r.process, util::local_time(r.when)))
                .collect();
            if !suspects.is_empty() {
                s.find(
                    Level::Warn,
                    format!("Перед зависанием выключения {} падало: {}", util::local_time(stall.when), suspects.join(", ")),
                    "Процесс упал или завис за несколько минут до выключения - вероятный виновник того, что система не смогла выключиться штатно.",
                );
            }
        }

        let panics: Vec<_> = reports.iter().filter(|r| r.kind == Kind::Panic).collect();
        if let Some(p) = panics.first() {
            s.find(
                Level::Crit,
                format!(
                    "{} ядра за {WINDOW_DAYS} дней",
                    util::plural(panics.len() as u64, "паника", "паники", "паник")
                ),
                format!(
                    "Последняя: {}. {}",
                    util::local_time(p.when),
                    if p.detail.is_empty() {
                        "Текст паники недоступен."
                    } else {
                        &p.detail
                    }
                ),
            );
        }
        let stalls = reports
            .iter()
            .filter(|r| r.kind == Kind::ShutdownStall)
            .count();
        if stalls > 1 {
            s.find(Level::Warn, format!("Выключение зависало {}", util::plural(stalls as u64, "раз", "раза", "раз")), "Часто виноваты VPN-клиенты, сетевые расширения и фоновые службы сторонних программ (см. «Драйверы и автозапуск»).");
        }
        let jetsam = reports.iter().filter(|r| r.kind == Kind::Jetsam).count();
        if jetsam > 0 {
            s.find(
                Level::Warn,
                format!(
                    "{} нехватки памяти",
                    util::plural(jetsam as u64, "событие", "события", "событий")
                ),
                "macOS принудительно завершала процессы, чтобы освободить ОЗУ.",
            );
        }

        let mut by_proc: BTreeMap<(Kind, String), Vec<&Report>> = BTreeMap::new();
        for r in &reports {
            by_proc
                .entry((r.kind, r.process.clone()))
                .or_default()
                .push(r);
        }
        let mut crashing: Vec<_> = by_proc
            .iter()
            .filter(|((k, _), v)| *k == Kind::Crash && !v.is_empty())
            .collect();
        crashing.sort_by_key(|(_, v)| std::cmp::Reverse(v.len()));
        for ((_, proc), v) in &crashing {
            let lvl = if v.len() >= 3 {
                Level::Warn
            } else {
                Level::Info
            };
            s.find(
                lvl,
                format!(
                    "{proc} падал {}",
                    util::plural(v.len() as u64, "раз", "раза", "раз")
                ),
                format!(
                    "Последний раз {}: {}",
                    util::local_time(v[0].when),
                    v[0].detail
                ),
            );
        }
        let mut res: Vec<_> = by_proc
            .iter()
            .filter(|((k, _), _)| *k == Kind::Resource)
            .collect();
        res.sort_by_key(|(_, v)| std::cmp::Reverse(v.len()));
        if !res.is_empty() {
            let list: Vec<String> = res
                .iter()
                .take(6)
                .map(|((_, p), v)| format!("{p} ×{}", v.len()))
                .collect();
            s.find(
                Level::Info,
                "Процессы превышали лимиты CPU / записи на диск",
                format!("{}. Система отметила их как аномально прожорливые - частая причина нагрева и износа SSD.", list.join(", ")),
            );
        }

        let mut kinds: Vec<Kind> = counts.keys().copied().collect();
        kinds.sort();
        for k in kinds {
            let g = s.group(k.title());
            for r in reports.iter().filter(|r| r.kind == k).take(15) {
                let lvl = match k {
                    Kind::Panic => Some(Level::Crit),
                    Kind::ShutdownStall | Kind::Jetsam => Some(Level::Warn),
                    _ => None,
                };
                let key = format!("{}, {}", util::local_time(r.when), r.process);
                let val = if r.detail.is_empty() {
                    r.path.file_name().unwrap().to_string_lossy().to_string()
                } else {
                    r.detail.clone()
                };
                match lvl {
                    Some(l) => g.row_lvl(key, val, l),
                    None => g.row(key, val),
                };
            }
        }
        s
    }
}
