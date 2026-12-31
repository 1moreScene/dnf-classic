//! 圣职者实际装载的各转职动作。受术者持有的天启之珠另随其自身清理。
use crate::character::state::CastingStyle;
use crate::jobs::constants::priest as skill_id;
use super::{
    cast, crusader, evil, exorcist, exorcist_mastery, monk, physical, smasher, will_driver,
};
use crate::{
    character::{
        StateRequest, StateRequestQueue,
        actions::{CommonActionControl, CommonCommandMatches},
        casting::{Casting, PreparedCast},
        charge::SkillHold,
        player_skill_environment::PlayerSkillEnvironment,
        regeneration::RegenerationClock,
        runtime::{CharacterRuntime, skill_on::BaekhoPlacement},
        runtime_resources::CharacterResources,
        skill_control::PlayerSkillControl,
        skill_use::SkillShortcut,
    },
    global::object::GetState,
    jobs::{common::CommonSkills, player::PlayerEffects},
    passive_object::ObjectWorld,
    skill::{CNRDSkill, SkillModifierChain},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;

/// 当前输入帧的只读资源、命令和独立时钟。技能环境与队列仍沿用公共入口的唯一可写借用。
pub(in crate::jobs) struct InputFrame<'a> {
    pub hp: i32,
    pub hp_scale: f64,
    pub baekho: Option<BaekhoPlacement>,
    pub world: &'a ObjectWorld,
    pub common: &'a CommonSkills,
    pub commands: CommonCommandMatches,
    pub now_ms: i32,
    pub resources: &'a CharacterResources,
    pub clock: RegenerationClock,
    pub basic_attack: bool,
}

/// 共享技能、驱魔师、蓝拳圣使与圣骑士共用此处的动作实例，转职技能按已学内容装载。
#[derive(Default)]
pub(crate) struct Actions {
    pub(crate) exorcist: Option<Box<exorcist::Exorcist>>,
    pub(crate) blessings: Option<Box<crusader::Blessings>>,
    pub(in crate::jobs) cast: Option<cast::PriestCast>,
    pub(in crate::jobs) monk: Option<Box<monk::Monk>>,
    pub(in crate::jobs) physical: Option<Box<physical::Physical>>,
    pub(in crate::jobs) smasher: Option<smasher::Smasher>,
    pub(in crate::jobs) monk_awakening: Option<monk::awakening::Awakening>,
    pub(crate) exorcist_mastery: exorcist_mastery::Masteries,
    pub(crate) crusader_attacks: Option<Box<crusader::attacks::Attacks>>,
    pub(crate) crusader_awakening: Option<Box<crusader::awakening::Awakening>>,
    pub(in crate::jobs) apparition: Option<monk::apparition::Apparition>,
    pub(crate) will_driver: Option<will_driver::WillDriver>,
}

impl Actions {
    /// 角色装配已确认圣职者身份，依原附层、武器和主体索引顺序增量装载。
    pub(in crate::jobs) fn load_skills(
        &mut self,
        archive: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if let Some(physical) = &mut self.physical {
            physical.learn(archive, r)?;
        }
        crusader::Blessings::load(&mut self.blessings, archive, r, fx)?;
        if self.cast.is_none() && r.skills.skills.keys().any(|id| cast::SPELLS.contains(id)) {
            self.cast = Some(cast::PriestCast::load(archive, r, &mut fx.animations)?);
        }
        if self.exorcist.is_none() && exorcist::needed(r) {
            self.exorcist = Some(Box::new(exorcist::Exorcist::load(archive, r, fx)?));
        }
        if self.monk.is_none() && monk::needed(r) {
            self.monk = Some(Box::new(monk::Monk::load(archive, r, fx)?));
        }
        monk::awakening::Awakening::load(&mut self.monk_awakening, archive, r, fx)?;
        crusader::awakening::Awakening::load(&mut self.crusader_awakening, archive, r)?;
        self.exorcist_mastery.load(archive, r)?;
        evil::load(archive, r, fx)?;
        if crusader::attacks::available(r) {
            self.crusader_attacks
                .get_or_insert_with(Default::default)
                .load(archive, r, fx)?;
        }
        monk::apparition::Apparition::load(&mut self.apparition, archive, r, fx)?;
        if self.will_driver.is_none()
            && r.skills.skills.contains_key(&will_driver::SKILL)
        {
            self.will_driver = Some(will_driver::WillDriver::load(archive, r, fx)?);
        }
        Ok(())
    }

