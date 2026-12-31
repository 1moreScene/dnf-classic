//! CNSpirit 829110…82A1D3：具体属性对应的四种创建载荷。接收者用技能表复算。
use crate::character::active_status::ActiveStatus;
use crate::jobs::constants::mage::{self as skill_id, SACRIFICE_SPIRIT};

use crate::global::attack::{SetAddWeaponDamage, SetCurrentAttackBonusRate};
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetAttackBonusRate, GetLevelData, GetPower, GetSkill, GetSkillLevel};
use super::*;
use dnf_protocol::peer::{StationaryObjectPacket, WarningData, passive_network};

#[derive(Clone, Copy)]
pub(crate) struct Sacrifice {
    pub level: i32,
    pub derivatives: [i32; 4],
    pub center: [i32; 3],
    pub radius: i32,
    pub duration: i32,
    pub limit: usize,
    pub resist: [i32; 4],
    pub start: i32,
}

/// 8295D3、829AC1、829235、829EC5。所有窄字段保留原始宽度，异常等级按浮点传输。
fn payload(r: &CharacterRuntime, id: i32, m: &mut SkillModifierChain) -> Option<(i32, Vec<u8>)> {
    let s = GetSkill(&r.skills, id).filter(|s| s.level > 0)?;
    // 829F23 保存直接来源转成的角色。雷沃斯的 L1 和 L2…L5 共用它，
    // 829EE4 的 L0 索敌距离在构造预警前单独读取，仍不带所有者。
    let use_caster = id == skill_id::SACRIFICE_SPIRIT_ATTACK_LIGHT;
    let bonus = GetAttackBonusRate(s, 1, if use_caster { Some(m) } else { None }) - 100;
    let mut level = |col| GetLevelData(s, col, s.level, if use_caster { Some(m) } else { None });
    let mut b = Vec::new();
    match id {
        skill_id::SACRIFICE_SPIRIT_ATTACK_FIRE | skill_id::SACRIFICE_SPIRIT_ATTACK_DARK => {
            b.extend((level(0) as u16).to_le_bytes());
            b.extend((bonus as i16).to_le_bytes());
            let kind = if id == skill_id::SACRIFICE_SPIRIT_ATTACK_FIRE {
                ActiveStatus::Burn
            } else {
                ActiveStatus::Curse
            };
            b.push(kind as u8);
        }
        skill_id::SACRIFICE_SPIRIT_ATTACK_WATER => b.extend(100u16.to_le_bytes()),
        skill_id::SACRIFICE_SPIRIT_ATTACK_LIGHT => b.push(0),
        _ => return None,
    }
    b.extend((level(2) as f32 * 0.1).to_le_bytes());
    b.extend((level(3) as f32).to_le_bytes());
    if id == skill_id::SACRIFICE_SPIRIT_ATTACK_LIGHT {
        b.extend((level(4) as f32).to_le_bytes());
        b.extend((level(5) as f32).to_le_bytes());
    } else {
        b.extend(level(4).to_le_bytes());
        if id != skill_id::SACRIFICE_SPIRIT_ATTACK_WATER {
            b.extend(level(5).to_le_bytes());
        }
        if id == skill_id::SACRIFICE_SPIRIT_ATTACK_FIRE {
            b.extend(level(6).to_le_bytes());
            b.push(level(7) as u8);
            b.push(level(8) as u8);
        }
    }
    Some((if matches!(id, skill_id::SACRIFICE_SPIRIT_ATTACK_FIRE
        | skill_id::SACRIFICE_SPIRIT_ATTACK_DARK) { 0 } else { bonus }, b))
}

/// 5D9CA7、5D98F9：持续与宠物命中各用一对百分比和固定伤害列。
fn mark_attack(
    r: &CharacterRuntime,
    on_hit: bool,
    m: &mut SkillModifierChain,
) -> Option<(i32, i16)> {
    let skill = GetSkill(&r.skills, skill_id::TARGET_IT).filter(|s| s.level > 0)?;
    let col = i32::from(on_hit);
    let percent = GetAttackBonusRate(skill, 2 + col, Some(m));
    let (bonus, fixed) = crate::jobs::basic::skill_damage_parts(percent, GetPower(skill, 6 + col, Some(m))).ok()?;
    Some((fixed, bonus as i16))
}

