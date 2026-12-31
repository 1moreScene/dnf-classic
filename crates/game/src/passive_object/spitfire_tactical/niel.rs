//! 600AF0、600C10 的狙击准星与独立命中物件。
/// 准星出现、瞄准、开枪、退出分开处理。Custom 的值另按 OBJ 动作表索引。
const SCOPE_APPEAR: u8 = crate::passive_object::state::FIRST_CUSTOM;
const SCOPE_AIM: u8 = 3;
const SCOPE_FIRE: u8 = 4;
const SCOPE_EXIT: u8 = 5;

use crate::global::animation::{GetAnimationFrameIndex, IsEnd, ProcAnimation};
use crate::global::motion::{GetAccel, GetUniformVelocity};
use crate::global::object::GetYPos;
use super::*;
use crate::{
    character::movement::MovementDirection as Direction,
    numeric::truncate_i32,
    physics::MotionAxis,
    random::interpolate_curve,
    world::CNRDMap,
};

mod at_spitfire_hud;
pub use at_spitfire_hud::SnipingHud;

pub(in crate::passive_object) struct Scope {
    clips: Vec<AttachedClip>,
    appear: [i32; 3],
    recoil: [i32; 3],
    vanish: [i32; 3],
}

impl Scope {
    /// 67E040 和 67EDC0 共享 SD 的三组运动与阶段计时。
    pub(in crate::passive_object) fn load(
        a: &Archive,
        owner: &str,
        d: &PassiveObjectDocument,
    ) -> Result<Box<Self>> {
        let s = dnf_pvf::sd::Document::parse(&a.read("data/skill/gunner.sd")?)?;
        let clips = (0..3)
            .map(|i| {
                AttachedClip::load(
                    a,
                    owner,
                    d.motions.get(i).context("missing scope motion")?,
                    0,
                    1,
                )
            })
            .collect::<Result<_>>()?;
        Ok(Box::new(Self {
            clips,
            appear: [
                s.int("ns appear x distance")?,
                s.int("ns appear y distance")?,
                s.int("ns appear time")?,
            ],
            recoil: [
                s.int("ns recoil y distance")?,
                s.int("ns recoil delay")?,
                s.int("ns recoil time")?,
            ],
            vanish: [
                s.int("ns disappear y distance")?,
                s.int("ns disappear delay")?,
                s.int("ns disappear time")?,
            ],
        }))
    }
}

pub(in crate::passive_object) struct Hit {
    glass: AttachedClip,
    step: i32,
}

impl Hit {
    /// 600C63、67F4F0 分别引用 ETC0 与纵向补判间距。
    pub(in crate::passive_object) fn load(
        a: &Archive,
        owner: &str,
        d: &PassiveObjectDocument,
    ) -> Result<Box<Self>> {
        let step = dnf_pvf::sd::Document::parse(&a.read("data/skill/gunner.sd")?)?
            .int("ns hit box y term")?;
        ensure!(step > 0, "invalid sniping box interval");
        Ok(Box::new(Self {
            glass: AttachedClip::load(
                a,
                owner,
                d.motions.first().context("missing HitGlass")?,
                0,
                1,
            )?,
            step,
        }))
    }
}

pub(in crate::passive_object) struct Aim {
    interval: i32,
    speed: [i32; 2],
    bound: [i32; 2],
    axes: [MotionAxis; 2],
    count: i32,
    ready: i32,
    origin: [i32; 3],
    alpha: u8,
    delivered: i32,
    // 67F318 的两个 ETC 动画属于 67E730 的屏幕层，不登记到物件世界附层。
    shot: Option<(i32, [AttachedAnimation; 2])>,
}

impl Aim {
    /// 67E4C0 依序读取五个 WORD。创建坐标在安装附加数据后才生效。
    pub(in crate::passive_object) fn read(r: &mut dnf_protocol::Reader<'_>) -> Result<Box<Self>> {
        let mut word = || r.u16().map(i32::from);
        Ok(Box::new(Self {
            interval: word()?,
            speed: [word()?, word()?],
            bound: [word()?, word()?],
            axes: [MotionAxis {
                position: 0.,
                velocity: 0.,
                acceleration: 0,
                acceleration_remaining_ms: 0,
            }; 2],
            count: 0,
            ready: 0,
            origin: [0; 3],
            alpha: 255,
            delivered: 0,
            shot: None,
        }))
    }

