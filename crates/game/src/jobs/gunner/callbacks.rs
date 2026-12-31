//! 男女枪手各动作的状态与输入顺序。武器、射击和装弹继续使用原 Gunner 与技能实例。
use super::{Gunner, GunnerState, mechanic::gaebolg::Punch};
use crate::{
    character::{
        StateRequest, StateRequestQueue,
        action_entry::ActionEntryRequest,
        actions::{CommonActionControl, CommonCommandMatches},
        player_skill_environment::PlayerSkillEnvironment,
        runtime::{CharacterRuntime, skill_on::SkillEffects},
        runtime_resources::CharacterResources,
        skill_control::PlayerSkillControl,
        state::CharacterState,
        weapon::WeaponSubType,
    },
    global::{
        object::{GetState, IsMyControlObject},
        skill::GetSkillLevel,
    },
    jobs::{
        BasicJob, at_gunner, camera,
        player::{EffectAnimation, PlayerEffects},
    },
    particle_scene::ParticleScene,
    passive_object::ObjectWorld,
    skill::SkillModifierChain,
    world::CNRDMap,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::StationaryObjectPacket;
use std::collections::BTreeSet;

/// 本帧已采样的按键和判定资料，随机流指向同一角色。没有第二份技能或计时状态。
pub(in crate::jobs) struct InputFrame<'a> {
    pub held: &'a BTreeSet<i32>,
    pub commands: CommonCommandMatches,
    pub elapsed: i32,
    pub position: [i32; 3],
    pub rate: i32,
    pub network: Option<[u16; 2]>,
    pub grow: u8,
    pub now_ms: i32,
    pub g0_active: bool,
    pub common: &'a crate::jobs::common::CommonSkills,
    pub dance_random: Option<(
        std::rc::Rc<std::cell::RefCell<crate::random::SeededRandom>>,
        fn() -> u32,
    )>,
}

/// 每项只有一个存储位置，未装载的转职或性别分支保持为空。
#[derive(Default)]
pub(crate) struct Actions {
    pub(in crate::jobs) tactical: Option<Box<super::spitfire::Tactical>>,
    pub(in crate::jobs) awakening: Option<Box<super::mechanic::awakening::Awakening>>,
    pub(in crate::jobs) random_shoot: Option<super::at_ranger_dance::RandomShoot>,
    pub(crate) desperado: Option<super::ranger_awakening::Desperado>,
    pub(in crate::jobs) ranger_hawk: Option<super::ranger_hawk::RangerHawk>,
    pub(crate) ranger_rapid: Option<super::ranger_rapid::Rapid>,
    pub(crate) at_mechanic: Option<Box<at_gunner::at_mechanic::AtMechanic>>,

