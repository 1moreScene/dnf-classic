//! 663910、664250、664AD0、665680。独立动画和轨迹不注册额外攻击物。
use crate::global::animation::{GetAnimationFrameIndex, SetfRotateAngle};
use crate::global::motion::{GetAccel, GetUniformVelocity};
use super::*;
use crate::{
    character::action_effects::FlashScreen,
    numeric::truncate_i32,
    random::{interpolate_curve, next_time_random},
};

/// 92B830 的空指针分支保留各次抽样，回放使用物件的测试时钟。
fn draw(seed: &mut SeededRandom, now: i32) -> u32 {
    next_time_random(None, seed, &mut || now as u32)
}

impl PassiveObject {
    /// 4A8C30 和 4BA080 的层号、纵向偏移、翻转和结束时卸下均属于当前动画实例。
    pub(super) fn emp_layer(
        &mut self,
        clip: &AttachedClip,
        layer: i32,
        y: i32,
        flip: Option<i16>,
        detach: bool,
        now: i32,
    ) -> Result<()> {
        let mut a = clip.start(now, 0.)?;
        a.layer = layer;
        a.offset[1] = y;
        a.clock.detach_on_finish = detach;
        if let Some(flip) = flip {
            a.clock.set_flip_type(flip);
        }
        self.attached.push(a);
        Ok(())
    }

    /// 600F60 的覆盖层闪屏在主视角生效，二次物件的根视角由控制席判定。
    fn emp_flash(&mut self, now: i32, fade: i32, rgba: [u8; 4]) {
        if self.native_controls() {
            self.pending_flash = Some(FlashScreen {
                origin: self.position(),
                start: now,
                spans: [0, 0, fade],
                rgba,
                effect: 2,
                layer: dnf_pvf::town::Layer::Cover,
            });
        }
    }

    /// 664BD1、6650BD 的震屏仅影响创建方，不向其他席位转发一次额外反馈。
    fn emp_shake(&mut self, shake: [i32; 2]) {
        if self.native_controls() {
            self.outputs.push((
                self.id,
                self.position(),
                self.motion.right,
                Command::Shake(shake),
            ));
        }
    }

    /// 664250 由绘制前的时钟切换四个光层的原纵向位置。模拟更新和离屏回放共用同一个时钟。
    fn emp_nova(&mut self, res: &Resources, now: i32) {
        let s = self.additional.emp.as_mut().unwrap();
        if !s.flicker.isOnEvent(now) {
            return;
        }
        let offset = if s.flicker.count() % 2 == 1 {
            -80
        } else {
            9999
        };
        for a in &mut self.attached {
            if res.clips[24..28].iter().any(|clip| clip.owns(&a.clock)) {
                a.offset[1] = offset;
            }
        }
    }

    /// 664B84…664EA9，主体第 1 帧震屏，第 4 帧才开始放电；同帧重复检查不重复生成雷光。
    pub(super) fn emp_field(
        &mut self,
        res: &Resources,
        now: i32,
        effects: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        self.emp_nova(res, now);
        let Some(frame) = self
            .animation
            .as_ref()
            .and_then(|a| GetAnimationFrameIndex(a))
        else {
            return Ok(());
        };
        if frame >= 1
            && !std::mem::replace(
                &mut self.additional.emp.as_mut().unwrap().landing_shake,
                true,
            )
        {
            self.emp_shake([10, 380]);
        }
        if !self.additional.emp.as_ref().unwrap().active {
            if frame >= 4 {
                let s = self.additional.emp.as_mut().unwrap();
                s.active = true;
                s.zoom = true;
                self.class_sound("EMPSTORM_START");
                self.emp_flash(now, 300, [255, 255, 255, 25]);
                self.emp_layer(&res.clips[2], 21, 0, None, false, now)?;
            }
            return Ok(());
        }
        let s = self.additional.emp.as_mut().unwrap();
        let flash = s.flash.isOnEvent(now);
        let changed = s.frame.replace(frame) != Some(frame);
        if flash {
            self.emp_flash(now, 50, [255, 255, 255, 25]);
        }
        let count = draw(&mut self.random, now) % 3 + 1;
        if changed {
            let [x, y, _] = self.position();
            for _ in 0..count {
                // FE65B4 的角度列跨八字节，D49950 为弧度换算。
                let deg = [60f64, -80., 90., -110., 45., -60.]
                    [(draw(&mut self.random, now) % 6) as usize];
                let k = (draw(&mut self.random, now) % 3) as usize;
                let mut a = res.thunder[k].CreateDrawOnlyObject(now, [x, y + 1, 80], self.motion.right)?;
                SetfRotateAngle(&mut a.animation, crate::global::math::ToRadian(deg) as f32);
                effects.push(a);
            }
        }
        Ok(())
    }

