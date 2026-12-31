//! CNMage 的扫把飞行、粉末动作、暗影斗篷、变异苍蝇拍与旋转扫把。
use crate::jobs::constants::mage as skill_id;
use crate::global::animation::{ProcAnimation, Rewind};
use crate::global::attack::SetCustomDamageType;
use crate::global::object::{GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill, GetSkillLevel};
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{
            ActionEntryEnvironment, ActionEntryRequest, ActionMotion, CommonActionState,
        },
        actions::{CommonActionControl, CommonCommandMatches},
        active_status::{ActiveStatus, ActiveStatusSource},
        motion_player::AttackSelection,
        movement::{MovementAxisParameters, MovementDirection},
        movement_control::MovementAxisControl,
        player_skill_environment::PlayerSkillEnvironment,
        repeat_input::RepeatInput,
        runtime::CharacterRuntime,
        runtime_resources::ActionOutput,
        skill_availability::{BasicCommand, SkillAvailabilityAccess, SkillAvailabilityState},
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        state::{CharacterState, GravityMode, JumpMode, JumpPhase, PauseKind},
        weapon::{MageWeapon, WeaponSubType},
    },
    interval_timer::IntervalTimer,
    jobs::{
        basic,
        mage::{
            MageState, powder,
            spells::{Spells, Template},
        },
        player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    },
    particle::Emitter,
    particle_scene::{GraphicSource, ParticleScene},
    passive_object::{EffectClip, ObjectDefinition, ObjectWorld},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{SkillEffectPacket, StationaryObjectPacket, passive_network},
};
use dnf_pvf::Archive;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
/// 738A70 掌握扫把和 749788 暗影斗篷分用模式字节与目标双标识。
pub(in crate::jobs) use crate::jobs::constants::mage::{BROOM_SKILL, BLACK_MANTLE};
mod air;
mod dark;
pub(in crate::jobs::mage) const BROOM_SPIN_CRASH: u16 = 23040;

mod spin;
#[cfg(test)]
#[path = "broom_test.rs"]
mod tests;
mod transform;

/// 742238 费用成功且请求仍待发时才抽样，接收 05 时只读取随包的档位。
pub(crate) fn prepare(r: &mut CharacterRuntime, m: &mut SkillModifierChain) -> Result<()> {
    if IsMyControlObject(r)
        && r.queue.unsent().is_some_and(|q| {
            q.state.job::<MageState>() == Some(MageState::TransformFlapper)
                && q.arguments.is_empty()
        })
    {
        let grade = super::experiment(r, skill_id::TRANSFORM_FLAPPER, m)?;
        r.queue.pending.as_mut().unwrap().arguments.push(grade);
    }
    Ok(())
}

/// 72D55D、72D5EB 的空中窗口。普通攻击的 94 和 96 由职业取消表统一开启。
pub(in crate::jobs::mage) fn availability(
    s: &SkillAvailabilityState,
    access: &mut impl SkillAvailabilityAccess,
) -> Result<()> {
    if s.state == CharacterState::Jump
        && s.jump_phase == JumpPhase::Airborne
        && s.jump_mode == JumpMode::Normal
    {
        access.set_optional_skill_enabled(skill_id::TRANSFORM_FLAPPER, true)?;
    } else if s.state == CharacterState::JumpAttack {
        let allowed = access.skill_level(skill_id::CANCEL_TRANSFORM_FLAPPER)? > 0;
        access.set_optional_skill_enabled(skill_id::TRANSFORM_FLAPPER, allowed)?;
    } else if s.state.job::<MageState>() == Some(MageState::BroomSpin) {
        access.set_optional_skill_enabled(skill_id::BROOM_SPIN, true)?;
        access.set_basic_enabled(BasicCommand::Attack, true)?;
    }
    Ok(())
}

/// 74DABC 的扫把子类和实际技能等级门。
fn broom(r: &CharacterRuntime, weapon: WeaponSubType) -> bool {
    weapon == WeaponSubType::Mage(MageWeapon::Broom)
        && learned(r, BROOM_SKILL)
        && !crate::jobs::mage::battle_mage::teana::active(r)
}

/// +670 不因技能表里存在零级的行而装配动作。
fn learned(r: &CharacterRuntime, id: i32) -> bool {
    GetSkillLevel(&r.skills, id) > 0
}

