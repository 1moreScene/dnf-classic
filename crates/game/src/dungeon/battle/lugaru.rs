//! CNLugaru、CNBlackLugaru 和 CNWhiteLugaru 的派生 AI，以及独立于普通攻击冷却的施法。
use crate::global::animation::GetAnimationFrameIndex;
use crate::global::object::{GetState, IsBoss};
use super::*;

pub(super) struct White {
    remaining: u8,
    target: Option<[u16; 2]>,
    interrupted: Option<[u16; 2]>,
    applied: bool,
    pending: Option<[u16; 2]>,
    rest: Option<i32>,
}

impl White {
    /// 85E3E0 清空目标，85F3D7 只在构造时赋三次。
    pub(super) fn new() -> Self {
        Self {
            remaining: 3,
            target: None,
            interrupted: None,
            applied: false,
            pending: None,
            rest: None,
        }
    }

    /// 85F515 选择附加动作二，状态九没有普通抓取的两个参数。
    pub(super) fn resting(&self) -> bool {
        self.rest.is_some()
    }
}

impl Monster {
    /// 7B4240 的园丁继承 85B530 和 85C9B0，与比尔马克派生类分开。
    pub(super) fn jungle_lugaru(&self) -> bool {
        matches!(self.info.monster_index, 5001..=5003 | 50000)
    }

    /// 85FE6F 在离开攻击槽五时启动计时，包括中断。85F4CB 不覆盖倒地状态四。
    pub(super) fn leave_lugaru(&mut self, next: State, now: i32) {
        if !self.jungle_lugaru() {
            return;
        }
        if self.white_casting() {
            let white = self.white.as_mut().unwrap();
            white.rest = Some(now);
            if !white.applied {
                white.interrupted = white.target;
            }
            white.target = None;
        }
        if matches!(next, State::Attack(_)) {
            if let Some(w) = &mut self.white {
                w.interrupted = None;
            }
            self.native.sounds.push("FOX_ATK");
        }
    }

    /// 85F435 严格超过五秒才退出；控制席发出站立，回放席只跟随状态通知。
    pub(super) fn white_resting(&mut self, now: i32) -> bool {
        let Some(white) = &mut self.white else {
            return false;
        };
        white.rest = white.rest.filter(|&t| now.wrapping_sub(t) <= 5000);
        white.resting() && self.state != State::Damage
    }

    /// 85FA4C 根据实际状态与原槽检查其他萤光猫妖是否在施法。
    pub(super) fn white_casting(&self) -> bool {
        self.white.is_some()
            && matches!(self.state,State::Attack(i) if self.data.skills[i].index==5)
    }

    /// 85FF23 接收目标双标识。状态基准包保留原目标，不能修改一个已经在施放的动作。
    pub(super) fn white_target(&self) -> Option<[u16; 2]> {
        self.white.as_ref()?.target
    }

    /// 85FB6D 请求状态八后即消耗一次，未到第六帧被打断也不返还。
    pub(super) fn cast_white_healing(&mut self, target: [u16; 2], now: i32) -> Result<bool> {
        if self.hp <= 0
            || self.acknowledged
            || self
                .white
                .as_ref()
                .is_none_or(|w| w.remaining == 0 || w.resting() || w.target.is_some())
        {
            return Ok(false);
        }
        self.switch(
            State::Attack(self.data.attack_slot(5).context("missing white cast")?),
            now,
        )?;
        let white = self.white.as_mut().unwrap();
        white.target = Some(target);
        white.applied = false;
        white.remaining -= 1;
        Ok(true)
    }

    /// 85F5D5 按推进后的帧号触发，最后一帧与收招同一轮时也不能丢失目标。
    pub(super) fn white_cast_frame(&mut self, entered: &[usize]) {
        if self.white_casting()
            && GetAnimationFrameIndex(&self.animation)
                .or_else(|| entered.last().copied())
                .is_some_and(|f| f >= 6)
        {
            let white = self.white.as_mut().unwrap();
            if !white.applied {
                white.pending = white.target;
                white.applied = true;
            }
        }
    }

