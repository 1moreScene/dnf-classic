//! 71CC3E、70E400 的女枪手滑行、后跳与逐发反冲。速度来自同一份 Gunner.sd。
use crate::character::movement_control::RateSource;
use crate::global::animation::{
    GetAnimationFrameIndex, GetCurrentAnimation, GetCustomAni, GetFrameStartTime,
};
use crate::global::motion::{GetOppositeDirection, IsMovablePosCollisionObject, SetZVelocity};
use crate::global::object::GetDirection;
use super::*;
use crate::{
    character::{
        grab::GrabFrame, movement::MovementAxisParameters, movement_control::MovementAxisControl,
        state::GravityMode,
    },
    world::{CollisionFootprint, PassiveObjectCollision},
};
use std::cell::Cell;

pub(super) struct Spriggan {
    slide_velocity: i32,
    slide_acceleration: i32,
    init_velocity: i32,
    shoot_velocity: i32,
    gravity: i32,
    pub(super) anchor: [i32; 3],
    placement: Option<([i32; 3], bool)>,
    pose: Cell<Option<(i32, GrabFrame)>>,
}

impl Spriggan {
    /// 9292F0 读取的五个整数只在女枪手装配时解析。
    pub(super) fn load(archive: &Archive) -> Result<Self> {
        let sd = dnf_pvf::sd::Document::parse(&archive.read("data/skill/gunner.sd")?)?;
        Ok(Self {
            slide_velocity: sd.int("ts x velocity")?,
            slide_acceleration: sd.int("ts x accel")?,
            init_velocity: sd.int("ts init velocity")?,
            shoot_velocity: sd.int("ts shoot velocity")?,
            gravity: sd.int("ts gravity")?,
            anchor: [0; 3],
            placement: None,
            pose: Cell::new(None),
        })
    }

    /// 70DBFC 在试探段向前减速，达到零速度时停止加速。
    pub(super) fn slide(&self, r: &mut CharacterRuntime) -> Result<()> {
        basic::decelerate(r, 0, self.slide_velocity, self.slide_acceleration)?;
        basic::directions(r, [GetDirection(&r.resources), MovementDirection::Stopped])
    }

    /// 5D46D4…5D473C 只有尚处于额外动作 12 时才保存锚点。退跳时受体留在原地。
    pub(super) fn bind(&mut self, r: &CharacterRuntime) {
        let [x, y, _] = r.position();
        self.anchor = [
            x + if GetDirection(&r.resources) == MovementDirection::Right {
                60
            } else {
                -60
            },
            y + 1,
            0,
        ];
        self.placement = None;
        self.pose.set(None);
    }

    /// 5D4D80…5D4EA3 按主体换帧锁定一次受体姿势。第 2 帧晚于起点 70 毫秒才首次被看到时跳过着地帧。
    pub(super) fn grab_frame(&self, r: &CharacterRuntime) -> Option<GrabFrame> {
        let motions = &r.resources.motions;
        let (body, clock) = GetCurrentAnimation(motions)?;
        let frame = if Some(body) == GetCustomAni(motions, 13) {
            GetAnimationFrameIndex(clock)? as i32
        } else {
            -1
        };
        if let Some((last, pose)) = self.pose.get()
            && last == frame
        {
            return Some(pose);
        }
        let pose = if frame == -1 || (frame == 2 && clock.frame_elapsed_ms() <= 70) {
            GrabFrame::LandingStart
        } else {
            GrabFrame::DownLast
        };
        self.pose.set(Some((frame, pose)));
        Some(pose)
    }

