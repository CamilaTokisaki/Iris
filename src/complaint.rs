use crate::model::{Level, Report, Section};

struct Topic {
    name: &'static str,
    words: &'static [&'static str],
}

const TOPICS: &[Topic] = &[
    Topic {
        name: "Батарея и автономность",
        words: &[
            "разряж",
            "батаре",
            "аккум",
            "садит",
            "держит заряд",
            "автоном",
            "battery",
            "drain",
            "dies fast",
        ],
    },
    Topic {
        name: "Зарядка и порты",
        words: &[
            "не заряж",
            "зарядк",
            "заряжает",
            "порт",
            "разъём",
            "разъем",
            "usb",
            "type-c",
            "кабел",
            "charg",
            "usb port",
            "cable",
        ],
    },
    Topic {
        name: "Зависания и перезагрузки",
        words: &[
            "завис",
            "выключ",
            "перезагруж",
            "паник",
            "сам выключ",
            "черный экран",
            "чёрный экран",
            "freez",
            "hangs",
            "hanging",
            "restart",
            "reboot",
            "shut",
            "panic",
            "black screen",
        ],
    },
    Topic {
        name: "Работа программ",
        words: &[
            "программ",
            "приложени",
            "нестабил",
            "глюч",
            "вылет",
            "краш",
            "ошибк",
            "закрыва",
            "apps",
            "application",
            "crash",
            "error",
            "unstable",
        ],
    },
    Topic {
        name: "Нагрев и шум",
        words: &[
            "гре",
            "горяч",
            "перегр",
            "шум",
            "вентил",
            "троттл",
            "жарк",
            "heat",
            "gets hot",
            "too hot",
            "fan ",
            "fans",
            "nois",
        ],
    },
    Topic {
        name: "Скорость работы",
        words: &[
            "торм",
            "медлен",
            "лаг",
            "фриз",
            "долго",
            "slow",
            "lags",
            "lagg",
        ],
    },
    Topic {
        name: "Сеть и Wi-Fi",
        words: &[
            "wi-fi",
            "wifi",
            "вай",
            "интернет",
            "сеть",
            "роутер",
            "bluetooth",
            "блютуз",
            "internet",
            "network",
            "router",
        ],
    },
    Topic {
        name: "Накопитель",
        words: &[
            "диск",
            "ssd",
            "накопит",
            "мест",
            "файл",
            "disk",
            "hard drive",
            "storage",
        ],
    },
];

fn row<'a>(r: &'a Report, sec: &str, key: &str) -> Option<&'a str> {
    r.sections
        .iter()
        .filter(|s| s.id == sec)
        .flat_map(|s| s.groups.iter())
        .flat_map(|g| g.rows.iter())
        .find(|x| x.key.starts_with(key))
        .map(|x| x.value.as_str())
}

fn group_rows<'a>(r: &'a Report, sec: &str, group: &str) -> Vec<(&'a str, &'a str)> {
    r.sections
        .iter()
        .filter(|s| s.id == sec)
        .flat_map(|s| s.groups.iter())
        .filter(|g| g.title.starts_with(group))
        .flat_map(|g| g.rows.iter().map(|x| (x.key.as_str(), x.value.as_str())))
        .collect()
}

fn num(s: &str) -> Option<f64> {
    let t: String = s
        .chars()
        .skip_while(|c| !(c.is_ascii_digit() || *c == '-'))
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
        .collect();
    t.parse().ok()
}

fn watts(s: &str) -> Option<f64> {
    let i = s.find("Вт")?;
    let head = s[..i].trim_end();
    let start = head.rfind([' ', '·']).map(|p| p + 1).unwrap_or(0);
    head[start..]
        .trim()
        .trim_start_matches('+')
        .parse::<f64>()
        .ok()
        .map(f64::abs)
}

fn findings_of<'a>(r: &'a Report, ids: &[&str]) -> Vec<(Level, &'a str)> {
    let mut v: Vec<_> = r
        .sections
        .iter()
        .filter(|s| ids.contains(&s.id))
        .flat_map(|s| s.findings.iter())
        .filter(|f| {
            f.level >= Level::Warn
                || (f.level == Level::Info && !f.title.contains("функциональная проверка"))
        })
        .map(|f| (f.level, f.title.as_str()))
        .collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    v
}

pub fn topics(complaint: &str) -> Vec<&'static str> {
    let c = complaint.to_lowercase();
    TOPICS
        .iter()
        .filter(|t| t.words.iter().any(|w| c.contains(w)))
        .map(|t| t.name)
        .collect()
}

