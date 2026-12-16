//! 原 44DFAE → 8B2Dxx 读取的 Etc/ActiveStatusTable_ex.etc。下标顺序以 FECD90 为准。
use crate::{Archive, reader::Reader};
use anyhow::{Context, Result, bail, ensure};

pub const NAMES: [&str; 19] = [
    "[slow]",
    "[freeze]",
    "[poison]",
    "[stun]",
    "[curse]",
    "[blind]",
    "[lightning]",
    "[stone]",
    "[sleep]",
    "[burn]",
    "[weapon break]",
    "[bleeding]",
    "[haste]",
    "[bless]",
    "[element]",
    "[confuse]",
    "[hold]",
    "[armor break]",
    "[none]",
];

#[derive(Clone, Debug)]
pub struct ActiveStatusTable {
    pub max_level: i32,
    pub duration: [i32; 18],
    pub power_1: [[f32; 2]; 18],
    pub power_2: [[f32; 2]; 18],
    pub etc_parameters: [[[f32; 2]; 4]; 18],
    pub level_rate: f32,
    pub level_absolute_rate: f32,
    pub lightning_time_per_number: i32,
    pub user_damage_rate: f32,
    pub dead_tower_user_damage_rate: f32,
}

/// 每个区间有首级和最高级两个独立浮点数。
fn ranges<const N: usize>(reader: &mut Reader) -> Result<[[f32; 2]; N]> {
    let mut values = [[0.; 2]; N];
    for row in &mut values {
        *row = [reader.float()?, reader.float()?];
    }
    Ok(values)
}

impl ActiveStatusTable {
    /// 原 44DFAE 指定扩展表，不用旧表填缺项。
    pub fn load(pvf: &Archive) -> Result<Self> {
        Self::parse(&pvf.read("etc/activestatustable_ex.etc")?)
    }
    /// 按标签读取固定宽度，允许原顺序覆盖，拒绝截断、缺项和未知声明。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        let (mut level, mut duration, mut first, mut second, mut etc) =
            (None, None, None, None, None);
        let (mut rate, mut absolute, mut period, mut user, mut tower) =
            (None, None, None, None, None);
        while r.more() {
            match r.exact_tag()?.as_str() {
                "[active status max level]" => level = Some(r.integer()?),
                "[active status duration]" => duration = Some(r.integers()?),
                "[active status power 1]" => first = Some(ranges(&mut r)?),
                "[active status power 2]" => second = Some(ranges(&mut r)?),
                "[active status etc parameters]" => {
                    let mut data = [[[0.; 2]; 4]; 18];
                    for row in &mut data {
                        *row = ranges(&mut r)?;
                    }
                    etc = Some(data);
                }
                "[active status level rate]" => rate = Some(r.integer()? as f32 * 0.01),
                "[active status level absolute rate]" => {
                    absolute = Some(r.integer()? as f32 * 0.01)
                }
                "[lightning time per number]" => period = Some(r.integer()?),
                "[active status user to user damage rate]" => user = Some(r.float()?),
                "[dead tower active status user to user damage rate]" => tower = Some(r.float()?),
                other => bail!("unknown ActiveStatusTable_ex tag {other}"),
            }
        }
        let table = Self {
            max_level: level.context("missing active status max level")?,
            duration: duration.context("missing active status duration")?,
            power_1: first.context("missing active status power 1")?,
            power_2: second.context("missing active status power 2")?,
            etc_parameters: etc.context("missing active status etc parameters")?,
            level_rate: rate.context("missing active status level rate")?,
            level_absolute_rate: absolute.context("missing active status level absolute rate")?,
            lightning_time_per_number: period.context("missing lightning time per number")?,
            user_damage_rate: user.context("missing active status user to user damage rate")?,
            dead_tower_user_damage_rate: tower
                .context("missing dead tower active status user to user damage rate")?,
        };
        ensure!(
            table.max_level > 0 && table.lightning_time_per_number > 0,
            "invalid ActiveStatusTable_ex limits"
        );
        Ok(table)
    }
}
