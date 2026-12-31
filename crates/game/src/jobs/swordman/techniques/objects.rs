//! 物件创建、接收和本次技能参数交接。
use crate::jobs::constants::swordman as skill_id;
use super::*;

impl Techniques {
    /// 79AD15、78B3B1 共用同一份技能前置与创建参数，接收端也从角色技能复核。
    pub(super) fn parameter(index: u16, kind: SwordmanWeapon, v: &mut Values<'_>) -> Option<i32> {
        match index {
            20013 if v.rank(skill_id::BREMEN)>0 => Some(v.rank(skill_id::BREMEN)),
            20012 if v.rank(skill_id::SAYA)>0 => Some(v.rank(skill_id::SAYA)),
            20018 if v.rank(skill_id::RELEASE_WAVE)>0 => Some(v.damage(skill_id::RELEASE_WAVE,0)),
            20011 if v.rank(skill_id::KHAZAN)>0 => Some(v.rank(skill_id::KHAZAN)),
            20001 if v.rank(skill_id::NORMAL_WAVE)>0 => Some(v.rank(skill_id::NORMAL_WAVE)),
            20002 if v.rank(skill_id::ICE_WAVE)>0 => Some(v.rank(skill_id::ICE_WAVE)),
            20024 | 20025 if v.rank(skill_id::FIRE_WAVE)>0 => Some(v.rank(skill_id::FIRE_WAVE)),
            20016 if v.rank(skill_id::ASHEN_FORK) > 0 => Some(v.damage(skill_id::ASHEN_FORK, 1)),
            20029
                if v.rank(skill_id::RAPID_MOVE_SLASH) > 0 || v.rank(skill_id::FRENZY)>0
                    || kind == LightSword && v.rank(skill_id::WEAPON_COMBO) > 0
                    || v.rank(AIR_CHAIN_SLASH) > 0 && v.unlocked(kind, &[(Katana, 1)]) =>
            {
                Some(0)
            }
            20039 => Self::guard_data(kind, v).map(|w| w.0),
            20020 if v.rank(skill_id::DASH_ATTACK_MULTI_HIT) > 0 && v.unlocked(kind, &[(LightSword, 0)]) => Some(v.percent(skill_id::LIGHT_SWORD_MASTERY, 2) - 100),
            20030 if v.rank(skill_id::CHARGE_CRASH) > 0 && v.unlocked(kind, &[(GreatSword, 2), (Blunt, 1)]) => Some(if kind == GreatSword {
                v.damage(skill_id::HEAVY_SWORD_MASTERY, 2)
            } else {
                v.damage(skill_id::BLUNT_MASTERY, 4)
            }),
            _ => None,
        }
    }

