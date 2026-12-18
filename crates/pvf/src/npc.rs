//! 8FA711、8FA924 的 NPC 声明与 itemshop.lst。脚本编号、地图实例和商店编号相互独立。
pub mod favor;
pub mod vending;
use crate::{
    Archive,
    appearance::numbered_paths,
    character::TextValue,
    equipment::{ItemField, ItemFields},
    passive_object::relative,
    script::{TokenKind, integer_value},
};
use anyhow::{Context, Result, bail, ensure};

#[derive(Debug, Clone)]
pub struct Speech {
    pub conditions: [i32; 3],
    pub subject: TextValue,
    pub message: TextValue,
    pub references: Vec<i32>,
}

#[derive(Debug, Clone)]
pub struct Dialog {
    pub conditions: [i32; 6],
    pub text: TextValue,
    pub quests: Vec<i32>,
}

#[derive(Debug, Clone, Default)]
pub struct Npc {
    pub path: String,
    pub animation: String,
    pub name: Option<TextValue>,
    pub field_name: Option<TextValue>,
    pub look_around: bool,
    pub faces: [Option<(String, i32)>; 3],
    pub field_wav: String,
    pub popup_wav: [String; 2],
    pub roles: Vec<(String, i32)>,
    pub skills: Vec<(String, Vec<i32>)>,
    pub speeches: Vec<Speech>,
    pub dialogs: Vec<Dialog>,
    pub favor_dialogs: Vec<([i32; 3], TextValue)>,
    pub favor_exceptions: Vec<(i32, TextValue)>,
    pub first_favor: Option<TextValue>,
    pub quest_speech: Option<TextValue>,
    pub balloon: Option<(TextValue, i32)>,
    pub strings: Vec<TextValue>,
    pub integers: Vec<i32>,
    /// 保留好感度、对话和活动声明的完整有序作用域，不将同名段覆盖为最后一条。
    pub fields: ItemFields,
}

#[derive(Clone, Debug)]
pub struct ItemShop {
    pub npc: i32,
    pub kind: String,
    pub items: Vec<i32>,
    pub message: TextValue,
    pub only_buy: bool,
}

/// 按词法类型区分本地文本与引用，避免把带方括号的角色名再次识别为标签。
fn text(f: &ItemField, i: usize) -> Result<TextValue> {
    let value = f.values.get(i).context("missing NPC text")?;
    if f.value_kinds[i] == TokenKind::Quoted {
        Ok(TextValue::Literal {
            text: value.clone(),
        })
    } else {
        TextValue::reference(value)
    }
}

/// 整数数组使用 PVF 公共数值转换。
fn numbers(values: &[String]) -> Result<Vec<i32>> {
    values.iter().map(|v| integer_value(v)).collect()
}

/// 按原文件分段校验嵌套列表。好感度奖励的首项为变化方向，随后每三项一组。
fn check_sections(fields: &ItemFields) -> Result<()> {
    for f in &fields.0 {
        let n = f.values.len();
        let size = match f.tag.as_str() {
            "[favorable relationship]" | "[gift item]" | "[reward item]" | "[item info]" => 0,
            "[mood]" => {
                ensure!(n <= 1, "invalid mood");
                n
            }
            "[change]" => 6,
            "[key item]" => 2,
            "[favor]" => {
                ensure!(n >= 1 && (n - 1) % 3 == 0, "invalid reward list");
                numbers(&f.values[1..])?;
                n
            }
            "[prefer item]"
            | "[prefer item group]"
            | "[unprefer item]"
            | "[unprefer item group]" => {
                let stride = if f.tag.starts_with("[unprefer") { 3 } else { 4 };
                ensure!(n % stride == 0, "invalid gift list");
                n
            }
            "[favor rate per mood]"
            | "[dialog day not continuously]"
            | "[default favor]"
            | "[max gift per day]"
            | "[favor level]" => {
                numbers(&f.values)?;
                let expected = match f.tag.as_str() {
                    "[favor rate per mood]" => 3,
                    "[dialog day not continuously]" => 2,
                    _ => 1,
                };
                ensure!(n == expected, "invalid {}", f.tag);
                continue;
            }
            _ => bail!("unknown nested NPC tag {}", f.tag),
        };
        ensure!(f.closed && size == n, "invalid NPC section {}", f.tag);
        check_sections(&f.children)?;
    }
    Ok(())
}

