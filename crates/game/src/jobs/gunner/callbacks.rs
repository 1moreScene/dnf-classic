//! 男女枪手各动作的状态与输入顺序。武器、射击和装弹继续使用原 Gunner 与技能实例。
use crate::character::state::CastingStyle;
use crate::jobs::constants::job;
use crate::jobs::constants::at_gunner as at_skill_id;
use super::{Gunner, GunnerState, mechanic::gaebolg::Punch};

impl Gunner {
    /// 只有男枪手的反击才由主体携带致死效果，弹体保留自己的发射参数。
    pub(in crate::jobs) fn counter_effect(&self,r:&CharacterRuntime,env:&PlayerSkillEnvironment)
        ->Option<&std::sync::Arc<crate::passive_object::EffectClip>> {
        (getJob(env)==job::GUNNER &&
            GetState(&r.action).job::<GunnerState>()==Some(GunnerState::CounterShoot))
            .then_some(&self.sudden_death)
    }

    /// 拔枪霸体在换动作前一律解除，连续普攻保留发射准备。
    pub(in crate::jobs) fn leave_cannon_draw(
        &mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects, next: CharacterState,
    ) -> Result<()> {
        self.end_cannon_draw(r)?;
        if next != CharacterState::NormalAttack {
            self.cancel_cannon(fx);
        }
        Ok(())
    }
}
use crate::{
    character::{
        StateRequest, StateRequestQueue,
        action_entry::ActionEntryRequest,
        actions::{CommonActionControl, CommonCommandMatches},
        player_skill_environment::PlayerSkillEnvironment,
        runtime::{CharacterRuntime, skill_on::SkillEffects},
        runtime_resources::CharacterResources,
        skill_control::PlayerSkillControl,
        casting::Casting,
        state::{CastingPhase, CharacterState},
        weapon::WeaponSubType,
    },
    global::{
        object::{GetState, IsAiCharacter, IsMyControlObject, getGrowType, getJob},
        skill::GetSkillLevel,
    },
    jobs::{
        BasicJob, at_gunner, camera,
        player::{EffectAnimation, PlayerEffects},
    },
    particle_scene::ParticleScene,
    passive_object::{ObjectWorld, TWIN_BLADE, TWIN_JUMP_GUN},
    skill::SkillModifierChain,
    world::CNRDMap,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{G0_BODY, G0_LASER, G0_MISSILE, StationaryObjectPacket};
use std::collections::BTreeSet;

/// 本帧已采样的按键和判定资料，随机流指向同一角色。没有第二份技能或计时状态。
pub(in crate::jobs) struct InputFrame<'a> {
    pub held: &'a BTreeSet<i32>,
    pub commands: CommonCommandMatches,
    pub elapsed: i32,
    pub position: [i32; 3],
    pub rate: i32,
    pub network: Option<[u16; 2]>,
    pub now_ms: i32,
    pub context: SkillInputContext,
    pub common: &'a crate::jobs::common::CommonSkills,
}

/// 在技能管理器被可变借用前取得的枪手职业资料，按键匹配与使用仍由原执行器仲裁。
pub(in crate::jobs) struct SkillInputContext {
    grow: u8,
    g0_active: Option<bool>,
    dance_random: Option<(
        std::rc::Rc<std::cell::RefCell<crate::random::SeededRandom>>,
        fn() -> u32,
    )>,
}

/// 每项只有一个存储位置，未装载的转职或性别分支保持为空。
#[derive(Default)]
pub(crate) struct Actions {
    /// 5D4ED0 同一抓取在角色受体上的首次原点和解抓参数，受体消失或离场时撤销。
    pub(super) hold: Option<(crate::character::grab::Grab, [i32; 3])>,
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
    /// 保留原来的随机流、时钟和主机体查询时点，角色帧只传入一次采样结果。
    pub(in crate::jobs) fn skill_input_context(&self, r: &CharacterRuntime, w: &ObjectWorld) -> SkillInputContext {
        SkillInputContext {
            grow: getGrowType(&r.attributes),
            dance_random: self.random_shoot.as_ref().map(|_| (r.damage.random.clone(), r.damage.clock)),
            g0_active: self.g0_input_enabled(r, w),
        }
    }

    /// 撤销原动作之后、提交新动作之前处理枪手状态对已登记物件的影响。
    pub(in crate::jobs) fn before_enter_state(
        &self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        world: &mut ObjectWorld,
        request: &StateRequest,
    ) -> Result<()> {
        self.start_g0(r, env, world, request)
    }

