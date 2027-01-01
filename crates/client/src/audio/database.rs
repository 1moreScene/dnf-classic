//! 仅挂载清单选中的原始 AudioTagDatabase 记录和正文，保持 XML 的 ITEM 顺序。
use crate::assets::{checked, checked_file, normalize};
use anyhow::{Context, Result, bail, ensure};
use bytes::Bytes;
#[path = "effect_vorbis.rs"]
mod effect_vorbis;
#[path = "streaming.rs"]
pub(super) mod streaming;
pub(super) use streaming::{Sample, Track};
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Cursor,
    path::Path,
    sync::Arc,
};

#[derive(Debug)]
pub(super) struct Item {
    pub tag: String,
    pub prob: i32,
    pub delay: i32,
    pub range: i32,
}

#[derive(Debug)]
pub(super) enum Kind {
    /// BEC410 保留标签，BEAD70 取不到原样本时由 BEA000 结束请求，不建立播放槽。
    Unavailable,
    Effect(Sample),
    Ambient(Sample, f32, f32),
    Music(Arc<Track>),
    Group(Vec<Item>),
    Random(Vec<Item>),
}

/// WAV 保留来源正文，播放游标统一使用混音时钟的帧数。
#[derive(Debug, Clone)]
pub(super) enum Pcm {
    Unsigned8(Bytes),
    Unsigned8HalfRate(Bytes),
    Stereo8(Bytes),
    Signed16(Bytes),
    Stereo16(Bytes),
}

impl Pcm {
    /// 只越过连续的数字静音，保留最弱的非零采样。全静音样本仍按原长度结束。
    pub fn onset(&self) -> usize {
        match self {
            Self::Unsigned8(data) => data.iter().position(|&s| s != 128),
            // 第一个非静音源帧之前的插值帧也有信号。
            Self::Unsigned8HalfRate(data) => data
                .iter()
                .position(|&s| s != 128)
                .map(|i| (i * 2).saturating_sub(1)),
            Self::Stereo8(data) => data.chunks_exact(2).position(|s| s != [128; 2]),
            Self::Stereo16(data) => data.chunks_exact(4).position(|s| s != [0; 4]),
            Self::Signed16(data) => data.chunks_exact(2).position(|s| s != [0, 0]),
        }
        .unwrap_or(0)
    }

    /// 采样点数决定循环边界和父级声音组的完成时刻。
    pub fn len(&self) -> usize {
        match self {
            Self::Unsigned8(data) => data.len(),
            Self::Unsigned8HalfRate(data) => data.len() * 2,
            Self::Stereo8(data) | Self::Signed16(data) => data.len() / 2,
            Self::Stereo16(data) => data.len() / 4,
        }
    }

    /// 立体声音效保留原左右声道。单声道共用同一采样再交给既有声像与空间衰减。
    pub fn stereo_frame(&self, i: usize) -> [f32; 2] {
        match self {
            Self::Stereo8(data) => {
                [data[2 * i], data[2 * i + 1]].map(|n| (f32::from(n) - 128.) / 128.)
            }
            Self::Stereo16(data) => std::array::from_fn(|ch| {
                let pos = 4 * i + 2 * ch;
                f32::from(i16::from_le_bytes([data[pos], data[pos + 1]])) / 32768.
            }),
            Self::Unsigned8(data) => [(f32::from(data[i]) - 128.) / 128.; 2],
            Self::Unsigned8HalfRate(data) => {
                // 22050 → 44100 Hz：偶数帧取原值，奇数帧线性插值，末尾保持最后一个采样。
                let index = i / 2;
                let a = f32::from(data[index]);
                let b = f32::from(data[(index + i % 2).min(data.len() - 1)]);
                [((a + b) * 0.5 - 128.) / 128.; 2]
            }
            Self::Signed16(data) => {
                [f32::from(i16::from_le_bytes([data[2 * i], data[2 * i + 1]])) / 32768.; 2]
            }
        }
    }

    /// 离线单声道断言使用两路均值，实际播放始终保留左右声道。
    #[cfg(test)]
    pub fn sample(&self, i: usize) -> f32 {
        let [left, right] = self.stereo_frame(i);
        (left + right) * 0.5
    }
}

#[derive(Debug)]
pub(super) struct Tag {
    pub kind: Kind,
    pub weapon: bool,
    pub volume_adjust: i32,
    pub volume_range: i32,
    // BEB710 保存此值，BE8B96 选择满槽替换对象时读取的却是声源相对位置。
    pub _priority: i32,
    pub loop_delay: i32,
    pub loop_range: i32,
    pub loop_times: u32,
}

