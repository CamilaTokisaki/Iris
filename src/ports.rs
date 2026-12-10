use crate::model::{Level, Section};
use serde::Serialize;

pub const DISCLAIMER: &str = "Iris читает состояние контроллера порта, а не меряет пины напрямую. \
Цель - выявить КЗ, обрывы и нерабочие линии. Числовые оценки (сопротивление силовой цепи и т.п.) \
косвенные и неточные: в них входят допуск блока питания, кабель и разъём. Для точных замеров \
используйте внешний тестер порта.";

#[derive(Debug, Clone, Serialize, PartialEq)]
pub enum Support {
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Full(String),

    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Limited(String),

    None(String),
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Port {
    pub number: i64,
    pub name: String,
    pub kind: String,
    pub connected: bool,

    pub orientation: Option<i64>,
    pub transports_supported: Vec<String>,
    pub transports_active: Vec<String>,
    pub plug_events: Option<i64>,
    pub overcurrent_count: Option<i64>,
    pub liquid: Option<bool>,
    pub liquid_status: Option<String>,
    pub active_cable: Option<bool>,
    pub optical_cable: Option<bool>,

    pub pd_partner: bool,
    pub pd_revision: Option<i64>,
    pub cable_emarker: bool,
    pub pin_config: Vec<(String, i64)>,
    pub firmware: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Pdo {
    pub volts: f64,
    pub amps: f64,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct PowerIn {
    pub connected: bool,
    pub watts: Option<i64>,
    pub contract_v: Option<f64>,
    pub contract_a: Option<f64>,
    pub source_pdos: Vec<Pdo>,
    pub selected_pdo: Option<i64>,
    pub measured_v: Option<f64>,
    pub measured_a: Option<f64>,
    pub measured_w: Option<f64>,
    pub not_charging_reason: Option<i64>,
}

impl PowerIn {
    pub fn path_resistance(&self) -> Option<f64> {
        let (v0, v, a) = (self.contract_v?, self.measured_v?, self.measured_a?);
        (a > 0.3).then(|| ((v0 - v) / a).max(0.0))
    }
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct UsbDevice {
    pub name: String,
    pub vendor: String,
    pub speed: String,
    pub location: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Snapshot {
    pub support: Support,
    pub ports: Vec<Port>,
    pub power: PowerIn,
    pub usb: Vec<UsbDevice>,
}

pub fn snapshot() -> Snapshot {
    #[cfg(target_os = "macos")]
    return mac::snapshot();
    #[cfg(target_os = "linux")]
    return linux::snapshot();
    #[cfg(target_os = "windows")]
    return windows::snapshot();
    #[allow(unreachable_code)]
    Snapshot {
        support: Support::None(
            "Эта ОС пока не поддерживается. Используйте внешний тестер порта.".into(),
        ),
        ports: vec![],
        power: PowerIn::default(),
        usb: vec![],
    }
}

pub fn diff(a: &Snapshot, b: &Snapshot) -> Vec<String> {
    let mut out = vec![];
    for pb in &b.ports {
        let Some(pa) = a.ports.iter().find(|p| p.number == pb.number) else {
            continue;
        };
        let n = &pb.name;
        if pa.connected != pb.connected {
            out.push(format!(
                "{n}: {}",
                if pb.connected {
                    "ПОДКЛЮЧЕНО"
                } else {
                    "отключено"
                }
            ));
        }
        if pa.orientation != pb.orientation && pb.connected {
            out.push(format!(
                "{n}: ориентация {}",
                orientation_text(pb.orientation)
            ));
        }
        if pa.transports_active != pb.transports_active {
            out.push(format!(
                "{n}: активные линии {:?} -> {:?}",
                pa.transports_active, pb.transports_active
            ));
        }
        if pa.pd_partner != pb.pd_partner || pa.pd_revision != pb.pd_revision {
            out.push(format!(
                "{n}: PD-партнёр {}",
                if pb.pd_partner {
                    format!(
                        "есть (PD {})",
                        pb.pd_revision
                            .map(|r| format!("{}.0", r))
                            .unwrap_or("?".into())
                    )
                } else {
                    "нет".into()
                }
            ));
        }
        if pa.cable_emarker != pb.cable_emarker {
            out.push(format!(
                "{n}: e-marker кабеля {}",
                if pb.cable_emarker {
                    "обнаружен"
                } else {
                    "пропал"
                }
            ));
        }
        if pa.overcurrent_count != pb.overcurrent_count {
            out.push(format!(
                "{n}: ПЕРЕГРУЗКА ПО ТОКУ (счётчик {:?} -> {:?})",
                pa.overcurrent_count, pb.overcurrent_count
            ));
        }
        if pa.liquid != pb.liquid {
            out.push(format!(
                "{n}: жидкость {}",
                if pb.liquid == Some(true) {
                    "ОБНАРУЖЕНА"
                } else {
                    "не обнаружена"
                }
            ));
        }
        if pa.pin_config != pb.pin_config {
            out.push(format!("{n}: разводка линий {:?}", pb.pin_config));
        }
    }
    if a.power.connected != b.power.connected {
        out.push(format!(
            "Питание: {}",
            if b.power.connected {
                "внешний источник подключён"
            } else {
                "внешний источник отключён"
            }
        ));
    }
    if (a.power.contract_v != b.power.contract_v || a.power.watts != b.power.watts)
        && let (Some(v), Some(w)) = (b.power.contract_v, b.power.watts)
    {
        out.push(format!("Питание: контракт {v:.1} В, {w} Вт"));
    }
    for d in &b.usb {
        if !a.usb.contains(d) {
            out.push(format!("USB: + {} ({}, {})", d.name, d.speed, d.location));
        }
    }
    for d in &a.usb {
        if !b.usb.contains(d) {
            out.push(format!("USB: - {}", d.name));
        }
    }
    out
}

pub fn routed_pairs(p: &Port) -> Option<&'static str> {
    let v = |k: &str| {
        p.pin_config
            .iter()
            .find(|(n, _)| n == k)
            .map(|x| x.1)
            .unwrap_or(0)
    };
    match (v("tx1") + v("rx1") > 0, v("tx2") + v("rx2") > 0) {
        (true, false) => Some("TX1/RX1 (сторона A разъёма)"),
        (false, true) => Some("TX2/RX2 (сторона B разъёма)"),
        (true, true) => Some("обе пары (4 линии, DisplayPort/USB4)"),
        _ => None,
    }
}

pub fn orientation_text(o: Option<i64>) -> &'static str {
    match o {
        Some(1) => "ориентация 1",
        Some(2) => "ориентация 2 (штекер перевёрнут)",
        _ => "не определена",
    }
}

pub fn section() -> Section {
    let snap = snapshot();
    let mut s = Section::new("ports", "Порты USB-C");
    match &snap.support {
        Support::None(why) => {
            s.find(
                Level::Info,
                "Функциональный тест портов недоступен",
                format!("{why} Используйте внешний тестер порта."),
            );
            return s;
        }
        Support::Limited(why) => s.find(Level::Info, "Данные о портах ограничены", why.clone()),
        Support::Full(_) => {}
    }
    for p in &snap.ports {
        let g = s.group(format!("{} ({})", p.name, p.kind));
        g.row(
            "Состояние",
            if p.connected {
                "подключено"
            } else {
                "свободен"
            },
        );
        if p.connected {
            g.row("Ориентация штекера", orientation_text(p.orientation));
            if let Some(r) = routed_pairs(p) {
                g.row("Задействованная пара (по мультиплексору)", r);
            }
            g.row(
                "Активные линии",
                if p.transports_active.is_empty() {
                    "-".into()
                } else {
                    p.transports_active.join(", ")
                },
            );
            g.row(
                "PD-партнёр",
                if p.pd_partner {
                    format!("есть, PD {}.0", p.pd_revision.unwrap_or(0))
                } else {
                    "нет".into()
                },
            );
            g.row(
                "E-marker кабеля",
                if p.cable_emarker {
                    "есть"
                } else {
                    "нет (пассивный кабель или не прочитан)"
                },
            );
            if let Some(a) = p.active_cable {
                g.row("Активный кабель", if a { "да" } else { "нет" });
            }
        }
        g.row("Поддерживаемые линии", p.transports_supported.join(", "));
        if let Some(n) = p.plug_events {
            g.row("Подключений за всё время", n);
        }
        if let Some(n) = p.overcurrent_count {
            g.row_lvl(
                "Перегрузок по току",
                n,
                if n > 0 { Level::Warn } else { Level::Ok },
            );
        }
        if let Some(l) = p.liquid {
            g.row_lvl(
                "Жидкость",
                if l { "ОБНАРУЖЕНА" } else { "нет" },
                if l { Level::Crit } else { Level::Ok },
            );
        }
        if !p.pin_config.is_empty() {
            g.row(
                "Разводка SS-линий (мультиплексор)",
                p.pin_config
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join(" "),
            );
        }
        if let Some(f) = &p.firmware {
            g.row("Прошивка контроллера порта", f);
        }
        if p.connected {
            let pins = pin_map(p);
            let mark = |st: PinState| match st {
                PinState::Ok => "OK ",
                PinState::Idle => " - ",
                PinState::Fail => "НЕТ",
                PinState::Short => "КЗ?",
                PinState::Off => ", ",
                PinState::NotTestable => " ? ",
            };
            let g = s.group(format!("{}: схема пинов (B слева, A справа)", p.name));
            for i in 0..12 {
                let b = pins
                    .iter()
                    .find(|x| x.id == format!("B{}", 12 - i).as_str())
                    .unwrap();
                let a = pins
                    .iter()
                    .find(|x| x.id == format!("A{}", i + 1).as_str())
                    .unwrap();
                g.row(
                    format!("{:>4} {:<4} {}", b.name, b.id, mark(b.state)),
                    format!("{}  {:<4} {}", mark(a.state), a.id, a.name),
                );
            }
        }
        if let Some(n) = p.overcurrent_count.filter(|n| *n > 0) {
            s.find(
                Level::Warn,
                format!("{}: {n} перегрузок по току", p.name),
                "Контроллер порта отключал питание из-за превышения тока. Признак КЗ в подключаемом устройстве, кабеле или в самом разъёме (VBUS↔GND, VBUS↔CC/SBU).",
            );
        }
        if p.liquid == Some(true) {
            s.find(
                Level::Crit,
                format!("{}: жидкость в разъёме", p.name),
                "Не подключайте зарядку до просушки: риск электрохимической коррозии и КЗ.",
            );
        }
    }

    let pw = &snap.power;
    if pw.connected {
        let g = s.group("Входящее питание");
        if let (Some(v), Some(a), Some(w)) = (pw.contract_v, pw.contract_a, pw.watts) {
            g.row("Контракт PD", format!("{v:.1} В × {a:.2} А (блок {w} Вт)"));
        }
        if !pw.source_pdos.is_empty() {
            g.row(
                "Профили источника",
                pw.source_pdos
                    .iter()
                    .map(|p| format!("{:.0}В×{:.1}А", p.volts, p.amps))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
        if let (Some(v), Some(a)) = (pw.measured_v, pw.measured_a) {
            g.row(
                "Фактически на входе",
                format!("{v:.2} В × {a:.2} А = {:.1} Вт", v * a),
            );
        }
        if let Some(r) = pw.path_resistance() {
            let lvl = if r > 0.6 { Level::Warn } else { Level::Ok };
            g.row_lvl(
                "Сопротивление силовой цепи (оценка)",
                format!("~{:.0} мОм", r * 1000.0),
                lvl,
            );
            if let Some(reason) = pw.not_charging_reason.filter(|r| *r != 0) {
                g.row_lvl(
                    "Причина отсутствия зарядки (код)",
                    format!("0x{reason:x}"),
                    Level::Info,
                );
            }
            if lvl == Level::Warn {
                s.find(
                    Level::Warn,
                    format!("Большая просадка по питанию: ~{:.0} мОм", r * 1000.0),
                    "Напряжение на входе заметно ниже договорённого. Возможны окисленные или изношенные контакты VBUS/GND, плохой кабель или слабый блок. Сравните с другим кабелем и блоком.",
                );
            }
        }
    }
    if !snap.usb.is_empty() {
        let g = s.group("USB-устройства");
        for d in &snap.usb {
            g.row(
                format!("{} ({})", d.name, d.vendor),
                format!("{}, {}", d.speed, d.location),
            );
        }
    }
    s.find(
        Level::Info,
        "Это функциональная проверка, не измерение",
        DISCLAIMER,
    );
    s
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use crate::macos::iokit;
    use serde_json::Value;

    fn strs(v: &Value) -> Vec<String> {
        v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect()
    }

    pub fn snapshot() -> Snapshot {
        let sop: Vec<Value> = iokit::services("IOPortTransportComponentCCUSBPDSOP")
            .iter()
            .map(|s| s.properties())
            .collect();
        let ldcm: Vec<Value> = iokit::services("AppleHPMLDCM")
            .iter()
            .map(|s| s.properties())
            .collect();

        let mut ports = vec![];
        for svc in iokit::services("IOPort") {
            let p = svc.properties();
            let Some(name) = p["PortDescription"].as_str().map(str::to_string) else {
                continue;
            };
            let kind = p["PortTypeDescription"].as_str().unwrap_or("?").to_string();
            let number = p["PortNumber"].as_i64().unwrap_or(-1);
            let comps: Vec<&Value> = sop
                .iter()
                .filter(|c| {
                    c["ParentPortNumber"].as_i64() == Some(number)
                        && c["ParentPortTypeDescription"].as_str() == Some(&kind)
                })
                .collect();
            let partner = comps.iter().find(|c| c["AddressDescription"] == "SOP");
            let emarker = comps.iter().any(|c| {
                c["AddressDescription"]
                    .as_str()
                    .is_some_and(|a| a.starts_with("SOP'"))
            });
            let mut pin: Vec<(String, i64)> = p["Pin Configuration"]
                .as_object()
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, v)| v.as_i64().map(|x| (k.clone(), x)))
                        .collect()
                })
                .unwrap_or_default();
            pin.sort();
            let fw = hex_version(&p["FW Version"]);
            let l = ldcm
                .iter()
                .find(|l| l["ParentBuiltInPortNumber"].as_i64() == Some(number) && kind == "USB-C");

            let connected = p["ConnectionActive"].as_bool().unwrap_or(false)
                && !strs(&p["TransportsActive"]).is_empty();
            ports.push(Port {
                number,
                name,
                kind,
                connected,
                orientation: p["PlugOrientation"]
                    .as_i64()
                    .filter(|o| *o > 0 && connected),
                transports_supported: strs(&p["TransportsSupported"]),
                transports_active: strs(&p["TransportsActive"]),
                plug_events: p["Plug Event Count"].as_i64(),
                overcurrent_count: p["Overcurrent Count"].as_i64(),
                liquid: l
                    .and_then(|l| l["LiquidDetected"].as_bool())
                    .or(p["LDCM_LiquidDetected"].as_bool()),
                liquid_status: l.and_then(|l| {
                    l["MeasurementStatusDescription"]
                        .as_str()
                        .map(str::to_string)
                }),
                active_cable: p["ActiveCable"].as_bool(),
                optical_cable: p["OpticalCable"].as_bool(),
                pd_partner: partner.is_some(),
                pd_revision: partner.and_then(|c| c["Specification Revision"].as_i64()),
                cable_emarker: emarker,
                pin_config: pin,
                firmware: fw,
            });
        }
        ports.sort_by_key(|p| (p.kind != "USB-C", p.number));

        let mut power = PowerIn::default();
        if let Some(b) = iokit::services("AppleSmartBattery").into_iter().next() {
            let p = b.properties();
            power.connected = p["ExternalConnected"].as_bool().unwrap_or(false);
            if power.connected {
                let ad = &p["AdapterDetails"];
                power.watts = ad["Watts"].as_i64();
                power.contract_v = ad["AdapterVoltage"].as_i64().map(|v| v as f64 / 1000.0);
                power.contract_a = ad["Current"].as_i64().map(|v| v as f64 / 1000.0);
                power.selected_pdo = ad["UsbHvcHvcIndex"].as_i64();
                power.source_pdos = ad["UsbHvcMenu"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|m| Pdo {
                        volts: m["MaxVoltage"].as_f64().unwrap_or(0.0) / 1000.0,
                        amps: m["MaxCurrent"].as_f64().unwrap_or(0.0) / 1000.0,
                    })
                    .collect();
                let t = &p["PowerTelemetryData"];
                power.measured_v = t["SystemVoltageIn"].as_f64().map(|v| v / 1000.0);
                power.measured_a = t["SystemCurrentIn"].as_f64().map(|v| v / 1000.0);
                power.measured_w = t["SystemPowerIn"].as_f64().map(|v| v / 1000.0);
                power.not_charging_reason = p["ChargerData"]["NotChargingReason"].as_i64();
            }
        }

        let mut usb = vec![];
        for d in iokit::services("IOUSBHostDevice") {
            let p = d.properties();

            let speed = match p["UsbLinkSpeed"].as_i64().unwrap_or(0) {
                0 => match p["Device Speed"].as_i64() {
                    Some(0) => "Low Speed 1.5 Мбит/с".to_string(),
                    Some(1) => "Full Speed 12 Мбит/с".to_string(),
                    Some(2) => "High Speed 480 Мбит/с (USB 2)".to_string(),
                    Some(3) => "SuperSpeed 5 Гбит/с (USB 3)".to_string(),
                    Some(4) => "SuperSpeed+ 10 Гбит/с".to_string(),
                    _ => "?".to_string(),
                },
                bps if bps <= 1_500_000 => "Low Speed 1.5 Мбит/с".to_string(),
                bps if bps <= 12_000_000 => "Full Speed 12 Мбит/с".to_string(),
                bps if bps <= 480_000_000 => "High Speed 480 Мбит/с (USB 2)".to_string(),
                bps => format!("SuperSpeed {} Гбит/с (USB 3)", bps / 1_000_000_000),
            };
            usb.push(UsbDevice {
                name: p["USB Product Name"]
                    .as_str()
                    .or(p["kUSBProductString"].as_str())
                    .unwrap_or("USB-устройство")
                    .to_string(),
                vendor: p["USB Vendor Name"]
                    .as_str()
                    .or(p["kUSBVendorString"].as_str())
                    .unwrap_or("?")
                    .to_string(),
                speed,
                location: p["locationID"]
                    .as_i64()
                    .map(|l| format!("location 0x{l:08x}"))
                    .unwrap_or_default(),
            });
        }

        let has_hpm = ports.iter().any(|p| p.kind == "USB-C");
        Snapshot {
            support: if has_hpm {
                Support::Full(
                    "Apple HPM: состояние CC, линий, PD, перегрузок и датчика жидкости".into(),
                )
            } else {
                Support::None(
                    "Не найден контроллер портов USB-C (старый Mac или порты без HPM).".into(),
                )
            },
            ports,
            power,
            usb,
        }
    }

    fn hex_version(v: &Value) -> Option<String> {
        let h = v.as_str()?;
        let b: Vec<u8> = (0..h.len() / 2)
            .filter_map(|i| u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).ok())
            .collect();
        (b.len() >= 4).then(|| format!("{:x}.{:x}.{:x}", b[1], b[2], b[3]))
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::fs;
    use std::path::Path;

    fn read(p: &Path) -> Option<String> {
        fs::read_to_string(p)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    fn bracket(s: &str) -> String {
        s.split_whitespace()
            .find(|w| w.starts_with('['))
            .map(|w| w.trim_matches(['[', ']']).to_string())
            .unwrap_or_else(|| s.to_string())
    }

    pub fn snapshot() -> Snapshot {
        let base = Path::new("/sys/class/typec");
        let mut ports = vec![];
        if let Ok(rd) = fs::read_dir(base) {
            let mut names: Vec<String> = rd
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with("port") && !n.contains('-'))
                .collect();
            names.sort();
            for n in names {
                let p = base.join(&n);
                let num: i64 = n.trim_start_matches("port").parse().unwrap_or(-1);
                let partner = base.join(format!("{n}-partner"));
                let cable = base.join(format!("{n}-cable"));
                let connected = partner.exists();
                let orientation = read(&p.join("orientation")).and_then(|o| match o.as_str() {
                    "normal" => Some(1),
                    "reverse" => Some(2),
                    _ => None,
                });
                let mut active = vec!["CC".to_string()];
                if let Some(r) = read(&p.join("data_role")) {
                    active.push(format!("data:{}", bracket(&r)));
                }
                if let Some(r) = read(&p.join("power_role")) {
                    active.push(format!("power:{}", bracket(&r)));
                }
                ports.push(Port {
                    number: num,
                    name: format!("typec {n}"),
                    kind: "USB-C".into(),
                    connected,
                    orientation: orientation.filter(|_| connected),
                    transports_supported: read(&p.join("usb_typec_revision"))
                        .map(|r| vec![format!("Type-C rev {r}")])
                        .unwrap_or_default(),
                    transports_active: if connected { active } else { vec![] },
                    pd_partner: connected
                        && read(&partner.join("usb_power_delivery_revision"))
                            .is_some_and(|r| r != "0.0"),
                    pd_revision: read(&partner.join("usb_power_delivery_revision"))
                        .and_then(|r| r.split('.').next()?.parse().ok()),
                    cable_emarker: cable.join("identity").exists(),
                    active_cable: read(&cable.join("type")).map(|t| t == "active"),
                    ..Default::default()
                });
            }
        }

        let mut power = PowerIn::default();
        if let Ok(rd) = fs::read_dir("/sys/class/power_supply") {
            for e in rd.flatten() {
                let p = e.path();
                let name = e.file_name().to_string_lossy().into_owned();
                if !(name.contains("ucsi")
                    || name.contains("tcpm")
                    || read(&p.join("type")).as_deref() == Some("USB"))
                {
                    continue;
                }
                if read(&p.join("online")).as_deref() != Some("1") {
                    continue;
                }
                power.connected = true;
                let micro = |f: &str| {
                    read(&p.join(f))
                        .and_then(|v| v.parse::<f64>().ok())
                        .map(|v| v / 1e6)
                };
                power.measured_v = micro("voltage_now");
                power.measured_a = micro("current_now");
                power.contract_v = micro("voltage_max");
                power.contract_a = micro("current_max");
            }
        }

        let support = if ports.is_empty() {
            Support::None("Ядро не видит контроллеров Type-C (/sys/class/typec пуст): порт «глупый» или нет драйвера UCSI/TCPM.".into())
        } else {
            Support::Limited("Linux typec: подключение, ориентация, роли, PD-партнёр и e-marker. Счётчиков перегрузок и датчика жидкости ядро не отдаёт.".into())
        };
        Snapshot {
            support,
            ports,
            power,
            usb: vec![],
        }
    }
}

#[cfg(target_os = "windows")]
mod windows {
    use super::*;
    use std::sync::OnceLock;

