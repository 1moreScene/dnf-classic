//! 793EF9 的格挡分段、784D5D 的正面判定及 787C00 的反击。
use super::*;
use crate::{attack::AttackInfo, collision::CollisionBox, passive_object::StationaryCreation};

#[derive(Default)]
pub(super) struct Guard {
    until: Option<i32>,
    last: Option<i32>,
    counter: bool,
    released: bool,
    pub(super) duration: i32,
    dust: bool,
}

impl Techniques {
    /// 787CA5..787DDD 的创建参数和十字节附加数据。短剑和巨剑各有列偏移。
    pub(super) fn guard_data(kind: usize, v: &mut Values<'_>) -> Option<(i32, [u8; 10])> {
        if v.rank(1) <= 0 || !v.unlocked(kind, &[(3, 0), (0, 1)]) {
            return None;
        }
        let (skill, col) = if kind == 3 { (14, 3) } else { (12, 4) };
        let mut data = [0; 10];
        data[..4].copy_from_slice(&(v.level(skill, col + 1) as f32 * 0.1).to_le_bytes());
        data[4..6].copy_from_slice(&(v.level(skill, col + 2) as u16).to_le_bytes());
        data[6..].copy_from_slice(&v.level(skill, col + 3).to_le_bytes());
        Some((v.level(skill, col) - 100, data))
    }

    /// 784D5D..785122 在 STUCK 和背击门之后安装本次减伤。仅控制者发受击动作。
    pub(crate) fn defend(
        &self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        attack: &AttackInfo,
        direction: Direction,
        contact: CollisionBox,
        stuck: bool,
    ) -> Option<i32> {
        if stuck
            || r.action.state.job::<State>() != Some(State::Guard)
            || direction != r.resources.facing
            || !(attack.weapon_damage_apply
                || attack.damage > 0.
                || attack.absolute_damage > 0
                || attack.damage_reaction != 0)
        {
            return None;
        }
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        if v.rank(1) <= 0 {
            return None;
        }
        let now = r.resources.now_ms;
        let counter = !self.guard.counter
            && !self.guard.released
            && self
                .guard
                .until
                .is_some_and(|end| now.wrapping_sub(end) <= 0)
            && self
                .guard
                .last
                .is_none_or(|t| now.wrapping_sub(t) > v.fixed(1, 4));
        if r.controlling {
            let height = crate::numeric::truncate_i32(
                f64::from(contact.origin[2]) + f64::from(contact.size[2]) * 0.5,
            );
            r.queue.request(
                r.action.state,
                vec![1, height, if counter { 2 } else { 0 }, direction as i32],
                0,
                true,
                false,
            );
        }
        Some(match attack.attack_type {
            0 => 100 - v.level(1, 2),
            1 => 100 - v.level(1, 3),
            _ => 100,
        })
    }

    /// 794098、787C3F 先退后进，用相同的速度和时间换算加速度。
    fn slide(r: &mut CharacterRuntime, dir: Direction, speed: i32, ms: i32) -> Result<()> {
        ensure!(ms > 0, "invalid guard time");
        basic::decelerate(r, 0, speed, -1000 * speed / ms)?;
        basic::directions(r, [dir, Direction::Stopped])
    }

