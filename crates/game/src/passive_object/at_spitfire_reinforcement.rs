//! WeaponReinforce.skl 的四条 +268。读的是命中时的枪手，支援者只负责装填参数。
use crate::global::skill::{GetAttackBonusRate, GetLevelData, GetPower, GetSkill};
use super::*;
use crate::{character::active_status::ActiveStatus, collision::CollisionBox, skill::SkillSource};
use dnf_protocol::peer::StationaryObjectPacket;

use crate::jobs::constants::{at_gunner::WEAPON_REINFORCE, job};

#[derive(Clone, Copy)]
pub(crate) enum Ammunition {
    Flame,
    Grenade,
    Silver,
    Napalm,
}

pub(crate) struct WeaponReinforce {
    kind: Ammunition,
    damage: i32,
    tail: Vec<u8>,
}

impl SkillSource<'_> {
    /// 676F26、6751CA、676ADE、5F6659 都要检查 +2414 和当前技能等级。四个入口的列和所有者实参不同。
    pub(crate) fn weapon_reinforce(self, kind: Ammunition) -> Option<WeaponReinforce> {
        if self.modifier.job != job::AT_GUNNER {
            return None;
        }
        let skill = GetSkill(self.skills, WEAPON_REINFORCE).filter(|s| s.level > 0)?;
        let (damage, first, status) = match kind {
            Ammunition::Flame => (
                GetAttackBonusRate(skill, 0, Some(self.modifier)),
                2,
                ActiveStatus::Burn,
            ),
            Ammunition::Grenade => (
                GetPower(skill, 1, Some(self.modifier)),
                9,
                ActiveStatus::Burn,
            ),
            Ammunition::Silver => (
                GetAttackBonusRate(skill, 16, Some(self.modifier)),
                18,
                ActiveStatus::Lightning,
            ),
            Ammunition::Napalm => (
                GetAttackBonusRate(skill, 17, Some(self.modifier)).wrapping_sub(100),
                22,
                ActiveStatus::Lightning,
            ),
        };
        // 676B84 和 5F6882 的 562690 第三个实参明确传零。火属性两支传持有者。
        let mut read = |column| {
            let owner = (status == ActiveStatus::Burn)
                .then_some(&mut *self.modifier as &mut dyn crate::skill::SkillValueModifier);
            GetLevelData(skill, column, skill.level, owner)
        };
        let mut tail = vec![status as u8];
        let chance = (f64::from(read(first)) * f64::from(0.1_f32)) as f32;
        tail.extend(chance.to_le_bytes());
        tail.extend((read(first + 1) as f32).to_le_bytes());
        tail.extend(read(first + 2).to_le_bytes());
        tail.extend(read(first + 3).to_le_bytes());
        if status == ActiveStatus::Burn {
            tail.extend(read(first + 4).to_le_bytes());
            tail.push(u8::from(read(first + 5) != 0));
            tail.extend(read(first + 6).to_le_bytes());
        }
        Some(WeaponReinforce { kind, damage, tail })
    }
}

/// 6753A3 与 5F69D6。绑定在父模板上，后续每个受体仅复制 Arc。
pub(super) fn child(pvf: &Archive, index: u32) -> Result<Option<Arc<ObjectDefinition>>> {
    let object = match index {
        22219 => 42004,
        22210 | 22259 => 42006,
        _ => return Ok(None),
    };
    Ok(Some(Arc::new(ObjectDefinition::load(pvf, object)?)))
}

pub(super) struct Pending {
    pub(super) hits: Vec<Hit>,
}

pub(super) struct Hit {
    target: Identity,
    definition: Arc<ObjectDefinition>,
    parameter: i32,
    position: [i16; 3],
    data: Vec<u8>,
}

impl PassiveObject {
    /// 675186 只允许 G-14 的状态四。5F65F0 共用 CNNapalmBombExplosion，地面持续区不进此回调。
    pub(crate) fn reinforcement(
        &self,
        target: Identity,
        source: SkillSource<'_>,
    ) -> Option<WeaponReinforce> {
        let kind = match self.definition.index {
            22219 if self.received_state == Some(super::grenade::EXPLODING) => Ammunition::Grenade,
            22210 | 22259 => Ammunition::Napalm,
            _ => match self.current_bullet_contact(target)? {
                42006 => Ammunition::Silver,
                22213 => Ammunition::Flame,
                _ => return None,
            },
        };
        source.weapon_reinforce(kind)
    }

