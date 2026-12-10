#[allow(unused_imports)]
use crate::model::{Level, Section};

pub fn collect() -> Section {
    #[cfg(target_os = "macos")]
    return mac::collect();
    #[cfg(windows)]
    return match crate::win::ps(crate::win::HARDWARE) {
        Ok(v) => crate::win::hardware(&v),
        Err(e) => {
            let mut s = generic();
            s.unread(e);
            s
        }
    };
    #[cfg(not(any(target_os = "macos", windows)))]
    return generic();
}

#[cfg(not(target_os = "macos"))]
fn generic() -> Section {
    use sysinfo::System;
    let mut s = Section::new("hardware", "Паспорт железа");
    let g = s.group("Общее");
    g.row("Компьютер", System::host_name().unwrap_or_default());
    g.row("ОС", System::long_os_version().unwrap_or_default());
    g.row("Архитектура", System::cpu_arch());
    if let Ok(sys) = System::new_all() {
        if let Some(c) = sys.cpus().first() {
            g.row("Процессор", c.brand());
            g.row("Производитель CPU", c.vendor_id());
        }
        g.row("Логических ядер", sys.cpus().len());
        g.row("ОЗУ", crate::util::bytes(sys.total_memory()));
    }
    #[cfg(not(windows))]
    s.find(
        Level::Info,
        "Детальный паспорт для этой ОС в разработке",
        "Будут: SMBIOS/DMI, SPD модулей памяти, PCI-устройства, VBIOS, контроллеры и NAND накопителей.",
    );
    s
}

