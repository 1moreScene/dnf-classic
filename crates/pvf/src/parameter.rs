//! EtcParameter.etc 的有序声明及已核对的公共公式参数；其它声明保留完整数据，交由各自消费者读取。
use crate::{character::TextValue, reader::Reader, script::TokenKind};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;

/// 原 44BCB0 显式比较的标签，原拼写与大小写保留。
pub const ETC_PARAMETER_TAGS: &[&str] = &[
    "[nation code]",
    "[script version]",
    "[durability decrease rate]",
    "[skill durability decrease rate]",
    "[test channel server info]",
    "[first channel server info]",
    "[real channel server info]",
    "[196 channel server info]",
    "[devzone channel server info]",
    "[equipment weight constant]",
    "[damage fomula constant]",
    "[summoned monster status up rate]",
    "[gunner dash attack speed revision]",
    "[divine armor defense constant]",
    "[hit recovery max]",
    "[hit delay time max]",
    "[hit delay time min]",
    "[stand up invincible time]",
    "[PVP equalization]",
    "[PVP equalization for tournament]",
    "[assault equalization]",
    "[PVP slave hp equalization]",
    "[PVP slave hp equalization for tournament]",
    "[PVP skill damage equalization rate]",
    "[PVP high skill initial cool time rate]",
    "[active status user to user damage rate]",
    "[tutorial message]",
    "[prohibited name]",
    "[pvp serial lose prevetion]",
    "[upgrade effect]",
    "[season2 upgrade effect]",
    "[light server monster move speed]",
    "[light server monster attack speed]",
    "[light server monster hitrecovery]",
    "[light server monster hpmax]",
    "[light server monster physical attack]",
    "[light server monster physical defence]",
    "[light server monster magical attack]",
    "[light server monster magical defence]",
    "[radio time]",
    "[second radio time]",
    "[radio day]",
    "[image download url]",
    "[grow video download url]",
    "[assault extra revision]",
    "[first loading MAX]",
    "[tournament mp rate]",
    "[pvp defense bonus]",
    "[pvp stuck bonus by damage motion time]",
    "[pvp hit recovery bonus by damage motion time]",
    "[boss monster hpregen rate]",
    "[stat random variation]",
    "[pvp avatar cooltime]",
    "[pvp title cooltime]",
];

#[derive(Debug, Serialize)]
pub enum ParameterValue {
    /// 原数值拼写保留，整数/浮点由实际消费者选择读取方式。
    Number(String),
    Text(TextValue),
}
impl ParameterValue {
    /// 使用原整数读取转换，不把浮点词元的十进制文本直接截断。
    pub fn integer(&self) -> Result<i32> {
        let Self::Number(value) = self else {
            bail!("expected parameter integer")
        };
        crate::script::integer_value(value)
    }
    /// 按原 float 读取器接受整数和十六进制数值，排除非有限结果。
    pub fn float(&self) -> Result<f32> {
        let Self::Number(value) = self else {
            bail!("expected parameter float")
        };
        let result = if value.starts_with("0x") || value.starts_with("0X") {
            crate::script::integer_value(value)? as f32
        } else {
            value.parse()?
        };
        ensure!(result.is_finite(), "non-finite parameter");
        Ok(result)
    }
}
#[derive(Debug, Serialize)]
pub struct ParameterDeclaration {
    pub tag: String,
    pub values: Vec<ParameterValue>,
}
impl ParameterDeclaration {
    /// 读取固定宽度浮点声明，缺项和多项都明确诊断。
    pub fn floats<const N: usize>(&self) -> Result<[f32; N]> {
        ensure!(self.values.len() == N, "{} requires {N} values", self.tag);
        let mut output = [0.0; N];
        for (target, value) in output.iter_mut().zip(&self.values) {
            *target = value.float()?;
        }
        Ok(output)
    }
}
#[derive(Debug, Serialize)]
pub struct EtcParameterDocument {
    pub declarations: Vec<ParameterDeclaration>,
}

