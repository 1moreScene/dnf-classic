//! 驯兽师开场召唤和第五攻击对同队沙凡特的命令。
use super::*;
use crate::action::Key;

#[derive(Default)]
pub(super) struct Call {
    count: usize,
    checked: bool,
    start: i32,
    pending: bool,
    pub(super) order: bool,
    contact: Option<(Key, i32)>,
    counter: bool,
    warning: bool,
    mourned: bool,
}

impl Monster {
    /// 8631D0 在 +274 入口记录直接攻击对象。8636E4 仅对投射物另抽冰息反击。
    pub(in crate::dungeon::battle) fn looger_contact(
        &mut self,
        attacker: Key,
        position: [i32; 3],
        projectile: bool,
        now: i32,
        draw: impl FnOnce() -> u32,
    ) {
        let origin = self.position();
        let Some(bones) = &mut self.bones else { return };
        bones.call.contact = Some((attacker, now));
        if projectile && !matches!(self.state, State::Attack(_)) {
            bones.call.warning |= crate::global::motion::GetDistanceObject(position, origin, false) > 50;
            bones.call.counter |=
                ((draw() % 100) as i32) < self.data.looger.as_ref().unwrap().aura.counter;
        }
    }

    /// 8640BF…864175 仅控制席检查，571010(1) 去掉未出场和死亡的席位，每次 +194 至多申请一次。
    pub(in crate::dungeon::battle) fn start_tiger_cast(
        &mut self,
        player: &PlayerCharacter,
        others: &[&PlayerCharacter],
        now: i32,
    ) -> Result<()> {
        let call = &mut self.bones.as_mut().unwrap().call;
        if call.checked || self.hp <= 0 {
            return Ok(());
        }
        let active = std::iter::once(player)
            .chain(others.iter().copied())
            .filter(|p| !p.runtime.hp.dead)
            .count();
        if call.count >= active.saturating_sub(2) {
            call.checked = true;
            return Ok(());
        }
        call.count += 1;
        self.request_speech(24, Some(8), false);
        self.switch(SHOUT, now)
    }

    /// 8654BD…8654D2 在退出 21 时触发。四席第二次 21 也会结束前一次呼唤。
    pub(super) fn on_tiger_cast(&mut self, previous: State, now: i32) {
        let call = &mut self.bones.as_mut().unwrap().call;
        if previous == SHOUT {
            call.pending = !matches!(self.state, State::Knockback(_));
        }
        if self.state == LOOGER_WARNING {
            // 86552F 只响应真实的状态 23，不能把状态 21 的呼唤当作该请求。
            call.start = now;
            self.walking_velocity = [0.; 2];
            self.request_speech(24, Some(6), false);
        } else if self.state == SHOUT {
            call.start = now;
            self.walking_velocity = [0.; 2];
            self.request_speech(24, Some(2), false);
        }
    }

    /// 864346 读整数槽四，在退出状态二十一时创建同队寒冰虎。
    pub(in crate::dungeon::battle) fn finish_tiger_cast(
        &mut self,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        basis: i32,
        now: i32,
    ) -> Result<()> {
        let data = self.data.looger.as_ref().unwrap();
        let duration = if self.state == LOOGER_WARNING { data.warning_time } else { data.cast_time };
        if party.controller
            && matches!(self.state, SHOUT | LOOGER_WARNING)
            && now.wrapping_sub(self.bones.as_ref().unwrap().call.start) > duration
        {
            self.switch(State::Waiting, now)?;
        }
        let call = &mut self.bones.as_mut().unwrap().call;
        let summon = std::mem::take(&mut call.pending);
        if !party.controller {
            return Ok(());
        }
        if !summon {
            return Ok(());
        }
        // 864F60…865031 动态类型为 CNIceTiger 的同队对象超过四只时退出。
        let count = party
            .before
            .iter()
            .chain(party.after.iter())
            .filter(|m| {
                matches!(m.info.monster_index, 1016 | 1017 | 10000 | 50086 | 60111)
                    && m.team() == self.team()
                    && m.active()
            })
            .count();
        if count > 4 {
            return Ok(());
        }
        let [x, y, _] = self.position();
        if let Some(pos) = self.summon_position(map, [x + if self.right { 150 } else { -150 }, y]) {
            self.tiger_effects(pos, now)?;
            self.queue_native_summon(1016, basis.try_into()?, false, pos)?;
        }
        Ok(())
    }

