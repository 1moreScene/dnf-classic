//! Windows 自动模式只在持续绘制超预算时预热硬件。网络、模拟和垂直同步等待不参与判断。
use super::App;
use crate::canvas::{
    Canvas,
    gpu::{GpuWindow, Selection, Snapshot},
};
use anyhow::Result;
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

// 采用 docs/resources/client-performance.md 的软件帧预算和窗口帧率统计的检查周期。
// 恢复轻载须保持一个完整统计周期，避免一次受击的起始和消失阶段反复切换。
const BUDGET: Duration = Duration::from_nanos(1_000_000_000 / 600);
const CHECK: Duration = Duration::from_millis(100);
const RECOVER: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Load {
    start: Option<Instant>,
    frames: u64,
    slow: u64,
    commands: u64,
    area: u64,
    heavy: u64,
    shape: [u64; 2],
    cost: Duration,
    software: Duration,
    slower_since: Option<Instant>,
    slower: Option<Duration>,
    light_since: Option<Instant>,
    restore: bool,
}

impl Load {
    /// 按实际软件合成耗时判断超预算。GPU 合成异步执行，改用变化面积和指令数判断负载回落。
    fn observe(
        &mut self,
        now: Instant,
        gpu: bool,
        elapsed: Duration,
        damage: [usize; 3],
        cost: Duration,
    ) {
        let start = *self.start.get_or_insert(now);
        self.frames += 1;
        self.slow += u64::from(elapsed > BUDGET);
        self.commands += damage[0] as u64;
        self.area += damage[1] as u64;
        self.cost += cost;
        if now.duration_since(start) < CHECK || self.frames < 2 {
            return;
        }
        let shape = [self.commands / self.frames, self.area / self.frames];
        let average = shape[0].saturating_mul(shape[1]);
        let mean = self.cost / self.frames as u32;
        if !gpu {
            self.shape = shape;
            self.heavy = if self.slow * 2 > self.frames {
                self.software = mean;
                average
            } else {
                0
            };
        } else {
            if average <= self.heavy / 2 {
                let since = *self.light_since.get_or_insert(start);
                self.restore |= now.duration_since(since) >= RECOVER;
            } else {
                self.light_since = None;
            }
            // 只比较相近工作量下从合成开始到窗口提交的耗时，跳过垂直同步和偶发驱动停顿。
            if !self.software.is_zero()
                && mean > self.software
                && average.abs_diff(self.heavy) <= self.heavy / 4
            {
                let since = *self.slower_since.get_or_insert(start);
                // 明显变慢时连续两个周期即可确认，普通波动仍观察一秒。
                let delay = if mean >= self.software * 2 {
                    CHECK * 2
                } else {
                    RECOVER
                };
                if now.duration_since(since) >= delay {
                    self.slower = Some(mean);
                    self.restore = true;
                }
            } else {
                self.slower_since = None;
            }
        }
        self.start = Some(now);
        self.frames = 0;
        self.slow = 0;
        self.commands = 0;
        self.area = 0;
        self.cost = Duration::ZERO;
    }
}

