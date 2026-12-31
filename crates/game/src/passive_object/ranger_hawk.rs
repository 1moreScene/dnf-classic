//! 601340 → D7F064。双鹰回旋独立枪体的两段运动、攻击历史、图形和回收。
/// 双鹰回旋按原飞行和返回状态接受接枪。
const HAWK_OUTBOUND: u8 = crate::passive_object::state::FIRST_CUSTOM;
const HAWK_RETURN: u8 = 3;

impl PassiveObject {
    /// 601340 在装配、创建以及死亡左轮判定中使用相同的枪体编号。
    pub(crate) const DOUBLE_GUNHAWK: u16 = 22254;

    /// 双鹰回旋 15 的轮次从零开始。角色发送、枪体资源选择和接枪限制均使用同一末次。
    pub(crate) const LAST_GUNHAWK_THROW: i32 = 2;
}

const LAST_THROW: usize = PassiveObject::LAST_GUNHAWK_THROW as usize;

use crate::global::attack::SetAttackInfoHitDelayRateDamager;
use crate::global::animation::{ProcAnimation, SetfRotateAngle};
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::motion::GetUniformVelocity;
use super::*;
use crate::{interval_timer::IntervalTimer, numeric::truncate_i32, physics::MotionAxis};
use dnf_protocol::peer::{ObjectMessage, SetStatePacket};

pub(super) struct Clips {
    spin: Vec<EffectClip>,
    gun: Vec<EffectClip>,
    fire: Vec<EffectClip>,
    dodge: EffectClip,
}

impl Clips {
    /// 662ACA、662B39、662F38 用原枪序号和轮次查 ANI。各实例独立播放。
    pub(super) fn load(a: &Archive) -> Result<Box<Self>> {
        macro_rules! group { ($($name:literal),*) => {vec![$(
            EffectClip::load(a,concat!("passiveobject/character/gunner/animation/doublegunhawk/",$name,".ani"))?
        ),*]} }
        Ok(Box::new(Self {
            spin: group!(
                "spin1-1", "spin1-2", "spin1-3", "spin2-1", "spin2-2", "spin2-3"
            ),
            gun: group!("gun1", "gun2"),
            fire: group!("fire1", "fire2", "fire3", "fire4"),
            dodge: EffectClip::load(
                a,
                "passiveobject/character/gunner/animation/doublegunhawk/dodge.ani",
            )?,
        }))
    }
}

pub(super) struct Flight {
    number: usize,
    stage: usize,
    started: i32,
    duration: [i32; 3],
    radius: [i32; 2],
    acceleration: i32,
    axes: [MotionAxis; 2],
    hits: IntervalTimer,
    shots: IntervalTimer,
    samples: Option<super::frame_afterimages::Snapshots>,
    offset: [i32;2],
    pub(super) quality: usize,
}

/// 662570 先分别截断速度、加速度的两个分量。运动交给原 520B50 的公共轴。
fn axes(
    position: [f32; 3],
    angle: i32,
    speed: i32,
    acceleration: i32,
    remaining: i32,
) -> [MotionAxis; 2] {
    let (sin, cos) = CNChaser::angle(angle);
    std::array::from_fn(|i| {
        let ratio = [cos, sin][i];
        MotionAxis {
            position: position[i],
            velocity: truncate_i32(f64::from(speed) * ratio) as f32,
            acceleration: truncate_i32(f64::from(acceleration) * ratio),
            acceleration_remaining_ms: remaining,
        }
    })
}

/// 4A8C30 只挂接一次，不给火花附层分配碰撞身份。
fn layer(
    clip: &EffectClip,
    now: i32,
    layer: i32,
    offset: [i32; 2],
    scale: f32,
    angle: f32,
) -> Result<AttachedAnimation> {
    let mut clock = clip.start(now)?;
    SetfRotateAngle(&mut clock, angle);
    ProcAnimation(&mut clock, now)?;
    Ok(AttachedAnimation {
        offset,
        scale,
        ground: false,
        path: clip.path.to_owned(),
        clock,
        layer,
    })
}

/// 662A26…662A73 的两张栈表相邻，自动档 3 读到紧接其后的第一轮间隔。
fn shot_interval(stage: usize, grade: usize) -> Result<i32> {
    let period = [50, 40, 30];
    let multiplier = [3, 2, 1, period[0]];
    Ok(period.get(stage).context("invalid DoubleGunhawk stage")?
        * multiplier.get(grade).context("invalid DoubleGunhawk grade")?)
}

