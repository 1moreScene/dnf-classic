//! 901E19..902CE3 的宠物定义。路径相对 CRE 自身目录，空字符串保留动作和攻击下标。
use super::*;
#[derive(Default)]
pub struct CreatureSkillInfo {
    pub path: String,
    pub name: Option<TextValue>,
    pub width: [i32; 2],
    pub floating_height: i32,
    pub layer: Option<crate::town::Layer>,
    pub speed: [i32; 5],
    pub gravity: i32,
    pub direction_correct: bool,
    pub permission: i32,
    pub artifact_slots: [bool; 3],
    pub mp: [i32; 2],
    /// 依次 basic、walk、run、skill、over skill、response、special。
    pub motions: [String; 7],
    pub layers: [BTreeMap<i32, String>; 7],
    pub particle: Option<String>,
    pub revision: [i32; 2],
    pub extra_motions: Vec<String>,
    pub attacks: Vec<String>,
    pub piercing: Option<[[i32; 2]; 2]>,
    pub sounds: BTreeMap<String, String>,
    pub integers: Vec<i32>,
    pub texts: Vec<TextValue>,
    pub evolution_quest: bool,
    pub evolution_id: i32,
    pub evolution_level: Option<i32>,
    pub skill_indices: Option<[i32; 4]>,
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
        let path = format!("creature/{path}");
        Self::parse(&path, &archive.read(&path)?).map(Some)
    }

    /// 逐项校验动作、通用数值及变长段；样例中的旧编号表与当前词条分开保留。
    fn parse(path: &str, raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        let mut info = Self {
            path: path.to_owned(),
            ..Default::default()
        };
        let resource = |r: &mut Reader| -> Result<String> {
            let file = r.string()?;
            if file.is_empty() {
                Ok(file)
            } else {
                crate::passive_object::relative(path, &file)
            }
        };
        let index = |name: &str| {
            [
                "basic",
                "walk",
                "run",
                "skill",
                "over skill",
                "response",
                "special",
            ]
            .iter()
            .position(|s| *s == name)
            .with_context(|| format!("unknown CRE motion {name}"))
        };
        while r.more() {
            let tag = r.tag()?;
            let i = usize::from(tag.starts_with("[over "));
            match tag.as_str() {
                "[name]" => info.name = Some(r.text()?),
                "[width]" => info.width = r.integers()?,
                "[floating height]" => info.floating_height = r.integer()?,
                "[layer]" => info.layer = Some(crate::town::Layer::parse(&r.string()?)?),
                "[move speed]" => info.speed = r.integers()?,
                "[gravity]" => info.gravity = r.integer()?,
                "[direction correct]" => info.direction_correct = r.integer()? != 0,
                "[permission level]" => info.permission = r.integer()?,
                "[artifact slot]" => {
                    while r.peek().is_some_and(|v| v.kind != TokenKind::Tag) {
                        let color = r.string()?;
                        let k = ["red", "blue", "green"]
                            .iter()
                            .position(|s| *s == color)
                            .with_context(|| format!("unknown CRE artifact {color}"))?;
                        info.artifact_slots[k] = true;
                    }
                    expect(&mut r, "[/artifact slot]")?;
                }
                "[skill mp]" | "[over skill mp]" => info.mp[i] = r.integer()?,
                "[additional animation]" => {
                    let key = r.string()?;
                    let motion = index(key.trim_matches(['[', ']']))?;
                    let layer = r.integer()?;
                    info.layers[motion].insert(layer, resource(&mut r)?);
                }
                "[default particle]" => info.particle = Some(resource(&mut r)?),
                "[revision x]" => info.revision[0] = r.integer()?,
                "[revision y]" => info.revision[1] = r.integer()?,
                "[response sound tag]"
                | "[wing sound tag]"
                | "[walk sound tag]"
                | "[run sound tag]" => {
                    info.sounds.insert(tag, r.string()?);
                }
                "[piercing]" => {
                    info.piercing = Some([r.integers()?, r.integers()?]);
                    expect(&mut r, "[/piercing]")?;
                }
                "[skill string index]" => {
                    info.skill_indices = Some(r.integers()?);
                    expect(&mut r, "[/skill string index]")?;
                }
                "[etc motion]" | "[attack info]" | "[int data]" | "[string data]" => {
                    while r.peek().is_some_and(|v| v.kind != TokenKind::Tag) {
                        match tag.as_str() {
                            "[etc motion]" => info.extra_motions.push(resource(&mut r)?),
                            "[attack info]" => info.attacks.push(resource(&mut r)?),
                            "[int data]" => info.integers.push(r.integer()?),
                            _ => info.texts.push(r.text()?),
                        }
                    }
                    expect(&mut r, &tag.replacen('[', "[/", 1))?;
                }
                "[evolution quest]" => info.evolution_quest = r.integer()? != 0,
                "[evolution creature id]" => info.evolution_id = r.integer()?,
                "[evolution level]" => info.evolution_level = Some(r.integer()?),
                "[start level]" => info.start = r.integer()?,
                "[max level]" => info.maximum = r.integer()?,
                "[parent max level]" => info.parent_maximum = r.integer()?,
                "[learn overskill level]" => info.learn = r.integer()?,
                "[skill recovery time]" | "[over skill recovery time]" => {
                    info.recovery[i] = r.integer()?
                }
                "[skill type]" | "[over skill type]" => {
                    info.passive[i] = match r.string()?.as_str() {
                        "[active]" => false,
                        "[passive]" => true,
                        other => bail!("unknown CRE skill type {other}"),
                    }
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
                    let key = &tag[1..tag.len() - 1];
                    if let Some(base) = key
                        .strip_suffix(" under effect")
                        .or_else(|| (key == "special under motion").then_some("special"))
                    {
                        info.layers[index(base)?].insert(-1, resource(&mut r)?);
                    } else if let Some(base) = key
                        .strip_suffix(" over effect")
                        .or_else(|| (key == "special over motion").then_some("special"))
                    {
                        info.layers[index(base)?].insert(1, resource(&mut r)?);
                    } else if let Some(base) = key.strip_suffix(" motion") {
                        info.motions[index(base)?] = resource(&mut r)?;
                    } else {
                        bail!("unknown CRE tag {tag} in {path}");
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
        Ok(info)
    }
}

/// CreatureRules.ReadCreatureExperience 的首项为一级零经验，表内数值均为累计阈值。
pub struct CreatureGrowth {
    pub thresholds: Vec<u32>,
    pub maximum_fill: u8,
    pub spend_seconds: u32,
    pub charge_seconds: u32,
    pub feed_threshold: u8,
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
        let common = crate::parameter::CreatureCommonDocument::parse(
            &a.read("creature/common/creaturecommon.cre")?,
        )?;
        let value = |tag: &str| {
            common.declarations.iter().rev()
                .find(|row| row.tag == tag)
                .with_context(|| format!("missing {tag}"))?
                .values[0].integer()
        };
        let maximum_fill = u8::try_from(value("[MAX fill point]")?)?;
        let spend_seconds = u32::try_from(value("[second per fill point spend]")?)?;
        let charge_seconds = u32::try_from(value("[second per fill point charge]")?)?;
        let feed_threshold = u8::try_from(value("[fill point to eat feed]")?)?;
        ensure!(maximum_fill > 0 && feed_threshold <= maximum_fill
            && (1..=86400).contains(&spend_seconds)
            && (1..=86400).contains(&charge_seconds), "invalid creature stomach");
        Ok(Self { thresholds, maximum_fill, spend_seconds, charge_seconds, feed_threshold })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 遍历全部登记种类及样例，保留空的动作、攻击路径、技能数据和重复附层。
    #[test]
    fn creature_registry() -> Result<()> {
        let archive = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &Default::default(),
        )?;
        let ids = numbered_paths(&archive.read("creature/creature.lst")?)?;
        assert_eq!(ids.len(), 40);
        for &id in ids.keys() {
            let info = CreatureSkillInfo::load(&archive, id)?.unwrap();
            assert_eq!(info.layer, Some(crate::town::Layer::Normal));
            assert!(!info.motions[0].is_empty());
            assert!(info.start > 0 && info.maximum >= info.start);
            assert!(info.speed.iter().all(|v| *v > 0));
            if id == 1 {
                assert_eq!(info.artifact_slots, [true, true, false]);
                assert_eq!(info.mp, [0, 50]);
                assert!(info.motions[1].is_empty());
                assert_eq!(
                    info.attacks[1],
                    "passiveobject/creature/faras/attackinfo/featherwave.atk"
                );
            }
        }
        let path = "creature/creaturesample.cre";
        assert!(
            CreatureSkillInfo::parse(path, &archive.read(path)?)?
                .skill_indices
                .is_some()
        );
        Ok(())
    }
}