/// 44C490…44C575 每行读十三个单精度数，B1AF30 按等级减一寻址。
#[derive(Debug)]
pub struct PvpEqualization {
    rows: Vec<[f32; 13]>,
    pub skill_damage_rate: f32,
    pub reference_level: i32,
    /// 441A70 不含场景 3。地下城只共享列换算，562760 不执行决斗场的成长重算。
    pub dungeon_revision: bool,
}

impl PvpEqualization {
    /// 5879C0、44A0D0 取 character 分表。场景 3 未登记决斗场基准行和技能伤害倍率。
    pub fn for_revision(table: &crate::town::dungeon::RevisionTable) -> Result<Self> {
        ensure!(!table.character.is_empty(), "missing character revision rows");
        Ok(Self {
            rows: table.character.clone(),
            skill_damage_rate: 1.,
            reference_level: -1,
            dungeon_revision: true,
        })
    }

    /// B27FE0 按战场档位取等级行。56294E…56296E 的模式 6 使用 44C813 装入的技能伤害倍率。
    pub fn for_war_room(
        archive: &crate::Archive,
        level: &crate::town::dungeon::WarRoomLevel,
    ) -> Result<Self> {
        let etc = EtcParameterDocument::parse(&archive.read("etc/etcparameter.etc")?)?;
        let [skill_damage_rate] = etc.declarations.iter().rev()
            .find(|p|p.tag == "[PVP skill damage equalization rate]")
            .context("missing skill damage equalization rate")?.floats()?;
        ensure!(level.rows.len() == 99 && (1..=99).contains(&level.basis),
            "invalid war room equalization");
        Ok(Self {
            rows: level.rows.clone(),
            reference_level: level.basis.into(),
            skill_damage_rate,
            dungeon_revision: false,
        })
    }

    /// B1AF30 的未登记对象取单位倍率，已登记等级限制在表内。
    pub fn row(&self, level: i32) -> [f32; 13] {
        if level == -1 {
            return [1.; 13];
        }
        self.rows[level.clamp(1, self.rows.len() as i32) as usize - 1]
    }
}

/// 44CAD2、44CC55 读入的八个整数，颜色按低字节起依次为 RGBA。
#[derive(Debug)]
pub struct UpgradeAura {
    pub rgba: [u8; 4],
    pub offset: i32,
    pub front: bool,
    pub high: i32,
    pub low: i32,
}

/// 45E580 按等级选行。增幅行还有四个整数字段，当前光晕绘制不使用它们。
#[derive(Debug)]
pub struct UpgradeEffect {
    pub half_period: u32,
    pub auras: Vec<UpgradeAura>,
    pub season2_parameters: Option<[i32; 4]>,
}

#[derive(Debug)]
pub struct UpgradeEffects {
    pub normal: Vec<UpgradeEffect>,
    pub season2: Vec<UpgradeEffect>,
    pub season2_order: Vec<i32>,
}

impl UpgradeEffects {
    /// 45E593、45E609、45E787，零级关闭，越表复用末行，第二张表只在次序值为 1 时提交光晕。
    pub fn get(&self, level: u8, amplified: bool) -> Option<&UpgradeEffect> {
        let index = usize::from(level.checked_sub(1)?);
        let rows = if amplified {
            if !self.season2_order.contains(&1) {
                return None;
            }
            &self.season2
        } else {
            &self.normal
        };
        rows.get(index).or_else(|| rows.last())
    }
}