impl Npc {
    /// 通过 npc.lst 装载；未登记的编号不以文件名猜测。
    pub fn load(archive: &Archive, index: u32) -> Result<Self> {
        let paths = numbered_paths(&archive.read("npc/npc.lst")?)?;
        let path = format!("npc/{}", paths.get(&index).context("unknown NPC")?);
        Self::parse(&path, &archive.read(&path)?).with_context(|| path)
    }
    /// 读取实际 NPC 声明。样例中 [look around] 缺省开启，空音效和空技能表有效。
    pub fn parse(path: &str, raw: &[u8]) -> Result<Self> {
        let fields = ItemFields::parse(raw)?;
        let mut npc = Self {
            path: path.into(),
            look_around: true,
            ..Default::default()
        };
        for f in &fields.0 {
            let v = &f.values;
            let value = |i: usize| {
                v.get(i)
                    .with_context(|| format!("missing {} argument", f.tag))
            };
            let number = |i: usize| integer_value(value(i)?);
            match f.tag.as_str() {
                "[field animation]" => npc.animation = relative(path, value(0)?)?,
                "[name]" => npc.name = f.text.clone(),
                "[field name]" => npc.field_name = Some(text(f, 0)?),
                "[look around]" => npc.look_around = number(0)? != 0,
                "[field wav]" => npc.field_wav = value(0)?.clone(),
                "[popup wav]" => npc.popup_wav = [value(0)?.clone(), value(1)?.clone()],
                "[small face]" | "[big face]" | "[popup face]" => {
                    let i = match f.tag.as_str() {
                        "[small face]" => 0,
                        "[big face]" => 1,
                        _ => 2,
                    };
                    npc.faces[i] = Some((value(0)?.clone(), number(1)?));
                }
                "[role]" => {
                    ensure!(f.closed && v.len() % 2 == 0, "invalid NPC roles");
                    for pair in v.chunks_exact(2) {
                        npc.roles.push((pair[0].clone(), integer_value(&pair[1])?));
                    }
                }
                "[skill]" => npc.skills.push((value(0)?.clone(), numbers(&v[1..])?)),
                "[dialog]" => {
                    ensure!(f.closed && v.len() >= 7, "incomplete NPC dialog");
                    npc.dialogs.push(Dialog {
                        conditions: numbers(&v[..6])?.try_into().unwrap(),
                        text: text(f, 6)?,
                        quests: numbers(&v[7..])?,
                    });
                }
                "[quest speech]" => npc.quest_speech = Some(text(f, 0)?),
                "[balloon message]" => npc.balloon = Some((text(f, 0)?, number(1)?)),
                "[int data]" => npc.integers = numbers(v)?,
                "[string data]" => {
                    npc.strings = (0..v.len()).map(|i| text(f, i)).collect::<Result<_>>()?
                }
                "[speech]" => {
                    ensure!(f.closed && v.len() >= 5, "incomplete speech");
                    npc.speeches.push(Speech {
                        conditions: numbers(&v[..3])?.try_into().unwrap(),
                        subject: text(f, 3)?,
                        message: text(f, 4)?,
                        references: numbers(&v[5..])?,
                    });
                }
                "[chaos team]" => {
                    value(0)?;
                }
                "[favor_dialog]" | "[1st favor dialog]" | "[favor_dialog_exception]" => {
                    let i = match f.tag.as_str() {
                        "[favor_dialog]" => 3,
                        "[1st favor dialog]" => 0,
                        _ => 1,
                    };
                    ensure!(f.closed && v.len() == i + 1, "invalid favor dialog");
                    let line = text(f, i)?;
                    match i {
                        3 => npc
                            .favor_dialogs
                            .push(([number(0)?, number(1)?, number(2)?], line)),
                        1 => npc.favor_exceptions.push((number(0)?, line)),
                        _ => npc.first_favor = Some(line),
                    }
                }
                "[favorable relationship]" => check_sections(&f.children)?,
                _ => bail!("unknown NPC tag {}", f.tag),
            }
        }
        ensure!(!npc.animation.is_empty(), "missing field animation");
        npc.fields = fields;
        Ok(npc)
    }
    /// 角色值由登记表决定，不能用 NPC 编号代替商店编号。
    pub fn role(&self, role: &str) -> Option<i32> {
        self.roles
            .iter()
            .find(|(name, _)| name == role)
            .map(|r| r.1)
    }
}

