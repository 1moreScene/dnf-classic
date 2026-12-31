//! CNSwordman 的职业攻击。仅在技能安装时装载对应 CHR 和 ANI，动作阶段由原状态参数驱动。
use crate::global::animation::{CreateAnimation, GetCurrentFrameIndex, ProcAnimation, Rewind};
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
mod ashen;
pub(crate) mod berserker;
mod dual;
mod hellbenter;
mod blood_ball;
mod outrage;
mod rave;
mod stand_alone_wave;
mod sacrifice;
mod guard;
mod illusion;
mod hundred;
mod gore;
mod vane;
mod wave;
mod wave_area;
pub(crate) mod wave_eye;
mod grand_wave;
mod reflect_guard;
pub(crate) mod asura;
mod ghost;
mod hop;
pub(crate) use guard::hit_back_pauses;
mod landing;
mod moonlight;
mod rapid;
use crate::character::weapon::SwordmanWeapon::{self, Blunt, GreatSword, Katana, LightSword, ShortSword};
use super::upper_slash::{SKILL as UPPER_SLASH, FOLLOW_UP, UpperSlashAnimation};
use super::state::{SwordmanAttackState, SwordmanState as State};
use crate::passive_object::{ObjectDefinition, ObjectWorld};
use crate::{
    animation::AnimationClip,
    character::{
        StateRequest, StateRequestQueue,
        action_entry::{ActionEntryRequest, ActionMotion, CommonActionState},
        actions::CommonActionControl,
        charge::{ChargeInput, ChargeTime, SkillHold},
        input::LogicalKey,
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
        self.rank(27) > 0 && self.rank(id) > 0 && self.rank(id) >= self.fixed(id, column)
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
        self.phase == 1 && self.rapid_index + 1 < self.limit
    }

    /// 满月斩只为月光斩第二段增加一次衔接。
    fn can_continue_moonlight(&self, skills: &SkillCollection) -> bool {
        self.phase == 0 || self.phase == 1 && GetSkillLevel(skills, 80) > 0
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
            (Some(State::RapidMoveSlash), 72) => return Some(Use(SkillUseOptions::MP_ONLY)),
            (Some(State::MoonlightSlash), 77) => return Some(if self.techniques.can_continue_moonlight(&r.skills) {
                InputOnly
            } else { Disabled }),
            (Some(State::MomentarySlash), 9) => return Some(if self.techniques.phase == 0
                && v.unlocked(kind, &[(Katana, 2), (LightSword, 3)]) {
                InputOnly
            } else { Disabled }),
            (Some(State::StandAloneWave), 62) if self.techniques.charging_stand_alone(r) => return Some(InputOnly),
            (Some(State::IllusionSlash), 73) => return Some(if self.techniques.illusion.accepting_presses() {
                InputOnly
            } else { Disabled }),
            _ => {}
        }
        if state == Action::NormalAttack && self.attack_state == SwordmanAttackState::UpperSlash && id == UPPER_SLASH {
            return Some(InputOnly);
        }
        if state == Action::Casting && id == 74 && self.techniques.wave_area.spinning() {
            return Some(InputOnly);
        }
        // 追加操作在上面已经返回。普通起手先核对职业入口的生命、持续状态和场上对象条件。
        let hp = r.hp.value;
        match id {
            2 | 74 if common.wave_mark_count() == 0 => Some(Disabled),
            23 => {
                let max = r.attributes.integer("[hp max]");
                (!max.is_ok_and(|max| hp > sacrifice::cost(&mut v, max))).then_some(Disabled)
            }
            64 if hp <= gore::GoreCross::cost(&mut v, r.regeneration_scene.hp_scale) => Some(Disabled),
            76 => {
                let age = common.sustained_for(id, r.resources.now_ms);
                if !berserker::frenzy_allowed(&mut v, hp, age) {
                    Some(Disabled)
                } else {
                    age.map(|_| Use(SkillUseOptions::NO_COST))
                }
            }
            79 if !berserker::rave_allowed(common, hp) => Some(Disabled),
            81 if !common.active(76) || hp <= outrage::cost(&mut v) => Some(Disabled),
            87 if !self.techniques.ghost.enough => Some(Disabled),
            // 终结技只查询按键，主动关闭与波动眼替代技仍走使用入口，保留冷却和次数判定。
            82 | 88 if common.active(id) => Some(InputOnly),
            85 if common.meter.as_ref().is_some_and(|m| m.skill == id) => Some(InputOnly),
            47 | 52 => common.sustained_for(id, r.resources.now_ms).map(|age| {
                if asura::can_stop(&mut v, id, age) { Use(SkillUseOptions::NO_COST) } else { Disabled }
            }),
            20..=22 if common.active(88) => Some(Use(SkillUseOptions::NO_COST)),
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
            1 => Some(SkillHold {
                active: state == Some(State::Guard) && self.phase == 0,
                progress: 0.,
            }),
            5 if self.loaded.contains(&6) && v.rank(6) > 0 => Some(self.hard_hold(r)),
            50 if v.rank(51) > 0 => Some(if state == Some(State::GrandWave) {
                match self.grand.phase {
                    0 => SkillHold::active(0, 0),
                    1 => SkillHold::active(ChargeTime::elapsed(res), v.fixed(51, 0)),
                    _ => SkillHold::default(),
                }
            } else {
                SkillHold::default()
            }),
            65 => Some(if state == Some(State::HopSmash) {
                self.hop.hold_progress(res)
            } else {
                SkillHold::default()
            }),
            68 if v.unlocked(kind, &[(GreatSword, 2), (Blunt, 1)]) => {
                Some(if state == Some(State::ChargeCrash) {
                    match self.phase {
                        0 | 1 => SkillHold::active(0, 0),
                        2 => self.charge_time.progress(res),
                        _ => SkillHold::default(),
                    }
                } else {
                    SkillHold::default()
                })
            }
            79 => Some(if state == Some(State::BloodyRave) && self.phase == 0 {
                SkillHold::active(rave::inhale_time(res), self.rave.maximum)
            } else {
                SkillHold::default()
            }),
            _ => None,
        }
    }

    /// 登记一个由职业入口明确引用的附加动作，主角和远端角色共用同一份播放时钟。
    fn load_layer(
        &mut self,
        a: &Archive,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        name: String,
    ) -> Result<()> {
        if self.layers.contains_key(&name) {
            return Ok(());
        }
        let path = format!("character/swordman/effect/animation/{name}.ani");
        let source = Animation::parse(&a.read(&path)?)?;
        let animation = CreateAnimation(
            Arc::new(AnimationClip::from_animation(&source)?),
            r.resources.now_ms,
        )?;
        self.layers.insert(name, fx.animations.len());
        fx.animations.push(EffectAnimation {
            variation: None,
            ground: false,
            alpha: None,
            path,
            animation,
            attached: false,
            offset: [0; 2],
            scale: 1.,
            layer: 1,
        });
        Ok(())
    }
    /// 延迟装载已学习技能，换武器只切换原 CHR 下标。保留已载入的层供重用。
    pub(crate) fn load(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if GetSkillLevel(&r.skills, 15) > 0 && !self.objects.contains_key(&20059) {
            self.objects
                .insert(20059, ObjectDefinition::load(a, 20059)?.into());
        }
        for (id, motions, attacks) in [
            (1, 0..1, 0..0),
            (6,17..18,20..21),
            (18,0..0,0..0),
            (30,0..0,0..0),
            (44,0..0,0..0),
            (60,18..20,21..22),
            (75,0..0,0..0),
            (82,68..74,58..61),
            (84,0..0,0..0),
            (87,87..89,0..0),
            (88,89..97,63..67),
            (7, 2..3, 1..2),
            (8, 3..8, 2..8),
            (9, 8..9, 8..9),
            (11, 11..12, 14..15),
            (16, 0..0, 10..11),
            (17, 23..25, 0..0),
            (UPPER_SLASH, 16..17, 19..20),
            (20, 9..10, 0..0),
            (21, 9..10, 0..0),
            (22, 9..10, 0..0),
            (25,0..0,0..0),
            (31,10..11,12..14),
            (32,0..0,0..0),
            (23,0..0,0..0),
            (24,0..0,0..0),
            (34,0..0,0..0),
            (36,0..0,0..0),
            (76,57..61,49..53),
            (41,0..0,0..0),
            (2,46..47,0..0),
            (47,0..0,0..0),
            (52,0..0,0..0),
            (53,0..0,0..0),
            (50,1..2,0..0),
            (57,12..14,15..16),
            (74,56..57,0..0),
            (65, 26..28, 25..27),
            (58, 14..16, 16..19),
            (62, 20..23, 22..23),
            (64, 25..26, 24..25),
            (67, 28..43, 27..42),
            (68, 43..46, 42..45),
            (72, 47..51, 45..47),
            (73, 51..56, 47..49),
            (77, 61..63, 54..56),
            (79,63..65,53..54),
            (81,66..68,57..58),
            (85,74..75,61..62),
            (86, 75..87, 62..63),
        ] {
            if self.loaded.contains(&id) || GetSkill(&r.skills, id).is_none_or(|s| s.level <= 0) {
                continue;
            }
            if matches!(id, 17 | 67 | 72 | 76) && !self.objects.contains_key(&20029) {
                self.objects
                    .insert(20029, ObjectDefinition::load(a, 20029)?.into());
            }
            for i in motions {
                r.resources.motions.load_extra(a, i, r.resources.now_ms)?;
            }
            for i in attacks {
                let handle = r
                    .resources
                    .load_attack(a, AttackSelection::Extra(i))?
                    .context("missing swordman attack")?;
                self.attacks.insert(i, handle);
            }
            let mut names = vec![];
            match id {
                88 => self.load_eye(a,&mut names)?,
                6 | 18 | 30 | 44 | 60 | 75 | 82 | 84 | 87 => self.load_ghost(a,r,id,&mut names)?,
                7 => {}
                31 => {
                    for index in [20017, 20049] {
                        self.objects.insert(index, ObjectDefinition::load(a, index.into())?.into());
                    }
                    names.push("grabblastblood".to_owned());
                }
                2 => self.load_reflect_guard(a, &mut names)?,
                47 | 52 | 53 => self.load_asura(a, r, id, &mut names)?,
                50 => {
                    for path in [
                        "character/swordman/effect/animation/grandwavefullcharge2.ani",
                        "character/swordman/effect/animation/grandwavefullcharge1.ani",
                    ] {
                        self.grand.full_fx.push(crate::passive_object::EffectClip::load(a, path)?);
                    }
                    self.grand.doc = Some(crate::passive_object::load_motion(a, "character/swordman/particle/grandwave.ptl")?);
                    for index in [20008, 20019] {
                        self.objects.insert(index, ObjectDefinition::load(a, index.into())?.into());
                    }
                    names.extend(["grandwave", "grandwaveoncharge1", "grandwaveoncharge2"].map(str::to_owned));
                }
                23 => {
                    crate::character::casting::Casting::load_pair(a,r,0)?;
                    names.extend(["givebloodcharge1","givebloodcharge2","givebloodshoot1","givebloodshoot2"].map(str::to_owned));
                }
                24 => {
                    crate::character::casting::Casting::load_pair(a, r, 1)?;
                    for index in [20010,20009,20031] {
                        self.objects.insert(index,ObjectDefinition::load(a,index.into())?.into());
                    }
                }
                34 | 76 => {
                    crate::character::casting::Casting::load_pair(a, r, usize::from(id == 34))?;
                    if id==76 {
                        names.extend(["frenzy/buff","frenzy/ball","frenzy/balllayer","frenzy/createball"].map(str::to_owned));
                        for n in 1..=4 {
                            names.extend((1..=4).map(|i|format!("frenzy/sword{n}-{i}")));
                        }
                    }
                    names.extend(if id == 34 {
                        ["pinchhpregen1", "pinchhpregen2"]
                    } else {
                        ["frenzy/cast", "frenzy/blast"]
                    }.map(str::to_owned));
                }
                25 | 32 | 36 | 41 => {
                    let index = match id {
                        32 => {
                            names.extend(["releasewave1".to_string(), "releasewave2".to_string()]);
                            20018
                        }
                        36 => 20012,
                        41 => 20013,
                        _ => 20011,
                    };
                    crate::character::casting::Casting::load_pair(a, r, usize::from(id == 32))?;
                    self.objects.insert(index, ObjectDefinition::load(a, index.into())?.into());
                }
                20..=22 => self.load_wave(a, r, id, &mut names)?,
                57 | 74 => self.load_wave_area(a,r,fx,id)?,
                65 => {
                    self.objects.insert(20050,ObjectDefinition::load(a,20050)?.into());
                    names.extend(hop::LAYERS.map(String::from));
                }
                62 => self.load_stand_alone(a, r, fx)?,
                58 => {
                    self.objects.insert(20022,ObjectDefinition::load(a,20022)?.into());
                    let sd=dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?;
                    self.grab.offset=[sd.int("vs hit x offset")?,sd.int("vs hit z offset")?];
                    names.extend(vane::LAYERS.map(String::from));
                }
                64 => {
                    self.objects.insert(20028,ObjectDefinition::load(a,20028)?.into());
                    self.gore.particle=Some(crate::passive_object::moving::load_motion(a,"character/swordman/particle/gorecross.ptl")?);
                    names.extend(gore::LAYERS.map(String::from));
                }
                79 => {
                    self.objects.insert(20041,ObjectDefinition::load(a,20041)?.into());
                    self.typhoon = rave::Typhoon::load(a)?;
                    self.rave_hit=Some(crate::passive_object::EffectClip::load(a,
                        "character/swordman/effect/animation/bloodyrave/hit.ani")?);
                    names.extend(rave::layers());
                }
                81 => {
                    for index in [20043,20044] {
                        self.objects.insert(index,ObjectDefinition::load(a,index.into())?.into());
                    }
                    names.extend(outrage::LAYERS.map(str::to_owned));
                }
                85 => {
                    crate::character::casting::Casting::load_pair(a,r,1)?;
                    // 5C5D43..5C5D72 仅对施法的两个动画实例应用 4BA080(3)。
                    for i in 1..=2 {
                        let name = format!("hellbenter/cast{i}");
                        self.load_layer(a, r, fx, name.clone())?;
                        fx.animations[self.layers[&name]].animation.set_flip_type(3);
                    }
                    names.extend(hellbenter::layers());
                    names.push("hellbenter/ballhead".to_string());
                    self.objects.insert(20052,ObjectDefinition::load(a,20052)?.into());
                    self.hell.offset=dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?.int("hbt x offset")?;
                    names.extend((1..=3).map(|n|format!("hellbenter/finish{n}")));
                }
                86 => {
                    self.objects.insert(20051, ObjectDefinition::load(a, 20051)?.into());
                    names.extend(hundred::layers());
                }
                73 => {
                    self.illusion.load(a)?;
                    for index in 20033..=20037 {
                        self.objects.insert(index, ObjectDefinition::load(a, index.into())?.into());
                    }
                    names.extend(illusion::LAYERS.map(String::from));
                }
                77 => {
                    // 79A9D4 第三段跨过两个不同技能的动作，不连续加载中间的 CHR 项。
                    r.resources.motions.load_extra(a, 65, r.resources.now_ms)?;
                    let handle = r.resources.load_attack(a, AttackSelection::Extra(56))?
                        .context("missing full moon attack")?;
                    self.attacks.insert(56, handle);
                    names.extend(moonlight::LAYERS.map(String::from));
                }
                1 => {
                    self.objects
                        .insert(20039, ObjectDefinition::load(a, 20039)?.into());
                    names.extend(["guard/spark".into(), "guard/dust".into()]);
                }
                UPPER_SLASH => {
                    self.upper_frame =
                        dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?
                            .int("upper slash start frame")?
                }
                8 => {
                    names.extend((1..=5).map(|i| format!("tripleslash/slash{i}")));
                    names.extend((1..=2).map(|i| format!("tripleslash/move{i}")));
                }
                9 => {
                    for color in ["none", "blue_ldodge", "red_ldodge", "white_ldodge"] {
                        for layer in ["upper", "under"] {
                            names.push(format!("momentaryslash/momentaryslash_{color}_{layer}"));
                        }
                    }
                }
                11 => {
                    self.dash_frame =
                        dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?
                            .int("damh start frame")?;
                    self.objects
                        .insert(20020, ObjectDefinition::load(a, 20020)?.into());
                    names.extend((1..=2).map(|i| format!("dashattackmultihit{i}")));
                }
                16 => {
                    self.objects
                        .insert(20016, ObjectDefinition::load(a, 20016)?.into());
                    names.push("jumpattackhold".to_owned());
                }
                17 => {
                    for n in [1, 2] {
                        for layer in ["upper", "under"] {
                            names.push(format!(
                                "jumpattackmulti/jumpchainattackslash{n}_katana_{layer}"
                            ));
                            names.push(format!(
                                "jumpattackmulti/jumpchainattackslash{n}_{layer}_effect"
                            ));
                        }
                    }
                    names.push("jumpattackmulti/jumpchainattacknormal_upper_effect".into());
                }
                67 => {
                    for name in ["short", "blade", "blunt", "heavy", "light"] {
                        names.push(format!("weaponcombo/{name}"));
                    }
                    for i in 1..=3 {
                        for j in 1..=6 {
                            names.push(format!("weaponcombo/light{i}-{j}"));
                        }
                    }
                }
                72 => {
                    for i in 1..=2 {
                        names.push(format!("rapidmoveslash/move{i}"));
                        names.push(format!("rapidmoveslash/slash{i}"));
                        for j in 1..=6 {
                            for stem in ["lightready", "lightmove"] {
                                names.push(format!("rapidmoveslash/{stem}{i}-{j}"));
                            }
                        }
                    }
                    names.push("rapidmoveslash/dust".into());
                }
                68 => {
                    self.objects
                        .insert(20030, ObjectDefinition::load(a, 20030)?.into());
                    for name in [
                        "dash",
                        "up-slash",
                        "charge",
                        "down-slash",
                        "dustdash",
                        "dustdashlast",
                    ] {
                        names.push(format!("chargecrash/{name}"));
                    }
                }
                _ => unreachable!(),
            }
            let start = fx.animations.len();
            for name in names {
                let duplicate = name.starts_with("hundredsword/weaponready");
                self.load_layer(a, r, fx, name)?;
                if duplicate {
                    // 79B9F7 每个普通或高光 ANI 对应两套独立的变体。
                    fx.animations.push(fx.animations.last().unwrap().clone());
                }
            }
            self.cache_ghost_layers(id,fx);
            if id == 17 {
                self.jump_layers = start..fx.animations.len();
            }
            self.loaded.insert(id);
        }
        Ok(())
    }
    /// 79C91B、79C96A 分别计算普通跳跃攻击和后跳斩的冲击波、浮空力、击退力。
    fn blunt(kind: SwordmanWeapon, v: &mut Values<'_>, back_step: bool) -> Option<(i32,i32,i32)> {
        if back_step {
            (v.rank(49)>0 && v.unlocked(kind,&[(Blunt, 0)]))
                .then(|| (v.damage(15,3),v.level(15,2),v.fixed(49,0)))
        } else {
            v.unlocked(kind,&[(Blunt, 2)])
                .then(|| (v.damage(15,8),v.level(15,7),v.fixed(15,3)))
        }
    }
    /// 79AD15、78B3B1 共用同一份技能前置与创建参数，接收端也从角色技能复核。
    fn parameter(index: u16, kind: SwordmanWeapon, v: &mut Values<'_>) -> Option<i32> {
        match index {
            20013 if v.rank(41)>0 => Some(v.rank(41)),
            20012 if v.rank(36)>0 => Some(v.rank(36)),
            20018 if v.rank(32)>0 => Some(v.damage(32,0)),
            20011 if v.rank(25)>0 => Some(v.rank(25)),
            20001 if v.rank(20)>0 => Some(v.rank(20)),
            20002 if v.rank(21)>0 => Some(v.rank(21)),
            20024 | 20025 if v.rank(22)>0 => Some(v.rank(22)),
            20016 if v.rank(16) > 0 => Some(v.damage(16, 1)),
            20029
                if v.rank(72) > 0 || v.rank(76)>0
                    || kind == LightSword && v.rank(67) > 0
                    || v.rank(17) > 0 && v.unlocked(kind, &[(Katana, 1)]) =>
            {
                Some(0)
            }
            20039 => Self::guard_data(kind, v).map(|w| w.0),
            20020 if v.rank(11) > 0 && v.unlocked(kind, &[(LightSword, 0)]) => Some(v.percent(4, 2) - 100),
            20030 if v.rank(68) > 0 && v.unlocked(kind, &[(GreatSword, 2), (Blunt, 1)]) => Some(if kind == GreatSword {
                v.damage(14, 2)
            } else {
                v.damage(15, 4)
            }),
            _ => None,
        }
    }
    /// 4FA8F0 根据角色朝向偏移，创建后交由 ObjectWorld 管理碰撞、寿命和网络编号。
    pub(crate) fn emit(
        &mut self,
        r: &mut CharacterRuntime,
        objects: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        kind: SwordmanWeapon,
    ) -> Result<()> {
        self.emit_drive(r,objects)?;
        self.emit_moon(r,objects)?;
        for explosion in std::mem::take(&mut objects.bead_explosions) {
            if IsMyControlObject(r) {
                self.create_bead_explosion(r,objects,explosion,None,r.resources.now_ms)?;
            }
        }
        if IsMyControlObject(r) && self.loaded.contains(&88) {
            self.emit_eye(r, objects, modifier)?;
        }
        if IsMyControlObject(r)
            && GetState(&r.action).job::<State>() == Some(State::HellbenterFinish)
            && r.resources
                .motions
                .motion_snapshot()
                .is_some_and(|m| GetCurrentFrameIndex(&m) >= 3)
            && !self.hell.emitted
        {
            self.create_column(r, objects, None, r.resources.now_ms)?;
        }
        if IsMyControlObject(r) && self.blast.pending {
            self.emit_blast(r,objects,modifier)?;
        }
        if IsMyControlObject(r) && self.illusion.pending.is_some() {
            self.illusion.emit(r, objects, &self.objects, modifier)?;
        }
        for spawn in std::mem::take(&mut objects.wave_children) {
            if IsMyControlObject(r) {
                self.create_owned_object(r, objects, modifier, spawn)?;
            }
        }
        let Some(index) = self.pending.take() else {
            return Ok(());
        };
        if !IsMyControlObject(r) {
            return Ok(());
        }
        if matches!(index,20014|20026|20040|20053|20045|20046) {
            return self.emit_ghost(index,r,objects,modifier);
        }
        if index == 20019 {
            self.grand.spawn(r, objects, &self.objects, modifier, None, r.resources.now_ms)?;
            return Ok(());
        }
        let Some(parameter) = Self::parameter(
            index,
            kind,
            &mut Values {
                skills: &r.skills,
                modifier,
            },
        ) else {
            return Ok(());
        };
        let right = GetDirection(&r.resources) == Direction::Right;
        let mut position = r.position();
        if matches!(index, 20011..=20013) {
            position[0]+=if right{122}else{-122};
        } else if index == 20002 {
            position[0] += if right { 100 } else { -100 };
            position[1] -= 4;
        } else if index == 20030 {
            position[0] += if right { 120 } else { -120 };
        } else if !matches!(index, 20001 | 20018 | 20024) {
            position[1] += 1;
            position[2] += 1;
        }
        self.create_owned_object(
            r,
            objects,
            modifier,
            crate::passive_object::OwnedSpawn {
                index,
                position,
                parameter,
                right,
            },
        )
    }
    /// 4FA8F0 和后继物件直接调用的 4FA3A0 在绝对坐标确定后共用创建、初始化及 15 消息。
    fn create_owned_object(
        &self,
        r: &CharacterRuntime,
        objects: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        spawn: crate::passive_object::OwnedSpawn,
    ) -> Result<()> {
        let crate::passive_object::OwnedSpawn {
            index,
            position,
            parameter,
            right,
        } = spawn;
        let definition = self
            .objects
            .get(&index)
            .context("missing swordman object")?
            .clone();
        let id = objects.create_at_level(
            definition,
            position.map(|v| v as f32),
            right,
            r.resources.now_ms,
            parameter,
        )?;
        if matches!(index, 20011..=20013) {
            Self::install_ghost(
                objects,
                id,
                &r.attributes,
                &mut Values {
                    skills: &r.skills,
                    modifier,
                },
            )?;
        }
        if matches!(index, 20001..=20007 | 20024 | 20025) {
            Self::install_wave(
                objects,
                id,
                &mut Values {
                    skills: &r.skills,
                    modifier,
                },
            )?;
        }
        if let Some(owner) = r.network_identity {
            let o = objects
                .instances
                .iter_mut()
                .find(|o| o.id == id)
                .context("missing swordman instance")?;
            let packet = StationaryObjectPacket {
                owner: Some(owner),
                identity: o.local_identity(),
                index,
                parameter,
                direction: if right {
                    ObjectDirection::Right
                } else {
                    ObjectDirection::Left
                },
                position: position.map(|v| v as i16),
                data: [],
            };
            o.stationary_creation =
                Some(Box::new(crate::passive_object::StationaryCreation::Empty(
                    packet,
                    if index == 20020 { owner } else { [u16::MAX, 0] },
                )));
        }
        Ok(())
    }
    /// 641160 三种鬼神按同一来源的等级和装备修正取值。萨亚的伤害和冰冻分别取列。
    fn install_ghost(objects: &mut ObjectWorld, id: u32, attributes: &crate::character::attributes::CharacterAttributes, v: &mut Values<'_>) -> Result<()> {
        let o = objects
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing CNGhost")?;
        if o.definition.index == 20012 {
            let atk = o.attack.as_mut().context("missing Saya attack")?;
            v.install_freeze(atk, 36, o.level, 2)?;
            o.install_saya(
                v.fixed(36, 1),
                v.fixed(36, 2),
                v.fixed(36, 3),
                GetLevelData(&v.skills.skills[&36], 1, o.level, Some(v.modifier)),
            )
        } else {
            let skill = if o.definition.index == 20011 { 25 } else { 41 };
            o.install_khazan(
                v.fixed(skill, 1),
                GetLevelData(&v.skills.skills[&skill], 0, o.level, Some(v.modifier)),
                GetLevelData(&v.skills.skills[&skill], 2, o.level, Some(v.modifier)),
                GetLevelData(&v.skills.skills[&skill], 1, o.level, Some(v.modifier)),
                attributes,
                v.modifier.mode,
            )
        }
    }
    /// 944CEE 的无 PTL 分派仅安装一次对象，不在远端状态入口重复发射或结算。
    pub(crate) fn receive(
        &mut self,
        r: &mut CharacterRuntime,
        objects: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        kind: SwordmanWeapon,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let Some(owner) = r.network_identity else {
            return Ok(false);
        };
        let header = PassiveObjectHeader::decode(body)?;
        if matches!(header.index,20021|20038) {
            return self.receive_wave_area(r,objects,modifier,body,header,seat,now);
        }
        if matches!(header.index, 20055..=20058) {
            return self.receive_eye(r, objects, modifier, header, body, seat, now);
        }
        if header.index==20023 {return self.receive_drive(r,objects,body,seat,now);}
        if header.index==48012 {return self.receive_rasa(r,objects,header,body,seat,now);}
        if header.index==20047 && self.objects.contains_key(&20047) {return objects.receive_kalla_fire(self.objects.get(&20047),r,body,seat,now,&ghost::objects::fire_data(&mut Values{skills:&r.skills,modifier}));}
        if matches!(header.index,20014|20015|20026|20040|20053|20054|20045|20046) {
            return self.receive_ghost(r,objects,modifier,header,body,seat,now);
        }
        if header.index==20041 {return self.receive_rave(r,objects,modifier,body,seat,now);}
        if header.index == 20027 {
            return self.receive_stand_alone(r, objects, modifier, body, seat, now);
        }
        if matches!(header.index,20043|20044) {
            return self.receive_outrage(r,objects,body,seat,now,header.index);
        }
        if header.index==20052 {
            return self.receive_column(r,objects,body,seat,now);
        }
        if matches!(header.index, 20009 | 20010 | 20031) {
            return self.receive_blast(r,objects,modifier,body,seat,now);
        }
        if matches!(header.index, 20011..=20013 | 20018) {
            use crate::character::state::CastingPhase::*;
            let expected = match header.index {
                20011 => (25, Casting),
                20012 => (36, Casting),
                20013 => (41, Casting),
                _ => (32, Preparing),
            };
            if self.cast_received
                || GetState(&r.action) != Action::Casting
                || r.casting.is_none_or(|c| (c.skill, c.phase) != expected)
            {
                return Ok(false);
            }
        }
        if header.index==20048 {
            return self.receive_bead_explosion(r,objects,body,seat,now);
        }
        if header.index==20032 {
            let p=dnf_protocol::peer::PassiveObjectPacket::decode_body(body)?;
            return self.bead.spawn(r,objects,&self.objects,modifier,Some((p,seat)),now);
        }
        if matches!(header.index, 20008 | 20019) {
            let p = dnf_protocol::peer::PassiveObjectPacket::decode_body(body)?;
            return self.grand.spawn(r, objects, &self.objects, modifier, Some((p, seat)), now);
        }
        if header.index==20050 {
            return self.receive_hop(r,objects,modifier,body,seat,now);
        }
        if matches!(header.index, 20017 | 20049) {
            return self.receive_blood(r, objects, modifier, body, seat, now);
        }
        if header.index==20022 {
            return self.receive_vane(r,objects,modifier,body,seat,now);
        }
        if header.index==20028 {
            return self.receive_gore(r,objects,modifier,body,seat,now);
        }
        if header.index == 20051 {
            return self.receive_hundred(r, objects, modifier, body, seat, now);
        }
        if (20033..=20037).contains(&header.index) {
            return self.illusion.receive(r, objects, &self.objects, modifier, header, body, seat, now);
        }
        let secondary = if header.index == 20020 {
            owner
        } else {
            [u16::MAX, 0]
        };
        let mut v = Values {skills:&r.skills,modifier};
        let valid_parameter = if matches!(header.index, 20011..=20013) {
            v.valid_rank([25,36,41][usize::from(header.index - 20011)], header.parameter)
        } else if matches!(header.index, 20002..=20007) {
            let step = header.parameter >> 16;
            v.rank(21) > 0
                && header.parameter & 0xffff == v.rank(21)
                && (0..v.level(21, 1)).contains(&step)
                && header.index == 20002 + (step % 6) as u16
        } else if header.index == 20059 {
            [false,true].into_iter().any(|back_step| Self::blunt(kind,&mut v,back_step).is_some_and(|(power,_,_)|power==header.parameter))
        } else {
            Self::parameter(header.index,kind,&mut v)==Some(header.parameter)
        };
        if IsMyControlObject(r)
            || header.owner != Some(owner)
            || header.identity[0] != passive_network(seat)
            || objects
                .instances
                .iter()
                .any(|o| o.local_identity() == header.identity)
            || !valid_parameter
        {
            return Ok(false);
        }
        let Some(definition) = self.objects.get(&header.index) else {
            return Ok(false);
        };
        let (position, direction, target) = if header.index == 20016 {
            let p = StationaryObjectPacket::<2>::decode_body(body)?;
            let mut v = Values {
                skills: &r.skills,
                modifier,
            };
            if !p.direction.horizontal() || u16::from_le_bytes(p.data) != v.level(16, 2) as u16 {
                return Ok(false);
            }
            (p.position, p.direction, Some(p.data.to_vec()))
        } else if header.index == 20059 {
            let p = StationaryObjectPacket::<4>::decode_body(body)?;
            if p.direction != ObjectDirection::Neutral || p.position[2] != 0 {
                return Ok(false);
            }
            (p.position, p.direction, Some(p.data.to_vec()))
        } else if header.index == 20039 {
            let p = StationaryObjectPacket::<10>::decode_body(body)?;
            if !p.direction.horizontal()
                || Self::guard_data(
                    kind,
                    &mut Values {
                        skills: &r.skills,
                        modifier,
                    },
                ) != Some((p.parameter, p.data))
            {
                return Ok(false);
            }
            (p.position, p.direction, Some(p.data.to_vec()))
        } else {
            let p = StationaryObjectPacket::<0>::decode_with_secondary(body, secondary)?;
            if !p.direction.horizontal() {
                return Ok(false);
            }
            (p.position, p.direction, None)
        };
        let id = objects.create_stationary(
            definition.clone(),
            position.map(i32::from),
            direction.initial_right(),
            header.parameter,
            now,
            (header.identity[0], Some(header.identity[1])),
        )?;
        if matches!(header.index, 20011..=20013) {
            Self::install_ghost(objects, id, &r.attributes, &mut Values { skills: &r.skills, modifier })?;
            self.cast_received=true;
        }
        if header.index == 20018 { self.cast_received = true; }
        if matches!(header.index, 20001..=20007 | 20024 | 20025) {
            Self::install_wave(
                objects,
                id,
                &mut Values {
                    skills: &r.skills,
                    modifier,
                },
            )?;
        }
        if let Some(data) = target {
            objects
                .instances
                .iter_mut()
                .find(|o| o.id == id)
                .context("missing impact")?
                .apply_creation_data(&data)?;
        }
        Ok(true)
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
        ) || GetState(&r.action).job::<State>() == Some(State::ChargeCrash) && self.phase == 2
        {
            r.resources.motions.set_paused(false, r.resources.now_ms)?;
        }
        if GetState(&r.action).job::<State>() == Some(State::BloodyRave) && self.phase == 0 {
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
    /// 78873B..7887C7 只处理普通施法。波动爆发覆盖两段，死亡墓碑和不动明王阵只覆盖出手段。
    /// 本地和接收端在进入动作与逐帧更新时共用，7932A4、793321 在离开时撤销技能覆盖。
    pub(crate) fn advance_cast_armor(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        use crate::character::state::CastingPhase;
        if GetState(&r.action) == Action::Casting
            && !r.hp.dead
            && let Some(cast) = r.casting
            && cast.item_style == 0
            && (cast.skill == 32 || (matches!(cast.skill, 44 | 74) && cast.phase == CastingPhase::Casting))
        {
            SetCustomDamageType(&mut r.resources.motions, Some(1), r.resources.now_ms)?;
            self.armored = true;
        }
        Ok(())
    }

    /// 78CE73、78DCFD 选择动作和速度，79E49E、79E78B 区分准备时立即创建与出手后布阵。
    pub(crate) fn enter_cast(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain, request: &StateRequest) -> Result<()> {
        use crate::character::state::CastingPhase;
        let mut v = Values { skills: &r.skills, modifier };
        let args = request.arguments.as_slice();
        let id = match args {
            [1]|[1,_]|[2] => r.casting.context("missing swordman preparation")?.skill,
            [0,0,skill,..] => *skill,
            _ => anyhow::bail!("invalid swordman cast"),
        };
        if matches!(id,18|30|44|75|82|84) {
            return self.enter_ghost_cast(r,fx,modifier,request,id);
        }
        if id == 47 { return self.enter_wave_mark(r, fx, modifier, request); }
        if id==74 {return self.enter_wave_spin(r,fx,modifier,request);}
        if id==23 {return self.enter_sacrifice(r,fx,modifier,request);}
        if matches!(id, 24 | 34 | 76 | 85) {
            return self.enter_blood_cast(r,fx,modifier,request,id);
        }
        ensure!(matches!(id, 25 | 32 | 36 | 41) && self.loaded.contains(&id) && v.rank(id) > 0,
            "unavailable swordman cast");
        let (motion, rate, prepare) = if id == 32 {
            (1, 4, 0)
        } else {
            (0, 0, GetCastTime(&v.skills.skills[&id], v.modifier))
        };
        ensure!(args == [1] || args == [0,0,id,prepare,v.fixed(id,0),motion,4,rate],
            "invalid swordman cast parameters");
        let cast = crate::character::casting::Casting::enter_with_rate(r, ActionEntryRequest {
            state: request.state, arguments: request.arguments.clone(),
            reset_state_timer: true, reset_body_motion: true,
        }, rate, motion)?;
        if cast.phase == CastingPhase::Preparing {
            self.cast_received = false;
            if id == 32 {
                if let Some(cast) = &mut r.casting {
                    cast.hide_gauge();
                }
                self.attach(&r.resources, fx, "releasewave1", 1, [0; 2])?;
                self.attach(&r.resources, fx, "releasewave2", -1, [0; 2])?;
                self.pending = Some(20018);
            }
        } else if id != 32 {
            let (sound, object) = if id == 25 {
                ("SM_GHOST_KAZHAN", 20011)
            } else if id == 36 {
                ("SM_GHOST_SAYA", 20012)
            } else {
                ("SM_GHOST_BREMEN", 20013)
            };
            self.remember_drive(id);
            r.resources.play(sound);
            self.pending = Some(object);
        }
        Ok(())
    }
    /// 7818D6、78142C 在公共状态 8 读取本段的主体和攻击。空连斩保留空中攻击的公共物理。
    pub(crate) fn prepare(
        &mut self,
        r: &mut CharacterRuntime,
        state: Action,
        args: &[i32],
        attack: SwordmanAttackState,
        kind: SwordmanWeapon,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        let res = &mut r.resources;
        let ordinary = state == Action::NormalAttack && attack == SwordmanAttackState::Normal
            && matches!(args, [_] | [_, _]);
        self.frenzy_combo = ordinary
            && r.common_skills.active(76) && self.loaded.contains(&76);
        self.eye.combo = ordinary
            && r.common_skills.active(88) && self.loaded.contains(&88);
        if self.eye.combo {
            let n = usize::try_from(args[0])?;
            ensure!(n < 3, "invalid wave eye attack index");
            self.eye.emitted = false;
            self.frenzy_combo = false;
            res.attack_motion = Some((ActionMotion::NormalAttack, 91+n, Some(self.attacks[&(63+n)])));
        }
        if self.frenzy_combo {
            let n = usize::try_from(args[0])?;
            ensure!(n < 4, "invalid frenzy attack index");
            res.attack_motion = Some((ActionMotion::NormalAttack, 57+n, Some(self.attacks[&(49+n)])));
        }
        if state == Action::NormalAttack
            && attack == SwordmanAttackState::WeaponCombo
            && let [n, _] = args
        {
            let &(motion, index) = COMBO
                .get(kind.index())
                .and_then(|t| t.get(*n as usize))
                .context("invalid weapon combo")?;
            let handle = *self
                .attacks
                .get(&index)
                .context("weapon combo not learned")?;
            res.attack_motion = Some((ActionMotion::NormalAttack, motion, Some(handle)));
        }
        if state == Action::JumpAttack
            && let [17, n] = args
        {
            ensure!(
                (0..=1).contains(n) && self.loaded.contains(&17),
                "invalid aerial slash"
            );
            // 79CB8A 未开启太刀精通时直接跳到公共挥动声，不切换主体。
            self.katana = Values {
                skills: &r.skills,
                modifier,
            }
            .unlocked(kind, &[(Katana, 1)]);
            self.airborne = self.katana.then_some(*n);
            if self.katana {
                res.attack_motion = Some((ActionMotion::JumpAttack, 23 + *n as usize, None));
            }
        } else if state != Action::Jump {
            self.airborne = None;
            self.katana = false;
        }
        Ok(())
    }
    /// 79D2BA 与 79CB03 覆盖公共入口安装好的 ATK，不改注册表。
    pub(crate) fn after_common(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        kind: SwordmanWeapon,
        attack: SwordmanAttackState,
        request: &StateRequest,
    ) -> Result<()> {
        if GetState(&r.action) == Action::NormalAttack {
            r.next_attack_override = self.combo.enter(attack, r.action.getAttackIndex());
        }
        let res = &mut r.resources;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        if GetState(&r.action) == Action::JumpAttack {
            self.landing = Default::default();
            let back_step = request.arguments.as_slice()==[49];
            if back_step { r.action.current_attack_skill=49; }
            if (back_step || request.arguments.is_empty()) && let Some((power,lift,push)) = Self::blunt(kind,&mut v,back_step) {
                self.landing.power = Some(power);
                let info = &mut res.motions.attack;
                info.bounce = 1;
                SetCurrentAttacknUpForce(info, lift);
                SetCurrentAttacknBackForce(info, push);
            }
        }
        // 79C7DB 在新一轮起跳清零，79CAFD 让太刀首击也能使用普通刀光。
        if GetState(&r.action) == Action::Jump && r.action.jump_attack_count <= 0 {
            self.normal_jump_effect = false;
        }
        if GetState(&r.action) == Action::JumpAttack && self.loaded.contains(&17) {
            self.normal_jump_effect |= kind == Katana;
            // 79CADE、79CED8 在进入时重设附加动画比例。
            let scale = match kind {
                ShortSword => 0.8,
                GreatSword => 1.,
                _ => 0.9,
            };
            for e in &mut fx.animations[self.jump_layers.clone()] {
                e.scale = scale;
            }
        }
        if GetState(&r.action) == Action::NormalAttack && self.eye.combo {
            let n = r.action.getAttackIndex();
            self.attach(res, fx, &format!("waveeye/attack{}", n + 1), 1, [0; 2])?;
            SetCurrentAttackBonusRate(&mut res.motions.attack, v.percent(88, 2 + n) - 100);
        } else if GetState(&r.action) == Action::NormalAttack && self.frenzy_combo {
            let n=r.action.getAttackIndex()+1;
            for (i,layer) in [-2,-1,1,2].into_iter().enumerate() {
                self.attach(res,fx,&format!("frenzy/sword{n}-{}",i+1),layer,[0;2])?;
            }
            let info = &mut res.motions.attack;
            info.damage_bonus =
                (GetCurrentAttackBonusRate(info) + 100) * v.fixed(76, 2) / 100 - 100;
            info.damage *= v.fixed(76, 3) as f32 * 0.01;
        } else if GetState(&r.action) == Action::NormalAttack
            && attack == SwordmanAttackState::WeaponCombo
            && let [n, _] = request.arguments.as_slice()
        {
            r.action.current_attack_skill = attack.native_code();
            let table = COMBO[kind.index()];
            if *n as usize + 1 == table.len() {
                let (name, layer) = match kind {
                    ShortSword => ("short", 1),
                    Katana => ("blade", 1),
                    Blunt => ("blunt", 1),
                    GreatSword => ("heavy", -1),
                    LightSword => ("light", 4),
                    _ => unreachable!(),
                };
                self.attach(res, fx, &format!("weaponcombo/{name}"), layer, [0; 2])?;
                if kind == GreatSword && v.fixed(67, 0) == 1 {
                    self.armored = true;
                    SetCustomDamageType(&mut res.motions, Some(1), res.now_ms)?;
                }
            }
            if kind == LightSword {
                for i in 1..=6 {
                    self.attach(
                        res,
                        fx,
                        &format!("weaponcombo/light{}-{i}", n + 1),
                        if i <= 3 { i - 4 } else { i - 3 },
                        [0; 2],
                    )?;
                }
            }
        } else if GetState(&r.action) == Action::JumpAttack
            && let [17, n] = request.arguments.as_slice()
        {
            r.action.current_attack_skill = 17;
            SetCurrentAttackBonusRate(&mut res.motions.attack, v.percent(17, 0) - 100);
            if self.katana {
                res.motions.attack.damage_bonus += v.percent(13, 3) - 100;
                for (suffix, layer) in [("under", -1), ("upper", 1)] {
                    self.attach(
                        res,
                        fx,
                        &format!(
                            "jumpattackmulti/jumpchainattackslash{}_katana_{suffix}",
                            n + 1
                        ),
                        layer,
                        [0; 2],
                    )?;
                }
            }
        }
        Ok(())
    }
    /// 793E45 的职业分派，状态八及七仍由公共入口处理。
    pub(crate) fn handles(state: Action) -> bool {
        matches!(
            state.job::<State>(),
            Some(
                State::Guard
                    | State::Wave
                    | State::ShockWaveArea | State::WaveSpinAreaBomb
                    | State::WaveEye | State::WaveEyeClaw | State::WaveEyeWing | State::WaveEyeSpear
                    | State::GhostStepSlash | State::Kalla | State::Blache
                    | State::GrandWave | State::ReflectGuard
                    | State::BloodLust
                    | State::HopSmash
                    | State::VaneSlash
                    | State::GoreCross
                    | State::HitBack
                    | State::BloodyRave
                    | State::StandAloneWave
                    | State::OutRageBreak
                    | State::HellbenterFinish
                    | State::HundredSwordReady | State::HundredSwordMove | State::HundredSwordFinish
                    | State::IllusionSlash
                    | State::MoonlightSlash
                    | State::AshenFork
                    | State::RapidMoveSlash
                    | State::TripleSlash
                    | State::MomentarySlash
                    | State::DashAttackMultiHit
                    | State::UpperSlashAfter
                    | State::ChargeCrash
            )
        )
    }

    /// 795000 的分段、795428 的拔刀斩、79ADDC 的追加上挑和 799ECD 的破军共用角色入口。
    pub(crate) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        kind: SwordmanWeapon,
        request: &StateRequest,
    ) -> Result<()> {
        let state = request
            .state
            .job::<State>()
            .context("missing swordman state")?;
        if matches!(state,State::HardAttack|State::GhostStepSlash|State::Kalla|State::Blache) {
            return self.enter_ghost_action(r,fx,modifier,request,state);
        }
        if matches!(state, State::ShockWaveArea | State::WaveSpinAreaBomb) {
            return self.enter_wave_area(r,fx,modifier,request,state);
        }
        if state==State::BloodyRave {return self.enter_rave(r,fx,modifier,request);}
        if state == State::StandAloneWave {
            return self.enter_stand_alone(r, fx, modifier, kind, request);
        }
        if state==State::OutRageBreak {
            return self.enter_outrage(r,fx,modifier,request);
        }
        if state==State::HellbenterFinish {
            return self.enter_hell(r,fx,modifier,request);
        }
        if state == State::AshenFork {
            return self.enter_ashen(r, modifier, kind, request);
        }
        if state == State::RapidMoveSlash {
            return self.enter_rapid(r, fx, modifier, kind, request);
        }
        if state == State::Guard {
            return self.enter_guard(r, fx, modifier, kind, request);
        }
        if state == State::BloodLust {
            return self.enter_blood(r, fx, modifier, request);
        }
        if state == State::ReflectGuard {
            return self.enter_bead(r,fx,modifier,request);
        }
        if state == State::GrandWave {
            return self.enter_grand_wave(r, fx, modifier, request);
        }
        if wave_eye::handles(state) {
            return self.enter_eye(r, fx, modifier, request, state);
        }
        if state==State::Wave {
            return self.enter_wave(r,modifier,kind,request);
        }
        if state==State::HopSmash {
            return self.enter_hop(r,fx,modifier,kind,request);
        }
        if state==State::VaneSlash {
            return self.enter_vane(r,fx,modifier,kind,request);
        }
        if state==State::GoreCross {
            return self.enter_gore(r,fx,modifier,request);
        }
        if hundred::handles(state) {
            return self.enter_hundred(r, fx, modifier, request, state);
        }
        if state == State::IllusionSlash {
            return self.enter_illusion(r, modifier, kind, request);
        }
        if state == State::MoonlightSlash {
            return self.enter_moonlight(r, fx, modifier, request);
        }
        let args = &request.arguments[..];
        let phase = args.first().copied().unwrap_or(0);
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let (id, motion, attack) = match state {
            State::HitBack => {
                ensure!(matches!(args, [0 | 1]), "invalid hit back direction");
                (7, 2, 1)
            }
            State::TripleSlash => {
                ensure!(matches!(args, [0..=4, 0..=4]), "invalid triple slash");
                self.limit = if v.unlocked(kind, &[(LightSword, 1), (Katana, 0)]) {
                    5
                } else {
                    3
                };
                ensure!(phase < self.limit, "locked triple slash");
                let attack = if self.limit == 3 && phase == 2 {
                    7
                } else {
                    phase + 2
                };
                (8, phase as usize + 3, attack as usize)
            }
            State::MomentarySlash => {
                ensure!(
                    args.is_empty() || args == [1] && v.unlocked(kind, &[(Katana, 2), (LightSword, 3)]),
                    "invalid momentary slash"
                );
                (9, 8, 8)
            }
            State::DashAttackMultiHit => {
                ensure!(args.is_empty(), "invalid dash attack");
                (11, 11, 14)
            }
            State::UpperSlashAfter => {
                ensure!(
                    args.is_empty() && v.unlocked(kind, FOLLOW_UP),
                    "invalid upper slash followup"
                );
                (UPPER_SLASH, 16, 19)
            }
            State::ChargeCrash => {
                ensure!(
                    matches!(args, [0 | 1, 0] | [2] | [3, 0..=i32::MAX]),
                    "invalid charge crash"
                );
                if phase >= 2 {
                    ensure!(v.unlocked(kind, &[(GreatSword, 2), (Blunt, 1)]), "locked charge crash");
                }
                (68, 43 + phase.min(2) as usize, 42 + phase.min(2) as usize)
            }
            _ => anyhow::bail!("unsupported swordman action"),
        };
        ensure!(
            v.rank(id) > 0 && self.loaded.contains(&id),
            "unlearned swordman action"
        );
        let handle = *self
            .attacks
            .get(&attack)
            .context("missing swordman attack handle")?;
        self.phase = phase;
        basic::begin_motion(r, motion, handle)?;
        r.action.current_attack_skill = id;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let info = &mut r.resources.motions.attack;
        let mut dash = None;
        let mut speed = 2;
        let mut sounds = vec![];
        match state {
            // 794E05..794F4A 反击只取一个朝向参数，命中音沿用当前武器。
            State::HitBack => {
                crate::global::motion::SetCurrentDirection(if phase == 0 { Direction::Left } else { Direction::Right }, &r.movement, &mut r.resources.facing);
                SetCurrentAttackBonusRate(info, v.percent(7, 1) - 100);
                r.resources.play("SM_HITBACK");
                r.resources.weapon_attack(0, 2);
            }
            State::TripleSlash => {
                match args[1] {
                    0 => crate::global::motion::SetCurrentDirection(Direction::Left, &r.movement, &mut r.resources.facing),
                    1 => crate::global::motion::SetCurrentDirection(Direction::Right, &r.movement, &mut r.resources.facing),
                    _ => {}
                }
                let column = if self.limit == 3 {
                    [0, 0, 1][phase as usize]
                } else {
                    [0, 0, 0, 1, 2][phase as usize]
                };
                basic::set_skill_damage(info, v.percent(8, column), v.damage(8, column + 3))?;
                if phase == 4 {
                    SetCurrentAttacknUpForce(
                        info,
                        if kind == LightSword {
                            v.level(4, 3)
                        } else {
                            v.level(13, 2)
                        },
                    );
                }
                dash = Some([v.fixed(8, 0), v.fixed(8, 1)]);
                sounds.push(if phase + 1 == self.limit {
                    "SM_TRIPLE3"
                } else if phase % 2 == 0 {
                    "SM_TRIPLE1"
                } else {
                    "SM_TRIPLE2"
                });
                sounds.push("R_TSLASH");
            }
            State::MomentarySlash => {
                speed = 0;
                sounds.push("SM_BAL_READY");
                SetCurrentAttackBonusRate(info, v.percent(9, 0) - 100);
                if phase == 1 {
                    let (skill, first, status) = if kind == Katana { (13, 4, 11) } else { (4, 8, 6) };
                    SetCurrentAttackBonusRate(info, v.percent(skill, first) - 100);
                    SetCurrentAttackeDamageAct(info, 2);
                    info.active_status[0] = crate::attack::AttackActiveStatus {
                        status,
                        probability: v.level(skill, first + 1) as f32 * 0.1,
                        level: v.level(skill, first + 2),
                        duration: v.level(skill, first + 3),
                        parameters: vec![v.level(skill, first + 4)],
                    };
                }
            }
            State::DashAttackMultiHit => {
                basic::set_skill_damage(info, v.percent(11, 0), v.damage(11, 2))?;
                info.stuck -= v.level(11, 1) as f32 * 0.1;
                dash = match r.resources.input_directions[0] {
                    Direction::Stopped => Some([v.fixed(11, 0), v.fixed(11, 1)]),
                    d if d == GetDirection(&r.resources) => Some([v.fixed(11, 2), v.fixed(11, 3)]),
                    _ => None,
                };
                r.resources.weapon_attack(1, 3);
                self.pending = Some(20020);
            }
            State::UpperSlashAfter => {
                sounds.extend(["UPPER_SLASH_02", "SM_UPPERSLASH_ADD"]);
                SetCurrentAttackBonusRate(info, v.percent(12, 2) - 100);
                SetCurrentAttacknUpForce(info, v.level(12, 3));
                // 79AE28..79AF09 仅控制端读取横向输入，按上挑静态表决定前移和减速。
                dash = Some(if !IsMyControlObject(r) {
                    [0, 0]
                } else {
                    match r.resources.input_directions[0] {
                        Direction::Stopped => [v.fixed(UPPER_SLASH, 0), v.fixed(UPPER_SLASH, 1)],
                        dir if dir == GetDirection(&r.resources) => [
                            v.fixed(UPPER_SLASH, 0).wrapping_add(v.fixed(UPPER_SLASH, 2)),
                            v.fixed(UPPER_SLASH, 1).wrapping_add(v.fixed(UPPER_SLASH, 3)),
                        ],
                        _ => [0, 0],
                    }
                });
            }
            State::ChargeCrash => match phase {
                0 => {
                    sounds.extend(["SM_CHARGE_CRASH", "CCRASH_MOVING"]);
                    SetCurrentAttackBonusRate(info, v.percent(68, 0) - 100);
                    dash = Some([v.fixed(68, 0), v.fixed(68, 1)]);
                }
                1 => {
                    sounds.push("SM_CHARGE_CRASH_UP");
                    SetCurrentAttackBonusRate(info, v.percent(68, 1) - 100);
                }
                2 => {
                    sounds.push("CCRASH_GET");
                    let rate = r.resources.attributes.attack_speed;
                    self.charge_time = ChargeTime::by_attack_speed(v.fixed(68, 3), rate)?;
                    SetCurrentAttackInfo(&mut r.resources, None);
                }
                _ => {
                    sounds.extend(["SM_CHARGE_CRASH_DOWN", "JAKYEOL_SWING"]);
                    let (skill, col) = if kind == GreatSword { (14, 8) } else { (15, 5) };
                    let lo = v.percent(skill, col);
                    let hi = v.percent(skill, col + 1);
                    let (damage, full) = self.charge_time.resolve(args[1], lo, hi)?;
                    self.full_charge = full;
                    SetCurrentAttackBonusRate(info, damage - 100);
                }
            },
            _ => unreachable!(),
        }
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        if let Some([speed, acceleration]) = dash {
            basic::decelerate(r, 0, speed, acceleration)?;
        }
        r.movement.SetStaticSpeedInfo(
            [if speed == 0 || state == State::HitBack { 0 } else { 2 }, speed],
            [1000; 2],
            [1.; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        let facing = GetDirection(&r.resources);
        basic::directions(
            r,
            [
                if dash.is_some() {
                    facing
                } else {
                    Direction::Stopped
                },
                Direction::Stopped,
            ],
        )?;
        SetZVelocity(&mut r.physics, 0.)?;
        r.action.SetZAccel(
            GravityMode::WeightAdjusted,
            0,
            &mut r.physics,
            &mut r.resources,
        )?;
        for sound in sounds {
            r.resources.play(sound);
        }
        basic::finish_motion(
            r,
            ActionEntryRequest {
                state: request.state,
                arguments: args.to_vec(),
                reset_state_timer: true,
                reset_body_motion: true,
            },
        )?;
        let res = &mut r.resources;
        match state {
            State::TripleSlash => {
                self.attach(
                    res,
                    fx,
                    &format!("tripleslash/slash{}", phase + 1),
                    2,
                    [0; 2],
                )?;
                self.attach(
                    res,
                    fx,
                    &format!("tripleslash/move{}", phase % 2 + 1),
                    1,
                    [0; 2],
                )?;
            }
            State::MomentarySlash => {
                if phase == 1 {
                    res.motions.seek_frame(1, res.now_ms)?;
                }
                res.sound_at_frame(2, "SM_BAL_SHOT");
                res.sound_at_frame(2, res.weapon_sound(1));
            }
            State::ChargeCrash => match phase {
                0 => {
                    self.attach(res, fx, "chargecrash/dash", 1, [0; 2])?;
                    self.attach(res, fx, "chargecrash/dustdash", 2, [0; 2])?;
                }
                2 => {
                    res.motions.seek_frame(0, res.now_ms)?;
                    res.motions.set_paused(true, res.now_ms)?;
                    self.attach(res, fx, "chargecrash/charge", 1, [-55, -130])?;
                    let effect = &mut fx.animations[self.layers["chargecrash/charge"]];
                    self.charge_time.prepare_effect(&mut effect.animation, res.now_ms)?;
                }
                3 => {
                    // 79A491 先定位下劈帧，79A49E 再解除暂停。
                    res.motions.seek_frame(3, res.now_ms)?;
                    res.motions.set_paused(false, res.now_ms)?;
                }
                _ => {}
            },
            _ => {}
        }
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
        if IsMyControlObject(r) && self.techniques.loaded.contains(&34) {
            let available = matches!(GetState(&r.action), Action::Standing | Action::Running)
                && berserker::can_recover(r, modifier)?;
            if let Some(skill) = r.skills.skills.get_mut(&34) {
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
        if GetState(&r.action) == Action::DashAttack && self.techniques.loaded.contains(&11) {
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
        if let Some(dir) = input.match_skill(8)?
            && input.use_skill(8, SkillUseOptions::STANDARD)?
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
            Some(State::MoonlightSlash) if self.phase == 0 && frame >= 2 => {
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
                let color = if self.phase == 0 {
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
                0 if frame >= 3 => self.attach(res, fx, "chargecrash/dustdashlast", 3, [0; 2])?,
                1 if frame >= 1 => self.attach(res, fx, "chargecrash/up-slash", 1, [0; 2])?,
                3 if frame >= 3 => {
                    self.attach(res, fx, "chargecrash/down-slash", 1, [135, 10])?;
                    res.play("CCRASH_CRASH");
                    if self.full_charge {
                        self.pending = Some(20030);
                    }
                }
                _ => return Ok(()),
            },
            _ if c.state == Action::JumpAttack && frame >= 2 && self.loaded.contains(&17) => {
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
    /// 78C36E、78FB 的持续按键，查同一组设置中的两排快捷栏和指令终键。
    fn down(
        id: i32,
        input: &PlayerSkillControl<'_, PlayerSkillEnvironment>,
        held: &BTreeSet<i32>,
        res: &CharacterResources,
        key: LogicalKey,
    ) -> bool {
        res.shortcut_down.iter().enumerate().any(|(i, down)| {
            let slot = if i < 6 { i } else { 216 + i - 6 };
            *down && input.input.entries.get(slot) == Some(&Some(id))
        }) || held.contains(&(key as i32))
    }
    /// 78C5FE 至 7900EB 的控制端分派。追加拔刀和上挑只提交状态，不能再次扣 MP。
    pub(crate) fn process(
        &mut self,
        c: &CommonActionControl,
        attack: SwordmanAttackState,
        kind: SwordmanWeapon,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        held: &BTreeSet<i32>,
        res: &mut CharacterResources,
        fx: &mut PlayerEffects,
        attack_pressed: bool,
        hp:i32, hp_scale:f64, max_hp:i32, common:&crate::jobs::common::CommonSkills,
    ) -> Result<bool> {
        self.advance(c, kind, res, fx)?;
        if c.state.job::<State>() == Some(State::Wave) {
            return self.wave_step(c,res,fx,queue);
        }
        if c.state.job::<State>() == Some(State::IllusionSlash) {
            return self.illusion_step(c, kind, res, input, queue, fx, attack_pressed);
        }
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        let state = c.state;
        let finished = res.motions.motion_snapshot().is_some_and(|m| m.finished);
        if state.job::<State>() == Some(State::ShockWaveArea) {
            self.wave_area.shock_step(queue,res.now_ms,finished);
            return Ok(true);
        }
        if state == Action::Casting && self.wave_area.spinning() {
            self.wave_area.presses(input,res.now_ms,attack_pressed)?;
            return Ok(true);
        }
        if state.job::<State>().is_some_and(wave_eye::handles) {
            self.eye.step(state, finished, queue);
            return Ok(true);
        }
        if self.kalla_attack(c,queue,common,attack_pressed) {return Ok(true);}
        if self.ghost_step(c,input,queue,held,res,finished,common)? {return Ok(true);}
        if Self::handles(state) {
            match state.job::<State>().unwrap() {
                state if hundred::handles(state) => {
                    if finished {
                        let next = self.hundred.next(state);
                        AddSetStatePacketActiveObject(queue, next, vec![], 0, true);
                    }
                    return Ok(true);
                }
                State::StandAloneWave if self.phase == 0 => {
                    if finished || ((input.match_skill(62)?.is_some() || attack_pressed)
                        && ChargeTime::elapsed(res) >= self.stand_alone.minimum)
                    {
                        AddSetStatePacketActiveObject(
                            queue,
                            state,
                            vec![1, self.stand_alone.weight],
                            0,
                            true,
                        );
                    }
                    return Ok(true);
                }
                State::BloodyRave if self.phase == 0 => {
                    let down = self.charge_input.held(input, held, res);
                    let age = rave::inhale_time(res);
                    if hp <= 1 || age >= self.rave.maximum || (!down && age >= self.rave.minimum) {
                        AddSetStatePacketActiveObject(queue, state, vec![1], 0, true);
                    }
                    return Ok(true);
                }
                State::OutRageBreak if self.phase == 0 => {
                    if finished {
                        AddSetStatePacketActiveObject(queue, state, vec![1], 0, true);
                    }
                    return Ok(true);
                }
                State::GrandWave => {
                    let down = self.charge_input.held(input, held, res);
                    let learned = GetSkillLevel(input.skills, 51) > 0;
                    return self.grand_step(c, res, down, learned, queue);
                }
                State::BloodLust if self.grab.upper() => {
                    if self.grab.blood_done(res) {
                        AddSetStatePacketActiveObject(queue, Action::Standing, vec![], 0, true);
                    }
                    return Ok(true);
                }
                State::VaneSlash if self.grab.upper() => return Ok(true),
                State::MoonlightSlash => {
                    if self.can_continue_moonlight(input.skills)
                        && (input.match_skill(77)?.is_some() || attack_pressed)
                        && c.animation_frame >= 3
                    {
                        AddSetStatePacketActiveObject(queue, state, vec![self.phase + 1], 1, true);
                        return Ok(true);
                    }
                }
                State::HopSmash => return self.hop.step(c,res,Self::down(65,input,held,res,LogicalKey::Skill),queue),
                State::AshenFork => return Ok(true),
                State::RapidMoveSlash => {
                    self.rapid(c, finished, res, input, queue)?;
                    return Ok(true);
                }
                State::Guard => {
                    if self.phase == 0
                        && res.GetStateTimer() >= self.guard.duration
                        && !Self::down(1, input, held, res, LogicalKey::Attack)
                    {
                        AddSetStatePacketActiveObject(queue, Action::Standing, vec![], 0, true);
                    }
                    return Ok(true);
                }
                State::TripleSlash => {
                    if Self::triple(input, queue, self.phase + 1)? {
                        return Ok(true);
                    }
                }
                State::MomentarySlash if self.phase == 0 && c.animation_frame >= 8 => {
                    let mut v = Values {
                        skills: input.skills,
                        modifier: &mut input.environment.modifier,
                    };
                    if v.unlocked(kind, &[(Katana, 2), (LightSword, 3)])
                        && (input.match_skill(9)?.is_some() || attack_pressed)
                    {
                        AddSetStatePacketActiveObject(queue, state, vec![1], 1, true);
                        return Ok(true);
                    }
                }
                State::ChargeCrash => {
                    let down = self.charge_input.held(input, held, res);
                    match self.phase {
                        0 if finished => {
                            AddSetStatePacketActiveObject(queue, state, vec![1, 0], 0, true);
                            return Ok(true);
                        }
                        1 if finished && down => {
                            let mut v = Values {
                                skills: input.skills,
                                modifier: &mut input.environment.modifier,
                            };
                            if v.unlocked(kind, &[(GreatSword, 2), (Blunt, 1)]) {
                                AddSetStatePacketActiveObject(queue, state, vec![2], 1, true);
                                return Ok(true);
                            }
                        }
                        2 => {
                            if let Some(elapsed) = self.charge_time.release_at_limit(res, down) {
                                AddSetStatePacketActiveObject(
                                    queue,
                                    state,
                                    vec![3, elapsed],
                                    1,
                                    true,
                                );
                            }
                            return Ok(true);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            if finished {
                AddSetStatePacketActiveObject(queue, Action::Standing, vec![], 0, true);
            }
            return Ok(true);
        }
        if state == Action::Jump
            && c.jump_phase == crate::character::state::JumpPhase::Airborne
            && self.loaded.contains(&16)
            && basic::request_skill(input, queue, 16, Action::for_job(State::AshenFork), &[])?
        {
            return Ok(true);
        }
        if state == Action::Jump
            && c.jump_phase == crate::character::state::JumpPhase::Airborne
            && self.loaded.contains(&17)
        {
            let next = i32::from(self.airborne == Some(0));
            if basic::request_skill(input, queue, 17, Action::JumpAttack, &[17, next])? {
                return Ok(true);
            }
        }
        // 79022C 在后跳未用尽空中攻击次数时匹配 49，启用位由 782170 的职业入口设置。
        if state == Action::Jump
            && c.jump_attack_count < c.jump_attack_limit
            && GetSkill(input.skills, 49).is_some_and(|s| s.level > 0 && s.IsCommandEnable())
            && basic::request_skill(input, queue, 49, Action::JumpAttack, &[49])?
        {
            return Ok(true);
        }
        // 78E1E6..78E21F 指令和快捷键共用 56B360、消耗和状态 29 的提交。
        if state == Action::DashAttack {
            return basic::request_skill(
                input, queue, 11, Action::for_job(State::DashAttackMultiHit), &[],
            );
        }
        if matches!(state, Action::Standing | Action::Running | Action::Knockback)
            && self.loaded.contains(&62)
            && stand_alone_wave::ready(common, input.skills, &mut input.environment.modifier)
            && basic::request_skill(input, queue, 62, Action::for_job(State::StandAloneWave), &[0])?
        {
            return Ok(true);
        }
        if !basic::ground_skill_allowed(c) {
            return Ok(false);
        }
        if self.loaded.contains(&2) && common.wave_mark_count()>0
            && basic::request_skill(input,queue,2,Action::for_job(State::ReflectGuard),&[])? {
            return Ok(true);
        }
        if self.loaded.contains(&1)
            && basic::request_skill(
                input,
                queue,
                1,
                Action::for_job(State::Guard),
                &[0, 0, 0, GetDirection(res) as i32],
            )?
        {
            return Ok(true);
        }
        // 78C554 仅站立和跑动查询自动格挡，早于三段斩。
        let can_buff = matches!(state, Action::Standing | Action::Running);
        if can_buff && self.request_wave_area(input,queue,common,res)? {return Ok(true);}
        if self.request_ghost(can_buff,input,queue,common)? {return Ok(true);}
        if can_buff && self.request_wave_toggle(input, queue, common, res.now_ms)? {
            return Ok(true);
        }
        let auto = super::buff::AUTO_GUARD;
        if can_buff && basic::request_skill(input, queue, auto, Action::Buff, &[auto])? {
            return Ok(true);
        }
        if self.loaded.contains(&8) && Self::triple(input, queue, 0)? {
            return Ok(true);
        }
        if self.loaded.contains(&9)
            && state != Action::NormalAttack
            && basic::request_skill(input, queue, 9, Action::for_job(State::MomentarySlash), &[])?
        {
            return Ok(true);
        }
        if self.loaded.contains(&24) && self.request_blood_cast(24,input,queue,common,res.now_ms,hp)? {
            return Ok(true);
        }
        if can_buff && self.loaded.contains(&88) && self.eye.request(input, queue, common)? {
            return Ok(true);
        }
        for skill in 20..=22 {
            if common.active(88) {
                if self.loaded.contains(&skill) && self.eye.request_wave(skill,input,queue)? {
                    return Ok(true);
                }
                continue;
            }
            if self.loaded.contains(&skill)
                && basic::request_skill(
                    input,
                    queue,
                    skill,
                    Action::for_job(State::Wave),
                    &[skill],
                )?
            {
                return Ok(true);
            }
        }
        // 7900EB 还允许普通攻击取消，77D0D0 由被动 54 控制开放窗口。
        if self.loaded.contains(&31)
            && basic::request_skill(input, queue, 31, Action::for_job(State::BloodLust), &[0, 31])? {
            return Ok(true);
        }
        if can_buff && self.loaded.contains(&50)
            && self.charge_input.matched(input, 50)?
            && basic::request_matched_skill(input, queue, 50, Action::for_job(State::GrandWave), &[0, 0])? {
            return Ok(true);
        }
        if can_buff {
            if self.loaded.contains(&23) && input.match_skill(23)?.is_some(){
                let mut v=Values{skills:input.skills,modifier:&mut input.environment.modifier};
                let args=sacrifice::args(&mut v);
                if hp > sacrifice::cost(&mut v, max_hp) && basic::request_matched_skill(input,queue,23,Action::Casting,&args)? {return Ok(true);}
            }
            for id in [34,76] {
                if self.loaded.contains(&id) && self.request_blood_cast(id,input,queue,common,res.now_ms,hp)? {
                    return Ok(true);
                }
            }
            for id in [32, 25, 36, 41] {
                if self.loaded.contains(&id) && input.match_skill(id)?.is_some() {
                    let skill = &input.skills.skills[&id];
                    let (motion, rate, ms) = if id == 32 {
                        (1, 4, 0)
                    } else {
                        (0, 0, GetCastTime(skill, input.environment))
                    };
                    let release = GetIntData(skill, 0, Some(&mut input.environment.modifier));
                    if basic::request_matched_skill(input, queue, id, Action::Casting,
                        &[0, 0, id, ms, release, motion, 4, rate])? {
                        return Ok(true);
                    }
                }
            }
        }
        // 78DE5E 的 FE8958 表首项为破极兵刃。
        for id in [super::buff::OVERDRIVE, super::buff::RECKLESS] {
            if can_buff && basic::request_skill(input, queue, id, Action::Buff, &[id])? {
                return Ok(true);
            }
        }
        if self.loaded.contains(&58) && basic::request_skill(input,queue,58,Action::for_job(State::VaneSlash),&[0])?{
            return Ok(true);
        }
        if self.loaded.contains(&64) && self.gore.request(input,queue,hp,hp_scale)? {
            return Ok(true);
        }
        if self.loaded.contains(&65) && basic::request_skill(input,queue,65,Action::for_job(State::HopSmash),&[0])?{
            return Ok(true);
        }
        if state != Action::NormalAttack
            && self.loaded.contains(&72)
            && basic::request_skill(
                input,
                queue,
                72,
                Action::for_job(State::RapidMoveSlash),
                &[0, GetDirection(res) as i32],
            )?
        {
            return Ok(true);
        }
        if can_buff && self.loaded.contains(&73)
            && basic::request_skill(input, queue, 73, Action::for_job(State::IllusionSlash), &[0])?
        {
            return Ok(true);
        }
        if self.loaded.contains(&68)
            && self.charge_input.matched(input, 68)?
            && basic::request_matched_skill(
                input,
                queue,
                68,
                Action::for_job(State::ChargeCrash),
                &[0, 0],
            )?
        {
            return Ok(true);
        }
        // 78FF1C..78FF5D 两个入口共用同一帧和精通门槛，追加攻击不再次使用技能。
        if state == Action::NormalAttack
            && attack == SwordmanAttackState::UpperSlash
            && GetSkill(input.skills, UPPER_SLASH).is_some_and(|skill| skill.IsCommandEnable())
            && (input.match_skill(UPPER_SLASH)?.is_some() || attack_pressed)
        {
            AddSetStatePacketActiveObject(
                queue,
                Action::for_job(State::UpperSlashAfter),
                vec![],
                0,
                true,
            );
            return Ok(true);
        }
        // 78FDBF..78FE06 始终从 +3358 取里鬼段号。当前动作只决定接续窗口。
        let skill = SwordmanAttackState::WeaponCombo.native_code();
        if self.loaded.contains(&skill) {
            let next = self.combo.weapon.map_or(0, |n| n.wrapping_add(1));
            if COMBO[kind.index()].get(next as usize).is_some()
                && input.match_skill(skill)?.is_some()
                && basic::request_matched_skill(
                    input, queue, skill, Action::NormalAttack,
                    &SwordmanAttackState::WeaponCombo.arguments(next),
                )?
            {
                return Ok(true);
            }
        }
        if can_buff && berserker::rave_allowed(common, hp) && self.loaded.contains(&79)
            && self.charge_input.matched(input,79)?
            && basic::request_matched_skill(input,queue,79,Action::for_job(State::BloodyRave),&[0])? {return Ok(true);}
        if can_buff && common.active(76) && self.loaded.contains(&81) && input.match_skill(81)?.is_some() {
            let mut v=Values{skills:input.skills,modifier:&mut input.environment.modifier};
            if hp > outrage::cost(&mut v) && basic::request_matched_skill(input,queue,81,Action::for_job(State::OutRageBreak),&[0])? {return Ok(true);}
        }
        if can_buff && self.loaded.contains(&85) {
            if let Some(m) = common.meter.as_ref().filter(|m| m.skill == 85) {
                if res.now_ms.wrapping_sub(m.start) >= m.duration
                    || input.match_skill(85)?.is_some()
                {
                    AddSetStatePacketActiveObject(
                        queue,
                        Action::for_job(State::HellbenterFinish),
                        vec![],
                        0,
                        true,
                    );
                    return Ok(true);
                }
            } else if self.request_blood_cast(85,input,queue,common,res.now_ms,hp)? {return Ok(true);}
        }
        if can_buff
            && self.loaded.contains(&86)
            && basic::request_skill(
                input,
                queue,
                86,
                Action::for_job(State::HundredSwordReady),
                &[GetDirection(res) as i32],
            )?
        {
            return Ok(true);
        }
        if self.loaded.contains(&77)
            && basic::request_skill(input, queue, 77, Action::for_job(State::MoonlightSlash), &[0])?
        {
            return Ok(true);
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests;