    /// 公共指令仲裁前依次更新登炮、重火器、双鹰与狙击窗口。开放窗口不提前消费按键。
    pub(in crate::jobs) fn prepare_commands(
        &self,
        r: &mut CharacterRuntime,
        objects: &ObjectWorld,
    ) -> Result<()> {
        if let Some(gun) = &self.at_launcher {
            gun.prepare(r)?;
        }
        if let Some(heavy) = &self.heavy {
            heavy.prepare_commands(r)?;
        }
        if let Some(hawk) = &self.ranger_hawk {
            hawk.double.prepare_commands(r)?;
        }
        // 瞄准间隔刚到时就同步开放 X、Z 和 78，避免仲裁后才开窗而丢失按下沿。
        if let Some(tactical) = &self.tactical {
            tactical.prepare_input(r, objects)?;
        }
        Ok(())
    }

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

    /// 远端重入之前先确认登炮退出坐标，再准备踏射、钉刺射与枪手近战的落点。
    pub(in crate::jobs) fn prepare_movement(
        &mut self, r: &CharacterRuntime, request: &StateRequest, guns: Option<&mut Gunner>,
        world: &ObjectWorld, map: &CNRDMap, modifier: &mut SkillModifierChain,
    ) {
        if let Some(gun) = &mut self.at_launcher {
            gun.check_exit(r, map);
        }
        if let Some(t) = &mut self.punisher {
            t.prepare_shot(r, world, Some(map), request);
        }
        if let Some(melee) = guns.and_then(|g| g.melee.as_mut()) {
            melee.prepare(r, request, modifier, map, world);
        }
    }

