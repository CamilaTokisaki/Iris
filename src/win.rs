#![cfg_attr(not(windows), allow(dead_code))]

use crate::model::{Level, Section};
use crate::util;
use serde_json::Value;

fn wrap(script: &str) -> String {
    let mut o = String::from(
        "$ErrorActionPreference='SilentlyContinue';$ProgressPreference='SilentlyContinue';\
         [Console]::OutputEncoding=[Text.Encoding]::UTF8;$o=@{};",
    );
    for l in script.lines().map(str::trim) {
        if let Some((k, e)) = l
            .split_once('=')
            .filter(|(k, _)| k.chars().all(char::is_alphanumeric))
        {
            o.push_str(&format!(
                "try{{$o['{k}']={}}}catch{{}};",
                e.trim_end_matches(';')
            ));
        }
    }
    o.push_str("$o|ConvertTo-Json -Depth 5 -Compress");
    o
}

#[cfg_attr(not(windows), allow(dead_code))]
fn encode(script: &str) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut o = String::new();
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            o.push(if i <= c.len() {
                T[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    o
}

#[cfg(windows)]
pub fn ps(script: &str) -> Result<Value, String> {
    use std::io::Read;
    use std::process::Stdio;
    let mut c = util::cmd("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
            &encode(&wrap(script)),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("PowerShell не запустился: {e}"))?;
    let mut pipe = c.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut b = vec![];
        let _ = pipe.read_to_end(&mut b);
        b
    });
    let t0 = std::time::Instant::now();
    loop {
        match c.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if t0.elapsed().as_secs() < 60 => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            _ => {
                let _ = c.kill();
                let _ = c.wait();
                return Err("PowerShell не ответил за 60 секунд".into());
            }
        }
    }
    let b = reader.join().unwrap_or_default();
    let t = String::from_utf8_lossy(&b);
    serde_json::from_str::<Value>(t.trim().trim_start_matches('\u{feff}'))
        .ok()
        .filter(|v| v.as_object().is_some_and(|o| !o.is_empty()))
        .ok_or_else(|| "PowerShell вернул пустой ответ".into())
}

#[cfg(windows)]
pub fn section(
    id: &'static str,
    title: &'static str,
    script: &str,
    parse: fn(&Value) -> Section,
) -> Section {
    match ps(script) {
        Ok(v) => parse(&v),
        Err(e) => {
            let mut s = Section::new(id, title);
            s.unread(e);
            s
        }
    }
}

fn arr(v: &Value) -> Vec<&Value> {
    match v {
        Value::Array(a) => a.iter().filter(|x| !x.is_null()).collect(),
        Value::Null => vec![],
        x => vec![x],
    }
}

fn txt(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => {
            let s = s.trim();
            let junk = [
                "",
                "Default string",
                "To be filled by O.E.M.",
                "System Serial Number",
                "None",
                "Unknown",
            ];
            (!junk.contains(&s)).then(|| s.to_string())
        }
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(if *b { "да" } else { "нет" }.into()),
        _ => None,
    }
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())
}

fn put(g: &mut crate::model::Group, key: &str, v: &Value) {
    if let Some(t) = txt(v) {
        g.row(key, t);
    }
}

pub const HARDWARE: &str = r#"@{
cs=(Get-CimInstance Win32_ComputerSystem|Select-Object Manufacturer,Model,SystemSKUNumber);
bios=(Get-CimInstance Win32_BIOS|Select-Object Manufacturer,SMBIOSBIOSVersion,SerialNumber,@{n='Date';e={$_.ReleaseDate.ToString('yyyy-MM-dd')}});
board=(Get-CimInstance Win32_BaseBoard|Select-Object -First 1 Manufacturer,Product,Version,SerialNumber);
cpu=@(Get-CimInstance Win32_Processor|Select-Object Name,SocketDesignation,NumberOfCores,NumberOfLogicalProcessors,MaxClockSpeed,L2CacheSize,L3CacheSize,ProcessorId);
ram=@(Get-CimInstance Win32_PhysicalMemory|Select-Object Manufacturer,PartNumber,SerialNumber,@{n='Cap';e={[double]$_.Capacity}},Speed,ConfiguredClockSpeed,SMBIOSMemoryType,DeviceLocator);
gpu=@(Get-CimInstance Win32_VideoController|Select-Object Name,DriverVersion,VideoProcessor,PNPDeviceID);
vbios=@(Get-ChildItem 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}'|Get-ItemProperty|Where-Object {$_.DriverDesc}|Select-Object DriverDesc,@{n='Bios';e={$b=$_.'HardwareInformation.BiosString';if($b -is [byte[]]){[Text.Encoding]::Unicode.GetString($b)}else{"$b"}}},@{n='Mem';e={[double]$_.'HardwareInformation.qwMemorySize'}});
mon=@(Get-CimInstance -Namespace root/wmi WmiMonitorID|Select-Object @{n='Name';e={-join($_.UserFriendlyName|Where-Object {$_}|ForEach-Object {[char]$_})}},@{n='Maker';e={-join($_.ManufacturerName|Where-Object {$_}|ForEach-Object {[char]$_})}},@{n='Serial';e={-join($_.SerialNumberID|Where-Object {$_}|ForEach-Object {[char]$_})}},YearOfManufacture);
wifi=@(Get-NetAdapter -Physical|Select-Object InterfaceDescription,MacAddress,DriverVersionString,LinkSpeed);
sb="$(Confirm-SecureBootUEFI)"
}"#;

fn ram_type(code: f64) -> &'static str {
    match code as i64 {
        20 => "DDR",
        21 => "DDR2",
        24 => "DDR3",
        26 => "DDR4",
        30 => "LPDDR4",
        34 => "DDR5",
        35 => "LPDDR5",
        _ => "?",
    }
}

