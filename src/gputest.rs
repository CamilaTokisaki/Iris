use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use wgpu::util::DeviceExt;

const SHADER: &str = r#"
struct Params { mode: u32, seed: u32, rot: u32, base: u32, count: u32, p0: u32, p1: u32, p2: u32 };
struct Res {
    errors: atomic<u32>,
    nrec: atomic<u32>,
    pad0: u32,
    pad1: u32,
    hist: array<atomic<u32>, 32>,
    recs: array<vec4<u32>, 256>,
};
@group(0) @binding(0) var<storage, read_write> data: array<u32>;
@group(0) @binding(1) var<uniform> p: Params;
@group(0) @binding(2) var<storage, read_write> res: Res;

fn pcg(v: u32) -> u32 {
    let s = v * 747796405u + 2891336453u;
    let w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
    return (w >> 22u) ^ w;
}

fn pat(i: u32) -> u32 {
    let g = p.base + i;
    switch p.mode {
        case 0u: { return g; }
        case 1u: { return ~g; }
        case 2u: { return select(0xAAAAAAAAu, 0x55555555u, (i & 1u) == 0u); }
        case 3u: { return select(0x55555555u, 0xAAAAAAAAu, (i & 1u) == 0u); }
        case 4u: { return 1u << ((i + p.rot) & 31u); }
        case 5u: { return ~(1u << ((i + p.rot) & 31u)); }
        case 6u: { return pcg(g ^ p.seed); }
        case 7u: { return ~pcg(g ^ p.seed); }
        case 8u: { return 0u; }
        case 9u: { return 0xFFFFFFFFu; }
        default: { return 0u; }
    }
}

@compute @workgroup_size(256)
fn fill(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) nw: vec3<u32>) {
    let stride = nw.x * 256u;
    var i = gid.x;
    loop {
        if i >= p.count { break; }
        data[i] = pat(i);
        i = i + stride;
    }
}

@compute @workgroup_size(256)
fn check(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) nw: vec3<u32>) {
    let stride = nw.x * 256u;
    var i = gid.x;
    loop {
        if i >= p.count { break; }
        let want = pat(i);
        let got = data[i];
        if got != want {
            atomicAdd(&res.errors, 1u);
            let x = want ^ got;
            for (var b = 0u; b < 32u; b = b + 1u) {
                if ((x >> b) & 1u) == 1u { atomicAdd(&res.hist[b], 1u); }
            }
            let k = atomicAdd(&res.nrec, 1u);
            if k < 256u { res.recs[k] = vec4<u32>(i, want, got, p.base); }
        }
        i = i + stride;
    }
}
"#;

const RES_SIZE: u64 = 4 * (4 + 32) + 16 * 256;
const MAX_REC: usize = 256;

fn pcg(v: u32) -> u32 {
    let s = v.wrapping_mul(747796405).wrapping_add(2891336453);
    let w = ((s >> ((s >> 28) + 4)) ^ s).wrapping_mul(277803737);
    (w >> 22) ^ w
}

#[derive(Debug, Clone, Serialize)]
pub struct Adapter {
    pub index: usize,
    pub name: String,
    pub backend: String,
    pub kind: String,
    pub vendor: String,
    pub driver: String,
    pub max_buffer: u64,
}

fn vendor_name(id: u32) -> &'static str {
    match id {
        0x10DE => "NVIDIA",
        0x1002 | 0x1022 => "AMD",
        0x8086 => "Intel",
        0x106B => "Apple",
        0x5143 => "Qualcomm",
        0x13B5 => "ARM",
        _ => "?",
    }
}

fn instance() -> wgpu::Instance {
    #[cfg(windows)]
    return wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::from_env().unwrap_or(wgpu::Backends::DX12),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    #[cfg(not(windows))]
    wgpu::Instance::default()
}

fn real_adapters() -> Vec<wgpu::Adapter> {
    let all = pollster::block_on(instance().enumerate_adapters(wgpu::Backends::all()));
    let cpu = |a: &wgpu::Adapter| a.get_info().device_type == wgpu::DeviceType::Cpu;
    if all.iter().all(cpu) {
        return all;
    }
    all.into_iter().filter(|a| !cpu(a)).collect()
}

