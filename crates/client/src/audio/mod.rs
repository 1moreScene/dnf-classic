//! 客户端音频。按 AudioTagDatabase 分派，设备与离线验证共用播放、循环和混音逻辑。
mod database;
mod prefetch;
mod device;
mod interaction;
mod mechanic;
mod bgm;
pub(crate) use bgm::CNRDBgmPlayer;
#[cfg(test)]
#[path = "audio_test.rs"]
mod tests;
#[cfg(test)]
#[path = "monster_sound_test.rs"]
mod monster_sound;
#[cfg(test)]
mod piper_sound_test;
pub(crate) use device::Output;
pub use interaction::SceneAudio;

use anyhow::{Result, ensure};
use database::{Database, Kind, Tag};
use lewton::inside_ogg::OggStreamReader;
use std::{collections::HashSet, io::Cursor, path::Path, sync::Arc};

/// BE82D1 的 FSOUND_Init 混音采样率，设备采样率由平台另行协商。
pub const RATE: u32 = 44100;
const CHANNELS: usize = 32;

/// 相邻迷宫格可能复用同一 MAP 文件。切换格子仍须清理上一房的音效组。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AudioMap {
    pub path: String,
    pub room: Option<[u8; 2]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum Group {
    Interface,
    Map(usize),
    /// 4498C0 的无对象循环，随房间而非背景音乐或界面销毁。
    Room(i32),
    /// 50B581 的无坐标初见声按领主来源清理，与普通对象声音及界面声音分开。
    BossAppear([u16; 2]),
    Object(u32, i32),
    /// 每名角色分别分配被动物件编号，同号物件仍须按施放者区分。
    Passive(u32, u32, i32),
}

