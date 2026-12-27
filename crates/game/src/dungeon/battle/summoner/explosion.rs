//! 825A10、826750 的 +268 接触回调，远端记录有效命中，等待控制席 15h。
use super::super::*;
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket};

pub(in crate::dungeon::battle) struct ContactExplosion {
    target: [u16; 2],
    publish: bool,
    expected: Option<StationaryObjectPacket<0>>,
}

impl Monster {
    /// 只认本体槽 0、1 和魔法师直接来源。独立 30564 的命中不能再触发本体 +268。
    pub(in crate::dungeon::battle) fn spirit_body_callback(&self) -> bool {
        matches!(self.info.monster_index, 60021 | 60023)
            && self.data.summon_skill.is_some()
            && self.source().is_some_and(|id| id[0] == 0x111)
            && matches!(self.state,State::Attack(i) if self.data.skills[i].index<=1)
    }

    /// 825BA2、8268E2 将 92B830 的余数与 L8 或 L10 乘 0.1 严格比较。
    pub(in crate::dungeon::battle) fn spirit_contact(
        &mut self,
        target: [u16; 2],
        [x, y, z]: [i32; 3],
        height: i32,
        stuck: bool,
        controller: bool,
        draw: impl FnOnce() -> u32,
    ) -> bool {
        if !self.spirit_body_callback()
            || self
                .attack_motion
                .spirit_contacts
                .iter()
                .any(|q| q.target == target)
        {
            return false;
        }
        let State::Attack(i) = self.state else {
            return false;
        };
        let col = 4 + self.data.skills[i].index * 2;
        let values = &self.data.summon_skill.as_ref().unwrap().columns;
        let chance = values[col] as f32 * 0.1;
        let attempt = !stuck
            && if controller {
                ((draw() % 100) as f32) < chance
            } else {
                chance > 0.
            };
        let expected = attempt.then(|| StationaryObjectPacket {
            owner: Some(self.identity()),
            identity: [0; 2],
            index: if self.info.monster_index == 60021 {
                44001
            } else {
                30563
            },
            parameter: values[col + 1],
            direction: ObjectDirection::Neutral,
            position: [x, y, z + height / 2].map(|n| n as i16),
            data: [],
        });
        self.attack_motion.spirit_contacts.push(ContactExplosion {
            target,
            publish: controller && attempt,
            expected,
        });
        true
    }

    /// 4FA3A0 使用目标的半高和自身来源。先发送成功的 13h，再提交独立火焰或暗属性爆炸。
    pub(in crate::dungeon::battle) fn publish_spirit_explosions(
        &mut self,
        player: &mut PlayerCharacter,
        summons: &mut summon::Registry,
        seat: u8,
        networked: bool,
        now: i32,
    ) -> Result<()> {
        let from = summons.created.len();
        for i in 0..self.attack_motion.spirit_contacts.len() {
            let event = &mut self.attack_motion.spirit_contacts[i];
            if !std::mem::take(&mut event.publish) {
                continue;
            }
            let p = event.expected.take().context("missing spirit explosion")?;
            let def = self.data.attack_motion.stationary[&p.index].clone();
            self.publish_stationary(
                player,
                summons,
                seat,
                networked,
                now,
                self.identity(),
                def,
                p.position.map(i32::from),
                p.direction,
                p.parameter,
                false,
            )?;
        }
        summons
            .contact_creations
            .extend(summons.created.drain(from..));
        Ok(())
    }
}

impl Battle {
    /// 只消费与已接收命中逐字段一致的 15h。改号重放、STUCK、残留攻击均不能重复创建。
    pub(in crate::dungeon::battle) fn receive_spirit_explosion(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<bool> {
        if !self.accepts_stationary(sender, p) {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner && m.master() == Some(sender) && m.spirit_body_callback()
        }) else {
            return Ok(false);
        };
        let Some(event) = m.attack_motion.spirit_contacts.iter_mut().find(|q| {
            !q.publish
                && q.expected.as_ref().is_some_and(|row| {
                    row == &StationaryObjectPacket {
                        identity: [0; 2],
                        ..p.clone()
                    }
                })
        }) else {
            return Ok(false);
        };
        event.expected = None;
        m.install_stationary(p, m.data.attack_motion.stationary[&p.index].clone(), now)?;
        Ok(true)
    }
}