    /// 67F430 对移动后的整步判定横纵坐标，越界只拒绝对应轴。
    fn permits(&self, axis: usize, n: i32, actor: [i32; 3], map: Option<&CNRDMap>) -> bool {
        n >= [0, -120][axis]
            && n.abs_diff(actor[axis]) <= self.bound[axis] as u32
            && map.is_none_or(|m| n < [m.columns() as i32 * 16, m.rows() as i32 * 12][axis])
    }
}

/// 67F4F0 将同一平面上的判定按 Y、Z 同步平移，所有判定仍共用一份命中历史。
fn project(boxes: &mut Vec<[i32; 6]>, term: i32, origin: i32, end: i32) {
    let n = boxes.len();
    if n == 0 {
        return;
    }
    for b in boxes.iter_mut() {
        let dz = (b[2] + b[5]).max(0) / term * term;
        b[1] -= dz;
        b[2] -= dz;
    }
    let mut d = term;
    while origin + boxes[0][1] + d < end {
        for i in 0..n {
            let mut b = boxes[i];
            b[1] += d;
            b[2] += d;
            boxes.push(b);
        }
        d += term;
    }
}

impl PassiveObject {
    /// 600EE5 的创建者性别仅用于这次射击的语音。
    pub(crate) fn set_sniping_gunner(&mut self, female: bool) {
        self.additional.sniping_female = female;
    }

    /// 5EB9A0 只改固定伤害和打击停顿，玻璃是 ETC0 附层。
    pub(in crate::passive_object) fn start_sniping_hit(&mut self) -> Result<()> {
        if let Class::CNNielSnipingHit(h) = &self.definition.class {
            self.native_hit_pause = Some(false);
            self.attack
                .as_mut()
                .context("missing NielSnipingHit ATK")?
                .damage = self.level as f32;
            self.attached.push(h.glass.start(self.motion.spawn.at, 0.)?);
        }
        Ok(())
    }

    /// 600C80 对活动受体命中才记录成功，音效延迟到 ANI 第四帧。
    pub(crate) fn sniping_contact(&mut self) {
        if matches!(self.definition.class, Class::CNNielSnipingHit(_)) {
            self.visual_index = 1;
        }
    }

    /// 67F378 观察席改用 ScopeOther，不会再由观察者输入生成命中。
    pub(in crate::passive_object) fn start_scope(&mut self, control: bool) -> Result<()> {
        let origin = self.position();
        let Some(aim) = self.additional.aim.as_mut() else {
            return Ok(());
        };
        let Class::CNNielSnipingScope(def) = &self.definition.class else {
            unreachable!()
        };
        aim.origin = origin;
        for i in 0..2 {
            aim.axes[i].position = origin[i] as f32;
        }
        aim.ready = self.motion.spawn.at;
        self.last_class_reset = aim.ready;
        self.received_state = Some(SCOPE_APPEAR);
        if control {
            self.class_sound("SNIPING_START");
        } else {
            let clip = &def.clips[0];
            self.install_motion(
                clip.path.clone(),
                Some(clip.clip.clone()),
                self.motion.spawn.at,
            )?;
        }
        Ok(())
    }

    /// 67F200 只接受出现、瞄准、后坐及消失之间的合法边。
    pub(in crate::passive_object) fn scope_transition(&self, to: u8) -> bool {
        self.additional.aim.is_some()
            && matches!(
                (self.received_state, to),
                (Some(SCOPE_APPEAR | SCOPE_FIRE), SCOPE_AIM) | (Some(SCOPE_AIM), SCOPE_FIRE) | (Some(SCOPE_AIM | SCOPE_FIRE), SCOPE_EXIT)
            )
    }

