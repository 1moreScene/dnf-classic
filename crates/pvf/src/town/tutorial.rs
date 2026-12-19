//! 教程提示与对话框图像索引。字段来自固定版本的 tutorialinfo.etc 和 dialogwindowimageindex.etc。
use super::Reader;
use crate::character::TextValue;
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeMap;

/// TownAndTutorialHandlers 按模块遍历 TutorialRewardEntry，同一模块可以连续发放多项。
pub fn tutorial_rewards(pvf: &crate::Archive) -> Result<BTreeMap<u8, Vec<[u32; 2]>>> {
    let rows = crate::passive_object::section(pvf, "etc/serverparameter.etc", "escalade tutorial reward")?;
    let mut table = BTreeMap::<u8, Vec<[u32; 2]>>::new();
    ensure!(rows.len() % 3 == 0, "incomplete tutorial reward");
    for row in rows.chunks_exact(3) {
        let module = row[0].parse::<u8>()?;
        let count = row[2].parse::<u32>()?;
        ensure!(module < 66 && (1..=i32::MAX as u32).contains(&count), "invalid tutorial reward");
        table.entry(module).or_default().push([row[1].parse()?, count]);
    }
    Ok(table)
}

#[derive(Debug)]
pub struct TutorialInfo {
    pub position: i32,
    pub title: TextValue,
    pub dialogs: Vec<TextValue>,
}

#[derive(Debug, Default)]
pub struct TutorialTable {
    pub entries: BTreeMap<i32, TutorialInfo>,
    pub stamina_recover_dialog: Vec<TextValue>,
}
impl TutorialTable {
    /// A7BFD7 起依次读取编号、位置、台词数、标题和台词，保留不同职业的脚本顺序。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        let mut table = Self::default();
        while r.more() {
            match r.tag()?.as_str() {
                "[tutorial info]" => {
                    let [id, position, count] = r.integers()?;
                    let count = usize::try_from(count)?;
                    let title = TextValue::from_token(r.next()?)?;
                    let mut dialogs = Vec::new();
                    for _ in 0..count {
                        dialogs.push(TextValue::from_token(r.next()?)?);
                    }
                    ensure!(r.ended("[/tutorial info]")?, "unexpected tutorial fields");
                    ensure!(
                        table
                            .entries
                            .insert(
                                id,
                                TutorialInfo {
                                    position,
                                    title,
                                    dialogs
                                }
                            )
                            .is_none(),
                        "duplicate tutorial {id}"
                    );
                }
                "[stamina recover dialog]" => {
                    while !r.ended("[/stamina recover dialog]")? {
                        table
                            .stamina_recover_dialog
                            .push(TextValue::from_token(r.next()?)?);
                    }
                }
                tag => bail!("unsupported tutorialinfo tag {tag}"),
            }
        }
        Ok(table)
    }
}

#[derive(Debug)]
pub struct DialogImages {
    pub path: String,
    pub pairs: Vec<[i32; 2]>,
}
/// A11380 用发言者类型选择头像索引及名称来源，三个编号空间互相独立。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogSpeaker {
    Npc(i32),
    Apc(i32),
    Monster(i32),
}

impl DialogSpeaker {
    /// A0CD50 以对应表内的编号比较相邻发言者，零号为当前角色。
    pub fn number(self) -> i32 {
        match self {
            Self::Npc(n) | Self::Apc(n) | Self::Monster(n) => n,
        }
    }
}

/// A16120 的每段记录中，声音、颜色和速度分别为两项字符串组成的数组。
#[derive(Debug, Default, Clone)]
pub struct DialogEffects {
    pub sounds: Vec<(String, String)>,
    pub colors: Vec<(String, [u8; 4])>,
    pub speeds: Vec<(i32, String)>,
}
impl DialogEffects {
    /// A13CC0 先保存参数，再保存可选的关联文字。A0F4E0 按低字节在前组成 RGBA。
    pub fn parse(line: &str) -> (String, Self) {
        let mut effects = Self::default();
        let mut body = String::new();
        let mut rest = line;
        while let Some((before, after)) = rest.split_once('<') {
            let Some((tag, end)) = after.split_once('>') else {
                break;
            };
            let Some((kind, args)) = tag.split_once("::") else {
                body.push_str(before);
                body.push('<');
                rest = after;
                continue;
            };
            let (value, target) = args.split_once("::").unwrap_or((args, ""));
            body.push_str(before);
            match kind {
                "color" => {
                    if let Some(rgb) = value.strip_prefix("RGB(").and_then(|s| s.strip_suffix(')'))
                    {
                        let mut parts = rgb.split(',');
                        let mut byte = || parts.next()?.trim().parse::<i32>().ok().map(|v| v as u8);
                        if let (Some(r), Some(g), Some(b)) = (byte(), byte(), byte()) {
                            effects.colors.push((target.into(), [r, g, b, 255]));
                        }
                    }
                }
                "speed" => effects
                    .speeds
                    .push((value.trim().parse().unwrap_or(0), target.into())),
                "sound" => effects.sounds.push((value.into(), target.into())),
                _ => {
                    body.push('<');
                    body.push_str(tag);
                    body.push('>');
                }
            }
            rest = end;
        }
        body.push_str(rest);
        (body, effects)
    }