pub(super) type Database = HashMap<String, Arc<Tag>>;

/// 按 RIFF 的长度和偶数字节边界遍历，不能假定 data 总在第 44 字节。
fn wave_from(raw: &[u8], keep: impl FnOnce(&[u8]) -> Bytes) -> Result<Pcm> {
    ensure!(
        raw.starts_with(b"RIFF") && raw.get(8..12) == Some(b"WAVE"),
        "invalid WAV"
    );
    let size = u32::from_le_bytes(raw[4..8].try_into()?) as usize;
    let raw = raw
        .get(..size.checked_add(8).context("RIFF size overflow")?)
        .context("truncated RIFF")?;
    let mut pos = 12;
    let mut pcm = None;
    let mut format = None;
    while let Some(header) = raw.get(pos..pos + 8) {
        let len = u32::from_le_bytes(header[4..].try_into()?) as usize;
        pos += 8;
        let end = pos.checked_add(len).context("WAV size overflow")?;
        let body = raw.get(pos..end).context("truncated WAV chunk")?;
        match &header[..4] {
            b"fmt " => format = Some(body),
            b"data" => pcm = Some(body),
            _ => {}
        }
        // 原包 ft_upper1.wav 的奇数长度 data 后紧接未对齐的 LIST。
        // 两个必要块都已完整校验时结束，不把尾部元数据当作音频再解析。
        if format.is_some() && pcm.is_some() {
            break;
        }
        pos = end.saturating_add(len % 2);
    }
    let fmt = format.context("WAV fmt missing")?;
    ensure!(fmt.len() >= 16 && fmt[..2] == [1, 0], "expected PCM WAV");
    let channels = u16::from_le_bytes(fmt[2..4].try_into()?);
    let rate = u32::from_le_bytes(fmt[4..8].try_into()?);
    let align = u16::from_le_bytes(fmt[12..14].try_into()?);
    let bits = u16::from_le_bytes(fmt[14..16].try_into()?);
    let pcm = pcm.filter(|p| !p.is_empty()).context("empty WAV")?;
    // 双声道 PCM8 和单声道 PCM16 的块大小都为两字节，须同时检查声道数与位深。
    ensure!(
        align != 0 && pcm.len().is_multiple_of(usize::from(align)),
        "partial WAV frame or invalid block alignment {align}"
    );
    match (rate, channels, bits, align) {
        (super::RATE, 1, 8, 1) => Ok(Pcm::Unsigned8(keep(pcm))),
        (super::RATE, 2, 8, 2) => Ok(Pcm::Stereo8(keep(pcm))),
        (rate, 1, 8, 1) if rate == super::RATE / 2 => {
            pcm.len().checked_mul(2).context("WAV frame count overflow")?;
            Ok(Pcm::Unsigned8HalfRate(keep(pcm)))
        }
        (super::RATE, 1, 16, 2) => Ok(Pcm::Signed16(keep(pcm))),
        _ => bail!("unsupported PCM: {rate} Hz, {channels} channels, {bits} bits, alignment {align}"),
    }
}

/// 按原属性名读取；当前来源 XML 全部为 ASCII，带转义的值仍由 XML 读取器还原。
fn value(node: &BytesStart<'_>, key: &str) -> Result<Option<String>> {
    node.try_get_attribute(key)?
        .map(|a| {
            Ok(a.normalized_value(quick_xml::XmlVersion::Explicit1_0)?
                .into_owned())
        })
        .transpose()
}

/// 读取声明的浮点数，未声明的字段保留构造函数默认值。
fn number(node: &BytesStart<'_>, key: &str) -> Result<f32> {
    let n = value(node, key)?
        .map(|v| v.parse::<f32>())
        .transpose()?
        .unwrap_or_default();
    ensure!(n.is_finite(), "nonfinite audio parameter");
    Ok(n)
}

/// 原始时间值以秒表示，消费端以整数毫秒计。
fn millis(node: &BytesStart<'_>, key: &str) -> Result<i32> {
    Ok((number(node, key)? * 1000.) as i32)
}

