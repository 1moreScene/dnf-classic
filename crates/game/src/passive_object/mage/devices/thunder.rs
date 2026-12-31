//! 68F800、5D6D90…5D73FB 用独立 ANI 绘制电弧，不能复用它们作碰撞。
use crate::global::animation::{IsEnd, SetfRotateAngle};
use crate::global::motion::GetUniformVelocity;
use super::*;
use crate::{
    numeric::truncate_i32,
    particle_scene::ParticleScene,
};

/// 5D6CB0、5D6E8C 的图形表。每张剪辑在物件定义中只解码一次。
pub(super) fn load(a: &Archive) -> Result<Vec<EffectClip>> {
    [
        "passiveobject/character/mage/animation/fluorecollider/thunder1.ani",
        "passiveobject/character/mage/animation/fluorecollider/thunder2.ani",
        "passiveobject/character/mage/animation/fluorecollider/thunder3.ani",
        "passiveobject/character/mage/animation/fluorecollider/thunder4.ani",
        "passiveobject/character/mage/animation/fluorecollider/thunder5.ani",
        "passiveobject/character/mage/animation/fluorecollider/thunder6.ani",
        "passiveobject/character/mage/animation/fluorecollider/thunder7.ani",
        "passiveobject/character/mage/animation/fluorecollider/thunder_spark.ani",
    ]
    .into_iter()
    .map(|p| EffectClip::load(a, p))
    .collect()
}

struct Draw<'a> {
    clips: &'a [EffectClip],
    output: &'a mut Vec<WorldAnimation>,
    now: i32,
    count: usize,
}

impl Draw<'_> {
    /// 5D6F24 时钟随当前附加对象取样。连续帧不重新建图形，只有变化的槽才替换资源。
    fn put(
        &mut self,
        n: usize,
        position: [i32; 3],
        angle: f32,
        flip: bool,
        elapsed: i32,
        anchor: Option<Identity>,
    ) -> Result<()> {
        let clip = &self.clips[n];
        if self.output.len() == self.count {
            self.output
                .push(clip.CreateDrawOnlyObject(self.now, position, !flip)?);
        }
        let o = &mut self.output[self.count];
        if o.path != clip.path {
            *o = clip.CreateDrawOnlyObject(self.now, position, !flip)?;
        }
        o.position = position;
        o.right = !flip;
        crate::global::animation::AddObjectTarget(o, anchor.map(|id| GraphicReference {
            object: GraphicObject::Network(id),
            before: false,
        }));
        o.animation.sample_elapsed(elapsed, self.now)?;
        SetfRotateAngle(&mut o.animation, angle);
        self.count += 1;
        Ok(())
    }

    /// 4A6CE0 的末参为 1，按屏幕两点距离取最接近的四十整数倍。等距时保留小号。
    fn arc(
        &mut self,
        from: [i32; 3],
        to: [i32; 3],
        flip: bool,
        elapsed: i32,
        anchor: Option<Identity>,
    ) -> Result<()> {
        let project = |p: [i32; 3]| [p[0], p[1] - p[2], 0];
        let a = project(from);
        let b = project(to);
        let len = crate::global::motion::GetDistanceObject(a, b, true);
        let n = (1..=7).min_by_key(|i| (len - i * 40).abs()).unwrap();
        let angle = crate::global::math::Atan2(f64::from(a[1] - b[1]), f64::from(b[0] - a[0])) as f32;
        // D48D70 的单精度是 3.14，并非标准库的圆周率。
        let angle = if flip {
            f32::from_bits(0x4048f5c3) - angle
        } else {
            angle
        };
        self.put(n as usize - 1, from, angle, flip, elapsed, anchor)
    }
}

/// 5D6F80 使用主体 +F0，不能把受击框高度或技能半径当作电弧终点。
fn endpoint(o: &[Candidate], bodies: &[HoldTarget], id: Identity) -> Option<[i32; 3]> {
    let actor = o.iter().find(|a| a.network == Some(id) && a.alive)?;
    let body = bodies.iter().find(|b| b.key == actor.key)?;
    let mut at = actor.position;
    at[2] += 2 * body.height / 3;
    Some(at)
}

