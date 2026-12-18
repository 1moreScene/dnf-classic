//! 902065、9029B3 的宠物说明字段，独立于宠物 AI 和动作资源。
use super::*;
#[derive(Default)]
pub struct CreatureSkillInfo {
    pub start: i32,
    pub maximum: i32,
    pub parent_maximum: i32,
    pub learn: i32,
    pub passive: [bool; 2],
    pub recovery: [i32; 2],
    pub strings: Vec<TextValue>,
    pub levels: [Vec<[i32; 2]>; 2],
}

impl CreatureSkillInfo {
    /// 通过 CRE 编号表查找种类。两个技能分别保存文字对与等级参数对。
    pub fn load(archive: &Archive, species: u32) -> Result<Option<Self>> {
        let paths = numbered_paths(&archive.read("creature/creature.lst")?)?;
        let Some(path) = paths.get(&species) else {
            return Ok(None);
        };
        let mut r = Reader::new(&archive.read(&format!("creature/{path}"))?)?;
        let mut info = Self::default();
        while r.more() {
            let tag = r.tag()?;
            let i = usize::from(tag.starts_with("[over "));
            match tag.as_str() {
                "[start level]" => info.start = r.integer()?,
                "[max level]" => info.maximum = r.integer()?,
                "[parent max level]" => info.parent_maximum = r.integer()?,
                "[learn overskill level]" => info.learn = r.integer()?,
                "[skill recovery time]" | "[over skill recovery time]" => {
                    info.recovery[i] = r.integer()?
                }
                "[skill type]" | "[over skill type]" => {
                    info.passive[i] = r.string()? == "[passive]"
                }
                "[skill string]" => {
                    info.strings = list(&mut r, Reader::text)?;
                    expect(&mut r, "[/skill string]")?;
                }
                "[skill level values]" | "[over skill level values]" => {
                    while r.peek().is_some_and(|v| v.kind != TokenKind::Tag) {
                        info.levels[i].push(r.integers()?);
                    }
                    expect(&mut r, &tag.replacen('[', "[/", 1))?;
                }
                _ => {
                    while r.peek().is_some_and(|v| v.kind != TokenKind::Tag) {
                        r.at += 1;
                    }
                }
            }
        }
        ensure!(
            matches!(info.strings.len(), 0 | 2 | 4),
            "invalid CRE skill strings {path}"
        );
        ensure!(
            info.maximum > 0 && info.parent_maximum >= 0,
            "invalid CRE level limits {path}"
        );
        Ok(Some(info))
    }
}

/// CreatureRules.ReadCreatureExperience 的首项为一级零经验，表内数值均为累计阈值。
pub struct CreatureGrowth {
    pub thresholds: Vec<u32>,
    pub maximum_fill: u8,
}
impl CreatureGrowth {
    /// 共用 CRE 的饱食度上限与按等级递增的经验表。
    pub fn load(a: &Archive) -> Result<Self> {
        let mut r = Reader::new(&a.read("creature/exptable.tbl")?)?;
        let mut thresholds = vec![0];
        while r.more() {
            let next = u32::try_from(r.integer()?)?;
            ensure!(
                next > thresholds[thresholds.len() - 1],
                "invalid creature exp"
            );
            thresholds.push(next);
        }
        let mut r = Reader::new(&a.read("creature/common/creaturecommon.cre")?)?;
        while r.more() {
            if r.tag()? == "[max fill point]" {
                let maximum_fill = u8::try_from(r.integer()?)?;
                ensure!(maximum_fill > 0, "invalid creature stomach");
                return Ok(Self {
                    thresholds,
                    maximum_fill,
                });
            }
            while r.peek().is_some_and(|t| t.kind != TokenKind::Tag) {
                r.at += 1;
            }
        }
        anyhow::bail!("missing creature stomach")
    }
}
