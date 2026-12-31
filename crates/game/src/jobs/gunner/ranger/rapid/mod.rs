//! CNGunner 状态 27 的移动射击、状态 37 的多重爆头。状态和技能效果消息分别驱动动作与扣发。
use crate::global::attack::{SetAttackInfoHitDelayRateDamager, SetCurrentAttackeHitStunTime};
use crate::global::attack::GetCurrentAttackBonusRate;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetSkillLevel};
use super::{Gunner, GunnerState};
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::{CommonActionControl, CommonCommandMatches},
        charge::ChargeTime,
        movement::MovementDirection as Direction,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        runtime_resources::CharacterResources,
        skill_availability::{BasicCommand, SkillAvailabilityAccess, SkillAvailabilityState},
        skill_control::{PlayerSkillControl, PlayerSkillInput, PlayerSkillValues},
        state::{CharacterState, PauseKind},
        weapon::GunnerWeapon,
    },
    jobs::{
        basic,
        player::{EffectAnimation, FollowingEffect, PlayerEffects},
    },
    particle::Emitter,
    passive_object::{EffectClip, ObjectWorld, PassiveObject},
    skill::{CoolTimeRequest, SkillModifierChain},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{PassiveObjectPacket, SkillEffectPacket};
use dnf_pvf::Archive;

mod multi;
#[cfg(test)]
#[path = "rapid_test.rs"]
mod tests;
mod walk;
pub(super) use walk::{fire_walk, permits_walk_offset, start_walk, walk_motion};
pub(in crate::jobs) use walk::{WalkTime, body, change_pose, shot_alpha, walk_adjustment, walk_frame};

pub(super) const WALK: i32 = 15;
const LIMITS: [i16; 2] = [4, 10];
pub(super) const MULTI: i32 = 72;

/// 7248F2 以武器子类在本职业多重爆头静态表中取可射击次数。
pub(super) fn multi_column(kind: GunnerWeapon) -> i32 {
    4 + i32::from(kind)
}
use super::ranger_awakening::DESPERADO;

