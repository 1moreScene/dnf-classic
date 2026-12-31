//! CNBantuAmazones 和 CNDog 的倒地末帧追击。普通反击仍由 50A220 处理。
use crate::global::animation::{GetAniFrameNumber, GetAnimationFrameIndex};
use crate::global::object::GetState;
use super::*;
use crate::character::{action_entry::ActionMotion, state::CharacterState};

/// 861100 与 874F30 都从当前目标的倒地动作读取末帧，使用各自构造器写入的参数。
#[derive(Clone, Copy)]
pub(super) struct DownedAttack {
    chance: i32,
    distance: [u32; 2],
    slot: usize,
}

impl DownedAttack {
    /// 8754E8 取 D0，8754F9、875503 写横纵距离。8614B0 的女战士读取 D1。
    pub(super) fn load(id: u16, doc: &Doc) -> Result<Option<Self>> {
        let (index, distance, slot) = match id {
            1013 | 55010 => (1, [60, 10], 0),
            _ if native_rtti::ai_mode_callback(id) == 0x8752E0 => (0, [50, 10], 1),
            _ => return Ok(None),
        };
        Ok(Some(Self {
            chance: doc.field("[int data]")?.integer(index)?,
            distance,
            slot,
        }))
    }
}

impl Monster {
    /// 861100 先抽签，再检查目标是否恰在倒地主体末帧。两个距离门都是严格小于。
    pub(super) fn advance_downed_attack(
        &mut self,
        player: &mut PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> Result<()> {
        let Some(follow) = self.data.downed_attack else {
            return Ok(());
        };
        if !matches!(self.state, State::Waiting | State::Moving)
            || self.hp <= 0
            || self.acknowledged
            || ((player.runtime.damage.random_value() % 100) as i32) >= follow.chance
        {
            return Ok(());
        }
        if !self.downed_target(player, party, apcs, follow.distance) {
            return Ok(());
        }
        // 8617BD、875CC2 先调用 +56C，只有控制端执行 +2A0 及 +2A4。
        self.request_speech(24, Some(1), false);
        if party.controller {
            self.start_native_slot(follow.slot, now)?;
        }
        Ok(())
    }

    /// 861100 和 866080 共用倒地主体末帧和横纵距离。按实际目标身份查找角色或 APC。
    pub(super) fn downed_target(
        &self,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        [width, depth]: [u32; 2],
    ) -> bool {
        let Some(crate::action::Key::Character(id)) = self.control.target else {
            return false;
        };
        let Some(p) = std::iter::once(&*player)
            .chain(party.others.iter().copied())
            .chain(apcs.iter().filter(|a| !a.acknowledged).map(|a| &a.player))
            .find(|a| a.runtime.network_identity == Some(id))
        else {
            return false;
        };
        let [x, y, _] = self.position();
        let [tx, ty, _] = p.runtime.position();
        if GetState(&p.runtime.action) != CharacterState::Damage
            || !p
                .runtime
                .resources
                .current_motion()
                .is_some_and(|(body, ani)| {
                    body.action == ActionMotion::DamageDown
                        && GetAnimationFrameIndex(ani)
                            .is_some_and(|i| i + 1 == GetAniFrameNumber(ani))
                })
            || x.abs_diff(tx) >= width
            || y.abs_diff(ty) >= depth
        {
            return false;
        }
        true
    }
}