pub fn hardware(v: &Value) -> Section {
    let mut s = Section::new("hardware", "Паспорт железа");
    let g = s.group("Устройство");
    put(g, "Производитель", &v["cs"]["Manufacturer"]);
    put(g, "Модель", &v["cs"]["Model"]);
    put(g, "Артикул (SKU)", &v["cs"]["SystemSKUNumber"]);
    put(g, "Серийный номер", &v["bios"]["SerialNumber"]);

    let g = s.group("Материнская плата и BIOS");
    let b = &v["board"];
    put(g, "Производитель платы", &b["Manufacturer"]);
    put(g, "Плата", &b["Product"]);
    put(g, "Ревизия", &b["Version"]);
    put(g, "Серийный номер платы", &b["SerialNumber"]);
    put(g, "BIOS", &v["bios"]["SMBIOSBIOSVersion"]);
    put(g, "Производитель BIOS", &v["bios"]["Manufacturer"]);
    put(g, "Дата BIOS", &v["bios"]["Date"]);
    match v["sb"].as_str() {
        Some("True") => _ = g.row("Secure Boot", "включён"),
        Some("False") => _ = g.row("Secure Boot", "выключен"),
        _ => {}
    }

    for c in arr(&v["cpu"]) {
        let g = s.group("Процессор (SoC)");
        put(g, "Чип", &c["Name"]);
        put(g, "Сокет", &c["SocketDesignation"]);
        if let (Some(a), Some(b)) = (
            num(&c["NumberOfCores"]),
            num(&c["NumberOfLogicalProcessors"]),
        ) {
            g.row("Ядра / потоки", format!("{a} / {b}"));
        }
        if let Some(m) = num(&c["MaxClockSpeed"]) {
            g.row("Базовая частота", format!("{m} МГц"));
        }
        for (k, n) in [("L2CacheSize", "Кэш L2"), ("L3CacheSize", "Кэш L3")] {
            if let Some(x) = num(&c[k]).filter(|x| *x > 0.0) {
                g.row(n, util::bytes(x as u64 * 1024));
            }
        }
        put(g, "ID", &c["ProcessorId"]);
    }

    let ram = arr(&v["ram"]);
    if !ram.is_empty() {
        let total: f64 = ram.iter().filter_map(|m| num(&m["Cap"])).sum();
        let mut slow = vec![];
        let g = s.group("Оперативная память");
        g.row("Объём", util::bytes(total as u64));
        for m in ram {
            let (rated, now) = (num(&m["Speed"]), num(&m["ConfiguredClockSpeed"]));
            let slot = txt(&m["DeviceLocator"]).unwrap_or("слот".into());
            let parts = [
                num(&m["Cap"]).map(|c| util::bytes(c as u64)),
                num(&m["SMBIOSMemoryType"]).map(|t| ram_type(t).to_string()),
                now.or(rated).map(|x| format!("{x} МГц")),
                txt(&m["Manufacturer"]),
                txt(&m["PartNumber"]),
                txt(&m["SerialNumber"]).map(|x| format!("S/N {x}")),
            ];
            g.row(
                &slot,
                parts.into_iter().flatten().collect::<Vec<_>>().join(", "),
            );
            if let (Some(r), Some(n)) = (rated, now)
                && n > 0.0
                && n < r * 0.9
            {
                slow.push(format!("{slot}: {n} из {r} МГц"));
            }
        }
        if !slow.is_empty() {
            s.find(
                Level::Info,
                "Память работает медленнее своей частоты",
                format!(
                    "{}. Обычно не включён профиль XMP/EXPO в BIOS.",
                    slow.join("; ")
                ),
            );
        }
    }

    let vb = arr(&v["vbios"]);
    for c in arr(&v["gpu"]) {
        let g = s.group("Графика");
        put(g, "GPU", &c["Name"]);
        put(g, "Чип GPU", &c["VideoProcessor"]);
        put(g, "Версия драйвера", &c["DriverVersion"]);
        if let Some(x) = vb.iter().find(|x| x["DriverDesc"] == c["Name"]) {
            put(g, "Версия VBIOS", &x["Bios"]);
            if let Some(m) = num(&x["Mem"]).filter(|m| *m > 0.0) {
                g.row("Видеопамять", util::bytes(m as u64));
            }
        }
        put(g, "PCI ID", &c["PNPDeviceID"]);
    }
    for m in arr(&v["mon"]) {
        let g = s.group("Дисплей");
        put(g, "Название", &m["Name"]);
        put(g, "Производитель панели", &m["Maker"]);
        put(g, "Серийный номер панели", &m["Serial"]);
        put(g, "Год выпуска", &m["YearOfManufacture"]);
    }
    let net = arr(&v["wifi"]);
    if !net.is_empty() {
        let g = s.group("Сетевые адаптеры");
        for n in net {
            let parts = [
                txt(&n["LinkSpeed"]),
                txt(&n["MacAddress"]),
                txt(&n["DriverVersionString"]).map(|d| format!("драйвер {d}")),
            ];
            g.row(
                txt(&n["InterfaceDescription"]).unwrap_or_default(),
                parts.into_iter().flatten().collect::<Vec<_>>().join(", "),
            );
        }
    }
    s.groups.retain(|g| !g.rows.is_empty());
    s
}

pub const STORAGE: &str = r#"@{
admin=([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator);
disks=@(Get-PhysicalDisk|ForEach-Object{$d=$_;$r=$null;$r=$d|Get-StorageReliabilityCounter;[pscustomobject]@{Id="$($d.DeviceId)";Name=$d.FriendlyName;Serial=$d.SerialNumber;Fw=$d.FirmwareVersion;Media="$($d.MediaType)";Bus="$($d.BusType)";Size=[double]$d.Size;Health="$($d.HealthStatus)";Op="$($d.OperationalStatus)";Wear=$r.Wear;Temp=$r.Temperature;TempMax=$r.TemperatureMax;Poh=$r.PowerOnHours;Starts=$r.StartStopCycleCount;Re=$r.ReadErrorsUncorrected;We=$r.WriteErrorsUncorrected}});
predict=@(Get-CimInstance -Namespace root/wmi MSStorageDriver_FailurePredictStatus|Where-Object {$_.PredictFailure}|ForEach-Object {$_.InstanceName});
events=@(Get-WinEvent -FilterHashtable @{LogName='System';ProviderName='disk','Ntfs','Microsoft-Windows-Ntfs','stornvme','storahci';Level=1,2,3;StartTime=(Get-Date).AddDays(-30)} -MaxEvents 500|Group-Object ProviderName,Id,{[regex]::Match("$($_.Message)",'Harddisk[0-9]+').Value}|ForEach-Object {[pscustomobject]@{Name=$_.Name;Count=$_.Count;Msg=$_.Group[0].Message}})
}"#;

