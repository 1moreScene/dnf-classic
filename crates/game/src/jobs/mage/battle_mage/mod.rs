//! CNMage 转职三。状态 24、25 与鞭挞、落花掌共用分派，按起手参数保留本次动作的所属技能。
use super::melee::hand_strike;
use crate::jobs::constants::mage as skill_id;
use crate::global::animation::{
    CreateAnimation, GetCurrentFrameIndex, GetCustomAni, ProcAnimation, Rewind,
};
use crate::global::attack::{
    GetCurrentAttackBonusRate, SetCurrentAttacknBackForce, SetCurrentAttacknUpForce,
};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetLevelData, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::MageState;
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryEnvironment, ActionEntryRequest, ActionMotion},
        actions::CommonActionControl,
        charge::{ChargeInput, ChargeTime, SkillHold},
        motion_player::AttackSelection,
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        runtime_resources::CharacterResources,
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        skill_use::SkillUseOptions,
        state::{CharacterState, PauseKind},
    },
    jobs::{
        basic,
        player::{EffectAnimation, PlayerEffects},
    },
    passive_object::{EffectClip, ObjectWorld},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;
use std::collections::BTreeSet;

pub(crate) mod chaser;
pub(super) mod impact;
pub(super) mod poke;
mod spear;
mod strength;
pub(in crate::jobs) mod teana;
#[cfg(test)]
#[path = "battle_mage_test.rs"]
mod tests;

#[derive(Default)]
pub(in crate::jobs) struct BattleMage {
    attacks: Option<[u32; 3]>,
    swing: Option<(u32, usize)>,
    swinging: bool,
    swung: bool,
    strength: strength::Strength,
    pub(in crate::jobs) poke: poke::Poke,
    spear: spear::Spear,
    pub(in crate::jobs) impacts: impact::Impacts,
}

/// 73954A 使用的碎霸技能号，不能拿共用的 Swing 状态号代替。
pub(crate) use crate::jobs::constants::mage::SWING;

/// 按当前装备修正后的实际等级装入动作，装备切换后仍复查技能资格。
fn learned(r: &CharacterRuntime, id: i32) -> bool {
    GetSkillLevel(&r.skills, id) > 0
}

/// CHR 附加动作与攻击表分开登记，由公共角色入口处理当前武器层。
fn load_attack(a: &Archive, r: &mut CharacterRuntime, slot: usize) -> Result<u32> {
    r.resources
        .load_attack(a, AttackSelection::Extra(slot))?
        .context("missing CNMage attack info")
}

/// 4A8CDE 的第七参控制 4A8880 是否自动卸层。单帧图形也可以一直挂到换段。
fn layer(
    a: &Archive,
    effects: &mut PlayerEffects,
    now: i32,
    name: &str,
    order: i32,
    detach_on_finish: bool,
) -> Result<usize> {
    let path = format!("character/mage/effect/animation/{name}.ani");
    let clip = crate::animation::AnimationClip::from_animation(
        &dnf_pvf::ani::Animation::parse_for_playback(&a.read(&path)?)?,
    )?;
    let index = effects.animations.len();
    let mut animation = CreateAnimation(clip.into(), now)?;
    animation.detach_on_finish = detach_on_finish;
    effects.animations.push(EffectAnimation::detached(path, order, animation));
    Ok(index)
}

/// 各附层只在原始挂接点重启，避免重新采样上一帧的停顿。
fn show(r: &CharacterRuntime, fx: &mut PlayerEffects, index: usize) -> Result<()> {
    let layer = &mut fx.animations[index];
    let now = r.resources.now_ms;
    Rewind(&mut layer.animation, now)?;
    ProcAnimation(&mut layer.animation, now)?;
    layer.attached = true;
    Ok(())
}

/// 7487C5、745080 共用的等级列二，先加百分数再转回单精度。
fn speed(r: &CharacterRuntime, skill: i32, m: &mut SkillModifierChain) -> f32 {
    let s = &r.skills.skills[&skill];
    (1. + f64::from(GetLevelData(s, 2, s.level, Some(m))) * f64::from(0.01f32)) as f32
}

/// 按原按键向量发出状态，观察席只依据 05 通知推进阶段。
fn phase(r: &mut CharacterRuntime, state: CharacterState, args: Vec<i32>) {
    if IsMyControlObject(r) {
        AddSetStatePacketActiveObject(&mut r.queue, state, args, 0, true);
    }
}

