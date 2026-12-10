use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

type Ptr = *mut std::ffi::c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
    fn FreeConsole() -> i32;
    fn SetUnhandledExceptionFilter(f: unsafe extern "system" fn(*const Pointers) -> i32) -> Ptr;
    fn GetModuleHandleExW(flags: u32, addr: *const u16, out: *mut Ptr) -> i32;
    fn GetModuleFileNameW(module: Ptr, buf: *mut u16, len: u32) -> u32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetFolderPathW(h: Ptr, id: i32, token: Ptr, flags: u32, path: *mut u16) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBoxW(h: Ptr, text: *const u16, title: *const u16, flags: u32) -> i32;
}

#[repr(C)]
struct Pointers {
    record: *const Record,
    context: Ptr,
}

#[repr(C)]
struct Record {
    code: u32,
    flags: u32,
    next: Ptr,
    address: Ptr,
}

const FIRST_FRAME: &str = "первый кадр нарисован";

const STARTED: Duration = Duration::from_secs(60);

fn log_file() -> Option<(PathBuf, File)> {
    let dirs = [
        desktop(),
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(PathBuf::from)),
        Some(crate::fulltest::default_dir()),
        Some(std::env::temp_dir()),
    ];
    if let Some(p) = std::env::var_os("IRIS_LOG").map(PathBuf::from) {
        return open(p);
    }
    dirs.into_iter()
        .flatten()
        .find_map(|d| open(d.join("iris-log.txt")))
}

pub fn desktop() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut buf = [0u16; 260];
    let ok = unsafe {
        SHGetFolderPathW(
            std::ptr::null_mut(),
            0x10,
            std::ptr::null_mut(),
            0,
            buf.as_mut_ptr(),
        )
    };
    let n = buf.iter().position(|c| *c == 0)?;
    (ok == 0 && n > 0)
        .then(|| std::ffi::OsString::from_wide(&buf[..n]).into())
        .filter(|p: &PathBuf| p.is_dir())
}

pub fn log_tail() -> String {
    let b = log_file()
        .and_then(|(p, _)| std::fs::read(p).ok())
        .unwrap_or_default();
    String::from_utf8_lossy(&b[b.len().saturating_sub(40_000)..]).into_owned()
}

fn open(p: PathBuf) -> Option<(PathBuf, File)> {
    let f = OpenOptions::new().create(true).append(true).open(&p).ok()?;
    Some((p, f))
}

pub fn note(line: &str) {
    if let Some((_, mut f)) = log_file() {
        let t = chrono::Local::now().format("%H:%M:%S%.3f");
        let _ = writeln!(f, "{t} [{}] {line}", std::process::id());

        let _ = f.sync_all();
    }
}

pub fn first_frame() {
    note(FIRST_FRAME);
}

pub fn install() {
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        let bt = std::backtrace::Backtrace::force_capture();
        note(&format!("ПАНИКА: {i}\n{bt}"));
        old(i);
    }));
    unsafe { SetUnhandledExceptionFilter(on_exception) };
}

unsafe extern "system" fn on_exception(p: *const Pointers) -> i32 {
    unsafe {
        if !p.is_null() && !(*p).record.is_null() {
            let r = &*(*p).record;
            let mut base: Ptr = std::ptr::null_mut();
            let mut name = [0u16; 512];

            let n = if GetModuleHandleExW(6, r.address as *const u16, &mut base) != 0 {
                GetModuleFileNameW(base, name.as_mut_ptr(), name.len() as u32)
            } else {
                0
            };
            note(&format!(
                "ИСКЛЮЧЕНИЕ {}: {} + 0x{:x}",
                exit_text(r.code),
                String::from_utf16_lossy(&name[..n as usize]),
                (r.address as usize).wrapping_sub(base as usize)
            ));
        }
    }
    0
}

fn exit_text(code: u32) -> String {
    let t = match code {
        0 => "обычный выход",
        101 => "паника",
        0xC000_0005 => "обращение к чужой памяти",
        0xC000_001D => "процессор не знает такую инструкцию",
        0xC000_00FD => "переполнение стека",
        0xC000_0135 => "не найдена DLL",
        0xC000_0139 => "в DLL нет нужной функции",
        0xC000_0142 => "DLL не загрузилась",
        0xC000_0374 => "повреждена куча",
        0xC000_0409 => "аварийная остановка",
        _ => "неизвестный код",
    };
    format!("0x{code:08X} ({t})")
}

