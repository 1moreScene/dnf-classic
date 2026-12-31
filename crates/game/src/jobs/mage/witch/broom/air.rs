//! 738A70 掌握扫把的普通、飘浮、平飞、斜飞四种模式。三份 PTL 各自保留发射时钟。
use crate::jobs::constants::mage as skill_id;
use crate::character::movement_control::RateSource;
use crate::global::animation::GetCurrentFrameIndex;
use crate::global::attack::SetCurrentAttacknUpForce;
use crate::global::motion::{GetVelocity, SetVelocity, SetZVelocity, SetZVelocityByHeight};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::state::{
    AddSetStatePacketActiveObject, GetJumpDownStartFrame, GetJumpLandStartFrame,
    GetJumpUpStartFrame,
};
use super::*;

const SIDE: &str = "character/mage/effect/animation/equipbroom/airdashside1.ani";
const UP: &str = "character/mage/effect/animation/equipbroom/airdashup1.ani";
const ATTACK: [&str; 2] = [
    "character/mage/effect/animation/equipbroom/attack1.ani",
    "character/mage/effect/animation/equipbroom/attack2.ani",
];
const SIDE2: &str = "character/mage/effect/animation/equipbroom/airdashside2.ani";
const SIDE3: &str = "character/mage/effect/animation/equipbroom/airdashside3.ani";
const UP2: &str = "character/mage/effect/animation/equipbroom/airdashup2.ani";
pub(super) const DOUBLE: &str = "character/mage/effect/animation/equipbroom/attack2jump.ani";
const TRAIL: &str = "character/mage/effect/particle/equipbroomside.ptl";
const RISE: &str = "character/mage/effect/particle/equipbroomup.ptl";
const BURST: &str = "character/mage/effect/particle/equipbroomjumpattack.ptl";

#[derive(Default)]
pub(super) struct Flight {
    mode: u8,
    dash_used: bool,
    flew: bool,
    min: i32,
    max: i32,
    float_count: i32,
    float_end: Option<i32>,
    need_release: bool,
    previous: Option<(usize, i32)>,
    burst: Option<[i32; 3]>,
}
impl Flight {
    /// 模式二与三起转时跳过准备，直接按技能 S10 的角度起转。
    pub(super) fn dashing(&self) -> bool {
        matches!(self.mode, 2 | 3)
    }
    /// 仅斜飞持有 26 组。
    pub(super) fn upward(&self) -> bool {
        self.mode == 3
    }
}

impl Broom {
    /// 740614 从 mage.sd 读取二次跳跃攻击的连段时限。
    pub(super) fn load_air(
        &mut self,
        a: &Archive,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if !learned(r, BROOM_SKILL) || self.layers.contains_key(SIDE) {
            return Ok(());
        }
        self.combo_term =
            dnf_pvf::sd::Document::parse(&a.read("data/skill/mage.sd")?)?.int("eb combo term")?;
        for p in [SIDE, UP, ATTACK[0], ATTACK[1]] {
            self.layer(a, r, fx, p)?;
        }
        for p in [SIDE2, SIDE3, UP2, DOUBLE] {
            self.clips.insert(p, EffectClip::load(a, p)?);
        }
        for p in [TRAIL, RISE, BURST] {
            self.particles.insert(p, crate::global::particle::CreateParticleCreater(a, p)?);
        }
        Ok(())
    }

