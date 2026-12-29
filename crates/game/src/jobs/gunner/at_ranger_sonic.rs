//! 35 浮空劫击、音速劫击。两性共用 70A7C5 命中窗口与 71297F 状态 38。
use super::GunnerState;
use crate::{
    character::{
        StateRequest,
        action_entry::ActionEntryRequest,
        motion_player::AttackSelection,
        movement::{MovementAxisParameters, MovementDirection},
        movement_control::MovementAxisControl,
        runtime::CharacterRuntime,
        state::{CharacterState, GravityMode, JumpMode, JumpPhase, PauseKind},
    },
    interval_timer::IntervalTimer,
    jobs::{basic, player::PlayerEffects},
    passive_object::{EffectClip, GraphicObject, GraphicReference, ObjectWorld},
    skill::SkillModifierChain,
    world::{CNRDMap, PassiveObjectCollision},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;

pub(in crate::jobs) const ID: i32 = 35;
const MOTION: usize = 46;
const ATTACK: usize = 5;
const LAYER: usize = 4;

pub(in crate::jobs) struct AirRaid {
    attack: u32,
    dust: Option<EffectClip>,
    resets: IntervalTimer,
    prepared_x: Option<i32>,
}

impl AirRaid {
    /// 712A39 和 712A4E 按所属角色的两个 CHR 索引装载。712B2A 只有女枪创建独立尘土。
    pub(in crate::jobs) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        female: bool,
    ) -> Result<Self> {
        let res = &mut r.resources;
        res.motions.load_extra(a, MOTION, res.now_ms)?;
        let attack = res
            .load_attack(a, AttackSelection::Extra(ATTACK))?
            .context("missing AirRaid ATK")?;
        let dust = female
            .then(|| EffectClip::load(a, "character/gunner/effect/animation/atairraiddust.ani"))
            .transpose()?;
        Ok(Self {
            attack,
            dust,
            resets: IntervalTimer::new(0, 0, false, false),
            prepared_x: None,
        })
    }

    /// 70A7C5 在状态 19 成功命中才开放技能 35。STUCK 不能开窗，也不能关闭已打开的窗口。
    pub(in crate::jobs) fn contact(r: &mut CharacterRuntime, stuck: bool) -> Result<()> {
        if r.controlling
            && !stuck
            && r.action.state.job::<GunnerState>() == Some(GunnerState::Windmill)
            && let Some(skill) = r.skills.skills.get_mut(&ID).filter(|s| s.level > 0)
        {
            skill.set_enabled_for_state(true, &mut r.checker)?;
        }
        Ok(())
    }

    /// 接收端等待控制者的 05；本地受击窗口并不代替控制者判定。重复包不能重开历史。
    pub(in crate::jobs) fn accepts(r: &CharacterRuntime, req: &StateRequest) -> bool {
        req.arguments.is_empty()
            && r.action.state.job::<GunnerState>() == Some(GunnerState::Windmill)
            && !r.hp.dead
            && r.skills
                .skills
                .get(&ID)
                .is_some_and(|s| s.level > 0 && (!r.controlling || s.enabled_for_state))
    }

    /// 712C63…712CAD 从当前 X 逐像素向朝向一侧检查，控制席提交前和接收席收包时各用自己的场景。
    pub(in crate::jobs) fn prepare(
        &mut self,
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        map: Option<&CNRDMap>,
        objects: &[PassiveObjectCollision],
    ) {
        self.prepared_x = r.skills.skills.get(&ID).map(|s| {
            let dx = s.static_data(3, Some(modifier));
            let x = r.position()[0];
            let to = if r.resources.facing == MovementDirection::Right {
                x.wrapping_add(dx)
            } else {
                x.wrapping_sub(dx)
            };
            r.reachable_horizontal(to, map, objects)
        });
    }

    /// 71297F…712CD5 的动作入口，移动和动画按同一速度来源，垂直速度独立。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        req: ActionEntryRequest,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        if self.prepared_x.is_none() {
            self.prepare(r, modifier, None, &[]);
        }
        let x = self.prepared_x.take().context("missing AirRaid skill")?;
        let skill = &r.skills.skills[&ID];
        let speed = skill.static_data(1, Some(modifier));
        let rise = skill.static_data(2, Some(modifier));
        let hits = skill.static_data(0, Some(modifier));
        ensure!(hits > 0, "invalid AirRaid hit count");
        let damage = skill.fixed_damage(2, Some(modifier));
        let origin = r.position();
        let facing = r.resources.facing;
        basic::begin_motion(r, MOTION, self.attack)?;
        for axis in 0..2 {
            let speed = if axis == 0 { speed } else { 0 };
            r.movement.set_axis_parameters(
                axis,
                MovementAxisControl {
                    parameters: MovementAxisParameters {
                        straight_speed: speed,
                        diagonal_speed: speed,
                        acceleration: 0,
                    },
                    accept_direction_input: false,
                    stop_at_zero_velocity: false,
                },
                &mut r.physics,
            )?;
        }
        basic::directions(r, [facing, MovementDirection::Stopped])?;
        r.action
            .set_gravity(GravityMode::Explicit, 0, &mut r.physics, &mut r.resources)?;
        r.physics.set_velocity(2, rise as f32)?;
        r.movement
            .set_rates([3, 3], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        r.resources.motions.attack.damage = damage as f32;
        basic::finish_motion(r, req)?;
        if let Some(dust) = &self.dust {
            let reference = r.network_identity.map(|id| GraphicReference {
                object: GraphicObject::Network(id),
                before: false,
            });
            world.effects.push(dust.referenced(
                r.resources.now_ms,
                origin,
                facing == MovementDirection::Right,
                reference,
            )?);
            r.resources.play("R_FG_SONIC_SPIKE");
        }
        effects.attach_melee_range(r, 1., [0; 2], LAYER..LAYER + 1)?;
        effects
            .melee_layer_mut(LAYER)
            .context("missing AirRaid layer")?
            .animation
            .detach_on_finish = false;
        // 712C19…712C4F 在主体速度安装后取整段时长，用 N−1 次重置实现 N 段，按计划期限推进。
        let clock = r
            .resources
            .motions
            .current()
            .context("missing AirRaid body")?
            .1;
        self.resets
            .configure(clock.scaled_duration_ms() / hits, hits - 1, false, false);
        self.resets.start(0);
        r.physics.axes[0].position = x as f32;
        Ok(())
    }

    /// 71F8AC 从主体的动作时钟推进计时器。724F35 仅由控制者在主体结束后请求普通跳跃的空中段。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        map: Option<&CNRDMap>,
        objects: &[PassiveObjectCollision],
    ) -> Result<()> {
        if r.pending_request()
            .is_some_and(|q| q.state.job::<GunnerState>() == Some(GunnerState::AirRaid))
        {
            self.prepare(r, modifier, map, objects);
        }
        if r.action.state.job::<GunnerState>() != Some(GunnerState::AirRaid)
            || r.movement.pause_kind == PauseKind::Full
        {
            return Ok(());
        }
        let clock = r
            .resources
            .motions
            .current()
            .context("missing AirRaid body")?
            .1;
        let finished = clock.finished;
        if self
            .resets
            .check(clock.frame_start_ms.wrapping_add(clock.frame_elapsed_ms()))
        {
            r.resources.motions.hit_history.reset_for_attack();
        }
        if finished && r.controlling {
            let power = r
                .skills
                .skills
                .get(&ID)
                .context("missing AirRaid landing skill")?
                .static_data(4, Some(modifier));
            r.queue.request(
                CharacterState::Jump,
                JumpPhase::Airborne.arguments(JumpMode::Normal, power),
                0,
                true,
                false,
            );
        }
        Ok(())
    }

    /// 退出旧地图时，未消费的落点、分段时钟与成功命中窗口均不能转交到下一房间。
    pub(in crate::jobs) fn leave_room(&mut self, r: &mut CharacterRuntime) -> bool {
        self.prepared_x = None;
        self.resets.reset();
        if matches!(
            r.action.state.job::<GunnerState>(),
            Some(GunnerState::Windmill | GunnerState::AirRaid)
        ) {
            r.queue.clear();
            return true;
        }
        false
    }

    /// 7081EB…70827C 以 +3A80（计时器次数）选列。仅替换状态 4 的请求参数，不修改攻击模板。
    pub(in crate::jobs) fn fall_arguments(
        &self,
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        direction: MovementDirection,
        previous: Option<crate::character::state::DamagePhase>,
    ) -> Option<Vec<i32>> {
        if r.action.state.job::<GunnerState>() != Some(GunnerState::AirRaid) {
            return None;
        }
        let skill = r.skills.skills.get(&ID)?;
        let later = i32::from(self.resets.count() != 0);
        Some(vec![
            direction as i32,
            previous.map_or(0, |phase| phase.native_code().into()),
            0,
            skill.static_data(5 + later, Some(modifier)),
            skill.level_data(3 + later, skill.level, Some(modifier)),
        ])
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod at_ranger_shared;