/// 562690 取当前技能或亲和的指定列，未学习的亲和不读取一级数据。
fn level(r: &CharacterRuntime, m: &mut SkillModifierChain, id: i32, column: i32) -> i32 {
    GetSkill(&r.skills, id)
        .filter(|s| s.level > 0)
        .map_or(0, |s| GetLevelData(s, column, s.level, Some(m)))
}

/// 原静态列经当前决斗场、装备和附加修正链读取。
fn value(r: &CharacterRuntime, m: &mut SkillModifierChain, id: i32, column: i32) -> i32 {
    GetIntData(&r.skills.skills[&id], column, Some(m))
}

/// 4C9040 原轴的直向和斜向参数，方向、碰撞和控制席仍交给公共物理层。
fn axis(r: &mut CharacterRuntime, index: usize, speed: [i32; 2], input: bool) -> Result<()> {
    r.movement.SetStaticMoveInfo(
        index,
        MovementAxisControl {
            parameters: MovementAxisParameters {
                straight_speed: speed[0],
                diagonal_speed: speed[1],
                acceleration: 0,
            },
            accept_direction_input: input,
            stop_at_zero_velocity: false,
        },
        &mut r.physics,
    )
}

/// 738A70 和 749CEB 取相同的角度与速度。只有最后写入的轴按各自调用点截断。
fn velocity(speed: i32, angle: i32) -> (i32, f32) {
    let (sin, cos) = crate::global::math::ToRadian(angle as f64).sin_cos();
    (
        ((cos as f32) * speed as f32) as i32,
        (sin as f32) * speed as f32,
    )
}

#[derive(Default)]
pub(in crate::jobs) struct Broom {
    attacks: BTreeMap<usize, u32>,
    layers: BTreeMap<&'static str, usize>,
    clips: BTreeMap<&'static str, EffectClip>,
    particles: BTreeMap<&'static str, Arc<GraphicSource>>,
    emitters: BTreeMap<&'static str, Emitter>,
    combo_term: i32,
    equipped: bool,
    air: air::Flight,
    spin: Option<spin::Spin>,
    crash: Option<Template>,
    expected_crash: Option<(i32, bool)>,
    dark: Option<dark::Action>,
    transformations: transform::Transformations,
    notifications: Vec<PeerMessage>,
}

impl Broom {
    /// 72D57E、72D5A0、72D60A 的 +644 在角色动作和换装后读取当前子类型，不从技能等级推断武器。
    pub(in crate::jobs) fn refresh(
        &mut self,
        r: &mut CharacterRuntime,
        weapon: WeaponSubType,
    ) -> Result<()> {
        self.equipped = weapon == WeaponSubType::Mage(MageWeapon::Broom);
        if !IsMyControlObject(r) || crate::jobs::mage::battle_mage::teana::active(r) {
            return Ok(());
        }
        let air = GetState(&r.action) == CharacterState::Jump
            && r.action.jump_phase == JumpPhase::Airborne
            && r.action.jump_mode == JumpMode::Normal;
        if !air && GetState(&r.action) != CharacterState::JumpAttack {
            return Ok(());
        }
        let flying = broom(r, weapon);
        let mut access = crate::character::skill_availability::SkillAvailabilityContext {
            skills: &mut r.skills,
            entries: &r.skill_input.entries,
            checker: &mut r.checker,
            bindings: &mut r.bindings,
            modifier: None,
        };
        if air {
            access.set_basic_enabled(BasicCommand::DashRight, flying)?;
            access.set_basic_enabled(BasicCommand::DashLeft, flying)?;
            access.set_optional_skill_enabled(skill_id::BROOM_SPIN, self.equipped)?;
        } else {
            access.set_basic_enabled(
                BasicCommand::Attack,
                flying && r.action.jump_attack_count < r.action.jump_attack_limit,
            )?;
        }
        Ok(())
    }