    /// 743F66、74DA03 恢复普通飞行的重力和移动参数，跳跃中的武器切换也经过此入口。
    pub(super) fn mode(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        mode: u8,
        begin: bool,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let facing = GetDirection(&r.resources);
        let right = facing == MovementDirection::Right;
        if self.air.upward() {
            r.resources.stop_sound_group(26);
        }
        for path in [SIDE, UP] {
            if let Some(&i) = self.layers.get(path) {
                fx.animations[i].attached = false;
            }
        }
        self.emitters.clear();
        let prev = std::mem::replace(&mut self.air.mode, mode);
        if mode < 2 {
            if mode == 0 {
                r.action.SetZAccel(
                    GravityMode::WeightAdjusted,
                    0,
                    &mut r.physics,
                    &mut r.resources,
                )?;
                if prev == 3 {
                    SetZVelocity(&mut r.physics, 0.)?;
                }
                if GetState(&r.action) == CharacterState::Jump && prev != 0 {
                    let body = r
                        .resources
                        .motions
                        .body_motion(ActionMotion::Jump, 0)
                        .context("missing jump motion")?;
                    r.resources.motions.setCurrentAnimation(Some(body))?;
                    let f = r.resources.jump_frames;
                    let frame = if GetVelocity(&r.physics, 2) > 0. {
                        GetJumpUpStartFrame(f).max(GetJumpDownStartFrame(f) - 1)
                    } else {
                        GetJumpDownStartFrame(f).max(GetJumpLandStartFrame(f) - 1)
                    };
                    r.resources.motions.set_paused(false, now)?;
                    r.resources.motions.seek_frame(frame, now)?;
                }
            } else {
                if GetState(&r.action) == CharacterState::Jump {
                    basic::select_extra_motion(r, 32)?;
                }
                if GetState(&r.action) != CharacterState::JumpAttack || r.action.getAttackIndex() != 1 {
                    r.action.SetZAccel(
                        GravityMode::Explicit,
                        0,
                        &mut r.physics,
                        &mut r.resources,
                    )?;
                    let velocity = value(r, m, BROOM_SKILL, 1) as f32;
                    SetZVelocity(&mut r.physics, velocity)?;
                }
                if begin {
                    self.air.float_count += 1;
                    self.air.float_end = Some(now.wrapping_add(value(r, m, BROOM_SKILL, 2)));
                }
                self.air.need_release = true;
            }
            if self.air.flew {
                axis(r, 0, [0; 2], false)?;
                basic::directions(r, [facing, MovementDirection::Stopped])?;
            } else {
                axis(r, 0, r.action.jump_base_speeds[0], true)?;
                basic::directions(r, [MovementDirection::Stopped; 2])?;
            }
            axis(r, 1, r.action.jump_base_speeds[1].map(|s| s / 2), true)?;
            return Ok(());
        }
        ensure!(mode == 2 || mode == 3, "unknown EquipBroom mode");
        self.air.flew = true;
        r.resources.play("WZ_BROOM_CONTROL_JUMP");
        let side = mode == 2;
        self.air.dash_used |= side;
        basic::select_extra_motion(r, if side { 30 } else { 31 })?;
        self.air.min = now.wrapping_add(value(r, m, BROOM_SKILL, if side { 6 } else { 11 }));
        self.air.max = now.wrapping_add(value(r, m, BROOM_SKILL, if side { 7 } else { 12 }));
        let (x, z) = if side {
            (value(r, m, BROOM_SKILL, 4), 0.)
        } else {
            velocity(value(r, m, BROOM_SKILL, 8), value(r, m, BROOM_SKILL, 10))
        };
        let y = value(r, m, BROOM_SKILL, if side { 5 } else { 9 });
        axis(r, 0, [x; 2], false)?;
        axis(r, 1, [y; 2], true)?;
        r.action
            .SetZAccel(GravityMode::Explicit, 0, &mut r.physics, &mut r.resources)?;
        SetZVelocity(&mut r.physics, z)?;
        basic::directions(r, [facing, MovementDirection::Stopped])?;
        self.attach(r, fx, if side { SIDE } else { UP }, 1, [0, 0], None, true)?;
        let mut p = r.position();
        if side {
            p[2] += 42;
            for path in [SIDE2, SIDE3] {
                w.effects.push(self.clips[path].CreateDrawOnlyObject(now, p, right)?);
            }
            r.resources.play("BROOM_CONTROL_DASH");
        } else {
            w.effects.push(self.clips[UP2].CreateDrawOnlyObject(now, p, right)?);
            r.resources
                .outputs
                .push(ActionOutput::StatusLoop("BROOM_CONTROL_JUMP".into(), 26));
        }
        Ok(())
    }

