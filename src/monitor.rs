use serde::Serialize;
use std::collections::VecDeque;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sysinfo::{Networks, System};

#[derive(Debug, Clone, Default, Serialize)]
pub struct Sample {
    pub t: f64,
    pub cpu: f32,
    pub cores: Vec<f32>,
    pub mem_pct: f32,
    pub swap_bytes: u64,
    pub mem_pressure: Option<i64>,
    pub gpu: Option<f32>,
    pub soc_temp: Option<f32>,
    pub ssd_temp: Option<f32>,
    pub battery_temp: Option<f32>,

    pub power_w: Option<f32>,
    pub thermal_pressure: Option<u64>,
    pub disk_read_bps: f64,
    pub disk_write_bps: f64,
    pub net_rx_bps: f64,
    pub net_tx_bps: f64,
}

pub struct Sampler {
    sys: System,
    nets: Option<Networks>,
    start: Instant,
    last: Instant,
    #[cfg(target_os = "macos")]
    last_disk: Option<(u64, u64)>,
    #[cfg(not(target_os = "macos"))]
    disks: Option<sysinfo::Disks>,
}

impl Sampler {
    pub fn new() -> Self {
        let sys = System::new_all()
            .or_else(|_| System::new())
            .expect("sysinfo недоступен");
        Self {
            sys,
            nets: Networks::new_with_refreshed_list().ok(),
            start: Instant::now(),
            last: Instant::now(),
            #[cfg(target_os = "macos")]
            last_disk: None,
            #[cfg(not(target_os = "macos"))]
            disks: None,
        }
    }

    pub fn sample(&mut self) -> Sample {
        let dt = self.last.elapsed().as_secs_f64().max(0.001);
        self.last = Instant::now();
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();

        let mut s = Sample {
            t: self.start.elapsed().as_secs_f64(),
            cpu: self.sys.global_cpu_usage(),
            cores: self.sys.cpus().iter().map(|c| c.usage()).collect(),
            mem_pct: (self.sys.used_memory() as f64 / self.sys.total_memory().max(1) as f64 * 100.0)
                as f32,
            swap_bytes: self.sys.used_swap(),
            ..Default::default()
        };

        if let Some(n) = &mut self.nets {
            n.refresh(true);
            let (rx, tx) = n.iter().fold((0u64, 0u64), |a, (_, d)| {
                (a.0 + d.received(), a.1 + d.transmitted())
            });
            s.net_rx_bps = rx as f64 / dt;
            s.net_tx_bps = tx as f64 / dt;
        }

        #[cfg(not(target_os = "macos"))]
        {
            use sysinfo::Disks;
            let (mut r, mut w) = (0, 0);
            if self.disks.is_none() {
                self.disks = Disks::new_with_refreshed_list().ok();
            }
            if let Some(d) = &mut self.disks {
                d.refresh(false);
                for x in d.iter() {
                    r += x.usage().read_bytes;
                    w += x.usage().written_bytes;
                }
            }
            s.disk_read_bps = r as f64 / dt;
            s.disk_write_bps = w as f64 / dt;
        }

        #[cfg(target_os = "macos")]
        self.mac(&mut s, dt);
        s
    }

    #[cfg(target_os = "macos")]
    fn mac(&mut self, s: &mut Sample, dt: f64) {
        use crate::macos::{iokit, sensors, sysctl};

        s.mem_pressure = sysctl::int("kern.memorystatus_vm_pressure_level");
        if let Some(sw) = sysctl::swap() {
            s.swap_bytes = sw.used;
        }
        s.thermal_pressure = sensors::thermal_pressure();

        let temps = sensors::temperatures();
        let max_of = |cat: &str| {
            temps
                .iter()
                .filter(|t| sensors::category(&t.name) == cat)
                .map(|t| t.celsius as f32)
                .fold(None, |a: Option<f32>, v| Some(a.map_or(v, |a| a.max(v))))
        };
        s.soc_temp = max_of("Кристалл SoC");
        s.ssd_temp = max_of("SSD (NAND)");
        s.battery_temp = max_of("Батарея");

        for acc in iokit::services("IOAccelerator") {
            if let Some(u) = acc.property("PerformanceStatistics")["Device Utilization %"].as_f64()
            {
                s.gpu = Some(u as f32);
            }
        }

        let (mut r, mut w) = (0u64, 0u64);
        for drv in iokit::services("IOBlockStorageDriver") {
            let st = drv.property("Statistics");
            r += st["Bytes (Read)"].as_u64().unwrap_or(0);
            w += st["Bytes (Write)"].as_u64().unwrap_or(0);
        }
        if let Some((pr, pw)) = self.last_disk {
            s.disk_read_bps = r.saturating_sub(pr) as f64 / dt;
            s.disk_write_bps = w.saturating_sub(pw) as f64 / dt;
        }
        self.last_disk = Some((r, w));

        if let Some(b) = iokit::services("AppleSmartBattery").into_iter().next() {
            let p = b.properties();
            if let (Some(v), Some(a)) = (p["Voltage"].as_i64(), p["InstantAmperage"].as_i64()) {
                s.power_w = Some((v as f64 / 1000.0 * a as f64 / 1000.0) as f32);
            }
        }
    }
}