#[allow(dead_code)]
pub fn jedec_flash_vendor(id: u8) -> &'static str {
    match id {
        0x98 => "Kioxia (Toshiba)",
        0x45 => "SanDisk / Western Digital",
        0x2C => "Micron",
        0xEC => "Samsung",
        0xAD => "SK hynix",
        0x89 => "Intel / Solidigm",
        0x9B => "YMTC",
        0xC2 => "Macronix",
        0x01 => "Spansion / Infineon",
        0xC8 => "GigaDevice",
        0x92 => "ESMT",
        _ => "неизвестен",
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use crate::macos::iokit;
    use crate::util;
    use serde_json::Value;
    use std::process::Command;

    fn hex_text(v: &Value) -> Option<String> {
        let h = v.as_str()?;
        let bytes: Vec<u8> = (0..h.len() / 2)
            .filter_map(|i| u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).ok())
            .collect();
        let s: String = bytes
            .split(|b| *b == 0)
            .filter(|p| !p.is_empty())
            .map(|p| String::from_utf8_lossy(p).trim().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        (!s.is_empty()).then_some(s)
    }

    fn hex_bytes(v: &Value) -> Vec<u8> {
        let h = v.as_str().unwrap_or("");
        (0..h.len() / 2)
            .filter_map(|i| u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).ok())
            .collect()
    }

    fn system_profiler() -> Value {
        let out = Command::new("system_profiler")
            .args([
                "-json",
                "-detailLevel",
                "full",
                "SPHardwareDataType",
                "SPMemoryDataType",
                "SPDisplaysDataType",
                "SPAirPortDataType",
                "SPBluetoothDataType",
                "SPUSBHostDataType",
                "SPThunderboltDataType",
                "SPPowerDataType",
                "SPCameraDataType",
                "SPAudioDataType",
            ])
            .output();
        out.ok()
            .and_then(|o| serde_json::from_slice(&o.stdout).ok())
            .unwrap_or(Value::Null)
    }

    fn sp_first<'a>(sp: &'a Value, key: &str) -> &'a Value {
        &sp[key][0]
    }

    fn pci_ids(s: &str) -> String {
        let vendors = [
            ("0x14C3", "MediaTek"),
            ("0x14E4", "Broadcom"),
            ("0x8086", "Intel"),
            ("0x168C", "Qualcomm Atheros"),
            ("0x17CB", "Qualcomm"),
            ("0x10EC", "Realtek"),
            ("0x106B", "Apple"),
        ];
        for (id, name) in vendors {
            if s.to_uppercase().contains(&id.to_uppercase()) {
                return format!("{s} - {name}");
            }
        }
        s.to_string()
    }

    fn txt(v: &Value) -> Option<String> {
        match v {
            Value::String(s) if !s.is_empty() => Some(s.trim().replace('\n', ", ")),
            Value::Number(n) => Some(n.to_string()),
            Value::Bool(b) => Some(if *b { "да" } else { "нет" }.into()),
            _ => None,
        }
    }

    pub fn collect() -> Section {
        let mut s = Section::new("hardware", "Паспорт железа");

        let sp_handle = std::thread::spawn(system_profiler);

        let platform = iokit::services("IOPlatformExpertDevice")
            .into_iter()
            .next()
            .map(|p| p.properties())
            .unwrap_or(Value::Null);
        let sp = sp_handle.join().unwrap_or(Value::Null);
        let hw = sp_first(&sp, "SPHardwareDataType");

        let g = s.group("Устройство");
        if let Some(v) = txt(&hw["machine_name"]) {
            g.row("Модель", v);
        }
        if let Some(v) = txt(&hw["machine_model"]) {
            g.row("Идентификатор", v);
        }
        if let Some(v) = txt(&hw["model_number"]) {
            g.row("Номер модели (партномер)", v);
        }
        if let Some(v) = hex_text(&platform["target-type"]) {
            g.row("Плата (target)", v);
        }
        if let Some(v) = hex_text(&platform["compatible"]) {
            g.row("Совместимость", v);
        }
        if let Some(v) = hex_text(&platform["region-info"]) {
            g.row("Регион", v);
        }
        if let Some(v) = txt(&hw["serial_number"]).or(txt(&platform["IOPlatformSerialNumber"])) {
            g.row("Серийный номер", v);
        }
        if let Some(v) = hex_text(&platform["mlb-serial-number"]) {
            g.row("Серийный номер платы (MLB)", v);
        }
        if let Some(v) = txt(&hw["platform_UUID"]) {
            g.row("Hardware UUID", v);
        }
        if let Some(v) = txt(&hw["provisioning_UDID"]) {
            g.row("UDID (ECID)", v);
        }
        if let Some(v) = txt(&hw["activation_lock_status"]) {
            let on = v.contains("enabled");
            g.row_lvl(
                "Блокировка активации",
                if on {
                    "включена"
                } else {
                    "выключена"
                },
                if on { Level::Info } else { Level::Ok },
            );
        }

        let g = s.group("Процессор (SoC)");
        if let Some(v) = txt(&hw["chip_type"]) {
            g.row("Чип", v);
        }
        if let Some(v) = hex_text(&platform["platform-name"]) {
            g.row("Платформа", v);
        }
        if let Some(v) = txt(&hw["number_processors"]) {
            let p: Vec<&str> = v.trim_start_matches("proc ").split(':').collect();
            if p.len() >= 3 {
                g.row(
                    "Ядра (всего / P / E)",
                    format!("{} / {} / {}", p[0], p[1], p[2]),
                );
            }
        }

        let mem = sp_first(&sp, "SPMemoryDataType");
        let g = s.group("Оперативная память");
        if let Some(v) = txt(&mem["SPMemoryDataType"]).or(txt(&hw["physical_memory"])) {
            g.row("Объём", v);
        }
        if let Some(v) = txt(&mem["dimm_type"]) {
            g.row("Тип", v);
        }
        if let Some(v) = txt(&mem["dimm_manufacturer"]) {
            g.row("Производитель чипов", v);
        }
        if mem["dimm_type"].is_null() {
            for slot in mem["_items"]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(|b| b["_items"].as_array().into_iter().flatten())
            {
                g.row(
                    txt(&slot["_name"]).unwrap_or_default(),
                    format!(
                        "{} {} {}, {}, {}",
                        txt(&slot["dimm_size"]).unwrap_or_default(),
                        txt(&slot["dimm_type"]).unwrap_or_default(),
                        txt(&slot["dimm_speed"]).unwrap_or_default(),
                        txt(&slot["dimm_manufacturer"]).unwrap_or_default(),
                        txt(&slot["dimm_part_number"]).unwrap_or_default()
                    ),
                );
            }
        }

        storage_passport(&mut s);

        gpu_display(&mut s, &sp);

        ports(&mut s);

        let g = s.group("Беспроводные модули");
        let wifi = &sp_first(&sp, "SPAirPortDataType")["spairport_airport_interfaces"][0];
        if let Some(v) = txt(&wifi["spairport_wireless_card_type"]) {
            g.row(
                "Wi-Fi: модуль",
                pci_ids(&v.replace("spairport_wireless_card_type_wifi", "Wi-Fi")),
            );
        }
        if let Some(v) = txt(&wifi["spairport_wireless_firmware_version"]) {
            g.row("Wi-Fi: прошивка", v);
        }
        if let Some(v) = txt(&wifi["spairport_wireless_mac_address"]) {
            g.row("Wi-Fi: MAC", v);
        }
        if let Some(v) = txt(&wifi["spairport_wireless_country_code"]) {
            g.row("Wi-Fi: код страны", v);
        }
        let bt = &sp_first(&sp, "SPBluetoothDataType")["controller_properties"];
        if let Some(v) = txt(&bt["controller_chipset"]) {
            g.row("Bluetooth: чипсет", v);
        }
        if let Some(v) = txt(&bt["controller_firmwareVersion"]) {
            g.row("Bluetooth: прошивка", v);
        }
        if let Some(v) = txt(&bt["controller_transport"]) {
            g.row("Bluetooth: шина", v);
        }
        if let Some(v) = txt(&bt["controller_address"]) {
            g.row("Bluetooth: адрес", v);
        }

        let pw = sp["SPPowerDataType"]
            .as_array()
            .and_then(|a| a.iter().find(|x| x["_name"] == "spbattery_information"))
            .cloned()
            .unwrap_or(Value::Null);
        let bm = &pw["sppower_battery_model_info"];
        if bm.is_object() {
            let g = s.group("Батарея (модуль)");
            if let Some(v) = txt(&bm["sppower_battery_device_name"]) {
                g.row("Модель ячейки", v);
            }
            if let Some(v) = txt(&bm["sppower_battery_firmware_version"]) {
                g.row("Прошивка контроллера", v);
            }
            if let Some(v) = txt(&bm["sppower_battery_hardware_revision"]) {
                g.row("Ревизия платы", v);
            }
            if let Some(v) = txt(&bm["sppower_battery_cell_revision"]) {
                g.row("Ревизия ячеек", v);
            }
            if let Some(v) = txt(&bm["sppower_battery_health_manufacture_date"]) {
                g.row("Дата производства", v);
            }
            if let Some(v) = txt(&bm["sppower_battery_health_first_use"]) {
                g.row("Первое использование", v);
            }
            if let Some(v) = txt(&bm["sppower_battery_pack_lot_code"]) {
                g.row("Партия сборки", v);
            }
            if let Some(v) = txt(&bm["sppower_battery_serial_number"]) {
                g.row("Серийный номер", v);
            }
        }

        let g = s.group("Камеры и звук");
        for c in sp["SPCameraDataType"].as_array().into_iter().flatten() {
            g.row(
                "Камера",
                format!(
                    "{} ({})",
                    txt(&c["_name"]).unwrap_or_default(),
                    txt(&c["spcamera_model-id"]).unwrap_or_default()
                ),
            );
        }
        let mut seen_audio = std::collections::HashSet::new();
        for a in sp_first(&sp, "SPAudioDataType")["_items"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if !seen_audio.insert(txt(&a["_name"])) {
                continue;
            }
            g.row(
                "Аудио",
                format!(
                    "{}, {}, {}",
                    txt(&a["_name"]).unwrap_or_default(),
                    txt(&a["coreaudio_device_manufacturer"]).unwrap_or_default(),
                    txt(&a["coreaudio_device_transport"])
                        .unwrap_or_default()
                        .replace("coreaudio_device_type_", "")
                ),
            );
        }

        usb_tree(&mut s, &sp);

        let g = s.group("Версии прошивок");
        if let Some(v) = txt(&hw["boot_rom_version"]) {
            g.row("Системная прошивка (iBoot)", v);
        }
        if let Some(v) = txt(&hw["os_loader_version"]) {
            g.row("Загрузчик ОС", v);
        }
        if let Some(v) = crate::macos::sysctl::string("kern.osversion") {
            g.row("Сборка macOS", v);
        }
        if let Some(v) = txt(&wifi["spairport_wireless_firmware_version"]) {
            g.row("Wi-Fi", v);
        }
        if let Some(v) = txt(&bt["controller_firmwareVersion"]) {
            g.row("Bluetooth", v);
        }
        if let Some(v) = txt(&bm["sppower_battery_firmware_version"]) {
            g.row("Контроллер батареи", v);
        }
        for ctl in iokit::services("IONVMeController") {
            let p = ctl.properties();
            if let Some(v) = txt(&p["Firmware Revision"]) {
                g.row("SSD-контроллер", v);
            }
            if let Some(v) = txt(&p["Controller Characteristics"]["msp-version"]) {
                g.row("SSD MSP", v);
            }
        }
        if sp.is_null() {
            s.error("system_profiler не ответил - часть паспорта недоступна");
        }
        s
    }

    fn storage_passport(s: &mut Section) {
        for ctl in iokit::services("IONVMeController") {
            let p = ctl.properties();
            let cc = &p["Controller Characteristics"];
            let g = s.group(format!(
                "Накопитель: {}",
                txt(&p["Model Number"]).unwrap_or("NVMe".into())
            ));
            if let Some(v) = txt(&p["Vendor Name"]) {
                g.row("Производитель контроллера", v);
            }
            if let Some(v) = txt(&p["Chipset Name"]) {
                g.row("Контроллер", v);
            }
            if let Some(v) = txt(&p["Firmware Revision"]) {
                g.row("Прошивка", v);
            }
            if let Some(v) = txt(&p["NVMe Revision Supported"]) {
                g.row("Версия NVMe", v);
            }
            if let Some(v) = txt(&p["Physical Interconnect"]) {
                g.row("Интерфейс", v);
            }
            if let Some(v) = txt(&p["Serial Number"]) {
                g.row("Серийный номер", v);
            }
            if let Some(v) = txt(&p["AppleNANDStatus"]) {
                g.row_lvl(
                    "Состояние NAND",
                    &v,
                    if v == "Ready" { Level::Ok } else { Level::Warn },
                );
            }
            if !cc.is_object() {
                continue;
            }
            let id = hex_bytes(&cc["manufacturer-id"]);
            let vendor_str = txt(&cc["vendor-name"]);
            let g = s.groups.last_mut().unwrap();
            if let Some(first) = id.first() {
                g.row(
                    "Производитель NAND",
                    format!(
                        "{} (JEDEC 0x{first:02X}{})",
                        jedec_flash_vendor(*first),
                        vendor_str
                            .map(|v| format!(", контроллер сообщает «{v}»"))
                            .unwrap_or_default()
                    ),
                );
                g.row(
                    "Flash ID",
                    id.iter()
                        .map(|b| format!("{b:02X}"))
                        .collect::<Vec<_>>()
                        .join(" "),
                );
            }
            if let Some(v) = txt(&cc["nand-marketing-name"]) {
                g.row("Маркировка NAND", v);
            }
            if let Some(c) = cc["cell-type"]
                .as_i64()
                .or(cc["default-bits-per-cell"].as_i64())
            {
                g.row(
                    "Тип ячеек",
                    match c {
                        1 => "SLC",
                        2 => "MLC",
                        3 => "TLC",
                        4 => "QLC",
                        _ => "?",
                    },
                );
            }
            let buses = cc["num-bus"].as_i64();
            let dies: i64 = cc["dies-per-bus"]
                .as_array()
                .map(|a| a.iter().filter_map(Value::as_i64).sum())
                .unwrap_or(0);
            if let Some(b) = buses {
                g.row("Каналов (шин)", b);
            }
            if dies > 0 {
                g.row("Кристаллов NAND", dies);
            }
            if let Some(v) = cc["num-dip"].as_i64() {
                g.row("num-dip", v);
            }
            if let Some(v) = cc["page-size"].as_i64() {
                g.row("Размер страницы", util::bytes(v as u64));
            }
            if let (Some(a), Some(b)) = (
                cc["pages-per-block-mlc"].as_i64(),
                cc["pages-per-block-slc"].as_i64(),
            ) {
                g.row("Страниц в блоке (TLC / SLC)", format!("{a} / {b}"));
            }
            if let Some(v) = cc["package_blocks_at_EOL"].as_i64() {
                g.row("Блоков на конец ресурса", v);
            }
            if let Some(v) = txt(&cc["chip-id"]) {
                g.row("Chip ID контроллера", v);
            }
            if let Some(v) = txt(&cc["msp-version"]) {
                g.row("Версия MSP", v);
            }
            if let Some(v) = txt(&cc["Encryption Type"]) {
                g.row("Шифрование", v);
            }
            if let Some(v) = cc["capacity"].as_i64() {
                g.row("Ёмкость", util::bytes_dec(v as u128));
            }
        }
    }

    fn gpu_display(s: &mut Section, sp: &Value) {
        let g = s.group("Графика");
        for acc in iokit::services("IOAccelerator") {
            let p = acc.properties();
            if let Some(v) = txt(&p["model"]) {
                g.row("GPU", v);
            }
            if let Some(v) = p["gpu-core-count"].as_i64() {
                g.row("Ядер GPU", v);
            }
            if let Some(v) = txt(&p["IOClass"]) {
                g.row("Драйвер", v);
            }
            let st = &p["PerformanceStatistics"];
            if let Some(v) = st["recoveryCount"].as_i64() {
                g.row_lvl(
                    "Восстановлений GPU (сбоев)",
                    v,
                    if v > 0 { Level::Warn } else { Level::Ok },
                );
            }
        }
        let d = sp_first(sp, "SPDisplaysDataType");
        if let Some(v) = txt(&d["spdisplays_mtlgpufamilysupport"]) {
            g.row("Metal", v.replace("spdisplays_", ""));
        }
        for disp in d["spdisplays_ndrvs"].as_array().into_iter().flatten() {
            let name = txt(&disp["_name"]).unwrap_or("Дисплей".into());
            let g = s.group(format!("Дисплей: {name}"));
            if let Some(v) = txt(&disp["spdisplays_display_type"]) {
                g.row("Тип", v.replace("spdisplays_", ""));
            }
            if let Some(v) = txt(&disp["_spdisplays_pixels"]) {
                g.row("Матрица", v);
            }
            if let Some(v) = txt(&disp["_spdisplays_display-vendor-id"]) {
                let code = u16::from_str_radix(&v, 16).ok().map(|c| {
                    let l = |sh: u16| (((c >> sh) & 0x1f) as u8 + b'@') as char;
                    format!(" ({}{}{})", l(10), l(5), l(0))
                });
                g.row(
                    "Vendor ID панели",
                    format!("{v}{}", code.unwrap_or_default()),
                );
            }
            if let Some(v) = txt(&disp["_spdisplays_display-product-id"]) {
                g.row("Product ID панели", v);
            }
            if let Some(v) = txt(&disp["_spdisplays_display-serial-number"]) {
                g.row("Серийный номер панели", v);
            }
            if let (Some(w), Some(y)) = (
                txt(&disp["_spdisplays_display-week"]),
                txt(&disp["_spdisplays_display-year"]),
            ) && y != "0"
            {
                g.row("Дата производства панели", format!("неделя {w}, {y}"));
            }
            if let Some(v) = txt(&disp["spdisplays_connection_type"]) {
                g.row("Подключение", v.replace("spdisplays_", ""));
            }
        }
        for clcd in iokit::services("AppleCLCD2") {
            let pa = &clcd.property("DisplayAttributes")["ProductAttributes"];
            if let Some(m) = txt(&pa["ManufacturerID"]) {
                s.groups
                    .last_mut()
                    .unwrap()
                    .row("Производитель панели (OUI)", m);
            }
        }
    }

    fn ports(s: &mut Section) {
        let mut liquid = vec![];
        let ldcm: Vec<Value> = iokit::services("AppleHPMLDCM")
            .iter()
            .map(|x| x.properties())
            .collect();
        let g = s.group("Порты и разъёмы");
        for port in iokit::services("IOPort") {
            let p = port.properties();
            let Some(name) = txt(&p["PortDescription"]) else {
                continue;
            };
            let plugs = p["Plug Event Count"].as_i64();
            let active = p["ConnectionActive"].as_bool().unwrap_or(false);
            let num = p["PortNumber"].as_i64();
            let mut parts = vec![if active {
                "подключено".to_string()
            } else {
                "свободен".to_string()
            }];
            if let Some(n) = plugs {
                parts.push(format!("подключений за всё время: {n}"));
            }
            let mut lvl = Level::Ok;
            if let Some(l) = ldcm
                .iter()
                .find(|l| l["ParentBuiltInPortNumber"].as_i64() == num && num.is_some())
            {
                let wet = l["LiquidDetected"].as_bool().unwrap_or(false);
                parts.push(if wet {
                    "ОБНАРУЖЕНА ЖИДКОСТЬ".into()
                } else {
                    "жидкость не обнаружена".into()
                });
                if l["MitigationsEnabled"].as_bool() == Some(true) {
                    parts.push("защита активна".into());
                }
                if wet {
                    lvl = Level::Crit;
                    liquid.push(name.clone());
                }
            }
            g.row_lvl(name, parts.join(", "), lvl);
        }
        if g.rows.is_empty() {
            g.row("Нет данных", "-");
        }
        for name in liquid {
            s.find(Level::Crit, format!("Жидкость в разъёме {name}"), "Датчик LDCM фиксирует влагу на контактах. Не подключайте зарядку до просушки - риск коррозии и КЗ по линии VBUS.");
        }
    }

    fn usb_tree(s: &mut Section, sp: &Value) {
        fn walk(items: &Value, depth: usize, out: &mut Vec<(String, String)>) {
            for d in items.as_array().into_iter().flatten() {
                let name = txt(&d["_name"]).unwrap_or_default();
                let mut info = vec![];
                for (k, label) in [
                    ("USBDeviceKeyVendorName", ""),
                    ("USBDeviceKeyVendorID", "VID "),
                    ("USBDeviceKeyProductID", "PID "),
                    ("USBDeviceKeyLinkSpeed", ""),
                    ("USBDeviceKeySerialNumber", "S/N "),
                ] {
                    if let Some(v) = txt(&d[k]) {
                        info.push(format!("{label}{v}"));
                    }
                }
                if let Some(v) = txt(&d["Driver"]) {
                    info.push(v);
                }
                out.push((format!("{}{}", "  ".repeat(depth), name), info.join(", ")));
                walk(&d["_items"], depth + 1, out);
            }
        }
        let mut rows = vec![];
        walk(&sp["SPUSBHostDataType"], 0, &mut rows);
        let g = s.group("USB");
        for (k, v) in rows {
            g.row(k, v);
        }
        let tb = sp_first(sp, "SPThunderboltDataType");
        if tb["Thunderbolt"].as_str() == Some("no_hardware") {
            g.row("Thunderbolt", "нет контроллера");
        }
    }
}
