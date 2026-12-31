//! 6EC9B0 的下段踢、鹰踏、疾风追击、金刚碎。动作、命中与 05/15 通知使用同一活动角色。
use crate::global::attack::{GetAttackInfoHitDelayRateDamager, SetAttackInfoHitDelayRateDamager};
use crate::global::animation::SetfRotateAngle;
use crate::global::attack::{SetCurrentAttackBonusRate, SetCurrentAttackeDamageAct};
use crate::global::input::IsEnterCommand;
use crate::global::object::{GetDirection, GetState, GetYPos, IsMyControlObject};
use crate::global::skill::{
    GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel,
};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{CNFighter, FighterState as State};
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        motion_player::AttackSelection,
        movement::{MovementAxisParameters, MovementDirection as Direction},
        movement_control::MovementAxisControl,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_availability::SkillAvailabilityContext,
        skill_control::PlayerSkillInput,
        state::{CharacterState, GravityMode, JumpMode, JumpPhase},
    },
    jobs::{
        CharacterJob, basic,
        player::{EffectAnimation, PlayerEffects},
    },
    passive_object::{EffectClip, ObjectWorld},
    physics::AxisMotionState,
    skill::{CoolTimeRequest, SkillModifierChain},
    world::{CNRDMap, PassiveObjectCollision},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;
mod earth_break;
use earth_break::EarthBreak;
#[cfg(test)]
mod tests;

const LOW: i32 = 6;
const CRASH: i32 = 4;
const STOMP: i32 = 17;
const DASH: i32 = 84;
const FOLLOW: i32 = 85;
const EARTH: i32 = 86;
const STOMP_LAYERS: [&str; 2] = [
    "character/fighter/effect/animation/stomp/kick.ani",
    "character/fighter/effect/animation/stomp/lastkick.ani",
];
const DASH_LAYERS: [&str; 4] = [
    "character/fighter/effect/animation/dashafterdash/dashafterdash1lb.ani",
    "character/fighter/effect/animation/dashafterdash/dashafterdash2lb.ani",
    "character/fighter/effect/animation/dashafterdash/dashafterdash3lb.ani",
    "character/fighter/effect/animation/dashafterdash/dashafterdash4lb.ani",
];

pub(in crate::jobs) struct Strikes {
    low_attack: u32,
    crash_attack: u32,
    crash_layer: usize,
    crash_active: bool,
    bones: [EffectClip; 2],
    stomp_attack: u32,
    dash_attacks: [u32; 4],
    stomp_layers: usize,
    dash_layers: usize,
    stomp_hit: EffectClip,
    stomp_last: EffectClip,
    dash_hits: [EffectClip; 3],
    stomp_count: i32,
    stomp_limit: i32,
    dash_index: usize,
    contacted: bool,
    earth: EarthBreak,
}

