//! 城镇、地下城和角色服务共用同一份累计经验区间。
use anyhow::{Result, ensure};
use dnf_pvf::{Archive, experience::experience_levels};

/// Citris60-Server 的 CharacterLevelLimit，不能根据表的总行数推定。
pub const CHARACTER_LEVEL_LIMIT: u8 = 60;

pub struct ExperienceLevels(Vec<u32>);

impl ExperienceLevels {
    /// 管理端提升等级换算为达到目标等级所缺的累计经验，再走同一经验结算链。
    pub fn required_for_level(&self, level: u8, total: u32) -> Result<u32> {
        ensure!(
            (1..=CHARACTER_LEVEL_LIMIT).contains(&level),
            "level above cap"
        );
        let threshold = if level == 1 {
            0
        } else {
            self.0[usize::from(level) - 2]
        };
        Ok(threshold.saturating_sub(total))
    }
    /// 60 级仍有用于显示的下一档区间，封顶只影响发放。
    pub fn load(archive: &Archive) -> Result<Self> {
        let levels = experience_levels(&archive.read("character/exptable.tbl")?)?;
        ensure!(
            levels.len() >= usize::from(CHARACTER_LEVEL_LIMIT),
            "incomplete ExpTable.tbl"
        );
        Ok(Self(levels))
    }

    /// 4DF050 分别保存本级进度和所需经验。旧库仅调整过等级时，负进度按空槽显示。
    pub fn interval(&self, level: u8, total: u32) -> Option<(u32, u32)> {
        let index = usize::from(level.checked_sub(1)?);
        let upper = *self.0.get(index)?;
        let lower = if index == 0 { 0 } else { self.0[index - 1] };
        Some((total.saturating_sub(lower), upper - lower))
    }

    /// 对应 CappedExperienceGain 与 ExperienceLevel。零增量也核对选角等级，不回退旧角色。
    pub fn add_experience(&self, level: u8, total: u32, requested: u32) -> (u8, u32) {
        let cap = self.0[usize::from(CHARACTER_LEVEL_LIMIT) - 2];
        let gain = if level >= CHARACTER_LEVEL_LIMIT {
            0
        } else {
            requested.min(cap.saturating_sub(total))
        };
        let next = total + gain;
        let earned = self.0.partition_point(|&threshold| threshold <= next) as u8 + 1;
        (level.max(earned.min(CHARACTER_LEVEL_LIMIT)), next)
    }
}

pub struct SkillPointTable(Vec<u16>);

impl SkillPointTable {
    /// CharacterGrowthAndSkillRules.SkillPointsAtExperience 逐段按已获得经验取整，上限为 60 级。
    pub fn at_experience(&self, levels: &ExperienceLevels, total: u32) -> Result<u16> {
        let mut lower = 0;
        let mut earned = 0u64;
        for (&upper, &points) in levels
            .0
            .iter()
            .zip(self.0.iter().skip(1))
            .take(usize::from(CHARACTER_LEVEL_LIMIT - 1))
        {
            ensure!(upper > lower, "invalid SP experience threshold");
            let progress = total.min(upper) - lower;
            earned += u64::from(progress) * u64::from(points) / u64::from(upper - lower);
            if total <= upper {
                break;
            }
            lower = upper;
        }
        Ok(earned.try_into()?)
    }

    /// 逐级累计，避免经验分摊、舍入或领取次数改变升级所得。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let points = dnf_pvf::experience::skill_point_table(raw)?;
        ensure!(
            points.len() >= usize::from(CHARACTER_LEVEL_LIMIT),
            "incomplete SP table"
        );
        Ok(Self(points))
    }

    /// 只累加 (旧等级, 新等级]，不覆盖已消费或由其他来源获得的余额。
    pub fn award(&self, from: u8, to: u8, balance: u16) -> Result<u16> {
        ensure!(from > 0 && to >= from, "invalid level transition");
        if from == to {
            return Ok(balance);
        }
        ensure!(to <= CHARACTER_LEVEL_LIMIT, "level above cap");
        self.0[usize::from(from)..usize::from(to)]
            .iter()
            .try_fold(balance, |sum, &points| {
                sum.checked_add(points)
                    .ok_or_else(|| anyhow::anyhow!("SP overflow"))
            })
    }
}
