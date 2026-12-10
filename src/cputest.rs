use serde::Serialize;
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Load {
    Integer,
    Float,
    Vector,
    Cache,
}

impl Load {
    pub const ALL: [Load; 4] = [Load::Integer, Load::Float, Load::Vector, Load::Cache];

    pub fn title(self) -> &'static str {
        match self {
            Load::Integer => "Целочисленная (АЛУ, умножитель)",
            Load::Float => "Плавающая точка (FMA)",
            Load::Vector => "Векторная (SIMD)",
            Load::Cache => "Кэш L1/L2 (чтение-запись)",
        }
    }
}

#[inline(never)]
fn work_int(seed: u64) -> u64 {
    let mut x = seed | 1;
    let mut acc = 0u64;
    for i in 0..200_000u64 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        acc = acc
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(x.rotate_left((i & 63) as u32));
        acc ^= ((acc as u128 * x as u128) >> 64) as u64;
    }
    black_box(acc)
}

#[inline(never)]
fn work_float(seed: u64) -> u64 {
    const N: usize = 48;
    let mut a = [[0f64; N]; N];
    let mut b = [[0f64; N]; N];
    for i in 0..N {
        for j in 0..N {
            a[i][j] = ((i * 31 + j * 17) as f64 + seed as f64 * 1e-3).sin();
            b[i][j] = ((i * 7 + j * 13) as f64 - seed as f64 * 1e-3).cos();
        }
    }
    let mut c = [[0f64; N]; N];
    for _ in 0..6 {
        for i in 0..N {
            for k in 0..N {
                let aik = a[i][k];
                for j in 0..N {
                    c[i][j] = aik.mul_add(b[k][j], c[i][j]);
                }
            }
        }
        std::mem::swap(&mut a, &mut c);
        for row in c.iter_mut() {
            row.fill(0.0);
        }

        let m = a
            .iter()
            .flatten()
            .fold(0f64, |m, v| m.max(v.abs()))
            .max(1e-300);
        for row in a.iter_mut() {
            for v in row.iter_mut() {
                *v /= m;
            }
        }
    }
    let mut h = 0u64;
    for v in a.iter().flatten() {
        h = h.rotate_left(5) ^ v.to_bits();
    }
    black_box(h)
}

#[inline(never)]
fn work_vector(seed: u64) -> u64 {
    let mut a: Vec<u32> = (0..4096u32)
        .map(|i| i.wrapping_mul(2654435761).wrapping_add(seed as u32))
        .collect();
    let mut b: Vec<u32> = (0..4096u32)
        .map(|i| i.rotate_left(7) ^ seed as u32)
        .collect();
    for r in 0..400u32 {
        for (x, y) in a.iter_mut().zip(b.iter_mut()) {
            *x = x.wrapping_mul(1664525).wrapping_add(*y ^ r);
            *y = y.wrapping_add(*x >> 3) ^ 0x5bd1_e995;
        }
    }
    let mut h = 0u64;
    for (x, y) in a.iter().zip(&b) {
        h = h
            .wrapping_mul(31)
            .wrapping_add((*x as u64) << 32 | *y as u64);
    }
    black_box(h)
}

#[inline(never)]
fn work_cache(seed: u64) -> u64 {
    let mut buf: Vec<u64> = (0..65536u64)
        .map(|i| i.wrapping_mul(0x2545_F491_4F6C_DD1D) ^ seed)
        .collect();
    let mut idx = (seed as usize) & 65535;
    let mut acc = seed;
    for _ in 0..600_000 {
        let v = buf[idx];
        acc = acc.rotate_left(9) ^ v;
        buf[idx] = v.wrapping_add(acc);
        idx = (v as usize ^ acc as usize) & 65535;
    }
    black_box(acc ^ buf[7])
}

fn compute(load: Load, seed: u64) -> u64 {
    match load {
        Load::Integer => work_int(seed),
        Load::Float => work_float(seed),
        Load::Vector => work_vector(seed),
        Load::Cache => work_cache(seed),
    }
}

const SEEDS: u64 = 8;