enum Warmup {
    Surface(wgpu::Instance, mpsc::Sender<Result<wgpu::Surface<'static>>>),
    Ready(Result<(Selection, Option<Box<GpuWindow>>)>),
    Measured(Box<GpuWindow>, Workload, Duration, Result<Duration>),
    Parked(Box<GpuWindow>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Workload {
    surface: [u32; 2],
    vsync: bool,
    shape: [u64; 2],
}

impl Workload {
    /// 分别比较指令数和变化面积，避免少数全屏层与大量小贴图仅因乘积相同而共用结果。
    fn matches(self, other: Self) -> bool {
        self.same_area(other)
            && self.shape[0].abs_diff(other.shape[0]) <= self.shape[0].max(other.shape[0]) / 4
    }

    /// 客户区像素、同步模式和逻辑画布上的变化范围须同时相符。
    fn same_area(self, other: Self) -> bool {
        self.surface == other.surface
            && self.vsync == other.vsync
            && self.shape[1].abs_diff(other.shape[1]) <= self.shape[1].max(other.shape[1]) / 4
    }
}

#[derive(Clone, Copy)]
struct Timing {
    workload: Workload,
    software: Duration,
    hardware: Duration,
    fast_commands: Option<[u64; 2]>,
}

impl Timing {
    /// 同一场景的动画会增减附层。仅学习实际呈现耗时不到软件一半的帧，不把轻载或等待垂直同步的帧计入。
    fn learn(&mut self, current: Workload, cost: Duration) {
        if current.vsync || cost.is_zero() || cost * 2 > self.software {
            return;
        }
        let n = current.shape[0];
        if !self.workload.same_area(current) {
            return;
        }
        let range = self.fast_commands.get_or_insert([n, n]);
        range[0] = range[0].min(n);
        range[1] = range[1].max(n);
    }

    /// 窗口参数和变化范围一致时，允许命中同一设备已经快速处理过的指令范围。
    fn covers(&self, current: Workload) -> bool {
        let Some([low, high]) = self.fast_commands else {
            return false;
        };
        let n = current.shape[0];
        self.workload.same_area(current) && (low..=high).contains(&n)
    }
}

#[derive(Default)]
struct History(Vec<Timing>);

impl History {
    /// 仅在持续超预算时查表。最近使用的记录移到末尾。
    fn find(&mut self, workload: Workload, software: Duration) -> Option<Timing> {
        let index = self
            .0
            .iter()
            .rposition(|entry| entry.workload.matches(workload))
            .or_else(|| {
                self.0
                    .iter()
                    .rposition(|entry| entry.hardware * 2 <= software && entry.covers(workload))
            })?;
        let entry = self.0.remove(index);
        self.0.push(entry);
        Some(entry)
    }

    /// 同类实测覆盖旧值，每个窗口最多保留 16 组小型计时数据，不持有场景或纹理。
    fn save(&mut self, timing: Timing) {
        self.0
            .retain(|entry| !entry.workload.matches(timing.workload));
        if self.0.len() == 16 {
            self.0.remove(0);
        }
        self.0.push(timing);
    }
}

/// 在独立画布上实际提交并读回一次，提前执行驱动延后的管线编译。只在后台预热时等待。
fn verify_device(gpu: &mut GpuWindow, canvas: &mut Canvas) -> Result<()> {
    const WHITE: u32 = 0x00ff_ffff;
    gpu.begin(canvas);
    canvas.clear(WHITE);
    gpu.draw(canvas)?;
    gpu.readback(canvas)?;
    anyhow::ensure!(
        canvas.pixels.iter().all(|&pixel| pixel == WHITE),
        "硬件合成自检失败"
    );
    Ok(())
}

#[derive(Default)]
pub(super) struct Adaptive {
    load: Load,
    loading: Option<mpsc::Receiver<Warmup>>,
    ready: Option<Box<GpuWindow>>,
    history: History,
    first: Option<(Workload, Snapshot)>,
    active: Option<Timing>,
    reported: Option<Workload>,
}

impl App {
    /// 每次只允许一个后台任务持有设备。返回软件、预热、采样都不在窗口线程等显卡。
    pub(super) fn adjust_backend(&mut self) -> Result<()> {
        if !self.selection.adaptive || self.prepared.is_some() || !self.submitted.is_empty() {
            return Ok(());
        }
        if self.adaptive.load.restore {
            return self.park_device();
        }
        if self.gpu.is_some() || !self.receive_device() {
            return Ok(());
        }

        #[cfg(test)]
        if let Some(snapshot) = &mut self.canvas.probe
            && std::env::var_os("DNF_VERIFY_GPU_PROBE").is_some()
        {
            snapshot.expected = Some(self.canvas.pixels.clone());
        }
        let snapshot = self.canvas.probe.take();
        let state = &mut self.adaptive;
        if state.load.heavy == 0 || self.canvas.frame_damage[1] == 0 {
            state.first = None;
            if state.load.heavy == 0 {
                state.reported = None;
            }
            return Ok(());
        }
        let Some(surface) = self.surface_size else {
            return Ok(());
        };
        let workload = Workload {
            surface,
            shape: state.load.shape,
            vsync: self.assets.options.game.vertical_sync_enabled()
                && self.controller.as_ref().is_some_and(|c| c.game_keyboard()),
        };
        if let Some(timing) = state.history.find(workload, state.load.software) {
            state.first = None;
            if timing.hardware >= timing.software.min(state.load.software) {
                if self.profile.is_some() && state.reported != Some(timing.workload) {
                    eprintln!("adaptive=software_cached frame={}", self.frames);
                }
                state.reported = Some(timing.workload);
                return Ok(());
            }
            if let Some(mut gpu) = state.ready.take() {
                if let Err(err) = gpu.attach(self.window.as_ref().unwrap()) {
                    eprintln!("缓存设备无法恢复 {err:#}");
                    self.retire_failed_device();
                    return Ok(());
                }
                self.surface = None;
                self.surface_size = None;
                self.surface_invalidated = true;
                self.canvas.reset_backend(None);
                if self.profile.is_some() {
                    eprintln!("adaptive=activate frame={}", self.frames);
                }
                gpu.log();
                self.gpu = Some(gpu);
                state.active = Some(timing);
                state.load = Load {
                    heavy: state.load.heavy,
                    software: state.load.software,
                    ..Default::default()
                };
                return Ok(());
            }
        }
        if state.ready.is_none() {
            self.start_device();
            return Ok(());
        }
        if let Some(snapshot) = snapshot {
            if let Some((key, first)) = state.first.take()
                && key.matches(workload)
            {
                self.measure_device(workload, [first, snapshot]);
                return Ok(());
            }
            state.first = Some((workload, snapshot));
        }
        self.canvas.probe = Some(Snapshot::new(self.canvas.frame_damage[0]));
        Ok(())
    }

    /// 释放交换链可能等待多张已提交的图像。保留驱动设备、管线、着色器和计时结果。
    fn park_device(&mut self) -> Result<()> {
        let state = &mut self.adaptive;
        if let Some(mut timing) = state.active.take() {
            if let Some(cost) = state.load.slower {
                timing.hardware = cost;
                timing.software = state.load.software;
                timing.fast_commands = None;
            }
            state.history.save(timing);
        }
        state.load = Load::default();
        state.reported = None;
        let mut gpu = self.gpu.take().unwrap();
        let (send, receive) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("gpu-park".into())
            .spawn(move || {
                gpu.park();
                let _ = send.send(Warmup::Parked(gpu));
            });
        self.wait_for(worker, receive);
        self.canvas.reset_backend(None);
        let window = self.window.as_ref().unwrap().clone();
        self.create_software(&window)
    }

    /// 只在首次遇到陌生的持续负载时，使用暂存的原始指令在后台比较。
    fn measure_device(&mut self, workload: Workload, frames: [Snapshot; 2]) {
        let size = [self.canvas.width, self.canvas.height];
        let state = &mut self.adaptive;
        let software = state.load.software;
        let mut gpu = state.ready.take().unwrap();
        let (send, receive) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("gpu-measure".into())
            .spawn(move || {
                let result = gpu.measure(size, &frames);
                let _ = send.send(Warmup::Measured(gpu, workload, software, result));
            });
        self.wait_for(worker, receive);
    }

    /// 轮询预热、离屏计时或释放结果。硬件出错后仅对剩余候选重新评估。
    fn receive_device(&mut self) -> bool {
        let Some(worker) = &self.adaptive.loading else {
            return true;
        };
        let message = match worker.try_recv() {
            Ok(Warmup::Surface(instance, reply)) => {
                // winit 要求在窗口所属线程取得 HWND。
                let window = self.window.as_ref().unwrap().clone();
                let _ = reply.send(instance.create_surface(window).map_err(Into::into));
                return false;
            }
            Ok(message) => message,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(err) => Warmup::Ready(Err(err.into())),
        };
        self.adaptive.loading = None;
        match message {
            Warmup::Ready(Ok((selected, Some(gpu)))) => {
                self.adaptive.ready = Some(gpu);
                self.selection = selected;
            }
            Warmup::Ready(result) => {
                if let Err(err) = result {
                    eprintln!("硬件预热失败 {err:#}");
                }
                self.selection.adaptive = false;
                return false;
            }
            Warmup::Parked(gpu) => {
                self.surface_invalidated = true;
                self.adaptive.ready = Some(gpu);
                if self.profile.is_some() {
                    eprintln!("adaptive=parked frame={}", self.frames);
                }
            }
            Warmup::Measured(gpu, workload, software, Ok(hardware)) => {
                self.adaptive.ready = Some(gpu);
                self.adaptive.history.save(Timing {
                    workload,
                    software,
                    hardware,
                    fast_commands: None,
                });
                if self.profile.is_some() {
                    eprintln!(
                        "adaptive=measured frame={} cpu_us={} gpu_us={} shape={:?}",
                        self.frames,
                        software.as_micros(),
                        hardware.as_micros(),
                        workload.shape
                    );
                }
            }
            Warmup::Measured(_, _, _, Err(err)) => {
                eprintln!("硬件离屏合成失败 {err:#}");
                self.retire_failed_device();
                return false;
            }
            Warmup::Surface(..) => unreachable!(),
        }
        true
    }

    /// 仅在当前窗口没有可复用设备时创建硬件。
    fn start_device(&mut self) {
        if self.profile.is_some() {
            eprintln!("adaptive=init frame={}", self.frames);
        }
        let window = self.window.as_ref().unwrap().clone();
        let [w, h] = [self.canvas.width, self.canvas.height];
        let mut selection = self.selection.clone();
        let (send, receive) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("gpu-init".into())
            .spawn(move || {
                let result = (|| -> Result<Option<Box<GpuWindow>>> {
                    let mut canvas = Canvas::new(w, h)?;
                    while let Some(mut gpu) = selection.open(&window, &canvas, |instance, _| {
                        let (reply, answer) = mpsc::channel();
                        send.send(Warmup::Surface(instance.clone(), reply))
                            .map_err(|_| anyhow::anyhow!("窗口已关闭"))?;
                        answer.recv()?
                    })? {
                        match verify_device(&mut gpu, &mut canvas) {
                            Ok(()) => return Ok(Some(gpu)),
                            Err(error) => {
                                eprintln!("候选设备预热失败 {error:#}");
                                selection.retire();
                                canvas.reset_backend(None);
                                canvas.pixels.fill(0);
                            }
                        }
                    }
                    Ok(None)
                })();
                let _ = send.send(Warmup::Ready(result.map(|gpu| (selection, gpu))));
            });
        self.wait_for(worker, receive);
    }

    /// 无法创建工作线程时停止本窗口的自动尝试，避免每帧重复申请线程。
    fn wait_for(
        &mut self,
        worker: std::io::Result<std::thread::JoinHandle<()>>,
        receive: mpsc::Receiver<Warmup>,
    ) {
        match worker {
            Ok(_) => self.adaptive.loading = Some(receive),
            Err(err) => {
                eprintln!("无法启动硬件后台任务 {err}");
                self.selection.adaptive = false;
            }
        }
    }

    /// 切换前留出一次同步呈现，确保不会在并行线程仍持有交换链时释放设备。
    pub(super) fn switching(&self) -> bool {
        self.adaptive.load.restore
    }

    /// 仅用成功提交的帧作比较。不让更新逻辑或垂直同步的等待触发性能回退。
    pub(super) fn observe_load(
        &mut self,
        end: Instant,
        ready: Instant,
        elapsed: Duration,
        surface: [u32; 2],
    ) {
        if !self.selection.adaptive || self.frames == 0 {
            return;
        }
        let vsync = self.assets.options.game.vertical_sync_enabled()
            && self.controller.as_ref().is_some_and(|c| c.game_keyboard());
        let cost = end.saturating_duration_since(ready);
        if let Some(timing) = &mut self.adaptive.active {
            let [commands, area, _] = self.canvas.frame_damage;
            timing.learn(
                Workload {
                    surface,
                    vsync,
                    shape: [commands as u64, area as u64],
                },
                cost,
            );
        }
        self.adaptive.load.observe(
            end,
            self.gpu.is_some(),
            elapsed,
            self.canvas.frame_damage,
            if vsync && self.gpu.is_some() {
                Duration::ZERO
            } else {
                cost
            },
        );
    }

    /// 故障设备不再参与本窗口的选择。软件继续提交，若仍超预算则尝试剩余后端。
    pub(super) fn retire_failed_device(&mut self) {
        self.selection.retire();
        self.adaptive = Adaptive::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 瞬时尖峰不触发切换，持续超预算才使用硬件，零星轻载也不会提前释放。
    #[test]
    fn sustained_load_and_recovery() {
        let mut state = Load::default();
        let mut now = Instant::now();
        for i in 0..=10 {
            state.observe(
                now,
                false,
                if i == 0 { CHECK } else { Duration::ZERO },
                [20, 10, 1],
                BUDGET,
            );
            now += CHECK / 10;
        }
        assert_eq!(state.heavy, 0);
        for _ in 0..10 {
            state.observe(now, false, BUDGET * 2, [20, 10, 1], BUDGET * 2);
            now += CHECK / 10;
        }
        assert_eq!(state.heavy, 200);
        for _ in 0..30 {
            state.observe(now, true, Duration::ZERO, [0; 3], BUDGET);
            now += CHECK / 10;
        }
        assert!(!state.restore);
        for _ in 0..10 {
            state.observe(now, true, Duration::ZERO, [20, 10, 1], BUDGET);
            now += CHECK / 10;
        }
        for _ in 0..100 {
            state.observe(now, true, Duration::ZERO, [0; 3], BUDGET);
            now += CHECK / 10;
        }
        assert!(state.restore);
    }

    /// 同负载下显卡持续更慢时退回，避免自动模式反复初始化同一个慢设备。
    #[test]
    fn slower_gpu_recovery() {
        let mut state = Load {
            heavy: 200,
            software: BUDGET * 2,
            ..Default::default()
        };
        let mut now = Instant::now();
        for _ in 0..=100 {
            state.observe(now, true, Duration::ZERO, [20, 10, 1], BUDGET * 3);
            now += CHECK / 10;
        }
        assert!(state.restore);
        assert_eq!(state.slower, Some(BUDGET * 3));
    }

    /// 同类负载跨空闲期复用，分别验证宽高、同步模式、指令数、变化像素和淘汰策略。
    #[test]
    fn workload_cache() {
        let mut history = History::default();
        let workload = Workload {
            surface: [640, 480],
            vsync: false,
            shape: [500, 200000],
        };
        let mut timing = Timing {
            workload,
            software: BUDGET * 3,
            hardware: BUDGET,
            fast_commands: None,
        };
        history.save(timing);
        let query = |shape| Workload { shape, ..workload };
        assert!(history.find(query([510, 198000]), BUDGET * 3).is_some());
        assert!(history.find(query([1000, 100000]), BUDGET * 3).is_none());
        assert!(
            history
                .find(
                    Workload {
                        surface: [800, 600],
                        ..workload
                    },
                    BUDGET * 3
                )
                .is_none()
        );
        assert!(
            history
                .find(
                    Workload {
                        vsync: true,
                        ..workload
                    },
                    BUDGET * 3
                )
                .is_none()
        );
        timing.learn(query([200, 200000]), BUDGET);
        timing.learn(query([300, 200000]), BUDGET);
        timing.learn(query([100, 200000]), BUDGET * 4);
        timing.learn(query([80, 0]), BUDGET);
        history.save(timing);
        assert!(history.find(query([250, 200000]), BUDGET * 3).is_some());
        assert!(history.find(query([150, 200000]), BUDGET * 3).is_none());
        assert!(history.find(query([250, 200000]), BUDGET).is_none());
        assert!(history.find(query([250, 10000]), BUDGET * 3).is_none());
        timing.hardware = BUDGET * 4;
        timing.fast_commands = None;
        history.save(timing);
        assert_eq!(history.0.len(), 1);
        assert!(history.find(workload, BUDGET * 3).unwrap().hardware > timing.software);
        for width in 1..=32 {
            timing.workload.surface[0] = width;
            history.save(timing);
        }
        assert_eq!(history.0.len(), 16);
        assert!(history.find(workload, BUDGET * 3).is_none());
    }
}
