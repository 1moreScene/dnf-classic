//! CNBantuAmazones 的近距离追击及起身回调。普通反击仍由 50A220 处理。
use super::*;
use crate::character::{action_entry::ActionMotion, state::CharacterState};

impl Monster {
    /// 861100 先抽签，再检查目标是否恰在倒地主体末帧。两个距离门都是严格小于。
    pub(super) fn advance_amazones(
        &mut self,
        player: &mut PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> Result<()> {
        let Some(chance) = self.data.amazones_follow_up else {
            return Ok(());
        };
        if !matches!(self.state, State::Waiting | State::Moving)
            || self.hp <= 0
            || self.acknowledged
            || ((player.runtime.damage.random_value() % 100) as i32) >= chance
        {
            return Ok(());
        }
        if !self.downed_target(player, party, apcs, [60, 10]) {
            return Ok(());
        }
        // 8617BD 先调用 +56C，只有控制端执行 +2A0 及 +2A4。
        self.request_speech(24, Some(1), false);
        if party.controller {
            self.start_native_slot(0, now)?;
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
        if p.runtime.action.state != CharacterState::Damage
            || !p
                .runtime
                .resources
                .current_motion()
                .is_some_and(|(body, ani)| {
                    body.action == ActionMotion::DamageDown
                        && ani.frame.is_some_and(|i| i + 1 == ani.clip.frames.len())
                })
            || x.abs_diff(tx) >= width
            || y.abs_diff(ty) >= depth
        {
            return false;
        }
        true
    }
}
