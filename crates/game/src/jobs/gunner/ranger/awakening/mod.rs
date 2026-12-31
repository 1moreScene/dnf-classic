//! 枪神的技能。发射时记录致死两列，命中后使用本次 13 的种子，只有受体控制席请求 HP。
use crate::jobs::constants::gunner as skill_id;
use crate::character::movement_control::RateSource;
use crate::global::animation::{
    GetAnimationFrameIndex, GetCurrentAnimation, GetCurrentFrameIndex, GetFrameStartTime,
    SetfRotateAngle,
};
use crate::global::attack::{SetCurrentAttackPower, SetCustomDamageType};
use crate::global::input::IsEnterCommand;
use crate::global::motion::{GetAccel, GetUniformVelocity, IsMovablePosCollisionObject, SetZVelocity};
use crate::global::object::{GetDirection, GetObjectTime, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::GunnerState;
use crate::{
    character::{runtime::CharacterRuntime, weapon::GunnerWeapon},
    collision::CollisionBox,
    passive_object::{EffectClip, GraphicObject, GraphicReference, ObjectWorld, PassiveObject},
    skill::SkillModifierChain,
};
use anyhow::Result;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(in crate::jobs) use crate::jobs::constants::gunner::DESPERADO;

/// 679A2D 把等级列 0 和当前攻击对应的列存入弹体。飞行中换武器或改变技能等级不影响旧弹。
pub(crate) struct SuddenDeath {
    base_hp: i32,
    probability: f32,
    effect: Arc<EffectClip>,
}

impl SuddenDeath {
    /// 679A5A、679A86 与 70AC0C、70AC26 分别来自枪弹与角色本体回调。
    fn read(
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        column: i32,
        effect: &Arc<EffectClip>,
    ) -> Option<Self> {
        let s = GetSkill(&r.skills, skill_id::SUDDEN_DEATH).filter(|s| s.level > 0)?;
        Some(Self {
            base_hp: GetLevelData(s, 0, s.level, Some(modifier)),
            probability: GetLevelData(s, column, s.level, Some(modifier)) as f32 * 0.001,
            effect: effect.clone(),
        })
    }

    /// 6795E0…67969A 保留两次单精度写回和严格大于。93F9D0 消费 94464D 写入的本击种子。
    fn triggered(&self, hp: i32, human: bool, seed: u32) -> bool {
        if self.probability <= 0. || human || hp == 0 {
            return false;
        }
        let weighted = (f64::from(self.base_hp) * f64::from(self.probability)) as f32;
        let probability = (f64::from(weighted) / f64::from(hp)) as f32;
        f64::from(probability) * 10000.
            > f64::from(crate::random::room_random(seed, 0x11e45bd, 10000))
    }
}

/// 67997F…679A2D。跳射不属于普攻末发。手炮在选列之前被排除。
pub(super) fn install_sudden_death(
    object: &mut PassiveObject,
    r: &CharacterRuntime,
    modifier: &mut SkillModifierChain,
    skill: Option<i32>,
    last: bool,
    weapon: GunnerWeapon,
    effect: &Arc<EffectClip>,
) -> Result<()> {
    if weapon == GunnerWeapon::HandCannon {
        return Ok(());
    }
    let column = match skill {
        Some(skill_id::LIFT_SHOT) => 2,
        Some(skill_id::PUNISHER) => 3,
        Some(skill_id::HEAD_SHOT) => 5,
        Some(skill_id::RANDOM_SHOOT) => 6,
        Some(DESPERADO) => 7,
        Some(skill_id::MULTI_HEAD_SHOT) => 8,
        _ if last => 1,
        _ => return Ok(()),
    };
    object.sudden_death = SuddenDeath::read(r, modifier, column, effect);
    Ok(())
}

/// 679D6A 和 70ABB4 共用 6795E0。0x11 生物门由怪物攻击路径保证，角色与被动对象不从此入口扣血。
pub(crate) fn sudden_death_contact(
    world: &mut ObjectWorld,
    index: Option<usize>,
    r: &mut CharacterRuntime,
    modifier: &mut SkillModifierChain,
    counter_effect: Option<&Arc<EffectClip>>,
    target: [u16; 2],
    position: [i32; 3],
    hp: i32,
    human: bool,
    seed: u32,
    contact: CollisionBox,
) -> Result<bool> {
    let counter;
    let (data, rotation, right) = if let Some(i) = index {
        let o = &world.instances[i];
        let Some(d) = o.sudden_death.as_ref() else {
            return Ok(false);
        };
        (
            d,
            o.gunner_rotation.unwrap_or_default(),
            o.direction(position[0]) == crate::character::movement::MovementDirection::Left,
        )
    } else if let Some(effect) = counter_effect {
        counter = SuddenDeath::read(r, modifier, 4, effect);
        let Some(d) = counter.as_ref() else {
            return Ok(false);
        };
        (
            d,
            0.,
            r.hit_direction_at(position[0]) == crate::character::movement::MovementDirection::Left,
        )
    } else {
        return Ok(false);
    };
    if !data.triggered(hp, human, seed) {
        return Ok(false);
    }
    let [x, _, z] = contact.center();
    let reference = GraphicReference {
        object: GraphicObject::Network(target),
        before: false,
    };
    let mut effect = data.effect.referenced(
        r.resources.now_ms,
        [x, position[1], z],
        right,
        Some(reference),
    )?;
    SetfRotateAngle(&mut effect.animation, rotation);
    world.effects.push(effect);
    r.resources.play("SUDDEN_DEATH");
    r.resources.play("SG_GUN_HIT");
    Ok(true)
}

use super::Gunner;
use crate::{
    character::{
        StateRequest, StateRequestQueue,
        action_entry::{ActionEntryEnvironment, ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        charge::ChargeTime,
        motion_player::AttackSelection,
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        repeat_input::RepeatInput,
        runtime::DefenseEvent,
        skill_control::PlayerSkillInput,
        state::{CharacterState, GravityMode, PauseKind},
    },
    interval_timer::IntervalTimer,
    jobs::{
        basic,
        player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    },
    numeric::truncate_i32,
    particle::Emitter,
    random::{interpolate_curve, interpolate_range},
    world::{CNRDMap, CollisionFootprint, PassiveObjectCollision},
};
use anyhow::{Context, ensure};
use dnf_protocol::peer::{PassiveObjectPacket, SkillEffectPacket};
use dnf_pvf::Archive;

mod actor;
pub(crate) use actor::ActorContact;
mod guns;
mod projectile;
pub(super) use projectile::DesperadoBullet;

/// 710876 切换状态 33 的准备、空射、落地和收招，前两次准备分别转入 27。
const FIRST_WALK_READY: i32 = 0;
const SECOND_WALK_READY: i32 = 1;
const JUMP_READY: i32 = 2;
const AERIAL: i32 = 3;
const LAND: i32 = 4;
const FINISH: i32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Idle,
    Ready(i32),
    Walk(i32),
    Aerial,
    Land,
    Finish,
}

type Victim = ([u16; 2], [i32; 3], i32);

/// 7076C7 的本次施放目标表。接收端的 14 可能晚于 17，故弱引用绑定这次施放而非弹体。
pub(crate) struct Targets {
    victims: std::sync::Mutex<Vec<Victim>>,
    shake: [i32; 2],
    all_bosses_dead: AtomicBool,
}

impl Targets {
    /// 703B16…703B42 从 Gunner.sd 的 [int] 表取毫秒间隔与抖动范围。原版的范围为零也须读取。
    fn load(a: &Archive) -> Result<Arc<Self>> {
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/gunner.sd")?)?;
        let shake = [sd.int("dsp shake term")?, sd.int("dsp shake range")?];
        ensure!(shake[0] > 0, "invalid dsp shake term");
        Ok(Self::new(shake))
    }

    /// 548E00 绑定本房场景。549FA7 的全部领主死亡标志初值为零。
    fn new(shake: [i32; 2]) -> Arc<Self> {
        Arc::new(Self {
            victims: Default::default(),
            shake,
            all_bosses_dead: AtomicBool::new(false),
        })
    }

    /// 435152 → 422D80。房间收到确认后，71ACB3 的 6FF2D0 使残留目标提前释放。
    pub(crate) fn boss_checked(&self) {
        self.all_bosses_dead.store(true, Ordering::Relaxed);
    }

    /// 6FF2F7 和 7076B9 都查当前房间同一字节。
    fn closed(&self) -> bool {
        self.all_bosses_dead.load(Ordering::Relaxed)
    }

    /// 709F83 解除旧目标的弱引用，保留脚本输入。
    fn replace(cast: &mut Arc<Self>) -> Arc<Self> {
        let next = Self::new(cast.shake);
        std::mem::replace(cast, next)
    }

    /// 703B47…703C21 用受体自身的 +50 时钟为显式种子，先取 Y 后取 X。原点只在绘制时偏移。
    pub(crate) fn offset(&self, age: i32) -> [i32; 2] {
        let [term, range] = self.shake;
        let half = (range / 2) as f32;
        if half == 0. {
            return [0; 2];
        }
        let mut random = crate::random::SeededRandom {
            seed: (age / term) as u32,
        };
        let mut sample = || {
            GetUniformVelocity(-half,
                half,
                (random.next_value() % 1000) as i32,
                999)
        };
        let y = sample();
        [sample(), y]
    }

    /// 7076E0 以网络实例去重。只在写死亡回执和收尾时进入目标表。
    pub(crate) fn record(&self, id: [u16; 2], position: [i32; 3], height: i32) {
        let mut rows = self.victims.lock().unwrap_or_else(|e| e.into_inner());
        if !rows.iter().any(|v| v.0 == id) {
            rows.push((id, position, height));
        }
    }
    /// 723903 查询当前动作是否需要最后的收尾。
    fn is_empty(&self) -> bool {
        self.victims
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
    }
    /// 709F83 清空已处理的目标，解除锁后再进行场景注册。
    fn take(&self) -> Vec<Victim> {
        std::mem::take(&mut *self.victims.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

pub(crate) struct Desperado {
    stage: Stage,
    attack: u32,
    first: usize,
    guns: guns::Guns,
    aerial: EffectClip,
    knock: EffectClip,
    burst: EffectClip,
    repeat: RepeatInput,
    timer: IntervalTimer,
    previous: i32,
    elapsed: f32,
    speed: i32,
    pending: Option<SkillEffectPacket<4>>,
    origin: [i32; 3],
    distance: Option<i32>,
    reached: bool,
    fired: bool,
    received: i32,
    victims: Arc<Targets>,
}

/// 702901、702B17 在连按窗口同时开放普通攻击和原技能键。
pub(super) fn enable(
    s: &crate::character::skill_availability::SkillAvailabilityState,
    a: &mut impl crate::character::skill_availability::SkillAvailabilityAccess,
) -> Result<()> {
    let active = matches!(
        (s.state.job::<GunnerState>(), s.first_state_argument),
        (Some(GunnerState::Desperado), Some(AERIAL)) | (Some(GunnerState::WalkShoot), Some(DESPERADO))
    );
    if active && s.state.job::<GunnerState>() == Some(GunnerState::WalkShoot) {
        a.set_basic_enabled(
            crate::character::skill_availability::BasicCommand::Skill,
            true,
        )?;
    }
    if active {
        a.set_basic_enabled(
            crate::character::skill_availability::BasicCommand::Attack,
            true,
        )?;
    }
    a.set_optional_skill_enabled(
        DESPERADO,
        active || matches!(s.state, CharacterState::Standing | CharacterState::Running),
    )
}

/// 7236D6 必须先通过武器门。+78C 统一处理冷却、耐久、MP 和脚本声明的物品消耗。
pub(in crate::jobs) fn process(
    control: &CommonActionControl,
    input: &mut impl PlayerSkillInput,
    queue: &mut StateRequestQueue,
    weapon: Option<GunnerWeapon>,
) -> Result<bool> {
    if control.controlling
        && control.pause_kind != PauseKind::Full
        && matches!(
            control.state,
            CharacterState::Standing | CharacterState::Running
        )
        && input.match_skill(DESPERADO)?.is_some()
        && weapon != Some(GunnerWeapon::HandCannon)
    {
        return basic::request_matched_skill(
            input,
            queue,
            DESPERADO,
            CharacterState::for_job(GunnerState::Desperado),
            &[FIRST_WALK_READY],
        );
    }
    Ok(false)
}

impl Desperado {
    /// 710BC3…711185。三次撞击使用同一个 ATK，额外动作与附层取自男枪 CHR 与原字符串。
    pub(in crate::jobs) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut Vec<EffectAnimation>,
    ) -> Result<Self> {
        let res = &mut r.resources;
        for i in 53..=58 {
            res.motions.load_extra(a, i, res.now_ms)?;
        }
        let attack = res
            .load_attack(a, AttackSelection::Extra(8))?
            .context("missing DesperadoCrash")?;
        let first = fx.len();
        for (layer, path) in [
            (
                1,
                "character/gunner/effect/animation/desperado/ready1crash.ani",
            ),
            (
                1,
                "character/gunner/effect/animation/desperado/ready2crash1.ani",
            ),
            (
                -1,
                "character/gunner/effect/animation/desperado/ready2crash2.ani",
            ),
            (
                1,
                "character/gunner/effect/animation/desperado/ready3crash.ani",
            ),
        ] {
            fx.push(EffectAnimation::cached(a, path, layer, res.now_ms)?);
        }
        Ok(Self {
            attack,
            first,
            stage: Stage::Idle,
            guns: guns::Guns::load(a, res.now_ms)?,
            aerial: EffectClip::load(
                a,
                "character/gunner/effect/animation/shooteffect/desperadoaerial.ani",
            )?,
            knock: EffectClip::load(a, "common/hiteffect/animation/knocksmall.ani")?,
            burst: EffectClip::load(a, "character/gunner/effect/animation/desperado/burst.ani")?,
            repeat: Default::default(),
            timer: IntervalTimer::new(0, 0, false, true),
            previous: 0,
            elapsed: 0.,
            speed: 0,
            pending: None,
            origin: [0; 3],
            distance: None,
            reached: false,
            fired: false,
            received: 0,
            victims: Targets::load(a)?,
        })
    }

    /// 722C26、723A10 允许已在射击中的角色通过技能槽连按。后续输入不再扣材料。
    pub(in crate::jobs) fn can_repeat(&self) -> bool {
        matches!(self.stage, Stage::Walk(_) | Stage::Aerial)
    }
    /// 27 和移动射击共用。只有参数 64 的转换受枪神的阶段控制。
    pub(in crate::jobs) fn handles(state: CharacterState, args: &[i32]) -> bool {
        match state.job::<GunnerState>() {
            Some(GunnerState::Desperado) => true,
            Some(GunnerState::WalkShoot) => args == [DESPERADO],
            _ => false,
        }
    }

    /// 723779、7239CD、722CA8、7238D3、723AB7 和 723954 依次产生 05。
    pub(in crate::jobs) fn accepts(&self, r: &CharacterRuntime, req: &StateRequest) -> bool {
        if r.resources.gunner_weapon == Some(GunnerWeapon::HandCannon)
            || GetSkillLevel(&r.skills, DESPERADO) <= 0
        {
            return false;
        }
        match (
            self.stage,
            req.arguments.as_slice(),
            req.state.job::<GunnerState>(),
        ) {
            (Stage::Ready(FIRST_WALK_READY | SECOND_WALK_READY), [DESPERADO], Some(GunnerState::WalkShoot)) => true,
            (Stage::Idle, [FIRST_WALK_READY], Some(GunnerState::Desperado)) => matches!(
                GetState(&r.action),
                CharacterState::Standing | CharacterState::Running
            ),
            (Stage::Walk(FIRST_WALK_READY), [SECOND_WALK_READY], Some(GunnerState::Desperado))
            | (Stage::Walk(SECOND_WALK_READY), [JUMP_READY], Some(GunnerState::Desperado))
            | (Stage::Ready(JUMP_READY), [AERIAL], Some(GunnerState::Desperado))
            | (Stage::Aerial, [LAND], Some(GunnerState::Desperado))
            | (Stage::Land, [FINISH], Some(GunnerState::Desperado)) => true,
            _ => false,
        }
    }

    /// 70C246、70C299…70C314。只在第 5 段退出时启动额外的关闭受击框期限。
    pub(in crate::jobs) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
        next: &StateRequest,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        if self.stage == Stage::Idle {
            return Ok(());
        }
        for layer in &mut fx.animations[self.first..self.first + 4] {
            layer.attached = false;
        }
        if matches!(self.stage, Stage::Walk(_)) {
            SetCustomDamageType(&mut r.resources.motions, None, r.resources.now_ms)?;
        }
        if self.stage == Stage::Aerial {
            r.resources.stop_sound_group(22);
        }
        if self.stage == Stage::Finish
            && let Some(s) = GetSkill(&r.skills, DESPERADO)
        {
            r.start_defense_event(DefenseEvent::DisableDamageBox, GetIntData(s, 7, Some(m)))?;
        }
        // 70C267、70C2AA 对应的两个出口都清除 +3414。
        r.desperado_cast = None;
        r.skill_effects.shooting = None;
        r.hit_pause_enabled = true;
        self.pending = None;
        if !Self::handles(next.state, &next.arguments) {
            self.stage = Stage::Idle;
            self.release(r, world)?;
            self.distance = None;
        }
        Ok(())
    }

    /// 710AA8、710EA7 从当前属性和枪械 ETC/EQU 第六列（从零计）取射速。
    fn begin_shooting(
        &mut self,
        r: &CharacterRuntime,
        gun: &Gunner,
        m: &mut SkillModifierChain,
        aerial: bool,
    ) {
        let s = &r.skills.skills[&DESPERADO];
        self.speed = r
            .resources
            .attributes
            .jump_attack_speed
            .wrapping_mul(gun.columns()[6])
            / 100;
        self.timer = IntervalTimer::new(
            GetIntData(s, 2, Some(m)),
            GetLevelData(s, if aerial { 6 } else { 2 }, s.level, Some(m)),
            false,
            true,
        );
        self.elapsed = 0.;
        self.previous = 0;
        self.received = 0;
        self.repeat.reset(GetObjectTime(r));
    }

    /// 710868 和 710B88。移动射击分派到共用的 27，空中回转使用 33 的独立轴和计时。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        req: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        gun: &Gunner,
    ) -> Result<()> {
        // 710876、711294 两种状态入口分别安装 +3414，第三段准备与落地同样可被 703D3A 查询。
        r.desperado_cast = Some(Arc::downgrade(&self.victims));
        r.skill_effects.shooting = Some(DESPERADO);
        self.fired = false;
        self.reached = false;
        if req.state.job::<GunnerState>() == Some(GunnerState::WalkShoot) {
            let Stage::Ready(n) = self.stage else {
                anyhow::bail!("invalid walk shoot sequence")
            };
            self.stage = Stage::Walk(n);
            r.action
                .SetZAccel(GravityMode::Fixed, 0, &mut r.physics, &mut r.resources)?;
            super::ranger_rapid::start_walk(r, req, fx, gun, m, DESPERADO)?;
            self.begin_shooting(r, gun, m, false);
            return Ok(());
        }
        let part = req.arguments[0];
        self.stage = match part {
            FIRST_WALK_READY | SECOND_WALK_READY | JUMP_READY => Stage::Ready(part),
            AERIAL => Stage::Aerial,
            LAND => Stage::Land,
            FINISH => Stage::Finish,
            _ => anyhow::bail!("invalid Desperado state"),
        };
        let motion = [53, 54, 55, 56, 58, 57][part as usize];
        basic::begin_extra(r, motion, (part <= JUMP_READY).then_some(self.attack))?;
        if part == AERIAL {
            let s = &r.skills.skills[&DESPERADO];
            let factor = 1. + GetLevelData(s, 5, s.level, Some(m)) as f32 * 0.001;
            r.movement.set_walking_axes([1.; 2], &mut r.physics)?;
            basic::directions(r, [MovementDirection::Stopped; 2])?;
            self.begin_shooting(r, gun, m, true);
            r.movement.SetStaticSpeedInfo([RateSource::Movement as i32, RateSource::Fixed as i32],
                [1000, self.speed],
                [factor, 1.],
                &mut r.physics,
                &mut r.resources,
            )?;
            r.resources.outputs.push(
                crate::character::runtime_resources::ActionOutput::StatusLoop(
                    "SG_GNSPIN_03_LOOP".into(),
                    22,
                ),
            );
        } else {
            CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
            basic::directions(r, [MovementDirection::Stopped; 2])?;
            if part <= JUMP_READY {
                let speed = r.resources.attributes.jump_attack_speed;
                r.movement.SetStaticSpeedInfo([RateSource::Fixed as i32, RateSource::Fixed as i32],
                    [speed; 2],
                    [1.; 2],
                    &mut r.physics,
                    &mut r.resources,
                )?;
                SetCurrentAttackPower(
                    &mut r.resources.motions.attack,
                    GetPower(&r.skills.skills[&DESPERADO], 8, Some(m)) as f32,
                );
                self.origin = r.position();
                self.distance = None;
                if part == FIRST_WALK_READY {
                    r.resources.play("GN_SJ_START");
                    Targets::replace(&mut self.victims);
                    r.desperado_cast = Some(Arc::downgrade(&self.victims));
                }
            } else {
                r.movement.SetStaticSpeedInfo([RateSource::Attack as i32, RateSource::Attack as i32],
                    [1000; 2],
                    [1.; 2],
                    &mut r.physics,
                    &mut r.resources,
                )?;
                if part == FINISH {
                    r.resources.play("GN_PUNISHER_END_02");
                }
            }
        }
        if part >= JUMP_READY {
            SetZVelocity(&mut r.physics, 0.)?;
        }
        let (gravity, acceleration) = match part {
            FIRST_WALK_READY | SECOND_WALK_READY => (GravityMode::Fixed, 0),
            LAND => (GravityMode::Explicit, -1500),
            _ => (GravityMode::Explicit, 0),
        };
        r.action
            .SetZAccel(gravity, acceleration, &mut r.physics, &mut r.resources)?;
        basic::finish_motion(r, req)?;
        self.guns.start(part, r)?;
        // 711289 清除 +214 的部分暂停门。70C2BC 在退出 33 时恢复，27 的走射保留原值。
        r.hit_pause_enabled = false;
        if part <= JUMP_READY {
            r.resources
                .sound_at_frame(if part == SECOND_WALK_READY { 2 } else { 1 }, "SG_GUN_SPIN");
        }
        Ok(())
    }
}

impl Desperado {
    /// 710DD0 逐像素检查到最大前移距离，71E61E 按真实地图及被动物件脚底复核每帧位置。
    fn jump(
        &mut self,
        r: &mut CharacterRuntime,
        world: &ObjectWorld,
        map: Option<&CNRDMap>,
        finished: bool,
    ) -> Result<()> {
        let [x, y, z] = self.origin;
        let sign = if GetDirection(&r.resources) == MovementDirection::Right {
            1
        } else {
            -1
        };
        let bodies = world
            .instances
            .iter()
            .filter_map(PassiveObjectCollision::from_instance)
            .collect::<Vec<_>>();
        let valid = |pt| {
            map.is_none_or(|map| {
                IsMovablePosCollisionObject(
                    map,
                    &CollisionFootprint {
                        position: pt,
                        ..r.collision_footprint()
                    },
                    r.floating_height,
                    &bodies,
                )
            })
        };
        let first = self.distance.is_none();
        let distance = *self.distance.get_or_insert_with(|| {
            (1..100)
                .find(|n| !valid([x + sign * n, y, z]))
                .map_or(100, |n| n - 1)
        });
        if first {
            self.guns.destination(distance);
        }
        if !finished
            && r.resources
                .motions
                .motion_snapshot()
                .is_none_or(|s| GetCurrentFrameIndex(&s) < 10)
        {
            return Ok(());
        }
        let (_, clock) =
            GetCurrentAnimation(&r.resources.motions).context("missing DesperadoReady3")?;
        let begin = GetFrameStartTime(clock, 10);
        let length = GetFrameStartTime(clock, 13) - begin;
        let elapsed = if finished {
            length
        } else {
            GetFrameStartTime(
                clock,
                GetAnimationFrameIndex(clock).unwrap_or_default() as i32,
            ) + clock.frame_elapsed_ms()
                - begin
        };
        let to = [
            x + sign * GetUniformVelocity(0., distance as f32, elapsed, length),
            y,
            z + GetAccel(0., 200., elapsed, length, true),
        ];
        if valid(to) {
            for (axis, v) in r.physics.axes.iter_mut().zip(to) {
                axis.position = v as f32;
            }
        }
        Ok(())
    }

    /// 708955…708AE9 收到的 1A 只有一个小端 float，按 43F720 同步连按倍率和这轮上限。
    fn adjust(
        &mut self,
        r: &mut CharacterRuntime,
        gun: &Gunner,
        m: &mut SkillModifierChain,
        rate: f32,
    ) -> Result<()> {
        let aerial = self.stage == Stage::Aerial;
        let s = &r.skills.skills[&DESPERADO];
        let n = truncate_i32(f64::from(rate) * 1000.);
        let max = GetIntData(s, 3, Some(m)).wrapping_mul(1000);
        let factor = GetUniformVelocity(100., GetIntData(s, 4, Some(m)) as f32, n, max);
        self.speed = r
            .resources
            .attributes
            .jump_attack_speed
            .wrapping_mul(gun.columns()[6])
            .wrapping_mul(factor)
            / 100
            / 100;
        let col = if aerial { 6 } else { 2 };
        let min = GetLevelData(s, col, s.level, Some(m));
        let limit = GetUniformVelocity(
            min as f32,
            GetLevelData(s, col + 1, s.level, Some(m)) as f32,
            n,
            max);
        self.timer
            .setParameter(GetIntData(s, 2, Some(m)), limit, false, true);
        if aerial {
            r.movement
                .set_animation_rate(self.speed, &mut r.resources)?;
        }
        Ok(())
    }

    /// 71DC1C、71E690 同一积分器，只在控制席每四发写一次 1A。
    fn fire(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        env: &mut PlayerSkillEnvironment,
        gun: &Gunner,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let aerial = self.stage == Stage::Aerial;
        let elapsed = ChargeTime::elapsed(&r.resources);
        self.elapsed +=
            (elapsed.wrapping_sub(self.previous).wrapping_mul(self.speed) / 1000) as f32;
        self.previous = elapsed;
        let shot = self.timer.isOnEvent(truncate_i32(f64::from(self.elapsed)));
        if !aerial {
            let hand = (self.timer.count() > 0).then_some(self.timer.count() % 2 == 1);
            super::ranger_rapid::walk_motion(r, fx, gun, hand)?;
            // 710944 把 +3818 设为 -1，64 不接收移动射击的 1A。709477 仍须写回附层的零透明度。
            super::ranger_rapid::body_alpha(fx, gun, 0);
            SetCustomDamageType(&mut r.resources.motions, Some(1), now)?;
        }
        let m = &mut env.modifier;
        if shot {
            if IsMyControlObject(r) && self.timer.count() % 4 == 0 {
                let rate = self.repeat.rate(GetObjectTime(r)) as f32;
                if rate.is_finite() {
                    self.adjust(r, gun, m, rate)?;
                    if let Some(identity) = r.network_identity {
                        self.pending = Some(SkillEffectPacket {
                            identity,
                            skill: DESPERADO as u8,
                            data: rate.to_le_bytes(),
                        });
                    }
                }
            }
            if aerial {
                self.fire_aerial(r, world, m, gun)?;
            } else {
                super::ranger_rapid::fire_walk(
                    r,
                    world,
                    fx,
                    m,
                    gun,
                    self.timer.count() % 2 == 1,
                    DESPERADO,
                )?;
            }
        }
        // 722C26、723A10 使用角色时钟，不受已经积累的射击时间缩放。
        if IsMyControlObject(r)
            && (IsEnterCommand(&r.checker.commands[r.bindings.attack])
                || r.skill_input
                    .match_skill(DESPERADO, &mut r.skills, &r.checker, None, env)?
                    .is_some())
        {
            self.repeat.press(GetObjectTime(r));
        }
        if IsMyControlObject(r) && self.timer.isEnd() {
            let phase = if let Stage::Walk(n) = self.stage {
                n + 1
            } else {
                LAND
            };
            AddSetStatePacketActiveObject(
                &mut r.queue,
                CharacterState::for_job(GunnerState::Desperado),
                vec![phase],
                0,
                true,
            );
        }
        Ok(())
    }

    /// 71E753…71E959。一枚 PTL 对象和两份独立枪口，复制席只登记显示，等待对象 15。
    fn fire_aerial(
        &self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        gun: &Gunner,
    ) -> Result<()> {
        let origin = r.position();
        let now = r.resources.now_ms;
        if IsMyControlObject(r) {
            let first = world.instances.len();
            let emitter = &gun.emitters[0];
            emitter.emit(
                &mut Emitter::new(now),
                world,
                now,
                origin.map(|v| v as f32),
                GetDirection(&r.resources) == MovementDirection::Right,
                || r.damage.random_value(),
            )?;
            for o in &mut world.instances[first..] {
                gun.install_shot(o, r, m, 0, Some(DESPERADO), false)?;
                if let Some(owner) = r.network_identity {
                    emitter.register_emission(o, owner)?;
                }
            }
        }
        r.resources.play("R_SG_GUN_SHOT");
        for _ in 0..2 {
            let angle =
                interpolate_range(-0.875, 0.875, (r.damage.random_value() % 99) as i32, 100) as f32;
            let right = r.damage.random_value() & 1 == 0;
            let mut effect = self.aerial.AddDrawOnlyAniFromParent(now, origin, [0; 3], right)?;
            SetfRotateAngle(&mut effect.animation, angle);
            // following 已进入首帧，按 ADE170 在同一时刻改变速度，不重新初始化时间轴。
            effect
                .animation
                .setSpeedRate(r.resources.animation_percent, now)?;
            world.effects.push(effect);
        }
        Ok(())
    }

    /// 71ACC5 与 71E9AE 都调用 709B20。只有收尾帧另外创建敲枪动画，提前终止仍恢复全部目标。
    fn release(&mut self, r: &mut CharacterRuntime, world: &mut ObjectWorld) -> Result<()> {
        let now = r.resources.now_ms;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let victims = Targets::replace(&mut self.victims).take();
        for (id, mut position, height) in victims {
            let target = GraphicReference {
                object: GraphicObject::Network(id),
                before: false,
            };
            // 709E31…709F5C 以目标半高为 Z 偏移，目标高度驱动尺寸。整段 ANI 共用一次角度。
            position[2] += height / 2;
            let mut burst = self.burst.referenced(now, position, right, Some(target))?;
            SetfRotateAngle(
                &mut burst.animation,
                interpolate_range(-0.2, 0.2, (r.damage.random_value() % 99) as i32, 100) as f32,
            );
            burst.scale = interpolate_range(1., 2.5, height - 100, 150) as f32;
            world.effects.push(burst);
            r.resources.play("SG_MON_CRASH");
        }
        Ok(())
    }

    /// 71E2F2…71EAF6 的一次性帧事件与 7237E1 的控制席完成门。切到手炮立即请求站立。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        env: &mut PlayerSkillEnvironment,
        gun: &Gunner,
        map: Option<&CNRDMap>,
    ) -> Result<()> {
        if self.victims.closed() {
            self.release(r, world)?;
        }
        if self.stage == Stage::Idle || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        if r.resources.gunner_weapon == Some(GunnerWeapon::HandCannon) {
            AddSetStatePacketActiveObject(
                &mut r.queue,
                CharacterState::Standing,
                vec![],
                0,
                r.controlling,
            );
            return Ok(());
        }
        let now = r.resources.now_ms;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let body = r
            .resources
            .motions
            .motion_snapshot()
            .context("missing Desperado body")?;
        match self.stage {
            Stage::Ready(n) => {
                if !self.fired && GetCurrentFrameIndex(&body) >= if n == FIRST_WALK_READY { 6 } else { 3 } {
                    self.fired = true;
                    let (range, offset, tags) = match n {
                        FIRST_WALK_READY => (0..1, [63, 0], &["SG_CRASH", "SG_GUN_OVER_01"][..]),
                        SECOND_WALK_READY => (1..3, [0; 2], &["SG_GNSPIN_01", "GN_SJ_SPIN"][..]),
                        _ => (
                            3..4,
                            [0; 2],
                            &["GN_SJ_SPIN", "SG_GNSPIN_02", "SG_GUN_SPIN"][..],
                        ),
                    };
                    if n == FIRST_WALK_READY
                        && let Some(shake) = r.skills.skills[&DESPERADO].shake_screen(-1)
                    {
                        world.outputs.push((
                            0,
                            r.position(),
                            right,
                            crate::action::Command::Shake(shake),
                        ));
                    }
                    for tag in tags {
                        r.resources.play(tag);
                    }
                    PlayerEffects::start(
                        &mut fx.animations[self.first + range.start..self.first + range.end],
                        r,
                        1.,
                        0,
                        offset,
                    )?;
                }
                if n == JUMP_READY
                    && (self.distance.is_none()
                        || GetCurrentFrameIndex(&body) >= 10
                        || body.finished)
                {
                    if !self.reached && (GetCurrentFrameIndex(&body) >= 10 || body.finished) {
                        r.resources.play("SG_GNJUMP");
                        r.resources.play("GN_MIRACLE");
                        self.reached = true;
                    }
                    self.jump(r, world, map, body.finished)?;
                }
                if body.finished && IsMyControlObject(r) {
                    let (state, arg) = if n < JUMP_READY {
                        (GunnerState::WalkShoot, DESPERADO)
                    } else {
                        (GunnerState::Desperado, AERIAL)
                    };
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        CharacterState::for_job(state),
                        vec![arg],
                        0,
                        true,
                    );
                }
            }
            Stage::Walk(_) | Stage::Aerial => self.fire(r, world, fx, env, gun)?,
            Stage::Land => {
                if GetCurrentFrameIndex(&body) < 4
                    && r.vertical_motion == crate::physics::AxisMotionState::Blocked
                {
                    r.resources.motions.seek_frame(4, now)?;
                    r.resources.play("SG_GNLANDING");
                }
                if body.finished && IsMyControlObject(r) {
                    if self.victims.is_empty() {
                        AddSetStatePacketActiveObject(
                            &mut r.queue,
                            CharacterState::Standing,
                            vec![],
                            0,
                            true,
                        );
                    } else {
                        AddSetStatePacketActiveObject(
                            &mut r.queue,
                            CharacterState::for_job(GunnerState::Desperado),
                            vec![FINISH],
                            0,
                            true,
                        );
                    }
                }
            }
            Stage::Finish => {
                if !self.fired && GetCurrentFrameIndex(&body) >= 4 {
                    self.fired = true;
                    self.release(r, world)?;
                    let [x, y, z] = r.position();
                    let mut knock = self.knock.CreateDrawOnlyObject(
                        now,
                        [x + if right { 62 } else { -62 }, y, z + 141],
                        right,
                    )?;
                    knock.scale = 0.5;
                    world.effects.push(knock);
                    r.resources.play("SG_KNOCK");
                }
                if body.finished && IsMyControlObject(r) {
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        CharacterState::Standing,
                        vec![],
                        0,
                        true,
                    );
                }
            }
            Stage::Idle => {}
        }
        Ok(())
    }

    /// 71E791 的 15 接收分支只允许当前空中段平射 PTL，身份、运动和角度由发射器共用校验。
    pub(in crate::jobs) fn receive(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        gun: &Gunner,
        p: &PassiveObjectPacket,
    ) -> Result<bool> {
        if self.stage != Stage::Aerial {
            return Ok(false);
        }
        ensure!(
            !r.controlling
                && r.network_identity == Some(p.owner)
                && !world
                    .instances
                    .iter()
                    .any(|o| o.local_identity() == p.identity),
            "invalid Desperado owner or duplicate"
        );
        let s = &r.skills.skills[&DESPERADO];
        ensure!(
            self.received < crate::global::skill::GetLevelData(s, 7, s.level, Some(m)),
            "too many Desperado shots"
        );
        let o = gun.emitters[0].receive_emission(world, r.resources.now_ms, p.clone())?;
        gun.install_shot(o, r, m, 0, Some(DESPERADO), false)?;
        self.received += 1;
        Ok(true)
    }

    /// 70A563…70A68D 的 4BC280(1) 允许忽略抓取禁用位，未取得受体控制权时不提交反应。
    pub(crate) fn crash_lift(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        z: i32,
    ) -> Option<i32> {
        if !matches!(self.stage, Stage::Ready(_)) {
            return None;
        }
        Some((GetIntData(&r.skills.skills[&DESPERADO], 6, Some(m)) - z).max(30))
    }

    /// 70768E 按当前 +3414 挂接，只在同次觉醒内保留尚未收到 14 的接触。
    pub(crate) fn targets(&self) -> Option<std::sync::Weak<Targets>> {
        (!matches!(self.stage, Stage::Idle | Stage::Finish) && !self.victims.closed())
            .then(|| Arc::downgrade(&self.victims))
    }
}

