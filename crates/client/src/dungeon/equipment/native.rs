//! 原生装备登记复用 0E、15、13、14 和已有的可靠限时状态快照。
use dnf_game::global::object::{GetDirection, IsMyControlObject};
use super::*;
use dnf_game::character::{active_status::ActiveStatus, equipment_effects::attack::Activation};
use dnf_protocol::peer::{StationaryObjectPacket, StatusObjectPacket, passive_network};

impl DungeonScene {
    /// 常春藤套装按真正新增的异常回调，原有的中毒增伤仍交给 EQU。
    pub(in crate::dungeon) fn inflicted_status(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        target: [u16; 2],
        position: [i32; 3],
        now: i32,
        kind: ActiveStatus,
    ) -> Result<()> {
        let r = &mut local.player.runtime;
        if !IsMyControlObject(r) {
            return Ok(());
        }
        if kind == ActiveStatus::Sleep
            && r.has_weapon_effect(27055)
            && r.damage.random_value() % 100 < 5
        {
            let source = ActiveStatusSource::character(r)?;
            r.apply_registered_status(ActiveStatus::Sleep, 1, None, source)?;
            r.request_hp(r.hp.value.saturating_add(100), false)?;
        }
        if kind == ActiveStatus::Bleeding && local.attack_instances.entered_bleeding(now) {
            local.sync_attack_status()?;
            self.publish_timed_equipment(local, now)?;
        }
        let r = &mut local.player.runtime;
        if IsMyControlObject(r)
            && let Some(effect) = local
                .attack_instances
                .inflict(now, || r.damage.random_value())
        {
            let [x, y, z] = position.map(|v| v as i16);
            let ctx = EventContext {
                target: Some(target),
                contact: Some([x, y, z, 0, 0, 0]),
                ..Default::default()
            };
            self.apply_registration(local, pvf, EquipmentEvent::AttackSuccess, &ctx, effect, now)?;
        }
        Ok(())
    }

    /// 58E9A0 按登记种类派发一次。接收席只重放结果，不重新抽取。
    pub(super) fn apply_registration(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        event: EquipmentEvent,
        ctx: &EventContext,
        effect: Activation,
        now: i32,
    ) -> Result<()> {
        let r = &local.player.runtime;
        let owner = r
            .network_identity
            .context("missing event equipment owner")?;
        let net = passive_network(self.local_seat.unwrap_or_default());
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        match effect {
            Activation::Restore(stat, amount) => {
                local
                    .effects
                    .restore(stat, "+", amount, 1000, now, &local.player)?
            }
            Activation::Timed => {
                local.sync_attack_status()?;
                self.publish_timed_equipment(local, now)?;
            }
            Activation::Status(id, level) => {
                let kind = ActiveStatus::from_id(i32::from(id))?;
                let source = ActiveStatusSource::character(r)?;
                local
                    .player
                    .runtime
                    .apply_registered_status(kind, level, None, source)?;
            }
            Activation::Object(index, parameter) => {
                let position = if let Some([x, y, z, ..]) = ctx.contact {
                    [x, y, z].map(i32::from)
                } else if matches!(event, EquipmentEvent::Hit) {
                    r.position()
                } else if let Some(pos) = ctx.target.and_then(|target| {
                    self.combat
                        .battle
                        .monsters
                        .iter()
                        .find(|m| m.identity() == target)
                        .map(|m| m.position())
                        .or_else(|| {
                            self.others
                                .iter()
                                .find(|m| m.active.player.runtime.network_identity == Some(target))
                                .map(|m| m.active.player.runtime.position())
                        })
                }) {
                    pos
                } else {
                    return Ok(());
                };
                let [x, y, z] = position;
                let position = match index {
                    44002 => [x, y, 100],
                    48063 | 48032 | 30054 => [x, y, 0],
                    _ => [x, y, z],
                };
                let remote = !self.others.is_empty();
                let id = local.player.registered_object(
                    pvf,
                    index,
                    parameter,
                    position,
                    right,
                    now,
                    remote.then_some((net, None)),
                )?;
                if remote {
                    self.outgoing.push(
                        StationaryObjectPacket {
                            owner: Some(owner),
                            identity: [net, id as u16],
                            index,
                            parameter,
                            position: position.map(|v| v as i16),
                            direction: right.into(),
                            data: [],
                        }
                        .message(),
                    );
                }
            }
            Activation::Element(index, parameter) => {
                let Some(target) = ctx.target else {
                    return Ok(());
                };
                if let Some(m) = self
                    .combat
                    .battle
                    .monsters
                    .iter()
                    .find(|m| m.identity() == target)
                {
                    let mut p = m.immediate_packet(index, parameter, Some(owner));
                    if let Some(contact) = ctx.contact {
                        p.contact = contact;
                    }
                    p.position.copy_from_slice(&p.contact[..3]);
                    self.immediate_attack(local, pvf, p)?;
                } else if let Some(t) = self
                    .others
                    .iter_mut()
                    .map(|m| &mut m.active.player)
                    .chain(self.combat.battle.apcs.iter_mut().map(|a| &mut a.player))
                    .find(|t| t.runtime.network_identity == Some(target))
                {
                    let [x, y, z] = t.runtime.position();
                    let contact = ctx.contact.unwrap_or([
                        x as i16,
                        y as i16,
                        (z + t.runtime.height / 2) as i16,
                        0,
                        0,
                        0,
                    ]);
                    let p = StatusObjectPacket {
                        index,
                        parameter,
                        owner: Some(owner),
                        identity: [0; 2],
                        target,
                        keep_damage_reaction: true,
                        contact,
                        position: [contact[0], contact[1], contact[2]],
                    };
                    self.impacts.status_hit(
                        pvf,
                        &local.rules,
                        Some(&mut local.player),
                        t,
                        crate::actor_hit::StatusHit::Local(p, net),
                        &mut self.outgoing,
                    )?;
                }
            }
        }
        Ok(())
    }
}