pub fn adapters() -> Vec<Adapter> {
    real_adapters()
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let info = a.get_info();
            let l = a.limits();
            Adapter {
                index: i,
                name: info.name.clone(),
                backend: format!("{:?}", info.backend),
                kind: match info.device_type {
                    wgpu::DeviceType::DiscreteGpu => "дискретная".into(),
                    wgpu::DeviceType::IntegratedGpu => "встроенная".into(),
                    wgpu::DeviceType::VirtualGpu => "виртуальная".into(),
                    wgpu::DeviceType::Cpu => "программная (CPU)".into(),
                    wgpu::DeviceType::Other => "другая".into(),
                },
                vendor: if info.vendor == 0 && info.name.starts_with("Apple") {
                    "Apple".into()
                } else {
                    format!("{} (0x{:04X})", vendor_name(info.vendor), info.vendor)
                },
                driver: format!("{} {}", info.driver, info.driver_info)
                    .trim()
                    .to_string(),
                max_buffer: l.max_buffer_size.min(l.max_storage_buffer_binding_size),
            }
        })
        .collect()
}

pub fn suggested_mb(a: &Adapter) -> u32 {
    let ram = sysinfo::System::new_all()
        .ok()
        .map(|s| s.total_memory())
        .unwrap_or(4 << 30);
    if a.kind == "дискретная" {
        1024
    } else {
        ((ram / 4) >> 20) as u32
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Config {
    pub adapter: usize,
    pub size_mb: u32,
    pub passes: u32,
    pub fade_secs: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct GpuError {
    pub step: String,
    pub block: u32,
    pub offset: u64,
    pub expected: u32,
    pub actual: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct StepResult {
    pub pass: u32,
    pub name: String,
    pub errors: u64,
    pub secs: f64,
    pub gb_per_s: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum State {
    Preparing,
    Running,
    Done,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub state: State,
    pub message: String,
    pub adapter: Option<Adapter>,
    pub allocated_mb: u64,
    pub blocks: u32,
    pub selftest: Option<bool>,
    pub step: String,
    pub fraction: f32,
    pub total_errors: u64,
    pub errors: Vec<GpuError>,
    pub bit_histogram: Vec<u64>,
    pub results: Vec<StepResult>,
    pub elapsed_secs: f64,
}

pub struct Run {
    pub status: Arc<Mutex<Status>>,
    pub cancel: Arc<AtomicBool>,
}

impl Run {
    pub fn snapshot(&self) -> Status {
        self.status.lock().unwrap().clone()
    }
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    fill: wgpu::ComputePipeline,
    check: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    params: wgpu::Buffer,
    res: wgpu::Buffer,
    staging: wgpu::Buffer,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    mode: u32,
    seed: u32,
    rot: u32,
    base: u32,
    count: u32,
    p0: u32,
    p1: u32,
    p2: u32,
}

struct Block {
    buf: wgpu::Buffer,
    words: u32,
    base: u32,
    bind: wgpu::BindGroup,
}

struct Readout {
    errors: u64,
    hist: [u64; 32],
    recs: Vec<[u32; 4]>,
}

impl Gpu {
    fn new(adapter: &wgpu::Adapter) -> Result<Self, String> {
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("iris-gputest"),
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .map_err(|e| format!("не удалось открыть GPU: {e}"))?;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("iris-vram"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let storage = |binding, read_only| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("iris-vram"),
            entries: &[
                storage(0, false),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                storage(2, false),
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("iris-vram"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let mk = |entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pl),
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let fill = mk("fill");
        let check = mk("check");
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("params"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let res = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("res"),
            contents: &vec![0u8; RES_SIZE as usize],
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
        });
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("staging"),
            size: RES_SIZE,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Ok(Self {
            device,
            queue,
            fill,
            check,
            layout,
            params,
            res,
            staging,
        })
    }

    fn wait(&self) {
        let _ = self.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        });
    }

    fn allocate(&self, total: u64, chunk: u64) -> Vec<Block> {
        let mut out = vec![];
        let mut done = 0u64;
        let mut base = 0u64;
        while done < total {
            let size = chunk.min(total - done) & !3;
            if size < 1 << 20 {
                break;
            }
            let scope = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
            let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vram-block"),
                size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            if pollster::block_on(scope.pop()).is_some() {
                break;
            }
            let words = (size / 4) as u32;
            let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: self.params.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: self.res.as_entire_binding(),
                    },
                ],
            });
            out.push(Block {
                buf,
                words,
                base: base as u32,
                bind,
            });
            base += words as u64;
            done += size;
            if base > u32::MAX as u64 {
                break;
            }
        }
        out
    }

    fn dispatch(&self, pipe: &wgpu::ComputePipeline, b: &Block, mode: u32, seed: u32, rot: u32) {
        let p = Params {
            mode,
            seed,
            rot,
            base: b.base,
            count: b.words,
            p0: 0,
            p1: 0,
            p2: 0,
        };
        self.queue
            .write_buffer(&self.params, 0, bytemuck::bytes_of(&p));
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, &b.bind, &[]);
            pass.dispatch_workgroups(b.words.div_ceil(256).min(65535), 1, 1);
        }
        self.queue.submit([enc.finish()]);
        self.wait();
    }

    fn clear_res(&self) {
        self.queue
            .write_buffer(&self.res, 0, &vec![0u8; RES_SIZE as usize]);
    }

    fn read_res(&self) -> Result<Readout, String> {
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(&self.res, 0, &self.staging, 0, RES_SIZE);
        self.queue.submit([enc.finish()]);
        let slice = self.staging.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.wait();
        let words: Vec<u32> = {
            let view = slice
                .get_mapped_range()
                .map_err(|e| format!("не удалось прочитать результат с GPU: {e:?}"))?;
            bytemuck::cast_slice(&view).to_vec()
        };
        self.staging.unmap();
        let mut hist = [0u64; 32];
        for (i, h) in hist.iter_mut().enumerate() {
            *h = words[4 + i] as u64;
        }
        let n = (words[1] as usize).min(MAX_REC);
        let recs = (0..n)
            .map(|k| {
                let o = 36 + k * 4;
                [words[o], words[o + 1], words[o + 2], words[o + 3]]
            })
            .collect();
        Ok(Readout {
            errors: words[0] as u64,
            hist,
            recs,
        })
    }
}

