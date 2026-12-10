use crate::i18n::tr;
use crate::model::{Level, Report};
use std::fmt::Write;

fn mark(l: Level, color: bool) -> String {
    let (sym, code) = match l {
        Level::Ok => ("✓", "32"),
        Level::Info => ("•", "36"),
        Level::Warn => ("!", "33"),
        Level::Crit => ("✗", "31"),
    };
    if color {
        format!("\x1b[{code}m{sym}\x1b[0m")
    } else {
        sym.to_string()
    }
}

pub fn render(r: &Report, color: bool) -> String {
    let mut o = String::new();
    let b = |s: &str| {
        if color {
            format!("\x1b[1m{s}\x1b[0m")
        } else {
            s.to_string()
        }
    };
    let _ = writeln!(
        o,
        "{}",
        b(&format!(
            "Iris {} - {}, {}, {}",
            r.iris_version, r.host, r.os, r.generated_at
        ))
    );

    let all = r.all_findings();
    let _ = writeln!(o, "\n{}", b(&tr("== Сводка ==")));
    if all.is_empty() {
        let _ = writeln!(
            o,
            "  {} {}",
            mark(Level::Ok, color),
            tr("Проблем не найдено.")
        );
    }
    for (sec, f) in &all {
        let _ = writeln!(
            o,
            "  {} [{}] {}",
            mark(f.level, color),
            tr(sec),
            tr(&f.title)
        );
    }

    for s in &r.sections {
        let _ = writeln!(o, "\n{}", b(&format!("== {} ==", tr(s.title))));
        for f in &s.findings {
            let _ = writeln!(
                o,
                "  {} {}\n      {}",
                mark(f.level, color),
                b(&tr(&f.title)),
                tr(&f.detail)
            );
        }
        for e in &s.errors {
            let _ = writeln!(
                o,
                "  {} {}",
                mark(Level::Info, color),
                tr(&format!("ошибка сбора: {e}"))
            );
        }
        for g in &s.groups {
            let _ = writeln!(o, "\n  {}", b(&tr(&g.title)));
            let w = g
                .rows
                .iter()
                .map(|r| tr(&r.key).chars().count())
                .max()
                .unwrap_or(0)
                .min(48);
            for row in &g.rows {
                let (key, value) = (tr(&row.key), tr(&row.value));
                let m = row
                    .level
                    .map(|l| mark(l, color))
                    .unwrap_or_else(|| " ".into());
                let pad = w.saturating_sub(key.chars().count());
                let _ = writeln!(o, "   {m} {key}{}  {value}", " ".repeat(pad));
            }
        }
    }
    o
}
