use crate::model::{Job, Report};
use crate::{complaint, cputest, gputest, html, memtest, sections, verdict};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const STEPS: u32 = 5;

pub fn run(job: Job, quick: bool, cancel: &AtomicBool, progress: &dyn Fn(u32, String)) -> Report {
    progress(1, "Диагностика всех узлов...".into());
    let mut r = sections::collect(&[]);
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);

    if !cancel.load(Ordering::Relaxed) {
        progress(2, "Тест оперативной памяти...".into());
        let size = memtest::suggested_size().min(if quick { 512 << 20 } else { 2048 << 20 });
        let run = memtest::start(memtest::Config {
            size_bytes: size,
            passes: 1,
            threads,
            patterns: memtest::Pattern::ALL
                .iter()
                .copied()
                .filter(|p| *p != memtest::Pattern::BitFade)
                .collect(),
            bit_fade_secs: 0,
        });
        let s = loop {
            std::thread::sleep(Duration::from_millis(250));
            if cancel.load(Ordering::Relaxed) {
                run.stop();
            }
            let s = run.snapshot();
            if matches!(
                s.state,
                memtest::State::Done | memtest::State::Cancelled | memtest::State::Failed
            ) {
                break s;
            }
            if let Some(p) = s.pattern {
                progress(
                    2,
                    format!(
                        "Тест оперативной памяти: {} ({:.0}%)",
                        p.title(),
                        s.fraction * 100.0
                    ),
                );
            }
        };
        r.sections.push(memtest::to_section(&s));
    }

    if !cancel.load(Ordering::Relaxed) {
        progress(3, "Тест видеопамяти...".into());
        if let Some(a) = gputest::adapters()
            .into_iter()
            .find(|a| a.kind != "программная (CPU)")
        {
            let size = gputest::suggested_mb(&a).min(if quick { 512 } else { 2048 });
            let run = gputest::start(gputest::Config {
                adapter: a.index,
                size_mb: size,
                passes: 1,
                fade_secs: 0,
            });
            let s = loop {
                std::thread::sleep(Duration::from_millis(250));
                if cancel.load(Ordering::Relaxed) {
                    run.stop();
                }
                let s = run.snapshot();
                if matches!(
                    s.state,
                    gputest::State::Done | gputest::State::Cancelled | gputest::State::Failed
                ) {
                    break s;
                }
                if !s.step.is_empty() {
                    progress(
                        3,
                        format!("Тест видеопамяти: {} ({:.0}%)", s.step, s.fraction * 100.0),
                    );
                }
            };
            r.sections.push(gputest::to_section(&s));
        }
    }

    if !cancel.load(Ordering::Relaxed) {
        let secs = if quick { 30 } else { 120 };
        progress(4, format!("Стабильность процессора ({secs} с)..."));
        let run = cputest::start(cputest::Config {
            threads,
            duration_secs: secs,
            loads: vec![],
        });
        let s = loop {
            std::thread::sleep(Duration::from_millis(500));
            if cancel.load(Ordering::Relaxed) {
                run.stop();
            }
            let s = run.snapshot();
            if matches!(s.state, cputest::State::Done | cputest::State::Cancelled) {
                break s;
            }
            progress(
                4,
                format!(
                    "Стабильность процессора: {:.0} из {secs} с, ошибок {}",
                    s.elapsed_secs, s.total_errors
                ),
            );
        };
        r.sections.push(cputest::to_section(&s));
    }

    progress(5, "Вердикт и акт...".into());
    r.sections.insert(0, verdict::verdict(&r));

    if let Some(a) = complaint::answer(&r, &job.complaint) {
        r.sections.insert(0, a);
    }
    r.job = Some(job);
    r
}

pub fn default_dir() -> PathBuf {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".into());
    let d = PathBuf::from(home).join("Iris Reports");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn file_stem(job: &Job) -> String {
    let order: String = job
        .order
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if order.trim_matches('_').is_empty() {
        format!("akt-{}", chrono::Local::now().format("%Y%m%d-%H%M%S"))
    } else {
        format!("akt-{order}")
    }
}

pub fn save(r: &Report, html_path: &Path) -> std::io::Result<PathBuf> {
    std::fs::write(html_path, html::render(r))?;
    std::fs::write(
        html_path.with_extension("json"),
        serde_json::to_string_pretty(r).unwrap_or_default(),
    )?;
    Ok(html_path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_safe() {
        let j = |o: &str| Job {
            order: o.into(),
            ..Default::default()
        };
        assert_eq!(file_stem(&j("A-17")), "akt-A-17");
        assert_eq!(file_stem(&j("12/2026 ../x")), "akt-12_2026____x");
        assert!(file_stem(&j("")).starts_with("akt-20"));
        assert!(file_stem(&j("///")).starts_with("akt-20"));
    }
}
