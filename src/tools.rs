use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "status", content = "note", rename_all = "snake_case")]
pub enum Availability {
    Ready,

    Limited(String),

    NeedsRoot(String),

    #[allow(dead_code)]
    NeedsDevice(String),

    NotOnPlatform(String),

    Planned(String),
}

impl Availability {
    pub fn label(&self) -> &'static str {
        match self {
            Availability::Ready => "готов",
            Availability::Limited(_) => "ограничено",
            Availability::NeedsRoot(_) => "нужен root",
            Availability::NeedsDevice(_) => "нужно устройство",
            Availability::NotOnPlatform(_) => "нет на платформе",
            Availability::Planned(_) => "в разработке",
        }
    }

    pub fn note(&self) -> &str {
        match self {
            Availability::Ready => "",
            Availability::Limited(s)
            | Availability::NeedsRoot(s)
            | Availability::NeedsDevice(s)
            | Availability::NotOnPlatform(s)
            | Availability::Planned(s) => s,
        }
    }

    pub fn usable(&self) -> bool {
        matches!(self, Availability::Ready | Availability::Limited(_))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, PartialOrd, Ord)]
pub enum Category {
    Diagnostics,
    Monitoring,
    Tests,
    Firmware,
    External,
}

impl Category {
    pub fn title(self) -> &'static str {
        match self {
            Category::Diagnostics => "Диагностика",
            Category::Monitoring => "Мониторинг",
            Category::Tests => "Тесты",
            Category::Firmware => "Прошивки и дампы",
            Category::External => "Внешние устройства",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Tool {
    pub id: &'static str,
    pub title: &'static str,
    pub category: Category,
    pub description: &'static str,
    pub availability: Availability,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Os {
    MacArm,
    MacIntel,
    Linux,
    Windows,
    Other,
}

fn os() -> Os {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Os::MacArm,
        ("macos", _) => Os::MacIntel,
        ("linux", _) => Os::Linux,
        ("windows", _) => Os::Windows,
        _ => Os::Other,
    }
}

fn is_root() -> bool {
    #[cfg(unix)]
    unsafe {
        libc_geteuid() == 0
    }
    #[cfg(not(unix))]
    false
}

#[cfg(unix)]
unsafe extern "C" {
    #[link_name = "geteuid"]
    fn libc_geteuid() -> u32;
}

pub fn catalog() -> Vec<Tool> {
    use Availability::*;
    use Category::*;
    let os = os();
    let mac = matches!(os, Os::MacArm | Os::MacIntel);
    let root = is_root();
    let planned = |s: &str| Planned(s.to_string());
    let only_mac_now = |done: bool| {
        if done && (mac || os == Os::Windows) {
            Ready
        } else {
            planned("Для Linux в разработке")
        }
    };

    let mut v = vec![

        Tool { id: "hardware", title: "Паспорт железа", category: Diagnostics,
            description: "SoC, память и её производитель, SSD и NAND (производитель кристаллов, тип ячеек), GPU, дисплей, порты, беспроводные модули, все версии прошивок, серийные номера.",
            availability: if mac || os == Os::Windows { Ready } else { Limited("Базовые данные; детальный паспорт для этой ОС в разработке".into()) } },
        Tool { id: "system", title: "Система и память", category: Diagnostics,
            description: "Давление памяти, своп, процессы, причины загрузки и выключения.", availability: Ready },
        Tool { id: "storage", title: "Диски и SMART", category: Diagnostics,
            description: "SMART NVMe напрямую из контроллера: износ, резерв, ошибки, некорректные выключения.",
            availability: only_mac_now(true) },
        Tool { id: "crashes", title: "Сбои и паники", category: Diagnostics,
            description: "Паники ядра, падения, зависания выключения с поиском виновника.",
            availability: only_mac_now(true) },
        Tool { id: "power", title: "Тепло и питание", category: Diagnostics,
            description: "Датчики, троттлинг, батарея с историей за весь срок, адаптер, блокировки сна.",
            availability: only_mac_now(true) },
        Tool { id: "startup", title: "Драйверы и автозапуск", category: Diagnostics,
            description: "Сторонние драйверы, системные расширения, службы автозапуска и их ошибки.",
            availability: only_mac_now(true) },

        Tool { id: "ports", title: "Тестер портов USB-C", category: Diagnostics,
            description: "Функциональная проверка через контроллер порта: CC1/CC2 и ориентация, USB2/USB3-линии, PD-контракт, перегрузки по току (КЗ), просадка по силовой цепи, датчик жидкости. Не измерительный прибор - ищет КЗ и обрывы.",
            availability: match os {
                Os::MacArm => Ready,
                Os::MacIntel => Limited("Зависит от модели: на Mac с T2 часть данных недоступна".into()),
                Os::Linux => Limited("Через /sys/class/typec, если есть драйвер UCSI/TCPM; без счётчиков перегрузок и датчика жидкости".into()),
                Os::Windows => Limited("Определяется наличие UCSI-контроллера; детальная проверка - в IrisOS/Linux live, иначе внешний тестер".into()),
                Os::Other => NotOnPlatform("Используйте внешний тестер порта".into()),
            } },

        Tool { id: "network", title: "Сеть и Wi-Fi", category: Diagnostics,
            description: "Ошибки интерфейсов, потери и задержка до роутера и интернета, DNS; для Wi-Fi - сигнал, шум, SNR, канал и скорость (слабый сигнал у роутера - подозрение на антенну).",
            availability: if mac || os == Os::Windows { Ready } else { Limited("Без данных радиоканала Wi-Fi; связь, потери и ошибки интерфейсов работают".into()) } },

        Tool { id: "fixes", title: "Исправления", category: Diagnostics,
            description: "Что можно сделать с найденными проблемами: шаги, безопасные действия по кнопке с возможностью отката, команды для администратора. Может помочь не на 100%.",
            availability: Ready },

        Tool { id: "sleep", title: "Сон и пробуждения", category: Diagnostics,
            description: "Из журнала питания: почему и как часто система просыпалась, расход батареи во сне, драйверы, тормозящие пробуждение, кто заказывает пробуждения, сбои сна.",
            availability: only_mac_now(true) },


        Tool { id: "monitor", title: "Мониторинг в реальном времени", category: Monitoring,
            description: "Графики CPU, памяти, GPU, температур, мощности, диска и сети; запись сессии в CSV.",
            availability: if mac { Ready } else { Limited("CPU, память, диск и сеть; датчики этой ОС в разработке".into()) } },
        Tool { id: "monitor_freq", title: "Частоты и мощность кластеров", category: Monitoring,
            description: "Частоты P/E-ядер и GPU, мощность SoC по доменам.",
            availability: if mac && !root { NeedsRoot("Источник - powermetrics, требует sudo".into()) } else { planned("В разработке") } },


        Tool { id: "test_ram", title: "Тест оперативной памяти", category: Tests,
            description: "Паттерны уровня memtest: адрес-в-адресе, moving inversions, walking 1/0, modulo-20, случайные данные. Карта сбойных битов по линиям данных.",
            availability: match os {
                Os::MacArm => Limited("Тестируется память, выделенная ОС процессу; физический адрес сбоя недоступен (на Apple Silicon нет загрузочного режима)".into()),
                Os::Linux if root => Ready,
                Os::Linux => Limited("Без root нельзя получить физический адрес сбоя (/proc/self/pagemap)".into()),
                _ => Limited("Тестируется память, выделенная ОС процессу. Полное покрытие - в IrisOS".into()),
            } },
        Tool { id: "test_vram", title: "Тест видеопамяти (в духе MATS)", category: Tests,
            description: "Паттерны по всему доступному объёму видеопамяти через вычислительные шейдеры (Metal / Vulkan / DX12), проверка на самом GPU, карта сбойных битов и блоков. Перед тестом - самопроверка детектора.",
            availability: match os {
                Os::MacArm => Limited("Память GPU общая с ОЗУ: тестируется объём, который драйвер выделил GPU".into()),
                _ => Limited("Точный объём VRAM драйвер не сообщает - задайте размер; работает с NVIDIA, AMD и Intel".into()),
            } },
        Tool { id: "test_cpu", title: "Стабильность CPU", category: Tests,
            description: "Все ядра считают задачи с известным ответом (АЛУ, FMA, SIMD, кэш) и сверяют результат побитно: любая ошибка означает нестабильность. Параллельно пишется температура и троттлинг.",
            availability: if mac { Limited("macOS не даёт привязать поток к конкретному ядру - ошибка видна по номеру потока".into()) } else { Ready } },
        Tool { id: "test_ssd", title: "Поверхность SSD/HDD (чтение)", category: Tests,
            description: "Неразрушающее чтение всего накопителя с графиком скорости по зонам и списком медленных/нечитаемых участков.",
            availability: if root { planned("В разработке") } else { NeedsRoot("Чтение сырого устройства требует прав администратора".into()) } },


        Tool { id: "fw_versions", title: "Версии всех прошивок", category: Firmware,
            description: "Загрузчик, SSD, контроллеры питания и USB-C, Wi-Fi/Bluetooth, батарея.",
            availability: if mac { Ready } else { planned("В разработке") } },
        Tool { id: "fw_bios_dump", title: "Дамп BIOS/UEFI изнутри", category: Firmware,
            description: "Чтение SPI-флеш через чипсет (flashrom internal), проверка, логи (ACPI, SMBIOS, журналы ошибок).",
            availability: match os {
                Os::MacArm => NotOnPlatform("У Apple Silicon нет BIOS: загрузчик iBoot и SEP закрыты Apple. Доступны версии прошивок и логи".into()),
                Os::MacIntel => planned("Возможно через DirectHW + flashrom, требует отключения SIP"),
                Os::Linux => if root { planned("flashrom internal") } else { NeedsRoot("flashrom internal требует root".into()) },
                Os::Windows => planned("Требует подписанного драйвера ядра"),
                Os::Other => planned("В разработке"),
            } },
        Tool { id: "fw_vbios", title: "Прошивка видеокарты (VBIOS)", category: Firmware,
            description: "Дамп VBIOS, версия, проверка подписи; активная прошивка при двойном BIOS.",
            availability: match os {
                Os::MacArm => NotOnPlatform("Встроенный GPU Apple не имеет отдельной VBIOS".into()),
                _ => planned("Linux: /sys/bus/pci/.../rom, Windows: через драйвер"),
            } },
        Tool { id: "fw_spd", title: "SPD модулей памяти", category: Firmware,
            description: "Производитель чипов DRAM, партномер, тайминги, XMP/EXPO из EEPROM модулей.",
            availability: match os {
                Os::MacArm => NotOnPlatform("Память распаяна в корпусе SoC, SPD нет. Производитель и тип показаны в паспорте".into()),
                Os::Linux => planned("Через i2c (ee1004/spd5118)"),
                _ => planned("В разработке"),
            } },


        Tool { id: "ext_programmer", title: "Программатор SPI (CH341A и др.)", category: External,
            description: "Чтение, проверка и запись микросхем BIOS с платы, в том числе с неработающей.",
            availability: planned("Через libflashrom - следующий этап. Устройство: CH341A, FT2232H, Raspberry Pi Pico (serprog)") },
        Tool { id: "ext_dfu", title: "Mac в режиме DFU", category: External,
            description: "Подключённый кабелем Mac в DFU: ECID, CPID, board-id, состояние - даже если он не загружается.",
            availability: planned("Через USB - следующий этап") },
        Tool { id: "ext_serial", title: "UART / POST-карты", category: External,
            description: "Лог загрузки с UART платы, коды POST-карт с USB-выходом.",
            availability: planned("Следующий этап") },
        Tool { id: "ext_meters", title: "Измерительные приборы", category: External,
            description: "USB-мультиметры, USB-C PD-тестеры, лабораторные блоки питания, логические анализаторы (через sigrok).",
            availability: planned("Следующий этап") },
    ];
    v.sort_by_key(|t| t.category);
    v
}