    /// 664EFF 到 665397，先抬起上盖再检查十六轮放电。末轮安装 ETC 34，第 1 帧触发爆炸。
    pub(super) fn emp_discharge(
        &mut self,
        res: &Resources,
        now: i32,
        effects: &mut Vec<WorldAnimation>,
    ) -> Result<bool> {
        let [x, y, z] = self.position();
        let s = self.additional.emp.as_mut().unwrap();
        let elapsed = now.wrapping_sub(s.release.context("missing EMP release time")?);
        if elapsed <= 400 {
            let offset = -GetAccel(0., 95., elapsed, 400, true);
            for layer in &mut self.attached {
                if layer.layer == 20 || layer.layer == 21 {
                    layer.offset[1] = offset;
                }
            }
            return Ok(false);
        }
        if s.discharge.getLastEventTime().is_none() {
            for layer in &mut self.attached {
                if layer.layer == 20 || layer.layer == 21 {
                    layer.offset[1] += 5;
                }
            }
        }
        let count = draw(&mut self.random, now) % 3 + 1;
        if s.discharge.isOnEvent(now) {
            self.emp_shake([1, 100]);
            self.emp_flash(now, 80, [0, 0, 255, 60]);
            self.class_sound("R_EMPSTORM_ELEC");
            // 664FDE…66503D 的本次放电落点。左向仅翻转本轮已抽中的 X。
            let mut end = [
                [159, 101],
                [147, 115],
                [110, 125],
                [104, 147],
                [-159, 101],
                [-147, 115],
                [-110, 125],
                [-104, 147],
            ];
            for _ in 0..count {
                let k = (draw(&mut self.random, now) % 8) as usize;
                effects.push(res.electric[k].CreateDrawOnlyObject(
                    now,
                    [x, y + 1, 104],
                    self.motion.right,
                )?);
                if !self.motion.right {
                    end[k][0] = -end[k][0];
                }
                let [dx, dy] = end[k];
                effects.push(res.floor.CreateDrawOnlyObject(
                    now,
                    [x + dx, y + dy - 104, z],
                    self.motion.right,
                )?);
            }
        }
        let s = self.additional.emp.as_mut().unwrap();
        if s.discharge.count() < s.discharge.getEventMaxCount() {
            return Ok(false);
        }
        if s.light.is_none() {
            s.light = Some(now);
            self.emp_layer(&res.clips[34], 26, -104, None, false, now)?;
        }
        Ok(self
            .attached
            .iter()
            .any(|l| l.layer == 26 && GetAnimationFrameIndex(&l.clock).is_some_and(|n| n >= 1)))
    }

    /// 664720 的大火花和小火花只在主帧改变且帧号小于六时各生成一批。
    pub(super) fn emp_sparks(
        &mut self,
        res: &Explosion,
        now: i32,
        effects: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        let Some(frame) = self
            .animation
            .as_ref()
            .and_then(|a| GetAnimationFrameIndex(a))
        else {
            return Ok(());
        };
        if frame >= 6 || self.next_visual.replace(frame as i32) == Some(frame as i32) {
            return Ok(());
        }
        let [x, y, _] = self.position();
        for (i, clip) in res.sparks.iter().enumerate() {
            let count = (draw(&mut self.random, now) & 3) + 1 + i as u32;
            for _ in 0..count {
                // AD8030 取原帧，AD8F40 为整段动画设置旋转角。
                let _ = draw(&mut self.random, now) & 3;
                let deg = (draw(&mut self.random, now) % 360) as f64;
                let (dx, z) = if i == 0 {
                    (0, 104)
                } else {
                    let positive = draw(&mut self.random, now) & 1 != 0;
                    let v = draw(&mut self.random, now) as i32;
                    // 664A23 的正向分支直接加六十，负向 664A31 才执行余数运算。
                    (
                        if positive {
                            v.wrapping_add(60)
                        } else {
                            -(v % 60)
                        },
                        104 + (draw(&mut self.random, now) % 200) as i32,
                    )
                };
                let mut a =
                    clip.CreateDrawOnlyObject(now, [x.wrapping_add(dx), y + 1, z], self.motion.right)?;
                SetfRotateAngle(&mut a.animation, crate::global::math::ToRadian(deg) as f32);
                effects.push(a);
            }
        }
        Ok(())
    }