    /// 额外动作与攻击均沿 CHR 槽装载，已装备的图层由同一动作选择器查找。
    pub(in crate::jobs) fn load(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        for (id, motions, attacks) in [
            (BROOM_SKILL, &[21, 30, 31, 32][..], &[23][..]),
            (skill_id::CHILLING_POWDER, &[22, 23, 24, 25, 26, 27, 28][..], &[][..]),
            (skill_id::DEATH_POWDER, &[22, 23, 24, 25, 26, 27, 28][..], &[][..]),
            (BLACK_MANTLE, &[33][..], &[24, 25][..]),
            (skill_id::TRANSFORM_FLAPPER, &[38, 39][..], &[27][..]),
            (skill_id::BROOM_SPIN, &[34, 35, 36, 37][..], &[26][..]),
        ] {
            if !learned(r, id) {
                continue;
            }
            for &motion in motions {
                r.resources
                    .motions
                    .load_extra(a, motion, r.resources.now_ms)?;
            }
            for &n in attacks {
                if !self.attacks.contains_key(&n) {
                    self.attacks.insert(
                        n,
                        r.resources
                            .load_attack(a, AttackSelection::Extra(n))?
                            .context("missing CNMage attack")?,
                    );
                }
            }
        }
        self.load_air(a, r, fx)?;
        self.load_spin(a, r, fx)?;
        self.load_dark(a, r, fx)
    }

    /// 原 +104 的角色附层使用独立实例，以持有者动作边界重播。
    fn layer(
        &mut self,
        a: &Archive,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        path: &'static str,
    ) -> Result<()> {
        if self.layers.contains_key(path) {
            return Ok(());
        }
        let effect = EffectAnimation::cached(a, path, 1, r.resources.now_ms)?;
        self.layers.insert(path, fx.animations.len());
        fx.animations.push(effect);
        Ok(())
    }

    /// 原 +104 后按需调用 4BA080 覆盖当前实例缓存，不修改共享 ANI。
    fn attach(
        &self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        path: &'static str,
        layer: i32,
        offset: [i32; 2],
        flip: Option<i16>,
        follow_speed: bool,
    ) -> Result<()> {
        let e = &mut fx.animations[self.layers[path]];
        e.layer = layer;
        e.offset = offset;
        Rewind(&mut e.animation, r.resources.now_ms)?;
        if follow_speed {
            e.animation.set_speed(r.resources.animation_percent)?;
        }
        ProcAnimation(&mut e.animation, r.resources.now_ms)?;
        if let Some(flip) = flip {
            e.animation.set_flip_type(flip);
        }
        e.attached = true;
        Ok(())
    }

    /// +108 及时摘除附层，不清理已经交给场景的独立对象。
    fn detach(&self, fx: &mut PlayerEffects) {
        for &n in self.layers.values() {
            fx.animations[n].attached = false;
        }
    }

    /// 742130 只在旋转攻击期间允许技能键连按。前摇、停转与落地不能绕过首发条件。
    pub(in crate::jobs::mage) fn accepts_press(&self, id: i32) -> bool {
        id == skill_id::BROOM_SPIN && self.spin.as_ref().is_some_and(spin::Spin::attacking)
    }

