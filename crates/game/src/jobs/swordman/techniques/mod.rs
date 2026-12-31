//! CNSwordman 的职业攻击。仅在技能安装时装载对应 CHR 和 ANI，动作阶段由原状态参数驱动。
// 多个职业动作共用原始阶段字段，切片匹配需要具名整数，来源仍是对应状态枚举。
use super::state::{IllusionSlashPhase, MomentarySlashPhase, MoonlightSlashPhase, StandAloneWavePhase};
pub(super) const TRIPLE_THIRD: i32 = 2;
const TRIPLE_FIFTH: i32 = 4;
const MOMENTARY_INPUT: i32 = MomentarySlashPhase::InputWindow.native_code();
const MOMENTARY_FOLLOW_UP: i32 = MomentarySlashPhase::FollowUp.native_code();
const ILLUSION_INPUT: i32 = IllusionSlashPhase::InputWindow.native_code();
const ILLUSION_FINISH: i32 = IllusionSlashPhase::Finish.native_code();
const MOONLIGHT_FIRST: i32 = MoonlightSlashPhase::FirstInputWindow.native_code();
const MOONLIGHT_SECOND: i32 = MoonlightSlashPhase::SecondInputWindow.native_code();
const FULL_MOON: i32 = MoonlightSlashPhase::FullMoon.native_code();
const STAND_ALONE_INPUT: i32 = StandAloneWavePhase::InputWindow.native_code();
const STAND_ALONE_SLASH: i32 = StandAloneWavePhase::Slash.native_code();

/// 破军升龙击的四段状态参数，未精通的武器只经过突进和上挑。
mod charge_crash {
    pub(super) const DASH: i32 = 0;
    pub(super) const UPPER: i32 = 1;
    pub(super) const CHARGE: i32 = 2;
    pub(super) const DOWN: i32 = 3;
}

use crate::jobs::constants::swordman as skill_id;
use crate::jobs::constants::swordman::DIE_HARD;
use crate::jobs::constants::swordman::MOONLIGHT_SLASH_FULL;

