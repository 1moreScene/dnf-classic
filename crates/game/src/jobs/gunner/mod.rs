//! 男神枪手的构造参数、职业状态与初始技能。
use crate::jobs::constants::gunner as skill_id;
pub(super) use crate::jobs::constants::gunner::HIT_ON_SUB_WEAPON;

use crate::global::object::{GetDirection, IsMyControlObject};
use super::{
    JumpFrames,
    basic::{ActionTable, Launch, initial_job},
};
use crate::character::state::{CharacterState, JobState};
use anyhow::Result;

/// 05 确认的射击目标。受体先在观察席死亡时，已发出的 05、15 仍可能在路上。
/// 退出动作即清空，旧身份只能校验本段射击，不能恢复拘束或参与位置跟随。
#[derive(Clone, Copy, Debug, Default)]
enum GrabShotTarget<T> {
    #[default]
    Empty,
    Held(T),
    Released(T),
}

impl<T: Copy> GrabShotTarget<T> {
    /// 当前仍可跟随施放者的受体。
    fn held(&self) -> Option<T> {
        match self {
            Self::Held(t) => Some(*t),
            _ => None,
        }
    }

    /// 只供本次已确认的发射与接收使用，不能由后续射击包另选目标。
    fn shot(&self) -> Option<T> {
        match self {
            Self::Held(t) | Self::Released(t) => Some(*t),
            Self::Empty => None,
        }
    }

    /// 721C3C 由控制席判断是否续射。观察席只解绑，等发射方结束动作。
    fn release(&mut self, controlling: bool) {
        if let Self::Held(t) = *self {
            *self = if controlling { Self::Empty } else { Self::Released(t) };
        }
    }
}


super::basic::job_state! {
    pub enum GunnerState {
        Windmill = 19,
        AerialKnee = 20,
        TryTread = 21,
        TreadShoot = 22,
        FastKnee = 23,
        RandomShoot = 24,
        BulletGuard = 25,
        SubWeapon = 26,
        WalkShoot = 27,
        NormalAttackSkill = 28,
        Robot = 29,
        SubWeaponRecoil = 30,
        CrossShoot = 31,
        ReloadGrenade = 32,
        Desperado = 33,
        GaebolgPunch = 34,
        BlackRose = 35,
        Extruder = 36,
        MultiHeadShot = 37,
        /// 男女共用的技能 35，对应浮空劫击与音速劫击。
        AirRaid = 38,
        C4Remote = 39,
        CounterShoot = 40,
        DoubleGunhawk = 41,
        GrenadeAir = 42,
        G0 = 43,
        AncientTrigger = 44,
        TwinStart = 45,
        TwinKnife = 46,
        TwinDashKnife = 47,
        TwinJumpKnife = 48,
        TwinGun = 49,
        TwinDashGun = 50,
        TwinJumpGun = 51,
        TwinSomersault = 52,
        TwinThrow = 53,
        TwinHawk = 54,
        TwinFinish = 55,
    }
}