    /// 73F2B1、742130、7421F0 经统一技能输入、费用和仲裁入口，只在阶段一接受连按。
    pub(in crate::jobs) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        q: &mut StateRequestQueue,
        keys: CommonCommandMatches,
        elapsed: i32,
    ) -> Result<bool> {
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        if let Some(spin) = &mut self.spin {
            if spin.attacking() && (keys.attack || input.match_skill(skill_id::BROOM_SPIN)?.is_some()) {
                spin.press(elapsed);
            }
            return Ok(true);
        }
        if c.state == CharacterState::Jump
            && c.jump_phase == JumpPhase::Airborne
            && self.equipped
            && basic::request_skill(
                input,
                q,
                skill_id::BROOM_SPIN,
                CharacterState::for_job(MageState::BroomSpin),
                &[if self.air.dashing() { spin::SPINNING } else { spin::WINDUP }],
            )?
        {
            return Ok(true);
        }
        let ground = basic::ground_skill_allowed(c);
        if ground
            && basic::request_skill(
                input,
                q,
                BLACK_MANTLE,
                CharacterState::for_job(MageState::BlackMantle),
                &[],
            )?
        {
            return Ok(true);
        }
        if ground || matches!(c.state, CharacterState::Jump | CharacterState::JumpAttack) {
            return basic::request_skill(
                input,
                q,
                skill_id::TRANSFORM_FLAPPER,
                CharacterState::for_job(MageState::TransformFlapper),
                &[],
            );
        }
        Ok(false)
    }

    /// 743FA9 必须早于新动作的施法、增益和受击分派，避免提前返回时残留拘束和保护。
    pub(in crate::jobs) fn before_entry(
        &mut self,
        r: &mut CharacterRuntime,
        entry: &crate::character::StateRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let next = entry.state.job::<MageState>();
        if self.spin.is_some() && next != Some(MageState::BroomSpin) {
            self.detach(fx);
            self.spin = None;
        }
        if self.dark.is_some() {
            self.end_dark(r, fx, w, entry.state, m)?;
        }
        Ok(())
    }

    /// 743170 先切换职业专属动作，通用攻击和跳跃继续交给公共入口。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        weapon: WeaponSubType,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<bool> {
        match entry.state.job::<MageState>() {
            Some(MageState::BroomSpin) => self.enter_spin(r, entry, weapon, m, fx, w)?,
            Some(MageState::BlackMantle | MageState::TransformFlapper) => {
                self.enter_dark(r, entry, m, fx)?
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 73AAE0 的更新段和输入段共用真实状态时钟与动作帧，不重复执行帧事件。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        weapon: WeaponSubType,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        self.equipped = weapon == WeaponSubType::Mage(MageWeapon::Broom);
        if self.spin.is_some() {
            self.advance_spin(r, fx, m)?;
        }
        if self.dark.is_some() {
            self.advance_dark(r, w, fx, m)?;
        }
        Ok(())
    }

    /// 1A 使用原本的附加字节宽度，控制席只发布自己已应用的通知。
    fn notify<const N: usize>(&mut self, r: &CharacterRuntime, skill: u8, data: [u8; N]) {
        if let Some(identity) = r.network_identity {
            self.notifications.push(
                SkillEffectPacket {
                    identity,
                    skill,
                    data,
                }
                .message(),
            );
        }
    }

    /// 73A0C0、73A11B、73A1B2 复核技能、施放者和状态，拒绝不合法的长度和重复的目标。
    pub(in crate::jobs) fn receive<const N: usize>(
        &mut self,
        r: &mut CharacterRuntime,
        weapon: WeaponSubType,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        p: SkillEffectPacket<N>,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || r.hp.dead
            || r.network_identity != Some(p.identity)
            || !learned(r, p.skill.into())
        {
            return Ok(false);
        }
        match (i32::from(p.skill), p.data.as_slice()) {
            (BROOM_SKILL, [0 | 2]) | (BROOM_SKILL, [1, 0 | 1])
                if matches!(
                    GetState(&r.action),
                    CharacterState::Jump | CharacterState::JumpAttack
                ) && broom(r, weapon) =>
            {
                self.mode(r, m, fx, w, p.data[0], p.data.get(1) == Some(&1))?;
                Ok(true)
            }
            (skill_id::BROOM_SPIN, [lo, hi]) => self.interval(r, m, i32::from(u16::from_le_bytes([*lo, *hi]))),
            (BLACK_MANTLE, [a, b, c, d]) => Ok(self.catch(
                r,
                w,
                [u16::from_le_bytes([*a, *b]), u16::from_le_bytes([*c, *d])],
            )),
            _ => Ok(false),
        }
    }

    /// 换房清除本次动作、交付标记和旧发射时钟，粉末有效期仍归公共增益所有。
    pub(in crate::jobs) fn leave_room(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if self.collecting()
            || GetState(&r.action).job::<MageState>() == Some(MageState::BlackMantle)
        {
            SetCustomDamageType(&mut r.resources.motions, None, r.resources.now_ms)?;
            r.damage_box_enabled = true;
            r.common_skills.delayed_hits = Default::default();
        }
        if self.air.upward() {
            r.resources.stop_sound_group(26);
        }
        self.detach(fx);
        self.air = Default::default();
        self.spin = None;
        self.dark = None;
        self.transformations = Default::default();
        self.expected_crash = None;
        self.notifications.clear();
        self.emitters.clear();
        Ok(())
    }
}

impl PlayerCharacter {
    /// 由共用角色发布器取走已写好的不同长度的 1A，不吞掉 66 的 WORD。
    pub(crate) fn take_broom_effects(&mut self) -> Vec<PeerMessage> {
        self.profession.mage_mut()
            .map_or_else(Vec::new, |m| std::mem::take(&mut m.broom.notifications))
    }
}
