//! 22269 的 +80 动画实例、+104/+108 附层和 +5C 图形粒子。ETC 0 主动画归攻击对象管理。
use crate::global::animation::{
    GetAnimationFrameIndex, GetDelaySum, GetFrameStartTime, IsEnd, SetfRotateAngle,
};
use crate::{
    interval_timer::IntervalTimer,
    particle_scene::{GraphicSource, MotionEmitter},
    passive_object::{AttachedAnimation, AttachedClip, PassiveObject},
    random::{interpolate_range, next_time_random},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::{
    Archive,
    passive_object::{PassiveObjectDocument, relative},
};
use std::sync::Arc;

/// DC02E4 的 ETC 基址和 DC02A4 的炮口偏移；第一组同步启动 66CBDE 的另一支炮口。
const LASER: [(usize, [i32; 2]); 4] = [
    (50, [-65, -218]),
    (54, [-79, -200]),
    (57, [-93, -182]),
    (61, [-107, -164]),
];
const EXTRA: (usize, [i32; 2]) = (64, [-13, -214]);

/// 计时器只由战斗路径检查一次。这里的序号均为本帧实际触发的零基编号。
#[derive(Default)]
pub(super) struct Frame {
    pub(super) age: i32,
    pub(super) fire: Option<i32>,
    pub(super) gatling: Option<usize>,
    pub(super) missile: Option<usize>,
    pub(super) laser: Option<usize>,
    pub(super) leaving: bool,
}

/// ETC 30…37 各自的播放时间、下次重挂时刻与一次抽取的图形倍率。
struct Floor {
    period: i32,
    deadline: i32,
    scale: f32,
}

pub(super) struct State {
    finish: bool,
    body: bool,
    floor: Vec<Floor>,
    dust: IntervalTimer,
    charge: IntervalTimer,
    release: IntervalTimer,
}
impl Default for State {
    /// 668FA2、6689F0 的三个图形计时器。发射次数和间隔由调用者另读 SKL。
    fn default() -> Self {
        let mut charge = IntervalTimer::new(200, 4, true, true);
        charge.resetInstant(0);
        let mut release = IntervalTimer::new(200, 4, true, true);
        release.resetInstant(280);
        Self {
            finish: false,
            body: false,
            floor: Vec::new(),
            dust: IntervalTimer::new(300, -1, true, true),
            charge,
            release,
        }
    }
}

pub(super) struct Visual {
    clips: Vec<AttachedClip>,
    shells: [Arc<GraphicSource>; 2],
    dust: Arc<GraphicSource>,
}

/// 92B830 的空种子路径，视觉分布不消耗伤害或对象分派的随机序列。
pub(super) fn random(o: &mut PassiveObject, now: i32, range: i32) -> i32 {
    (next_time_random(None, &mut o.random, &mut || now as u32) % range as u32) as i32
}

impl Visual {
    /// 66B089…66B1B6。重复路径仍各有独立实例，+108 必须按实例而非文件名卸下。
    pub(super) fn load(pvf: &Archive, owner: &str, d: &PassiveObjectDocument) -> Result<Self> {
        ensure!(d.motions.len() >= 69, "G-0 缺少 ETC 68");
        let clips = d
            .motions
            .iter()
            .take(69)
            .map(|name| AttachedClip::load(pvf, owner, name, 0, 0))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            clips,
            shells: [
                crate::global::particle::CreateParticleCreater(pvf, &relative(owner, "Particle/G0GatlingShell1.ptl")?)?,
                crate::global::particle::CreateParticleCreater(pvf, &relative(owner, "Particle/G0GatlingShell2.ptl")?)?,
            ],
            dust: crate::global::particle::CreateParticleCreater(pvf, "common/commoneffect/particle/dustdownlarge.ptl")?,
        })
    }

    /// 668DFC、66C9A9、66BC53 调用 +108，不影响同一文件的其它槽。
    fn remove(&self, o: &mut PassiveObject, slot: usize) {
        o.attached.retain(|a| !self.clips[slot].owns(&a.clock));
    }

    /// 66B089…66B0E8 的 4BA080(3) 写实例。朝向、锚点投影和纹理展开仍由公共绘制器完成。
    fn attach<'a>(
        &self,
        o: &'a mut PassiveObject,
        now: i32,
        slot: usize,
        layer: i32,
        offset: [i32; 2],
        temporary: bool,
    ) -> Result<&'a mut AttachedAnimation> {
        self.remove(o, slot);
        let mut a = self.clips[slot].start(now, 0.)?;
        a.offset = offset;
        a.layer = layer;
        a.clock.detach_on_finish = temporary;
        if matches!(slot, 13..=16 | 52 | 56 | 59 | 63 | 66) {
            a.clock.set_flip_type(3);
        }
        o.attached.push(a);
        Ok(o.attached.last_mut().unwrap())
    }

    /// 669010…6690D4。主出场层 5 等待状态切换时卸下，其余四层允许自行结束。
    pub(super) fn start(&self, o: &mut PassiveObject, now: i32) -> Result<()> {
        self.attach(o, now, 5, 1, [0; 2], false)?;
        for slot in 6..=9 {
            self.attach(o, now, slot, 2, [0; 2], true)?;
        }
        Ok(())
    }

    /// 66C85D 以 ETC 5 的完成位转入状态 3。对象逻辑先于附层更新时也按该剪辑的实际时长判断。
    pub(super) fn appeared(&self, o: &PassiveObject, now: i32) -> bool {
        o.attached.iter().any(|a| {
            self.clips[5].owns(&a.clock)
                && (IsEnd(&a.clock) || now.wrapping_sub(o.motion.spawn.at) >= GetDelaySum(&a.clock))
        })
    }

    /// 66C5F2…66C7E4。出场第 28 帧只触发一次，角度为十二等分加各自的随机偏移。
    fn finish(&self, o: &mut PassiveObject, now: i32) -> Result<()> {
        for (i, layer) in [5, 5, 5, 5, 6, 7, 7].into_iter().enumerate() {
            self.attach(o, now, 10 + i, layer, [0, -110], true)?;
        }
        for slot in 17..=28 {
            let degrees = (slot as i32 - 17) * 360 / 12 + random(o, now, 20) - 10;
            let elapsed = random(o, now, 160);
            let a = self.attach(
                o,
                now,
                slot,
                if slot % 2 == 1 { 5 } else { -1 },
                [0, -110],
                true,
            )?;
            SetfRotateAngle(&mut a.clock, crate::global::math::ToRadian(f64::from(degrees)) as f32);
            a.clock.sample_elapsed(elapsed, now)?;
        }
        Ok(())
    }

    /// 668930…668B47。枪身与 ETC 1 同相位，两路弹壳各有自己的世界原点和 PTL 时钟。
    fn start_gatling(&self, o: &mut PassiveObject, now: i32, state: &mut State) -> Result<()> {
        let body = o
            .attached
            .iter()
            .find(|a| self.clips[1].owns(&a.clock))
            .context("G-0 缺少 ETC 1")?;
        let elapsed = body
            .clock
            .frame_start_ms
            .wrapping_add(body.clock.frame_elapsed_ms());
        self.attach(o, now, 29, 4, [0; 2], false)?
            .clock
            .sample_elapsed(elapsed, now)?;
        state.dust.reset();
        for slot in 30..=37 {
            let period = self.clips[slot].clip.duration_ms();
            ensure!(period > 0, "G-0 ETC {slot} 动画时长为零");
            let deadline = now.wrapping_add(period - random(o, now, period));
            let scale = interpolate_range(0.7, 1.3, random(o, now, 100), 99) as f32;
            state.floor.push(Floor {
                period,
                deadline,
                scale,
            });
        }
        let [x, y, z] = o.position();
        let sign = if o.motion.right { 1 } else { -1 };
        for (src, point) in self
            .shells
            .iter()
            .zip([[x - sign * 35, y, z + 86], [x + sign * 70, y, z + 114]])
        {
            crate::global::particle::AddParticleObject(MotionEmitter::new(src, point, 1., now), &mut o.motion_emitters);
        }
        o.play_motion_sound(10000, "G0_GUN_LOOP");
        Ok(())
    }

    /// 668B50。停止新弹壳和枪声。场景已经接收的粒子及最后一轮地面图形按自身寿命结束。
    fn stop_gatling(&self, o: &mut PassiveObject, state: &mut State) {
        state.floor.clear();
        self.remove(o, 29);
        o.stop_motion_sound();
        o.motion_emitters.retain(|stream| {
            !self
                .shells
                .iter()
                .any(|src| Arc::ptr_eq(src, &stream.source))
        });
    }

    /// 66C978…66CB3D。跨帧保留多出的时间，一次只重挂一轮。扬尘独立走 44ED03 的图形 PTL。
    fn floor(&self, o: &mut PassiveObject, now: i32, fire: i32, state: &mut State) -> Result<()> {
        let [x, y, z] = o.position();
        for (i, slot) in state.floor.iter_mut().enumerate() {
            let remainder = now.wrapping_sub(slot.deadline);
            if remainder < 0 {
                continue;
            }
            let dy = z + random(o, now, 160) - 80;
            let dx = 200 + random(o, now, 280);
            let a = self.attach(o, now, 30 + i, 1, [dx, dy], true)?;
            a.scale = slot.scale;
            a.ground = true;
            a.clock.sample_elapsed(remainder, now)?;
            slot.deadline = slot.deadline.wrapping_add(slot.period);
        }
        if state.dust.isOnEvent(fire) {
            let sign = if o.motion.right { 1 } else { -1 };
            let point = [
                x + sign * (200 + random(o, now, 280)),
                y + random(o, now, 160) - 80,
                0,
            ];
            crate::global::particle::AddParticleObject(MotionEmitter::new(&self.dust, point, 1., now), &mut o.motion_emitters);
        }
        Ok(())
    }

    /// 66B1C0…66B2D2。DC0274、DC028C 是同一波的两组发射口，不是左右朝向表。
    fn missile(&self, o: &mut PassiveObject, now: i32, n: usize) -> Result<()> {
        o.class_sound("G0_MISSILE");
        let row = n % 3;
        for i in 0..2 {
            let layer = 5 + i as i32;
            self.attach(
                o,
                now,
                38 + 2 * row + i,
                layer,
                [[-27, -172], [-22, -166], [-17, -160]][row],
                true,
            )?;
            self.attach(
                o,
                now,
                44 + 2 * row + i,
                layer,
                [[51, -172], [56, -167], [61, -162]][row],
                true,
            )?;
        }
        Ok(())
    }

    /// 66CB77…66CD53。两只周期计时器分别启动并替换蓄光，每次检查最多推进一组。
    fn prepare_laser(
        &self,
        o: &mut PassiveObject,
        now: i32,
        fire: i32,
        state: &mut State,
    ) -> Result<()> {
        for (release, timer) in [(false, &mut state.charge), (true, &mut state.release)] {
            if !timer.isOnEvent(fire) {
                continue;
            }
            let idx = (timer.count() - 1) as usize;
            for (base, offset) in std::iter::once(LASER[idx]).chain((idx == 0).then_some(EXTRA)) {
                if !release {
                    self.attach(o, now, base, -1, offset, false)?;
                    continue;
                }
                self.remove(o, base);
                self.attach(o, now, base + 1, -1, offset, false)?;
                self.attach(o, now, base + 2, -1, offset, true)?;
                if idx % 2 == 0 {
                    self.attach(
                        o,
                        now,
                        base + 3,
                        if base == EXTRA.0 { -1 } else { 1 },
                        offset,
                        false,
                    )?;
                }
            }
        }
        Ok(())
    }

    /// 66BBB0…66BCF5。两组三连发分别在首发保留蓄光，第二发才拆除对应层。
    fn laser(&self, o: &mut PassiveObject, now: i32, n: usize) -> Result<()> {
        let idx = (n - usize::from(n >= 4)).saturating_sub(1);
        let group = *LASER.get(idx).context("G-0 激光炮口越界")?;
        o.class_sound("G0_LASER");
        for (base, offset) in std::iter::once(group).chain((idx == 0).then_some(EXTRA)) {
            if !matches!(n, 0 | 3) {
                for k in 0..(4 - idx % 2) {
                    self.remove(o, base + k);
                }
            }
            self.attach(o, now, base + 2, -1, offset, true)?;
        }
        Ok(())
    }

    /// 668D90、66C5F2。战斗路径负责状态计时、攻击和销毁；图形路径只消费一次触发结果。
    pub(super) fn update(
        &self,
        o: &mut PassiveObject,
        now: i32,
        frame: Frame,
        state: &mut State,
    ) -> Result<()> {
        if !state.finish
            && o.attached.iter().any(|a| {
                self.clips[5].owns(&a.clock)
                    && (GetAnimationFrameIndex(&a.clock).is_some_and(|n| n >= 28)
                        || frame.age >= GetFrameStartTime(&a.clock, 28))
            })
        {
            self.finish(o, now)?;
            o.g0_appearance();
            state.finish = true;
        }
        if frame.leaving {
            self.stop_gatling(o, state);
            self.attach(o, now, 68, -1, [0; 2], false)?;
            o.class_sound("EXTRUDER_READY");
            return Ok(());
        }
        let Some(fire) = frame.fire else {
            return Ok(());
        };
        if !state.body {
            for slot in 5..=9 {
                self.remove(o, slot);
            }
            for (i, layer) in [2, 1, 3, 3].into_iter().enumerate() {
                self.attach(o, now, 1 + i, layer, [0; 2], false)?;
            }
            state.body = true;
        }
        if frame.gatling == Some(0) {
            self.start_gatling(o, now, state)?;
        }
        if !state.floor.is_empty() {
            if o.animation.is_some() {
                self.floor(o, now, fire, state)?;
            } else {
                self.stop_gatling(o, state);
            }
        }
        if let Some(n) = frame.missile {
            self.missile(o, now, n)?;
        }
        self.prepare_laser(o, now, fire, state)?;
        if let Some(n) = frame.laser {
            self.laser(o, now, n)?;
            o.g0_laser_launch();
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "visual_test.rs"]
mod tests;

#[cfg(test)]
include!("visual_support_test.rs");