pub struct Shared {
    pub history: VecDeque<Sample>,
    pub capacity: usize,
    pub recording: Option<(std::path::PathBuf, std::fs::File)>,
}

pub type Handle = Arc<Mutex<Shared>>;

fn csv_header() -> &'static str {
    "t_s,cpu_pct,mem_pct,swap_bytes,mem_pressure,gpu_pct,soc_c,ssd_c,battery_c,power_w,thermal_pressure,disk_read_Bps,disk_write_Bps,net_rx_Bps,net_tx_Bps\n"
}

fn opt<T: std::fmt::Display>(v: Option<T>) -> String {
    v.map(|x| x.to_string()).unwrap_or_default()
}

fn csv_row(s: &Sample) -> String {
    format!(
        "{:.1},{:.1},{:.1},{},{},{},{},{},{},{},{},{:.0},{:.0},{:.0},{:.0}\n",
        s.t,
        s.cpu,
        s.mem_pct,
        s.swap_bytes,
        opt(s.mem_pressure),
        opt(s.gpu),
        opt(s.soc_temp),
        opt(s.ssd_temp),
        opt(s.battery_temp),
        opt(s.power_w),
        opt(s.thermal_pressure),
        s.disk_read_bps,
        s.disk_write_bps,
        s.net_rx_bps,
        s.net_tx_bps
    )
}

impl Shared {
    pub fn start_recording(&mut self, path: std::path::PathBuf) -> std::io::Result<()> {
        let mut f = std::fs::File::create(&path)?;
        f.write_all(csv_header().as_bytes())?;
        self.recording = Some((path, f));
        Ok(())
    }
}

pub fn spawn(interval: Duration, capacity: usize) -> Handle {
    let h: Handle = Arc::new(Mutex::new(Shared {
        history: VecDeque::with_capacity(capacity),
        capacity,
        recording: None,
    }));
    let weak = Arc::downgrade(&h);
    std::thread::spawn(move || {
        let mut sampler = Sampler::new();
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
        loop {
            let s = sampler.sample();
            let Some(h) = weak.upgrade() else { break };
            {
                let mut g = h.lock().unwrap();
                if let Some((_, f)) = &mut g.recording {
                    let _ = f.write_all(csv_row(&s).as_bytes());
                }
                if g.history.len() >= g.capacity {
                    g.history.pop_front();
                }
                g.history.push_back(s);
            }
            drop(h);
            std::thread::sleep(interval);
        }
    });
    h
}

pub fn window(hist: &[Sample], window: f64, f: impl Fn(&Sample) -> Option<f64>) -> Vec<[f64; 2]> {
    let Some(now) = hist.last().map(|s| s.t) else {
        return vec![];
    };
    hist.iter()
        .filter(|s| s.t >= now - window)
        .filter_map(|s| f(s).map(|v| [s.t - now, v]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t: f64, cpu: f32) -> Sample {
        Sample {
            t,
            cpu,
            ..Default::default()
        }
    }

    #[test]
    fn window_drops_old_points_and_ends_at_zero() {
        let hist: Vec<Sample> = (0..600).map(|i| at(i as f64, i as f32)).collect();
        let pts = window(&hist, 60.0, |s| Some(s.cpu as f64));
        assert_eq!(pts.len(), 61);
        assert_eq!(pts.first().unwrap(), &[-60.0, 539.0]);
        assert_eq!(pts.last().unwrap(), &[0.0, 599.0]);
        assert!(pts.iter().all(|p| p[0] >= -60.0 && p[0] <= 0.0));
    }

    #[test]
    fn window_skips_missing_values_and_handles_empty() {
        assert!(window(&[], 60.0, |s| Some(s.cpu as f64)).is_empty());
        let hist = vec![at(0.0, 1.0), at(1.0, 2.0)];
        assert!(window(&hist, 60.0, |s| s.gpu.map(f64::from)).is_empty());
    }
}