pub fn storage(v: &Value, s: &mut Section) {
    let mut hidden = false;
    if arr(&v["disks"]).is_empty() {
        s.unread("Windows не показала ни одного накопителя");
    }
    for d in arr(&v["disks"]) {
        let name = txt(&d["Name"]).unwrap_or("Накопитель".into());
        let health = txt(&d["Health"]).unwrap_or_default();
        let hl = match health.as_str() {
            "Healthy" => Level::Ok,
            "Warning" => Level::Warn,
            "Unhealthy" => Level::Crit,
            _ => Level::Info,
        };
        let g = s.group(format!("Накопитель: {name}"));
        let ru = match health.as_str() {
            "Healthy" => "исправен",
            "Warning" => "предупреждение",
            "Unhealthy" => "неисправен",
            x => x,
        };
        g.row_lvl("Состояние по данным Windows", ru, hl);
        if let Some(x) = num(&d["Size"]) {
            g.row("Объём", util::bytes_dec(x as u128));
        }
        put(g, "Тип", &d["Media"]);
        put(g, "Шина", &d["Bus"]);
        put(g, "Прошивка", &d["Fw"]);
        put(g, "Серийный номер", &d["Serial"]);

        let usb = d["Bus"] == "USB";
        let wear = num(&d["Wear"]).filter(|w| !usb || *w > 0.0);
        let temp = num(&d["Temp"]).filter(|t| *t > 0.0);
        let errors = num(&d["Re"]).unwrap_or(0.0) + num(&d["We"]).unwrap_or(0.0);
        if wear.is_none() && temp.is_none() && !usb {
            hidden = true;
        }
        let wl = match wear {
            Some(w) if w >= 90.0 => Level::Crit,
            Some(w) if w >= 70.0 => Level::Warn,
            _ => Level::Ok,
        };
        if let Some(w) = wear {
            g.row_lvl("Износ (по данным Windows)", format!("{w}%"), wl);
        }
        if let Some(t) = temp {
            g.row_lvl(
                "Температура",
                format!("{t} °C"),
                if t >= 70.0 { Level::Warn } else { Level::Ok },
            );
        }
        if let Some(h) = num(&d["Poh"]) {
            g.row("Часов работы", h);
        }
        if let Some(h) = num(&d["Starts"]) {
            g.row("Включений", h);
        }
        g.row_lvl(
            "Неисправимых ошибок",
            errors,
            if errors > 0.0 { Level::Crit } else { Level::Ok },
        );
        if hl >= Level::Warn {
            s.find(
                hl,
                format!("{name}: диск неисправен по данным Windows"),
                "Сразу сделайте резервную копию. Накопитель под замену.",
            );
        }
        if wl >= Level::Warn {
            s.find(
                wl,
                format!("{name}: износ {}%", wear.unwrap_or(0.0)),
                "Накопитель исчерпал большую часть ресурса записи. Сделайте резервную копию.",
            );
        }
        if errors > 0.0 {
            s.find(
                Level::Crit,
                format!("{name}: {errors} ошибок носителя"),
                "Неисправимые ошибки чтения или записи. Проверьте резервные копии.",
            );
        }
    }
    let p = arr(&v["predict"]);
    if !p.is_empty() {
        s.find(
            Level::Crit,
            "SMART предсказывает отказ: накопитель неисправен",
            p.iter()
                .filter_map(|x| txt(x))
                .collect::<Vec<_>>()
                .join(", "),
        );
    }
    let ev = arr(&v["events"]);
    let (mut total, mut outer) = (0.0, 0.0);
    if !ev.is_empty() {
        let g = s.group("Ошибки в журнале за 30 дней");
        let mut lines = vec![];
        for e in &ev {
            let msg: String = txt(&e["Msg"])
                .unwrap_or_default()
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(140)
                .collect();
            let key = format!(
                "{} x{}",
                txt(&e["Name"]).unwrap_or_default(),
                num(&e["Count"]).unwrap_or(0.0)
            );

            let disk: Option<String> = msg
                .split("Harddisk")
                .nth(1)
                .map(|t| t.chars().take_while(char::is_ascii_digit).collect());
            let inner = disk.is_none_or(|n| {
                arr(&v["disks"])
                    .iter()
                    .any(|d| txt(&d["Id"]) == Some(n.clone()) && d["Bus"] != "USB")
            });
            let n = num(&e["Count"]).unwrap_or(0.0);
            g.row_lvl(&key, &msg, if inner { Level::Warn } else { Level::Info });
            if inner {
                total += n;
                lines.push(key);
            } else {
                outer += n;
            }
        }
        if outer > 0.0 {
            s.find(
                Level::Info,
                format!("Ошибки съёмного накопителя: {outer}"),
                "Обычно это флешка, вынутая без отключения. Если флешку так не вынимали, проверьте её.",
            );
        }
        if total > 0.0 {
            s.find(
                Level::Warn,
                format!("Ошибки диска в журнале: {total}"),
                format!(
                    "{}. Проверьте кабель и разъём накопителя, затем сам накопитель.",
                    lines.join("; ")
                ),
            );
        }
    }
    if hidden && v["admin"] == Value::Bool(false) {
        s.find(
            Level::Info,
            "Подробный SMART виден только администратору",
            "Запустите Iris от имени администратора, чтобы увидеть износ, температуру и наработку.",
        );
    }
}

