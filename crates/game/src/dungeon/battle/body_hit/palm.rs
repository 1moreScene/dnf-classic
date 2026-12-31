//! 736B6A → 6B5C80，CNBodyHit 附加区可选的两个百分比和墙面接触。
use crate::global::object::IsMyControlObject;
use super::*;
use crate::jobs::mage::melee::PalmHit;
use dnf_protocol::peer::ObjectDirection;

pub(in crate::dungeon::battle) struct PalmFlight {
    actor: [u16; 2],
    params: PalmHit,
    identity: Option<[u16; 2]>,
    wall: bool,
    hit_wall: bool,
}

impl Monster {
    /// 736CD6 记录完整被击飞者身份，双方在 13 上固定本次释放参数。
    pub(in crate::dungeon::battle) fn begin_palm_flight(
        &mut self,
        actor: [u16; 2],
        params: PalmHit,
    ) {
        self.palm_flight = Some(Box::new(PalmFlight {
            actor,
            params,
            identity: None,
            wall: false,
            hit_wall: false,
        }));
    }

    /// 6B65C6..6B6755 的撞墙伤害先于高度门，门只约束后续反向浮空。
    pub(super) fn palm_rebound(&mut self, vertical: f32) -> Option<Vec<i32>> {
        let z = self.position()[2];
        let f = self.palm_flight.as_mut()?;
        if f.wall || f.params.data.len() != 27 || f.identity.is_none() {
            return None;
        }
        f.wall = true;
        (z >= f.params.word(8) || vertical >= 0.).then(|| f.params.rebound(self.right))
    }
    /// 接收端状态四确认反向浮空后停止身体判交，命中仍由 13 结算。
    pub(super) fn observe_palm_rebound(&mut self, args: &[i32]) {
        if let Some(f) = &mut self.palm_flight
            && f.identity.is_some()
            && f.params.data.len() == 27
            && args == f.params.rebound(self.right)
        {
            f.wall = true;
        }
    }
    /// 6B5A7C 仅用被击飞者作为组合参数，master 仍然是原攻击角色。
    fn create_palm_hit(
        &mut self,
        player: &mut PlayerCharacter,
        network: u16,
        uid: Option<u16>,
        now: i32,
    ) -> Result<[u16; 2]> {
        let parameter = self.body_parameter();
        let f = self
            .palm_flight
            .as_ref()
            .context("missing HandStrike hit")?;
        let id = player.objects.stationary_with_binding(
            ObjectSpawn {
                definition: f.params.definition.clone(),
                level: parameter,
                master: Some(Key::Character(f.actor)),
            },
            self.position(),
            self.right,
            now,
            Some((network, uid)),
        )?;
        let o = player
            .objects
            .instances
            .last_mut()
            .context("missing HandStrike object")?;
        o.install_body_hit(parameter as u32, self.hit_key(), 0, self.data.weight)?;
        o.attack
            .as_mut()
            .context("missing HandStrikeHit ATK")?
            .damage_bonus = f.params.word(23);
        o.copy_body_boxes(self.position(), self.right, self.animation.current_frame());
        let identity = [network, uid.unwrap_or(id as u16)];
        self.palm_flight.as_mut().unwrap().identity = Some(identity);
        Ok(identity)
    }
}

impl Battle {
    /// 736B01 在当前席控制的怪物被远端击飞时，从本席分配 UID，物件仍登记在施放者名下。
    pub fn send_palm_hits(
        &mut self,
        player: &mut PlayerCharacter,
        allocator: &mut crate::passive_object::ObjectWorld,
        network: u16,
        now: i32,
        out: &mut Vec<dnf_protocol::nudp::PeerMessage>,
    ) -> Result<()> {
        if !player.palm_loaded() || IsMyControlObject(&player.runtime) {
            return Ok(());
        }
        let Some(actor) = player.runtime.network_identity else {
            return Ok(());
        };
        for m in &mut self.monsters {
            if m.master() != Some(self.roster.local)
                || m.acknowledged
                || m.hp <= 0
                || !m
                    .palm_flight
                    .as_ref()
                    .is_some_and(|f| f.actor == actor && f.identity.is_none())
            {
                continue;
            }
            let identity =
                m.create_palm_hit(player, network, Some(allocator.allocate_id()?), now)?;
            out.push(m.palm_flight.as_ref().unwrap().params.message(
                actor,
                identity,
                m.body_parameter(),
                m.position(),
            ));
            player.objects.published.insert(identity);
        }
        Ok(())
    }