    /// 73EE48、73EF52、73F088 按住跳跃、松开再按和双击方向均用原逻辑键。
    pub(in crate::jobs) fn flight_input(
        &mut self,
        r: &mut CharacterRuntime,
        weapon: WeaponSubType,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        held: &BTreeSet<i32>,
        commands: CommonCommandMatches,
    ) -> Result<()> {
        if !IsMyControlObject(r) || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        let ready = broom(r, weapon);
        if GetState(&r.action) == CharacterState::Running
            && commands.jump
            && ready
            && GetSkill(&r.skills, BROOM_SKILL).is_some_and(|s| !s.isSealFunction())
        {
            let mut args = JumpPhase::Airborne.arguments(JumpMode::Normal, 0);
            args.push(3); // 73EE48 扫把起跳从指定帧开始。
            AddSetStatePacketActiveObject(
                &mut r.queue,
                CharacterState::Jump,
                args,
                1,
                true,
            );
            return Ok(());
        }
        let jumping = GetState(&r.action) == CharacterState::Jump
            && r.action.jump_phase == JumpPhase::Airborne
            && r.action.jump_mode == JumpMode::Normal;
        if !jumping && GetState(&r.action) != CharacterState::JumpAttack {
            return Ok(());
        }
        let now = r.resources.now_ms;
        if jumping && ready && !self.air.dash_used && commands.dash.contains(&true) {
            self.mode(r, m, fx, w, 2, false)?;
            self.notify(r, BROOM_SKILL as u8, [2]);
        }
        if jumping
            && self.air.dashing()
            && now >= self.air.min
            && (!ready
                || r.resources.input_directions[0] != GetDirection(&r.resources)
                || now >= self.air.max)
        {
            self.mode(r, m, fx, w, 0, false)?;
            self.notify(r, BROOM_SKILL as u8, [0]);
        }
        if self.air.flew && !self.air.dashing() {
            let dir = r.resources.input_directions[0];
            let v = value(
                r,
                m,
                BROOM_SKILL,
                if dir == GetDirection(&r.resources) {
                    15
                } else if dir == MovementDirection::Stopped {
                    14
                } else {
                    13
                },
            );
            SetVelocity(
                &mut r.physics,
                0,
                if GetDirection(&r.resources) == MovementDirection::Right {
                    v
                } else {
                    -v
                } as f32,
            )?;
        }
        let down = held.contains(&(crate::character::input::LogicalKey::Jump as i32));
        if !down {
            self.air.need_release = false;
            self.air.float_end = None;
        }
        let within = self.air.float_end.is_some_and(|until| now <= until);
        if self.air.mode == 1 {
            if !within || !ready || !down {
                self.mode(r, m, fx, w, 0, false)?;
                self.notify(r, BROOM_SKILL as u8, [0]);
            }
        } else if ready && down && r.action.air_turn_lock == 0 {
            let begin = !within;
            if (!begin && self.air.mode == 0)
                || (begin
                    && !self.air.need_release
                    && (self.air.mode != 0 || GetVelocity(&r.physics, 2) <= 0.)
                    && self.air.float_count < value(r, m, BROOM_SKILL, 3))
            {
                self.mode(r, m, fx, w, 1, begin)?;
                self.notify(r, BROOM_SKILL as u8, [1, u8::from(begin)]);
            }
        }
        if !ready || !commands.attack || r.action.jump_attack_count >= r.action.jump_attack_limit {
            return Ok(());
        }
        let next = if jumping {
            usize::from(
                self.air.dashing()
                    || self
                        .air
                        .previous
                        .is_some_and(|(i, t)| i == 0 && now <= t.wrapping_add(self.combo_term)),
            )
        } else {
            let index = r.action.getAttackIndex() as usize;
            if index > 1
                || !r
                    .resources
                    .motions
                    .motion_snapshot()
                    .is_some_and(|s| GetCurrentFrameIndex(&s) >= [4, 3][index])
            {
                return Ok(());
            }
            1 - index
        };
        AddSetStatePacketActiveObject(
            &mut r.queue,
            CharacterState::JumpAttack,
            vec![next as i32],
            1,
            true,
        );
        Ok(())
    }

