//! 4FED50 使用宠物本身的当前攻击框。命中由 13h 的攻击者身份区分宠物、角色和独立弹体。
use super::*;
use crate::{
    combat::hit_receive::{hit_contact, hit_receive_seed},
    creature::Rush,
};
use dnf_protocol::peer::CREATURE_NETWORK;

impl Battle {
    /// 本机从 ANI 求实际交集，接收席使用原包接触框和种子。每个冲刺实例独立记录碰过的目标。
    pub fn creature_contacts(
        &mut self,
        player: &mut PlayerCharacter,
        rush: &mut Rush,
        position: [i32; 3],
        right: bool,
        boxes: &[[i32; 6]],
        impact: Option<(i32, [i32; 2])>,
        received: Option<&HitPacket>,
        now: i32,
    ) -> Result<Vec<HitPacket>> {
        let Some([0x111, actor]) = player.runtime.network_identity else {
            return Ok(Vec::new());
        };
        let identity = [CREATURE_NETWORK, actor];
        let attack = &rush.attack;
        let mut sent = Vec::new();
        if rush.stopped
            || !attack.attack_enemy
            || received.is_some_and(|p| {
                p.attacker != identity
                    || !f32::from_bits(p.contact_x_bits).is_finite()
                    || p.contact_remaining[2..].iter().any(|&v| v < 0)
            })
        {
            return Ok(sent);
        }
        for target in &mut self.monsters {
            let id = target.identity();
            if received.is_some_and(|p| p.target != id)
                || rush.touched.contains(&id)
                || target.hp <= 0
                || target.acknowledged
                || !target.active()
                || !target.enemy_of_character(player, player.runtime.combat_team())
                || target.cold_protected()
                || target.nen_guard
                || target.damage_protected()
                || !target.accepts_nen_attack(attack, false)
            {
                continue;
            }
            let Some(frame) = target.animation.current_frame() else {
                continue;
            };
            if !matches!(frame.damage_type, None | Some(0 | 1)) {
                continue;
            }
            let direction = HitDirectionContext {
                hit_direction: attack.hit_direction,
                attacker_flags: u32::from(CREATURE_NETWORK),
                attacker_x: position[0],
                target_x: target.position()[0],
                attacker_facing: facing(right),
                attacker_horizontal_motion: 0,
            }
            .direction();
            let packet = if let Some(packet) = received {
                packet.clone()
            } else {
                let bounds = if let Some((radius, _)) = impact {
                    let point = target.position();
                    if point[2] > 0
                        || crate::global::motion::GetDistanceObject(position, point, false) > radius
                    {
                        continue;
                    }
                    // 88C970 → 46FF80，落点以受击者自身坐标作为接触点。
                    CollisionBox {
                        origin: point.map(|p| p as f32),
                        size: [0.; 3],
                    }
                } else {
                    let Some(bounds) = intersect_animation_boxes(
                        boxes,
                        position,
                        right,
                        &frame.damage_boxes,
                        target.position(),
                        target.right,
                    ) else {
                        continue;
                    };
                    bounds
                };
                let chance = target.stuck_chance(
                    attack,
                    direction,
                    rush.touched.len(),
                    identity,
                    false,
                    rush.source.bonuses.stuck,
                    now,
                );
                let stuck =
                    StuckAttackValues::roll(chance, || player.runtime.damage.random_value());
                crate::global::network::SendHitObjectPacket(player, identity, id, bounds, stuck)
            };
            let bounds = hit_contact(&packet);
            if packet.stuck {
                self.effects
                    .push(HitEffect::stuck(bounds, target.position()[1], direction));
                player.runtime.resources.play(attack.hit_sound(true));
            } else {
                if let Some((_, speed)) = impact {
                    // 88C760..88C820，按 200 的距离上限折算百分比，小于一成不拉动。
                    let percent = crate::global::motion::GetDistanceObject(
                        position,
                        target.position(),
                        false,
                    )
                    .min(200)
                        / 2;
                    if percent >= 10 {
                        self.creature_pulls.attach(
                            id,
                            [position[0], position[1]],
                            speed.map(|v| v * percent / 100),
                            now,
                        );
                    }
                }
                let event = MonsterHit {
                    object: None,
                    immediate: None,
                    attacker: identity,
                    attack: attack.clone(),
                    hit: Contact {
                        bounds,
                        direction,
                        facing: facing(right),
                        custom: None,
                    },
                    now,
                    controller: target.master() == Some(self.roster.local),
                    seed: hit_receive_seed(&packet) as u32,
                };
                target.apply_hit_source(
                    player,
                    &self.rules,
                    event,
                    &mut self.effects,
                    false,
                    false,
                    Some((rush.source, position)),
                )?;
            }
            rush.touched.insert(id);
            sent.push(packet);
            // 88A42B、88DACB、88E1DB、88EA70 控制端决定本次前冲是否当场结束。
            if received.is_none()
                && rush.piercing.is_some_and(|power| {
                    crate::passive_object::piercing_stops(
                        power,
                        target.data.piercing_resistance,
                        || player.runtime.damage.random_value(),
                    )
                })
            {
                rush.stopped = true;
                break;
            }
        }
        Ok(sent)
    }
}

