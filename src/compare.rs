use crate::model::{Level, Report, Section};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const TRACKED: &[&str] = &[
    "Износ (Percentage Used)",
    "Резервные блоки",
    "Записано",
    "Прочитано",
    "Часов работы",
    "Включений",
    "Некорректных выключений",
    "Ошибок носителя",
    "Здоровье (фактическая ёмкость)",
    "Циклы",
    "Номинальная ёмкость",
    "Постоянный отказ (PF)",
    "Давление памяти",
    "Своп",
    "Сторонних",
    "Перегрузок по току",
    "Жидкость",
    "Расход батареи во сне",
    "Тепловое давление",
    "Сигнал",
];

fn volatile(key: &str) -> bool {
    key.contains('[')
        || [
            "Загрузка",
            "Load average",
            "Аптайм",
            "Температура",
            "Ток / мощность",
            "Напряжение",
            "Заряд",
            "Доступно",
            "Используется",
            "Задержка",
        ]
        .iter()
        .any(|k| key.starts_with(k))
}

fn noisy(group: &str, key: &str) -> bool {
    group.starts_with("Температуры")
        || group == "Все датчики"
        || group == "Связь"
        || ["Сигнал", "Шум", "Сигнал/шум"]
            .iter()
            .any(|k| key.starts_with(k))
}

fn significant(
    group: &str,
    key: &str,
    vb: &str,
    va: &str,
    lb: Option<Level>,
    la: Option<Level>,
) -> bool {
    if vb == va {
        return false;
    }
    if noisy(group, key) {
        return lb != la;
    }
    if key.starts_with("Здоровье") {
        let head = |v: &str| v.split_whitespace().next().unwrap_or("").to_string();
        return head(vb) != head(va) || lb != la;
    }
    true
}

fn lvl(v: &Value) -> Option<Level> {
    match v.as_str()? {
        "ok" => Some(Level::Ok),
        "info" => Some(Level::Info),
        "warn" => Some(Level::Warn),
        "crit" => Some(Level::Crit),
        _ => None,
    }
}