    /// 665C70…665D83 的 51F090 参照非 STUCK 目标。绘制一次，使用目标原身高而非碰撞盒高度。
    pub(in crate::passive_object) fn emp_contact_effect(
        &mut self,
        target: &ContactTarget,
        now: i32,
    ) -> Result<()> {
        if let Class::CNEmpLightningHit(clip) = &self.definition.class {
            let [x, y, z] = target.position;
            let reference = target.identity.map(|id| GraphicReference {
                object: GraphicObject::Network(id),
                before: false,
            });
            self.contact_effects.push(clip.referenced(
                now,
                [x, y + 1, z + target.height / 2],
                self.motion.right,
                reference,
            )?);
        }
        Ok(())
    }

    /// 664C96、66575A 只有本角色的物件才可驱动 54A540 的公共缩放。
    pub(crate) fn emp_zoom(&mut self, fx: &mut crate::jobs::player::PlayerEffects, now: i32) {
        if !self.native_controls() {
            return;
        }
        if let Some(s) = self.additional.emp.as_mut()
            && std::mem::take(&mut s.zoom)
        {
            fx.zoom(now, 1.1, 90, 0, self.position(), [true; 3]);
        }
        if let Some(center) = self.additional.emp_zoom.take() {
            fx.zoom(now, 1.05, 90, 0, center, [true; 3]);
        }
    }
}

/// CNEmpBombExpFire 的运动只影响 CNDrawTail，独立于爆炸本体的结束时刻。
pub(in crate::passive_object) struct Debris {
    start: i32,
    from: [i32; 3],
    to: [i32; 2],
    height: i32,
    rise: i32,
    fall: i32,
    right: bool,
    tail: DrawTail,
}

impl ObjectWorld {
    /// 66577D 起以创建包中的三轴为共同起点，原八组偏移和两轴正负抽样逐个建立轨迹。
    pub(super) fn start_emp_debris(
        &mut self,
        i: usize,
        now: i32,
        from: [i32; 3],
        right: bool,
        tails: Arc<Vec<(EffectClip, i32)>>,
    ) {
        let child = &mut self.instances[i];
        child.emp_flash(now, 120, [0, 0, 255, 60]);
        child.additional.emp_zoom = Some(from);
        let seed = &mut child.random;
        let endpoints = [
            [160, 20],
            [125, 60],
            [0, 75],
            [-125, 60],
            [-160, 0],
            [-125, -60],
            [0, -75],
            [125, -60],
        ]
        .map(|[dx, dy]| {
            draw(seed, now);
            draw(seed, now);
            let mut jitter = |n: u32| {
                let sign = if draw(seed, now) & 1 != 0 { 1 } else { -1 };
                sign * (draw(seed, now) % n) as i32
            };
            [from[0] + dx + jitter(210), from[1] + dy + jitter(155)]
        });
        // 6657E1 先完成八个目标的抽样。664451…66449F 的飞行参数在各自首次更新时才读取。
        for to in endpoints {
            self.emp_debris.push(Debris {
                start: now,
                from,
                to,
                height: 155 + (draw(seed, now) % 95) as i32,
                rise: 250 + (draw(seed, now) % 50) as i32,
                fall: 300 + (draw(seed, now) % 225) as i32,
                right,
                tail: DrawTail::new(tails.clone(), from.map(|v| v as f32)),
            });
        }
    }

    /// 6645E7…664701 按总时长线性推进平面坐标，Z 先减速后加速，触地前的三十单位内回收。
    pub(in crate::passive_object) fn advance_emp_debris(&mut self, now: i32) -> Result<()> {
        for piece in &mut self.emp_debris {
            let t = now.wrapping_sub(piece.start);
            let xy = |i: usize| {
                GetUniformVelocity(
                    piece.from[i] as f32,
                    piece.to[i] as f32,
                    t,
                    piece.rise + piece.fall)
            };
            let height = piece.height as f32;
            let z = truncate_i32(if t < piece.rise {
                interpolate_curve(piece.from[2] as f32, height, t, piece.rise, true)
            } else {
                interpolate_curve(height, 0., t - piece.rise, piece.fall, false)
            });
            piece
                .tail
                .advance([xy(0) as f32, xy(1) as f32, z as f32], now, piece.right)?;
        }
        self.emp_debris
            .retain(|p| p.tail.points.front().is_some_and(|v| v[2] > 30.));
        Ok(())
    }

    /// 将已经过 CNDrawTail 距离采样的动画交给角色现有轨迹绘制批次。
    pub fn emp_bomb_tails(&self) -> impl Iterator<Item = &WorldAnimation> {
        self.emp_debris.iter().flat_map(|p| p.tail.frames.iter())
    }
}
