use crate::model::{Level, Report};
use crate::util;
use std::path::{Path, PathBuf};

pub const WARNING: &str = "Это может не исправить проблему на 100%. Iris предлагает самый вероятный способ. Если не помогло, нужен осмотр мастером.";

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Open {
        label: String,
        target: String,
    },

    Run {
        label: String,
        what: String,
        cmd: Vec<String>,
    },

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    DisableAgent(PathBuf),

    Copy {
        label: String,
        cmd: String,
    },
}

impl Act {
    pub fn label(&self) -> String {
        match self {
            Act::Open { label, .. } | Act::Run { label, .. } | Act::Copy { label, .. } => {
                label.clone()
            }
            Act::DisableAgent(p) => format!("Отключить {}", name(p)),
        }
    }

    pub fn confirm(&self) -> Option<String> {
        match self {
            Act::Run { what, .. } => Some(what.clone()),
            Act::DisableAgent(p) => Some(format!(
                "Файл {} будет перенесён в папку «{}». Вернуть его можно на этой же странице.",
                name(p),
                parked_dir().display()
            )),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Fix {
    pub section: &'static str,
    pub problem: String,
    pub level: Level,
    pub steps: Vec<String>,
    pub acts: Vec<Act>,
}

impl Fix {
    pub fn key(&self) -> String {
        let t: String = self
            .problem
            .chars()
            .filter(|c| !c.is_ascii_digit())
            .collect();
        format!("{}:{t}", self.section)
    }
}

fn name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn open(label: &str, mac: &str, win: &str) -> Vec<Act> {
    let target = if cfg!(target_os = "macos") {
        mac
    } else if cfg!(windows) {
        win
    } else {
        ""
    };
    if target.is_empty() {
        return vec![];
    }
    vec![Act::Open {
        label: label.into(),
        target: target.into(),
    }]
}

fn admin(label: &str, cmd: &str) -> Act {
    Act::Copy {
        label: label.into(),
        cmd: cmd.into(),
    }
}

const MAC_PANE: &str = "x-apple.systempreferences:com.apple.";

fn pane(label: &str, mac: &str, win: &str) -> Vec<Act> {
    open(label, &format!("{MAC_PANE}{mac}"), win)
}

fn rule(sec: &str, title: &str, detail: &str) -> Option<(Vec<&'static str>, Vec<Act>)> {
    let l = title.to_lowercase();
    if [
        "функциональная проверка",
        "нет событий",
        "ограничены",
        "недоступен",
        "не реализован",
        "не получены",
    ]
    .iter()
    .any(|w| l.contains(w))
    {
        return None;
    }
    let has = |w: &str| l.contains(w);
    let backup = || {
        pane(
            "Открыть резервное копирование",
            "Time-Machine-Settings.extension",
            "ms-settings:backup",
        )
    };
    let update = || {
        pane(
            "Открыть обновления",
            "Software-Update-Settings.extension",
            "ms-settings:windowsupdate",
        )
    };
    let monitor = || {
        open(
            "Открыть диспетчер процессов",
            "app:Activity Monitor",
            "taskmgr.exe",
        )
    };
    let battery = || {
        pane(
            "Открыть настройки батареи",
            "Battery-Settings.extension",
            "ms-settings:powersleep",
        )
    };
    let devices = || open("Открыть диспетчер устройств", "", "devmgmt.msc");

    Some(match sec {
        "startup" if has("осиротевш") => (
            vec![
                "Программы уже удалены, а их автозапуск остался. Его можно отключить без вреда для системы.",
            ],
            orphan_acts(),
        ),
        "startup" if has("службы завершаются") => (
            vec![
                "Обновите или переустановите программу, которой принадлежит служба.",
                "Если программа не нужна, удалите её полностью.",
            ],
            restart_acts(detail),
        ),
        "startup" if has("расширения ждут") => (
            vec![
                "Откройте настройки и разрешите расширение или удалите программу, которой оно принадлежит.",
            ],
            pane("Открыть расширения", "LoginItems-Settings.extension", ""),
        ),
        "startup" if has("сторонних kext") => (
            vec![
                "Обновите программы, которые установили эти драйверы.",
                "Неиспользуемые программы удалите их собственным деинсталлятором.",
            ],
            update(),
        ),
        "startup" if has("устройств") && has("ошибк") => (
            vec![
                "Переустановите драйвер устройства с сайта производителя компьютера.",
                "Если устройство не определяется совсем, проверьте его шлейф и разъём.",
            ],
            [devices(), update()].concat(),
        ),
        "network" if has("dns") => (
            vec![
                "Сбросьте кэш имён.",
                "Отключите на время VPN и фильтры трафика.",
                "Если не помогло, укажите в настройках сети DNS 1.1.1.1 или 8.8.8.8.",
            ],
            flush_dns(),
        ),
        "network" if has("слабый wi-fi") => (
            vec![
                "Проверьте сеть рядом с роутером и на другом устройстве.",
                "Если рядом с роутером сигнал тоже слабый, проверьте антенны и их кабели.",
            ],
            pane(
                "Открыть Wi-Fi",
                "wifi-settings-extension",
                "ms-settings:network-wifi",
            ),
        ),
        "network" if has("потери") || has("ошибки на сетевых") => (
            vec![
                "Перезагрузите роутер.",
                "Для кабеля: замените его и проверьте разъём.",
                "Для Wi-Fi: перейдите на 5 ГГц или смените канал.",
            ],
            pane(
                "Открыть настройки сети",
                "Network-Settings.extension",
                "ms-settings:network-status",
            ),
        ),
        "storage" if has("мало места") => (
            vec![
                "Освободите хотя бы 10% диска: большие загрузки, старые видео, ненужные программы.",
                "Очистите корзину, проверив её содержимое.",
            ],
            pane(
                "Открыть хранилище",
                "settings.Storage",
                "ms-settings:storagesense",
            ),
        ),
        "storage" if has("некорректные выключения") => (
            vec![
                "Выключайте через меню, не удерживая кнопку питания.",
                "Если компьютер зависает сам, сначала устраните зависания (раздел «Сбои»).",
            ],
            [backup(), update()].concat(),
        ),
        "storage"
            if has("ошибок носителя")
                || has("износ")
                || has("critical")
                || has("резервных блоков")
                || has("неисправ") =>
        {
            (
                vec![
                    "Сразу сделайте резервную копию.",
                    "Накопитель нужно менять, программно это не лечится.",
                ],
                backup(),
            )
        }
        "storage" if has("ошибки диска") => (
            vec![
                "Сделайте резервную копию.",
                "Проверьте кабель и разъём накопителя, затем повторите проверку.",
                "Если ошибки продолжаются, накопитель нужно менять.",
            ],
            backup(),
        ),
        "storage" if has("интенсивная запись") => (
            vec![
                "Посмотрите, какая программа много пишет на диск.",
                "При нехватке памяти закройте лишние программы: система пишет своп.",
            ],
            monitor(),
        ),
        "system" if has("память") || has("памяти") || has("своп") => (
            vec![
                "Закройте программы, которые занимают больше всего памяти.",
                "Перезагрузите компьютер, чтобы освободить своп.",
                "Если повторяется постоянно, нужно больше ОЗУ (если её можно добавить).",
            ],
            monitor(),
        ),
        "system" if has("процессор переполнена") || has("зомби") => (
            vec!["Найдите программу с самой высокой нагрузкой и перезапустите её."],
            monitor(),
        ),
        "crashes" if has("паник") || has("экран") => (
            vec![
                "Обновите систему и драйверы.",
                "Отключите всё внешнее и проверьте, повторится ли сбой.",
                "Прогоните тест оперативной памяти и процессора в Iris.",
            ],
            [update(), system_files()].concat(),
        ),
        "crashes" if has("выключение") && (has("зависл") || has("зависал")) =>
        {
            let mut a = vec![];
            if let Some((_, cmd)) = detail.split_once("Расшифровать: ") {
                a.push(admin("Расшифровать, кто мешал", cmd));
            }
            a.extend(update());
            (
                vec![
                    "Перед выключением закройте VPN и тяжёлые программы.",
                    "Обновите программу, которая падала перед зависанием, если она указана в отчёте.",
                ],
                a,
            )
        }
        "crashes" if has("перед зависанием") => (
            vec![
                "Обновите или переустановите названную программу.",
                "Если это VPN, отключайте его перед выключением.",
            ],
            vec![],
        ),
        "crashes" if has("нехватки памяти") => (
            vec!["Закройте лишние программы и вкладки браузера."],
            monitor(),
        ),
        "crashes" if has("падал") || has("зависал") => (
            vec![
                "Обновите программу до последней версии.",
                "Не помогло: удалите и установите заново.",
                "Падают разные программы: проверьте оперативную память в Iris.",
            ],
            system_files(),
        ),
        "crashes" if has("превышали лимиты") => (
            vec!["Перезапустите названные программы или обновите их."],
            monitor(),
        ),
        "crashes" if has("аппаратных ошибок") || has("видеодрайвер") => {
            (
                vec![
                    "Переустановите драйвер видеокарты с сайта производителя.",
                    "Проверьте температуру и питание, уберите разгон.",
                    "Прогоните тесты видеопамяти и процессора в Iris.",
                ],
                [devices(), update()].concat(),
            )
        }
        "crashes" if has("аварийных выключений") => (
            vec![
                "Проверьте блок питания и батарею.",
                "Проверьте температуру под нагрузкой тестом процессора в Iris.",
            ],
            vec![],
        ),
        "power" if has("изношена") || has("отказ") || has("ресурс циклов") => {
            (
                vec![
                    "Батарею нужно заменить.",
                    "До замены включите режим экономии энергии.",
                ],
                battery(),
            )
        }
        "power" if has("сон системы") => (
            vec!["Закройте названные программы, когда они не нужны."],
            monitor(),
        ),
        "power" if has("°c") || has("давление") => (
            vec![
                "Закройте тяжёлые программы и освободите вентиляцию.",
                "Почистите систему охлаждения и замените термопасту, если перегрев постоянный.",
            ],
            monitor(),
        ),
        "sleep" => (
            vec![
                "Отключите пробуждение для доступа к сети.",
                "Отключите лишние Bluetooth-устройства.",
                "Обновите систему: часть таких задержек исправляют обновления.",
            ],
            [battery(), update()].concat(),
        ),
        "ports" if has("жидкость") => (
            vec![
                "Отключите зарядку и всё из разъёма.",
                "Просушите не меньше суток, без фена.",
                "После просушки проверьте контакты на коррозию.",
            ],
            vec![],
        ),
        "ports" => (
            vec![
                "Почистите разъём и попробуйте другой кабель и блок питания.",
                "Если не помогло, разъём нужно проверить тестером.",
            ],
            vec![],
        ),
        "test_ram" if has("ошибк") => (
            vec![
                "Переставьте модули памяти и протестируйте каждый отдельно.",
                "Уберите разгон памяти (XMP/EXPO).",
                "Распаянную память можно заменить только пайкой.",
            ],
            vec![],
        ),
        "test_vram" if has("ошибк") => (
            vec![
                "Уберите разгон видеокарты и проверьте температуру памяти.",
                "Если ошибки остались, неисправна микросхема видеопамяти.",
            ],
            vec![],
        ),
        "test_cpu" => (
            vec![
                "Уберите разгон и андервольт.",
                "Проверьте охлаждение и питание процессора.",
            ],
            vec![],
        ),
        _ => return None,
    })
}

pub fn suggest(r: &Report) -> Vec<Fix> {
    let mut v: Vec<Fix> = vec![];
    for s in &r.sections {
        if matches!(s.id, "verdict" | "complaint") {
            continue;
        }
        for f in s.findings.iter().filter(|f| f.level > Level::Ok) {
            let Some((steps, acts)) = rule(s.id, &f.title, &f.detail) else {
                continue;
            };
            let steps: Vec<String> = steps.into_iter().map(str::to_string).collect();

            if let Some(x) = v
                .iter_mut()
                .find(|x| x.section == s.id && x.steps == steps && x.acts == acts)
            {
                x.problem = format!("{}; {}", x.problem, f.title);
                x.level = x.level.max(f.level);
                continue;
            }
            v.push(Fix {
                section: s.id,
                problem: f.title.clone(),
                level: f.level,
                steps,
                acts,
            });
        }
    }
    v.sort_by_key(|f| std::cmp::Reverse(f.level));
    v
}

pub fn unsolved(r: &Report) -> Vec<String> {
    r.sections
        .iter()
        .filter(|s| !matches!(s.id, "verdict" | "complaint"))
        .flat_map(|s| s.findings.iter().map(move |f| (s.id, f)))
        .filter(|(id, f)| f.level >= Level::Warn && rule(id, &f.title, &f.detail).is_none())
        .map(|(_, f)| f.title.clone())
        .collect()
}

fn flush_dns() -> Vec<Act> {
    let cmd: &[&str] = if cfg!(target_os = "macos") {
        &["dscacheutil", "-flushcache"]
    } else if cfg!(windows) {
        &["ipconfig", "/flushdns"]
    } else {
        return vec![];
    };
    vec![Act::Run {
        label: "Сбросить кэш DNS".into(),
        what:
            "Система забудет сохранённые адреса сайтов и запросит их заново. Данные не пострадают."
                .into(),
        cmd: cmd.iter().map(|s| s.to_string()).collect(),
    }]
}

fn system_files() -> Vec<Act> {
    if !cfg!(windows) {
        return vec![];
    }
    vec![
        admin("Проверить системные файлы", "sfc /scannow"),
        admin(
            "Восстановить образ системы",
            "DISM /Online /Cleanup-Image /RestoreHealth",
        ),
    ]
}

#[cfg(not(target_os = "macos"))]
fn orphan_acts() -> Vec<Act> {
    open("Открыть автозагрузку", "", "ms-settings:startupapps")
}

#[cfg(target_os = "macos")]
fn orphan_acts() -> Vec<Act> {
    crate::sections::startup::orphans()
        .into_iter()
        .map(|p| {
            if user_agent(&p) {
                Act::DisableAgent(p)
            } else {
                admin(
                    &format!("Отключить {}", name(&p)),
                    &format!("sudo mv \"{0}\" \"{0}.off\"", p.display()),
                )
            }
        })
        .collect()
}

#[cfg(not(target_os = "macos"))]
fn restart_acts(_: &str) -> Vec<Act> {
    open("Открыть службы", "", "services.msc")
}

#[cfg(target_os = "macos")]
fn restart_acts(detail: &str) -> Vec<Act> {
    let uid = unsafe { libc::getuid() };
    detail
        .split(" (код")
        .filter_map(|p| p.rsplit([' ', ',']).next())
        .filter(|l| l.contains('.') && agents_dir().join(format!("{l}.plist")).exists())
        .map(|l| Act::Run {
            label: format!("Перезапустить {l}"),
            what: format!("Служба {l} будет остановлена и запущена заново."),
            cmd: ["launchctl", "kickstart", "-k", &format!("gui/{uid}/{l}")]
                .map(str::to_string)
                .to_vec(),
        })
        .collect()
}

fn agents_dir() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Library/LaunchAgents")
}

fn user_agent(p: &Path) -> bool {
    p.parent() == Some(agents_dir().as_path())
}

pub fn parked_dir() -> PathBuf {
    crate::fulltest::default_dir().join("Отключено")
}

pub fn parked() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(parked_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "plist"))
        .collect();
    v.sort();
    v
}

