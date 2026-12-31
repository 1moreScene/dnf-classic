//! 6E2E2F 的第二次投掷。频道没有单独的复投标记，按 4EF0DC 的报告和服务器已知的学习、穿戴资料校验。
use super::*;
use dnf_game::{
    character::{attributes::CharacterAttributes, equipment::EquipmentBonuses},
    jobs::fighter::DOUBLE_THROW,
    skill::{CNRDSkill, SkillCollection, SkillModifierChain, SkillOwner, learning},
};
use dnf_pvf::{Archive, equipment::ThrowItem};
use std::time::Duration;

#[derive(Clone)]
pub(super) struct DoubleThrow {
    start: Instant,
    end: Instant,
    ready: Instant,
}

impl DoubleThrow {
    /// 43 的普通职业表。按正式装备的穿戴顺序逐条修正等级，忽略报告内的冷却低字。
    fn from_skill(
        a: &Archive,
        learned: u8,
        growth: u8,
        cast_speed: i32,
        equipment: &EquipmentBonuses,
        now: Instant,
    ) -> Result<Option<Self>> {
        if learned == 0 {
            return Ok(None);
        }
        let mut skill = CNRDSkill::new(DOUBLE_THROW, learning::load(a, 1, DOUBLE_THROW as u8)?);
        if i32::from(learned) > learning::teacher_limit(&skill.data, growth).unwrap_or_default() {
            return Ok(None);
        }
        skill.set_learned_level(i32::from(learned));
        let maximums = BTreeMap::from([(DOUBLE_THROW, skill.data.maximum_level)]);
        let mut modifier = SkillModifierChain {
            job: 1,
            mode: 3,
            slots: Default::default(),
            ai: None,
        };
        equipment.install_modifiers(&mut modifier);
        let mut skills = SkillCollection::default();
        skills.skills.insert(DOUBLE_THROW, skill);
        skills.recalculate_levels(1, &maximums, &equipment.common.skills, &[], &mut modifier);
        let s = &skills.skills[&DOUBLE_THROW];
        let duration = dnf_game::global::skill::GetLevelData(s, 0, s.level, Some(&mut modifier));
        if duration <= 0 {
            return Ok(None);
        }
        // 频道只见 4EF0DC，不见 6F9A81 的动作完成。按本次装备施放速度估算起点。
        let cast =
            i64::from(dnf_game::global::skill::GetCastTime(s, &mut modifier).max(0)) * 1000 / i64::from(cast_speed.max(1));
        let start = now + Duration::from_millis(cast as u64);
        // 43 无武器效果类型及指令冷却优惠。563460 仍处理装备对本技能的冷却修正。
        let cooldown = s.cool_time(
            -1,
            Some(&mut SkillOwner {
                skill_mp_multiplier: 1.,
                weapon_multipliers: [1.; 4],
                cool_time_multiplier: 1.,
                modifier: &mut modifier,
            }),
        )?;
        Ok(Some(Self {
            start,
            end: start + Duration::from_millis(duration as u64),
            ready: now + Duration::from_millis(cooldown.max(0) as u64),
        }))
    }

    /// 存续截止与技能可再次发动是两个时刻，重发单向报告不能提前续期。
    fn can_record(&self, now: Instant) -> bool {
        now >= self.ready
    }

    /// 6F65F1 只允许手抛样式。普通消耗品、放置物品和技能均不取得第二次确认。
    pub(super) fn permits(&self, item: Option<&ThrowItem>, now: Instant) -> bool {
        now >= self.start && now < self.end && item.is_some_and(|item| item.style == 1)
    }
}

impl Session {
    /// 仅当前副本战斗记录消费本人的单向报告。重复报告不能不断延长生效中的记录。
    pub(crate) fn record_double_throw(&mut self, store: &mut Store) -> Result<()> {
        let (Some(row), Some(data)) = (&self.selected, &self.loading_data) else {
            return Ok(());
        };
        if row.character.job != 1 || !store.leases.contains(&row.id) {
            return Ok(());
        }
        let Some(level) = data.skill_info.as_ref().and_then(|i| {
            i.skills
                .iter()
                .find(|r| i32::from(r[1]) == DOUBLE_THROW && r[2] > 0)
                .map(|r| r[2])
        }) else {
            return Ok(());
        };
        let actor = self.actor_id;
        let Some((entry, combat)) = (if let Some(party) = store.parties.find(actor) {
            store.parties.battle(party)
        } else {
            self.dungeon.as_mut().map(|i| (&mut i.entry, &mut i.combat))
        }) else {
            return Ok(());
        };
        let now = Instant::now();
        if entry.phase() != EntryPhase::Ready
            || combat.dead.contains(&actor)
            || combat.return_at.contains_key(&actor)
            || combat
                .double_throw
                .get(&actor)
                .is_some_and(|v| !v.can_record(now))
        {
            return Ok(());
        }
        let Some(details) = data.local_details() else {
            return Ok(());
        };
        let equipment = store.equipment_rules.collect(
            &store.archive,
            &store.equipment,
            1,
            &details.equipment,
        )?;
        let mut stats = CharacterAttributes::from_level(
            &store.character_documents[&row.character.job],
            row.character.level as i8,
            row.character.grow_type(),
        )?;
        equipment.apply(&mut stats)?;
        if let Some(window) = DoubleThrow::from_skill(
            &store.archive,
            level,
            row.character.growth,
            stats.action_speed("[cast speed]")?,
            &equipment,
            now,
        )? {
            combat.double_throw.insert(actor, window);
        }
        Ok(())
    }
}

#[cfg(test)]
include!("fighter_brawler_test.rs");