mod resources;
mod objects;
mod casting;
mod state;
mod input;
#[cfg(test)]
use crate::character::input::LogicalKey;
use crate::passive_object::kalla::{KALLA_GROUND, KALLA_AIR};
use crate::global::animation::{GetCurrentFrameIndex, ProcAnimation, Rewind};
use crate::global::attack::{
    GetCurrentAttackBonusRate, SetCurrentAttackBonusRate, SetCurrentAttackInfo,
    SetCurrentAttackeDamageAct, SetCurrentAttacknBackForce, SetCurrentAttacknUpForce,
    SetCustomDamageType,
};
use crate::global::motion::SetZVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{
    GetAttackBonusRate, GetCastTime, GetIntData, GetLevelData, GetPower, GetSkill,
    GetSkillLevel,
};
use crate::global::state::AddSetStatePacketActiveObject;
#[path = "../common/ashen/mod.rs"]
mod ashen;
#[path = "../berserker/skills/mod.rs"]
pub(crate) mod berserker;
#[path = "../weapon_master/dual/mod.rs"]
mod dual;
#[path = "../berserker/hellbenter/mod.rs"]
mod hellbenter;
pub(in crate::jobs) use hellbenter::Hellbenter;
#[path = "../berserker/blood_ball/mod.rs"]
mod blood_ball;
#[path = "../berserker/outrage/mod.rs"]
mod outrage;
#[path = "../berserker/rave/mod.rs"]
mod rave;
#[path = "../asura/stand_alone_wave/mod.rs"]
mod stand_alone_wave;
#[path = "../berserker/sacrifice/mod.rs"]
mod sacrifice;
#[path = "../common/guard/mod.rs"]
pub(super) mod guard;
#[path = "../weapon_master/illusion/mod.rs"]
mod illusion;
#[path = "../weapon_master/hundred/mod.rs"]
mod hundred;
#[path = "../common/gore/mod.rs"]
mod gore;
#[path = "../common/vane/mod.rs"]
mod vane;
#[path = "../asura/wave/mod.rs"]
mod wave;
#[path = "../asura/wave_area/mod.rs"]
mod wave_area;
#[path = "../asura/wave_eye/mod.rs"]
pub(crate) mod wave_eye;
#[path = "../asura/grand_wave/mod.rs"]
mod grand_wave;
#[path = "../asura/reflect_guard/mod.rs"]
mod reflect_guard;
#[path = "../asura/marks/mod.rs"]
pub(crate) mod asura;
#[path = "../soul_bender/skills/mod.rs"]
pub(super) mod ghost;
#[path = "../common/hop/mod.rs"]
mod hop;
pub(super) use guard::HIT_BACK;
use crate::passive_object::blache::BLACHE_BODY;
#[path = "../common/landing/mod.rs"]
mod landing;
#[path = "../common/moonlight/mod.rs"]
mod moonlight;
#[path = "../weapon_master/rapid/mod.rs"]
mod rapid;
use crate::character::weapon::SwordmanWeapon::{self, Blunt, GreatSword, Katana, LightSword, ShortSword};
use super::upper_slash::{SKILL as UPPER_SLASH, FOLLOW_UP, UpperSlashAnimation};
use super::state::{GrandWavePhase, SwordmanAttackState, SwordmanState as State};
use crate::passive_object::{ObjectDefinition, ObjectWorld};
use crate::{
    animation::AnimationClip,
    character::{
        StateRequest, StateRequestQueue,
        action_entry::{ActionEntryRequest, ActionMotion, CommonActionState},
        actions::CommonActionControl,
        charge::{ChargeInput, ChargeTime, SkillHold},
        motion_player::AttackSelection,
        movement::MovementDirection as Direction,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        runtime_resources::CharacterResources,
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        skill_use::{SkillShortcut, SkillUseOptions},
        state::{CharacterState as Action, GravityMode, PauseKind},
    },
    jobs::{
        basic,
        player::{EffectAnimation, PlayerEffects},
    },
    skill::{SkillCollection, SkillModifierChain},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{
    ObjectDirection, PassiveObjectHeader, StationaryObjectPacket, passive_network,
};
use dnf_pvf::{Archive, ani::Animation};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// 7818D6 与 78142C 的 DE9FC8、DEA028。钝器第 2、3 段共用素材，攻击历史各自重置。
/// 792F36 空中连斩，跳跃攻击动作仍使用原状态号。
pub(in crate::jobs) use crate::jobs::constants::swordman::AIR_CHAIN_SLASH;

const COMBO: [&[(usize, usize)]; 6] = [
    &[(28, 27), (29, 28), (30, 29)],
    &[(31, 30), (32, 31), (33, 32), (34, 33)],
    &[(35, 34), (36, 35), (36, 35), (37, 36)],
    &[(38, 37), (39, 38)],
    &[],
    &[(40, 39), (41, 40), (42, 41)],
];

/// 4D9B00 的等级列读取和 562570 的所有者修正共用同一角色。
struct Values<'a> {
    skills: &'a SkillCollection,
    modifier: &'a mut SkillModifierChain,
}
impl Values<'_> {
    /// 原 +670 未学习为零。
    fn rank(&self, id: i32) -> i32 {
        GetSkillLevel(self.skills, id)
    }
    /// 6411C5 从 OBJ 创建参数读取等级，收包时施法者可能已经换装。
    fn valid_rank(&self, id: i32, rank: i32) -> bool {
        GetSkill(self.skills, id)
            .is_some_and(|s| s.level > 0 && (1..=s.data.maximum_level).contains(&rank))
    }
    /// 原 +6A0 取得技能后按实际等级查列。
    fn level(&mut self, id: i32, column: i32) -> i32 {
        let s = GetSkill(self.skills, id).expect("loaded swordman skill");
        GetLevelData(s, column, s.level, Some(self.modifier))
    }
    /// 4D9B00 末参 13，发送和接收用同一个角色的百分比伤害列。
    fn percent(&mut self, id: i32, column: i32) -> i32 {
        GetAttackBonusRate(GetSkill(self.skills, id).expect("loaded swordman skill"), column, Some(self.modifier))
    }
    /// 4D9B00 末参 0，读取固定伤害。
    fn damage(&mut self, id: i32, column: i32) -> i32 {
        GetPower(GetSkill(self.skills, id).expect("loaded swordman skill"), column, Some(self.modifier))
    }
    /// 原 562570 的职业参数从本人的 SKL 获取。
    fn fixed(&mut self, id: i32, column: i32) -> i32 {
        GetIntData(GetSkill(self.skills, id).expect("loaded swordman skill"), column, Some(self.modifier))
    }
    /// 641360、64581A 均按连续三列覆盖 ATK 已声明的首个冰冻槽，概率单位为千分之一。
    fn install_freeze(
        &mut self,
        attack: &mut crate::attack::AttackInfo,
        id: i32,
        rank: i32,
        first: i32,
    ) -> Result<()> {
        let status = &mut attack.active_status[0];
        ensure!(
            status.status == crate::character::active_status::ActiveStatus::Freeze as i32,
            "missing freeze status for skill {id}"
        );
        let skill = GetSkill(self.skills, id).expect("loaded swordman skill");
        let mut read = |column| GetLevelData(skill, column, rank, Some(self.modifier));
        status.probability = read(first) as f32 * 0.1;
        status.level = read(first + 1);
        status.duration = read(first + 2);
        Ok(())
    }
    /// 78FE6E、794F77、78C825 的技能 27 前置和精通静态门槛。不同动作使用各自的列。
    fn unlocked(&mut self, kind: SwordmanWeapon, columns: &[(SwordmanWeapon, i32)]) -> bool {
        let Some(&(_, column)) = columns.iter().find(|(k, _)| *k == kind) else {
            return false;
        };
        let Some(id) = crate::character::mastery::sword_skill(kind) else {
            return false;
        };
        self.rank(skill_id::WEAPON_MASTERY) > 0 && self.rank(id) > 0 && self.rank(id) >= self.fixed(id, column)
    }
}