    /// 76A3DE 觉醒本段和蓝拳连击都只补按下沿，不再消费技能。先查觉醒再查普通接续。
    pub(in crate::jobs) fn shortcut_continuation(&self, r: &CharacterRuntime, id: i32) -> bool {
        (self.monk_awakening.is_some()
            && id == monk::awakening::PUNCH
            && GetState(&r.action) == monk::awakening::state())
            || self.monk.as_ref().is_some_and(|s| s.continuation(r, id))
    }

    /// 化魔按当前生命检查，驱魔动作接续由其本段许可决定。
    pub(in crate::jobs) fn shortcut(
        &self,
        r: &CharacterRuntime,
        skill: &CNRDSkill,
        modifier: &mut SkillModifierChain,
    ) -> Option<SkillShortcut> {
        if skill.index == skill_id::CHANGE_HP_TO_MP
            && self.cast.is_some()
            && r.hp.value <= cast::hp_cost(skill, modifier, r.regeneration_scene.hp_scale)
        {
            return Some(SkillShortcut::Disabled);
        }
        self.exorcist
            .as_ref()
            .is_some_and(|x| x.continuation(r, skill.index))
            .then_some(SkillShortcut::InputOnly)
    }

    /// 驱魔分支在角色入口先查。这里查询胜利之矛和意念驱动的当前持续键。
    pub(in crate::jobs) fn skill_hold(&self, r: &CharacterRuntime, id: i32) -> Option<SkillHold> {
        if id == skill_id::SPEAR_OF_VICTORY
            && let Some(s) = &self.crusader_attacks
        {
            return Some(s.hold(r));
        }
        (id == will_driver::SKILL && self.will_driver.is_some()).then(|| SkillHold {
            active: GetState(&r.action) == will_driver::state(),
            progress: 0.,
        })
    }

    /// 56B360 会消费输入。先检查施法、物理和武器，再按职业原顺序检查接续和新起手。
    pub(in crate::jobs) fn process(
        &mut self,
        control: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        f: InputFrame<'_>,
    ) -> Result<bool> {
        if cast::process(control, input, queue, f.hp, f.hp_scale, f.baekho, f.world)?
            || self.physical.is_some() && physical::process(control, input, queue)?
            || self.apparition.is_some() && monk::apparition::process(control, input, queue)?
        {
            return Ok(true);
        }
        let placed = !f.resources.motions.isCarryWeapon();
        if let Some(driver) = &mut self.will_driver
            && driver.process(control, input, queue, placed)?
        {
            return Ok(true);
        }
        if let Some(x) = &mut self.exorcist
            && x.process(control, input, queue, f.common, f.commands, f.now_ms)?
        {
            return Ok(true);
        }
        // 7687F1、7689A2 和 767EB5 读取当前状态的 +1E28，独立于角色创建时间。
        if let Some(s) = &mut self.monk
            && s.process(
                control,
                input,
                queue,
                f.commands,
                placed,
                f.resources.GetStateTimer(),
                f.clock,
                f.resources.attributes.attack_speed,
            )?
        {
            return Ok(true);
        }
        if let Some(a) = &mut self.monk_awakening
            && a.process(control, input, queue, f.basic_attack, placed)?
        {
            return Ok(true);
        }
        if let Some(s) = &self.blessings
            && s.process(control, input, queue)?
        {
            return Ok(true);
        }
        if let Some(s) = &mut self.crusader_attacks
            && s.process(control, input, queue, f.commands.jump)?
        {
            return Ok(true);
        }
        match &self.crusader_awakening {
            Some(a) => a.process(control, input, queue),
            None => Ok(false),
        }
    }