fn move_file(from: &Path, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let to = dir.join(from.file_name().ok_or("у пути нет имени файла")?);
    if to.exists() {
        return Err(format!("{} уже существует", to.display()));
    }
    std::fs::rename(from, &to).map_err(|e| e.to_string())?;
    Ok(to)
}

pub fn restore(p: &Path) -> Result<String, String> {
    let to = move_file(p, &agents_dir())?;
    let msg = format!(
        "Возвращён {}. Заработает после следующего входа в систему.",
        to.display()
    );
    journal(&msg);
    Ok(msg)
}

fn journal(line: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(crate::fulltest::default_dir().join("исправления.log"))
    {
        let _ = writeln!(f, "{}  {line}", util::now());
    }
}

pub fn perform(a: &Act) -> Result<String, String> {
    let r = match a {
        Act::Open { target, .. } => return open_target(target).map(|_| String::new()),
        Act::Copy { .. } => return Ok(String::new()),
        Act::Run { cmd, label, .. } => {
            let (bin, args) = cmd.split_first().ok_or("пустая команда")?;
            let o = util::cmd(bin)
                .args(args)
                .output()
                .map_err(|e| e.to_string())?;
            if o.status.success() {
                Ok(format!("Выполнено: {label}"))
            } else {
                Err(format!(
                    "{label}: {}",
                    String::from_utf8_lossy(&o.stderr).trim()
                ))
            }
        }
        Act::DisableAgent(p) => {
            if !user_agent(p) {
                return Err("Файл вне личной папки автозапуска, Iris его не трогает".into());
            }
            #[cfg(target_os = "macos")]
            {
                let uid = unsafe { libc::getuid() };
                let _ = util::cmd("launchctl")
                    .args(["bootout", &format!("gui/{uid}")])
                    .arg(p)
                    .output();
            }
            move_file(p, &parked_dir())
                .map(|to| format!("Отключён {}, файл лежит в {}", name(p), to.display()))
        }
    };
    match &r {
        Ok(m) => journal(m),
        Err(e) => journal(&format!("ОШИБКА {e}")),
    }
    r
}