pub(super) use crate::jobs::constants::gunner::LIFT_SHOT;
pub(super) use crate::jobs::constants::gunner::HEAD_SHOT;
mod callbacks;
#[path = "common/casting/mod.rs"]
mod casting;
#[path = "common/grab/mod.rs"]
mod grab;
pub(crate) use callbacks::Actions;
pub(in crate::jobs) use callbacks::InputFrame;
mod common;
pub(in crate::jobs) use common::{Melee, process_ground};
pub(super) use common::fast_knee::FAST_KNEE;
pub(super) const TABLE: ActionTable = ActionTable {
    jump: JumpFrames {
        start: 1,
        fall: 7,
        landing: 13,
    },
    combo: crate::jobs::basic::AttackCancelFrames(&[]),
    dash: 8,
    death: "R_GN_DIE",
    // 707E9D 起的职业构造字段。
    sounds: crate::character::runtime_resources::CharacterSounds {
        attack: "",
        jump: "GN_JUMP",
        back_step: "GN_BACK_STEP",
        jump_attack: "",
        dash_attack: "R_GN_SLIDING",
        damage: "R_GN_DMG",
        no_mana: "R_GN_NOMANA",
        cool_time: "R_GN_NOMANA",
    },
    release: [0, 0],
    forward: [0, 0],
};
// 6FD550 两个职业共用同一组取消关系。每次向本职业的技能管理器查询实际等级。
macro_rules! gunner_job {
    ($name:ident, $enable:path) => {
        initial_job!(
            $name, GunnerState,
            [skill_id::LIFT_SHOT, skill_id::CANCEL_LIFT_SHOT],
            [skill_id::WINDMILL, skill_id::CANCEL_WINDMILL],
            [super::gunner::FAST_KNEE, skill_id::CANCEL_FAST_KNEE],
            [skill_id::PUNISHER, skill_id::CANCEL_TREAD_SHOOT],
            [skill_id::TURNING_SHOOT, skill_id::CANCEL_HEAD_SHOT],
            [skill_id::HEAD_SHOT, skill_id::CANCEL_HEAD_SHOT],
            [skill_id::GATLING, skill_id::CANCEL_GATLING],
            [skill_id::FLAME_THROWER, skill_id::CANCEL_FLAME_THROWER],
            [skill_id::STEYR, skill_id::CANCEL_STEYR],
            [skill_id::LAUNCHER_CANNON, skill_id::CANCEL_CANNON_BALL],
            [skill_id::BBQ, skill_id::CANCEL_BBQ],
            [skill_id::CROSS_SHOOT, skill_id::CANCEL_CROSS_SHOT],
            [skill_id::GRENADE, skill_id::CANCEL_GRENADE],
            [skill_id::GRENADE_WATER, skill_id::CANCEL_GRENADE],
            [skill_id::GRENADE_LIGHT, skill_id::CANCEL_GRENADE],
            // 6FD5DF、6FD6F3、6FD835：两种喷火器共用 17，其余三种各查对应被动。
            [skill_id::FLAME_THROWER_BOOST, skill_id::CANCEL_FLAME_THROWER],
            [skill_id::LASER_RIFLE, skill_id::CANCEL_LASER_RIFLE],
            $enable
        );
    };
}
pub(super) use gunner_job;
gunner_job!(CNGunner, super::gunner::enable_male);

/// 702420 在共用入口后按男枪技能表开放觉醒。7028EF、723E56 的地面条件与疯狂屠戮的连按分开。
fn enable_male(
    state: &crate::character::skill_availability::SkillAvailabilityState,
    access: &mut impl crate::character::skill_availability::SkillAvailabilityAccess,
) -> Result<()> {
    enable_common(state, access)?;
    ranger_awakening::enable(state, access)?;
    let ground = matches!(state.state, CharacterState::Standing | CharacterState::Running);
    // 723B2C、723CE7、723E56 只对男枪开放这三项地面觉醒，集中火力的续按由已有队伍判定。
    for id in [spitfire_squad::ROSE, launcher_satellite::LASER, mechanic::awakening::PUNCH] {
        access.set_optional_skill_enabled(id, ground)?;
    }
    ranger_hawk::enable(state, access)
}

/// 70D975 两职业均以 4 标识普通膝撞，BBQ 仅在试探动作共用攻击列。
/// 原职业入口的技能下标、参数与 CHR 资源索引。
pub(super) fn launch() -> Launch {
    Launch {
        preload: 0..9,
        state: CharacterState::for_job(GunnerState::AerialKnee),
        skill: skill_id::AERIAL_KNEE,
        passive: skill_id::CANCEL_AERIAL_KNEE,
        arguments: &[skill_id::AERIAL_KNEE],
        motion: 11,
        attack: 1,
        effects: &["character/gunner/effect/animation/aerialkneekick.ani"],
    }
}
#[path = "ranger/hawk/mod.rs"]
pub(in crate::jobs) mod ranger_hawk;
#[path = "common/ammo/mod.rs"]
pub(in crate::jobs) mod ammo;
#[path = "launcher/heavy/mod.rs"]
pub(in crate::jobs) mod heavy;
#[path = "launcher/laser/mod.rs"]
mod launcher_laser;
#[path = "launcher/satellite/mod.rs"]
pub(in crate::jobs) mod launcher_satellite;
#[path = "launcher/mastery/mod.rs"]
pub(crate) mod launcher;
#[path = "../at_gunner/launcher/overheat/mod.rs"]
pub(in crate::jobs) mod at_launcher_overheat;
#[path = "common/ordnance/mod.rs"]
pub(crate) mod ordnance;
#[path = "spitfire/squad/mod.rs"]
pub(in crate::jobs) mod spitfire_squad;
pub(in crate::jobs) mod spitfire;
pub(crate) mod mechanic;
#[path = "common/punisher/mod.rs"]
pub(in crate::jobs) mod punisher;
#[path = "ranger/dance/mod.rs"]
pub(in crate::jobs) mod at_ranger_dance;
#[path = "ranger/awakening/mod.rs"]
pub(crate) mod ranger_awakening;
#[path = "ranger/skills/mod.rs"]
pub(crate) mod ranger;
#[path = "common/projectile/mod.rs"]
mod projectile;
pub use heavy::BOOST_OBJECT;
pub(crate) use heavy::{STEYR, URANIUM};
pub(crate) use launcher_laser::EXTRUDER;
pub use projectile::{gunner_stationary_object, mechanic_air_object, gseries_stationary_object};
mod resources;
#[path = "common/shooting/mod.rs"]
mod shooting;
mod shortcut;
#[path = "ranger/rapid/mod.rs"]
pub(crate) mod ranger_rapid;
#[path = "common/slide/mod.rs"]
mod slide;
#[cfg(test)]
#[path = "learning_test.rs"]
mod learning_tests;
#[cfg(test)]
#[path = "switch_common_test.rs"]
mod switch_common_tests;
#[cfg(test)]
#[path = "switch_profession_test.rs"]
mod switch_profession_tests;
#[path = "common/windmill/mod.rs"]
mod windmill;
#[path = "ranger/sonic/mod.rs"]
pub(in crate::jobs) mod at_ranger_sonic;
pub(super) use shooting::{ADVANCED, GunResources, Gunner, LAUNCHER_CANNON, NAPALM};