/// CNSwordman +3354、+3358 分别保存状态 8 中最后一次普攻、里鬼的段号。
/// 只有收到动作才更新，向本地队列提交请求时不能提前推进。
#[derive(Default)]
struct WeaponCombo {
    normal: Option<i32>,
    weapon: Option<i32>,
}

impl WeaponCombo {
    /// 79D039 先撤销公共覆盖。79D2D0 和 79D702 仅更新本次使用的那一套动作。
    fn enter(&mut self, attack: SwordmanAttackState, index: i32) -> i32 {
        match attack {
            SwordmanAttackState::WeaponCombo => {
                self.weapon = Some(index);
                self.normal.map_or(0, |n| n.wrapping_add(1))
            }
            SwordmanAttackState::Normal => {
                self.normal = Some(index);
                -1
            }
            _ => -1,
        }
    }
}

#[derive(Default)]
pub(crate) struct Techniques {
    pub(crate) wave_area: wave_area::WaveArea,
    pub(crate) dark_aura: super::buff::DarkAura,
    /// 793EDE 进入普通攻击时锁定，792F15 退出时撤销。
    pub(crate) frenzy_combo:bool,
    combo: WeaponCombo,
    loaded: BTreeSet<i32>,
    attacks: BTreeMap<usize, u32>,
    layers: BTreeMap<String, usize>,
    upper_frame: i32,
    dash_frame: i32,
    objects: BTreeMap<u16, Arc<ObjectDefinition>>,
    pending: Option<u16>,
    full_charge: bool,
    guard: guard::Guard,
    hundred: hundred::HundredSword,
    pub(crate) grab: vane::SwordmanGrab,
    gore:gore::GoreCross,
    wave:wave::Wave,
    pub(crate) eye: wave_eye::WaveEye,
    pub(crate) grand: grand_wave::GrandWave,
    bead: reflect_guard::ReflectGuard,
    pub(crate) asura: asura::WaveResources,
    ghost: ghost::Ghosts,
    cast_received:bool,
    blast: berserker::BloodBlast,
    pub(crate) hell: hellbenter::Hellbenter,
    pub(crate) balls: blood_ball::BloodBalls,
    outrage: outrage::OutRage,
    rave_hit: Option<crate::passive_object::EffectClip>,
    typhoon: rave::Typhoon,
    pub(crate) rave: rave::BloodyRave,
    stand_alone: stand_alone_wave::StandAloneWave,
    hop:hop::HopSmash,
    pub(crate) illusion: illusion::Illusion,
    dual: dual::Dual,
    rapid_index: i32,
    rapid_hits: i32,
    ashen: ashen::Ashen,
    pub(crate) landing: landing::Landing,
    pub(in crate::jobs) phase: i32,
    limit: i32,
    airborne: Option<i32>,
    katana: bool,
    normal_jump_effect: bool,
    jump_layers: std::ops::Range<usize>,
    charge_input: ChargeInput,
    charge_owner: Option<Action>,
    charge_time: ChargeTime,
    attached: bool,
    armored: bool,
}

