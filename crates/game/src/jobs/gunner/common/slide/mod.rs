//! CNGunner 的滑铲先保留跑步帧，再按起招时的物理速度进入减速阶段。
use crate::character::movement_control::RateSource;
use crate::global::attack::SetCurrentAttacknUpForce;
use crate::global::motion::GetVelocity;
use crate::global::object::GetDirection;
use crate::global::skill::{GetLevelData, GetSkill};
use super::super::{
    basic::{decelerate, directions},
    player::{FollowingEffect,PlayerEffects},
};
use crate::{
    character::{
        action_entry::{ActionEntryEnvironment, ActionMotion},
        movement::{MovementAxisParameters, MovementDirection},
        movement_control::MovementAxisControl,
        runtime::CharacterRuntime,
    },
    numeric::truncate_i32,
    passive_object::{EffectClip, ObjectWorld},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::{Archive, parameter::EtcParameterDocument};

pub(super) struct SlideResources {
    base: i32,
    revision: f32,
    start: EffectClip,
    trail: EffectClip,
}

impl SlideResources {
    /// 44C279..44C330 先读非决斗场的男、女基准和修正率，后三列属于模式 4。
    pub fn load(archive: &Archive, female: bool) -> Result<Self> {
        let doc = EtcParameterDocument::parse(&archive.read("etc/etcparameter.etc")?)?;
        let values = &doc
            .declarations
            .iter()
            .rev()
            .find(|d| d.tag == "[gunner dash attack speed revision]")
            .context("missing gunner dash attack parameters")?
            .values;
        ensure!(values.len() == 6, "invalid gunner dash attack parameters");
        Ok(Self {
            base: values[usize::from(female)].integer()?,
            revision: values[2].float()?,
            start: EffectClip::load(
                archive,
                "character/gunner/effect/animation/dashattackdust1.ani",
            )?,
            trail: EffectClip::load(
                archive,
                "character/gunner/effect/animation/dashattackdust2.ani",
            )?,
        })
    }
}

pub(super) struct Slide {
    speed: i32,
    acceleration: i32,
    running_frame: i32,
    last_dust: Option<i32>,
}

impl Slide {
    /// 70D1F9..70D2AE。4DAFB0 已处理本帧方向键，使用当时的横向分量，包括松键后的零速。
    pub fn prepare(r: &mut CharacterRuntime) -> Result<Self> {
        let res = &r.resources;
        let duration = res.motions.body_frame_time(
            ActionMotion::DashAttack,
            0,
            res.GetDashAttackSlideStopFrame(),
        )?;
        let velocity = GetVelocity(&r.physics, 0);
        let speed = truncate_i32((f64::from(velocity) * f64::from(4.1_f32)).abs()).max(200);
        let acceleration = speed
            .wrapping_mul(-1000)
            .checked_div(duration)
            .context("invalid gunner dash attack time")?;
        let running_frame = res
            .motions
            .motion_snapshot()
            .context("missing running animation")?
            .frame;
        r.movement.SetStaticMoveInfo(
            0,
            MovementAxisControl {
                parameters: MovementAxisParameters {
                    straight_speed: 0,
                    diagonal_speed: 0,
                    acceleration: 0,
                },
                accept_direction_input: false,
                stop_at_zero_velocity: false,
            },
            &mut r.physics,
        )?;
        Ok(Self {
            speed,
            acceleration,
            running_frame,
            last_dust: None,
        })
    }

    /// 7178F2..717929。公共入口已安装攻击资料，准备期间主体仍停在原来的跑步帧。
    pub fn hold(&self, r: &mut CharacterRuntime, modifier:&mut crate::skill::SkillModifierChain) -> Result<()> {
        // 7178A0..7178F2 只覆盖本次 DashAttack 的浮空力。
        if r.common_skills.active(super::ammo::SLIDE)
            && let Some(s) = GetSkill(&r.skills, super::ammo::SLIDE)
        {
            SetCurrentAttacknUpForce(
                &mut r.resources.motions.attack,
                GetLevelData(s, 1, s.level, Some(modifier)),
            );
        }
        let res = &mut r.resources;
        let dash = res.body_motion(ActionMotion::Dash, 0);
        res.install_body_motion(dash)?;
        res.seek_body_frame(self.running_frame)?;
        res.pause_body_motion(true)
    }

    /// 71C620..71C9E5。初始装备的准备期为 150 毫秒，运动与动画分别使用修正移速和攻速。
    pub fn update(
        &mut self,
        resources: &SlideResources,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        elapsed: i32,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let facing = GetDirection(&r.resources);
        let right = facing == MovementDirection::Right;
        if self.last_dust.is_none() {
            if elapsed < 150 {
                return Ok(());
            }
            let delta = r
                .resources
                .attributes
                .movement_speed
                .wrapping_sub(resources.base);
            let rate = truncate_i32(f64::from(delta) * f64::from(resources.revision))
                .wrapping_add(resources.base);
            r.movement.SetStaticSpeedInfo([RateSource::Fixed as i32, RateSource::Attack as i32],
                [rate, 1000],
                [1., 1.],
                &mut r.physics,
                &mut r.resources,
            )?;
            let body = r.resources.body_motion(ActionMotion::DashAttack, 0);
            r.resources.install_body_motion(body)?;
            r.resources.restart_body_motion()?;
            decelerate(r, 0, self.speed, self.acceleration)?;
            directions(r, [facing, MovementDirection::Stopped])?;
            world
                .effects
                .push(resources.start.CreatePooledObject(now, r.position(), right)?);
            r.resources.play("SLIDING");
            if r.common_skills.active(super::ammo::SLIDE) { super::ammo::attach(r,fx,true)?; }
        }
        // 71C8F6 的初值为 -400，第一次切换主体的同一帧就有跟随尘土。
        if self
            .last_dust
            .is_none_or(|last| elapsed.wrapping_sub(last) >= 400)
        {
            fx.following.push(FollowingEffect {
                variation: [0, 0],
                path: resources.trail.path.into(),
                animation: resources.trail.start(now)?,
                mirrored: !right,
                offset: [0; 3],
            });
            self.last_dust = Some(elapsed);
        }
        Ok(())
    }
}
