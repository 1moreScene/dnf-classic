//! 8303B0 → 830BF0 的追击对象与 82F44E 的吞噬结算。
use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::IsEnd;
use super::*;
use crate::action::Key;

#[derive(Default)]
pub(super) struct Devourer {
    prey: Option<[u16; 2]>,
    /// +3040 是追踪目标，82FF50 的 17 取实际碰撞者。只在同一轮扑击内接受异席 13。
    pub(super) contact: Option<[u16; 2]>,
    notify: bool,
    completed: bool,
    consume: Option<[u16; 2]>,
}

/// 82D1C0、82EA90 都只接收这四种教徒。
pub(in crate::dungeon::battle) fn edible(index: u16) -> bool {
    matches!(index, 260 | 263 | 55008 | 264)
}

impl Monster {
    /// 82E8C0 和 82E6F0 改写原槽可用位。已选择的同队目标不能被普通仇恨覆盖。
    fn set_prey(&mut self, id: Option<[u16; 2]>, now: i32, notify: bool) -> Result<()> {
        let dev = self.starfish.devourer.as_mut().unwrap();
        dev.prey = id;
        dev.notify = notify;
        self.assign_ai_target(id.map(Key::Monster), now, false);
        for (i, skill) in self.data.skills.iter().enumerate() {
            if skill.index <= 3 {
                self.attack_timers[i].set_enabled((skill.index == 2) == id.is_some());
            }
        }
        if id.is_some() {
            self.change_native_ai_mode(5, now)?;
            self.switch(State::Waiting, now)?;
        }
        Ok(())
    }

    /// 82F1AD 只接受状态九。分席时受体的 0C 可先于施术者末帧，只保留尚未确认的同一绑定。
    fn bound_to(&self, source: [u16; 2]) -> bool {
        !self.acknowledged
            && self.starfish.captor == Some(source)
            && ((self.hp > 0 && self.state == State::Held)
                || (self.hp == 0 && self.sync.pending_death.is_some() && self.state == State::Down))
    }

    /// 830B80 在对象离场时复原原攻击表。
    pub(in crate::dungeon::battle) fn tracking_prey(
        &mut self,
        party: &PartyFrame<'_>,
        now: i32,
    ) -> Result<bool> {
        let Some(id) = self.starfish.devourer.as_ref().and_then(|d| d.prey) else {
            return Ok(false);
        };
        if let Some(target) = self.bite_target()
            && party
                .before
                .iter()
                .chain(party.after)
                .any(|m| m.identity() == target && m.bound_to(self.identity()))
        {
            return Ok(true);
        }
        if party
            .before
            .iter()
            .chain(party.after)
            .any(|m| m.identity() == id && m.active() && !m.acknowledged && m.hp > 0)
        {
            if self.control.target != Some(Key::Monster(id)) {
                self.assign_ai_target(Some(Key::Monster(id)), now, false);
            }
            return Ok(true);
        }
        self.set_prey(None, now, false)?;
        Ok(false)
    }

    /// 8303B0 在剩余生命不超过三成时选取对象表首个可见教徒，每只吞噬者只能成功一次。
    pub(in crate::dungeon::battle) fn devourer_target(
        &mut self,
        party: &PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        let Some(dev) = &self.starfish.devourer else {
            return Ok(());
        };
        if !party.controller
            || dev.prey.is_some()
            || dev.completed
            || f64::from(self.hp) > f64::from(self.max_hp()) * f64::from(0.3_f32)
        {
            return Ok(());
        }
        if let Some(m) = party.before.iter().chain(party.after).find(|m| {
            edible(m.info.monster_index)
                && m.active()
                && m.hp > 0
                && !m.acknowledged
                && self.sees_ally(m)
        }) {
            self.set_prey(Some(m.identity()), now, true)?;
        }
        Ok(())
    }

