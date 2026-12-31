//! CNBlueDragon，883460 建立的图形实例没有攻击方法。角色和 24030 共享本实现。
use crate::global::animation::{
    AnimationProc, AnimationSetPause, GetCurrentAnimation, GetFrameStartTime,
    SetAnimationFrameIndex, SetfRotateAngle,
};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::GetDirection;
use super::{paths::PATHS, *};
use crate::animation::CNRDAnimation;
use std::collections::VecDeque;
const ROOTS: [&str; 9] = [
    "character/priest/effect/animation/bluedragon/dragonhead1.ani",
    "character/priest/effect/animation/bluedragon/dragonhead2.ani",
    "character/priest/effect/animation/bluedragon/dragonhead3.ani",
    "character/priest/effect/animation/bluedragon/dragonleg1.ani",
    "character/priest/effect/animation/bluedragon/dragonleg2.ani",
    "character/priest/effect/animation/bluedragon/dragontail.ani",
    "character/priest/effect/animation/bluedragon/dragonbody.ani",
    "character/priest/effect/animation/bluedragon/dragongate.ani",
    "character/priest/effect/animation/bluedragon/dragongateflash.ani",
];
const UNITS: [(usize, f32); 16] = [
    (0, 1.),
    (4, 1.),
    (1, 1.),
    (4, 1.),
    (4, 1.),
    (4, 1.),
    (4, 1.),
    (4, 1.),
    (4, 1.),
    (4, 1.),
    (2, 1.),
    (4, 1.),
    (4, 0.9),
    (4, 0.8),
    (4, 0.7),
    (3, 0.9),
];

/// 88351E 至 883625 加载同一份模板。各节只有独立时钟与缩放，图片由图集共享。
pub(super) fn load(a: &Archive) -> Result<Vec<EffectClip>> {
    ROOTS
        .iter()
        .map(|&path| EffectClip::load(a, path))
        .collect()
}

/// 76688F、766A87 的四扇门使用 E7F730 的起点，闪光在原门实例的第一层。
pub(super) fn gate(
    w: &mut ObjectWorld,
    clips: &[EffectClip],
    r: &CharacterRuntime,
    i: usize,
) -> Result<()> {
    let now = r.resources.now_ms;
    let speed = r.resources.animation_percent;
    let right = GetDirection(&r.resources) == MovementDirection::Right;
    let [x, y, z] = r.position();
    let [dx, dy, dz] = PATHS[i][0].1;
    let mut fx = clips[7].CreateDrawOnlyObject(
        now,
        [x + if right { dx } else { -dx }, y + dy, z + dz],
        right,
    )?;
    fx.animation.setSpeedRate(speed, now)?;
    let mut clock = clips[8].start(now)?;
    clock.setSpeedRate(speed, now)?;
    fx.attached.push(AttachedAnimation {
        offset: [0; 2],
        scale: 1.,
        ground: false,
        path: clips[8].path.into(),
        clock,
        layer: 1,
    });
    // AD8290 龙门第一帧自身声明声音，提交时读取该实例的实际帧。
    if let Some(tag) = fx.animation.take_frame_sound() {
        w.outputs.push((
            0,
            fx.position,
            right,
            crate::action::Command::Sound(tag.to_owned()),
        ));
    }
    w.effects.push(fx);
    Ok(())
}

/// B3B170 的原参数是单精度切线，E7FC10 的双精度常量经过 883AB3…883ACE 压栈转换。
fn sample(index: usize, mut elapsed: i32) -> [i32; 3] {
    let path = PATHS[index];
    for pair in path.windows(2) {
        let (ms, a, m) = pair[0];
        let (_, b, n) = pair[1];
        if elapsed >= ms {
            elapsed -= ms;
            continue;
        }
        let t = f64::from(elapsed) / f64::from(ms);
        return std::array::from_fn(|j| {
            crate::random::hermite_axis(
                t,
                a[j],
                b[j],
                f64::from(m[j] as f32),
                f64::from(n[j] as f32),
            )
        });
    }
    path.last().unwrap().1
}

/// 882D76 所有坐标均按地图三轴计算，投影留到生成各节的旋转和绘制位置。
fn distance(a: [i32; 3], b: [i32; 3]) -> i32 {
    a.iter()
        .zip(b)
        .map(|(x, y)| f64::from(x - y).powi(2))
        .sum::<f64>()
        .sqrt() as i32
}

#[derive(Default)]
pub(crate) struct Dragons {
    flights: Vec<Flight>,
    gates: [bool; 2],
    started: [bool; 2],
}