    /// 85F960 原场景顺序内逐个检查，不选择生命百分比最低者。先检查同时施法，再判断队伍和距离。
    pub(super) fn white_candidate<'a>(
        &self,
        peers: impl Iterator<Item = &'a Monster>,
        mut roll: impl FnMut() -> u32,
    ) -> Option<[u16; 2]> {
        // 85F987 经 51CC50 重新解析上次目标，注销后不能再凭旧标识发起施法。
        let previous = self.white.as_ref()?.interrupted;
        let mut fallback = None;
        for m in peers.filter(|m| m.active() && !m.acknowledged) {
            if previous == Some(m.identity()) && m.team() == self.team() && m.hp > 0 {
                fallback = previous;
            }
            if m.white_casting() {
                return None;
            }
            if self.team() == m.team()
                && crate::global::motion::GetDistanceObject(self.position(), m.position(), false) <= 300
                && !(matches!(self.condition, Some([2, _])) && m.identity() == self.identity())
                && m.hp > 0
                && m.hp < m.max_hp() / 2
                && roll() % 100 >= 70
            {
                return Some(m.identity());
            }
        }
        fallback
    }

    /// 85FF70 抽取治疗或对空。860093、8600BC 的高度和横距比较均为严格不等式。
    pub(super) fn white_anti_jump(
        &self,
        position: [i32; 3],
        state: i32,
        roll: impl FnOnce() -> u32,
    ) -> bool {
        matches!(self.state, State::Waiting | State::Moving)
            && position[2] > 60
            && position[0].abs_diff(self.position()[0]) < 100
            && matches!(state, 6 | 7)
            && roll() % 100
                < if matches!(self.condition, Some([_, 0])) {
                    30
                } else {
                    15
                }
    }

    /// 85B530、854540、85FF70 先进入 50B180，再按新的 +22DC 读取各自的跳转表。
    pub(super) fn lugaru_mode(
        &mut self,
        player: &mut PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> Result<()> {
        if self.hp <= 0 || !party.controller {
            return Ok(());
        }
        let target = self.control.target.is_some();
        self.advance_native_ai_mode_base(target, now)?;
        match self.native_ai_mode.mode {
            0 => self.initialize_native_ai_mode(now)?,
            13..=15 if target => self.change_native_ai_mode(4, now)?,
            4 if !target => self.change_native_ai_mode(13, now)?,
            4 if self.white.is_some() && matches!(self.state, State::Waiting | State::Moving) => {
                if player.runtime.damage.random_value() % 100 < 50 {
                    let peers = party
                        .before
                        .iter()
                        .chain(std::iter::once(&*self))
                        .chain(party.after);
                    if let Some(id) =
                        self.white_candidate(peers, || player.runtime.damage.random_value())
                    {
                        self.cast_white_healing(id, now)?;
                    }
                } else if let Some((id, point)) = self.live_target(player, party, apcs) {
                    let state = std::iter::once(&*player)
                        .chain(party.others.iter().copied())
                        .chain(apcs.iter().map(|a| &a.player))
                        .find(|p| p.runtime.network_identity == Some(id))
                        .map(|p| GetState(&p.runtime.action).native_code())
                        .or_else(|| {
                            party
                                .before
                                .iter()
                                .chain(party.after)
                                .find(|m| m.identity() == id)
                                .map(|m| m.state_packet().state.into())
                        });
                    if state.is_some_and(|s| {
                        self.white_anti_jump(point, s, || player.runtime.damage.random_value())
                    }) {
                        self.switch(
                            State::Attack(self.data.attack_slot(4).context("missing anti jump")?),
                            now,
                        )?;
                    }
                }
            }
            _ => (),
        }
        Ok(())
    }

    /// 854710 只有 +2268 为 3 或 8 的暗咒猫妖执行。树精丛林的普通摆放不会因起身额外飞扑。
    pub(super) fn black_lugaru_counter(
        &mut self,
        player: &mut PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> Result<()> {
        if party.controller
            && self.state == State::Sitting
            && self.hp > 0
            && IsBoss(self.info.monster_type)
            && player.runtime.damage.random_value() % 100 < 50
            && let Some([x, _, _]) = self.enemy_in_rectangle([100, 80], player, party, apcs)
        {
            self.right = self.position()[0] < x;
            self.switch(
                State::Attack(self.data.attack_slot(2).context("missing black counter")?),
                now,
            )?;
        }
        Ok(())
    }
}

impl Battle {
    /// 85EF20 在命中帧重新查找目标。先把目标最大生命的 1/4 和 1/2 各自截断，再按施法者等级插值。
    pub(super) fn resolve_white_healing(&mut self, i: usize, now: i32) -> Result<()> {
        let caster = &mut self.monsters[i];
        let Some(target) = caster.white.as_mut().and_then(|w| w.pending.take()) else {
            return Ok(());
        };
        let data = caster.data.clone();
        let level = i32::from(caster.info.monster_level);
        let [min, max] = data.white_levels.context("missing white levels")?;
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.active() && !m.acknowledged && m.hp > 0 && m.identity() == target)
        else {
            return Ok(());
        };
        let hp = m.max_hp();
        let amount = crate::random::interpolate_range(
            (hp / 4) as f32,
            (hp / 2) as f32,
            level - min,
            max - min,
        ) as i32;
        m.start_healing(
            data.heal.as_deref().context("missing white heal")?,
            amount,
            5000,
            now,
        )?;
        self.monsters[i].request_speech(24, Some(2), false);
        self.monsters[i].native.sounds.push("FOX_CURE");
        Ok(())
    }
}
