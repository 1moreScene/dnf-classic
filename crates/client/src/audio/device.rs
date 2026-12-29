//! 独立混音线程和平台设备输出。设备回调只重采样和转换格式，不做文件读取或 Vorbis 解码。
use super::{AudioProcessor, Command, RATE};
use crate::scene::Scene;
use anyhow::Result;
#[cfg(target_env = "ohos")]
#[path = "ohos.rs"]
mod ohos;
#[cfg(not(target_env = "ohos"))]
use anyhow::{Context, bail};
#[cfg(not(target_env = "ohos"))]
use cpal::{
    FromSample, SampleFormat, SizedSample, Stream,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
#[cfg(target_env = "ohos")]
use ohos::Stream;
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

// 每块十毫秒。通常预混一块，大回调或欠载时启用第二块。先等空位再混音。
type Block = [[f32; 2]; RATE as usize / 100];
// MuMu 的 AudioFlinger 每轮 1024 帧 / 48000 Hz，单次超过两块。留出两轮的调度余量。
#[cfg(any(test, target_os = "android", target_os = "ios"))]
const ANDROID_RATE: u32 = 48_000;
#[cfg(any(test, target_os = "ios"))]
const ANDROID_BLOCKS: usize = mobile_blocks(1024, ANDROID_RATE);

/// 移动端按设备采样时钟向上取整到完整的混音块，覆盖连续两次回调。
const fn mobile_blocks(frames: usize, rate: u32) -> usize {
    2 * (frames * 100).div_ceil(rate as usize)
}

#[cfg(target_os = "ios")]
#[link(name = "AVFAudio", kind = "framework")]
unsafe extern "C" {}

/// RemoteIO 不支持由 CPAL 指定固定帧数，读取当前音频路由的实际 I/O 周期。
#[cfg(target_os = "ios")]
fn ios_blocks(rate: u32) -> usize {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    // SAFETY: AVAudioSession.h 声明 sharedInstance 返回单例，IOBufferDuration 的单位为秒。
    let session: Retained<AnyObject> = unsafe { msg_send![class!(AVAudioSession), sharedInstance] };
    let seconds: f64 = unsafe { msg_send![&*session, IOBufferDuration] };
    let frames = (seconds * f64::from(rate)).round() as usize;
    // 会话还没有确定路由时沿用移动端已验证的预混深度。
    let blocks = if frames == 0 || frames > rate as usize {
        ANDROID_BLOCKS
    } else {
        // iOS 26.5 模拟器会声明 480 帧却连续回调 512 帧。仅启动时按整次硬件请求向上预备。
        mobile_blocks(frames.next_power_of_two(), rate)
    };
    eprintln!("DNF_AUDIO rate={rate} io_frames={frames} prebuffer_blocks={blocks}");
    blocks
}

/// Android 在设备支持时按系统混音频率输出，游戏混音和音乐仍使用各自的原始时钟。
#[cfg(target_os = "android")]
fn android_config(device: &cpal::Device) -> Result<cpal::SupportedStreamConfig> {
    // 原后端枚举 13 种采样率、两种声道和两种格式。首选格式有效时只需一次 AudioTrack 查询。
    if let Some(min) = crate::window::android::stereo_float_buffer(ANDROID_RATE) {
        return Ok(cpal::SupportedStreamConfig::new(
            2,
            cpal::SampleRate(ANDROID_RATE),
            cpal::SupportedBufferSize::Range {
                min,
                max: i32::MAX as u32,
            },
            SampleFormat::F32,
        ));
    }
    // Oboe 的 default_output_config 也会逐个查询 JNI。恢复时只枚举一次，沿用其默认格式排序。
    let mut configs: Vec<_> = device.supported_output_configs()?.collect();
    configs.sort_by(|a, b| b.cmp_default_heuristics(a));
    let default = configs
        .first()
        .context("Android 无输出格式")?
        .clone()
        .with_max_sample_rate();
    let rate = cpal::SampleRate(ANDROID_RATE);
    Ok(configs
        .into_iter()
        .filter(|c| {
            c.channels() == default.channels() && c.sample_format() == default.sample_format()
        })
        .find_map(|c| c.try_with_sample_rate(rate))
        .unwrap_or(default))
}

/// CPAL 0.15 的 Oboe 后端将 AudioTrack.getMinBufferSize 的字节数放在 min 字段。
/// 首次回调前先按声道与格式换算帧数，启动后再按实际设备请求控制预混量。
#[cfg(target_os = "android")]
fn android_blocks(config: &cpal::SupportedStreamConfig) -> usize {
    let rate = config.sample_rate().0;
    let bytes = usize::from(config.channels()) * config.sample_format().sample_size();
    let frames = match *config.buffer_size() {
        cpal::SupportedBufferSize::Range { min, .. } if bytes > 0 => (min as usize).div_ceil(bytes),
        _ => 0,
    };
    // API 36 ARM64 的 AudioFlinger 首次可连续请求两轮 2180 帧，旧的 1024 帧预备量会短缺 1480 帧。
    // getMinBufferSize 给出的 4360 帧已覆盖这两次回调，不能再次翻倍。
    let blocks = if frames > 0 && frames <= rate as usize {
        mobile_blocks(frames.div_ceil(2), rate)
    } else {
        mobile_blocks(2180, rate)
    };
    eprintln!("DNF_AUDIO rate={rate} min_frames={frames} prebuffer_blocks={blocks}");
    blocks
}

#[derive(Default)]
struct Counters {
    callbacks: std::sync::atomic::AtomicU64,
    frames: std::sync::atomic::AtomicU64,
    missing: std::sync::atomic::AtomicU64,
    burst: std::sync::atomic::AtomicUsize,
    peak: std::sync::atomic::AtomicU32,
}
#[cfg(test)]
pub(super) static SIGNAL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
enum Update {
    Scene {
        tags: Vec<String>,
        listener: i32,
        in_map: bool,
    },
    Bgm {
        tags: Vec<String>,
        listener: i32,
    },
    Listener(i32),
    Command(Command),
}

pub(crate) struct Output {
    tx: Sender<Update>,
    sessions: Option<Sender<Session>>,
    active: bool,
    check_at: Instant,
    callbacks: u64,
    stream: Option<Stream>,
    worker: Option<thread::JoinHandle<()>>,
    failed: Arc<AtomicBool>,
    stage: Vec<String>,
    map: super::AudioMap,
    listener: i32,
    stats: Arc<Counters>,
    #[cfg(mobile_platform)]
    report_at: Instant,
}

// 每次重建设备都替换采样时钟和待播块，资源和混音器跨前后台保留。
struct Session {
    slots: Receiver<()>,
    blocks: SyncSender<Block>,
    ready: Sender<()>,
    prime: usize,
}

impl Session {
    /// 顺序处理同一设备上的指令，挂起前也消费最后一批已提交的场景变化。
    fn dispatch(processor: &mut AudioProcessor, commands: &Receiver<Update>) {
        for message in commands.try_iter() {
            let result = match message {
                Update::Scene {
                    tags,
                    listener,
                    in_map,
                } => processor.enter_scene(&tags, listener, in_map),
                Update::Bgm { tags, listener } => processor.change_bgm(&tags, listener),
                Update::Listener(x) => {
                    processor.listener = x;
                    continue;
                }
                Update::Command(command) => processor.apply(command),
            };
            if let Err(err) = result {
                eprintln!("声音事件失败 {err:#}");
            }
        }
    }

    /// 设备关闭时，回调持有的 refill 和 rx 一起释放，混音线程回到等待下一次启动的状态。
    fn run(self, processor: &mut AudioProcessor, commands: &Receiver<Update>) {
        let mut remaining = self.prime;
        while self.slots.recv().is_ok() {
            Self::dispatch(processor, commands);
            let mut block = [[0.; 2]; RATE as usize / 100];
            if let Err(err) = processor.mix(&mut block) {
                eprintln!("混音失败 {err:#}");
            }
            if self.blocks.send(block).is_err() {
                break;
            }
            if remaining != 0 {
                remaining -= 1;
                if remaining == 0 {
                    let _ = self.ready.send(());
                }
            }
        }
        // 已提交的切图、音量和停组不能丢失。过期单次音效不带进新设备。
        Self::dispatch(processor, commands);
        processor.discard_transients();
    }
}

impl Output {
    /// 鸿蒙停止设备回调后，混音线程随预混队列自动休眠；设备失效时由窗口重新打开。
    #[cfg(target_env = "ohos")]
    pub(crate) fn set_active(&self, active: bool) -> bool {
        self.stream
            .as_ref()
            .is_some_and(|stream| stream.set_active(active))
    }

    /// 资源只解析一次。中断或路由变化时只更换设备队列，保留音乐流与持续音效。
    pub fn open(root: &Path) -> Result<Self> {
        let mut processor = AudioProcessor::open(root)?;
        processor.realtime()?;
        let (tx, commands) = mpsc::channel();
        let (sessions, runs) = mpsc::channel::<Session>();
        let worker = thread::Builder::new().name("audio".into()).spawn(move || {
            #[cfg(target_vendor = "apple")]
            {
                unsafe extern "C" {
                    /// Apple SDK pthread/qos.h 只改变调用线程的调度级别。
                    fn pthread_set_qos_class_self_np(class: u32, priority: i32) -> i32;
                }
                // SAFETY: sys/qos.h 的 QOS_CLASS_USER_INTERACTIVE。磁盘读取线程保持普通级别。
                let _ = unsafe { pthread_set_qos_class_self_np(0x21, 0) };
            }
            #[cfg(target_os = "android")]
            {
                unsafe extern "C" {
                    /// Linux 的 PRIO_PROCESS 与零 ID 只影响调用线程。
                    fn setpriority(which: i32, who: u32, priority: i32) -> i32;
                }
                // SAFETY: NDK linux/resource.h 的 PRIO_PROCESS 和 android.os.Process.THREAD_PRIORITY_AUDIO。
                // 若系统不允许提高调度优先级，保持原调度，不中断音频服务。
                let _ = unsafe { setpriority(0, 0, -16) };
            }
            for session in runs {
                session.run(&mut processor, &commands);
            }
            if std::env::var_os("DNF_AUDIO_PROFILE").is_some() {
                eprintln!("DNF_AUDIO late_samples={}", processor.late_samples);
            }
        })?;
        let mut output = Self {
            tx,
            sessions: Some(sessions),
            worker: Some(worker),
            stream: None,
            failed: Arc::default(),
            stage: vec![],
            map: Default::default(),
            listener: 0,
            stats: Arc::default(),
            active: true,
            callbacks: 0,
            check_at: Instant::now(),
            #[cfg(mobile_platform)]
            report_at: Instant::now(),
        };
        #[cfg(any(target_os = "ios", target_os = "android"))]
        output.reconnect();
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        output.attach()?;
        Ok(output)
    }

    /// 恢复时重新查询硬件格式和缓冲时长；RemoteIO 可能在 build_output_stream 内立即回调。
    fn attach(&mut self) -> Result<()> {
        #[cfg(target_os = "ios")]
        {
            use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
            // SAFETY: AVAudioSession 的 setActive:error: 接受空的 NSError 输出参数。
            let session: Retained<AnyObject> =
                unsafe { msg_send![class!(AVAudioSession), sharedInstance] };
            let ok: bool = unsafe {
                msg_send![&*session, setActive: true, error: std::ptr::null_mut::<*mut AnyObject>()]
            };
            anyhow::ensure!(ok, "AVAudioSession 尚未恢复");
        }
        #[cfg(target_env = "ohos")]
        let (stream, capacity, rate) = Stream::open()?;
        #[cfg(not(target_env = "ohos"))]
        let (device, config, capacity, rate) = {
            let device = cpal::default_host()
                .default_output_device()
                .context("no audio output device")?;
            #[cfg(not(target_os = "android"))]
            let config = device.default_output_config()?;
            #[cfg(target_os = "android")]
            let config = android_config(&device)?;
            #[cfg(target_os = "ios")]
            let capacity = ios_blocks(config.sample_rate().0);
            #[cfg(target_os = "android")]
            let capacity = android_blocks(&config);
            #[cfg(not(any(target_os = "ios", target_os = "android")))]
            let capacity = 2;
            let rate = config.sample_rate().0;
            (device, config, capacity, rate)
        };
        // 移动端为路由切换后突增的回调长度留出队列空间，平时只混实际需要的块。
        // 本机 CoreAudio 实测首轮 512 帧，超过 48 kHz 下单块的 480 帧；后续按实际长度补充。
        let prime = if cfg!(any(mobile_platform, target_os = "macos")) {
            capacity
        } else {
            1
        };
        #[cfg(target_os = "macos")]
        let capacity = mobile_blocks(2048, rate);
        #[cfg(any(target_os = "ios", target_os = "android"))]
        let capacity = capacity.max(mobile_blocks(2180, rate)) + 2;
        let (blocks, rx) = mpsc::sync_channel(capacity);
        let (refill, slots) = mpsc::sync_channel(capacity);
        for _ in 0..prime {
            refill.try_send(())?;
        }
        let mut source = Resampler::new(rx, refill, u64::from(rate));
        source.stats = self.stats.clone();
        source.reserve = prime > 1;
        source.queued = prime;
        source.capacity = capacity;
        let failed = Arc::new(AtomicBool::new(false));
        let (ready, primed) = mpsc::channel();
        self.sessions
            .as_ref()
            .unwrap()
            .send(Session {
                slots,
                blocks,
                ready,
                prime,
            })
            .map_err(|_| anyhow::anyhow!("混音线程已退出"))?;
        primed.recv_timeout(Duration::from_secs(1))?;
        #[cfg(target_env = "ohos")]
        let stream = stream.start(source)?;
        #[cfg(not(target_env = "ohos"))]
        let stream = match config.sample_format() {
            SampleFormat::F32 => stream::<f32>(&device, &config.config(), source, failed.clone())?,
            SampleFormat::I16 => stream::<i16>(&device, &config.config(), source, failed.clone())?,
            SampleFormat::U16 => stream::<u16>(&device, &config.config(), source, failed.clone())?,
            SampleFormat::I32 => stream::<i32>(&device, &config.config(), source, failed.clone())?,
            SampleFormat::F64 => stream::<f64>(&device, &config.config(), source, failed.clone())?,
            other => bail!("unsupported audio output format {other}"),
        };
        #[cfg(not(target_env = "ohos"))]
        stream.play()?;
        self.stream = Some(stream);
        self.failed = failed;
        self.callbacks = self.stats.callbacks.load(Ordering::Relaxed);
        self.check_at = Instant::now() + Duration::from_secs(1);
        Ok(())
    }

    /// 关闭旧设备。晚到的错误回调不能将新设备标记为失效。
    fn detach(&mut self) {
        drop(self.stream.take());
    }

    /// 路由暂不可用时限频重试，避免逐帧开流或重新扫描归档。
    #[cfg(not(target_env = "ohos"))]
    fn reconnect(&mut self) {
        self.detach();
        self.failed = Arc::default();
        if let Err(err) = self.attach() {
            self.check_at = Instant::now() + Duration::from_secs(1);
            eprintln!("音频设备恢复失败 {err:#}");
        }
    }

    /// iOS 和 Android 的重复前后台事件必须幂等，暂停期间不推进混音时钟。
    #[cfg(any(test, target_os = "ios", target_os = "android"))]
    #[cfg(not(target_env = "ohos"))]
    pub(crate) fn set_active(&mut self, active: bool) {
        if self.active == active {
            return;
        }
        self.active = active;
        if active {
            self.reconnect();
        } else {
            self.detach();
        }
    }

    /// 仅转交变化的场景和帧内一次性事件，持续重绘不重复启动背景音乐。
    pub fn submit(&mut self, scene: &mut Scene) {
        #[cfg(mobile_platform)]
        if self.report_at.elapsed().as_secs() >= 5 {
            let stats = &self.stats;
            eprintln!(
                "DNF_AUDIO elapsed_ms={} frames={} missing={} max_callback={} peak={}",
                self.report_at.elapsed().as_millis(),
                stats.frames.swap(0, Ordering::Relaxed),
                stats.missing.swap(0, Ordering::Relaxed),
                stats.burst.swap(0, Ordering::Relaxed),
                f32::from_bits(stats.peak.swap(0, Ordering::Relaxed))
            );
            self.report_at = Instant::now();
        }
        #[cfg(not(target_env = "ohos"))]
        if self.active {
            // 部分平台在中断后不再回调也不报错。单独的累计心跳不受五秒日志清零影响。
            let now = Instant::now();
            if self.failed.load(Ordering::Relaxed) {
                self.reconnect();
            } else if now >= self.check_at {
                let count = self.stats.callbacks.load(Ordering::Relaxed);
                if self.stream.is_none() || count == self.callbacks {
                    self.reconnect();
                } else {
                    self.callbacks = count;
                    self.check_at = now + Duration::from_secs(1);
                }
            }
        }
        let tx = &self.tx;
        if !self.active || self.stream.is_none() {
            // 不补播中断期间的声音，但音量和停组必须在恢复后的首块混音之前生效。
            for command in scene.audio.commands.drain(..) {
                if !matches!(command, Command::Play { .. }) {
                    let _ = tx.send(Update::Command(command));
                }
            }
            return;
        }
        if self.map != scene.audio.map || self.stage != scene.audio.stage {
            let same_map = self.map == scene.audio.map && !self.map.path.is_empty();
            self.map.clone_from(&scene.audio.map);
            self.stage.clone_from(&scene.audio.stage);
            self.listener = scene.audio.listener;
            let update = if same_map {
                Update::Bgm {
                    tags: self.stage.clone(),
                    listener: self.listener,
                }
            } else {
                Update::Scene {
                    tags: self.stage.clone(),
                    listener: self.listener,
                    in_map: !self.map.path.is_empty(),
                }
            };
            let _ = tx.send(update);
        } else if self.listener != scene.audio.listener {
            self.listener = scene.audio.listener;
            let _ = tx.send(Update::Listener(self.listener));
        }
        for command in scene.audio.commands.drain(..) {
            let _ = tx.send(Update::Command(command));
        }
    }
}

impl Drop for Output {
    /// 先释放接收端以唤醒阻塞中的生产者，再等待线程回收。
    fn drop(&mut self) {
        self.detach();
        self.sessions.take();
        if std::env::var_os("DNF_AUDIO_PROFILE").is_some() {
            eprintln!(
                "DNF_AUDIO frames={} missing={} max_callback={}",
                self.stats.frames.load(Ordering::Relaxed),
                self.stats.missing.load(Ordering::Relaxed),
                self.stats.burst.load(Ordering::Relaxed)
            );
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// 仅在移动设备启动、欠载或恢复的边界进行一毫秒的平滑，正常采样逐点透传。
#[cfg(any(test, target_os = "android", target_os = "ios"))]
#[derive(Default)]
struct Boundary {
    last: [f32; 2],
    from: [f32; 2],
    left: u64,
    live: bool,
}

#[cfg(any(test, target_os = "android", target_os = "ios"))]
impl Boundary {
    /// 断流时从上一实际输出平滑到零，短缺结束时从当前值接回，既不等待也不插入帧。
    fn process(&mut self, input: [f32; 2], live: bool, rate: u64) -> [f32; 2] {
        let duration = (rate / 1000).max(1);
        if self.live != live {
            self.live = live;
            self.from = self.last;
            self.left = duration;
        }
        self.last = input;
        if self.left > 0 {
            self.left -= 1;
            let weight = self.left as f32 / duration as f32;
            for (sample, start) in self.last.iter_mut().zip(self.from) {
                *sample += (start - *sample) * weight;
            }
        }
        self.last
    }
}

struct Resampler {
    stats: Arc<Counters>,
    missing: u64,
    queued: usize,
    capacity: usize,
    target: usize,
    extra: usize,
    stable_frames: usize,
    rx: Receiver<Block>,
    refill: SyncSender<()>,
    reserve: bool,
    block: Block,
    index: usize,
    clock: super::StereoClock,
}

impl Resampler {
    /// 首次读取先取已混好的音频，避免把初始空块播放给设备。
    fn new(rx: Receiver<Block>, refill: SyncSender<()>, rate: u64) -> Self {
        let block = [[0.; 2]; RATE as usize / 100];
        Self {
            rx,
            refill,
            reserve: cfg!(mobile_platform),
            stats: Default::default(),
            missing: 0,
            queued: 0,
            capacity: 0,
            target: 0,
            extra: 0,
            stable_frames: 0,
            block,
            index: block.len(),
            clock: super::StereoClock::new(rate),
        }
    }

    /// 平台回调只在完成一整块之后提交计数。
    fn record(&mut self, frames: usize, peak: f32) {
        // 非负浮点峰值的位序与数值序一致，整次回调只提交一次，不记录音频内容。
        self.stats.callbacks.fetch_add(1, Ordering::Relaxed);
        self.stats.peak.fetch_max(peak.to_bits(), Ordering::Relaxed);
        self.stats
            .frames
            .fetch_add(frames as u64, Ordering::Relaxed);
        self.stats.burst.fetch_max(frames, Ordering::Relaxed);
        self.stats
            .missing
            .fetch_add(std::mem::take(&mut self.missing), Ordering::Relaxed);
    }

    /// 回调一次需要多块或混音跟不上时，只额外申请一次，后续每取一块补一块。
    fn enable_reserve(&mut self) {
        if !self.reserve && self.refill.try_send(()).is_ok() {
            self.reserve = true;
        }
    }

    /// 调整预混深度时只改变下一次补块数量，不丢弃已有样本。
    fn replenish(&mut self) {
        while self.queued < (self.target + self.extra).min(self.capacity)
            && self.refill.try_send(()).is_ok()
        {
            self.queued += 1;
        }
    }

    /// 根据本路由实际回调大小准备两次请求，避免用模拟器的缓冲大小给真机增加固定延迟。
    fn callback_size(&mut self, frames: usize, rate: u32) {
        if frames == 0 {
            return;
        }
        // 同一路由可能交替请求长短缓冲，以实际最大请求为准，重建设备后重新统计。
        self.target = self
            .target
            .max(mobile_blocks(frames, rate).min(self.capacity));
        self.replenish();
    }

    /// 每次欠载只增加一块调度余量，连续一秒稳定后逐块退回。无需丢弃或重复采样。
    fn adjust_after_callback(&mut self, frames: usize, rate: u32) {
        if self.missing != 0 {
            self.extra = (self.extra + 1).min(self.capacity.saturating_sub(self.target));
            self.stable_frames = 0;
            self.replenish();
        } else if self.extra != 0 {
            self.stable_frames += frames;
            if self.stable_frames >= rate as usize {
                self.stable_frames = 0;
                self.extra -= 1;
            }
        }
    }

    /// 在设备时钟上做线性插值，跨回调保留相位；欠载时填静音，禁止等待生产者。
    fn read(&mut self, rate: u64) -> [f32; 2] {
        while self.clock.phase >= rate {
            if self.index == self.block.len() {
                let Ok(block) = self.rx.try_recv() else {
                    self.enable_reserve();
                    self.missing += 1;
                    return [0.; 2];
                };
                // 每取出一块只归还一个位置。设备回调不能等待混音线程。
                if self.target == 0 {
                    let _ = self.refill.try_send(());
                } else {
                    self.queued = self.queued.saturating_sub(1);
                    self.replenish();
                }
                self.block = block;
                self.index = 0;
            }
            self.clock.push(self.block[self.index], rate);
            self.index += 1;
        }
        self.clock.sample(u64::from(RATE), rate)
    }
}

/// 多声道设备使用前置左右声道，其余填静音；单声道设备取两路平均。
#[cfg(not(target_env = "ohos"))]
fn stream<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mut source: Resampler,
    failed: Arc<AtomicBool>,
) -> Result<Stream> {
    let rate = u64::from(config.sample_rate.0);
    let channels = usize::from(config.channels);
    #[cfg(mobile_platform)]
    let mut boundary = Boundary::default();
    Ok(device.build_output_stream(
        config,
        move |samples: &mut [T], _| {
            let frames = samples.len() / channels;
            if cfg!(mobile_platform) {
                source.callback_size(frames, rate as u32);
            } else if cfg!(target_os = "macos") {
                // 桌面保留一次回调的块数。小回调消耗完预混后退回一块，避免增加平时按键延迟。
                source.target = (frames * 100)
                    .div_ceil(rate as usize)
                    .clamp(1, source.capacity);
                source.replenish();
            } else if frames as u64 * u64::from(RATE) > source.block.len() as u64 * rate {
                source.enable_reserve();
            }
            #[allow(unused_mut)]
            let mut peak = 0.0_f32;
            for frame in samples.chunks_exact_mut(channels) {
                #[cfg(mobile_platform)]
                let before = source.missing;
                let [l, r] = source.read(rate);
                #[cfg(mobile_platform)]
                let [l, r] = boundary.process([l, r], before == source.missing, rate);
                #[cfg(mobile_platform)]
                {
                    peak = peak.max(l.abs()).max(r.abs());
                }
                // 本机设备测试在重采样后截取信号，只向真实设备交付静音。
                #[cfg(test)]
                let (l, r) = {
                    if l.abs().max(r.abs()) > 0.00001 {
                        SIGNAL.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    (0.0_f32, 0.0_f32)
                };
                if channels == 1 {
                    frame[0] = T::from_sample((l + r) * 0.5);
                } else {
                    frame[0] = T::from_sample(l);
                    frame[1] = T::from_sample(r);
                    frame[2..].fill(T::EQUILIBRIUM);
                }
            }
            {
                if cfg!(any(mobile_platform, target_os = "macos")) {
                    source.adjust_after_callback(frames, rate as u32);
                }
                source.record(frames, peak);
            }
        },
        move |err| {
            failed.store(true, Ordering::Relaxed);
            eprintln!("音频设备错误 {err}");
        },
        None,
    )?)
}

/// 以 48 kHz 回调读完一块，检查预混数量、欠载恢复及关闭时的唤醒。
#[test]
fn refill_after_consumption() -> Result<()> {
    let (blocks, rx) = mpsc::sync_channel(2);
    let (refill, slots) = mpsc::sync_channel(2);
    let rate = 48_000;
    let mut source = Resampler::new(rx, refill, rate);
    let block = [[1.; 2]; RATE as usize / 100];
    blocks.send(block)?;
    for i in 0..rate / 100 {
        let sample = source.read(rate);
        if i > 1 {
            assert_eq!(sample, [1.; 2]);
        }
    }
    assert_eq!(slots.try_iter().count(), 1);
    for _ in 0..rate / 100 {
        assert_eq!(source.read(rate), [0.; 2]);
    }
    assert_eq!(slots.try_iter().count(), 1);
    blocks.send(block)?;
    assert_eq!(source.read(rate), [1.; 2]);
    assert_eq!(slots.try_iter().count(), 1);
    drop(source);
    assert_eq!(slots.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    Ok(())
}

/// 用实测的 48 kHz / 1024 帧请求模拟连续两次回调，期间不调度混音线程。
#[test]
fn android_burst_preserves_clock() -> Result<()> {
    check_bursts(ANDROID_RATE, 1024, ANDROID_BLOCKS)
}

/// 模拟不同路由的回调长短，另用旧版两块缓冲复现 1024 帧请求中的断点。
#[test]
fn ios_callback_sizes() -> Result<()> {
    let (tx, rx) = mpsc::sync_channel(2);
    let (refill, _slots) = mpsc::sync_channel(2);
    let rate = u64::from(ANDROID_RATE);
    let mut old = Resampler::new(rx, refill, rate);
    old.reserve = true;
    for _ in 0..2 {
        tx.try_send([[0.5; 2]; RATE as usize / 100])?;
    }
    for _ in 0..1024 {
        old.read(rate);
    }
    assert_eq!(old.missing, 64);
    for rate in [RATE, ANDROID_RATE] {
        for frames in [256, 512, 1024, 2048, 2180] {
            check_bursts(rate, frames, mobile_blocks(frames, rate))?;
        }
    }
    Ok(())
}

/// 每两次回调后再补齐空位，验证一秒内所有块的消耗、左右声道和跨块相位。
#[cfg(test)]
fn check_bursts(rate: u32, frames: usize, capacity: usize) -> Result<()> {
    let (tx, rx) = mpsc::sync_channel(capacity);
    let (refill, slots) = mpsc::sync_channel(capacity);
    let total = rate as usize;
    let rate = u64::from(rate);
    let mut audio = Resampler::new(rx, refill, rate);
    audio.reserve = true;
    audio.queued = capacity;
    audio.capacity = capacity;
    let block = [[0.5, -0.25]; RATE as usize / 100];
    for _ in 0..capacity {
        tx.try_send(block)?;
    }
    let mut consumed = 0;
    let mut out = 0;
    while out < total {
        audio.callback_size(frames, rate as u32);
        assert_eq!(audio.target, capacity);
        audio.callback_size(frames / 2, rate as u32);
        assert_eq!(audio.target, capacity);
        for _ in 0..(2 * frames).min(total - out) {
            let value = audio.read(rate);
            if out > 1 {
                assert_eq!(value, block[0]);
            }
            out += 1;
        }
        for () in slots.try_iter() {
            consumed += 1;
            tx.try_send(block)?;
        }
    }
    assert_eq!(audio.missing, 0);
    assert_eq!(consumed, 100);
    assert_eq!(audio.index, block.len());
    assert_eq!(audio.clock.phase, rate);
    Ok(())
}

/// 在 48 kHz 上模拟满幅到静音、恢复成反相满幅及边界期间再次中断。
#[test]
fn mobile_interruption_edges() {
    let mut edge = Boundary::default();
    let mut last = 0.;
    for (sample, count) in [(1., 96), (0., 12), (-1., 96), (0., 96), (1., 96)] {
        for _ in 0..count {
            let [l, r] = edge.process([sample, -sample], sample != 0., 48000);
            assert_eq!(l, -r);
            assert!((last - l).abs() <= 2. / 48. + f32::EPSILON);
            last = l;
        }
        if count >= 48 {
            assert_eq!(last, sample);
        }
    }
}

/// 真实欠载只扩充有限的预混队列，稳定一秒逐步退回，不长期增加按键延迟。
#[test]
fn mobile_adaptive_prebuffer() -> Result<()> {
    let (_tx, rx) = mpsc::sync_channel(6);
    let (refill, slots) = mpsc::sync_channel(6);
    let mut source = Resampler::new(rx, refill, 48000);
    source.capacity = 6;
    source.reserve = true;
    source.callback_size(512, 48000);
    assert_eq!(slots.try_iter().count(), 4);
    for _ in 0..4 {
        source.read(48000);
        source.adjust_after_callback(512, 48000);
        source.record(512, 0.);
    }
    assert_eq!(slots.try_iter().count(), 2);
    assert_eq!(source.extra, 2);
    for _ in 0..2 {
        source.adjust_after_callback(48000, 48000);
    }
    assert_eq!(source.extra, 0);
    assert_eq!(source.target, 4);
    Ok(())
}