    /// B79 先验证转换和同号重入。G-0 只在准备段检查实际机体，尚未撤出旧动作。
    pub(in crate::jobs) fn validate_state(
        &self,
        r: &CharacterRuntime,
        request: &StateRequest,
        guns: Option<&Gunner>,
        world: &ObjectWorld,
        female: bool,
    ) -> Result<Option<i32>> {
        // 先核对阶段再撤旧动作，旧包、错误席位和无机体的 43 不能复位 79。
        if guns.is_some() && request.state == at_gunner::at_mechanic::state() {
            ensure!(
                self.at_mechanic
                    .as_ref()
                    .is_some_and(|a| a.accepts(&request.arguments))
                    && (request.arguments != [at_gunner::at_mechanic::CAST] || self.can_start_g0(r, world)),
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
                    .accepts(r, guns.context("missing gun")?, request),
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
                    super::shooting::FINAL_SHOT,
                    super::HEAD_SHOT
                        | super::LIFT_SHOT
                        | super::ranger::TURNING_SHOOT
                        | super::LAUNCHER_CANNON
                        | super::NAPALM
                ] | [super::shooting::NORMAL_SHOT, super::ranger::FAST_SHOOT]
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
        prepared: Option<crate::character::casting::PreparedCast>,
    ) -> Result<bool> {
        if let Some(prepared) = prepared {
            self.onSetState_Casting(r, entry.clone(), prepared, env, fx, world, particles.quality)?;
            return Ok(true);
        }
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
            && t.enter(r, entry.clone(), env)?
        {
        } else if let Some(a) = &mut self.at_mechanic
            && state == at_gunner::at_mechanic::state()
        {
            a.enter(r, entry.clone(), env, fx)?;
        } else if let Some(a) = &mut self.awakening
            && Punch::handles(entry.state)
        {
            a.punch.onSetState_GaebolgPunch(r, entry.clone(), fx)?;
        } else if let Some(o) = &mut self.ordnance
            && o.enter(r, entry.clone(), env, fx, world)?
        {
        } else if let (Some(rapid), Some(gun)) = (&mut self.ranger_rapid, guns)
            && rapid.handles(entry)
        {
            rapid.enter(r, entry.clone(), &mut env.modifier, fx, world, gun)?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }
    /// B130 物件更新前按原次序推进。发射方专属逻辑仍由动作内的 B132 控制门决定。
    pub(in crate::jobs) fn onProc_Gunner(
        &mut self,
        r: &mut CharacterRuntime,
        mut guns: Option<&mut Gunner>,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
        particles: &mut ParticleScene,
        held: &BTreeSet<i32>,
        map: Option<&CNRDMap>,
    ) -> Result<()> {
        let quality = particles.quality;
        if let (Some(s), Some(gun)) = (&mut self.desperado, guns.as_deref()) {
            s.advance(r, world, fx, env, gun, map)?;
        }
        if let Some(gunner) = guns.as_deref_mut() {
            gunner.sample_napalm(r, env, held);
            gunner.update(r, world, fx, &mut env.modifier, particles.frame())?;
        }
        let guns = guns.as_deref();
        if let Some(t) = &mut self.twin {
            t.advance(
                r,
                fx,
                world,
                &mut env.modifier,
                particles.frame().local_owner,
                guns.context("missing gun")?,
            )?;
        }
        if let (Some(rapid), Some(gun)) = (&mut self.ranger_rapid, guns) {
            rapid.advance(r, world, fx, &mut env.modifier, gun)?;
        }
        if let Some(gun) = &mut self.at_launcher {
            gun.advance(r, world, map);
        }
        if let Some(h) = &mut self.heavy {
            h.advance(r, &mut env.modifier, fx, world, held, particles)?;
        }
        if let (Some(dance), Some(gun)) = (&mut self.random_shoot, guns) {
            dance.advance(r, world, &mut env.modifier, gun, quality)?;
        }
        if let Some(hawk) = &mut self.ranger_hawk {
            hawk.advance(r, &mut env.modifier, fx, world)?;
            if let Some(gun) = guns {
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
                guns.context("missing gun")?,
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
                guns.context("missing gun")?,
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
        guns: Option<&mut Gunner>,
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
            now_ms,
            common,
            context: SkillInputContext { grow, g0_active, dance_random },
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
                common.active(at_skill_id::TWIN_GUN_BLADE),
            )?
        {
            return Ok(true);
        }
        // 7215CA…721FA1 近身技与射击先于 7224F8 的重火器、机器人和弹药查询。
        if j.process(control, input, queue, basic_attack)? {
            return Ok(true);
        }
        if let (Some(rapid), Some(gun)) = (&mut self.ranger_rapid, guns.as_deref())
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
        if let Some(g) = guns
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
        if let Some(active) = g0_active
            && at_gunner::at_mechanic::AtMechanic::process(control, input, queue, active)?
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
            && grow == job::gunner::LAUNCHER
            && gun.process(control, input, queue, basic_attack, world, resources.now_ms)?
        {
            return Ok(true);
        }
        Ok(self.emp_storm.is_some()
            && grow == job::gunner::SPITFIRE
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
        self.hold = None;
    }
    /// 51F313 → 704D00 → 4BDD8A 以状态零入场，28 转成的普攻也须退出。
    fn needs_room_exit(&self, r: &CharacterRuntime) -> bool {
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
            c.item_style == CastingStyle::Normal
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
        if matches!(u32::from(p.index), TWIN_BLADE..=TWIN_JUMP_GUN)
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
        if matches!(p.index, G0_BODY | G0_MISSILE | G0_LASER)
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
impl Actions {
    /// B48、B110 单字节通知只进入本职业的当前技能。由原接收方法判定控制席和可接受的参数。
    pub(in crate::jobs) fn onChangeSkillEffect_Gunner(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        job: BasicJob,
        p: dnf_protocol::peer::SkillEffectPacket<1>,
    ) -> Result<bool> {
        if i32::from(p.skill) == at_gunner::at_ranger::ID
            && let Some(t) = &mut self.twin
        {
            return t.receive_effect(r, p);
        }
        if job == BasicJob::AtGunner && i32::from(p.skill) == super::at_launcher_overheat::OVERHEAT
        {
            return Ok(super::at_launcher_overheat::receive_overheat_effect(r, p));
        }
        if let Some(h) = &mut self.heavy {
            if IsMyControlObject(r)
                || r.hp.dead
                || Some(p.identity) != r.network_identity
                || i32::from(p.skill) != super::heavy::GATLING
            {
                return Ok(false);
            }
            return h.receive_direction(r, fx, p.data[0]);
        }
        Ok(false)
    }
}

#[allow(non_snake_case)]
impl Actions {
    /// 物件更新之前记录刺弹分离键，按既有摄影机读取卫星视口，再结算反坦克炮的延时爆炸。
    pub(in crate::jobs) fn before_objects(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        env: &mut PlayerSkillEnvironment,
        held: &BTreeSet<i32>,
        now: i32,
        screen_origin_y: impl FnOnce() -> Option<i32>,
    ) -> Result<()> {
        if let Some(h) = &self.heavy {
            h.update_stinger_input(r, &env.bindings, held, w);
        }
        if let Some(s) = &mut self.satellite {
            s.advance_marks(now)?;
            w.screen_origin_y = screen_origin_y();
        }
        if self.heavy.is_some() {
            w.advance_steyr(r, &mut env.modifier)?;
        }
        Ok(())
    }

    /// 拳的反馈先于 EMP 的视角更新，控制席和 APC 的判断沿用各自入口。
    pub(in crate::jobs) fn object_feedback(
        &self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        now: i32,
        env: &PlayerSkillEnvironment,
    ) {
        let local=IsMyControlObject(r) && !IsAiCharacter(env);
        if getJob(env)==job::AT_GUNNER {
            w.g0_feedback(fx,now,local);
        }
        if let Some(a) = &self.awakening {
            a.feedback(fx, w, now, local);
        }
        if self.emp_storm.is_some() && IsMyControlObject(r) {
            for object in &mut w.instances {
                object.emp_zoom(fx, now);
            }
        }
    }

    /// 48F8FF 当前瞄准按原 G-0、远古粒子炮、战术技能的先后返回；离开时再用公共回移。
    pub(in crate::jobs) fn camera(
        &self,
        r: &CharacterRuntime,
        w: &ObjectWorld,
    ) -> Option<[i32; 3]> {
        self.at_mechanic
            .as_ref()
            .and_then(|a| a.camera())
            .or_else(|| self.at_launcher.as_ref()?.camera(r, w))
            .or_else(|| self.tactical.as_ref()?.focus())
    }

    /// 退出场景时只有卫星、反坦克炮、机体和原本清理的觉醒离场，不引入新的站立通知。
    pub(in crate::jobs) fn leave_scene(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) {
        if let Some(s) = &mut self.satellite {
            s.leave(r, fx, false);
            s.reset(r);
        }
        if let Some(h) = &mut self.heavy {
            h.clear_steyr();
        }
        if let Some(a) = &mut self.at_mechanic {
            a.leave(fx, w, true);
        }
        if let Some(dance) = &mut self.random_shoot {
            dance.leave(r, CharacterState::Standing, fx);
        }
        if let Some(a) = &mut self.awakening {
            a.reset(fx);
        }
    }

    /// 换房先清反坦克炮瞄准，再撤加农炮拔枪霸体，只有原射击动作要求立即站立。
    pub(in crate::jobs) fn clear_cannon(
        &mut self,
        gun: Option<&mut Gunner>,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<bool> {
        if let Some(h) = &mut self.heavy {
            h.clear_steyr();
        }
        let Some(g) = gun else { return Ok(false) };
        g.end_cannon_draw(r)?;
        Ok(g.cancel_cannon(fx) && GetState(&r.action) == CharacterState::NormalAttack)
    }

    /// 换房时原地撤销 G-0 与远古粒子炮后，移动射击退出才交还公共站立入口。
    pub(in crate::jobs) fn clear_mobile_weapons(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> bool {
        if let Some(a) = &mut self.at_mechanic {
            a.leave(fx, w, true);
        }
        if let Some(gun) = &mut self.at_launcher {
            gun.leave(r, w);
        }
        if let Some(rapid) = &mut self.ranger_rapid
            && rapid.active()
        {
            rapid.notification = None;
            return true;
        }
        false
    }

    /// 换房末段只在原装配入口存在时清空登记，旧动作在同一时点检查是否需要站立。
    pub(in crate::jobs) fn onEndMap_Gunner(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> bool {
        if self.ordnance.is_none() {
            return false;
        }
        self.reset_ordnance(r, fx, false);
        self.needs_room_exit(r)
    }

    /// 70C423、70C60D 先处理换段附层和准星，真正退出时才回移镜头并结算控制席弹药冷却。
    pub(in crate::jobs) fn leave_state(
        &mut self, r: &mut CharacterRuntime, env: &mut PlayerSkillEnvironment,
        world: &mut ObjectWorld, fx: &mut PlayerEffects, state: CharacterState,
        next: Option<&Casting>, camera: &mut Option<camera::Return>,
    ) -> Result<()> {
        self.leave_throw_and_shoot(r, env, world, fx, state)?;
        self.leave_equipment(r, fx, state, next);
        if let Some(h) = &self.heavy {
            h.leave_uranium(r, next);
        }
        if r.casting.is_some() && next.is_none() {
            self.leave_cast(r, fx, world, camera, env)?;
        }
        Ok(())
    }

    /// 先决定是否中断 C4 投掷，再清理乱射。施法附层保留到圣职者对应的退出时点之后。
    fn leave_throw_and_shoot(
        &mut self, r: &mut CharacterRuntime, env: &mut PlayerSkillEnvironment,
        world: &mut ObjectWorld, fx: &mut PlayerEffects, next: CharacterState,
    ) -> Result<()> {
        if let Some(tactical) = &mut self.tactical {
            tactical.transition(r, env, world, fx, next)?;
        }
        if let Some(dance) = &mut self.random_shoot {
            dance.leave(r, next, fx);
        }
        Ok(())
    }

    /// 双枪疾射切入跑动先建跑动层，同状态重入也要按本次动作刷新可用位。
    pub(in crate::jobs) fn refresh_twin(
        &self, r: &mut CharacterRuntime, fx: &mut PlayerEffects, state: CharacterState,
    ) -> Result<()> {
        if let Some(twin) = &self.twin {
            if state == CharacterState::Running {
                twin.running(r, fx)?;
            }
            twin.refresh(r)?;
        }
        Ok(())
    }

    /// 离开动作先撤附层，再依次处理卫星出手与双枪动作，保持与公共施法检查的先后。
    fn leave_equipment(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        state: CharacterState,
        next: Option<&Casting>,
    ) {
        if self.punisher.is_some() {
            super::ammo::detach(fx);
        }
        if let Some(s) = &mut self.satellite {
            let releasing = next.is_some_and(|c| c.phase == CastingPhase::Casting);
            s.leave(r, fx, releasing);
        }
        if let Some(t) = &mut self.twin {
            t.leave(r, fx, state);
        }
        super::ranger::detach(fx, state);
    }

    /// 退出旧施法保留战术视角回移，解除 EMP 与引爆准备阶段的瞄准，继续交给公共施法确认。
    fn leave_cast(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        camera_return: &mut Option<camera::Return>,
        env: &mut PlayerSkillEnvironment,
    ) -> Result<()> {
        if let Some(t) = &mut self.tactical
            && let Some(pos) = t.leave(r, fx, w)?
        {
            *camera_return = Some(camera::Return::new(pos, r.resources.now_ms, 300));
        }
        if let Some(emp) = &mut self.emp_storm {
            emp.clear();
        }
        if r.casting.is_some_and(|c| {
                c.item_style == CastingStyle::Normal && c.skill == super::mechanic::commands::DETONATION
                    && c.phase == crate::character::state::CastingPhase::Preparing
            })
        {
            r.drop_target_cursor();
        }
        super::ammo::leave(r, env)
    }
}

/// 进入下一项之前角色必须已经完成上一次复位；不能先计算全部布尔值再统一切换。
type RoomExit = fn(
    &mut Actions,
    Option<&mut Gunner>,
    &mut CharacterRuntime,
    &mut PlayerSkillEnvironment,
    &mut ObjectWorld,
    &mut PlayerEffects,
) -> Result<bool>;

impl Actions {
    /// 旧场景投掷、射击与手持武器按原顺序退出。装填状态稍后由 onEndMap_Gunner 处理。
    pub(in crate::jobs) const ROOM_EXITS: &'static [RoomExit] = &[
        |s, _, r, _, _, _| Ok(s.spitfire_squad.as_mut().is_some_and(|squad| squad.clear_room(r))),
        |s, _, r, env, world, _| match &mut s.tactical {
            Some(tactical) => tactical.clear_room(r, env, world),
            None => Ok(false),
        },
        |s, gun, r, _, _, fx| s.clear_cannon(gun, r, fx),
        |_, gun, _, _, _, _| Ok(gun.is_some_and(Gunner::reset_napalm)),
        |_, gun, r, _, _, _| Ok(gun.and_then(|g| g.melee.as_mut()).is_some_and(|m| m.leave_room(r))),
        |s, _, r, _, _, _| Ok(s.heavy.as_mut().is_some_and(|heavy| heavy.clear_room(r))),
        |s, _, r, _, world, fx| Ok(s.clear_mobile_weapons(r, fx, world)),
        |s, _, r, _, _, fx| Ok(s.twin.as_mut().is_some_and(|twin| twin.room(r, fx))),
        |s, _, r, _, _, _| Ok(s.ranger_hawk.as_mut().is_some_and(|hawk| hawk.clear_room(r))),
    ];

    /// 在格斗家目标和镜头清理之前移除 EMP 及觉醒层，不提前清空装填或复投。
    pub(in crate::jobs) fn leave_room_effects(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects) {
        r.resources.statuses.emp.clear();
        if let Some(awakening) = &mut self.awakening {
            awakening.reset(fx);
        }
    }
}

impl Actions {
    /// 取走 EZ-8 蓄力松键在本次动作登记的通知，未发动时不创建动作实例。
    pub(in crate::jobs) fn take_mechanic_release(&mut self) -> Option<dnf_protocol::peer::SkillEffectPacket<2>> {
        self.ordnance.as_mut()?.mechanic.release.take()
    }
    /// 取走枪手射击动作在本次动作登记的通知，未发动时不创建动作实例。
    pub(in crate::jobs) fn take_rapid_notification(&mut self) -> Option<dnf_protocol::peer::SkillEffectPacket<0>> {
        self.ranger_rapid.as_mut()?.notification.take()
    }
}
