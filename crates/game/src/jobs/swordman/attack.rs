//! 鬼剑士先解释职业请求，再借用公共动作入口。请求本身一直由队列持有。
use crate::jobs::constants::swordman as skill_id;
use super::{
    CNSwordman,
    common::hard_attack::{self, HardAttack},
    defense::SwordmanDefense,
    state::{SwordmanAttackState, SwordmanState},
    techniques::Techniques,
    upper_slash::{self, UpperSlashState},
};
use crate::global::object::{GetState, IsMyControlObject};
use crate::{
    character::{
        StateRequest,
        action_entry::ActionEntryRequest,
        runtime::CharacterRuntime,
        skill_availability::{BasicCommand, SkillAvailabilityAccess},
        state::CharacterState,
        weapon::SwordmanWeapon,
    },
    jobs::{
        melee::MeleeEnd,
        player::{PlayerEffects, disable_cancel},
    },
    passive_object::ObjectWorld,
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};

pub struct Swordman {
    pub defense: SwordmanDefense,
    pub(in crate::jobs) job: CNSwordman,
    pub(in crate::jobs) techniques: Techniques,
    pub(super) attack_state: SwordmanAttackState,
    upper_slash: Option<UpperSlashState>,
    hard_attack: Option<HardAttack>,
}
impl Swordman {
    pub(in crate::jobs) const ATTACK_EFFECTS: &[&str] = upper_slash::PATHS;
    /// 由实际装备初始化职业输入，普通攻击没有技能子状态。
    pub(in crate::jobs) fn new(kind: SwordmanWeapon) -> Self {
        let mut job = CNSwordman::new();
        job.input_state.weapon_kind = kind;
        Self {
            job,
            defense: Default::default(),
            techniques: Default::default(),
            attack_state: SwordmanAttackState::Normal,
            upper_slash: None,
            hard_attack: None,
        }
    }
    /// 装载职业共用起手攻击表项。
    pub(in crate::jobs) fn load_attack(
        r: &mut CharacterRuntime,
        archive: &dnf_pvf::Archive,
    ) -> Result<u32> {
        upper_slash::load(r, archive)
    }
    /// 在上挑攻击资料和初始技能装载后，按原顺序登记普通鬼斩。
    pub(in crate::jobs) fn load_melee(
        &mut self,
        archive: &dnf_pvf::Archive,
        r: &mut CharacterRuntime,
    ) -> Result<&'static [&'static str]> {
        self.hard_attack = Some(HardAttack::load(archive, r)?);
        Ok(hard_attack::EFFECTS)
    }

    /// 793048 同状态切段也要摘除旧附层。7881BC 普通挥击回站立，蓄力段由技能决定后续。
    pub(in crate::jobs) fn melee_end(&self, state: CharacterState) -> Option<MeleeEnd> {
        if state.job::<SwordmanState>() != Some(SwordmanState::HardAttack) {
            return None;
        }
        Some(if self.techniques.charged_attack(state) {
            MeleeEnd::Job
        } else {
            MeleeEnd::Standing
        })
    }

    /// 793E45 在本职业解释 05h 的技能阶段。原状态号始终留给外层统一确认。
    pub(in crate::jobs) fn enter_action(
        &mut self,
        request: &StateRequest,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        objects: &mut ObjectWorld,
        quality: usize,
        attack: u32,
        prepared: Option<crate::character::casting::PreparedCast>,
    ) -> Result<()> {
        let state = request.state;
        let kind = self.job.input_state.weapon_kind;
        if let Some(prepared) = prepared {
            self.techniques.enter_cast(r, effects, modifier, request, prepared)?;
            self.techniques.emit(r, objects, modifier, kind)?;
            self.techniques.advance_cast_armor(r)?;
            r.refresh_availability(&self.job)?;
            // 79E738 在公共状态刷新之后单独设置 +2330，只有落碑出手时允许跳跃中止。
            if IsMyControlObject(r)
                && r.casting.is_some_and(|c| {
                    c.skill == skill_id::TOMBSTONE_RAIN && c.phase == crate::character::state::CastingPhase::Casting
                })
            {
                r.availability_access(None)
                    .set_basic_enabled(BasicCommand::Jump, true)?;
            }
            return Ok(());
        }

        let requested = Self::resolve_action(state);
        let melee = requested.job::<SwordmanState>() == Some(SwordmanState::HardAttack);
        let technique = Techniques::handles(requested)
            || (melee && request.arguments.first().is_some_and(|&n| n != 0));
        ensure!(
            technique || melee || !matches!(requested, CharacterState::JobSpecific(_)),
            "unsupported swordman state in basic actions"
        );
        self.leave_attack(requested, r, effects, modifier)?;
        if technique {
            self.techniques.enter(r, effects, modifier, kind, request)?;
            // 79A614 把本次阶段写回 +3BB8，78271F 仅开放月光斩前两段的续招键。
            match state.job::<SwordmanState>() {
                Some(SwordmanState::MoonlightSlash) => {
                    self.job.input_state.moonlight_slash_phase =
                        super::state::MoonlightSlashPhase::from_native(request.arguments[0]);
                }
                Some(SwordmanState::StandAloneWave) => {
                    self.job.input_state.stand_alone_wave_phase =
                        super::state::StandAloneWavePhase::from_native(request.arguments[0]);
                }
                _ => {}
            }
            self.techniques
                .advance_hundred(quality, r, effects, modifier, objects)?;
            self.techniques.emit(r, objects, modifier, kind)?;
            if state.job::<SwordmanState>() == Some(SwordmanState::GhostStepSlash) {
                self.techniques.commit_slash_stage(r, effects, objects)?;
            }
        } else if melee {
            self.hard_attack
                .as_ref()
                .context("missing HardAttack motion")?
                .onSetState_HardAttack(r, request, modifier, effects)?;
        } else {
            return self.enter_common(requested, request, r, effects, modifier, attack);
        }
        r.refresh_availability(&self.job)
    }

    /// 只改写实际交给动作系统的状态，外层仍按原请求号确认。
    fn resolve_action(state: CharacterState) -> CharacterState {
        if state.job::<SwordmanState>() == Some(SwordmanState::NormalAttackSkill) {
            CharacterState::NormalAttack
        } else {
            state
        }
    }
    /// 只在公共攻击动作期间推进子状态，沿用主体当前帧和时钟。
    pub(in crate::jobs) fn advance_attack(
        &mut self,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        if GetState(&r.action) == CharacterState::NormalAttack
            && self.attack_state == SwordmanAttackState::UpperSlash
            && let Some(upper) = &mut self.upper_slash
        {
            upper.onProc_UpperSlash(r, effects, modifier, self.job.input_state.weapon_kind)?;
        }
        Ok(())
    }
    /// 同状态重入也释放旧动作附层。792F1C..792F2C 仅在离开普攻时重置子状态。
    fn leave_attack(
        &mut self,
        next: CharacterState,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        if GetState(&r.action) != CharacterState::NormalAttack {
            return Ok(());
        }
        if self.attack_state == SwordmanAttackState::UpperSlash
            && let Some(upper) = &mut self.upper_slash
        {
            upper.onEndState_UpperSlash(r, effects, modifier)?;
            // 保留上次实例，直至合法重入成功。缺少参数时，旧动作仍使用原子状态。
        }
        if next != CharacterState::NormalAttack {
            self.attack_state = SwordmanAttackState::Normal;
            self.upper_slash = None;
        }
        Ok(())
    }
    /// 793E4C..79D039 临时替换攻击音，进入后恢复、刷新输入、关闭技能普攻取消表。
    fn enter_common(
        &mut self,
        state: CharacterState,
        request: &StateRequest,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        attack: u32,
    ) -> Result<()> {
        let normal = state == CharacterState::NormalAttack;
        if normal {
            ensure!(!request.arguments.is_empty(), "normal attack index missing");
            self.attack_state = request
                .arguments
                .get(1)
                .copied()
                .map(SwordmanAttackState::from_native)
                .unwrap_or(SwordmanAttackState::Normal);
        }
        let weapon = self.job.input_state.weapon_kind;
        self.techniques
            .prepare(r, state, &request.arguments, self.attack_state, weapon, modifier)?;
        let upper = normal && self.attack_state == SwordmanAttackState::UpperSlash;
        let saved =
            upper.then(|| std::mem::replace(&mut r.action.attack_sound, upper_slash::SOUND.into()));
        let entered = r.enter_common_action(ActionEntryRequest {
            state,
            arguments: request.arguments.clone(),
            reset_state_timer: true,
            reset_body_motion: true,
        });
        r.resources.attack_motion = None;
        if let Some(sound) = saved {
            r.action.attack_sound = sound;
        }
        entered?;
        r.refresh_availability(&self.job)?;
        if normal
            && !matches!(
                self.attack_state,
                SwordmanAttackState::Normal | SwordmanAttackState::WeaponCombo
            )
        {
            disable_cancel(&self.job, r, modifier)?;
        }
        if upper {
            self.upper_slash = Some(UpperSlashState::onSetState_UpperSlash(
                r, effects, modifier, weapon, attack,
            )?);
        }
        if normal && !upper {
            self.upper_slash = None;
        }
        self.techniques
            .after_common(r, effects, modifier, weapon, self.attack_state, request)?;
        super::attack_sounds(r, upper);
        Ok(())
    }
}
