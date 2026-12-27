//! 独立混音线程和 CPAL 输出。设备回调只重采样和转换格式，不做文件读取或 Vorbis 解码。
use super::{AudioProcessor, Command, RATE};
use crate::scene::Scene;
use anyhow::{Context, Result, bail};
use cpal::{
    FromSample, SampleFormat, SizedSample, Stream,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender, SyncSender},
    },
    thread,
};

// 每块十毫秒。通常预混一块，大回调或欠载时启用第二块。先等空位再混音。
type Block = [[f32; 2]; RATE as usize / 100];
// MuMu 的 AudioFlinger 每轮 1024 帧 / 48000 Hz，单次超过两块。留出两轮的调度余量。
const ANDROID_RATE: u32 = 48_000;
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
        mobile_blocks(frames, rate)
    };
    eprintln!("DNF_AUDIO rate={rate} io_frames={frames} prebuffer_blocks={blocks}");
    blocks
}

/// Android 在设备支持时按系统混音频率输出，游戏混音和音乐仍使用各自的原始时钟。
#[cfg(target_os = "android")]
fn android_config(device: &cpal::Device, default: cpal::SupportedStreamConfig) -> cpal::SupportedStreamConfig {
    let rate = cpal::SampleRate(ANDROID_RATE);
    device.supported_output_configs().ok().and_then(|mut configs| {
        configs.find(|c| c.channels() == default.channels() && c.sample_format() == default.sample_format()
            && c.min_sample_rate() <= rate && rate <= c.max_sample_rate())
            .map(|c| c.with_sample_rate(rate))
    }).unwrap_or(default)
}

#[cfg(any(target_os = "android", target_os = "ios"))]
#[derive(Default)]
struct Counters {
    frames: std::sync::atomic::AtomicU64,
    missing: std::sync::atomic::AtomicU64,
    burst: std::sync::atomic::AtomicUsize,
    peak: std::sync::atomic::AtomicU32,
}
#[cfg(test)]
pub(super) static SIGNAL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
enum Update {
    Scene { tags: Vec<String>, listener: i32, in_map: bool },
    Bgm {tags:Vec<String>,listener:i32},
    Listener(i32),
    Command(Command),
}

pub(crate) struct Output {
    tx: Sender<Update>,
    stream: Option<Stream>,
    worker: Option<thread::JoinHandle<()>>,
    failed: Arc<AtomicBool>,
    stage: Vec<String>,
    map: super::AudioMap,
    listener: i32,
    #[cfg(any(target_os = "android", target_os = "ios"))]
    stats: (Arc<Counters>, std::time::Instant),
}