    pub fn snapshot() -> Snapshot {
        static ONCE: OnceLock<Snapshot> = OnceLock::new();
        ONCE.get_or_init(probe).clone()
    }

    fn probe() -> Snapshot {
        let out = crate::util::cmd("powershell")
            .args(["-NoProfile", "-Command", "Get-PnpDevice -PresentOnly | Where-Object { $_.FriendlyName -match 'UCSI|USB Connector Manager|Type-C' } | Select-Object -ExpandProperty FriendlyName"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        let support = if out.is_empty() {
            Support::None("Умный контроллер USB-C (UCSI) не найден: у этого компьютера порты без доступной диагностики.".into())
        } else {
            Support::Limited(format!(
                "Найден контроллер Type-C ({}). Windows отдаёт его данные только драйверам ядра - детальная проверка линий будет доступна в IrisOS / Linux live.",
                out.lines().next().unwrap_or("")
            ))
        };
        Snapshot {
            support,
            ports: vec![],
            power: PowerIn::default(),
            usb: vec![],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum PinState {
    Ok,

    Idle,

    Fail,

    Short,

    Off,

    NotTestable,
}

#[derive(Debug, Clone, Serialize)]
pub struct Pin {
    pub id: &'static str,
    pub name: &'static str,
    pub state: PinState,
    pub note: String,
}

pub const PINOUT_A: [(&str, &str); 12] = [
    ("A1", "GND"),
    ("A2", "TX1+"),
    ("A3", "TX1-"),
    ("A4", "VBUS"),
    ("A5", "CC1"),
    ("A6", "D+"),
    ("A7", "D-"),
    ("A8", "SBU1"),
    ("A9", "VBUS"),
    ("A10", "RX2-"),
    ("A11", "RX2+"),
    ("A12", "GND"),
];
pub const PINOUT_B: [(&str, &str); 12] = [
    ("B1", "GND"),
    ("B2", "TX2+"),
    ("B3", "TX2-"),
    ("B4", "VBUS"),
    ("B5", "CC2"),
    ("B6", "D+"),
    ("B7", "D-"),
    ("B8", "SBU2"),
    ("B9", "VBUS"),
    ("B10", "RX1-"),
    ("B11", "RX1+"),
    ("B12", "GND"),
];

pub fn pin_map(p: &Port) -> Vec<Pin> {
    let has = |t: &str| p.transports_active.iter().any(|x| x == t);
    let sup = |t: &str| p.transports_supported.iter().any(|x| x == t);
    let short = p.overcurrent_count.unwrap_or(0) > 0;

    let side1 = match routed_pairs(p) {
        Some(r) if r.starts_with("TX1") => true,
        Some(r) if r.starts_with("TX2") => false,
        _ => p.orientation != Some(2),
    };
    let st = |id: &str, sig: &str| -> (PinState, &'static str) {
        if !p.connected {
            return (PinState::Off, "не подключено");
        }
        match sig {
            "GND" => (PinState::Ok, "есть контакт"),
            "VBUS" if short => (PinState::Short, "срабатывала защита по току"),
            "VBUS" => (PinState::Ok, "питание без перегрузок"),
            "CC1" | "CC2" => {
                let active = (sig == "CC1") == side1;
                if active {
                    (
                        PinState::Ok,
                        if p.pd_partner {
                            "CC + обмен PD"
                        } else {
                            "CC: устройство определено"
                        },
                    )
                } else {
                    (PinState::Idle, "в этой ориентации не используется")
                }
            }
            "D+" | "D-" => {
                if has("USB2") {
                    (PinState::Ok, "USB 2 работает")
                } else if sup("USB2") {
                    (
                        PinState::Idle,
                        "данных нет (зарядка или устройство без USB-данных)",
                    )
                } else {
                    (PinState::Idle, "порт без USB 2")
                }
            }
            "SBU1" | "SBU2" => {
                if has("DisplayPort") {
                    (PinState::Ok, "AUX DisplayPort")
                } else {
                    (
                        PinState::NotTestable,
                        "SBU используется только для DisplayPort и аксессуаров",
                    )
                }
            }
            _ => {
                let pair1 = matches!(id, "A2" | "A3" | "B10" | "B11");
                let on_active = pair1 == side1;
                if !sup("USB3") {
                    (
                        PinState::NotTestable,
                        "этот порт Mac без USB 3 - SS-пары проверить нельзя",
                    )
                } else if has("USB3") && on_active {
                    (PinState::Ok, "USB 3 работает")
                } else if has("USB3") {
                    (PinState::Idle, "пара другой ориентации")
                } else {
                    (PinState::Idle, "USB 3 не задействован (устройство USB 2?)")
                }
            }
        }
    };
    PINOUT_A
        .iter()
        .chain(PINOUT_B.iter())
        .map(|(id, sig)| {
            let (state, note) = st(id, sig);
            Pin {
                id,
                name: sig,
                state,
                note: note.to_string(),
            }
        })
        .collect()
}

pub fn compare_steps(a: &Port, b: &Port) -> Vec<(Level, String)> {
    let mut out = vec![];
    let has = |p: &Port, t: &str| p.transports_active.iter().any(|x| x == t);
    match (a.connected, b.connected) {
        (false, false) => {
            out.push((Level::Crit, "Устройство не определилось ни в одной ориентации: проверьте кабель; если кабель исправен - обрыв GND/VBUS/CC в разъёме устройства или неисправен его контроллер питания.".into()));
            return out;
        }
        (true, false) | (false, true) => {
            let bad = if a.connected { 2 } else { 1 };
            out.push((Level::Crit, format!("В шаге {bad} устройство не определилось вовсе - вероятен обрыв CC (или GND/VBUS) на одной стороне разъёма устройства.")));
            return out;
        }
        _ => {}
    }
    for (t, what) in [
        ("USB2", "D+/D- (USB 2)"),
        ("USB3", "SS-пары (USB 3)"),
        ("DisplayPort", "DisplayPort/SBU"),
    ] {
        match (has(a, t), has(b, t)) {
            (true, true) => out.push((Level::Ok, format!("{what}: работают в обеих ориентациях."))),
            (true, false) => out.push((Level::Warn, format!("{what}: работают только в шаге 1 - в перевёрнутом положении линия не работает. Подозрение на контакты этой линии с одной стороны разъёма устройства."))),
            (false, true) => out.push((Level::Warn, format!("{what}: работают только в шаге 2. Подозрение на контакты этой линии с одной стороны разъёма устройства."))),
            (false, false) if t == "USB2" => out.push((Level::Crit, "D+/D- не работают ни в одной ориентации: устройство заряжается, но данных нет. Проверьте кабель, затем линии D+/D- устройства.".into())),
            _ => {}
        }
    }
    match (a.pd_partner, b.pd_partner) {
        (true, true) => out.push((Level::Ok, "Обмен PD по CC проходит в обеих ориентациях.".into())),
        (true, false) | (false, true) => out.push((Level::Warn, "PD договаривается только в одной ориентации - подозрение на одну из линий CC устройства.".into())),
        _ => out.push((Level::Info, "PD с этим портом не используется - CC проверена только на определение подключения.".into())),
    }
    if a.overcurrent_count != b.overcurrent_count || a.overcurrent_count.unwrap_or(0) > 0 {
        out.push((
            Level::Crit,
            "Срабатывала защита по току - вероятно КЗ по питанию в устройстве или кабеле.".into(),
        ));
    }
    out
}

pub fn device_map(s1: Option<&Port>, s2: Option<&Port>) -> Vec<Pin> {
    let steps = [s1, s2];
    let any_conn = steps.iter().flatten().any(|p| p.connected);
    let short = steps
        .iter()
        .flatten()
        .any(|p| p.overcurrent_count.unwrap_or(0) > 0);
    let has = |p: &Port, t: &str| p.transports_active.iter().any(|x| x == t);
    let sup = |p: &Port, t: &str| p.transports_supported.iter().any(|x| x == t);
    let usb3_somewhere = steps.iter().flatten().any(|p| has(p, "USB3"));
    let dp_somewhere = steps.iter().flatten().any(|p| has(p, "DisplayPort"));

    let layout: [(&str, &str, u8); 24] = [
        ("A1", "GND", 0),
        ("A2", "TX1+", 1),
        ("A3", "TX1-", 1),
        ("A4", "VBUS", 0),
        ("A5", "CC1", 1),
        ("A6", "D+", 1),
        ("A7", "D-", 1),
        ("A8", "SBU1", 0),
        ("A9", "VBUS", 0),
        ("A10", "RX2-", 2),
        ("A11", "RX2+", 2),
        ("A12", "GND", 0),
        ("B1", "GND", 0),
        ("B2", "TX2+", 2),
        ("B3", "TX2-", 2),
        ("B4", "VBUS", 0),
        ("B5", "CC2", 2),
        ("B6", "D+", 2),
        ("B7", "D-", 2),
        ("B8", "SBU2", 0),
        ("B9", "VBUS", 0),
        ("B10", "RX1-", 1),
        ("B11", "RX1+", 1),
        ("B12", "GND", 0),
    ];
    layout
        .iter()
        .map(|&(id, sig, step)| {
            let (state, note): (PinState, String) = if step == 0 {
                match sig {
                    "GND" | "VBUS" if short => (PinState::Short, "срабатывала защита по току - вероятно КЗ по питанию".into()),
                    "GND" | "VBUS" if any_conn => (PinState::Ok, "питание и земля есть: устройство определилось".into()),
                    "GND" | "VBUS" if steps.iter().all(|s| s.is_some()) => (PinState::Fail, "устройство не определилось ни в одном шаге".into()),
                    "GND" | "VBUS" => (PinState::Idle, "выполните шаг 1".into()),
                    _ if dp_somewhere => (PinState::Ok, "DisplayPort работает".into()),
                    _ => (PinState::NotTestable, "SBU нужен только для DisplayPort и аксессуаров - телефоном не проверяется".into()),
                }
            } else {
                let other = steps[if step == 1 { 1 } else { 0 }];
                match steps[step as usize - 1] {
                    None => (PinState::Idle, format!("выполните шаг {step}")),
                    Some(p) if !p.connected => (PinState::Fail, format!("в шаге {step} устройство не определилось - подозрение на этот ряд контактов")),
                    Some(p) => match sig {
                        "CC1" | "CC2" => (PinState::Ok, if p.pd_partner { "CC + обмен PD".into() } else { "CC: устройство определилось".into() }),
                        "D+" | "D-" => {
                            if has(p, "USB2") {
                                (PinState::Ok, format!("USB 2 работает в шаге {step}"))
                            } else if sup(p, "USB2") {
                                let hint = if other.is_some_and(|o| has(o, "USB2")) { " (а в другом шаге работал - дефект этого ряда)" } else { " ни в одном шаге - проверьте кабель" };
                                (PinState::Fail, format!("USB 2 не поднялся{hint}"))
                            } else {
                                (PinState::NotTestable, "порт Mac без USB 2".into())
                            }
                        }
                        _ => {
                            if !sup(p, "USB3") {
                                (PinState::NotTestable, format!("порт {} Mac без USB 3 - для проверки SS-пар подключите к порту с USB 3", p.number))
                            } else if has(p, "USB3") {
                                (PinState::Ok, format!("USB 3 работает в шаге {step}"))
                            } else if usb3_somewhere {
                                (PinState::Fail, "USB 3 работал в другом шаге, а здесь нет - дефект этой пары".into())
                            } else {
                                (PinState::NotTestable, "устройство или кабель работают только по USB 2 - SS-пары не используются".into())
                            }
                        }
                    },
                }
            };
            Pin { id, name: sig, state, note }
        })
        .collect()
}

pub fn untestable_reasons(pins: &[Pin]) -> Vec<String> {
    let mut v: Vec<String> = pins
        .iter()
        .filter(|p| p.state == PinState::NotTestable)
        .map(|p| p.note.clone())
        .collect();
    v.sort();
    v.dedup();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(connected: bool, active: &[&str], supported: &[&str]) -> Port {
        Port {
            number: 2,
            name: "Port-USB-C@2".into(),
            kind: "USB-C".into(),
            connected,
            orientation: Some(1),
            transports_active: active.iter().map(|s| s.to_string()).collect(),
            transports_supported: supported.iter().map(|s| s.to_string()).collect(),
            overcurrent_count: Some(0),
            ..Default::default()
        }
    }

    fn state(pins: &[Pin], id: &str) -> PinState {
        pins.iter().find(|p| p.id == id).unwrap().state
    }

    #[test]
    fn usb2_phone_on_usb2_port_both_rows_ok() {
        let a = port(true, &["CC", "USB2"], &["CC", "USB2"]);
        let b = port(true, &["CC", "USB2"], &["CC", "USB2"]);
        let m = device_map(Some(&a), Some(&b));
        for id in ["A5", "A6", "A7", "B5", "B6", "B7", "A1", "B12", "A4"] {
            assert_eq!(state(&m, id), PinState::Ok, "{id}");
        }

        for id in ["A2", "B11", "B2", "A11", "A8", "B8"] {
            assert_eq!(state(&m, id), PinState::NotTestable, "{id}");
        }
        assert!(
            compare_steps(&a, &b)
                .iter()
                .any(|(l, t)| *l == Level::Ok && t.contains("D+/D-"))
        );
    }

    #[test]
    fn data_lost_after_flip_points_to_second_row() {
        let a = port(true, &["CC", "USB2"], &["CC", "USB2", "USB3"]);
        let b = port(true, &["CC"], &["CC", "USB2", "USB3"]);
        let m = device_map(Some(&a), Some(&b));
        assert_eq!(state(&m, "A6"), PinState::Ok);
        assert_eq!(state(&m, "B6"), PinState::Fail);
        assert_eq!(state(&m, "B7"), PinState::Fail);
        assert!(compare_steps(&a, &b).iter().any(|(l, _)| *l == Level::Warn));
    }

    #[test]
    fn not_detected_in_step_two_fails_that_row() {
        let a = port(true, &["CC", "USB2"], &["CC", "USB2"]);
        let b = port(false, &[], &["CC", "USB2"]);
        let m = device_map(Some(&a), Some(&b));
        assert_eq!(state(&m, "A5"), PinState::Ok);
        assert_eq!(state(&m, "B5"), PinState::Fail);
        assert!(compare_steps(&a, &b).iter().any(|(l, _)| *l == Level::Crit));
    }

    #[test]
    fn overcurrent_marks_power_as_short() {
        let mut a = port(true, &["CC", "USB2"], &["CC", "USB2"]);
        a.overcurrent_count = Some(1);
        let m = device_map(Some(&a), None);
        assert_eq!(state(&m, "A4"), PinState::Short);
        assert_eq!(state(&m, "B12"), PinState::Short);
    }
}