pub const CRASHES: &str = r#"@{
bsod=@(Get-WinEvent -FilterHashtable @{LogName='System';ProviderName='Microsoft-Windows-WER-SystemErrorReporting';Id=1001;StartTime=(Get-Date).AddDays(-30)} -MaxEvents 50|ForEach-Object {[pscustomobject]@{T=$_.TimeCreated.ToString('yyyy-MM-dd HH:mm');M=$_.Message}});
power=@(Get-WinEvent -FilterHashtable @{LogName='System';ProviderName='Microsoft-Windows-Kernel-Power';Id=41;StartTime=(Get-Date).AddDays(-30)} -MaxEvents 50|ForEach-Object {[pscustomobject]@{T=$_.TimeCreated.ToString('yyyy-MM-dd HH:mm');Code="$($_.Properties[0].Value)"}});
whea=@(Get-WinEvent -FilterHashtable @{LogName='System';ProviderName='Microsoft-Windows-WHEA-Logger';StartTime=(Get-Date).AddDays(-30)} -MaxEvents 200|ForEach-Object {[pscustomobject]@{T=$_.TimeCreated.ToString('yyyy-MM-dd HH:mm');L=[int]$_.Level;Id=$_.Id;M=$_.Message}});
tdr=@(Get-WinEvent -FilterHashtable @{LogName='System';ProviderName='Display';Id=4101;StartTime=(Get-Date).AddDays(-30)} -MaxEvents 50|ForEach-Object {$_.TimeCreated.ToString('yyyy-MM-dd HH:mm')});
app=@(Get-WinEvent -FilterHashtable @{LogName='Application';ProviderName='Application Error';Id=1000;StartTime=(Get-Date).AddDays(-30)} -MaxEvents 300|ForEach-Object {[pscustomobject]@{T=$_.TimeCreated.ToString('yyyy-MM-dd HH:mm');App="$($_.Properties[0].Value)";Mod="$($_.Properties[3].Value)";Code="$($_.Properties[6].Value)"}});
hang=@(Get-WinEvent -FilterHashtable @{LogName='Application';ProviderName='Application Hang';Id=1002;StartTime=(Get-Date).AddDays(-30)} -MaxEvents 300|ForEach-Object {[pscustomobject]@{T=$_.TimeCreated.ToString('yyyy-MM-dd HH:mm');App="$($_.Properties[0].Value)"}});
dumps=@(Get-ChildItem "$env:SystemRoot\Minidump\*.dmp").Count
}"#;

fn bugcheck(code: u64) -> (&'static str, &'static str) {
    match code {
        0x0A | 0xD1 => ("IRQL_NOT_LESS_OR_EQUAL", "драйвер"),
        0x1A | 0x4E | 0x50 => ("ошибка памяти", "оперативная память"),
        0x1E | 0x3B | 0x7E => (
            "сбой драйвера или системы",
            "драйвер или оперативная память",
        ),
        0x24 | 0x7A | 0x7B | 0x77 => ("ошибка диска", "накопитель и его кабель"),
        0x9F => (
            "DRIVER_POWER_STATE_FAILURE",
            "драйвер, который не уходит в сон",
        ),
        0xEF => ("CRITICAL_PROCESS_DIED", "системные файлы или накопитель"),
        0x101 | 0x9C | 0x124 => (
            "аппаратная ошибка (WHEA)",
            "процессор, память, питание, разгон",
        ),
        0x116 | 0x117 | 0x119 => ("сбой видеокарты", "видеокарта и её драйвер"),
        0x133 => (
            "DPC_WATCHDOG_VIOLATION",
            "драйвер накопителя или прошивка SSD",
        ),
        0x139 => ("повреждение ядра", "драйвер или оперативная память"),
        _ => ("", "драйверы и оперативная память"),
    }
}

fn first_hex(s: &str) -> Option<u64> {
    let t = &s[s.find("0x")? + 2..];
    let end = t.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(t.len());
    u64::from_str_radix(&t[..end], 16).ok()
}

