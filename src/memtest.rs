use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Pattern {
    AddressInAddress,
    Checkerboard,
    WalkingOnes,
    WalkingZeros,
    MovingInversions,
    Random,
    Modulo20,
    BitFade,
}

impl Pattern {
    pub const ALL: [Pattern; 8] = [
        Pattern::AddressInAddress,
        Pattern::Checkerboard,
        Pattern::WalkingOnes,
        Pattern::WalkingZeros,
        Pattern::MovingInversions,
        Pattern::Random,
        Pattern::Modulo20,
        Pattern::BitFade,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Pattern::AddressInAddress => "Адрес в адресе",
            Pattern::Checkerboard => "Шахматка",
            Pattern::WalkingOnes => "Бегущая единица",
            Pattern::WalkingZeros => "Бегущий ноль",
            Pattern::MovingInversions => "Moving inversions",
            Pattern::Random => "Случайные данные",
            Pattern::Modulo20 => "Modulo-20",
            Pattern::BitFade => "Удержание заряда (bit fade)",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Pattern::AddressInAddress => {
                "Каждое слово хранит свой адрес. Ловит ошибки адресных линий и декодера: запись «уходит» не туда."
            }
            Pattern::Checkerboard => {
                "0101.../1010... через слово. Ловит замыкания и связанность соседних ячеек."
            }
            Pattern::WalkingOnes => {
                "Одна единица бежит по 64 битам со сдвигом от слова к слову. Ловит залипшие в 0 биты и перекрёстные помехи линий данных."
            }
            Pattern::WalkingZeros => "Один ноль бежит по 64 битам. Ловит залипшие в 1 биты.",
            Pattern::MovingInversions => {
                "Заполнение, затем проход вверх с проверкой и инверсией и проход вниз. Ловит ошибки, зависящие от порядка и соседей (coupling faults)."
            }
            Pattern::Random => {
                "Псевдослучайный поток и его инверсия. Ловит ошибки, зависящие от данных, которые не видят простые паттерны."
            }
            Pattern::Modulo20 => {
                "Паттерн в каждом 20-м слове, инверсия в остальных. Обходит кэш и ловит помехи от соседних записей."
            }
            Pattern::BitFade => {
                "Запись, пауза без обращений, проверка. Ловит ячейки, теряющие заряд (слабая регенерация). Долгий."
            }
        }
    }

    fn sweeps(self) -> u64 {
        match self {
            Pattern::AddressInAddress => 4,
            Pattern::Checkerboard => 4,
            Pattern::WalkingOnes | Pattern::WalkingZeros => 64 * 2,
            Pattern::MovingInversions => 4 * 3,
            Pattern::Random => 4,
            Pattern::Modulo20 => 20 * 2,
            Pattern::BitFade => 4,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Config {
    pub size_bytes: usize,
    pub passes: u32,
    pub threads: usize,
    pub patterns: Vec<Pattern>,
    pub bit_fade_secs: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct MemError {
    pub pass: u32,
    pub pattern: Pattern,

    pub offset: u64,

    pub vaddr: u64,
    pub expected: u64,
    pub actual: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PatternResult {
    pub pass: u32,
    pub pattern: Pattern,
    pub errors: u64,
    pub secs: f64,
    pub gb_per_s: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum State {
    Preparing,
    Running,
    Waiting,
    Done,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub state: State,
    pub message: String,
    pub config: Config,
    pub locked: bool,
    pub pass: u32,
    pub pattern: Option<Pattern>,
    pub pattern_index: usize,

    pub fraction: f32,
    pub total_errors: u64,
    pub errors: Vec<MemError>,
    pub bit_histogram: Vec<u64>,
    pub results: Vec<PatternResult>,
    pub elapsed_secs: f64,
}

pub struct Run {
    pub status: Arc<Mutex<Status>>,
    pub cancel: Arc<AtomicBool>,
    progress: Arc<AtomicU64>,
    progress_total: Arc<AtomicU64>,
}

impl Run {
    pub fn snapshot(&self) -> Status {
        let mut s = self.status.lock().unwrap().clone();
        let total = self.progress_total.load(Ordering::Relaxed).max(1);
        if s.state == State::Running {
            s.fraction =
                (self.progress.load(Ordering::Relaxed) as f64 / total as f64).min(1.0) as f32;
        }
        s
    }

    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

const MAX_STORED_ERRORS: usize = 2000;
const CHUNK: usize = 1 << 16;

pub fn suggested_size() -> usize {
    let sys = sysinfo::System::new_all().ok();
    let avail = sys
        .as_ref()
        .map(|s| s.available_memory())
        .unwrap_or(1 << 30) as usize;
    let reserve = 768usize << 20;
    (avail.saturating_sub(reserve)).max(64 << 20) & !((1 << 20) - 1)
}

struct Ctx<'a> {
    cancel: &'a AtomicBool,
    progress: &'a AtomicU64,
    errors: &'a Mutex<(u64, Vec<MemError>, [u64; 64])>,
    pass: u32,
    pattern: Pattern,
    base_ptr: u64,
}

impl Ctx<'_> {
    #[inline(always)]
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    #[cold]
    fn report(&self, buf_start: *const u64, p: *const u64, expected: u64, actual: u64) {
        let offset = p as u64 - self.base_ptr;
        let _ = buf_start;
        let mut e = self.errors.lock().unwrap();
        e.0 += 1;
        let x = expected ^ actual;
        for (b, n) in e.2.iter_mut().enumerate() {
            if x >> b & 1 == 1 {
                *n += 1;
            }
        }
        if e.1.len() < MAX_STORED_ERRORS {
            e.1.push(MemError {
                pass: self.pass,
                pattern: self.pattern,
                offset,
                vaddr: p as u64,
                expected,
                actual,
            });
        }
    }
}

fn fill(ctx: &Ctx, buf: &mut [u64], f: impl Fn(usize, *const u64) -> u64) -> bool {
    let ptr = buf.as_mut_ptr();
    for (c, chunk_start) in (0..buf.len()).step_by(CHUNK).enumerate() {
        let end = (chunk_start + CHUNK).min(buf.len());
        for i in chunk_start..end {
            unsafe {
                let p = ptr.add(i);
                p.write_volatile(f(i, p));
            }
        }
        ctx.progress
            .fetch_add((end - chunk_start) as u64, Ordering::Relaxed);
        if c % 16 == 0 && ctx.cancelled() {
            return false;
        }
    }
    true
}

fn verify(ctx: &Ctx, buf: &[u64], f: impl Fn(usize, *const u64) -> u64) -> bool {
    let ptr = buf.as_ptr();
    for (c, chunk_start) in (0..buf.len()).step_by(CHUNK).enumerate() {
        let end = (chunk_start + CHUNK).min(buf.len());
        for i in chunk_start..end {
            unsafe {
                let p = ptr.add(i);
                let want = f(i, p);
                let got = p.read_volatile();
                if got != want {
                    ctx.report(ptr, p, want, got);
                }
            }
        }
        ctx.progress
            .fetch_add((end - chunk_start) as u64, Ordering::Relaxed);
        if c % 16 == 0 && ctx.cancelled() {
            return false;
        }
    }
    true
}

#[inline(always)]
fn xorshift(mut x: u64) -> u64 {
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    x
}

#[inline(always)]
fn rnd(seed: u64, i: usize) -> u64 {
    xorshift(xorshift(seed ^ (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)) | 1)
}

fn run_pattern(ctx: &Ctx, buf: &mut [u64], fade_secs: u64) -> bool {
    match ctx.pattern {
        Pattern::AddressInAddress => {
            fill(ctx, buf, |_, p| p as u64)
                && verify(ctx, buf, |_, p| p as u64)
                && fill(ctx, buf, |_, p| !(p as u64))
                && verify(ctx, buf, |_, p| !(p as u64))
        }
        Pattern::Checkerboard => {
            let a = 0x5555_5555_5555_5555u64;
            let pat = move |i: usize, _: *const u64| if i.is_multiple_of(2) { a } else { !a };
            let inv = move |i: usize, _: *const u64| if i.is_multiple_of(2) { !a } else { a };
            fill(ctx, buf, pat)
                && verify(ctx, buf, pat)
                && fill(ctx, buf, inv)
                && verify(ctx, buf, inv)
        }
        Pattern::WalkingOnes | Pattern::WalkingZeros => {
            let zeros = ctx.pattern == Pattern::WalkingZeros;
            for r in 0..64usize {
                let f = move |i: usize, _: *const u64| {
                    let v = 1u64 << ((i + r) % 64);
                    if zeros { !v } else { v }
                };
                if !(fill(ctx, buf, f) && verify(ctx, buf, f)) {
                    return false;
                }
            }
            true
        }
        Pattern::MovingInversions => {
            for p in [0u64, !0u64, 0x0F0F_0F0F_0F0F_0F0F, 0x1234_5678_9ABC_DEF0] {
                if !fill(ctx, buf, |_, _| p) {
                    return false;
                }

                let ptr = buf.as_mut_ptr();
                for i in 0..buf.len() {
                    unsafe {
                        let q = ptr.add(i);
                        let got = q.read_volatile();
                        if got != p {
                            ctx.report(ptr, q, p, got);
                        }
                        q.write_volatile(!p);
                    }
                    if i % CHUNK == 0 {
                        ctx.progress.fetch_add(CHUNK as u64, Ordering::Relaxed);
                        if ctx.cancelled() {
                            return false;
                        }
                    }
                }

                for i in (0..buf.len()).rev() {
                    unsafe {
                        let q = ptr.add(i);
                        let got = q.read_volatile();
                        if got != !p {
                            ctx.report(ptr, q, !p, got);
                        }
                        q.write_volatile(p);
                    }
                    if i % CHUNK == 0 {
                        ctx.progress.fetch_add(CHUNK as u64, Ordering::Relaxed);
                        if ctx.cancelled() {
                            return false;
                        }
                    }
                }
            }
            true
        }
        Pattern::Random => {
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(42)
                | 1;
            let f = move |i: usize, _: *const u64| rnd(seed, i);
            let g = move |i: usize, _: *const u64| !rnd(seed, i);
            fill(ctx, buf, f) && verify(ctx, buf, f) && fill(ctx, buf, g) && verify(ctx, buf, g)
        }
        Pattern::Modulo20 => {
            let p = 0xA5A5_5A5A_C3C3_3C3Cu64;
            for off in 0..20usize {
                let f = move |i: usize, _: *const u64| if i % 20 == off { p } else { !p };
                if !fill(ctx, buf, f) {
                    return false;
                }

                let ptr = buf.as_ptr();
                let mut i = off;
                while i < buf.len() {
                    unsafe {
                        let q = ptr.add(i);
                        let got = q.read_volatile();
                        if got != p {
                            ctx.report(ptr, q, p, got);
                        }
                    }
                    i += 20;
                }
                ctx.progress.fetch_add(buf.len() as u64, Ordering::Relaxed);
                if ctx.cancelled() {
                    return false;
                }
            }
            true
        }
        Pattern::BitFade => {
            for p in [0u64, !0u64] {
                if !fill(ctx, buf, |_, _| p) {
                    return false;
                }
                let until = Instant::now() + Duration::from_secs(fade_secs);
                while Instant::now() < until {
                    if ctx.cancelled() {
                        return false;
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
                if !verify(ctx, buf, |_, _| p) {
                    return false;
                }
            }
            true
        }
    }
}

struct Buffer {
    ptr: *mut u64,
    words: usize,
    layout: std::alloc::Layout,
    locked: bool,
}

unsafe impl Send for Buffer {}

impl Buffer {
    fn new(bytes: usize) -> Option<Self> {
        let words = bytes / 8;
        let layout = std::alloc::Layout::from_size_align(words * 8, 16384).ok()?;
        let ptr = unsafe { std::alloc::alloc(layout) } as *mut u64;
        if ptr.is_null() {
            return None;
        }
        #[cfg(unix)]
        let locked = unsafe { mlock(ptr as *const _, words * 8) == 0 };
        #[cfg(windows)]
        let locked = win_lock(ptr as *const _, words * 8);
        Some(Self {
            ptr,
            words,
            layout,
            locked,
        })
    }

    fn slice(&mut self) -> &mut [u64] {
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.words) }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        #[cfg(unix)]
        if self.locked {
            unsafe { munlock(self.ptr as *const _, self.words * 8) };
        }
        #[cfg(windows)]
        if self.locked {
            unsafe { VirtualUnlock(self.ptr as *const _, self.words * 8) };
        }
        unsafe { std::alloc::dealloc(self.ptr as *mut u8, self.layout) };
    }
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut std::ffi::c_void;
    fn SetProcessWorkingSetSize(p: *mut std::ffi::c_void, min: usize, max: usize) -> i32;
    fn VirtualLock(addr: *const std::ffi::c_void, len: usize) -> i32;
    fn VirtualUnlock(addr: *const std::ffi::c_void, len: usize) -> i32;
}

#[cfg(windows)]
fn win_lock(ptr: *const std::ffi::c_void, len: usize) -> bool {
    const MB: usize = 1 << 20;
    unsafe {
        SetProcessWorkingSetSize(GetCurrentProcess(), len + 64 * MB, len + 256 * MB) != 0
            && VirtualLock(ptr, len) != 0
    }
}

#[cfg(unix)]
unsafe extern "C" {
    fn mlock(addr: *const std::ffi::c_void, len: usize) -> i32;
    fn munlock(addr: *const std::ffi::c_void, len: usize) -> i32;
}

pub fn start(cfg: Config) -> Run {
    let status = Arc::new(Mutex::new(Status {
        state: State::Preparing,
        message: "Выделяю память...".into(),
        config: cfg.clone(),
        locked: false,
        pass: 0,
        pattern: None,
        pattern_index: 0,
        fraction: 0.0,
        total_errors: 0,
        errors: vec![],
        bit_histogram: vec![0; 64],
        results: vec![],
        elapsed_secs: 0.0,
    }));
    let run = Run {
        status: status.clone(),
        cancel: Arc::new(AtomicBool::new(false)),
        progress: Arc::new(AtomicU64::new(0)),
        progress_total: Arc::new(AtomicU64::new(1)),
    };
    let (cancel, progress, total) = (
        run.cancel.clone(),
        run.progress.clone(),
        run.progress_total.clone(),
    );

    std::thread::spawn(move || {
        let t0 = Instant::now();
        let set = |f: &dyn Fn(&mut Status)| f(&mut status.lock().unwrap());

        let Some(mut buf) = Buffer::new(cfg.size_bytes) else {
            set(&|s| {
                s.state = State::Failed;
                s.message =
                    "Не удалось выделить память такого объёма. Уменьшите размер теста.".into();
            });
            return;
        };
        let locked = buf.locked;
        let base = buf.ptr as u64;
        set(&|s| {
            s.locked = locked;
            s.message = if locked {
                "Память закреплена в ОЗУ (mlock)".into()
            } else {
                "Не удалось закрепить память (mlock) - ОС может выгрузить её в своп; уменьшите объём".into()
            };
        });

        let errors = Mutex::new((0u64, Vec::new(), [0u64; 64]));
        let threads = cfg.threads.max(1);
        let mut aborted = false;

        'outer: for pass in 1..=cfg.passes {
            for (pi, &pattern) in cfg.patterns.iter().enumerate() {
                let words = buf.words as u64;
                progress.store(0, Ordering::Relaxed);
                total.store(words * pattern.sweeps(), Ordering::Relaxed);
                set(&|s| {
                    s.state = if pattern == Pattern::BitFade {
                        State::Waiting
                    } else {
                        State::Running
                    };
                    s.pass = pass;
                    s.pattern = Some(pattern);
                    s.pattern_index = pi;
                });
                let before = errors.lock().unwrap().0;
                let tp = Instant::now();
                let slice = buf.slice();
                let per = slice.len().div_ceil(threads);
                let ok = std::thread::scope(|sc| {
                    let handles: Vec<_> = slice
                        .chunks_mut(per)
                        .map(|chunk| {
                            let ctx = Ctx {
                                cancel: &cancel,
                                progress: &progress,
                                errors: &errors,
                                pass,
                                pattern,
                                base_ptr: base,
                            };
                            sc.spawn(move || run_pattern(&ctx, chunk, cfg.bit_fade_secs))
                        })
                        .collect();
                    handles.into_iter().all(|h| h.join().unwrap_or(false))
                });
                let secs = tp.elapsed().as_secs_f64();
                let (cnt, list, hist) = {
                    let e = errors.lock().unwrap();
                    (e.0, e.1.clone(), e.2)
                };
                set(&|s| {
                    s.total_errors = cnt;
                    s.errors = list.clone();
                    s.bit_histogram = hist.to_vec();
                    s.elapsed_secs = t0.elapsed().as_secs_f64();
                    if ok {
                        let traffic = (buf_words_bytes(words) * pattern.sweeps()) as f64;
                        s.results.push(PatternResult {
                            pass,
                            pattern,
                            errors: cnt - before,
                            secs,
                            gb_per_s: if pattern == Pattern::BitFade {
                                0.0
                            } else {
                                traffic / secs / 1e9
                            },
                        });
                    }
                });
                if !ok {
                    aborted = true;
                    break 'outer;
                }
            }
        }
        drop(buf);
        set(&|s| {
            s.elapsed_secs = t0.elapsed().as_secs_f64();
            s.fraction = 1.0;
            if aborted {
                s.state = State::Cancelled;
                s.message = "Тест остановлен".into();
            } else {
                s.state = State::Done;
                s.message = if s.total_errors == 0 {
                    "Ошибок не найдено".into()
                } else {
                    format!("НАЙДЕНО ОШИБОК: {}", s.total_errors)
                };
            }
        });
    });
    run
}

fn buf_words_bytes(words: u64) -> u64 {
    words * 8
}

pub fn analyze(hist: &[u64]) -> Vec<String> {
    let total: u64 = hist.iter().sum();
    if total == 0 {
        return vec![];
    }
    let mut out = vec![];
    let bad: Vec<usize> = (0..64).filter(|&b| hist[b] > 0).collect();
    out.push(format!(
        "Сбойные биты (линии данных): {}",
        bad.iter()
            .map(|b| b.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    ));

    let mut lanes = [0u64; 8];
    for (b, &n) in hist.iter().enumerate() {
        lanes[b / 8] += n;
    }
    let hot: Vec<String> = lanes
        .iter()
        .enumerate()
        .filter(|(_, n)| **n > 0)
        .map(|(i, n)| format!("байт {i} (биты {}-{}): {n}", i * 8, i * 8 + 7))
        .collect();
    out.push(format!("По байтовым линиям: {}", hot.join("; ")));
    if bad.len() == 1 {
        out.push(
            "Все ошибки в одном бите - похоже на дефект одной линии данных или одной микросхемы."
                .into(),
        );
    } else if hot.len() == 1 {
        out.push("Ошибки сосредоточены в одной байтовой линии - вероятна неисправность одной микросхемы (или канала) памяти.".into());
    } else if bad.len() > 16 {
        out.push("Ошибки разбросаны по многим битам - вероятны проблемы питания, разгона, перегрева или контроллера памяти.".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx<'a>(
        cancel: &'a AtomicBool,
        progress: &'a AtomicU64,
        errors: &'a Mutex<(u64, Vec<MemError>, [u64; 64])>,
        base: u64,
    ) -> Ctx<'a> {
        Ctx {
            cancel,
            progress,
            errors,
            pass: 1,
            pattern: Pattern::Random,
            base_ptr: base,
        }
    }

    #[test]
    fn detects_injected_bit_flip() {
        let mut buf = vec![0u64; 4096];
        let (cancel, progress, errors) = (
            AtomicBool::new(false),
            AtomicU64::new(0),
            Mutex::new((0, vec![], [0u64; 64])),
        );
        let base = buf.as_ptr() as u64;
        let c = ctx(&cancel, &progress, &errors, base);
        let f = |i: usize, _: *const u64| rnd(7, i);
        assert!(fill(&c, &mut buf, f));
        buf[1234] ^= 1 << 37;
        assert!(verify(&c, &buf, f));
        let e = errors.lock().unwrap();
        assert_eq!(e.0, 1);
        assert_eq!(e.1[0].offset, 1234 * 8);
        assert_eq!(e.2[37], 1);
        assert_eq!(e.2.iter().sum::<u64>(), 1);
        drop(e);
        let a = analyze(&errors.lock().unwrap().2);
        assert!(a.iter().any(|l| l.contains("одном бите")));
    }

    #[test]
    fn clean_memory_has_no_errors() {
        let run = start(Config {
            size_bytes: 8 << 20,
            passes: 1,
            threads: 2,
            patterns: Pattern::ALL
                .iter()
                .copied()
                .filter(|p| *p != Pattern::BitFade)
                .collect(),
            bit_fade_secs: 0,
        });
        loop {
            std::thread::sleep(Duration::from_millis(50));
            let s = run.snapshot();
            if s.state == State::Done {
                assert_eq!(s.total_errors, 0);
                assert_eq!(s.results.len(), 7);
                break;
            }
            assert!(
                !matches!(s.state, State::Failed | State::Cancelled),
                "{}",
                s.message
            );
        }
    }
}

pub fn to_section(s: &Status) -> crate::model::Section {
    use crate::model::{Level, Section};
    let mut sec = Section::new("test_ram", "Тест оперативной памяти");
    let g = sec.group("Параметры");
    g.row("Объём", format!("{} МБ", s.config.size_bytes >> 20));
    g.row("Проходов", s.config.passes);
    g.row(
        "Память закреплена (mlock)",
        if s.locked { "да" } else { "нет" },
    );
    g.row("Длительность", crate::util::duration(s.elapsed_secs as u64));
    let g = sec.group("Паттерны");
    for r in &s.results {
        g.row_lvl(
            format!("{}, проход {}", r.pattern.title(), r.pass),
            format!("ошибок {}, {:.1} ГБ/с", r.errors, r.gb_per_s),
            if r.errors > 0 { Level::Crit } else { Level::Ok },
        );
    }
    match (s.state, s.total_errors) {
        (_, n) if n > 0 => sec.find(
            Level::Crit,
            format!("Ошибки оперативной памяти: {n}"),
            analyze(&s.bit_histogram).join(" "),
        ),
        (State::Done, _) => sec.find(
            Level::Ok,
            "Оперативная память: ошибок нет",
            format!(
                "Проверено {} МБ, {} паттернов.",
                s.config.size_bytes >> 20,
                s.results.len()
            ),
        ),
        _ => sec.find(Level::Warn, "Тест памяти не завершён", s.message.clone()),
    }
    sec
}
