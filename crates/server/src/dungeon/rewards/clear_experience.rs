//! 普通地下城的评分分项。通知 35 展示本次通关的计算结果，角色进度另受等级上限约束。
use super::*;
use crate::db::Connection;
use dnf_pvf::equipment::Catalog;

/// CombatHandler 在队伍发出 31 时锁定活动及职业组合，个人在收到 49 时读取。
#[derive(Clone, Copy, Default)]
pub(in crate::dungeon) struct ClearEvents {
    clear: u16,
    party: u32,
    burning: bool,
    suppress_item: bool,
}

impl ClearEvents {
    /// EventRuntime.Definitions 和 PartyEventExperiencePercent 只按有效记录及在队职业取值。
    pub(in crate::dungeon) fn read(
        db: &Connection,
        jobs: [Option<u8>; 4],
        now: i64,
    ) -> Result<Self> {
        let mut events = Self::default();
        let mut active = db.prepare_cached(
            "SELECT event_type,parameter1 FROM dnf_event_log
             WHERE event_type IN (3,15,54,75,102) AND start_time<=?1 AND end_time=0",
        )?;
        let mut rows = active.query([now])?;
        let party = jobs.iter().flatten().count() > 1;
        while let Some(row) = rows.next()? {
            let parameter = row.get::<_, i32>(1)?;
            let percent = |default| {
                if parameter == -1 {
                    Ok(default)
                } else {
                    u16::try_from(parameter)
                }
            };
            match row.get::<_, u16>(0)? {
                3 => events.clear = percent(100)?,
                15 => events.burning = true,
                54 if party && jobs.contains(&Some(5)) => events.party += u32::from(percent(20)?),
                75 if party
                    && jobs.iter().any(|j| matches!(j, Some(0 | 2 | 4)))
                    && jobs.iter().any(|j| matches!(j, Some(1 | 3 | 5 | 6))) =>
                {
                    events.party += u32::from(percent(20)?);
                }
                102 => events.suppress_item = true,
                _ => {}
            }
        }
        Ok(events)
    }
}

/// BurningExperience 按累计疲劳匹配相邻两行的左闭右开区间，最后一行只标记上限。
fn burning_percent(server: &Doc, used: u16) -> Result<u16> {
    let table = server.field("[burning fatigue event param]")?;
    let n = table.values.len();
    ensure!(
        n >= 20 && n.is_multiple_of(10) && table.integer(0)? == 0,
        "invalid burning fatigue table"
    );
    for i in (0..n - 10).step_by(10) {
        if used < u16::try_from(table.integer(i + 10)?)? {
            return Ok(table.integer(i + 1)?.try_into()?);
        }
    }
    Ok(0)
}

#[derive(Clone, Copy, Default)]
pub(in crate::dungeon) struct ClearBonuses {
    avatar_percent: u16,
    pet_percent: u16,
    premium_percent: u16,
    item_rate: f32,
    events: ClearEvents,
    burning_percent: u16,
}

impl ClearBonuses {
    /// SettlementHandler 按结算时仍在队的席位检查装扮。宠物、经验药和账号服务只影响本人。
    pub(in crate::dungeon) fn for_members<const N: usize>(
        db: &Connection,
        catalog: &Catalog,
        recipients: [Option<(u16, i64)>; N],
        rules: &RewardRules,
        events: ClearEvents,
        now: i64,
    ) -> Result<[Self; N]> {
        let mut bonuses = [Self::default(); N];
        let mut has_avatar = false;
        let mut worn = db.prepare_cached(
            "SELECT slot,item_id,creature_uid,acquired_at,expires_at FROM character_items
             WHERE character_id=?1 AND space=3 AND (slot BETWEEN 0 AND 8 OR slot=19)
             AND item_id<>0 AND (expires_at=0 OR expires_at>?2)",
        )?;
        for (seat, recipient) in recipients.iter().enumerate() {
            let Some(&(_, id)) = recipient.as_ref() else {
                continue;
            };
            let bonus = &mut bonuses[seat];
            // 只读出战实例，结算不能补建宠物或改变其成长进度。
            let mut rows = worn.query(params![id, now])?;
            while let Some(row) = rows.next()? {
                let slot = row.get::<_, u8>(0)?;
                let equipment = catalog.get(row.get(1)?)?;
                ensure!(equipment.slot == slot, "wrong equipment slot");
                if slot == 19 {
                    if row.get::<_, i64>(2)? != 0 {
                        bonus.pet_percent = 5;
                    }
                } else if let Some(avatar) = &equipment.avatar {
                    let end = crate::avatar::deadline(&avatar.integers, row.get(3)?, row.get(4)?)?;
                    has_avatar |= end == 0 || end > now;
                }
            }
            bonus.events = events;
            if !events.suppress_item {
                bonus.item_rate = crate::timed_items::bonus(db, catalog, id, now)?;
            }
            if events.burning {
                bonus.burning_percent =
                    burning_percent(&rules.server, crate::stamina::fatigue(db, id)?.cumulative)?;
            }
            bonus.premium_percent =
                crate::premium::experience_percent(db, &catalog.1.premium, id, now)?;
        }
        if has_avatar {
            let rate = if recipients.iter().flatten().count() > 1 {
                5
            } else {
                2
            };
            for (bonus, recipient) in bonuses.iter_mut().zip(recipients) {
                if recipient.is_some() {
                    bonus.avatar_percent = rate;
                }
            }
        }
        Ok(bonuses)
    }
}

