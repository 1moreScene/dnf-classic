//! 89C230 的公共技能资料修正记录，562220 与装备声明共用原字段和枚举。
use crate::{equipment::JOBS, reader::Reader};
use anyhow::Result;
use serde::{Deserialize, Serialize};

/// 原 562450/562220 的参数来源编号，施放时间为独立的第五号来源。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(i32)]
pub enum SkillDataSource {
    StaticData = 0,
    LevelInfo = 1,
    CoolTime = 2,
    ConsumeMp = 3,
    ConsumeItem = 4,
    CastingTime = 5,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillModification {
    /// 原职业表未命中时保存六；保留原读取行为，包括原脚本的拼写错误。
    pub job: i32,
    pub skill: i32,
    pub index: i32,
    /// 原零为加法，其它值为百分比增加。
    pub operation: i32,
    pub amount: i32,
    pub source: SkillDataSource,
    pub mode: i32,
}

impl SkillModification {
    /// 89C230 顺序读取七项；冷却、MP 和施放时间消费但忽略脚本下标。
    pub(crate) fn read(r: &mut Reader) -> Result<Self> {
        let owner = r.string()?;
        let job = JOBS.iter().position(|&name| name == owner).map_or(crate::job::COMMON, |n| n as i32);
        let skill = r.integer()?;
        let mode = match r.string()?.as_str() {
            "[pvp]" => 4,
            "[dungeon]" => 3,
            "[dead tower]" => 10,
            "[war room]" => 6,
            "[assault]" => 9,
            "[pvp type]" => 13,
            "[all]" => 14,
            _ => 12,
        };
        let source = match r.string()?.as_str() {
            "[static]" => SkillDataSource::StaticData,
            "[level]" => SkillDataSource::LevelInfo,
            "[cooltime]" => SkillDataSource::CoolTime,
            "[mp]" => SkillDataSource::ConsumeMp,
            "[skill consume item]" => SkillDataSource::ConsumeItem,
            "[casting time]" => SkillDataSource::CastingTime,
            value => anyhow::bail!("unknown skill data source {value}"),
        };
        let index = r.integer()?;
        let index = if matches!(
            source,
            SkillDataSource::StaticData | SkillDataSource::LevelInfo | SkillDataSource::ConsumeItem
        ) {
            index
        } else {
            0
        };
        let operation = i32::from(r.string()? != "+");
        let amount = r.integer()?;
        Ok(Self {
            job,
            skill,
            index,
            operation,
            amount,
            source,
            mode,
        })
    }
}