    /// 793F32 的四项参数依次为阶段、接触高度、受击类别和方向。
    pub(super) fn enter_guard(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        kind: usize,
        request: &StateRequest,
    ) -> Result<()> {
        let [phase, height, mode, dir] = request.arguments[..] else {
            anyhow::bail!("invalid guard arguments")
        };
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        ensure!(
            self.loaded.contains(&1)
                && v.rank(1) > 0
                && matches!((phase, mode), (0, 0) | (1, 0 | 2))
                && matches!(dir, 0 | 1),
            "invalid guard state"
        );
        let start = r.action.state != request.state;
        let facing = if dir == 0 {
            Direction::Left
        } else {
            Direction::Right
        };
        let now = r.resources.now_ms;
        if start {
            r.resources.play("SWD_GUARD");
            r.resources.play("SM_GUARD");
            self.guard.counter = false;
            self.guard.released = false;
            self.guard.until = if phase == 0 && v.unlocked(kind, &[(3, 0), (0, 1)]) {
                Some(now.wrapping_add(v.fixed(1, 1)))
            } else {
                None
            };
        }
        self.phase = phase;
        self.guard.duration = if phase == 1 {
            v.level(1, 1)
        } else if start {
            v.fixed(1, 0)
        } else {
            0
        };
        let speed = if phase == 1 { v.level(1, 0) } else { 0 };
        if mode == 2 {
            self.guard.counter = true;
            self.guard.last = Some(now);
        }
        self.guard.dust = false;
        basic::begin_extra(r, 0, None)?;
        r.resources.facing = facing;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .set_rates([0; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        if phase == 1 {
            Self::slide(r, facing.opposite(), speed, self.guard.duration)?;
            r.resources.play("SWD_GUARDED");
        } else {
            basic::directions(r, [Direction::Stopped; 2])?;
        }
        basic::finish_motion(
            r,
            ActionEntryRequest {
                state: request.state,
                arguments: request.arguments.clone(),
                reset_state_timer: true,
                reset_body_motion: true,
            },
        )?;
        let res = &mut r.resources;
        res.motions.seek_frame(phase, now)?;
        res.motions.set_paused(true, now)?;
        if phase == 1 {
            let z = height.clamp(22, 71);
            let dx =
                crate::numeric::truncate_i32(crate::random::interpolate_range(23., 6., z - 22, 49));
            self.attach(res, fx, "guard/spark", 1, [dx, -z])?;
        }
        Ok(())
    }
    /// 787AAD 按移动速度产生烟尘。格挡僵直结束后控制者创建攻击，远端仅重播位移。
    pub(crate) fn advance_guard(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        kind: usize,
        objects: &mut ObjectWorld,
    ) -> Result<()> {
        if r.action.state.job::<State>() != Some(State::Guard) || self.phase != 1 {
            return Ok(());
        }
        if !self.guard.dust && r.physics.axes[0].velocity.abs() > 40. {
            self.attach(&r.resources, fx, "guard/dust", 1, [-45, 0])?;
            self.guard.dust = true;
        }
        let now = r.resources.now_ms;
        if now.wrapping_sub(r.resources.state_started_ms) < self.guard.duration {
            return Ok(());
        }
        let facing = r.resources.facing;
        if !self.guard.counter || self.guard.released {
            if r.controlling {
                r.queue
                    .request(r.action.state, vec![0, 0, 0, facing as i32], 0, true, false);
            }
            return Ok(());
        }
        self.guard.released = true;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let duration = v.fixed(1, 2);
        let speed = v.fixed(1, 3);
        let wave = Self::guard_data(kind, &mut v);
        Self::slide(r, facing, speed, duration)?;
        self.guard.duration += duration + 100;
        r.resources.motions.seek_frame(0, now)?;
        if r.controlling
            && let Some((parameter, data)) = wave
        {
            let position = r.position();
            let right = facing == Direction::Right;
            let definition = self
                .objects
                .get(&20039)
                .context("missing guard wave")?
                .clone();
            let id = objects.create_at_level(
                definition,
                position.map(|n| n as f32),
                right,
                now,
                parameter,
            )?;
            let o = objects
                .instances
                .iter_mut()
                .find(|o| o.id == id)
                .context("missing guard wave instance")?;
            o.apply_creation_data(&data)?;
            if let Some(owner) = r.network_identity {
                o.stationary_creation = Some(Box::new(StationaryCreation::GuardWave(
                    StationaryObjectPacket {
                        identity: o.local_identity(),
                        owner: Some(owner),
                        index: 20039,
                        parameter,
                        data,
                        direction: if right {
                            ObjectDirection::Right
                        } else {
                            ObjectDirection::Left
                        },
                        position: position.map(|v| v as i16),
                    },
                )));
            }
        }
        Ok(())
    }
}
