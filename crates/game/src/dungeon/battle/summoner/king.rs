//! 7F3840、7F3940、7F4620。精灵王的计数、原槽选择及被吸收精灵的状态 22。
use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::ProcAnimation;
use super::super::*;
use crate::character::equipment_effects::Restore;

#[derive(Default)]
pub(in crate::dungeon::battle) struct King {
    used: [i32; 2],
    enabled: [bool; 2],
    own: i32,
    nearest: Option<[u16; 2]>,
    measured: bool,
    pending: bool,
    accepted: bool,
}

impl Monster {
    /// 7F3940 两个调用实参都未参与循环。+16C→4BB110 比较控制者，+1D0 单独比较队伍。
    pub(in crate::dungeon::battle) fn measure_spirits(&mut self, party: &PartyFrame<'_>) {
        let Some(s) = self
            .data
            .summon_skill
            .as_ref()
            .and_then(|s| s.support.as_ref())
        else {
            return;
        };
        let mut own = 0;
        let mut closest = None;
        let mut best = 99999;
        for m in party.before.iter().chain(party.after) {
            if m.acknowledged
                || m.hp <= 0
                || m.team() != self.team()
                || !native_rtti::spirit(m.info.monster_index)
            {
                continue;
            }
            own += i32::from(m.master() == self.master());
            // 7F3907 传一，等距时保留先登记的对象。7F47D8 在选出以后才检查距离。
            let distance = crate::global::motion::GetDistanceObject(self.position(), m.position(), true);
            if distance < best {
                best = distance;
                closest = Some(m.identity())
            }
        }
        let low =
            f64::from(self.hp as f32) <= f64::from(self.max_hp() as f32) * f64::from(0.15_f32);
        let king = self.native.king.get_or_insert_with(Default::default);
        king.own = own;
        king.nearest = closest.filter(|_| best <= 100);
        king.measured = true;
        if matches!(self.state, State::Waiting | State::Moving) {
            king.enabled = [
                own != 0 && king.used[0] < s.ints[19],
                own != 0 && king.used[1] < s.ints[20] && low,
            ];
            for (slot, enabled) in [3, 4].into_iter().zip(king.enabled) {
                if let Some(i) = self.data.attack_slot(slot) {
                    self.attack_timers[i].set_enabled(enabled);
                }
            }
        }
    }

    /// 7F3DFE 仅状态零重写两个开关，单独保留各自已开始的公共冷却。
    pub(in crate::dungeon::battle) fn king_slot_enabled(&self, slot: usize) -> bool {
        self.native
            .king
            .as_ref()
            .is_none_or(|k| !matches!(slot, 3 | 4) || k.enabled[slot - 3])
    }

    /// 7F47DD 在进入 50EF20 前直接改写攻击参数，原槽三仍使用光环自己的动作和冷却。
    pub(in crate::dungeon::battle) fn king_state(&self, state: State) -> State {
        if let State::Attack(i) = state
            && self.data.skills[i].index == 4
            && self
                .native
                .king
                .as_ref()
                .is_some_and(|k| k.measured && k.nearest.is_none())
            && let Some(j) = self.data.attack_slot(3)
        {
            return State::Attack(j);
        }
        state
    }

    /// 入态只登记一次。接收端等待另一只精灵的 05，不能靠本地距离自行触发吞噬。
    pub(in crate::dungeon::battle) fn arm_king(&mut self, state: State, received: bool) {
        let king = self.native.king.get_or_insert_with(Default::default);
        king.pending = false;
        king.accepted = false;
        if let State::Attack(i) = state {
            let slot = self.data.skills[i].index;
            if matches!(slot, 3 | 4) {
                king.used[slot - 3] += 1;
            }
            king.pending = !received && matches!(slot, 0 | 4);
        }
    }

    /// 7F4812 与 7F4E97 同为四项百分比。前者以同控制者精灵数相乘，后者固定并另附持续回复。
    fn king_change(&mut self, absorb: bool, now: i32) -> Result<()> {
        let Some(s) = self
            .data
            .summon_skill
            .as_ref()
            .and_then(|s| s.support.as_ref())
        else {
            return Ok(());
        };
        let col = if absorb { 9 } else { 0 };
        let factor = if absorb {
            1
        } else {
            self.native.king.as_ref().unwrap().own
        };
        let changes = [stat::STRENGTH, stat::VITALITY, stat::ATTACK_SPEED, stat::MOVE_SPEED]
            .into_iter()
            .enumerate()
            .map(|(i, kind)| crate::global::status::CreateChangeStatus(
                kind,
                true,
                (s.ints[i + col] * factor) as f32,
            ))
            .collect();
        let duration = if absorb { s.ints[14] } else { 0 };
        if absorb {
            let amount = crate::numeric::truncate_i32(f64::from(
                self.max_hp() as f32 * (s.ints[13] as f32 * 0.01),
            ));
            self.sync
                .delayed
                .push((Restore::new(true, false, amount, 0, 1000, now), None));
            Self::attach_layer_at_speed(
                &mut self.attached,
                &self.data.attack_motion.extra[&1],
                100,
                [0; 2],
                now,
                self.animation.speed_percent,
            )?;
        }
        self.replace_self_change(changes, duration, now);
        Ok(())
    }

