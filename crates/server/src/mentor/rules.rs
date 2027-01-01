//! SocialAndGuildRules.ReadMentorRules 的两张外部表及 GameServices.MentorDefinitions 的疲劳上限。
use anyhow::{Context, Result, ensure};
use dnf_pvf::{Archive, passive_object::declarations};

pub(crate) struct MentorRules {
    pub capacity: [u8; 100],
    pub experience: Vec<u32>,
    pub character_fatigue_limit: u16,
    pub account_fatigue_limit: u16,
}

/// 去掉原表整行注释；表行有固定列数，不能像普通数列一样跨行补列。
fn rows(raw: &str) -> impl Iterator<Item = &str> {
    raw.lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
}

/// QuestValues 对重复或空段不应用 PVF 覆盖。QuestInteger 先按双精度解析，再向零截断。
fn limits(raw: &[u8]) -> Result<Option<[u16; 2]>> {
    let mut rows = declarations(raw)?
        .into_iter()
        .filter(|row| row.tag == "[member bonus fatigue limit]");
    let Some(row) = rows.next() else {
        return Ok(None);
    };
    if rows.next().is_some() || row.values.is_empty() {
        return Ok(None);
    }
    ensure!(row.values.len() == 2, "师徒疲劳限额须有两项");
    let mut result = [0; 2];
    for (target, value) in result.iter_mut().zip(row.values) {
        let n = value.parse::<f64>()?.trunc();
        ensure!((0.0..=f64::from(i16::MAX)).contains(&n), "师徒疲劳限额越界");
        *target = n as u16;
    }
    Ok(Some(result))
}

impl MentorRules {
    /// 同每日补发和 SP 表一起编入服务端。PVF 有同名限额时优先采用归档中的两项。
    pub(crate) fn load(archive: &Archive) -> Result<Self> {
        Self::parse(
            include_str!("../../../../config/member_cnt_config.tbl"),
            include_str!("../../../../config/member_exp.tbl"),
            &archive.read("etc/serverparameter.etc")?,
        )
    }

    /// 容量段必须连续覆盖 0..99，亲密度首项为零，末项限制数据库最大值。
    fn parse(counts: &str, thresholds: &str, params: &[u8]) -> Result<Self> {
        let mut capacity = [0; 100];
        let mut expected = 0;
        for line in rows(counts) {
            let mut fields = line.split_ascii_whitespace();
            let begin = fields.next().context("缺少起点")?.parse::<usize>()?;
            let end = fields.next().context("缺少终点")?.parse::<usize>()?;
            let limit = fields.next().context("缺少收徒上限")?.parse::<u8>()?;
            ensure!(
                fields.next().is_none()
                    && begin == expected
                    && begin <= end
                    && end < capacity.len()
                    && limit <= 10,
                "师徒等级表错误 {line}"
            );
            capacity[begin..=end].fill(limit);
            expected = end + 1;
        }
        ensure!(expected == capacity.len(), "师徒容量表未覆盖全部等级");
        let experience = rows(thresholds)
            .map(str::parse)
            .collect::<std::result::Result<Vec<u32>, _>>()?;
        ensure!(
            (2..=256).contains(&experience.len())
                && experience[0] == 0
                && experience
                    .windows(2)
                    .all(|w| w[0] < w[1] && w[1] <= i32::MAX as u32),
            "师徒亲密度表错误"
        );
        let defaults = limits(include_bytes!(
            "../../../../config/member_reward_config.etc"
        ))?
        .context("缺少师徒疲劳限额")?;
        let [character_fatigue_limit, account_fatigue_limit] = limits(params)?.unwrap_or(defaults);
        Ok(Self {
            capacity,
            experience,
            character_fatigue_limit,
            account_fatigue_limit,
        })
    }

    /// MentorExperienceLevel 使用严格大于；刚填满本级的那一次脉搏仍显示原级。
    pub(crate) fn grade(&self, experience: u32) -> u8 {
        let levels = &self.experience[1..self.experience.len() - 1];
        (1 + levels.partition_point(|&threshold| threshold < experience)) as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 覆盖阈值两侧、满级、PVF 优先和错误表拒绝；缺段时用本地参考服限额。
    #[test]
    fn mentor_rules_boundaries() -> Result<()> {
        let rules = MentorRules::parse(
            include_str!("../../../../config/member_cnt_config.tbl"),
            include_str!("../../../../config/member_exp.tbl"),
            b"[unrelated]\n1",
        )?;
        assert_eq!(
            (rules.character_fatigue_limit, rules.account_fatigue_limit),
            (10, 30)
        );
        assert_eq!(
            [9, 10, 18, 19, 20, 29, 30, 99].map(|i| rules.capacity[i]),
            [0, 5, 5, 5, 8, 8, 10, 10]
        );
        for (i, &upper) in rules.experience.iter().enumerate().skip(1) {
            assert_eq!(rules.grade(upper), i as u8);
            assert_eq!(rules.grade(upper + 1), (i + 1).min(10) as u8);
        }
        assert_eq!(rules.grade(0), 1);
        assert_eq!(rules.grade(u32::MAX), 10);
        let other = MentorRules::parse(
            "0 99 1",
            "0\n1",
            b"[member bonus fatigue limit]\n3 7\n[other]",
        )?;
        assert_eq!(
            (other.character_fatigue_limit, other.account_fatigue_limit),
            (3, 7)
        );
        assert_eq!(other.grade(100), 1);
        for bad in ["1 99 1", "0 99 11", "0 98 1", "0 99 2 3", "0 12 1\n14 99 4"] {
            assert!(MentorRules::parse(bad, "0\n1", b"").is_err());
        }
        for bad in ["0", "1\n2", "0\n1\n1", "0\n3\n2", "0\n2147483648"] {
            assert!(MentorRules::parse("0 99 3", bad, b"").is_err());
        }
        assert!(limits(b"[member bonus fatigue limit]\n10 40000").is_err());
        assert_eq!(
            limits(b"[member bonus fatigue limit]\n3.9 6.2")?,
            Some([3, 6])
        );
        assert_eq!(
            limits(b"[member bonus fatigue limit]\n5 9\n[member bonus fatigue limit]\n1 3")?,
            None
        );
        Ok(())
    }
}