/// 702420 的基本键允许和 722A18、7248F2 的技能入口。移动射击允许再次施放以收招。
pub(super) fn enable(
    state: &SkillAvailabilityState,
    access: &mut impl SkillAvailabilityAccess,
) -> Result<()> {
    let ground = matches!(
        state.state,
        CharacterState::Standing | CharacterState::Running
    );
    let walk = state.state.job::<GunnerState>() == Some(GunnerState::WalkShoot)
        && state.first_state_argument == Some(WALK);
    access.set_optional_skill_enabled(MULTI, ground)?;
    access.set_optional_skill_enabled(WALK, ground || walk)?;
    if walk {
        for command in [
            BasicCommand::Attack,
            BasicCommand::Jump,
            BasicCommand::Skill,
        ] {
            access.set_basic_enabled(command, true)?;
        }
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct Rapid {
    walk: Option<walk::Walk>,
    multi: Option<multi::Multi>,
    pub(crate) notification: Option<SkillEffectPacket<0>>,
}

pub(in crate::jobs) struct Resources {
    pub(in crate::jobs) targets: Vec<crate::passive_object::AimTarget>,
    body: Vec<EffectClip>,
    shoot: [EffectClip; 2],
    shadow: [EffectClip; 3],
    walk_bullet: EffectClip,
    desperado: EffectClip,
    range: EffectClip,
    multi: EffectClip,
    dust: [EffectClip; 3],
}

impl Resources {
    /// 700CD0 的九个身体后缀和本职业角色目录。不同动作使用各自的原始 ANI。
    pub(super) fn load(a: &Archive, female: bool) -> Result<Self> {
        macro_rules! body {
            ($name:literal) => {
                if female {
                    concat!(
                        "character/gunner/effect/animation/walkshoot/atbody",
                        $name,
                        ".ani"
                    )
                } else {
                    concat!(
                        "character/gunner/effect/animation/walkshoot/body",
                        $name,
                        ".ani"
                    )
                }
            };
        }
        let body = [
            body!("readystay"),
            body!("readyfront"),
            body!("readyback"),
            body!("leftstay"),
            body!("leftfront"),
            body!("leftback"),
            body!("rightstay"),
            body!("rightfront"),
            body!("rightback"),
        ]
        .into_iter()
        .map(|p| EffectClip::load(a, p))
        .collect::<Result<_>>()?;
        Ok(Self {
            body,
            targets: Vec::new(),
            shoot: [
                EffectClip::load(a, "character/gunner/effect/animation/walkshoot/shoot1.ani")?,
                EffectClip::load(a, "character/gunner/effect/animation/walkshoot/shoot2.ani")?,
            ],
            shadow: [
                EffectClip::load(a, "character/gunner/effect/animation/walkshoot/shadow1.ani")?,
                EffectClip::load(a, "character/gunner/effect/animation/walkshoot/shadow2.ani")?,
                EffectClip::load(a, "character/gunner/effect/animation/walkshoot/shadow3.ani")?,
            ],
            walk_bullet: EffectClip::load(
                a,
                "character/gunner/effect/animation/walkshoot/bullet.ani",
            )?,
            desperado: EffectClip::load(
                a,
                "character/gunner/effect/animation/shooteffect/desperado.ani",
            )?,
            range: EffectClip::load(
                a,
                "character/gunner/effect/animation/multiheadshot/range.ani",
            )?,
            multi: EffectClip::load(
                a,
                "character/gunner/effect/animation/multiheadshot/shoot.ani",
            )?,
            dust: [
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/musketdust/musketdustlarge.ani",
                )?,
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/musketdust/musketdustsmall1.ani",
                )?,
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/musketdust/musketdustsmall5.ani",
                )?,
            ],
        })
    }
}

/// 709489 中两种走射动作共同使用身体附层的透明度。
pub(super) fn body_alpha(fx: &mut PlayerEffects, gun: &Gunner, alpha: u8) {
    if let Some(flash) = fx
        .animations
        .iter_mut()
        .find(|a| a.attached && gun.rapid.body.iter().any(|b| b.path == a.path))
    {
        flash.alpha = Some(alpha);
    }
}

/// 704D90 与 709FC0 的初始位置在世界坐标中；横向增量按角色面向展开，显示方向独立取值。
fn discharge(
    gun: &Gunner,
    fx: &mut PlayerEffects,
    world: &mut ObjectWorld,
    r: &CharacterRuntime,
    origin: [i32; 3],
    direction: Option<usize>,
) -> Result<()> {
    let right = GetDirection(&r.resources) == Direction::Right;
    let facing = right != (direction == Some(0));
    let now = r.resources.now_ms;
    let point = |dx: i32, dy: i32, dz: i32| {
        [
            origin[0] + if right { dx } else { -dx },
            origin[1] + dy,
            origin[2] + dz,
        ]
    };
    let dx = match direction {
        None => -20,
        Some(0) => 23,
        Some(2) => 0,
        _ => -23,
    };
    match gun.ammo.kind {
        GunnerWeapon::AutomaticPistol => {
            fx.bursts.push((
                "character/gunner/effect/particle/automaticshell.ptl",
                point(
                    dx,
                    if direction == Some(2) { -5 } else { 0 },
                    i32::from(direction.is_none()),
                ),
                facing,
                now,
            ));
        }
        GunnerWeapon::Rifle => {
            let dy = i32::from(direction == Some(3));
            let (small, large, dz) = if direction.is_none() {
                (-48, -99, 5)
            } else {
                (
                    dx,
                    dx + if direction == Some(0) { 40 } else { -40 },
                    dy * 10,
                )
            };
            let clip = &gun.rapid.dust[if direction == Some(2) { 2 } else { 1 }];
            world
                .effects
                .push(clip.CreateDrawOnlyObject(now, point(small, dy, dz), facing)?);
            world.effects.push(gun.rapid.dust[0].CreateDrawOnlyObject(
                now,
                point(large, dy, if direction.is_none() { 5 } else { 0 }),
                facing,
            )?);
        }
        _ => {}
    }
    Ok(())
}