/// 同一 FILE 可由多个标签引用。只保留样本起音、位置和音乐索引。
pub(super) fn load(root: &Path) -> Result<(Database, HashSet<String>)> {
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("audio-resources.json"))?)?;
    let mut undefined = HashSet::new();
    let mut weapon_roots = HashSet::<String>::new();
    for name in [
        "combat-audio.json",
        "use-feedback-audio.json",
        "recovery-audio.json",
        "revival-audio.json",
        "superarmor-audio.json",
        "active-status-audio.json",
        "appendage-audio.json",
        "passive-object-audio.json",
        "passive-hit-audio.json",
        "breakable-audio.json",
        "cityhall-audio.json",
        "death-actions-audio.json",
        "mechanism-audio.json",
        "starfish-audio.json",
        "devices-audio.json",
        "sealed-audio.json",
        "vehicle-audio.json",
        "tombstone-audio.json",
        "default-weapon-audio.json",
        "equipment-weapon-audio.json",
        "emoticon-audio.json",
        "initial-skill-audio.json",
        "common-skill-audio.json",
        "swordman-skill-audio.json",
        "gunner-skill-audio.json",
        "gunner-spitfire-audio.json",
        "gunner-ranger-shot-audio.json",
        "gunner-ranger-awakening-audio.json",
        "gunner_ranger_rapid-audio.json",
        "at_spitfire-audio.json",
        "gunner-mechanic-audio.json",
        "gunner-mechanic-spirit-audio.json",
        "at_mechanic-audio.json",
        "gunner-ranger-hawk-audio.json",
        "at_ranger_sonic-audio.json",
        "priest_common-audio.json",
        "priest_awakening-audio.json",
        "priest-protection-audio.json",
        "priest_monk-audio.json",
        "priest_area-audio.json",
        "at_ranger-audio.json",
        "at_ranger_dance-audio.json",
        "gunner-launcher-audio.json",
        "at_launcher-audio.json",
        "crusader-attacks-audio.json",
        "crusader-blessings-audio.json",
        "fighter-skill-audio.json",
        "nen-skill-audio.json",
        "striker-skill-audio.json",
        "brawler-skill-audio.json",
        "exorcist-audio.json",
        "grappler-audio.json",
        "expert-production-audio.json",
        "npc-dialog-audio.json",
        "quest-audio.json",
        "class-change-audio.json",
        "class-change-video-audio.json",
        "tutorial-audio.json",
        "throw-audio.json",
        "dungeon-audio.json",
        "dungeon-maps-audio.json",
        "dungeon-entry-audio.json",
        "monster-hit-audio.json",
        "monster-action-audio.json",
        "monster-apc-audio.json",
        "creature-audio.json",
        "creature-skill-audio.json",
        "creature-attack-audio.json",
        "bloodhell-audio.json",
        "naias-audio.json",
        "noirpera-audio.json",
        "noirpera-native-audio.json",
        "mage-audio.json",
        "elementalist-audio.json",
        "witch-audio.json",
        "battle-mage-audio.json",
        "summoner-audio.json",
        "noirpera-apc-audio.json",
        "underfoot-audio.json",
        "fortress-audio.json",
        "charnak-audio.json",
        "antberr-audio.json",
        "gbl-audio.json",
        "vilmark-audio.json",
        "screaming-cave-audio.json",
        "spine-lotus-audio.json",
        "dungeon-finale-audio.json",
        "dungeon-loot-audio.json",
        "loot-feedback-audio.json",
        "gold-drop-audio.json",
        "storage-audio.json",
        "npc-audio.json",
        "upgrade-audio.json",
        "quickslot-audio.json",
        "party-audio.json",
        "exchange-audio.json",
        "channel-audio.json",
        "pvp-audio.json",
        "pvp-objects-audio.json",
        "pvp-normalize-audio.json",
        "experience-audio.json",
        "experience-book-audio.json",
        "permanent-audio.json",
        "combat_items-audio.json",
        "stamina-audio.json",
        "avatar-audio.json",
        "emblem-audio.json",
        "emblem-window-audio.json",
        "item-drag-audio.json",
        "booster-audio.json",
        "fortune-audio.json",
        "lottery-audio.json",
        "town-move-audio.json",
        "town-disguise-audio.json",
    ] {
        let extra = root.join(name);
        if !extra.try_exists()? {
            continue;
        }
        let additional: serde_json::Value = serde_json::from_slice(&fs::read(extra)?)?;
        // 使用 CHR、EQU 和射击资料登记的入口，不能按 WAV 路径修改共享样本。
        if name == "equipment-weapon-audio.json" {
            weapon_roots = serde_json::from_value(additional["roots"].clone())?;
        }
        ensure!(
            additional["database"] == manifest["database"],
            "audio database differs"
        );
        // 增量清单也可能包含原 XML 省略扩展名的实际归档路径。
        if let Some(paths) = additional["sample_overrides"].as_object() {
            for (key, value) in paths {
                let old = manifest["sample_overrides"].get(key);
                ensure!(old.is_none_or(|v| v == value), "conflicting audio path");
                manifest["sample_overrides"][key] = value.clone();
            }
        }
        if let Some(names) = additional.get("missing_roots") {
            undefined.extend(serde_json::from_value::<Vec<String>>(names.clone())?);
        }
        for key in ["tags", "packages", "music"] {
            manifest[key]
                .as_array_mut()
                .context("invalid audio manifest")?
                .extend(
                    additional[key]
                        .as_array()
                        .context("invalid additional audio manifest")?
                        .iter()
                        .cloned(),
                );
        }
    }
    let xml = checked(root, &manifest["database"], "path")?;
    let selected: HashSet<String> = serde_json::from_value(manifest["tags"].clone())?;
    let absent=unavailable_samples(&xml,&undefined,&selected)?;
    let mut samples = HashMap::new();
    for record in manifest["packages"]
        .as_array()
        .context("audio packages missing")?
    {
        // 解析时切片借用已校验的整包，索引只复制起音，循环结束即可回收整个归档。
        let data = Bytes::from_owner(checked_file(root, record, "path")?);
        let source = Arc::new(root.join(record["path"].as_str().context("audio path")?));
        let pack = dnf_npk::Archive::new(
            Cursor::new(&data[..]),
            &dnf_npk::FILENAME_KEY,
            Default::default(),
        )?;
        for entry in pack.entries() {
            let path = normalize(&entry.path);
            let raw = pack.entry_bytes(entry.index)?;
            let sample = Sample::index(source.clone(), entry.offset, data.slice_ref(raw));
            let sample = sample.with_context(|| format!("invalid sound sample {path}"))?;
            ensure!(samples.insert(path, sample).is_none(), "duplicate WAV");
        }
    }
    let mut music = HashMap::new();
    // 清单中的来源名和实际归档名均使用规范化虚拟路径，解码后的正文只保存一次。
    if let Some(overrides) = manifest.get("sample_overrides") {
        for (name, path) in overrides.as_object().context("invalid audio overrides")? {
            let path = path.as_str().context("invalid audio sample path")?;
            let pcm = samples
                .get(path)
                .with_context(|| format!("missing audio sample {path}"))?
                .clone();
            ensure!(
                samples.insert(name.clone(), pcm).is_none(),
                "duplicate audio path {name}"
            );
        }
    }
    for record in manifest["music"]
        .as_array()
        .context("audio music missing")?
    {
        let data = Track::index(root, record)?;
        music.insert(
            normalize(record["path"].as_str().context("music path")?),
            Arc::new(data),
        );
    }
    let (tags,declared)=parse_tags(&xml,&selected,&absent,&weapon_roots,&samples,&music)?;
    // 有声明但原 WAV 缺失的叶子保留在 tags；这里仅保留原 XML 查表失败的名称。
    undefined.retain(|id| !declared.contains(id));
    let mounted = tags
        .into_iter()
        .map(|(id, tag)| (id, Arc::new(tag)))
        .collect();
    Ok((mounted, undefined))
}