impl PlayerCharacter {
    /// 829110…82A1D3 跨席派生只能从已验证精灵的状态 21 进入。使用施法者技能、来源和物件表。
    pub(crate) fn receive_sacrifice_object(
        &mut self,
        body: &[u8],
        seat: u8,
        index: u16,
    ) -> Result<bool> {
        let Some(mage) = self.profession.mage() else {
            return Ok(false);
        };
        mage.support.receive_sacrifice(
            &self.runtime,
            &mut self.objects,
            &mut self.skill_environment.modifier,
            body,
            seat,
            index,
        )
    }

    /// 829224、8295C6、829AB4、829EB8 已由调用者确认精灵控制权，直接来源沿用原角色。
    pub(crate) fn sacrifice_attack(
        &mut self,
        id: i32,
        pos: [i32; 3],
        right: bool,
        targets: &[[i32; 3]],
    ) -> Result<()> {
        let Some(mage) = self.profession.mage() else {
            return Ok(());
        };
        mage.support.create_sacrifice(
            &self.runtime,
            &mut self.objects,
            &mut self.skill_environment.modifier,
            id,
            pos,
            right,
            targets,
        )
    }
}

impl Support {
    /// 先按原精灵属性消费实际创建包，仅为新创建的物件指定独立控制者，拒绝时不转交其他模板。
    fn receive_sacrifice(
        &self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        mods: &mut SkillModifierChain,
        body: &[u8],
        seat: u8,
        index: u16,
    ) -> Result<bool> {
        let start = world.instances.len();
        let accepted = match index {
            FIRE_SACRIFICE => self.receive(
                r,
                world,
                mods,
                StationaryObjectPacket::<27>::decode_body(body)?,
                seat,
            )?,
            DARK_SACRIFICE => self.receive(
                r,
                world,
                mods,
                StationaryObjectPacket::<21>::decode_body(body)?,
                seat,
            )?,
            NAIAS_WAVE => self.receive_moving(
                r,
                world,
                mods,
                PassiveObjectPacket::<ParticleMovement>::decode_particle(body)?,
                seat,
            )?,
            crate::jobs::mage::spells::WARNING => self.receive(
                r,
                world,
                mods,
                StationaryObjectPacket::<41>::decode_body(body)?,
                seat,
            )?,
            _ => return Ok(false),
        };
        if !accepted || world.instances.len() == start {
            return Ok(false);
        }
        for o in &mut world.instances[start..] {
            o.bind_separate_controller(false);
        }
        Ok(true)
    }