impl PassiveObject {
    /// 6626F0、662800。创建参数是攻击加成，附加区第一个 WORD 有符号。保留原 OBJ 的 ATK。
    pub(crate) fn start_gunhawk(
        &mut self,
        data: &[u8; 20],
        bonus: i32,
        quality: usize,
        now: i32,
    ) -> Result<()> {
        let definition = self.definition.clone();
        let factory::Class::CNDoubleGunhawk(c) = &definition.class else {
            anyhow::bail!("wrong DoubleGunhawk class")
        };
        let [number, stage] = [data[0] as usize, data[1] as usize];
        let terms: [i32; 9] = std::array::from_fn(|i| {
            i32::from(u16::from_le_bytes([data[2 + i * 2], data[3 + i * 2]]))
        });
        let [angle, out, hover, back, rx, ry, speed, interval, scale] = terms;
        ensure!(
            number < 2 && stage <= LAST_THROW && out > 0 && interval > 0,
            "invalid DoubleGunhawk parameters"
        );
        let shot_ms = shot_interval(stage, quality)?;
        let mut angle = i32::from(angle as i16);
        if !self.motion.right {
            angle = 180 - angle;
        }
        self.play_effect_motion(&c.spin[number * (LAST_THROW + 1) + stage], now)?;
        self.attached
            .push(layer(&c.gun[number], now, -1, [0; 2], 1., 0.)?);
        let atk = self.attack.as_mut().context("missing DoubleGunhawk ATK")?;
        SetCurrentAttackBonusRate(atk, bonus);
        SetAttackInfoHitDelayRateDamager(atk, scale as f32 * 0.01);
        self.native_hit_pause = Some(false);
        self.received_state = Some(HAWK_OUTBOUND);
        // 6626F0 的返回状态沿用同一计时器，出发、悬停和返回共同决定命中次数上限。
        self.begin_contact_series(1 + ((out + hover + back) / interval) as usize);
        let acceleration = speed * 1000 / out;
        self.gunhawk = Some(Box::new(Flight {
            number,
            stage,
            started: now,
            duration: [out, hover, back],
            radius: [rx, ry],
            acceleration,
            axes: axes(self.motion.position, angle, speed, -acceleration, out),
            hits: IntervalTimer::new(interval, -1, false, false),
            // 66275C、66278A…6627B8 仅在效果档非零时创建残影，初始化中尚未评分的自动档也创建。
            samples: (quality>0).then(|| super::frame_afterimages::Snapshots::new(
                crate::character::action_effects::FrameAfterimageParameters {
                    duration:200,interval:50,rgb_ms:200,colors:[[255;4],[255,255,255,0]],
                }
            )),
            offset:[0;2],
            shots: IntervalTimer::new(shot_ms, -1, true, true),
            quality,
        }));
        self.outputs.push((
            self.id,
            self.position(),
            self.motion.right,
            Command::Sound(
                if stage == LAST_THROW {
                    "GUNHAWK_3"
                } else {
                    "GUNHAWK_12"
                }
                .into(),
            ),
        ));
        Ok(())
    }

    /// 662D1C 先检查枪体轮次和水平、纵深距离。角色自己的状态门由施放者检查。
    pub(crate) fn gunhawk_in_reach(&self, parent: [i32; 3]) -> bool {
        self.gunhawk.as_ref().is_some_and(|f| {
            !self.dead
                && f.stage < LAST_THROW
                && self.received_state == Some(HAWK_RETURN)
                && (0..2).all(|i| self.position()[i].abs_diff(parent[i]) <= f.radius[i] as u32)
        })
    }

    /// 662DF1 角色已进入接枪动作时，两枚回程中的枪各自撤销。
    pub(crate) fn caught_gunhawk(&self) -> bool {
        self.gunhawk
            .as_ref()
            .is_some_and(|f| !self.dead && f.stage < LAST_THROW && self.received_state == Some(HAWK_RETURN))
    }

    /// 66266D 只接受一次携带平面角度的状态 3，拒绝重入。
    pub(crate) fn accepts_gunhawk_state(&self, state: u8, args: &[i32]) -> bool {
        self.gunhawk.is_some()
            && self.received_state == Some(HAWK_OUTBOUND)
            && state == HAWK_RETURN
            && matches!(args, [-180 | 0..=359])
    }

    /// 66266D…6626E6 回程从零速度开始，并取消加速时限。
    pub(super) fn gunhawk_return(&mut self, state: u8, args: &[i32], now: i32) -> Result<()> {
        ensure!(
            self.accepts_gunhawk_state(state, args),
            "invalid DoubleGunhawk return"
        );
        let f = self.gunhawk.as_mut().unwrap();
        f.started = now;
        f.offset = [0;2]; // 662647 退出状态 2 即清除 4A6A60 写入的偏移。
        f.axes = axes(self.motion.position, args[0], 0, f.acceleration, -1);
        self.received_state = Some(HAWK_RETURN);
        Ok(())
    }

