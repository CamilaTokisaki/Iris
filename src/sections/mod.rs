pub mod crashes;
pub mod hardware;
pub mod network;
pub mod power;
pub mod sleep;
pub mod startup;
pub mod storage;
pub mod system;

use crate::model::{Report, Section};
use crate::util;

pub type Collector = fn() -> Section;

pub const ALL: &[(&str, Collector)] = &[
    ("hardware", hardware::collect),
    ("system", system::collect),
    ("storage", storage::collect),
    ("ports", crate::ports::section),
    ("network", network::collect),
    ("crashes", crashes::collect),
    ("power", power::collect),
    ("sleep", sleep::collect),
    ("startup", startup::collect),
];

pub fn ids() -> Vec<&'static str> {
    ALL.iter().map(|(id, _)| *id).collect()
}

pub fn collect(only: &[String]) -> Report {
    let selected: Vec<Collector> = ALL
        .iter()
        .filter(|(id, _)| only.is_empty() || only.iter().any(|o| o == id))
        .map(|(_, f)| *f)
        .collect();
    let sections = std::thread::scope(|sc| {
        let handles: Vec<_> = selected.iter().map(|f| sc.spawn(*f)).collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    Report {
        iris_version: env!("CARGO_PKG_VERSION"),
        generated_at: util::now(),
        host: sysinfo::System::host_name().unwrap_or_default(),
        os: sysinfo::System::long_os_version().unwrap_or_default(),
        job: None,
        sections,
    }
}