impl Dragons {
    /// 766C87、766D36 产生两组，每组只在越过阈值时播放一次震动与声音。
    pub(super) fn cast(
        &mut self,
        w: &mut ObjectWorld,
        clips: &[EffectClip],
        r: &mut CharacterRuntime,
        frame: i32,
    ) -> Result<()> {
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        for (group, at) in [3, 8].into_iter().enumerate() {
            let indices = 2 * group..2 * group + 2;
            if frame >= at - 1 && !self.gates[group] {
                self.gates[group] = true;
                for index in indices.clone() {
                    gate(w, clips, r, index)?;
                }
            }
            if frame >= at && !self.started[group] {
                self.started[group] = true;
                for index in indices {
                    self.flights.push(Flight::new(index, r.position(), right));
                }
                w.outputs.push((
                    0,
                    r.position(),
                    right,
                    crate::action::Command::Shake([5, 200]),
                ));
                if group == 0 {
                    r.resources.play("DRAGONSPEAR_DRAGON");
                }
            }
        }
        let clock = GetCurrentAnimation(&r.resources.motions)
            .context("missing BlueDragon clock")?
            .1;
        for f in &mut self.flights {
            f.draw(
                &mut w.effects,
                clips,
                f.actor_age(clock),
                255,
                r.resources.now_ms,
            )?;
        }
        Ok(())
    }

    /// 6A68BE、8834A6 将图腾的 0…3 映射至路径 4…7。883BE7 使用对象经过时间而非人物帧。
    pub(super) fn explosion(
        &mut self,
        o: &mut PassiveObject,
        clips: &[EffectClip],
        elapsed: i32,
        now: i32,
    ) -> Result<()> {
        if !self.started[0] {
            self.started[0] = true;
            self.flights
                .extend((4..8).map(|i| Flight::new(i, o.position(), o.motion.right)));
        }
        let t = elapsed + 200;
        for f in &mut self.flights {
            if t >= f.total {
                f.clear(&mut o.scene_effects);
                continue;
            }
            let age = if t < f.total - 400 {
                elapsed
            } else {
                f.total - t
            };
            f.draw(
                &mut o.scene_effects,
                clips,
                t,
                GetUniformVelocity(0., 255., age, 400) as u8,
                now,
            )?;
        }
        Ok(())
    }

    /// 解除与角色动作的引用。门与独立闪光保留各自的结束时钟。
    pub(crate) fn clear(&mut self, w: &mut ObjectWorld) {
        for f in &mut self.flights {
            f.clear(&mut w.effects);
        }
        self.flights.clear();
    }
}

struct Flight {
    index: usize,
    total: i32,
    origin: [i32; 3],
    right: bool,
    last: i32,
    history: VecDeque<[i32; 3]>,
    nodes: [Option<u64>; 18],
}

impl Flight {
    /// 8834B8 固定三个起始坐标，之后不随人物上升而修改世界原点。
    fn new(index: usize, origin: [i32; 3], right: bool) -> Self {
        Self {
            index,
            total: PATHS[index].iter().map(|v| v.0).sum(),
            origin,
            right,
            last: 0,
            history: VecDeque::new(),
            nodes: [None; 18],
        }
    }

    /// 883B5B 使用 E80770、E80780 的闭帧区间，实际攻速和施放速度由当前动作时钟提供。
    fn actor_age(&self, clock: &CNRDAnimation) -> i32 {
        let begin = GetFrameStartTime(clock, [3, 3, 8, 8][self.index]);
        let end = GetFrameStartTime(clock, 24);
        GetUniformVelocity(
            0.,
            self.total as f32,
            clock.frame_start_ms + clock.frame_elapsed_ms() - begin,
            end - begin)
    }

    /// 882A00 距上一点不足十像素则仅更新记录时刻，不污染后续节间距离。
    fn stamp(&mut self, t: i32) -> [i32; 3] {
        self.last = t;
        let mut point = sample(self.index, t);
        if !self.right {
            point[0] = -point[0];
        }
        if self
            .history
            .front()
            .is_none_or(|&last| distance(last, point) >= 10)
        {
            self.history.push_front(point);
        }
        point
    }

    /// 原 883DC0 只绘制有效的 Unit。重复使用注册号，不在每一帧分配新的动画和模板。
    #[allow(clippy::too_many_arguments)]
    fn unit(
        &mut self,
        scene: &mut Vec<WorldAnimation>,
        clip: &EffectClip,
        node: usize,
        at: [i32; 3],
        frame: Option<usize>,
        scale: [f32; 2],
        angle: f32,
        flip: bool,
        alpha: u8,
        now: i32,
    ) -> Result<()> {
        let slot =
            match self.nodes[node].and_then(|id| scene.iter().position(|e| e.registration == id)) {
                Some(i) => i,
                None => {
                    let fx = clip.CreateDrawOnlyObject(now, self.origin, true)?;
                    self.nodes[node] = Some(fx.registration);
                    scene.push(fx);
                    scene.len() - 1
                }
            };
        let fx = &mut scene[slot];
        fx.position = std::array::from_fn(|i| self.origin[i] + at[i]);
        fx.alpha = Some(alpha);
        if fx.path != clip.path {
            fx.path = clip.path;
            fx.animation = clip.start(now)?;
        }
        let clock = &mut fx.animation;
        if let Some(frame) = frame {
            AnimationSetPause(clock, true, now)?;
            SetAnimationFrameIndex(clock, frame)?;
        } else {
            AnimationProc(clock, now)?;
        }
        SetfRotateAngle(clock, angle);
        clock.setImageRate(scale);
        fx.right = !flip;
        Ok(())
    }

