//! 教程提示与对话框图像索引。字段来自固定版本的 tutorialinfo.etc 和 dialogwindowimageindex.etc。
use super::Reader;
use crate::character::TextValue;
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeMap;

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
        let (number, text) = line
            .trim_start()
            .strip_prefix("<npc::")
            .and_then(|s| s.split_once('>'))
            .context("expected NPC dialog speaker")?;
        let id = number.parse::<i32>()?;
        let images = self.npc.as_ref().context("missing NPC image table")?;
        let [_, frame] = *images
            .pairs
            .iter()
            .find(|pair| pair[0] == id)
            .context("missing NPC face")?;
        ensure!(frame >= 0, "unsupported NPC face mode");
        Ok((&images.path, frame, text))
    }
}