/// 平射发射器和 67990F 的弹体初始化按控制权分工，接收端只从 15 的运动块安装一次。
fn emit(
    r: &mut CharacterRuntime,
    world: &mut ObjectWorld,
    modifier: &mut SkillModifierChain,
    gun: &Gunner,
    origin: [i32; 3],
    skill: i32,
) -> Result<()> {
    if !IsMyControlObject(r) {
        return Ok(());
    }
    let now = r.resources.now_ms;
    let right = GetDirection(&r.resources) == Direction::Right;
    let source = &gun.emitters[0];
    let start = world.instances.len();
    let mut spawns = Emitter::new(now).advance(
        &source.particle,
        now,
        origin.map(|v| v as f32),
        right,
        0,
        || r.damage.random_value(),
    )?;
    if skill == WALK {
        // 71E229…71E29C。使用发射器俯仰基准，不改写共享 PTL 或其它角色的随机范围。
        let cone = crate::passive_object::AimCone {
            origin,
            right,
            base: [0, source.particle.rotation[1]],
            limits: LIMITS.map(i32::from),
            range: 480,
            size: [34; 3],
        };
        let (_, offset) = crate::global::projectile::FindShootingTarget(&gun.rapid.targets, &cone);
        for spawn in &mut spawns {
            for i in 0..2 {
                spawn.rotation[i] += offset[i] as f32;
            }
        }
    }
    source.spawn_objects(world, spawns, right)?;
    for o in &mut world.instances[start..] {
        gun.install_shot(o, r, modifier, 0, Some(skill), false)?;
        if let Some(owner) = r.network_identity {
            source.register_emission(o, owner)?;
        }
    }
    Ok(())
}

/// 67790B…677A15 追加武器倍率；移动射击按实际枪型分别覆盖硬直和命中停顿。
pub(super) fn install(
    gun: &Gunner,
    o: &mut PassiveObject,
    r: &CharacterRuntime,
    m: &mut SkillModifierChain,
    id: i32,
) -> Result<()> {
    let s = &r.skills.skills[&id];
    let a = o.attack.as_mut().context("missing rapid ATK")?;
    a.damage_bonus =
        GetCurrentAttackBonusRate(a).wrapping_add(GetAttackBonusRate(s, 0, Some(m)) - 100);
    if id == WALK {
        let kind = gun.ammo.kind;
        SetCurrentAttackeHitStunTime(a, GetIntData(s, kind.into(), Some(m)));
        SetAttackInfoHitDelayRateDamager(a, GetIntData(s, i32::from(kind) + 5, Some(m)) as f32 * 0.01);
    }
    Ok(())
}

/// 67847C 和 678CF9 的动作与接触初始化在枪弹属性安装完毕后执行。
pub(super) fn attach(
    gun: &Gunner,
    o: &mut PassiveObject,
    r: &CharacterRuntime,
    id: i32,
) -> Result<()> {
    if id == WALK {
        let kind = gun.ammo.kind;
        if kind != GunnerWeapon::HandCannon {
            let b = &gun.rapid.walk_bullet;
            o.attached.push(crate::passive_object::AttachedAnimation {
                offset: if kind == GunnerWeapon::Bowgun {
                    [-15, 0]
                } else {
                    [0; 2]
                },
                scale: 1.,
                ground: false,
                path: b.path.into(),
                clock: b.start(r.resources.now_ms)?,
                layer: 1,
            });
        }
    } else {
        o.animation = None;
        o.collision = None;
        o.gunner_headshot = Some(gun.head_hits.clone());
        o.begin_multiple_contacts();
    }
    Ok(())
}