    pub(crate) mechanic_air: Option<super::mechanic::air::Air>,
    pub(crate) gseries: Option<Box<super::mechanic::gseries::GSeries>>,
    pub(crate) ordnance: Option<super::ordnance::Ordnance>,
    pub(in crate::jobs) emp_storm: Option<at_gunner::at_spitfire::EmpStorm>,
    pub(in crate::jobs) spitfire_squad: Option<super::spitfire_squad::Squad>,
    pub(in crate::jobs) satellite: Option<super::launcher_satellite::Satellite>,
    pub(in crate::jobs) at_launcher: Option<at_gunner::at_launcher::AncientTrigger>,
    pub(in crate::jobs) heavy: Option<super::heavy::Heavy>,
    pub(in crate::jobs) twin: Option<Box<at_gunner::at_ranger::TwinGunblade>>,
    pub(in crate::jobs) veiled_cut: Option<Box<at_gunner::at_ranger_cut::VeiledCut>>,
    pub(in crate::jobs) punisher: Option<super::punisher::Punisher>,
}
#[allow(non_snake_case)]
impl Actions {
    /// 按角色装载的原顺序建立各动作，保留共用 CHR 和附层下标。按技能等级装载的项仍走刷新入口。
    pub(in crate::jobs) fn load(
        archive: &dnf_pvf::Archive,
        runtime: &mut CharacterRuntime,
        effects: &mut Vec<EffectAnimation>,
        female_gunner: bool,
    ) -> Result<Self> {
        let random_shoot = Some(super::at_ranger_dance::RandomShoot::load(
            archive,
            runtime,
            effects,
            female_gunner,
        )?);
        let desperado = (!female_gunner)
            .then(|| super::ranger_awakening::Desperado::load(archive, runtime, effects))
            .transpose()?;
        let ranger_hawk = Some(super::ranger_hawk::RangerHawk::load(
            archive,
            runtime,
            effects,
            female_gunner,
        )?);
        let tactical = Box::new(super::spitfire::Tactical::load(
            archive,
            runtime,
            female_gunner,
        )?);
        Ok(Self {
            tactical: Some(tactical),
            random_shoot,
            desperado,
            ranger_hawk,
            mechanic_air: Some(super::mechanic::air::Air::load(archive, runtime)?),
            ranger_rapid: Some(super::ranger_rapid::Rapid::load(archive, runtime)?),
            ordnance: Some(super::ordnance::Ordnance::load(
                archive,
                runtime,
                female_gunner,
            )?),
            heavy: Some(super::heavy::Heavy::load(archive, runtime, female_gunner)?),
            punisher: Some(super::punisher::Punisher::load(
                archive,
                runtime,
                effects,
                female_gunner,
            )?),
            ..Self::default()
        })
    }
    /// B79 先验证转换和同号重入。G-0 只在准备段检查实际机体，尚未撤出旧动作。
    pub(in crate::jobs) fn validate_state(
        &self,
        r: &CharacterRuntime,
        request: &StateRequest,
        guns: &Option<Gunner>,
        world: &ObjectWorld,
        female: bool,
        can_start: impl FnOnce() -> bool,
    ) -> Result<Option<i32>> {
        // 先核对阶段再撤旧动作，旧包、错误席位和无机体的 43 不能复位 79。
        if guns.is_some() && request.state == at_gunner::at_mechanic::state() {
            ensure!(
                self.at_mechanic
                    .as_ref()
                    .is_some_and(|a| a.accepts(&request.arguments))
                    && (request.arguments != [0] || can_start()),
                "invalid G0 sequence"
            );
        }
        if guns.is_some() && request.state == at_gunner::at_launcher::state() {
            ensure!(
                self.at_launcher.as_ref().is_some_and(|gun| gun.accepts(
                    r,
                    &request.arguments,
                    world
                )),
                "invalid Ancient Trigger state"
            );
        }
        if let Some(rapid) = &self.ranger_rapid {
            ensure!(
                rapid.accepts(r, request),
                "invalid WalkShoot or MultiHeadShot transition"
            );
        }
        if female && at_gunner::at_ranger::handles(request.state) {
            anyhow::ensure!(
                self.twin.as_ref().is_some_and(|t| t.accepts(r, request)),
                "invalid TwinGunblade transition"
            );
        }
        if let Some(g) = guns {
            if let Some(melee) = &g.melee {
                melee.validate(r, request)?;
            }
            // 723E56、7112B5 未学习、错误参数或同号重入均不得卸掉原动作开关。
            if Punch::handles(request.state) {
                ensure!(
                    self.awakening.is_some() && Punch::accepts(r, request),
                    "invalid GaebolgPunch transition"
                );
            }
        }
        if let Some(dance) = &self.random_shoot
            && dance.handles(request.state)
        {
            ensure!(dance.accepts(r, request), "invalid RandomShoot transition");
        }
        if self.ordnance.is_some()
            && super::ranger_awakening::Desperado::handles(request.state, &request.arguments)
        {
            ensure!(
                self.desperado
                    .as_ref()
                    .is_some_and(|s| s.accepts(r, request)),
                "invalid Desperado transition"
            );
        }
        if let Some(hawk) = &self.ranger_hawk
            && request.state == super::ranger_hawk::double::state()
        {
            ensure!(
                hawk.double
                    .accepts(r, guns.as_ref().context("missing gun")?, request),
                "invalid DoubleGunhawk transition"
            );
        }
        if let Some(hawk) = &self.ranger_hawk
            && hawk.handles(request.state)
        {
            ensure!(hawk.accepts(r, request), "invalid gunner transition");
        }
        if let Some(t) = &self.punisher
            && t.handles(request.state)
        {
            ensure!(t.accepts(r, request), "invalid tread shoot transition");
        }

        // 70CE6D…70CE94 只改写实际动作。后续方向变化由普通攻击入口接收。
        if request.state.job::<GunnerState>() != Some(GunnerState::NormalAttackSkill) {
            return Ok(None);
        }
        ensure!(
            matches!(
                request.arguments.as_slice(),
                [
                    1,
                    super::HEAD_SHOT
                        | super::LIFT_SHOT
                        | super::ranger::TURNING_SHOOT
                        | super::LAUNCHER_CANNON
                        | super::NAPALM
                ] | [0, super::ranger::FAST_SHOOT]
            ),
            "unsupported shooting skill"
        );
        let binding = request.arguments[1];
        ensure!(
            [binding, super::ranger::use_index(binding)]
                .into_iter()
                .all(|id| GetSkillLevel(&r.skills, id) > 0),
            "missing shooting skill"
        );

        Ok(Some(binding))
    }
    /// B122 先保存需要回移的镜头，再解除旧动作。本段离开开关不回收独立的拳。
    pub(in crate::jobs) fn onEndState_Gunner(
        &mut self,
        r: &mut CharacterRuntime,
        request: &StateRequest,
        guns: Option<&Gunner>,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
        camera_return: &mut Option<camera::Return>,
    ) -> Result<()> {
        let state = request.state;
        if let (Some(rapid), Some(gun)) = (&mut self.ranger_rapid, guns) {
            rapid.leave(r, env, fx, gun, state)?;
        }
        if let Some(s) = &mut self.desperado {
            s.leave(r, fx, world, request, &mut env.modifier)?;
        }
        if let Some(gun) = &mut self.at_launcher
            && GetState(&r.action) == at_gunner::at_launcher::state()
            && state != GetState(&r.action)
        {
            if IsMyControlObject(r)
                && let Some(origin) = gun.camera(r, world)
            {
                *camera_return = Some(camera::Return::new(origin, r.resources.now_ms, 200));
            }
            gun.leave(r, world);
        }
        if let Some(h) = &mut self.heavy {
            h.leave(r, request, fx, world)?;
        }
        if let Some(hawk) = &mut self.ranger_hawk {
            hawk.leave(r, fx);
            hawk.double.leave(r, fx);
        }
        if let Some(a) = &mut self.at_mechanic
            && (state == CharacterState::Dead
                || GetState(&r.action) == at_gunner::at_mechanic::state()
                    && state != at_gunner::at_mechanic::state())
        {
            a.leave(fx, world, state == CharacterState::Dead);
        }
        if let Some(s) = &mut self.spitfire_squad {
            s.leave(r, fx);
        }
        if let Some(a) = &mut self.awakening {
            a.transition(GetState(&r.action), state, fx);
        }
        if let Some(o) = &mut self.ordnance {
            o.leave(r, state, env, fx, world)?;
        }
        if let Some(t) = &mut self.punisher {
            t.leave(r, state, fx)?;
        }

        Ok(())
    }
    /// B134 进入顺序与退出不同。只有未接管的状态才交回公共动作，错误沿原入口返回。
    pub(in crate::jobs) fn onSetState_Gunner(
        &mut self,
        r: &mut CharacterRuntime,
        entry: &ActionEntryRequest,
        guns: Option<&Gunner>,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
        particles: &mut ParticleScene,
        weapon: WeaponSubType,
    ) -> Result<bool> {
        let state = entry.state;
        let quality = particles.quality;
        if let Some(t) = &mut self.twin
            && at_gunner::at_ranger::handles(state)
        {
            t.enter(
                r,
                entry.clone(),
                &mut env.modifier,
                fx,
                world,
                guns.context("missing gun")?,
            )?;
        } else if let Some(t) = &mut self.punisher
            && t.handles(state)
        {
            t.enter(
                r,
                entry.clone(),
                &mut env.modifier,
                fx,
                world,
                guns.context("missing gun")?,
                weapon,
                particles,
            )?;
        } else if let Some(dance) = &mut self.random_shoot
            && dance.handles(state)
        {
            dance.enter(
                r,
                entry.clone(),
                &mut env.modifier,
                fx,
                guns.context("missing gun")?,
                quality,
            )?;
        } else if let Some(s) = &mut self.desperado
            && super::ranger_awakening::Desperado::handles(state, &entry.arguments)
        {
            s.enter(
                r,
                entry.clone(),
                &mut env.modifier,
                fx,
                guns.context("missing gun")?,
            )?;
        } else if let Some(hawk) = &mut self.ranger_hawk
            && state == super::ranger_hawk::double::state()
        {
            hawk.double.enter(
                r,
                entry.clone(),
                &mut env.modifier,
                fx,
                guns.context("missing gun")?,
                world,
                quality as usize,
            )?;
        } else if let Some(hawk) = &mut self.ranger_hawk
            && hawk.handles(state)
        {
            hawk.enter(r, entry.clone(), &mut env.modifier, fx)?;
        } else if let Some(s) = &mut self.satellite
            && super::launcher_satellite::handles(r, entry)
        {
            s.enter(r, entry.clone(), env, fx, world)?;
        } else if let Some(h) = &mut self.heavy
            && h.casts_uranium(r, entry)
        {
            h.cast_uranium(r, entry.clone(), &mut env.modifier, world)?;
        } else if let Some(gun) = &mut self.at_launcher
            && state == at_gunner::at_launcher::state()
        {
            gun.enter(r, entry.clone(), &mut env.modifier, world)?;
        } else if let Some(h) = &mut self.heavy
            && h.handles(entry)
        {
            h.enter(r, entry.clone(), &mut env.modifier, fx, world)?;
        } else if let Some(s) = &mut self.spitfire_squad
            && s.enter(
                r,
                entry.clone(),
                &mut env.modifier,
                fx,
                guns.context("missing gun")?,
                world,
            )?
        {
        } else if let Some(t) = &mut self.tactical
            && t.enter(r, entry.clone(), env, world, fx, quality)?
        {
        } else if let Some(a) = &mut self.at_mechanic
            && state == at_gunner::at_mechanic::state()
        {
            a.enter(r, entry.clone(), env, fx)?;
        } else if let Some(a) = &mut self.awakening
            && Punch::handles(entry.state)
        {
            a.punch.onSetState_GaebolgPunch(r, entry.clone(), fx)?;
        } else if let Some(g) = &mut self.gseries
            && g.enter(r, entry.clone(), env, world)?
        {
        } else if let Some(air) = &mut self.mechanic_air
            && air.enter(r, entry.clone(), env, world)?
        {
        } else if let Some(o) = &mut self.ordnance
            && o.enter(r, entry.clone(), env, fx, world)?
        {
        } else if let Some(emp) = &mut self.emp_storm
            && emp.enter(r, entry, env, world)?
        {
        } else if let (Some(rapid), Some(gun)) = (&mut self.ranger_rapid, guns)
            && rapid.handles(entry)
        {
            rapid.enter(r, entry.clone(), &mut env.modifier, fx, world, gun)?;
        } else if super::ammo::handles(r, entry) {
            super::ammo::cast(r, entry.clone(), env)?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }
    /// B130 物件更新前按原次序推进。发射方专属逻辑仍由动作内的 B132 控制门决定。
    pub(in crate::jobs) fn onProc_Gunner(
        &mut self,
        r: &mut CharacterRuntime,
        guns: &mut Option<Gunner>,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
        particles: &mut ParticleScene,
        held: &BTreeSet<i32>,
        map: Option<&CNRDMap>,
    ) -> Result<()> {
        let quality = particles.quality;
        if let (Some(s), Some(gun)) = (&mut self.desperado, guns.as_ref()) {
            s.advance(r, world, fx, env, gun, map)?;
        }
        if let Some(gunner) = guns.as_mut() {
            gunner.sample_napalm(r, env, held);
            gunner.update(r, world, fx, &mut env.modifier, particles.frame())?;
        }
        if let Some(t) = &mut self.twin {
            t.advance(
                r,
                fx,
                world,
                &mut env.modifier,
                particles.frame().local_owner,
                guns.as_ref().context("missing gun")?,
            )?;
        }
        if let (Some(rapid), Some(gun)) = (&mut self.ranger_rapid, guns.as_ref()) {
            rapid.advance(r, world, fx, &mut env.modifier, gun)?;
        }
        if let Some(gun) = &mut self.at_launcher {
            gun.advance(r, world, map);
        }
        if let Some(h) = &mut self.heavy {
            h.advance(r, &mut env.modifier, fx, world, held, particles)?;
        }
        if let (Some(dance), Some(gun)) = (&mut self.random_shoot, guns.as_ref()) {
            dance.advance(r, world, &mut env.modifier, gun, quality)?;
        }
        if let Some(hawk) = &mut self.ranger_hawk {
            hawk.advance(r, &mut env.modifier, fx, world)?;
            if let Some(gun) = guns.as_ref() {
                hawk.double
                    .advance(r, &mut env.modifier, world, gun, quality as usize)?;
            }
        }
        if let Some(s) = &mut self.spitfire_squad {
            s.advance(
                r,
                &mut env.modifier,
                world,
                particles,
                fx,
                guns.as_ref().context("missing gun")?,
            )?;
        }
        if let Some(a) = &mut self.at_mechanic {
            a.advance(r, &mut env.modifier, world, fx, held, map)?;
        }
        if let Some(a) = &mut self.awakening {
            a.punch.onProc_GaebolgPunch(r, &mut env.modifier, world)?;
        }
        if let Some(o) = &mut self.ordnance {
            let down = o
                .mechanic
                .keys
                .isDownSkillLastKey(&env.bindings, held, &r.resources);
            o.advance(r, &mut env.modifier, world, down, fx)?;
        }
        if let Some(t) = &mut self.punisher {
            t.advance(
                r,
                &mut env.modifier,
                world,
                map,
                guns.as_ref().context("missing gun")?,
                self.veiled_cut.as_deref_mut(),
            )?;
        }
        if let Some(g) = &mut self.gseries {
            g.advance(r, &mut env.modifier, world)?;
        }

        Ok(())
    }
    /// B144、B146 逐项短路。共用实际输入和队列，只有上一个检查未发动才继续。
    pub(in crate::jobs) fn process(
        &mut self,
        j: BasicJob,
        control: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        guns: &mut Option<Gunner>,
        resources: &mut CharacterResources,
        skill_effects: &SkillEffects,
        world: &mut ObjectWorld,
        frame: InputFrame<'_>,
    ) -> Result<bool> {
        let InputFrame {
            held,
            commands,
            elapsed,
            position,
            rate,
            network,
            grow,
            now_ms,
            g0_active,
            common,
            dance_random,
        } = frame;
        let basic_attack = commands.attack;
        if let Some(t) = &mut self.twin
            && t.process(
                control,
                input,
                queue,
                held,
                resources,
                commands,
                common.active(100),
            )?
        {
            return Ok(true);
        }
        // 7215CA…721FA1 近身技与射击先于 7224F8 的重火器、机器人和弹药查询。
        if j.process(control, input, queue, basic_attack)? {
            return Ok(true);
        }
        if let (Some(rapid), Some(gun)) = (&mut self.ranger_rapid, guns.as_ref())
            && rapid.process(control, input, queue, resources, gun, commands)?
        {
            return Ok(true);
        }
        if let (Some(dance), Some((rng, mut clock))) = (&mut self.random_shoot, dance_random)
            && dance.process(
                control,
                input,
                queue,
                commands,
                elapsed,
                resources,
                rate,
                || crate::random::next_time_random(None, &mut rng.borrow_mut(), &mut clock),
            )?
        {
            return Ok(true);
        }
        if self.desperado.is_some()
            && super::ranger_awakening::process(control, input, queue, resources.gunner_weapon)?
        {
            return Ok(true);
        }
        if let Some(hawk) = &mut self.ranger_hawk
            && (hawk.process(control, input, queue)?
                || hawk
                    .double
                    .process(control, input, queue, resources, basic_attack)?)
        {
            return Ok(true);
        }
        if let Some(g) = guns.as_mut()
            && (g.process_napalm(control, input, queue)?
                || g.process_cannon(control, input, queue, held, resources, network)?)
        {
            return Ok(true);
        }
        if let Some(h) = &mut self.heavy
            && h.process(control, input, queue, held, resources)?
        {
            return Ok(true);
        }
        if let Some(s) = &mut self.spitfire_squad
            && s.process(control, input, queue, world)?
        {
            return Ok(true);
        }
        if let Some(o) = &mut self.ordnance
            && o.process(control, input, queue, resources, skill_effects, elapsed)?
        {
            return Ok(true);
        }
        if let Some(h) = &self.heavy
            && h.process_uranium(control, input, queue)?
        {
            return Ok(true);
        }
        if self.satellite.is_some() && super::launcher_satellite::process(control, input, queue)? {
            return Ok(true);
        }
        if let Some(t) = &mut self.tactical
            && t.process(control, input, queue, commands)?
        {
            return Ok(true);
        }
        if let Some(g) = &mut self.gseries
            && g.process(control, input, queue, now_ms, position, world)?
        {
            return Ok(true);
        }
        if self.mechanic_air.is_some() && super::mechanic::air::process(control, input, queue)? {
            return Ok(true);
        }
        if self.at_mechanic.is_some()
            && grow == 3
            && at_gunner::at_mechanic::AtMechanic::process(control, input, queue, g0_active)?
        {
            return Ok(true);
        }
        if self.awakening.is_some()
            && Punch::checkExecutableSkill_GaebolgPunch(control, input, queue)?
        {
            return Ok(true);
        }
        if super::ammo::process(control, input, queue)? {
            return Ok(true);
        }
        if let Some(gun) = &self.at_launcher
            && grow == 2
            && gun.process(control, input, queue, basic_attack, world, resources.now_ms)?
        {
            return Ok(true);
        }
        Ok(self.emp_storm.is_some()
            && grow == 4
            && at_gunner::at_spitfire::process(control, input, queue)?)
    }

    /// B51、B72 过房与退出副本共用 G 系列、装弹和空投复位。跨房库存由原装弹实例决定。
    pub(in crate::jobs) fn reset_ordnance(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        leaving: bool,
    ) {
        let Some(o) = &mut self.ordnance else { return };
        if !leaving {
            if let Some(s) = &mut self.satellite {
                s.reset(r);
            }
            super::ammo::detach(fx);
        }
        if let Some(g) = &mut self.gseries {
            g.clear(r);
        }
        o.reset(r, leaving);
        if let Some(air) = &mut self.mechanic_air {
            air.reset();
        }
        if !leaving && let Some(emp) = &mut self.emp_storm {
            emp.clear();
        }
    }
    /// 51F313 → 704D00 → 4BDD8A 以状态零入场，28 转成的普攻也须退出。
    pub(in crate::jobs) fn needs_room_exit(&self, r: &CharacterRuntime) -> bool {
        if matches!(
            GetState(&r.action),
            CharacterState::JobSpecific(_)
                | CharacterState::Buff
                | CharacterState::NormalAttack
                | CharacterState::DashAttack
                | CharacterState::JumpAttack
        ) {
            return true;
        }
        use super::{
            ammo,
            mechanic::{air, commands, gseries},
            ordnance, spitfire,
        };
        r.casting.is_some_and(|c| {
            c.item_style == crate::character::state::CastingStyle::Normal.native_code()
                && match c.skill {
                    super::launcher_satellite::LASER => self.satellite.is_some(),
                    at_gunner::at_spitfire::EMP => self.emp_storm.is_some(),
                    super::mechanic::robots::RX78
                    | air::AIR
                    | air::SPARROW
                    | spitfire::FLASH
                    | spitfire::C4
                    | spitfire::NIEL
                    | gseries::CORONA
                    | gseries::THUNDER
                    | gseries::RAPTOR => true,
                    id => {
                        ammo::AMMUNITION.contains(&id)
                            || ordnance::GRENADE_SKILLS.contains(&id)
                            || commands::SKILLS.contains(&id)
                    }
                }
        })
    }
    /// B112 职业定点创建。控制席编号由外层核对，每个已识别的工厂直接返回接收结果。
    pub(in crate::jobs) fn receive_stationary<const N: usize>(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        p: StationaryObjectPacket<N>,
        now: i32,
        quality: usize,
    ) -> Result<bool> {
        if p.index == super::ranger_hawk::double::INDEX
            && let Some(hawk) = &mut self.ranger_hawk
        {
            return hawk.double.receive(r, modifier, world, p, now, quality);
        }
        if matches!(p.index, 22273..=22277)
            && let Some(t) = &mut self.twin
        {
            return t.receive(r, modifier, world, p, now);
        }
        if matches!(p.index, 22263..=22268)
            && let Some(cut) = &mut self.veiled_cut
        {
            return cut.receive(r, modifier, world, p, now);
        }
        if let Some(t) = &mut self.tactical
            && let Some(accepted) = t.receive(r, modifier, world, &p, now)?
        {
            return Ok(accepted);
        }
        if matches!(p.index, 22269 | 22271 | 22272)
            && let Some(a) = &mut self.at_mechanic
        {
            return a.receive(r, modifier, world, fx, p, now);
        }
        if p.index == dnf_protocol::peer::GAEBOLG_PUNCH
            && let Some(a) = &mut self.awakening
        {
            return a.punch.receive(r, modifier, world, &p, now);
        }

        Ok(false)
    }
}

#[allow(non_snake_case)]
impl crate::jobs::player::PlayerCharacter {
    /// B48、B110 单字节通知只进入本职业的当前技能。由原接收方法判定控制席和可接受的参数。
    pub(in crate::jobs) fn onChangeSkillEffect_Gunner(
        &mut self,
        p: dnf_protocol::peer::SkillEffectPacket<1>,
    ) -> Result<bool> {
        if i32::from(p.skill) == at_gunner::at_ranger::ID
            && let Some(t) = &mut self.gunner_actions.twin
        {
            return t.receive_effect(&self.runtime, p);
        }
        if crate::global::object::getJob(&self.skill_environment) == 5
            && i32::from(p.skill) == super::at_launcher_overheat::OVERHEAT
        {
            return Ok(self.receive_overheat_effect(p));
        }
        if let Some(h) = &mut self.gunner_actions.heavy {
            if IsMyControlObject(&self.runtime)
                || self.runtime.hp.dead
                || Some(p.identity) != self.runtime.network_identity
                || i32::from(p.skill) != super::heavy::GATLING
            {
                return Ok(false);
            }
            return h.receive_direction(&mut self.runtime, &mut self.effects, p.data[0]);
        }
        Ok(false)
    }
}