fn steps() -> Vec<(&'static str, u32, u32)> {
    vec![
        ("Адрес в адресе", 0, 1),
        ("Инверсный адрес", 1, 1),
        ("Шахматка", 2, 1),
        ("Инверсная шахматка", 3, 1),
        ("Бегущая единица", 4, 32),
        ("Бегущий ноль", 5, 32),
        ("Случайные данные", 6, 1),
        ("Инверсные случайные", 7, 1),
    ]
}

pub fn start(cfg: Config) -> Run {
    let status = Arc::new(Mutex::new(Status {
        state: State::Preparing,
        message: "Открываю GPU...".into(),
        adapter: None,
        allocated_mb: 0,
        blocks: 0,
        selftest: None,
        step: String::new(),
        fraction: 0.0,
        total_errors: 0,
        errors: vec![],
        bit_histogram: vec![0; 32],
        results: vec![],
        elapsed_secs: 0.0,
    }));
    let run = Run {
        status: status.clone(),
        cancel: Arc::new(AtomicBool::new(false)),
    };
    let cancel = run.cancel.clone();
    std::thread::spawn(move || {
        let t0 = Instant::now();
        let set = |f: &dyn Fn(&mut Status)| f(&mut status.lock().unwrap());
        let fail = |m: String| {
            set(&|s| {
                s.state = State::Failed;
                s.message = m.clone();
            })
        };

        let list = real_adapters();
        let Some(adapter) = list.get(cfg.adapter) else {
            return fail("GPU не найден".into());
        };
        let info = adapters().into_iter().nth(cfg.adapter);
        set(&|s| s.adapter = info.clone());
        let gpu = match Gpu::new(adapter) {
            Ok(g) => g,
            Err(e) => return fail(e),
        };
        let chunk = info
            .as_ref()
            .map(|a| a.max_buffer)
            .unwrap_or(256 << 20)
            .min(512 << 20);
        set(&|s| s.message = "Выделяю видеопамять...".into());
        let blocks = gpu.allocate((cfg.size_mb as u64) << 20, chunk);
        if blocks.is_empty() {
            return fail("Драйвер не выделил ни одного блока видеопамяти".into());
        }
        let allocated: u64 = blocks.iter().map(|b| b.words as u64 * 4).sum();
        set(&|s| {
            s.allocated_mb = allocated >> 20;
            s.blocks = blocks.len() as u32;
            s.message = format!("Выделено {} МБ в {} блоках", allocated >> 20, blocks.len());
        });

        let b0 = &blocks[0];
        let seed = 0x1234_5678u32;
        gpu.clear_res();
        gpu.dispatch(&gpu.fill, b0, 6, seed, 0);
        let idx = (b0.words / 3).max(1);
        let good = pcg(b0.base.wrapping_add(idx) ^ seed);
        gpu.queue
            .write_buffer(&b0.buf, idx as u64 * 4, &(good ^ (1 << 13)).to_le_bytes());
        gpu.dispatch(&gpu.check, b0, 6, seed, 0);
        let r = match gpu.read_res() {
            Ok(r) => r,
            Err(e) => return fail(e),
        };
        let ok = r.errors == 1 && r.hist[13] == 1 && r.recs.first().is_some_and(|x| x[0] == idx);
        set(&|s| s.selftest = Some(ok));
        if !ok {
            return fail(format!(
                "Самопроверка не пройдена (найдено {} ошибок вместо 1) - результатам на этом GPU доверять нельзя",
                r.errors
            ));
        }

        let mut plan: Vec<(String, u32, u32)> = vec![];
        for (name, mode, rots) in steps() {
            for rot in 0..rots {
                let n = if rots > 1 {
                    format!("{name} (сдвиг {rot})")
                } else {
                    name.to_string()
                };
                plan.push((n, mode, rot));
            }
        }
        if cfg.fade_secs > 0 {
            plan.push(("Удержание: нули".into(), 8, 0));
            plan.push(("Удержание: единицы".into(), 9, 0));
        }
        let total_steps = (plan.len() as u32 * cfg.passes).max(1);
        let mut n_done = 0u32;
        let mut hist_all = [0u64; 32];
        set(&|s| s.state = State::Running);

        'outer: for pass in 1..=cfg.passes {
            let mut group: Option<(String, u64, f64)> = None;
            for (name, mode, rot) in &plan {
                if cancel.load(Ordering::Relaxed) {
                    break 'outer;
                }
                set(&|s| {
                    s.step = name.clone();
                    s.fraction = n_done as f32 / total_steps as f32;
                    s.elapsed_secs = t0.elapsed().as_secs_f64();
                });
                let seed = (t0.elapsed().as_nanos() as u32) | 1;
                let ts = Instant::now();
                gpu.clear_res();
                for b in &blocks {
                    gpu.dispatch(&gpu.fill, b, *mode, seed, *rot);
                }
                if *mode >= 8 {
                    let until = Instant::now() + Duration::from_secs(cfg.fade_secs);
                    while Instant::now() < until && !cancel.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(200));
                    }
                }
                for b in &blocks {
                    gpu.dispatch(&gpu.check, b, *mode, seed, *rot);
                }
                let r = match gpu.read_res() {
                    Ok(r) => r,
                    Err(e) => return fail(e),
                };
                let secs = ts.elapsed().as_secs_f64();
                for (a, h) in hist_all.iter_mut().zip(r.hist) {
                    *a += h;
                }
                let base_name = name.split(" (сдвиг").next().unwrap_or(name).to_string();
                set(&|s| {
                    s.total_errors += r.errors;
                    s.bit_histogram = hist_all.to_vec();
                    for rec in &r.recs {
                        if s.errors.len() < 1000 {
                            let block =
                                blocks.iter().position(|b| b.base == rec[3]).unwrap_or(0) as u32;
                            s.errors.push(GpuError {
                                step: name.clone(),
                                block,
                                offset: rec[0] as u64 * 4,
                                expected: rec[1],
                                actual: rec[2],
                            });
                        }
                    }
                });
                group = match group.take() {
                    Some((g, e, t)) if g == base_name => Some((g, e + r.errors, t + secs)),
                    Some((g, e, t)) => {
                        push_result(&status, pass, &g, e, t, allocated, *mode >= 8);
                        Some((base_name, r.errors, secs))
                    }
                    None => Some((base_name, r.errors, secs)),
                };
                n_done += 1;
            }
            if let Some((g, e, t)) = group {
                push_result(
                    &status,
                    pass,
                    &g,
                    e,
                    t,
                    allocated,
                    g.starts_with("Удержание"),
                );
            }
        }
        let cancelled = cancel.load(Ordering::Relaxed);
        set(&|s| {
            s.elapsed_secs = t0.elapsed().as_secs_f64();
            s.fraction = 1.0;
            s.state = if cancelled {
                State::Cancelled
            } else {
                State::Done
            };
            s.message = if cancelled {
                "Тест остановлен".into()
            } else if s.total_errors == 0 {
                format!(
                    "Ошибок не найдено, проверено {} МБ видеопамяти",
                    allocated >> 20
                )
            } else {
                format!("НАЙДЕНО ОШИБОК ВИДЕОПАМЯТИ: {}", s.total_errors)
            };
        });
    });
    run
}