/// 6EFF74、6F3D79、6F4000 的 +104 缓存。离开动作只撤销挂接，独立命中特效另在世界登记。
pub(super) fn layers(
    pvf: &Archive,
    effects: &mut Vec<EffectAnimation>,
    paths: &[&'static str],
    now: i32,
    first: usize,
) -> Result<usize> {
    let start = effects.len() - first;
    for &path in paths {
        effects.push(EffectAnimation {
            variation: None,
            ground: false,
            alpha: None,
            layer: 1,
            path: path.into(),
            animation: EffectClip::load(pvf, path)?.start(now)?,
            attached: false,
            offset: [0; 2],
            scale: 1.,
        });
    }
    Ok(start)
}

impl Strikes {
    /// CHR 动作下标和攻击下标分别取自各状态的 +3B0 和 537A00 实参。
    pub(super) fn load(
        pvf: &Archive,
        r: &mut CharacterRuntime,
        effects: &mut Vec<EffectAnimation>,
        first: usize,
    ) -> Result<Self> {
        let now = r.resources.now_ms;
        for index in [1, 3, 11, 62, 63, 64, 65, 66] {
            r.resources.motions.load_extra(pvf, index, now)?;
        }
        let mut attack = |i| {
            r.resources
                .load_attack(pvf, AttackSelection::Extra(i))?
                .context("missing fighter ATK")
        };
        Ok(Self {
            low_attack: attack(2)?,
            crash_attack: attack(0)?,
            crash_layer: layers(
                pvf,
                effects,
                &["character/fighter/effect/animation/crashlowkick/kick.ani"],
                now,
                first,
            )?,
            crash_active: false,
            bones: [
                EffectClip::load(
                    pvf,
                    "character/fighter/effect/animation/crashlowkick/bonenormal.ani",
                )?,
                EffectClip::load(
                    pvf,
                    "character/fighter/effect/animation/crashlowkick/bonedodge.ani",
                )?,
            ],
            stomp_attack: attack(6)?,
            dash_attacks: [attack(30)?, attack(31)?, attack(32)?, attack(33)?],
            stomp_layers: layers(pvf, effects, &STOMP_LAYERS, now, first)?,
            dash_layers: layers(pvf, effects, &DASH_LAYERS, now, first)?,
            stomp_hit: EffectClip::load(pvf, "character/fighter/effect/animation/stomp/hit.ani")?,
            stomp_last: EffectClip::load(
                pvf,
                "character/fighter/effect/animation/stomp/lasthit.ani",
            )?,
            dash_hits: [
                EffectClip::load(
                    pvf,
                    "character/fighter/effect/animation/dashafterdash/dashafterdash2ls.ani",
                )?,
                EffectClip::load(
                    pvf,
                    "character/fighter/effect/animation/dashafterdash/dashafterdash3ls.ani",
                )?,
                EffectClip::load(
                    pvf,
                    "character/fighter/effect/animation/dashafterdash/dashafterdash4ls.ani",
                )?,
            ],
            stomp_count: 0,
            stomp_limit: 0,
            dash_index: 0,
            contacted: false,
            earth: EarthBreak::load(pvf, effects, now, first)?,
        })
    }

    /// 只处理格斗家自己的四个状态，不借用普通跳攻或冲刺攻击的结束分支。
    pub(super) fn handles(state: CharacterState) -> bool {
        matches!(
            state.job::<State>(),
            Some(State::DamageLowKick | State::Stomp | State::DashAfterDash | State::EarthBreak)
        )
    }

    /// 6F6396 在跳跃准备时锁存次数。6F6379 在冲刺攻击安装后将当前 ATK +EC 设为 1。
    pub(in crate::jobs) fn after_entry(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        if GetState(&r.action) == CharacterState::Jump
            && r.action.jump_phase == JumpPhase::Preparing
        {
            self.stomp_count = 0;
            self.stomp_limit = GetSkill(&r.skills, STOMP)
                .filter(|s| s.level > 0)
                .map_or(0, |s| GetLevelData(s, 1, s.level, Some(modifier)));
        }
        let first = GetState(&r.action) == CharacterState::DashAttack;
        if (first || GetState(&r.action).job::<State>() == Some(State::DashAfterDash))
            && GetSkillLevel(&r.skills, DASH) > 0
        {
            if first {
                SetCurrentAttackeDamageAct(&mut r.resources.motions.attack, 1);
            }
            if IsMyControlObject(r) {
                Self::set_dash_cancel(r, modifier, true)?;
            }
        }
        self.prepare(r)
    }

    /// 6DCBC1 仅允许普通空中阶段，6EB426 逐帧按主体动作开启追击。
    pub(in crate::jobs) fn prepare(&self, r: &mut CharacterRuntime) -> Result<()> {
        if IsMyControlObject(r)
            && GetState(&r.action) == CharacterState::Jump
            && let Some(skill) = r.skills.skills.get_mut(&STOMP)
        {
            skill.setCommandEnable(
                r.action.jump_phase == JumpPhase::Airborne
                    && r.action.jump_mode == JumpMode::Normal
                    && self.stomp_count < self.stomp_limit,
                &mut r.checker,
            )?;
        }
        let first = GetState(&r.action) == CharacterState::DashAttack;
        let start = if first {
            Some(2)
        } else if GetState(&r.action).job::<State>() == Some(State::DashAfterDash) {
            [2, 3, 3].get(self.dash_index).copied().filter(|_| {
                self.dash_index == 0 || GetSkillLevel(&r.skills, FOLLOW) > 0
            })
        } else {
            return Ok(());
        };
        r.set_follow_up_frame(DASH, start)
    }

    /// 6DCCBE 和 6EB645 通过 +798 复用普通强制表。跳跃指令命中后到下一次入场前均关闭。
    fn set_dash_cancel(
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        requested: bool,
    ) -> Result<()> {
        let mut state = r.availability_state();
        CNFighter.set_cancel_availability(
            &mut state,
            requested,
            &mut SkillAvailabilityContext {
                skills: &mut r.skills,
                entries: &r.skill_input.entries,
                checker: &mut r.checker,
                bindings: &mut r.bindings,
                modifier: Some(modifier),
            },
        )?;
        r.common_skills.cancel_requested = state.cancel_requested;
        r.checker.commands[r.bindings.jump].enabled = requested;
        Ok(())
    }

    /// 6E92E4、6EA8C5、6EB416、6EB675。追击每一段都重新匹配并消耗，技能 85 只扩展后两段。
    pub(super) fn process(
        &self,
        c: &CommonActionControl,
        input: &mut impl PlayerSkillInput,
        q: &mut StateRequestQueue,
        vertical: Direction,
    ) -> Result<bool> {
        if c.state == CharacterState::Jump {
            return if c.jump_phase == JumpPhase::Airborne
                && c.jump_attack_count < c.jump_attack_limit
                && self.stomp_count < self.stomp_limit
            {
                basic::request_skill(input, q, STOMP, CharacterState::for_job(State::Stomp), &[])
            } else {
                Ok(false)
            };
        }
        let combo = c.state.job::<State>() == Some(State::DashAfterDash);
        let shift = super::striker_status::shift_state(c.state);
        if shift
            && !combo
            && basic::request_skill(input, q, STOMP, CharacterState::for_job(State::Stomp), &[])?
        {
            return Ok(true);
        }
        if !combo
            && !shift
            && !matches!(
                c.state,
                CharacterState::Standing
                    | CharacterState::Running
                    | CharacterState::NormalAttack
                    | CharacterState::DashAttack
            )
        {
            return Ok(false);
        }
        // FE8028..FE8030 顺序为 6、4，两者向 21 传入匹配到的技能号。
        for id in [LOW, CRASH] {
            if basic::request_skill(
                input,
                q,
                id,
                CharacterState::for_job(State::DamageLowKick),
                &[id],
            )? {
                return Ok(true);
            }
        }
        if shift && !combo {
            return Ok(false);
        }
        if (c.state == CharacterState::DashAttack || combo)
            && basic::request_skill(
                input,
                q,
                DASH,
                CharacterState::for_job(State::DashAfterDash),
                &[if combo { self.dash_index as i32 + 1 } else { 0 }],
            )?
        {
            return Ok(true);
        }
        basic::request_skill(
            input,
            q,
            EARTH,
            CharacterState::for_job(State::EarthBreak),
            &[vertical as i32],
        )
    }

    /// 状态向量先按所属技能检查，再由公共入口同时切换主体、装备及攻击副本。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        req: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        match (req.state.job::<State>(), req.arguments.as_slice()) {
            (Some(State::DamageLowKick), &[id @ (LOW | CRASH)]) => self.low(r, req, m, fx, id),
            (Some(State::Stomp), []) => self.stomp(r, req, m, fx),
            (Some(State::DashAfterDash), &[index @ 0..=3]) => {
                self.dash(r, index as usize, req, m, fx)
            }
            (Some(State::EarthBreak), &[vertical @ 2..=4]) => self.earth.enter(r, vertical, req, m),
            _ => anyhow::bail!("invalid fighter strike arguments"),
        }
    }

    /// 6EDE72..6EE2BB。静态列只乘命中倍率，等级列零同时修正移动与动画速率。
    fn low(
        &mut self,
        r: &mut CharacterRuntime,
        req: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        id: i32,
    ) -> Result<()> {
        let s = GetSkill(&r.skills, id)
            .filter(|s| s.level > 0)
            .context("unlearned DamageLowKick")?;
        let scale = (f64::from(GetIntData(s, 0, Some(m))) * 0.001) as f32;
        let percent = GetAttackBonusRate(s, 1, Some(m));
        let fixed = (id == LOW).then(|| GetPower(s, 2, Some(m)));
        // 6EDF74..6EE0AF，碎骨的第三列开始写第一条减速，不能按下段踢当成固定攻击。
        let slow = (id == CRASH).then(|| {
            let mut column = |i| GetLevelData(s, i, s.level, Some(m));
            [column(2), column(3), column(4), column(5), column(6)]
        });
        let rate =
            (f64::from(GetLevelData(s, 0, s.level, Some(m))) * f64::from(0.01_f32) + 1.) as f32;
        let normal = GetState(&r.action) == CharacterState::NormalAttack;
        self.crash_active = id == CRASH;
        if self.crash_active {
            basic::begin_motion(r, 1, self.crash_attack)?;
        } else {
            basic::begin_motion(r, 3, self.low_attack)?;
        }
        let attack = &mut r.resources.motions.attack;
        let hit_rate = GetAttackInfoHitDelayRateDamager(attack) * scale;
        SetAttackInfoHitDelayRateDamager(attack, hit_rate);
        if let Some([chance, level, duration, move_rate, attack_rate]) = slow {
            let atk = &mut r.resources.motions.attack;
            SetCurrentAttackBonusRate(atk, percent.wrapping_sub(100));
            let status = &mut atk.active_status[0];
            status.probability = chance as f32 * 0.1;
            status.level = level;
            status.duration = duration;
            status.parameters = [move_rate, attack_rate]
                .map(|v| crate::numeric::truncate_i32(f64::from(v) * f64::from(0.1_f32)))
                .to_vec();
        } else if let Some(fixed) = fixed {
            basic::set_skill_damage(&mut r.resources.motions.attack, percent, fixed)?;
        }
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        let [speed, accel] = if normal { super::TABLE.release } else { [0, 0] };
        basic::decelerate(r, 0, speed, accel)?;
        r.movement.SetStaticSpeedInfo(
            [2; 2],
            [1000; 2],
            [rate; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::directions(r, [GetDirection(&r.resources), Direction::Stopped])?;
        basic::finish_motion(r, req)?;
        if self.crash_active {
            fx.attach_melee_range(r, 1., [0; 2], self.crash_layer..self.crash_layer + 1)?;
            r.resources.play("G_BONECRUSHER");
        } else {
            r.resources.play("G_LOWKICK");
        }
        r.resources.play("R_FT_KICK_LOW");
        Ok(())
    }

    /// 6EFD94..6F001D。第 N 次进入才换末击 ATK 数值，接触后反跳仍属于同一轮跳跃。
    fn stomp(
        &mut self,
        r: &mut CharacterRuntime,
        req: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let s = GetSkill(&r.skills, STOMP)
            .filter(|s| s.level > 0)
            .context("unlearned Stomp")?;
        // 6EA901..6EA918 的空中柔化绕过普通跳跃次数门。6EFE4E 仍递增原计数，
        // 仅相等时用末击列，不替无起跳准备的升龙拳补一次跳跃。
        ensure!(
            self.stomp_count < self.stomp_limit
                || super::striker_status::shift_state(r.action.state),
            "Stomp limit reached"
        );
        let last = self.stomp_count + 1 == self.stomp_limit;
        let percent = GetAttackBonusRate(s, if last { 2 } else { 0 }, Some(m));
        let fixed = GetPower(s, if last { 4 } else { 3 }, Some(m));
        basic::begin_motion(r, 11, self.stomp_attack)?;
        basic::set_skill_damage(&mut r.resources.motions.attack, percent, fixed)?;
        r.movement
            .SetStaticSpeedInfo([1, 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        for (axis, mut speeds) in r.action.jump_base_speeds.into_iter().enumerate() {
            if axis == 1 {
                speeds = speeds.map(|v| v / 2);
            }
            r.movement.SetStaticMoveInfo(
                axis,
                MovementAxisControl {
                    parameters: MovementAxisParameters {
                        straight_speed: speeds[0],
                        diagonal_speed: speeds[1],
                        acceleration: 0,
                    },
                    accept_direction_input: true,
                    stop_at_zero_velocity: false,
                },
                &mut r.physics,
            )?;
        }
        r.action.SetZAccel(
            GravityMode::WeightAdjusted,
            0,
            &mut r.physics,
            &mut r.resources,
        )?;
        r.action.jump_attack_count = 0;
        self.stomp_count += 1;
        self.contacted = false;
        basic::finish_motion(r, req)?;
        r.resources.play("FT_SKYSTEP");
        let i = self.stomp_layers + usize::from(last);
        fx.attach_melee_range(r, 1., [0; 2], i..i + 1)
    }

    /// 6F3A15..6F3E9A 第一、三段按出手瞬间的水平输入选静态列，零方向和反方向的速度不同。
    fn dash(
        &mut self,
        r: &mut CharacterRuntime,
        index: usize,
        req: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let s = GetSkill(&r.skills, DASH)
            .filter(|s| s.level > 0)
            .context("unlearned DashAfterDash")?;
        ensure!(
            index < 2 || r.skills.skills.get(&FOLLOW).is_some_and(|s| s.level > 0),
            "unlearned DashAfterDash extension"
        );
        ensure!(
            if index == 0 {
                r.action.state == CharacterState::DashAttack
            } else {
                r.action.state == req.state && index == self.dash_index + 1
            },
            "invalid DashAfterDash stage"
        );
        let percent = GetAttackBonusRate(s, index as i32, Some(m));
        let input = r.resources.input_directions[0];
        let movement = if IsMyControlObject(r) && matches!(index, 0 | 2) {
            let col = if input == GetDirection(&r.resources) {
                Some(index as i32)
            } else if input == Direction::Stopped {
                Some(4)
            } else {
                None
            };
            Some(col.map_or([0, 0], |n| {
                [GetIntData(s, n, Some(m)), GetIntData(s, n + 1, Some(m))]
            }))
        } else {
            None
        };
        basic::begin_motion(r, 62 + index, self.dash_attacks[index])?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .SetStaticSpeedInfo([2; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        if let Some([speed, accel]) = movement {
            basic::decelerate(r, 0, speed, accel)?;
        }
        SetCurrentAttackBonusRate(&mut r.resources.motions.attack, percent.wrapping_sub(100));
        if index < 3 {
            r.resources.play("R_FT_ATK");
            r.resources.motions.attack.hit_wav = r.resources.weapon_sound(3);
        } else {
            r.resources.play("FT_HOSHIN");
        }
        self.dash_index = index;
        self.contacted = false;
        basic::finish_motion(r, req)?;
        let i = self.dash_layers + index;
        fx.attach_melee_range(r, 1., [0; 2], i..i + 1)
    }

    /// 6DF6A9 第一段没有 LS，后续每段只在首个非 STUCK 回调创建一份独立场景动画。
    pub(super) fn hit(
        &mut self,
        r: &mut CharacterRuntime,
        stuck: bool,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        if GetState(&r.action).job::<State>() == Some(State::DashAfterDash)
            && self.dash_index != 0
            && !self.contacted
            && !stuck
        {
            self.contacted = true;
            world
                .effects
                .push(self.dash_hits[self.dash_index - 1].CreateDrawOnlyObject(
                    r.resources.now_ms,
                    r.position(),
                    GetDirection(&r.resources) == Direction::Right,
                )?);
        }
        Ok(())
    }

    /// 6DF460…6DF642 每个有效接触创建一份独立主动画和一层加色图形，取两者较大的纵深。
    pub(in crate::jobs) fn crash_contact(
        &self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        bounds: crate::collision::CollisionBox,
        y: i32,
    ) -> Result<()> {
        if !self.crash_active || GetState(&r.action).job::<State>() != Some(State::DamageLowKick) {
            return Ok(());
        }
        let [x, _, z] = bounds.center();
        let now = r.resources.now_ms;
        let right = GetDirection(&r.resources) == Direction::Right;
        let mut hit = self.bones[0].CreateDrawOnlyObject(now, [x, y.max(GetYPos(r)), z], right)?;
        hit.attached.push(crate::passive_object::AttachedAnimation {
            layer: 1,
            offset: [0; 2],
            scale: 1.,
            ground: false,
            path: self.bones[1].path.to_owned(),
            clock: self.bones[1].start(now)?,
        });
        w.effects.push(hit);
        super::striker::shake(r, w, CRASH);
        Ok(())
    }

    /// 6E0323 直接读取接触框，不检查 STUCK。6E04A6 的末击附加只发一次，6E05AB 后仅控制者发反跳。
    pub(in crate::jobs) fn contact(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        bounds: crate::collision::CollisionBox,
        y: i32,
    ) -> Result<()> {
        if GetState(&r.action).job::<State>() != Some(State::Stomp) {
            return Ok(());
        }
        let [x, _, z] = bounds.center();
        let pos = [x, y, z];
        let right = GetDirection(&r.resources) == Direction::Right;
        let mut hit = self.stomp_hit.CreateDrawOnlyObject(r.resources.now_ms, pos, right)?;
        let draw = crate::random::next_time_random(
            None,
            &mut r.damage.random.borrow_mut(),
            &mut r.damage.clock,
        ) % 100;
        SetfRotateAngle(
            &mut hit.animation,
            crate::random::interpolate_range(-0.8, 0.8, draw as i32, 99) as f32,
        );
        w.effects.push(hit);
        if !self.contacted && self.stomp_count == self.stomp_limit {
            self.contacted = true;
            w.effects.push(
                self.stomp_last
                    .CreateDrawOnlyObject(r.resources.now_ms, pos, right)?,
            );
        }
        if IsMyControlObject(r) {
            let power = r.resources.attributes.jump_power.wrapping_mul(8) / 10;
            AddSetStatePacketActiveObject(
                &mut r.queue,
                CharacterState::Jump,
                JumpPhase::Airborne.arguments(JumpMode::Normal, power),
                1,
                true,
            );
        }
        Ok(())
    }

    /// 6EA96E 的落地优先于结束，鹰踏落空只回普通空中阶段，不能追加反跳力。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
        map: Option<&CNRDMap>,
        objects: &[PassiveObjectCollision],
    ) -> Result<()> {
        if IsMyControlObject(r)
            && (GetState(&r.action) == CharacterState::DashAttack
                || GetState(&r.action).job::<State>() == Some(State::DashAfterDash))
            && IsEnterCommand(&r.checker.commands[r.bindings.jump])
        {
            Self::set_dash_cancel(r, m, false)?;
        }
        let Some(state) = GetState(&r.action).job::<State>() else {
            return Ok(());
        };
        if state == State::EarthBreak {
            return self.earth.advance(r, m, fx, world, map, objects);
        }
        if !IsMyControlObject(r) {
            return Ok(());
        }
        let done = r
            .resources
            .motions
            .motion_snapshot()
            .is_some_and(|motion| motion.finished);
        match state {
            State::Stomp if r.vertical_motion == AxisMotionState::Blocked || done => {
                let phase = if r.vertical_motion == AxisMotionState::Blocked {
                    JumpPhase::Landing
                } else {
                    JumpPhase::Airborne
                };
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Jump,
                    phase.arguments(JumpMode::Normal, 0),
                    0,
                    true,
                );
            }
            State::DamageLowKick | State::DashAfterDash if done => {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    true,
                );
            }
            _ => {}
        }
        Ok(())
    }

    /// 6EDA89 离开整套追击、6EDBBE 离开跳跃和鹰踏才开始冷却。重入和反跳均不提前计时。
    pub(super) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        next: CharacterState,
        env: &mut PlayerSkillEnvironment,
    ) -> Result<()> {
        let aerial =
            |s: CharacterState| s == CharacterState::Jump || s.job::<State>() == Some(State::Stomp);
        let skill = if aerial(GetState(&r.action)) && !aerial(next) && self.stomp_count > 0 {
            self.stomp_count = 0;
            self.stomp_limit = 0;
            STOMP
        } else if GetState(&r.action).job::<State>() == Some(State::DashAfterDash)
            && next != GetState(&r.action)
        {
            DASH
        } else {
            return Ok(());
        };
        if let Some(s) = GetSkill(&r.skills, skill).filter(|s| s.level > 0) {
            r.skills.start_cool_time(
                skill,
                CoolTimeRequest {
                    level: s.level,
                    multiplier: 1.,
                    duration_override_ms: None,
                    now_ms: r.resources.now_ms,
                },
                Some(&mut env.owner()),
            )?;
        }
        Ok(())
    }
}