/// 44CA5C、44CBA3，行首的文本由 89A4B0 读取，数值项缺失不能吞掉下一声明。
fn upgrade_rows(field: &ParameterDeclaration, season2: bool) -> Result<(Vec<i32>, Vec<UpgradeEffect>)> {
    let mut values = field.values.iter();
    /// 公共整数读取，保留原脚本整数转换规则。
    fn number(values: &mut std::slice::Iter<'_, ParameterValue>) -> Result<i32> {
        values.next().context("missing upgrade effect number")?.integer()
    }
    let mut order = Vec::new();
    if season2 {
        for _ in 0..number(&mut values)? {
            order.push(number(&mut values)?);
        }
    }
    let mut rows = Vec::new();
    let count = number(&mut values)?;
    for _ in 0..count {
        // 本版 season2 声明 21 行，只有 20 行。44CC2E → 44CD42 在读不到下一行文本时结束。
        let Some(label) = values.next() else { break };
        let ParameterValue::Text(label) = label else { bail!("missing upgrade effect label") };
        ensure!(label.literal()? == "[aura]", "unknown upgrade effect");
        let layers = number(&mut values)?;
        let half_period = u32::try_from(number(&mut values)?)?;
        let mut auras = Vec::new();
        for _ in 0..layers {
            let mut rgba = [0; 4];
            for component in &mut rgba {
                *component = number(&mut values)? as u8;
            }
            auras.push(UpgradeAura {
                rgba,
                offset: number(&mut values)?,
                front: number(&mut values)? != 0,
                high: number(&mut values)?,
                low: number(&mut values)?,
            });
        }
        let season2_parameters = if season2 {
            let mut fields = [0; 4];
            for value in &mut fields {
                *value = number(&mut values)?;
            }
            Some(fields)
        } else {
            None
        };
        rows.push(UpgradeEffect { half_period, auras, season2_parameters });
    }
    ensure!(values.len() == 0, "extra upgrade effect fields");
    Ok((order, rows))
}

impl EtcParameterDocument {
    /// 44C919..44C99F 先清空再逐个登记名称。A22BA1 按完整字符串比对，4 号表对应 etc.txt。
    pub fn prohibited_names(
        &self,
        table: &std::collections::BTreeMap<String, String>,
    ) -> Result<std::collections::BTreeSet<String>> {
        let Some(row) = self.declarations.iter().rev().find(|d| d.tag == "[prohibited name]") else {
            return Ok(Default::default());
        };
        row.values.iter().map(|value| match value {
            ParameterValue::Text(TextValue::Literal { text }) => Ok(text.clone()),
            ParameterValue::Text(TextValue::Reference { table: 4, key }) => table
                .get(key)
                .cloned()
                .with_context(|| format!("missing [prohibited name] text {key}")),
            _ => bail!("invalid [prohibited name] entry"),
        }).collect()
    }

    /// 108DFA8 与 108DFB8 分别保存普通强化和带异次元选项的光晕。
    pub fn upgrade_effects(&self) -> Result<UpgradeEffects> {
        let field = |tag: &str| {
            self.declarations.iter().rev().find(|d| d.tag == tag)
                .with_context(|| format!("missing {tag}"))
        };
        let (_, normal) = upgrade_rows(field("[upgrade effect]")?, false)?;
        let (season2_order, season2) = upgrade_rows(field("[season2 upgrade effect]")?, true)?;
        Ok(UpgradeEffects { normal, season2, season2_order })
    }

    /// B19D60 的普通频道表和 44C813 的技能系数。第一列等于一的行登记到 B19E00。
    pub fn pvp_equalization(&self) -> Result<PvpEqualization> {
        let field = |name: &str| {
            self.declarations
                .iter()
                .rev()
                .find(|v| v.tag == name)
                .with_context(|| format!("missing {name}"))
        };
        let values = &field("[PVP equalization]")?.values;
        let (blocks, remainder) = values.as_chunks::<13>();
        ensure!(
            !blocks.is_empty() && remainder.is_empty(),
            "invalid [PVP equalization] rows"
        );
        let mut rows = Vec::with_capacity(blocks.len());
        for block in blocks {
            let mut row = [0.; 13];
            for (out, input) in row.iter_mut().zip(block) {
                *out = input.float()?;
            }
            rows.push(row);
        }
        let reference_level = rows
            .iter()
            .rposition(|row| row[0] == 1.)
            .context("missing PVP reference level")?
            + 1;
        let [skill_damage_rate] = field("[PVP skill damage equalization rate]")?.floats()?;
        Ok(PvpEqualization {
            rows,
            reference_level: reference_level.try_into()?,
            skill_damage_rate,
            dungeon_revision: false,
        })
    }

