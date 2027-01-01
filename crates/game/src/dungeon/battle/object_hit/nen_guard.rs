//! CNNenGuard 以同一对象的缩放框承受攻击，角色离开、罩被打破及自然到期分别处理。
use crate::global::animation::GetAnimationFrameIndex;
use crate::global::object::IsMyControlObject;
use super::*;
use crate::character::runtime::DefenseEvent;

#[derive(Clone, Copy)]
struct Area {
    team: i32,
    reverse: bool,
    point: [i32; 3],
    radius: i32,
    broken: Option<i32>,
    wall_height: Option<i32>,
}

impl Area {
    /// 651E40 同队生效，6D19C0 异队生效。高度和 408580 距离含边界。
    fn covers(self, team: u16, position: [i32; 3]) -> bool {
        (self.team == i32::from(team)) != self.reverse
            && position[2] <= self.wall_height.unwrap_or(self.radius * 3 / 2)
            && crate::character::equipment_effects::object_in_range(
                self.point,
                position,
                self.radius,
            )
    }

    /// 652450 解开 +2FC，耐久破裂时以原始静态列一安排受击框恢复。
    fn apply(areas: &[Self], team: u16, p: &mut PlayerCharacter) -> Result<()> {
        let r = &mut p.runtime;
        let here = r.position();
        let protected = areas.iter().any(|area| {
            area.wall_height.is_none() && area.broken.is_none() && area.covers(team, here)
        });
        r.common_skills.ice_wall = areas
            .iter()
            .any(|a| a.wall_height.is_some() && a.covers(team, here));
        if !protected
            && r.common_skills.nen_guard
            && let Some(duration) = areas
                .iter()
                .filter(|area| area.covers(team, here))
                .find_map(|area| area.broken)
        {
            r.start_defense_event(DefenseEvent::DisableDamageBox, duration)?;
        }
        r.common_skills.nen_guard = protected;
        Ok(())
    }
}

impl Battle {
    /// 决斗场由 51D914 的受体控制席检查，真实攻击、穿透、停顿和投射物消费复用耐久物件入口。
    pub fn attack_duel_guards(
        &self,
        source: &mut PlayerCharacter,
        owner: &mut PlayerCharacter,
        packets: &mut Vec<HitPacket>,
    ) -> Result<()> {
        let (Some(attacker), Some(target)) = (source.runtime.pvp_hit_group(), owner.runtime.pvp_hit_group())
        else {
            return Ok(());
        };
        if attacker == target
            || owner.runtime.hp.dead
            || source.runtime.hp.dead
            || !IsMyControlObject(&owner.runtime)
            || IsMyControlObject(&source.runtime)
        {
            return Ok(());
        }
        let mut guards = owner
            .objects
            .instances
            .iter_mut()
            .filter(|o| {
                o.player_guard() && o.isMyControlObject() && !o.dead && o.peer_id.is_some()
            })
            .peekable();
        if guards.peek().is_none() {
            return Ok(());
        }
        Self::attack_objects(&self.rules, source, guards, packets)?;
        owner.objects.collect_outputs();
        Ok(())
    }

