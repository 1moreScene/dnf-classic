//! 混音线程只分派预读、接收已校验的数据。短样本不排队，长样本在播放起音时取回余下正文。
use super::{
    Music, Tag,
    database::{Pcm, Sample, Track, streaming::Cache},
};
use anyhow::{Context, Result};
use std::{
    sync::{
        Arc, OnceLock, Weak,
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread,
};

type Loaded = OnceLock<Result<Pcm>>;
type EffectJob = (Sample, Weak<Loaded>);
type MusicJob = (Arc<Tag>, Arc<Track>, Sender<Result<Music>>);

pub(super) struct Readers {
    effects: Sender<EffectJob>,
    music: Sender<MusicJob>,
}

impl Readers {
    /// 两条独立队列，换曲校验和 Vorbis 初始化不能挡住打击音效。最后一个发送端释放后退出。
    pub(super) fn new() -> Result<Self> {
        let (effects, requests) = mpsc::channel::<EffectJob>();
        thread::Builder::new()
            .name("audio-wav".into())
            .spawn(move || {
                let mut cache = Cache::default();
                for (sample, result) in requests {
                    // 旧场景、停组、被抢占的播放槽不占用后续 IO。
                    if let Some(result) = result.upgrade() {
                        let _ = result.set(cache.get(&sample));
                    }
                }
            })?;
        let (music, requests) = mpsc::channel::<MusicJob>();
        thread::Builder::new()
            .name("audio-ogg".into())
            .spawn(move || {
                while let Ok(first) = requests.recv() {
                    // 只建立最后请求的曲目。旧接收端随切图释放，晚到的结果不能覆盖新场景。
                    let (tag, track, result) = requests.try_iter().last().unwrap_or(first);
                    let _ = result.send(Music::new(tag, track));
                }
            })?;
        Ok(Self { effects, music })
    }

    /// 起音已完整覆盖的小样本没有文件访问，也不重复放入缓存。
    pub(super) fn effect(&self, sample: &Sample) -> Result<Option<Tail>> {
        if sample.frames == sample.head.len() {
            return Ok(None);
        }
        let data = Arc::new(OnceLock::new());
        self.effects
            .send((sample.clone(), Arc::downgrade(&data)))
            .ok()
            .context("音效预读线程已退出")?;
        Ok(Some(Tail(data)))
    }

    /// 提交已经过原标签树抽签的唯一曲目，后台不再次抽签。
    pub(super) fn track(&self, tag: Arc<Tag>, track: Arc<Track>) -> Result<PendingMusic> {
        let (result, rx) = mpsc::channel();
        self.music
            .send((tag, track.clone(), result))
            .ok()
            .context("音乐预读线程已退出")?;
        Ok(PendingMusic { track, rx })
    }
}

pub(super) struct Tail(Arc<Loaded>);
impl Tail {
    /// 仅读取已发布结果，不获取文件锁、不等待磁盘。
    pub(super) fn ready(&self) -> Option<&Result<Pcm>> {
        self.0.get()
    }
}

pub(super) struct PendingMusic {
    pub(super) track: Arc<Track>,
    rx: Receiver<Result<Music>>,
}
impl PendingMusic {
    /// 在混音块边界接管新流，旧流在准备期间保持推进。
    pub(super) fn take(&self) -> Option<Result<Music>> {
        match self.rx.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(anyhow::anyhow!("音乐预读中止"))),
        }
    }
}