    /// 67F280 每次开火独立重新启动 Bullet 与 BulletEffect。观察席只播放效果。
    pub(in crate::passive_object) fn scope_state(&mut self, state: u8, now: i32) -> Result<()> {
        ensure!(self.scope_transition(state), "invalid scope state");
        let origin = self.position();
        let Class::CNNielSnipingScope(def) = &self.definition.class else {
            unreachable!()
        };
        let s = self.additional.aim.as_mut().unwrap();
        self.received_state = Some(state);
        self.last_class_reset = now;
        if matches!(state, SCOPE_FIRE | SCOPE_EXIT) {
            s.origin = origin;
        }
        if state == SCOPE_FIRE {
            ensure!(s.count < self.level, "spent scope");
            s.count += 1;
            if s.count < self.level {
                s.ready = now.wrapping_add(s.interval);
            }
            if !self.remote {
                s.shot = Some((
                    now,
                    [def.clips[1].start(now, 0.)?, def.clips[2].start(now, 0.)?],
                ));
            }
            self.class_sound("SNIPING_SHOT");
            if !self.remote {
                self.class_sound("SNIPING_BULLET");
            }
        }
        Ok(())
    }

    /// 725932 只有瞄准和射击期间镜头跟随准星。
    pub(crate) fn scope_focused(&self) -> bool {
        matches!(self.received_state, Some(SCOPE_AIM | SCOPE_FIRE))
    }

    /// 725932、67EF30 三个输入共用同一个冷却截止时间。
    pub(crate) fn scope_ready(&self, now: i32) -> bool {
        self.received_state == Some(SCOPE_AIM)
            && self
                .additional
                .aim
                .as_ref()
                .is_some_and(|s| s.count < self.level && now.wrapping_sub(s.ready) >= 0)
    }

    /// 67EDC0、725932 只有控制者驱动坐标及发射状态；返回本次唯一的命中落点。
    pub(crate) fn drive_scope(
        &mut self,
        actor: [i32; 3],
        dirs: [Direction; 2],
        map: Option<&CNRDMap>,
        elapsed: i32,
        now: i32,
        fire: bool,
        expired: bool,
    ) -> Result<Option<[i32; 3]>> {
        if !self.native_controls() || self.received_state != Some(SCOPE_AIM) {
            return Ok(None);
        }
        if expired {
            self.request_action(ActionTarget::Custom(3), now)?;
            return Ok(None);
        }
        if fire && self.scope_ready(now) {
            self.request_action(ActionTarget::Custom(2), now)?;
            return Ok(Some(self.position()));
        }
        let s = self
            .additional
            .aim
            .as_mut()
            .context("missing sniping parameters")?;
        for i in 0..2 {
            let mut axis = s.axes[i];
            axis.advance(elapsed, Some(&mut |n| s.permits(i, n, actor, map)))?;
            let sign = match dirs[i] {
                Direction::Up | Direction::Left => -1,
                Direction::Down | Direction::Right => 1,
                Direction::Stopped => 0,
            };
            axis.velocity = (sign * s.speed[i]) as f32;
            self.motion.position[i] = axis.position;
            s.axes[i] = axis;
        }
        Ok(None)
    }

    /// 局部批次可能先收到 15h 再收到 05h。每发最多接受一个与范围和剩余次数一致的落点。
    pub(crate) fn accept_sniping_hit(&mut self, pos: [i32; 3], actor: [i32; 3]) -> bool {
        let Some(s) = self.additional.aim.as_mut() else {
            return false;
        };
        let credit = s.count + i32::from(self.received_state == Some(SCOPE_AIM));
        if !self.remote
            || s.delivered >= credit
            || s.delivered >= self.level
            || pos[2] != 0
            || !(0..2).all(|i| s.permits(i, pos[i], actor, None))
        {
            return false;
        }
        s.delivered += 1;
        self.motion.position = pos.map(|n| n as f32);
        s.origin = pos;
        true
    }

    /// 中断后由原有物件销毁通知撤走观察席准星。
    pub(crate) fn cancel_scope(&mut self) -> Result<()> {
        if self.additional.aim.is_some() && self.native_controls() && !self.dead {
            self.destroy()?;
        }
        Ok(())
    }