    /// 6769D0 复用已有银弹的随机数与类别判定。675225 直接沿用原框，5F66BD、5F6707 由控制方依次抽 X、Z。
    pub(crate) fn record_reinforcement(
        &mut self,
        skill: WeaponReinforce,
        target: Identity,
        base: [i32; 3],
        contact: CollisionBox,
        mut random: impl FnMut() -> u32,
    ) {
        let mut hit = CNTemporaryHitData {
            target,
            contact,
            reaction: false,
        };
        let (definition, position, parameter, bonus) = match skill.kind {
            Ammunition::Silver => {
                // 防御应答为零时 679C74 未登记，不能把强化当作一份额外攻击。
                let Some((light, center, bonus)) = self.take_bullet_impact(target) else {
                    return;
                };
                (
                    light,
                    center.map(|v| v as i16),
                    0,
                    bonus.wrapping_add(skill.damage as i16),
                )
            }
            Ammunition::Grenade | Ammunition::Napalm => {
                let Some(child) = self.definition.reinforcement_child.clone() else {
                    return;
                };
                if matches!(skill.kind, Ammunition::Grenade) {
                    (child, [0; 3], skill.damage, 0)
                } else {
                    let mut center = contact.center();
                    center[1] = base[1] + 1;
                    if self.native_controls() {
                        for axis in [0, 2] {
                            center[axis] += (random() % 60) as i32 - 30;
                        }
                    }
                    (child, center.map(|v| v as i16), 0, skill.damage as i16)
                }
            }
            Ammunition::Flame => {
                self.reinforce_flame(target, skill.damage, skill.tail);
                return;
            }
        };
        let weapon = !matches!(skill.kind, Ammunition::Grenade);
        if weapon {
            hit.contact = CollisionBox {
                origin: position.map(f32::from),
                size: [0.; 3],
            };
        }
        let mut data = hit.encode().to_vec();
        data.push(u8::from(weapon));
        data.extend(bonus.to_le_bytes());
        data.extend(100f32.to_le_bytes());
        data.extend(skill.tail);
        self.reinforcement_hits
            .get_or_insert_with(|| Box::new(Pending { hits: vec![] }))
            .hits
            .push(Hit {
                target,
                definition,
                parameter,
                position,
                data,
            });
    }

    /// 三个受体入口都在父命中结束后检查待创建的直接攻击。观察席只用记录核对 15h。
    pub fn gunner_contact_pending(&self) -> bool {
        self.elemental_bullet()
            || self
                .reinforcement_hits
                .as_ref()
                .is_some_and(|p| !p.hits.is_empty())
    }
}

impl ObjectWorld {
    /// 676C97、6753B1、5F69E4 共用 4FA3A0。沿 +2B4 取根身份，CNTemporaryHit 仍只允许指定受体。
    pub fn shoot_gunner_contact(
        &mut self,
        source: usize,
        target: Identity,
        now: i32,
        out: &mut Vec<PeerMessage>,
    ) -> Result<Option<usize>> {
        let Some(o) = self.instances.get(source).filter(|o| !o.remote) else {
            return Ok(None);
        };
        let parent = self.impact_source(o);
        let o = &mut self.instances[source];
        let Some(hit) = o.reinforcement_hits.as_mut().and_then(|pending| {
            let n = pending.hits.iter().position(|h| h.target == target)?;
            Some(pending.hits.swap_remove(n))
        }) else {
            return self.shoot_bullet_impact(source, target, now, out);
        };
        self.publish_temporary_child(
            parent,
            hit.definition,
            hit.position,
            hit.parameter,
            &hit.data,
            now,
            out,
        )
        .map(Some)
    }

    /// 94500B 仅在相同控制域匹配一次父 13h；按技能实参和原始接触核对所有尾部字段。
    pub fn receive_reinforcement(
        &mut self,
        p: &StationaryObjectPacket<0>,
        data: &[u8],
        network: u16,
        now: i32,
    ) -> Result<Option<bool>> {
        if data.len() < 18 {
            return Ok(Some(false));
        }
        let shot = CNTemporaryHitData::decode(&data[..18])?;
        self.receive_impact(
            p,
            network,
            |o, _| {
                let (n, hit) = o
                    .reinforcement_hits
                    .as_ref()?
                    .hits
                    .iter()
                    .enumerate()
                    .find(|(_, h)| {
                        if h.target != shot.target
                            || h.definition.index != u32::from(p.index)
                            || h.parameter != p.parameter
                            || h.data[16..] != data[16..]
                        {
                            return false;
                        }
                        if p.index == 42004 {
                            return p.position == [0; 3] && h.data == data;
                        }
                        shot.contact.origin == p.position.map(f32::from)
                            && shot.contact.size == [0.; 3]
                            && [0, 2].into_iter().all(|a| {
                                (-30..30).contains(&p.position[a].wrapping_sub(h.position[a]))
                            })
                    })?;
                Some((n, hit.definition.clone()))
            },
            |world, i, source, (n, definition)| {
                world.install_temporary_child(
                    source,
                    definition,
                    p.position,
                    p.parameter,
                    data,
                    now,
                    Some((network, Some(p.identity[1]))),
                )?;
                world.instances[i]
                    .reinforcement_hits
                    .as_mut()
                    .unwrap()
                    .hits
                    .remove(n);
                Ok(())
            },
        )
    }
}

#[cfg(test)]
#[path = "at_spitfire_reinforcement/at_spitfire_reinforcement_test.rs"]
mod tests;

impl crate::jobs::player::PlayerCharacter {
    /// 怪物、耐久物件均在父 +268 内取实际攻击者当前资料，避免把接收方的技能表当作来源。
    pub(crate) fn reinforce_object_hit(
        &mut self,
        index: usize,
        target: Identity,
        base: [i32; 3],
        contact: CollisionBox,
    ) {
        let object = &mut self.objects.instances[index];
        if let Some(skill) = object.reinforcement(
            target,
            SkillSource {
                skills: &self.runtime.skills,
                modifier: &mut self.skill_environment.modifier,
            },
        ) {
            object.record_reinforcement(skill, target, base, contact, || {
                self.runtime.damage.random_value()
            });
        }
    }
}