    /// 读取全部声明、原结束标签、语言表引用和升级效果反引号文本；不静默丢弃未知标签。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(raw)?;
        let mut declarations = Vec::new();
        while reader.more() {
            let tag = reader.exact_tag()?;
            let opening = tag.replacen("[/", "[", 1);
            ensure!(
                ETC_PARAMETER_TAGS.contains(&opening.as_str())
                    || tag == "[/pvp hit recovery by damage motion time]",
                "unsupported EtcParameter tag {tag}"
            );
            let mut values = Vec::new();
            while reader
                .peek()
                .is_some_and(|token| token.kind != TokenKind::Tag)
            {
                let text = reader.peek().is_some_and(|token| {
                    token.kind == TokenKind::Quoted || token.value.starts_with('<')
                });
                values.push(if text {
                    ParameterValue::Text(reader.text()?)
                } else {
                    let value = reader.take(TokenKind::Atom)?.to_owned();
                    let value = ParameterValue::Number(value);
                    value.float()?;
                    value
                });
            }
            ensure!(
                !tag.starts_with("[/") || values.is_empty(),
                "parameter terminator has values: {tag}"
            );
            let declaration = ParameterDeclaration { tag, values };
            // 只有已核对消费者的固定字段在此验证；未接入消费者的数据仍完整保留。
            if declaration.tag == "[damage fomula constant]" {
                declaration.floats::<19>()?;
            }
            declarations.push(declaration);
        }
        Ok(Self { declarations })
    }
    /// 44C232 将四个百分比分别装到原 10A2B08…10A2B20。
    pub fn summoned_monster_status_up_rate(&self) -> Result<[f32; 4]> {
        self.declarations
            .iter()
            .rev()
            .find(|d| d.tag == "[summoned monster status up rate]")
            .context("missing [summoned monster status up rate]")?
            .floats()
    }

    /// 原重复标量声明按读取顺序覆盖，返回最后一条完整公式声明。
    pub fn damage_formula_constants(&self) -> Result<[f32; 19]> {
        self.declarations
            .iter()
            .rev()
            .find(|value| value.tag == "[damage fomula constant]")
            .context("missing [damage fomula constant]")?
            .floats()
    }
    /// 保留原所有 PvP 防御声明顺序，由公共规则安装器按原槽位覆盖。
    pub fn pvp_defense_bonuses(&self) -> impl Iterator<Item = &ParameterDeclaration> {
        self.declarations
            .iter()
            .filter(|value| value.tag == "[pvp defense bonus]")
    }
}

#[derive(Debug, Serialize)]
pub struct CreatureCommonDocument {
    pub declarations: Vec<ParameterDeclaration>,
}
impl CreatureCommonDocument {
    /// 原 902DD0 的完整公共 CRE 标签；整数表以原标签边界终止，damage 的值另供公共伤害使用。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(raw)?;
        let mut declarations = Vec::new();
        while reader.more() {
            let tag = reader.exact_tag()?;
            let scalar = matches!(
                tag.as_str(),
                "[attack constant]"
                    | "[response delay]"
                    | "[second per fill point spend]"
                    | "[second per fill point charge]"
                    | "[MAX fill point]"
                    | "[fill point to eat feed]"
                    | "[evolution fade in delay]"
                    | "[evolution fade out delay]"
                    | "[evolution delay]"
                    | "[dying delay]"
            );
            let vector = matches!(tag.as_str(), "[damage]" | "[mana]");
            let pair = matches!(
                tag.as_str(),
                "[ambient in room list]" | "[ambient in main game]" | "[ambient in pvp]"
            );
            let end = matches!(tag.as_str(), "[/damage]" | "[/mana]");
            ensure!(
                scalar || vector || pair || end,
                "unsupported creature common tag {tag}"
            );
            let mut values = Vec::new();
            while reader
                .peek()
                .is_some_and(|token| token.kind != TokenKind::Tag)
            {
                let value = ParameterValue::Number(reader.take(TokenKind::Atom)?.to_owned());
                if tag == "[attack constant]" {
                    value.float()?;
                } else {
                    value.integer()?;
                }
                values.push(value);
            }
            ensure!(!scalar || values.len() == 1, "{tag} requires one value");
            ensure!(!pair || values.len() == 2, "{tag} requires two values");
            ensure!(!end || values.is_empty(), "{tag} terminator has values");
            declarations.push(ParameterDeclaration { tag, values });
        }
        Ok(Self { declarations })
    }
    /// 原 damage 声明清空后追加新表，七项长度门控保留在实际数值消费者。
    pub fn damage_constants(&self) -> Result<Vec<i32>> {
        self.declarations
            .iter()
            .rev()
            .find(|value| value.tag == "[damage]")
            .map(|value| value.values.iter().map(ParameterValue::integer).collect())
            .unwrap_or_else(|| Ok(Vec::new()))
    }
}