    /// 4FA8F0 根据角色朝向偏移，创建后交由 ObjectWorld 管理碰撞、寿命和网络编号。
    pub(crate) fn emit(
        &mut self,
        r: &mut CharacterRuntime,
        objects: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        kind: SwordmanWeapon,
    ) -> Result<()> {
        self.emit_drive(r,objects)?;
        self.emit_moon(r,objects)?;
        for explosion in std::mem::take(&mut objects.bead_explosions) {
            if IsMyControlObject(r) {
                self.create_bead_explosion(r,objects,explosion,None,r.resources.now_ms)?;
            }
        }
        if IsMyControlObject(r) && self.loaded.contains(&skill_id::WAVE_EYE) {
            self.emit_eye(r, objects, modifier)?;
        }
        if IsMyControlObject(r)
            && GetState(&r.action).job::<State>() == Some(State::HellbenterFinish)
            && r.resources
                .motions
                .motion_snapshot()
                .is_some_and(|m| GetCurrentFrameIndex(&m) >= 3)
            && !self.hell.emitted
        {
            self.create_column(r, objects, None, r.resources.now_ms)?;
        }
        if IsMyControlObject(r) && self.blast.pending {
            self.emit_blast(r,objects,modifier)?;
        }
        if IsMyControlObject(r) && self.illusion.pending.is_some() {
            self.illusion.emit(r, objects, &self.objects, modifier)?;
        }
        for spawn in std::mem::take(&mut objects.wave_children) {
            if IsMyControlObject(r) {
                self.create_owned_object(r, objects, modifier, spawn)?;
            }
        }
        let Some(index) = self.pending.take() else {
            return Ok(());
        };
        if !IsMyControlObject(r) {
            return Ok(());
        }
        if matches!(index,20014|20026|20040|20053|KALLA_GROUND|KALLA_AIR) {
            return self.emit_ghost(index,r,objects,modifier);
        }
        if index == 20019 {
            self.grand.spawn(r, objects, &self.objects, modifier, None, r.resources.now_ms)?;
            return Ok(());
        }
        let Some(parameter) = Self::parameter(
            index,
            kind,
            &mut Values {
                skills: &r.skills,
                modifier,
            },
        ) else {
            return Ok(());
        };
        let right = GetDirection(&r.resources) == Direction::Right;
        let mut position = r.position();
        if matches!(index, 20011..=20013) {
            position[0]+=if right{122}else{-122};
        } else if index == 20002 {
            position[0] += if right { 100 } else { -100 };
            position[1] -= 4;
        } else if index == 20030 {
            position[0] += if right { 120 } else { -120 };
        } else if !matches!(index, 20001 | 20018 | 20024) {
            position[1] += 1;
            position[2] += 1;
        }
        self.create_owned_object(
            r,
            objects,
            modifier,
            crate::passive_object::OwnedSpawn {
                index,
                position,
                parameter,
                right,
            },
        )
    }

    /// 4FA8F0 和后继物件直接调用的 4FA3A0 在绝对坐标确定后共用创建、初始化及 15 消息。
    pub(super) fn create_owned_object(
        &self,
        r: &CharacterRuntime,
        objects: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        spawn: crate::passive_object::OwnedSpawn,
    ) -> Result<()> {
        let crate::passive_object::OwnedSpawn {
            index,
            position,
            parameter,
            right,
        } = spawn;
        let definition = self
            .objects
            .get(&index)
            .context("missing swordman object")?
            .clone();
        let id = objects.create_at_level(
            definition,
            position.map(|v| v as f32),
            right,
            r.resources.now_ms,
            parameter,
        )?;
        if matches!(index, 20011..=20013) {
            Self::install_ghost(
                objects,
                id,
                &r.attributes,
                &mut Values {
                    skills: &r.skills,
                    modifier,
                },
            )?;
        }
        if matches!(index, 20001..=20007 | 20024 | 20025) {
            Self::install_wave(
                objects,
                id,
                &mut Values {
                    skills: &r.skills,
                    modifier,
                },
            )?;
        }
        if let Some(owner) = r.network_identity {
            let o = objects
                .instances
                .iter_mut()
                .find(|o| o.id == id)
                .context("missing swordman instance")?;
            let packet = StationaryObjectPacket {
                owner: Some(owner),
                identity: o.local_identity(),
                index,
                parameter,
                direction: if right {
                    ObjectDirection::Right
                } else {
                    ObjectDirection::Left
                },
                position: position.map(|v| v as i16),
                data: [],
            };
            o.stationary_creation =
                Some(Box::new(crate::passive_object::StationaryCreation::Empty(
                    packet,
                    if index == 20020 { owner } else { [u16::MAX, 0] },
                )));
        }
        Ok(())
    }