pub fn crashes(v: &Value) -> Section {
    let mut s = Section::new("crashes", "Сбои и паники");
    let list = |k: &str| arr(&v[k]);
    let (bsod, power, tdr, app, hang) = (
        list("bsod"),
        list("power"),
        list("tdr"),
        list("app"),
        list("hang"),
    );

    let whea: Vec<_> = list("whea")
        .into_iter()
        .filter(|w| num(&w["L"]).is_some_and(|l| (1.0..=3.0).contains(&l)))
        .collect();
    let g = s.group("За 30 дней");
    let lvl = |n: usize, l: Level| if n > 0 { l } else { Level::Ok };
    g.row_lvl(
        "Синие экраны (BSOD)",
        bsod.len(),
        lvl(bsod.len(), Level::Crit),
    );
    g.row_lvl(
        "Аварийные выключения",
        power.len(),
        lvl(power.len(), Level::Warn),
    );
    g.row_lvl(
        "Аппаратные ошибки (WHEA)",
        whea.len(),
        lvl(whea.len(), Level::Warn),
    );
    g.row_lvl("Сбои видеодрайвера", tdr.len(), lvl(tdr.len(), Level::Warn));
    g.row("Падения программ", app.len());
    g.row("Зависания программ", hang.len());
    if let Some(n) = num(&v["dumps"]) {
        g.row("Файлов минидампа", n);
    }

    if !bsod.is_empty() {
        let mut codes: std::collections::BTreeMap<u64, u32> = Default::default();
        let g = s.group("Синие экраны");
        for b in &bsod {
            let m = txt(&b["M"]).unwrap_or_default();
            let Some(code) = first_hex(&m) else { continue };
            *codes.entry(code).or_default() += 1;
            let (name, look) = bugcheck(code);
            g.row_lvl(
                txt(&b["T"]).unwrap_or_default(),
                format!("0x{code:X} {name}, проверить: {look}"),
                Level::Crit,
            );
        }
        let d: Vec<String> = codes
            .iter()
            .map(|(c, n)| format!("0x{c:X} ({n}): проверить {}", bugcheck(*c).1))
            .collect();
        s.find(
            Level::Crit,
            format!(
                "{} за 30 дней",
                util::plural(
                    bsod.len() as u64,
                    "синий экран",
                    "синих экрана",
                    "синих экранов"
                )
            ),
            d.join("; "),
        );
    }

    let cut = power
        .iter()
        .filter(|p| txt(&p["Code"]).is_none_or(|c| c == "0"))
        .count();
    if cut > 0 {
        s.find(
            Level::Warn,
            format!("Аварийных выключений: {cut}"),
            "Компьютер выключился без завершения работы: пропало питание, перегрев, зависание или удержание кнопки.",
        );
    }
    if !whea.is_empty() {
        let hard = whea.iter().any(|w| num(&w["L"]).is_some_and(|l| l < 3.0));
        s.find(
            if hard { Level::Crit } else { Level::Warn },
            format!("Аппаратных ошибок (WHEA): {}", whea.len()),
            txt(&whea[0]["M"])
                .unwrap_or_default()
                .lines()
                .next()
                .unwrap_or("")
                .to_string(),
        );
    }
    if !tdr.is_empty() {
        s.find(
            Level::Warn,
            format!("Видеодрайвер переставал отвечать: {}", tdr.len()),
            "Проверьте температуру видеокарты, её питание и драйвер.",
        );
    }
    for (list, verb) in [(&app, "падал"), (&hang, "зависал")] {
        let mut by: std::collections::BTreeMap<String, Vec<&Value>> = Default::default();
        for a in list {
            by.entry(txt(&a["App"]).unwrap_or("?".into()))
                .or_default()
                .push(a);
        }
        let mut by: Vec<_> = by.into_iter().collect();
        by.sort_by_key(|x| std::cmp::Reverse(x.1.len()));
        if !by.is_empty() {
            let g = s.group(if verb == "падал" {
                "Падения программ"
            } else {
                "Зависания программ"
            });
            for (n, l) in by.iter().take(12) {
                let m = txt(&l[0]["Mod"])
                    .map(|m| format!(", модуль {m}"))
                    .unwrap_or_default();
                let c = txt(&l[0]["Code"])
                    .map(|c| format!(", код {c}"))
                    .unwrap_or_default();
                g.row(
                    n,
                    format!(
                        "{} раз, последний {}{m}{c}",
                        l.len(),
                        txt(&l[0]["T"]).unwrap_or_default()
                    ),
                );
            }
        }

        for (n, l) in by
            .iter()
            .filter(|x| !x.0.eq_ignore_ascii_case("iris.exe"))
            .take(5)
        {
            s.find(
                if l.len() >= 3 {
                    Level::Warn
                } else {
                    Level::Info
                },
                format!(
                    "{n} {verb} {}",
                    util::plural(l.len() as u64, "раз", "раза", "раз")
                ),
                txt(&l[0]["Mod"])
                    .map(|m| format!("Сбойный модуль: {m}"))
                    .unwrap_or_default(),
            );
        }
    }
    s
}

pub const POWER: &str = r#"@{
bat=@(Get-CimInstance Win32_Battery|Select-Object Name,EstimatedChargeRemaining,BatteryStatus,EstimatedRunTime);
design=@(Get-CimInstance -Namespace root/wmi BatteryStaticData|Select-Object DesignedCapacity,ManufactureName,SerialNumber,DeviceName);
full=@(Get-CimInstance -Namespace root/wmi BatteryFullChargedCapacity|Select-Object FullChargedCapacity);
cyc=@(Get-CimInstance -Namespace root/wmi BatteryCycleCount|Select-Object CycleCount);
now=@(Get-CimInstance -Namespace root/wmi BatteryStatus|Select-Object PowerOnline,Charging,ChargeRate,DischargeRate,Voltage,RemainingCapacity);
therm=@(Get-CimInstance Win32_PerfFormattedData_Counters_ThermalZoneInformation|Select-Object Name,HighPrecisionTemperature,Temperature,ThrottleReasons,PercentPassiveLimit);
plan="$((Get-CimInstance -Namespace root/cimv2/power Win32_PowerPlan|Where-Object {$_.IsActive}).ElementName)"
}"#;