    /// 774D12→775568 先确认本次投掷的职业资源，个人受体和距离交给同一个准备入口。
    pub(in crate::jobs) fn resolve_cast(
        &self, r: &CharacterRuntime, args: &[i32], env: &mut PlayerSkillEnvironment,
    ) -> Result<PreparedCast> {
        let id = Casting::skill_id(r, args)?;
        if id == monk::apparition::BOXER {
            self.apparition.as_ref().context("missing shadow resources")?.validate_cast(r, args, env)?;
        } else {
            ensure!(
                self.exorcist.is_some() && exorcist::Exorcist::casts(id)
                    || self.crusader_attacks.as_ref().is_some_and(|s| s.casts(id))
                    || self.blessings.is_some() && crusader::Blessings::casts(id)
                    || self.cast.is_some() && cast::SPELLS.contains(&id),
                "unknown or unloaded priest cast"
            );
        }
        cast::resolve_cast(r, args, id, env)
    }

    /// 收到 05 后先验证参数、旧阶段和接触资格。拒绝时不得清附层、暂停或取消已登记创建。
    pub(in crate::jobs) fn validate_state(
        &self,
        r: &CharacterRuntime,
        request: &StateRequest,
        modifier: &SkillModifierChain,
    ) -> Result<()> {
        if let Some(x) = &self.exorcist {
            x.validate(r, request)?;
        }
        if request.state == smasher::state() {
            ensure!(
                self.smasher.as_ref().is_some_and(|s| s.accepts(r, &request.arguments)),
                "invalid smasher transition"
            );
        }
        physical::validate(r, request)?;
        if let Some(s) = &self.monk
            && monk::handles(request.state)
        {
            ensure!(
                s.decode(r, request.state, &request.arguments, modifier)
                    .is_some(),
                "invalid infighter sequence"
            );
        }
        // 76AF60…76AFBC 和 76A3DE…76A63A 各自拒绝重复或越段的 05。
        if request.state == crusader::awakening::state() {
            ensure!(
                self.crusader_awakening
                    .as_ref()
                    .is_some_and(|a| a.accepts(r, &request.arguments)),
                "invalid Apocalypse sequence"
            );
        }
        if request.state == monk::awakening::state() {
            ensure!(
                self.monk_awakening
                    .as_ref()
                    .is_some_and(|a| a.accepts(r, &request.arguments)),
                "invalid BigBangPunch sequence"
            );
        }
        Ok(())
    }
}

use crate::{
    character::{
        equipment_effects::{AuraActor, AuraChanges},
        state::{CastingPhase, CharacterState},
    },
    skill::CoolTimeRequest,
};

/// 4E3E10 原职业刷新顺序，蓝拳技术和圣骑士常驻只消费有效等级。
pub(in crate::jobs) fn refresh_passive(r: &mut CharacterRuntime, m: &mut SkillModifierChain) {
    monk::technical(r, m);
    crusader::refresh_passive(r, m);
}

impl Actions {
    /// 779171 旧状态仍可读时记录首次进入死亡，成功安装死亡动作后再由控制席提交。
    pub(in crate::jobs) fn entering_death(&self, r: &CharacterRuntime, next: CharacterState) -> bool {
        self.blessings.is_some() && next == CharacterState::Dead && GetState(&r.action) != next
    }

    /// 在重置公共读条与当前帧声音前处理驱魔师精通及祝福附层。
    pub(in crate::jobs) fn before_entry(
        &mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects, request: &StateRequest,
        next: Option<&Casting>,
    ) -> Result<()> {
        self.exorcist_mastery.before_entry(r, request)?;
        if let Some(b) = &mut self.blessings {
            b.leave(r, fx, request.state, next.is_some_and(|c| c.phase == CastingPhase::Preparing));
        }
        Ok(())
    }