    /// 641160 三种鬼神按同一来源的等级和装备修正取值。萨亚的伤害和冰冻分别取列。
    pub(super) fn install_ghost(objects: &mut ObjectWorld, id: u32, attributes: &crate::character::attributes::CharacterAttributes, v: &mut Values<'_>) -> Result<()> {
        let o = objects
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing CNGhost")?;
        if o.definition.index == 20012 {
            let atk = o.attack.as_mut().context("missing Saya attack")?;
            v.install_freeze(atk, 36, o.level, 2)?;
            o.install_saya(
                v.fixed(skill_id::SAYA, 1),
                v.fixed(skill_id::SAYA, 2),
                v.fixed(skill_id::SAYA, 3),
                GetLevelData(&v.skills.skills[&skill_id::SAYA], 1, o.level, Some(v.modifier)),
            )
        } else {
            let skill = if o.definition.index == 20011 { skill_id::KHAZAN } else { skill_id::BREMEN };
            o.install_khazan(
                v.fixed(skill, 1),
                GetLevelData(&v.skills.skills[&skill], 0, o.level, Some(v.modifier)),
                GetLevelData(&v.skills.skills[&skill], 2, o.level, Some(v.modifier)),
                GetLevelData(&v.skills.skills[&skill], 1, o.level, Some(v.modifier)),
                attributes,
                v.modifier.mode,
            )
        }
    }