    /// A11962..A11AAC 以 UTF-16 长度扣除指定文字，速度参数为该段的总毫秒数。
    pub fn duration(&self, body: &str) -> u64 {
        let units = body.encode_utf16().count() as i64;
        let duration = self.speeds.iter().fold(units * 30, |sum, (ms, target)| {
            sum + i64::from(*ms) - 30 * target.encode_utf16().count() as i64
        });
        duration.clamp(400, 80000) as u64
    }
}

#[derive(Debug, Default)]
pub struct DialogWindowImageIndex {
    pub npc: Option<DialogImages>,
    pub apc: Option<DialogImages>,
    pub monster: Option<DialogImages>,
}
impl DialogWindowImageIndex {
    /// A13F09..A1413A 读取三类对话图集。索引保留有符号值，负值不直接用作帧号。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        let mut result = Self::default();
        while r.more() {
            let (slot, end) = match r.tag()?.as_str() {
                "[npc image index pair]" => (&mut result.npc, "[/npc image index pair]"),
                "[apc image index pair]" => (&mut result.apc, "[/apc image index pair]"),
                "[monster image index pair]" => {
                    (&mut result.monster, "[/monster image index pair]")
                }
                tag => bail!("unsupported dialogwindowimageindex tag {tag}"),
            };
            ensure!(slot.is_none(), "duplicate dialog image section");
            let path = r.string()?;
            let mut pairs = Vec::new();
            while !r.ended(end)? {
                pairs.push(r.integers()?);
            }
            *slot = Some(DialogImages { path, pairs });
        }
        Ok(result)
    }
    /// A10F58 解析已本地化的 NPC 说话者，A11380 使用其编号查头像，前缀不属于显示文字。
    pub fn npc_line<'a>(&self, line: &'a str) -> Result<(&str, i32, &'a str)> {
        let Some((speaker @ DialogSpeaker::Npc(_), text)) = Self::speaker_line(line)? else {
            bail!("expected NPC dialog speaker")
        };
        let (path, frame) = self.face(speaker, None)?;
        Ok((path, frame, text))
    }
    /// A10F58、A10FEA、A1107D 读有符号编号，未指定发言者的行沿用当前发言者。
    pub fn speaker_line(line: &str) -> Result<Option<(DialogSpeaker, &str)>> {
        for (prefix, kind) in [
            ("<npc::", DialogSpeaker::Npc as fn(i32) -> DialogSpeaker),
            ("<apc::", DialogSpeaker::Apc),
            ("<monster::", DialogSpeaker::Monster),
        ] {
            if let Some(rest) = line.trim_start().strip_prefix(prefix) {
                let (id, text) = rest
                    .split_once('>')
                    .context("unterminated dialog speaker")?;
                return Ok(Some((kind(id.parse()?), text)));
            }
        }
        Ok(None)
    }

    /// A113E5..A11860 的零号为玩家，负号发言者与索引表内的负帧号分开处理。
    pub fn face(&self, speaker: DialogSpeaker, job: Option<u8>) -> Result<(&str, i32)> {
        use DialogSpeaker::*;
        let npc_frame = |frame| {
            Ok((
                self.npc
                    .as_ref()
                    .context("missing NPC faces")?
                    .path
                    .as_str(),
                frame,
            ))
        };
        let (table, id) = match speaker {
            Npc(0) | Apc(0) | Monster(0) => {
                let job = job.context("missing dialog player")?;
                return npc_frame(
                    *[51, 53, 55, 52, 54, 49]
                        .get(usize::from(job))
                        .context("invalid dialog job")?,
                );
            }
            Npc(-1) | Apc(-1) | Monster(-1) => return npc_frame(43),
            Monster(-2) => return npc_frame(48),
            Npc(id) => (&self.npc, id),
            Apc(id) => (&self.apc, id),
            Monster(id) => (&self.monster, id),
        };
        let images = table.as_ref().context("missing dialog image table")?;
        let [_, frame] = *images
            .pairs
            .iter()
            .find(|pair| pair[0] == id)
            .context("missing dialog face")?;
        if frame == -2 {
            return npc_frame(48);
        }
        ensure!(frame >= 0, "unknown dialog face mode");
        Ok((&images.path, frame))
    }
}

/// 新手教程列表的标题与说明成对出现，按脚本顺序保留引用。
pub fn book(raw: &[u8]) -> Result<Vec<(TextValue, TextValue)>> {
    let mut r = Reader::new(raw)?;
    let mut rows = Vec::new();
    while r.more() {
        ensure!(r.tag()? == "[title]", "missing tutorial title");
        let title = TextValue::from_token(r.next()?)?;
        ensure!(r.tag()? == "[explain]", "missing tutorial explanation");
        rows.push((title, TextValue::from_token(r.next()?)?));
    }
    Ok(rows)
}
