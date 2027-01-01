//! 4EF4E2、4EF50B → 宠物 +394。反击由主人控制席抽取，目标的 +428 再检查该目标控制权。
use super::Monster;
use crate::{
    attack::AttackActiveStatus,
    character::{
        active_status::{ActiveStatus, ActiveStatusSource},
        runtime::CharacterRuntime,
    },
    creature::{skill_seconds_ms, skill_value},
    global::object::IsMyControlObject,
};
use anyhow::{Context, Result};
use dnf_pvf::equipment::CreatureSkillInfo;

impl CharacterRuntime {
    /// 893D34、885EAB。只有主动出战且已学会的被动才登记。参数取当前主人和宠物的等级。
    pub fn sync_creature_counter(
        &mut self,
        pet: Option<(u32, &CreatureSkillInfo, u8)>,
    ) -> Result<()> {
        self.common_skills.creature_counter = None;
        let Some((species, info, level)) = pet else {
            return Ok(());
        };
        let pet = i32::from(level);
        let owner = i32::from(self.level);
        let (kind, tier, probability, level_index) = match species {
            6 if info.passive[0] => (ActiveStatus::Freeze, 0, 0, 1),
            12 if info.passive[1] && pet >= info.learn => (ActiveStatus::Blind, 1, 3, 3),
            _ => return Ok(()),
        };
        let v =
            |index| skill_value(info, tier, index, pet, owner).context("missing CRE counter value");
        self.common_skills.creature_counter = Some(AttackActiveStatus {
            status: kind as i32,
            probability: *info
                .integers
                .get(probability)
                .context("missing CRE counter chance")? as f32,
            duration: skill_seconds_ms(info, tier, 0, pet, owner)
                .context("missing CRE counter time")?,
            level: v(level_index)?,
            parameters: if kind == ActiveStatus::Blind {
                vec![v(1)?, v(2)?]
            } else {
                Vec::new()
            },
        });
        Ok(())
    }

    /// 893D43、885EDA 的百分比判断早于 STUCK，主动对象以外的攻击者不参与反击。
    pub(crate) fn creature_counter(
        &mut self,
        stuck: bool,
    ) -> Result<Option<(AttackActiveStatus, ActiveStatusSource)>> {
        let Some(slot) = &self.common_skills.creature_counter else {
            return Ok(None);
        };
        if !IsMyControlObject(self)
            || self.hp.dead
            || (self.damage.random_value() % 100) as f32 >= slot.probability
            || stuck
        {
            return Ok(None);
        }
        Ok(Some((slot.clone(), ActiveStatusSource::character(self)?)))
    }
}

impl Monster {
    /// 893DC6、885FE9 向攻击者提交直接异常请求，不再走 ATK 中独立的概率检定。
    pub(super) fn receive_creature_counter(
        &mut self,
        r: &mut CharacterRuntime,
        controller: bool,
        stuck: bool,
    ) -> Result<()> {
        let Some((mut slot, source)) = r.creature_counter(stuck)? else {
            return Ok(());
        };
        if !controller || self.hp <= 0 || self.acknowledged {
            return Ok(());
        }
        let id = self.identity();
        let level = i32::from(self.info.monster_level);
        let kind = ActiveStatus::from_id(slot.status)?;
        source.adjust_request(kind, &mut slot);
        let states = self.monster_statuses(&r.resources.statuses);
        kind.adjust(
            &states.table,
            states.level_delta(slot.level, source, level),
            &mut slot,
        );
        states.request_monster_status(id, kind, &slot, source, r.resources.now_ms)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::player::PlayerCharacter;

    /// 直接从 CRE 校验受击资料、学习门槛、分数秒和切换后的撤销。
    #[test]
    fn creature_counter_levels() -> Result<()> {
        let archive = crate::test_archive()?;
        let mut player = PlayerCharacter::load_job(&archive, 0, [0.; 3], 0, 0, 50, 0)?;
        let r = &mut player.runtime;
        let frost = CreatureSkillInfo::load(&archive, 6)?.unwrap();
        r.sync_creature_counter(Some((6, &frost, 36)))?;
        let slot = r.common_skills.creature_counter.as_ref().unwrap();
        assert_eq!(
            (slot.status, slot.duration, slot.probability),
            (ActiveStatus::Freeze as i32, 5300, 3.)
        );
        assert!(r.creature_counter(true)?.is_none());
        let darkness = CreatureSkillInfo::load(&archive, 12)?.unwrap();
        r.sync_creature_counter(Some((12, &darkness, 9)))?;
        assert!(r.common_skills.creature_counter.is_none());
        r.sync_creature_counter(Some((12, &darkness, 10)))?;
        let slot = r.common_skills.creature_counter.as_ref().unwrap();
        assert_eq!(
            (slot.status, slot.duration, slot.probability),
            (ActiveStatus::Blind as i32, 7600, 4.)
        );
        assert_eq!(slot.parameters, [72, 9]);
        r.sync_creature_counter(None)?;
        assert!(r.common_skills.creature_counter.is_none());
        Ok(())
    }
}