/// 按顶层登记顺序解析所选原记录；重名对象及其 ITEM 不修改已有声明。
fn parse_tags(xml:&[u8],selected:&HashSet<String>,absent:&HashSet<String>,weapon_roots:&HashSet<String>,
    samples:&HashMap<String,Sample>,music:&HashMap<String,Arc<Track>>)
    ->Result<(HashMap<String,Tag>,HashSet<String>)> {
    let mut reader = Reader::from_reader(xml);
    let mut tags = HashMap::new();
    let mut declared = HashSet::new();
    let mut current = None;
    loop {
        match reader.read_event()? {
            Event::Start(node) | Event::Empty(node) => {
                let name = node.name();
                if name.as_ref() == b"AudioTagDatabase" {
                    continue;
                }
                if name.as_ref() == b"ITEM" {
                    if let Some(ref id) = current {
                        let tag: &mut Tag = tags.get_mut(id).context("missing ITEM parent")?;
                        let (Kind::Random(items) | Kind::Group(items)) = &mut tag.kind else {
                            bail!("invalid audio ITEM")
                        };
                        items.push(Item {
                            tag: value(&node, "TAG")?.context("missing TAG")?,
                            prob: number(&node, "PROB")? as i32,
                            delay: millis(&node, "DELAY")?,
                            range: millis(&node, "DELAY_RANGE")?,
                        });
                    }
                    continue;
                }
                current = None;
                let id = value(&node, "ID")?.context("audio ID missing")?;
                declared.insert(id.clone());
                if !selected.contains(&id) && !absent.contains(&id) {
                    continue;
                }
                // BEA420 返回哈希节点，+10 是登记记录指针，并非 Tag 的 LOOP_DELAY。
                // BE9DDD–BE9E08 销毁重名的新对象；ITEM 同样不得附加到先前的组。
                if tags.contains_key(&id) {
                    continue;
                }
                let path = normalize(&value(&node, "FILE")?.unwrap_or_default());
                let kind = if absent.contains(&id) {Kind::Unavailable} else {match name.as_ref() {
                    b"EFFECT" => {
                        Kind::Effect(samples.get(&path).with_context(|| path.clone())?.clone())
                    }
                    b"AMBIENT" => Kind::Ambient(
                        samples.get(&path).with_context(|| path.clone())?.clone(),
                        number(&node, "X")?,
                        number(&node, "XRANGE")?,
                    ),
                    b"MUSIC" => {
                        Kind::Music(music.get(&path).with_context(|| path.clone())?.clone())
                    }
                    b"GROUP" => Kind::Group(vec![]),
                    b"RANDOM" => Kind::Random(vec![]),
                    _ => bail!("unhandled audio record {id}"),
                }};
                let tag = Tag {
                    kind,
                    weapon: weapon_roots.contains(&id),
                    volume_adjust: (number(&node, "VOLUME_ADJUST")? * 100.) as i32,
                    volume_range: (number(&node, "VOLUME_ADJUST_RANGE")? * 100.) as i32,
                    _priority: number(&node, "PRIORITY")? as i32,
                    loop_delay: if value(&node, "LOOP_DELAY")?.is_some() {
                        millis(&node, "LOOP_DELAY")?
                    } else {
                        -1
                    },
                    loop_range: millis(&node, "LOOP_DELAY_RANGE")?,
                    loop_times: number(&node, "LOOP_TIMES")? as u32,
                };
                tags.insert(id.clone(), tag);
                current = Some(id);
            }
            Event::End(node) if node.name().as_ref() != b"ITEM" => current = None,
            Event::Eof => break,
            _ => {}
        }
    }
    ensure!(tags.len() == selected.len()+absent.len(), "missing selected audio tags");
    let mut checked = HashSet::new();
    for id in tags.keys() {
        validate_children(id, &tags, &declared, &mut HashSet::new(), &mut checked)?;
    }
    Ok((tags,declared))
}

