use crate::i18n::{is_en, tr_plain};
use crate::model::{Level, Report};
use std::fmt::Write;

fn esc(s: &str) -> String {
    raw(&tr_plain(s))
}

fn raw(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn class(l: Level) -> &'static str {
    match l {
        Level::Ok => "ok",
        Level::Info => "info",
        Level::Warn => "warn",
        Level::Crit => "crit",
    }
}

fn icon(l: Level) -> &'static str {
    match l {
        Level::Ok => "✓",
        Level::Info => "i",
        Level::Warn => "!",
        Level::Crit => "✕",
    }
}

const CSS: &str = r#"
:root{--bg:#f6f6fb;--card:#fff;--fg:#1d1d2b;--muted:#6b6f88;--line:#e4e4ef;--accent:#6d5df0;
--ok:#1f9d55;--info:#2f7fd8;--warn:#b7791f;--crit:#d64545;--okb:#e7f6ee;--infob:#e8f1fc;--warnb:#fdf3e1;--critb:#fdeaea}
@media (prefers-color-scheme:dark){:root{--bg:#0d0f1e;--card:#161a33;--fg:#e8e8f4;--muted:#9a9fc0;--line:#262b4d;--accent:#9b8cff;
--ok:#5fd38d;--info:#6cb8ff;--warn:#ffc14d;--crit:#ff6b7a;--okb:#12301f;--infob:#132a44;--warnb:#3a2c10;--critb:#3d1619}}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--fg);font:14px/1.5 -apple-system,"Segoe UI",Roboto,Ubuntu,sans-serif}
main{max-width:980px;margin:0 auto;padding:24px 16px 48px}
header{display:flex;justify-content:space-between;align-items:flex-end;gap:16px;flex-wrap:wrap;border-bottom:2px solid var(--accent);padding-bottom:12px;margin-bottom:18px}
h1{margin:0;font-size:26px;color:var(--accent);letter-spacing:.5px}h1 small{color:var(--muted);font-size:14px;font-weight:400;margin-left:8px}
.meta{color:var(--muted);text-align:right;font-size:13px}
.counts{display:flex;gap:10px;flex-wrap:wrap;margin:6px 0 18px}
.count{flex:1;min-width:120px;background:var(--card);border:1px solid var(--line);border-radius:12px;padding:10px 14px}
.count b{display:block;font-size:24px}.count.crit b{color:var(--crit)}.count.warn b{color:var(--warn)}.count.info b{color:var(--info)}
h2{font-size:18px;margin:26px 0 10px;color:var(--accent)}h3{font-size:14px;margin:14px 0 6px;color:var(--muted);text-transform:uppercase;letter-spacing:.6px}
.finding{display:flex;gap:10px;background:var(--card);border:1px solid var(--line);border-left:4px solid var(--muted);border-radius:10px;padding:10px 12px;margin:6px 0;break-inside:avoid}
.finding .ic{flex:none;width:22px;height:22px;border-radius:50%;display:grid;place-items:center;font-weight:700;font-size:12px;color:#fff}
.finding.crit{border-left-color:var(--crit)}.finding.crit .ic{background:var(--crit)}
.finding.warn{border-left-color:var(--warn)}.finding.warn .ic{background:var(--warn)}
.finding.info{border-left-color:var(--info)}.finding.info .ic{background:var(--info)}
.finding.ok{border-left-color:var(--ok)}.finding.ok .ic{background:var(--ok)}
.finding .t{font-weight:600}.finding .d{color:var(--muted);margin-top:2px;overflow-wrap:anywhere}.finding .s{color:var(--muted);font-weight:400;font-size:12px}
section.sec{background:var(--card);border:1px solid var(--line);border-radius:14px;padding:6px 16px 14px;margin:14px 0}
table{width:100%;border-collapse:collapse;table-layout:fixed}td{padding:5px 8px;border-top:1px solid var(--line);vertical-align:top;overflow-wrap:anywhere}
td.k{width:38%;color:var(--muted)}tr.warn td.v{color:var(--warn);font-weight:600}tr.crit td.v{color:var(--crit);font-weight:600}
.dot{display:inline-block;width:8px;height:8px;border-radius:50%;margin-right:6px;background:transparent}
tr.ok .dot{background:var(--ok)}tr.warn .dot{background:var(--warn)}tr.crit .dot{background:var(--crit)}tr.info .dot{background:var(--info)}
.job{margin-top:0}.sign{display:flex;justify-content:space-between;gap:24px;flex-wrap:wrap;margin-top:36px;color:var(--muted)}
.empty{color:var(--ok);font-weight:600}footer{margin-top:28px;color:var(--muted);font-size:12px;border-top:1px solid var(--line);padding-top:10px}
@media (max-width:600px){td.k{width:45%}.meta{text-align:left}}
@media print{body{background:#fff;color:#000}main{max-width:none;padding:0}section.sec,.finding,.count{border-color:#ccc}h2{break-after:avoid}section.sec{break-inside:auto}}
"#;

pub fn render(r: &Report) -> String {
    let mut o = String::new();
    let model = r
        .sections
        .iter()
        .find(|s| s.id == "hardware")
        .and_then(|s| s.groups.first())
        .map(|g| {
            let get = |k: &str| g.rows.iter().find(|x| x.key == k).map(|x| x.value.clone());
            (
                get("Модель").or(get("Компьютер")).unwrap_or_default(),
                get("Серийный номер").unwrap_or_default(),
            )
        })
        .unwrap_or_default();
    let is_cmp = r.sections.iter().any(|s| s.id == "compare");
    let model = (
        if model.0.is_empty() {
            r.host.clone()
        } else {
            model.0
        },
        model.1,
    );
    let kind = esc(if is_cmp {
        "сравнение до/после"
    } else if r.job.is_some() {
        "акт диагностики"
    } else {
        "отчёт диагностики"
    });
    let _ = write!(
        o,
        r#"<!DOCTYPE html><html lang="{}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Iris, {}, {}</title><style>{CSS}</style></head><body><main>
<header><div><h1>Iris<small>{}</small></h1><div>{}{}</div></div>
<div class="meta">{}<br>{}<br>Iris {}</div></header>"#,
        if is_en() { "en" } else { "ru" },
        kind,
        esc(&model.0),
        kind,
        esc(&model.0),
        if model.1.is_empty() {
            String::new()
        } else {
            format!(", S/N {}", esc(&model.1))
        },
        esc(&r.generated_at),
        esc(&r.os),
        esc(r.iris_version)
    );

    if let Some(j) = &r.job {
        o.push_str(r#"<section class="sec job"><table>"#);
        for (k, v) in [
            ("Заказ №", &j.order),
            ("Клиент", &j.client),
            ("Заявленная неисправность", &j.complaint),
            ("Мастер", &j.technician),
        ] {
            if !v.is_empty() {
                let _ = write!(
                    o,
                    r#"<tr><td class="k">{}</td><td class="v">{}</td></tr>"#,
                    esc(k),
                    raw(v)
                );
            }
        }
        o.push_str("</table></section>");
    }

    let all = r.all_findings();
    let n = |l: Level| all.iter().filter(|(_, f)| f.level == l).count();
    let _ = write!(
        o,
        r#"<div class="counts"><div class="count crit"><b>{}</b>{}</div><div class="count warn"><b>{}</b>{}</div><div class="count info"><b>{}</b>{}</div>{}</div>"#,
        n(Level::Crit),
        esc("критичных"),
        n(Level::Warn),
        esc("предупреждений"),
        n(Level::Info),
        esc("заметок"),
        if is_cmp {
            String::new()
        } else {
            format!(
                r#"<div class="count"><b>{}</b>{}</div>"#,
                r.sections.len(),
                esc("разделов проверено")
            )
        }
    );

    let _ = write!(o, "<h2>{}</h2>", esc("Итоги"));
    if all.iter().all(|(_, f)| f.level == Level::Ok) {
        let _ = write!(o, r#"<p class="empty">{}</p>"#, esc("Проблем не найдено."));
    }
    for (sec, f) in all.iter().filter(|(_, f)| f.level >= Level::Warn) {
        let _ = write!(
            o,
            r#"<div class="finding {}"><span class="ic">{}</span><div><div class="t">{} <span class="s">{}</span></div><div class="d">{}</div></div></div>"#,
            class(f.level),
            icon(f.level),
            esc(&f.title),
            esc(sec),
            esc(&f.detail)
        );
    }

    for s in &r.sections {
        let _ = write!(o, r#"<h2>{}</h2>"#, esc(s.title));
        for f in &s.findings {
            let _ = write!(
                o,
                r#"<div class="finding {}"><span class="ic">{}</span><div><div class="t">{}</div><div class="d">{}</div></div></div>"#,
                class(f.level),
                icon(f.level),
                esc(&f.title),
                esc(&f.detail)
            );
        }
        if s.groups.is_empty() {
            continue;
        }
        o.push_str(r#"<section class="sec">"#);
        for g in &s.groups {
            let _ = write!(o, "<h3>{}</h3><table>", esc(&g.title));
            for row in &g.rows {
                let c = row.level.map(class).unwrap_or("");
                let _ = write!(
                    o,
                    r#"<tr class="{c}"><td class="k"><span class="dot"></span>{}</td><td class="v">{}</td></tr>"#,
                    esc(&row.key),
                    esc(&row.value)
                );
            }
            o.push_str("</table>");
        }
        for e in &s.errors {
            let _ = write!(o, r#"<p class="d">{} {}</p>"#, esc("Ошибка сбора:"), esc(e));
        }
        o.push_str("</section>");
    }
    if r.job.is_some() {
        let _ = write!(
            o,
            r#"<div class="sign"><div>{}</div><div>{}</div></div>"#,
            esc("Мастер: ____________________ / подпись"),
            esc("Клиент ознакомлен: ____________________ / подпись")
        );
    }
    let _ = write!(
        o,
        "<footer>{}</footer></main></body></html>",
        esc(&format!(
            "Сформировано Iris {}, {}. Функциональные проверки (порты, датчики) - не метрологические измерения.",
            r.iris_version, r.generated_at
        ))
    );
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Section;

    #[test]
    fn escapes_and_contains_findings() {
        let mut s = Section::new("system", "Система");
        s.find(Level::Crit, "Паника <ядра>", "детали & \"кавычки\"");
        s.group("Общее").row("Модель", "Mac<1>");
        let r = Report {
            iris_version: "0.3.0",
            generated_at: "2026-12-01".into(),
            host: "h".into(),
            os: "macOS".into(),
            job: None,
            sections: vec![s],
        };
        let h = render(&r);
        assert!(h.starts_with("<!DOCTYPE html>"));
        assert!(h.contains("Паника &lt;ядра&gt;"));
        assert!(h.contains("детали &amp; &quot;кавычки&quot;"));
        assert!(h.contains("Mac&lt;1&gt;"));
        assert!(!h.contains("<ядра>"));
        assert!(h.contains(r#"class="finding crit""#));
    }
}