    /// 82B8D8 清平面两轴并关闭受击，82B95C 以精灵王为中心分开两侧。保留受体原 Z 和正在播放的 ANI。
    fn enter_absorption(&mut self, king: &Monster, now: i32, received: bool) -> Result<()> {
        let [x, y, _] = king.position();
        let [old, _, z] = self.position();
        self.walking_velocity = [0.; 2];
        self.act_movement = None;
        self.reaction.clear();
        self.attack_motion.axes = None;
        self.ador.decoy.packet_target = Some(king.identity());
        self.ador.decoy.absorbed = Some(now);
        self.set_attack_position([x + if old < x { -70 } else { 70 }, y, z]);
        self.switch(State::Spirit(22), now)?;
        self.state_changed = !received;
        // 7F50A4 的动画槽来自精灵王，+104 却挂在受体。原 4A8E70 只在控制端执行。
        if !received {
            Self::attach_layer_at_speed(
                &mut self.attached,
                &king.data.attack_motion.extra[&2],
                100,
                [0; 2],
                now,
                self.animation.speed_percent,
            )?;
        }
        Ok(())
    }

    /// 826D44、826D6C 对主体和附层以同一时间设置 AD7F30 的模式五和白色叠画。
    pub fn absorption_overlay(&self) -> Option<(i16, [u8; 4])> {
        if self.state != State::Spirit(22) {
            return None;
        }
        let start = self.ador.decoy.absorbed?;
        let elapsed = self
            .last
            .unwrap_or(start)
            .wrapping_sub(start)
            .clamp(0, 1500);
        let alpha = crate::random::interpolate_range(0., 255., elapsed, 1500);
        Some((5, [255, 255, 255, alpha as u8]))
    }

    /// 826DED→50B870 对非地图精灵直接请求移除，未进入状态五或十三，不派发死亡与献祭攻击。
    pub(in crate::dungeon::battle) fn advance_absorption(
        &mut self,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        if party.controller
            && self
                .ador
                .decoy
                .absorbed
                .is_some_and(|start| now.wrapping_sub(start) >= 1500)
        {
            if self.is_map_monster() {
                return self.request_act_destroy(now);
            }
            self.retire_immediately(now)?;
            if !party.others.is_empty() {
                party
                    .summons
                    .removed
                    .push(dnf_protocol::peer::ObjectMessage::Destroy(self.identity()).message()?);
            }
            return Ok(());
        }
        ProcAnimation(&mut self.animation, now)?;
        self.advance_layers(&[], now)
    }
}

impl Battle {
    /// 7F4DE1 从精灵王发出受体的 +2A0(22)，4FC5B0 要求受体也由当前席位控制。
    pub(in crate::dungeon::battle) fn resolve_king_skill(
        &mut self,
        i: usize,
        now: i32,
    ) -> Result<()> {
        let (before, rest) = self.monsters.split_at_mut(i);
        let (m, after) = rest.split_first_mut().unwrap();
        let State::Attack(slot) = m.state else {
            return Ok(());
        };
        let Some(k) = m.native.king.as_mut() else {
            return Ok(());
        };
        if !std::mem::take(&mut k.pending) {
            return Ok(());
        }
        if m.data.skills[slot].index == 0 {
            return m.king_change(false, now);
        }
        let Some(near) = k.nearest else {
            if let Some(j) = m.data.attack_slot(3) {
                k.used[1] -= 1;
                m.switch(State::Attack(j), now)?;
            }
            return Ok(());
        };
        let Some(target) = before
            .iter_mut()
            .chain(after)
            .find(|s| s.identity() == near && s.hp > 0 && !s.acknowledged)
        else {
            return Ok(());
        };
        if target.master() == m.master() && target.state != State::Spirit(22) {
            target.enter_absorption(m, now, false)?;
        }
        m.king_change(true, now)
    }

    /// 状态 22 仍须通过原精灵和精灵王的控制席、队伍、实体存活和槽四验证。一次动作仅承接一个 05。
    pub(in crate::dungeon::battle) fn receive_absorption(
        &mut self,
        sender: u16,
        i: usize,
        args: &[i32],
    ) -> Result<bool> {
        let [a, b] = *args else { return Ok(false) };
        let (Ok(a), Ok(b)) = (u16::try_from(a), u16::try_from(b)) else {
            return Ok(false);
        };
        let (before, rest) = self.monsters.split_at_mut(i);
        let (m, after) = rest.split_first_mut().unwrap();
        if sender == self.roster.local
            || m.master() != Some(sender)
            || m.acknowledged
            || m.hp <= 0
            || m.state == State::Spirit(22)
        {
            return Ok(false);
        }
        let Some(king) = before.iter_mut().chain(after).find(|s| {
            s.identity() == [a, b]
                && s.info.monster_index == 904
                && s.master() == Some(sender)
                && s.team() == m.team()
                && !s.acknowledged
                && s.hp > 0
                && matches!(s.state,State::Attack(j) if s.data.skills[j].index==4)
                && s.native.king.as_ref().is_some_and(|k| !k.accepted)
        }) else {
            return Ok(false);
        };
        m.enter_absorption(king, m.last.unwrap_or(m.created), true)?;
        king.native.king.as_mut().unwrap().accepted = true;
        Ok(true)
    }
}
