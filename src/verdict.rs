use crate::model::{Finding, Level, Report, Section};

struct Unit {
    name: &'static str,

    owns: fn(&str, &str) -> bool,

    needs: &'static [&'static str],
}

fn has(t: &str, words: &[&str]) -> bool {
    let l = t.to_lowercase();
    words.iter().any(|w| l.contains(w))
}

fn is_unsafe_shutdown(id: &str, t: &str) -> bool {
    id == "storage" && has(t, &["некорректные выключения"])
}

fn is_memory_capacity(id: &str, t: &str) -> bool {
    id != "test_ram" && is_memory(id, t)
}

fn is_memory(id: &str, t: &str) -> bool {
    id == "test_ram"
        || (id == "system" && has(t, &["памят", "своп"]))
        || (id == "crashes" && has(t, &["нехватки памяти"]))
}
fn is_cooling(id: &str, t: &str) -> bool {
    (id == "power" && has(t, &["°c", "давлен", "троттл"]) && !has(t, &["батаре"]))
        || (id == "test_cpu" && has(t, &["троттл"]))
}
fn is_power(id: &str, t: &str) -> bool {
    (id == "power" && !is_cooling(id, t))
        || (id == "sleep" && has(t, &["батаре"]))
        || (id == "system" && has(t, &["питани"]))
}

const UNITS: &[Unit] = &[
    Unit {
        name: "Накопитель",
        owns: |id, t| id == "storage" && !is_unsafe_shutdown(id, t),
        needs: &["storage"],
    },
    Unit {
        name: "Оперативная память",
        owns: is_memory,
        needs: &["system"],
    },
    Unit {
        name: "Процессор",
        owns: |id, t| id == "test_cpu" && !has(t, &["троттл"]),
        needs: &["test_cpu"],
    },
    Unit {
        name: "Графика и видеопамять",
        owns: |id, _| id == "test_vram",
        needs: &["test_vram"],
    },
    Unit {
        name: "Питание и батарея",
        owns: is_power,
        needs: &["power"],
    },
    Unit {
        name: "Охлаждение",
        owns: is_cooling,
        needs: &["power"],
    },
    Unit {
        name: "Порты USB-C",
        owns: |id, t| id == "ports" && !has(t, &["функциональная проверка"]),
        needs: &["ports"],
    },
    Unit {
        name: "Сеть и Wi-Fi",
        owns: |id, _| id == "network",
        needs: &["network"],
    },
    Unit {
        name: "Система и ПО",
        owns: |id, t| {
            matches!(id, "crashes" | "startup" | "hardware") && !is_memory(id, t)
                || (id == "system" && !is_memory(id, t) && !has(t, &["питани"]))
                || (id == "sleep" && !has(t, &["батаре"]))
                || is_unsafe_shutdown(id, t)
        },
        needs: &["crashes"],
    },
];

pub fn state_text(l: Level) -> &'static str {
    match l {
        Level::Ok => "исправно",
        Level::Info => "исправно, есть замечания",
        Level::Warn => "требует внимания",
        Level::Crit => "неисправность",
    }
}

