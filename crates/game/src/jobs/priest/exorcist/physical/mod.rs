//! 76CEBB、76D5B3、76FEC3、77319C、773630。连续动作在原状态中换段，重装独立 ATK 副本。
use crate::jobs::constants::priest as skill_id;
use crate::global::animation::GetCurrentFrameIndex;
use crate::global::attack::{SetCurrentAttackBonusRate, SetCustomDamageType};
use crate::global::effects::SetShake;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::{
    character::movement::movement_directions,
    passive_object::{ObjectDefinition, Projectile},
};
use std::sync::Arc;

pub(super) const THROW_WEAPON: u16 = 24014;

pub(super) struct Objects {
    pub(super) weapon: Projectile,
    pub(super) contact: [EffectClip; 2],
    pub(super) smash: Arc<ObjectDefinition>,
    pub(super) still: crate::attack::AttackInfo,
    pub(super) disappear: Arc<EffectClip>,
}

impl Objects {
    /// 24014 使用 PTL 和两套攻击，24015 使用独立的冲击波攻击。
    pub(super) fn load(a: &Archive) -> Result<Self> {
        let weapon = Projectile::load(a, u32::from(THROW_WEAPON), "character/priest/particle/throwweapon.ptl")?;
        let still = weapon
            .definition
            .additional_attack(a, 0)?
            .context("missing stationary throw ATK")?;
        Ok(Self {
            contact: [
                EffectClip::load(a, "character/priest/effect/animation/homerun/hit1.ani")?,
                EffectClip::load(a, "character/priest/effect/animation/homerun/hit2.ani")?,
            ],
            weapon,
            still,
            smash: Arc::new(ObjectDefinition::load(a, 24015)?),
            disappear: Arc::new(EffectClip::load(
                a,
                "passiveobject/character/priest/animation/throwweapon/disappear.ani",
            )?),
        })
    }
}

/// 43F720 按整数上下限作插值。BC7400 的截断同技能等级调用者。
pub(super) fn mix(low: i32, high: i32, n: i32, total: i32) -> i32 {
    GetUniformVelocity(low as f32, high as f32, n, total)
}

/// +668 只接受左右或无方向。跨端应用阶段时不能拿接收者当前输入覆盖发送值。
fn face(r: &mut CharacterRuntime, v: i32) -> Result<()> {
    match v {
        0 => crate::global::motion::SetCurrentDirection(MovementDirection::Left, &r.movement, &mut r.resources.facing),
        1 => crate::global::motion::SetCurrentDirection(MovementDirection::Right, &r.movement, &mut r.resources.facing),
        4 => {}
        _ => anyhow::bail!("invalid horizontal direction"),
    }
    Ok(())
}

/// 7731FF 的突进允许自然减至零，76D2E2 的旋转则每帧读取两个方向轴。
fn axis(
    r: &mut CharacterRuntime,
    i: usize,
    speed: i32,
    acceleration: i32,
    input: bool,
) -> Result<()> {
    r.movement.SetStaticMoveInfo(
        i,
        MovementAxisControl {
            parameters: MovementAxisParameters {
                straight_speed: speed,
                diagonal_speed: speed,
                acceleration,
            },
            accept_direction_input: input,
            stop_at_zero_velocity: !input,
        },
        &mut r.physics,
    )
}

impl Exorcist {
    /// 768DA2、7691BF、76A78B 在非地面可发动窗口读取追加输入。攻击和快捷栏同帧只计一次。
    pub(super) fn repeat_input(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        q: &mut StateRequestQueue,
        cmd: CommonCommandMatches,
        now: i32,
    ) -> Result<bool> {
        if !matches!(
            (self.skill, self.phase),
            (skill_id::GIANT_SWING, START | GIANT_SPIN) | (skill_id::SMASH | skill_id::GALE_SMASH, START) | (skill_id::HOME_RUN, HOME_CATCH)
        ) || c.state.job::<State>().is_none()
        {
            return Ok(false);
        }
        let press = cmd.attack || input.match_skill(self.skill)?.is_some();
        if self.skill == skill_id::GALE_SMASH {
            return Ok(press && AddSetStatePacketActiveObject(q, c.state, vec![GALE_FINISH], 0, true));
        }
        if self.skill == skill_id::HOME_RUN {
            if press {
                self.grab.press();
            }
            return Ok(press);
        }
        if press {
            self.repeat.press(now);
        }
        if cmd.jump
            && input.static_skill_data(self.skill, if self.skill == skill_id::GIANT_SWING { 6 } else { 3 })? == 1
        {
            return Ok(AddSetStatePacketActiveObject(
                q,
                CharacterState::Standing,
                vec![],
                0,
                true,
            ));
        }
        Ok(press)
    }

