#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use crate::model::{Level, Section};
use chrono::{DateTime, FixedOffset};
use std::collections::BTreeMap;

const WINDOW_DAYS: i64 = 7;

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub at: DateTime<FixedOffset>,
    pub kind: String,
    pub msg: String,
}

pub fn parse_line(l: &str) -> Option<Event> {
    let (head, msg) = l.split_once('\t')?;
    if head.len() < 26 {
        return None;
    }
    let at = DateTime::parse_from_str(&head[..25], "%Y-%m-%d %H:%M:%S %z").ok()?;
    Some(Event {
        at,
        kind: head[25..].trim().to_string(),
        msg: msg.trim().to_string(),
    })
}

fn charge(msg: &str) -> Option<i64> {
    let i = msg.find("Charge:")?;
    msg[i + 7..]
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

pub fn wake_reason(msg: &str) -> String {
    let r = msg.split(" due to ").nth(1).unwrap_or(msg);
    let r = r.split(" Using ").next().unwrap_or(r).trim();
    let r: Vec<String> = r
        .split_whitespace()
        .map(|w| {
            w.split('(')
                .next()
                .unwrap_or(w)
                .trim_end_matches('/')
                .to_string()
        })
        .filter(|w| !w.is_empty() && w != ":")
        .collect();
    let mut r = r;
    r.dedup();
    let s = r.join(" ");

    let hint = if s.contains("lid") {
        " - открыли крышку"
    } else if s.contains("HID") || s.contains("multi-touch") || s.contains("keyboard") {
        " - клавиатура/трекпад"
    } else if s.contains("wifibt") || s.contains("bluetooth") || s.contains("wlan") {
        " - Wi-Fi/Bluetooth"
    } else if s.contains("rtc") || s.contains("RTC") {
        " - таймер (запланированное пробуждение)"
    } else if s.contains("usb") || s.contains("USB") {
        " - USB-устройство"
    } else if s.to_lowercase().contains("power") {
        " - питание"
    } else {
        ""
    };
    format!("{s}{hint}")
}

pub fn analyze(text: &str, now: DateTime<FixedOffset>) -> Section {
    let mut s = Section::new("sleep", "Сон и пробуждения");
    let since = now - chrono::Duration::days(WINDOW_DAYS);
    let events: Vec<Event> = text
        .lines()
        .filter_map(parse_line)
        .filter(|e| e.at >= since)
        .collect();
    if events.is_empty() {
        s.find(
            Level::Info,
            "В журнале питания нет событий за неделю",
            "Журнал пуст или недоступен.",
        );
        return s;
    }

    let mut sleeps = 0;
    let mut wakes = 0;
    let mut dark = 0;
    let mut failures = vec![];
    let mut reasons: BTreeMap<String, (u32, u32)> = BTreeMap::new();
    let mut slow: BTreeMap<String, u64> = BTreeMap::new();
    let mut requesters: BTreeMap<String, u32> = BTreeMap::new();

    let mut session: Option<(DateTime<FixedOffset>, i64, bool)> = None;
    let mut sleep_secs = 0f64;
    let mut sleep_drop = 0f64;

    for e in &events {
        let kind = e.kind.as_str();
        if kind.contains("Failure") {
            failures.push(format!(
                "{}, {}: {}",
                e.at.format("%d.%m %H:%M"),
                kind,
                e.msg.chars().take(160).collect::<String>()
            ));
        }
        match kind {
            "Sleep" => {
                sleeps += 1;
                let on_batt = !e.msg.contains("Using AC");
                match &mut session {
                    Some((_, _, batt)) => *batt &= on_batt,
                    None => session = charge(&e.msg).map(|c| (e.at, c, on_batt)),
                }
            }
            "Wake" | "DarkWake" => {
                if kind == "Wake" {
                    wakes += 1
                } else {
                    dark += 1
                }
                let r = reasons.entry(wake_reason(&e.msg)).or_default();
                if kind == "Wake" {
                    r.0 += 1
                } else {
                    r.1 += 1
                }
                if kind == "DarkWake" {
                    if let Some((_, _, batt)) = &mut session {
                        *batt &= !e.msg.contains("Using AC");
                    }
                } else if let (Some((t0, c0, true)), Some(c1)) = (session.take(), charge(&e.msg)) {
                    let dt = (e.at - t0).num_seconds() as f64;
                    if dt > 600.0 && c0 >= c1 {
                        sleep_secs += dt;
                        sleep_drop += (c0 - c1) as f64;
                    }
                } else {
                    session = None;
                }
            }
            "Wake Requests" => {
                for part in e.msg.split("process=").skip(1) {
                    let p = part.split_whitespace().next().unwrap_or("?").to_string();
                    *requesters.entry(p).or_default() += 1;
                }
            }
            "Kernel Client Acks" => {
                for part in e.msg.split('[').skip(1) {
                    if let Some(name) = part
                        .split(" driver is slow")
                        .next()
                        .filter(|_| part.contains("driver is slow"))
                    {
                        let ms = part
                            .rsplit('(')
                            .next()
                            .and_then(|x| {
                                x.trim_end_matches([')', ']', ' '])
                                    .trim_end_matches("ms")
                                    .trim()
                                    .parse::<u64>()
                                    .ok()
                            })
                            .unwrap_or(0);
                        let v = slow.entry(name.trim().to_string()).or_default();
                        *v = (*v).max(ms);
                    }
                }
            }
            _ => {}
        }
    }

    let days = ((now - events[0].at).num_seconds() as f64 / 86400.0).max(1.0 / 24.0);
    let g = s.group(format!(
        "За последние {:.1} дн.",
        days.min(WINDOW_DAYS as f64)
    ));
    g.row("Засыпаний", sleeps);
    g.row("Полных пробуждений", wakes);
    g.row_lvl(
        "Тёмных пробуждений (DarkWake)",
        format!("{dark} (~{:.0} в сутки)", dark as f64 / days),
        if dark as f64 / days > 100.0 {
            Level::Warn
        } else {
            Level::Ok
        },
    );
    if sleep_secs > 3600.0 {
        let per_hour = sleep_drop / (sleep_secs / 3600.0);
        let lvl = if per_hour > 1.5 {
            Level::Warn
        } else {
            Level::Ok
        };
        g.row_lvl("Расход батареи во сне", format!("{per_hour:.2}% в час (-{sleep_drop:.0}% за {:.1} ч сна от батареи, от закрытия до открытия)", sleep_secs / 3600.0), lvl);
        if lvl == Level::Warn {
            let top = reasons
                .iter()
                .max_by_key(|(_, v)| v.1)
                .map(|(k, _)| k.clone())
                .unwrap_or_default();
            s.find(
                Level::Warn,
                format!("Батарея садится во сне: {per_hour:.1}% в час"),
                format!("Норма для спящего Mac - заметно меньше 1% в час. Чаще всего будит: {top}. Проверьте «Пробуждение для доступа к сети», Bluetooth-устройства и фоновые службы."),
            );
        }
    }
    if dark as f64 / days > 100.0 {
        s.find(
            Level::Warn,
            format!(
                "Очень частые тёмные пробуждения: ~{:.0} в сутки",
                dark as f64 / days
            ),
            "Mac постоянно просыпается в фоне - это расход батареи и нагрев в закрытом состоянии.",
        );
    }

    let mut rs: Vec<_> = reasons.into_iter().collect();
    rs.sort_by_key(|(_, v)| std::cmp::Reverse(v.0 + v.1));
    let g = s.group("Почему просыпался");
    for (r, (full, darkn)) in rs.iter().take(10) {
        g.row(r, format!("полных {full}, тёмных {darkn}"));
    }

    if !requesters.is_empty() {
        let mut rq: Vec<_> = requesters.into_iter().collect();
        rq.sort_by_key(|x| std::cmp::Reverse(x.1));
        let g = s.group("Кто заказывает пробуждения");
        for (p, n) in rq.iter().take(8) {
            g.row(p, crate::util::plural(*n as u64, "раз", "раза", "раз"));
        }
    }

    if !slow.is_empty() {
        let mut sl: Vec<_> = slow.into_iter().collect();
        sl.sort_by_key(|x| std::cmp::Reverse(x.1));
        let g = s.group("Драйверы, тормозящие пробуждение (макс. задержка)");
        for (d, ms) in &sl {
            g.row_lvl(
                d,
                format!("{ms} мс"),
                if *ms >= 1000 { Level::Warn } else { Level::Ok },
            );
        }
        if let Some((d, ms)) = sl.first().filter(|x| x.1 >= 1000) {
            s.find(Level::Warn, format!("Драйвер «{d}» задерживает пробуждение на {ms} мс"), "Долгое пробуждение или «чёрный экран» после открытия крышки часто связаны с таким драйвером или его устройством.");
        }
    }

    if !failures.is_empty() {
        let g = s.group("Сбои сна/пробуждения");
        for f in failures.iter().take(10) {
            g.row_lvl("сбой", f, Level::Warn);
        }
        s.find(
            Level::Warn,
            format!("Сбои сна или пробуждения: {}", failures.len()),
            failures[0].clone(),
        );
    }
    s
}

#[cfg(windows)]
pub fn collect() -> Section {
    crate::win::section(
        "sleep",
        "Сон и пробуждения",
        crate::win::SLEEP,
        crate::win::sleep,
    )
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn collect() -> Section {
    Section::unsupported("sleep", "Сон и пробуждения")
}

#[cfg(target_os = "macos")]
pub fn collect() -> Section {
    match std::process::Command::new("pmset")
        .args(["-g", "log"])
        .output()
    {
        Ok(o) => analyze(
            &String::from_utf8_lossy(&o.stdout),
            chrono::Local::now().fixed_offset(),
        ),
        Err(e) => {
            let mut s = Section::new("sleep", "Сон и пробуждения");
            s.error(format!("pmset: {e}"));
            s
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "2026-12-01 10:57:33 +0300 Sleep               \tEntering Sleep state due to 'Maintenance Sleep':TCPKeepAlive=active Using Batt (Charge:51%) 330 secs
2026-12-01 10:57:35 +0300 Wake Requests       \t[*process=dasd request=SleepService deltaSecs=956] [process=mDNSResponder request=Maintenance deltaSecs=6442]
2026-12-01 11:03:03 +0300 DarkWake            \tDarkWake from Deep Idle [CDNP] : due to smc.sysState.Wake(0x70070000) wifibt SMC.OutboxNotEmpty bluetooth-pcie/ Using BATT (Charge:51%) 45 secs
2026-12-01 11:03:03 +0300 Kernel Client Acks  \tDelays to Wake notifications: [RTBuddy(ANS2) driver is slow(msg: SetState to 2)(68 ms)] [AppleSunriseHALDevice driver is slow(msg: DidChangeState to 2)(1204 ms)]
2026-12-01 11:03:48 +0300 Sleep               \tEntering Sleep state due to 'Maintenance Sleep':TCPKeepAlive=active Using Batt (Charge:51%) 313 secs
2026-12-01 15:09:01 +0300 Wake                \tWake from Deep Idle [CDNVA] : due to smc.sysState.Wake(0x70070000) lid MTP.DOCK.CHANNELS.AP0.IRQ RTP.multi-touch/HID Activity Using BATT (Charge:41%)
";

    fn now() -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339("2026-12-01T16:00:00+03:00").unwrap()
    }

    #[test]
    fn parses_events_and_counts() {
        let s = analyze(LOG, now());
        let g = &s.groups[0];
        let get = |k: &str| g.rows.iter().find(|r| r.key == k).unwrap().value.clone();
        assert_eq!(get("Засыпаний"), "2");
        assert_eq!(get("Полных пробуждений"), "1");
        assert!(get("Тёмных пробуждений (DarkWake)").starts_with('1'));
    }

    #[test]
    fn computes_sleep_drain() {
        let s = analyze(LOG, now());
        assert!(
            s.findings
                .iter()
                .any(|f| f.title.contains("Батарея садится во сне")),
            "{:?}",
            s.findings
        );
    }

    #[test]
    fn finds_slow_driver_and_reasons() {
        let s = analyze(LOG, now());
        assert!(
            s.findings
                .iter()
                .any(|f| f.title.contains("AppleSunriseHALDevice") && f.title.contains("1204"))
        );
        let reasons = s
            .groups
            .iter()
            .find(|g| g.title == "Почему просыпался")
            .unwrap();
        assert!(
            reasons
                .rows
                .iter()
                .any(|r| r.key.contains("Wi-Fi/Bluetooth"))
        );
        assert!(
            reasons
                .rows
                .iter()
                .any(|r| r.key.contains("открыли крышку"))
        );
    }

    #[test]
    fn old_events_are_ignored() {
        let later = DateTime::parse_from_rfc3339("2026-12-20T16:00:00+03:00").unwrap();
        let s = analyze(LOG, later);
        assert!(s.findings[0].title.contains("нет событий"));
    }
}