pub fn verdict(r: &Report) -> Section {
    let mut s = Section::new("verdict", "Вердикт по узлам");

    let blind = |x: &Section| {
        x.findings.iter().any(|f| {
            has(
                &f.title,
                &[
                    "модуль пока не реализован",
                    "пока не реализован для этой ос",
                    "данные не получены",
                    "тест портов недоступен",
                    "данные о портах ограничены",
                ],
            )
        })
    };
    let present: Vec<&str> = r
        .sections
        .iter()
        .filter(|x| !blind(x))
        .map(|x| x.id)
        .collect();
    let mut worst = Level::Ok;
    let mut problems = vec![];
    let g = s.group("Состояние узлов");
    for u in UNITS {
        if !u.needs.iter().all(|n| present.contains(n)) {
            g.row(u.name, "не проверялось");
            continue;
        }
        let mine: Vec<(&str, &Finding)> = r
            .sections
            .iter()
            .flat_map(|sec| sec.findings.iter().map(move |f| (sec.id, f)))
            .filter(|(id, f)| (u.owns)(id, &f.title))
            .collect();

        let eff = |f: &&(&str, &Finding)| {
            if u.name == "Оперативная память" && is_memory_capacity(f.0, &f.1.title)
            {
                f.1.level.min(Level::Info)
            } else {
                f.1.level
            }
        };
        let lvl = mine.iter().map(|f| eff(&f)).max().unwrap_or(Level::Ok);
        let top = mine
            .iter()
            .filter(|f| eff(f) == lvl && lvl > Level::Ok)
            .map(|f| f.1.title.as_str())
            .next();
        let text = match top {
            Some(t) if u.name == "Оперативная память" && lvl == Level::Info => {
                format!(
                    "{} - {t} (не хватает объёма, модули исправны)",
                    state_text(lvl)
                )
            }
            Some(t) => format!("{} - {t}", state_text(lvl)),
            None => state_text(lvl).to_string(),
        };
        g.row_lvl(u.name, text, lvl);
        if lvl >= Level::Warn {
            problems.push((u.name, lvl, top.unwrap_or("").to_string()));
        }
        worst = worst.max(lvl);
    }
    let (title, detail) = match worst {
        Level::Crit => (
            "Обнаружены неисправности",
            problems
                .iter()
                .filter(|p| p.1 == Level::Crit)
                .map(|p| format!("{}: {}", p.0, p.2))
                .collect::<Vec<_>>()
                .join("; "),
        ),
        Level::Warn => (
            "Устройство работает, есть узлы, требующие внимания",
            problems
                .iter()
                .map(|p| format!("{}: {}", p.0, p.2))
                .collect::<Vec<_>>()
                .join("; "),
        ),
        _ => (
            "Неисправностей не обнаружено",
            "Все проверенные узлы в норме.".to_string(),
        ),
    };
    s.find(worst.max(Level::Ok), title, detail);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rep(sections: Vec<Section>) -> Report {
        Report {
            iris_version: "t",
            generated_at: "t".into(),
            host: "h".into(),
            os: "o".into(),
            job: None,
            sections,
        }
    }

    fn sec(id: &'static str, title: &'static str, f: &[(Level, &str)]) -> Section {
        let mut s = Section::new(id, title);
        for (l, t) in f {
            s.find(*l, *t, "");
        }
        s
    }

    fn unit(v: &Section, name: &str) -> (String, Option<Level>) {
        let r = v.groups[0].rows.iter().find(|r| r.key == name).unwrap();
        (r.value.clone(), r.level)
    }

    #[test]
    fn findings_go_to_the_right_units() {
        let r = rep(vec![
            sec(
                "system",
                "Система",
                &[(Level::Warn, "Давление памяти: повышенное (warn)")],
            ),
            sec(
                "storage",
                "Диски",
                &[(Level::Warn, "APPLE SSD: частые некорректные выключения")],
            ),
            sec(
                "power",
                "Тепло и питание",
                &[
                    (Level::Crit, "Кристалл SoC: 101 °C"),
                    (Level::Warn, "Батарея изношена: 75%"),
                ],
            ),
            sec(
                "crashes",
                "Сбои",
                &[(Level::Warn, "Выключение зависало 2 раза")],
            ),
            sec(
                "ports",
                "Порты",
                &[(Level::Info, "Это функциональная проверка, не измерение")],
            ),
        ]);
        let v = verdict(&r);

        assert_eq!(unit(&v, "Оперативная память").1, Some(Level::Info));

        assert_eq!(unit(&v, "Накопитель").1, Some(Level::Ok));
        assert_eq!(unit(&v, "Охлаждение").1, Some(Level::Crit));
        assert!(unit(&v, "Охлаждение").0.contains("101 °C"));
        assert_eq!(unit(&v, "Питание и батарея").1, Some(Level::Warn));
        assert!(unit(&v, "Питание и батарея").0.contains("Батарея"));
        assert_eq!(unit(&v, "Система и ПО").1, Some(Level::Warn));

        let r2 = rep(vec![
            sec("system", "Система", &[]),
            sec(
                "test_ram",
                "Тест ОЗУ",
                &[(Level::Crit, "Ошибки оперативной памяти: 3")],
            ),
        ]);
        assert_eq!(
            unit(&verdict(&r2), "Оперативная память").1,
            Some(Level::Crit)
        );

        assert_eq!(unit(&v, "Порты USB-C").1, Some(Level::Ok));
        assert_eq!(unit(&v, "Процессор").0, "не проверялось");
        assert_eq!(v.findings[0].title, "Обнаружены неисправности");
        assert!(v.findings[0].detail.contains("Охлаждение"));
    }

    #[test]
    fn unchecked_unit_is_never_healthy() {
        let r = rep(vec![
            sec("crashes", "Сбои", &[(Level::Info, "Данные не получены")]),
            sec(
                "ports",
                "Порты",
                &[(Level::Info, "Функциональный тест портов недоступен")],
            ),
        ]);
        let v = verdict(&r);
        for u in ["Система и ПО", "Порты USB-C"] {
            assert_eq!(unit(&v, u), ("не проверялось".into(), None));
        }
    }

    #[test]
    fn clean_device() {
        let r = rep(vec![
            sec("system", "Система", &[]),
            sec("storage", "Диски", &[]),
            sec("power", "Питание", &[]),
            sec("crashes", "Сбои", &[]),
        ]);
        let v = verdict(&r);
        assert_eq!(v.findings[0].level, Level::Ok);
        assert_eq!(unit(&v, "Накопитель").0, "исправно");
    }
}