impl Rapid {
    /// 移动射击状态中的再次快捷键只用于取消，不需要再次携带无色小晶块。
    pub(in crate::jobs) fn walking(&self) -> bool {
        self.walk.is_some()
    }
    /// 场景清理只处理本模块进入的动作。觉醒有自己的分段与退出判定。
    pub(in crate::jobs) fn active(&self) -> bool {
        self.walking() || self.multi.is_some()
    }

    /// 7108B3 和 7127E2 直接取 CHR 额外动作槽，枪型变化不会改写这些槽位。
    pub(in crate::jobs) fn load(a: &Archive, r: &mut CharacterRuntime) -> Result<Self> {
        for slot in (25..=33).chain(40..=45) {
            r.resources
                .motions
                .load_extra(a, slot, r.resources.now_ms)?;
        }
        Ok(Self::default())
    }

    /// 722A18、7248F2 公共站立及奔跑发动门；手炮等静态列非正的情况不能进入多重爆头或扣费。
    pub(in crate::jobs) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        res: &mut CharacterResources,
        gun: &Gunner,
        commands: CommonCommandMatches,
    ) -> Result<bool> {
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        if matches!(c.state, CharacterState::Standing | CharacterState::Running) {
            if basic::request_skill(
                input,
                queue,
                WALK,
                CharacterState::for_job(GunnerState::WalkShoot),
                &[WALK],
            )? {
                return Ok(true);
            }
            if input.match_skill(MULTI)?.is_some()
                && input.static_skill_data(MULTI, multi_column(gun.ammo.kind))? > 0
            {
                return basic::request_matched_skill(
                    input,
                    queue,
                    MULTI,
                    CharacterState::for_job(GunnerState::MultiHeadShot),
                    &[0],
                );
            }
        } else if let Some(w) = self.walk.as_mut() {
            return w.process(input, queue, res, commands);
        } else if let Some(h) = self.multi.as_ref() {
            return h.process(input, queue, res);
        }
        Ok(false)
    }

    /// 在公共退出逻辑之前核对 05。共用状态的觉醒分段另有前置阶段核对。
    pub(in crate::jobs) fn accepts(
        &self,
        r: &CharacterRuntime,
        req: &crate::character::StateRequest,
    ) -> bool {
        let learned = |id| GetSkillLevel(&r.skills, id) > 0;
        let ground = matches!(
            GetState(&r.action),
            CharacterState::Standing | CharacterState::Running
        );
        match req.state.job::<GunnerState>() {
            Some(GunnerState::WalkShoot) => {
                req.arguments == [DESPERADO] || req.arguments == [WALK] && learned(WALK) && ground
            }
            Some(GunnerState::MultiHeadShot) => {
                learned(MULTI)
                    && (req.arguments == [0] && ground
                        || self
                            .multi
                            .as_ref()
                            .is_some_and(|h| h.accepts(&req.arguments)))
            }
            _ => true,
        }
    }

    /// 27 的觉醒参数由觉醒阶段处理，不能因共用状态切入技能 15 的弹数和冷却。
    pub(in crate::jobs) fn handles(&self, e: &ActionEntryRequest) -> bool {
        match e.state.job::<GunnerState>() {
            Some(GunnerState::WalkShoot) => e.arguments == [WALK],
            Some(GunnerState::MultiHeadShot) => true,
            _ => false,
        }
    }
    /// 05 参数及前一阶段必须匹配；进入和接收角色共用该检查。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        e: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
        gun: &Gunner,
    ) -> Result<()> {
        if e.state.job::<GunnerState>() == Some(GunnerState::WalkShoot) {
            self.walk = Some(walk::Walk::enter(r, e, fx, gun, m)?);
            // 703D51 的技能查询读取当前 +3414，不能只以共用状态 27 判断。
            r.skill_effects.shooting = Some(WALK);
        } else {
            multi::enter(&mut self.multi, r, e, m, world, gun)?;
        }
        Ok(())
    }
    /// 70C227 与 70C279，退出 15 才设冷却。27、49 共用的身体附层随动作退出。
    pub(in crate::jobs) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        gun: &Gunner,
        next: CharacterState,
    ) -> Result<()> {
        let old = GetState(&r.action).job::<GunnerState>();
        if matches!(old, Some(GunnerState::WalkShoot | GunnerState::TwinGun)) {
            walk::detach(fx, gun);
        }
        if old == Some(GunnerState::WalkShoot) {
            if self.walk.take().is_some() {
                r.skill_effects.shooting = None;
                r.skills.start_cool_time(
                    WALK,
                    CoolTimeRequest {
                        level: -1,
                        multiplier: 1.,
                        duration_override_ms: None,
                        now_ms: r.resources.now_ms,
                    },
                    Some(&mut env.owner()),
                )?;
            }
        }
        if next.job::<GunnerState>() != Some(GunnerState::MultiHeadShot) {
            self.multi = None;
        }
        Ok(())
    }
    /// 71DB9D、71F3EB 在更新中观察当前状态，整段暂停时不提前消耗发射标志。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        m: &mut SkillModifierChain,
        gun: &Gunner,
    ) -> Result<()> {
        if crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        if let Some(w) = &mut self.walk {
            w.advance(r, world, fx, m, gun)?;
        }
        if let Some(h) = &mut self.multi {
            h.advance(r, world, m, gun, fx)?;
        }
        Ok(())
    }
    /// 1A 的空附加区只在当前移动射击角色上生效，攻击由之后的 15 通知负责。
    pub(in crate::jobs) fn receive_effect(
        &mut self,
        r: &CharacterRuntime,
        gun: &Gunner,
        m: &mut SkillModifierChain,
        p: SkillEffectPacket<0>,
    ) -> bool {
        if IsMyControlObject(r) || p.skill != WALK as u8 || r.network_identity != Some(p.identity) {
            return false;
        }
        self.walk.as_mut().is_some_and(|w| w.trigger(gun, r, m))
    }
    /// 710868 的状态 27 共用地面发射器，走射和觉醒分别由动作参数及当前技能确认。
    pub(in crate::jobs) fn walking_skill(&self, r: &CharacterRuntime) -> Option<i32> {
        if GetState(&r.action).job::<GunnerState>() != Some(GunnerState::WalkShoot) {
            return None;
        }
        match r.action.first_state_argument {
            Some(WALK) if self.walk.is_some() => Some(WALK),
            Some(DESPERADO) if GetSkillLevel(&r.skills, DESPERADO) > 0 => {
                Some(DESPERADO)
            }
            _ => None,
        }
    }

    /// 6798B3…6798D5 这两种状态均取平射，并且只在有效阶段接受已登记发射器的子弹。
    pub(in crate::jobs) fn receive(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        gun: &Gunner,
        p: &PassiveObjectPacket,
    ) -> Result<bool> {
        let id = if let Some(id) = self.walking_skill(r) {
            id
        } else if GetState(&r.action).job::<GunnerState>() == Some(GunnerState::MultiHeadShot) {
            ensure!(
                self.multi.as_ref().is_some_and(|h| h.can_receive()),
                "unexpected multi head shot emission"
            );
            MULTI
        } else {
            return Ok(false);
        };
        ensure!(
            !r.controlling && r.network_identity == Some(p.owner),
            "invalid rapid owner"
        );
        let limits = if id == WALK { LIMITS } else { [0; 2] };
        let object =
            gun.emitters[0].receive_aimed_emission(world, r.resources.now_ms, p.clone(), limits)?;
        gun.install_shot(object, r, m, 0, Some(id), false)?;
        if id == MULTI {
            self.multi.as_mut().unwrap().received = true;
        }
        Ok(true)
    }
}
