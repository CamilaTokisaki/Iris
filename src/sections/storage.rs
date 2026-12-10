use crate::model::{Level, Section};
use crate::util;
use sysinfo::Disks;

pub fn collect() -> Section {
    let mut s = Section::new("storage", "Диски и SMART");

    #[cfg(target_os = "macos")]
    smart_macos(&mut s);
    #[cfg(windows)]
    match crate::win::ps(crate::win::STORAGE) {
        Ok(v) => crate::win::storage(&v, &mut s),
        Err(e) => s.unread(e),
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    s.find(
        Level::Info,
        "SMART пока не реализован для этой ОС",
        "Показаны только тома.",
    );

    volumes(&mut s);
    s
}

#[cfg(target_os = "macos")]
fn capacity_bytes() -> Option<u64> {
    Disks::new_with_refreshed_list()
        .ok()?
        .iter()
        .find(|d| d.mount_point() == std::path::Path::new("/"))
        .map(|d| d.total_space())
}

fn volumes(s: &mut Section) {
    let disks = match Disks::new_with_refreshed_list() {
        Ok(d) => d,
        Err(e) => {
            s.error(format!("Список томов: {e}"));
            return;
        }
    };
    let mut seen = std::collections::HashSet::new();
    let g = s.group("Тома");
    let mut low = vec![];
    for d in disks.iter() {
        let total = d.total_space();
        let free = d.available_space();
        if total == 0 {
            continue;
        }
        let mount = d.mount_point().to_string_lossy().to_string();

        let key = (total, free, d.name().to_os_string());
        if !seen.insert(key) && mount.starts_with("/System/Volumes/") {
            continue;
        }
        let free_pct = util::pct(free as f64, total as f64);
        let lvl = if free_pct < 5.0 {
            Level::Crit
        } else if free_pct < 10.0 {
            Level::Warn
        } else {
            Level::Ok
        };
        g.row_lvl(
            format!("{mount} ({})", d.file_system().to_string_lossy()),
            format!(
                "свободно {} из {} ({free_pct:.0}%){}",
                util::bytes(free),
                util::bytes(total),
                if d.is_removable() {
                    ", съёмный"
                } else {
                    ""
                }
            ),
            lvl,
        );
        if lvl >= Level::Warn && !mount.starts_with("/System/Volumes/")
            || mount == "/System/Volumes/Data" && lvl >= Level::Warn
        {
            low.push((mount, free, free_pct, lvl));
        }
    }
    for (mount, free, pct, lvl) in low {
        s.find(
            lvl,
            format!("Мало места на {mount}"),
            format!(
                "Свободно {} ({pct:.0}%). Системе нужно место под своп, кэши и обновления; при <10% растёт износ SSD и падает скорость.",
                util::bytes(free)
            ),
        );
    }
}

#[cfg(target_os = "macos")]
fn smart_macos(s: &mut Section) {
    use crate::macos::smart;

    let results = smart::read_all();
    if results.is_empty() {
        s.find(
            Level::Info,
            "NVMe-накопители с SMART не найдены",
            "SATA/USB-диски пока не поддерживаются.",
        );
        return;
    }
    for r in results {
        let h = match r {
            Ok(h) => h,
            Err(e) => {
                s.error(format!("SMART: {e}"));
                continue;
            }
        };
        let unit = 512_000u128;
        let written = h.data_units_written * unit;
        let read = h.data_units_read * unit;

        let wear_lvl = match h.percent_used {
            90.. => Level::Crit,
            70.. => Level::Warn,
            _ => Level::Ok,
        };
        let spare_lvl = if h.available_spare < h.spare_threshold {
            Level::Crit
        } else if h.available_spare < 50 {
            Level::Warn
        } else {
            Level::Ok
        };
        let temp_lvl = if h.temperature_c >= 75 {
            Level::Warn
        } else {
            Level::Ok
        };

        let g = s.group(format!("NVMe: {}", h.model));
        g.row("Прошивка", &h.firmware);
        if !h.serial.is_empty() {
            g.row("Серийный номер", &h.serial);
        }
        g.row_lvl(
            "Critical Warning",
            if h.critical_warning == 0 {
                "нет".to_string()
            } else {
                format!(
                    "0x{:02x}: {}",
                    h.critical_warning,
                    h.critical_warning_text().join(", ")
                )
            },
            if h.critical_warning == 0 {
                Level::Ok
            } else {
                Level::Crit
            },
        );
        g.row_lvl(
            "Износ (Percentage Used)",
            format!("{}%", h.percent_used),
            wear_lvl,
        );
        g.row_lvl(
            "Резервные блоки",
            format!("{}% (порог {}%)", h.available_spare, h.spare_threshold),
            spare_lvl,
        );
        g.row_lvl("Температура", format!("{} °C", h.temperature_c), temp_lvl);
        g.row("Записано", util::bytes_dec(written));
        g.row("Прочитано", util::bytes_dec(read));
        g.row(
            "Команд чтения / записи",
            format!("{} / {}", h.host_reads, h.host_writes),
        );
        g.row(
            "Время занятости контроллера",
            format!("{} мин", h.busy_minutes),
        );
        g.row("Часов работы", h.power_on_hours);
        g.row("Включений", h.power_cycles);
        g.row_lvl(
            "Некорректных выключений",
            h.unsafe_shutdowns,
            if h.unsafe_shutdowns > 0 && h.unsafe_shutdowns * 10 > h.power_cycles {
                Level::Warn
            } else {
                Level::Ok
            },
        );
        g.row_lvl(
            "Ошибок носителя",
            h.media_errors,
            if h.media_errors > 0 {
                Level::Warn
            } else {
                Level::Ok
            },
        );
        g.row("Записей в журнале ошибок", h.error_log_entries);
        g.row("Минут выше warning-температуры", h.warning_temp_minutes);
        g.row("Минут выше critical-температуры", h.critical_temp_minutes);
        if let Some(cap) = capacity_bytes() {
            g.row(
                "Полных перезаписей объёма",
                format!("{:.0}", written as f64 / cap as f64),
            );
        }
        if h.power_on_hours > 0 {
            let per_day = written as f64 / (h.power_on_hours as f64 / 24.0);
            g.row(
                "Запись в среднем",
                format!(
                    "{} за 24 ч активной работы",
                    util::bytes_dec(per_day as u128)
                ),
            );
            if per_day > 200e9 {
                let lvl = if h.percent_used >= 10 {
                    Level::Warn
                } else {
                    Level::Info
                };
                s.find(
                    lvl,
                    format!("{}: интенсивная запись", h.model),
                    format!(
                        "Записано {} - ~{} на каждые 24 часа активной работы. Типичная причина - своп при нехватке ОЗУ \
                         и кэши браузеров/стриминга. Пока износ {}%, но ресурс расходуется быстрее среднего.",
                        util::bytes_dec(written),
                        util::bytes_dec(per_day as u128),
                        h.percent_used
                    ),
                );
            }
        }

        if h.critical_warning != 0 {
            s.find(
                Level::Crit,
                format!("{}: Critical Warning", h.model),
                h.critical_warning_text().join("; "),
            );
        }
        if wear_lvl >= Level::Warn {
            s.find(
                wear_lvl,
                format!("{}: износ {}%", h.model, h.percent_used),
                "Накопитель исчерпал большую часть ресурса записи. Сделайте резервную копию.",
            );
        }
        if spare_lvl >= Level::Warn {
            s.find(spare_lvl, format!("{}: мало резервных блоков ({}%)", h.model, h.available_spare), "Контроллер подменяет сбойные ячейки резервом; когда он кончится, диск станет только для чтения.");
        }
        if h.media_errors > 0 {
            s.find(
                Level::Warn,
                format!("{}: {} ошибок носителя", h.model, h.media_errors),
                "Неисправимые ошибки целостности данных. Проверьте резервные копии.",
            );
        }
        if h.unsafe_shutdowns > 0 && h.unsafe_shutdowns * 10 > h.power_cycles {
            s.find(
                Level::Warn,
                format!("{}: частые некорректные выключения", h.model),
                format!(
                    "{} из {} включений завершились без корректного отключения питания (зависания, принудительное выключение, севшая батарея).",
                    h.unsafe_shutdowns, h.power_cycles
                ),
            );
        }
        if h.critical_temp_minutes > 0 {
            s.find(
                Level::Warn,
                format!("{}: работал при критической температуре", h.model),
                format!("{} минут суммарно.", h.critical_temp_minutes),
            );
        }
    }
}