use super::basic::{BasicJob, LaunchPhase, directions};
use super::player::PlayerEffects;
use crate::{
    character::{action_entry::ActionEntryRequest, movement_control::RateSource},
    skill::SkillModifierChain,
};
use crate::character::{movement::MovementDirection, runtime::CharacterRuntime};

/// DF2844 +648 → 6FE990。男女枪只限制武器部位，读取已进入的动作而非技能号或下一条请求。
pub(super) fn can_change_equipment(slot: u16, state: CharacterState) -> bool {
    slot != 9 || !(matches!(state, CharacterState::JumpAttack | CharacterState::NormalAttack)
        || matches!(
            state.job::<GunnerState>(),
            Some(GunnerState::TreadShoot | GunnerState::RandomShoot | GunnerState::WalkShoot
                | GunnerState::Desperado | GunnerState::MultiHeadShot)
        ))
}

/// 仅在本次技能起手采到前方向时保留，离开状态或同号重入即撤销。
pub(super) struct AerialKnee;

/// B134、70D975…70DBD1。20 的 BBQ 参数先由 Heavy 消费，普通膝撞与后撩踢各取本职业 CHR。
#[allow(non_snake_case)]
pub(super) fn onSetState_AerialKnee(
    job: BasicJob,
    r: &mut CharacterRuntime,
    request: ActionEntryRequest,
    attack: u32,
    modifier: &mut SkillModifierChain,
    effects: &mut PlayerEffects,
) -> Result<LaunchPhase> {
    job.launch().begin(
        r,
        &request,
        attack,
        modifier,
        RateSource::JumpAttack,
        |v, _| (v.percent(0), v.damage(3), v.level(2), 1. + v.level(1) as f32 * 0.01),
    )?;
    // 70DA8A、71EB01…71EB3C，播放门先于前移标志检查。
    r.resources.play(if job == BasicJob::AtGunner {
        "R_FG_MROSE"
    } else {
        "R_GN_JACKSPIKE"
    });
    r.resources.sound_at_frame(1, "JACKSPIKE_SWING");
    let facing = GetDirection(&r.resources);
    let forward = IsMyControlObject(r) && r.resources.input_directions[0] == facing;
    directions(r, [facing, MovementDirection::Stopped])?;
    super::basic::finish_motion(r, request)?;
    effects.attach(r, 1., 0)?;
    Ok(if forward {
        LaunchPhase::Gunner(AerialKnee)
    } else {
        LaunchPhase::Complete
    })
}

impl AerialKnee {
    /// B130、71EAFB…71EB61。首次到达或越过攻击帧才启动前移，完成即交还公共阶段槽。
    #[allow(non_snake_case)]
    pub(super) fn onProc_AerialKnee(&mut self, r: &mut CharacterRuntime, frame: i32) -> Result<bool> {
        if frame < 1 {
            return Ok(false);
        }
        super::basic::decelerate(r, 0, 600, -8000)?;
        Ok(true)
    }
}