    /// 圣骑士攻击在原施法释放段保留待发物件，其他退出立即撤掉当前动作。
    pub(in crate::jobs) fn leave_attack(
        &mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects, w: &mut ObjectWorld,
        next: Option<&Casting>, clear_cast: bool,
    ) -> Result<()> {
        if let Some(attack) = &mut self.crusader_attacks {
            let release = next.is_some_and(|c| {
                c.item_style == CastingStyle::Normal && c.skill == crusader::attacks::JUDGEMENT_SKILL
                    && c.phase == CastingPhase::Casting
            });
            attack.leave(r, fx, w, release)?;
        }
        if clear_cast && let Some(cast) = &self.cast {
            cast.clear(fx);
        }
        Ok(())
    }

    /// 离场总是清空场景引用，只有驱魔动作占用主体时才需公共层提交站立。
    pub(in crate::jobs) fn clear_exorcist(&mut self, r: &CharacterRuntime) -> bool {
        let Some(exorcist) = &mut self.exorcist else { return false };
        let leave = exorcist.active(r);
        exorcist.reset();
        leave
    }

    /// 只检查本人的信念光环。生命源泉和白虎由受体保存，不能按受体职业筛掉。
    pub(in crate::jobs) fn has_faith(&self,r:&CharacterRuntime)->bool {
        self.crusader_awakening.is_some() &&
            crate::global::skill::GetSkillLevel(&r.skills,crusader::awakening::FAITH)>0
    }

    /// 生命源泉属于实际受体。受体不是圣职者也可触发，随后检查原施放者的信念光环。
    pub(in crate::jobs) fn advance_auras(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        now: i32,
        owner: AuraActor,
        actors: &[AuraActor],
        changes: &mut AuraChanges,
    ) {
        crusader::fountain(r, now, owner, actors, changes);
        if let Some(s) = &mut self.crusader_awakening {
            s.advance_faith(r, m, now, owner, actors, changes);
        }
    }

    /// 公共退态之前解除幻影化身和恶魔之手的施法附层。
    pub(in crate::jobs) fn detach_cast(&self, r: &CharacterRuntime, fx: &mut PlayerEffects) {
        if let Some(s) = &self.apparition {
            s.detach_cast(r, fx);
        }
        if GetState(&r.action) == CharacterState::Casting && fx.priest_evil.is_some() {
            evil::leave(fx);
        }
    }

    /// 公共退态后依原顺序释放职业动作。意念驱动只在确认落地时切换武器并重开冷却。
    #[allow(non_snake_case)]
    pub(in crate::jobs) fn onEndState_Priest(
        &mut self,
        r: &mut CharacterRuntime,
        state: CharacterState,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
        env: &mut PlayerSkillEnvironment,
    ) -> Result<()> {
        if let Some(x) = &mut self.exorcist {
            x.exit(r, state, fx, world)?;
        }
        if let Some(s) = &mut self.smasher {
            s.exit(r, state, fx, &mut env.modifier)?;
        }
        if let Some(physical) = &mut self.physical {
            physical.exit(r, state, &mut env.modifier, fx)?;
        }
        if let Some(a) = &mut self.monk_awakening {
            a.leave(r, fx, state);
        }
        if let Some(cast) = &mut self.crusader_awakening {
            cast.leave(r, fx);
            if state == CharacterState::Dead {
                cast.reset();
            }
        }
        if let Some(s) = &mut self.monk {
            s.leave(r, fx, state)?;
        }
        if let Some(s) = &self.will_driver
            && GetState(&r.action) == CharacterState::NormalAttack
        {
            s.attacks.leave(fx);
        }
        if let Some(s) = &self.will_driver
            && s.placed_on_exit(r, world)?
        {
            let index = will_driver::SKILL;
            let level = crate::global::skill::GetSkillLevel(&r.skills, index);
            will_driver::WillDriver::place(r, &mut env.modifier)?;
            r.skills.start_cool_time(
                index,
                CoolTimeRequest::standard(level, r.resources.now_ms),
                Some(&mut env.owner()),
            )?;
        }
        if state == CharacterState::Dead
            && let Some(s) = &mut self.apparition
        {
            s.clear(r, fx);
        }
        if state == CharacterState::Dead
            && let Some(s) = &mut self.will_driver
        {
            s.reset(r, fx);
        }

        Ok(())
    }
}

