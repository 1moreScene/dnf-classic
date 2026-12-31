//! 4FA8F0 为技能派生类提供创建参数，附加数据按原 5E0940、4F2E70 和 5C42C0 的宽度写出。
use crate::character::state::CastingStyle;
use crate::jobs::constants::priest as skill_id;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{
    GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel,
};
use super::*;
use crate::{
    action::Key,
    passive_object::{ObjectSpawn, StationaryCreation, moving},
};
use dnf_protocol::peer::{
    ParticleMovement, PassiveObjectPacket, StationaryObjectPacket, passive_network,
};

/// 43F720 和 BC7400 先插值再截断，百分比和固定伤害的成长换算各自执行。
pub(super) fn interpolate(low: i32, high: i32, fraction: i32) -> i32 {
    GetUniformVelocity(low as f32, high as f32, fraction, 100)
}

/// 4F2E70 写入原 WORD，保留有符号奖励的低 16 位。
fn word(bytes: &mut Vec<u8>, value: i32) {
    bytes.extend((value as u16).to_le_bytes());
}

impl Attacks {
    /// 每次出手使用来源当前技能等级和装备修正，不从客户端下发等级行样本。
    pub(super) fn payload(
        &self,
        id: i32,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
    ) -> Result<(i32, Vec<u8>)> {
        let s = GetSkill(&r.skills, id)
            .filter(|s| s.level > 0)
            .context("missing Crusader skill")?;
        let mut data = Vec::new();
        let parameter = match id {
            skill_id::DEFLECT_WALL => {
                for i in 0..5 {
                    let value = GetIntData(s, i, Some(m));
                    word(
                        &mut data,
                        if matches!(i, 1 | 2) { value / 2 } else { value },
                    );
                }
                data.extend(GetLevelData(s, 1, s.level, Some(m)).to_le_bytes());
                data.extend(GetPower(s, 2, Some(m)).to_le_bytes());
                GetLevelData(s, 0, s.level, Some(m))
            }
            skill_id::FLASH_GLOBE => {
                word(&mut data, GetIntData(s, 1, Some(m)));
                data.extend(GetLevelData(s, 2, s.level, Some(m)).to_le_bytes());
                data.extend(GetPower(s, 1, Some(m)).to_le_bytes());
                word(&mut data, GetIntData(s, 2, Some(m)) / 2);
                data.extend((GetIntData(s, 3, Some(m)) as f32 * 0.1).to_le_bytes());
                data.extend((GetLevelData(s, 3, s.level, Some(m)) as f32).to_le_bytes());
                data.extend(GetLevelData(s, 4, s.level, Some(m)).to_le_bytes());
                GetPower(s, 0, Some(m))
            }
            skill_id::SPEAR_OF_VICTORY => {
                let full = i32::from(self.fraction >= 100);
                let percent = interpolate(
                    GetAttackBonusRate(s, 0, Some(m)),
                    GetAttackBonusRate(s, 2, Some(m)),
                    self.fraction,
                );
                let damage = interpolate(
                    GetPower(s, 1, Some(m)),
                    GetPower(s, 3, Some(m)),
                    self.fraction,
                );
                let (bonus, normalized) = basic::skill_damage_parts(percent, damage)?;
                data.push(self.fraction as u8);
                word(&mut data, bonus);
                data.extend(normalized.to_le_bytes());
                data.extend(GetIntData(s, 4 + full, Some(m)).to_le_bytes());
                GetIntData(s, 2 + full, Some(m))
            }
            skill_id::HAMMER_OF_CONTRITION => GetPower(s, 1, Some(m)),
            skill_id::JUDGEMENT_SKILL => {
                for i in 0..3 {
                    word(&mut data, GetIntData(s, i, Some(m)));
                }
                data.extend(GetPower(s, 1, Some(m)).to_le_bytes());
                data.extend(GetPower(s, 2, Some(m)).to_le_bytes());
                GetPower(s, 0, Some(m))
            }
            _ => anyhow::bail!("unknown Crusader skill"),
        };
        Ok((parameter, data))
    }