    /// 944433 由攻击者的当前 ATK 处理 13h 通知，受体的实际耐久只跟随其控制席发布的 05h。
    pub fn receive_duel_guard_hit(
        &self,
        source: &mut PlayerCharacter,
        owner: &mut PlayerCharacter,
        packet: &HitPacket,
    ) -> Result<bool> {
        let (Some(attacker), Some(target)) = (source.runtime.pvp_hit_group(), owner.runtime.pvp_hit_group())
        else {
            return Ok(false);
        };
        if attacker == target
            || packet.stuck
            || IsMyControlObject(&owner.runtime)
            || !owner.owns_guard(packet.target)
        {
            return Ok(false);
        }
        self.receive_map_hit(source, &mut owner.objects, packet)
    }
    /// 6522DA 角色、队员与 APC 共用来源及当前坐标。观察席自己的判交只处理本席拥有的受体。
    pub(in crate::dungeon::battle) fn refresh_player_guards(
        &mut self,
        p: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
    ) -> Result<()> {
        let team = p.runtime.combat_team();
        let mut areas = Vec::new();
        for (source, team) in std::iter::once((&*p, team))
            .chain(
                others
                    .iter()
                    .map(|other| (*other, other.runtime.combat_team())),
            )
            .chain(
                self.apcs
                    .iter()
                    .filter(|a| !a.acknowledged && !a.unsummoning())
                    .map(|a| (&a.player, a.team)),
            )
        {
            for o in source
                .objects
                .instances
                .iter()
                .filter(|o| !o.dead && o.player_guard())
            {
                if let Some((point, radius, height)) = o.ice_wall_area() {
                    areas.push(Area {
                        team: team.into(),
                        reverse: false,
                        point,
                        radius,
                        broken: None,
                        wall_height: Some(height),
                    });
                } else if let Some((point, radius)) = o.nen_guard_area() {
                    areas.push(Area {
                        team: team.into(),
                        reverse: false,
                        point,
                        radius,
                        broken: None,
                        wall_height: None,
                    });
                } else if let Some((point, radius, duration)) = o.nen_guard_break() {
                    areas.push(Area {
                        team: team.into(),
                        reverse: false,
                        point,
                        radius,
                        broken: Some(duration),
                        wall_height: None,
                    });
                }
            }
        }
        // 6D1D48 与 6D19C0 按物件当前队伍判定。ACT 的 [use target team] 可使它与施放者不同。
        for m in &self.monsters {
            for o in &m.objects.instances {
                if let Some((point, radius)) = o.nen_guard_area() {
                    areas.push(Area {
                        team: o.team.unwrap_or_else(|| m.team().into()),
                        reverse: o.reverse_nen_guard(),
                        point,
                        radius,
                        broken: None,
                        wall_height: None,
                    });
                }
            }
        }
        Area::apply(&areas, team, p)?;
        for a in &mut self.apcs {
            Area::apply(&areas, a.team, &mut a.player)?;
        }
        for m in &mut self.monsters {
            m.ice_wall = areas
                .iter()
                .any(|a| a.wall_height.is_some() && a.covers(m.team(), m.position()));
            m.nen_guard = areas.iter().any(|area| {
                area.wall_height.is_none()
                    && area.broken.is_none()
                    && area.covers(m.team(), m.position())
            });
        }
        Ok(())
    }

    /// 51D914 按承受攻击的对象控制席取交集。直接攻击共用 4AC520，投射物沿用 OBJ 的六个通知。
    pub(in crate::dungeon::battle) fn attack_player_guards(
        &mut self,
        p: &mut PlayerCharacter,
        network: bool,
        now: i32,
    ) -> Result<()> {
        let start = self.hits.len();
        let team = p.runtime.combat_team();
        for (owner, team) in std::iter::once((p, team)).chain(
            self.apcs
                .iter_mut()
                .filter(|a| !a.acknowledged && !a.unsummoning())
                .map(|a| (&mut a.player, a.team)),
        ) {
            for target in owner.objects.instances.iter_mut().filter(|o| {
                o.player_guard()
                    && o.map_target()
                    && !o.dead
                    && o.isMyControlObject()
                    && (!network || o.peer_id.is_some())
            }) {
                let mut histories =
                    CollisionHitHistories::from_owners(BTreeMap::from([(1, 1), (2, 2)]))?;
                for m in &mut self.monsters {
                    if !target.map_target() {
                        break;
                    }
                    if m.acknowledged || !m.enemy_of_character_runtime(team, target) {
                        continue;
                    }
                    if let State::Attack(i) = m.state
                        && m.hp > 0
                        && let Some(frame) = GetAnimationFrameIndex(&m.animation)
                        && m.attack_skill(&m.data.skills, i)
                            .active_attack(m.attack_body(), m.act_movement.as_deref(), frame)
                            .is_some_and(|atk| atk.attack_enemy)
                        && let Some(body) = m.animation.current_frame()
                        && let Some(bounds) = intersect_animation_boxes(
                            &body.attack_boxes,
                            m.position(),
                            m.right,
                            target.damage_boxes(),
                            target.position(),
                            target.motion.right,
                        )
                    {
                        let [net, row] = target.local_identity();
                        let key = crate::global::network::GetObjectId([net, row]);
                        if !m.grass_history.objects.contains(&key) {
                            let packet = crate::global::network::SendHitObjectPacket(
                                &mut owner.runtime.damage,
                                m.identity(),
                                [net, row],
                                bounds,
                                false,
                            );
                            if m.hit_durable_trap(
                                target,
                                &packet,
                                &self.rules,
                                self.room_seed,
                                now,
                            )? {
                                self.hits.push(packet);
                            }
                        }
                    }
                    for source in m.objects.instances.iter_mut().filter(|o| {
                        !o.dead
                            && !o.erases_objects()
                            && (!network || o.peer_id.is_some())
                            && !o.attack_box_slice().is_empty()
                    }) {
                        if !target.map_target() {
                            break;
                        }
                        Pair {
                            origin: Origin::Device(source, &mut owner.runtime),
                            target,
                            rules: &self.rules,
                            seed: 0,
                            stop: false,
                        }
                        .strike(&mut histories, &mut self.hits)?;
                    }
                }
            }
        }
        if !network {
            self.hits.truncate(start);
        }
        Ok(())
    }