    /// 67E498…67E49D 掩码为 FF000000，只有消失段改透明度，保留本机和观察席 ANI 的 RGB。
    pub(super) fn scope_alpha(&self) -> Option<u8> {
        (self.received_state == Some(SCOPE_EXIT)).then_some(self.additional.aim.as_ref()?.alpha)
    }

    /// 67E040 运动用原 BC7400、BC7430。67EDC0 在动画表现后才派发状态。
    pub(in crate::passive_object) fn advance_sniping(
        &mut self,
        now: i32,
        map: Option<&CNRDMap>,
    ) -> Result<bool> {
        let control = self.native_controls();
        if let Class::CNNielSnipingHit(h) = &self.definition.class {
            if !self.class_emitted
                && let Some(map) = map
            {
                let y = GetYPos(self);
                if let Some(ani) = &mut self.animation {
                    for frame in &mut Arc::make_mut(&mut ani.clip).frames {
                        project(&mut frame.attack_boxes, h.step, y, map.rows() as i32 * 12);
                    }
                }
                self.class_emitted = true;
            }
            if self.visual_index < 2
                && self
                    .animation
                    .as_ref()
                    .and_then(|a| GetAnimationFrameIndex(a))
                    .is_some_and(|f| f >= 4)
            {
                self.class_sound(
                    match (self.additional.sniping_female, self.visual_index == 1) {
                        (true, true) => "R_FG_SNIPING_SUC",
                        (true, false) => "R_FG_SNIPING_FAIL",
                        (false, true) => "R_GN_SNIPING_SUC",
                        (false, false) => "R_GN_SNIPING_FAIL",
                    },
                );
                self.visual_index = 2;
            }
            if control && self.attached.first().is_none_or(|a| IsEnd(&a.clock)) {
                self.destroy()?;
            }
            return Ok(true);
        }
        let Some(s) = self.additional.aim.as_mut() else {
            return Ok(false);
        };
        let Class::CNNielSnipingScope(d) = &self.definition.class else {
            unreachable!()
        };
        if let Some((_, layers)) = &mut s.shot {
            for layer in layers {
                ProcAnimation(&mut layer.clock, now)?;
            }
        }
        let age = now.wrapping_sub(self.last_class_reset);
        let mut next = None;
        let arc = |h: i32, t: i32, n: i32| {
            if t <= n / 2 {
                GetAccel(0., h as f32, t, n / 2, true)
            } else {
                GetAccel(h as f32, 0., t - n / 2, n / 2, false)
            }
        };
        match self.received_state {
            Some(SCOPE_APPEAR) => {
                let [dx, dy, ms] = d.appear;
                self.motion.position[0] =
                    (s.origin[0] - GetUniformVelocity(dx as f32, 0., age, ms)) as f32;
                self.motion.position[1] = (s.origin[1] - arc(dy, age, ms)) as f32;
                if age >= ms {
                    next = Some(1);
                }
            }
            Some(SCOPE_FIRE) => {
                let [height, delay, time] = d.recoil;
                let t = age - delay;
                let dy = if t <= time / 2 {
                    arc(height, t, time / 2)
                } else {
                    arc(height / 2, t - time / 2, time / 2)
                };
                self.motion.position[1] = (s.origin[1] - dy) as f32;
                if t >= time {
                    next = Some(if s.count >= self.level { 3 } else { 1 });
                }
            }
            Some(SCOPE_EXIT) => {
                let [dy, delay, time] = d.vanish;
                self.motion.position[1] =
                    (s.origin[1] + GetUniformVelocity(0., dy as f32, age - delay, time)) as f32;
                s.alpha = GetUniformVelocity(255., 0., age - delay, time) as u8;
                if age >= delay + time && control {
                    self.destroy()?;
                }
            }
            _ => {}
        }
        if control && let Some(i) = next {
            self.request_action(ActionTarget::Custom(i), now)?;
        }
        Ok(true)
    }
}
