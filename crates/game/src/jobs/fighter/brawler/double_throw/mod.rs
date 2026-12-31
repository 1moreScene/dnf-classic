//! 双重投掷保存本次首投的物品与复投冷却。库存、频道和出手时刻仍共用投掷入口。
use super::{CharacterRuntime, DOUBLE_THROW, IsMyControlObject, ThrowItem};
use crate::{
    character::state::{CastingPhase, CastingStyle, CharacterState, PauseKind},
    global::{object::GetState, state::GetPauseType},
};

#[derive(Default)]
pub(in crate::jobs) struct DoubleThrow {
    pending: Option<(u32, ThrowItem)>,
    pub(in crate::jobs) cooldown: Option<u32>,
}

impl DoubleThrow {
    /// 6F65F1 仅样式一的投掷物具备复投资格。
    pub(in crate::jobs) fn active(&self, r: &CharacterRuntime, style: CastingStyle) -> bool {
        style == CastingStyle::Throw && r.common_skills.active(DOUBLE_THROW)
    }

    /// 首次请求成功后留存物品。复投的请求直接交给公共入口，不再登记第三次。
    pub(in crate::jobs) fn prepare(&mut self, r: &CharacterRuntime, id: u32, item: &ThrowItem) {
        self.pending = self.active(r, CastingStyle::from_native(item.style)).then(|| (id, item.clone()));
    }

    /// 首投被拒绝时只撤销同一件物品的复投。
    pub(in crate::jobs) fn reject(&mut self, id: u32) {
        if self.pending.as_ref().is_some_and(|(first, _)| *first == id) {
            self.cancel();
        }
    }

    /// 出手时库存不足或失去投掷动作，不重开背包冷却。
    pub(in crate::jobs) fn cancel(&mut self) {
        self.pending = None;
    }

    /// 6E2D45…6E2E44 仅控制端在原出手阶段结束后交回首投物品，随后重新核对背包槽位。
    pub(in crate::jobs) fn release(&mut self, r: &CharacterRuntime) -> Option<(u32, ThrowItem)> {
        if self.pending.is_none() || !IsMyControlObject(r) {
            return None;
        }
        let Some(cast) = r.casting.filter(|c| {
            GetState(&r.action) == CharacterState::Casting && !r.hp.dead && self.active(r, c.item_style)
        }) else {
            self.cancel();
            return None;
        };
        if cast.phase != CastingPhase::Casting
            || GetPauseType(&r.movement) == PauseKind::Full
            || r.resources.GetStateTimer() < cast.getThrowShootTime()
        {
            return None;
        }
        self.pending.take().filter(|(id, _)| cast.skill == *id as i32 && r.common_skills.throwing.preparing_item.is_none())
    }
}