    /// 8645F0 在 4A6830 的实际落点绘制两层，8650D4 提交直接召唤。
    pub(in crate::dungeon::battle) fn tiger_effects(
        &mut self,
        pos: [i32; 3],
        now: i32,
    ) -> Result<()> {
        self.native.sounds.push("LOOGER_SUMMON");
        for (clip, dy) in self
            .data
            .looger
            .as_ref()
            .unwrap()
            .summoning
            .iter()
            .zip([1, -1])
        {
            // 864699 先在 Y 加一处绘制 Magic，864736 在另一侧绘制 AuraObject。
            let pos = [pos[0], pos[1] + dy, pos[2]];
            self.objects
                .effects
                .push(clip.CreateDrawOnlyObject(now, pos, self.right)?);
        }
        Ok(())
    }

    /// 8650F4 和 86510D 使用当前副本等级和同一队伍；16h 不携带召唤阵。
    pub(in crate::dungeon::battle) fn permits_tiger(
        &self,
        p: &dnf_protocol::peer::SummonPacket,
        basis: i32,
    ) -> bool {
        let [row] = p.monsters.as_slice() else {
            return false;
        };
        let Ok(mut expected) = crate::passive_object::native_summon_packet(
            self.identity(),
            1016,
            self.team(),
            basis as u8,
            row.position.map(i32::from),
            row.direction != 0,
            0,
            0,
        ) else {
            return false;
        };
        expected.monsters[0].identity = row.identity;
        !self.acknowledged && row.position[2] == 0 && *p == expected
    }
}

impl Battle {
    /// 8629D0 从同队找沙凡特。先转发 +274 的目标与属性，再处理 8641A6、8656F8 的攻击命令。
    pub(in crate::dungeon::battle) fn order_shavante(
        &mut self,
        index: usize,
        controller: bool,
        now: i32,
    ) -> Result<()> {
        let (before, rest) = self.monsters.split_at_mut(index);
        let (m, after) = rest.split_first_mut().unwrap();
        let call = &mut m.bones.as_mut().unwrap().call;
        if matches!(m.state, State::Waiting | State::Moving) && std::mem::take(&mut call.warning) {
            m.request_speech(24, Some(7), false);
        }
        let call = &mut m.bones.as_mut().unwrap().call;
        let contact = call.contact.take();
        let counter = std::mem::take(&mut call.counter);
        let order = std::mem::take(&mut call.order);
        let team = m.team();
        let Some(tiger) = before.iter_mut().chain(after).find(|t| {
            matches!(t.info.monster_index, 1017 | 50086) && t.team() == team && t.active()
        }) else {
            return Ok(());
        };
        if tiger.hp <= 0 {
            // 864294…8642C1 只响应一次沙凡特状态五。
            if tiger.state_packet().state == 5 && !m.bones.as_ref().unwrap().call.mourned {
                m.bones.as_mut().unwrap().call.mourned = true;
                m.request_speech(24, Some(4), false);
            }
            return Ok(());
        }
        if let Some((target, time)) = contact {
            tiger.assign_ai_target(Some(target), time, false);
            let aura = &m.data.looger.as_ref().unwrap().aura;
            let field = &m.bones.as_ref().unwrap().buff.master;
            if !field
                .as_ref()
                .is_some_and(|(_, a)| a.supplies(tiger.identity(), &aura.contact))
            {
                tiger.attach_source_change(m.identity(), &aura.contact, aura.duration, time);
            }
        }
        if !controller || m.hp <= 0 {
            return Ok(());
        }
        if counter {
            m.start_native_slot(5, now)?;
        }
        let pending = std::mem::take(&mut m.bones.as_mut().unwrap().call.order);
        if order || pending {
            tiger.start_native_slot(8, now)?;
        }
        Ok(())
    }
}