/// CalculateCitrisBaseClearExp 的 EligibleBonus 先用单精度换算百分比，再按双精度截断。
fn eligible_bonus(base: u32, percent: u32) -> Result<u32> {
    let amount = f64::from(base) * f64::from(percent as f32 / 100.);
    ensure!(amount <= f64::from(u32::MAX), "clear experience overflow");
    Ok((amount as u32).max(u32::from(percent != 0)))
}

/// EquipmentBonus 对装扮和宠物使用整数乘除，各自有资格时至少一点。
fn equipment_bonus(base: u32, percent: u16) -> u32 {
    (u64::from(base) * u64::from(percent) / 100).max(u64::from(percent != 0)) as u32
}

/// 活动、组队活动与燃烧各自向下取整，和装备加成不同，原表未设最小值。
fn event_bonus(base: u32, percent: u32) -> Result<u32> {
    Ok((u64::from(base) * u64::from(percent) / 100).try_into()?)
}

impl Settlement {
    /// 所有分项都基于同一份基础经验，组队项已包含在基础经验内。
    pub(in crate::dungeon) fn apply_bonuses(
        &mut self,
        channel: u32,
        bonus: ClearBonuses,
    ) -> Result<()> {
        let base = self.reward.base;
        self.reward.channel = eligible_bonus(base, channel)?;
        self.reward.avatar = equipment_bonus(base, bonus.avatar_percent);
        self.reward.pet = equipment_bonus(base, bonus.pet_percent);
        self.reward.premium = eligible_bonus(base, bonus.premium_percent.into())?;
        let item = f64::from(base) * f64::from(bonus.item_rate);
        ensure!(
            (0.0..=f64::from(u32::MAX)).contains(&item),
            "invalid clear item bonus"
        );
        // 2009 版 AdaptCitrisClearReward 合并普通和组队活动，偏移 22 同时承载道具与燃烧经验。
        self.reward.event = event_bonus(base, bonus.events.clear.into())?
            .checked_add(event_bonus(base, bonus.events.party)?)
            .context("clear event overflow")?;
        self.reward.event_type = u8::from(self.reward.event != 0);
        self.reward.item = (item as u32)
            .checked_add(event_bonus(base, bonus.burning_percent.into())?)
            .context("clear item overflow")?;
        Ok(())
    }

    /// 项目保留满级评分明细，仍按 SettlementHandler 的上限清零实际经验和公会技能计算基数。
    pub(in crate::dungeon) fn experience_award(&self, level: u8) -> Result<(u32, u32)> {
        let total = self.reward.total()?;
        if level >= dnf_game::character::experience::CHARACTER_LEVEL_LIMIT {
            return Ok((0, 0));
        }
        Ok((total, self.reward.base))
    }
}


impl RewardRules {
    /// 战场的 92 只含装扮、权益、匹配频道和成员分项。沿用通关的生效检查与取整次序。
    pub(crate) fn war_bonuses(
        &self, db: &Connection, catalog: &Catalog, recipients: [Option<(u16, i64)>; 8],
        basic: [u32; 8], channel: u32, now: i64,
    ) -> Result<[[u32; 3]; 8]> {
        let bonuses = ClearBonuses::for_members(db, catalog, recipients, self, ClearEvents::default(), now)?;
        let mut result = [[0; 3]; 8];
        for (i, bonus) in bonuses.iter().enumerate() {
            if basic[i] != 0 {
                result[i] = [
                    equipment_bonus(basic[i], bonus.avatar_percent),
                    eligible_bonus(basic[i], bonus.premium_percent.into())?,
                    eligible_bonus(basic[i], channel)?,
                ];
            }
        }
        Ok(result)
    }
}