pub fn power(v: &Value) -> Section {
    let mut s = Section::new("power", "Тепло и питание");
    let mut hot = vec![];
    let g = s.group("Температуры (сводка)");
    for t in arr(&v["therm"]) {
        let c = num(&t["HighPrecisionTemperature"])
            .filter(|x| *x > 0.0)
            .map(|x| x / 10.0)
            .or(num(&t["Temperature"]).filter(|x| *x > 0.0))
            .map(|k| k - 273.15);
        let Some(c) = c.filter(|c| (1.0..130.0).contains(c)) else {
            continue;
        };
        let name = txt(&t["Name"]).unwrap_or("зона".into());
        let name = format!("Датчик платы {}", name.rsplit('.').next().unwrap_or(&name));
        let l = if c >= 95.0 {
            Level::Crit
        } else if c >= 85.0 {
            Level::Warn
        } else {
            Level::Ok
        };
        g.row_lvl(&name, format!("{c:.1} °C"), l);
        if l >= Level::Warn {
            hot.push((l, format!("{name}: {c:.0} °C")));
        }
        if num(&t["ThrottleReasons"]).is_some_and(|x| x > 0.0) {
            g.row_lvl("Троттлинг", "идёт, частоты снижены", Level::Warn);
            hot.push((Level::Warn, "Тепловое давление: идёт троттлинг".into()));
        }
    }
    if !g.rows.is_empty() {
        g.row(
            "Что это",
            "датчики платы (ACPI), температуру ядер процессора Windows не отдаёт",
        );
    }
    if g.rows.is_empty() {
        g.row(
            "Датчики",
            "Windows не отдаёт температуры на этом компьютере",
        );
    }
    for (l, t) in hot {
        s.find(
            l,
            t,
            "Почистите охлаждение, проверьте вентиляторы и термопасту.",
        );
    }

    let first = |k: &str| arr(&v[k]).first().copied().cloned().unwrap_or(Value::Null);
    let (bat, design, full, cyc, now) = (
        first("bat"),
        first("design"),
        first("full"),
        first("cyc"),
        first("now"),
    );
    let g = s.group("Батарея");
    if bat.is_null() && full.is_null() {
        g.row("Состояние", "батареи нет (настольный компьютер)");
    } else {
        if let Some(c) = num(&bat["EstimatedChargeRemaining"]) {
            g.row("Заряд", format!("{c}%"));
        }
        let online = now["PowerOnline"].as_bool().unwrap_or(false);
        let charging = now["Charging"].as_bool().unwrap_or(false);
        g.row(
            "Состояние",
            if charging {
                "заряжается"
            } else if online {
                "от сети"
            } else {
                "работает от батареи"
            },
        );
        let (d, f) = (
            num(&design["DesignedCapacity"]),
            num(&full["FullChargedCapacity"]),
        );
        if let (Some(d), Some(f)) = (d.filter(|x| *x > 0.0), f.filter(|x| *x > 0.0)) {
            let h = f / d * 100.0;
            let l = if h < 60.0 {
                Level::Crit
            } else if h < 80.0 {
                Level::Warn
            } else {
                Level::Ok
            };
            g.row_lvl(
                "Здоровье (фактическая ёмкость)",
                format!("{h:.1}%  ({:.1} из {:.1} Вт·ч)", f / 1000.0, d / 1000.0),
                l,
            );
            g.row("Полная ёмкость", format!("{:.1} Вт·ч", f / 1000.0));
            if l >= Level::Warn {
                s.find(
                    l,
                    format!("Батарея изношена: {h:.0}%"),
                    "Ёмкость заметно ниже расчётной, батарею пора менять.",
                );
            }
        }
        let g = s.groups.last_mut().unwrap();
        if let Some(c) = num(&cyc["CycleCount"]).filter(|c| *c > 0.0) {
            g.row("Циклы", c);
        }
        if let Some(x) = num(&now["Voltage"]).filter(|x| *x > 0.0) {
            g.row("Напряжение", format!("{:.2} В", x / 1000.0));
        }
        let (out, inp) = (
            num(&now["DischargeRate"]).unwrap_or(0.0),
            num(&now["ChargeRate"]).unwrap_or(0.0),
        );
        if out > 0.0 {
            g.row(
                "Ток / мощность",
                format!("-{:.1} Вт (разряд)", out / 1000.0),
            );
        } else if inp > 0.0 {
            g.row("Ток / мощность", format!("+{:.1} Вт (заряд)", inp / 1000.0));
        }
        put(g, "Производитель", &design["ManufactureName"]);
        put(g, "Модель", &design["DeviceName"]);
        put(g, "Серийный номер", &design["SerialNumber"]);
    }
    let g = s.group("Питание");
    put(g, "Схема", &v["plan"]);
    s.groups.retain(|g| !g.rows.is_empty());
    s
}

pub const SLEEP: &str = r#"@{
wake=@(Get-WinEvent -FilterHashtable @{LogName='System';ProviderName='Microsoft-Windows-Power-Troubleshooter';Id=1;StartTime=(Get-Date).AddDays(-7)} -MaxEvents 300|ForEach-Object {$x=[xml]$_.ToXml();$n=@{};$x.Event.EventData.Data|ForEach-Object {$n[$_.Name]=$_.'#text'};[pscustomobject]@{T=$_.TimeCreated.ToString('yyyy-MM-dd HH:mm');Src="$($n['WakeSourceText'])";Kind="$($n['WakeSourceType'])"}});
sleeps=@(Get-WinEvent -FilterHashtable @{LogName='System';ProviderName='Microsoft-Windows-Kernel-Power';Id=42;StartTime=(Get-Date).AddDays(-7)} -MaxEvents 1000).Count;
fast="$((Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Power').HiberbootEnabled)"
}"#;

pub fn sleep(v: &Value) -> Section {
    let mut s = Section::new("sleep", "Сон и пробуждения");
    let wake = arr(&v["wake"]);
    let g = s.group("За последние 7 дней");
    g.row("Засыпаний", num(&v["sleeps"]).unwrap_or(0.0));
    g.row("Пробуждений", wake.len());
    match v["fast"].as_str() {
        Some("1") => _ = g.row("Быстрый запуск", "включён"),
        Some("0") => _ = g.row("Быстрый запуск", "выключен"),
        _ => {}
    }
    let mut by: std::collections::BTreeMap<String, u32> = Default::default();
    for w in &wake {
        let kind = match txt(&w["Kind"]).as_deref() {
            Some("1") => "кнопка питания",
            Some("3") => "возврат из S4",
            Some("4") => "крышка",
            Some("5") => "устройство",
            Some("6") => "таймер",
            _ => "причина неизвестна",
        };
        let name = match txt(&w["Src"]) {
            Some(x) => format!("{kind}: {x}"),
            None => kind.to_string(),
        };
        *by.entry(name).or_default() += 1;
    }
    if !by.is_empty() {
        let mut by: Vec<_> = by.into_iter().collect();
        by.sort_by_key(|x| std::cmp::Reverse(x.1));
        let g = s.group("Почему просыпался");
        for (n, c) in by.iter().take(10) {
            g.row(n, c);
        }
    }
    s
}

pub const STARTUP: &str = r#"@{
dev=@(Get-CimInstance Win32_PnPEntity|Where-Object {$_.ConfigManagerErrorCode -ne 0}|Select-Object Name,DeviceID,ConfigManagerErrorCode);
run=@(Get-CimInstance Win32_StartupCommand|Select-Object Name,Command,Location,User);
svc=@(Get-CimInstance Win32_Service|Where-Object {$_.StartMode -eq 'Auto' -and $_.State -ne 'Running' -and $_.ExitCode -ne 0 -and $_.ExitCode -ne 1077}|Select-Object Name,DisplayName,ExitCode);
unsigned=@(Get-CimInstance Win32_PnPSignedDriver|Where-Object {$_.IsSigned -eq $false -and $_.DeviceName}|Select-Object DeviceName,DriverVersion,DriverProviderName)
}"#;