fn norm(title: &str) -> String {
    title
        .chars()
        .filter(|c| !c.is_ascii_digit())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

struct Found {
    section: String,
    title: String,
    level: Level,
}

fn findings(r: &Value) -> BTreeMap<(String, String), Found> {
    let mut m = BTreeMap::new();
    for s in r["sections"].as_array().into_iter().flatten() {
        let sec = s["title"].as_str().unwrap_or("").to_string();
        for f in s["findings"].as_array().into_iter().flatten() {
            let level = lvl(&f["level"]).unwrap_or(Level::Info);
            let title = f["title"].as_str().unwrap_or("").to_string();
            if title.contains("функциональная проверка") {
                continue;
            }
            m.insert(
                (sec.clone(), norm(&title)),
                Found {
                    section: sec.clone(),
                    title,
                    level,
                },
            );
        }
    }
    m
}

fn rows(r: &Value) -> BTreeMap<(String, String, String), (String, Option<Level>)> {
    let mut m = BTreeMap::new();
    for s in r["sections"].as_array().into_iter().flatten() {
        let sec = s["title"].as_str().unwrap_or("").to_string();
        for g in s["groups"].as_array().into_iter().flatten() {
            let grp = g["title"].as_str().unwrap_or("").to_string();
            for row in g["rows"].as_array().into_iter().flatten() {
                let key = row["key"].as_str().unwrap_or("").to_string();
                let level = lvl(&row["level"]);
                if volatile(&key)
                    || (level.is_none() && !TRACKED.iter().any(|t| key.starts_with(t)))
                {
                    continue;
                }
                m.insert(
                    (sec.clone(), grp.clone(), key),
                    (row["value"].as_str().unwrap_or("").to_string(), level),
                );
            }
        }
    }
    m
}

pub fn compare(before: &Value, after: &Value) -> Report {
    let mut s = Section::new("compare", "Сравнение до/после");
    let when = |r: &Value| r["generated_at"].as_str().unwrap_or("?").to_string();
    let host = |r: &Value| r["host"].as_str().unwrap_or("").to_string();

    let g = s.group("Снимки");
    g.row("До", format!("{}, {}", when(before), host(before)));
    g.row("После", format!("{}, {}", when(after), host(after)));
    if host(before) != host(after) {
        s.find(
            Level::Warn,
            "Снимки сделаны на разных компьютерах",
            format!(
                "«{}» и «{}». Сравнение может быть бессмысленным.",
                host(before),
                host(after)
            ),
        );
    }

    let fb = findings(before);
    let fa = findings(after);
    let keys: BTreeSet<_> = fb.keys().chain(fa.keys()).cloned().collect();
    let mut fixed = vec![];
    let mut new = vec![];
    let mut worse = vec![];
    let mut better = vec![];
    let mut kept = vec![];
    for k in keys {
        match (fb.get(&k), fa.get(&k)) {
            (Some(b), None) if b.level >= Level::Warn => fixed.push(b),
            (None, Some(a)) if a.level >= Level::Warn => new.push(a),
            (Some(b), Some(a)) if a.level > b.level => worse.push((b, a)),
            (Some(b), Some(a)) if a.level < b.level => better.push((b, a)),
            (Some(_), Some(a)) if a.level >= Level::Warn => kept.push(a),
            _ => {}
        }
    }

    let g = s.group("Проблемы");
    g.row_lvl(
        "Исправлено",
        fixed.len(),
        if fixed.is_empty() {
            Level::Info
        } else {
            Level::Ok
        },
    );
    g.row_lvl(
        "Появилось новых",
        new.len(),
        if new.is_empty() {
            Level::Ok
        } else {
            Level::Warn
        },
    );
    g.row_lvl(
        "Стало хуже",
        worse.len(),
        if worse.is_empty() {
            Level::Ok
        } else {
            Level::Warn
        },
    );
    g.row("Стало лучше", better.len());
    g.row("Осталось как было", kept.len());

    if !fixed.is_empty() {
        let g = s.group("Исправлено");
        for f in &fixed {
            g.row_lvl(&f.section, &f.title, Level::Ok);
        }
        s.find(
            Level::Ok,
            format!("Исправлено проблем: {}", fixed.len()),
            fixed
                .iter()
                .map(|f| f.title.as_str())
                .collect::<Vec<_>>()
                .join("; "),
        );
    }
    if !new.is_empty() {
        let g = s.group("Появилось");
        for f in &new {
            g.row_lvl(&f.section, &f.title, f.level);
        }
        s.find(
            new.iter().map(|f| f.level).max().unwrap(),
            format!("Новых проблем: {}", new.len()),
            new.iter()
                .map(|f| f.title.as_str())
                .collect::<Vec<_>>()
                .join("; "),
        );
    }
    if !worse.is_empty() || !better.is_empty() {
        let g = s.group("Изменилась серьёзность");
        for (b, a) in &worse {
            g.row_lvl(
                &a.section,
                format!(
                    "{} - было «{}», стало «{}»",
                    a.title,
                    b.level.label(),
                    a.level.label()
                ),
                a.level,
            );
        }
        for (b, a) in &better {
            g.row_lvl(
                &a.section,
                format!(
                    "{} - было «{}», стало «{}»",
                    a.title,
                    b.level.label(),
                    a.level.label()
                ),
                Level::Ok,
            );
        }
    }
    if !kept.is_empty() {
        let g = s.group("Не изменилось");
        for f in &kept {
            g.row_lvl(&f.section, &f.title, f.level);
        }
    }

    let rb = rows(before);
    let ra = rows(after);
    let mut changes = vec![];
    for (k, (va, la)) in &ra {
        if let Some((vb, lb)) = rb.get(k)
            && significant(&k.1, &k.2, vb, va, *lb, *la)
        {
            let level = match (lb, la) {
                (Some(b), Some(a)) if a > b => Level::Warn,
                (Some(b), Some(a)) if a < b => Level::Ok,
                _ => Level::Info,
            };
            changes.push((k.clone(), vb.clone(), va.clone(), level));
        }
    }
    if !changes.is_empty() {
        let g = s.group("Изменения показателей");
        for ((sec, grp, key), vb, va, level) in &changes {
            g.row_lvl(
                format!("{sec}, {grp}, {key}"),
                format!("{vb}  ->  {va}"),
                *level,
            );
        }
    }
    if fixed.is_empty() && new.is_empty() && worse.is_empty() && changes.is_empty() {
        s.find(
            Level::Info,
            "Существенных изменений нет",
            "Между снимками не изменились ни проблемы, ни отслеживаемые показатели.",
        );
    }

    Report {
        iris_version: env!("CARGO_PKG_VERSION"),
        generated_at: crate::util::now(),
        host: host(after),
        os: after["os"].as_str().unwrap_or("").to_string(),
        job: None,
        sections: vec![s],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn snap(when: &str, findings: Value, rows: Value) -> Value {
        json!({"generated_at": when, "host": "mac", "os": "macOS",
            "sections": [{"id": "storage", "title": "Диски и SMART", "findings": findings,
                "groups": [{"title": "NVMe", "rows": rows}]}]})
    }

    #[test]
    fn detects_fixed_new_and_changed() {
        let before = snap(
            "2026-12-01 10:00",
            json!([{"level": "warn", "title": "Мало места на /", "detail": ""}, {"level": "warn", "title": "Выключение зависало 2 раза", "detail": ""}]),
            json!([{"key": "Износ (Percentage Used)", "value": "1%", "level": "ok"}, {"key": "Загрузка", "value": "57%"}, {"key": "Циклы", "value": "192 из 1000"}]),
        );
        let after = snap(
            "2026-12-01 18:00",
            json!([{"level": "warn", "title": "Выключение зависало 3 раза", "detail": ""}, {"level": "crit", "title": "Паника ядра", "detail": ""}]),
            json!([{"key": "Износ (Percentage Used)", "value": "2%", "level": "ok"}, {"key": "Загрузка", "value": "3%"}, {"key": "Циклы", "value": "193 из 1000"}]),
        );
        let r = compare(&before, &after);
        let s = &r.sections[0];
        let titles: Vec<&str> = s.findings.iter().map(|f| f.title.as_str()).collect();
        assert!(
            titles
                .iter()
                .any(|t| t.starts_with("Исправлено проблем: 1")),
            "{titles:?}"
        );
        assert!(
            titles.iter().any(|t| t.starts_with("Новых проблем: 1")),
            "{titles:?}"
        );

        let kept = s
            .groups
            .iter()
            .find(|g| g.title == "Не изменилось")
            .unwrap();
        assert!(kept.rows[0].value.contains("3 раза"));
        let ch = s
            .groups
            .iter()
            .find(|g| g.title == "Изменения показателей")
            .unwrap();
        assert!(ch.rows.iter().any(|r| r.value == "1%  ->  2%"));
        assert!(
            ch.rows
                .iter()
                .any(|r| r.value.contains("192") && r.value.contains("193"))
        );

        assert!(!ch.rows.iter().any(|r| r.key.contains("Загрузка")));
    }

    #[test]
    fn noise_is_ignored_unless_level_changes() {
        let mk = |sig: &str, l: &str, cap: &str| {
            json!({"generated_at": "t", "host": "mac", "os": "", "sections": [{"id": "n", "title": "Сеть и Wi-Fi", "findings": [],
                "groups": [{"title": "Wi-Fi", "rows": [{"key": "Сигнал", "value": sig, "level": l}]},
                           {"title": "Батарея", "rows": [{"key": "Здоровье (фактическая ёмкость)", "value": cap, "level": "ok"}]}]}]})
        };
        let r = compare(
            &mk("-47 dBm", "ok", "91.4%  (8700 из 9516)"),
            &mk("-46 dBm", "ok", "91.4%  (8702 из 9516)"),
        );
        assert!(
            r.sections[0]
                .groups
                .iter()
                .all(|g| g.title != "Изменения показателей")
        );
        let r = compare(
            &mk("-47 dBm", "ok", "91.4%  (8700 из 9516)"),
            &mk("-78 dBm", "warn", "90.1%  (8574 из 9516)"),
        );
        let ch = r.sections[0]
            .groups
            .iter()
            .find(|g| g.title == "Изменения показателей")
            .unwrap();
        assert_eq!(ch.rows.len(), 2);
    }

    #[test]
    fn identical_snapshots_report_no_changes() {
        let a = snap(
            "t",
            json!([{"level": "warn", "title": "X", "detail": ""}]),
            json!([{"key": "Циклы", "value": "1"}]),
        );
        let r = compare(&a, &a);
        assert!(
            r.sections[0]
                .findings
                .iter()
                .any(|f| f.title.contains("Существенных изменений нет"))
        );
    }
}