impl ItemShop {
    /// [sell item] 中的 -1 保留为空格，分页和命中必须使用原列表下标。
    pub fn load(archive: &Archive, index: u32) -> Result<Self> {
        let paths = numbered_paths(&archive.read("itemshop/itemshop.lst")?)?;
        let path = format!(
            "itemshop/{}",
            paths.get(&index).context("unknown item shop")?
        );
        Self::parse(&archive.read(&path)?).with_context(|| path)
    }
    /// 读取 SHP 的 NPC、商店类型、商品、出售限制与本地化话语。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let fields = ItemFields::parse(raw)?;
        let items = fields.field("[sell item]").context("missing shop list")?;
        ensure!(
            items.closed && !fields.value("[type]").is_empty(),
            "invalid item shop"
        );
        Ok(Self {
            npc: fields.number("[npc]").context("missing shop NPC")?,
            kind: fields.value("[type]").to_owned(),
            items: numbers(&items.values)?,
            message: text(
                fields.field("[message]").context("missing shop message")?,
                0,
            )?,
            only_buy: fields.number("[only buy]").unwrap_or_default() != 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 覆盖全部实装 NPC 与商店，包含未登记的活动文件；sample 目录是带占位符的语法说明。
    #[test]
    fn npc_scripts() -> Result<()> {
        let archive = Archive::from_bytes(
            std::fs::read("../../dnf-client/Script.pvf")?,
            &Default::default(),
        )?;
        for e in archive.entries() {
            let p = e.path.to_ascii_lowercase().replace('\\', "/");
            if p.starts_with("npc/") && p.ends_with(".npc") {
                Npc::parse(&p, &archive.read_entry(e)?).with_context(|| p)?;
            } else if p.starts_with("itemshop/") && p.ends_with(".shp") {
                ItemShop::parse(&archive.read_entry(e)?).with_context(|| p)?;
            }
        }
        let registry = numbered_paths(&archive.read("npc/npc.lst")?)?;
        let mut missing = vec![];
        let mut registered = 0;
        for (&id, name) in &registry {
            if archive.read(&format!("npc/{name}")).is_err() {
                missing.push(id);
                continue;
            }
            let npc = Npc::load(&archive, id)?;
            archive.read(&npc.animation)?;
            registered += 1;
            for (role, key) in npc.roles {
                if matches!(
                    role.as_str(),
                    "[item shop]" | "[itemshop]" | "[product item]"
                ) {
                    ItemShop::load(&archive, key.try_into()?)?;
                }
            }
        }
        assert_eq!(registered, 64);
        assert_eq!(missing, [16]);
        let npc = Npc::load(&archive, 1000)?;
        let shop = ItemShop::load(&archive, npc.role("[item shop]").unwrap().try_into()?)?;
        assert_eq!(shop.npc, 1000);
        assert_eq!(shop.kind, "[weapon shop]");
        assert_eq!(shop.items, [1016]);
        Ok(())
    }
}
