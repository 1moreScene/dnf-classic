//! 75DB50 由怪物控制席先释放、再直击、最后创建 CNBodyHit。物件归属始终是原施放者。
use crate::global::object::{IsMyControlObject, getJob};
use super::*;
use crate::jobs::priest::smasher::Body;
use crate::global::network::GetObjectId;
use dnf_protocol::peer::{HitPacket, ObjectMessage};

impl Monster {
    /// 6B636D 初次登记和飞行更新使用同一个受击动作。
    fn smasher_body(&self) -> Body<'_> {
        Body {
            target: self.identity(),
            hit_key: self.hit_key(),
            position: self.position(),
            right: self.right,
            weight: self.data.weight,
            frame: self.animation.current_frame(),
        }
    }

    /// 6B6337 只在未恢复的受击状态跟随。死亡与场景移除同样终止。
    fn body_airborne(&self) -> bool {
        self.hp > 0
            && !self.acknowledged
            && self.state == State::Damage
            && self.reaction.phase != DamagePhase::Recovery
    }
}

impl Battle {
    /// 76DDBB 取已确认对象的当前主体。怪物、玩家和 APC 都只提供高度和动作实例。
    fn prepare_dash<'a>(
        player: &mut PlayerCharacter,
        monsters: &'a mut [Monster],
        mut actors: impl Iterator<Item = &'a mut PlayerCharacter>,
    ) -> Result<()> {
        player.prepare_smasher_dash(|id| {
            if let Some(m) = monsters.iter_mut().find(|m| GetObjectId(m.identity()) == id) {
                return (m.hp > 0 && !m.acknowledged).then_some((m.hit_height(), &mut m.animation));
            }
            let t = &mut actors.find(|a| a.runtime.network_identity.map(GetObjectId) == Some(id))?.runtime;
            if t.hp.dead {
                return None;
            }
            Some((t.height, t.resources.motions.current_mut()?))
        })
    }

    /// 角色完成状态切换后、首个目标判交前取帧，避免受体排列顺序影响冲刺。
    pub fn prepare_smasher_dashes<'a>(
        &'a mut self,
        players: impl Iterator<Item = &'a mut PlayerCharacter>,
    ) -> Result<()> {
        let apcs = self.apcs.iter_mut().filter(|a| !a.acknowledged && !a.unsummoning());
        let mut actors = players.chain(apcs.map(|a| &mut a.player)).collect::<Vec<_>>();
        for i in 0..actors.len() {
            let (front, tail) = actors.split_at_mut(i);
            let (source, back) = tail.split_first_mut().unwrap();
            let others = front.iter_mut().chain(back.iter_mut()).map(|p| &mut **p);
            Self::prepare_dash(source, &mut self.monsters, others)?;
        }
        Ok(())
    }

    /// 独立战斗更新和接收席同步只需查找怪物，双人抓取另有配对同步入口。
    pub(in crate::dungeon::battle) fn prepare_smasher_monster(&mut self, player: &mut PlayerCharacter) -> Result<()> {
        Self::prepare_dash(player, &mut self.monsters, std::iter::empty())
    }

    /// 75DB6E、75DCA9 在受体控制席确认释放。跨席时由本机对象表分配 UID，避免占用施放席的编号。
    pub fn resolve_smasher(
        &mut self,
        player: &mut PlayerCharacter,
        allocator: Option<&mut crate::passive_object::ObjectWorld>,
        online: bool,
        now: i32,
    ) -> Result<()> {
        self.prepare_smasher_monster(player)?;
        let Some(target) = player.smasher_target() else {
            return Ok(());
        };
        let Some(owner) = player.runtime.network_identity else {
            return Ok(());
        };
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == target && m.body_airborne() && m.master() == Some(self.roster.local)
        }) else {
            return Ok(());
        };
        if !m.enemy_of_character(player, player.runtime.combat_team()) {
            return Ok(());
        }
        let Some(bounds) = player.smasher_direct(target, m.hit_key()) else {
            return Ok(());
        };
        let state = m.state_packet();
        let packet =
            crate::global::network::SendHitObjectPacketWithNoStuck(player, owner, target, bounds);
        let accepted = m.receive_attack(
            player,
            &packet,
            true,
            &self.rules,
            &mut self.effects,
            IsMyControlObject(&player.runtime).then_some(hit::LocalHit {
                score: &mut self.score,
                equipment: &mut self.equipment_hits,
                now,
            }),
        )?;
        let binding = if online {
            let seat = self
                .roster
                .members
                .iter()
                .position(|v| *v == Some(self.roster.local))
                .context("missing smasher seat")?;
            self.summons
                .created
                .push(ObjectMessage::State(state.clone()).message()?);
            if m.state_packet() == state {
                m.state_changed = false;
            }
            if accepted {
                self.summons
                    .created
                    .push(ObjectMessage::Hit(packet).message()?);
            }
            Some((
                passive_network(seat.try_into()?),
                allocator.map(|pool| pool.allocate_id()).transpose()?,
            ))
        } else {
            None
        };
        if let Some(message) = player.smasher_body(m.smasher_body(), binding, now)? {
            self.summons.created.push(message);
        }
        Ok(())
    }

    /// 944433 目标控制者可能是其他队员。只允许当前抓取关系里的首次 13，不能冒用主体打其他怪物。
    pub fn receive_smasher_hit(
        &mut self,
        player: &mut PlayerCharacter,
        sender: u16,
        packet: &HitPacket,
    ) -> Result<bool> {
        if sender == self.roster.local
            || !self.roster.members.contains(&Some(sender))
            || packet.stuck
            || packet.attacker != player.runtime.network_identity.unwrap_or([0; 2])
            || player.smasher_target() != Some(packet.target)
            || packet.contact_remaining[2..] != [0; 3]
        {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == packet.target && m.master() == Some(sender) && m.body_airborne()
        }) else {
            return Ok(false);
        };
        if !m.enemy_of_character(player, player.runtime.combat_team())
            || player.smasher_direct(packet.target, m.hit_key()).is_none()
        {
            return Ok(false);
        }
        m.receive_attack(player, packet, false, &self.rules, &mut self.effects, None)
    }

    /// 944CEE 跟随已释放的唯一目标。重复 15 和其他席位的请求在建立对象前拒绝。
    pub fn receive_smasher_body(
        &mut self,
        player: &mut PlayerCharacter,
        seat: u8,
        p: StationaryObjectPacket<25>,
        now: i32,
    ) -> Result<bool> {
        let Some(Some(sender)) = self.roster.members.get(usize::from(seat)).copied() else {
            return Ok(false);
        };
        if sender == self.roster.local || self.has_object(p.identity) {
            return Ok(false);
        }
        let Some(target) = player.smasher_target() else {
            return Ok(false);
        };
        let Some(m) = self
            .monsters
            .iter()
            .find(|m| m.identity() == target && m.master() == Some(sender) && m.body_airborne())
        else {
            return Ok(false);
        };
        player.accept_smasher_body(m.smasher_body(), passive_network(seat), p, now)
    }

    /// 6B62F0、6B6462 直接复制当前主体受击框。角色和 APC 由各自的同步循环更新。
    pub(super) fn follow_smasher_body(&self, player: &mut PlayerCharacter) -> Result<()> {
        if getJob(&player.skill_environment) != crate::jobs::constants::job::PRIEST {
            return Ok(());
        }
        for o in player
            .objects
            .instances
            .iter_mut()
            .filter(|o| o.definition.index == 24031 && !o.dead)
        {
            let Some(key) = o.body_target else { continue };
            let target = [(key >> 16) as u16, key as u16];
            if target[0] == 0x111 {
                continue;
            }
            if let Some(m) = self
                .monsters
                .iter()
                .find(|m| m.identity() == target && m.body_airborne())
            {
                o.copy_body_boxes(m.position(), m.right, m.animation.current_frame());
            } else {
                o.destroy()?;
            }
        }
        Ok(())
    }
}

