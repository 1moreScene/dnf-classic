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
}

impl Output {
    /// 启动单一设备，平台选定的默认声道数和采样率保持不变。
    pub fn open(root: &Path) -> Result<Self> {
        let device = cpal::default_host()
            .default_output_device()
            .context("no audio output device")?;
        let config = device.default_output_config()?;
        let (blocks, rx) = mpsc::sync_channel(2);
        let (refill, slots) = mpsc::sync_channel(2);
        refill.try_send(())?;
        let source = Resampler::new(rx, refill, u64::from(config.sample_rate().0));
        let failed = Arc::new(AtomicBool::new(false));
        let stream = match config.sample_format() {
            SampleFormat::F32 => stream::<f32>(&device, &config.config(), source, failed.clone())?,
            SampleFormat::I16 => stream::<i16>(&device, &config.config(), source, failed.clone())?,
            SampleFormat::U16 => stream::<u16>(&device, &config.config(), source, failed.clone())?,
            SampleFormat::I32 => stream::<i32>(&device, &config.config(), source, failed.clone())?,
            SampleFormat::F64 => stream::<f64>(&device, &config.config(), source, failed.clone())?,
            other => bail!("unsupported audio output format {other}"),
        };
        let mut processor = AudioProcessor::open(root)?;
        let (tx, commands) = mpsc::channel();
        let worker = thread::Builder::new().name("audio".into()).spawn(move || {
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
            }
        })?;
        stream.play()?;
        Ok(Self {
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
            reserve: false,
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
            for frame in samples.chunks_exact_mut(channels) {
                let [l, r] = source.read(rate);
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
