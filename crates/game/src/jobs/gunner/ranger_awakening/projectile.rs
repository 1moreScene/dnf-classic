//! 6761B2、67880A 的范围弹。命中只来自一枚枪械 OBJ，另外两枚动画独立于主体生命周期。
use crate::global::attack::{GetAttackInfoHitDelayRateDamager, SetAttackInfoHitDelayRateDamager, SetCurrentAttackeHitStunTime};
use crate::global::animation::SetfRotateAngle;
use crate::global::attack::GetCurrentAttackBonusRate;
use crate::global::object::GetState;
use crate::global::skill::{GetAttackBonusRate, GetIntData};
use super::*;

pub(in crate::jobs::gunner) struct DesperadoBullet {
    body: [EffectClip; 2],
    effect: EffectClip,
}

impl DesperadoBullet {
    /// 678797…678AEC 的两套攻击框与共用的弹道动画。
    pub(in crate::jobs::gunner) fn load(a: &Archive) -> Result<Self> {
        Ok(Self {
            body: [
                EffectClip::load(a, "character/gunner/effect/animation/bullet/desperado.ani")?,
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/bullet/desperadoaerial.ani",
                )?,
            ],
            effect: EffectClip::load(
                a,
                "character/gunner/effect/animation/bullet/desperadoeffect.ani",
            )?,
        })
    }

    /// 679964 取施放者状态，6776B0…67778F 把地下城或决斗场对应列叠加到武器 ATK。
    pub(in crate::jobs::gunner) fn install(
        &self,
        o: &mut PassiveObject,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let aerial = GetState(&r.action).job::<GunnerState>() == Some(GunnerState::Desperado);
        let s = &r.skills.skills[&DESPERADO];
        let a = o.attack.as_mut().context("missing Desperado bullet ATK")?;
        a.damage_bonus = GetCurrentAttackBonusRate(a)
            .wrapping_add(GetAttackBonusRate(s, if aerial { 4 } else { 0 }, Some(m)) - 100);
        a.human_damage_rate = GetIntData(s, 5, Some(m)) as f32;
        let pause = a.hit_integer.wrapping_mul(GetIntData(s, 0, Some(m))) / 100;
        SetCurrentAttackeHitStunTime(a, pause);
        let scale = GetIntData(s, 1, Some(m)) as f32;
        let rate = (f64::from(GetAttackInfoHitDelayRateDamager(a)) * f64::from(scale) * f64::from(0.01_f32)) as f32;
        SetAttackInfoHitDelayRateDamager(a, rate);
        let rotation = if aerial {
            (r.damage.random_value() % 628) as f32 * 0.01
        } else {
            0.
        };
        o.install_area_bullet(&self.body[usize::from(aerial)], rotation, now)?;
        o.desperado = true;
        let [x, y, z] = o.position();
        let right = o.motion.right;
        for _ in 0..2 {
            let mut draw = |n: u32| (r.damage.random_value() % n) as i32;
            let [dx, dy, dz] = if aerial {
                [draw(200) - 100, draw(100) - 60, draw(150) - 100]
            } else {
                [draw(50), draw(30) - 15, draw(110) - 80]
            };
            let (lo, hi) = if !aerial {
                (-0.1, 0.1)
            } else if dx < -50 {
                (-2.09, 2.09)
            } else if dx > 50 {
                (1.04, 5.28)
            } else {
                (0., 6.28)
            };
            let mut effect = self.effect.CreateDrawOnlyObject(
                now,
                [x + if right { dx } else { -dx }, y + dy, z + dz],
                right,
            )?;
            SetfRotateAngle(
                &mut effect.animation,
                interpolate_range(lo, hi, draw(999), 1000) as f32,
            );
            o.register_independent_effect(effect);
        }
        Ok(())
    }
}