    /// 7642DD、777F3E、76453B、7645CC 及 7782B3 的相对坐标，朝左时仅反转 X。
    fn origin(&self, id: i32, r: &CharacterRuntime) -> [i32; 3] {
        let (x, z) = match id {
            skill_id::DEFLECT_WALL => (100, 0),
            skill_id::FLASH_GLOBE => (60, 60),
            skill_id::SPEAR_OF_VICTORY => (70, 110),
            skill_id::HAMMER_OF_CONTRITION => (290, 0),
            skill_id::JUDGEMENT_SKILL => (self.judgement_offset, 0),
            _ => unreachable!(),
        };
        let [px, y, pz] = r.position();
        [
            px + if GetDirection(&r.resources) == MovementDirection::Right {
                x
            } else {
                -x
            },
            y,
            pz + z,
        ]
    }

    /// 只有控制者将本次技能生成一次。接收端必须等独立的 15。
    pub(super) fn emit(
        &mut self,
        id: i32,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        if !IsMyControlObject(r) || self.emitted {
            return Ok(());
        }
        let t = &self.templates[&id];
        if !w.permits_creation(r.network_identity.map(Key::Character), t.definition.index) {
            return Ok(());
        }
        let pos = self.origin(id, r);
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        self.create(id, r, w, m, pos, right, None)?;
        Ok(())
    }

    /// 944CEE 在同一工厂创建本地和远端实例，数据只根据已验证的技能和 PTL 还原一次。
    fn create(
        &mut self,
        id: i32,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        position: [i32; 3],
        right: bool,
        peer: Option<[u16; 2]>,
    ) -> Result<()> {
        let t = self
            .templates
            .get(&id)
            .context("missing Crusader object")?
            .clone();
        let (parameter, data) = self.payload(id, r, m)?;
        let now = r.resources.now_ms;
        let owner = r.network_identity;
        let index = t.definition.index as u16;
        let source = ObjectSpawn {
            definition: t.definition.clone(),
            master: owner.map(Key::Character),
            level: parameter,
        };
        let binding = peer.map(|[net, slot]| (net, Some(slot)));
        let uid = if id == skill_id::SPEAR_OF_VICTORY {
            let doc = t.motion.clone().context("missing spear PTL")?;
            let movement = moving::movement(&doc, position, right)?;
            let uid = crate::global::projectile::AddObject(w,
                source,
                Some(doc),
                moving::initial_motion(&movement, now),
                false,
                binding,
            )?;
            if peer.is_none()
                && let Some(owner) = owner
            {
                let o = w
                    .instances
                    .iter_mut()
                    .find(|o| o.id == uid)
                    .context("missing spear")?;
                o.particle_creation = Some(Box::new(PassiveObjectPacket {
                    owner,
                    identity: [u16::MAX, 0],
                    secondary: [u16::MAX, 0],
                    index,
                    parameter,
                    motion: movement,
                    data: data.clone(),
                }));
            }
            uid
        } else {
            let uid = w.stationary_with_binding(source, position, right, now, binding)?;
            if peer.is_none() && owner.is_some() {
                let o = w
                    .instances
                    .iter_mut()
                    .find(|o| o.id == uid)
                    .context("missing stationary object")?;
                o.stationary_creation = Some(Box::new(StationaryCreation::Additional(
                    StationaryObjectPacket {
                        owner,
                        identity: [0; 2],
                        index,
                        parameter,
                        position: position.map(|v| v as i16),
                        direction: right.into(),
                        data: [],
                    },
                    data.clone(),
                )));
            }
            uid
        };
        let o = w
            .instances
            .iter_mut()
            .find(|o| o.id == uid)
            .context("missing Crusader object")?;
        o.install_crusader_attack(t, &data, now, r.skills.skills[&id].shake_screen(-1))?;
        if id == skill_id::JUDGEMENT_SKILL {
            self.judgement = Some(uid);
        }
        self.emitted = true;
        Ok(())
    }

