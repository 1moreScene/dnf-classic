//! 84BFD0 和 852400 的发令、1Dh/0Dh 接收及两端共用的台词和提示音。
use super::*;
use crate::passive_object::native_rtti;
use dnf_protocol::peer::MonsterMessagePacket;

impl Monster {
    /// 84C1C0、8527F0 在 507A00 返回后另抽一次，命中时优先取受击前保存的 +2434。
    pub(super) fn kinol_hit_command(&mut self, roll: &mut impl FnMut() -> u32) {
        let chance = match native_rtti::ai_mode_callback(self.info.monster_index) {
            0x84C430 => self.native_ai_mode.kinol_command_chance.unwrap_or(10),
            0x852A00 => 30,
            _ => return,
        };
        if roll() % 100 < chance {
            self.queue_kinol_command(true);
        }
    }

    /// 84BFE4 仍要求已有目标。将发令当时的双标识交给房间的通知队列。
    pub(in crate::dungeon::battle) fn queue_kinol_command(&mut self, hit: bool) {
        let Some(current) = self.control.target else {
            return;
        };
        let target = if hit {
            self.control.recent_attacker.unwrap_or(current)
        } else {
            current
        };
        if let Key::Character(id) | Key::Monster(id) = target {
            self.control.alerts.push(Alert::Kinol(id));
        }
    }

    /// 84C430 在模式 4 独立抽取命令和冲锋，模式 5 超过三秒与进入攻击共用收尾。
    pub(in crate::dungeon::battle) fn advance_kinol_mode(
        &mut self,
        now: i32,
        mut draw: impl FnMut() -> u32,
    ) -> Result<()> {
        let target = self.control.target.is_some();
        self.advance_native_ai_mode_base(target, now)?;
        match (self.native_ai_mode.mode, target) {
            (0, _) => self.initialize_native_ai_mode(now)?,
            (4 | 5, false) => self.change_native_ai_mode(13, now)?,
            (13..=15, true) => self.change_native_ai_mode(4, now)?,
            (4, true) => {
                if draw() % 100 < self.native_ai_mode.kinol_command_chance.unwrap_or(10) / 2 {
                    self.queue_kinol_command(false);
                }
                // 43002 的 +6F0 是空回调，其余十夫长执行 84C200。
                if draw() % 100 < 10 && self.info.monster_index != 43002 {
                    self.change_native_ai_mode(5, now)?;
                    self.kinol_rate(true);
                    if draw() % 100 < 30 {
                        self.native.sounds.push("GOBLIN_SCARED");
                    }
                }
            }
            (5, true)
                if self.native_ai_mode.kinol_charge
                    && now.wrapping_sub(self.native_ai_mode.entered) > 3000 =>
            {
                self.finish_kinol_charge(false, now)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// 84C570 只有状态 8 请求下标 7。84C280 在 +46C 看得见目标时另请求下标 8。
    pub(in crate::dungeon::battle) fn finish_kinol_charge(
        &mut self,
        attack: bool,
        now: i32,
    ) -> Result<()> {
        if attack {
            self.request_speech(24, Some(7), true);
        }
        let target = self
            .vapor
            .scene
            .iter()
            .find(|c| Some(c.key) == self.control.target && c.alive && self.sees(c.position));
        if let Some(goal) = target.map(|c| c.position) {
            self.request_speech(24, Some(8), true);
            self.retreat_from(goal, now)?;
        } else {
            self.change_native_ai_mode(13, now)?;
        }
        self.kinol_rate(false);
        Ok(())
    }
}

impl Battle {
    /// 84C0C3、8524FF 取登记顺序中首个可见的同队 CNGoblinGoblin，正文携带两对 WORD。
    pub(super) fn dispatch_kinol(
        &mut self,
        i: usize,
        target: [u16; 2],
        player: &PlayerCharacter,
        others: &[&PlayerCharacter],
        multiplayer: bool,
        now: i32,
    ) -> Result<()> {
        let source = &self.monsters[i];
        let receiver = self
            .monsters
            .iter()
            .filter(|m| {
                native_rtti::goblin_goblin(m.info.monster_index)
                    && !m.acknowledged
                    && m.hp > 0
                    && m.active()
                    && m.native_ai_mode.mode != 7
                    && source.sees_ally(m)
            })
            .min_by_key(|m| {
                source
                    .target_order
                    .get(&Key::Monster(m.identity()))
                    .copied()
                    .unwrap_or(usize::MAX)
            });
        let Some(m) = receiver else { return Ok(()) };
        let p = MonsterMessagePacket {
            object: source.identity(),
            controller: self.roster.local,
            command: 0x0d,
            arguments: m
                .identity()
                .into_iter()
                .chain(target)
                .map(i32::from)
                .collect(),
        };
        if self.accept_kinol(&p, player, others, now)? && multiplayer {
            self.summons.created.push(p.message()?);
        }
        Ok(())
    }

    /// 84BAD0、8522C0 先核对两个对象再通知。848E7A 设置受令者目标，原 +4 的空实现只留发令者表现。
    pub(in crate::dungeon::battle) fn accept_kinol(
        &mut self,
        p: &MonsterMessagePacket,
        player: &PlayerCharacter,
        others: &[&PlayerCharacter],
        now: i32,
    ) -> Result<bool> {
        let [a, b, c, d] = p.arguments[..] else {
            return Ok(false);
        };
        let [Ok(a), Ok(b), Ok(c), Ok(d)] = [a, b, c, d].map(u16::try_from) else {
            return Ok(false);
        };
        let Some(i) = self.monsters.iter().position(|m| {
            m.identity() == p.object
                && m.master() == Some(p.controller)
                && m.hp > 0
                && !m.acknowledged
                && matches!(
                    native_rtti::ai_mode_callback(m.info.monster_index),
                    0x84C430 | 0x84C630 | 0x852A00
                )
        }) else {
            return Ok(false);
        };
        let Some(key) = self
            .alert_target([c, d], player, others)
            .filter(|t| t.alive())
            .and_then(Target::key)
        else {
            return Ok(false);
        };
        let team = self.monsters[i].team();
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == [a, b]
                && m.active()
                && m.team() == team
                && m.hp > 0
                && !m.acknowledged
                && native_rtti::goblin_goblin(m.info.monster_index)
        }) else {
            return Ok(false);
        };
        let feedback = &self.monster_resources.feedback;
        if m.ordinary_goblin_bomb() || m.ivan() {
            m.control.target = Some(key);
            if m.ivan() {
                m.arm_ivan(500, now)?;
            } else {
                m.arm_goblin(500, now)?;
            }
            m.island_feedback(feedback, true, now)?;
        }
        let leader = &mut self.monsters[i];
        leader.island_feedback(feedback, false, now)?;
        leader.native.sounds.push("GOBLIN_COMMAND");
        leader.request_etc_choice(2, 3, None, true);
        Ok(true)
    }
}