    /// 从本次 13 的绑定创建一次 15。重新击飞、死亡、恢复和目标已离场都会回收上一实例。
    pub(super) fn sync_palm_hits(
        &mut self,
        player: &mut PlayerCharacter,
        actor: [u16; 2],
        online: bool,
        now: i32,
    ) -> Result<()> {
        for m in &mut self.monsters {
            let Some(f) = m.palm_flight.as_ref().filter(|f| f.actor == actor) else {
                continue;
            };
            if m.acknowledged
                || m.hp <= 0
                || (m.state == State::Damage && m.reaction.phase == DamagePhase::Recovery)
                || (m.state != State::Damage
                    && (m.master() == Some(self.roster.local) || f.identity.is_some()))
            {
                m.palm_flight = None;
                continue;
            }
            if !IsMyControlObject(&player.runtime)
                || f.identity.is_some()
                || online && m.master() != Some(self.roster.local)
            {
                continue;
            }
            let seat = self
                .roster
                .members
                .iter()
                .position(|id| *id == Some(actor[1]))
                .context("missing HandStrike seat")?;
            let identity = m.create_palm_hit(player, passive_network(seat as u8), None, now)?;
            if online {
                let f = m.palm_flight.as_ref().unwrap();
                let msg = f
                    .params
                    .message(actor, identity, m.body_parameter(), m.position());
                self.summons.created.push(msg);
                player.objects.published.insert(identity);
            }
        }
        for o in player.objects.instances.iter_mut().filter(|o| {
            !o.dead
                && o.definition.index == 23029
                && o.body_target
                    .is_some_and(|id| id >> 16 != u32::from(dnf_protocol::peer::APC_NETWORK))
        }) {
            let Some(m) = self.monsters.iter_mut().find(|m| {
                m.palm_flight.as_ref().is_some_and(|f| {
                    f.actor == actor && f.identity.is_some() && f.identity == o.network_identity()
                })
            }) else {
                o.destroy()?;
                continue;
            };
            let f = m.palm_flight.as_ref().unwrap();
            if !f.wall {
                o.copy_body_boxes(m.position(), m.right, m.animation.current_frame());
            } else if !f.hit_wall {
                f.params
                    .wall_contact(o, m.identity(), m.position(), m.hit_height());
                m.palm_flight.as_mut().unwrap().hit_wall = true;
            }
        }
        Ok(())
    }

    /// 只有本房已确认同一攻击者、目标和蓄力结果的创建才接受，不能从对端指定攻击力。
    pub fn receive_palm_hit(
        &mut self,
        player: &mut PlayerCharacter,
        seat: u8,
        body: &[u8],
        now: i32,
    ) -> Result<bool> {
        if let Ok(p) = StationaryObjectPacket::<25>::decode_body(body) {
            self.accept_palm_hit(player, seat, p, now)
        } else if let Ok(p) = StationaryObjectPacket::<27>::decode_body(body) {
            self.accept_palm_hit(player, seat, p, now)
        } else {
            Ok(false)
        }
    }

    /// 校验发送席和网络号后再交由公共 4FA3A0 登记，对端位置以目标的当前主体为准。
    fn accept_palm_hit<const N: usize>(
        &mut self,
        player: &mut PlayerCharacter,
        seat: u8,
        p: StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<bool> {
        let Some(actor @ [0x111, id]) = player.runtime.network_identity else {
            return Ok(false);
        };
        let Some(Some(sender)) = self.roster.members.get(usize::from(seat)).copied() else {
            return Ok(false);
        };
        if sender == self.local_actor()
            || p.index != 23029
            || p.owner != Some(actor)
            || p.direction != ObjectDirection::Neutral
            || !self.roster.members.contains(&Some(id))
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
            || player
                .objects
                .instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
        {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.body_parameter() == p.parameter
                && m.master() == Some(sender)
                && !m.acknowledged
                && m.hp > 0
        }) else {
            return Ok(false);
        };
        if !m
            .palm_flight
            .as_ref()
            .is_some_and(|f| f.actor == actor && f.identity.is_none() && f.params.data == p.data)
        {
            return Ok(false);
        }
        m.create_palm_hit(player, p.identity[0], Some(p.identity[1]), now)?;
        player.objects.published.insert(p.identity);
        Ok(true)
    }
}