fn open_target(t: &str) -> Result<(), String> {
    let mut c = if cfg!(target_os = "macos") {
        let mut c = util::cmd("open");
        match t.strip_prefix("app:") {
            Some(app) => c.args(["-a", app]),
            None => c.arg(t),
        };
        c
    } else {
        let mut c = util::cmd("cmd");
        c.args(["/C", "start", "", t]);
        c
    };
    c.spawn().map(|_| ()).map_err(|e| e.to_string())
}

pub fn render(r: &Report) -> String {
    let mut o = format!("ВНИМАНИЕ. {WARNING}\n");
    let list = suggest(r);
    if list.is_empty() {
        o.push_str("\nИсправлять нечего: проблем с готовым решением не найдено.\n");
    }
    for (i, f) in list.iter().enumerate() {
        o.push_str(&format!("\n{}. {}\n", i + 1, f.problem));
        for s in &f.steps {
            o.push_str(&format!("   - {s}\n"));
        }
        for a in &f.acts {
            match a {
                Act::Copy { label, cmd } => o.push_str(&format!("   [{label}] {cmd}\n")),
                Act::Open { .. } => {}
                a => o.push_str(&format!("   [{}] доступно в окне Iris\n", a.label())),
            }
        }
    }
    let left = unsolved(r);
    if !left.is_empty() {
        o.push_str(&format!("\nГотового решения нет: {}\n", left.join("; ")));
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Section;

    fn rep(list: &[(&'static str, Level, &str)]) -> Report {
        let sections = list
            .iter()
            .map(|(id, l, t)| {
                let mut s = Section::new(id, "x");
                s.find(*l, *t, "");
                s
            })
            .collect();
        Report {
            iris_version: "t",
            generated_at: "t".into(),
            host: "h".into(),
            os: "o".into(),
            job: None,
            sections,
        }
    }

    #[test]
    fn suggests_by_severity_and_skips_ok() {
        let r = rep(&[
            ("storage", Level::Warn, "Мало места на /"),
            ("crashes", Level::Crit, "2 паники ядра за 30 дней"),
            ("test_ram", Level::Ok, "Оперативная память: ошибок нет"),
        ]);
        let v = suggest(&r);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].level, Level::Crit);
        assert!(v.iter().all(|f| !f.steps.is_empty()));
    }

    #[test]
    fn warning_is_always_shown() {
        for r in [
            rep(&[]),
            rep(&[("power", Level::Warn, "Батарея изношена: 70%")]),
        ] {
            assert!(render(&r).contains("может не исправить проблему на 100%"));
        }
    }

    #[test]
    fn unknown_problem_is_not_hidden() {
        let r = rep(&[("hardware", Level::Crit, "Что-то новое")]);
        assert!(suggest(&r).is_empty());
        assert_eq!(unsolved(&r), vec!["Что-то новое"]);
    }

    #[test]
    fn changes_need_confirmation_and_opening_does_not() {
        assert!(Act::DisableAgent("/x/a.plist".into()).confirm().is_some());
        assert!(
            Act::Run {
                label: "a".into(),
                what: "b".into(),
                cmd: vec![]
            }
            .confirm()
            .is_some()
        );
        assert!(
            Act::Open {
                label: "a".into(),
                target: "b".into()
            }
            .confirm()
            .is_none()
        );
    }

    #[test]
    fn refuses_files_outside_user_agents() {
        for p in ["/Library/LaunchDaemons/x.plist", "/etc/passwd"] {
            assert!(perform(&Act::DisableAgent(p.into())).is_err());
            assert!(!p.ends_with("passwd") || Path::new(p).exists() || cfg!(windows));
        }
    }

    #[test]
    fn move_is_reversible_and_never_overwrites() {
        let d = std::env::temp_dir().join(format!("iris-fix-{}", std::process::id()));
        let (a, b) = (d.join("a"), d.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        let f = a.join("x.plist");
        std::fs::write(&f, "1").unwrap();
        let moved = move_file(&f, &b).unwrap();
        assert!(!f.exists() && moved.exists());

        std::fs::write(&f, "2").unwrap();
        assert!(move_file(&moved, &a).is_err());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "2");
        std::fs::remove_file(&f).unwrap();
        move_file(&moved, &a).unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "1");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