    /// 受体控制席发送的 13 只触发一次回调，绝对剩余耐久由同席 05 写入。
    pub(in crate::dungeon::battle) fn receive_guard_hit(
        &mut self,
        p: &mut PlayerCharacter,
        sender: u16,
        packet: &HitPacket,
    ) -> Result<Option<bool>> {
        if !self
            .roster
            .members
            .iter()
            .position(|u| *u == Some(sender))
            .is_some_and(|seat| dnf_protocol::peer::passive_network(seat as u8) == packet.target[0])
        {
            return Ok(None);
        }
        let team = p.runtime.combat_team();
        for (owner, team) in std::iter::once((p, team)).chain(
            self.apcs
                .iter_mut()
                .filter(|a| a.master == Some(sender) && !a.acknowledged)
                .map(|a| (&mut a.player, a.team)),
        ) {
            let Some(o) = owner
                .objects
                .instances
                .iter_mut()
                .find(|o| o.peer_id == Some(packet.target) && o.player_guard() && !o.dead)
            else {
                continue;
            };
            if packet.stuck {
                return Ok(Some(false));
            }
            for m in &mut self.monsters {
                if m.acknowledged || !m.enemy_of_character_runtime(team, o) {
                    continue;
                }
                if packet.attacker == m.identity() {
                    return Ok(Some(m.hit_durable_trap(
                        o,
                        packet,
                        &self.rules,
                        self.room_seed,
                        owner.runtime.resources.now_ms,
                    )?));
                }
                if let Some(source) = m.objects.instances.iter_mut().find(|source| {
                    source.peer_id == Some(packet.attacker)
                        && !source.dead
                        && !source.erases_objects()
                }) {
                    return Ok(Some(
                        Pair {
                            origin: Origin::Device(source, &mut owner.runtime),
                            target: o,
                            rules: &self.rules,
                            seed: 0,
                            stop: false,
                        }
                        .accept(packet)?,
                    ));
                }
            }
            return Ok(Some(false));
        }
        Ok(None)
    }
}

impl PlayerCharacter {
    /// 13h 根据来源席收到的 15h 完整标识限定受体，不能使用同席其他静止物件。
    pub fn owns_guard(&self, id: [u16; 2]) -> bool {
        self.objects
            .instances
            .iter()
            .any(|o| o.peer_id == Some(id) && o.player_guard() && !o.dead)
    }
}
impl Monster {
    /// 4FB700 读取攻击怪物的混乱状态和罩的原队伍；角色自身的混乱不更换罩的所有者。
    fn enemy_of_character_runtime(&self, team: u16, target: &PassiveObject) -> bool {
        crate::combat::relation::EnemyRelationContext::dungeon(
            self.team().into(),
            team.into(),
            self.confused(),
            false,
            target.object_flags(),
        )
    }
}