fn device_error(code: i64) -> &'static str {
    match code {
        1 => "не настроено",
        10 => "не запускается",
        12 => "не хватает ресурсов",
        14 => "нужна перезагрузка",
        18 | 28 => "нет драйвера",
        22 => "отключено",
        31 | 32 | 39 => "драйвер не загружается",
        43 => "сообщило о сбое (часто неисправно железо)",
        24 => "не найдено",
        45 => "сейчас не подключено",
        52 => "драйвер без подписи",
        _ => "ошибка",
    }
}

pub fn exe_path(cmd: &str) -> Option<String> {
    let c = cmd.trim();
    let p = match c.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?.to_string(),
        None => {
            let low = c.to_lowercase();
            let i = low.find(".exe")?;
            c.get(..i + 4)?.to_string()
        }
    };
    (p.len() > 3 && p.as_bytes()[1] == b':').then_some(p)
}

pub fn startup(v: &Value, exists: &dyn Fn(&str) -> bool) -> Section {
    let mut s = Section::new("startup", "Драйверы и автозапуск");
    let dev: Vec<_> = arr(&v["dev"]);
    let g = s.group("Устройства с ошибками");
    let mut bad = vec![];
    for d in &dev {
        let code = num(&d["ConfigManagerErrorCode"]).unwrap_or(0.0) as i64;
        let name = txt(&d["Name"])
            .or(txt(&d["DeviceID"]))
            .unwrap_or("Неизвестное устройство".into());

        let l = if matches!(code, 22 | 45) || (code == 24 && name.contains("PS/2")) {
            Level::Info
        } else {
            Level::Warn
        };
        g.row_lvl(&name, format!("{} (код {code})", device_error(code)), l);
        if l == Level::Warn {
            bad.push(format!("{name}: {}", device_error(code)));
        }
    }
    if g.rows.is_empty() {
        g.row("Нет", "-");
    }
    if !bad.is_empty() {
        s.find(
            Level::Warn,
            format!("Устройств с ошибкой драйвера: {}", bad.len()),
            bad.join("; "),
        );
    }

    let mut lost = vec![];
    let g = s.group("Автозапуск");
    for r in arr(&v["run"]) {
        let name = txt(&r["Name"]).unwrap_or_default();
        let cmd = txt(&r["Command"]).unwrap_or_default();
        let gone = exe_path(&cmd).is_some_and(|p| !exists(&p));
        g.row_lvl(
            &name,
            if gone {
                format!("{cmd} (ПРОГРАММА ОТСУТСТВУЕТ)")
            } else {
                cmd
            },
            if gone { Level::Warn } else { Level::Ok },
        );
        if gone {
            lost.push(name);
        }
    }
    if !lost.is_empty() {
        s.find(
            Level::Warn,
            format!("Осиротевших элементов автозапуска: {}", lost.len()),
            format!("Программа удалена, а запись осталась: {}", lost.join(", ")),
        );
    }

    let svc = arr(&v["svc"]);
    if !svc.is_empty() {
        let g = s.group("Службы с ошибкой");
        let mut names = vec![];
        for x in &svc {
            let n = txt(&x["DisplayName"]).unwrap_or_default();
            g.row_lvl(
                &n,
                format!("код {}", num(&x["ExitCode"]).unwrap_or(0.0)),
                Level::Info,
            );
            names.push(n);
        }
        s.find(
            Level::Info,
            format!("Службы завершаются с ошибкой: {}", names.len()),
            names.join(", "),
        );
    }
    let un = arr(&v["unsigned"]);
    if !un.is_empty() {
        let g = s.group("Драйверы без подписи");
        for u in un {
            g.row(
                txt(&u["DeviceName"]).unwrap_or_default(),
                format!(
                    "{} {}",
                    txt(&u["DriverProviderName"]).unwrap_or_default(),
                    txt(&u["DriverVersion"]).unwrap_or_default()
                ),
            );
        }
    }
    s.groups.retain(|g| !g.rows.is_empty());
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn val(s: &Section, key: &str) -> String {
        s.groups
            .iter()
            .flat_map(|g| &g.rows)
            .find(|r| r.key == key)
            .unwrap_or_else(|| panic!("нет {key}"))
            .value
            .clone()
    }

    #[test]
    fn scripts_are_split_into_safe_lines() {
        for (name, sc, keys) in [
            ("hw", HARDWARE, 10),
            ("st", STORAGE, 4),
            ("cr", CRASHES, 7),
            ("pw", POWER, 7),
            ("sl", SLEEP, 3),
            ("su", STARTUP, 4),
        ] {
            let w = wrap(sc);
            assert_eq!(w.matches("try{$o[").count(), keys, "{name}");

            for (a, b) in [('{', '}'), ('(', ')'), ('[', ']')] {
                assert_eq!(w.matches(a).count(), w.matches(b).count(), "{name} {a}{b}");
            }
            assert_eq!(w.matches('"').count() % 2, 0, "{name}");
            assert!(encode(&w).len() < 30_000, "{name}: слишком длинная команда");
        }
        assert_eq!(encode("dir"), "ZABpAHIA");
    }

    #[test]
    fn hardware_reads_single_objects_and_hides_junk() {
        let s = hardware(&json!({
            "cs": {"Manufacturer": "LENOVO", "Model": "20XW"},
            "bios": {"SerialNumber": "To be filled by O.E.M.", "SMBIOSBIOSVersion": "N32ET75W"},
            "cpu": [{"Name": "Intel i7", "NumberOfCores": 4, "NumberOfLogicalProcessors": 8, "L3CacheSize": 12288}],
            "ram": {"Cap": 17179869184.0, "Speed": 6400, "ConfiguredClockSpeed": 4800, "SMBIOSMemoryType": 34, "DeviceLocator": "DIMM 0", "Manufacturer": "Samsung"},
            "gpu": [{"Name": "RTX 3060"}],
            "vbios": [{"DriverDesc": "RTX 3060", "Bios": "94.06.2f", "Mem": 12884901888.0}]
        }));
        assert_eq!(val(&s, "Объём"), "16.0 ГБ");
        assert!(val(&s, "DIMM 0").contains("DDR5, 4800 МГц, Samsung"));
        assert_eq!(val(&s, "Версия VBIOS"), "94.06.2f");
        assert_eq!(val(&s, "Видеопамять"), "12.0 ГБ");
        assert!(s.groups[0].rows.iter().all(|r| r.key != "Серийный номер"));
        assert!(s.findings[0].detail.contains("XMP"));
    }

    #[test]
    fn storage_flags_bad_disk_and_missing_rights() {
        let mut s = Section::new("storage", "Диски");
        storage(
            &json!({"admin": false, "disks": [
            {"Name": "WD", "Health": "Unhealthy", "Size": 1e12, "Wear": null},
            {"Name": "Samsung", "Health": "Healthy", "Wear": 92, "Temp": 41, "Re": 0, "We": 3}
        ], "events": [{"Name": "disk, 7", "Count": 12, "Msg": "Плохой блок"}]}),
            &mut s,
        );
        let t: Vec<_> = s.findings.iter().map(|f| f.title.as_str()).collect();
        assert!(
            t.contains(&"WD: диск неисправен по данным Windows"),
            "{t:?}"
        );
        assert!(t.contains(&"Samsung: износ 92%"));
        assert!(t.contains(&"Samsung: 3 ошибок носителя"));
        assert!(t.contains(&"Ошибки диска в журнале: 12"));
        assert!(t.iter().any(|x| x.contains("администратору")));
    }

    #[test]
    fn unplugged_flash_drive_is_not_a_disk_fault() {
        let mut s = Section::new("storage", "Диски");
        storage(
            &json!({"admin": true, "disks": [
                {"Id": "0", "Name": "SSD", "Health": "Healthy", "Bus": "SATA", "Wear": 1, "Temp": 40},
                {"Id": "1", "Name": "Flash", "Health": "Healthy", "Bus": "USB", "Wear": 0}
            ], "events": [
                {"Name": "disk, 51", "Count": 12, "Msg": "An error on device \\Device\\Harddisk1\\DR1"},
                {"Name": "disk, 7", "Count": 2, "Msg": "Bad block \\Device\\Harddisk0\\DR0"},
                {"Name": "disk, 51", "Count": 3, "Msg": "An error on device \\Device\\Harddisk5\\DR5"}
            ]}),
            &mut s,
        );
        let t: Vec<_> = s
            .findings
            .iter()
            .map(|f| (f.level, f.title.as_str()))
            .collect();
        assert_eq!(
            t,
            [
                (Level::Info, "Ошибки съёмного накопителя: 15"),
                (Level::Warn, "Ошибки диска в журнале: 2")
            ]
        );
    }

    #[test]
    fn crashes_decode_bugchecks() {
        let s = crashes(&json!({
            "bsod": {"T": "2026-12-01 10:00", "M": "The bugcheck was: 0x0000001a (0x0000000000041790, 0x1)."},
            "power": [{"T": "x", "Code": "0"}, {"T": "y", "Code": "26"}],
            "whea": [{"L": 4, "M": "инфо"}],
            "app": [{"T": "1", "App": "a.exe", "Mod": "m.dll"}, {"T": "2", "App": "a.exe"}, {"T": "3", "App": "a.exe"}],
            "hang": null, "dumps": 1
        }));
        assert_eq!(s.worst(), Level::Crit);
        assert!(s.findings[0].title.starts_with("1 синий экран"));
        assert!(s.findings[0].detail.contains("оперативная память"));
        assert!(
            s.findings
                .iter()
                .any(|f| f.title == "Аварийных выключений: 1")
        );
        assert!(
            s.findings
                .iter()
                .any(|f| f.title == "a.exe падал 3 раза" && f.level == Level::Warn)
        );

        assert!(!s.findings.iter().any(|f| f.title.contains("WHEA")));
    }

    #[test]
    fn clean_windows_has_no_findings() {
        for v in [json!({}), json!(null)] {
            assert!(crashes(&v).findings.is_empty());
            assert!(power(&v).findings.is_empty());
            assert!(sleep(&v).findings.is_empty());
            assert!(startup(&v, &|_| true).findings.is_empty());
        }
    }

    #[test]
    fn power_converts_units() {
        let s = power(&json!({
            "therm": [{"Name": "CPU", "HighPrecisionTemperature": 3632, "ThrottleReasons": 0}, {"Name": "пусто", "Temperature": 0}],
            "bat": [{"EstimatedChargeRemaining": 80}],
            "design": [{"DesignedCapacity": 50000}], "full": [{"FullChargedCapacity": 35000}],
            "now": [{"PowerOnline": false, "Charging": false, "DischargeRate": 9500, "Voltage": 11800}]
        }));
        assert_eq!(val(&s, "Датчик платы CPU"), "90.1 °C");
        assert!(val(&s, "Здоровье (фактическая ёмкость)").starts_with("70.0%"));
        assert_eq!(val(&s, "Ток / мощность"), "-9.5 Вт (разряд)");
        assert!(
            s.findings
                .iter()
                .any(|f| f.title == "Батарея изношена: 70%")
        );
    }

    #[test]
    fn startup_finds_lost_programs_and_bad_devices() {
        let s = startup(
            &json!({
                "dev": [{"Name": "Камера", "ConfigManagerErrorCode": 43}, {"Name": "Порт", "ConfigManagerErrorCode": 22}],
                "run": [{"Name": "Old", "Command": "\"C:\\Old App\\x.exe\" -q"}, {"Name": "Ok", "Command": "C:\\ok.exe"}, {"Name": "Var", "Command": "%windir%\\a.exe"}]
            }),
            &|p| p == "C:\\ok.exe",
        );
        assert!(
            s.findings.iter().any(
                |f| f.title == "Устройств с ошибкой драйвера: 1" && f.detail.contains("железо")
            )
        );
        assert!(
            s.findings
                .iter()
                .any(|f| f.title.ends_with("автозапуска: 1") && f.detail.contains("Old"))
        );
        assert_eq!(
            exe_path("\"C:\\Old App\\x.exe\" -q").unwrap(),
            "C:\\Old App\\x.exe"
        );
        assert_eq!(exe_path("rundll32 x"), None);
    }
}
