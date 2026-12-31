//! 22272 的 669190 实际绘制及 66C0F0 状态 3 爆炸。图形层没有额外攻击资格。
use crate::global::animation::{AnimationProc, SetfRotateAngle};
use crate::global::motion::GetUniformVelocity;
use crate::{
    character::action_effects::CNDrawTail,
    numeric::truncate_i32,
    passive_object::{AttachedClip, EffectClip, PassiveObject, WorldAnimation},
    random::interpolate_range,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::{Archive, passive_object::PassiveObjectDocument};
use std::cell::RefCell;

pub(super) struct Laser {
    explosion: Vec<AttachedClip>,
    beams: Vec<EffectClip>,
}

/// 同一对象连续绘制的历史由对象自己保管，不能被另一个 22272 或远端同序号对象复用。
#[derive(Default)]
pub(super) struct Tail(RefCell<Option<Flight>>);
struct Flight {
    shape: CNDrawTail,
    frames: Vec<WorldAnimation>,
}

impl Laser {
    /// 66A3BF 的格式串按 OBJ 目录展开为 Laser1…5；爆炸动画由同一 OBJ 的 ETC 1…4 指定。
    pub(super) fn load(a: &Archive, owner: &str, d: &PassiveObjectDocument) -> Result<Self> {
        ensure!(d.motions.len() >= 5, "G-0 激光缺少 ETC 4");
        let explosion = [1, 1, -2, -1]
            .into_iter()
            .enumerate()
            .map(|(i, layer)| AttachedClip::load(a, owner, &d.motions[1 + i], 0, layer))
            .collect::<Result<Vec<_>>>()?;
        let beams = [
            "passiveobject/character/gunner/animation/g0/laser1.ani",
            "passiveobject/character/gunner/animation/g0/laser2.ani",
            "passiveobject/character/gunner/animation/g0/laser3.ani",
            "passiveobject/character/gunner/animation/g0/laser4.ani",
            "passiveobject/character/gunner/animation/g0/laser5.ani",
        ]
        .into_iter()
        .map(|path| EffectClip::load(a, path))
        .collect::<Result<Vec<_>>>()?;
        Ok(Self { explosion, beams })
    }

    /// 66A2D4…66A403。114F90C 取低中高档，D2AE74 的 0.6 决定第一张图的连续段长度。
    fn flight(&self, quality: usize, started: i32, origin: [i32; 3]) -> Result<Flight> {
        let n = *[20, 30, 40].get(quality).context("G-0 激光特效档位越界")?;
        let head = truncate_i32(f64::from(n) * f64::from(0.6_f32));
        let mut frames = Vec::with_capacity(n as usize);
        for i in 0..n {
            let index = if i < head {
                1
            } else {
                GetUniformVelocity(2., 6., i - head, n - head).min(5)
            };
            frames.push(self.beams[index as usize - 1].CreatePooledObject(started, origin, true)?);
        }
        let shape = CNDrawTail::distance_records((0..n as usize).map(|i| (i, 9)).collect(), false);
        Ok(Flight { shape, frames })
    }

    /// 66A41F、66C121…66C319。主 ANI 与两层亮光覆盖 Flip 3，外围两层共享一次角度和倍率抽样。
    pub(super) fn explode(&self, o: &mut PassiveObject, now: i32, _origin: [i32; 3]) -> Result<()> {
        use super::visual::random;
        o.g0_laser_impact();
        o.animation
            .as_mut()
            .context("G-0 激光爆炸缺少 ETC 0")?
            .set_flip_type(3);
        for clip in &self.explosion[..2] {
            let mut a = clip.start(now, 0.)?;
            a.clock.set_flip_type(3);
            a.clock.detach_on_finish = true;
            a.scale = interpolate_range(0.4, 0.8, random(o, now, 100), 99) as f32;
            let distance = truncate_i32((1. - f64::from(a.scale)) * 170.) as f32;
            let dy = random(o, now, 100);
            let dx = random(o, now, 100);
            a.offset = [dx, dy].map(|v| GetUniformVelocity(-distance, distance, v, 99));
            o.attached.push(a);
        }
        let angle = crate::global::math::ToRadian(f64::from(random(o, now, 360))) as f32;
        let scale = interpolate_range(0.8, 1.2, random(o, now, 100), 99) as f32;
        for clip in &self.explosion[2..] {
            let mut a = clip.start(now, angle)?;
            a.scale = scale;
            a.clock.detach_on_finish = true;
            o.attached.push(a);
        }
        Ok(())
    }
}

impl Tail {
    /// 6691BC…6691F6 调 63C860 的距离分支。相同位置重复绘制不累积路径，不修改攻击框。
    fn draw(
        &self,
        laser: &Laser,
        o: &PassiveObject,
        quality: usize,
        now: i32,
        mut draw: impl FnMut(usize, &WorldAnimation) -> Result<()>,
    ) -> Result<()> {
        let mut history = self.0.borrow_mut();
        if history.is_none() {
            *history = Some(laser.flight(quality, o.motion.spawn.at, o.position())?);
        }
        let flight = history.as_mut().unwrap();
        flight.shape.advance(o.position());
        for (slot, _, position, angle) in flight.shape.rotated_samples() {
            let frame = &mut flight.frames[slot];
            frame.position = position;
            AnimationProc(&mut frame.animation, now)?;
            SetfRotateAngle(&mut frame.animation, angle);
            draw(slot, frame)?;
        }
        Ok(())
    }
}

impl PassiveObject {
    /// 669190 在 4A8550 的普通绘制遍之后，只为状态 2 的激光提交 CNDrawTail。
    pub fn draw_g0_tail(
        &self,
        quality: usize,
        now: i32,
        draw: impl FnMut(usize, &WorldAnimation) -> Result<()>,
    ) -> Result<()> {
        if let Some((laser, tail)) = self.laser_tail() {
            tail.draw(laser, self, quality, now, draw)?;
        } else if quality != 0
            && let super::factory::Class::CNG0(res) = &self.definition.class
            && !res.smoke.is_empty()
            && let Some(super::Instance::Projectile(f)) = self.additional.g0.as_deref()
        {
            // 66B669 的低档没有烟。669120 在爆炸后仍绘制余烟，直到 668B90 析构。
            f.smoke
                .borrow_mut()
                .draw(Some(self.position()), 35, now, &res.smoke, draw)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::passive_object::at_mechanic::visual::fixture;

    /// 669190 在实际绘制才更新轨迹。三档和双方向均不能因一帧重复绘制增加亮度层或攻击框。
    #[test]
    fn at_mechanic_laser_trail_and_explosion() -> Result<()> {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &Default::default(),
        )?;
        let (owner, d) = PassiveObjectDocument::load(&pvf, 22272)?;
        let laser = Laser::load(&pvf, &owner, &d)?;
        let primary = AttachedClip::load(&pvf, &owner, &d.motions[0], 0, 0)?;
        for (quality, count) in [20, 30, 40].into_iter().enumerate() {
            for right in [true, false] {
                let mut o = fixture(&pvf, 22272, right)?;
                let origin = o.position();
                let tail = Tail::default();
                tail.draw(&laser, &o, quality, 0, |_, _| unreachable!())?;
                o.motion.position[0] += if right { 420. } else { -420. };
                let mut samples = Vec::new();
                for _ in 0..2 {
                    let mut pass = Vec::new();
                    tail.draw(&laser, &o, quality, 100, |n, a| {
                        pass.push((n, a.position, a.path, a.animation.rotation));
                        Ok(())
                    })?;
                    assert_eq!(pass.len(), count);
                    assert!(pass[0].2.ends_with("laser5.ani"));
                    assert!(pass[count - 1].2.ends_with("laser1.ani"));
                    samples.push(pass);
                }
                assert_eq!(samples[0], samples[1]);
                assert!(o.attack_boxes().is_empty());
                o.animation = Some(primary.start(110, 0.)?.clock);
                let boxes = o.attack_boxes();
                laser.explode(&mut o, 110, origin)?;
                assert_eq!(o.attack_boxes(), boxes);
                assert_eq!(o.animation.as_ref().unwrap().flip_type, Some(3));
                assert_eq!(
                    o.attached
                        .iter()
                        .map(|a| a.clock.flip_type)
                        .collect::<Vec<_>>(),
                    [Some(3), Some(3), None, None]
                );
                assert_eq!(o.attached[2].clock.rotation, o.attached[3].clock.rotation);
                assert_eq!(o.attached[2].scale, o.attached[3].scale);
            }
        }
        Ok(())
    }
}
