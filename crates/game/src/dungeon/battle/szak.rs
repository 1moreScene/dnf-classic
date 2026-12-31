//! CNSzakSkeleton 的 7D7CC0、7D7E50、7DB090。模式 22 与可同步的动作 19 分开。
use crate::global::animation::IsEnd;
use crate::global::object::{GetDirection, GetState};
use super::*;
use crate::action::Key;

impl Monster {
    /// 7DB0F1 在状态 19 选用第三个 ETC 动作，其他派生的同号动作不参与防御。
    pub(super) fn szak_guarding(&self) -> bool {
        self.data.szak_guard.is_some() && self.state == State::Custom(2)
    }

    /// 7DB18D 离开状态 19 时复位模式，7DB143 直接请求第 24 组第一句。
    pub(super) fn enter_szak(&mut self, previous: State, now: i32) {
        if self.data.szak_guard.is_none() {
            return;
        }
        if self.szak_guarding() {
            self.set_mode_clock(22, now);
            self.request_speech(24, Some(0), false);
        } else if previous == State::Custom(2) {
            self.set_mode_clock(13, now);
        }
    }

    /// 7D7E50 读当前目标的真实状态。11h 包括怪物，111h 另允许角色技能状态 12。
    pub(super) fn guard_target(
        &self,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
    ) -> Option<([i32; 3], i32, bool)> {
        self.guard_target_facing(player, party, apcs)
            .map(|(position, state, character, _)| (position, state, character))
    }

    /// 80D44B、7D7E50 共用 +2430 目标，位置、状态和朝向必须取自相同的在场对象。
    pub(super) fn guard_target_facing(
        &self,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
    ) -> Option<([i32; 3], i32, bool, bool)> {
        match self.control.target? {
            Key::Character(id) => std::iter::once(player)
                .chain(party.others.iter().copied())
                .chain(
                    apcs.iter()
                        .filter(|a| !a.acknowledged && !a.unsummoning())
                        .map(|a| &a.player),
                )
                .find(|p| p.runtime.network_identity == Some(id) && !p.runtime.hp.dead)
                .map(|p| {
                    (
                        p.runtime.position(),
                        GetState(&p.runtime.action).native_code(),
                        true,
                        GetDirection(&p.runtime.resources) == MovementDirection::Right,
                    )
                }),
            Key::Monster(id) => party
                .before
                .iter()
                .chain(party.after)
                .find(|m| m.identity() == id && m.hp > 0 && !m.acknowledged)
                .map(|m| (m.position(), m.state_packet().state.into(), false, m.right)),
            _ => None,
        }
    }

    /// 7DA40C 每次站立更新检查近身动作，7D7F20/7D7F50 分别提交 19 和站立。
    pub(super) fn advance_szak(
        &mut self,
        target: Option<([i32; 3], i32, bool)>,
        now: i32,
        mut roll: impl FnMut() -> u32,
    ) -> Result<()> {
        let Some([enter, leave]) = self.data.szak_guard else {
            return Ok(());
        };
        if self.szak_guarding() {
            let mode = if IsEnd(&self.animation) {
                Some(13)
            } else if !self.native_ai_mode_due(now) {
                None
            } else if let Some((position, _, _)) = target {
                if (self.position()[0] < position[0]) != self.right {
                    Some(5)
                } else if ((roll() % 100) as i32) < leave {
                    Some(4)
                } else {
                    None
                }
            } else {
                Some(13)
            };
            if let Some(mode) = mode {
                self.switch(State::Waiting, now)?;
                self.change_native_ai_mode(mode, now)?;
            }
        } else if self.hp > 0
            && matches!(self.state, State::Waiting | State::Moving)
            && self.native_ai_mode.mode != 22
            && let Some((position, state, character)) = target
            && (matches!(state, 7 | 8) || character && state == 12)
            && crate::global::motion::GetDistanceObject(self.position(), position, false) < 100
            && ((roll() % 100) as i32) < enter
        {
            self.change_native_ai_mode(22, now)?;
            self.switch(State::Custom(2), now)?;
        }
        Ok(())
    }

    /// 7D7CC3 先完整执行父回调，7D7CD7 随后按父回调产生的新模式再次查表。
    pub(super) fn szak_after_skeleton(&mut self, has: bool, now: i32) -> Result<()> {
        match self.native_ai_mode.mode {
            0 => self.initialize_native_ai_mode(now),
            4 => self.change_native_ai_mode(13, now),
            13..=15 if has => self.change_native_ai_mode(4, now),
            _ => Ok(()),
        }
    }

    /// 7D83D0 先检查直接攻击来源的类别 19，再按防御状态缩放，两次分别截断。
    pub(super) fn source_guard_damage(&self, damage: i32, fort: bool) -> i32 {
        let damage = if self.data.szak_guard.is_some() && fort {
            crate::numeric::truncate_i32(f64::from(damage) * 4.)
        } else {
            damage
        };
        self.guard_damage(damage)
    }
}