impl Group {
    /// 4498C0 以 0xffff 表示无对象，有组号的界面循环也使用这个值。
    fn is_interface(self) -> bool {
        matches!(self, Self::Interface | Self::Object(0xffff, _))
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub enum Command {
    Play {
        tag: String,
        group: Group,
        x: Option<i32>,
    },
    /// BEA165 在分派 RANDOM 和 GROUP 之前按对象组登记延迟。
    PlayDelayed {
        tag: String,
        group: Group,
        x: Option<i32>,
        delay_ms: i32,
    },
    Stop(Group),
    StopObjects,
    StopPassive(u32),
    /// 同图清场时撤销一只怪物及其附属物的播放，保留其他域的同号实例。
    StopMonster([u16; 2]),
    Volume(Volume),
    /// 549760 独立于设置页面的当前地图音乐倍率。
    MusicRate(f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Volume {
    pub effects: u8,
    pub music: u8,
}

impl Default for Volume {
    /// CFD4D0 从 10591F4/8 安装两路默认值。
    fn default() -> Self {
        Self {
            effects: 100,
            music: 100,
        }
    }
}

impl Volume {
    /// 保留设置边界和原引擎 0..255 的整数音量台阶；音乐最低档直接暂停。
    pub fn levels(self) -> [u8; 2] {
        [
            level(effect_base(self.effects, 0, 0, 2.5)),
            music_level(self.music, 0),
        ]
    }
}

/// BE8D70 和 BE8390 写入槽内基值，启动和修改设置时的衰减系数不同。
fn effect_base(volume: u8, adjust: i32, offset: i32, factor: f64) -> i32 {
    if volume == 0 {
        return -10000;
    }
    let base = (f64::from(volume.min(100)) - 100.) * 100. + f64::from(adjust);
    ((base - f64::from(offset).abs() * factor) as i32).clamp(-10000, 0)
}

/// A1AC40 把最低档转为暂停请求，BE87B0 的音乐上限比音效低 1500。
fn music_level(volume: u8, adjust: i32) -> u8 {
    if volume <= 30 {
        return 0;
    }
    level((i32::from(volume.min(100)) - 115) * 100 + adjust)
}

/// 起始音量由百分之一单位转为原 FSOUND_SetVolume 参数。
fn level(v: i32) -> u8 {
    ((v.clamp(-10000, 0) + 10000) * 255 / 10000) as u8
}

/// BE9178、BE91C7 用单精度常量参与 x87 运算，最后一步才截断为设备参数。
fn spatial_levels(base: i32, offset: i32) -> (u8, i32) {
    let dx = f64::from(offset);
    let factor = f64::from(0.0255_f32);
    let value = (f64::from(base + 10000) - dx.abs() * 2.5) * factor;
    let pan = ((dx * 30. * factor + 255.) * 0.5) as i32;
    (value as u8, pan.clamp(-255, 255))
}

struct AudioRandom(u32);

impl AudioRandom {
    /// C5D24C 返回 15 位。即使模数大于 32768，原程序也只调用一次。
    fn next(&mut self) -> i32 {
        dnf_game::random::next_15_bits(&mut self.0)
    }

    /// BEB3C0、BEB600 和 BEBA70 共用的整数偏移。
    fn vary(&mut self, base: i32, range: i32) -> i32 {
        if range > 0 {
            base.saturating_add(self.next() % range.saturating_mul(2) - range)
        } else {
            base
        }
    }

    /// BEB4C0 以千分之一为步长，保留浮点声源坐标直到减去听者位置。
    fn position(&mut self, base: f32, range: f32) -> f32 {
        let span = (f64::from(range) * 2000.) as i32;
        if span <= 0 {
            return base;
        }
        (f64::from(self.next() % span) * f64::from(0.001_f32) + f64::from(base) - f64::from(range))
            as f32
    }
}

/// 设备回调与 Vorbis 输入共用双声道线性插值，整数相位跨块保留。
struct StereoClock {
    last: [f32; 2],
    next: [f32; 2],
    phase: u64,
}

impl StereoClock {
    /// 首次采样需要的源帧数由调用方决定，设备可从静音起步，音乐从第一帧起步。
    fn new(phase: u64) -> Self {
        Self { last: [0.; 2], next: [0.; 2], phase }
    }

    /// 每取得一帧源样本就移动插值区间，欠载时不推进。
    fn push(&mut self, frame: [f32; 2], output_rate: u64) {
        self.last = self.next;
        self.next = frame;
        self.phase -= output_rate;
    }

    /// 按源与目标的时钟比推进一帧，不累积浮点舍入误差。
    fn sample(&mut self, input_rate: u64, output_rate: u64) -> [f32; 2] {
        let t = self.phase as f32 / output_rate as f32;
        self.phase += input_rate;
        std::array::from_fn(|c| self.last[c] + (self.next[c] - self.last[c]) * t)
    }
}

struct Music {
    tag: Arc<Tag>,
    source: Arc<dnf_pvf::FileBytes>,
    reader: OggStreamReader<Cursor<MusicBytes>>,
    packet: Vec<i16>,
    clock: StereoClock,
    rate: u32,
    index: usize,
}

struct MusicBytes(Arc<dnf_pvf::FileBytes>);
impl AsRef<[u8]> for MusicBytes {
    /// 流解码器只借用已校验的压缩文件，不为每首音乐复制一份私有正文。
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl Music {
    /// 原音乐使用独立流，保留压缩数据并逐包解码，不把整首音乐扩展为常驻 PCM。
    fn new(tag: Arc<Tag>, data: Arc<database::Track>) -> Result<Self> {
        let data = Arc::new(data.open()?);
        let reader = OggStreamReader::new(Cursor::new(MusicBytes(data.clone())))?;
        let rate = reader.ident_hdr.audio_sample_rate;
        ensure!(
            reader.ident_hdr.audio_channels == 2 && matches!(rate, RATE | 48_000),
            "unexpected music format"
        );
        Ok(Self {
            tag,
            source: data,
            reader,
            packet: vec![],
            clock: StereoClock::new(2 * u64::from(RATE)),
            rate,
            index: 0,
        })
    }

    /// 读取一帧原始立体声，曲尾按当前声明重新打开，拒绝空流无限重试。
    fn read_frame(&mut self) -> Result<Option<[f32; 2]>> {
        let mut restarted = false;
        while self.index >= self.packet.len() {
            if let Some(packet) = self.reader.read_dec_packet_itl()? {
                ensure!(
                    self.reader.ident_hdr.audio_channels == 2
                        && self.reader.ident_hdr.audio_sample_rate == self.rate
                        && packet.len().is_multiple_of(2),
                    "unexpected music packet format"
                );
                self.packet = packet;
                self.index = 0;
            } else {
                if self.tag.loop_delay < 0 {
                    return Ok(None);
                }
                ensure!(!restarted, "empty looping music");
                self.reader = OggStreamReader::new(Cursor::new(MusicBytes(self.source.clone())))?;
                restarted = true;
            }
        }
        let frame = std::array::from_fn(|c| f32::from(self.packet[self.index + c]));
        self.index += 2;
        Ok(Some(frame))
    }

    /// 44.1 kHz 直接混音，其他已核实的流按原始采样率推进，暂停期间保持解码位置及相位。
    fn mix(&mut self, out: &mut [[f32; 2]], volume: u8) -> Result<bool> {
        if volume <= 30 {
            return Ok(true);
        }
        let gain = f32::from(music_level(volume, self.tag.volume_adjust)) / 255. / 32768.;
        for frame in out {
            let sample = if self.rate == RATE {
                let Some(sample) = self.read_frame()? else {
                    return Ok(false);
                };
                sample
            } else {
                while self.clock.phase >= u64::from(RATE) {
                    let Some(sample) = self.read_frame()? else {
                        return Ok(false);
                    };
                    self.clock.push(sample, u64::from(RATE));
                }
                self.clock.sample(u64::from(self.rate), u64::from(RATE))
            };
            frame[0] += sample[0] * gain;
            frame[1] += sample[1] * gain;
        }
        Ok(true)
    }
}

#[derive(Clone)]
struct Request {
    tag: Arc<Tag>,
    skip_silence: bool,
    group: Group,
    x: Option<i32>,
    played: u32,
    parent: Option<(Arc<Tag>, u32)>,
}

struct Voice {
    request: Request,
    pcm: database::Pcm,
    tail: Option<prefetch::Tail>,
    frames: usize,
    // 极慢读取时仍按原样本时间轴推进，不在后续帧补播过期声音。
    starved: bool,
    cursor: usize,
    x: Option<f32>,
    base: i32,
    slot: usize,
}

impl Voice {
    /// BE8D1A、BE917B 保存的是有符号的水平位置差。
    fn offset(&self, listener: i32) -> i32 {
        self.x
            .map_or(0, |x| (f64::from(x) - f64::from(listener)) as i32)
    }

    /// BE9178 从已钳制的基值再减去当下距离的衰减。无坐标声音沿用启动音量。
    fn gains(&self, listener: i32) -> [f32; 2] {
        let offset = self.offset(listener);
        let (value, pan) = if self.x.is_some() {
            spatial_levels(self.base, offset)
        } else {
            (level(self.base), 127)
        };
        let gain = f32::from(value) / 255.;
        // 软件输出在原始声像中心保持两路等增益，超出左右端点后饱和。
        let pan = pan.clamp(0, 255) as f32;
        [
            gain * ((255. - pan) / 128.).min(1.),
            gain * (pan / 127.).min(1.),
        ]
    }
}

/// 同一实例跨界面重建存在，保留音乐流位置、各对象的组和延迟队列。
pub struct AudioProcessor {
    tags: Database,
    samples: database::streaming::Cache,
    readers: Option<prefetch::Readers>,
    next_music: Option<prefetch::PendingMusic>,
    pub(crate) late_samples: u64,
    undefined: HashSet<String>,
    stage: Vec<String>,
    music: Option<Music>,
    voices: Vec<Voice>,
    pending: Vec<(u64, Request)>,
    listener: i32,
    frame: u64,
    volume: Volume,
    music_rate: f32,
    random: AudioRandom,
}

impl AudioProcessor {
    /// 只读取 dnf-client 已核对的资源，不回查本机来源。
    pub fn open(root: &Path) -> Result<Self> {
        let (tags, undefined) = database::load(root)?;
        Ok(Self {
            tags,
            samples: database::streaming::Cache::default(),
            readers: None,
            next_music: None,
            late_samples: 0,
            undefined,
            stage: vec![],
            music: None,
            voices: Vec::with_capacity(CHANNELS),
            pending: vec![],
            listener: 0,
            frame: 0,
            volume: Volume::default(),
            music_rate: 1.,
            random: AudioRandom(rand::random()),
        })
    }

    /// 实时设备开启后台读取。离线逐采样验证没有墙钟等待，使用同一索引同步取样。
    fn realtime(&mut self) -> Result<()> {
        self.readers = Some(prefetch::Readers::new()?);
        Ok(())
    }

    /// 离开设备时只保留持续循环，避免恢复后补播上次战斗的打击、按键与延迟声。
    fn discard_transients(&mut self) {
        let continuous = |r: &Request| {
            let looping = |t: &Tag| t.loop_delay >= 0 && t.loop_times == 0;
            looping(&r.tag) || r.parent.as_ref().is_some_and(|(t,_)|looping(t))
        };
        self.voices.retain(|v| continuous(&v.request));
        self.pending.retain(|(_,r)| continuous(r));
    }

    /// 停止指定组的全部短样本和待执行任务，背景音乐由场景切换独立管理。
    pub fn stop(&mut self, group: Group) {
        self.retain_groups(|g| g != group);
    }

    /// 对象重建和切换地图须同时回收正在播放以及仍在等待的声音。
    fn retain_groups(&mut self, keep: impl Fn(Group) -> bool) {
        self.voices.retain(|v| keep(v.request.group));
        self.pending.retain(|(_, r)| keep(r.group));
    }

    /// 同图更新听者和声音列表，标签不变时保留现有环境声。
    pub fn set_scene(&mut self, tags: &[String], listener: i32) -> Result<()> {
        if self.stage == tags {
            self.listener = listener;
            return Ok(());
        }
        self.enter_scene(tags, listener, false)
    }

    /// 584930 按顺序重新分派地图组。MAP 没有 [sound] 时只回收旧组，退出到空界面才停音乐。
    fn enter_scene(&mut self, tags: &[String], listener: i32, in_map: bool) -> Result<()> {
        for tag in tags {
            // 与 play 共用原 XML 未声明的查表失败分支，已声明但漏包仍须报错。
            ensure!(
                self.tags.contains_key(tag) || self.undefined.contains(tag),
                "unmounted scene audio {tag}"
            );
        }
        self.listener = listener;
        self.retain_groups(Group::is_interface);
        self.music_rate = 1.;
        if !in_map && tags.is_empty() {
            self.next_music = None;
            self.music = None;
        }
        for (i, tag) in tags.iter().enumerate() {
            self.play(tag, Group::Map(i), None)?;
        }
        self.stage = tags.to_vec();
        Ok(())
    }

    /// 584930同图更换BGM优先级只回收原场景组，角色和物件的正在播放及延迟声音继续存在。
    fn change_bgm(&mut self,tags:&[String],listener:i32)->Result<()> {
        for tag in tags {ensure!(self.tags.contains_key(tag)||self.undefined.contains(tag),"unmounted scene audio {tag}");}
        self.listener=listener;self.retain_groups(|group|!matches!(group,Group::Map(_)));
        for (i,tag) in tags.iter().enumerate(){self.play(tag,Group::Map(i),None)?;}
        self.stage=tags.to_vec();Ok(())
    }

    /// 同时用于窗口线程转交的命令和离线采样。
    pub fn apply(&mut self, command: Command) -> Result<()> {
        match command {
            Command::Play { tag, group, x } => self.play(&tag, group, x)?,
            Command::PlayDelayed { tag, group, x, delay_ms } => {
                self.play_with_delay(&tag, group, x, delay_ms)?
            }
            Command::Stop(group) => self.stop(group),
            Command::StopPassive(owner) => {
                self.retain_groups(|g| !matches!(g, Group::Passive(id, _, _) if id == owner))
            }
            Command::StopMonster(identity) => {
                let owner = SceneAudio::apc_owner(identity);
                self.retain_groups(|group| match group {
                    Group::BossAppear(id) => id != identity,
                    Group::Object(id, _) | Group::Passive(id, _, _) => id != owner,
                    _ => true,
                });
            }
            Command::MusicRate(rate) => self.music_rate = rate,
            Command::StopObjects => {
                self.music_rate = 1.;
                self.retain_groups(|g| g.is_interface() || matches!(g, Group::Map(_)))
            }
            Command::Volume(volume) => {
                if volume.effects != self.volume.effects {
                    for voice in &mut self.voices {
                        let tag = &voice.request.tag;
                        let adjust = self.random.vary(tag.volume_adjust, tag.volume_range);
                        voice.base =
                            effect_base(volume.effects, adjust, voice.offset(self.listener), 3.);
                    }
                }
                self.volume = volume;
            }
        }
        Ok(())
    }

    /// 由真实标签而非名称前缀选择类型；未打包的声音显式报告。
    pub fn play(&mut self, name: &str, group: Group, x: Option<i32>) -> Result<()> {
        self.play_with_delay(name, group, x, 0)
    }

    /// BEAD30 安排首次发声，BEA229 比较剩余时间，到期才由 BEA250 调用 BEA000。
    fn play_with_delay(&mut self, name: &str, group: Group, x: Option<i32>, delay_ms: i32) -> Result<()> {
        if name.is_empty() {
            return Ok(());
        }
        let Some(tag) = self.tags.get(name).cloned() else {
            // BEA139..BEA140 查表失败直接返回。只对脚本已引用且原 XML 未定义的名称生效。
            if self.undefined.contains(name) {
                return Ok(());
            }
            anyhow::bail!("unmounted audio tag {name}");
        };
        if self.volume.effects == 0 && matches!(tag.kind, Kind::Effect(_) | Kind::Ambient(..)) {
            return Ok(());
        }
        let request = Request {
            skip_silence: tag.weapon && tag.loop_delay < 0,
            tag,
            group,
            x,
            played: 0,
            parent: None,
        };
        if delay_ms > 0 {
            self.schedule(request, delay_ms);
            Ok(())
        } else {
            self.start(request, 0)
        }
    }

    /// 按样本时钟安排毫秒延迟，停止组时连同尚未开始的声音一起回收。
    fn schedule(&mut self, request: Request, ms: i32) {
        let delay = ms.max(0) as u64 * u64::from(RATE) / 1000;
        self.pending.push((self.frame + delay, request));
    }

    /// 展开 GROUP/ RANDOM，权重按原序累加到 1..100；完成后仍可再次随机选择。
    fn start(&mut self, r: Request, depth: usize) -> Result<()> {
        ensure!(depth < self.tags.len(), "recursive audio tag");
        match &r.tag.kind {
            Kind::Unavailable=>{},
            Kind::Music(data) => {
                // BEBA60 重新分派 RANDOM 的子项，直到 BE9080 才用实际文件判断是否需要换流。
                if self.music.as_ref().is_some_and(
                    |m| matches!(&m.tag.kind, Kind::Music(bytes) if Arc::ptr_eq(bytes, data)),
                ) {
                    self.next_music = None;
                } else if let Some(readers) = &self.readers {
                    if !self.next_music.as_ref().is_some_and(|m| Arc::ptr_eq(&m.track, data)) {
                        self.next_music = Some(readers.track(r.tag.clone(), data.clone())?);
                    }
                } else {
                    self.music = Some(Music::new(r.tag.clone(), data.clone())?);
                }
            }
            Kind::Group(items) | Kind::Random(items) => {
                let random = matches!(r.tag.kind, Kind::Random(_));
                let mut roll = if random {
                    self.random.next() % 100 + 1
                } else {
                    0
                };
                for item in items {
                    if random {
                        roll -= item.prob;
                        if roll > 0 {
                            continue;
                        }
                    }
                    // BEB950 先按完整权重抽取，BEA139 查不到子项即结束该次请求，不重新抽签。
                    let Some(child) = self.tags.get(&item.tag) else {
                        if random {
                            break;
                        }
                        continue;
                    };
                    let next = Request {
                        tag: child.clone(),
                        skip_silence: r.skip_silence && child.loop_delay < 0,
                        group: r.group,
                        x: r.x,
                        parent: Some((r.tag.clone(), r.played)),
                        played: 0,
                    };
                    let delay = if item.delay > 0 {
                        self.random.vary(item.delay, item.range)
                    } else {
                        0
                    };
                    if delay > 0 {
                        self.schedule(next, delay);
                    } else {
                        self.start(next, depth + 1)?;
                    }
                    if random {
                        break;
                    }
                }
            }
            Kind::Effect(pcm) | Kind::Ambient(pcm, ..) => {
                // 组合标签也可指向 MUSIC，静音音效只在叶子节点生效。
                if self.volume.effects == 0 { return Ok(()); }
                let x = match (r.x, &r.tag.kind) {
                    (Some(x), _) => Some(x as f32),
                    (None, Kind::Ambient(_, base, range)) => {
                        Some(self.random.position(*base, *range))
                    }
                    _ => None,
                };
                // 只有实际启动的叶子声音才从原包取样，设备回调不接触文件。
                let frames = pcm.frames;
                // 武器的单次音效从第一个有效采样开始，不改变 ITEM 定时、环境声及循环周期。
                let cursor = if r.skip_silence && matches!(r.tag.kind, Kind::Effect(_)) {
                    pcm.onset
                } else {
                    0
                };
                let (pcm, tail) = if let Some(readers) = &self.readers {
                    (pcm.head.clone(), readers.effect(pcm)?)
                } else {
                    (self.samples.get(pcm)?, None)
                };
                let mut voice = Voice {
                    pcm,
                    tail,
                    frames,
                    starved: false,
                    request: r,
                    cursor,
                    x,
                    base: 0,
                    slot: 0,
                };
                let offset = voice.offset(self.listener);
                // BE8B70 从低槽号开始取第一个空槽。满槽时把新声源的绝对距离
                // 与旧槽的有符号位置差比较，距离相同取最后一个，不触发自然完成。
                if self.voices.len() == CHANNELS {
                    let old = self
                        .voices
                        .iter()
                        .max_by_key(|v| v.offset(self.listener))
                        .expect("full channel list");
                    if old.offset(self.listener) < offset.saturating_abs() {
                        return Ok(());
                    }
                    self.voices.remove(old.slot);
                }
                voice.slot = self
                    .voices
                    .iter()
                    .enumerate()
                    .position(|(i, v)| i != v.slot)
                    .unwrap_or(self.voices.len());
                let tag = &voice.request.tag;
                let adjust = self.random.vary(tag.volume_adjust, tag.volume_range);
                voice.base = effect_base(self.volume.effects, adjust, offset, 2.5);
                self.voices.insert(voice.slot, voice);
            }
        }
        Ok(())
    }

    /// 完成后触发该样本及声明它的组合标签的循环；LOOP_TIMES 包含首次播放。
    fn finished(&mut self, mut r: Request) {
        if let Some((tag, played)) = r.parent.take() {
            self.repeat(Request {
                tag,
                played,
                ..r.clone()
            });
        }
        self.repeat(r);
    }

    /// 父标签重新随机选取子项时延续已播次数，子样本的独立循环不重复通知父标签。
    fn repeat(&mut self, mut r: Request) {
        let tag = &r.tag;
        r.played = r.played.saturating_add(1);
        if tag.loop_delay >= 0 && (tag.loop_times == 0 || r.played < tag.loop_times) {
            let delay = self.random.vary(tag.loop_delay, tag.loop_range);
            self.schedule(r, delay);
        }
    }

    /// 混音以最近的任务或样本结尾为分界，跨任意设备缓冲区都不会截断短声音。
    pub fn mix(&mut self, mut out: &mut [[f32; 2]]) -> Result<()> {
        out.fill([0.; 2]);
        if let Some(result) = self.next_music.as_ref().and_then(prefetch::PendingMusic::take) {
            self.next_music = None;
            match result {
                Ok(music) => self.music = Some(music),
                Err(err) => eprintln!("音乐预读失败 {err:#}"),
            }
        }
        while !out.is_empty() {
            while let Some(i) = self.pending.iter().position(|(at, _)| *at <= self.frame) {
                let (_, request) = self.pending.remove(i);
                self.start(request, 0)?;
            }
            let mut n = out.len();
            for (at, _) in &self.pending {
                n = n.min((*at - self.frame) as usize);
            }
            for v in &self.voices {
                n = n.min(v.frames - v.cursor);
            }
            let (block, rest) = out.split_at_mut(n);
            if let Some(m) = &mut self.music {
                match m.mix(block, (f32::from(self.volume.music) * self.music_rate) as u8) {
                    Ok(true) => {}
                    Ok(false) => self.music = None,
                    Err(err) => {
                        self.music = None;
                        return Err(err);
                    }
                }
            }
            for v in &mut self.voices {
                if let Some(result) = v.tail.as_ref().and_then(prefetch::Tail::ready) {
                    match result {
                        Ok(full) => v.pcm = full.clone(),
                        Err(err) => eprintln!("音效预读失败 {err:#}"),
                    }
                    v.tail = None;
                }
                let [l, r] = v.gains(self.listener);
                let available = v.pcm.len().saturating_sub(v.cursor).min(n);
                if available < n && !v.starved {
                    self.late_samples += 1;
                    v.starved = true;
                }
                for (i, frame) in block[..available].iter_mut().enumerate() {
                    let [left,right] = v.pcm.stereo_frame(v.cursor + i);
                    frame[0] += l * left;
                    frame[1] += r * right;
                }
                v.cursor += n;
            }
            for frame in block {
                for s in frame {
                    *s = s.clamp(-1., 1.);
                }
            }
            self.frame += n as u64;
            while let Some(i) = self.voices.iter().position(|v| v.cursor == v.frames) {
                let v = self.voices.remove(i);
                self.finished(v.request);
            }
            out = rest;
        }
        Ok(())
    }
}