    /// 71CC8D 换主体，不重入状态 22，不清除绑定关系。
    pub(super) fn jump(&self, r: &mut CharacterRuntime, gun: &Gunner) -> Result<()> {
        basic::select_extra_motion(r, 13)?;
        r.movement.SetStaticSpeedInfo([RateSource::Fixed as i32, RateSource::Fixed as i32],
            [1000, gun.draw_rate(r)],
            [1.; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        Self::recoil(r, self.init_velocity, false)
    }

    /// 70E400…70E4C0 在地面试一次正前方的占地。收包和本机请求都以当时位置为准。
    pub(super) fn prepare(
        &mut self,
        r: &CharacterRuntime,
        world: &ObjectWorld,
        map: Option<&CNRDMap>,
    ) {
        self.placement = None;
        let Some(map) = map else {
            return;
        };
        let [x, y, _] = r.position();
        let check = [
            x + if GetDirection(&r.resources) == MovementDirection::Right {
                3
            } else {
                -3
            },
            y,
            0,
        ];
        let bodies = world
            .instances
            .iter()
            .filter_map(PassiveObjectCollision::from_instance)
            .collect::<Vec<_>>();
        let free = IsMovablePosCollisionObject(
            map,
            &CollisionFootprint {
                position: check,
                ..r.collision_footprint()
            },
            r.floating_height,
            &bodies,
        );
        self.placement = Some((check, free));
    }

    /// 70E400 在 PTL 和烟尘发出后才前移并降低高度，受阻时两轴都不改。
    pub(super) fn shoot(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        let [x, y, z] = r.position();
        let next = x + if GetDirection(&r.resources) == MovementDirection::Right {
            3
        } else {
            -3
        };
        if !matches!(self.placement.take(), Some((p, false)) if p == [next, y, 0]) {
            for (axis, v) in r.physics.axes.iter_mut().zip([next, y, (z - 3).max(0)]) {
                axis.position = v as f32;
            }
        }
        Self::recoil(r, self.shoot_velocity, true)
    }

    /// 71CCE3、70E4C6 使用变速后的 AD6F00 帧差，同速向后和向上。首次由速度零点截断，逐发指定截止时间。
    fn recoil(r: &mut CharacterRuntime, speed: i32, firing: bool) -> Result<()> {
        let (_, clock) =
            GetCurrentAnimation(&r.resources.motions).context("missing Spriggan body")?;
        let duration = if firing {
            GetFrameStartTime(clock, 3) - GetFrameStartTime(clock, 2)
        } else {
            GetFrameStartTime(clock, 1)
        };
        ensure!(duration > 0, "empty Spriggan recoil frame");
        let acceleration = speed.wrapping_mul(-1000) / duration;
        r.movement.SetStaticMoveInfo(
            0,
            MovementAxisControl {
                parameters: MovementAxisParameters {
                    straight_speed: speed,
                    diagonal_speed: speed,
                    acceleration,
                },
                accept_direction_input: false,
                stop_at_zero_velocity: !firing,
            },
            &mut r.physics,
        )?;
        basic::directions(
            r,
            [
                GetOppositeDirection(GetDirection(&r.resources)),
                MovementDirection::Stopped,
            ],
        )?;
        SetZVelocity(&mut r.physics, speed as f32)?;
        r.action.SetZAccel(
            GravityMode::Explicit,
            acceleration,
            &mut r.physics,
            &mut r.resources,
        )?;
        if firing {
            for axis in [0, 2] {
                r.physics.set_acceleration_remaining(axis, duration)?;
            }
        } else {
            r.physics.stop_acceleration_at_zero_velocity(2)?;
        }
        Ok(())
    }

    /// 70E631 末发后从静止下落，721D0E 等待实际落地再申请站立。
    pub(super) fn descend(&self, r: &mut CharacterRuntime) -> Result<()> {
        SetZVelocity(&mut r.physics, 0.)?;
        r.action.SetZAccel(
            GravityMode::Explicit,
            self.gravity,
            &mut r.physics,
            &mut r.resources,
        )
    }
}

impl Punisher {
    /// 远端 22[1] 到达时，以同一地图检查该发射击的可达位置，不在收包时再产生状态请求。
    pub(in crate::jobs) fn prepare_shot(
        &mut self,
        r: &CharacterRuntime,
        world: &ObjectWorld,
        map: Option<&CNRDMap>,
        request: &StateRequest,
    ) {
        if request.state.job::<GunnerState>() == Some(GunnerState::TreadShoot)
            && request.arguments == [super::SHOOT]
            && self.accepts(r, request)
            && let Some(at) = &mut self.spriggan
        {
            at.prepare(r, world, map);
        }
    }
}