    /// 74DA84、74DCD7 公共跳跃安装后读取原第 4 项模式和攻击段，再由 7342B0 叠粉末。
    pub(in crate::jobs) fn after_entry(
        &mut self,
        r: &mut CharacterRuntime,
        weapon: WeaponSubType,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        old: CharacterState,
        args: &[i32],
    ) -> Result<()> {
        let now = r.resources.now_ms;
        if old == CharacterState::JumpAttack {
            self.air.previous = Some((self.air.previous.map_or(0, |v| v.0), now));
        }
        if matches!(old, CharacterState::JumpAttack | CharacterState::Jump) {
            for path in [SIDE, UP, ATTACK[0], ATTACK[1]] {
                if let Some(&i) = self.layers.get(path) {
                    fx.animations[i].attached = false;
                }
            }
            if self.air.upward() {
                r.resources.stop_sound_group(26);
            }
        }
        let active =
            powder::kind(r, weapon).is_some() && !crate::jobs::mage::battle_mage::teana::active(r);
        match GetState(&r.action) {
            CharacterState::NormalAttack
                if active
                    && !(r.action.getAttackIndex() == 1
                        && crate::jobs::mage::finish_attack_enabled(r)) =>
            {
                basic::select_extra_motion(r, 22 + r.action.getAttackIndex() as usize)?
            }
            CharacterState::DashAttack if active => basic::select_extra_motion(r, 25)?,
            s if s.job::<MageState>() == Some(MageState::UpperSwing) && active => {
                basic::select_extra_motion(r, 28)?
            }
            CharacterState::Jump
                if r.action.jump_phase == JumpPhase::Airborne
                    && r.action.jump_mode == JumpMode::Normal
                    && broom(r, weapon) =>
            {
                if args.get(2).is_some_and(|&p| p != 0)
                    || matches!(old, CharacterState::Standing | CharacterState::Running)
                {
                    self.air = Flight {
                        need_release: true,
                        ..Default::default()
                    };
                }
                r.action.jump_attack_limit = value(r, m, BROOM_SKILL, 0);
                let mode = if args.get(3) == Some(&3) {
                    3
                } else if self.air.mode == 1 {
                    1
                } else {
                    0
                };
                if mode != 0 || self.air.mode != 0 {
                    self.mode(r, m, fx, w, mode, false)?;
                }
            }
            CharacterState::JumpAttack => {
                let idx = if broom(r, weapon) {
                    args.first().copied().unwrap_or(0)
                } else {
                    0
                };
                ensure!((0..=1).contains(&idx), "invalid EquipBroom attack index");
                r.action.attack_index = idx;
                if active {
                    basic::select_extra_motion(r, 26 + idx as usize)?;
                }
                if !broom(r, weapon) {
                    return Ok(());
                }
                let flight = self.air.dashing();
                let current = if flight { 0 } else { self.air.mode };
                self.mode(r, m, fx, w, current, false)?;
                self.air.previous = Some((idx as usize, now));
                let wav = r.resources.weapon_sound(1);
                if idx == 0 {
                    r.movement.SetStaticSpeedInfo([RateSource::Movement as i32, RateSource::JumpAttack as i32],
                        [1000; 2],
                        [1., 1.5],
                        &mut r.physics,
                        &mut r.resources,
                    )?;
                    let power = value(r, m, BROOM_SKILL, 16);
                    SetCurrentAttacknUpForce(&mut r.resources.motions.attack, power);
                } else {
                    if !active {
                        basic::select_extra_motion(r, 21)?;
                    }
                    r.resources.install_attack_info(Some(self.attacks[&23]))?;
                    r.action.SetZAccel(
                        GravityMode::Explicit,
                        -1500,
                        &mut r.physics,
                        &mut r.resources,
                    )?;
                    let height = value(
                        r,
                        m,
                        BROOM_SKILL,
                        if flight { 17 } else { 18 },
                    );
                    SetZVelocityByHeight(&mut r.physics, height)?;
                    let mut pos = r.position();
                    pos[2] += 30;
                    let mut burst = self.clips[DOUBLE].CreateDrawOnlyObject(
                        now,
                        pos,
                        GetDirection(&r.resources) == MovementDirection::Right,
                    )?;
                    burst.animation.set_flip_type(3);
                    w.effects.push(burst);
                    self.air.burst = Some(pos);
                    r.resources.play("DOUBLE_JUMP");
                }
                r.resources.motions.attack.hit_wav = wav;
                self.attach(r, fx, ATTACK[idx as usize], 1, [0, 0], None, true)?;
                let bonus = level(r, m, skill_id::FRIENDLY_BLACK_CAT, 10);
                basic::multiply_skill_damage(&mut r.resources.motions.attack, bonus);
            }
            _ => {
                self.air = Default::default();
                self.emitters.clear();
            }
        }
        Ok(())
    }

    /// 73B147 依人物真实朝向更新喷口，74DF05 在二段起跳位置只提交一次粒子。
    pub(in crate::jobs) fn emit(
        &mut self,
        r: &CharacterRuntime,
        scene: &mut ParticleScene,
    ) -> Result<()> {
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let now = r.resources.now_ms;
        if let Some(pos) = self.air.burst.take() {
            let mut clock = scene.emitter(now);
            scene.emit_directed(&self.particles[BURST], &mut clock, pos, right, now, None)?;
        }
        if !self.air.dashing() || GetState(&r.action) != CharacterState::Jump {
            return Ok(());
        }
        let (path, x, z) = if self.air.upward() {
            (RISE, 36, 27)
        } else {
            (TRAIL, 40, 48)
        };
        let [a, b, c] = r.position();
        let p = [a + if right { -x } else { x }, b, c + z];
        let clock = self
            .emitters
            .entry(path)
            .or_insert_with(|| scene.emitter(now));
        scene.emit_directed(&self.particles[path], clock, p, right, now, None)?;
        Ok(())
    }
}