struct Logger;

impl log::Log for Logger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Warn
            || m.level() <= log::Level::Info && m.target().starts_with("e")
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            note(&format!("{} {}: {}", r.level(), r.target(), r.args()));
        }
    }
    fn flush(&self) {}
}

pub fn gui() {
    match std::env::var("IRIS_GRAPHICS") {
        Ok(way) => child(&way),
        Err(_) => watch(),
    }
}

fn child(way: &str) {
    if log::set_logger(&Logger).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    if std::env::var_os("IRIS_TEST_CRASH").is_some() {
        unsafe { std::ptr::null_mut::<u8>().write_volatile(0) };
    }
    note("создаю окно");
    match crate::gui::run(way == "glow") {
        Ok(()) => note("окно закрыто"),
        Err(e) => {
            note(&format!("окно не создано: {e}"));
            std::process::exit(1);
        }
    }
}

fn watch() {
    if let Some((p, f)) = log_file()
        && f.metadata().is_ok_and(|m| m.len() > 1 << 20)
    {
        drop(f);
        let _ = std::fs::write(p, "");
    }
    let (path, start) = match log_file() {
        Some((p, f)) => (p, f.metadata().map(|m| m.len()).unwrap_or(0)),
        None => (PathBuf::new(), 0),
    };
    note(&format!(
        "=== Iris {} запущена, {}, {}",
        env!("CARGO_PKG_VERSION"),
        chrono::Local::now().format("%Y-%m-%d"),
        sysinfo::System::long_os_version().unwrap_or_default()
    ));
    unsafe {
        let mut ids = [0u32; 2];

        if GetConsoleProcessList(ids.as_mut_ptr(), 2) == 1 {
            FreeConsole();
        }
    }
    let Ok(exe) = std::env::current_exe() else {
        return fail(&path, "не найден путь к Iris.exe");
    };
    let mut from = start as usize;
    for (way, backend) in [
        ("DirectX 12", "dx12"),
        ("Vulkan", "vulkan"),
        ("OpenGL", "gl"),
        ("glow", "gl"),
    ] {
        note(&format!("способ вывода: {way}"));
        let out = || {
            log_file()
                .map(|(_, f)| f.into())
                .unwrap_or_else(std::process::Stdio::null)
        };
        let t = Instant::now();
        let r = crate::util::cmd(&exe.to_string_lossy())
            .arg("gui")
            .env("IRIS_LANG", crate::i18n::lang().code())
            .env("IRIS_GRAPHICS", way)
            .env("IRIS_LOG", &path)
            .env("WGPU_BACKEND", backend)
            .stdin(std::process::Stdio::null())
            .stdout(out())
            .stderr(out())
            .status();
        let code = match r {
            Ok(s) => s.code().unwrap_or(-1) as u32,
            Err(e) => {
                note(&format!("второй процесс не запустился: {e}"));
                return fail(&path, &e.to_string());
            }
        };
        note(&format!(
            "окно завершилось через {:.1} с, код {}",
            t.elapsed().as_secs_f32(),
            exit_text(code)
        ));
        let all = std::fs::read(&path).unwrap_or_default();
        let drawn =
            String::from_utf8_lossy(all.get(from..).unwrap_or_default()).contains(FIRST_FRAME);
        from = all.len();
        if code == 0 && drawn {
            return;
        }
        if drawn && t.elapsed() > STARTED {
            return fail(&path, "Iris закрылась из-за ошибки.");
        }
    }
    fail(&path, "Не удалось открыть окно Iris.");
}

fn fail(log: &std::path::Path, text: &str) {
    note(text);
    let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let tr = crate::i18n::tr;
    let t = w(&format!(
        "{}\n\n{}\n{}",
        tr(text),
        tr("Подробности в файле:"),
        log.display()
    ));
    let c = w("Iris");
    unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), 0x10) };
    std::process::exit(1);
}