    /// 944CEE 的无 PTL 分派仅安装一次对象，不在远端状态入口重复发射或结算。
    pub(crate) fn receive(
        &mut self,
        r: &mut CharacterRuntime,
        objects: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        kind: SwordmanWeapon,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let Some(owner) = r.network_identity else {
            return Ok(false);
        };
        let header = PassiveObjectHeader::decode(body)?;
        if matches!(header.index,20021|20038) {
            return self.receive_wave_area(r,objects,modifier,body,header,seat,now);
        }
        if matches!(header.index, 20055..=20058) {
            return self.receive_eye(r, objects, modifier, header, body, seat, now);
        }
        if header.index==20023 {return self.receive_drive(r,objects,body,seat,now);}
        if header.index==48012 {return self.receive_rasa(r,objects,header,body,seat,now);}
        if header.index==20047 && self.objects.contains_key(&20047) {return objects.receive_kalla_fire(self.objects.get(&20047),r,body,seat,now,&ghost::objects::fire_data(&mut Values{skills:&r.skills,modifier}));}
        if matches!(header.index,20014|20015|20026|20040|20053|BLACHE_BODY|KALLA_GROUND|KALLA_AIR) {
            return self.receive_ghost(r,objects,modifier,header,body,seat,now);
        }
        if header.index==20041 {return self.receive_rave(r,objects,modifier,body,seat,now);}
        if header.index == 20027 {
            return self.receive_stand_alone(r, objects, modifier, body, seat, now);
        }
        if matches!(header.index,20043|20044) {
            return self.receive_outrage(r,objects,body,seat,now,header.index);
        }
        if header.index==20052 {
            return self.receive_column(r,objects,body,seat,now);
        }
        if matches!(header.index, 20009 | 20010 | 20031) {
            return self.receive_blast(r,objects,modifier,body,seat,now);
        }
        if matches!(header.index, 20011..=20013 | 20018) {
            use crate::character::state::CastingPhase::*;
            let expected = match header.index {
                20011 => (25, Casting),
                20012 => (36, Casting),
                20013 => (41, Casting),
                _ => (32, Preparing),
            };
            if self.cast_received
                || GetState(&r.action) != Action::Casting
                || r.casting.is_none_or(|c| (c.skill, c.phase) != expected)
            {
                return Ok(false);
            }
        }
        if header.index==20048 {
            return self.receive_bead_explosion(r,objects,body,seat,now);
        }
        if header.index==20032 {
            let p=dnf_protocol::peer::PassiveObjectPacket::decode_body(body)?;
            return self.bead.spawn(r,objects,&self.objects,modifier,Some((p,seat)),now);
        }
        if matches!(header.index, 20008 | 20019) {
            let p = dnf_protocol::peer::PassiveObjectPacket::decode_body(body)?;
            return self.grand.spawn(r, objects, &self.objects, modifier, Some((p, seat)), now);
        }
        if header.index==20050 {
            return self.receive_hop(r,objects,modifier,body,seat,now);
        }
        if matches!(header.index, 20017 | 20049) {
            return self.receive_blood(r, objects, modifier, body, seat, now);
        }
        if header.index==20022 {
            return self.receive_vane(r,objects,modifier,body,seat,now);
        }
        if header.index==20028 {
            return self.receive_gore(r,objects,modifier,body,seat,now);
        }
        if header.index == 20051 {
            return self.receive_hundred(r, objects, modifier, body, seat, now);
        }
        if (20033..=20037).contains(&header.index) {
            return self.illusion.receive(r, objects, &self.objects, modifier, header, body, seat, now);
        }
        let secondary = if header.index == 20020 {
            owner
        } else {
            [u16::MAX, 0]
        };
        let mut v = Values {skills:&r.skills,modifier};
        let valid_parameter = if matches!(header.index, 20011..=20013) {
            v.valid_rank([skill_id::KHAZAN, skill_id::SAYA, skill_id::BREMEN][usize::from(header.index - 20011)], header.parameter)
        } else if matches!(header.index, 20002..=20007) {
            let step = header.parameter >> 16;
            v.rank(skill_id::ICE_WAVE) > 0
                && header.parameter & 0xffff == v.rank(skill_id::ICE_WAVE)
                && (0..v.level(skill_id::ICE_WAVE, 1)).contains(&step)
                && header.index == 20002 + (step % 6) as u16
        } else if header.index == 20059 {
            [false,true].into_iter().any(|back_step| Self::blunt(kind,&mut v,back_step).is_some_and(|(power,_,_)|power==header.parameter))
        } else {
            Self::parameter(header.index,kind,&mut v)==Some(header.parameter)
        };
        if IsMyControlObject(r)
            || header.owner != Some(owner)
            || header.identity[0] != passive_network(seat)
            || objects
                .instances
                .iter()
                .any(|o| o.local_identity() == header.identity)
            || !valid_parameter
        {
            return Ok(false);
        }
        let Some(definition) = self.objects.get(&header.index) else {
            return Ok(false);
        };
        let (position, direction, target) = if header.index == 20016 {
            let p = StationaryObjectPacket::<2>::decode_body(body)?;
            let mut v = Values {
                skills: &r.skills,
                modifier,
            };
            if !p.direction.horizontal() || u16::from_le_bytes(p.data) != v.level(skill_id::ASHEN_FORK, 2) as u16 {
                return Ok(false);
            }
            (p.position, p.direction, Some(p.data.to_vec()))
        } else if header.index == 20059 {
            let p = StationaryObjectPacket::<4>::decode_body(body)?;
            if p.direction != ObjectDirection::Neutral || p.position[2] != 0 {
                return Ok(false);
            }
            (p.position, p.direction, Some(p.data.to_vec()))
        } else if header.index == 20039 {
            let p = StationaryObjectPacket::<10>::decode_body(body)?;
            if !p.direction.horizontal()
                || Self::guard_data(
                    kind,
                    &mut Values {
                        skills: &r.skills,
                        modifier,
                    },
                ) != Some((p.parameter, p.data))
            {
                return Ok(false);
            }
            (p.position, p.direction, Some(p.data.to_vec()))
        } else {
            let p = StationaryObjectPacket::<0>::decode_with_secondary(body, secondary)?;
            if !p.direction.horizontal() {
                return Ok(false);
            }
            (p.position, p.direction, None)
        };
        let id = objects.create_stationary(
            definition.clone(),
            position.map(i32::from),
            direction.initial_right(),
            header.parameter,
            now,
            (header.identity[0], Some(header.identity[1])),
        )?;
        if matches!(header.index, 20011..=20013) {
            Self::install_ghost(objects, id, &r.attributes, &mut Values { skills: &r.skills, modifier })?;
            self.cast_received=true;
        }
        if header.index == 20018 { self.cast_received = true; }
        if matches!(header.index, 20001..=20007 | 20024 | 20025) {
            Self::install_wave(
                objects,
                id,
                &mut Values {
                    skills: &r.skills,
                    modifier,
                },
            )?;
        }
        if let Some(data) = target {
            objects
                .instances
                .iter_mut()
                .find(|o| o.id == id)
                .context("missing impact")?
                .apply_creation_data(&data)?;
        }
        Ok(true)
    }
}