impl Techniques {
    /// 78C712、78EDDC 在各段真正进入后计算剩余段数，移动过程中只开放原技能。
    fn can_continue_triple(&self) -> bool {
        self.phase + 1 < self.limit
    }

    /// 78EDDC 只在移动段接受下次准备，不在准备段抢先消耗。
    fn can_continue_rapid(&self) -> bool {
        self.phase == rapid::MOVE && self.rapid_index + 1 < self.limit
    }

    /// 满月斩只为月光斩第二段增加一次衔接。
    fn can_continue_moonlight(&self, skills: &SkillCollection) -> bool {
        self.phase == MOONLIGHT_FIRST || self.phase == MOONLIGHT_SECOND && GetSkillLevel(skills, MOONLIGHT_SLASH_FULL) > 0
    }
}
impl super::Swordman {
    /// 仅为已经开放的技能区分使用、追加按键和消耗，不能在预览时单独开放指令。
    pub(crate) fn shortcut_usage(
        &self,
        r: &CharacterRuntime,
        id: i32,
        modifier: &mut SkillModifierChain,
    ) -> Option<SkillShortcut> {
        let kind = self.job.input_state.weapon_kind;
        use SkillShortcut::{Disabled, InputOnly, Use};
        let state = GetState(&r.action);
        let common = &r.common_skills;
        let mut v = Values { skills: &r.skills, modifier };
        match (state.job::<State>(), id) {
            (Some(State::RapidMoveSlash), skill_id::RAPID_MOVE_SLASH) => return Some(Use(SkillUseOptions::MP_ONLY)),
            (Some(State::MoonlightSlash), skill_id::MOONLIGHT_SLASH) => return Some(if self.techniques.can_continue_moonlight(&r.skills) {
                InputOnly
            } else { Disabled }),
            (Some(State::MomentarySlash), skill_id::MOMENTARY_SLASH) => return Some(if self.techniques.phase == MOMENTARY_INPUT
                && v.unlocked(kind, &[(Katana, 2), (LightSword, 3)]) {
                InputOnly
            } else { Disabled }),
            (Some(State::StandAloneWave), skill_id::STAND_ALONE_WAVE) if self.techniques.charging_stand_alone(r) => return Some(InputOnly),
            (Some(State::IllusionSlash), skill_id::ILLUSION_SLASH) => return Some(if self.techniques.illusion.accepting_presses() {
                InputOnly
            } else { Disabled }),
            _ => {}
        }
        if state == Action::NormalAttack && self.attack_state == SwordmanAttackState::UpperSlash && id == UPPER_SLASH {
            return Some(InputOnly);
        }
        if state == Action::Casting && id == skill_id::WAVE_SPIN_AREA && self.techniques.wave_area.spinning() {
            return Some(InputOnly);
        }
        // 追加操作在上面已经返回。普通起手先核对职业入口的生命、持续状态和场上对象条件。
        let hp = r.hp.value;
        match id {
            skill_id::REFLECT_GUARD | skill_id::WAVE_SPIN_AREA if common.wave_mark_count() == 0 => Some(Disabled),
            skill_id::SACRIFICE => {
                let max = r.attributes.integer("[hp max]");
                (!max.is_ok_and(|max| hp > sacrifice::cost(&mut v, max))).then_some(Disabled)
            }
            skill_id::GORE_CROSS if hp <= gore::GoreCross::cost(&mut v, r.regeneration_scene.hp_scale) => Some(Disabled),
            skill_id::FRENZY => {
                let age = common.sustained_for(id, r.resources.now_ms);
                if !berserker::frenzy_allowed(&mut v, hp, age) {
                    Some(Disabled)
                } else {
                    age.map(|_| Use(SkillUseOptions::NO_COST))
                }
            }
            skill_id::BLOODY_RAVE if !berserker::rave_allowed(common, hp) => Some(Disabled),
            skill_id::OUTRAGE_BREAK if !common.active(skill_id::FRENZY) || hp <= outrage::cost(&mut v) => Some(Disabled),
            skill_id::BLACHE if !self.techniques.ghost.enough => Some(Disabled),
            // 终结技只查询按键，主动关闭与波动眼替代技仍走使用入口，保留冷却和次数判定。
            skill_id::KALLA | skill_id::WAVE_EYE if common.active(id) => Some(InputOnly),
            skill_id::HELLBENTER if common.meter.as_ref().is_some_and(|m| m.skill == id) => Some(InputOnly),
            skill_id::WAVE_MARK | skill_id::DOT_AREA => common.sustained_for(id, r.resources.now_ms).map(|age| {
                if asura::can_stop(&mut v, id, age) { Use(SkillUseOptions::NO_COST) } else { Disabled }
            }),
            skill_id::NORMAL_WAVE..=skill_id::FIRE_WAVE if common.active(skill_id::WAVE_EYE) => Some(Use(SkillUseOptions::NO_COST)),
            _ => None,
        }
    }
}
impl Techniques {
    /// 查询各持续动作的真实阶段，松键、强制出手、命中停顿和中断仍由各自的状态入口处理。
    pub(crate) fn skill_hold(
        &self,
        r: &CharacterRuntime,
        kind: SwordmanWeapon,
        modifier: &mut SkillModifierChain,
        id: i32,
    ) -> Option<SkillHold> {
        let state = GetState(&r.action).job::<State>();
        let res = &r.resources;
        let mut v = Values { skills: &r.skills, modifier };
        match id {
            skill_id::GUARD_SKILL => Some(SkillHold {
                active: state == Some(State::Guard) && self.phase == guard::READY,
                progress: 0.,
            }),
            skill_id::HARD_ATTACK if self.loaded.contains(&skill_id::HARD_ATTACK_CHARGE) && v.rank(skill_id::HARD_ATTACK_CHARGE) > 0 => Some(self.hard_hold(r)),
            skill_id::GRAND_WAVE if v.rank(skill_id::GRAND_WAVE_CHARGE) > 0 => Some(if state == Some(State::GrandWave) {
                match self.grand.phase {
                    GrandWavePhase::Preparing => SkillHold::active(0, 0),
                    GrandWavePhase::Charging => SkillHold::active(ChargeTime::elapsed(res), v.fixed(skill_id::GRAND_WAVE_CHARGE, 0)),
                    _ => SkillHold::default(),
                }
            } else {
                SkillHold::default()
            }),
            skill_id::HOP_SMASH => Some(if state == Some(State::HopSmash) {
                self.hop.hold_progress(res)
            } else {
                SkillHold::default()
            }),
            skill_id::CHARGE_CRASH if v.unlocked(kind, &[(GreatSword, 2), (Blunt, 1)]) => {
                Some(if state == Some(State::ChargeCrash) {
                    match self.phase {
                        charge_crash::DASH | charge_crash::UPPER => SkillHold::active(0, 0),
                        charge_crash::CHARGE => self.charge_time.progress(res),
                        _ => SkillHold::default(),
                    }
                } else {
                    SkillHold::default()
                })
            }
            skill_id::BLOODY_RAVE => Some(if state == Some(State::BloodyRave) && self.phase == rave::INHALE {
                SkillHold::active(rave::inhale_time(res), self.rave.maximum)
            } else {
                SkillHold::default()
            }),
            _ => None,
        }
    }