    /// 初次选择和换主后的完整基准先发送十九，平时不随普通 04 重发。
    pub(in crate::dungeon::battle) fn take_prey_state(
        &mut self,
        resume: bool,
    ) -> Option<SetStatePacket> {
        let dev = self.starfish.devourer.as_mut()?;
        if !std::mem::take(&mut dev.notify) && !resume {
            return None;
        }
        let id = dev.prey?;
        let [network_id, object_id] = self.identity();
        Some(SetStatePacket {
            network_id,
            object_id,
            state: 19,
            arguments: id.map(i32::from).into(),
        })
    }

    /// 82D879 取教徒的头部，82D908 对其它受体改用 +F0 读取的高度。
    fn bind_prey(&mut self, target: &mut Monster, now: i32) -> Result<()> {
        self.start_bite(target.identity(), now)?;
        self.native.sounds.push("ZGM_ATTACK");
        self.native.sounds.push("HOLD");
        let [x, y, z] = target.position();
        let (dx, dz) = if edible(target.info.monster_index) {
            (if self.right { -11 } else { 11 }, 60)
        } else {
            (0, target.hit_height())
        };
        self.set_attack_position([x + dx, y + 1, z + dz]);
        target.right = !self.right;
        target.starfish.captor = Some(self.identity());
        target.switch(State::Held, now)
    }

    /// 82FF50 在友方命中后检查可抓取状态。未命中或已被抓取不能启动恢复。
    pub(in crate::dungeon::battle) fn devourer_contact(
        &mut self,
        target: &mut Monster,
        controller: bool,
        now: i32,
    ) -> Result<bool> {
        if self.starfish.devourer.is_none()
            || !self.starfish_slot(2)
            || self.bite_packet().is_some()
            || !target.eligible_for_grab()
            || target.state == State::Held
            || target.position()[2] > 0
            || target.starfish.captor.is_some()
        {
            return Ok(false);
        }
        let dev = self.starfish.devourer.as_mut().unwrap();
        if dev.prey.is_none() || dev.completed || dev.contact.is_some() {
            return Ok(false);
        }
        if !controller {
            dev.contact = Some(target.identity());
            return Ok(false);
        }
        self.bind_prey(target, now)?;
        Ok(true)
    }

    /// 状态十七被打断或攻击者退场时，解除对应受体的状态九，保留其余约束。
    pub(in crate::dungeon::battle) fn check_captor(&mut self, party: &PartyFrame<'_>) {
        if let Some(id) = self.starfish.captor
            && (!self.bound_to(id)
                || !party.before.iter().chain(party.after).any(|m| {
                    m.identity() == id
                        && m.bite_target() == Some(self.identity())
                        && m.hp > 0
                        && !m.acknowledged
                }))
        {
            self.starfish.captor = None;
        }
    }

    /// 82F3BA 受体为 IRDMonster，不能走角色 13 撕咬路径。受体提前消失时直接松口。
    pub(in crate::dungeon::battle) fn devourer_bite(
        &mut self,
        party: &PartyFrame<'_>,
        now: i32,
        target: [u16; 2],
    ) -> Result<bool> {
        let bound = party
            .before
            .iter()
            .chain(party.after)
            .find(|m| m.identity() == target && m.bound_to(self.identity()));
        if bound.is_some_and(|t| edible(t.info.monster_index))
            && IsEnd(&self.animation)
            && !self.starfish.devourer.as_ref().unwrap().completed
        {
            self.starfish.devourer.as_mut().unwrap().consume = Some(target);
            self.native.sounds.push("ZGM_ATTACH");
        }
        if party.controller && (bound.is_none() || IsEnd(&self.animation)) {
            self.release_bite(now)?;
        }
        Ok(true)
    }
}