    /// 76D1A3 的五种倍率仅作用于武器轨迹和末击附层，不能放大 CHR 的攻击框。
    fn swing_layers(
        &self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        weapon: PriestWeapon,
        looping: bool,
    ) -> Result<()> {
        // 76D39B、760D54、76D505 依次取 +340C、+3410 和 +3414。
        let i = if looping {
            1
        } else if self.phase == GIANT_SPIN {
            0
        } else {
            2
        };
        let scale = [0.86, 0.76, 0.95, 1.02, 1.][weapon.index()];
        self.layer(r, fx, LAYERS[i].0, scale)?;
        for n in (3 + 2 * i)..(5 + 2 * i) {
            self.layer(r, fx, LAYERS[n].0, 1.)?;
        }
        if i == 2 {
            self.layer(r, fx, LAYERS[9].0, scale)?;
        }
        Ok(())
    }

    /// DE3BEC 的横向偏移与武器种类对应，重复段也在本次换段时重新取武器。
    fn smash_layers(
        &self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        weapon: PriestWeapon,
        index: usize,
    ) -> Result<()> {
        let path = LAYERS[10 + index].0;
        self.layer(r, fx, path, 1.)?;
        fx.animations[self.layers[path]].offset = [[163, 151, 201, 209, 185][weapon.index()], 0];
        if index == 2 {
            self.layer(r, fx, LAYERS[13].0, 1.)?;
            fx.animations[self.layers[LAYERS[13].0]].offset = [27, 0];
        }
        Ok(())
    }

