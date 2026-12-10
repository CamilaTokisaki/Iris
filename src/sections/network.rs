use crate::model::{Level, Section};
use crate::util;
#[cfg(not(windows))]
use std::process::Command;
use std::time::Instant;
use sysinfo::Networks;

const INTERNET_HOST: &str = "1.1.1.1";
const DNS_NAME: &str = "apple.com:443";

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Ping {
    pub sent: u32,
    pub received: u32,
    pub loss_pct: f64,
    pub avg_ms: Option<f64>,
    pub max_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
}

pub fn parse_ping(out: &str) -> Option<Ping> {
    let mut p = Ping::default();
    let stat = out.lines().find(|l| l.contains("packets transmitted"))?;
    let nums: Vec<f64> = stat
        .split([',', ' '])
        .filter_map(|w| w.trim_end_matches('%').parse::<f64>().ok())
        .collect();
    if nums.len() < 3 {
        return None;
    }
    p.sent = nums[0] as u32;
    p.received = nums[1] as u32;
    p.loss_pct = nums[2];
    if let Some(rtt) = out.lines().find(|l| l.contains("min/avg/max")) {
        let v: Vec<f64> = rtt
            .split('=')
            .nth(1)?
            .trim()
            .trim_end_matches("ms")
            .trim()
            .split('/')
            .filter_map(|x| x.trim().parse().ok())
            .collect();
        if v.len() >= 4 {
            p.avg_ms = Some(v[1]);
            p.max_ms = Some(v[2]);
            p.jitter_ms = Some(v[3]);
        }
    }
    Some(p)
}

pub fn parse_ping_windows(out: &str) -> Option<Ping> {
    let nums = |l: &str| -> Vec<f64> {
        l.split(|c: char| !c.is_ascii_digit())
            .filter_map(|x| x.parse().ok())
            .collect()
    };
    let i = out
        .lines()
        .position(|l| l.contains('%') && l.contains('(') && nums(l).len() >= 4)
        .or_else(|| {
            let l: Vec<&str> = out.lines().collect();
            (0..l.len().saturating_sub(1)).find(|&i| {
                nums(l[i]).len() == 3 && l[i + 1].contains('%') && l[i + 1].contains('(')
            })
        })?;
    let n = nums(out.lines().nth(i)?);
    let mut p = Ping {
        sent: n[0] as u32,
        received: n[1] as u32,
        ..Default::default()
    };
    p.loss_pct = if p.sent > 0 {
        100.0 * n[2] / n[0]
    } else {
        100.0
    };
    if let Some(t) = out
        .lines()
        .skip(i + 1)
        .map(nums)
        .filter(|n| n.len() == 3)
        .last()
    {
        p.max_ms = Some(t[1]);
        p.avg_ms = Some(t[2]);
    }
    Some(p)
}

fn ping(host: &str, count: u32) -> Option<Ping> {
    let out = if cfg!(windows) {
        util::cmd("ping")
            .args(["-n", &count.to_string(), host])
            .output()
            .ok()?
    } else {
        let wait = if cfg!(target_os = "macos") {
            "1000"
        } else {
            "1"
        };
        util::cmd("ping")
            .args([
                "-c",
                &count.to_string(),
                "-i",
                "0.2",
                "-q",
                "-W",
                wait,
                host,
            ])
            .output()
            .ok()?
    };
    let t = String::from_utf8_lossy(&out.stdout);
    if cfg!(windows) {
        parse_ping_windows(&t)
    } else {
        parse_ping(&t)
    }
}