use crate::{character::weapon::WeaponSubType, particle_scene::ParticleScene};
use dnf_protocol::peer::StationaryObjectPacket;
impl Actions {
    /// B130 依原顺序推进各已加载动作。控制席、暂停与武器条件仍在具体动作内检查。
    #[allow(non_snake_case)]
    pub(in crate::jobs) fn onProc_Priest(
        &mut self,
        r: &mut CharacterRuntime,
        weapon: WeaponSubType,
        env: &mut PlayerSkillEnvironment,
        held: &std::collections::BTreeSet<i32>,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
        particles: &mut ParticleScene,
    ) -> Result<()> {
        if let (Some(x), WeaponSubType::Priest(kind)) = (&mut self.exorcist, weapon) {
            x.update(r, env, fx, world, held, kind)?;
        }
        if let Some(physical) = &mut self.physical {
            physical.advance(r, &mut env.modifier, fx, world)?;
        }
        if let Some(s) = &mut self.monk {
            s.advance(r, &mut env.modifier, fx, world)?;
        }
        if let Some(s) = &mut self.smasher {
            s.update(r)?;
        }
        if let Some(s) = &mut self.crusader_attacks {
            s.update(r, world, env, held, fx, particles)?;
        }
        if let Some(cast) = &mut self.crusader_awakening {
            cast.advance(r);
        }
        if let Some(s) = &mut self.apparition {
            s.update(r, fx, world, env, particles)?;
        }
        if let Some(s) = &mut self.will_driver {
            let WeaponSubType::Priest(kind) = weapon else {
                anyhow::bail!("invalid WillDriver job")
            };
            s.attacks.advance(r)?;
            s.update(r, world, env, kind, held)?;
        }
        Ok(())
    }
    /// 94500B 的席位与物件重号检查已经通过。由各自的原模板检查来源、参数宽度、时机与重放。
    pub(in crate::jobs) fn receive_stationary<const N: usize>(
        &mut self,
        r: &mut CharacterRuntime,
        weapon: WeaponSubType,
        modifier: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
        p: StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<bool> {
        use crate::passive_object::{
            exorcist_mastery::{AXE, SCYTHE},
            priest_monk::{CORKSCREW, HURRICANE, SHADOW},
        };
        if matches!(p.index, SCYTHE | AXE) {
            return self
                .exorcist_mastery
                .receive_priest_mastery(r, weapon, modifier, world, p, now);
        }
        if let Some(s) = &mut self.crusader_attacks
            && let Some(accepted) = s.receive_stationary(r, world, modifier, &p)?
        {
            return Ok(accepted);
        }
        if matches!(p.index, evil::GRASP | evil::RISING)
            && let Some(area) = &mut fx.priest_evil
        {
            return area.receive(r, world, p, now);
        }
        if let Some(s) = &mut self.monk
            && let Some(accepted) = s.receive_object(r, modifier, world, &p, now)?
        {
            return Ok(accepted);
        }
        if p.index == physical::WAVE
            && let Some(physical) = &mut self.physical
        {
            return physical.receive(r, modifier, world, fx, p, now);
        }
        if p.index == crusader::awakening::OBJECT
            && let Some(s) = &mut self.crusader_awakening
        {
            return s.receive(r, world, p, now);
        }
        if matches!(p.index, SHADOW | HURRICANE | CORKSCREW)
            && let Some(s) = &mut self.apparition
        {
            return s.receive(r, world, modifier, p, now);
        }
        let Some(skill) = &mut self.will_driver else {
            return Ok(false);
        };
        let WeaponSubType::Priest(kind) = weapon else {
            return Ok(false);
        };
        let Ok(data) = p.data.as_slice().try_into() else {
            return Ok(false);
        };
        let p = dnf_protocol::peer::StationaryObjectPacket {
            owner: p.owner,
            identity: p.identity,
            index: p.index,
            parameter: p.parameter,
            direction: p.direction,
            position: p.position,
            data,
        };
        skill.receive(r, world, modifier, kind, now, p)
    }
}

use crate::character::{action_entry::ActionEntryRequest, skill_use::SkillUseState};

/// 本次入态的同步结果。祝福需交付原受体，不能在持有施法者动作借用时重借角色。
enum Entry {
    Accepted,
    Blessing,
    Common,
}

impl crate::jobs::player::PlayerCharacter {
    /// 只拆借圣职者动作所需资源，祝福的目标交付与普通动作确认仍在角色原入口完成。
    pub(in crate::jobs) fn enter_priest(
        &mut self, entry: &ActionEntryRequest, mut prepared: Option<PreparedCast>,
    ) -> Result<bool> {
        if let Some(p) = &mut prepared {
            p.cast = p.cast.apply(&mut self.runtime, entry.clone())?;
        }
        let weapon = self.weapon();
        let outcome = self.priest_actions.onSetState_Priest(
            &mut self.runtime,
            entry,
            prepared,
            weapon,
            &mut self.skill_environment,
            &mut self.usage,
            &mut self.effects,
            &mut self.objects,
        )?;
        match outcome {
            Entry::Common => Ok(false),
            Entry::Accepted => Ok(true),
            Entry::Blessing => {
                self.enter_blessing(entry.clone(), prepared)?;
                Ok(true)
            }
        }
    }
}

impl Actions {
    /// B134 顺序尝试原驱魔、觉醒、祝福与物理动作，未消费才返回公共入态。
    #[allow(non_snake_case)]
    fn onSetState_Priest(
        &mut self,
        r: &mut CharacterRuntime,
        entry: &ActionEntryRequest,
        prepared: Option<PreparedCast>,
        weapon: WeaponSubType,
        env: &mut PlayerSkillEnvironment,
        usage: &mut SkillUseState,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<Entry> {
        let state = entry.state;
        let resolved = prepared.map(|p| p.cast);
        if let (Some(x), WeaponSubType::Priest(kind)) = (&mut self.exorcist, weapon)
            && x.enter(r, entry.clone(), resolved, env, fx, world, kind)?
        {
        } else if state == monk::awakening::state()
            && let Some(a) = &mut self.monk_awakening
        {
            a.enter(r, entry.clone(), &mut env.modifier, fx, world)?;
        } else if let Some(s) = &mut self.crusader_attacks
            && (s.handles(entry) || resolved.is_some_and(|c| s.casts(c.skill)))
        {
            s.enter(r, entry.clone(), resolved, &mut env.modifier, fx, world)?;
        } else if self.blessings.is_some()
            && (state == CharacterState::for_job(super::PriestState::HealWind)
                || resolved.is_some_and(|c| crusader::Blessings::casts(c.skill)))
        {
            return Ok(Entry::Blessing);
        } else if let Some(cast) = &self.cast
            && let Some(p) = prepared.filter(|p| cast::SPELLS.contains(&p.cast.skill))
        {
            cast.enter(r, p, env, usage, fx, world)?;
        } else if physical::handles(state)
            && let Some(physical) = &mut self.physical
        {
            physical.enter(r, entry.clone(), &mut env.modifier, fx)?;
            if let Some(s) = &mut self.monk {
                s.physical_entry(r, &mut env.modifier)?;
            }
        } else if state == crusader::awakening::state()
            && let Some(cast) = &mut self.crusader_awakening
        {
            cast.enter(r, &mut env.modifier, entry.clone(), fx, world)?;
        } else if monk::handles(state)
            && let Some(s) = &mut self.monk
        {
            s.enter(r, entry.clone(), &mut env.modifier, fx)?;
        } else if let Some(s) = &mut self.apparition
            && (state == monk::apparition::state()
                || resolved.is_some_and(|c| c.skill == monk::apparition::BOXER))
        {
            s.enter(r, entry.clone(), resolved, env, fx, world)?;
        } else if state == will_driver::state()
            && let Some(s) = &mut self.will_driver
        {
            s.enter(r, entry.clone())?;
        } else if state == smasher::state()
            && let Some(s) = &mut self.smasher
        {
            s.enter(r, entry.clone(), &mut env.modifier, fx, world)?;
        } else {
            return Ok(Entry::Common);
        }
        Ok(Entry::Accepted)
    }
    /// 星落打观察席须持有同一状态，成功和拒绝均不得再进入虎袭。
    pub(in crate::jobs) fn bind_home_run(
        &mut self,
        r: &CharacterRuntime,
        action: CharacterState,
        key: u32,
    ) -> Option<bool> {
        if action == GetState(&r.action)
            && action.job::<super::PriestState>() == Some(super::PriestState::HomeRun)
        {
            return Some(self.exorcist.as_mut()?.bind_peer(r, key));
        }
        None
    }
    /// 驱魔抓取可持有多个受体，单体选择依然由星落打优先于虎袭。
    pub(in crate::jobs) fn grab_target(&self, r: &CharacterRuntime) -> Option<u32> {
        self.exorcist
            .as_ref()
            .and_then(|x| x.target())
            .or_else(|| self.smasher.as_ref()?.target(r))
    }
    /// 星落打、无双击和虎袭在各自的试探窗口取接触。
    pub(in crate::jobs) fn probing_grab(&self, r: &CharacterRuntime) -> bool {
        self.exorcist.as_ref().is_some_and(|x| x.probing(r))
            || self.smasher.as_ref().is_some_and(|s| s.trying(r))
    }
    /// 沿用驱魔后续段取得的实际击飞速度，未激活再取虎袭参数。
    pub(in crate::jobs) fn grab_release(&self) -> Option<[i32; 3]> {
        self.exorcist
            .as_ref()
            .and_then(|x| x.release())
            .or_else(|| self.smasher.as_ref().map(|s| s.release_speed()))
    }
    /// 先按驱魔的独立受体起点求位置，再检查虎袭的单目标偏移。
    pub(in crate::jobs) fn grab_position(
        &self,
        r: &CharacterRuntime,
        key: u32,
        origin: [i32; 3],
        height: i32,
    ) -> Option<[i32; 3]> {
        self.exorcist
            .as_ref()
            .and_then(|x| x.position(r, key, origin, height))
            .or_else(|| self.smasher.as_ref()?.follow(r, key, height))
    }

    /// 清除旧房间的待回执与连击；立即确认站立后才解除其余近战抓取。
    pub(in crate::jobs) fn clear_monk(&mut self, r: &CharacterRuntime) -> bool {
        self.exorcist_mastery.clear_reports();
        if let Some(s) = &mut self.monk {
            s.clear_room();
            return monk::handles(GetState(&r.action));
        }
        false
    }
    /// 停止旧房间的虎袭与共享近战，先解除持有再判断当前动作。
    pub(in crate::jobs) fn clear_melee(&mut self, r: &mut CharacterRuntime) -> bool {
        if let Some(smasher) = &mut self.smasher {
            smasher.leave_room(r);
        }
        let state = GetState(&r.action);
        self.physical.is_some() && (physical::handles(state) || state == super::launch().state)
            || self.smasher.is_some() && state == smasher::state()
    }
    /// 天启之珠清空施法者待交付的阶段。各受体的光环独立清理。
    pub(in crate::jobs) fn clear_apocalypse(&mut self, r: &CharacterRuntime) -> bool {
        let Some(cast) = &mut self.crusader_awakening else {
            return false;
        };
        cast.reset();
        GetState(&r.action) == crusader::awakening::state()
    }
    /// 泯灭神击过门立即停止连击并清理本次按键消费。
    pub(in crate::jobs) fn clear_punch(
        &mut self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
    ) -> bool {
        let Some(a) = &mut self.monk_awakening else {
            return false;
        };
        a.reset(env);
        GetState(&r.action) == monk::awakening::state()
    }
    /// 解除范围名单与本房附层，个人恢复仍跟随实际受体。
    pub(in crate::jobs) fn clear_blessings(
        &mut self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> bool {
        let Some(b) = &mut self.blessings else {
            return false;
        };
        b.leave_room(fx);
        GetState(&r.action) == CharacterState::for_job(super::PriestState::HealWind)
            || r.casting
                .is_some_and(|cast| cast.item_style == CastingStyle::Normal && matches!(cast.skill, skill_id::HEAVENLY_MELODY..=skill_id::HEAVENLY_HARMONY
                    | skill_id::GLORY_BLESSING))
    }
    /// 普通换房仅撤销圣职者的非道具读条。
    pub(in crate::jobs) fn casting(&self, r: &CharacterRuntime) -> bool {
        self.cast.is_some()
            && r.casting
                .is_some_and(|c| c.item_style == CastingStyle::Normal && cast::SPELLS.contains(&c.skill))
    }
}

impl Actions {
    /// 只解释已装载的本职业动作。星落打带非负时间，虎袭仅带目标；两者均沿用公共身份拆分。
    pub(in crate::jobs) fn peer_grab_request(
        &self,
        action: CharacterState,
        args: &[i32],
    ) -> Option<[u16; 2]> {
        let key = match (action.job::<super::PriestState>(), args) {
            (Some(super::PriestState::HomeRun), &[1, key, time])
                if self.exorcist.is_some() && time >= 0 =>
            {
                key
            }
            (Some(super::PriestState::Smasher), &[1, key]) if self.smasher.is_some() => key,
            _ => return None,
        };
        Some(crate::character::grab::Grab::target_identity(key))
    }
}

impl Actions {
    /// 状态安装后与下一次输入前共用同一泯灭神击阶段检查。
    pub(in crate::jobs) fn prepare_awakening(
        &self, r: &mut CharacterRuntime, env: &mut PlayerSkillEnvironment,
    ) -> Result<()> {
        if let Some(a) = &self.monk_awakening {
            a.prepare(r, env)?;
        }
        Ok(())
    }

    /// 先恢复当前连段允许位，再检查空斩打等持武器动作。
    pub(in crate::jobs) fn prepare_commands(
        &mut self, r: &mut CharacterRuntime, env: &mut PlayerSkillEnvironment,
    ) -> Result<()> {
        self.prepare_awakening(r, env)?;
        if let Some(physical) = &mut self.physical {
            physical.prepare(r)?;
        }
        Ok(())
    }

    /// 房间清理早于白虎同步，结束动作的确认仍由角色执行。
    pub(in crate::jobs) fn leave_crusader_attack(&mut self, r: &CharacterRuntime) -> bool {
        self.crusader_attacks.as_mut().is_some_and(|attack| attack.exit_room(r))
    }

    /// 普通换房与离开副本按相同顺序释放天启、蓝拳和抓取，各自可请求一次站立。
    pub(in crate::jobs) const SCENE_EXITS: &'static [fn(&mut Self, &mut CharacterRuntime) -> bool] = &[
        |s, r| s.clear_apocalypse(r),
        |s, r| s.clear_monk(r),
        Self::clear_melee,
    ];

    /// 换房不撤销所有技能效果，只有离开副本时才释放角色身上的化身。
    pub(in crate::jobs) fn leave_apparition(
        &mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects, leaving: bool,
    ) -> bool {
        let Some(shadow) = &mut self.apparition else { return false };
        if leaving {
            shadow.clear(r, fx);
            false
        } else {
            shadow.leave_room(r, fx)
        }
    }
}

impl Actions {
    /// 取走意念驱动在本次动作登记的通知，未发动时不创建动作实例。
    pub(in crate::jobs) fn take_driver_notification(&mut self) -> Option<dnf_protocol::peer::SkillEffectPacket<1>> {
        self.will_driver.as_mut()?.notification.take()
    }
}