pub fn answer(r: &Report, complaint: &str) -> Option<Section> {
    if complaint.trim().is_empty() {
        return None;
    }
    let mut s = Section::new("complaint", "Ответ на жалобу клиента");
    s.group("Жалоба").row("Со слов клиента", complaint.trim());
    let found = topics(complaint);
    if found.is_empty() {
        s.find(Level::Info, "Тема жалобы не распознана автоматически", "Смотрите вердикт по узлам и разделы отчёта; добавьте ключевые слова (батарея, зависает, греется, тормозит, Wi-Fi, не заряжается, диск).");
        return Some(s);
    }
    for t in found {
        match t {
            "Батарея и автономность" => battery(r, &mut s),
            "Зарядка и порты" => charging(r, &mut s),
            "Зависания и перезагрузки" => generic(
                r,
                &mut s,
                t,
                &[
                    "crashes", "startup", "system", "sleep", "test_ram", "test_cpu",
                ],
                "Зависаний и аварийных выключений не найдено.",
            ),
            "Нагрев и шум" => generic(
                r,
                &mut s,
                t,
                &["power", "test_cpu"],
                "Перегрева и троттлинга не обнаружено, в том числе под нагрузкой теста процессора.",
            ),
            "Работа программ" => programs(r, &mut s),
            "Скорость работы" => generic(
                r,
                &mut s,
                t,
                &["system", "storage", "test_cpu", "test_ram"],
                "Признаков, объясняющих медленную работу (нехватка памяти, диск, перегрев), не найдено.",
            ),
            "Сеть и Wi-Fi" => generic(
                r,
                &mut s,
                t,
                &["network"],
                "Сеть в норме: потерь нет, сигнал Wi-Fi достаточный.",
            ),
            "Накопитель" => generic(
                r,
                &mut s,
                t,
                &["storage", "test_ram"],
                "Накопитель исправен.",
            ),
            _ => {}
        }
    }
    Some(s)
}

fn programs(r: &Report, s: &mut Section) {
    let state = |id: &str| r.sections.iter().find(|x| x.id == id).map(|x| x.worst());
    let (ram, cpu) = (state("test_ram"), state("test_cpu"));
    let word = |l: Option<Level>| match l {
        None => "не проверялось",
        Some(Level::Ok | Level::Info) => "ошибок нет",
        Some(Level::Warn) => "тест не завершён",
        Some(Level::Crit) => "ОШИБКИ",
    };
    let crashes = findings_of(r, &["crashes"]);
    let fell: Vec<&str> = crashes
        .iter()
        .map(|x| x.1)
        .filter(|t| t.contains(" падал "))
        .collect();
    let jetsam = crashes.iter().any(|x| x.1.contains("нехватки памяти"));

    let g = s.group("Работа программ");
    g.row_lvl(
        "Тест оперативной памяти",
        word(ram),
        ram.unwrap_or(Level::Info),
    );
    g.row_lvl("Тест процессора", word(cpu), cpu.unwrap_or(Level::Info));
    g.row(
        "Падали программы (30 дней)",
        if fell.is_empty() {
            "не найдено".into()
        } else {
            fell.join(", ")
        },
    );
    if jetsam {
        g.row_lvl(
            "Нехватка памяти",
            "система сама закрывала программы",
            Level::Warn,
        );
    }

    if ram == Some(Level::Crit) || cpu == Some(Level::Crit) {
        let who = if ram == Some(Level::Crit) {
            "оперативная память"
        } else {
            "процессор"
        };
        s.find(Level::Crit, format!("Причина - {who}: тест нашёл ошибки"), "Сбои железа вызывают случайные вылеты любых программ. Переустановка системы не поможет.");
        return;
    }
    let hw = if ram.is_some_and(|l| l < Level::Warn) && cpu.is_some_and(|l| l < Level::Warn) {
        "Память и процессор тесты прошли. Если вылеты случайные и в разных программах, прогоните глубокий тест."
    } else {
        "Железо тестами не проверено - запустите полную диагностику."
    };
    let (lvl, title) = match (fell.is_empty(), jetsam) {
        (false, _) => (Level::Warn, "Падают конкретные программы"),
        (true, true) => (Level::Warn, "Программам не хватает памяти"),
        (true, false) => (Level::Ok, "Падений программ за 30 дней не найдено"),
    };
    let mut d = String::new();
    if !fell.is_empty() {
        d.push_str(&format!(
            "{}. Начните с их обновления или переустановки. ",
            fell.join(", ")
        ));
    }
    if jetsam {
        d.push_str("macOS закрывала программы из-за нехватки памяти. ");
    }
    d.push_str(hw);
    s.find(lvl, title, d);
}