fn push_result(
    status: &Arc<Mutex<Status>>,
    pass: u32,
    name: &str,
    errors: u64,
    secs: f64,
    bytes: u64,
    fade: bool,
) {
    let rotations = if name.starts_with("Бегущ") {
        32.0
    } else {
        1.0
    };
    let gbps = if fade {
        0.0
    } else {
        bytes as f64 * 2.0 * rotations / secs / 1e9
    };
    status.lock().unwrap().results.push(StepResult {
        pass,
        name: name.to_string(),
        errors,
        secs,
        gb_per_s: gbps,
    });
}

pub fn analyze(s: &Status) -> Vec<String> {
    let total: u64 = s.bit_histogram.iter().sum();
    if total == 0 {
        return vec![];
    }
    let mut out = vec![];
    let bad: Vec<usize> = (0..32).filter(|&b| s.bit_histogram[b] > 0).collect();
    out.push(format!(
        "Сбойные биты слова: {}",
        bad.iter()
            .map(|b| b.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    ));
    let mut lanes = [0u64; 4];
    for (b, n) in s.bit_histogram.iter().enumerate() {
        lanes[b / 8] += n;
    }
    out.push(format!(
        "По байтовым линиям: {}",
        lanes
            .iter()
            .enumerate()
            .filter(|(_, n)| **n > 0)
            .map(|(i, n)| format!("байт {i}: {n}"))
            .collect::<Vec<_>>()
            .join("; ")
    ));
    let mut blocks: Vec<u32> = s.errors.iter().map(|e| e.block).collect();
    blocks.sort();
    blocks.dedup();
    out.push(format!(
        "Ошибки в блоках памяти: {}",
        blocks
            .iter()
            .map(|b| b.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    ));
    if bad.len() <= 2 {
        out.push("Ошибки в 1-2 битах - похоже на дефект конкретной микросхемы/линии данных (на дискретной карте - один чип GDDR).".into());
    } else if bad.len() > 12 {
        out.push("Ошибки во многих битах - вероятны перегрев, нестабильное питание памяти, разгон или проблема контроллера памяти GPU.".into());
    }

    let mut ch = std::collections::BTreeMap::new();
    for e in &s.errors {
        *ch.entry((e.offset / 256) % 8).or_insert(0u32) += 1;
    }
    if ch.len() == 1 && s.errors.len() > 3 {
        out.push(format!("Все ошибки попадают в одну 256-байтовую полосу из 8 (№{}) - вероятен один канал памяти.", ch.keys().next().unwrap()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_selftest_and_short_run() {
        let list = adapters();
        let Some(a) = list.iter().find(|a| a.kind != "программная (CPU)") else {
            eprintln!("GPU не найден - тест пропущен");
            return;
        };
        let run = start(Config {
            adapter: a.index,
            size_mb: 64,
            passes: 1,
            fade_secs: 0,
        });
        loop {
            std::thread::sleep(Duration::from_millis(100));
            let s = run.snapshot();
            match s.state {
                State::Done => {
                    assert_eq!(s.selftest, Some(true));
                    assert_eq!(s.total_errors, 0);
                    assert_eq!(s.results.len(), 8);
                    break;
                }
                State::Failed | State::Cancelled => panic!("{}", s.message),
                _ => {}
            }
        }
    }
}

pub fn to_section(s: &Status) -> crate::model::Section {
    use crate::model::{Level, Section};
    let mut sec = Section::new("test_vram", "Тест видеопамяти");
    let g = sec.group("Параметры");
    if let Some(a) = &s.adapter {
        g.row("GPU", format!("{}, {}, {}", a.name, a.kind, a.backend));
    }
    g.row(
        "Проверено",
        format!("{} МБ в {} блоках", s.allocated_mb, s.blocks),
    );
    g.row_lvl(
        "Самопроверка детектора",
        match s.selftest {
            Some(true) => "пройдена",
            Some(false) => "НЕ пройдена",
            None => "-",
        },
        if s.selftest == Some(true) {
            Level::Ok
        } else {
            Level::Warn
        },
    );
    g.row("Длительность", crate::util::duration(s.elapsed_secs as u64));
    let g = sec.group("Паттерны");
    for r in &s.results {
        g.row_lvl(
            format!("{}, проход {}", r.name, r.pass),
            format!(
                "ошибок {}, {}",
                r.errors,
                if r.gb_per_s > 0.0 {
                    format!("{:.0} ГБ/с", r.gb_per_s)
                } else {
                    "-".into()
                }
            ),
            if r.errors > 0 { Level::Crit } else { Level::Ok },
        );
    }
    match (s.state, s.total_errors) {
        (_, n) if n > 0 => sec.find(
            Level::Crit,
            format!("Ошибки видеопамяти: {n}"),
            analyze(s).join(" "),
        ),
        (State::Done, _) => sec.find(
            Level::Ok,
            "Видеопамять: ошибок нет",
            format!("Проверено {} МБ.", s.allocated_mb),
        ),
        _ => sec.find(
            Level::Warn,
            "Тест видеопамяти не завершён",
            s.message.clone(),
        ),
    }
    sec
}