impl Battle {
    /// 88DD10、88BE20、88D760 在退态时重新遍历场上敌对实例。前二者按 5327A0 修正纵深。
    pub fn creature_area(
        &mut self,
        player: &mut PlayerCharacter,
        actor: u16,
        position: [i32; 3],
        radius: Option<i32>,
        status: Option<&crate::attack::AttackActiveStatus>,
        resistance: Option<i32>,
        now: i32,
    ) -> Result<()> {
        let identity = [CREATURE_NETWORK, actor];
        for m in &mut self.monsters {
            if !m.active()
                || m.hp <= 0
                || m.acknowledged
                || !m.enemy_of_character(player, player.runtime.combat_team())
                || radius.is_some_and(|r| {
                    crate::global::motion::GetDistanceObject(position, m.position(), false) >= r
                })
            {
                continue;
            }
            if let Some(value) = resistance {
                m.attach_source_change(
                    identity,
                    &[dnf_pvf::equipment::ChangeStatus {
                        kind: dnf_pvf::equipment::change_status::ALL_ELEMENT_RESISTANCE,
                        percent: false,
                        value: value as f32,
                    }],
                    20000,
                    now,
                );
            }
            if let Some(slot) = status
                && m.master() == Some(self.roster.local)
            {
                m.install_hit_statuses(
                    &mut player.runtime,
                    std::slice::from_ref(slot),
                    identity,
                    None,
                    now,
                    None,
                    false,
                    false,
                )?;
            }
        }
        Ok(())
    }

    /// 88E214 取已经命中实例的三轴，飞行、浮空目标不会被压到地面。
    pub fn creature_target(&self, id: [u16; 2]) -> Option<[i32; 3]> {
        self.monsters
            .iter()
            .find(|m| m.identity() == id)
            .map(|m| m.position())
    }
}
impl Battle {
    /// 6D6680、6D7610 每轮只读当前敌方，目标列表不跨地图，也不复用上一帧的伤害盒。
    pub fn creature_objects(
        &self,
        player: &mut PlayerCharacter,
        pvf: &dnf_pvf::Archive,
        net: Option<u16>,
        now: i32,
    ) -> Result<()> {
        if !player.objects.has_creature_targets() {
            return Ok(());
        }
        let targets = self
            .monsters
            .iter()
            .filter(|m| {
                m.hp > 0
                    && !m.acknowledged
                    && m.active()
                    && m.enemy_of_character(player, player.runtime.combat_team())
            })
            .map(|m| (m.identity(), m.position()))
            .collect::<Vec<_>>();
        player
            .objects
            .advance_creature_targets(pvf, &targets, net, now)
    }
}

impl Battle {
    /// 88BC00…88BDFB 起手挂在当时范围内的敌人身上。退态 88BE20 的减速会再按当前位置选敌。
    pub fn creature_bind_rope(
        &mut self,
        pvf: &dnf_pvf::Archive,
        player: &PlayerCharacter,
        info: &dnf_pvf::equipment::CreatureSkillInfo,
        position: [i32; 3],
        now: i32,
    ) -> Result<()> {
        let mut clips = Vec::new();
        for (i, layer) in [(5, -1), (4, 1)] {
            let path = info
                .extra_motions
                .get(i)
                .context("missing CNHalphas motion")?;
            let animation = dnf_pvf::ani::Animation::parse_for_playback(&pvf.read(path)?)?;
            clips.push((
                layer,
                path.clone(),
                Arc::new(AnimationClip::from_animation(&animation)?),
            ));
        }
        for target in &mut self.monsters {
            if !target.active()
                || target.acknowledged
                || target.hp <= 0
                || !target.enemy_of_character(player, player.runtime.combat_team())
                || crate::global::motion::GetDistanceObject(position, target.position(), false)
                    >= info.integers[3]
            {
                continue;
            }
            for (layer, path, clip) in &clips {
                let mut clock = CreateAnimation(clip.clone(), now)?;
                ProcAnimation(&mut clock, now)?;
                target.attached.push((
                    crate::passive_object::AttachedAnimation {
                        offset: [0; 2],
                        scale: 1.,
                        ground: false,
                        path: path.clone(),
                        clock,
                        layer: *layer,
                    },
                    [0; 2],
                ));
            }
            target.attached.sort_by_key(|(a, _)| a.layer);
        }
        Ok(())
    }
}