impl Battle {
    /// 75DE33 的创建者由受体决定。沿用 13 之后发送子对象的队列，申请的 UID 则来自实际的本机玩家。
    pub fn publish_smasher_apcs<'a>(
        &mut self,
        local: &mut PlayerCharacter,
        others: impl Iterator<Item = &'a mut PlayerCharacter>,
        seat: u8,
        now: i32,
    ) -> Result<()> {
        if self.apcs.is_empty() {
            return Ok(());
        }
        let net = passive_network(seat);
        let out = &mut self.summons.contact_creations;
        if let Some(id) = local.smasher_target()
            && let Some(a) = self
                .apcs
                .iter()
                .find(|a| a.identity() == id && a.master == Some(self.roster.local))
        {
            local.publish_smasher_for_apc(&a.player, None, net, now, out)?;
        }
        for p in others {
            let Some(id) = p.smasher_target() else {
                continue;
            };
            if let Some(a) = self
                .apcs
                .iter()
                .find(|a| a.identity() == id && a.master == Some(self.roster.local))
            {
                p.publish_smasher_for_apc(&a.player, Some(&mut local.objects), net, now, out)?;
            }
        }
        for i in 0..self.apcs.len() {
            let (front, tail) = self.apcs.split_at_mut(i);
            let (source, back) = tail.split_first_mut().unwrap();
            let Some(id) = source.player.smasher_target() else {
                continue;
            };
            if local.runtime.network_identity == Some(id) {
                source.player.publish_smasher_body(local, net, now, out)?;
            } else if let Some(a) = front
                .iter()
                .chain(back.iter())
                .find(|a| a.identity() == id && a.master == Some(self.roster.local))
            {
                source.player.publish_smasher_for_apc(
                    &a.player,
                    Some(&mut local.objects),
                    net,
                    now,
                    out,
                )?;
            }
        }
        Ok(())
    }

    /// 944CEE 只允许目标席和已经确认过的施法者。角色与 APC 共用 111h，不能用对象编号替代其控制席。
    pub fn receive_smasher_character<'a>(
        &'a mut self,
        players: impl Iterator<Item = &'a mut PlayerCharacter>,
        seat: u8,
        p: StationaryObjectPacket<25>,
        now: i32,
    ) -> Result<bool> {
        let Some(Some(sender)) = self.roster.members.get(usize::from(seat)).copied() else {
            return Ok(false);
        };
        if sender == self.roster.local || self.has_object(p.identity) {
            return Ok(false);
        }
        let Some(owner) = p.owner else {
            return Ok(false);
        };
        let key = p.parameter as u32;
        let target = [(key >> 16) as u16, key as u16];
        if owner == target || target[0] != 0x111 {
            return Ok(false);
        }
        let mut actors = players
            .map(|p| (p.runtime.network_identity.map(|id| id[1]), p))
            .chain(
                self.apcs
                    .iter_mut()
                    .filter(|a| !a.acknowledged && !a.unsummoning())
                    .map(|a| (a.master, &mut a.player)),
            )
            .filter(|(_, p)| {
                p.runtime
                    .network_identity
                    .is_some_and(|id| id == target || id == owner)
            });
        let (Some(first), Some(second)) = (actors.next(), actors.next()) else {
            return Ok(false);
        };
        let ((_, caster), (controller, victim)) = if first.1.runtime.network_identity == Some(owner)
        {
            (first, second)
        } else {
            (second, first)
        };
        if controller != Some(sender) || victim.runtime.network_identity != Some(target) {
            return Ok(false);
        }
        caster.receive_smasher_body(victim, passive_network(seat), p, now)
    }
}