impl BattleMage {
    /// 73031E 和 73148A 对龙花霸使用同一段号加九；碎霸独立加载第三号主体与第二号攻击。
    pub(super) fn load(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        if learned(r, skill_id::ENABLE_FINISH_ATTACK) && self.attacks.is_none() {
            let mut attacks = [0; 3];
            for (i, v) in attacks.iter_mut().enumerate() {
                r.resources.motions.load_extra(a, 9 + i, now)?;
                *v = load_attack(a, r, 9 + i)?;
            }
            self.attacks = Some(attacks);
        }
        if learned(r, SWING) && self.swing.is_none() {
            r.resources.motions.load_extra(a, 3, now)?;
            self.swing = Some((load_attack(a, r, 2)?, layer(a, fx, now, "swing", 1, false)?));
        }
        self.strength.load(a, r, fx)?;
        self.poke.load(a, r, fx)?;
        self.spear.load(a, r, fx)?;
        self.impacts.load(a, r)
    }
    /// 只覆盖当前普通攻击入口；第二段的 SUPLEX_CRASH 保留 ATK 自身的命中资料。
    pub(in crate::jobs) fn select(&self, r: &mut CharacterRuntime, entry: &ActionEntryRequest) {
        if entry.state == CharacterState::NormalAttack
            && learned(r, skill_id::ENABLE_FINISH_ATTACK)
            && !teana::active(r)
            && let Some(&i @ 0..=2) = entry.arguments.first()
            && let Some(a) = self.attacks
        {
            r.resources.attack_motion = Some((
                ActionMotion::NormalAttack,
                9 + i as usize,
                Some(a[i as usize]),
            ));
        }
    }
    /// 73F842、73FDC3、741C05、741EC5 和 7422E2。技能可用位由取消表及龙牙命中设置。
    pub(super) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        held: &BTreeSet<i32>,
        res: &CharacterResources,
    ) -> Result<bool> {
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        if self.strength.active() {
            return self.strength.process(input, queue, held, res);
        }
        if basic::ground_skill_allowed(c)
            && basic::request_skill(
                input,
                queue,
                skill_id::POKE_THROW,
                CharacterState::for_job(MageState::PokeThrow),
                &[poke::TRY_GRAB],
            )?
        {
            return Ok(true);
        }
        if matches!(c.state, CharacterState::Standing | CharacterState::Running)
            && input.match_skill(skill_id::DRAGON_SPEAR)?.is_some()
            && input.use_skill(skill_id::DRAGON_SPEAR, SkillUseOptions::STANDARD)?
        {
            return Ok(AddSetStatePacketActiveObject(
                queue,
                CharacterState::for_job(MageState::DragonSpear),
                vec![spear::THRUST],
                0,
                true,
            ));
        }
        if basic::ground_skill_allowed(c) || c.state.job::<MageState>() == Some(MageState::Thrust) {
            if basic::request_skill(
                input,
                queue,
                SWING,
                CharacterState::for_job(MageState::Swing),
                &[SWING],
            )? {
                return Ok(true);
            }
            if self.strength.keys.matched(input, skill_id::STRENGTH_HAND_STRIKE)? {
                return basic::request_matched_skill(
                    input,
                    queue,
                    skill_id::STRENGTH_HAND_STRIKE,
                    CharacterState::for_job(MageState::HandStrike),
                    &[hand_strike::PREPARE, skill_id::STRENGTH_HAND_STRIKE],
                );
            }
        }
        Ok(false)
    }
    /// 7477B1 用参数区分同一状态的碎霸与鞭挞。两个分支均走公共换动作和命中历史。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        e: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<bool> {
        match e.state.job::<MageState>() {
            Some(MageState::Swing) if e.arguments == [SWING] => {
                ensure!(learned(r, SWING), "Swing not learned");
                let (atk, _) = self.swing.context("missing Swing")?;
                basic::begin_motion(r, 3, atk)?;
                let s = &r.skills.skills[&SWING];
                let a = &mut r.resources.motions.attack;
                a.damage_bonus = GetCurrentAttackBonusRate(a)
                    .wrapping_add(GetAttackBonusRate(s, 0, Some(m)) - 100);
                SetCurrentAttacknBackForce(a, GetLevelData(s, 1, s.level, Some(m)));
                SetCurrentAttacknUpForce(a, GetLevelData(s, 2, s.level, Some(m)));
                super::melee::Melee::stop(r, 2, 1.)?;
                basic::finish_motion(r, e)?;
                r.resources.play("WZ_SWING_READY");
                self.swinging = true;
                self.swung = false;
            }
            Some(MageState::HandStrike)
                if e.arguments == [hand_strike::PREPARE, skill_id::STRENGTH_HAND_STRIKE] || self.strength.active() && e.arguments != [hand_strike::PREPARE, skill_id::HAND_STRIKE] =>
            {
                self.strength.enter(r, e, m, fx, world)?
            }
            Some(MageState::PokeThrow) => self.poke.enter(r, e, m, fx, world, &mut self.impacts)?,
            Some(MageState::DragonSpear) => {
                self.spear
                    .enter(r, e, m, fx, &mut self.impacts, world.action_scene())?
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    /// 清除动作局部槽。跨动作保留已创建物件，其后续由各自的 ANI 与销毁条件管理。
    pub(super) fn after_entry(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        r.resources.attack_motion = None;
        let state = GetState(&r.action).job::<MageState>();
        // 状态 24、25 的编号会重用。共享入口换成鞭挞或普通落花掌时也必须卸掉上次的附层。
        let motion = r.resources.current_motion().map(|(body, _)| body.index);
        if self.swinging && (state != Some(MageState::Swing) || motion != Some(3)) {
            self.swinging = false;
            if let Some((_, i)) = self.swing {
                fx.animations[i].attached = false;
            }
        }
        if state != Some(MageState::HandStrike) || !matches!(motion, Some(15 | 16)) {
            self.strength.clear(r, fx)?;
        }
        if !matches!(state, Some(MageState::PokeThrow | MageState::DragonSpear)) {
            self.impacts.clear();
        }
        if state != Some(MageState::PokeThrow) {
            self.poke.clear(fx);
        }
        if state != Some(MageState::DragonSpear) {
            self.spear.clear(fx);
        }
        Ok(())
    }
    /// 中断与普通退出复用同一处地图落点校正，收包时也用当前地图。
    pub(in crate::jobs) fn check_exit(
        &mut self,
        r: &CharacterRuntime,
        map: &crate::world::CNRDMap,
    ) {
        self.strength.check_exit(r, map);
    }
    /// 技能 68 的准备、等待和松键计时由同一个阶段实例保存。
    pub(in crate::jobs) fn skill_hold(&self, r: &CharacterRuntime) -> Option<SkillHold> {
        learned(r, skill_id::STRENGTH_HAND_STRIKE).then(|| self.strength.hold(r))
    }
    /// 已选择的技能占用共享的状态号，禁止向鞭挞或普通落花掌重复分派。
    pub(super) fn exclusive(&self) -> bool {
        self.swinging || self.strength.active()
    }
    /// 73C418 按所有装备层第三帧攻击框的最远端点缩放刀光，DDE5F8 保存原单精度系数。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        if self.swinging {
            if GetCurrentFrameIndex(&body) >= 3 && !self.swung {
                let i = self.swing.context("missing Swing layer")?.1;
                let key = GetCustomAni(&r.resources.motions, 3).context("missing Swing body")?;
                let extent = r.resources.motions.weapon_attack_extent(key, 3, false);
                fx.animations[i].scale = extent as f32 * 0.005154639_f32;
                show(r, fx, i)?;
                r.resources.play("MAGE_SWING");
                r.resources.play("WZ_SWING");
                self.swung = true;
            }
            if body.finished {
                phase(r, CharacterState::Standing, vec![]);
            }
        }
        self.strength.advance(r, fx, world)?;
        self.poke.advance(r, m, fx, world, &mut self.impacts)?;
        self.spear.advance(r, m, fx, world, &mut self.impacts)
    }
    /// 只从已命中的第一段煌龙偃月记录目标，不能由后续物件再次记录。
    pub(super) fn contact(
        &mut self,
        r: &mut CharacterRuntime,
        target: Option<[u16; 2]>,
        position: [i32; 3],
        world: &mut ObjectWorld,
    ) -> Result<()> {
        match GetState(&r.action).job::<MageState>() {
            Some(MageState::Thrust) if IsMyControlObject(r) => {
                for id in [skill_id::UPPER_SWING, skill_id::HAND_STRIKE, SWING] {
                    if let Some(s) = r.skills.skills.get_mut(&id) {
                        s.setCommandEnable(true, &mut r.checker)?;
                    }
                }
            }
            Some(MageState::DragonSpear) => self.spear.contact(target, position),
            Some(MageState::HandStrike) if self.strength.attacking() => {
                r.resources.play("FLAMES_HIT");
                if let Some(shake) = r.skills.skills[&skill_id::STRENGTH_HAND_STRIKE].shake_screen(-1) {
                    world.outputs.push((
                        0,
                        r.position(),
                        GetDirection(&r.resources) == MovementDirection::Right,
                        crate::action::Command::Shake(shake),
                    ));
                }
            }
            _ => {}
        }
        Ok(())
    }
    /// 换房时取消未完成的抓取、生成许可和起手位置。
    pub(in crate::jobs) fn leave_room(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        self.poke.clear(fx);
        self.spear.clear(fx);
        self.impacts.clear();
        self.drop_grips();
        self.strength.clear(r, fx)
    }
}
