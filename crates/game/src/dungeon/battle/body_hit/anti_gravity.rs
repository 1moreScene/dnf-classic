//! 6885C5 的身体碰撞由施术者控制，688E1D 的浮空仍由各受体控制。5D5040 监视一次落地。
use crate::character::damage::FallKind;
use crate::global::object::{GetDirection, GetObjectWeight, IsMyControlObject};
use super::*;
use crate::combat::{character_hit::HitCharacter, hit_history::HitHistory};
use crate::passive_object::StationaryCreation;
use dnf_protocol::peer::ObjectDirection;

/// 受击框借用当帧动画。体重和身份来自被抛者，技能取施术者。
struct Body<'a> {
    controller: Option<u16>,
    key: u32,
    weight: i32,
    at: [i32; 3],
    right: bool,
    frame: Option<&'a AnimationFrame>,
    removed: bool,
}

impl Monster {
    /// 688CA0 排除 STUCK、不可抓取及不能受击的对象，沿用怪物状态四和重量换算。
    pub(in crate::dungeon::battle) fn gravity_hit(
        &mut self,
        p: &mut PlayerCharacter,
        i: usize,
        controls: bool,
    ) -> Result<()> {
        if p.objects.instances[i].level == 0 || !self.eligible_for_grab() {
            return Ok(());
        }
        p.objects.instances[i].gravity_target(
            self.identity(),
            self.position(),
            self.right,
            p.runtime.resources.now_ms,
        )?;
        if controls {
            let lift = p.skill_source().gravity_launch(self.data.weight)?;
            self.enter_reaction(
                State::Damage,
                FallKind::Distance.impact(0, lift),
                p.runtime.resources.now_ms,
            )?;
        }
        Ok(())
    }
}

/// 68853A 和 5D511A 中目标数均为 BYTE，组合标识以小端 DWORD 保存。
fn additional(index: u16, power: i32, ids: &[[u16; 2]]) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    if index == 23048 {
        data.extend(power.to_le_bytes());
    }
    data.push(u8::try_from(ids.len())?);
    for id in ids {
        data.extend(super::super::thrown::packed(*id).to_le_bytes());
    }
    Ok(data)
}