    /// 15 的所有权、来源状态、附加字节及当前可生成数量都必须对应同一次施放。
    fn valid(
        &self,
        id: i32,
        r: &CharacterRuntime,
        w: &ObjectWorld,
        m: &mut SkillModifierChain,
        owner: Option<[u16; 2]>,
        parameter: i32,
        data: &[u8],
    ) -> Result<bool> {
        if self.emitted
            || IsMyControlObject(r)
            || r.hp.dead
            || owner.is_none()
            || owner != r.network_identity
            || GetSkillLevel(&r.skills, id) <= 0
        {
            return Ok(false);
        }
        let Some(t) = self.templates.get(&id) else {
            return Ok(false);
        };
        if !w.permits_creation(owner.map(Key::Character), t.definition.index) {
            return Ok(false);
        }
        if CASTS.contains(&id) {
            if !r.casting.is_some_and(|c| {
                c.item_style == CastingStyle::Normal && c.skill == id && c.phase == CastingPhase::Casting
            }) {
                return Ok(false);
            }
        } else if !BODY
            .iter()
            .any(|&(skill, state)| id == skill && GetState(&r.action).job::<State>() == Some(state))
            || id == skill_id::SPEAR_OF_VICTORY && self.phase != SPEAR_THROW
        {
            return Ok(false);
        }
        let (expected, bytes) = self.payload(id, r, m)?;
        Ok(parameter == expected && bytes == data)
    }

    /// 15 定点对象先经玩家入口验证席位号与重复标识，再验证实际出手。
    /// 无对应模板才返回 None，拒绝已识别的报文时返回 Some(false) 并终止派发。
    pub(in crate::jobs::priest) fn receive_stationary<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: &StationaryObjectPacket<N>,
    ) -> Result<Option<bool>> {
        let id = match p.index {
            DEFLECT_WALL => skill_id::DEFLECT_WALL,
            FLASH_GLOBE => skill_id::FLASH_GLOBE,
            HAMMER_OF_CONTRITION => skill_id::HAMMER_OF_CONTRITION,
            JUDGEMENT => skill_id::JUDGEMENT_SKILL,
            _ => return Ok(None),
        };
        if !p.direction.horizontal() || !self.valid(id, r, w, m, p.owner, p.parameter, &p.data)? {
            return Ok(Some(false));
        }
        self.create(
            id,
            r,
            w,
            m,
            p.position.map(i32::from),
            p.direction.initial_right(),
            Some(p.identity),
        )?;
        Ok(Some(true))
    }

    /// 胜利之矛必须携带完整的 PTL，包括 [stop]、速度与俯角；不可替换为其他运动类型。
    pub(crate) fn receive_spear(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: PassiveObjectPacket<ParticleMovement>,
        seat: u8,
    ) -> Result<bool> {
        if p.index != SPEAR_OF_VICTORY
            || p.secondary != [u16::MAX, 0]
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || w.instances.iter().any(|o| o.peer_id == Some(p.identity))
            || !self.valid(skill_id::SPEAR_OF_VICTORY, r, w, m, Some(p.owner), p.parameter, &p.data)?
        {
            return Ok(false);
        }
        let doc = self.templates[&skill_id::SPEAR_OF_VICTORY]
            .motion
            .as_ref()
            .context("missing spear motion")?;
        if p.motion != moving::movement(doc, p.motion.position, p.motion.right)? {
            return Ok(false);
        }
        self.create(
            skill_id::SPEAR_OF_VICTORY,
            r,
            w,
            m,
            p.motion.position,
            p.motion.right,
            Some(p.identity),
        )?;
        Ok(true)
    }
}
