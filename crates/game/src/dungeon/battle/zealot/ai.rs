//! CNZealot 的派生思考和 16h 召唤。原对象的 +60C 与通常攻击不共用时钟。
use super::*;
use dnf_protocol::peer::SummonPacket;

impl Monster {
    /// 832CD0 先走 50B180，再按 832DB0 和 832DC8 读取新模式。
    pub(in crate::dungeon::battle) fn zealot_mode(
        &mut self,
        party: &PartyFrame<'_>,
        now: i32,
        mut roll: impl FnMut() -> u32,
    ) -> Result<()> {
        if !believer(self.info.monster_index) || !self.native_ai_mode_due(now) || self.hp <= 0 {
            return Ok(());
        }
        let target = self.control.target.is_some();
        self.advance_pursuit_mode(target, now, 1, &mut roll)?;
        if !matches!(self.state, State::Waiting | State::Moving) {
            return Ok(());
        }
        let id = self.info.monster_index;
        let peers = party
            .before
            .iter()
            .chain(party.after)
            .filter(|m| m.active() && !m.acknowledged && m.hp > 0);
        let ritual = if can_sacrifice(id) {
            // 832E30 不要求 +2430 非空。屏障或狂暴任一存在都会阻止牺牲。
            (self.low_health_condition()
                && !self.native.berserk
                && self.native.barrier == 0
                && roll() % 300 < 5)
                .then_some(Ritual::Sacrifice)
        } else if matches!(id, 263 | 55008) {
            // 834970 把视野内 HP 最低的同队载具写到 +242C，和普通召唤来源共用跟随模式。
            // 835180 独立按登记顺序找范围内第一辆可以修理的车。
            let vehicles =
                peers.filter(|m| m.team() == self.team() && vehicle::vehicle(m.info.monster_index));
            let follow = vehicles
                .clone()
                .filter(|m| self.sees(m.position()))
                .min_by_key(|m| m.hp)
                .map(Monster::identity);
            let repair = if self.native.repairs < 3
                && now.wrapping_sub(self.created) >= self.native.last_repair.saturating_add(7000)
            {
                vehicles
                    .into_iter()
                    .find(|v| {
                        crate::global::motion::GetDistanceObject(self.position(), v.position(), false) <= 100
                            && f64::from(v.hp as f32) <= f64::from(v.max_hp()) * f64::from(0.3_f32)
                    })
                    .map(|v| Ritual::Repair(v.identity()))
            } else {
                None
            };
            self.native.follow = follow;
            repair
        } else if target
            && self.native_ai_mode.mode != 25
            && (native_rtti::zealot_father(id) || native_rtti::zealot_pope(id))
        {
            let pope = native_rtti::zealot_pope(id);
            // 835350 统计的是 +37C 指回本施法者的活动对象，先抽签再查上限。
            if matches!(self.condition, Some([0, _] | [2, 0]))
                && self.native.casts < 3
                && roll() % 300 < 20
                && peers
                    .clone()
                    .filter(|m| m.source() == Some(self.identity()))
                    .take(2)
                    .count()
                    < 2
            {
                Some(Ritual::Summon)
            } else if matches!(self.condition, Some([0, _] | [2, 1]))
                && self.native.assists < 3
                && roll() % 300 < 20
            {
                // 8355FA 和 83560E 只排除本次要施加的效果，83561D 还须通过 +46C。
                peers
                    .filter(|m| matches!(m.info.monster_index, 260 | 263 | 55008 | 264))
                    .find(|m| {
                        (if pope {
                            !m.native.berserk
                        } else {
                            m.native.barrier == 0
                        }) && self.sees(m.position())
                    })
                    .map(|m| {
                        if pope {
                            Ritual::Berserk(m.identity())
                        } else {
                            Ritual::Barrier(m.identity())
                        }
                    })
            } else {
                None
            }
        } else {
            None
        };
        if let Some(r) = ritual
            && self
                .data
                .native
                .as_ref()
                .is_some_and(|n| n.extra.contains_key(&r.motion()))
        {
            self.switch(State::Ritual(r), now)?;
        }
        Ok(())
    }

    /// 83444A 从 MOB 的 +3044 读精灵编号，等级取召唤者自身。
    pub(in crate::dungeon::battle) fn spirit_child(&self) -> Option<(u16, u8, u8)> {
        let id = self.info.monster_index;
        if !native_rtti::zealot_father(id) && !native_rtti::zealot_pope(id) {
            return None;
        }
        let child = self.data.native.as_ref()?.parameter?.try_into().ok()?;
        // 83447B 的元素值是 48024 正文首字节，动作二本身不传入最终 16h。
        let element = match child {
            600 => 2,
            601 => 1,
            602 => 3,
            603 => 4,
            _ => return None,
        };
        Some((child, self.info.monster_level, element))
    }

    /// 15h 在结束站立通知前后均可到达，同一次祈祷只建立一个法阵。
    pub(in crate::dungeon::battle) fn accepts_spirit_circle(&self) -> bool {
        !self.native.summoned
            && self.native.spirit_circle.is_none()
            && (self.state == State::Ritual(Ritual::Summon) || self.native.summon_finished)
    }

    /// 4FAD5C 每次 +2DC 只写一行。普通施法只有一行，8337E0 牺牲至多三次。
    pub(in crate::dungeon::battle) fn register_zealot_summon(&mut self) {
        if self.native.sacrifice {
            self.native.sacrifice_rows += 1;
            self.native.summoned = self.native.sacrifice_rows == 3;
        } else {
            self.native.summoned = true;
            self.native.spirit_circle = None;
            self.native.summon_finished = false;
        }
    }

    /// 普通施法可先到 16h，牺牲则等 835146 的状态五参数五。频道 38 可能比同一死亡的 16h 更早送达。
    pub(in crate::dungeon::battle) fn permits_zealot_summon(&self, packet: &SummonPacket) -> bool {
        let [m] = packet.monsters.as_slice() else {
            return false;
        };
        if self.native.summoned
            || packet.channel
            || m.level != self.info.monster_level
            || m.parameters.is_some()
            || m.field_2d50 != 0
            || m.factory_argument != 0
            || m.direction > 1
        {
            return false;
        }
        if can_sacrifice(self.info.monster_index) {
            let [x, y, z] = self.position();
            let [a, b, c] = m.position.map(i32::from);
            self.native.sacrifice
                && self.native.sacrifice_rows < 3
                && self.hp == 0
                && self.death.as_ref().is_some_and(|d| d.action == 5)
                && packet.inherited == self.inheritance()
                && (-20..20).contains(&(a - x))
                && (-10..10).contains(&(b - y))
                && c == z + 20
                && matches!(m.index, 250 | 252)
                && summon::valid_starfish_launch(m)
        } else {
            !self.acknowledged
                && packet.inherited == self.inheritance()
                && self
                    .spirit_child()
                    .is_some_and(|(id, lv, _)| (id, lv) == (m.index, m.level))
                && m.action == 0
                && m.data.is_empty()
                && self.native.spirit_circle == Some((m.position, m.direction != 0))
        }
    }
}