    /// 只从已经核验的职业状态和阶段选择 CHR 序号，后续阶段不再提交消耗。
    pub(super) fn enter_physical(
        &mut self,
        r: &mut CharacterRuntime,
        e: ActionEntryRequest,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        weapon: PriestWeapon,
    ) -> Result<bool> {
        let id = match e.state.job::<State>() {
            Some(State::GiantSwing) => skill_id::GIANT_SWING,
            Some(State::HomeRun) => skill_id::HOME_RUN,
            Some(State::RepeatedSmash) => skill_id::SMASH,
            Some(State::ThrowWeapon) => skill_id::THROW_WEAPON_SKILL,
            Some(State::GaleSmash) => skill_id::GALE_SMASH,
            Some(State::AtomicSmash) => skill_id::ATOMIC,
            _ => return Ok(false),
        };
        let args = e.arguments.as_slice();
        let phase = match (id, args) {
            (skill_id::ATOMIC, []) => START,
            (skill_id::GIANT_SWING
                | skill_id::HOME_RUN
                | skill_id::SMASH
                | skill_id::THROW_WEAPON_SKILL
                | skill_id::GALE_SMASH, [START]) => START,
            (skill_id::GIANT_SWING, [GIANT_SPIN]) => GIANT_SPIN,
            (skill_id::THROW_WEAPON_SKILL, [WEAPON_CHARGE]) => WEAPON_CHARGE,
            (skill_id::GALE_SMASH, [GALE_FINISH]) => GALE_FINISH,
            (skill_id::GIANT_SWING, [GIANT_FINISH, speed]) if *speed > 0 => GIANT_FINISH,
            (skill_id::SMASH, [SMASH_FINISH, 0 | 1 | 4]) => SMASH_FINISH,
            (skill_id::HOME_RUN, [HOME_CATCH, _, t]) if *t >= 0 => HOME_CATCH,
            (skill_id::HOME_RUN, [HOME_THROW, presses]) if *presses >= 0 => HOME_THROW,
            (skill_id::THROW_WEAPON_SKILL, [WEAPON_SWEEP]) => WEAPON_SWEEP,
            (skill_id::THROW_WEAPON_SKILL, [WEAPON_THROW, 0..=100]) => WEAPON_THROW,
            _ => anyhow::bail!("invalid exorcist action arguments"),
        };
        ensure!(
            learned(r, id) && r.resources.motions.isCarryWeapon(),
            "unavailable priest weapon action"
        );
        ensure!(
            phase == START || (self.skill == id && r.action.state == e.state && self.phase < phase),
            "invalid weapon transition"
        );
        self.skill = id;
        self.phase = phase;
        self.emitted = false;
        let now = r.resources.now_ms;
        self.impact = false;
        if phase == START {
            self.repeat.reset(now);
            self.hits = 0;
        }
        if id == skill_id::HOME_RUN {
            self.home_run(r, e, env, fx, w, weapon)?;
            return Ok(true);
        }
        let (motion, attack, column) = match (id, phase) {
            (skill_id::GIANT_SWING, START) => (4, None, None),
            (skill_id::GIANT_SWING, GIANT_SPIN) => (5, Some(3), Some(0)),
            (skill_id::GIANT_SWING, GIANT_FINISH) => (6, Some(4), Some(1)),
            (skill_id::SMASH, START) => (29, Some(26), Some(0)),
            (skill_id::SMASH, SMASH_FINISH) => (31, Some(27), Some(1)),
            (skill_id::THROW_WEAPON_SKILL, START | WEAPON_CHARGE) => (32, None, None),
            (skill_id::THROW_WEAPON_SKILL, WEAPON_SWEEP) => (33, Some(28), Some(0)),
            (skill_id::THROW_WEAPON_SKILL, WEAPON_THROW) => (34, Some(28), Some(0)),
            (skill_id::GALE_SMASH, START) => (56, Some(49), Some(0)),
            (skill_id::GALE_SMASH, GALE_FINISH) => (57, Some(50), Some(1)),
            (skill_id::ATOMIC, START) => (58, Some(51), Some(0)),
            _ => unreachable!(),
        };
        basic::begin_extra(r, motion, attack.map(|a| self.attacks[&a]))?;
        r.action.current_attack_skill = id;
        let m = &mut env.modifier;
        let skill = &r.skills.skills[&id];
        if let Some(col) = column {
            SetCurrentAttackBonusRate(
                &mut r.resources.motions.attack,
                GetAttackBonusRate(skill, col, Some(m)) - 100,
            );
        }
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        let stopped = MovementDirection::Stopped;
        let mut directions = [stopped; 2];
        let rates = if id == skill_id::GIANT_SWING { [1, 2] } else { [2, 2] };
        let mut multiplier = 1.;
        match (id, phase) {
            (skill_id::GIANT_SWING, START) => r.resources.play("PR_SPIN"),
            (skill_id::GIANT_SWING, GIANT_SPIN) => {
                let speeds = [GetIntData(skill, 0, Some(m)), GetIntData(skill, 1, Some(m))];
                for (i, speed) in speeds.into_iter().enumerate() {
                    axis(r, i, speed, 0, true)?;
                }
                self.hits = 1;
                r.resources.play("TURN_ATK_01");
            }
            (skill_id::GIANT_SWING, GIANT_FINISH) => {
                ensure!(
                    args[1] <= crate::global::skill::GetIntData(skill, 5, Some(m)).max(100),
                    "invalid swing speed"
                );
                multiplier = args[1] as f32 * 0.01;
                r.resources.play("PR_SPIN_FIN");
                r.resources.play("TURN_ATK_02");
            }
            (skill_id::SMASH, START) => {
                self.hits = 1;
                r.resources.play("PR_RATK");
                r.resources.play("NANK_FLASH_01");
            }
            (skill_id::SMASH, SMASH_FINISH) => {
                multiplier = GetIntData(skill, 2, Some(m)) as f32 * 0.01;
                face(r, args[1])?;
            }
            (skill_id::GALE_SMASH, START) => {
                self.gale_armor = GetIntData(skill, 2, Some(m)) == 1;
                let speed = GetIntData(skill, 0, Some(m));
                let decel = GetIntData(skill, 1, Some(m));
                axis(r, 0, speed, decel, false)?;
                directions[0] = GetDirection(&r.resources);
                r.resources.play("PR_RWIND");
            }
            (skill_id::GALE_SMASH, GALE_FINISH) => {
                // 773481…7734A7 查找第一个 12h 空槽，填入眩晕和当前等级的三项参数。
                if let Some(slot) = r.resources.motions.attack.first_empty_status() {
                    slot.status = crate::character::active_status::ActiveStatus::Stun as i32;
                    slot.probability = GetLevelData(skill, 2, skill.level, Some(m)) as f32 * 0.1;
                    slot.level = GetLevelData(skill, 3, skill.level, Some(m));
                    slot.duration = GetLevelData(skill, 4, skill.level, Some(m));
                }
            }
            (skill_id::THROW_WEAPON_SKILL, _) => self.throw_enter(r, env, args)?,
            _ => {}
        }
        r.movement.SetStaticSpeedInfo(
            rates,
            [1000; 2],
            [1., multiplier],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::directions(r, directions)?;
        basic::finish_motion(r, e)?;
        // 确认后立刻给接收席一次创建许可，防止同一数据报内的 15 先于本地命中帧。
        if !IsMyControlObject(r) {
            if id == skill_id::SMASH && phase == SMASH_FINISH {
                self.shock(r, env, w, weapon)?;
            }
            if id == skill_id::THROW_WEAPON_SKILL && phase == WEAPON_THROW {
                self.expect_throw(r,env)?;
            }
        }
        // 76D590、76D97F、773532、77370C 只替换本段攻击副本，空挥音仍由动作帧单独触发。
        if matches!(id, skill_id::GIANT_SWING | skill_id::SMASH | skill_id::ATOMIC) || (id == skill_id::GALE_SMASH && phase == GALE_FINISH) {
            r.resources.motions.attack.hit_wav = r.resources.weapon_sound(1);
        }
        match id {
            skill_id::GIANT_SWING => {
                if phase != START {
                    self.swing_layers(r, fx, weapon, false)?;
                }
            }
            skill_id::SMASH => {
                self.smash_layers(r, fx, weapon, phase as usize * 2)?;
                r.resources.sound_at_frame(3, "NANK_ATK");
                if phase == SMASH_FINISH {
                    r.resources.sound_at_frame(1, "NANK_FLASH_02");
                }
            }
            skill_id::THROW_WEAPON_SKILL => {
                if phase >= WEAPON_SWEEP {
                    self.layer(
                        r,
                        fx,
                        LAYERS[if phase == WEAPON_SWEEP {
                            15
                        } else if self.time == 100 {
                            16
                        } else {
                            14
                        }]
                        .0,
                        1.,
                    )?;
                }
            }
            skill_id::GALE_SMASH => {
                if self.gale_armor {
                    SetCustomDamageType(&mut r.resources.motions, Some(1), now)?;
                }
                let scale = if phase == START {
                    1.
                } else {
                    [0.95, 0.8, 1., 1.1, 1.05][weapon.index()]
                };
                let path = LAYERS[17 + phase as usize].0;
                self.layer(r, fx, path, scale)?;
                if phase == GALE_FINISH {
                    fx.animations[self.layers[path]].offset = [40, -60];
                }
            }
            skill_id::ATOMIC => {
                self.grab.start_atomic();
                for &(path, _) in &LAYERS[19..25] {
                    self.layer(r, fx, path, 1.)?;
                }
                fx.animations[self.layers[LAYERS[19].0]].offset =
                    [[40, -71], [23, -60], [52, -54], [77, -64], [60, -73]][weapon.index()];
            }
            _ => {}
        }
        Ok(true)
    }

    /// 768F07、7692A4 的最近一秒输入频率按千分位截断，再对次数和速度分别插值。
    fn repeat_stage(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        weapon: PriestWeapon,
    ) -> Result<()> {
        let id = self.skill;
        let skill = &r.skills.skills[&id];
        let m = &mut env.modifier;
        let now = r.resources.now_ms;
        let rate = self.repeat.integer(now, 1000.);
        let limit = GetIntData(skill, if id == skill_id::GIANT_SWING { 2 } else { 0 }, Some(m)) * 1000;
        let count = mix(
            GetLevelData(skill, 2, skill.level, Some(m)),
            GetLevelData(skill, 3, skill.level, Some(m)),
            rate,
            limit,
        );
        let dir = movement_directions(&r.checker, false)[0] as i32;
        let mut speed = |col| mix(100, GetIntData(skill, col, Some(m)), rate, limit);
        if self.hits >= count {
            let args = if id == skill_id::GIANT_SWING {
                vec![GIANT_FINISH, speed(5)]
            } else {
                vec![SMASH_FINISH, dir]
            };
            AddSetStatePacketActiveObject(&mut r.queue, GetState(&r.action), args, 0, true);
        } else {
            let (animation, movement) = if id == skill_id::GIANT_SWING {
                (speed(3), speed(4))
            } else {
                (speed(1), 100)
            };
            self.repeat_motion(r, fx, weapon, animation, movement, dir)?;
            self.send_repeat(r, animation, movement, dir);
        }
        Ok(())
    }

    /// 760CF8、760E8E 按 1Ah 的本次速度重启动作并清命中历史，保持状态计时和按键队列。
    pub(super) fn repeat_motion(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        weapon: PriestWeapon,
        animation: i32,
        movement: i32,
        dir: i32,
    ) -> Result<()> {
        let swing = self.skill == skill_id::GIANT_SWING;
        self.hits += 1;
        self.emitted = false;
        for &i in self.layers.values() {
            fx.animations[i].attached = false;
        }
        basic::select_extra_motion(r, if swing { 5 } else { 30 })?;
        r.resources.motions.hit_history.reset_for_attack();
        r.movement.SetStaticSpeedInfo(
            [if swing { 1 } else { 2 }, 2],
            [1000; 2],
            [movement as f32 * 0.01, animation as f32 * 0.01],
            &mut r.physics,
            &mut r.resources,
        )?;
        if swing {
            r.resources.play("TURN_ATK_01");
            self.swing_layers(r, fx, weapon, true)?;
        } else {
            face(r, dir)?;
            r.resources.sound_at_frame(3, "NANK_ATK");
            self.smash_layers(r, fx, weapon, 1)?;
        }
        Ok(())
    }

    /// 765D14、76C45D 对应疾风打 S2 开启的霸体，装备和帧自带的受击类型由公共层保留。
    pub(super) fn clear_gale_armor(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        if std::mem::take(&mut self.gale_armor)
            && r.resources.motions.object_damage_type() == Some(1)
        {
            SetCustomDamageType(&mut r.resources.motions, None, r.resources.now_ms)?;
        }
        Ok(())
    }

    /// 765E4B 在第 13 帧改装末击，跨帧时仍只执行一次。远端换攻击但不重复申请下一段。
    pub(super) fn advance_physical(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        held: &BTreeSet<i32>,
        weapon: PriestWeapon,
    ) -> Result<()> {
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        let id = self.skill;
        if id == 0 || !self.active(r) {
            return Ok(());
        }
        if id == skill_id::GALE_SMASH && self.phase == GALE_FINISH && GetCurrentFrameIndex(&body) > 0 && !self.impact {
            self.impact = true;
            self.clear_gale_armor(r)?;
            if IsMyControlObject(r) {
                fx.zoom(
                    r.resources.now_ms,
                    1.02,
                    20,
                    0,
                    [-1; 3],
                    [true, true, false],
                );
            }
            r.resources.play(&r.resources.weapon_sound(0));
        }
        match id {
            skill_id::HOME_RUN => return self.advance_home_run(r, env, fx, w, weapon, GetCurrentFrameIndex(&body), body.finished),
            skill_id::THROW_WEAPON_SKILL => return self.advance_throw(r, env, w, held, GetCurrentFrameIndex(&body), body.finished),
            skill_id::SMASH if !self.emitted && GetCurrentFrameIndex(&body) >= if self.phase == SMASH_FINISH { 9 } else { 2 } => {
                self.emitted = true;
                if self.phase == SMASH_FINISH {
                    if IsMyControlObject(r) {
                        SetShake(w, r.position(), [5, 300]);
                        self.shock(r, env, w, weapon)?;
                    }
                    r.resources.play("NANK_CRASH_FIN");
                } else {
                    if let Some(shake) = r.skills.skills[&super::SMASH].shake_screen(-1) {
                        SetShake(w, r.position(), shake);
                    }
                    r.resources.play("NANK_CRASH");
                }
            }
            skill_id::ATOMIC if !self.emitted && GetCurrentFrameIndex(&body) >= 13 => {
                self.emitted = true;
                r.resources.install_attack_info(Some(self.attacks[&52]))?;
                // 765EBE 换末击后重新查询 +6B8(1)，不能沿用第零帧的武器声音。
                r.resources.motions.attack.hit_wav = r.resources.weapon_sound(1);
                SetCurrentAttackBonusRate(
                    &mut r.resources.motions.attack,
                    GetAttackBonusRate(&r.skills.skills[&super::ATOMIC], 1, Some(&mut env.modifier)) - 100,
                );
                r.resources.motions.hit_history.reset_for_attack();
            }
            _ => {}
        }
        // 5E27AB、5E3231 第十五帧撤销附加，不能在第十三帧换攻击时提前松手。
        if id == skill_id::ATOMIC && GetCurrentFrameIndex(&body) >= 15 && !self.impact {
            self.impact = true;
            self.grab.finish_atomic();
            if IsMyControlObject(r) {
                if let Some(shake) = r.skills.skills[&super::ATOMIC].shake_screen(-1) {
                    SetShake(w, r.position(), shake);
                }
                let mut center = r.position();
                center[0] += if GetDirection(&r.resources) == MovementDirection::Right {
                    140
                } else {
                    -140
                };
                fx.zoom(r.resources.now_ms, 1.05, 50, 0, center, [true, true, true]);
            }
        }
        if !IsMyControlObject(r) || !body.finished {
            return Ok(());
        }
        match (id, self.phase) {
            (skill_id::GIANT_SWING | skill_id::GALE_SMASH, START) => {
                let next = if id == skill_id::GIANT_SWING { GIANT_SPIN } else { GALE_FINISH };
                AddSetStatePacketActiveObject(&mut r.queue, GetState(&r.action), vec![next], 0, true);
            }
            (skill_id::GIANT_SWING, GIANT_SPIN) | (skill_id::SMASH, START) => self.repeat_stage(r, env, fx, weapon)?,
            (skill_id::GIANT_SWING | skill_id::SMASH | skill_id::GALE_SMASH | skill_id::ATOMIC, _) => stand(r),
            _ => {}
        }
        Ok(())
    }
}

// 76CF35…76D185、76D66C…76D792、76FF93…770027、773338…7738AE、76EFA4…76F0AE。
pub(super) const LAYERS: &[(&str, i32)] = &[
    (
        "character/priest/effect/animation/giantswing/weaponstart.ani",
        2,
    ),
    (
        "character/priest/effect/animation/giantswing/weaponloop.ani",
        2,
    ),
    (
        "character/priest/effect/animation/giantswing/weaponfinal.ani",
        2,
    ),
    (
        "character/priest/effect/animation/giantswing/duststart1.ani",
        -1,
    ),
    (
        "character/priest/effect/animation/giantswing/duststart2.ani",
        1,
    ),
    (
        "character/priest/effect/animation/giantswing/dustloop1.ani",
        -1,
    ),
    (
        "character/priest/effect/animation/giantswing/dustloop2.ani",
        1,
    ),
    (
        "character/priest/effect/animation/giantswing/dustfinal1.ani",
        -1,
    ),
    (
        "character/priest/effect/animation/giantswing/dustfinal2.ani",
        1,
    ),
    ("character/priest/effect/animation/giantswing/finish.ani", 2),
    (
        "character/priest/effect/animation/repeatedsmash/swingstart.ani",
        1,
    ),
    (
        "character/priest/effect/animation/repeatedsmash/swingrepeat.ani",
        1,
    ),
    (
        "character/priest/effect/animation/repeatedsmash/swingfinal.ani",
        1,
    ),
    (
        "character/priest/effect/animation/repeatedsmash/charge.ani",
        2,
    ),
    (
        "character/priest/effect/animation/throwweapon/normal.ani",
        1,
    ),
    (
        "character/priest/effect/animation/throwweapon/chargeswing.ani",
        1,
    ),
    (
        "character/priest/effect/animation/throwweapon/chargethrow.ani",
        1,
    ),
    ("character/priest/effect/animation/galesmash/dash.ani", 1),
    ("character/priest/effect/animation/galesmash/smash.ani", 1),
    ("character/priest/effect/animation/atomicsmash/start.ani", 2),
    (
        "character/priest/effect/animation/atomicsmash/effect.ani",
        4,
    ),
    ("character/priest/effect/animation/atomicsmash/dust1.ani", 3),
    (
        "character/priest/effect/animation/atomicsmash/dust2.ani",
        -1,
    ),
    ("character/priest/effect/animation/atomicsmash/hit1.ani", 5),
    ("character/priest/effect/animation/atomicsmash/hit2.ani", 6),
    ("character/priest/effect/animation/homerun/grab1.ani", 1),
    ("character/priest/effect/animation/homerun/grab2.ani", 1),
    ("character/priest/effect/animation/homerun/grab3.ani", 1),
    ("character/priest/effect/animation/homerun/grab4.ani", 1),
    ("character/priest/effect/animation/homerun/dust1.ani", -1),
    ("character/priest/effect/animation/homerun/dust2.ani", 1),
    ("character/priest/effect/animation/homerun/dust3.ani", 2),
    ("character/priest/effect/animation/homerun/smash.ani", 3),
];