impl Battle {
    /// 688CA0 接受活动对象。决斗场只传入对方角色，副本沿用场内怪物和 APC。
    fn gravity_body<'a>(
        &'a self,
        actors: &[&'a PlayerCharacter],
        id: [u16; 2],
    ) -> Option<Body<'a>> {
        if let Some(m) = self.monsters.iter().find(|m| m.identity() == id) {
            return Some(Body {
                controller: m.master(),
                key: m.hit_key(),
                weight: m.data.weight,
                at: m.position(),
                right: m.right,
                frame: m.animation.current_frame(),
                removed: m.acknowledged
                    || m.hp <= 0
                    || m.state == State::Damage && m.reaction.phase == DamagePhase::Recovery,
            });
        }
        let p = actors
            .iter()
            .copied()
            .chain(self.apcs.iter().map(|a| &a.player))
            .find(|p| p.runtime.network_identity == Some(id))?;
        let r = &p.runtime;
        Some(Body {
            controller: Some(id[1]),
            key: HitHistory::party_target(id),
            weight: GetObjectWeight(&r.resources.attributes),
            at: r.position(),
            right: GetDirection(&r.resources)
                == crate::character::movement::MovementDirection::Right,
            frame: r.resources.motions.current_frame(),
            removed: r.hp.dead,
        })
    }

    /// 复用 6B5C9C 身体自重加成与受击框。落地冲击波仍使用独立 ANI。
    fn gravity_object(
        &self,
        p: &mut PlayerCharacter,
        actors: &[&PlayerCharacter],
        index: u16,
        target: [u16; 2],
        ids: &[[u16; 2]],
        grade: i32,
        now: i32,
        peer: Option<StationaryObjectPacket<0>>,
    ) -> Result<()> {
        let Some(m) = self.gravity_body(actors, target) else {
            return Ok(());
        };
        let power = p.gravity_power(index)?;
        let level = if index == 23048 {
            super::super::thrown::packed(target)
        } else {
            power
        };
        let mut at = if index == 23048 {
            [0; 3]
        } else {
            let [x, y, _] = m.at;
            [x, y, 0]
        };
        let definition = p
            .gravity_definition(index)
            .context("missing AntiGravity object")?;
        let owner = p.runtime.network_identity;
        let master = owner.map(Key::Character);
        if !p.objects.permits_creation(master, index.into()) {
            return Ok(());
        }
        if let Some(packet) = &peer {
            at = packet.position.map(i32::from);
        }
        let id = p.objects.stationary_with_binding(
            ObjectSpawn {
                definition,
                level,
                master,
            },
            at,
            true,
            now,
            peer.as_ref().map(|q| (q.identity[0], Some(q.identity[1]))),
        )?;
        let o = p
            .objects
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing gravity body")?;
        o.install_mage_parameters(&p.runtime, &mut p.skill_environment.modifier, &[])?;
        if index == 23048 {
            o.install_body_hit(level as u32, m.key, power as u32, m.weight)?;
            o.copy_body_boxes(m.at, m.right, m.frame);
        }
        o.bind_gravity(grade, ids);
        if index == 23049
            && let Some(packet) = peer.as_ref()
            && owner.is_some_and(|id| {
                self.roster
                    .members
                    .iter()
                    .position(|&member| member == Some(id[1]))
                    .is_none_or(|seat| passive_network(seat as u8) != packet.identity[0])
            })
        {
            o.bind_separate_controller(false);
        }
        if peer.is_none() && owner.is_some() {
            o.stationary_creation = Some(Box::new(StationaryCreation::Additional(
                StationaryObjectPacket {
                    owner,
                    index,
                    identity: [u16::MAX, 0],
                    position: at.map(|n| n as i16),
                    parameter: level,
                    direction: ObjectDirection::Neutral,
                    data: [],
                },
                additional(index, power, ids)?,
            )));
        }
        if index == 23048
            && o.gravity_great()
            && let Some(falls) = p.gravity_falls()
        {
            falls.insert(target, (m.at[2] > 0, ids.to_vec()));
        }
        Ok(())
    }

    /// 6B636D 逐帧复制受体的动态受击框；5D5040 要求曾经腾空且回到地面。
    pub fn sync_gravity_hits(
        &self,
        p: &mut PlayerCharacter,
        actors: &[&PlayerCharacter],
        now: i32,
    ) -> Result<()> {
        let mut launches = Vec::new();
        let mut landings = Vec::new();
        for o in &mut p.objects.instances {
            if o.dead {
                continue;
            }
            if o.anti_gravity_starter() && IsMyControlObject(&p.runtime) {
                let ids = o.take_gravity_targets();
                if !ids.is_empty() {
                    launches.push((o.level, ids));
                }
            } else if o.definition.index == 23048 {
                let Some(key) = o.body_target else { continue };
                let target = [(key >> 16) as u16, key as u16];
                let Some(m) = self.gravity_body(actors, target) else {
                    if IsMyControlObject(&p.runtime) {
                        o.destroy()?;
                    }
                    continue;
                };
                o.copy_body_boxes(m.at, m.right, m.frame);
                if IsMyControlObject(&p.runtime) {
                    let landed = o.gravity_landed(m.at[2]);
                    if landed || m.removed {
                        o.destroy()?;
                    }
                }
            }
        }
        for (grade, ids) in launches {
            for &target in &ids {
                self.gravity_object(p, actors, 23048, target, &ids, grade, now, None)?;
            }
        }
        // A8 不依赖 23048 是否已经由另一席回收。只有受体控制席可以创建落地物件。
        if let Some(falls) = p.gravity_falls() {
            falls.retain(|&id, (elevated, ids)| {
                let Some(m) = self.gravity_body(actors, id) else {
                    return false;
                };
                if m.at[2] > 0 {
                    *elevated = true;
                } else if *elevated && m.controller == Some(self.local_actor()) {
                    landings.push((id, std::mem::take(ids)));
                    return false;
                }
                !m.removed || *elevated && m.controller != Some(self.local_actor())
            });
        }
        for (target, ids) in landings {
            self.gravity_object(p, actors, 23049, target, &ids, 2, now, None)?;
        }
        Ok(())
    }

    /// 94500B 核对真实创建者、控制席和可变数量名单；只允许引用已登记受体。
    pub fn receive_gravity_hit(
        &self,
        p: &mut PlayerCharacter,
        seat: u8,
        body: &[u8],
        now: i32,
    ) -> Result<bool> {
        self.receive_gravity_targets(p, &[], seat, body, now)
    }

    /// 决斗场版本使用本次施术者的敌方名单校验附加区，拒绝伪造的玩家标识。
    pub fn receive_gravity_targets(
        &self,
        p: &mut PlayerCharacter,
        actors: &[&PlayerCharacter],
        seat: u8,
        body: &[u8],
        now: i32,
    ) -> Result<bool> {
        let Ok((packet, data)) = StationaryObjectPacket::<0>::decode_stationary_data(body) else {
            return Ok(false);
        };
        let i = packet.index;
        let Some(Some(sender)) = self.roster.members.get(usize::from(seat)).copied() else {
            return Ok(false);
        };
        if i == 23048 && (IsMyControlObject(&p.runtime) || packet.owner != Some([0x111, sender]))
            || !matches!(i, 23048 | 23049)
            || packet.owner.is_none()
            || packet.owner != p.runtime.network_identity
            || packet.identity[0] != passive_network(seat)
            || packet.identity[1] == u16::MAX
            || packet.owner == Some(packet.identity)
            || packet.direction != ObjectDirection::Neutral
            || p.gravity_definition(i).is_none()
            || !p
                .objects
                .permits_creation(packet.owner.map(Key::Character), i.into())
            || p.objects
                .instances
                .iter()
                .any(|o| o.network_identity() == Some(packet.identity))
        {
            return Ok(false);
        }
        let start = if i == 23048 { 4 } else { 0 };
        if data.len() <= start
            || data.len() != start + 1 + 4 * usize::from(data[start])
            || data[start] == 0
        {
            return Ok(false);
        }
        let mut targets = Vec::new();
        for bytes in data[start + 1..].chunks_exact(4) {
            let id = [
                u16::from_le_bytes([bytes[2], bytes[3]]),
                u16::from_le_bytes([bytes[0], bytes[1]]),
            ];
            if targets.contains(&id) || self.gravity_body(actors, id).is_none() {
                return Ok(false);
            }
            targets.push(id);
        }
        let power = p.gravity_power(i)?;
        if additional(i, power, &targets)?.as_slice() != data {
            return Ok(false);
        }
        let (target, grade) = if i == 23048 {
            let Some(&id) = targets
                .iter()
                .find(|&&id| super::super::thrown::packed(id) == packet.parameter)
            else {
                return Ok(false);
            };
            if p.objects.instances.iter().any(|o| {
                !o.dead
                    && o.definition.index == 23048
                    && o.body_target == Some(packet.parameter as u32)
            }) {
                return Ok(false);
            }
            let Some(source) = p
                .objects
                .instances
                .iter()
                .rev()
                .find(|o| o.anti_gravity_starter() && o.level > 0)
            else {
                return Ok(false);
            };
            (id, source.level)
        } else {
            if packet.parameter != power || sender == self.local_actor() {
                return Ok(false);
            }
            let Some(falls) = p.gravity_falls() else {
                return Ok(false);
            };
            let Some(&id) = targets.iter().find(|&&id| {
                self.gravity_body(actors, id)
                    .is_some_and(|m| m.controller == Some(sender))
                    && falls
                        .get(&id)
                        .is_some_and(|(_, victims)| victims == &targets)
            }) else {
                return Ok(false);
            };
            falls.remove(&id);
            (id, 2)
        };
        self.gravity_object(p, actors, i, target, &targets, grade, now, Some(packet))?;
        Ok(true)
    }
}
