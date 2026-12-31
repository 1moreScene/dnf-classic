//! 713C80…715DB5 的双枪极舞刃。角色附加对象、动作阶段、定点子弹分别拥有寿命与命中表。
use dnf_pvf::equipment::change_status as stat;
use crate::jobs::constants::gunner as skill_id;
use crate::character::movement_control::RateSource;
use crate::global::animation::{
    GetCurrentAnimation, GetDelaySum, ProcAnimation, Rewind,
};
use crate::global::attack::SetCurrentAttackPower;
use crate::global::effects::flashScreen;
use crate::global::motion::{GetOppositeDirection, SetZVelocity};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use super::GunnerState as G;
use crate::passive_object::{TWIN_BLADE, TWIN_TRACE, TWIN_GUN, TWIN_DASH_GUN, TWIN_JUMP_GUN};
use crate::{
    character::{
        StateRequest, StateRequestQueue,
        action_effects::{FlashScreen, FrameAfterimageParameters},
        action_entry::{ActionEntryEnvironment, ActionEntryRequest, CommonActionState},
        actions::{CommonActionControl, CommonCommandMatches},
        charge::{ChargeInput, ChargeTime, SkillHold},
        motion_player::AttackSelection,
        movement::{MovementAxisParameters, MovementDirection as D},
        movement_control::MovementAxisControl,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime as Runtime,
        runtime_resources::CharacterResources,
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        skill_use::{SkillShortcut, SkillUseOptions},
        state::{CharacterState as C, GravityMode, JumpMode, JumpPhase, PauseKind},
    },
    jobs::{
        basic,
        gunner::{Gunner, ranger_rapid},
        player::{EffectAnimation, PlayerEffects, SuctionTarget},
    },
    passive_object::{EffectClip, ObjectDefinition, ObjectWorld},
    skill::SkillModifierChain,
};
use G::{
    TwinDashGun, TwinDashKnife, TwinFinish, TwinGun, TwinHawk, TwinJumpGun, TwinJumpKnife,
    TwinKnife, TwinSomersault, TwinStart, TwinThrow,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{SkillEffectPacket, StationaryObjectPacket};
use dnf_pvf::{Archive, sd::Document};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
mod advance;
mod control;
mod objects;
pub(in crate::jobs) use control::handles;
pub(in crate::jobs) use crate::jobs::constants::at_gunner::TWIN_GUN_BLADE as ID;
/// 状态 46、49、52、53 以首项选择动作，短刀最多四段；55 单独解释终结连射。
const OPENING: i32 = 0;
const FOLLOW_UP: i32 = 1;
const KNIFE_MULTI_HIT: i32 = 2;
const KNIFE_FINAL: i32 = 3;
const FINISH_START: i32 = 0;
const FINISH_RAPID: i32 = 1;
const FINISH_RAPID_LAST: i32 = 2;
const FINISH_FINAL: i32 = 3;

const ROOT: &str = "character/gunner/effect/animation/attwingunblade/";
const KNIFE_LAYERS: [usize; 4] = [5, 5, 3, 3]; // DD4D7C
const GUN_POSES: [&str; 9] = [
    "readystay",
    "readyfront",
    "readyback",
    "leftstay",
    "leftfront",
    "leftback",
    "rightstay",
    "rightfront",
    "rightback",
];

pub(in crate::jobs) struct TwinGunblade {
    sd: Document,
    gunshot: EffectClip,
    final_effect: EffectClip,
    finish_hit: EffectClip,
    knife_hit: [EffectClip; 2],
    visual: crate::random::SeededRandom,
    attacks: Vec<u32>,
    slots: BTreeMap<String, usize>,
    rapid_slots: [[usize; 3]; 4],
    definitions: Vec<Arc<ObjectDefinition>>,

    keys: ChargeInput,
    phase: i32,
    event: usize,
    pose: usize,
    hand: bool,
    shots: i32,
    next: i32,
    fired: Option<i32>,
    pending: Option<i32>,
    notify: bool,
    timer: crate::interval_timer::IntervalTimer,
    rapid: i32,
    presses: crate::character::repeat_input::RepeatInput,
    active: bool,
    pull: BTreeSet<[u16; 2]>,
    force: Option<[i32; 3]>,
    pub(in crate::jobs) seen: BTreeMap<[u16; 2], u16>,
    received: usize,
    shade: Option<FlashScreen>,
    viewer: bool,
}

/// 角色固定伤害走 4D9B00/562760，使用当前模式和装备修正后的实际等级。
fn damage(r: &Runtime, m: &mut SkillModifierChain, col: i32) -> Result<i32> {
    Ok(crate::global::skill::GetPower(GetSkill(&r.skills, ID).context("missing TwinGunblade")?, col, Some(m)))
}

/// 6FE1A0 在技能使用通知落地时覆盖三种派生技能的冷却，不改动 SKL。
pub(in crate::jobs) fn cooldown(r: &Runtime, m: &mut SkillModifierChain, id: i32) -> Option<i32> {
    if !r.common_skills.active(ID) {
        return None;
    }
    let col = match id {
        skill_id::WINDMILL => 2,
        skill_id::PUNISHER => 3,
        skill_id::FAST_KNEE => 4,
        _ => return None,
    };
    Some(crate::global::skill::GetIntData(GetSkill(&r.skills, ID)?, col, Some(m)))
}

impl TwinGunblade {
    /// 只在职业 5 已学觉醒时读取 CHR。动作与装备层仍由角色动作播放器统一选择。
    pub(in crate::jobs) fn load(
        a: &Archive,
        r: &mut Runtime,
        e: &mut PlayerEffects,
    ) -> Result<Self> {
        let sd = Document::parse(&a.read("data/skill/gunner.sd")?)?;
        let now = r.resources.now_ms;
        for i in 66..=93 {
            r.resources.motions.load_extra(a, i, now)?;
        }
        let attacks = (10..=21)
            .map(|n| {
                r.resources
                    .load_attack(a, AttackSelection::Extra(n))?
                    .context("missing TwinGunblade ATK")
            })
            .collect::<Result<_>>()?;
        let mut names: Vec<_> = ["dash", "dashattackgun", "jumpattackgun"]
            .into_iter()
            .map(str::to_string)
            .collect();
        for (n, count) in KNIFE_LAYERS.into_iter().enumerate() {
            for i in 1..=count {
                names.push(format!("attackknife{}-{i}", n + 1));
            }
        }
        for suffix in GUN_POSES {
            names.push(format!("attackgun{suffix}"));
        }
        for (key, n) in [
            ("start", 3),
            ("dashattackknife", 2),
            ("jumpattackknife", 3),
            ("attackgunfinish", 2),
            ("sumersault", 4),
            ("throwgun1-", 3),
            ("throwgun2-", 5),
            ("gunhawk", 3),
            ("finishstart", 2),
            ("finishrapid", 5),
            ("finishrapideffect", 3),
            ("finishfinal", 5),
        ] {
            for index in 1..=n {
                names.push(format!("{key}{index}"));
            }
        }
        let mut slots = BTreeMap::new();
        for key in names {
            let path = format!("{ROOT}{key}.ani");
            let effect = EffectAnimation::load(a, path, 1, now)?;
            slots.insert(key, e.animations.len());
            e.animations.push(effect);
        }
        // 7157DD…7158DF 四组不同相位的时钟，1 与 2 共用位置，3 另行取样。只共享只读帧。
        let rapid_slots = std::array::from_fn(|group| {
            std::array::from_fn(|part| {
                let index = slots[&format!("finishrapideffect{}", part + 1)];
                if group == 0 {
                    return index;
                }
                let copy = e.animations[index].clone();
                let n = e.animations.len();
                e.animations.push(copy);
                n
            })
        });
        let definitions = (TWIN_BLADE..=TWIN_JUMP_GUN)
            .map(|n| ObjectDefinition::load(a, n).map(Arc::new))
            .collect::<Result<_>>()?;
        Ok(Self {
            sd,
            gunshot: EffectClip::load(
                a,
                "character/gunner/effect/animation/attwingunblade/gunshoot.ani",
            )?,
            final_effect: EffectClip::load(
                a,
                "character/gunner/effect/animation/attwingunblade/finishfinaleffect.ani",
            )?,
            finish_hit: EffectClip::load(
                a,
                "character/gunner/effect/animation/attwingunblade/finishhit.ani",
            )?,
            knife_hit: [
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/attwingunblade/knifehit.ani",
                )?,
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/attwingunblade/knifehitfinish.ani",
                )?,
            ],
            visual: crate::random::SeededRandom {
                seed: crate::random::INITIAL_GLOBAL_RANDOM_SEED,
            },
            attacks,
            slots,
            rapid_slots,
            definitions,
            keys: Default::default(),
            phase: OPENING,
            event: 0,
            pose: 0,
            hand: false,
            shots: 0,
            next: 0,
            fired: None,
            pending: None,
            notify: false,
            timer: crate::interval_timer::IntervalTimer::new(0, 0, true, false),
            rapid: 0,
            presses: Default::default(),
            active: false,
            pull: Default::default(),
            force: None,
            seen: Default::default(),
            received: 0,
            shade: None,
            viewer: false,
        })
    }

    /// 70CD52 退出必杀时结束变身。其他动作仅撤销自己的附层、吸附名单和发射准备。
    pub(in crate::jobs) fn leave(&mut self, r: &mut Runtime, e: &mut PlayerEffects, next: C) {
        let prior = GetState(&r.action).job::<G>();
        if prior == Some(TwinFinish) && next != GetState(&r.action) || next == C::Dead {
            r.common_skills.remove_effect(ID);
            if let Some(frames) = &mut e.frame_afterimages
                && prior == Some(TwinFinish)
            {
                frames.endCreateSpectrum();
            }
            self.clear_shade(e, None);
        }
        if next.job::<G>() == Some(TwinJumpGun) && prior != Some(TwinJumpGun) {
            self.shots = 0;
        }
        for &slot in self.slots.values() {
            e.animations[slot].attached = false;
        }
        if prior == Some(TwinFinish) {
            for &i in self.rapid_slots.iter().flatten() {
                e.animations[i].attached = false;
            }
        }
        // 15 的网络身份在同房退场和重新发动之间仍要去重，换房交给 room 统一清理。
        self.pending = None;
        self.force = None;
        self.pull.clear();
        self.event = 0;
        self.received = 0;
        if next == C::Dead {
            self.active = false;
        }
    }

    /// 71AC2A 的常驻遮罩只属于本人。720CF5 直接撤下，71AC90 令原闪屏跳到第 2 帧。
    fn clear_shade(&mut self, e: &mut PlayerEffects, fade: Option<i32>) {
        if let Some(shade) = self.shade.take() {
            e.finish_screen_flash(shade, fade);
        }
    }

    /// 7177CF 在公共跑动已经设置朝向和速度后，替换动作与第一附层。
    pub(in crate::jobs) fn running(&self, r: &mut Runtime, e: &mut PlayerEffects) -> Result<()> {
        if r.common_skills.active(ID) {
            basic::select_extra_motion(r, 67)?;
            self.attach(r, e, "dash", 1, [0; 2])?;
        }
        Ok(())
    }

    /// 71ABF6 结束时刷新普通技能允许表。房间切换保留尚未到期的角色附加对象。
    pub(in crate::jobs) fn prepare(
        &mut self,
        r: &mut Runtime,
        e: &mut PlayerEffects,
    ) -> Result<()> {
        let active = r.common_skills.active(ID);
        if self.active != active {
            self.active = active;
            if !active {
                self.clear_shade(e, Some(r.resources.now_ms));
            }
            r.refresh_availability(&super::CNAtGunner)?;
            self.refresh(r)?;
        }
        if active
            && self.viewer
            && GetState(&r.action).job::<G>() != Some(TwinFinish)
            && self.shade.is_none()
        {
            let now = r.resources.now_ms;
            let shade = FlashScreen {
                origin: r.position(),
                start: now,
                spans: [500, 600000, 500],
                rgba: [0, 0, 0, 80],
                effect: 0,
                layer: dnf_pvf::town::Layer::Bottom,
            };
            self.shade = Some(shade);
            flashScreen(e, false, shade);
        }
        Ok(())
    }

    /// +104 将原 ATTwinGunblade 动作按指定层挂到同一个角色，不创建新的碰撞身份。
    fn attach(
        &self,
        r: &Runtime,
        e: &mut PlayerEffects,
        name: &str,
        layer: i32,
        offset: [i32; 2],
    ) -> Result<()> {
        let fx = &mut e.animations[self.slots[name]];
        fx.layer = layer;
        fx.offset = offset;
        Rewind(&mut fx.animation, r.resources.now_ms)?;
        fx.animation
            .setSpeedRate(r.resources.animation_percent, r.resources.now_ms)?;
        ProcAnimation(&mut fx.animation, r.resources.now_ms)?;
        fx.attached = true;
        Ok(())
    }

    /// 713EA1…715CA2 依原层序装配编号附层。主体和附层的起点来自同一动作时钟。
    fn layers(&self, r: &Runtime, e: &mut PlayerEffects, key: &str, order: &[i32]) -> Result<()> {
        for (index, &layer) in order.iter().enumerate() {
            self.attach(r, e, &format!("{key}{}", index + 1), layer, [0; 2])?;
        }
        Ok(())
    }

    /// 700E23…700E58 的 +104 第七参也为零。静止枪身的单帧结束后，仍等换姿或离开动作才卸下。
    fn gun_pose(
        &mut self,
        r: &Runtime,
        e: &mut PlayerEffects,
        pose: usize,
        time: ranger_rapid::WalkTime,
    ) -> Result<()> {
        e.animations[self.slots[&format!("attackgun{}", GUN_POSES[self.pose])]].attached = false;
        self.pose = pose;
        let name = format!("attackgun{}", GUN_POSES[pose]);
        self.attach(r, e, &name, 1, [0; 2])?;
        let animation = &mut e.animations[self.slots[&name]].animation;
        animation.detach_on_finish = false;
        animation.sample_elapsed(time.elapsed(animation), r.resources.now_ms)
    }

    /// 714591 移动射击采用自身两轴参数，动作倍率另读 S12。
    fn moving_gun(&self, r: &mut Runtime, m: &mut SkillModifierChain) -> Result<()> {
        for (axis, (straight_speed, diagonal_speed)) in
            [(143, 119), (114, 95)].into_iter().enumerate()
        {
            r.movement.SetStaticMoveInfo(
                axis,
                MovementAxisControl {
                    parameters: MovementAxisParameters {
                        straight_speed,
                        diagonal_speed,
                        acceleration: 0,
                    },
                    accept_direction_input: true,
                    stop_at_zero_velocity: false,
                },
                &mut r.physics,
            )?;
        }
        let factor = GetIntData(&r.skills.skills[&ID], 12, Some(m)) as f32 * 0.01;
        r.movement.SetStaticSpeedInfo([RateSource::Movement as i32, RateSource::Movement as i32],
            [1000; 2],
            [factor; 2],
            &mut r.physics,
            &mut r.resources,
        )
    }

    /// 714150…714F6E 的移动、反冲与重力读取 gunner.sd，空中阶段不改变水平朝向。
    fn motion(
        &self,
        r: &mut Runtime,
        m: &mut SkillModifierChain,
        g: G,
        args: &[i32],
    ) -> Result<()> {
        let facing = GetDirection(&r.resources);
        let [x, y] = r.resources.input_directions;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [D::Stopped; 2])?;
        r.movement
            .SetStaticSpeedInfo([RateSource::JumpAttack as i32, RateSource::JumpAttack as i32], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        let value = |name: &str| self.sd.int(&format!("tb {name}"));
        match g {
            TwinGun if self.phase == OPENING => self.moving_gun(r, m)?,
            TwinDashKnife | TwinDashGun => {
                let name = if g == TwinDashKnife {
                    "dash attack knife"
                } else {
                    "dash attack gun"
                };
                for (i, axis) in ["x", "y"].iter().enumerate() {
                    let velocity = value(&format!("{name} {axis} velocity"))?;
                    let accel = if g == TwinDashKnife {
                        value(&format!("{name} {axis} accel"))?
                    } else {
                        0
                    };
                    basic::decelerate(r, i, velocity, accel)?;
                }
                basic::directions(r, [facing, y])?;
                if g == TwinDashGun {
                    let gravity = value("dash attack gun gravity")?;
                    r.action.SetZAccel(
                        GravityMode::Explicit,
                        gravity,
                        &mut r.physics,
                        &mut r.resources,
                    )?;
                    let half = GetCurrentAnimation(&r.resources.motions)
                        .context("missing dash motion")?
                        .1
                        .clip
                        .duration_ms()
                        / 2;
                    let v = crate::physics::control::vertical_time_velocity(gravity, half)
                        .context("invalid dash gravity")?;
                    SetZVelocity(&mut r.physics, v)?;
                }
            }
            TwinJumpKnife => {
                basic::decelerate(r, 0, value("jump attack knife x velocity")?, 0)?;
                basic::directions(r, [facing, D::Stopped])?;
                SetZVelocity(
                    &mut r.physics,
                    value("jump attack knife z velocity")? as f32,
                )?;
            }
            TwinJumpGun => {
                let speed = if x == GetOppositeDirection(facing) {
                    value("jump attack gun x velocity1")?
                } else if x == D::Stopped {
                    value("jump attack gun x velocity2")?
                } else {
                    0
                };
                basic::decelerate(r, 0, speed, 0)?;
                basic::directions(r, [GetOppositeDirection(facing), D::Stopped])?;
                r.action.SetZAccel(
                    GravityMode::Explicit,
                    value("jump attack gun gravity")?,
                    &mut r.physics,
                    &mut r.resources,
                )?;
                SetZVelocity(&mut r.physics, value("jump attack gun z velocity")? as f32)?;
            }
            TwinSomersault => {
                let (v, gravity) = if self.phase == OPENING {
                    (0, 0)
                } else {
                    (
                        value(if args[1] == 0 {
                            "sumersault min z velocity"
                        } else {
                            "sumersault max z velocity"
                        })?,
                        value("sumersault gravity")?,
                    )
                };
                r.action.SetZAccel(
                    GravityMode::Explicit,
                    gravity,
                    &mut r.physics,
                    &mut r.resources,
                )?;
                SetZVelocity(&mut r.physics, v as f32)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// 05 的状态和段号同时确定 CHR 主体、ATK 和 SKL 列。数值按进入每一段时的装备重新取样。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut Runtime,
        entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
        gun: &Gunner,
    ) -> Result<()> {
        let g = entry.state.job::<G>().context("invalid gunner state")?;
        let args = &entry.arguments;
        self.phase = args.first().copied().unwrap_or(OPENING);
        let n = self.phase as usize;
        let (motion, attack) = match g {
            TwinStart => (66, None),
            TwinKnife => (68 + n, Some((10 + n, 8 + self.phase))),
            TwinDashKnife => (72, Some((15, 7))),
            TwinJumpKnife => (73, Some((16, 19))),
            TwinGun => (if self.phase == OPENING { 74 } else { 83 }, None),
            TwinDashGun => (84, None),
            TwinJumpGun => (85, None),
            TwinSomersault => (86 + n, (self.phase == FOLLOW_UP).then_some((17, 3))),
            TwinThrow => (88 + n, Some((18 + n, 4 + self.phase))),
            TwinHawk => (90, None),
            TwinFinish => (
                [91, 92, 92, 93][n],
                Some(if self.phase == FINISH_FINAL { (21, 18) } else { (20, 17) }),
            ),
            _ => anyhow::bail!("unexpected TwinGunblade action"),
        };
        basic::begin_extra(r, motion, attack.map(|(a, _)| self.attacks[a - 10]))?;
        if let Some((_, col)) = attack {
            let power = damage(r, m, col)? as f32;
            SetCurrentAttackPower(&mut r.resources.motions.attack, power);
        }
        self.motion(r, m, g, args)?;
        basic::finish_motion(r, entry)?;
        let skill = GetSkill(&r.skills, ID).context("missing TwinGunblade")?;
        match g {
            TwinStart => {
                let changes = [stat::ATTACK_SPEED, stat::MOVE_SPEED, stat::STUCK_RESISTANCE]
                    .into_iter()
                    .enumerate()
                    .map(|(i, kind)| crate::global::status::CreateChangeStatus(
                        kind,
                        false,
                        GetLevelData(skill, i as i32, skill.level, Some(m)) as f32,
                    ))
                    .collect();
                r.common_skills.timed_changes(
                    ID,
                    r.resources.now_ms,
                    GetIntData(skill, 0, Some(m)),
                    changes,
                );
                self.active = true;
                self.layers(r, e, "start", &[1, -1, 2])?;
            }
            TwinKnife => self.layers(
                r,
                e,
                &format!("attackknife{}-", n + 1),
                &(1..=KNIFE_LAYERS[n] as i32).collect::<Vec<_>>(),
            )?,
            TwinDashKnife => self.layers(r, e, "dashattackknife", &[1, 2])?,
            TwinJumpKnife => self.layers(r, e, "jumpattackknife", &[1, -1, 2])?,
            TwinGun if self.phase == OPENING => {
                self.shots = 0;
                self.fired = None;
                self.notify = false;
                self.hand = false;
                // 714728 → 700CD0 同时安装 74 的线条和枪身。
                ranger_rapid::body(r, e, gun, 0, ranger_rapid::WalkTime::Elapsed(0))?;
                self.gun_pose(r, e, 0, ranger_rapid::WalkTime::Elapsed(0))?;
                // 5C37C0 由控制席发一次，观察席的发射时刻由对应 1A 到达时设置。
                if IsMyControlObject(r) {
                    self.schedule(r, 0)?;
                }
                r.resources.play("FG_TWINGUN_SHOT");
            }
            TwinGun => self.layers(r, e, "attackgunfinish", &[1, -1])?,
            TwinDashGun => self.attach(r, e, "dashattackgun", 1, [0; 2])?,
            TwinJumpGun => {
                self.shots += 1;
                self.attach(r, e, "jumpattackgun", 1, [0; 2])?;
                r.resources.play("FG_TWINGUN_SHOT_JUMP");
                for p in [[61, 0, 29], [71, 0, 32]] {
                    self.shot(r, w, m, TWIN_JUMP_GUN as u16, 16, p, false)?;
                }
            }
            TwinSomersault if self.phase == FOLLOW_UP => self.layers(r, e, "sumersault", &[-1, 1, 2, 3])?,
            TwinThrow => {
                if self.phase == OPENING {
                    self.layers(r, e, "throwgun1-", &[1, -1, 2])?;
                    e.animations[self.slots["throwgun1-3"]].offset = [20, -104];
                } else {
                    self.layers(r, e, "throwgun2-", &[1, -1, 2, 2, 2])?;
                    e.animations[self.slots["throwgun2-5"]].offset = [0, -104];
                    self.force = Some([7, 5, 6].map(|i| GetIntData(skill, i, Some(m))));
                }
            }
            TwinHawk => self.layers(r, e, "gunhawk", &[1, -1, 2])?,
            TwinFinish => match self.phase {
                FINISH_START => {
                    self.presses.reset(r.resources.now_ms);
                    self.rapid = 0;
                    e.frame_afterimages = Some(crate::global::animation::SetParameterOcularSpectrum(FrameAfterimageParameters {
                        duration: 100,
                        interval: 40,
                        rgb_ms: 100,
                        colors: [[255, 255, 255, 150], [255, 255, 255, 0]],
                    }));
                    self.layers(r, e, "finishstart", &[1, 2])?;
                }
                FINISH_RAPID | FINISH_RAPID_LAST => {
                    self.rapid += 1;
                    let count = GetIntData(skill, 16, Some(m));
                    ensure!(count > 0, "invalid TwinGunblade hit count");
                    let clock = &GetCurrentAnimation(&r.resources.motions)
                        .context("missing rapid motion")?
                        .1;
                    self.timer
                        .setParameter(GetDelaySum(clock) / count, count - 1, true, false);
                    self.timer.resetInstant(0);
                    if self.phase == FINISH_RAPID {
                        self.start_rapid_layers(e, r.resources.now_ms)?;
                    }
                    let slots: &[(usize, i32)] = if self.phase == FINISH_RAPID {
                        &[(1, 1), (2, 2), (3, 2)]
                    } else {
                        &[(5, -1), (4, 1), (2, 2), (3, 2)]
                    };
                    for &(i, l) in slots {
                        self.attach(r, e, &format!("finishrapid{i}"), l, [0; 2])?;
                    }
                }
                _ => self.layers(r, e, "finishfinal", &[1, -1, 2, 3, 3])?,
            },
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "dual_blade_test.rs"]
mod tests;