fn generic(r: &Report, s: &mut Section, topic: &str, ids: &[&str], fine: &str) {
    let f = findings_of(r, ids);
    let g = s.group(topic);
    if f.is_empty() {
        g.row_lvl("Вывод", fine, Level::Ok);
        s.find(
            Level::Ok,
            format!("{topic}: подтверждения жалобы не найдено"),
            fine,
        );
        return;
    }
    for (l, t) in f.iter().take(6) {
        g.row_lvl("Найдено", *t, *l);
    }
    let worst = f[0].0;
    s.find(
        worst.max(Level::Info),
        format!("{topic}: {}", f[0].1),
        f.iter()
            .skip(1)
            .take(3)
            .map(|x| x.1)
            .collect::<Vec<_>>()
            .join("; "),
    );
}

fn battery(r: &Report, s: &mut Section) {
    let health = row(r, "power", "Здоровье").and_then(num);
    let cycles = row(r, "power", "Циклы");
    let nominal = row(r, "power", "Номинальная ёмкость").and_then(num);
    let draw = row(r, "power", "Ток / мощность")
        .filter(|v| v.contains("разряд"))
        .and_then(watts);
    let sleep = row(r, "sleep", "Расход батареи во сне").and_then(num);
    let pf = row(r, "power", "Постоянный отказ").is_some_and(|v| v != "нет");

    let mut blockers: Vec<&str> = group_rows(r, "power", "Кто не даёт уснуть")
        .into_iter()
        .map(|(k, _)| k.split(" [").next().unwrap_or(k))
        .filter(|k| *k != "powerd")
        .collect();
    blockers.dedup();

    let g = s.group("Батарея и автономность");
    if let Some(h) = health {
        g.row_lvl(
            "Износ батареи",
            format!(
                "ёмкость {h:.0}% от новой{}",
                cycles.map(|c| format!(", циклов {c}")).unwrap_or_default()
            ),
            if h < 80.0 { Level::Warn } else { Level::Ok },
        );
    }

    let wh = row(r, "power", "Полная ёмкость")
        .and_then(num)
        .or(nominal.map(|mah| mah / 1000.0 * 3.85));
    if let (Some(w), Some(wh)) = (draw, wh)
        && w > 0.5
    {
        g.row("Потребление в момент проверки", format!("{w:.1} Вт -> полного заряда хватит примерно на {:.1} ч (замер во время диагностики - в простое автономность выше)", wh / w));
    }
    if let Some(sl) = sleep {
        g.row_lvl(
            "Расход во сне (крышка закрыта)",
            format!("{sl:.2}% в час"),
            if sl > 1.5 { Level::Warn } else { Level::Ok },
        );
    }
    if !blockers.is_empty() {
        g.row_lvl("Не дают системе уснуть", blockers.join(", "), Level::Info);
    }

    let (lvl, title, detail) = if pf {
        (
            Level::Crit,
            "Батарея неисправна (постоянный отказ контроллера)".to_string(),
            "Требуется замена батареи.".to_string(),
        )
    } else if health.is_some_and(|h| h < 80.0) {
        (
            Level::Warn,
            format!("Причина - износ батареи: {:.0}% ёмкости", health.unwrap()),
            "Батарея держит заметно меньше, чем новая; замена рекомендуется ниже 80%.".to_string(),
        )
    } else if sleep.is_some_and(|x| x > 1.5) {
        (
            Level::Warn,
            format!("Причина - разряд во сне: {:.1}% в час", sleep.unwrap()),
            "Компьютер часто просыпается в фоне; см. раздел «Сон и пробуждения».".to_string(),
        )
    } else {
        let mut d = format!(
            "Батарея исправна{}.",
            health
                .map(|h| format!(" ({h:.0}% ёмкости)"))
                .unwrap_or_default()
        );
        if let (Some(w), Some(wh)) = (draw, wh)
            && w > 0.5
        {
            d.push_str(&format!(" Время работы определяется нагрузкой: при {w:.1} Вт - около {:.0} ч (замер шёл во время диагностики, в простое - дольше).", wh / w));
        }
        if !blockers.is_empty() {
            d.push_str(&format!(
                " Не дают уснуть: {}. Их лучше закрывать, когда не нужны.",
                blockers.join(", ")
            ));
        }
        (
            Level::Ok,
            "Батарея исправна, быстро садится под нагрузкой".to_string(),
            d,
        )
    };
    s.find(lvl, title, detail);
}

