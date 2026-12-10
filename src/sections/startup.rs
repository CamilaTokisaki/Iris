#[allow(unused_imports)]
use crate::model::{Level, Section};

#[cfg(windows)]
pub fn collect() -> Section {
    crate::win::section(
        "startup",
        "Драйверы и автозапуск",
        crate::win::STARTUP,
        |v| crate::win::startup(v, &|p| std::path::Path::new(p).exists()),
    )
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn collect() -> Section {
    Section::unsupported("startup", "Драйверы и автозапуск")
}

#[cfg(target_os = "macos")]
pub fn collect() -> Section {
    let mut s = Section::new("startup", "Драйверы и автозапуск");
    mac::kexts(&mut s);
    mac::sysext(&mut s);
    mac::launchd(&mut s);
    s
}

#[cfg(target_os = "macos")]
pub fn orphans() -> Vec<std::path::PathBuf> {
    mac::orphans()
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use crate::macos::iokit;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    fn run(cmd: &str, args: &[&str]) -> Option<String> {
        let out = Command::new(cmd).args(args).output().ok()?;
        Some(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    pub fn kexts(s: &mut Section) {
        let all = iokit::loaded_kexts();
        let Some(map) = all.as_object() else {
            s.error("Не удалось получить список загруженных kext");
            return;
        };
        let mut third: Vec<(String, String, String)> = map
            .iter()
            .filter(|(id, _)| !id.starts_with("com.apple.") && !id.starts_with("__kernel__"))
            .map(|(id, v)| {
                (
                    id.clone(),
                    v["CFBundleVersion"].as_str().unwrap_or("").to_string(),
                    v["OSBundlePath"].as_str().unwrap_or("").to_string(),
                )
            })
            .collect();
        third.sort();
        let g = s.group("Расширения ядра (kext)");
        g.row("Загружено всего", map.len());
        g.row_lvl(
            "Сторонних",
            third.len(),
            if third.is_empty() {
                Level::Ok
            } else {
                Level::Warn
            },
        );
        for (id, ver, path) in &third {
            g.row_lvl(format!("{id} {ver}"), path, Level::Warn);
        }
        if !third.is_empty() {
            s.find(
                Level::Warn,
                format!("Загружено сторонних kext: {}", third.len()),
                format!(
                    "{}. Код сторонних производителей в ядре - частая причина паник и зависаний; на Apple Silicon он \
                     требует пониженного уровня безопасности.",
                    third.iter().map(|t| t.0.as_str()).collect::<Vec<_>>().join(", ")
                ),
            );
        }
    }

    pub fn sysext(s: &mut Section) {
        let Some(out) = run("systemextensionsctl", &["list"]) else {
            return;
        };
        let g = s.group("Системные расширения");
        let mut n = 0;
        let mut waiting = vec![];
        for line in out.lines() {
            let cols: Vec<&str> = line.split('\t').collect();

            if cols.len() < 6 || cols[2] == "teamID" {
                continue;
            }
            n += 1;
            let state = cols[5].trim().trim_matches(['[', ']']);
            let lvl = if state.contains("waiting") || state.contains("terminat") {
                Level::Info
            } else {
                Level::Ok
            };
            if lvl == Level::Info {
                waiting.push(cols[4].trim().to_string());
            }
            g.row_lvl(
                format!("{} ({})", cols[4].trim(), cols[2].trim()),
                format!("{}, {}", cols[3].trim(), state),
                lvl,
            );
        }
        if n == 0 {
            g.row("Нет", "-");
        }
        if !waiting.is_empty() {
            s.find(
                Level::Info,
                "Системные расширения ждут действия пользователя",
                format!("{}: установлены, но не активированы. Одобрите их в настройках или удалите приложение.", waiting.join(", ")),
            );
        }
    }

    fn launchd_status() -> HashMap<String, (Option<i64>, Option<i64>)> {
        let mut m = HashMap::new();
        if let Some(out) = run("launchctl", &["list"]) {
            for l in out.lines().skip(1) {
                let c: Vec<&str> = l.split('\t').collect();
                if c.len() == 3 {
                    m.insert(c[2].to_string(), (c[0].parse().ok(), c[1].parse().ok()));
                }
            }
        }
        if let Some(out) = run("launchctl", &["print", "system"]) {
            let mut inside = false;
            for l in out.lines() {
                let t = l.trim();
                if t == "services = {" {
                    inside = true;
                    continue;
                }
                if inside && t == "}" {
                    break;
                }
                if inside {
                    let c: Vec<&str> = t.split_whitespace().collect();
                    if c.len() >= 3 {
                        let pid = c[0].parse().ok().filter(|p: &i64| *p > 0);
                        m.insert(c[2..].join(" "), (pid, c[1].parse().ok()));
                    }
                }
            }
        }
        m
    }

    struct Job {
        label: String,
        program: Option<String>,
        bundle_program: bool,
        run_at_load: bool,
        keep_alive: bool,
        disabled: bool,
        file: PathBuf,
    }

    fn parse_job(p: &Path) -> Option<Job> {
        let v: plist::Value = plist::from_file(p).ok()?;
        let d = v.as_dictionary()?;
        let label = d
            .get("Label")
            .and_then(|x| x.as_string())
            .unwrap_or("?")
            .to_string();
        let program = d
            .get("Program")
            .and_then(|x| x.as_string())
            .or_else(|| d.get("ProgramArguments")?.as_array()?.first()?.as_string())
            .map(str::to_string);
        let flag = |k: &str| match d.get(k) {
            Some(plist::Value::Boolean(b)) => *b,
            Some(plist::Value::Dictionary(_)) => true,
            _ => false,
        };
        Some(Job {
            label,
            program,
            bundle_program: d.contains_key("BundleProgram"),
            run_at_load: flag("RunAtLoad"),
            keep_alive: flag("KeepAlive"),
            disabled: flag("Disabled"),
            file: p.to_path_buf(),
        })
    }

    fn exit_text(code: i64) -> String {
        match code {
            78 => "78 (EX_CONFIG - ошибка конфигурации)".into(),
            126 => "126 (нет прав на запуск)".into(),
            127 => "127 (программа не найдена)".into(),
            c if c < 0 => format!("{c} (убит сигналом {})", -c),
            c => c.to_string(),
        }
    }

    pub fn orphans() -> Vec<PathBuf> {
        let home = std::env::var("HOME").unwrap_or_default();
        let mut v: Vec<PathBuf> = [
            "/Library/LaunchDaemons".into(),
            "/Library/LaunchAgents".into(),
            format!("{home}/Library/LaunchAgents"),
        ]
        .into_iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flat_map(|rd| rd.flatten().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "plist"))
        .filter(|p| parse_job(p).is_some_and(|j| missing(&j)))
        .collect();
        v.sort();
        v
    }

    fn missing(j: &Job) -> bool {
        !j.bundle_program
            && j.program
                .as_deref()
                .is_some_and(|p| p.starts_with('/') && !Path::new(p).exists())
    }

    pub fn launchd(s: &mut Section) {
        let home = std::env::var("HOME").unwrap_or_default();
        let dirs = [
            (
                "Службы системы (LaunchDaemons)",
                PathBuf::from("/Library/LaunchDaemons"),
            ),
            (
                "Агенты всех пользователей",
                PathBuf::from("/Library/LaunchAgents"),
            ),
            (
                "Мои агенты (~/Library/LaunchAgents)",
                PathBuf::from(format!("{home}/Library/LaunchAgents")),
            ),
        ];
        let status = launchd_status();
        let mut orphans = vec![];
        let mut failing = vec![];

        for (title, dir) in dirs {
            let Ok(rd) = std::fs::read_dir(&dir) else {
                continue;
            };
            let mut jobs: Vec<Job> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "plist"))
                .filter_map(|p| parse_job(&p))
                .collect();
            jobs.sort_by(|a, b| a.label.cmp(&b.label));
            let g = s.group(title);
            if jobs.is_empty() {
                g.row("Пусто", "-");
            }
            for j in jobs {
                let missing = missing(&j);
                let st = status.get(&j.label);
                let pid = st.and_then(|s| s.0);
                let code = st.and_then(|s| s.1).filter(|c| *c != 0);

                let mut parts = vec![];
                parts.push(match (st, pid) {
                    (_, Some(p)) => format!("работает, PID {p}"),
                    (Some(_), None) => "загружена, не запущена".to_string(),
                    (None, _) if j.disabled => "отключена".to_string(),
                    (None, _) => "не загружена".to_string(),
                });
                if j.run_at_load {
                    parts.push("при входе".into());
                }
                if j.keep_alive {
                    parts.push("перезапуск".into());
                }
                if let Some(c) = code {
                    parts.push(format!("код выхода {}", exit_text(c)));
                }
                if missing {
                    parts.push("ПРОГРАММА ОТСУТСТВУЕТ".into());
                }

                let lvl = if missing || code.is_some() && pid.is_none() {
                    Level::Warn
                } else {
                    Level::Ok
                };
                g.row_lvl(j.label.clone(), parts.join(", "), lvl);

                if missing {
                    orphans.push(format!(
                        "{} -> {}",
                        j.file.display(),
                        j.program.clone().unwrap_or_default()
                    ));
                } else if let (Some(c), None) = (code, pid) {
                    failing.push(format!("{} (код {})", j.label, exit_text(c)));
                }
            }
        }

        if !orphans.is_empty() {
            s.find(
                Level::Warn,
                format!("Осиротевших элементов автозапуска: {}", orphans.len()),
                format!(
                    "Программа удалена, а задание launchd осталось - оно спамит ошибками в системный журнал. Удалите plist: {}",
                    orphans.join("; ")
                ),
            );
        }
        if !failing.is_empty() {
            s.find(
                Level::Warn,
                format!("Службы завершаются с ошибкой: {}", failing.len()),
                failing.join(", "),
            );
        }
    }
}