    /// 79C91B、79C96A 分别计算普通跳跃攻击和后跳斩的冲击波、浮空力、击退力。
    fn blunt(kind: SwordmanWeapon, v: &mut Values<'_>, back_step: bool) -> Option<(i32,i32,i32)> {
        if back_step {
            (v.rank(skill_id::BACKSTEP_CUTTER)>0 && v.unlocked(kind,&[(Blunt, 0)]))
                .then(|| (v.damage(skill_id::BLUNT_MASTERY,3),v.level(skill_id::BLUNT_MASTERY,2),v.fixed(skill_id::BACKSTEP_CUTTER,0)))
        } else {
            v.unlocked(kind,&[(Blunt, 2)])
                .then(|| (v.damage(skill_id::BLUNT_MASTERY,8),v.level(skill_id::BLUNT_MASTERY,7),v.fixed(skill_id::BLUNT_MASTERY,3)))
        }
    }
    /// +104 重播原缓存层，依据层号在角色之前或之后绘制。
    fn attach(
        &self,
        res: &CharacterResources,
        fx: &mut PlayerEffects,
        name: &str,
        layer: i32,
        offset: [i32; 2],
    ) -> Result<()> {
        let index = *self
            .layers
            .get(name)
            .context("swordman animation missing")?;
        Self::play(res, &mut fx.animations[index], layer, offset)
    }
    /// 保留上挑已有的独立缩放，普通附加动画使用原速度。
    fn play(
        res: &CharacterResources,
        e: &mut EffectAnimation,
        layer: i32,
        offset: [i32; 2],
    ) -> Result<()> {
        e.layer = layer;
        e.offset = offset;
        Rewind(&mut e.animation, res.now_ms)?;
        e.animation
            .setSpeedRate(res.animation_percent, res.now_ms)?;
        ProcAnimation(&mut e.animation, res.now_ms)?;
        e.attached = true;
        Ok(())
    }
    /// 解除旧地图的组合身份、绝对坐标和独立剑阵，保留角色自身的定时增益。
    pub(crate) fn forget_room(&mut self, fx: &mut PlayerEffects) {
        self.retain_charge(None);
        self.wave_area.reset();
        self.dark_aura = Default::default();
        self.eye.leave_room();
        self.ghost.clear_room();
        fx.mono_layer = None;
        self.grab.reset();
        self.balls=Default::default();
        self.hell.marked.clear();
        fx.flying.clear();
        fx.flying_objects.clear();
        self.hundred = Default::default();
        fx.tails.clear();
        fx.stationary.clear();
        fx.afterimages.clear();
    }
    /// 792ED6..792F2C 离开状态 8 时同时清空两套段号，末击为普攻也须结算已用里鬼的冷却。
    pub(crate) fn finish_combo(&mut self, r: &mut CharacterRuntime) -> bool {
        r.next_attack_override = -1;
        std::mem::take(&mut self.combo).weapon.is_some()
    }

