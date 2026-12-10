use crate::model::Report;
use serde_json::Value;
use std::path::PathBuf;

const HIDDEN: &str = "скрыто";

pub fn desktop() -> PathBuf {
    #[cfg(windows)]
    if let Some(p) = crate::launch::desktop() {
        return p;
    }
    let p = PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Desktop");
    if p.is_dir() {
        p
    } else {
        crate::fulltest::default_dir()
    }
}

fn private_key(key: &str) -> bool {
    let k = key.to_lowercase();
    ["серийн", "uuid", "udid", "ecid", ": mac", ": адрес"]
        .iter()
        .any(|w| k.contains(w))
        || k == "компьютер"
}

fn mac_len(c: &[char]) -> Option<usize> {
    let sep = |x: char| x == ':' || x == '-';
    let ok = c.len() >= 17
        && (0..17).all(|i| {
            if i % 3 == 2 {
                sep(c[i])
            } else {
                c[i].is_ascii_hexdigit()
            }
        })
        && c.get(17).is_none_or(|x| !x.is_ascii_hexdigit() && !sep(*x));
    ok.then_some(17)
}

fn clean(s: &str, words: &[String]) -> String {
    let mut s = s.to_string();
    for w in words {
        s = s.replace(w.as_str(), HIDDEN);
    }
    let c: Vec<char> = s.chars().collect();
    let mut o = String::new();
    let mut i = 0;
    while i < c.len() {
        let here = |p: &str| {
            p.chars()
                .enumerate()
                .all(|(j, x)| c.get(i + j).is_some_and(|y| y.eq_ignore_ascii_case(&x)))
        };
        let start = i == 0 || !c[i - 1].is_ascii_alphanumeric();
        if start && let Some(n) = mac_len(&c[i..]) {
            o.push_str(HIDDEN);
            i += n;
        } else if here("S/N ") {
            o.push_str("S/N ");
            o.push_str(HIDDEN);
            i += 4;
            while i < c.len() && !matches!(c[i], ',' | ' ' | ';' | ')') {
                i += 1;
            }
        } else if here("\\Users\\") || here("/Users/") || here("/home/") {
            let n = if here("/home/") { 6 } else { 7 };
            o.extend(&c[i..i + n]);
            o.push_str(HIDDEN);
            i += n;
            while i < c.len() && !matches!(c[i], '\\' | '/' | '"') {
                i += 1;
            }
        } else {
            o.push(c[i]);
            i += 1;
        }
    }
    o
}

fn walk(v: &mut Value, words: &[String]) {
    match v {
        Value::String(s) => *s = clean(s, words),
        Value::Array(a) => a.iter_mut().for_each(|x| walk(x, words)),
        Value::Object(o) => {
            let hide = o
                .get("key")
                .and_then(Value::as_str)
                .is_some_and(private_key);
            for (k, x) in o.iter_mut() {
                if hide && k == "value" {
                    *x = HIDDEN.into();
                } else {
                    walk(x, words);
                }
            }
        }
        _ => {}
    }
}

pub fn anonymous(r: &Report, log: &str) -> Value {
    let mut words: Vec<String> = vec![r.host.clone()];
    if let Some(short) = r.host.split('.').next() {
        words.push(short.to_string());
    }
    for row in r
        .sections
        .iter()
        .flat_map(|s| &s.groups)
        .flat_map(|g| &g.rows)
    {
        if private_key(&row.key) {
            words.push(row.value.clone());
        }
    }
    words.retain(|w| w.chars().count() >= 5);

    words.sort_by_key(|w| std::cmp::Reverse(w.len()));
    let mut v = serde_json::to_value(r).unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        o.remove("job");
        o.insert("log".into(), log.into());
    }
    walk(&mut v, &words);
    v["host"] = HIDDEN.into();
    v
}

pub fn save(r: &Report) -> Result<PathBuf, String> {
    #[cfg(windows)]
    let log = crate::launch::log_tail();
    #[cfg(not(windows))]
    let log = String::new();
    let j = serde_json::to_string_pretty(&anonymous(r, &log)).map_err(|e| e.to_string())?;
    let p = desktop().join(format!(
        "iris-test-{}.json",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    ));
    std::fs::write(&p, j).map_err(|e| e.to_string())?;
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Job, Level, Section};

    #[test]
    fn private_data_is_removed() {
        let mut s = Section::new("hardware", "Паспорт железа");
        let g = s.group("Устройство");
        g.row("Серийный номер", "C02XYZ123");
        g.row("DIMM 0", "16 ГБ, Samsung, S/N DB330299");
        g.row("Realtek", "433 Mbps, 50-E4-78-EA-D6-4F, драйвер 2023.56");
        g.row(
            "Автозапуск",
            "\"C:\\Users\\Ivan Petrov\\AppData\\x.exe\" -q",
        );
        g.row("Чип", "Intel i5-7500");
        s.find(
            Level::Warn,
            "Проблема",
            "Файл IVAN-PC_log, диск C02XYZ123, /Users/ivan/x",
        );
        let r = Report {
            iris_version: "x",
            generated_at: String::new(),
            host: "IVAN-PC".into(),
            os: "Windows".into(),
            job: Some(Job {
                client: "Клиент Иванов".into(),
                ..Default::default()
            }),
            sections: vec![s],
        };
        let t = anonymous(&r, "путь C:\\Users\\ivan\\a, IVAN-PC").to_string();
        for bad in [
            "C02XYZ123",
            "DB330299",
            "50-E4",
            "Petrov",
            "ivan",
            "IVAN-PC",
            "Иванов",
        ] {
            assert!(!t.contains(bad), "осталось {bad}: {t}");
        }
        for good in ["Intel i5-7500", "драйвер 2023.56", "AppData", "Samsung"] {
            assert!(t.contains(good), "пропало {good}: {t}");
        }
    }
}
