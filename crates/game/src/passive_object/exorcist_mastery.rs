//! CNPriest 两种武器精通的接触物件。创建时固定受体，之后的命中仍用 13h。
use crate::character::active_status::ActiveStatus;
use crate::global::attack::SetAttackInfoHitDelayRateDamager;
use crate::global::attack::{
    SetCurrentAttackBonusRate, SetCurrentAttacknBackForce, SetCurrentAttacknUpForce,
};
use super::{AttachedClip, ObjectDefinition, ObjectWorld};
use crate::{attack::AttackInfo, character::movement::MovementDirection, collision::CollisionBox};
use anyhow::{Context, Result};
use dnf_protocol::peer::StationaryObjectPacket;
use dnf_pvf::Archive;
use std::sync::Arc;

pub(crate) const SCYTHE: u16 = 24027;
pub(crate) const AXE: u16 = 24028;

pub(crate) struct MasteryHit {
    definition: Arc<ObjectDefinition>,
    attached: Option<AttachedClip>,
}

impl MasteryHit {
    /// 615EB5、615EF1 的两种构造模式，仅 6AE36A 读取镰刀 OBJ 的额外动作。
    pub(crate) fn load(a: &Archive, index: u16) -> Result<Self> {
        let definition = Arc::new(ObjectDefinition::load(a, index.into())?);
        let attached = if index == SCYTHE {
            let motion = definition
                .document
                .motions
                .first()
                .context("镰刀精通缺少附加动作")?;
            Some(AttachedClip::load(a, &definition.owner, motion, 0, 1)?)
        } else {
            None
        };
        Ok(Self {
            definition,
            attached,
        })
    }

    /// 6AE0B0 在单个接触框调用 4FAF50，单次接触结束后由 OBJ 动画末帧负责销毁。
    pub(crate) fn spawn(
        &self,
        objects: &mut ObjectWorld,
        p: StationaryObjectPacket<0>,
        data: Vec<u8>,
        source: &AttackInfo,
        now: i32,
        controlling: bool,
        random: u32,
    ) -> Result<()> {
        let point = p.position.map(f32::from);
        // 75B3E9、75F61C 发 15h 前已执行 449870，反向恢复原 +338。
        let direction = if p.direction.initial_right() {
            MovementDirection::Left
        } else {
            MovementDirection::Right
        };
        let scale = p.parameter as f32 * 0.01;
        let degrees = match source.attack_direction {
            0 => 45,
            2 => -45,
            _ => 0,
        } + (random % 20) as i32
            - 10;
        let rotation = crate::global::math::ToRadian(degrees as f32);
        crate::global::projectile::SendCreatePassiveObjectPacket(
            objects,             self.definition.clone(),
            p,
            data,
            now,
            controlling,
            |o, data| {
                let mut reader = dnf_protocol::Reader::new(data);
                let key = reader.u32()?;
                let target = [(key >> 16) as u16, key as u16];
                o.bind_animated_contact(
                    target,
                    CollisionBox {
                        origin: point,
                        size: [0.; 3],
                    },
                    [0, 1],
                    controlling,
                    direction,
                );
                let attack = o.attack.as_mut().context("精通物件缺少 ATK")?;
                SetAttackInfoHitDelayRateDamager(attack, scale);
                SetCurrentAttacknBackForce(attack, source.push_aside);
                SetCurrentAttacknUpForce(attack, source.lift_up);
                attack.knuck_back = source.knuck_back;
                if let Some(layer) = &self.attached {
                    let level = reader.u16()?.into();
                    let duration = reader.u32()? as i32;
                    let damage = reader.u32()? as i32;
                    if let Some(slot) = attack.first_empty_status() {
                        slot.status = ActiveStatus::Bleeding as i32;
                        slot.probability = 100.;
                        slot.level = level;
                        slot.duration = duration;
                        slot.parameters = vec![damage];
                    }
                    o.attached.push(layer.start(now, rotation)?);
                } else {
                    SetCurrentAttackBonusRate(attack, i32::from(reader.u16()? as i16));
                }
                reader.finish()?;
                o.animation.as_mut().context("精通物件缺少主动作")?.rotation = rotation;
                Ok(())
            },
        )?;
        Ok(())
    }
}
