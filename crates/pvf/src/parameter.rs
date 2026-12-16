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
impl EtcParameterDocument {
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