/// 只接受来源维护器已明确记录的原样本缺项，且 XML 必须有唯一 EFFECT/AMBIENT；漏挂载仍报错。
fn unavailable_samples(xml:&[u8],missing:&HashSet<String>,selected:&HashSet<String>)->Result<HashSet<String>> {
    let mut reader=Reader::from_reader(xml);
    let mut counts:HashMap<String,(usize,bool)>=HashMap::new();
    loop {
        match reader.read_event()? {
            Event::Start(node)|Event::Empty(node)=> {
                if let Some(id)=value(&node,"ID")? {
                    let record=counts.entry(id).or_default();record.0+=1;
                    record.1=matches!(node.name().as_ref(),b"EFFECT"|b"AMBIENT")
                        && value(&node,"FILE")?.is_some_and(|path|!path.is_empty());
                }
            },
            Event::Eof=>break,
            _=>{},
        }
    }
    Ok(counts.into_iter().filter_map(|(id,(count,leaf))|
        (count==1 && leaf && missing.contains(&id) && !selected.contains(&id)).then_some(id)).collect())
}

/// 加载时检查整条 ITEM 链，避免带延迟的循环引用跨混音块反复进入队列。
fn validate_children<'a>(
    id: &'a str,
    tags: &'a HashMap<String, Tag>,
    declared: &HashSet<String>,
    path: &mut HashSet<&'a str>,
    checked: &mut HashSet<&'a str>,
) -> Result<()> {
    if checked.contains(id) {
        return Ok(());
    }
    ensure!(path.insert(id), "recursive audio tag {id}");
    let tag = tags
        .get(id)
        .with_context(|| format!("missing audio child {id}"))?;
    if let Kind::Random(items) | Kind::Group(items) = &tag.kind {
        for item in items {
            // XML 已定义但漏打包仍是错误。未定义的引用由原查表分支在播放时处理。
            if declared.contains(&item.tag) {
                validate_children(&item.tag, tags, declared, path, checked)?;
            }
        }
    }
    path.remove(id);
    checked.insert(id);
    Ok(())
}

#[cfg(test)]
include!("database_test.rs");