impl Output {
    /// 启动单一设备，移动端在创建输出流之前预混，桌面仍按需补充。
    pub fn open(root: &Path) -> Result<Self> {
        let device = cpal::default_host()
            .default_output_device()
            .context("no audio output device")?;
        let config = device.default_output_config()?;
        #[cfg(target_os = "android")]
        let config = android_config(&device, config);
        #[cfg(target_os = "ios")]
        let capacity = ios_blocks(config.sample_rate().0);
        #[cfg(not(target_os = "ios"))]
        let capacity = if cfg!(target_os = "android") { ANDROID_BLOCKS } else { 2 };
        let (blocks, rx) = mpsc::sync_channel(capacity);
        let (refill, slots) = mpsc::sync_channel(capacity);
        for _ in 0..if cfg!(any(target_os = "android", target_os = "ios")) { capacity } else { 1 } {
            refill.try_send(())?;
        }
        let source = Resampler::new(rx, refill, u64::from(config.sample_rate().0));
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let stats = (source.stats.clone(), std::time::Instant::now());
        let failed = Arc::new(AtomicBool::new(false));
        let mut processor = AudioProcessor::open(root)?;
        let (tx, commands) = mpsc::channel();
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let (ready, primed) = mpsc::channel();
        let worker = thread::Builder::new().name("audio".into()).spawn(move || {
            #[cfg(any(target_os = "android", target_os = "ios"))]
            let mut remaining = capacity;
            while slots.recv().is_ok() {
                for message in commands.try_iter() {
                    let result = match message {
                        Update::Scene { tags, listener, in_map } => processor.enter_scene(&tags, listener, in_map),
                        Update::Bgm{tags,listener}=>processor.change_bgm(&tags,listener),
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
                let mut block = [[0.; 2]; RATE as usize / 100];
                if let Err(err) = processor.mix(&mut block) {
                    eprintln!("混音失败 {err:#}");
                }
                if blocks.send(block).is_err() {
                    break;
                }
                #[cfg(any(target_os = "android", target_os = "ios"))]
                if remaining > 0 {
                    remaining -= 1;
                    if remaining == 0 {
                        let _ = ready.send(());
                    }
                }
            }
        })?;
        #[cfg(any(target_os = "android", target_os = "ios"))]
        primed.recv()?;
        // CPAL 的 iOS 后端在 build_output_stream 内就启动 RemoteIO，等到 play 才预混已经太晚。
        let stream = match config.sample_format() {
            SampleFormat::F32 => stream::<f32>(&device, &config.config(), source, failed.clone())?,
            SampleFormat::I16 => stream::<i16>(&device, &config.config(), source, failed.clone())?,
            SampleFormat::U16 => stream::<u16>(&device, &config.config(), source, failed.clone())?,
            SampleFormat::I32 => stream::<i32>(&device, &config.config(), source, failed.clone())?,
            SampleFormat::F64 => stream::<f64>(&device, &config.config(), source, failed.clone())?,
            other => bail!("unsupported audio output format {other}"),
        };
        stream.play()?;
        Ok(Self {
            #[cfg(any(target_os = "android", target_os = "ios"))]
            stats,
            stream: Some(stream),
            failed,
            tx,
            worker: Some(worker),
            stage: vec![],
            map: Default::default(),
            listener: 0,
        })
    }

    /// 仅转交变化的场景和帧内一次性事件，持续重绘不重复启动背景音乐。
    pub fn submit(&mut self, scene: &mut Scene) {
        #[cfg(any(target_os = "android", target_os = "ios"))]
        if self.stats.1.elapsed().as_secs() >= 5 {
            let (stats, start) = &mut self.stats;
            eprintln!("DNF_AUDIO elapsed_ms={} frames={} missing={} max_callback={} peak={}",
                start.elapsed().as_millis(), stats.frames.swap(0, Ordering::Relaxed),
                stats.missing.swap(0, Ordering::Relaxed), stats.burst.swap(0, Ordering::Relaxed),
                f32::from_bits(stats.peak.swap(0, Ordering::Relaxed)));
            *start = std::time::Instant::now();
        }
        // 设备被移除后回调可能不再取块。释放接收端以唤醒生产者，并停止积压控制消息。
        if self.failed.load(Ordering::Relaxed) {
            drop(self.stream.take());
            scene.audio.commands.clear();
            return;
        }
        if self.map != scene.audio.map || self.stage != scene.audio.stage {
            let same_map=self.map==scene.audio.map && !self.map.path.is_empty();
            self.map.clone_from(&scene.audio.map);
            self.stage.clone_from(&scene.audio.stage);
            self.listener = scene.audio.listener;
            let update=if same_map {Update::Bgm{tags:self.stage.clone(),listener:self.listener}}else{Update::Scene {
                tags: self.stage.clone(),
                listener: self.listener,
                in_map: !self.map.path.is_empty(),
            }};
            let _ = self.tx.send(update);
        } else if self.listener != scene.audio.listener {
            self.listener = scene.audio.listener;
            let _ = self.tx.send(Update::Listener(self.listener));
        }
        for command in scene.audio.commands.drain(..) {
            let _ = self.tx.send(Update::Command(command));
        }
    }
}

impl Drop for Output {
    /// 先释放接收端以唤醒阻塞中的生产者，再等待线程回收。
    fn drop(&mut self) {
        drop(self.stream.take());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Resampler {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    stats: Arc<Counters>,
    #[cfg(any(test, target_os = "android", target_os = "ios"))]
    missing: u64,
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
            reserve: cfg!(any(target_os = "android", target_os = "ios")),
            #[cfg(any(target_os = "android", target_os = "ios"))]
            stats: Default::default(),
            #[cfg(any(test, target_os = "android", target_os = "ios"))]
            missing: 0,
            block,
            index: block.len(),
            clock: super::StereoClock::new(rate),
        }
    }

    /// 回调一次需要多块或混音跟不上时，只额外申请一次，后续每取一块补一块。
    fn enable_reserve(&mut self) {
        if !self.reserve && self.refill.try_send(()).is_ok() {
            self.reserve = true;
        }
    }

    /// 在设备时钟上做线性插值，跨回调保留相位；欠载时填静音，禁止等待生产者。
    fn read(&mut self, rate: u64) -> [f32; 2] {
        while self.clock.phase >= rate {
            if self.index == self.block.len() {
                let Ok(block) = self.rx.try_recv() else {
                    self.enable_reserve();
                    #[cfg(any(test, target_os = "android", target_os = "ios"))]
                    { self.missing += 1; }
                    return [0.; 2];
                };
                // 每取出一块只归还一个位置。设备回调不能等待混音线程。
                let _ = self.refill.try_send(());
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
fn stream<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mut source: Resampler,
    failed: Arc<AtomicBool>,
) -> Result<Stream> {
    let rate = u64::from(config.sample_rate.0);
    let channels = usize::from(config.channels);
    Ok(device.build_output_stream(
        config,
        move |samples: &mut [T], _| {
            if (samples.len() / channels) as u64 * u64::from(RATE)
                > source.block.len() as u64 * rate
            {
                source.enable_reserve();
            }
            #[cfg(any(target_os = "android", target_os = "ios"))]
            let mut peak = 0.0_f32;
            for frame in samples.chunks_exact_mut(channels) {
                let [l, r] = source.read(rate);
                #[cfg(any(target_os = "android", target_os = "ios"))]
                { peak = peak.max(l.abs()).max(r.abs()); }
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
            #[cfg(any(target_os = "android", target_os = "ios"))]
            {
                let frames = samples.len() / channels;
                // 非负浮点峰值的位序与数值序一致，整次回调只提交一次，不记录音频内容。
                source.stats.peak.fetch_max(peak.to_bits(), Ordering::Relaxed);
                source.stats.frames.fetch_add(frames as u64, Ordering::Relaxed);
                source.stats.burst.fetch_max(frames, Ordering::Relaxed);
                source.stats.missing.fetch_add(std::mem::take(&mut source.missing), Ordering::Relaxed);
            }
        },
        move |err| {
            if matches!(err, cpal::StreamError::DeviceNotAvailable) {
                failed.store(true, Ordering::Relaxed);
            }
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
        for frames in [256, 512, 1024, 2048] {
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
    let block = [[0.5, -0.25]; RATE as usize / 100];
    for _ in 0..capacity {
        tx.try_send(block)?;
    }
    let mut consumed = 0;
    let mut out = 0;
    while out < total {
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