impl Battle {
    /// 82F44E 置受体生命为零，472690 恢复本体缺失生命。各自的控制席才发表 HP。
    pub(super) fn resolve_devourer(&mut self, i: usize, now: i32, _controller: bool) -> Result<()> {
        let local = self.local_actor();
        let m = &mut self.monsters[i];
        let dev = m.starfish.devourer.as_mut().unwrap();
        let Some(id) = dev.consume.take() else {
            return Ok(());
        };
        if dev.completed || dev.prey.is_none() || m.hp <= 0 || m.acknowledged {
            return Ok(());
        }
        let source = m.identity();
        // 受体可能排在攻击者前面。先收到 0C 时仍应完成同一次 18 的施术者恢复。
        let Some(prey) = self
            .monsters
            .iter_mut()
            .find(|p| p.identity() == id && p.bound_to(source) && edible(p.info.monster_index))
        else {
            return Ok(());
        };
        prey.starfish.devoured = true;
        if prey.master() == Some(local) {
            prey.assign_act_hp(0, now)?;
        }
        prey.starfish.captor = None;
        let m = &mut self.monsters[i];
        let data = Arc::clone(&m.data);
        m.start_healing(
            data.attack_motion.devourer_heal.as_ref().unwrap(),
            m.max_hp() - m.hp,
            500,
            now,
        )?;
        *m.native_multipliers.entry(stat::MOVE_SPEED).or_insert(1.) += 0.5;
        m.starfish.devourer.as_mut().unwrap().completed = true;
        m.set_prey(None, now, false)?;
        Ok(())
    }

    /// 830BF0 的 19 只追击教徒。17 还允许本轮 13 已验证的实际拦截者。
    pub(in crate::dungeon::battle) fn receive_prey_state(
        &mut self,
        sender: u16,
        i: usize,
        p: &SetStatePacket,
    ) -> Result<bool> {
        let m = &self.monsters[i];
        let dev = m.starfish.devourer.as_ref().unwrap();
        if sender == self.roster.local || m.master() != Some(sender) || m.acknowledged || m.hp <= 0
        {
            return Ok(false);
        }
        let now = m.last.unwrap_or(m.created);
        // 18 可能先于本席末帧。受体在本席时不能漏掉 82F44E，另一端已结算则不再恢复一次。
        if p.state == 18 && p.arguments.is_empty() {
            if m.sync.resuming && m.bite_packet().is_some_and(|(state, _)| state == 18) {
                self.monsters[i].sync.resuming = false;
                return Ok(true);
            }
            let Some(id) = m.bite_target() else {
                return Ok(false);
            };
            if !dev.completed && dev.prey.is_some() {
                self.monsters[i].starfish.devourer.as_mut().unwrap().consume = Some(id);
                self.resolve_devourer(i, now, false)?;
            }
            self.monsters[i].release_bite(now)?;
            return Ok(true);
        }
        if dev.completed {
            return Ok(false);
        }
        let &[a, b] = p.arguments.as_slice() else {
            return Ok(false);
        };
        let (Ok(a), Ok(b)) = (u16::try_from(a), u16::try_from(b)) else {
            return Ok(false);
        };
        let id = [a, b];
        let Some(j) = self.monsters.iter().position(|t| {
            t.active()
                && t.hp > 0
                && !t.acknowledged
                && t.identity() == id
                && t.team() == m.team()
                && (p.state == 17 || edible(t.info.monster_index))
        }) else {
            return Ok(false);
        };
        if m.sync.resuming {
            if p.state == 19 && dev.prey == Some(id) {
                return Ok(true);
            }
            if p.state == 17 && m.bite_target() == Some(id) {
                self.monsters[i].sync.resuming = false;
                return Ok(true);
            }
        }
        match p.state {
            19 if dev.prey.is_none() => self.monsters[i].set_prey(Some(id), now, false)?,
            17 if dev.prey.is_some()
                && dev.contact.or(dev.prey) == Some(id)
                && m.bite_packet().is_none()
                && self.monsters[j].starfish.captor.is_none() =>
            {
                let [source, target] = self.monsters.get_disjoint_mut([i, j])?;
                let slot = source
                    .data
                    .attack_slot(2)
                    .context("missing Devourer attack")?;
                if !source.starfish_slot(2) {
                    source.switch(State::Attack(slot), now)?;
                }
                source.bind_prey(target, now)?;
                source.sync.resuming = false;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