impl PassiveObject {
    /// 6921C7…692358 的五处冒烟独立计时。DC4A1C 按 X、Y 配对，前两个槽经 AD7B20 镜像。
    fn collider_warning(&mut self, scene: &mut ParticleScene, now: i32) -> Result<()> {
        let factory::Class::Device(def) = &self.definition.class else {
            return Ok(());
        };
        let Some(d) = self.mage_device.as_mut() else {
            return Ok(());
        };
        if d.phase != DEVICE_OPERATING
            || d.signalled
            || self.dead
            || now.wrapping_sub(d.start) < d.duration - def.sd["fc end warning time"]
        {
            return Ok(());
        }
        let Some(c) = d.collider.as_mut() else {
            return Ok(());
        };
        self.attached.retain(|a| a.layer != 12 || !IsEnd(&a.clock));
        for (i, offset) in [[25, -109], [29, -24], [-29, -9], [-39, -53], [-15, -103]]
            .into_iter()
            .enumerate()
        {
            let at = c.smoke_at[i]
                .get_or_insert_with(|| now.wrapping_add((scene.random_value() % 200) as i32));
            if now.wrapping_sub(*at) < 0 {
                continue;
            }
            let clip = &def.smoke[(scene.random_value() % 2) as usize];
            let mut clock = clip.start(now)?;
            if i < 2 {
                clock.setImageRate([-1., 1.]);
            }
            *at = now
                .wrapping_add(clock.clip.duration_ms())
                .wrapping_add((scene.random_value() % 200) as i32);
            self.attached.push(AttachedAnimation {
                clock,
                offset,
                path: clip.path.into(),
                layer: 12,
                ground: false,
                scale: 1.,
            });
        }
        Ok(())
    }

    /// 5D7390 和 68FE30 依据纵深决定引用哪一端。画面随机取样只消耗场景随机源。
    pub(crate) fn collider_graphics(&mut self, scene: &mut ParticleScene, now: i32) -> Result<()> {
        self.collider_warning(scene, now)?;
        let factory::Class::Device(def) = &self.definition.class else {
            return Ok(());
        };
        let Some(d) = self.mage_device.as_ref() else {
            return Ok(());
        };
        let Some(c) = d.collider.as_ref() else {
            return Ok(());
        };
        if d.phase != DEVICE_OPERATING || d.signalled || self.dead {
            self.scene_effects.clear();
            return Ok(());
        }
        let sign = if self.motion.right { 1 } else { -1 };
        let [x, y, z] = self.position();
        let origin = [x + sign * 8, y, z + 195];
        let mut draw = Draw {
            clips: &def.thunder,
            output: &mut self.scene_effects,
            now,
            count: 0,
        };
        if d.grade == 0 {
            // 68F99A 失败时单独绘制第四张，端点横向半径是一百五十，纵向是一百六十。
            let degree = GetUniformVelocity(-115., -125., (scene.random_value() % 100) as i32, 99);
            let angle = degree as f32 * 0.017444445;
            let (sin, cos) = super::super::CNChaser::angle(degree);
            let end = [
                truncate_i32(f64::from(origin[0]) + f64::from(sign) * 150. * cos),
                y,
                origin[2] + truncate_i32(160. * sin),
            ];
            let elapsed = now.wrapping_sub(d.start).max(0);
            draw.put(3, origin, angle, !self.motion.right, elapsed, self.peer_id)?;
            draw.put(7, origin, 0., !self.motion.right, elapsed, self.peer_id)?;
            draw.put(7, end, 0., self.motion.right, elapsed, self.peer_id)?;
        }
        for id in &d.targets {
            let Some(at) = endpoint(&self.scene, &self.hold_targets, *id) else {
                continue;
            };
            let anchor = if y <= at[1] { Some(*id) } else { self.peer_id };
            let elapsed = now.wrapping_sub(c.start[id]).max(0);
            draw.arc(origin, at, false, elapsed, anchor)?;
            if d.targets.len() < 2 {
                for (delay, flip) in [(60, true), (120, false)] {
                    let mut end = at;
                    end[1] += (scene.random_value() % 10) as i32 - 5;
                    end[0] += (scene.random_value() % 10) as i32 - 5;
                    draw.arc(origin, end, flip, elapsed + delay, anchor)?;
                }
            }
            draw.put(7, origin, 0., true, elapsed, anchor)?;
            draw.put(7, at, 0., false, elapsed, anchor)?;
            for other in c.fields[id].identities() {
                if let Some(end) = endpoint(&self.scene, &self.hold_targets, other)
                    && end[..2] != at[..2]
                {
                    draw.arc(
                        at,
                        end,
                        false,
                        elapsed,
                        Some(if end[1] <= at[1] { *id } else { other }),
                    )?;
                }
            }
        }
        draw.output.truncate(draw.count);
        Ok(())
    }
}