/// 44A0D0 → B08BD0。无对象的技能列使用第一张表，列 0、2 带对象时才区分队伍和类型。
#[derive(Debug)]
pub struct TowerEqualization {
    /// B081A0 读取该层所属 DGN 的晶块替换开关。
    pub tower_cube: bool,
    /// 44A5E6 读取有直接主人的怪物所用的第二次生命倍率。
    pub slave_hp_rate: f32,
    pub consumables_only:bool,
    pub skills: std::sync::Arc<PvpEqualization>,
    apcs: Vec<[f32; 13]>,
    monsters: Vec<[f32; 13]>,
}

impl TowerEqualization {
    /// 44A61A 读取技能伤害率。44AACA 只跳过 ETC 内的三张旧表，实际行由 DGN +2CC 提供。
    pub fn load(
        archive: &crate::Archive,
        script: &crate::town::dungeon::DungeonScript,
    ) -> Result<Self> {
        use crate::town::dungeon::Parameter;
        let etc =
            crate::monster::MonsterDocument::parse(&archive.read("etc/deathtowerclient.etc")?)?;
        let slave_hp_rate = etc.field("[dead tower slave hp equalization]")?
            .values.first().context("missing tower slave hp rate")?.parse::<f32>()?;
        ensure!(slave_hp_rate.is_finite(), "invalid tower slave hp rate");
        let rate = etc.field("[dead tower skill damage equalization rate]")?;
        let skill_damage_rate = rate
            .values
            .first()
            .context("missing tower skill damage rate")?
            .parse::<f32>()?;
        let table = |name: &str| -> Result<Vec<[f32; 13]>> {
            let rows = script
                .parameters
                .iter()
                .find_map(|(tag, p)| match p {
                    Parameter::Equalization(rows) if name == tag => Some(rows),
                    _ => None,
                })
                .with_context(|| format!("missing {name}"))?;
            ensure!(
                !rows.is_empty()
                    && rows
                        .iter()
                        .all(|row| row.iter().all(|n| n.is_finite()) && row[0] > 0.),
                "invalid {name}"
            );
            Ok(rows.clone())
        };
        let rows = table("[tower equalization]")?;
        let reference_level = (rows
            .iter()
            .rposition(|row| row[0] == 1.)
            .context("missing tower reference")?
            + 1)
        .try_into()?;
        Ok(Self {
            slave_hp_rate,
            consumables_only:script.tower_consumables_only().context("missing tower rules")?,
            tower_cube: script.parameters.iter().any(|(name, value)| {
                name == "[tower fp cubepiece]" && matches!(value, Parameter::Float(n) if *n == 1.)
            }),
            skills: std::sync::Arc::new(PvpEqualization {
                rows,
                skill_damage_rate,
                reference_level,
                dungeon_revision: false,
            }),
            apcs: table("[tower apc equalization]")?,
            monsters: table("[tower monster equalization]")?,
        })
    }

    /// B078D0 先取根对象，队伍 0…11 及无根对象均使用玩家表。B08C6E 限制实际行号。
    pub fn rate(&self, level: i32, column: usize, team: u16, object_kind: u16) -> f32 {
        if level == -1 {
            return 1.;
        }
        let rows = if matches!(column, 0 | 2) && team > 11 {
            match object_kind {
                0x111 => &self.apcs,
                0x211 => &self.monsters,
                _ => &self.skills.rows,
            }
        } else {
            &self.skills.rows
        };
        rows[level.clamp(1, rows.len() as i32) as usize - 1][column]
    }
}