impl PlayerCharacter {
    /// 71DCEF、71E74A 仅在四发边界有待发的 1A。
    pub(crate) fn take_desperado_speed(&mut self) -> Option<SkillEffectPacket<4>> {
        self.gunner_actions.desperado.as_mut()?.pending.take()
    }
    /// 708955 验证技能、角色身份和当前阶段。接收席不采集本地键盘或再次发送。
    pub fn receive_desperado_speed(&mut self, p: SkillEffectPacket<4>) -> Result<bool> {
        let (Some(state), Some(gun)) = (&mut self.gunner_actions.desperado, self.profession.gunner()) else {
            return Ok(false);
        };
        state.receive_desperado_speed(
            &mut self.runtime,
            gun,
            &mut self.skill_environment.modifier,
            p,
        )
    }
}

impl Desperado {
    /// 708955 只在移动或空中射击阶段消费本角色的四字节速度通知。
    fn receive_desperado_speed(
        &mut self,
        r: &mut CharacterRuntime,
        gun: &Gunner,
        m: &mut SkillModifierChain,
        p: SkillEffectPacket<4>,
    ) -> Result<bool> {
        let rate = f32::from_le_bytes(p.data);
        if IsMyControlObject(r)
            || r.network_identity != Some(p.identity)
            || p.skill != DESPERADO as u8
            || !matches!(self.stage, Stage::Walk(_) | Stage::Aerial)
            || !rate.is_finite()
            || rate < 0.
        {
            return Ok(false);
        }
        self.adjust(r, gun, m, rate)?;
        Ok(true)
    }
}

#[cfg(test)]
#[path = "awakening_test.rs"]
mod tests;