    /// 792D20 的退出清理只撤销本次动作的叠层和霸体，不能清空其他增益。
    pub(crate) fn leave(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects) -> Result<()> {
        if matches!(
            GetState(&r.action).job::<State>(),
            Some(State::Guard | State::AshenFork | State::GrandWave | State::HardAttack)
        ) || GetState(&r.action).job::<State>() == Some(State::ChargeCrash) && self.phase == charge_crash::CHARGE
        {
            r.resources.motions.set_paused(false, r.resources.now_ms)?;
        }
        if GetState(&r.action).job::<State>() == Some(State::BloodyRave) && self.phase == rave::INHALE {
            r.resources.outputs.push(crate::character::runtime_resources::ActionOutput::StopSoundGroup(0x19));
        }
        if GetState(&r.action).job::<State>() == Some(State::StandAloneWave) {
            self.leave_stand_alone(r);
        }
        if GetState(&r.action).job::<State>() == Some(State::HellbenterFinish) {
            self.hell.finish = None;
            r.common_skills.meter = None;
        }
        if GetState(&r.action).job::<State>() == Some(State::ReflectGuard) {
            self.leave_bead(r)?;
        }
        // 792F36 离开首击后，后续空中连斩均可使用普通刀光。
        if GetState(&r.action) == Action::JumpAttack {
            self.normal_jump_effect = true;
        }
        fx.repeated.clear();
        fx.motion_color = None;
        if matches!(
            GetState(&r.action).job::<State>(),
            Some(State::VaneSlash | State::BloodLust)
        ) {
            self.grab.leave(r);
        }
        if self.armored {
            SetCustomDamageType(&mut r.resources.motions, None, r.resources.now_ms)?;
            self.armored = false;
        }
        if GetState(&r.action).job::<State>() == Some(State::UpperSlashAfter) {
            fx.animations[UpperSlashAnimation::Second as usize].attached = false;
        }
        for (slot,e) in fx.animations.iter_mut().enumerate().skip(fx.melee_end) {
            if self.eye.keeps_layer(slot) || fx.persistent_slots.contains(&slot) { continue; }
            e.attached = false;
        }
        self.attached = false;
        Ok(())
    }
}
impl super::Swordman {
    /// 78FE38..78FF17、78FCB9..78FD44 与 78E16B..78E1E1 经 5619D0 同步技能和指令。
    pub(crate) fn update_frame_commands(
        &mut self,
        r: &mut CharacterRuntime,
        combo_accept_frame: Option<i32>,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        self.techniques.refresh_stand_alone(r, &mut self.job.input_state, modifier)?;
        let kind = self.job.input_state.weapon_kind;
        if IsMyControlObject(r) && self.techniques.loaded.contains(&skill_id::DIE_HARD) {
            let available = matches!(GetState(&r.action), Action::Standing | Action::Running)
                && berserker::can_recover(r, modifier)?;
            if let Some(skill) = r.skills.skills.get_mut(&DIE_HARD) {
                skill.setCommandEnable(available, &mut r.checker)?;
            }
        }
        // 78C6E9 读取 DE9FB4，四个可接续段均从帧 3 开始。78EEC1 只检查猛龙移动段。
        match GetState(&r.action).job::<State>() {
            Some(State::TripleSlash) => {
                r.set_follow_up_frame(8, self.techniques.can_continue_triple().then_some(3))?;
            }
            Some(State::RapidMoveSlash) => {
                r.set_follow_up_frame(72, self.techniques.can_continue_rapid().then_some(2))?;
            }
            _ => {}
        }
        if IsMyControlObject(r) && GetState(&r.action) == Action::NormalAttack {
            if self.attack_state == SwordmanAttackState::UpperSlash {
                let mut v = Values { skills: &r.skills, modifier };
                let allowed = v.rank(UPPER_SLASH) > 0 && v.unlocked(kind, FOLLOW_UP);
                r.set_follow_up_frame(UPPER_SLASH, allowed.then_some(self.techniques.upper_frame))?;
            }
            let cancel = r.common_skills.cancel_requested && crate::global::state::GetPauseType(&r.movement) == PauseKind::None;
            r.set_follow_up_frame(
                SwordmanAttackState::WeaponCombo.native_code(),
                combo_accept_frame.filter(|_| cancel),
            )?;
        }
        if GetState(&r.action) == Action::DashAttack && self.techniques.loaded.contains(&skill_id::DASH_ATTACK_MULTI_HIT) {
            r.set_follow_up_frame(11, Some(self.techniques.dash_frame))?;
        }
        Ok(())
    }
}
impl Techniques {
    /// 78C62A 和 78C712 的三段斩每段独立使用技能，并传递本次输入方向。
    fn triple(
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        n: i32,
    ) -> Result<bool> {
        if let Some(dir) = input.match_skill(skill_id::TRIPLE_SLASH)?
            && input.use_skill(skill_id::TRIPLE_SLASH, SkillUseOptions::STANDARD)?
        {
            return Ok(AddSetStatePacketActiveObject(
                queue,
                Action::for_job(State::TripleSlash),
                vec![n, dir as i32],
                1,
                true,
            ));
        }
        Ok(false)
    }
    /// 78847A、78B202 与 790063 的动作帧跨越也只挂一次，非控制端只播放已收状态。
    fn advance(
        &mut self,
        c: &CommonActionControl,
        kind: SwordmanWeapon,
        res: &mut CharacterResources,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if self.attached {
            return Ok(());
        }
        let frame = c.animation_frame;
        match c.state.job::<State>() {
            Some(State::MoonlightSlash) if self.phase == MOONLIGHT_FIRST && frame >= 2 => {
                self.attach(res, fx, moonlight::LAYERS[0], 1, [0; 2])?;
            }
            Some(State::DashAttackMultiHit) if frame >= 1 => {
                self.attach(res, fx, "dashattackmultihit1", -1, [0; 2])?;
                self.attach(res, fx, "dashattackmultihit2", 1, [0; 2])?;
            }
            Some(State::UpperSlashAfter) if frame >= 2 => {
                Self::play(res, &mut fx.animations[UpperSlashAnimation::Second as usize], 2, [0; 2])?
            }
            Some(State::MomentarySlash) if frame >= 2 => {
                let color = if self.phase == MOMENTARY_INPUT {
                    "blue_ldodge"
                } else if kind == Katana {
                    "red_ldodge"
                } else {
                    "white_ldodge"
                };
                for (name, layer) in [("none_under", -2), ("none_upper", 1)] {
                    self.attach(
                        res,
                        fx,
                        &format!("momentaryslash/momentaryslash_{name}"),
                        layer,
                        [0; 2],
                    )?;
                }
                for (name, layer) in [("under", -1), ("upper", 2)] {
                    self.attach(
                        res,
                        fx,
                        &format!("momentaryslash/momentaryslash_{color}_{name}"),
                        layer,
                        [0; 2],
                    )?;
                }
            }
            Some(State::ChargeCrash) => match self.phase {
                charge_crash::DASH if frame >= 3 => self.attach(res, fx, "chargecrash/dustdashlast", 3, [0; 2])?,
                charge_crash::UPPER if frame >= 1 => self.attach(res, fx, "chargecrash/up-slash", 1, [0; 2])?,
                charge_crash::DOWN if frame >= 3 => {
                    self.attach(res, fx, "chargecrash/down-slash", 1, [135, 10])?;
                    res.play("CCRASH_CRASH");
                    if self.full_charge {
                        self.pending = Some(20030);
                    }
                }
                _ => return Ok(()),
            },
            _ if c.state == Action::JumpAttack && frame >= 2 && self.loaded.contains(&AIR_CHAIN_SLASH) => {
                if let Some(n) = self.airborne {
                    for (suffix, layer) in [("under_effect", 2), ("upper_effect", 3)] {
                        self.attach(
                            res,
                            fx,
                            &format!("jumpattackmulti/jumpchainattackslash{}_{suffix}", n + 1),
                            layer,
                            [0; 2],
                        )?;
                    }
                } else if self.normal_jump_effect {
                    self.attach(
                        res,
                        fx,
                        "jumpattackmulti/jumpchainattacknormal_upper_effect",
                        2,
                        [0; 2],
                    )?;
                }
            }
            _ => return Ok(()),
        }
        self.attached = true;
        Ok(())
    }
}

#[cfg(test)]
#[path = "techniques_test.rs"]
mod tests;
