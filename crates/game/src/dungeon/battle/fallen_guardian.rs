//! CNFallenGuardian普通工厂的阶段100、CNSkeleton动作和Magic4原30505生产。
use crate::global::animation::IsEnd;
use crate::global::status::IsValidActiveStatus;
use super::*;
use crate::action::{Candidate, Key, Subject};
use dnf_protocol::peer::StationaryObjectPacket;

impl Monster {
    /// 7BD4E0是本版登记表中1006的唯一CNFallenGuardian普通构造；7BD580属另一派生类。
    pub(super) fn fallen_guardian(&self) -> bool {
        self.info.monster_index == 1006
    }

    /// 4FC970的活动/敌我/保留队伍及矩形门先执行，7D9750另外排除Sleep8；不按Z排除。
    fn fallen_sleep_targets(
        &self,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
    ) -> Vec<Candidate> {
        let me = self.instance_candidate();
        let subject = Subject {
            me,
            objects: &self.vapor.scene,
            master: me.master,
            frame: 0,
            hit: None,
            removed: None,
            attacker: None,
        };
        let [x, y, _] = self.position();
        subject
            .enemies()
            .filter(|c| {
                crate::global::math::Abs(c.position[0].wrapping_sub(x)) <= 200
                    && crate::global::math::Abs(c.position[1].wrapping_sub(y)) <= 100
            })
            .filter(|c| {
                if let Key::Character(id) = c.key {
                    std::iter::once(player)
                        .chain(party.others.iter().copied())
                        .chain(apcs.iter().map(|a| &a.player))
                        .find(|p| p.runtime.network_identity == Some(id))
                        .is_some_and(|p| {
                            !p.effects.camouflaged
                                && !IsValidActiveStatus(
                                    &p.runtime,
                                    crate::character::active_status::ActiveStatus::Sleep,
                                )
                        })
                } else if let Key::Monster(id) = c.key {
                    party
                        .before
                        .iter()
                        .chain(party.after.iter())
                        .find(|m| m.identity() == id)
                        .is_some_and(|m| {
                            !m.camouflaged()
                                && !m.statuses.as_ref().is_some_and(|s| {
                                    s.has(crate::character::active_status::ActiveStatus::Sleep)
                                })
                        })
                } else {
                    false
                }
            })
            .copied()
            .collect()
    }

    /// 7DB7F0先于CNSkeleton基础收招，在Magic4主体结束位只调用一次7D9750，不施加常驻无敌。
    pub(super) fn advance_fallen_guardian(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> Result<()> {
        if !self.fallen_guardian()
            || !party.controller
            || self.attack_motion.emitted != 0
            || !IsEnd(&self.animation)
            || !matches!(self.state,State::Attack(i) if self.data.skills[i].index==4)
        {
            return Ok(());
        }
        let targets = self.fallen_sleep_targets(player, party, apcs);
        self.attack_motion.emitted = 1;
        for target in targets {
            self.native_stationary(
                player,
                party,
                now,
                self.identity(),
                self.data.attack_motion.stationary[&30505].clone(),
                [target.position[0], target.position[1], 0],
                self.right.into(),
                0,
                false,
            )?;
        }
        Ok(())
    }
}

impl Battle {
    /// 30505由实际1006的Magic4控制席创建；受控端不重新抽样或重复生产后继。
    pub fn receive_fallen_sleep(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<Option<bool>> {
        if p.index != 30505 {
            return Ok(None);
        }
        if !self.accepts_stationary(sender, p) {
            return Ok(Some(false));
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner
                && m.fallen_guardian()
                && m.master() == Some(sender)
                && m.hp > 0
                && !m.acknowledged
                && matches!(m.state,State::Attack(i) if m.data.skills[i].index==4)
        }) else {
            return Ok(Some(false));
        };
        let position = p.position.map(i32::from);
        let here = m.position();
        if p.parameter != 0
            || p.direction != m.right.into()
            || position[2] != 0
            || crate::global::math::Abs(position[0].wrapping_sub(here[0])) > 200
            || crate::global::math::Abs(position[1].wrapping_sub(here[1])) > 100
        {
            return Ok(Some(false));
        }
        m.install_stationary(p, m.data.attack_motion.stationary[&30505].clone(), now)?;
        Ok(Some(true))
    }
}