    /// 883CDF 每百毫秒补轨迹点。882C39 沿该轨迹依次安置头、腿、躯干和尾。
    fn draw(
        &mut self,
        scene: &mut Vec<WorldAnimation>,
        clips: &[EffectClip],
        t: i32,
        alpha: u8,
        now: i32,
    ) -> Result<()> {
        if t == self.last && !self.history.is_empty() {
            return Ok(());
        }
        while t > self.last + 100 {
            self.stamp(self.last + 100);
        }
        let mut pos = self.stamp(t);
        if self.history.len() < 2 {
            return Ok(());
        }
        let mut stamp = 0;
        let mut node = 0;
        for (kind, scale) in UNITS {
            let span = (35. * f64::from(scale)) as i32;
            while stamp + 1 < self.history.len() && distance(pos, self.history[stamp]) < span {
                stamp += 1;
            }
            let target = self.history[stamp];
            let length = distance(pos, target);
            if length <= 2 {
                break;
            }
            let [x, y, z] = pos;
            if kind == 3 || kind == 4 {
                let next = std::array::from_fn(|i| pos[i] + (target[i] - pos[i]) * span / length);
                let dx = (next[0] - x) as f32;
                let dy = (y - z - next[1] + next[2]) as f32;
                if dx != 0. || dy != 0. {
                    let projected = (dx.hypot(dy) / span as f32).min(2.);
                    let angle = crate::global::math::Atan2(dy, dx);
                    self.unit(
                        scene,
                        &clips[if kind == 3 { 5 } else { 6 }],
                        node,
                        pos,
                        (kind == 4).then_some(0),
                        [projected * scale, scale],
                        angle,
                        false,
                        alpha,
                        now,
                    )?;
                }
                pos = next;
                node += 1;
                if length < span {
                    break;
                }
                continue;
            }
            let dx = f64::from(x - target[0]);
            let dy = f64::from(y - target[1]);
            let yaw = crate::global::math::ToDegree(crate::global::math::Atan2(-dy, dx)).rem_euclid(360.) as i32;
            let flip = (91..=270).contains(&yaw);
            let heading = if flip {
                180 - yaw
            } else if yaw > 270 {
                yaw - 360
            } else {
                yaw
            };
            let angle = crate::global::math::Atan2(f64::from(z - target[2]), dx.hypot(dy).trunc());
            let endpoints = [50, 20, 0, -20, -50];
            let frame = (0..5)
                .min_by_key(|i| (heading - endpoints[*i]).abs())
                .unwrap();
            if kind == 0 {
                let tilt = crate::global::math::ToDegree(angle) as i32;
                let slopes = [0, -25, 25];
                let head = (0..3).min_by_key(|i| (tilt - slopes[*i]).abs()).unwrap();
                let rotation = ((tilt - slopes[head]) - (heading - endpoints[frame])) as f32;
                self.unit(
                    scene,
                    &clips[head],
                    node,
                    pos,
                    Some(frame),
                    [1.; 2],
                    crate::global::math::ToRadian(rotation),
                    flip,
                    alpha,
                    now,
                )?;
                pos[1] += if frame <= 2 { -1 } else { 1 };
                node += 1;
            } else {
                let rot = angle as f32 * [0.1, 0.6, 1., 0.6, 0.1][frame];
                let side = crate::global::math::ToRadian((yaw + 90) as f64);
                for offset in [-15., 15.] {
                    let foot = [
                        x + (offset * crate::global::math::Cos(side)) as i32,
                        y + (offset * crate::global::math::Sin(side) * 0.3) as i32,
                        z,
                    ];
                    self.unit(
                        scene,
                        &clips[2 + kind],
                        node,
                        foot,
                        Some(frame),
                        [1.; 2],
                        rot,
                        flip,
                        alpha,
                        now,
                    )?;
                    node += 1;
                }
            }
        }
        if node == self.nodes.len() {
            self.history.truncate(stamp + 1);
        }
        for id in self.nodes[node..].iter().flatten() {
            if let Some(fx) = scene.iter_mut().find(|fx| fx.registration == *id) {
                fx.alpha = Some(0);
            }
        }
        Ok(())
    }

    /// 按本次登记的具体节点撤销，其他角色同名动画继续播放。
    fn clear(&mut self, scene: &mut Vec<WorldAnimation>) {
        if self.nodes[0].is_some() {
            scene.retain(|fx| !self.nodes.contains(&Some(fx.registration)));
            self.nodes.fill(None);
        }
    }
}

/// 原始 x86 逐轴结果来自 tests/test_exorcist_magic.py，含所有关键点、半段和原表的零尾行。
#[test]
fn exorcist_magic_dragon_curves() -> Result<()> {
    let data: Vec<Vec<[i32; 4]>> = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/exorcist-dragon.json"
    )))?;
    for (index, rows) in data.iter().enumerate() {
        for &[t, x, y, z] in rows {
            assert_eq!(sample(index, t), [x, y, z], "path={index}, t={t}");
        }
    }
    Ok(())
}
