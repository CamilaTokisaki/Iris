#[allow(unused_imports)]
use crate::model::{Level, Section};

#[cfg(windows)]
pub fn collect() -> Section {
    crate::win::section(
        "power",
        "Тепло и питание",
        crate::win::POWER,
        crate::win::power,
    )
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn collect() -> Section {
    Section::unsupported("power", "Тепло и питание")
}

#[cfg(target_os = "macos")]
pub fn collect() -> Section {
    let mut s = Section::new("power", "Тепло и питание");
    mac::thermal(&mut s);
    mac::battery(&mut s);
    mac::assertions(&mut s);
    s
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use crate::macos::{iokit, sensors};
    use serde_json::Value;
    use std::collections::BTreeMap;

    pub fn thermal(s: &mut Section) {
        let g = s.group("Тепловое состояние");
        match sensors::thermal_pressure() {
            Some(p) => {
                let (txt, lvl) = match p {
                    0 => ("норма", Level::Ok),
                    1 => (
                        "умеренное (fair) - система может слегка снижать частоты",
                        Level::Info,
                    ),
                    2 => ("серьёзное (serious) - идёт троттлинг", Level::Warn),
                    _ => (
                        "критическое (critical) - сильный троттлинг, риск перегрева",
                        Level::Crit,
                    ),
                };
                g.row_lvl("Тепловое давление", txt, lvl);
                if let Some(raw) = sensors::thermal_pressure_raw() {
                    g.row("Уровень давления ядра (raw)", raw);
                }
                if lvl >= Level::Warn {
                    s.find(lvl, format!("Тепловое давление: {txt}"), "Система снижает производительность, чтобы остыть. Проверьте нагрузку и вентиляцию.");
                }
            }
            None => s.error("Не удалось прочитать уровень теплового давления"),
        }

        let temps = sensors::temperatures();
        if temps.is_empty() {
            s.error("Температурные датчики не найдены");
            return;
        }

        let mut by_name: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for t in &temps {
            by_name.entry(t.name.clone()).or_default().push(t.celsius);
        }
        let mut by_cat: BTreeMap<&str, Vec<(String, f64)>> = BTreeMap::new();
        for (n, v) in by_name {
            let avg = v.iter().sum::<f64>() / v.len() as f64;
            by_cat
                .entry(sensors::category(&n))
                .or_default()
                .push((n, avg));
        }

        let mut hot = vec![];
        let g = s.group("Температуры (сводка)");
        for (cat, list) in &by_cat {
            if *cat == "Калибровочные" {
                continue;
            }
            let max = list.iter().map(|x| x.1).fold(f64::MIN, f64::max);
            let avg = list.iter().map(|x| x.1).sum::<f64>() / list.len() as f64;
            let lvl = if *cat == "Кристалл SoC" && max > 95.0 || max > 105.0 {
                Level::Crit
            } else if *cat == "Кристалл SoC" && max > 85.0
                || *cat == "Батарея" && max > 45.0
                || max > 90.0
            {
                Level::Warn
            } else {
                Level::Ok
            };
            g.row_lvl(
                *cat,
                format!(
                    "макс {max:.1} °C, среднее {avg:.1} °C, датчиков {}",
                    list.len()
                ),
                lvl,
            );
            if lvl >= Level::Warn {
                hot.push((lvl, format!("{cat}: {max:.0} °C")));
            }
        }
        for (lvl, title) in hot {
            s.find(lvl, title, "Температура выше комфортной. Длительная работа в таком режиме - троттлинг и ускоренный износ.");
        }
        let g = s.group("Все датчики");
        for (cat, list) in &by_cat {
            for (n, c) in list {
                g.row(format!("{n}, {cat}"), format!("{c:.1} °C"));
            }
        }
    }

    pub fn battery(s: &mut Section) {
        let Some(svc) = iokit::services("AppleSmartBattery").into_iter().next() else {
            s.group("Батарея")
                .row("Статус", "не обнаружена (настольный Mac)");
            return;
        };
        let p = svc.properties();
        if p.is_null() {
            s.error("Не удалось прочитать свойства AppleSmartBattery");
            return;
        }
        let num = |v: &Value| v.as_i64();
        let design = num(&p["DesignCapacity"]).unwrap_or(0);
        let raw_max = num(&p["AppleRawMaxCapacity"]).or(num(&p["BatteryData"]["FccComp1"]));
        let nominal = num(&p["NominalChargeCapacity"]);
        let cycles = num(&p["CycleCount"]).unwrap_or(0);
        let design_cycles = num(&p["DesignCycleCount9C"]).unwrap_or(1000);
        let pf = num(&p["PermanentFailureStatus"]).unwrap_or(0);
        let voltage = num(&p["Voltage"]).unwrap_or(0) as f64 / 1000.0;
        let amps = num(&p["InstantAmperage"])
            .or(num(&p["Amperage"]))
            .unwrap_or(0) as f64
            / 1000.0;
        let ext = p["ExternalConnected"].as_bool().unwrap_or(false);
        let charging = p["IsCharging"].as_bool().unwrap_or(false);

        let health = raw_max
            .filter(|_| design > 0)
            .map(|m| m as f64 / design as f64 * 100.0);
        let health_lvl = match health {
            Some(h) if h < 70.0 => Level::Crit,
            Some(h) if h < 80.0 => Level::Warn,
            _ => Level::Ok,
        };

        let g = s.group("Батарея");
        g.row(
            "Заряд",
            format!("{}%", num(&p["CurrentCapacity"]).unwrap_or(0)),
        );
        g.row(
            "Состояние",
            match (ext, charging, p["FullyCharged"].as_bool().unwrap_or(false)) {
                (true, _, true) => "от сети, заряжена",
                (true, true, _) => "заряжается",
                (true, false, _) => "от сети, заряд приостановлен (оптимизация)",
                _ => "работает от батареи",
            },
        );
        if let Some(h) = health {
            g.row_lvl(
                "Здоровье (фактическая ёмкость)",
                format!("{h:.1}%  ({} из {design} мА·ч)", raw_max.unwrap()),
                health_lvl,
            );
        }
        if let Some(n) = nominal {
            g.row("Номинальная ёмкость", format!("{n} мА·ч"));
        }
        g.row_lvl(
            "Циклы",
            format!("{cycles} из {design_cycles} расчётных"),
            if cycles >= design_cycles {
                Level::Warn
            } else {
                Level::Ok
            },
        );
        g.row(
            "Температура",
            format!(
                "{:.1} °C",
                num(&p["Temperature"]).unwrap_or(0) as f64 / 100.0
            ),
        );
        g.row("Напряжение", format!("{voltage:.2} В"));
        g.row(
            "Ток / мощность",
            format!(
                "{amps:+.2} А, {:+.1} Вт ({})",
                voltage * amps,
                if amps < 0.0 {
                    "разряд"
                } else {
                    "заряд"
                }
            ),
        );
        g.row_lvl(
            "Постоянный отказ (PF)",
            if pf == 0 {
                "нет".into()
            } else {
                format!("0x{pf:x}")
            },
            if pf == 0 { Level::Ok } else { Level::Crit },
        );
        if let Some(ser) = p["Serial"].as_str().or(p["BatteryData"]["Serial"].as_str()) {
            g.row("Серийный номер", ser);
        }

        let lt = &p["BatteryData"]["LifetimeData"];
        if lt.is_object() {
            let g = s.group("Батарея: история за весь срок");
            let t10 = |k: &str| num(&lt[k]).map(|v| format!("{:.1} °C", v as f64 / 10.0));
            if let Some(v) = t10("MaximumTemperature") {
                g.row("Макс. температура", v);
            }
            if let Some(v) = t10("MinimumTemperature") {
                g.row("Мин. температура", v);
            }
            if let Some(v) = num(&lt["AverageTemperature"]) {
                g.row("Средняя температура", format!("{v} °C"));
            }
            if let Some(v) = num(&lt["MaximumPackVoltage"]) {
                g.row("Макс. напряжение", format!("{:.3} В", v as f64 / 1000.0));
            }
            if let Some(v) = num(&lt["MinimumPackVoltage"]) {
                g.row("Мин. напряжение", format!("{:.3} В", v as f64 / 1000.0));
            }
            if let Some(v) = num(&lt["MaximumChargeCurrent"]) {
                g.row("Макс. ток заряда", format!("{:.2} А", v as f64 / 1000.0));
            }
            if let Some(v) = num(&lt["MaximumDischargeCurrent"]) {
                g.row("Макс. ток разряда", format!("{:.2} А", v as f64 / 1000.0));
            }
            if let Some(v) = num(&lt["TotalOperatingTime"]) {
                g.row("Наработка батареи", format!("{v} ч"));
            }
            if let Some(v) = num(&lt["SystemDisconnectCount"]) {
                g.row("Отключений системы", v);
            }
            if let (Some(a), Some(b)) = (num(&lt["MinimumFCC"]), num(&lt["MaximumFCC"])) {
                g.row("Ёмкость (мин/макс за срок)", format!("{a} / {b} мА·ч"));
            }
            if let Some(max_t) = num(&lt["MaximumTemperature"])
                && max_t >= 600
            {
                s.find(
                    Level::Warn,
                    format!("Батарея нагревалась до {:.0} °C", max_t as f64 / 10.0),
                    "Перегрев - главный фактор деградации Li-ion.",
                );
            }
        }

        if let Some(ad) = p["AdapterDetails"].as_object()
            && ext
        {
            let g = s.group("Адаптер питания");
            if let Some(w) = ad.get("Watts").and_then(Value::as_i64) {
                g.row("Мощность", format!("{w} Вт"));
            }
            if let Some(n) = ad.get("Name").and_then(Value::as_str) {
                g.row("Модель", n);
            }
            if let Some(d) = ad.get("Description").and_then(Value::as_str) {
                g.row("Тип", d);
            }
            if let (Some(v), Some(c)) = (
                ad.get("AdapterVoltage").and_then(Value::as_i64),
                ad.get("Current").and_then(Value::as_i64),
            ) {
                g.row(
                    "Согласовано",
                    format!("{:.1} В × {:.2} А", v as f64 / 1000.0, c as f64 / 1000.0),
                );
            }
        }

        if pf != 0 {
            s.find(
                Level::Crit,
                "Батарея сообщает о постоянном отказе",
                format!("PermanentFailureStatus = 0x{pf:x}. Батарею нужно менять."),
            );
        }
        if let Some(h) = health
            && health_lvl >= Level::Warn
        {
            s.find(
                health_lvl,
                format!("Батарея изношена: {h:.0}%"),
                "Apple рекомендует замену при ёмкости ниже 80% от расчётной.",
            );
        }
        if cycles >= design_cycles {
            s.find(
                Level::Warn,
                format!("Батарея выработала ресурс циклов ({cycles})"),
                format!("Расчётный ресурс - {design_cycles} циклов."),
            );
        }
    }

    pub fn assertions(s: &mut Section) {
        let a = iokit::pm_assertions();
        let Some(map) = a.as_object() else { return };
        const BLOCKING: [&str; 5] = [
            "PreventUserIdleSystemSleep",
            "PreventSystemSleep",
            "NoIdleSleepAssertion",
            "PreventUserIdleDisplaySleep",
            "NoDisplaySleepAssertion",
        ];
        let mut rows = vec![];
        let mut blockers = vec![];
        for (pid, list) in map {
            for it in list.as_array().into_iter().flatten() {
                let ty = it["AssertType"].as_str().unwrap_or("");
                if !BLOCKING.contains(&ty) {
                    continue;
                }
                let proc_name = it["Process Name"].as_str().unwrap_or("?");
                let name = it["AssertName"].as_str().unwrap_or("");
                rows.push((format!("{proc_name} [{pid}]"), format!("{ty} - {name}")));
                if proc_name != "powerd" && ty.contains("System") || ty == "NoIdleSleepAssertion" {
                    blockers.push(proc_name.to_string());
                }
            }
        }
        let g = s.group("Кто не даёт уснуть");
        if rows.is_empty() {
            g.row("Никто", "-");
        }
        for (k, v) in rows {
            g.row(k, v);
        }
        blockers.sort();
        blockers.dedup();
        if !blockers.is_empty() {
            s.find(
                Level::Info,
                format!("Сон системы блокируют: {}", blockers.join(", ")),
                "Пока они держат assertion, Mac не уснёт сам - это расход батареи и нагрев в закрытой сумке.",
            );
        }
    }
}
