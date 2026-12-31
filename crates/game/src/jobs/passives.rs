//! 4F0E10 穿戴等级生效后执行职业被动，角色与频道共用同一顺序和等级快照。
use super::{constants::job, gunner, swordman};
use crate::{
    character::character_entry::SkillLevelAdjustment,
    skill::{SkillCollection, SkillModifierChain},
};
use std::collections::BTreeMap;

impl SkillCollection {
    /// 职业只提供被动处理，临时等级不参与此次被动计算，未知职业沿用普通重算。
    pub fn recalculate_levels(
        &mut self,
        job: i32,
        maximums: &BTreeMap<i32, i32>,
        equipment: &[SkillLevelAdjustment],
        temporary: &[SkillLevelAdjustment],
        modifier: &mut SkillModifierChain,
    ) {
        self.recalculate_with_passives(job, maximums, equipment, temporary, |skills| {
            match job {
                job::SWORDMAN => swordman::buff::apply_mastery(skills, modifier),
                job::GUNNER | job::AT_GUNNER => gunner::launcher::apply_mastery(skills, modifier),
                _ => {}
            }
        });
    }
}
