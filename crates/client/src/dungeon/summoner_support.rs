//! 5D9BDB 检查被标记者的控制权。跨席即时物件保留原施法者，受体席生成 15 和 13。
use dnf_game::global::object::GetDirection;
use super::*;
use crate::actor_hit::StatusHit;
use dnf_game::{action::Key, character::movement::MovementDirection};
use dnf_protocol::peer::{HitPacket, ObjectMessage, StationaryObjectPacket, passive_network};

impl DungeonScene {
    /// 对方玩家的印记可以在本机角色或本机接管的怪物身上。先处理召唤物的实际接触，再检查周期。
    pub(super) fn controlled_marks(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
    ) -> Result<()> {
        let seat = self.local_seat.unwrap_or_default();
        let now = local.player.runtime.resources.now_ms;
        for member in &mut self.others {
            let caster = &mut member.active.player;
            let Some(owner) = caster.runtime.network_identity else {
                continue;
            };
            let Some(key) = caster.mark_target() else {
                continue;
            };
            let (target, mut pos, right, height, hero) = match key {
                Key::Character(id)
                    if Some(id) == local.player.runtime.network_identity
                        && !local.player.runtime.hp.dead
                        && self.pvp.as_ref().is_some_and(|p| {
                            p.info.enemies(member.active.actor_id, local.actor_id)
                                && p.hittable(local.actor_id, now)
                        }) =>
                {
                    let r = &local.player.runtime;
                    (
                        id,
                        r.position(),
                        GetDirection(&r.resources) == MovementDirection::Right,
                        r.height,
                        true,
                    )
                }
                Key::Monster(id) => {
                    let Some(m) = self.combat.battle.monsters.iter().find(|m| {
                        m.identity() == id
                            && !m.acknowledged
                            && m.hp > 0
                            && m.master() == Some(local.actor_id)
                    }) else {
                        caster.advance_mark_timer(now);
                        continue;
                    };
                    (id, m.position(), m.right, m.hit_height(), false)
                }
                _ => {
                    caster.advance_mark_timer(now);
                    continue;
                }
            };
            pos[0] += if right { 10 } else { -10 };
            pos[2] += height / 2;
            let contacts = self.combat.battle.take_mark_hits(owner, target);
            for contact in contacts.into_iter().map(Some).chain(std::iter::once(None)) {
                let Some(mut mark) = caster.take_mark_contact(target, pos, contact, now) else {
                    continue;
                };
                mark.assign(seat, &mut local.player.objects)?;
                if hero {
                    self.impacts.status_hit(
                        pvf,
                        &local.rules,
                        Some(&mut *caster),
                        &mut local.player,
                        StatusHit::Mark(mark, None),
                        &mut self.outgoing,
                    )?;
                } else if let Some(hit) = self.combat.battle.immediate_mark(
                    pvf,
                    caster,
                    &mark,
                    None,
                    Some(&local.player),
                )? {
                    self.outgoing.push(mark.message());
                    if !hit.stuck {
                        self.impacts.numbers.remember(&mark.status());
                    }
                    self.outgoing.push(ObjectMessage::Hit(hit).message()?);
                }
            }
        }
        Ok(())
    }

    /// 受体必须仍由发送者控制，攻击者则必须是维护该目标有效印记的原角色。
    fn controls_mark(&self, sender: u16, owner: u16, target: [u16; 2]) -> bool {
        if target[0] == 0x111 {
            target[1] == sender
                && self
                    .pvp
                    .as_ref()
                    .is_some_and(|p| p.info.enemies(owner, sender))
        } else {
            self.combat.battle.monsters.iter().any(|m| {
                m.identity() == target && m.master() == Some(sender) && m.hp > 0 && !m.acknowledged
            })
        }
    }

    /// 同一个 48011 也用在石化破碎，只有多出七字节且拥有有效目标的版本走此入口。
    pub(super) fn receive_mark_creation(
        &mut self,
        local: &mut ActiveCharacter,
        sender: u16,
        p: StationaryObjectPacket<25>,
    ) -> Result<bool> {
        let Some([0x111, owner]) = p.owner else {
            return Ok(false);
        };
        let Some(index) = self.others.iter().position(|m| m.active.actor_id == sender) else {
            return Ok(false);
        };
        let member = &self.others[index];
        if p.identity[0] != passive_network(member.seat)
            || member.mark_contacts.contains_key(&p.identity)
            || self.summons.occupied(p.identity)
            || self.combat.battle.has_object(p.identity)
            || self.character_uses_identity(local, p.identity)
        {
            return Ok(false);
        }
        let Some(caster) = std::iter::once(&mut local.player)
            .chain(self.others.iter_mut().map(|m| &mut m.active.player))
            .find(|c| c.runtime.network_identity == p.owner)
        else {
            return Ok(false);
        };
        let Some(mark) = caster.validate_mark_contact(p)? else {
            return Ok(false);
        };
        let q = mark.status();
        if !self.controls_mark(sender, owner, q.target) {
            return Ok(false);
        }
        self.others[index]
            .mark_contacts
            .insert(q.identity, Some(mark));
        Ok(true)
    }

    /// 核实 13 的身份和接触框再消费 15。已消费的号保留到换房，避免重放。
    pub(super) fn receive_mark_hit(
        &mut self,
        local: &mut ActiveCharacter,
        index: usize,
        packet: HitPacket,
        pvf: &dnf_pvf::Archive,
    ) -> Result<bool> {
        let member = &self.others[index];
        let Some(Some(mark)) = member.mark_contacts.get(&packet.attacker) else {
            return Ok(false);
        };
        let q = mark.status();
        let Some([0x111, owner]) = q.owner else {
            return Ok(false);
        };
        if !mark.matches(&packet) || !self.controls_mark(member.active.actor_id, owner, q.target) {
            return Ok(false);
        }
        let (before, rest) = self.others.split_at_mut(index);
        let (sender, after) = rest.split_first_mut().context("missing mark target")?;
        let Some(mark) = sender
            .mark_contacts
            .get_mut(&packet.attacker)
            .and_then(Option::take)
        else {
            return Ok(false);
        };
        let (source, viewer) = if local.player.runtime.network_identity == q.owner {
            (&mut local.player, None)
        } else {
            let Some(other) = before
                .iter_mut()
                .chain(after)
                .find(|m| m.active.player.runtime.network_identity == q.owner)
            else {
                return Ok(false);
            };
            (&mut other.active.player, Some(&local.player))
        };
        if q.target == [0x111, sender.active.actor_id] {
            self.impacts.status_hit(
                pvf,
                &local.rules,
                Some(source),
                &mut sender.active.player,
                StatusHit::Mark(mark, Some(packet)),
                &mut self.outgoing,
            )?;
            Ok(true)
        } else {
            let hit =
                self.combat
                    .battle
                    .immediate_mark(pvf, source, &mark, Some(packet), viewer)?;
            if hit.as_ref().is_some_and(|h| !h.stuck) {
                self.impacts.numbers.remember(&q);
            }
            Ok(hit.is_some())
        }
    }
}