impl DungeonScene {
    /// 46D338 与 46E4F8 共用 6BE920。穿戴者生成 15 和 13，接收席从 2D 声明核对一次。
    pub(super) fn equipment_damage_object(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        owner: [u16; 2],
        target: [u16; 2],
        index: u16,
        parameter: i32,
        send: bool,
    ) -> Result<()> {
        use dnf_game::character::active_status::StatusAttack;
        let thorn = StatusAttack::THORN.contains(&index);
        let mob = self
            .combat
            .battle
            .monsters
            .iter()
            .find(|m| m.identity() == target && !m.acknowledged && (!thorn || m.hp > 0));
        if !send {
            if let Some(member) = self
                .others
                .iter_mut()
                .find(|m| m.active.player.runtime.network_identity == Some(owner))
            {
                member.expected_damage.push((target, index, parameter));
            }
            return Ok(());
        }
        let contact = |[x, y, z]: [i32; 3], height: i32| {
            [
                x as i16,
                y as i16,
                z.wrapping_add(if thorn { 60 } else { height / 2 }) as i16,
                0,
                0,
                0,
            ]
        };
        if let Some(m) = mob {
            let mut p = m.immediate_packet(index, parameter, Some(owner));
            if thorn {
                p.contact = contact(m.position(), m.hit_height());
                p.position.copy_from_slice(&p.contact[..3]);
            }
            return self.immediate_attack(local, pvf, p);
        }
        let Some(t) = self
            .others
            .iter_mut()
            .map(|m| &mut m.active.player)
            .find(|m| m.runtime.network_identity == Some(target))
        else {
            return Ok(());
        };
        let seat = self.local_seat.context("missing equipment seat")?;
        let contact = contact(t.runtime.position(), t.runtime.height);
        let p = StatusObjectPacket {
            index,
            parameter,
            owner: Some(owner),
            identity: [0; 2],
            target,
            contact,
            position: if thorn {
                [contact[0], contact[1], contact[2]]
            } else {
                [0; 3]
            },
            keep_damage_reaction: StatusAttack::keep_damage_reaction(index),
        };
        self.impacts.status_hit(
            pvf,
            &local.rules,
            Some(&mut local.player),
            t,
            crate::actor_hit::StatusHit::Local(p, passive_network(seat)),
            &mut self.outgoing,
        )?;
        Ok(())
    }
}
