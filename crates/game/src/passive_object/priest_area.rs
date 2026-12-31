//! CNGraspHandOfAnger 的第二击和 CNRisingArea 的附层。对象的第一次碰撞沿用公共 ATK。
use crate::global::animation::GetAnimationFrameIndex;
use crate::global::attack::SetCurrentAttackPower;
use super::*;
use crate::{attack::AttackActiveStatus, character::active_status::ActiveStatus};

pub(super) struct Grasp {
    damage: i32,
    hold: AttackActiveStatus,
}

impl Grasp {
    /// D6B524 +374 → 5F87B0。概率和等级都是单精度，持续时间是整数毫秒。
    pub(super) fn read(r: &mut dnf_protocol::Reader<'_>) -> Result<Self> {
        let damage = r.u32()? as i32;
        let probability = f32::from_bits(r.u32()?);
        let level = f32::from_bits(r.u32()?);
        ensure!(
            probability.is_finite() && level.is_finite(),
            "invalid grasp status"
        );
        Ok(Self {
            damage,
            hold: AttackActiveStatus {
                status: ActiveStatus::Hold as i32,
                probability,
                level: crate::numeric::truncate_i32(f64::from(level)),
                duration: r.u32()? as i32,
                parameters: vec![],
            },
        })
    }
}

impl PassiveObject {
    /// 5F8910 在公共 4A8980 之后比较主体帧。即使跨帧也只重开一次命中，并保留原有异常。
    pub(super) fn advance_grasp(&mut self) -> Result<()> {
        if self
            .animation
            .as_ref()
            .and_then(|clock| GetAnimationFrameIndex(clock))
            .is_some_and(|frame| frame >= 5)
            && let Some(grasp) = self.additional.grasp.take()
        {
            self.history.reset_for_attack();
            let attack = self
                .attack
                .as_mut()
                .context("missing GraspHandOfAnger ATK")?;
            SetCurrentAttackPower(attack, grasp.damage as f32 * self.fixed_damage_scale);
            if let Some(slot) = attack.active_status.iter_mut().find(|s| s.status == 18) {
                *slot = grasp.hold;
            }
            "GHOANGER_HIT_02".clone_into(&mut attack.hit_wav);
        }
        Ok(())
    }
}