fn charging(r: &Report, s: &mut Section) {
    let g = s.group("Зарядка и порты");
    for (k, v) in group_rows(r, "ports", "Входящее питание") {
        g.row(k, v);
    }
    let f = findings_of(r, &["ports", "power"])
        .into_iter()
        .filter(|(_, t)| !t.contains("Сон системы"))
        .collect::<Vec<_>>();
    for (l, t) in f.iter().take(5) {
        g.row_lvl("Найдено", *t, *l);
    }
    let external =
        row(r, "power", "Состояние").map(|v| v.contains("от сети") || v.contains("заряжается"));
    match (f.first(), external) {
        (Some((l, t)), _) if *l >= Level::Warn => s.find(*l, format!("Зарядка и порты: {t}"), "Проверьте разъём и кабель; см. раздел «Порты USB-C»."),
        (_, Some(true)) => s.find(Level::Ok, "Зарядка работает: питание от адаптера принимается", "Проверьте другой кабель/блок, если проблема проявляется не всегда; для точных замеров - внешний тестер."),
        _ => s.find(Level::Info, "Во время проверки зарядка не была подключена", "Подключите адаптер и повторите проверку, чтобы оценить контракт PD и просадку по питанию."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rep(power: &[(&str, &str)], sleep: &str) -> Report {
        let mut p = Section::new("power", "Тепло и питание");
        {
            let g = p.group("Батарея");
            for (k, v) in power {
                g.row(*k, *v);
            }
        }
        p.group("Кто не даёт уснуть")
            .row("powerd [1]", "x")
            .row("Zoom [2]", "y");
        let mut sl = Section::new("sleep", "Сон и пробуждения");
        sl.group("За последние 7 дн.")
            .row("Расход батареи во сне", sleep);
        Report {
            iris_version: "t",
            generated_at: "t".into(),
            host: "h".into(),
            os: "o".into(),
            job: None,
            sections: vec![p, sl],
        }
    }

    #[test]
    fn recognizes_topics() {
        assert_eq!(topics("быстро разряжается"), vec!["Батарея и автономность"]);
        assert_eq!(
            topics("Не заряжается, болтается разъём"),
            vec!["Зарядка и порты"]
        );
        assert!(topics("зависает и греется").contains(&"Нагрев и шум"));
        assert!(topics("зависает и греется").contains(&"Зависания и перезагрузки"));
        assert!(topics("просто так").is_empty());
    }

    #[test]
    fn healthy_battery_blames_load_with_runtime() {
        let r = rep(
            &[
                (
                    "Здоровье (фактическая ёмкость)",
                    "93.5%  (8901 из 9516 мА·ч)",
                ),
                ("Номинальная ёмкость", "8871 мА·ч"),
                ("Циклы", "193 из 1000"),
                ("Ток / мощность", "-1.33 А, -5.5 Вт (разряд)"),
                ("Постоянный отказ (PF)", "нет"),
            ],
            "0.13% в час",
        );
        let s = answer(&r, "быстро разряжается").unwrap();
        let f = &s.findings[0];
        assert_eq!(f.level, Level::Ok);
        assert!(f.title.contains("под нагрузкой"));

        assert!(f.detail.contains("около 6 ч"), "{}", f.detail);
        assert!(f.detail.contains("Zoom") && !f.detail.contains("[2]"));
        assert!(!f.detail.contains("powerd"));
    }

    #[test]
    fn worn_battery_is_the_cause() {
        let r = rep(
            &[
                (
                    "Здоровье (фактическая ёмкость)",
                    "72.0%  (6800 из 9516 мА·ч)",
                ),
                ("Постоянный отказ (PF)", "нет"),
            ],
            "0.10% в час",
        );
        let s = answer(&r, "аккумулятор не держит").unwrap();
        assert_eq!(s.findings[0].level, Level::Warn);
        assert!(s.findings[0].title.contains("износ"));
    }

    #[test]
    fn program_complaints_name_the_culprits() {
        assert_eq!(
            topics("Нестабильная работа программ"),
            vec!["Работа программ"]
        );
        assert_eq!(topics("вылетают программы"), vec!["Работа программ"]);
        let mut cr = Section::new("crashes", "Сбои");
        cr.find(Level::Info, "AmneziaVPN падал 2 раза", "");
        cr.find(Level::Warn, "1 событие нехватки памяти", "");
        let mut ram = Section::new("test_ram", "ОЗУ");
        ram.find(Level::Ok, "ошибок нет", "");
        let mut r = rep(&[], "0.1% в час");
        r.sections.extend([cr, ram]);
        let s = answer(&r, "Нестабильная работа программ").unwrap();
        assert_eq!(s.findings[0].title, "Падают конкретные программы");
        assert!(s.findings[0].detail.contains("AmneziaVPN"));

        r.sections
            .last_mut()
            .unwrap()
            .find(Level::Crit, "Ошибки памяти: 3", "");
        assert!(
            answer(&r, "глючит").unwrap().findings[0]
                .title
                .contains("оперативная память")
        );
    }

    #[test]
    fn parses_watts() {
        assert_eq!(watts("-1.33 А, -5.5 Вт (разряд)"), Some(5.5));
        assert_eq!(watts("+2.10 А, +18.0 Вт (заряд)"), Some(18.0));
        assert_eq!(num("93.5%  (8901 из 9516)"), Some(93.5));
    }
}