#[derive(Debug, Clone, Serialize)]
pub struct Config {
    pub threads: usize,
    pub duration_secs: u64,
    pub loads: Vec<Load>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadStat {
    pub thread: usize,
    pub iterations: u64,
    pub errors: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CpuError {
    pub thread: usize,
    pub load: Load,
    pub seed: u64,
    pub expected: u64,
    pub actual: u64,
    pub at_secs: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum State {
    Preparing,
    Running,
    Done,
    Cancelled,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub state: State,
    pub message: String,
    pub selftest: Option<bool>,
    pub elapsed_secs: f64,
    pub duration_secs: u64,
    pub threads: Vec<ThreadStat>,
    pub errors: Vec<CpuError>,
    pub total_errors: u64,
    pub total_iterations: u64,

    pub thermal: Vec<(f64, Option<f32>, Option<u64>)>,
}

pub struct Run {
    pub status: Arc<Mutex<Status>>,
    pub cancel: Arc<AtomicBool>,
    iters: Arc<Vec<AtomicU64>>,
    errs: Arc<Vec<AtomicU64>>,
}

impl Run {
    pub fn snapshot(&self) -> Status {
        let mut s = self.status.lock().unwrap().clone();
        for (i, t) in s.threads.iter_mut().enumerate() {
            t.iterations = self.iters[i].load(Ordering::Relaxed);
            t.errors = self.errs[i].load(Ordering::Relaxed);
        }
        s.total_iterations = s.threads.iter().map(|t| t.iterations).sum();
        s.total_errors = s.threads.iter().map(|t| t.errors).sum();
        s
    }
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn thermal_now() -> (Option<f32>, Option<u64>) {
    #[cfg(target_os = "macos")]
    {
        use crate::macos::sensors;
        let t = sensors::temperatures()
            .into_iter()
            .filter(|s| sensors::category(&s.name) == "Кристалл SoC")
            .map(|s| s.celsius as f32)
            .fold(None, |a: Option<f32>, v| Some(a.map_or(v, |a| a.max(v))));
        (t, sensors::thermal_pressure())
    }
    #[cfg(not(target_os = "macos"))]
    (None, None)
}

pub fn start(cfg: Config) -> Run {
    let n = cfg.threads.max(1);
    let status = Arc::new(Mutex::new(Status {
        state: State::Preparing,
        message: "Считаю эталонные результаты...".into(),
        selftest: None,
        elapsed_secs: 0.0,
        duration_secs: cfg.duration_secs,
        threads: (0..n)
            .map(|i| ThreadStat {
                thread: i,
                iterations: 0,
                errors: 0,
            })
            .collect(),
        errors: vec![],
        total_errors: 0,
        total_iterations: 0,
        thermal: vec![],
    }));
    let run = Run {
        status: status.clone(),
        cancel: Arc::new(AtomicBool::new(false)),
        iters: Arc::new((0..n).map(|_| AtomicU64::new(0)).collect()),
        errs: Arc::new((0..n).map(|_| AtomicU64::new(0)).collect()),
    };
    let (cancel, iters, errs) = (run.cancel.clone(), run.iters.clone(), run.errs.clone());

    std::thread::spawn(move || {
        let loads = if cfg.loads.is_empty() {
            Load::ALL.to_vec()
        } else {
            cfg.loads.clone()
        };

        let mut reference = vec![];
        let mut ref_ok = true;
        for &l in &loads {
            for s in 0..SEEDS {
                let a = compute(l, s);
                let b = compute(l, s);
                ref_ok &= a == b;
                reference.push((l, s, a));
            }
        }

        let (l0, s0, r0) = reference[0];
        let selftest = compute(l0, s0) != (r0 ^ 1) && compute(l0, s0) == r0;
        {
            let mut st = status.lock().unwrap();
            st.selftest = Some(selftest && ref_ok);
            if !ref_ok {
                st.message = "Эталонные вычисления не совпали между двумя прогонами - процессор считает неверно уже без нагрузки!".into();
            }
            st.state = State::Running;
            if ref_ok {
                st.message = format!("Нагрузка на {n} потоков, {} с", cfg.duration_secs);
            }
        }
        let reference = Arc::new(reference);
        let t0 = Instant::now();
        let deadline = t0 + Duration::from_secs(cfg.duration_secs);

        std::thread::scope(|sc| {
            for t in 0..n {
                let (reference, cancel, iters, errs, status) =
                    (reference.clone(), &cancel, &iters, &errs, &status);
                sc.spawn(move || {
                    let mut k = t;
                    while !cancel.load(Ordering::Relaxed) && Instant::now() < deadline {
                        let (load, seed, want) = reference[k % reference.len()];
                        let got = compute(load, seed);
                        iters[t].fetch_add(1, Ordering::Relaxed);
                        if got != want {
                            errs[t].fetch_add(1, Ordering::Relaxed);
                            let mut st = status.lock().unwrap();
                            if st.errors.len() < 500 {
                                st.errors.push(CpuError {
                                    thread: t,
                                    load,
                                    seed,
                                    expected: want,
                                    actual: got,
                                    at_secs: t0.elapsed().as_secs_f64(),
                                });
                            }
                        }
                        k += 1;
                    }
                });
            }

            sc.spawn(|| {
                while !cancel.load(Ordering::Relaxed) && Instant::now() < deadline {
                    let (temp, pressure) = thermal_now();
                    {
                        let mut st = status.lock().unwrap();
                        st.elapsed_secs = t0.elapsed().as_secs_f64();
                        let e = st.elapsed_secs;
                        st.thermal.push((e, temp, pressure));
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
            });
        });

        let cancelled = cancel.load(Ordering::Relaxed);
        let total: u64 = errs.iter().map(|e| e.load(Ordering::Relaxed)).sum();
        let mut st = status.lock().unwrap();
        st.elapsed_secs = t0.elapsed().as_secs_f64();
        st.state = if cancelled {
            State::Cancelled
        } else {
            State::Done
        };
        st.message = if cancelled {
            "Тест остановлен".into()
        } else if total == 0 && ref_ok {
            "Ошибок вычислений нет - процессор стабилен под нагрузкой".into()
        } else {
            format!("ОШИБКИ ВЫЧИСЛЕНИЙ: {total} - процессор нестабилен")
        };
    });
    run
}

pub fn analyze(s: &Status) -> Vec<String> {
    let mut out = vec![];
    let temps: Vec<f32> = s.thermal.iter().filter_map(|x| x.1).collect();
    if let (Some(first), Some(max)) = (temps.first(), temps.iter().cloned().reduce(f32::max)) {
        out.push(format!(
            "Температура кристалла: {first:.0} -> максимум {max:.0} °C"
        ));
    }
    let throttled = s.thermal.iter().filter(|x| x.2.unwrap_or(0) >= 2).count();
    if throttled > 0 {
        out.push(format!("Троттлинг (серьёзное тепловое давление по оценке macOS) {throttled} с из {:.0} - производительность ограничивалась нагревом.", s.elapsed_secs));
    }

    let its: Vec<u64> = s.threads.iter().map(|t| t.iterations).collect();
    if let (Some(&mx), Some(&mn)) = (its.iter().max(), its.iter().min())
        && mx > 0
    {
        if (mx as f64) < mn as f64 * 1.2 {
            out.push(format!(
                "Итераций на поток: {mn}-{mx} - ОС равномерно перекладывала потоки между ядрами."
            ));
        } else {
            out.push(format!("Итераций на поток: от {mn} до {mx} - часть потоков работала на медленных (энергоэффективных) ядрах или упиралась в троттлинг."));
        }
    }
    if s.total_errors > 0 {
        let mut by_thread: Vec<(usize, u64)> = s
            .threads
            .iter()
            .filter(|t| t.errors > 0)
            .map(|t| (t.thread, t.errors))
            .collect();
        by_thread.sort_by_key(|x| std::cmp::Reverse(x.1));
        out.push(format!(
            "Ошибки в потоках: {}",
            by_thread
                .iter()
                .map(|(t, e)| format!("№{t}: {e}"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        let mut by_load = std::collections::BTreeMap::new();
        for e in &s.errors {
            *by_load.entry(e.load.title()).or_insert(0) += 1;
        }
        out.push(format!(
            "По типу нагрузки: {}",
            by_load
                .iter()
                .map(|(k, v)| format!("{k}: {v}"))
                .collect::<Vec<_>>()
                .join("; ")
        ));
        if let Some(first) = s.errors.first() {
            out.push(format!("Первая ошибка на {:.0}-й секунде.", first.at_secs));
        }
        out.push("Ошибки при нормальной температуре чаще указывают на питание (VRM, конденсаторы) или деградацию кристалла; ошибки после нагрева - на охлаждение.".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workloads_are_deterministic() {
        for l in Load::ALL {
            assert_eq!(compute(l, 3), compute(l, 3), "{l:?}");
            assert_ne!(
                compute(l, 3),
                compute(l, 4),
                "{l:?} должна зависеть от входа"
            );
        }
    }

    #[test]
    fn short_run_has_no_errors() {
        let run = start(Config {
            threads: 2,
            duration_secs: 1,
            loads: vec![],
        });
        loop {
            std::thread::sleep(Duration::from_millis(100));
            let s = run.snapshot();
            if s.state == State::Done {
                assert_eq!(s.selftest, Some(true));
                assert_eq!(s.total_errors, 0);
                assert!(s.total_iterations > 0);
                break;
            }
        }
    }
}

pub fn to_section(s: &Status) -> crate::model::Section {
    use crate::model::{Level, Section};
    let mut sec = Section::new("test_cpu", "Тест стабильности процессора");
    let g = sec.group("Параметры");
    g.row("Потоков", s.threads.len());
    g.row("Длительность", crate::util::duration(s.elapsed_secs as u64));
    g.row("Проверено вычислений", s.total_iterations);
    g.row_lvl(
        "Эталоны совпали",
        if s.selftest == Some(true) {
            "да"
        } else {
            "нет"
        },
        if s.selftest == Some(true) {
            Level::Ok
        } else {
            Level::Crit
        },
    );
    let g = sec.group("Выводы");
    for l in analyze(s) {
        g.row("•", l);
    }
    let throttled = s.thermal.iter().filter(|x| x.2.unwrap_or(0) >= 2).count();
    if s.total_errors > 0 || s.selftest == Some(false) {
        sec.find(
            Level::Crit,
            format!(
                "Процессор ошибается под нагрузкой: {} ошибок",
                s.total_errors
            ),
            "Нестабильность вычислений: питание, перегрев или деградация кристалла.",
        );
    } else if s.state == State::Done {
        sec.find(
            Level::Ok,
            "Процессор стабилен под нагрузкой",
            format!("{} проверенных вычислений без ошибок.", s.total_iterations),
        );
    } else {
        sec.find(
            Level::Warn,
            "Тест процессора не завершён",
            s.message.clone(),
        );
    }
    if throttled as f64 > s.elapsed_secs * 0.3 {
        sec.find(Level::Warn, "Сильный троттлинг под нагрузкой", format!("{throttled} с из {:.0} система ограничивала частоты из-за нагрева - проверьте охлаждение.", s.elapsed_secs));
    }
    sec
}