fn default_gateway() -> Option<(String, String)> {
    #[cfg(windows)]
    {
        let v = crate::win::ps("gw=(Get-NetRoute -DestinationPrefix '0.0.0.0/0'|Sort-Object RouteMetric|Select-Object -First 1 NextHop,InterfaceAlias)").ok()?;
        let f = |k: &str| v["gw"][k].as_str().map(str::to_string);
        Some((f("NextHop")?, f("InterfaceAlias").unwrap_or_default()))
    }
    #[cfg(not(windows))]
    if cfg!(target_os = "macos") {
        let out = String::from_utf8(
            Command::new("route")
                .args(["-n", "get", "default"])
                .output()
                .ok()?
                .stdout,
        )
        .ok()?;
        let field = |k: &str| {
            out.lines()
                .find_map(|l| l.trim().strip_prefix(k).map(|v| v.trim().to_string()))
        };
        Some((field("gateway:")?, field("interface:").unwrap_or_default()))
    } else if cfg!(target_os = "linux") {
        let out = String::from_utf8(
            Command::new("ip")
                .args(["route", "show", "default"])
                .output()
                .ok()?
                .stdout,
        )
        .ok()?;
        let w: Vec<&str> = out.split_whitespace().collect();
        let gw = w
            .iter()
            .position(|x| *x == "via")
            .and_then(|i| w.get(i + 1))?
            .to_string();
        let dev = w
            .iter()
            .position(|x| *x == "dev")
            .and_then(|i| w.get(i + 1))
            .map(|s| s.to_string())
            .unwrap_or_default();
        Some((gw, dev))
    } else {
        None
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn parse_signal_noise(s: &str) -> Option<(i32, i32)> {
    let v: Vec<i32> = s
        .split('/')
        .filter_map(|p| p.trim().trim_end_matches("dBm").trim().parse().ok())
        .collect();
    (v.len() == 2).then(|| (v[0], v[1]))
}

pub fn collect() -> Section {
    let mut s = Section::new("network", "Сеть и Wi-Fi");

    let g = s.group("Интерфейсы");
    let mut err_ifaces = vec![];
    if let Ok(nets) = Networks::new_with_refreshed_list() {
        let mut list: Vec<_> = nets
            .iter()
            .filter(|(_, d)| d.total_packets_received() + d.total_packets_transmitted() > 0)
            .collect();
        list.sort_by_key(|(_, d)| std::cmp::Reverse(d.total_received() + d.total_transmitted()));
        for (name, d) in list.iter().take(8) {
            let name = name.to_string_lossy().to_string();

            let virt = ["Teredo", "Npcap", "isatap", "6to4", "Pseudo-Interface"]
                .iter()
                .any(|w| name.contains(w));
            if virt {
                continue;
            }
            let errs = d.total_errors_on_received() + d.total_errors_on_transmitted();
            let lvl = if errs > 0 { Level::Warn } else { Level::Ok };
            g.row_lvl(
                name.as_str(),
                format!(
                    "принято {}, отправлено {}, ошибок приёма {} / передачи {}",
                    util::bytes(d.total_received()),
                    util::bytes(d.total_transmitted()),
                    d.total_errors_on_received(),
                    d.total_errors_on_transmitted()
                ),
                lvl,
            );
            if errs > 0 {
                err_ifaces.push(format!("{name} ({errs})"));
            }
        }
    }
    if !err_ifaces.is_empty() {
        s.find(
            Level::Warn,
            "Ошибки на сетевых интерфейсах",
            format!("{}. Для проводной сети - кабель, разъём или порт роутера; для Wi-Fi - помехи или антенна.", err_ifaces.join(", ")),
        );
    }

    #[cfg(target_os = "macos")]
    wifi_macos(&mut s);
    #[cfg(windows)]
    if let Ok(o) = util::cmd("netsh")
        .args(["wlan", "show", "interfaces"])
        .output()
        && let Some(q) = wifi_quality(&String::from_utf8_lossy(&o.stdout))
    {
        s.group("Wi-Fi").row("Качество сигнала", format!("{q}%"));
        judge_wifi(&mut s, q / 2 - 100, 0);
    }

    let gw = default_gateway();
    let (gw_ping, net_ping) = std::thread::scope(|sc| {
        let a = gw.as_ref().map(|(ip, _)| sc.spawn(move || ping(ip, 10)));
        let b = sc.spawn(|| ping(INTERNET_HOST, 5));
        (
            a.and_then(|h| h.join().ok().flatten()),
            b.join().ok().flatten(),
        )
    });
    let t0 = Instant::now();
    let dns = std::net::ToSocketAddrs::to_socket_addrs(&DNS_NAME).map(|_| t0.elapsed());

    let g = s.group("Связь");
    match &gw {
        Some((ip, dev)) => g.row("Шлюз (роутер)", format!("{ip} через {dev}")),
        None => g.row_lvl(
            "Шлюз (роутер)",
            "маршрута по умолчанию нет - сеть не подключена",
            Level::Warn,
        ),
    };
    let fmt = |p: &Ping| {
        format!(
            "потери {:.0}% ({} из {}), задержка {}, макс {}, разброс {}",
            p.loss_pct,
            p.sent - p.received.min(p.sent),
            p.sent,
            p.avg_ms.map(|v| format!("{v:.1} мс")).unwrap_or("-".into()),
            p.max_ms.map(|v| format!("{v:.1} мс")).unwrap_or("-".into()),
            p.jitter_ms
                .map(|v| format!("{v:.1} мс"))
                .unwrap_or("-".into()),
        )
    };
    let lvl_of = |p: &Ping| {
        if p.loss_pct >= 10.0 {
            Level::Crit
        } else if p.loss_pct > 0.0 {
            Level::Warn
        } else {
            Level::Ok
        }
    };
    if let Some(p) = &gw_ping {
        g.row_lvl("До роутера", fmt(p), lvl_of(p));
    }
    match &net_ping {
        Some(p) => g.row_lvl(format!("До интернета ({INTERNET_HOST})"), fmt(p), lvl_of(p)),
        None => g.row_lvl(
            format!("До интернета ({INTERNET_HOST})"),
            "нет ответа (или вывод ping не распознан)",
            Level::Warn,
        ),
    };
    match &dns {
        Ok(d) => g.row_lvl(
            "DNS (apple.com)",
            format!("{:.0} мс", d.as_secs_f64() * 1000.0),
            if d.as_millis() > 300 {
                Level::Warn
            } else {
                Level::Ok
            },
        ),
        Err(e) => g.row_lvl(
            "DNS (apple.com)",
            format!("не разрешается: {e}"),
            Level::Crit,
        ),
    };
    g.row("Что проверяется", format!("ping до роутера (10 пакетов) и до {INTERNET_HOST} (5 пакетов), разрешение имени apple.com"));

    if let Some(p) = gw_ping.as_ref().filter(|p| p.loss_pct > 0.0) {
        s.find(
            if p.loss_pct >= 10.0 { Level::Crit } else { Level::Warn },
            format!("Потери пакетов до роутера: {:.0}%", p.loss_pct),
            "Проблема в локальной сети: радиоканал (сигнал, помехи, антенна), кабель или сам роутер. Интернет-провайдер тут ни при чём.",
        );
    } else if let (Some(_), Some(p)) = (&gw_ping, net_ping.as_ref().filter(|p| p.loss_pct > 0.0)) {
        s.find(
            Level::Warn,
            format!("Потери пакетов до интернета: {:.0}%", p.loss_pct),
            "До роутера потерь нет - смотрите роутер или провайдера.",
        );
    }
    if dns.is_err() && net_ping.as_ref().is_some_and(|p| p.received > 0) {
        s.find(Level::Crit, "Интернет есть, но DNS не работает", "Сайты по адресам доступны, по именам - нет. Проверьте DNS-серверы, VPN и фильтры трафика.");
    }
    s
}

#[cfg(target_os = "macos")]
fn wifi_macos(s: &mut Section) {
    let out = Command::new("system_profiler")
        .args(["-json", "SPAirPortDataType"])
        .output();
    let Ok(out) = out else { return };
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let iface = &v["SPAirPortDataType"][0]["spairport_airport_interfaces"][0];
    let cur = &iface["spairport_current_network_information"];
    let g = s.group("Wi-Fi");
    if !cur.is_object() {
        g.row("Состояние", "не подключено к сети");
        return;
    }
    let txt = |k: &str| {
        cur[k]
            .as_str()
            .map(|x| x.replace("spairport_security_mode_", "").replace('_', " "))
    };
    if let Some(v) = txt("spairport_network_phymode") {
        g.row("Стандарт", v);
    }
    if let Some(v) = txt("spairport_network_channel") {
        g.row("Канал", v);
    }
    if let Some(v) = cur["spairport_network_rate"].as_i64() {
        g.row("Скорость соединения", format!("{v} Мбит/с"));
    }
    if let Some(v) = cur["spairport_network_mcs"].as_i64() {
        g.row("MCS", v);
    }
    if let Some(v) = txt("spairport_security_mode") {
        g.row("Защита", v);
    }
    let Some((sig, noise)) = cur["spairport_signal_noise"]
        .as_str()
        .and_then(parse_signal_noise)
    else {
        return;
    };
    judge_wifi(s, sig, noise);
}

#[cfg_attr(not(windows), allow(dead_code))]
fn wifi_quality(out: &str) -> Option<i32> {
    out.lines().find_map(|l| {
        l.rsplit(':')
            .next()?
            .trim()
            .strip_suffix('%')?
            .trim()
            .parse()
            .ok()
    })
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn judge_wifi(s: &mut Section, sig: i32, noise: i32) {
    if s.groups.is_empty() {
        s.group("Wi-Fi");
    }
    let g = s.groups.last_mut().unwrap();

    let noise_ok = noise <= -70;
    let snr = sig - noise;
    let sig_lvl = if sig <= -80 {
        Level::Crit
    } else if sig <= -70 {
        Level::Warn
    } else {
        Level::Ok
    };
    let snr_lvl = if !noise_ok {
        Level::Ok
    } else if snr < 15 {
        Level::Crit
    } else if snr < 25 {
        Level::Warn
    } else {
        Level::Ok
    };
    let quality = match sig {
        x if x > -55 => "отличный",
        x if x > -65 => "хороший",
        x if x > -70 => "средний",
        x if x > -80 => "слабый",
        _ => "очень слабый",
    };
    g.row_lvl("Сигнал", format!("{sig} dBm ({quality})"), sig_lvl);
    if noise_ok {
        g.row("Шум", format!("{noise} dBm"));
        g.row_lvl("Сигнал/шум (SNR)", format!("{snr} дБ"), snr_lvl);
    } else if noise != 0 {
        g.row_lvl(
            "Шум",
            format!(
                "{noise} dBm - недостоверно (драйвер отдал невозможное значение), SNR не считается"
            ),
            Level::Info,
        );
    }
    if sig_lvl >= Level::Warn || snr_lvl >= Level::Warn {
        s.find(
            sig_lvl.max(snr_lvl),
            if noise_ok { format!("Слабый Wi-Fi: {sig} dBm, SNR {snr} дБ") } else { format!("Слабый Wi-Fi: {sig} dBm") },
            "Если компьютер в 1-3 метрах от роутера, а сигнал слабее -60 dBm - подозрение на антенну или её кабель (частая проблема после вскрытия или замены дисплея). Сравните с другим устройством в том же месте.",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_macos_ping() {
        let out = "--- 192.168.0.1 ping statistics ---\n10 packets transmitted, 9 packets received, 10.0% packet loss\nround-trip min/avg/max/stddev = 1.519/1.722/3.874/0.115 ms\n";
        let p = parse_ping(out).unwrap();
        assert_eq!((p.sent, p.received), (10, 9));
        assert_eq!(p.loss_pct, 10.0);
        assert_eq!(p.avg_ms, Some(1.722));
        assert_eq!(p.max_ms, Some(3.874));
    }

    #[test]
    fn parses_linux_ping_and_total_loss() {
        let out = "5 packets transmitted, 5 received, 0% packet loss, time 804ms\nrtt min/avg/max/mdev = 9.1/10.2/12.3/1.1 ms\n";
        let p = parse_ping(out).unwrap();
        assert_eq!((p.sent, p.received, p.loss_pct), (5, 5, 0.0));
        assert_eq!(p.avg_ms, Some(10.2));
        let lost =
            parse_ping("3 packets transmitted, 0 packets received, 100.0% packet loss\n").unwrap();
        assert_eq!(lost.loss_pct, 100.0);
        assert_eq!(lost.avg_ms, None);
    }

    #[test]
    fn implausible_noise_is_ignored() {
        let mut s = Section::new("network", "Сеть и Wi-Fi");
        judge_wifi(&mut s, -48, -27);
        assert!(s.findings.is_empty(), "{:?}", s.findings);
        let mut s = Section::new("network", "Сеть и Wi-Fi");
        judge_wifi(&mut s, -82, -95);
        assert_eq!(s.findings.len(), 1);
        let mut s = Section::new("network", "Сеть и Wi-Fi");
        judge_wifi(&mut s, -62, -75);
        assert_eq!(s.findings[0].level, Level::Crit);
    }

    #[test]
    fn parses_windows_ping_in_both_languages() {
        let en = "Reply from 1.1.1.1: bytes=32 time=12ms TTL=57\n\n    Packets: Sent = 4, Received = 3, Lost = 1 (25% loss),\n    Minimum = 11ms, Maximum = 15ms, Average = 12ms\n";
        let ru = "    Пакетов: отправлено = 4, получено = 4, потеряно = 0\n    (0% потерь)\n    Минимальное = 1мсек, Максимальное = 3 мсек, Среднее = 2 мсек\n";
        let p = parse_ping_windows(en).unwrap();
        assert_eq!(
            (p.sent, p.received, p.loss_pct, p.avg_ms),
            (4, 3, 25.0, Some(12.0))
        );
        let p = parse_ping_windows(ru).unwrap();
        assert_eq!(
            (p.sent, p.received, p.loss_pct, p.avg_ms),
            (4, 4, 0.0, Some(2.0))
        );
        assert_eq!(
            wifi_quality("  Состояние : подключено\n  Сигнал                 : 87%\n"),
            Some(87)
        );
        assert_eq!(wifi_quality("нет"), None);
    }

    #[test]
    fn parses_signal_noise() {
        assert_eq!(parse_signal_noise("-50 dBm / -93 dBm"), Some((-50, -93)));
        assert_eq!(parse_signal_noise("мусор"), None);
    }
}