    /// 662530 从物件层读取残影对象，销毁时和当前实例一同释放。
    pub(super) fn object_afterimages(&self)->Option<&super::frame_afterimages::Snapshots> {
        self.gunhawk.as_ref()?.samples.as_ref()
    }

    /// 662510 在主体 ANI 推进后取样，不能用上一次更新的帧号。
    pub(super) fn sample_gunhawk(&mut self,now:i32)->Result<()> {
        if let Some(mut s)=self.gunhawk.as_mut().and_then(|f|f.samples.take()) {
            s.advance(self,now)?;
            self.gunhawk.as_mut().unwrap().samples=Some(s);
        }
        Ok(())
    }

    /// 4A6A60 写入 +1C0 / +1C4。4A71F3、4A74F0 仅绘制时加到屏幕坐标，不修改碰撞原点。
    pub fn object_draw_offset(&self)->[i32;2] {
        self.gunhawk.as_ref().map_or([0;2],|f|f.offset)
    }

    /// 662BA0 角色与物件各持有自己的时钟。观察席只消费已收的回程角度。
    pub(super) fn advance_gunhawk(&mut self, now: i32, delta: i32, parent: [i32; 3]) -> Result<()> {
        let f = self.gunhawk.as_mut().unwrap();
        for i in 0..2 {
            f.axes[i].advance(delta, None)?;
            self.motion.position[i] = f.axes[i].position;
            self.motion.velocity[i] = f.axes[i].velocity;
        }
        let age = now.wrapping_sub(f.started);
        let [out, hover, back] = f.duration;
        if self.received_state == Some(HAWK_OUTBOUND) && age >= out {
            let t = crate::animation::triangle_phase(
                now.wrapping_sub(self.motion.spawn.at) as u32 as u64,
                150,
            )? as i32;
            f.offset = [(-5., 5.), (0., 1.)].map(|(from, to)| GetUniformVelocity(from, to, t, 150));
        }
        if self.received_state == Some(HAWK_OUTBOUND) && age >= out + hover && !self.remote {
            let from = self.position();
            // 408620 两向均为严格比较。施放者和枪同一 X 时仍按 4085D0 的真实纵深角返回。
            let dx = parent[0] - from[0];
            let angle = if self.motion.right && dx > 0 {
                -180
            } else if !self.motion.right && dx < 0 {
                180
            } else {
                super::homing::planar_direction(from, parent, true)
            };
            if let Some([network_id, object_id]) = self.peer_id {
                self.messages.push(
                    ObjectMessage::State(SetStatePacket {
                        network_id,
                        object_id,
                        state: HAWK_RETURN,
                        arguments: vec![angle],
                    })
                    .message()?,
                );
            }
            self.gunhawk_return(HAWK_RETURN, &[angle], now)?;
        } else if self.received_state == Some(HAWK_RETURN) && age >= back && !self.remote {
            return self.destroy();
        }
        let f = self.gunhawk.as_mut().unwrap();
        if f.hits.isOnEvent(now) {
            self.history.reset_for_attack();
        }
        if !f.shots.isOnEvent(now) {
            return Ok(());
        }
        let factory::Class::CNDoubleGunhawk(c) = &self.definition.class else {
            unreachable!()
        };
        let angle = (self.random.next_value() % 360) as i32;
        let (sin, cos) = CNChaser::angle(angle);
        let radius = [30., 40., 65.][f.stage];
        let x = truncate_i32(cos * radius);
        let y = truncate_i32(sin * radius * f64::from([0.29_f32, 0.4][f.number]));
        let fire = self.random.next_value() as usize % 4;
        let rotation = crate::global::math::Atan2(f64::from(-y), f64::from(x)) as f32;
        self.attached.push(layer(
            &c.fire[fire],
            now,
            if angle <= 180 { 1 } else { -1 },
            [x, y],
            [1., 1.3, 1.8][f.stage],
            rotation,
        )?);
        let count = f.shots.count();
        // 66300C 此处查当帧档位，周期保持 662A26 创建时的取值。
        if f.stage == LAST_THROW && f.quality == 2 && count % 4 == 1 {
            self.attached.retain(|l| l.path != c.dodge.path);
            self.attached.push(layer(&c.dodge, now, 1, [0; 2], 1., 0.)?);
        }
        if count % 2 == 1 {
            self.outputs.push((
                self.id,
                self.position(),
                self.motion.right,
                Command::Sound("G_WREVOLVERA".into()),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
include!("ranger_hawk_test.rs");