    /// 829224、8295C6、829AB4、829EB8 共用施法者与本地修正，目标顺序来自精灵控制席。
    fn create_sacrifice(
        &self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        id: i32,
        mut pos: [i32; 3],
        right: bool,
        targets: &[[i32; 3]],
    ) -> Result<()> {
        let Some(t) = self.templates.get(&id) else {
            return Ok(());
        };
        let Some((value, data)) = payload(r, id, m) else {
            return Ok(());
        };
        let owner = r.network_identity;
        match id {
            skill_id::SACRIFICE_SPIRIT_ATTACK_FIRE | skill_id::SACRIFICE_SPIRIT_ATTACK_DARK => Spells::stationary(
                t,
                r,
                world,
                value,
                pos,
                right.into(),
                &data,
                m,
                None,
            )?,
            skill_id::SACRIFICE_SPIRIT_ATTACK_WATER => {
                let s = &r.skills.skills[&id];
                pos[2] = 0;
                for rotation in (0..360).step_by(45) {
                    let mut doc = t
                        .particle
                        .as_deref()
                        .context("missing Naias sacrifice PTL")?
                        .clone();
                    doc.rotation[0] = rotation;
                    doc.life = Some(GetLevelData(s, 0, s.level, None));
                    let p = PassiveObjectPacket {
                        owner: owner.unwrap_or([u16::MAX, 0]),
                        identity: [u16::MAX, 0],
                        secondary: [u16::MAX, 0],
                        index: NAIAS_WAVE,
                        parameter: value,
                        data: data.clone(),
                        motion: moving::movement(&doc, pos, true)?,
                    };
                    Spells::moving(t, r, world, doc.into(), p, m, false)?;
                }
            }
            skill_id::SACRIFICE_SPIRIT_ATTACK_LIGHT => {
                let w = self
                    .warning
                    .as_ref()
                    .context("missing Wisp thunder warning")?;
                for &[x, y, z] in targets {
                    w.install_parameters(
                        world,
                        owner,
                        owner.map(Key::Character),
                        [x, y],
                        [x, y, z],
                        right,
                        t.definition.clone(),
                        None,
                        value,
                        data.clone(),
                        r.resources.now_ms,
                        None,
                    )?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl PlayerCharacter {
    /// 同席使用普通角色物件，异席按 4A8E70 的受体席另取协议身份。
    pub(crate) fn mark_attack(
        &mut self,
        target: Identity,
        position: [i32; 3],
        contact: Option<crate::collision::CollisionBox>,
        now: i32,
    ) -> Result<()> {
        if !IsMyControlObject(&self.runtime) {
            return Ok(());
        }
        let Some(mark) = self.take_mark_contact(target, position, contact, now) else {
            return Ok(());
        };
        let Some(t) = self
            .profession.mage()
            .and_then(|m| m.support.templates.get(&i32::from(MARK_CONTACT)))
        else {
            return Ok(());
        };
        let p = mark.0;
        Spells::stationary(
            t,
            &self.runtime,
            &mut self.objects,
            p.parameter,
            p.position.map(i32::from),
            p.direction,
            &p.data,
            &mut self.skill_environment.modifier,
            None,
        )
    }

    /// 5D9BC6 先检查时钟，5D9BDB 再过滤受体控制权。旁观端也必须推进，以便下一帧接管。
    pub fn advance_mark_timer(&mut self, now: i32) {
        if let Some(mark) = self.profession.mage_mut().and_then(|m| m.support.mark.as_mut()) {
            mark.timer.isOnEvent(now);
        }
    }

    /// 5D9BC3、5D97B0 共用的 48011 载荷，保存原施法者身份。受体控制者负责分配本机物件号。
    pub fn take_mark_contact(
        &mut self,
        target: Identity,
        position: [i32; 3],
        contact: Option<crate::collision::CollisionBox>,
        now: i32,
    ) -> Option<MarkContact> {
        let Some(support) = self.profession.mage_mut().map(|m| &mut m.support) else {
            return None;
        };
        let Some(mark) = &mut support.mark else {
            return None;
        };
        if !matches!(mark.target,Key::Character(id)|Key::Monster(id) if id==target) {
            return None;
        }
        let count = mark
            .expiry
            .iter()
            .filter(|&&end| now.wrapping_sub(end) < 0)
            .count();
        if count == 0 {
            return None;
        }
        let hit = if let Some(mut hit) = contact {
            for i in [1, 2] {
                hit.origin[i] += (self.runtime.damage.random_value() % 60) as f32 - 30.;
            }
            hit
        } else {
            if !mark.timer.isOnEvent(now) {
                return None;
            }
            crate::collision::CollisionBox {
                origin: position.map(|p| p as f32),
                size: [0.; 3],
            }
        };
        let modifier = &mut self.skill_environment.modifier;
        let Some((fixed, bonus)) = mark_attack(&self.runtime, contact.is_some(), modifier) else {
            return None;
        };

        let mut data = [0; 25];
        data[..18].copy_from_slice(
            &crate::passive_object::CNTemporaryHitData {
                target,
                contact: hit,
                reaction: false,
            }
            .encode(),
        );
        data[18] = 1;
        data[19..21].copy_from_slice(&bonus.to_le_bytes());
        data[21..].copy_from_slice(&(count as f32 * 100.).to_le_bytes());
        Some(MarkContact(StationaryObjectPacket {
            owner: Some(self.runtime.network_identity?),
            identity: [u16::MAX, 0],
            index: MARK_CONTACT,
            parameter: fixed,
            direction: true.into(),
            position: hit.origin.map(|p| p as i16),
            data,
        }))
    }

    /// 远端控制者只能为本施法者已登记的同一目标分配物件，层数、伤害和命中类型均从有效技能重算。
    pub fn validate_mark_contact(
        &mut self,
        p: StationaryObjectPacket<25>,
    ) -> Result<Option<MarkContact>> {
        let Some(mark) = self.profession.mage().and_then(|m| m.support.mark.as_ref()) else {
            return Ok(None);
        };
        let data = crate::passive_object::CNTemporaryHitData::decode(&p.data[..18])?;
        let count = mark.expiry.len();
        if self.runtime.hp.dead
            || p.index != MARK_CONTACT
            || p.owner != self.runtime.network_identity
            || p.owner.is_none()
            || !p.direction.horizontal()
            || !p.direction.initial_right()
            || p.identity[1] == u16::MAX
            || p.data[17] != 0
            || !matches!(mark.target,Key::Monster(uid)|Key::Character(uid) if uid==data.target)
            || count == 0
            || data.reaction
            || p.data[18] != 1
            || data.contact.origin.map(|v| v as i16) != p.position
            || data.contact.size.iter().any(|v| *v < 0.)
            || p.data[21..] != (count as f32 * 100.).to_le_bytes()
            || ![false, true].into_iter().any(|hit| {
                mark_attack(&self.runtime, hit, &mut self.skill_environment.modifier)
                    .is_some_and(|(v, b)| p.parameter == v && p.data[19..21] == b.to_le_bytes())
            })
        {
            return Ok(None);
        }
        Ok(Some(MarkContact(p)))
    }
}

/// 6BE920 的十八字节及 5D9AD0 的七字节尾部始终保存在一起，不能混入石化破碎的 48011。
pub struct MarkContact(StationaryObjectPacket<25>);

impl MarkContact {
    /// 51E7F0 从目标所属席取号，攻击属性仍由 .owner 指向的施法者提供。
    pub fn assign(&mut self, seat: u8, allocator: &mut ObjectWorld) -> Result<()> {
        self.0.identity = [passive_network(seat), allocator.allocate_id()?];
        Ok(())
    }

    /// 复用 48011 公共即时命中数据，位置和大小沿用 6BE920 的窄化结果。
    pub fn status(&self) -> dnf_protocol::peer::StatusObjectPacket {
        let p = &self.0;
        let word = |offset| u16::from_le_bytes([p.data[offset], p.data[offset + 1]]);
        dnf_protocol::peer::StatusObjectPacket {
            owner: p.owner,
            identity: p.identity,
            index: p.index,
            parameter: p.parameter,
            position: p.position,
            target: [word(0), word(2)],
            contact: std::array::from_fn(|i| word(4 + i * 2) as i16),
            keep_damage_reaction: false,
        }
    }

    /// 角色即时命中的 13 仍需核实原始接触框，借用同席物件的 6BE9D0 数据读取和绑定。
    pub fn bind_character(&self, object: &mut crate::passive_object::PassiveObject) -> Result<()> {
        object.bind_temporary_contact(&self.0.data)
    }

    /// 6BE9D0 追加字段写入本次攻击副本，未覆盖的部分仍沿用原 ATK。
    pub fn configure(&self, attack: &mut crate::attack::AttackInfo) {
        let b = &self.0.data;
        SetAddWeaponDamage(attack, b[18] != 0);
        SetCurrentAttackBonusRate(attack, i32::from(i16::from_le_bytes([b[19], b[20]])));
        attack.damage_rate_percent = f32::from_le_bytes([b[21], b[22], b[23], b[24]]);
    }

    /// 13h 必须与先前发来的 15h 精确匹配，拒绝替换接触点和受体。
    pub fn matches(&self, p: &dnf_protocol::peer::HitPacket) -> bool {
        let Ok(d) = crate::passive_object::CNTemporaryHitData::decode(&self.0.data[..18]) else {
            return false;
        };
        p.attacker == self.0.identity
            && p.target == d.target
            && (p.contact_x_bits, p.contact_remaining)
                == crate::combat::hit_dispatch::quantize_hit_contact(d.contact)
    }

    /// 发包保留二十五字节和实际分配的网络号。
    pub fn message(&self) -> dnf_protocol::nudp::PeerMessage {
        self.0.message()
    }
}

/// 与魔法师其他原生投射物共用席位域、直接来源和重复号检查。
fn accepts(
    r: &CharacterRuntime,
    world: &ObjectWorld,
    owner: Option<Identity>,
    id: Identity,
    seat: u8,
) -> bool {
    owner.is_some()
        && owner == r.network_identity
        && id[0] == passive_network(seat)
        && id[1] != u16::MAX
        && Some(id) != owner
        && !world.instances.iter().any(|o| o.peer_id == Some(id))
}

impl Support {
    /// 751614 和 8293A3 分别只改寿命、寿命和角度。拒绝其他运动字段的偏差。
    pub(in crate::jobs) fn receive_moving(
        &self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: PassiveObjectPacket<ParticleMovement>,
        seat: u8,
    ) -> Result<bool> {
        if p.secondary != [u16::MAX, 0]
            || !accepts(r, world, Some(p.owner), p.identity, seat)
            || !world.permits_creation(Some(Key::Character(p.owner)), u32::from(p.index))
        {
            return Ok(false);
        }
        let id = match p.index {
            TARGET_IT_BALL => skill_id::TARGET_IT,
            NAIAS_WAVE => skill_id::SACRIFICE_SPIRIT_ATTACK_WATER,
            _ => return Ok(false),
        };
        let Some(t) = self.templates.get(&id) else {
            return Ok(false);
        };
        let Some(s) = GetSkill(&r.skills, id).filter(|s| s.level > 0) else {
            return Ok(false);
        };
        let mut doc = t.particle.as_deref().context("missing summon PTL")?.clone();
        if id == skill_id::TARGET_IT {
            if p.parameter != 0 || !p.data.is_empty() {
                return Ok(false);
            }
            doc.life = Some(GetLevelData(s, 5, s.level, Some(m)));
        } else {
            let angle = i32::from(p.motion.rotation[0]);
            if !(0..360).contains(&angle)
                || angle % 45 != 0
                || p.motion.position[2] != 0
                || !p.motion.right
                || !payload(r, id, m).is_some_and(|(v, b)| v == p.parameter && b == p.data)
            {
                return Ok(false);
            }
            doc.rotation[0] = angle;
            doc.life = Some(GetLevelData(s, 0, s.level, None));
        }
        if moving::movement(&doc, p.motion.position, p.motion.right)? != p.motion {
            return Ok(false);
        }
        Spells::moving(t, r, world, doc.into(), p, m, true)?;
        Ok(true)
    }

    /// 火暗的附加字节和雷击预警分别校验，实际落雷继续由 48012 的通用子物件校验。
    pub(in crate::jobs) fn receive<const N: usize>(
        &self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: StationaryObjectPacket<N>,
        seat: u8,
    ) -> Result<bool> {
        if !p.direction.horizontal()
            || !accepts(r, world, p.owner, p.identity, seat)
            || !world.permits_creation(p.owner.map(Key::Character), u32::from(p.index))
        {
            return Ok(false);
        }
        let id = match (p.index, N) {
            (FIRE_SACRIFICE, 27) => skill_id::SACRIFICE_SPIRIT_ATTACK_FIRE,
            (DARK_SACRIFICE, 21) => skill_id::SACRIFICE_SPIRIT_ATTACK_DARK,
            (crate::jobs::mage::spells::WARNING, 41) => skill_id::SACRIFICE_SPIRIT_ATTACK_LIGHT,
            (MARK_CONTACT, 25) => i32::from(MARK_CONTACT),
            _ => return Ok(false),
        };
        let Some(t) = self.templates.get(&id) else {
            return Ok(false);
        };
        if id == i32::from(MARK_CONTACT) {
            let Some(mark) = self.mark.as_ref() else {
                return Ok(false);
            };
            let data = crate::passive_object::CNTemporaryHitData::decode(&p.data[..18])?;
            let count = mark.expiry.len();
            if !matches!(mark.target,Key::Monster(uid)|Key::Character(uid) if uid==data.target)
                || count == 0
                || data.reaction
                || p.data[18] != 1
                || data.contact.origin.map(|v| v as i16) != p.position
                || p.data[21..] != (count as f32 * 100.).to_le_bytes()
                || ![false, true].into_iter().any(|hit| {
                    mark_attack(r, hit, m)
                        .is_some_and(|(v, b)| p.parameter == v && p.data[19..21] == b.to_le_bytes())
                })
            {
                return Ok(false);
            }
        } else {
            if GetSkillLevel(&r.skills, SACRIFICE_SPIRIT) <= 0 {
                return Ok(false);
            }
            let Some((value, bytes)) = payload(r, id, m) else {
                return Ok(false);
            };
            if id == skill_id::SACRIFICE_SPIRIT_ATTACK_LIGHT {
                let Some(w) = self.warning.as_ref() else {
                    return Ok(false);
                };
                let position = [
                    p.position[0],
                    p.position[1],
                    i16::from_le_bytes(p.data[10..12].try_into()?),
                ];
                let header = WarningData {
                    index: WISP_THUNDER,
                    level: value,
                    position,
                    direction: u8::from(p.direction.initial_right()),
                    speed: w.params[2].try_into()?,
                };
                if p.parameter != w.params[3]
                    || p.position[2] != 0
                    || header.with_additional_data(None, &bytes) != p.data
                {
                    return Ok(false);
                }
                let [x, y, z] = position.map(i32::from);
                w.install_parameters(
                    world,
                    p.owner,
                    p.owner.map(Key::Character),
                    [x, y],
                    [x, y, z],
                    p.direction.initial_right(),
                    t.definition.clone(),
                    None,
                    value,
                    bytes,
                    r.resources.now_ms,
                    Some(p.identity),
                )?;
                return Ok(true);
            }
            if value != p.parameter || p.data.as_slice() != bytes {
                return Ok(false);
            }
        }
        Spells::stationary(
            t,
            r,
            world,
            p.parameter,
            p.position.map(i32::from),
            p.direction,
            &p.data,
            m,
            Some(p.identity),
        )?;
        Ok(true)
    }
}