/// 6FD550 的强制关系由 initial_job 同时更新普通攻击开关和站立允许表。
pub(super) fn enable_common(
    state: &crate::character::skill_availability::SkillAvailabilityState,
    access: &mut impl crate::character::skill_availability::SkillAvailabilityAccess,
) -> Result<()> {
    at_ranger_dance::enable(state, access)?;
    enable_shooting(state, access)?;
    // 7233FC、726548 两职业都可发起空投和工厂，检查施法者自己的技能表。
    mechanic::air::enable(state, access)?;
    for id in skill_id::CORONA..=skill_id::RAPTOR {
        access.set_optional_skill_enabled(id, matches!(state.state, CharacterState::Standing | CharacterState::Running))?;
    }
    ranger_rapid::enable(state,access)?;
    access.set_optional_skill_enabled(skill_id::EXTRUDER, matches!(state.state, CharacterState::Standing | CharacterState::Running))?;
    // 7224F8、723556 两项技能都没有普攻强制入口。
    for id in [skill_id::URANIUM, skill_id::STINGER] {
        access.set_optional_skill_enabled(id, matches!(state.state, CharacterState::Standing | CharacterState::Running))?;
    }
    for id in mechanic::robots::SET_SKILLS {
        access.set_optional_skill_enabled(id, matches!(state.state, CharacterState::Standing | CharacterState::Running))?;
    }
    let ground=matches!(state.state, CharacterState::Standing | CharacterState::Running);
    // 70269F、702717 经同一 +6A0 和 5619D0 设置伪装与机械引爆的地面许可。
    for id in mechanic::commands::SKILLS {
        access.set_optional_skill_enabled(id, ground)?;
    }
    // 7220A1 共用拔枪和蓄力入口，女枪在 71B400 后写入光子爆弹的附加参数。
    access.set_optional_skill_enabled(skill_id::NAPALM, ground)?;
    access.set_optional_skill_enabled(spitfire::FLASH, ground)?;
    access.set_optional_skill_enabled(spitfire::C4, ground)?;
    let aiming=state.state==CharacterState::Casting && state.casting_skill==spitfire::NIEL && state.casting_phase==crate::character::state::CastingPhase::Casting;
    access.set_optional_skill_enabled(spitfire::NIEL,ground||aiming)?;
    if aiming{
        use crate::character::skill_availability::BasicCommand;
        access.set_basic_enabled(BasicCommand::Attack,true)?;
        access.set_basic_enabled(BasicCommand::Skill,true)?;
    }
    ammo::enable(state, access)
}

/// 72130E..721394 在跳射次数未用完时仍查询攻击键，时间门和实际请求由射击阶段处理。
pub(super) fn enable_shooting(
    state: &crate::character::skill_availability::SkillAvailabilityState,
    access: &mut impl crate::character::skill_availability::SkillAvailabilityAccess,
) -> Result<()> {
    common::fast_knee::enable(state, access)?;
    // 6FD66F、6FD69D 由职业取消表更新 20 和 5，快速拔枪只检查地面状态。
    access.set_optional_skill_enabled(ranger::FAST_SHOOT,
        matches!(state.state,CharacterState::Standing|CharacterState::Running))?;
    let windmill=matches!(state.state,CharacterState::Standing|CharacterState::Running)
        || state.state==CharacterState::NormalAttack && state.cancel_requested && access.skill_level(skill_id::CANCEL_WINDMILL)?>0;
    access.set_optional_skill_enabled(skill_id::WINDMILL,windmill)?;
    if state.state == CharacterState::JumpAttack
        && state.jump_attack_count < state.jump_attack_limit
    {
        access.set_basic_enabled(
            crate::character::skill_availability::BasicCommand::Attack,
            true,
        )?;
    }
    Ok(())
}

impl crate::jobs::player::PlayerCharacter {
    /// 空附加区先在枪手技能表内分派，再由当前动作检查身份、阶段和次数。
    pub(in crate::jobs) fn receive_gunner_effect(&mut self, p: dnf_protocol::peer::SkillEffectPacket<0>) -> Result<bool> {
        match i32::from(p.skill) {
            ranger_rapid::WALK => Ok(self.receive_walk_shoot(p)),
            spitfire::C4 => self.receive_c4_effect(p),
            _ => Ok(false),
        }
    }

    /// 704FC0、7050AF 的手雷和战术技能余量在 G 系之前占位。
    pub(in crate::jobs) fn ammunition_gauges(&self) -> impl Iterator<Item = crate::jobs::common::CountedGauge> + '_ {
        self.grenade_gauge().chain(self.tactical_gauge())
    }
}
