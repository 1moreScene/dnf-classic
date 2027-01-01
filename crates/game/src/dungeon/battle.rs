//! 通知 29 建立的普通怪物实例。动画、受击框、攻击框和投掷帧共用同一个动作时钟。
use dnf_pvf::equipment::change_status as stat;
use crate::combat::target_kind::ObjectFlags;
use crate::global::animation::{
    CreateAnimation, GetAniFrameNumber, GetAnifRotateAngle, GetAnimationFrameIndex, IsEnd,
    ProcAnimation, SetAnimationCurrentTimeByFrame,
};
use crate::global::attack::{AddHitObject, GetAttackType};
use crate::global::motion::{GetOppositeDirection, IsMovablePosCollisionObject};
use crate::global::object::{
    GetDirection, GetMapIndex, GetState, GetXPos, GetYPos, GetZPos, IsBoss,
    IsMyControlObject,
};
use crate::global::status::IsValidActiveStatus;
mod ai;
mod creature;
mod creature_aura;
mod creature_counter;
pub use creature_aura::CreatureAura;
mod events;
mod act;
mod act_effects;
mod act_target;
mod thrown;
mod body_hit;
pub use body_hit::THROWN_BODY;
mod act_summon;
mod seal_stone;
mod speech;
mod ai_sound;
mod dispatch;
pub use dispatch::{SubmittedContact,SubmittedCreation};
mod szak;
mod script_armor;
mod hold_warp;
mod hakudo;
mod circle_summon;
mod counter;
mod thief;
mod reflection;
mod chandelier;
mod night_vision;
use crate::passive_object::breakable::ChandelierSwitches;
pub use act_summon::MonsterCircle;
mod wind;
use crate::passive_object::native_rtti;
mod attack_motion;
mod starfish;
mod lugaru;
mod zealot;
mod zepplin;
mod twilight;
mod cold_boy;
pub use cold_boy::{cold_heart, nonblocking_monster};
mod rebirth_zealot;
mod rebirth_leader;
mod stationary_throw;
mod drake;
mod city_hall;
mod last_action;
mod proc_action;
mod destroy;
pub use destroy::{declared_destruction, declared_removal_destruction};
mod revival_actors;
mod vehicle;
mod salvo;
mod burrow;
mod nugol;
mod huntress;
mod fallen_guardian;
mod lotus;
pub use zealot::Ritual;
mod apc;
mod path;
mod walking;
use walking::Walk;
pub use apc::Apc;
mod commands;
mod come_in;
mod control;
mod condition;
pub mod death;
mod dendroid;
/// 05h 怪物自定义动作的起始状态，独立于职业状态和 OBJ 的自定义动作表。
const FIRST_CUSTOM_STATE: u8 = 17;
mod equipment;
mod monster_equipment;
mod motion_scale;
#[cfg(test)]
mod monster_equipment_test;
mod field;
mod brawler_venom;
mod health;
mod champion;
mod training;
pub use training::{TrainingReaction, TrainingTarget};
mod champion_status;
mod void_status;
mod height;
mod knights;
mod vilmark;
mod rx78;
mod mechanic_air;
mod mechanic_awakening;
pub use mechanic_awakening::FightingSpiritAudio;
mod mechanic;
mod lantern_runner;
mod fighter_illusion;
mod nen_flower;
mod hodor;
mod summoner;
mod summoner_support;
mod magma;
mod doll_master;
mod evil_eye;
mod sorceress;
mod ridge;
mod amazones;
use crate::character::equipment_attack::CNEnchantWeapon;
mod golem;
mod sius;
mod sky_dragon;
mod lord_of_light;
mod character_statue;
mod underfoot;
mod native_appendages;
mod contract_support;
mod fire_aura;
mod get_up;
mod hunter;
mod zombie;
mod cosmofiend;
mod ador;
mod naias;
mod skull_kane;
mod rune;
mod piper;
mod higher_spirit;
mod lower_spirit;
mod wisp;
mod braze;
mod provocation_doll;
mod ghoul_goliath;
mod monster_flower;
mod darksteel;
mod succubus;
mod instance_motion;
mod grab;
mod ranger_awakening;
mod at_mechanic;
mod hit;
mod object_hit;
mod native_scene;
mod ador_decoy;
mod native_contact;
mod apc_native_contact;
mod vapor;
mod overgrowth;
mod mistylime;
mod ai_mode;
mod island_goblin;
mod targeting;
mod trace;
mod immediate;
mod mp;
use dnf_pvf::monster::MonsterTables;
pub use health::MonsterDifficulty;
mod peer;
mod reaction;
mod resurrection;
mod crime_buffalo;
pub use crime_buffalo::captain_defeated;
mod summon;
mod hellparty;
pub use hellparty::HellWaves;
use super::{MapCatalog, Room};
use crate::character::equipment_effects::{EquipmentEvent, EventContext};
use crate::combat::hit_dispatch::{StuckAttackValues, quantize_hit_contact};
#[cfg(test)]
use crate::combat::character_hit::InitialEnvironment;
use crate::{
    animation::{AnimationClip, CNRDAnimation},
    attack::AttackInfo,
    character::movement::MovementDirection,
    collision::{CollisionBox, intersect_animation_boxes},
    combat::{
        character_damage::character_counter_attack,
        damage::{
            AttackerDamageProperties, DamageCalculationInput, DamageEvent, DamageRules,
            DefenderDamageProperties,
        },
        hit_direction::HitDirectionContext,
        hit_effect::HitEffect,
    },
    jobs::player::PlayerCharacter,
    passive_object::{ObjectWorld, Projectile},
    random::next_time_random,
    world::{CNRDMap, CollisionFootprint},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::dungeon::{MapInfo, MapMonster};
use dnf_protocol::peer::HitPacket;
use dnf_pvf::{
    Archive, ani::Animation, monster::MonsterDocument as Doc, passive_object::relative,
};
use std::{collections::BTreeMap, sync::Arc};

// 4FEC00 的怪物类别。
const MONSTER: u32 = 0x211;
/// 地图与召唤物共用同一份 ETC 和待机主体测量缓存。
pub(super) struct MonsterResources {
    /// 同一份 PVF 的地图布怪、箱子和后生怪物共用 Monster.lst。
    paths: BTreeMap<u32, String>,
    /// 610710 的登记域按归档共用，怪物各 ACT 创建指令不重复解包 LST。
    object_paths: BTreeMap<u32, String>,
    reaction: reaction::Rules,
    frames: crate::animation::bounds::BodyFrames,
    feedback: crate::object_feedback::CommandFeedback,
}

impl MonsterResources {
    /// 服务端读取地图目录时不加载 NPK，实际战斗创建模板时才解析首帧。
    pub(super) fn load(pvf: &Archive) -> Result<Self> {
        Ok(Self { paths: Doc::paths(pvf)?, reaction: reaction::Rules::load(pvf)?, frames: Default::default(),
            object_paths: dnf_pvf::appearance::numbered_paths(&pvf.read("passiveobject/passiveobject.lst")?)?,
            feedback: crate::object_feedback::CommandFeedback::load(pvf)? })
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Spirit(u8),
    ComeIn,
    Waiting,
    Moving,
    Attack(usize),
    Custom(usize),
    Ritual(Ritual),
    Knockback(usize),
    Damage,
    Sitting,
    Jump(crate::character::state::JumpPhase),
    Held,
    Down,
}

impl State {
    /// 4CC243…4CC256 只在两轴都停止时使用等待主体，状态包仍为站立。
    fn ground(velocity: [f32; 2]) -> Self {
        let directions = crate::character::ground_motion::ground_velocity_directions(velocity);
        if directions == [MovementDirection::Stopped; 2] {
            Self::Waiting
        } else {
            Self::Moving
        }
    }
}

struct Motion {
    declaration: (String, usize),
    layer_priorities: Vec<i32>,
    equipment_slots: Vec<Option<usize>>,
    body_clip: Arc<AnimationClip>,
    body_images: crate::animation::bounds::BodyMotion,
    independent_layers: Vec<(usize, Arc<AnimationClip>)>,
    equipment_boxes: Vec<(usize, Vec<Vec<[i32;6]>>)>,
    command_only:bool,
    queries_passive: bool,
    creations: Vec<act::Creation>,
    movement: Option<Box<crate::action::Program>>,
    colors: BTreeMap<usize, crate::action::ColorChange>,
    destroy: Option<usize>,
    /// +388 动作表中这份动画已经得到的倍率，换挂点时随动画传递。
    motion_scale: f32,
    attached: Vec<motion_scale::Layer>,
    sounds: Option<Arc<crate::action::FrameWeights>>,
    speech: Option<Arc<crate::action::FrameWeights>>,
    messages: Option<Box<crate::action::Program>>,
    triggers: crate::action::FrameTriggers,
    body: String,
    layers: Vec<String>,
    variations: Vec<Option<[u32; 2]>>,
    clip: Arc<AnimationClip>,
    attack_files: BTreeMap<String, Arc<AttackInfo>>,
    frame_attacks: BTreeMap<usize, Arc<AttackInfo>>,
    attack_enabled: BTreeMap<usize, bool>,
    resets: std::collections::BTreeSet<usize>,
}
type AttachedLayers = Vec<(crate::passive_object::AttachedAnimation, [i32; 2])>;

impl Motion {
    /// AE4932…AE497B 到达或跨过指定帧只安装一次，主体循环不重复创建。
    fn attach_frames(&self, layers: &mut AttachedLayers, next: &mut usize, frames: &[usize], now: i32, rotation: f32) -> Result<()> {
        let before = layers.len();
        for &frame in frames {
            while let Some(layer) = self.attached.get(*next)
                && layer.clip.frame <= frame as i32
            {
                let mut sub = layer.start(now, rotation)?;
                // 首帧挂入、覆盖完整循环的静态层保持姿态，随 ACT 一起撤下。
                // 只锁定本实例，避免改写共享 ANI 或重复首帧音效。
                if self.clip.looping
                    && layer.clip.frame == 0
                    && GetAniFrameNumber(&sub.clock) == 1
                    && sub.clock.clip.duration_ms() >= self.clip.duration_ms()
                {
                    sub.clock.phase_end = Some(0);
                }
                layers.push((sub, layer.offset));
                *next += 1;
            }
        }
        if layers.len() != before {
            layers.sort_by_key(|(sub, _)| sub.layer);
        }
        Ok(())
    }

    /// 怪物和独立入场 ACT 都按各自的动画结束标记回收附层。
    fn advance_layers(layers: &mut AttachedLayers, now: i32) -> Result<()> {
        for (sub, _) in layers.iter_mut() {
            ProcAnimation(&mut sub.clock, now)?;
        }
        layers.retain(|(sub, _)| !IsEnd(&sub.clock) || !sub.clock.detach_on_finish);
        Ok(())
    }
}

struct Throw {
    object: Projectile,
    /// 原生发射函数显式指定本向或反向时，接收端也按声明核对方向。
    reverse: Option<bool>,
    /// 509BC0…509BC4 只在当前主体帧号严格超过脚本值后允许发射。
    after_frame: usize,
    yaw:i16,
    offset: [i32; 3],
    life: i32,
}
struct Skill {
    /// 原 MOB 下标。没有主体的空槽不能改变后续状态包的编号。
    index: usize,
    enabled: bool,
    cooltime: i32,
    motion: Motion,
    attack: Option<AttackInfo>,
    throws: Vec<Throw>,
    stationary: Vec<stationary_throw::Entry>,
    /// 509F26 每条投掷声明各有一份音效，不能按对象个数重复播放。
    throw_sounds: Vec<(usize, String)>,
    particle_packet: bool,
}
impl Skill {
    /// 运行时取实际执行的命令。未开始推进的槽位只供预览和静态检查。
    fn active_attack<'a>(
        &'a self,
        motion: &'a Motion,
        exec: Option<&act::Movement>,
        frame: usize,
    ) -> Option<&'a AttackInfo> {
        let Some(exec) = exec.filter(|e| e.evaluated) else {
            return self.attack_at(motion, frame);
        };
        let state = exec.frames.iter().rev().find(|(f, _)| *f == frame)
            .map_or(&exec.attack, |(_, state)| state);
        if state.disabled {
            return None;
        }
        state.file.as_ref().and_then(|name| motion.attack_files.get(name))
            .map(AsRef::as_ref).or(self.attack.as_ref())
    }
    /// AEC562 更新当前攻击资料，下一次动作从 MOB 的原槽位重新开始。
    fn attack_at<'a>(&'a self, motion: &'a Motion, frame: usize) -> Option<&'a AttackInfo> {
        if motion
            .attack_enabled
            .range(..=frame)
            .next_back()
            .is_some_and(|(_, enabled)| !enabled)
        {
            return None;
        }
        motion
            .frame_attacks
            .range(..=frame)
            .next_back()
            .map(|(_, a)| a.as_ref())
            .or(self.attack.as_ref())
    }
}

/// 5144C0 的冷却值属于模板，50E5BF…50E685 的计时器和开始标记属于每个实例。
#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Debug))]
enum AttackTimer {
    Disabled,
    DisabledRunning(i32),
    Ready,
    Running(i32),
}
impl AttackTimer {
    /// 511947 复制显式的初始开关，5119D5 为未声明攻击种类的动作开启。
    fn new(skill: &Skill) -> Self {
        if skill.enabled {
            Self::Ready
        } else {
            Self::Disabled
        }
    }
    /// 50D86B 是有符号严格大于。未启动时 BC3BE7 返回零，负冷却保留原值。
    fn ready(&mut self, cooltime: i32, now: i32) -> bool {
        let elapsed = match *self {
            Self::Running(t)|Self::DisabledRunning(t) => now.wrapping_sub(t),
            _ => 0,
        };
        if elapsed > cooltime {
            // 50D880…50D8FD 无条件把 +2610 的同一槽重新写为一，再清除计时标记。
            // 派生类先前关掉的槽也会重开；未启动的负冷却同样走此分支。
            *self = Self::Ready;
        }
        matches!(self, Self::Ready)
    }
    /// 50E5CD 跳过零值，正在计时的同一槽位不重复启动。
    fn start(&mut self, cooltime: i32, now: i32) {
        if cooltime != 0 && !matches!(self, Self::Running(_)|Self::DisabledRunning(_)) {
            *self = if matches!(self,Self::Disabled) {Self::DisabledRunning(now)} else {Self::Running(now)};
        }
    }
    /// +2610 每项的启用位与冷却计时器分开；826E 系派生回调只写前者，不能清掉已运行的冷却。
    fn set_enabled(&mut self,enabled:bool) {
        *self=match (*self,enabled) {
            (Self::Running(time)|Self::DisabledRunning(time),true)=>Self::Running(time),
            (Self::Running(time)|Self::DisabledRunning(time),false)=>Self::DisabledRunning(time),
            (_,true)=>Self::Ready,
            (_,false)=>Self::Disabled,
        };
    }
}
/// 怪物表和通知 29 共同决定头像、分类、名称及精英前缀。
#[derive(Clone)]
pub struct MonsterDisplay {
    pub name: dnf_pvf::character::TextValue,
    pub face: Option<(String, i32)>,
    pub categories: Vec<usize>,
    pub element: Option<usize>,
    /// 510526 写入 +26F0 的完整属性编号，顺序决定头顶逐行位置。
    pub properties: Vec<u32>,
}

impl MonsterDisplay {
    /// 7A6A00、7A6A30 的类别表属于对象实例。ACT 与原生起身都用同一份类别和固定坐标。
    fn change_category(
        &self,
        instance: &mut Option<Box<Self>>,
        fixed_origin: &mut Option<[i32; 2]>,
        position: [i32; 3],
        id: usize,
        add: bool,
    ) {
        let categories = &mut instance.get_or_insert_with(|| Box::new(self.clone())).categories;
        if add {
            if !categories.contains(&id) {
                categories.push(id);
            }
        } else {
            categories.retain(|&i| i != id);
        }
        if id == 24 {
            *fixed_origin = add.then_some([position[0], position[1]]);
        }
    }
}

struct Template {
    nen_flower: Option<Box<nen_flower::Parameters>>,
    illusion: Option<Box<fighter_illusion::Parameters>>,
    /// 84A4D0 从 900 的 MOB 读取移速、攻速和持续时间。
    hodor_boost: Option<[i32;3]>,
    /// 召唤师在法阵交付时提交的攻击参数，与同一来源的其他召唤物分别缓存。
    summon_skill: Option<Box<summoner::SkillData>>,
    casillas: Option<Box<summoner::Casillas>>,
    cold: Option<Arc<cold_boy::Parameters>>,
    thief_chase: Option<[i32;4]>,
    hakudo: Option<Arc<hakudo::Parameters>>,
    rebirth: Option<Arc<rebirth_zealot::Parameters>>,
    leader: Option<Box<rebirth_leader::Parameters>>,
    attack_armor: Option<i32>,
    counters: Vec<counter::Parameters>,
    reflection: Vec<[i32;2]>,
    script_armor: Option<Box<script_armor::Parameters>>,
    targeting: targeting::Parameters,
    resurrection_blast: Option<Arc<crate::passive_object::ObjectDefinition>>,
    get_up: Option<get_up::Definition>,
    jump_motion: Option<Box<Motion>>,
    native_appendages: Option<Box<native_appendages::Parameters>>,
    avalanche: Option<Box<ridge::Avalanche>>,
    looger: Option<Box<ridge::Looger>>,
    amazones_voice: Option<i32>,
    downed_attack: Option<amazones::DownedAttack>,
    sorceress: Option<sorceress::Parameters>,
    vilmark: Option<Arc<vilmark::Parameters>>,
    knight: Option<Box<knights::Parameters>>,
    magma: Option<Arc<magma::Parameters>>,
    statue: Option<Box<character_statue::Parameters>>,
    lord: Option<Arc<lord_of_light::Parameters>>,
    dragon: Option<Arc<sky_dragon::Parameters>>,
    zepplin: Option<Box<zepplin::Template>>,
    golem: Option<Arc<golem::Parameters>>,
    doll_master: Option<Arc<doll_master::Parameters>>,
    horse: Option<Arc<underfoot::Horse>>,
    hunter: Option<Arc<hunter::Definition>>,
    heal: Option<Box<underfoot::Heal>>,
    dendroid: Option<Box<dendroid::Parameters>>,
    white_levels: Option<[i32; 2]>,
    entrance_pair: Option<Vec<i32>>,
    flower: Option<Arc<monster_flower::Parameters>>,
    azuriness: Option<Arc<succubus::Parameters>>,
    vapor: Option<Arc<vapor::Parameters>>,
    overgrowth: Option<Arc<overgrowth::Parameters>>,
    darksteel: Option<Arc<darksteel::Parameters>>,
    succubus: Option<mistylime::Class>,
    braze: Option<Arc<braze::Parameters>>,
    ador: Option<Arc<ador::Parameters>>,
    naias: Option<Box<naias::Parameters>>,
    rune: Option<Box<rune::Parameters>>,
    piper: Option<Box<piper::Parameters>>,
    higher_spirit: Option<Box<higher_spirit::Parameters>>,
    lower_spirit: Option<Arc<lower_spirit::Parameters>>,
    spirit_death: Option<Box<lower_spirit::Death>>,
    minimum_image_rate: Option<f32>,
    doll: Option<Arc<provocation_doll::Parameters>>,
    motion_scale: f32,
    seal: Option<seal_stone::Parameters>,
    /// 5125B0、503E52 在末动作 ANI 尚未加载前也按原文件名长度判断。
    has_last_action: bool,
    last_action: Option<Arc<crate::passive_object::ObjectDefinition>>,
    act_resources: act_effects::Resources,
    proc_action: Option<Arc<proc_action::Definition>>,
    come_in: Option<Box<come_in::Entry>>,
    nugol: Option<Box<nugol::Parameters>>,
    huntress: Option<Box<huntress::Parameters>>,
    custom:BTreeMap<usize, Motion>,
    speech: speech::Lines,
    ai_sound: Option<Box<ai_sound::Sounds>>,
    szak_guard: Option<[i32; 2]>,
    escape_time: Option<i32>,
    /// +1B2C 的附层槽与当前 ACT 的 SUB ANI 生命周期分开。
    layer_motions: BTreeMap<i32, Motion>,
    action_files: BTreeMap<(crate::action::TriggerAction, String), Arc<Motion>>,
    floating_height: i32,
    drop_offset: i32,
    durability: dnf_pvf::monster::additional::Durability,
    facing: dnf_pvf::monster::additional::Facing,
    action: Option<ai::Action>,
    /// 原 4FD290 的 C3/C4/C5，按不可变的 MOB 类别只计算一次。
    armor_rates: [bool; 3],
    physical_stuck_bonus: [i32; 2],
    hell_monster: bool,
    display: MonsterDisplay,
    idle: Motion,
    body: height::Body,
    walk: Option<Motion>,
    damage: [Option<Motion>; 2],
    sitting: Option<Motion>,
    reaction: reaction::Parameters,
    down: Option<Motion>,
    skills: Vec<Skill>,
    attack_motion: attack_motion::Parameters,
    native: Option<Box<zealot::Native>>,
    // 5E5CC0 同时由信徒和哥布林调用，冰盾资料不改变职业的 AI 决策路径。
    native_aura: Option<Box<zealot::aura::Definition>>,
    width: [i32; 2],
    movement_rate: i32,
    attack_speed: i32,
    sight: Option<i32>,
    keep_distance: Option<i32>,
    overhead_gauge: bool,
    flying_mark: Option<bool>,
    grabable: bool,
    chandelier_hits: Option<i32>,
    damage_window: i32,
    attack_kinds: Vec<dnf_pvf::monster::behavior::AttackKind>,
    out_of_targetting: bool,
    delay: Option<i32>,
    attacker: AttackerDamageProperties,
    defender: DefenderDamageProperties,
    resistances: [i32; dnf_pvf::active_status::COUNT],
    stuck_resistance: i32,
    piercing_resistance: i32,
    hp: i32,
    /// 保留 +157C 基值和独立倍率，APC 召唤物在装备增量后、最终读取前改写基值。
    hp_attribute: crate::character::attributes::AttributeValue,
    apc_hp_rate: Option<f32>,
    registered_hp: Option<health::RegisteredHealth>,
    hp_regeneration: i32,
    hp_regen_rate: [f32; 2],
    mp: mp::Parameters,
    weight: i32,
    die_effect: Option<[i32; 3]>,
}
pub struct Monster {
    training: Option<TrainingTarget>,
    casillas: Option<Box<summoner::Slash>>,
    summoner_support: Option<Box<summoner_support::Orders>>,
    cold: Option<Box<cold_boy::Instance>>,
    palm_flight: Option<Box<body_hit::PalmFlight>>,
    throw_rebound:Option<(i32,[i32;2])>,
    throw_wall:bool,
    hakudo: Option<Box<hakudo::Instance>>,
    rebirth: Option<Box<rebirth_zealot::Instance>>,
    leader: Option<Box<rebirth_leader::Instance>>,
    nen_guard: bool,
    ice_wall: bool,
    nugol: Option<Box<nugol::Instance>>,
    /// 7F56EA 初始化 +304C，仅约束 7F7650 对盗技幽魂原槽 3 的枚举。
    huntress_scream: bool,
    huntress: Option<Box<huntress::Instance>>,
    starfish: starfish::Instance,
    white: Option<Box<lugaru::White>>,
    healing_particle: Option<Arc<crate::particle_scene::GraphicSource>>,
    hold_warp: Option<Box<hold_warp::Instance>>,
    counter_enabled: Vec<bool>,
    thief_chase: Option<Box<thief::Chase>>,
    thief: Option<thief::Instance>,
    script_armor: Option<Box<script_armor::Instance>>,
    target_order: Arc<std::collections::HashMap<crate::action::Key, usize>>,
    targeting: crate::combat::targeting::Targeting,
    champion_contacts: std::collections::BTreeSet<[u16;2]>,
    resurrection_protected: bool,
    victim_protected: bool,
    buffalo: Option<Box<crime_buffalo::Instance>>,
    resurrected: bool,
    pending_blast: Option<([i32;3],bool,i32)>,
    pending_get_up: Option<get_up::Pending>,
    native_appendages: Option<Box<native_appendages::Instance>>,
    contract_support:Option<Box<contract_support::Instance>>,
    fighting_spirit:Option<Box<mechanic_awakening::Instance>>,
    pending_body_frames: Vec<usize>,
    native_multipliers: BTreeMap<i32,f32>,
    notification_events: crate::object_events::TimedEvents<i32>,
    removed_equipment: std::collections::BTreeSet<usize>,
    temporary_equipment: crate::character::temporary_equipment::TemporaryEquipment,
    equipment_motion: Option<instance_motion::EquipmentMotion>,
    enchantments: Vec<CNEnchantWeapon>,
    avalanche: Option<Box<ridge::Cast>>,
    warrior: Option<Box<ridge::Warrior>>,
    shavante: Option<Box<attack_motion::ice_tiger::Shavante>>,
    bones: Option<Box<ridge::Bones>>,
    sorceress: Option<Box<sorceress::Instance>>,
    vilmark: Option<Box<vilmark::Instance>>,
    rx78: Option<Box<rx78::Instance>>,
    air_machine: Option<Box<mechanic_air::Machine>>,
    lantern_runner: Option<Box<lantern_runner::Instance>>,
    illusion_duration: Option<i32>,
    nen_flower: Option<Box<nen_flower::Instance>>,
    illusion_rank: i32,
    knight: Option<Box<knights::Knight>>,
    magma: magma::Instance,
    installed_attack: Option<usize>,
    wake:Option<knights::Wake>,
    statue_repeat: Option<Box<crate::interval_timer::IntervalTimer>>,
    lord: Option<Box<lord_of_light::Instance>>,
    dragon: Option<Box<sky_dragon::Instance>>,
    zepplin: Option<Box<zepplin::Flight>>,
    golem: Option<Box<golem::Instance>>,
    doll_master: Option<Box<doll_master::Instance>>,
    rider: Option<Box<underfoot::Rider>>,
    tree: Option<Box<dendroid::Instance>>,
    garden: dendroid::Gardener,
    hunter: Option<Box<hunter::Instance>>,
    zombie: Option<Box<zombie::Instance>>,
    pub recovery: Vec<crate::character::recovery::RecoveryVisual>,
    reinforcement: Option<Box<underfoot::Reinforcement>>,
    vapor: vapor::Instance,
    overgrowth: overgrowth::Instance,
    darksteel: darksteel::Instance,
    native_ai_mode: ai_mode::Instance,
    flower: monster_flower::Instance,
    azuriness: succubus::Instance,
    braze: braze::Instance,
    ador: ador::Instance,
    naias_clock: naias::Clock,
    rune: Option<Box<rune::StateData>>,
    piper: Option<Box<piper::Instance>>,
    kane_aura: Option<Box<skull_kane::Aura>>,
    doll: provocation_doll::Instance,
    entrance_object: Option<Box<come_in::Object>>,
    action_files: BTreeMap<crate::action::TriggerAction, Arc<Motion>>,
    changed_motion: Option<Arc<Motion>>,
    passage: crate::world::ObjectPassList,
    order: Option<commands::Order>,
    commands: Option<Box<commands::Execution>>,
    trigger_overrides: crate::action::TriggerOverrides,
    facing: dnf_pvf::monster::additional::Facing,
    data: Arc<Template>,
    body_height: i32,
    guard_height: Option<Box<height::GuardState>>,
    pub statuses: Option<Box<crate::character::active_status::ActiveStatuses>>,
    changes: Vec<equipment::TimedChange>,
    robotics: Option<Box<mechanic::Robotics>>,
    aura_changes: Vec<dnf_pvf::equipment::ChangeStatus>,
    act_attributes: Option<Box<crate::action::appendage::Appendages>>,
    pub info: MapMonster,
    pub hp: i32,
    mp: crate::combat::mp::MpState,
    regeneration: crate::character::regeneration::RegenerationState,
    target_regeneration: Option<[i32; 2]>,
    selected_regeneration: Option<i32>,
    pub state: State,
    pub animation: CNRDAnimation,
    pub attached: AttachedLayers,
    next_attachment: usize,
    sound_frames: Vec<(Arc<crate::action::FrameWeights>, usize)>,
    pub right: bool,
    pub hostile: bool,
    // +47C 是当前战斗队伍。频道按地图记录判断存活，不随 AI 换队改变。
    team: u16,
    pending_ai_team: Option<(i32, u16)>,
    pub acknowledged: bool,
    act_destroyed: bool,
    death: Option<death::Death>,
    desperado: Option<Box<ranger_awakening::DesperadoContact>>,
    // 49568D 在 [dummy] 地图为领主设置 +2D3C，跳过浮空死亡。
    dummy_boss: bool,
    /// 4C176D 拷贝最近一次命中的接触框。最后一击读取前三个坐标。
    contact: Option<[i32; 3]>,
    held: Option<grab::Held>,
    wave_held: Option<Option<crate::character::grab::Suspension>>,
    suction: Option<grab::Suction>,
    reaction: reaction::Reaction,
    attack_motion: attack_motion::AttackMotion,
    pub objects: ObjectWorld,
    pub object_particles: Option<Box<crate::particle_scene::ParticleScene>>,
    position: [f32; 3],
    walking_velocity: [f32; 2],
    field: crate::passive_object::breakable::FieldContact,
    awake: bool,
    sight: Option<i32>,
    consumed: bool,
    /// 本体击中草丛和友方怪物共用当前攻击的记录，按各自网络域区分对象。
    grass_history: crate::combat::hit_history::HitHistory,
    /// 当前攻击已投出的对象槽。投掷帧和直接命中独立，换主保留已发记录。
    dynamic_display: Option<Box<MonsterDisplay>>,
    fixed_origin: Option<[i32;2]>,
    aura: Option<act::Aura>,
    act_effects: act_effects::Effects,
    thrown: Vec<bool>,
    act_movement: Option<Box<act::Movement>>,
    proc_action: Option<Box<proc_action::Execution>>,
    native_summons: Vec<(bool, dnf_protocol::peer::SummonPacket)>,
    act_summons: Vec<crate::action::SpawnSummon>,
    act_vertical: Option<f32>,
    grab_disabled: bool,
    chandelier: Option<chandelier::Support>,
    chandelier_switches: ChandelierSwitches,
    act_color: Option<crate::action::ColorEffect>,
    column_hit:Option<grab::ColumnHit>,
    next_attack: i32,
    outline: crate::character::action_effects::ArmorOutline,
    pub armor: Option<crate::character::action_effects::ArmorFrame>,
    created: i32,
    next_think: i32,
    next_destination: i32,
    destination_mode: Option<i32>,
    ai_events: events::Events,
    route: apc::movement::Route,

    bell: Option<zealot::Destination>,
    native: zealot::Instance,
    drake: Option<Box<drake::Instance>>,
    condition: Option<[u8; 2]>,
    speech_visible: bool,
    speech: speech::Queue,
    ai_sound: ai_sound::Playback,
    condition_rates: Vec<f32>,
    warlike: i32,
    condition_warlike: i32,
    lotus_chance: Option<i32>,
    lotus: Option<Box<lotus::Instance>>,
    publish_condition: bool,
    attack_timers: Vec<AttackTimer>,
    last: Option<i32>,
    skill: usize,
    killer: Option<u16>,
    overkill: Option<u16>,
    state_changed: bool,
    /// 测试在 +238 入口记录实际收到的原槽，嵌套跳跃或 ETC 切换不能覆盖同帧的攻击。
    #[cfg(test)]
    audit_attack_entries: Option<BTreeMap<usize, i32>>,
    #[cfg(test)]
    audit_replaced_entries: BTreeMap<usize,(i32,String)>,
    /// 只为逐槽复测保留受体实际结算，不能把本体攻击或者一并发射的另一件物件计入。
    #[cfg(test)]
    audit_object_hits: Option<Vec<native_contact::ObjectStrike>>,
    sync: peer::Replica,
    control: control::Master,
    summon: Option<summon::Summon>,
}
pub struct Battle {
    /// MAP 指定属性按摆放行保留，箱子延迟释放也可使用同一组输入。
    champion_rows: BTreeMap<u8, Vec<u32>>,
    consumed_objects: Vec<[u16;2]>,
    darksteel_bgm:bool,
    pub countdown:super::countdown::CNRDCountDown,
    draw_changes: crate::action::DrawChanges,
    retired_audio: ai_sound::Retired,
    fireball_counters: braze::Counters,
    fire_resistance_auras: fire_aura::Contacts,
    fire_timers: BTreeMap<[u16;2], twilight::CNAppendageTimerFireDamage>,
    target_registry: targeting::Registry,
    pub hell_waves: HellWaves,
    /// 同类附加保留原来源和生效时数值，直到离开范围或对象被移除。
    aura_changes: crate::character::equipment_effects::AuraChanges,
    creature_pulls: crate::character::pull::ContactPulls,
    doll_aura_groups: crate::character::equipment_effects::SourceAuraGroups,
    cage_origins: Vec<sky_dragon::CageOrigin>,
    summon_basis: i32,
    boss_room: bool,
    room_seed: u32,
    /// 548380 的脚本组选择与 502F70 的召唤成长分开，召唤物和地图行共用场景难度。
    monster_difficulty: MonsterDifficulty,
    tower: Option<dnf_pvf::parameter::TowerEqualization>,
    summon_equalization: Option<(dnf_pvf::parameter::PvpEqualization, f32)>,
    registered_players: BTreeMap<[u16; 2], i32>,
    pub apcs:Vec<Apc>,
    immediate_attacks: BTreeMap<u16, AttackInfo>,
    map_targets:Vec<events::AttackTarget>,
    map_actors:Vec<ai::Actor>,
    roster: control::Roster,
    tables: Arc<MonsterTables>,
    monster_resources: Arc<MonsterResources>,
    pub gauge_reference_hp: i32,
    /// 本地攻击者刚命中的目标与命中前生命。远端 0C 只更新已选目标的读数。
    pub target_hit: Option<([u16; 2], i32)>,
    /// 按碰撞顺序保存本机角色攻击及受击事件。
    pub equipment_hits: Vec<(EquipmentEvent, EventContext)>,
    summons: summon::Registry,
    pub monsters: Vec<Monster>,
    pub effects: Vec<HitEffect>,
    pub death_effects: Vec<death::DeathEffect>,
    rules: DamageRules,
    pub hits: Vec<HitPacket>,
    pub received_hits: usize,
    pub received_object_hits: usize,
    winds: wind::Winds,
    condition_clock: i32,
    pub score: super::score::Score,
}

/// 同一帧只有怪物控制者可以推进决策及写入怪物生命。各角色自行判断本人攻击框和受击框。
struct PartyFrame<'a> {
    map_targets: &'a [events::AttackTarget],
    controller: bool,
    others: &'a [&'a PlayerCharacter],
    before: &'a [Monster],
    seat: u8,
    winds: &'a mut wind::Winds,
    summons: &'a mut summon::Registry,
    after: &'a [Monster],
    monster_hit: Option<Vec<HitPacket>>,
    /// 玩家命中产生的物件要先发出 15，下一轮才与其余目标判交。
    player_object_count: usize,
    /// 本次已推进过时钟的投射物数量，不包括随后由攻击帧新建的对象。
    projectile_count: usize,
    target_hit: &'a mut Option<([u16; 2], i32)>,
    equipment_hits: &'a mut Vec<(EquipmentEvent, EventContext)>,
    hits: &'a mut Vec<HitPacket>,
    score: &'a mut super::score::Score,
}

impl Throw {
    /// 509BE0、509D6A → 4FA8F0。已核对的 MOB 投掷按方向 4 由控制席创建，副本沿用 15h 身份。
    fn sends_particle(object: &Projectile) -> bool {
        object.ends_on_explosion_animation() || object.needs_throw_identity() || object.definition.index == 30534
    }

    /// 4FA927 的方向 4 继承当前朝向，原生调用也可显式取反。
    fn direction(&self, right: bool) -> bool {
        right ^ self.reverse.unwrap_or(false)
    }
    /// 5134B4…51359B 为每个槽解析相对或根目录 PTL，同编号允许有多个帧的声明。
    fn load(
        pvf: &Archive,
        path: &str,
        rows: &[dnf_pvf::monster::behavior::ThrowAttack<'_>],
        index: usize,
    ) -> Result<Vec<Self>> {
        let mut result = Vec::new();
        for row in rows.iter().filter(|r| r.index == index && r.count != 0) {
            for slot in &row.objects {
                // 空文件名保留脚本槽位，本处只装载以 PTL 为输入的投射物。
                if slot.filename.is_empty() {
                    continue;
                }
                let source = match row.kind {
                    0 => slot.filename.to_ascii_lowercase(),
                    1 => relative(path, slot.filename)?,
                    _ => continue,
                };
                if !source.ends_with(".ptl") {
                    continue;
                }
                let object = Projectile::load(pvf, row.object, &source)?;
                if let Some(life) = object.lifetime().or_else(|| object.ends_on_explosion_animation().then_some(-1)) {
                    result.push(Self {
                        reverse: Self::sends_particle(&object).then_some(false),
                        object,
                        after_frame: row.frame,
                        yaw:0,
                        life,
                        offset: slot.offset,
                    });
                }
            }
        }
        Ok(result)
    }
}

enum Origin<'a> {
    Placement(MonsterDifficulty, u32, bool, &'a [u32]),
    Map(MonsterDifficulty, u32),
    Summon(summon::Growth, MonsterDifficulty),
}

impl Template {
    /// 附加滑行动作没有普通攻击下标，发送端和受击端读取同一个附加攻击槽。
    fn extra_contact(&self, state: State) -> Option<&AttackInfo> {
        match state {
            State::Custom(i) if self.casillas.is_some() => self.casillas.as_ref()?.attack(i),
            State::Waiting => self.illusion.as_ref()?.attack.as_ref(),
            State::Custom(0) => self.golem.as_ref()?.dash.as_ref(),
            State::Custom(6) => self.knight.as_ref()?.slide.as_ref(),
            State::Custom(1) => Some(&self.zepplin.as_ref()?.press),
            _ => None,
        }
    }

    /// 7C8932 的 CNAIMonster 走 DF48A4 +674。5118E3、5118EF 对两轴都取 MOB +390。
    fn drop_offset(mob: &Doc, index: u16) -> Result<i32> {
        if come_in::ai_monster(index)
            && let Some(row) = mob.last("[drop item offset]")
        {
            return row.integer(0);
        }
        Ok(0)
    }

    /// 7C22C0 以模板、等级创建主体，动作引用在各自 MOB 或 EQU 所在目录下解析。
    fn load(
        pvf: &Archive,
        paths: &BTreeMap<u32, String>,
        info: &MapMonster,
        tables: &MonsterTables,
        resources: &MonsterResources,
        origin: Origin<'_>,
    ) -> Result<Self> {
        Self::load_with_abilities(pvf, paths, info, tables, resources, origin, None)
    }

    /// +5CC 可以只重读另一份 MOB 的属性，保留对象原有的动作、脚本和派生类。
    fn load_with_abilities(
        pvf: &Archive,
        paths: &BTreeMap<u32, String>,
        info: &MapMonster,
        tables: &MonsterTables,
        resources: &MonsterResources,
        origin: Origin<'_>,
        abilities: Option<&Doc>,
    ) -> Result<Self> {
        let (path, mob) = Doc::load(pvf, paths, info.monster_index)?;
        let summoned = matches!(&origin, Origin::Summon(..));
        let summon_level = if let Origin::Summon(growth,_) = &origin {growth.level} else {0};
        let status = abilities.unwrap_or(&mob);
        let level = info.monster_level;
        let context = match &origin {
            Origin::Placement(d, ..) | Origin::Map(d, _) | Origin::Summon(_, d) => d,
        };
        let basis = context.basis;
        let mut params = context.base_parameters(tables, status, level)?;
        // 926BE0 读取原始能力表和恢复端点，后续召唤成长只改变最终上限。
        let hp_regeneration = mp::Parameters::hp_regeneration(status, params[5], level.into())?;
        let regeneration = mp::Parameters::regeneration(status, params[6], level.into())?;
        let (entrance, declared) = match origin {
            Origin::Placement(_, _, entrance, declared) => (entrance, declared),
            _ => (false, &[][..]),
        };
        let (difficulty, champion, ai_difficulty) = match origin {
            Origin::Summon(growth, context) => {
                growth.apply(status, &mut params)?;
                (None, None, context.difficulty)
            }
            Origin::Map(difficulty, seed) | Origin::Placement(difficulty, seed, ..) => (
                Some(difficulty),
                crate::combat::is_mob_champion(info.monster_type).then(|| champion::select(&mob, level, seed, declared)),
                difficulty.difficulty,
            ),
        };
        let mut rates = health::apply_abilities(status, &mut params, IsBoss(info.monster_type))?;
        if let Some(difficulty) = difficulty {
            difficulty.apply_speeds(tables, level.into(), &mut rates);
        }
        let categories = mob.categories();
        let hp_attribute = health::hp_attribute(tables, &params, &categories, info.monster_type, difficulty)?;
        let hp = hp_attribute.integer();
        ensure!(hp > 0, "invalid initial monster HP {hp} in {path}");
        let (element, properties) = champion.map(|(e, p)| (Some(e), p)).unwrap_or_default();
        let display = MonsterDisplay {
            name: mob.name()?,
            face: mob.face()?,
            categories,
            element,
            properties,
        };
        let motion_scale = motion_scale::initial(&mob, info.monster_index, summon_level)?;
        // 905F12 先收集 MOB 声明，派生构造通过 +43C → 4C83C0 替换相同部位。
        let mut equipment = BTreeMap::new();
        let declared = mob.equipment()?.into_iter().map(|path| (path, None));
        let constructed = monster_equipment::paths(info.monster_index).iter().copied();
        for (item, override_variation) in declared.chain(constructed) {
            let owner = relative("equipment/equipment.lst", item)?;
            let (slot, variation, layers) = dnf_pvf::equipment::monster_layers(&pvf.read(&owner)?)
                .with_context(|| owner.clone())?;
            equipment.insert(slot, (owner, override_variation.or(variation), layers));
        }
        // 9057FD/905813 共用 +788，后声明者整体替换前一组。
        let attack_action = mob
            .0
            .iter()
            .rev()
            .find(|d| matches!(d.tag.as_str(), "[attack action]" | "[action list]"));
        let action = ai::Action::load(pvf, &mob, &path, ai_difficulty, &tables.operating)?;
        let scripted_summon = difficulty.is_none() && action.is_some();
        let proc_action = proc_action::Definition::load(pvf, &mob, &path, &resources.object_paths)?;
        let act_resources = std::cell::RefCell::new(act_effects::Resources::default());
        if let Some(def) = &proc_action { act_resources.borrow_mut().load(pvf, &def.program)?; }
        let kinds = std::cell::RefCell::new(mob.attack_kinds()?);
        let layer_slots = std::cell::RefCell::new(Vec::new());
        let pending=std::cell::RefCell::new(std::collections::BTreeSet::new());
        let load_motion = |tag: &str, index: usize, replacement:Option<&str>| -> Result<Option<Motion>> {
            let mut attached = Vec::new();
            let mut sounds = None;
            let mut speech = None;
            let mut messages = None;
            let mut triggers = crate::action::FrameTriggers::default();
            let mut attack_files = BTreeMap::new();
            let mut frame_attacks = BTreeMap::new();
            let mut changes = crate::action::FrameAttacks::default();
            let mut creations = Vec::new();
            let mut movement = None;
            let mut queries_passive = false;
            let mut command_only=false;
            let mut sit_action = false;
            let source = if let Some(path)=replacement.filter(|s|s.ends_with(".ani")) {path.to_owned()} else if replacement.is_none() && let Some(source) = mob.resource(&path, tag, index)? {
                source
            } else {
                let action = tag.replace("motion", "action");
                let action = if tag == "[attack motion]" {
                    let Some(row) = attack_action else {
                        return Ok(None);
                    };
                    row.tag.as_str()
                } else if tag == "[waiting motion]" && mob.resource(&path, "[basic action]", 0)?.is_some() {
                    "[basic action]"
                } else {
                    &action
                };
                let Some(owner) = (if let Some(p)=replacement{Some(p.to_owned())}else{mob.resource(&path, action, index)?}) else {
                    return Ok(None);
                };
                // 51255D 将坐起动作独立于攻击表登记。缺少整个 ACT 时没有可绑定的主体和触发器。
                if tag == "[sit motion]" && pvf.find(&owner).is_err() {
                    return Ok(None);
                }
                let doc = crate::action::playback_document(&pvf.read(&owner)?)?;
                sit_action = tag == "[sit motion]";
                let ani=doc.base_animation().filter(|v| !v.is_empty());
                messages = crate::action::Program::monster_messages(&doc);
                if ani.is_none(){
                    // AE6C5A 在检查主动画前执行进入行为。无主体的消息和立即换招也占原攻击槽。
                    if tag != "[attack motion]" { return Ok(None); }
                    if messages.is_none() {
                        if !doc.behaviors.iter().flatten().any(|d| d.tag == "[CUSTOM]") {
                            return Ok(None);
                        }
                        movement = act::movement(&doc, proc_action.is_some()).with_context(|| owner.clone())?;
                        if !movement.as_ref().is_some_and(|p| p.enters_custom_action()) {
                            return Ok(None);
                        }
                    }
                    command_only=true;
                }
                let mut presentation = crate::action::Motion::playback(&doc)
                    .with_context(|| owner.clone())?;
                for sub in &presentation.sub {
                    if let Some(clip) = crate::passive_object::AttachedClip::for_motion(pvf, &owner, sub)? {
                        attached.push(motion_scale::Layer::action(clip, sub.offset));
                    }
                }
                attached.sort_by_key(|layer| layer.clip.frame);
                speech = presentation.take_speech();
                sounds = presentation.into_sounds();
                triggers =
                    crate::action::FrameTriggers::read(&doc).with_context(|| owner.clone())?;
                queries_passive = revival_actors::queries_passive(&doc);
                if movement.is_none() {
                    movement = act::movement(&doc, proc_action.is_some()).with_context(|| owner.clone())?;
                }
                if let Some(program) = &mut movement {
                    act_resources.borrow_mut().load(pvf, program)?;
                    for name in program.attack_paths() {
                        let atk = relative(&owner, name)?;
                        attack_files.insert(name.to_owned(),Arc::new(AttackInfo::from_script(&pvf.read(&atk)?).with_context(||atk)?));
                    }
                    act::Creation::bind(pvf, &owner, program, &mut creations, &resources.object_paths)?;
                    for cmd in program.declarations() {
                        if let crate::action::Command::AddLayer(fields) = cmd {
                            layer_slots.borrow_mut().push(fields[1].clone());
                        }
                    }
                    program.resolve_action_files(&owner, |slot, file| {
                        pending.borrow_mut().insert((slot, file.to_owned()));
                    })?;
                }
                if tag == "[attack motion]" {
                    changes = if scripted_summon {
                        crate::action::Program::attack_frames(&doc, true)
                    } else {
                        crate::action::Program::frame_attacks(&doc)
                    }.with_context(|| owner.clone())?;
                    for (frame, name) in changes.files {
                        if let Some(attack)=attack_files.get(&name) {
                            frame_attacks.insert(frame,attack.clone());
                        }
                    }
                }
                if let Some(ani)=ani{relative(&owner,ani)?}else if let Some(idle)=mob.resource(&path,"[waiting motion]",0)? {
                    idle
                }else{
                    // 仅沿用待机主体，不能执行等待 ACT 的帧指令、附层或音效。
                    let Some(wait) = mob.resource(&path, "[basic action]", 0)?.or(mob.resource(&path, "[waiting action]", 0)?) else { return Ok(None) };
                    let idle = crate::action::playback_document(&pvf.read(&wait)?)?;
                    let Some(base) = idle.base_animation().filter(|s| !s.is_empty()) else { return Ok(None) };
                    relative(&wait, base)?
                }
            };
            if !source.ends_with(".ani") {
                return Ok(None);
            }
            let (mut clip, body_images) = if matches!(tag, "[sit motion]" | "[attack motion]") && pvf.find(&source).is_err() {
                // 51255D 保存坐起 ACT。AE82B1 即使未装入帧也有主体，4C968C 仍会请求状态 1。
                if !sit_action {
                    return Ok(None);
                }
                (AnimationClip { frames: Vec::new(), looping: false }, Default::default())
            } else {
                let Some(ani) = crate::passive_object::ResourceCheck::default().animation_source(pvf, &source)? else {
                    return Ok(None);
                };
                (AnimationClip::from_animation(&ani)?, crate::animation::bounds::BodyMotion::read(&ani))
            };
            clip.scale_boxes(motion_scale);
            let mut kinds = kinds.borrow_mut();
            let mut kind = kinds.get_mut(index).filter(|_| tag == "[attack motion]" && replacement.is_none());
            if let Some(row) = kind.as_mut() {
                events::include_attack_boxes(&mut row.ranges, &clip);
            }
            let mut layers = vec![(0, source.clone(), None, None)];
            let body_clip=Arc::new(clip.clone());
            let mut equipment_boxes=Vec::new();
            let mut independent_layers=Vec::new();
            for (&slot, (owner, variation, parts)) in &equipment {
                for part in parts {
                    if let Some(name) = part.motions.get(tag).and_then(|v| v.get(index))
                        && !name.is_empty()
                    {
                        let path = relative(owner, name)?;
                        // 同版 MetaCowAxe 声明了不存在的 FireBreath.ani，空层不能替换主体。
                        if path.ends_with(".ani") && pvf.find(&path).is_ok() {
                            layers.push((part.layer, path, *variation, Some(slot)));
                        }
                    }
                }
            }
            layers.sort_by_key(|v| v.0);
            // 50A193、50A1F4 只以主体和武器扩展索敌范围。4BDEA0 判交时再依次查询所有附层。
            if matches!(tag, "[attack motion]" | "[etc motion]") {
                for (n, (_, path, _, slot)) in layers.iter().enumerate() {
                    let Some(slot) = slot else { continue };
                    let layer = Animation::parse_for_playback(&pvf.read(path)?).with_context(|| path.clone())?;
                    let mut layer = AnimationClip::from_animation(&layer)?;
                    layer.scale_boxes(motion_scale);
                    equipment_boxes.push((usize::from(*slot),layer.frames.iter().map(|f|f.attack_boxes.clone()).collect()));
                    if dnf_pvf::equipment::TYPES[*slot as usize] == "[weapon]"
                        && let Some(row) = kind.as_mut()
                    {
                        events::include_attack_boxes(&mut row.ranges, &layer);
                    }
                    // 8062AA 从装备部件读取自身帧。单帧主体的延迟覆盖整招，不能覆盖武器的首帧。
                    if matches!(info.monster_index,76|78) && tag=="[attack motion]"
                        && clip.frames.len()==1 && layer.frames.len()>1 {
                        independent_layers.push((n,Arc::new(layer)));
                        continue;
                    }
                    // 4DBD90 覆盖双方共有帧的时长。攻击框仍由同一个技能持有命中历史。
                    for (body, extra) in clip.frames.iter_mut().zip(layer.frames) {
                        body.attack_boxes.extend(extra.attack_boxes);
                    }
                }
            }
            let layer_priorities=layers.iter().map(|v|v.0).collect();
            let equipment_slots=layers.iter().map(|v|v.3.map(usize::from)).collect();
            let (layers, variations) = layers.into_iter().map(|(_, path, v, _)| (path, v)).unzip();
            Ok(Some(Motion {
                declaration: (tag.to_owned(), index),
                layer_priorities,
                equipment_slots, body_clip, body_images, equipment_boxes, independent_layers,
                command_only,
                queries_passive,
                creations,
                movement,
                colors: changes.colors,
                destroy: changes.destroy,
                motion_scale,
                attached,
                sounds,
                speech,
                messages,
                triggers,
                attack_files,
                frame_attacks,
                attack_enabled: changes.enabled,
                resets: changes.resets,
                body: source,
                layers,
                variations,
                clip: Arc::new(clip),
            }))
        };
        let motion=|tag:&str,index:usize|load_motion(tag,index,None);
        let come_in = if native_rtti::ghoul_rise(info.monster_index) {
            // 7E5550 的普通起身只有两层。仅 7E58E0 的派生类另有服装和光环。
            let morgan = native_rtti::morgan(info.monster_index);
            let entry = come_in::Entry::ghoul(morgan.then_some(&mob), |i| motion("[etc motion]", i))?;
            if morgan { act_resources.borrow_mut().load_curse(pvf)?; }
            Some(Box::new(entry))
        } else if entrance {
            come_in::Entry::load(&mob, &path, |file| {
                load_motion("[come in motion]", 0, Some(file))
            })?.map(Box::new)
        } else {
            None
        };
        let flower = monster_flower::Parameters::load(pvf, info.monster_index, &mob)?;
        let mut skills = vec![];
        let throws = mob.throws()?;
        let cooltimes = mob.cooltimes()?;
        let id = info.monster_index;
        let seal = seal_stone::Parameters::load(id, &mob)?;
        let hall = city_hall::Parameters::load(pvf, &mob, id)?;
        let drake = drake::Parameters::load(pvf, id, &mob)?;
        let native = if drake.is_some() || zealot::believer(id) || vehicle::vehicle(id) || hall.is_some() {
            let mut extra = BTreeMap::new();
            if let Some(row) = mob.last("[etc motion]") {
                for i in 0..row.values.len() {
                    // 附加动作按实际声明装载。原档缺失的空闲动作保持空槽，不按类或编号过滤。
                    if !row.values[i].is_empty()
                        && mob.resource(&path, "[etc motion]", i)?.is_some_and(|file|pvf.find(&file).is_ok())
                        && let Some(m) = motion("[etc motion]", i)?
                    {
                        extra.insert(i, m);
                    }
                }
            }
            Some(Box::new(zealot::Native {
                end_of_casting: (zealot::believer(id) && extra.contains_key(&2))
                    .then(|| crate::passive_object::EffectClip::load(pvf, crate::character::casting::END_OF_CASTING))
                    .transpose()?,
                fire: twilight::graphic(pvf,id)?,
                drake,
                hall,
                extra,
                parameter: mob.last("[int data]").map(|r| r.integer(0)).transpose()?,
                keep_distance: mob
                    .last("[keep distance]")
                    .map(|r| r.integer(0))
                    .transpose()?
                    .filter(|&v| v != -1)
                    .unwrap_or(0),
                vehicle: vehicle::Effects::load(pvf, id, difficulty.and_then(|d| d.dungeon_index))?,
                lasers: vehicle::laser_objects(pvf, id)?,
                rain: matches!(id, 50012 | 56417)
                    .then(|| crate::passive_object::tombstone::Rain::load(pvf, zealot::TOMBSTONE_LEVEL))
                    .transpose()?,
            }))
        } else {
            None
        };
        if let Some(row) = mob.last("[attack motion]").or(attack_action) {
            for i in 0..row.values.len() {
                // 7EC904、7EDD57 的空攻击槽转到同一份 SpineOut，不丢失原选招行号。
                let source = if id==1085 && matches!(i,1|2) {motion("[etc motion]",5)?}else{motion("[attack motion]", i)?};
                let Some(mut motion) = source else {
                    continue;
                };
                attack_motion::attack_layers(pvf, &mob, &path, id, i, &mut motion)?;
                if id == 60024 {summoner::casillas::attack_layers(pvf,&path,i,&mut motion)?;}
                let attack = mob
                    .resource(&path, "[attack info]", i)?
                    .filter(|s| s.ends_with(".atk"))
                    // 512E74…512F04 缓存未命中时仍保留本槽的缺省攻击资料。存在的 ATK 必须通过解析。
                    .map(|p| if pvf.find(&p).is_err() {
                        Ok(AttackInfo::default())
                    } else {
                        AttackInfo::from_monster_script(&pvf.read(&p)?, level.into()).with_context(|| p)
                    })
                    .transpose()?
                    // 512F11…512F2A 对显式空路径也构造并压入一份缺省攻击资料，攻击框仍可触发接触回调。
                    .or_else(|| mob.last("[attack info]").and_then(|r| r.values.get(i))
                        .filter(|name| name.is_empty()).map(|_| AttackInfo::default()));
                let stationary = stationary_throw::Entry::load(pvf, &throws, i)?;
                let throw_sounds = throws.iter()
                    .filter(|t| t.index == i && t.count != 0 && !t.sound.is_empty())
                    .map(|t| (t.frame, t.sound.to_owned())).collect();
                let mut throws = Throw::load(pvf, &path, &throws, i)?;
                attack_motion::projectiles(pvf, id, i, &mut throws)?;
                let before_native = throws.len();
                if summon_level>0 {summoner::projectiles(pvf,id,i,&mut throws)?;}
                salvo::projectiles(pvf, id, i, &mut throws)?;
                cold_boy::projectiles(pvf,id,i,&mob,&mut throws)?;
                magma::projectiles(pvf,&mob,id,i,&mut throws)?;
                if let Some(data) = &native {
                    vehicle::projectiles(pvf, id, i, data.parameter, &mut throws)?;
                }
                // 511958、512A00 按动作表保留有主体的原槽。无 ATK 的演出同样可由 AI 或 ACT 请求。
                skills.push(Skill {
                    stationary,
                    throw_sounds,
                    index: i,
                    // 511947 复制非空种类表的实际长度。只有整表为空才走 511958…5119D8。
                    enabled: (kinds.borrow().is_empty() || kinds.borrow().get(i).is_some_and(|row| row.enabled))
                        && flower.as_ref().is_none_or(|p| p.enabled(i32::from(info.monster_level),i)),
                    cooltime: cooltimes.get(i).copied().unwrap_or_default(),
                    motion,
                    attack,
                    particle_packet: throws.len() > before_native || throws.iter().any(|t| Throw::sends_particle(&t.object)) || matches!(id,1041..=1043)
                        || native_rtti::hollow_eye(id) && i == 2,
                    throws,
                });
            }
        }
        let optional = |tag: &str| mob.last(tag).map(|d| d.integer(0)).transpose();
        // 7CEB4D 的 CNSparrow 首个主体是 ETC 0，原 MOB 无 waiting motion。
        let idle = motion(if id==60025 {"[etc motion]"}else{"[waiting motion]"}, 0)?
            .with_context(|| format!("missing waiting ANI {path}"))?;
        // 新式 MOB 未声明地面足迹时，以待机主体受击框的宽深参与本地移动检查。
        let width = if let Some(d) = mob.last("[width]") {
            d.numbers()?
        } else {
            idle.clip
                .frames
                .iter()
                .flat_map(|f| &f.damage_boxes)
                .map(|b| [b[3], b[4]])
                .next()
                .unwrap_or_default()
        };
        let mut resistances = [0; dnf_pvf::active_status::COUNT];
        for kind in crate::character::active_status::ActiveStatus::ALL {
            if let Some(tag) = kind.resistance_tag()
                && mob.get(tag).is_some()
            {
                resistances[kind as usize] = mob.scaled(tag, level.into())?;
            }
        }
        let mut down = motion("[down motion]", 0)?;
        display.apply_abilities(&mut params, &mut rates, &mut resistances, &mut down);
        let resurrection_blast = display.resurrection()
            .then(|| crate::passive_object::ObjectDefinition::load(pvf, 48001).map(Arc::new))
            .transpose()?;
        let reaction = resources.reaction.parameters(&mob, info, rates.recovery)?;
        let mut body = height::Body::load(pvf, resources, &mob, &path, &idle, id, motion_scale)?;
        if let Some(down)=&down {
            body.down_width_left=resources.frames.last_width_left(pvf,&down.body,motion_scale)?;
        }
        let mut elemental_resistance = status.elemental_resistances(level.into())?;
        display.apply_element(info.monster_type, &mut params, &mut elemental_resistance);
        let mut defender = DefenderDamageProperties::base(
            MONSTER,
            level as i8,
            [params[2], params[4]],
            [params[8], params[10]],
        );
        defender.elemental_resistance = elemental_resistance;
        let walk = motion("[move motion]", 0)?;
        let damage = [
            motion("[damage motion 1]", 0)?,
            motion("[damage motion 2]", 0)?,
        ];
        let sitting = motion("[sit motion]", 0)?;
        let jump_motion = if get_up::has_jump_motion(id) { motion("[jump motion]", 0)?.map(Box::new) } else { None };
        let mut attack_motion = attack_motion::Parameters::load(info, &mob, pvf, &path, motion)?;
        let nen_flower=nen_flower::Parameters::load(pvf,id,load_motion,&mut attack_motion.extra)?;
        let illusion = fighter_illusion::Parameters::load(pvf, id, motion, &mut attack_motion.extra,
            || mob.resource(&path,"[attack info]",0)?.context("missing IllusionAttack"))?;
        if (cold_boy::supported(id) || matches!(id,1077|1078|1096)) && let Some(row) = mob.last("[etc motion]") {
            for slot in 0..row.values.len() {
                if let std::collections::btree_map::Entry::Vacant(e) = attack_motion.extra.entry(slot)
                    && let Some(body) = motion("[etc motion]", slot)? {
                    e.insert(body);
                }
            }
        }
        // 514B66、50F845。只展开当前攻击实际引用的附加 ACT，按原下标去重，允许自环。
        let mut custom=BTreeMap::new();
        let nugol=nugol::Parameters::load(pvf,id,&mob,motion,&mut custom)?;
        let huntress=huntress::Parameters::load(pvf,id,&mob,motion,&mut custom)?;
        let casillas = summoner::Casillas::load(pvf, id, &mob, &path, level.into(), motion, &mut custom)?;
        if id==1033 {custom.insert(0,motion("[etc motion]",0)?.context("missing ExpensiveToy Casting")?);}
        if id == 1038 {
            // 821000 的状态 18 保留主体，三层引爆动作另走 +104。
            custom.insert(1, motion("[waiting motion]", 0)?.context("missing brother body")?);
        }
        // 80D818 用附加动作 5 进入状态 23。7FF639 的状态 20 仅在待机主体上挂闭眼层。
        if native_rtti::vinoshu(id) || native_rtti::keraha(id) {
            custom.insert(0, motion("[etc motion]", 1)?.context("missing sorceress cast")?);
        } else if id == 704 {
            custom.insert(6, motion("[etc motion]", 5)?.context("missing Legion slide")?);
        } else if native_rtti::evil_eye(id) {
            custom.insert(3, motion("[waiting motion]", 0)?.context("missing EvilEye body")?);
        }
        let avalanche = ridge::Avalanche::load(pvf, id, &mob, motion, &mut custom)?;
        let looger = ridge::Looger::load(pvf, id, &mob, motion, &mut custom)?;
        let lord = lord_of_light::Parameters::load(pvf,id,&mob,motion,&mut custom)?;
        let zepplin = zepplin::Template::load(pvf, id, level.into(), &mob, &path, motion, &mut custom)?;
        let dragon = sky_dragon::Parameters::load(pvf,id,basis,&mob,motion,&mut custom)?;
        let golem = golem::Parameters::load(pvf,id,level.into(),&mob,&path,motion,&mut custom)?;
        let doll_master = doll_master::Parameters::load(pvf, info, &mob, motion, &mut custom)?;
        let escape_time = if crime_buffalo::normal(id) {
            // 7DF4CB、7DF570、7DFF41 的状态 17…19 使用不同的 ETC 槽。
            for (state,slot) in [3,3,5].into_iter().enumerate() {
                custom.insert(state,motion("[etc motion]",slot)?.context("missing CrimeBuffalo motion")?);
            }
            Some(mob.field("[int data]")?.integer(0)?)
        } else { None };
        if id == 14 {
            // 841AFB、8419A1 分别取 ETC 2 防御、ETC 3 咆哮，原动作号仍为 17、18。
            for (state, slot) in [(0, 2), (1, 3)] {
                custom.insert(state, motion("[etc motion]", slot)?.context("missing Tau Guard motion")?);
            }
        }
        if native_rtti::dingo(id) {custom.insert(0,motion("[etc motion]",0)?.context("missing Dingo defense")?);}
        // 7DB58A 从 [int data] 取防御两项，7DB100 按 ETC 原下标 2 切换主体。
        let szak_guard = if native_rtti::szak_skeleton(id) {
            custom.insert(2, motion("[etc motion]", 2)?.context("missing Szak guard")?);
            let row = mob.field("[int data]")?;
            Some([row.integer(3)?, row.integer(4)?])
        } else { None };
        let mut work=std::collections::BTreeSet::new();
        let custom_count = ["[etc action]", "[etc motion]"].into_iter()
            .filter_map(|tag| mob.last(tag)).map(|d| d.values.len()).max().unwrap_or_default();
        for m in std::iter::once(&idle).chain(walk.iter()).chain(damage.iter().flatten())
            .chain(sitting.iter()).chain(jump_motion.as_deref()).chain(skills.iter().map(|s|&s.motion)) {
            act::custom_slots(m,&mut work,custom_count);
        }
        while let Some(slot)=work.pop_first(){
            if custom.contains_key(&slot){continue;}
            // 50F85C → +3D8 → 7A6BD0 按状态偏移取 512B2B 装入的 ACT 表。
            // 同编号的 ETC ANI 是另一张表，不能遮住 ACT 内的触发器和后续换招。
            let action = mob.resource(&path, "[etc action]", slot)?;
            if let Some(m)=load_motion("[etc motion]",slot,action.as_deref())?{
                act::custom_slots(&m,&mut work,custom_count);
                custom.insert(slot,m);
            }
        }
        let mut action_files = BTreeMap::new();
        // 以动作槽和完整路径去重，动作可回指原文件，预载时不能递归展开环。
        loop {
            use crate::action::TriggerAction as T;
            let Some((slot,file))=pending.borrow_mut().pop_first() else{break};
            if action_files.contains_key(&(slot,file.clone())) {continue;}
            let (tag,index)=match slot{
                T::Attack(i)=>("[attack motion]",i),
                T::Custom(i)=>("[etc motion]",i),
                T::Move=>("[move motion]",0),
                T::Damage(i)=>(if i==0{"[damage motion 1]"}else{"[damage motion 2]"},0),
                T::Sit=>("[sit motion]",0),
                T::Down=>("[down motion]",0),
                T::Stay=>("[waiting motion]",0),
                T::Jump=>("[jump motion]",0),
                T::JumpAttack=>("[jumpattack motion]",0),
                T::Overturn=>("[overturn motion]",0),
                T::Current=>unreachable!(),
            };
            let value=load_motion(tag,index,Some(&file))?.with_context(||format!("missing motion {file}"))?;
            action_files.insert((slot,file),Arc::new(value));
        }
        let hakudo = hakudo::Parameters::load(pvf,id,basis,&mob,load_motion)?;
        let mut layer_motions = BTreeMap::new();
        if !layer_slots.borrow().is_empty() {
            let count = mob.last("[etc motion]").map_or(0, |row| row.values.len());
            for slot in 0..count {
                if layer_slots.borrow().iter().any(|n| n.contains(slot as i32))
                    && let Some(m) = motion("[etc motion]", slot)?
                {
                    layer_motions.insert(slot as i32, m);
                }
            }
        }
        let last_action = mob.last("[last action]")
            .and_then(|row| row.values.first())
            .filter(|path| !path.is_empty());
        let has_last_action = last_action.is_some();
        let last_action = last_action.map(|last| crate::passive_object::ObjectDefinition::monster_last(
                pvf, id, info.monster_type, &path, last,
            ))
            .transpose()?
            .flatten();
        Ok(Self {
            cold: cold_boy::Parameters::load(pvf,id,basis,level.into(),&mob)?,
            hakudo,
            rebirth: rebirth_zealot::Parameters::load(pvf, id, basis, &mob)?,
            leader: rebirth_leader::Parameters::load(pvf, id, &mob)?,
            attack_armor: mob.attack_super_armor()?,
            counters: counter::Parameters::load(&mob)?,
            reflection: reflection::load(&mob)?,
            script_armor: script_armor::Parameters::load(pvf, &mob)?,
            targeting: targeting::Parameters::load(&mob, info)?,
            flower,
            azuriness: succubus::Parameters::load(pvf,id,&mob)?,
            resurrection_blast,
            get_up: get_up::definition(pvf, id, info.monster_type)?,
            hunter: hunter::Definition::load(pvf, id, &mob)?,
            avalanche,
            looger,
            downed_attack: amazones::DownedAttack::load(id, &mob)?,
            amazones_voice: if matches!(id, 1013 | 55010) {
                Some(mob.field("[int data]")?.integer(2)?)
            } else { None },
            sorceress: sorceress::Parameters::load(pvf, &mob, id)?,
            vilmark: vilmark::Parameters::load(pvf, &mob, id)?,
            knight: knights::Parameters::load(pvf, &mob, id, &path, level.into())?,
            entrance_pair: if native_rtti::dingo(id) || id == 50091 {
                let values=mob.field("[int data]")?.values.iter().map(|s|s.parse()).collect::<std::result::Result<Vec<i32>,_>>()?;
                ensure!(values.len()==if native_rtti::dingo(id){3}else{2},"invalid entrance monster parameters");
                Some(values)
            }else{None},
            dendroid: dendroid::Parameters::load(pvf,id,&mob)?,
            heal: matches!(id, 500..=502 | 5003 | 50096).then(||underfoot::Heal::load(pvf)).transpose()?,
            white_levels: (id == 5003).then(|| mob.field("[level]")?.numbers()).transpose()?,
            horse: underfoot::Horse::load(pvf,id,&mob,|path|load_motion("[move motion]",0,Some(path)))?,
            magma: magma::Parameters::load(pvf,id,&mob,motion)?,
            statue:character_statue::Parameters::load(pvf,id,&mob)?,
            lord,
            dragon,
            zepplin,
            golem,
            doll_master,
            vapor: vapor::Parameters::load(pvf,id,&mob,motion)?,
            darksteel: darksteel::Parameters::load(pvf,id,&mob,motion)?,
            thief_chase: thief::parameters(id,&mob)?,
            overgrowth: overgrowth::Parameters::load(pvf,id,&mob,motion)?,
            succubus: mistylime::Class::load(id),
            braze: braze::Parameters::load(pvf,id,&mob,motion)?,
            ador: ador::Parameters::load(pvf,id,&mob,motion)?,
            naias: naias::Parameters::load(pvf,id,&mob)?,
            rune: rune::Parameters::load(pvf, id, &mob)?,
            piper: piper::Parameters::load(pvf, id, &mob)?,
            higher_spirit: higher_spirit::Parameters::load(id,&mob)?,
            illusion,
            nen_flower,
            lower_spirit: lower_spirit::Parameters::load(pvf,id,summoned,motion)?,
            spirit_death: lower_spirit::Death::load(pvf, id)?,
            minimum_image_rate: motion_scale::minimum_image_rate(&mob, id)?,
            doll: provocation_doll::Parameters::load(pvf,id,load_motion)?,
            native_appendages: native_appendages::Parameters::load(pvf,id, &mob, motion)?,
            motion_scale,
            hodor_boost: None,
            summon_skill: None,
            casillas,
            has_last_action,
            last_action,
            act_resources: act_resources.into_inner(),
            proc_action,
            seal,
            come_in,
            nugol,
            huntress,
            custom,
            szak_guard,
            escape_time,
            speech: speech::Lines::load(id, &mob)?,
            ai_sound: ai_sound::Sounds::load(&mob, id),
            layer_motions,
            action_files,
            drop_offset: Self::drop_offset(&mob, id)?,
            action,
            durability: mob.durability()?,
            facing: mob.facing()?,
            // 7ACFA0 → 7ABE80 仅在 CNAIMonster 构造时调用 +52C。之后由 ACT 覆盖实例。
            overhead_gauge: optional("[overhead gauge type]")? == Some(1),
            flying_mark: optional("[flying mark]")?.map(|n| n == 1),
            grabable: !native_rtti::ai_monster(id.into()) || optional("[is grabable]")?.unwrap_or(1) != 0,
            chandelier_hits: if native_rtti::ai_monster(id.into()) { mob.chandelier_hits()? } else { None },
            armor_rates: DamageEvent::armor_rates(&display.categories),
            physical_stuck_bonus: status.physical_stuck_bonus(level.into())?,
            // 904CA7 → 5130FA 从 MOB +3D8 取布尔值，不用怪物类别代替。
            hell_monster: optional("[hell monster]")?.unwrap_or_default() != 0,
            body,
            idle,
            attack_motion,
            native,
            native_aura: zealot::aura::Definition::load(pvf, id)?,
            walk,
            damage,
            sitting,
            jump_motion,
            reaction,
            down,
            width,
            movement_rate: rates.movement,
            attack_speed: rates.attack,
            sight: optional("[sight]")?,
            // 801EC9 在两种翼龙的 +194 更新中覆盖 +1F0，未改写物理 Z 坐标。
            floating_height: if matches!(id,50|51) {50} else {optional("[floating height]")?.unwrap_or_default()},
            damage_window: optional("[set damage check]")?.unwrap_or_default(),
            attack_kinds: kinds.into_inner(),
            keep_distance: optional("[keep distance]")?.filter(|&v| v != -1),
            out_of_targetting: optional("[out of targetting]")?.unwrap_or_default() != 0,
            delay: optional("[attack delay]")?,
            attacker: AttackerDamageProperties::base(
                MONSTER,
                level as i8,
                [params[1], params[3]],
                [params[7] as f32, params[9] as f32],
            ),
            defender,
            resistances,
            stuck_resistance: rates.stuck,
            piercing_resistance: mob
                .get("[piercing resistance]")
                .map(|_| mob.scaled("[piercing resistance]", level.into()))
                .transpose()?
                .unwrap_or_default(),
            hp,
            hp_attribute,
            apc_hp_rate: None,
            registered_hp: None,
            hp_regeneration,
            hp_regen_rate: mob.hp_regen_rate()?,
            mp: mp::Parameters::new(params[6], regeneration),
            display,
            weight: mob.scaled("[weight]", level.into())?,
            die_effect: mob.die_effect()?,
            skills,
        })
    }
    /// 可选动作缺省时维持主体可见，攻击动作只接受已装入的索引。
    fn motion(&self, state: State) -> &Motion {
        match state {
            State::Spirit(18)=>self.ador.as_ref().map(|p|&p.eat)
                .or_else(||self.lower_spirit.as_ref().map(|p|&p.eat)),
            State::Spirit(_)=>None,
            State::ComeIn => self.come_in.as_ref().map(|entry| &entry.motion),
            State::Moving => self.walk.as_ref(),
            State::Knockback(i) => self.damage[i].as_ref(),
            State::Held => self.damage[0].as_ref().or(self.damage[1].as_ref()),
            State::Damage | State::Down => self.down.as_ref(),
            State::Sitting => self.sitting.as_ref(),
            State::Jump(_) => self.jump_motion.as_deref(),
            State::Attack(i) => Some(&self.skills[i].motion),
            State::Custom(i @ 8..=11) if self.casillas.is_some()=>self.custom.get(&(i-7)),
            State::Custom(i)=>self.custom.get(&i),
            State::Ritual(Ritual::DrakeWait) => None,
            State::Ritual(r) => self.native.as_ref().and_then(|n| n.extra.get(&r.motion())) ,
            State::Waiting => None,
        }
        .unwrap_or(&self.idle)
    }
}

impl Battle {
    /// 复用旧房时已经没有存活目标。新房强制核对行号、模板、UID 与坐标。
    pub fn load(
        pvf: &Archive,
        catalog: &MapCatalog,
        room: &Room,
        reuse: bool,
        now: i32,
    ) -> Result<Self> {
        Self::load_with_equipment(pvf,catalog,room,reuse,now,None)
    }

    /// 仅有地图 APC 时才需要角色装备表，客户端复用已经安装的目录。
    pub fn load_with_equipment(pvf:&Archive,catalog:&MapCatalog,room:&Room,reuse:bool,now:i32,
        equipment:Option<&dnf_pvf::equipment::Catalog>)->Result<Self>{
        let mut monsters = vec![];
        let mut apcs = vec![];
        let mut hell_waves = HellWaves::default();
        let mut champion_rows = BTreeMap::new();
        let tower = if room.monster_difficulty.tower {
            let id = room.monster_difficulty.dungeon_index.context("missing tower dungeon")?;
            let script = dnf_pvf::town::dungeon::DungeonScript::load(pvf, id.into())?;
            Some(dnf_pvf::parameter::TowerEqualization::load(pvf, &script)?)
        } else { None };
        if !reuse && let MapInfo::Create(data) | MapInfo::Recreate(data) = &room.start.info {
            let rows = &catalog.maps[&GetMapIndex(room)].map.dungeon;
            for m in data.monsters.iter().filter(|m| m.prefix == 0 && crate::combat::is_mob_champion(m.monster_type)) {
                if let Some(row) = rows.placement(m.list_index)
                    && !row.monster_type.properties.is_empty() {
                    champion_rows.entry(m.list_index).or_insert_with(|| champion::declared(&row.monster_type.properties));
                }
            }
            let seal = |m: &MapMonster| -> Result<[i32; 3]> {
                let row = rows.special_passive_objects.get(usize::from(m.box_index))
                    .filter(|o| o.contents.iter().any(|c|
                        matches!(c, dnf_pvf::town::dungeon_map::SpecialObjectContent::HellParty(_))))
                    .context("missing hell party object")?;
                ensure!(data.hell_enabled == 1 && room.start.dungeon_flags != 0
                    && m.is_box_monster == 1, "unbound hell party member");
                Ok(row.position)
            };
            let event_script = room.monster_difficulty.dungeon_index.map(|id|
                dnf_pvf::town::dungeon::DungeonScript::load(pvf, id.into())).transpose()?;
            let mut cache = BTreeMap::new();
            let mut seen = std::collections::BTreeSet::new();
            if data.monsters.iter().any(MapMonster::is_apc){
                let random = catalog.random_apc_positions(GetMapIndex(room), &data.monsters)?;
                let loaded;
                let equipment=if let Some(c)=equipment{c}else{
                    loaded=dnf_pvf::equipment::Catalog::load_runtime(pvf)?;
                    &loaded
                };
                let values=dnf_pvf::monster::ai::OperatingValues::load(pvf)?;
                let rules=crate::character::equipment::EquipmentRules::load(pvf)?;
                let mut scripts=BTreeMap::new();
                for m in data.monsters.iter().filter(|m|m.is_apc()){
                    ensure!(seen.insert(m.monster_unique_id),"duplicate APC");
                    if let std::collections::btree_map::Entry::Vacant(slot)=scripts.entry(m.monster_index){
                        let path=relative("aicharacter/aicharacter.lst",catalog.apc_paths.get(&u32::from(m.monster_index)).context("unknown APC")?)?;
                        slot.insert(Arc::new(crate::ai_character::Scripts::load(pvf,&values,&path,room.monster_difficulty.difficulty)?));
                    }
                    let script = scripts[&m.monster_index].clone();
                    let mut actor = if m.prefix != 0 {
                        crate::global::object::CreateAICharacter(
                            pvf,
                            equipment,
                            &rules,
                            script,
                            m.clone(),
                            seal(m)?,
                            100,
                            now,
                            room.skill_mode(),
                        )
                    } else if m.list_index >= 64 {
                        let position = random[usize::from(m.list_index - 64)];
                        crate::global::object::CreateAICharacter(pvf, equipment, &rules, script, m.clone(), position, 100, now, room.skill_mode())
                    } else {
                        let row = rows
                            .ai_characters
                            .get(usize::from(m.list_index))
                            .context("unknown APC placement")?;
                        ensure!(
                            m.list_index < 64 && row.index == i32::from(m.monster_index),
                            "invalid APC spawn"
                        );
                        Apc::load(pvf, equipment, &rules, script, m.clone(), row, now, room.skill_mode())
                    }
                        .with_context(||format!("APC {}",m.monster_index))?;
                    if let Some(table) = &tower { actor.register_tower(table)?; }
                    actor.player.runtime.resources.surface = room.movement_surface();
                    actor.player.runtime.resources.statuses.room_seed = room.start.map_random_seed;
                    if m.prefix == 0 {
                        apcs.push(actor);
                    } else {
                        hell_waves.waiting.entry(m.prefix).or_default().1.push(actor);
                    }
                }
            }
            for m in data
                .monsters
                .iter()
                .filter(|m| !m.is_apc() && (m.is_box_monster == 0 || m.prefix != 0))
            {
                ensure!(seen.insert(m.monster_unique_id), "duplicate monster");
                let position = if m.prefix == 0 {
                    let event = m.monster_type == 0 && event_script.as_ref().is_some_and(|script|
                        script.basis_level == Some(i32::from(m.monster_level))
                        && crate::dungeon::event_monsters::declared(script, m.monster_index));
                    if m.list_index >= 100 {
                        ensure!(event, "undeclared event monster");
                        crate::dungeon::event_monsters::position(rows, m.list_index).context("unknown event position")?
                    } else {
                        let row = rows.placement(m.list_index).context("unknown map placement")?;
                        ensure!(row.index == i32::from(m.monster_index) || event, "invalid spawn");
                        row.position
                    }
                } else {
                    seal(m)?
                };
                let (position, entrance) = come_in::placement(m, position);
                let declared = if m.prefix == 0 { champion_rows.get(&m.list_index) } else { None };
                let properties = declared.map(Vec::as_slice).unwrap_or_default();
                let hostile = m.list_index >= 100 || rows.hostile(m.list_index);
                let team = rows.monster_team.get(usize::from(m.list_index)).copied()
                    .filter(|&v| m.prefix == 0 && v >= 0).map(u16::try_from).transpose()?
                    .unwrap_or(if hostile { 100 } else { 0 });
                let key = (m.monster_index, m.monster_level, m.monster_type, entrance, properties, tower.as_ref().map(|_| team));
                if let std::collections::btree_map::Entry::Vacant(slot) = cache.entry(key) {
                    let mut template = Template::load(
                            pvf,
                            &catalog.monster_resources.paths,
                            m,
                            &catalog.monster_tables,
                            &catalog.monster_resources,
                            if entrance || !properties.is_empty() {
                                Origin::Placement(room.monster_difficulty, room.start.map_random_seed, entrance, properties)
                            } else {
                                Origin::Map(room.monster_difficulty, room.start.map_random_seed)
                            },
                        )
                        .with_context(|| format!("MOB {key:?}"))?;
                    if let Some(table) = &tower {
                        template.register_tower(table, m.monster_level.into(), team, false);
                    }
                    slot.insert(Arc::new(template));
                }
                let data = cache[&key].clone();
                if m.prefix == 0 {
                    // 495482 普通摆放优先取 +210 的正高度。事件坐标和 16h 召唤各走自己的入口。
                    let mut position = position;
                    if data.zepplin.is_some() && m.list_index < 100 && data.floating_height > 0 {
                        position[2] = data.floating_height;
                    }
                    let mut monster = Monster::spawn(data, m.clone(), position, hostile, now)?;
                    // 495652…49569A 仅限这次地图安置的领主，不写共享怪物模板。
                    monster.dummy_boss = m.monster_type == 3
                        && catalog.maps[&GetMapIndex(room)].map.kind.as_deref() == Some("[dummy]");
                    // 495569…495579 → 43E3E0 保留 MAP 的队伍编号，非敌对对象未必与角色同队。
                    monster.set_initial_team(team);
                    match rows.monster_specific_ai.get(usize::from(m.list_index)) {
                        Some((kind, pos)) if kind == "[zone defence]" => {
                            monster.native_ai_mode.install_defence(pos[0]);
                        }
                        Some((kind, _)) if kind != "[normal]" => {}
                        _ => monster.prepare_normal_team(),
                    }
                    lower_spirit::notify(&mut monsters,monster.info.monster_index,true);
                    monsters.push(monster);
                } else {
                    hell_waves.waiting.entry(m.prefix).or_default().0.push((m.clone(), data));
                }
            }
        }
        let mut score = super::score::Score::default();
        crime_buffalo::register(&mut monsters);
        score.spawn(monsters.len()+apcs.iter().filter(|a|a.hostile()).count());
        // 494520 在同一个通知 29 行循环内区分 MOB/APC，原两类并不各自成批登记。
        let mut target_registry = targeting::Registry::default();
        if let MapInfo::Create(data) | MapInfo::Recreate(data) = &room.start.info {
            for row in &data.monsters {
                if let Some(m) = monsters.iter().find(|m|m.info.monster_unique_id == row.monster_unique_id) {
                    target_registry.register(crate::action::Key::Monster(m.identity()));
                } else if let Some(a) = apcs.iter().find(|a|a.info.monster_unique_id == row.monster_unique_id) {
                    target_registry.register(crate::action::Key::Character(a.identity()));
                }
            }
        }
        Ok(Self {
            champion_rows,
            consumed_objects: Vec::new(),
            retired_audio: Default::default(),
            darksteel_bgm:false,
            countdown:Default::default(),
            draw_changes:Default::default(),
            fireball_counters: Default::default(),
            fire_resistance_auras: Default::default(),
            fire_timers: Default::default(),
            target_registry,
            hell_waves,
            apcs,
            monsters,
            monster_difficulty: room.monster_difficulty,
            tower,
            summon_equalization: room.monster_difficulty.summon_equalization(pvf)?,
            registered_players: BTreeMap::new(),
            cage_origins: Vec::new(),
            summon_basis: room.monster_difficulty.basis,
            boss_room: room.monster_difficulty.boss_position == Some(room.start.position),
            room_seed: room.start.map_random_seed,
            aura_changes: Default::default(),
            creature_pulls: Default::default(),
            doll_aura_groups: Default::default(),
            roster: Default::default(),
            tables: catalog.monster_tables.clone(),
            monster_resources: catalog.monster_resources.clone(),
            // 决斗场没有 DGN 基准等级，不能把空值传给怪物能力表。
            gauge_reference_hp: if room.monster_difficulty.basis == 0 {
                0
            } else {
                catalog.monster_tables.row(0, room.monster_difficulty.basis)?[5]
            },
            target_hit: None,
            immediate_attacks: Default::default(),
            map_targets:Vec::new(),
            map_actors:Vec::new(),
            equipment_hits: Vec::new(),
            summons: Default::default(),
            score,
            effects: Vec::new(),
            death_effects: Vec::new(),
            rules: DamageRules::load(pvf)?,
            hits: Vec::new(),
            received_hits: 0,
            received_object_hits: 0,
            winds: Default::default(),
            condition_clock: now,
        })
    }
    /// 地图行等待频道确认。51C2F0 还检查场上仍存活的敌对召唤，倒计时物件自身不挡门。
    pub fn open(&self) -> bool {
        !self.hell_waves.blocks_gate()
            && self
                .monsters
                .iter()
                .all(|m| {
                    !m.hostile || m.acknowledged
                        || (!m.is_map_monster() && m.hp <= 0
                            && (m.source().is_none() || m.source() != self.hell_waves.source))
                })
            && self.apcs.iter().all(|a| !a.hostile() || a.acknowledged)
    }
    /// 493D30 绑定的实例在物件释放时才安装 AI、动画时钟和房主控制权。
    pub fn release_box_monster(
        &mut self,
        pvf: &Archive,
        room: &Room,
        m: MapMonster,
        point: [i32; 3],
        now: i32,
    ) -> Result<()> {
        ensure!(
            m.is_box_monster == 1
                && !self
                    .monsters
                    .iter()
                    .any(|o| o.info.monster_unique_id == m.monster_unique_id),
            "invalid conditional monster"
        );
        let template = Template::load(
            pvf,
            &self.monster_resources.paths,
            &m,
            &self.tables,
            &self.monster_resources,
            Origin::Placement(room.monster_difficulty, room.start.map_random_seed, false,
                self.champion_rows.get(&m.list_index).map(Vec::as_slice).unwrap_or_default()),
        )?;
        self.install_map_monster(template, m, point, now)
    }

    /// B28BAC…B28CFC 按通知 91 的实际等级、种类和 UID 入场。精英种子取模板、出生点和序号之和。
    pub(super) fn spawn_war_monster(
        &mut self, pvf:&Archive, dungeon:u16, row:dnf_protocol::warroom::Spawn,
        index:u16, point:[i32;3], now:i32,
    ) -> Result<()> {
        ensure!(self.monster_difficulty.dungeon_index==Some(dungeon), "wrong war dungeon");
        ensure!(!self.monsters.iter().any(|m|m.info.monster_unique_id==row.uid),"duplicate war monster");
        let info = MapMonster {
            prefix:0, list_index:row.sequence, monster_unique_id:row.uid, monster_index:index,
            monster_level:row.level, monster_type:row.kind, is_box_monster:0, box_index:0,
        };
        let seed=u32::from(index)+u32::from(row.position)+u32::from(row.sequence);
        let data=Template::load(pvf,&self.monster_resources.paths,&info,&self.tables,
            &self.monster_resources,Origin::Map(self.monster_difficulty,seed))?;
        // B28C44…B28C64 只拷贝前两列。第三个坐标来自实例 +210，不是 MAP 位置行的末列。
        let position = [point[0], point[1], data.floating_height];
        self.install_map_monster(data,info,position,now)
    }

    /// 动态到场的地图怪物共用队伍修正、控制权和活动目标登记。
    fn install_map_monster(&mut self, mut template:Template, m:MapMonster, point:[i32;3], now:i32)->Result<()> {
        if let Some(table) = &self.tower {
            template.register_tower(table, m.monster_level.into(), 100, false);
        }
        let mut monster = Monster::spawn(Arc::new(template), m, point, true, now)?;
        let extra = self
            .roster
            .members
            .iter()
            .flatten()
            .count()
            .saturating_sub(1) as i32;
        monster.apply_map_party(extra);
        monster.set_master(Some(self.roster.host), now);
        self.check_spawn_after_boss(&mut monster)?;
        self.target_registry.register(crate::action::Key::Monster(monster.identity()));
        self.register_darksteel_monster(&mut monster);
        lower_spirit::notify(&mut self.monsters,monster.info.monster_index,true);
        self.monsters.push(monster);
        self.score.spawn(1);
        Ok(())
    }
    /// 逐目标推进动作及伤害，首次越过零 HP 时向控制端返回一次死亡记录。
    pub fn update(
        &mut self,
        player: &mut PlayerCharacter,
        map: &CNRDMap,
        now: i32,
        others: &[&PlayerCharacter],
    ) -> Result<Vec<(MapMonster, u16)>> {
        self.update_with_objects(player, map, now, others, None)
    }

    /// 地图对象与角色、怪物的被动对象共同参与世界移除通知。
    pub fn update_with_objects(
        &mut self,
        player: &mut PlayerCharacter,
        map: &CNRDMap,
        now: i32,
        others: &[&PlayerCharacter],
        mut objects: Option<&mut ObjectWorld>,
    ) -> Result<Vec<(MapMonster, u16)>> {
        self.consumed_objects.clear();
        self.prepare_smasher_monster(player)?;
        if self.tower.is_some() || self.summon_equalization.is_some() {
            for p in std::iter::once(&*player).chain(others.iter().copied()) {
                self.register_player_level(p);
            }
        }
        // 换房、自然到期或其它命中已经注销目标时，迟到的 17h 不得消费复用的编号。
        if !self.summons.eraser_targets.is_empty() {
            self.summons.eraser_targets.retain(|&(_, id, instance)| {
                std::iter::once(&player.objects)
                    .chain(others.iter().map(|p| &p.objects))
                    .chain(objects.as_deref())
                    .chain(self.apcs.iter().map(|a| &a.player.objects))
                    .chain(self.monsters.iter().map(|m| &m.objects))
                    .any(|w| w.instances.iter().any(|o| !o.dead && o.peer_id == Some(id) && o.id == instance))
            });
        }
        self.register_darksteel_scene();
        let score_start=self.score.pending.len();
        self.score.tick(now);
        if self.score.pending.len()!=score_start && player.mage_chasers_enabled(){
            player.chaser_score(self.score.combo_counts()[0],&self.score.pending[score_start..])?;
        }
        self.equipment_hits.clear();
        self.death_effects.clear();
        self.retire_summons(player, others);
        if !self.summons.registered_lords {
            self.register_lords(player, now)?;
        }
        self.distribute(player, others, now);
        // 4A9980 的来源可能因本轮重新分配或上轮死亡退出而改变。
        for m in &mut self.monsters {
            m.sync_projectile_control(&self.roster);
        }
        // B18A80 先执行 B48E50 的到期通知，再进入本帧对象更新；局部暂停不停止全局队列。
        self.dispatch_native_notifications(player,!others.is_empty(),now)?;
        self.advance_thrown(player, others, map, now)?;
        self.sync_body_hits(player,!others.is_empty(),now)?;
        self.display_desperado_scene(player,objects.as_deref_mut(),now)?;
        // 门的 TIL 和场景物件已安装，先校正控制对象，再让 AI、碰撞和 04 使用同一位置。
        for m in &mut self.monsters {
            // 在建立 AI 快照之前统一更新队伍，控制端与回放端均据此核对命中。
            m.advance_ai_team(now);
            if m.active() && m.master() == Some(self.roster.local) && m.control.check_position {
                m.control.check_position = false;
                m.resolve_blocked_position(map);
            }
        }
        self.advance_piper_teams(player, others, now);
        self.advance_buffalo(now)?;
        self.advance_summoner_support(player,others,now)?;
        self.refresh_player_guards(player,others)?;
        self.advance_wind(player, map, now);
        self.install_native_targets(player,others)?;
        self.advance_runes(player, map, now, !others.is_empty())?;
        self.dispatch_alerts(player, others, now)?;
        self.prepare_ai_events(player, others, now)?;
        self.resolve_controlled_areas(player, now, !others.is_empty())?;
        self.advance_brawler_venom(player,others,now)?;
        self.advance_dual_hit(player, now, !others.is_empty())?;
        let player_object_count = player.objects.instances.len();
        let seat = self
            .roster
            .members
            .iter()
            .position(|a| *a == Some(self.roster.local))
            .context("missing battle seat")? as u8;
        self.resolve_ordered_monster_contacts(player, others, seat, now)?;
        for i in 0..self.monsters.len() {
            let (before, rest) = self.monsters.split_at_mut(i);
            let (m, after) = rest.split_first_mut().unwrap();
            if !m.active() && !m.lord_copy() {
                ProcAnimation(&mut m.animation, now)?;
                continue;
            }
            let controller = m.master() == Some(self.roster.local);
            if matches!(m.info.monster_index,902|904) && matches!(m.state,State::Attack(_)) {
                m.refresh_contract_attack(std::iter::once(&*player).chain(others.iter().copied()));
            }
            m.advance_script_armor(now, controller)?;
            m.advance_counter();
            m.warp_timers(now);
            let mut party = PartyFrame {
                map_targets: &self.map_targets,
                controller,
                others,
                seat,
                winds: &mut self.winds,
                summons: &mut self.summons,
                before,
                after,
                monster_hit: None,
                player_object_count,
                projectile_count: 0,
                target_hit: &mut self.target_hit,
                equipment_hits: &mut self.equipment_hits,
                hits: &mut self.hits,
                score: &mut self.score,
            };
            if m.lord_copy() {
                ProcAnimation(&mut m.animation, now)?;
                if !m.objects.instances.is_empty() {
                    m.advance_projectiles(player, &mut party, map, now)?;
                }
                continue;
            }
            if controller {
                m.take_control(now)?;
                if m.info.monster_index==904 {m.measure_spirits(&party);}
                if m.control.pending_sweep.is_some() {
                    m.finish_sweep()?;
                }
                m.check_lifetime(now)?;
                m.check_fighting_spirit_lifetime(now)?;
            }
            m.advance_healing(player,now)?;
            m.advance_equipment(now, controller)?;
            // 5D6810 的受体发射器随附加对象存在，不要求同时携带攻击力变化。
            if !m.changes.is_empty() || m.act_attributes.is_some() {
                m.advance_attack_power(&mut player.particles,now)?;
            }
            if m.robotics.is_some() && m.hp>0 {m.robotics_graphics(&mut player.particles,now)?;}
            m.advance_magma(player,controller,now)?;
            if m.leader.is_some() { m.advance_leader_effects(player, others, &self.apcs, controller, now)?; }
            m.apply_wisp_warp(map);
            if m.piper.is_some() {m.piper_update(player,map,self.summon_basis,controller,now)?;}
            if m.data.lower_spirit.is_some() {m.advance_wisp_light(player,&mut party,&self.apcs,objects.as_deref(),now)?;}
            if controller && m.bones.is_some() {m.start_tiger_cast(player,others,now)?;}
            if m.piper.is_some() {m.advance_rat_rush(player,&mut party,&mut self.apcs,&self.rules,&mut self.effects,now)?;}
            m.advance(player, map, &self.rules, now, &mut self.effects, &mut party, &mut self.apcs)?;
            if m.zepplin.is_some() { m.finish_zepplin(player, controller, now)?; }
            m.advance_script_cooltimes(now);
            if m.piper.is_some() { m.piper_resume(map, self.summon_basis, controller, now)?; }
            if m.bones.is_some() {
                m.finish_tiger_cast(&mut party,map,self.summon_basis,now)?;
                m.advance_beast(&party,&mut player.particles,now)?;
            }
            if m.knight.is_some() {
                if controller {
                    m.finish_soldier_defense(now)?;
                }
                m.sync_soldier_effects(player, now)?;
            }
            m.apply_wisp_warp(map);
            m.hold_modifier(player);
            if m.starfish_actor() {m.starfish_blind(player)?;}
            m.create_reflections(player, seat, now, !others.is_empty(), party.summons)?;
            if m.data.doll.is_some() && let Some(effect)=m.recall_doll(player)? && !others.is_empty() {
                party.summons.created.push(effect.message());
            }
            m.advance_doll(controller,m.source().is_some_and(|id|m.vapor.scene.iter().any(|c|c.network==Some(id))),now)?;
            m.advance_overgrowth_gates();
            if m.tree.is_some() || m.garden.pending() {
                m.flush_jungle(player,&mut party,map,now,&self.monster_resources.feedback)?;
            }
            // 83878A 只在首次进入出血目标反应时播放 4C3370 的跟随图形。
            if m.zombie.as_mut().is_some_and(|z| std::mem::take(&mut z.command)) {
                let (owner, pos, height) = (m.identity(), m.position(), m.hit_height());
                self.monster_resources.feedback.play(false, &mut m.objects, owner, pos, height,
                    m.data.floating_height, [0; 2], now)?;
            }
            m.flush_resurrection(player, &mut party)?;
            if m.info.monster_index == 5002 && m.pending_get_up.is_some() {
                m.black_lugaru_counter(player, &party, &self.apcs, now)?;
            }
            let shavante_get_up=m.shavante.is_some() && m.pending_get_up.is_some() && m.state==State::Sitting;
            m.flush_get_up(player, &mut party, now)?;
            if shavante_get_up {m.shavante_get_up(player,&party,&self.apcs,now)?;}
            if m.huntress.is_some() {m.advance_huntress(player,&mut party,&self.apcs,&self.rules,&mut self.effects,now)?;}
            if m.thief.is_some() {m.advance_thief(player, &party, &self.apcs, now)?;}
            if m.warrior.is_some() {m.advance_warrior(player,&party,&self.apcs,now)?;}
            if m.data.downed_attack.is_some() {m.advance_downed_attack(player,&party,&self.apcs,now)?;}
            if m.hunter.is_some() {
                m.sync_hunter_armor(player, now)?;
            }
            m.update_burrow_attacks();
            m.advance_ambient_sound(now);
            m.advance_ai_sound();
            m.advance_aura(player, &mut self.apcs, now)?;
            if m.native.hall.is_some() {
                m.finish_city_hall_frame(now);
            }
            player.check_landing(m.identity(), m.position(), m.landed_after_bounce(), now)?;
            if m.active() && !m.acknowledged && m.hp > 0 {
                for a in &mut self.apcs {
                    if !a.acknowledged
                        && !a.unsummoning()
                        && IsMyControlObject(&a.player.runtime)
                        && !a.player.runtime.hp.dead
                        && m.enemy_of_character(&a.player, a.team)
                    {
                        let hp = a.player.runtime.hp.value;
                        if m.attacked(&mut a.player,&self.rules,now,&mut self.effects,&mut party)? {
                            a.monster_event(m, hp, false, now)?;
                        }
                        if m.hp==0{break;}
                    }
                }
            }
            for sound in m.native.sounds.drain(..) {
                player.runtime.resources.play(sound);
            }
            m.play_frame_sounds(player);
            let quake=m.reinforcement.as_mut().is_some_and(|r|std::mem::take(&mut r.quake));
            let projectiles = party.projectile_count;
            let call_soldiers = m.call_soldiers(controller);
            let legion_order = m.legion_order(player, &party, &self.apcs);
            let formation = controller && m.formation_due(now);
            for packet in party.monster_hit.take().into_iter().flatten() {
                if self.monster_hit(player, self.roster.local, &packet, now)? && !others.is_empty() {
                    self.hits.push(packet);
                }
            }
            if projectiles != 0 {
                self.resolve_projectiles(i, projectiles, player, now, !others.is_empty())?;
            }
            if self.monsters[i].info.monster_index==902 {
                self.monsters[i].publish_followup_range(player,&mut self.summons,seat,!others.is_empty(),now,true)?;
            }
            if controller && self.monsters[i].info.monster_index==904 {self.resolve_king_skill(i,now)?;}
            if controller && !self.monsters[i].attack_motion.spirit_contacts.is_empty() {
                self.monsters[i].publish_spirit_explosions(player,&mut self.summons,seat,!others.is_empty(),now)?;
            }
            if call_soldiers { self.wake_other_soldiers(i, now); }
            if formation {
                self.order_formation(i, map, now)?;
            }
            if let Some((target, x)) = legion_order {
                self.order_legion(target, x, now)?;
            }
            if self.monsters[i].nugol.is_some(){self.resolve_nugol(i,now,controller)?;}
            if self.monsters[i].starfish_actor() { self.resolve_starfish(i, player, now, controller)?; }
            if self.monsters[i].white.is_some() { self.resolve_white_healing(i, now)?; }
            if self.monsters[i].info.monster_index==1033 {self.expensive_toy_buff(i);}
            if !self.monsters[i].objects.erasers.is_empty() {
                self.resolve_erasers(i, player, others, objects.as_deref_mut(), now)?;
            }
            if !self.monsters[i].native.fire_pending.is_empty() { self.resolve_timed_fire(i,now,!others.is_empty()); }
            if self.monsters[i].bones.is_some() {self.order_shavante(i,controller,now)?;}
            if self.monsters[i].avalanche.is_some() {
                self.monsters[i].resolve_avalanche(controller, self.roster.members.iter().flatten().count(), player);
            }
            if self.monsters[i].sorceress.is_some() {
                self.resolve_sorceress(i, player, others, map, now)?;
            }
            if self.monsters[i].rebirth.as_ref().is_some_and(|r| r.ignite) {
                self.resolve_rebirth_blast(i, player, seat, !others.is_empty(), now)?;
            }
            if let Some(x) = self.monsters[i].native_ai_mode.island_command.take() {
                self.island_command(i, x, now)?;
            }
            if quake {self.ground_attack(i,player,others,now)?;}
            self.resolve_native_monster_contacts(player,now,!others.is_empty())?;
            self.resolve_native_target_commands(player,map,now)?;
        }
        // 878094 可在本帧选槽时改队，同帧客户端角色判交前也要同步。
        if self.roster.separate_teams || self.monsters.iter().any(|m|matches!(m.info.monster_index,1077|1078|1096)) {
            self.advance_piper_teams(player,others,now);
        }
        self.consume_ador_decoys(player,others,now)?;
        self.advance_fireball_counters(player,now)?;
        self.advance_fire_resistance_auras(player,others,map,now)?;
        self.advance_zealot_auras(now)?;
        self.advance_monster_auras(player,others,now)?;
        self.advance_doll_auras(player,others,map,now)?;
        self.advance_damage_deals(player,now)?;
        self.advance_darksteel_weight(player,others,now)?;
        self.attack_eraser_targets(player,!others.is_empty())?;
        self.attack_grabbing_legs(player,!others.is_empty())?;
        self.attack_player_guards(player,!others.is_empty(),now)?;
        self.refresh_player_guards(player,others)?;
        self.resolve_cages(player,others,map,now)?;
        player.objects.finish_area_hits();
        for a in &mut self.apcs {
            if IsMyControlObject(&a.player.runtime) {
                a.player.objects.finish_area_hits();
            }
        }
        for i in 0..self.monsters.len() {
            if self.monsters[i].lotus.is_some() {
                self.monsters[i].emit_lotus_smoke(player, now);
                if !self.monsters[i].native.mind.is_empty() { self.resolve_lotus_mind(i, player, now)?; }
            }
        }
        // 75DCA9 在状态四已装入之后调用 4FAF50，不能再依照近身攻击框命中一次。
        self.resolve_smasher(player, None, !others.is_empty(), now)?;
        self.resolve_disenchant(player)?;
        self.dispatch_commands(player,now);
        // 注销回调需要最终生命、脚本和网络身份，先推进死亡时钟再收集频道报告。
        for m in self.monsters.iter_mut().filter(|m| m.proc_action.is_some() && m.hp<=0) {
            m.advance_death(now, &mut self.death_effects);
        }
        self.advance_proc_actions(player, others, now)?;
        self.resolve_act_targets(player,map,now)?;
        let mut deaths = vec![];
        // 队员可以比队长更早结束倒地。收到队长的 38 后再发送无击杀者的 42。
        let pending_captain = self.monsters.iter().any(|m| {
            crime_buffalo::general(m.info.monster_index) && m.hp == 0 && !m.acknowledged
        });
        for m in &mut self.monsters {
            m.advance_death(now, &mut self.death_effects);
            // 7D2B94 由入态而非下一轮思考触发。本帧排在后面的攻击者也可能使它死亡。
            if m.casillas.is_some() && m.master()==Some(self.roster.local) && !m.acknowledged {
                m.sword_rain(player,&mut self.summons,seat,!others.is_empty(),now)?;
            }
            m.update_armor(now);
            if let Some(killer) = m.overkill.take()
                && m.is_map_monster()
            {
                let start=self.score.pending.len();
                self.score.add(killer, 3, 1);
                if player.mage_chasers_enabled(){
                    player.chaser_score(self.score.combo_counts()[0],&self.score.pending[start..])?;
                }
            }
            // killer 只在控制端实际扣到零时写入。若同批收包中 13 后紧跟 06，仍需提交已发生的击杀。
            if m.is_map_monster()
                && !m.acknowledged
                && (m.death_ready() || m.act_destroyed)
                && !(pending_captain && m.data.escape_time.is_some() && m.killer == Some(u16::MAX))
                && let Some(killer) = m.killer.take()
            {
                deaths.push((m.info.clone(), killer));
            }
        }
        self.luis_departures(player,others,seat,now)?;
        self.finish_summons()?;
        self.advance_apcs(player,others,map,now,&mut deaths)?;
        // APC 也会在本次更新中投出爆弹。本帧先登记 13h，下一次油迹更新才发布地火及注销。
        self.attack_explosive_oils(player, others, !others.is_empty())?;
        self.resolve_apc_native_monster_contacts(player,others,now)?;
        self.resolve_apc_target_commands(player, map, now)?;
        self.dispatch_alerts(player, others, now)?;
        self.finish_dragons(now)?;
        self.finish_doll_masters(player,now)?;
        self.update_conditions(now);
        Ok(deaths)
    }
}

struct MonsterHit<'a> {
    object: Option<usize>,
    immediate: Option<&'a dnf_protocol::peer::StatusObjectPacket>,
    attacker: [u16; 2],
    attack: AttackInfo,
    hit: Contact,
    now: i32,
    controller: bool,
    seed: u32,
}

/// 4C1660 的距离取攻击物，5E08E4 的反击坐标沿 +2B8 回到其真实所有者。
struct StrikeOrigin {
    object: [i32; 3],
    owner: [i32; 3],
}
impl From<[i32; 3]> for StrikeOrigin {
    /// 怪物本体的碰撞与被反击位置一致。
    fn from(object: [i32; 3]) -> Self { Self { object, owner: object } }
}

struct Contact {
    bounds: CollisionBox,
    direction: MovementDirection,
    facing: MovementDirection,
    custom: Option<&'static str>,
}
impl Contact {
    /// 4FBCE0 斩击用攻击者朝向的反向，其余类型用受击方向，取碰撞时的接触点。
    fn effect(&self, attack: &AttackInfo, y: i32, player: &mut PlayerCharacter) -> HitEffect {
        self.effect_with_clock(attack, y, &player.runtime.damage)
    }

    /// 4FBCE0 临时受击框和真实命中共用显示逻辑。时钟指针按值取，继续使用原随机源。
    fn effect_with_clock(&self, attack: &AttackInfo, y: i32, damage: &crate::character::damage::DamageRuntime) -> HitEffect {
        let direction = if attack.hit_attack_type == 1 {
            GetOppositeDirection(self.facing)
        } else {
            self.direction
        };
        let mut clock = damage.clock;
        let large =
            next_time_random(None, &mut damage.random.borrow_mut(), &mut clock) & 1 == 0;
        HitEffect::normal(attack, self.bounds, y, direction, self.custom, large)
    }
}

/// 统一将主体和物件朝向转换为受击请求的方向类型。
fn facing(right: bool) -> MovementDirection {
    if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    }
}

impl Monster {
    /// 503E40…503EDF。清场和空中死亡共用 +5C8 的领主判据，非空末动作优先于倒地资源。
    fn boss_falls_on_death(&self) -> bool {
        (self.info.monster_index == 0 || !self.data.has_last_action)
            && crate::global::object::IsBoss(self.info.monster_type)
            && self.data.down.is_some()
            && !self.dummy_boss
    }

    /// 通知 29 和 16 共用 MOB 参数、初始动画、命中历史及控制时钟。
    fn spawn(
        data: Arc<Template>,
        info: MapMonster,
        position: [i32; 3],
        hostile: bool,
        now: i32,
    ) -> Result<Self> {
        let state = if data.come_in.is_some() { State::ComeIn } else { State::Waiting };
        let animation = CreateAnimation(data.motion(state).clip.clone(), now)?;
        let mut monster = Self {
            training: None,
            tree: data.dendroid.as_deref().map(dendroid::Instance::new),
            garden: Default::default(),
            cold: data.cold.as_ref().map(|_|Box::default()),
            palm_flight:None,
            throw_rebound:None,
            throw_wall:false,
            hakudo: data.hakudo.as_ref().map(|_|Box::default()),
            rebirth: rebirth_zealot::Instance::new(&data, now),
            leader: data.leader.as_ref().map(|_| Box::new(rebirth_leader::Instance::new(now))),
            nen_guard: false,
            ice_wall: false,
            nugol: data.nugol.as_ref().map(|_|Box::default()),
            huntress_scream: false,
            huntress: data.huntress.as_ref().map(|_|Box::default()),
            starfish: Default::default(),
            white: data.white_levels.map(|_| Box::new(lugaru::White::new())),
            healing_particle: None,
            hold_warp: data.attack_motion.hold_warp.as_ref().map(|_| Box::default()),
            script_armor: None,
            counter_enabled: vec![false; data.counters.len()],
            thief_chase: None,
            thief: thief::Instance::new(info.monster_index, now),
            target_order: Default::default(),
            targeting: data.targeting.score.clone(),
            champion_contacts: Default::default(),
            resurrection_protected: false,
            victim_protected: false,
            buffalo: crime_buffalo::Instance::new(info.monster_index, now),
            resurrected: false,
            pending_blast: None,
            pending_get_up: None,
            native_appendages: None,
            contract_support:None,
            fighting_spirit:None,
            pending_body_frames: Vec::new(),
            native_multipliers: BTreeMap::new(),
            notification_events: Default::default(),
            removed_equipment: Default::default(),
            temporary_equipment: Default::default(),
            equipment_motion: None,
            enchantments: Vec::new(),
            avalanche: data.avalanche.as_ref().map(|_| Box::default()),
            warrior: data.attack_motion.bantu.as_ref().map(|_|Box::new(ridge::Warrior::new(now))),
            shavante: matches!(info.monster_index, 1017 | 50086).then(Box::default),
            bones: data.looger.as_ref().map(|_|Box::default()),
            sorceress: data.sorceress.as_ref().map(|_| Box::default()),
            vilmark: data.vilmark.as_ref().map(|_| Box::default()),
            rx78: None,
            air_machine: None,
            lantern_runner: None,
            illusion_duration: None,
            nen_flower: None,
            illusion_rank: 0,
            knight: None,
            magma: Default::default(),
            installed_attack: None,
            wake:None,
            statue_repeat: data.statue.as_ref().and_then(|p| p.repeat_timer()),
            lord: data.lord.as_ref().map(|_|Box::default()),
            dragon: data.dragon.as_ref().map(|_|Box::default()),
            zepplin: data.zepplin.as_ref().map(|_|Box::default()),
            golem: data.golem.as_ref().map(|_|Box::default()),
            doll_master: data.doll_master.as_ref().map(|_| Box::default()),
            reinforcement: data.entrance_pair.as_ref().map(|_|Box::new(underfoot::Reinforcement::new(now))),
            recovery: Vec::new(),
            rider: data.horse.as_ref().map(|_|Box::new(underfoot::Rider::new(now))),
            hunter: data.hunter.as_ref().map(|_|Box::new(hunter::Instance::new(now))),
            zombie: native_rtti::zombie(info.monster_index).then(Box::default),
            vapor: Default::default(),
            overgrowth: Default::default(),
            darksteel: Default::default(),
            native_ai_mode: Default::default(),
            flower: Default::default(),
            azuriness: Default::default(),
            braze: Default::default(),
            ador: Default::default(),
            naias_clock: Default::default(),
            rune: data.rune.as_ref().map(|_| Box::default()),
            piper: data.piper.as_ref().map(|_| Box::default()),
            kane_aura: None,
            doll: Default::default(),
            entrance_object: None,
            attached: Vec::new(),
            next_attachment: 0,
            sound_frames: Vec::new(),
            order: None,
            commands: None,
            trigger_overrides: Default::default(),
            action_files: Default::default(),
            changed_motion: None,
            facing: data.facing,
            hp: data.durability.initial(data.hp),
            mp: crate::combat::mp::MpState::initialized(data.mp.maximum),
            regeneration: Default::default(),
            target_regeneration: None,
            selected_regeneration: None,
            statuses: None,
            changes: Vec::new(),
            robotics:None,
            aura_changes: Vec::new(),
            act_attributes: None,
            held: None,
            wave_held: None,
            suction: None,
            attack_motion: Default::default(),
            drake: drake::Instance::install(&data, now),
            reaction: reaction::Reaction::new(&data.reaction),
            sight: data.sight,
            warlike: data.targeting.warlike,
            attack_timers: data.skills.iter().map(AttackTimer::new).collect(),
            body_height: data.body.initial_height(info.monster_index),
            guard_height: data.body.guard_state(),
            passage: Default::default(),
            info,
            summon: None,
            data: data.clone(),
            animation,
            state,
            // 4A927F → 522430 的初始方向为 1；地图摆放只写坐标，静止时保留。
            right: data.initial_direction(),
            hostile,
            team: if hostile { 100 } else { 0 },
            pending_ai_team: None,
            acknowledged: false,
            act_destroyed: false,
            death: None,
            desperado: None,
            dummy_boss: false,
            contact: None,
            objects: ObjectWorld::default(),
            object_particles: None,
            position: position.map(|v| v as f32),
            walking_velocity: [0.; 2],
            field: Default::default(),
            awake: false,
            consumed: false,
            grass_history: Default::default(),
            dynamic_display: None,
            fixed_origin: None,
            aura: None,
            act_effects: Default::default(),
            thrown: vec![false;data.motion(state).creations.len()],
            native_summons: Vec::new(),
            act_summons: Vec::new(),
            proc_action: data.proc_action.as_deref().map(|d| proc_action::Execution::new(d, now).map(Box::new)).transpose()?,
            act_movement: data.motion(state).movement.as_deref()
                .map(|p| Box::new(act::Movement::new(p, now))),
            act_vertical: None,
            grab_disabled: bool::default(),
            chandelier: data.chandelier_hits.map(|_| chandelier::Support::Seeking),
            chandelier_switches: Default::default(),
            act_color: None,
            column_hit:None,
            next_attack: now,
            outline: Default::default(),
            armor: None,
            created: now,
            // 7ABED7 → 544C90 创建时启动两个时钟，首次到期前仅执行空目标搜索。
            next_think: now.wrapping_add(data.action.as_ref().map_or(0, |a| a.term)),
            next_destination: now.wrapping_add(data.action.as_ref().map_or(0, |a| a.destination_term)),
            destination_mode: None,
            ai_events: events::Events::new(data.damage_window, now),
            route: apc::movement::Route::new(now),

            bell: None,
            native: Default::default(),
            condition: None,
            speech_visible: false,
            speech: speech::Queue::default(),
            ai_sound: Default::default(),
            condition_rates: Vec::new(),
            condition_warlike: 0,
            lotus_chance: None,
            lotus: data.attack_motion.lotus.map(|_|lotus::Instance::new(now)),
            publish_condition: false,
            last: None,
            skill: 0,
            killer: None,
            overkill: None,
            state_changed: true,
            #[cfg(test)]
            audit_attack_entries: None,
            #[cfg(test)]
            audit_replaced_entries: BTreeMap::new(),
            #[cfg(test)]
            audit_object_hits: None,
            casillas: None,
            summoner_support: None,
            sync: Default::default(),
            control: Default::default(),
        };
        crate::global::state::SetGrabable(&mut monster.grab_disabled, data.grabable);
        if state == State::ComeIn {
            monster.prepare_entrance(now)?;
        }
        if monster.zepplin.is_some() { monster.init_zepplin(now)?; }
        monster.init_knight(now)?;
        if monster.lotus.is_some() { monster.init_lotus(now)?; }
        if monster.lord.is_some() {
            monster.init_lord(now)?;
        }
        monster.init_vilmark(now)?;
        monster.init_rune();
        monster.objects.install_native_monster(monster.identity(),monster.info.monster_index.into(),monster.info.monster_type,true);
        if monster.nugol.is_some() { monster.init_nugol(now)?; }
        monster.init_starfish(now)?;
        monster.init_native_appendages(now)?;
        monster.init_cosmofiend_feedback();
        monster.init_ador(now)?;
        monster.init_lower_spirit();
        monster.install_constructor_sounds(now);
        if monster.doll_master.is_some(){monster.native.sound_groups.push((0x4d5c,Some("DOLL_FLOAT_LOOP")));}
        if monster.hall().is_some() {
            // 87475C、8742C0 设置市政厅本体队伍，874488 在召唤时读取。
            monster.team = 101;
            monster.native.hall = Some(Box::new(city_hall::Instance::new(now)));
        }
        monster.script_armor = monster.data.script_armor.as_deref().map(|p| script_armor::Instance::new(p, monster.max_hp(), now));
        monster.set_initial_team(monster.team());
        if monster.cold.is_some() {monster.init_cold(now)?;}
        monster.start_commands(now);
        monster.action_trigger(crate::action::Event::Enter,now);
        Ok(monster)
    }

    /// 5C6703 从实际 MOB 模板读取 [hell monster]，不查当前房间的深渊模式。
    pub(crate) fn hell_monster(&self) -> bool {
        self.data.hell_monster
    }

    /// 907086 → 511B43 → 501790。怪物只在模板值等于 1 时显示头顶生命槽。
    pub fn shows_overhead_gauge(&self) -> bool {
        self.data.overhead_gauge && self.visible()
    }

    /// 501486…5014BE 先看声明存在位；缺省时只看悬浮高度，动作跳起不增加标记。
    pub fn shows_flying_monster_mark(&self) -> bool {
        self.visible() && self.data.flying_mark.unwrap_or_else(|| {
            self.is_map_monster()
                && (self.on_chandelier() || self.data.floating_height > 0)
                && !(native_rtti::spectress(self.info.monster_index) && self.camouflaged())
        })
    }

    /// 固定类的零移速单位仍可声明移动动作，不能以受击框宽度将 MAP 锚点推回可行走区域。
    fn fixed_position(&self) -> bool {
        // 81E7C0、81E7E0 只在增援位置查询期间临时开放，不能校正或移动巢穴本体。
        self.lotus.is_some()
            || self.on_chandelier()
            || nonblocking_monster(self.info.monster_index)
            || self.fixed_origin.is_some()
            || self.data.movement_rate == 0
                && crate::global::object::IsFixture(&self.display().categories)
    }

    /// HUD、对等包和死亡时钟都使用同一个最终最大生命值。
    pub fn max_hp(&self) -> i32 {
        self.equipment_value(stat::HP_MAX, self.data.hp).max(1)
    }

    /// 只读展示资料，实例 HP 与控制权始终归实际对象所有。
    pub fn display(&self) -> &MonsterDisplay {
        self.dynamic_display.as_deref().unwrap_or(&self.data.display)
    }

    /// 4CBE14 取待机主体首帧测量身高，不随当前动作和装备图层变化。
    pub fn idle_body(&self) -> &str {
        &self.data.idle.body
    }

    /// 470DA0、45E4C0 仅改变怪物主体与穿戴动作，不影响独立特效和投射物。
    pub fn motion_scale(&self) -> f32 {
        self.data.motion_scale * self.instance_scale()
    }

    /// 与角色共用 DamageRuntime，显示时不必从当前动作或评分推测上一击。
    pub fn hit_labels(&self) -> &crate::combat::hit_effect::HitLabels {
        &self.reaction.runtime.labels
    }

    /// 4AB050 与 4AB130 读取活动对象和怪物表，按战斗身份保留地图怪物与已登记召唤物。
    pub fn object_candidate(&self) -> Option<crate::action::Candidate> {
        (self.active() && !self.acknowledged && self.hp > 0 && !self.air_detonated() && !self.rx78_detonated() && !self.lantern_detonated()).then(|| self.instance_candidate())
    }

    /// 保留身份和队伍供独立动作定位。存活对象查询仍须经过 object_candidate。
    fn instance_candidate(&self) -> crate::action::Candidate {
        use crate::action::{Candidate, Key, Kind};
        let id = self.identity();
        Candidate {
            key: Key::Monster(id),
            network: Some(id),
            kind: Kind::Monster(self.info.monster_index.into()),
            team: Some(self.team().into()),
            position: self.position(),
            right: self.right,
            level: self.info.monster_level.into(),
            hp: Some(self.hp),
            max: Some(self.max_hp()),
            mp: Some(self.mp.value),
            alive: self.hp > 0 && !self.acknowledged,
            confused: self.confused(),
            master: self.source().map(|id| if id[0] == 0x111 {
                Key::Character(id)
            } else {
                Key::Monster(id)
            }),
            ai_target: self.action_target(),
            velocity: None,
            attack: None,
        }
    }
    /// 地面坐标与 520B50 的通行检查、角色和绘制共用 449F70，浮空高度保留受击判定的截断。
    pub fn position(&self) -> [i32; 3] {
        let [x, y, z] = self.position;
        [crate::physics::round_coordinate(x), crate::physics::round_coordinate(y), z as i32]
    }
    /// 7AB9E0 临时平移后调用 511230 再还原。只计算物品起点，怪物和门的坐标保持不变。
    pub fn drop_origin(&self) -> [i32; 3] {
        let [x, y, z] = self.position();
        // 81E9C5、81EA1A 仅在 511230 的掉落搜索期间把原点向左移动 230。
        if self.lotus.is_some() { return [x.wrapping_sub(230), y, z]; }
        // CNEvilEye 的 +674（7FF330）仅对类型 3、8 沿当前朝向平移 X，再走同一个物品搜索。
        if native_rtti::evil_eye(self.info.monster_index) && IsBoss(self.info.monster_type) {
            return [x.wrapping_add(if self.right { 115 } else { -115 }), y, z];
        }
        let offset = self.data.drop_offset;
        [x.wrapping_add(offset), y.wrapping_add(offset), z]
    }
    /// 50F3A3、50F000 仅在原状态八内加减一次。抓咬、遁地和激光使用独立状态。
    fn attack_armor(&self) -> Option<i32> {
        // 8332E8 狂暴设置 +258F。50F3A3 仅在进入普通攻击时开启霸体。
        if self.native.armor {
            return Some(self.data.attack_armor.unwrap_or_default());
        }
        // 7F9F3F 与 7F9E53 在召唤动作进出时无条件调用 501FA0 和 502010。
        if self.state==State::Custom(0) && self.doll_master.as_ref().is_some_and(|d|d.cast==0){
            return Some(self.data.attack_armor.unwrap_or_default());
        }
        // 7FFD71…7FFD98 的四个普通攻击都执行 501FA0，MOB 未声明点数仍开霸体。
        if native_rtti::evil_eye(self.info.monster_index) && matches!(self.state, State::Attack(_))
            && self.attack_motion.extra.is_none() {
            return Some(self.data.attack_armor.unwrap_or_default());
        }
        let points = self.data.attack_armor?;
        (matches!(self.state, State::Attack(_))
            && self.hold_packet().is_none()
            && self.bite_packet().is_none()
            && !self.burrowing()
            && !(self.eye_laser() && self.attack_motion.extra == Some(0))
            && !self.summon.as_ref().is_some_and(|s| s.exiting))
            .then_some(points)
    }
    /// 受击判定与描边读取同一个主体 ANI 帧。
    fn super_armor(&self) -> bool {
        self.script_protects(false) || self.other_armor()
    }
    /// 半霸体只改变自身的保护条件，不影响其他来源。
    fn other_armor(&self) -> bool {
        // 828860 创建 CNSuperArmor，8288B7 挂接，8289A7 在退出状态八时解除。
        self.training.is_some_and(|t| t.armor) || self.attack_armor().is_some()
            || self.info.monster_index == 50083
            || self.info.monster_index == 1030 && (self.cold_protected() || matches!(self.state,State::Attack(i) if self.data.skills[i].index==3))
            || self.shouting() || self.bones.is_some() && matches!(self.state, State::Attack(i) if self.data.skills[i].index==3)
            || self.grab_pose().is_some()
            || self.thief_chasing()
            || self.hakudo.as_ref().is_some_and(|s| s.armor)
            || self.hunter_armor()
            || self.knight_attack_armor()
            || (native_rtti::soul_eter(self.info.monster_index)
                && matches!(self.state, State::Attack(i) if self.data.skills[i].index == 3))
            // 5B944C 在受控期间覆盖受击类型，5B96FB 解除。
            || self.eye_armor()
            || self.vilmark_armor() || self.magma_armor() || self.cosmofiend_armor() || self.data.darksteel.is_some() || self.state == State::Held && self.suction.is_some()
            || self.animation.current_frame().and_then(|f| f.damage_type) == Some(1)
    }
    /// 控制端和同步端在推进动作后各采样一次，受击与倒地动作不显示持续描边。
    fn update_armor(&mut self, now: i32) {
        // 4BAFD7..4BB039 比较主体动作，状态九沿用第一套受击动作，不画持续描边。
        if self.hp <= 0 || matches!(self.state, State::Knockback(_) | State::Damage | State::Down)
            || (self.state == State::Held && self.data.damage[0].is_some())
        {
            self.outline = Default::default();
            self.armor = None;
            return;
        }
        let visible = self.super_armor();
        // 4BC546 读取 CNSuperArmor 的独立脉冲，只有 ANI 自身的霸体帧触发主体入场缩放。
        let pulse = self.hunter.as_ref().map(|h| h.armor_scale).or_else(|| self.knight_armor_scale());
        let (declared, scale) = pulse.map_or((visible, 0.), |scale| {
            (self.animation.current_frame().and_then(|f| f.damage_type) == Some(1), scale)
        });
        self.armor = self.outline.sample(declared, visible, now.wrapping_sub(self.created), scale);
    }
    /// 装备可能有负图层，缩放只能作用于主体所在层。
    pub fn body_layer(&self) -> usize {
        let motion = self.attack_body();
        self.layers().iter().position(|p| p == &motion.body).expect("monster body")
    }
    /// 8151D0 的构造参数和 EQU 的 variation 都属于当前装备，不能按 ANI 路径共用。
    pub fn layer_variation(&self, layer: usize) -> Option<[u32; 2]> {
        self.equipment_motion.as_ref().map_or_else(
            || self.attack_body().variations[layer], |motion|motion.variations[layer])
    }
    /// 按图层序返回主体和装备动画。
    pub fn layers(&self) -> &[String] {
        self.equipment_motion.as_ref().map_or_else(
            ||self.attack_body().layers.as_slice(), |motion|motion.layers.as_slice())
    }
    /// 控制端清场和远端频道通知都通过相同的倒地动作创建死亡时钟。
    fn die(&mut self) -> Result<()> {
        if self.hp > 0 {
            // 出生即死亡时 ANI 尚未过帧，用实例登记时间启动死亡时钟。
            self.switch(State::Down, self.last.unwrap_or(self.created))?;
            self.hp = 0;
        }
        Ok(())
    }
    /// 其他成员先击杀时也应进入倒地动作，本地已播放的动作保持原有进度。
    pub fn confirm_death(&mut self) -> Result<()> {
        self.die()?;
        // 42D406 的 +64(0) 使观察端退出状态 9，先到的 38 同样不能被迟到的 05 重启。
        if native_rtti::evil_eye(self.info.monster_index)
            && let Some(d) = &mut self.death
        {
            d.eye = None;
            d.finished = true;
        }
        self.acknowledged = true;
        Ok(())
    }
    /// 5ABA80 → 5ABAD0 → AE3770 向当前动作主体和声明的 SUB ANI 写入绝对尺寸。
    /// 未播放的动作在安装时读取同一效果。独立挂载的物件、状态及附加动作不参与。
    fn sync_action_size(&mut self, now: i32) {
        let Some(effect) = self.act_color else { return };
        let size = effect.image_rate(now);
        self.animation.set_action_size(size);
        let motion = self.changed_motion.as_deref()
            .unwrap_or_else(|| self.attack_motion.body(&self.data, self.state));
        for (sub, _) in &mut self.attached {
            if motion.attached.iter().any(|layer| layer.action_owns(&sub.clock)) {
                sub.clock.set_action_size(size);
            }
        }
    }
    /// 5AB919 使用怪物自己的动作时钟读取主体颜色及缩放。
    pub fn action_color(&self) -> Option<([u8; 4], f32)> {
        let now=self.last.unwrap_or(self.created);
        let base=self.act_color.as_ref().and_then(|c|c.sample(now));
        // DD55C4+10 → 729500 对应 AD7F30(1,2,1,FF0000FF,64FFFFFF,1,1)，颜色跟随拘束。
        if self.held_by_desperado() && self.state == State::Held {
            return Some(([255,0,0,100],base.map_or(1.,|(_,scale)|scale)));
        }
        if self.drake_flashing(now){return Some(([255,0,0,255],base.map_or(1.,|(_,scale)|scale)));}
        if let Some(tint)=self.rebirth_tint(now) {return Some((tint,base.map_or(1.,|(_,scale)|scale)))}
        if let Some(tint)=self.tempester_tint(now) {return Some((tint,base.map_or(1.,|(_,scale)|scale)))}
        if let Some(tint)=self.rx78_tint(now) {return Some((tint,base.map_or(1.,|(_,scale)|scale)))}
        // 5C6610、5C6870 命中附加效果存活 600 毫秒，首尾分别渐入、淡出 100 毫秒。
        if let Some(age)=self.column_hit.and_then(|hit|hit.age(now)){
            let alpha=120*age.min(600-age).min(100)/100;
            return Some(([255,255,255,alpha as u8],base.map_or(1.,|(_,scale)|scale)));
        }
        base.filter(|_|self.act_color.is_some_and(|v|v.has_color()))
    }
    /// 50E979 驱动主体退出，不能等待倒地 ANI 的长停留帧。
    pub fn visible(&self) -> bool {
        if self.air_detonated() || self.rx78_detonated() || self.lantern_detonated() {return false;}
        if self.dragon_hidden() || self.lord_copy_hidden(){return false;}
        if self.vilmark.as_ref().is_some_and(|v|v.alarm.is_some()){return false;}
        self.hp > 0
            || !self.death_ready()
                && (self.is_map_monster() || !self.acknowledged)
                && self.alpha() > 0
    }
    /// 4C8EB0 的来源 1 同时用于轴速度和步行动画，最终属性至少为 1。
    fn movement_rate(&self) -> i32 {
        let rate = self.modified("[move speed]", self.data.movement_rate);
        let rate=if (self.has_native_ai_mode() && self.native_ai_mode.mode==24) || self.drake_charging() {rate.saturating_mul(2)}else{rate};
        if self.native.berserk {
            ((rate as f32 * 1.3) as i32).max(1)
        } else {
            rate.max(1)
        }
    }

    /// 4C8EB0 的来源 2 同时供攻击动画和指定该来源的移动轴读取。
    fn attack_rate(&self) -> i32 {
        self.modified("[attack speed]", self.data.attack_speed).max(1)
    }

    /// 4CC35A 步行取来源 1，4CB892 普通攻击取来源 2。待机、受击和倒地保留新时钟原速。
    fn motion_speed(&self, state: State) -> Option<f32> {
        let rate = match state {
            State::Moving => self.movement_rate(),
            // 808FAD → 4C8F20 在基类状态 8 之后改用来源 0 的固定动画倍率。
            State::Attack(_) if self.lord.is_some() || self.rx78.is_some() || self.lantern_runner.is_some() => 1000,
            // 7CD720…7CD73C 在状态 8 的通用动作之后覆盖播放倍率，特殊空投也执行该调用。
            State::Attack(_) if (60013..=60017).contains(&self.info.monster_index) => 1000,
            State::Attack(i) if native_rtti::hollow_eye(self.info.monster_index) && self.data.skills[i].index == 2 => 1000,
            State::Attack(_) => self.attack_rate(),
            _ => return None,
        };
        Some(crate::character::movement_control::animation_speed_percent(rate))
    }

    /// 同一次移动不重复重置时钟，受击和攻击重新进入时重置命中闩锁。
    fn switch(&mut self, state: State, now: i32) -> Result<()> {
        self.switch_at(state, now, None)
    }

    /// 4CB83B 调用 +488（6FA3B0）。越界不执行 +1A4，沿用实例刚才安装的 ATK。
    /// ACT 的换攻击资料、禁用和逐帧命令优先于 MOB 槽，不从上次动作继承这些命令。
    fn attack_skill<'a>(&self, skills:&'a [Skill], slot:usize)->&'a Skill {
        let skill=&skills[slot];
        if skill.attack.is_none() && skill.motion.movement.is_none()
            && let Some(i)=self.installed_attack {
            return &skills[i];
        }
        skill
    }

    /// 阶段切换先定位主体再触发事件，避免反弹、躺地时重复触发首帧。
    fn switch_at(&mut self, state: State, now: i32, seek: Option<i32>) -> Result<()> {
        self.switch_from(state, now, seek, false)
    }
    /// 05 接收仍应用同一套动作和触发帧。原入口检查 4A8E70 的附加不能由接收端另建一次。
    fn switch_from(&mut self, state: State, now: i32, seek: Option<i32>, received:bool) -> Result<()> {
        #[cfg(test)]
        let requested=state;
        let state=if self.nugol.is_some(){self.nugol_state(state)}else{state};
        let state=if !received && self.info.monster_index==904 {self.king_state(state)} else {state};
        // 81FFCD…81FFEA 在 +238 入口拒绝计时未满的精神攻击，05 和本地选招都走此门。
        if self.lotus.is_some() && matches!(state,State::Attack(i) if self.data.skills[i].index==16)
            && !self.lotus_mind_ready(now) {return Ok(())}
        let state=if self.lotus.is_some(){self.lotus_state(state)}else{state};
        if self.dragon_hidden() && self.hp>0 && state!=State::Custom(2) {return Ok(())}
        let state=self.dragon_state(state,now);
        // 7DB0AC…7DB0C8 存活的防御者拒绝状态 3 和 4，死亡仍执行公共退出。
        if self.szak_guarding() && self.hp > 0 && matches!(state, State::Knockback(_) | State::Damage) {
            return Ok(());
        }
        if self.retain_spirit_state(state) {return Ok(())}
        if state != self.state
            || matches!(
                state,
                State::Knockback(_) | State::Damage | State::Attack(_) | State::Custom(_)
            )
        {
            if !matches!(state, State::Knockback(_) | State::Damage) {
                self.reaction.clear();
            }
            if state == State::Held && let Some(summon) = &mut self.summon {
                summon.launch = None;
            }
            #[cfg(test)]
            self.record_attack_entry(requested, state, now);
            // 7EA82B…7EA83A 进入 Eat 时两端立即退出追踪，接收端不另行选择或抽取。
            if self.info.monster_index == 50096 && self.native_ai_mode.mode == 25
                && matches!(state, State::Attack(i) if self.data.skills[i].index == 3)
            {
                self.change_native_ai_mode(13, now)?;
                self.native_ai_mode.object_goal = None;
            }
            self.leave_kane_attack(state, now);
            self.leave_rune_attack(state)?;
            if state==State::Down {self.goblin_death_alert();}
            self.death = (state == State::Down && !self.summon.as_ref().is_some_and(|s| s.exiting))
                .then(|| death::Death::new(self, now));
            self.action_trigger(crate::action::Event::Exit,now);
            if matches!(state, State::Damage | State::Down | State::Held) {
                self.act_vertical = None;
            } else if self.position[2] > 0. && self.attack_motion.axes.is_some() && self.zepplin.is_none() {
                self.act_vertical = self.attack_motion.axes.map(|axes| axes[2].velocity);
            }
            else if self.position[2]>0. && self.act_movement.as_ref().is_some_and(|e|e.teleported) {
                self.act_vertical.get_or_insert(0.);
            }
            self.entrance_object = None;
            self.champion_contacts.clear();
            self.pending_body_frames.clear();
            let emerging = self.attack_motion.underground.is_some() && matches!(state,State::Attack(i) if self.data.skills[i].index==2);
            if received && self.thief_chasing() && matches!(state,State::Attack(i) if self.data.skills[i].index==2) {
                self.finish_thief_chase(now,false)?;
            }
            self.reset_hold_warp();
            self.leave_lugaru(state, now);
            self.finish_cow_grab(now);
            self.start_attack_motion(now);
            self.attack_motion.emerging = emerging;
            self.changed_motion = self.action_files.get(&self.action_slot(state)).cloned();
            if let Some(motion) = self.dog_motion(state) { self.changed_motion=Some(motion); }
            if state==State::Moving && self.rider.as_ref().is_some_and(|s|s.phase>0){
                self.changed_motion=Some(self.data.horse.as_ref().unwrap().dash.clone());
            }
            let mut clip = self.initial_attack_body(state).clip.clone();
            if state == State::Down && clip.looping {
                Arc::make_mut(&mut clip).looping = false;
            }
            // 7DF570 救援先在倒地的当前帧挂 FXDown，不重播假死动作。
            if !(self.data.escape_time.is_some() && self.state==State::Custom(0) && state==State::Custom(1)) {
                self.animation = CNRDAnimation::from_action(clip, now)?;
            }
            self.retain_action_layers();
            self.next_attachment = 0;
            if self.lotus.is_some() { self.prepare_lotus(state,now); }
            if let Some(speed) = self.motion_speed(state) {
                self.animation.set_speed(speed)?;
            }
            if let Some(states) = &mut self.statuses {
                states.change_hit_speed(self.animation.speed_percent, now)?;
            }
            let previous = std::mem::replace(&mut self.state, state);
            if self.nugol.is_some(){self.enter_nugol(previous, now)?;}
            if self.huntress.is_some(){self.enter_huntress(previous,now,received);}
            self.enter_ice_tiger(previous);
            if self.starfish_actor() {
                self.enter_starfish(previous, now)?;
            }
            if let State::Attack(i) = state && self.data.skills[i].attack.is_some() {
                self.installed_attack = Some(i);
            }
            self.queue_get_up(previous, state);
            self.finish_rise(previous, now)?;
            if self.buffalo.is_some() { self.enter_buffalo(previous,now)?; }
            self.enter_cosmofiend_feedback(previous);
            self.enter_incomplete_goliath();
            self.enter_knight_attack(now)?;
            if self.vilmark.is_some() { self.enter_vilmark(previous, now)?; }
            self.enter_magma();
            if self.data.statue.is_some(){self.statue_enter(previous);}
            if self.lord.is_some(){self.enter_lord(previous,now)?;}
            if self.dragon.is_some(){self.enter_dragon(previous,now)?;}
            if self.golem.is_some(){self.enter_golem(now)?;}
            if self.doll_master.is_some() {self.enter_doll_master(previous,now)?;}
            self.enter_script_armor(now);
            self.enter_ready_layers(now)?;
            // 83EB6E…83EB99 在状态 8 重置 +300C，原槽二另播咆哮。
            if let State::Attack(i) = state && native_rtti::tau_beast(self.info.monster_index) {
                self.native.fired = false;
                if self.data.skills[i].index == 2 {
                    self.native.sounds.push("R_TAU_TALK");
                }
            }
            if self.cold.is_some() { self.enter_cold(previous, now)?; }
            if self.hakudo.is_some() { self.enter_hakudo(previous, now); }
            if self.rebirth.is_some() { self.enter_rebirth(previous, now)?; }
            if self.leader.is_some() { self.enter_leader(now); }
            self.enter_rider(now);
            if self.hunter.is_some() {self.enter_hunter(previous,now)?;}
            self.enter_entrance_pair(previous,now);
            self.state_speech(previous);
            if self.native_ai_mode.kinol_charge && self.state_packet().state == 8 {
                self.finish_kinol_charge(true, now)?;
            }
            self.ai_state_sound();
            self.enter_szak(previous, now);
            self.enter_flower();
            self.enter_azuriness();
            self.enter_ador(now);
            self.enter_naias();
            if self.data.higher_spirit.is_some() { self.enter_higher_spirit(); }
            self.enter_lower_spirit(now)?;
            self.enter_braze(now)?;
            self.enter_vapor(now)?;
            self.enter_darksteel(now)?;
            self.enter_overgrowth(previous,now)?;
            if self.tree.is_some() {self.enter_tree(previous,now)?;}
            self.refresh_instance_clip();
            self.update_health_image_rate();
            if state != State::Moving {
                self.walking_velocity = [0.; 2];
            }
            if matches!(state, State::Jump(_)) && native_rtti::spider_jump(self.info.monster_index) {
                // 保留 7F1697 写入的检查时刻，落地前不会二次提交起跳方向。
                self.redirect_walk([0; 2]);
            } else if !matches!(state, State::Moving | State::Waiting) {
                self.control.heading = None;
            }
            if self.data.native.is_some() { self.enter_native(previous,now)?; }
            if self.sorceress.is_some() { self.enter_sorceress(previous, now); }
            self.enter_ridge(previous, now)?;
            // 87DDB5 读取退出前的状态，攻击被打断也经过同一回调。
            if self.data.seal.is_some() && matches!(previous, State::Attack(_)) {
                self.native.leaving_seal = true;
            }
            if self.lotus.is_some() { self.enter_lotus(previous,now)?; }
            if native_rtti::evil_eye(self.info.monster_index) || self.data.attack_motion.kinol.is_some() || native_rtti::keraha(self.info.monster_index) || matches!(self.info.monster_index, 3002|50073..=50076) {
                self.native.reset_shots();
                self.native.guide = None;
                if native_rtti::evil_eye(self.info.monster_index) {
                    self.enter_eye(previous, now)?;
                }
            }
            if self.burrowing() {
                self.native_layer(0,100,[0;2],now)?;
                self.native.sounds.push("BORROW_DOWN");
            } else if emerging {
                self.native.sounds.push("BORROW_UP");
            } else if self.data.attack_motion.kinol.is_some() && matches!(state, State::Attack(i) if matches!(self.data.skills[i].index,1|2)) {
                self.native.sounds.push("BEFORE_THUNDER");
            }
            if !self.retains_salvo(previous) {
                self.native.aim = None;
                self.thrown.clear();
            }
            self.start_commands(now);
            self.state_changed = true;
            self.consumed = false;
            self.grass_history.reset_for_attack();
            let old_slot = self.action_slot(previous);
            let slot = self.action_slot(state);
            let next_velocity = self.act_movement.as_mut().and_then(|exec| {
                self.trigger_overrides.leave(old_slot, &mut exec.vars);
                exec.next_velocity
            });
            self.act_movement = self
                .attack_body()
                .movement
                .as_deref()
                .map(|program| {
                    let mut exec = Box::new(act::Movement::new(program, now));
                    exec.state.restore_monster_triggers(slot, &self.trigger_overrides);
                    exec
                });
            if let Some(exec) = &mut self.act_movement {
                exec.vars = self.trigger_overrides.resume(slot);
            }
            self.install_act_velocity(state, next_velocity);
            if let State::Attack(i) = state {
                let skill = &self.data.skills[i];
                self.thrown.resize(
                    skill.throws.len() + self.attack_body().creations.len()
                        + skill.throw_sounds.len() + skill.stationary.len(),
                    false,
                );
                let cooldown = self.attack_cooltime(i);
                self.attack_timers[i].start(cooldown, now);
            } else {
                self.thrown.resize(self.attack_body().creations.len(), false);
            }
            let frames = if self.animation.clip.frames.is_empty() {
                // 4A6BFB 重置动作时没有帧可选。下一轮 4A8B4D 才置结束位。
                Vec::new()
            } else if let Some(first) = seek {
                SetAnimationCurrentTimeByFrame(&mut self.animation, first, now)?;
                ProcAnimation(&mut self.animation, now)?
                    .into_iter()
                    .filter(|&i| i as i32 >= first)
                    .collect()
            } else {
                ProcAnimation(&mut self.animation, now)?
            };
            if let Some(exec) = &mut self.act_movement {
                exec.initial.extend(frames.iter().copied());
            }
            // 05h 可能在本席下次推进前就收到首帧的 13h。只登记新动作实际安装的攻击框。
            if let State::Attack(i) = state
                && self.act_movement.as_ref().is_some_and(|e| e.contacts.is_some())
                && let Some(f) = GetAnimationFrameIndex(&self.animation)
                && !self.animation.clip.frames[f].attack_boxes.is_empty()
                && self.attack_skill(&self.data.skills, i).attack_at(self.attack_body(), f)
                    .is_some_and(|a| a.attack_enemy)
            {
                let position = self.position();
                if let Some(contacts) = self.act_movement.as_mut().and_then(|e| e.contacts.as_mut()) {
                    contacts.observe(f, position, self.right);
                }
            }
            self.enter_triggers(&frames, now, true)?;
            if self.zepplin.is_some() {
                self.enter_zepplin(previous, now)?;
                self.enter_zepplin_cannon(now)?;
            }
            if self.air_machine.is_some() { self.enter_tempester_hover(Some(previous))?; self.tempester_switch(state, now)?; }
            if self.data.summon_skill.is_some() {self.enter_contract_support(state,now,received)?;}
            if self.piper.is_some() { self.piper_enter(now, received)?; }
            if self.info.monster_index==904 {self.arm_king(state,received);}
            if state == State::Down && self.data.illusion.is_some() { self.end_illusion(now)?; }
            if state==State::Down && self.nen_flower.is_some(){self.end_nen_flower(now)?;}
            if self.rx78.is_some() { self.enter_rx78(previous,now)?; }
            if self.air_machine.is_some() { self.enter_air_drop(now)?; }
            if self.fighting_spirit.is_some() { self.enter_fighting_spirit(previous,now)?; }
            if self.lantern_runner.is_some() {self.enter_lantern_runner(previous)?;}
            // 81D6E8 在 50EF20 安装攻击槽和冷却后才进入 81D430，和起身通知共用起跳。
            if let State::Attack(i)=state && self.state==state && self.data.jump_motion.is_some() && get_up::can_jump(self.info.monster_index)
                && self.data.skills[i].index==1 {
                return self.start_hunter_jump(now);
            }
        }
        Ok(())
    }
    /// 状态包保留 MOB 原始动作下标，换文件和触发器指向同一个槽。
    fn action_slot(&self, state: State) -> crate::action::TriggerAction {
        use crate::action::TriggerAction as T;
        match state {
            State::Spirit(18)=>T::Custom(0),
            State::Spirit(_)=>self.action_slot(self.spirit_body_state(state)),
            State::Ritual(r) => T::Custom(r.motion()),
            State::Custom(i @ 8..=11) if self.data.casillas.is_some()=>T::Custom(i-7),
            State::Custom(i)=>T::Custom(i),
            State::Attack(i) => T::Attack(self.data.skills[i].index),
            State::ComeIn => T::Current,
            State::Waiting => T::Stay,
            State::Moving => T::Move,
            State::Knockback(i) => T::Damage(i),
            State::Held => T::Damage(0),
            State::Damage | State::Down => T::Down,
            State::Sitting => T::Sit,
            State::Jump(_) => T::Jump,
        }
    }
    /// AE3670 的开关、时钟与当前动作分离，受击和攻击成功同样可写其他动作。
    fn action_trigger(&mut self, event: crate::action::Event, now: i32) {
        use crate::action::Event;
        let proc_origin = self.proc_action.is_some().then(|| self.instance_candidate());
        if matches!(event, Event::Damage | Event::AttackSuccess)
            && let Some(exec) = &mut self.proc_action
        {
            exec.record(event, proc_origin.unwrap(), self.control.recent_attacker, now);
        }
        let action = self.action_slot(self.state);
        if event == Event::Damage && let Some(exec) = &mut self.act_movement {
            exec.damage += 1;
        }
        if event == Event::AttackSuccess
            && let Some(exec) = &mut self.act_movement
        {
            exec.successes
                .push((exec.hit.take(), GetAnimationFrameIndex(&self.animation)));
        }
        let frame = match event {
            Event::Frame(n) => n as i32,
            _ => GetAnimationFrameIndex(&self.animation).map_or(-1, |n| n as i32),
        };
        let vz = self
            .reaction
            .axes
            .or(self.attack_motion.axes)
            .or_else(|| self.summon.as_ref().and_then(|s| s.launch))
            .map_or(self.act_vertical.unwrap_or_default(), |a| a[2].velocity);
        if let Some(ms) = self.changed_motion.as_deref().unwrap_or_else(||self.attack_motion.body(&self.data, self.state)).triggers.dispatch(
            &mut self.trigger_overrides,
            &mut self.facing,
            action,
            event,
            frame,
            now,
            self.position[2] as i32,
            vz,
        ) {
            self.ai_events.window.start(ms, now);
        }
    }

    /// 7A6B90 以脚本下标选取 ACT，开关留在当前对象，不能污染其他同模板怪物。
    fn enter_triggers(&mut self, frames: &[usize], now: i32, installing: bool) -> Result<()> {
        use crate::action::Event;
        if installing {
            self.speech.restart();
            self.action_trigger(Event::Enter, now);
        }
        self.command_frames(frames);
        for &frame in frames {
            self.action_trigger(Event::Frame(frame), now);
        }
        let motion = self
            .changed_motion
            .as_deref()
            .unwrap_or_else(|| self.attack_motion.body(&self.data, self.state));
        for &frame in frames {
            if let Some(change) = motion.colors.get(&frame) {
                crate::action::ColorEffect::apply(&mut self.act_color, change.clone(), now);
            }

            if let Some(sounds) = &motion.sounds && sounds.contains(frame) {
                self.sound_frames.push((sounds.clone(), frame));
            }
            if let Some(lines) = &motion.speech && lines.contains(frame) {
                self.speech.push(speech::Request::Frame(lines.clone(), frame));
            }
        }
        let next = self.next_attachment;
        motion.attach_frames(
            &mut self.attached,
            &mut self.next_attachment,
            frames,
            now,
            GetAnifRotateAngle(&self.animation),
        )?;
        // 4C9213 → AE3CA0 同时调整主体和已挂接的 ACT 子动画。
        if self.next_attachment != next {
            for (sub, _) in &mut self.attached {
                sub.clock.setSpeedRate(self.animation.speed_percent, now)?;
            }
        }
        if installing || self.next_attachment != next || !motion.colors.is_empty() {
            self.sync_action_size(now);
        }
        Ok(())
    }

    /// AE4A14 按进入的 ACT 帧抽取。4A8B07、4A8B24 则逐个检查主体和附层的当前 ANI 帧。
    /// 两端都由本地动画驱动，AD8290 的已播标记属于动画实例，跳过的 ANI 帧不补播。
    fn play_frame_sounds(&mut self, player: &PlayerCharacter) {
        /// 4A8980 先取 +100 的主体，再按 +E0 链表顺序取附层。声音交给该图形自己的 +118。
        fn emit<'a>(
            body: &'a mut CNRDAnimation,
            layers: impl Iterator<Item = &'a mut CNRDAnimation>,
            mut play: impl FnMut(&str),
        ) {
            for animation in std::iter::once(body).chain(layers) {
                if let Some(tag) = animation.take_frame_sound() {
                    play(tag);
                }
            }
        }
        for (sounds, frame) in self.sound_frames.drain(..) {
            if let Some(tag) =
                sounds.choose(frame as i32, &mut player.runtime.damage.random.borrow_mut())
            {
                self.ai_sound.play(tag);
            }
        }
        emit(
            &mut self.animation,
            self.attached.iter_mut().map(|(sub, _)| &mut sub.clock),
            |tag| self.ai_sound.play(tag),
        );
        // 7D6C1F 和 4BA697 均安装 D248F4（+20=4A8980）。独立图形在怪物注销后继续推进，
        // 复用物件世界的本地编号、世界坐标与 -1 组，不再通过原怪物的主体提交。
        for effect in self.objects.effects.iter_mut().filter(|e| e.independent) {
            let id = effect.registration as u32;
            emit(
                &mut effect.animation,
                effect.attached.iter_mut().map(|sub| &mut sub.clock),
                |tag| {
                    self.objects.outputs.push((
                        id,
                        effect.position,
                        effect.right,
                        crate::action::Command::MotionSound(-1, Some(tag.to_owned())),
                    ));
                },
            );
        }
    }

    /// 4A8B20 的独立节点不随当前 ACT 的主体及 SUB ANI 重置。
    fn retain_action_layers(&mut self) {
        self.attached.retain(|(a, _)| self.data.lord.as_ref().is_some_and(|p| Arc::ptr_eq(&a.clock.clip,&p.shield.clip))
            || self.data.zepplin.as_ref().is_some_and(|p| p.cannon)
                && [8,9].iter().any(|&i|self.data.extra_motion(i).is_some_and(|m|Arc::ptr_eq(&a.clock.clip,&m.clip)))
            || Self::lotus_persistent(&self.data,&a.clock)
            || self.fighting_spirit.is_some() && self.data.extra_motion(0).is_some_and(|m|Arc::ptr_eq(&a.clock.clip,&m.clip))
            || self.native.berserk && self.data.native.as_ref().is_some_and(|n| n.extra.range(4..=6).any(|(_,m)|Arc::ptr_eq(&a.clock.clip,&m.clip)))
            || self.data.layer_motions.values().any(|m| Arc::ptr_eq(&a.clock.clip, &m.clip)));
    }

    /// 主体进入新帧时先推进已有附件，再挂入这一帧的 SUB ANI。
    fn advance_layers(&mut self, frames: &[usize], now: i32) -> Result<()> {
        Motion::advance_layers(&mut self.attached, now)?;
        self.advance_native_appendage_layers(now)?;
        self.enter_triggers(frames, now, false)
    }
    /// 原 4CA1AF、4C8C80 使用状态 0 的直行和斜行参数，移动属性为千分比。04 发送同一速度。
    fn follow(&mut self, map: &CNRDMap, walk: impl Into<Walk>, dt: i32) -> Result<bool> {
        use crate::character::movement::walking_parameters;
        use crate::physics::{AxisMotionState, MotionAxis, round_coordinate};
        if self.fixed_position() {
            self.walking_velocity = [0.; 2];
            return Ok(false);
        }
        let walk = walk.into();
        // 7CC0E2 读取速度后乘百分比。7CBED0 在指定移动期间直接通过 +B8，束缚与动作门仍走公共逻辑。
        let (rate, free) = match walk {
            Walk::Unobstructed { percent, .. } => (self.movement_rate().saturating_mul(percent)/100,true),
            _ => (self.movement_rate(),false),
        };
        let parameters = if self.state==State::Custom(7) && let Some(p)=&self.data.nugol {
            p.speed.map(|speed| crate::character::movement::MovementAxisParameters{straight_speed:speed,diagonal_speed:speed,acceleration:0})
        } else {walking_parameters([1.; 2])?};
        let mut footprint = self.footprint();
        let mut remaining = dt;
        // 只细分匀速位移。按游戏时钟的整毫秒交错推进两轴，拐角和斜转直不会等到下次绘制。
        loop {
            let mut directions = [MovementDirection::Stopped; 2];
            for axis in 0..2 {
                let previous = self.walking_velocity[axis];
                let positive = match walk {
                    Walk::Direction(step) | Walk::Unobstructed { step, .. } => {
                        if step[axis] == 0 {
                            continue;
                        }
                        step[axis] > 0
                    }
                    Walk::Point(target) => {
                        let delta = target[axis] as f32 - self.position[axis];
                        if delta == 0.
                            || (target[axis] == footprint.position[axis] && previous * delta <= 0.)
                        {
                            continue;
                        }
                        delta > 0.
                    }
                };
                // 从静止起步或反向时先检查相邻整数。否则贴墙时不足半像素的步长会被反复当成起步。
                if previous == 0. || (previous > 0.) != positive {
                    let mut next = footprint;
                    next.position[axis] += if positive { 1 } else { -1 };
                    if !free && !map.can_place_instance(&next, self.data.floating_height, &[], &self.passage) {
                        continue;
                    }
                }
                directions[axis] = match (axis, positive) {
                    (0, true) => MovementDirection::Right,
                    (0, false) => MovementDirection::Left,
                    (_, true) => MovementDirection::Down,
                    (_, false) => MovementDirection::Up,
                };
            }
            let diagonal = !directions.contains(&MovementDirection::Stopped);
            self.walking_velocity = std::array::from_fn(|i| {
                parameters[i].resolve(directions[i], diagonal, rate).velocity
            });
            if remaining <= 0 || self.walking_velocity == [0.; 2] {
                break;
            }
            for (axis, velocity) in self.walking_velocity.iter_mut().enumerate() {
                if *velocity == 0. {
                    continue;
                }
                let mut motion = MotionAxis {
                    position: self.position[axis],
                    velocity: *velocity,
                    acceleration: 0,
                    acceleration_remaining_ms: 0,
                };
                let result = motion.advance(1, Some(&mut |value| {
                    footprint.position[axis] = value;
                    free || map.can_place_instance(&footprint, self.data.floating_height, &[], &self.passage)
                }))?;
                if result == AxisMotionState::Blocked {
                    *velocity = 0.;
                }
                self.position[axis] = match walk {
                    Walk::Point(p) if *velocity > 0. => motion.position.min(p[axis] as f32),
                    Walk::Point(p) if *velocity < 0. => motion.position.max(p[axis] as f32),
                    _ => motion.position,
                };
                footprint.position[axis] = round_coordinate(self.position[axis]);
            }
            remaining -= 1;
        }
        Ok(State::ground(self.walking_velocity) == State::Moving)
    }

    /// 506F77…507016 校验控制端怪物足迹，保留 Z。原方向 5 会失败，改走 4A61A0 的全方向搜索。
    fn resolve_blocked_position(&mut self, map: &CNRDMap) {
        if self.fixed_position() || self.hp <= 0 || !matches!(self.state, State::Waiting | State::Moving)
            || self.data.walk.is_none() || self.summon.as_ref().is_some_and(|s| s.launch.is_some())
        {
            return;
        }
        let foot = self.footprint();
        let [x, y, z] = foot.position;
        let valid = |u, v| {
            let candidate = CollisionFootprint { position: [u, v, z], ..foot };
            map.can_place_instance(&candidate, self.data.floating_height, &[], &self.passage)
        };
        if !valid(x, y)
            && let Some([a, b]) = crate::global::motion::SimpleMoveToNearMovablePos([x, y], 300, valid)
        {
            self.position[..2].copy_from_slice(&[a as f32, b as f32]);
            self.walking_velocity = [0.; 2];
            self.control.heading = None;
        }
    }

    /// 追击与受击使用相同的地图通行、队伍与怪物脚底宽深。
    fn footprint(&self) -> CollisionFootprint {
        CollisionFootprint {
            position: self.position(),
            width: self.data.width[0],
            depth: self.data.width[1],
            team: self.team().into(),
            bounded_by_map: true,
        }
    }

    /// 近身决策看整段动作的可达范围；实际伤害只看进入的攻击帧。
    fn reaches(&self, skill: &Skill, player: &PlayerCharacter) -> bool {
        let r = &player.runtime;
        let Some(frame) = r.resources.motions.current_frame() else {
            return false;
        };
        self.reaches_frame(
            skill,
            r.position(),
            r.footprint[1],
            &frame.damage_boxes,
            GetDirection(&r.resources) == MovementDirection::Right,
        )
    }

    /// AI 选择普通攻击和投掷技能时，角色和怪物目标使用同一个 ANI 检测入口。
    fn reaches_frame(
        &self,
        skill: &Skill,
        p: [i32; 3],
        depth: i32,
        boxes: &[[i32; 6]],
        right: bool,
    ) -> bool {
        let m = self.position();
        if (p[1] - m[1]).abs() <= depth
            && skill.throws.iter().any(|t| (p[0] - m[0]).abs() <= t.object.range(t.life))
        {
            return true;
        }
        self.action_files
            .get(&crate::action::TriggerAction::Attack(skill.index))
            .map_or(&skill.motion, Arc::as_ref)
            .clip
            .frames
            .iter()
            .any(|f| {
                intersect_animation_boxes(&f.attack_boxes, m, self.right, boxes, p, right).is_some()
            })
    }
    /// 角色本体与独立攻击对象分别查询各自命中历史。
    fn attacked(
        &mut self,
        player: &mut PlayerCharacter,
        rules: &DamageRules,
        now: i32,
        effects: &mut Vec<HitEffect>,
        party: &mut PartyFrame<'_>,
    ) -> Result<bool> {
        // 4FEC00 的历史归实际攻击源。回调产生的下一批物件从下次更新开始检查。
        let mut success = false;
        let count = if player.skill_environment.modifier.ai.is_none() {
            party.player_object_count
        } else {
            player.objects.instances.len()
        };
        for source in std::iter::once(None).chain((0..count).map(Some)) {
            if self.hp <= 0 || self.acknowledged || !self.active() {
                break;
            }
            success |= self.attacked_by(player, rules, now, effects, party, source)?;
        }
        Ok(success)
    }

    /// 4FED50 每个来源独立判交，上一次受击可能已经改变目标的当前帧。
    fn attacked_by(
        &mut self,player:&mut PlayerCharacter,rules:&DamageRules,now:i32,effects:&mut Vec<HitEffect>,party:&mut PartyFrame<'_>,object:Option<usize>,
    )->Result<bool> {
        let native=object.and_then(|i|player.objects.instances.get_mut(i)).and_then(|o|o.take_native_contact_for(crate::action::Key::Monster(self.identity())));
        if native.is_none() && object.and_then(|i|player.objects.instances.get(i)).is_some_and(|o|o.native_contact_only()) {return Ok(false);}
        let result=self.attacked_by_source(player,rules,now,effects,party,object,native);
        if native.is_some() && let Some(o)=object.and_then(|i|player.objects.instances.get_mut(i)){o.finish_native_contact_attempt()?;}
        result
    }

    /// 原生4FAF50与通常ANI判交共用原13接收和回调，手动坐标不再重复求动画框。
    fn attacked_by_source(
        &mut self,
        player: &mut PlayerCharacter,
        rules: &DamageRules,
        now: i32,
        effects: &mut Vec<HitEffect>,
        party: &mut PartyFrame<'_>,
        object: Option<usize>,
        native:Option<(crate::collision::CollisionBox,[i32;2])>,
    ) -> Result<bool> {
        // 念气罩把受击类型改为 2，手动判交同样受下面的动画受击类型约束。
        if self.cold_protected() || self.nen_guard || (self.damage_protected() && native.is_none()) { return Ok(false); }
        if object.is_none() && self.held.is_some_and(|g| Some(g.owner) == player.runtime.network_identity) {
            player.observe_abnormal_count(self.identity(),self.statuses.as_ref().map_or(0,|s| s.abnormal_count()));
            player.observe_grab_status(self.identity(), self.statuses.as_ref().is_some_and(|s|
                s.has(crate::character::active_status::ActiveStatus::Bleeding)));
        }
        let slash = object.is_none() && player.runtime.common_skills.delayed_hits.striking;
        let home_run=object.is_none() && player.home_run_direct(self.identity());
        let direct = if object.is_none() && (home_run || self.held.is_some_and(|g|Some(g.owner)==player.runtime.network_identity)
            || player.fighter_direct_target(self.identity())) {
            player.direct_contact(self.identity(),self.position()[1])
        } else if slash {
            player.runtime.ghost_slash_contact(self.identity(),self.position(),self.hit_height())
        } else if object.is_none() {
            player.dance_direct(self.identity())
        } else { None };
        let r = &player.runtime;
        let Some(target) = self.animation.current_frame() else {
            return Ok(false);
        };
        if (slash || home_run || player.checked_direct_hit()) && direct.is_some() && target.damage_boxes.is_empty() {
            return Ok(false);
        }
        if !matches!(target.damage_type, None | Some(0 | 1)) {
            return Ok(false);
        }
        let key = self.hit_key();
        let contact = |boxes: &[[i32; 6]], pos, right| {
            intersect_animation_boxes(
                boxes,
                pos,
                right,
                &target.damage_boxes,
                self.position(),
                self.right,
            )
        };
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let body = r.network_identity.context("missing hero identity")?;
        let same_flower=self.nen_flower.is_some()&&!self.enemy_of_character(player,r.combat_team());
        let source = if object.is_none() && (r.attack_enabled || direct.is_some())
            && self.accepts_nen_attack(&r.resources.motions.attack,same_flower)
            && r.resources.motions.attack.attack_enemy
            && !r.resources.motions.hit_history.objects.contains(&key)
            && let Some(bounds) = direct.or_else(||contact(
                &r.resources.motions.current_attack_boxes(),r.position(),right,
            )) {
            Some((
                body, bounds, true,
                if !same_flower && !self.enemy_of_character(player,r.combat_team()) {
                    player.whip_friend_attack(true).unwrap_or(&r.resources.motions.attack)
                } else { &r.resources.motions.attack },
                r.hit_direction_at(self.position()[0]),
                r.resources.motions.hit_history.objects.len(),
            ))
        } else {
            object.and_then(|i| player.objects.instances.get(i)).and_then(|o| {
                if o.dead
                    || !o.attack_enabled
                    || o.target_controls_contact(self.identity())
                    || o.excludes_target(self.identity())
                    || !self.accepts_attacking_object(o,r,same_flower)
                    || o.with_collision_history(|h|h.objects.contains(&key))
                        && !(native.is_some() && o.has_direct_repeat(self.identity()))
                {
                    return None;
                }
                let bounds = if let Some((bounds,_))=native {bounds}
                else if let Some(bounds) = o.kalla_contact_point(self.identity())
                    .or_else(||o.rasa_binding().and_then(|_|o.rasa_contact(self.identity(),self.position(),self.hit_height()))) {
                    bounds
                } else if let Some(bounds)=o.shock_contact(self.identity(),self.position(),self.hit_height()) {
                    bounds
                } else if o.blast_target(self.identity()) {
                    let [x,y,z] = o.position();
                    crate::global::attack::GetBoundRect(x,y,z)
                } else if o.will_driver.is_some() {
                    o.driver_contact(self.position())?
                } else {
                    contact(o.attack_box_slice(), o.position(), o.motion.right)?
                };
                Some((
                    o.local_identity(), bounds, o.peer_id.is_some(), o.attack.as_ref()?,
                    o.direction(self.position()[0]), o.with_collision_history(|h|h.objects.len()),
                ))
            })
        };
        let Some((attacker, bounds, registered, attack, direction, count)) = source else {
            return Ok(false);
        };
        // 788B50 → 4FAF50 仍检查 +308，关闭第二次 STUCK 及其随机数消耗。
        let stuck = if native.is_some_and(|(_,flags)|flags[1]==0)
            || object.and_then(|i|player.objects.instances.get(i)).is_some_and(|o|o.gravity_direct())
            || ((slash || home_run || player.poke_throw_direct()) && direct.is_some()) {
            false
        } else {
            let rate = self.stuck_chance(
                attack, direction, count, body, attacker == body,
                object.and_then(|i| player.objects.instances[i].creature)
                    .map_or(r.attributes.stuck_on_attack, |c| c.bonuses.stuck), now,
            );
            StuckAttackValues::roll(rate, || player.runtime.damage.random_value())
        };
        let packet = crate::global::network::SendHitObjectPacket(
            player,
            attacker,
            self.identity(),
            bounds,
            stuck,
        );
        // 4FAF50 的常驻物件判交提交后，下一次应用收件先于物件的下一次推进。
        // 一次性直击在调用方持有临时对象的生命周期内完成，不能把临时下标带到下一轮。
        if let Some(i)=object && native.is_none() && player.skill_environment.modifier.ai.is_none()
            && !player.objects.instances[i].temporary_hit()
            && !player.objects.instances[i].is_single_contact()
            && let Some(local)=party.summons.local_contacts.as_mut()
        {
            if registered && !party.others.is_empty() { party.hits.push(packet.clone()); }
            local.push(SubmittedContact::capture(&player.objects.instances[i], body, packet));
            return Ok(false);
        }
        let (success,child)=self.apply_submitted_contact(player,rules,now,effects,party,object,packet,registered)?;
        if let Some(child)=child {
            self.attacked_by(player,rules,now,effects,party,Some(child))?;
        }
        Ok(success)
    }

    /// 同一接收入口处理立即可用的接触和本机回送；重入的后继仍通过原生目标接口申请。
    fn apply_submitted_contact(&mut self,player:&mut PlayerCharacter,rules:&DamageRules,now:i32,
        effects:&mut Vec<HitEffect>,party:&mut PartyFrame<'_>,object:Option<usize>,packet:HitPacket,registered:bool
    )->Result<(bool,Option<usize>)>{
        let before = self.hp;
        // APC 不触发本机玩家装备事件和个人评分。
        let hero=player.skill_environment.modifier.ai.is_none();
        if self.receive_attack_from(
            player,
            &packet,
            party.controller,
            rules,
            effects,
            hero.then_some(hit::LocalHit {
                score: party.score,
                equipment: party.equipment_hits,
                now,
            }),
            object,
        )? {
            if hero && !packet.stuck {
                *party.target_hit = Some((self.identity(), before));
            }
            let success = !packet.stuck;
            if registered && !party.others.is_empty() {
                party.hits.push(packet);
            }
            // 676C97 建立的临时命中只在发射端再次进入公共接触，拒绝或 STUCK 也要回收。
            if success && let Some(i)=object && player.objects.instances[i].gunner_contact_pending()
                && let Some(child)=player.objects.shoot_gunner_contact(i,self.identity(),now,
                    &mut party.summons.contact_creations)? {
                return Ok((success,Some(child)));
            }
            return Ok((success,None));
        }
        Ok((false,None))
    }

    /// 角色本地碰撞和可靠 13 通知使用同一套攻击属性、接触特效、受击和死亡逻辑。
    fn apply_hit(
        &mut self,
        player: &mut PlayerCharacter,
        rules: &DamageRules,
        event: MonsterHit<'_>,
        effects: &mut Vec<HitEffect>,
        preview: bool,
    ) -> Result<Option<crate::combat::damage::DamageCalculationResult>> {
        self.apply_hit_request(player, rules, event, effects, preview, false)
    }

    /// 6796A0 请求零 HP 时仍保留本击扣血前的样本。14 用这对样本算变化，观察席不能预扣一次。
    fn apply_hit_request(&mut self, player:&mut PlayerCharacter, rules:&DamageRules, event:MonsterHit<'_>,
        effects:&mut Vec<HitEffect>, preview:bool, request_zero:bool)
        -> Result<Option<crate::combat::damage::DamageCalculationResult>> {
        self.apply_hit_source(player,rules,event,effects,preview,request_zero,None)
    }

    /// 4FD6C3 按实际攻击源选择宠物或玩家属性。角色直接攻击、物件和宠物共享怪物受击与 HP 结算。
    fn apply_hit_source(&mut self,player:&mut PlayerCharacter,rules:&DamageRules,event:MonsterHit<'_>,
        effects:&mut Vec<HitEffect>,preview:bool,request_zero:bool,
        creature:Option<(crate::creature::Attack,[i32;3])>)
        -> Result<Option<crate::combat::damage::DamageCalculationResult>> {
        let MonsterHit {
            object,
            immediate,
            attacker,
            attack,
            hit,
            now,
            controller,
            seed,
        } = event;
        if !preview { self.remember_body_source(player.runtime.network_identity,attacker); }
        let immediate_index = immediate.map(|p| p.index);
        let display_only = self.hp == 0
            && immediate_index == Some(crate::character::active_status::StatusAttack::ABSOLUTE);
        let damaging = attack.has_damage();
        let mut response = self
            .monster_defense(
                &attack,
                creature.is_none() && object.is_none()
                    && matches!(GetState(&player.runtime.action).native_code(), 23 | 24),
            )
            .with_ice_wall(
                self.ice_wall,
                object.is_none_or(|i| ObjectFlags(player.objects.instances[i].object_flags()).isMeleeAttack()),
            );
        if self.tree.is_some() {
            self.tree_defense(&attack,object.is_some() || immediate_index.is_some(),&mut response);
        }
        if self.dragon.is_some() && !display_only && !preview && response.kind != 2 {
            let guard_x = creature.map(|(_,p)|p[0]).or_else(||immediate.map(|p| i32::from(p.position[0])))
                .or_else(|| object.map(|i| GetXPos(&player.objects.instances[i])))
                .unwrap_or_else(|| GetXPos(&player.runtime));
            self.dragon_guard(&attack, guard_x, hit.bounds, &mut response, controller, now)?;
        }
        // 4FB85D 跳过 +324 的普通特效与 4FB9DB 的命中音，+314 仍按 +32C 的百分比结算。
        let immune = response.kind == 2;
        if display_only {
            // 主击已完成死亡处理。仅控制端计算追加段，其他端等待同一个 14。
            if !controller {
                return Ok(None);
            }
        } else if !preview {
            if !immune {
                player.runtime.resources.play(&attack.hit_wav);
            }
            self.record_hit_labels(&attack, hit.direction, now, &player.runtime.resources.statuses);
            if self.script_armor.is_some() {
                let x = object
                    .and_then(|i| player.objects.instances.get(i))
                    .map_or_else(|| GetXPos(&player.runtime), |o| GetXPos(o));
                self.armor_contact(object.is_none() && immediate_index.is_none(), x, now)?;
            }
            if damaging && !immune {
                self.contact = Some(hit.bounds.origin.map(|v| v as i32));
                effects.push(hit.effect(&attack, self.position()[1], player));
            }
            if !controller && !self.absorbs_light(&attack) {
                self.pause_remote_hit(response.kind, attack.hit_integer, now)?;
                // 464970 在装备拥有端也查询目标 +314，只读预估，不提交 HP 和命中历史。
                if !IsMyControlObject(&player.runtime)
                    || Some(attacker) != player.runtime.network_identity
                {
                    return Ok(None);
                }
            }
        }
        let r = &mut player.runtime;
        // 7ACD43 → 4700D0、501600。独立对象取 +2B8 的角色归属，本体与投射物共用。
        let source = if let Some(packet) = immediate {
            packet.owner
        } else {
            r.network_identity
        };
        let owner = source.filter(|id| id[0] == 0x111).map(|id| id[1]);
        if controller && !display_only && !preview && !self.absorbs_light(&attack) {
            if damaging { self.record_active_attacker(source); }
            if object.is_none() && immediate.is_none() && Some(attacker)==r.network_identity {
                use crate::character::equipment_effects::damage::{target_request,TargetRequest};
                match target_request(r.resources.worn_ids[9],r.action.getCurrentSkillIndex(),self.hp,||r.damage.random_value()) {
                    Some(TargetRequest::Hp(hp))=>self.hp=self.requested_hp(hp,now)?,
                    Some(TargetRequest::Status(kind, level, duration)) => {
                        use crate::character::active_status::ActiveStatusSource;
                        let target = self.identity();
                        let source = ActiveStatusSource::character(r)?;
                        let resistance = self.resistance(kind);
                        let states = self.monster_statuses(&r.resources.statuses);
                        if let Some(slot) = states.registered_status(
                            kind, level, Some(duration), u32::from(target[0]), resistance,
                            || r.damage.random_value(),
                        ) && states.set_monster(kind, &slot, source, now)? {
                            states.outgoing.push(source.packet(target, &slot));
                        }
                    }
                    None=>{}
                }
            }
            self.attack_statuses(r, &attack, attacker, None, now)?;
        }
        let mut event = DamageEvent::initial_character(
            seed,
            100,
            HitDirectionContext::back_attack(&attack, hit.direction, facing(self.right)),
            self.training.is_some_and(|t| t.counter) || matches!(self.state, State::Attack(_)),
        );
        event.target_rate_categories = self.data.armor_rates;
        event.hp_damage_addition = attack.weakness_damage(
            r.resources.statuses.room_seed,
            self.hp,
            Some((self.info.monster_type, crate::global::object::IsHellMonster(self))),
        );
        let mut history = self.sync.last_hit.clone();
        event.additional_hit_bonus = history.record(now, source.unwrap_or(attacker), damaging && !display_only);
        let mut defender = self.defense_values();
        defender.critical_resistance -= self
            .reaction
            .runtime
            .physical_vulnerability(GetAttackType(&attack));
        for (v, e) in defender
            .elemental_resistance
            .iter_mut()
            .zip(r.attributes.elemental_damage)
        {
            *v -= e.integer();
        }
        let mut input = DamageCalculationInput {
            attack: attack.clone(),
            attacker: AttackerDamageProperties::from_attack_source(
                r, object.map(|index| &player.objects.instances[index]),
            )?,
            defender,
            event,
            rules: rules.clone(),
        };
        let body = Some(attacker) == r.network_identity;
        if let Some((attack,_)) = creature {
            input.attacker.object_flags = u32::from(dnf_protocol::peer::CREATURE_NETWORK);
            attack.apply(&mut input);
        } else if let Some(creature) = object.and_then(|i| player.objects.instances[i].creature) {
            creature.apply(&mut input);
        } else if body || object.is_some() {
            let bullet = object.is_some_and(|i| player.objects.instances[i].gunner_bullet);
            r.apply_equipment_hit(
                &mut input, self.position(), body, bullet,
                Some((self.info.monster_index, &self.display().categories, self.data.weight)),
            );
        }
        // 道场设置作用于这次攻击的副本。本体和独立物件仍由公共暴击公式计算倍率与随机序列。
        if self.training.is_some_and(|t| t.critical) {
            input.attack.critical_hit = 100. + input.defender.critical_resistance.max(0.);
        }
        // 80A090 的防御响应 2 抑制普通命中特效，仍按其非零比例扣血。
        let mut environment = input.event.room_environment(
            r.attributes.war_room_level, r.attributes.pvp, self.data.war_rates());
        if self.absorbs_light(&attack) {
            let mut value=input.calculate(&mut environment)?;
            if !preview{self.charge_nen_flower(value.damage,now,|| r.damage.random_value())?;}
            value.damage=0;
            return Ok(Some(value));
        }
        let mut value = if damaging && (!immune || response.damage_percent != 0) {
            input.calculate(&mut environment)?
        } else {
            crate::combat::damage::DamageCalculationResult {
                damage: 0, critical: false, recorded_additional_damage: 0,
            }
        };
        if damaging && !immune {
            value.damage = self.data.durability.hit(value.damage);
            value.damage = self.mistylime_damage(&attack,value.damage,controller && !preview,now)?;
        }
        let fort = self.data.szak_guard.is_some() && object.and_then(|i| player.objects.instances.get(i))
            .is_some_and(|o| o.definition.document.categories.iter().any(|c| c == Doc::CATEGORIES[19]));
        value.damage=self.source_guard_damage(value.damage, fort);
        if controller && self.knight.is_some() { self.knight_reflect(&attack,value.damage,r,hit.bounds,now); }
        self.lakius_critical(&mut value);
        if preview {return Ok(Some(value));}
        if controller {self.native_damage_contact(value.damage);self.shavante_damage(value.damage, now);
            if let Some(s)=&mut self.nugol {s.damage=s.damage.wrapping_add(value.damage);}
            if self.piper.is_some() {value.damage=self.piper_damage(value.damage);}
        }
        let percent = response.damage_percent;
        if percent==0 {value.damage=0;}else if damaging && percent!=100 {
            input.event.damage_percent=percent;
            value=input.calculate(&mut environment)?;
            value.damage=self.data.durability.hit(value.damage);
            value.damage=self.mistylime_damage(&attack,value.damage,false,now)?;
            self.lakius_critical(&mut value);
        }
        if !controller {
            return Ok(Some(value));
        }
        let before = self.hp;
        if !display_only {
            self.sync.last_hit = history;
            let was_down = self.state == State::Damage;
            let body = creature.is_none() && object.is_none() && immediate_index.is_none();
            let rigidity = if creature.is_some() {0} else {r.attributes.hit_stun.integer()};
            value.damage=self.apply_damage_with_body(
                body.then_some(&mut *player), body, value.damage,
                request_zero, Some(attacker),
                owner.or(self.control.attacker),
                &attack,
                hit.direction,
                rigidity,
                now,
            )?;
            self.sleep_after_hit(was_down, now)?;
            if self.vilmark.is_some() && !self.ivan() && self.hp > 0 && damaging && !immune {
                self.vilmark_hit(GetXPos(&player.runtime), attacker, value.damage, now)?;
            }
            if self.hp < before && let Some(id) = source {
                self.record_damage(id, value.damage);
            }
        }
        if attack.reports_hit_damage() {
            let report = crate::combat::damage_number::report(
                attacker,
                self.identity(),
                hit.bounds,
                value,
                before,
                self.hp,
                response.kind as u8,
            );
            self.sync.reports.push(report);
            // 944C2E 在伤害结算之后才调用 +27C，非控制端的伤害预估不会经过此处。
            if report.critical && source.is_some() && source == player.runtime.network_identity {
                self.critical_change(player, now);
                if object.is_none() && immediate_index.is_none() {
                    player.priest_critical_report(&report, self.position())?;
                }
            }
        }
        if damaging
            && self.hp > 0
            && let Some(states) = &mut self.statuses
            && let Some(owner) = source
            && !matches!(
                immediate_index,
                Some(crate::character::active_status::StatusAttack::LIGHTNING)
            )
        {
            states.lightning_hit(owner, hit.bounds, || player.runtime.damage.random_value());
        }
        Ok(Some(value))
    }

    /// 目标控制者提交唯一一次生命变更，击杀者来自攻击链，绝不回退到控制者。
    fn apply_damage(
        &mut self,
        damage: i32,
        owner: Option<u16>,
        attack: &AttackInfo,
        direction: MovementDirection,
        rigidity: i32,
        now: i32,
    ) -> Result<()> {
        self.apply_damage_from(false, damage, owner, attack, direction, rigidity, now).map(drop)
    }
    /// +1C4 取直接碰撞者，角色生成的独立物件不沿归属链取得半霸体穿透。
    fn apply_damage_from(&mut self, character:bool, damage:i32, owner:Option<u16>, attack:&AttackInfo,
        direction:MovementDirection, rigidity:i32, now:i32) -> Result<i32> {
        self.apply_damage_with_body(None, character, damage, false, None, owner, attack, direction, rigidity, now)
    }
    /// 怪物的受击直接进入动作，保留 +26C 在确定状态 4 之后、提交 05 之前调整入参的时机。
    fn apply_damage_with_body(&mut self, body:Option<&mut PlayerCharacter>, character:bool, damage:i32,
        request_zero:bool, source:Option<[u16;2]>,
        owner:Option<u16>, attack:&AttackInfo, direction:MovementDirection, rigidity:i32, now:i32) -> Result<i32> {
        // 4C1C82 位于 +314 之后，4C1E02 的 14 通知也取同一结果。
        let damage=self.reaction.runtime.adjust_damage(damage,self.changes.iter().filter_map(|s|s.reduction.map(|p|(s.order,p))));
        self.damage_script_armor(damage);
        // 4C1A40 在受击触发器、扣血和换动作之前查询目标，延迟扣血也使用本击结果。
        let counter = self.counter_attack(attack);
        if let Some(row) = crate::character::equipment_effects::Restore::from_hit(attack, damage, now) {
            self.sync.delayed.push((row, owner));
            self.awake = true;
            self.react_with_body(body, attack, direction, rigidity, counter, character, now)?;
            return Ok(damage);
        }
        self.action_trigger(crate::action::Event::Damage,now);
        self.ai_events.window.add_damage(damage, now);
        if let Some(caster) = &mut self.sorceress {
            caster.hit = Some(now);
            caster.received_cross = 0;
        }
        let requested = if request_zero { 0 } else { self.hp.saturating_sub(damage.max(0)) };
        let hp = self.requested_hp(requested, now)?;
        if hp == 0 && crate::character::hp::fatal_overkill(self.hp, requested, self.max_hp()) {
            self.reaction.runtime.labels.overkill(now);
            self.overkill = owner;
        }
        self.hp = hp;
        self.awake = true;
        if self.hp == 0 {
            self.record_lethal_hit(owner);
            if attack.reacts_to_hit(self.human_armor()) {
                self.queue_damage_sound(attack);
            }
            if let Some(id)=source && self.hold_desperado(id,now)? {return Ok(damage);}
            self.switch(State::Down, now)?;
            if attack.reacts_to_hit(self.human_armor()) && let Some(d) = &mut self.death {
                d.hit(attack, direction);
            }
        } else if !(sky_dragon::lakius(self.info.monster_index) && self.state==State::Custom(0)) && !self.dingo_guarding() && !self.szak_guarding() && !self.knight_reaction_blocked(attack) {
            self.react_with_body(body, attack, direction, rigidity, counter, character, now)?;
        }
        Ok(damage)
    }
    /// 怪物本体和投掷物共用角色的防御、伤害、HP 和受击动作请求。
    fn strike(
        (source, attacker_flags, stuck_on_attack): (&Template, u32, f32),
        attacker: &AttackerDamageProperties,
        identity: [u16; 2],
        position: impl Into<StrikeOrigin>,
        events: &mut Vec<(EquipmentEvent, EventContext)>,
        player: &mut PlayerCharacter,
        rules: &DamageRules,
        attack: &AttackInfo,
        hit_count: usize,
        hit: Contact,
        effects: &mut Vec<HitEffect>,
    ) -> Result<(bool, Option<i32>)> {
        Self::strike_packet((source,attacker_flags,stuck_on_attack),attacker,(identity,identity),position,events,player,rules,attack,hit_count,hit,effects,None,None)
    }
    /// 原 13 已确定 STUCK 和随机种子，接收端复用受击消费者，不再重新抽一次命中结果。
    fn strike_packet(
        (source, attacker_flags, stuck_on_attack): (&Template,u32,f32),attacker:&AttackerDamageProperties,
        (identity, root):([u16;2],[u16;2]),position:impl Into<StrikeOrigin>,events:&mut Vec<(EquipmentEvent,EventContext)>,player:&mut PlayerCharacter,
        rules:&DamageRules,attack:&AttackInfo,hit_count:usize,hit:Contact,effects:&mut Vec<HitEffect>,packet:Option<&HitPacket>,
        body: Option<(&mut Monster, bool, &mut Vec<HitPacket>)>,
    )->Result<(bool,Option<i32>)> {
        let StrikeOrigin { object: position, owner: source_position } = position.into();
        let attack = source.display.enchanted(attack, attacker_flags != MONSTER);
        let attack = attack.as_ref();
        let uid = identity[1];
        let r = &mut player.runtime;
        if !r.can_calculate_hit_damage() || r.hp.dead || r.protected() {
            return Ok((false, None));
        }
        let back_attack =
            HitDirectionContext::back_attack(attack, hit.direction, GetDirection(&r.resources));
        let rate = StuckAttackValues::from(attack).chance(
            hit_count as i32,
            // 4FB05A 的闪避修正取 +2B8。共用父怪物的不同碰撞体不算夹击。
            r.damage.last_hit.recent_other(r.resources.now_ms, root),
            back_attack,
            stuck_on_attack,
            r.stuck_defense(back_attack)?,
            None,
        );
        let stuck = packet.map_or_else(||StuckAttackValues::roll(rate, || r.damage.random_value()),|p|p.stuck);
        // 944736 的攻击者 +268 先于 944751 的受体 +274。被动对象不继承创建者本体回调。
        let mut updated = None;
        let mut transmitted = None;
        if let Some((actor, controller, hits)) = body {
            actor.body_contact_sound(stuck);
            actor.receive_creature_counter(r, controller, stuck)?;
            if !stuck
                && IsMyControlObject(r)
                && let Some(target) = r.network_identity
                && let Some(order) = &mut actor.summoner_support
            {
                order.record_mark_contact(target, hit.bounds);
            }
            if actor.rune_ghost_attack() && let Some(target) = r.network_identity
                && actor.rune_contact(target, r.attributes.integer("[hp max]")?, stuck, r.resources.now_ms)?
                && !controller {
                let p = packet.cloned().unwrap_or_else(|| crate::global::network::SendHitObjectPacket(&mut r.damage, identity, target, hit.bounds, stuck));
                transmitted = Some(p.clone());
                hits.push(p);
            }
            if actor.spirit_body_callback() && let Some(target)=r.network_identity
                && actor.spirit_contact(target,r.position(),r.height,stuck,controller,||r.damage.random_value())
                && !controller {
                let p=packet.cloned().unwrap_or_else(||crate::global::network::SendHitObjectPacket(&mut r.damage,identity,target,hit.bounds,stuck));
                transmitted=Some(p.clone());
                hits.push(p);
            }
            if !controller && actor.dragon_body_callback() && let Some(target) = r.network_identity {
                let p = packet.cloned().unwrap_or_else(|| {
                    crate::global::network::SendHitObjectPacket(
                        &mut r.damage,
                        identity,
                        target,
                        hit.bounds,
                        stuck,
                    )
                });
                if actor.note_dragon_body_contact(&p) {
                    transmitted = Some(p.clone());
                    hits.push(p);
                }
            }
            // 944736 在受体的 +274 之前执行。异席时由受体发 13，只有怪物控制席能提交 17。
            if actor.huntress_trying() && !stuck {
                if controller {
                    actor.huntress_hit(player,player.runtime.resources.now_ms)?;
                } else if IsMyControlObject(r) && let Some(target)=r.network_identity {
                    actor.huntress_scream=false;
                    let p=packet.cloned().unwrap_or_else(||crate::global::network::SendHitObjectPacket(&mut r.damage,identity,target,hit.bounds,stuck));
                    transmitted=Some(p.clone());
                    hits.push(p);
                }
            }
            // 51D914 由受体控制席判交，AE584F 要求实际碰撞源的控制席执行动作回调。
            let r = &mut player.runtime;
            if !controller && transmitted.is_none() && IsMyControlObject(r)
                && actor.act_movement.as_ref().is_some_and(|exec| exec.contacts.is_some())
                && let Some(target) = r.network_identity
            {
                let p = packet.cloned().unwrap_or_else(|| {
                    crate::global::network::SendHitObjectPacket(
                        &mut r.damage, identity, target, hit.bounds, stuck,
                    )
                });
                transmitted = Some(p.clone());
                hits.push(p);
            }
            actor.statue_contact();
            if actor.sius_contact(player)? {
                updated = Some(actor.attack_values());
            }
            if controller && !stuck && actor.dragon_heart() {
                actor.heart_character(player, hit.bounds)?;
            }
        }
        // 4C1660 的防御和伤害共用 94464D 为这次 13 写入的种子。
        let packet = packet.or(transmitted.as_ref());
        let attacker = updated.as_ref().unwrap_or(attacker);
        if attacker_flags == MONSTER
            && let Some(p) = &source.lower_spirit
        {
            let counter = character_counter_attack(attack, GetState(&player.runtime.action));
            p.hit_character(player, identity, attacker, counter, back_attack)?;
        }
        use crate::combat::character_hit::HitCharacter;
        // 94464D 在每次命中时写 +10A498，不能重复使用地图种子。
        let target = player.runtime.network_identity;
        let seed = packet.map(|p|crate::combat::hit_receive::hit_receive_seed(p) as u32).or_else(||target.filter(|_| player.needs_defense_seed(stuck) || (!stuck && player.runtime.has_revenge())).map(|target| {
            let packet = crate::global::network::SendHitObjectPacket(player, identity, target, hit.bounds, stuck);
            crate::combat::hit_receive::hit_receive_seed(&packet) as u32
        }));
        player.runtime.follow_defense(attack, crate::action::Key::Monster(root));
        player.before_defense(crate::combat::character_hit::DefenseHit {
            attack,
            direction: hit.direction,
            contact: hit.bounds,
            stuck,
            seed,
            attacker_flags,
        })?;
        let response = player.defense_against(uid.into(), attack)?.with_ice_wall(player.runtime.common_skills.ice_wall, ObjectFlags(attacker_flags).isMeleeAttack());
        player.runtime.defense_wear(attack, response, stuck);
        let r = &mut player.runtime;
        if stuck {
            if response.kind != 2 {
                effects.push(HitEffect::stuck(hit.bounds, GetYPos(r), hit.direction));
                r.resources.play(attack.hit_sound(true));
            }
            r.on_status_hit(attack, true, true, hit.bounds, root)?;
            let pause = player.after_defense(identity)?;
            player.finish_guard();
            crate::combat::character_hit::finish_target_hit(player,true)?;
            player.receive_hit_appendages(attack, true)?;
            return Ok((true, pause));
        }
        let before_hit = r.hp.value;
        let direction = hit.direction;
        let mut context = EventContext {
            // 4C1B45、4C256D 传直接碰撞者，46463E…464655 取其 +40、+44。
            target: Some(identity),
            categories: source.display.categories.clone(),
            distance: Some(crate::global::motion::GetDistanceObject(r.position(), position, false)),
            counter: character_counter_attack(attack, GetState(&r.action)),
            back_attack,
            ..EventContext::from_attack(attack)
        };
        let counter = context.counter;
        r.record_hit_visuals(attack, back_attack, counter);
        if response.kind != 2 {
            r.resources.play(attack.hit_sound(false));
            r.pause_for_hit(attack.hit_integer)?;
            if attack.has_damage() {
                effects.push(hit.effect(attack, GetYPos(&player.runtime), player));
            }
        }
        let r = &mut player.runtime;
        if attack.active_status.iter().any(|slot| !slot.is_empty())
            || IsValidActiveStatus(r, crate::character::active_status::ActiveStatus::Freeze)
        {
            r.apply_attack_statuses(
                attack,
                crate::character::active_status::ActiveStatusSource {
                    control: Default::default(),
                    // 4C034B 的 +2B8 指向施加异常的所属怪物。
                    identity: Some(root),
                    parent: None,
                    user: false,
                    level: attacker.level.into(),
                    intelligence: attacker.intelligence as i32,
                },
            )?;
        }
        let shielded = response.kind != 3 && r.absorbs_hit(attack);
        let mut shield_damage = 0;
        if (response.damage_percent > 0 || shielded) && attack.has_damage() {
            let seed = packet.map_or_else(||next_time_random(None, &mut r.damage.random.borrow_mut(), &mut r.damage.clock),
                |p|crate::combat::hit_receive::hit_receive_seed(p) as u32);
            let mut event = DamageEvent::initial_character(
                seed,
                response.damage_percent,
                direction != GetDirection(&r.resources),
                counter,
            );
            event.hp_damage_addition =
                attack.weakness_damage(r.resources.statuses.room_seed, r.hp.value, None);
            // 4FE5EC 同样比较 +2B8，4C1E0D → 4BBE26 的 14h 仍写实际攻击物。
            event.additional_hit_bonus = r.damage.last_hit.record(
                r.resources.now_ms,
                root,
                attack.has_damage(),
            );
            let mut input = DamageCalculationInput {
                attack: attack.clone(),
                attacker: attacker.clone(),
                defender: DefenderDamageProperties::initial_character(
                    &r.attributes,
                    r.queue.object_flags,
                    r.level,
                )?,
                event,
                rules: rules.clone(),
            };
            r.resources.equipment_damage.specific.defend(r, &mut input, attacker_flags & 0x11 != 0x11, false);
            r.resources
                .equipment_damage
                .defend(&mut input, r.hp.value, r.resources.statuses.mode, || r.attributes.integer("[hp max]"))?;
            let mut environment = input.event.room_environment(
                r.attributes.war_room_level, source.war_rates(), r.attributes.pvp);
            let mut result = crate::combat::character_hit::calculate_defended(player,&mut input,&mut environment)?;
            let r=&mut player.runtime;
            let before = r.hp.value;
            if shielded {
                shield_damage = result.damage;
                result.damage = 0;
                result.recorded_additional_damage = 0;
                result.critical = false;
            } else {
                result.damage = r.apply_damage_from(attack, result.damage, Some(root))?;
            }
            context.damage = result.damage;
            context.critical = result.critical;
            if attack.reports_hit_damage() && let Some(id) = r.network_identity {
                r.record_damage_report(crate::combat::damage_number::report(
                    identity,
                    id,
                    hit.bounds,
                    result,
                    before,
                    r.hp.value,
                    response.kind as u8,
                ))?;
            }
        }
        let r=&mut player.runtime;
        // 感电派生的 46002 在 52714F…527156 另取 +2B4，怪物所属投射物回到创建者。
        r.on_status_hit(attack, false, true, hit.bounds, root)?;
        // 4C1B48 与 4C2570 分别分派被击与伤害检查，快照不得被同帧下一击覆盖。
        if attack.weapon_damage_apply
            || attack.damage > 0.
            || attack.absolute_damage > 0
            || attack
                .active_status
                .iter()
                .any(|s| !s.is_empty())
        {
            context.contact=Some(hit.bounds.temporary_contact());
            events.extend(context.hit_events(
                before_hit,
                r.hp.value,
                r.attributes.integer("[hp max]")?,
            ));
        }
        if attack.reacts_to_hit(true) {
            let response = if response.kind == 2 { response } else { player.defense_against(uid.into(), attack)? };
            player
                .runtime
                .receive_hit_reaction(attack, response, direction, 0, counter)?;
        }
        if shielded {player.runtime.consume_shield(attack, shield_damage, direction)?;}
        if let Some(seed) = seed {player.runtime.counter_lightning(attack, source_position, seed)?;}
        let pause = player.after_defense(identity)?;
        player.finish_guard();
        crate::combat::character_hit::finish_target_hit(player,false)?;
        player.receive_hit_appendages(attack, false)?;
        Ok((false, pause))
    }
    /// 视野内追击，攻击期间固定朝向。投掷帧即使被较长的一帧跨过也只生成一次。
    fn advance(
        &mut self,
        player: &mut PlayerCharacter,
        map: &CNRDMap,
        rules: &DamageRules,
        now: i32,
        effects: &mut Vec<HitEffect>,
        party: &mut PartyFrame<'_>,
        apcs: &mut [Apc],
    ) -> Result<()> {
        let dt = now
            .wrapping_sub(self.last.replace(now).unwrap_or(now))
            .max(0);
        if self.desperado.is_some(){self.update_desperado(party.controller,now)?;}
        self.enchantments.retain(|e| !e.expired(now));
        self.sync_action_size(now);
        self.update_health_image_rate();
        if self.death.is_some() && self.data.last_action.is_some() {
            self.advance_last_action(party.controller, party.before.iter().chain(party.after))?;
        }
        // 17 注销怪物后，已发射的独立物件继续走自己的 PTL、攻击框和 17。
        let retired = self.acknowledged && !self.is_map_monster() && self.death_ready();
        if !retired && self.state==State::Spirit(22) {
            self.advance_absorption(party,now)?;
            return self.advance_projectiles(player,party,map,now);
        }
        let (dt, paused, mut entered) = if retired {
            if self.objects.instances.is_empty() && self.objects.effects.is_empty() { return Ok(()); }
            // 物件预警的到期派发和判交独立于已注销的召唤者，不再推进本体。
            (0, true, Vec::new())
        } else {
            // 4A7960 部分暂停时已脱离主体的投射物仍推进，主体只消耗恢复后的时间。
            let (dt, paused) = self.object_elapsed(now, dt)?;
            if !paused && self.eye_dying() {
                self.advance_eye_death(player, party, now)?;
            }
            if !paused && std::mem::take(&mut self.native.eye_pending) && party.controller && self.hp > 0 {
                self.switch(State::Custom(3), now)?;
            }
            if !paused && self.guard_height.is_some() {
                self.advance_guard_height(dt, party.controller);
            }
            if !paused && self.soldier_sleeping() {
                self.seek_soldier_target(player, party, apcs, now);
            }
            if !paused && self.advance_knight_wake(now)? {
                self.attacked(player,rules,now,effects,party)?;
                return Ok(());
            }
            if self.chandelier_falling() && self.hp > 0 {
                if !paused { self.advance_chandelier_fall(map, dt, now, party.controller)?; }
                return Ok(());
            }
            if self.state == State::ComeIn {
                if !paused {
                    self.advance_entrance(player, party, apcs, now)?;
                }
                return Ok(());
            }
            // 7ADA1E 先于 7ADB0E 的基类重选。忙碌时仍搜索空目标并消费两个到期间隔。
            if !paused && self.hp > 0 && self.data.action.is_some() {
                self.script_turn(player, party, apcs, map, now)?;
            }
            self.ai_events.window.tick(now);
            let pull=std::iter::once(&*player).chain(party.others.iter().copied()).chain(apcs.iter().map(|a|&a.player))
                .find_map(|actor|actor.suction(self.identity()));
            self.sync_suction(pull,map,if paused{0}else{dt});
            let wave = std::iter::once(&*player).chain(party.others.iter().copied())
                .chain(apcs.iter().map(|a|&a.player)).find_map(|p|p.body_hold(self.identity()));
            self.sync_wave_hold(wave,map,now,party.controller)?;
            let held=self.sync_grab(std::iter::once(&*player).chain(party.others.iter().copied())
                .chain(apcs.iter().map(|a|&a.player)),map,now,party.controller)?;
            self.check_captor(party);
            self.advance_brawler_target(now,map);
            self.sync_hold(now, party.controller)?;
            if !paused && self.state == State::Held && self.act_vertical.is_some() {
                self.advance_act_height(dt, party.controller)?;
            }
            let held = held || self.state == State::Held;
            let paused=paused || held;
            if !paused && self.knight.is_some() { self.advance_knight(player, party, apcs, map, dt, now)?; }
            let mut entered=if held {Vec::new()} else {
                self.advance_reaction(map, now, dt, party.controller)?;
                if !paused && self.zepplin.is_some() { self.advance_zepplin_hover(dt)?; }
                if !paused {self.darksteel_physics(map,dt)?;}
                if !paused { self.advance_act_height(dt, party.controller)?; }
                self.advance_body(now)?
            };
            // 4A8980 先完成 522D60/AD8290，再调用 +194 的派生更新和 50D200。
            if !paused && self.knight.is_some() && self.hp > 0 {
                self.knight_attack_frame(now, party.controller, &mut entered)?;
                self.advance_legion(party.controller, player, now)?;
            }
            if !paused && self.data.thief_chase.is_some() {
                let previous = self.state;
                self.advance_thief_chase(player,party,apcs,now)?;
                if self.state!=previous {entered.clear();}
            }
            if !paused && self.hakudo.is_some() && self.hp>0 {
                self.advance_hakudo(player,party.others,map,party.controller,now,&mut entered)?;
            }
            if !paused && self.tree.is_some() { self.advance_tree(player,party,apcs,now)?; }
            if !paused {self.advance_fallen_guardian(player,party,apcs,now)?; self.advance_naias(player,party,now)?;}
            if !paused && party.controller && self.data.higher_spirit.is_some() { self.advance_higher_spirit(now); }
            if !paused && party.controller && self.data.summon_skill.is_some() {self.contract_warnings();self.advance_contract_support(now,player,party.others);}
            if !paused && party.controller && self.info.monster_index==904 {self.launch_king_laser(player,party,now)?;}
            if !paused && self.casillas.is_some() {
                let old=self.state;
                self.advance_slash(now)?;
                if old!=self.state {entered.clear();}
            }
            if !paused {
                if self.shavante.is_some() {self.advance_shavante(player,party.controller,map,now,dt,&mut entered)?;}
                if self.avalanche.is_some() || self.bones.is_some() {self.ridge_voice(player);}
                self.advance_avalanche(party.controller, now)?;
                if self.bones.is_some() { self.advance_bones(player,party,now)?; }
                self.advance_lower_spirit();
                self.white_cast_frame(&entered);
                self.advance_native_speech(party.controller);
                self.advance_underfoot(player,party,apcs,now)?;
                if self.reinforcement.is_some() {self.advance_entrance_pair(player,party,map,now)?;}
            }
            if !paused { self.advance_flower(player, party, now)?; self.advance_azuriness(player,party,now)?; self.advance_vapor(player,party,map,now)?; self.advance_darksteel(player,party,map,now)?; self.advance_overgrowth(player,party,map,now)?; self.advance_braze(player,party,map,now)?; self.advance_ador(now)?; self.advance_ador_decoy(party.controller,now)?; self.check_flower_transformation(party.controller,now); }
            if !paused && !party.controller && self.golem.as_ref().is_some_and(|g|g.focus.is_some()) {
                self.update_targeting(player,party,apcs,now)?;
            }
            // 7CCE24 用实际水平运动方向更新外观，观察席的速度来自 04h。
            if !paused && self.fighting_spirit.is_some() && self.walking_velocity[0]!=0. {
                self.right=self.walking_velocity[0]>0.;
            }
            if !paused && party.controller && self.nen_flower.is_none() {
                // 50E00E 的 +6C8 在 50E021 的 +6A4 重选之前读取现有目标，攻击中不转身。
                if matches!(self.state, State::Waiting | State::Moving)
                    && !self.knight_defending() // 5017EB 检查 +1E20 为 0，状态 17 保持防御朝向。
                    && !self.rooted() && self.lotus.is_none() && (native_rtti::base_facing(self.info.monster_index) || self.tree.is_some())
                    && let Some((_, [x, _, _])) = self.live_target(player, party, apcs)
                {
                    self.right = self.facing.base_standing(
                        self.right, self.position()[0], x, self.walking_velocity[0],
                    );
                }
                self.update_targeting(player, party, apcs, now)?;
                self.tick_native_ai_mode(now);
                self.mage_summon_mode(now)?;
                if self.native_ai_mode_due(now) {
                    let previous = self.state;
                    self.advance_goblin_mode(now, || player.runtime.damage.random_value())?;
                    self.advance_factory_pursuit(self.control.target.is_some(), now, || player.runtime.damage.random_value())?;
                    if self.zepplin.is_some() && self.hp > 0 { self.zepplin_mode(player, party, apcs, now)?; }
                    if self.piper.is_some() {self.piper_mode(now)?;}
                    if self.info.monster_index==1086 {
                        let goal=self.live_target(player,party,apcs).map(|(_,p)|p);
                        self.rune_mode(goal, now)?;
                    }
                    self.ridge_mode(now, || player.runtime.damage.random_value())?;
                    if self.state != previous { entered.clear(); }
                }
                if self.fighting_spirit.is_some() && self.native_ai_mode_due(now) {
                    self.fighting_spirit_mode(now, party)?;
                }
                if self.rx78.is_some() && self.native_ai_mode_due(now) { self.rx78_mode(now)?; }
                if self.native_ai_mode_due(now) && self.jungle_lugaru() {
                    let previous = self.state;
                    self.lugaru_mode(player, party, apcs, now)?;
                    if self.state != previous { entered.clear(); }
                }
                if self.zombie.is_some() && self.native_ai_mode_due(now) {
                    self.zombie_mode(now)?;
                    self.check_growth(player, party.others);
                }
                if self.hunter.is_some() && self.native_ai_mode_due(now) {
                    self.hunter_mode(self.live_target(player,party,apcs).map(|(_, p)|p),now)?;
                }
                self.vehicle_mode(now, || player.runtime.damage.random_value())?;
                if self.bell.is_none() && self.native_ai_mode_due(now) && zealot::believer(self.info.monster_index) {
                    let previous = self.state;
                    self.zealot_mode(party, now, || player.runtime.damage.random_value())?;
                    if self.state != previous { entered.clear(); }
                }
                self.advance_alert_mode(now)?;
                if self.data.szak_guard.is_some() {
                    let previous = self.state;
                    let target = self.guard_target(player, party, apcs);
                    self.advance_szak(target, now, || player.runtime.damage.random_value())?;
                    if self.state != previous {
                        entered.clear();
                        self.native_ai_mode.due = None;
                    }
                }
            }
            if !paused && self.data.statue.is_some() && self.hp>0 {self.advance_statue(player,party,now)?;}
            if !paused && self.cold.is_some() && self.hp > 0 {
                let previous = self.state;
                self.advance_cold(player, party, apcs, map, now)?;
                if previous != self.state { entered.clear(); }
            }
            if !paused && self.rebirth.is_some() && self.hp > 0 {
                let previous = self.state;
                self.advance_rebirth(player, party, now)?;
                if previous != self.state { entered.clear(); }
            }
            if !paused && self.lord.is_some() && self.hp>0 {
                let previous=self.state;
                self.advance_lord(player,party,apcs,map,now,dt)?;
                if previous!=self.state {entered.clear();}
            }
            if !paused && self.zepplin.is_some() && self.hp > 0 {
                let previous = self.state;
                self.advance_zepplin(party.controller, map, now, dt)?;
                if previous != self.state { entered.clear(); }
            }
            if !paused && self.dragon.is_some() && self.hp>0 {
                let previous=self.state;
                self.advance_dragon(player,party,apcs,map,now,dt)?;
                if previous!=self.state {entered.clear();}
            }
            if !paused && self.golem.is_some() && self.hp>0 {
                let previous=self.state;
                self.advance_golem(player,party,map,dt,now)?;
                if self.hp<=0 {return Ok(())}
                if previous!=self.state {entered.clear();}
            }
            if !paused && self.doll_master.is_some() && self.hp>0 {
                let previous=self.state;
                self.advance_doll_master(player,party,map,dt,now)?;
                if previous!=self.state {entered.clear();}
            }
            if !paused && self.info.monster_index == 1100 && self.hp > 0 {
                let previous = self.state;
                self.advance_night_vision(party.controller, now)?;
                if previous != self.state { entered.clear(); }
            }
            if !paused && self.vilmark.is_some() && self.hp > 0 {
                let old = self.state;
                self.advance_vilmark(player, party, apcs, map, now)?;
                if self.state != old { entered.clear(); }
            }
            if !paused && self.data.speech.tracks_visibility() {
                self.observe_characters(player, party, apcs);
            }
            if !paused && self.zombie.is_some() && self.hp > 0 {
                self.advance_zombie(player,party,apcs,now)?;
            }
            if !paused && self.hunter.is_some() && self.hp>0 {
                self.advance_hunter(player,party,apcs,now)?;
            }
            self.advance_layers(&entered, now)?;
            if !paused && self.nugol.is_some() && self.hp>0 {
                let previous=self.state;
                let target=self.live_target(player,party,apcs).map(|(_,p)|p);
                self.advance_nugol(player,party,map,now,dt,&entered,target)?;
                if previous!=self.state{entered.clear();}
            }
            if !paused && self.info.monster_index==904 {self.king_attack_layers(now,party.controller)?;}
            if !paused && self.data.escape_time.is_some() {self.advance_buffalo_layers(player,now,&mut entered)?;}
            if !paused && self.drake.is_some() {
                let previous=self.state;
                self.advance_drake(player,party,map,now,&mut entered)?;
                if self.state!=previous{entered.clear();}
            }
            if !paused {
                self.action_trigger(crate::action::Event::Tick,now);
            }
            if !paused && self.data.native.is_some() {
                if party.controller
                    && self.info.monster_index == 272
                    && let State::Attack(i) = self.state
                    && self.data.skills[i].index == 2
                    && let Some(key) = self.control.target
                {
                    let x = std::iter::once(&*player)
                        .chain(party.others.iter().copied())
                        .find(|p| {
                            p.runtime
                                .network_identity
                                .map(crate::action::Key::Character)
                                == Some(key)
                        })
                        .map(|p| GetXPos(&p.runtime))
                        .or_else(|| {
                            party
                                .before
                                .iter()
                                .chain(party.after)
                                .find(|m| crate::action::Key::Monster(m.identity()) == key)
                                .map(|m| m.position()[0])
                        });
                    if let Some(x) = x {
                        self.right = self.position()[0] < x;
                    }
                }
                self.advance_ritual_gauge(now)?;
                self.native_frames(player, map, now, dt, &entered, party)?;
            }
            if !paused && self.hp > 0 && party.controller && self.advance_launch(map, dt)? {
                return Ok(());
            }
            (dt, paused, entered)
        };
        let identity = self.identity();
        if !paused && self.knight.is_some() {self.advance_knight_cast(player,party,apcs,now)?;}
        let stuck_on_attack = self.attack_stuck_penalty();
        let stats = (self.statuses.is_some() || self.native.berserk
            || self.has_attribute_changes()).then(|| self.attack_values());
        let actor = player
            .runtime
            .network_identity
            .context("missing battle actor")?[1];
        if self.illusion_duration.is_some() && !paused { self.advance_illusion(party.controller, now)?; }
        if self.nen_flower.is_some() && !paused && self.hp>0 {
            self.advance_nen_flower(player,party.controller,now)?;
        }
        if self.air_machine.is_some() && !paused && self.hp > 0 {
            self.advance_air_unit(player,party,map,apcs,now,dt)?;
        }
        if self.rx78.is_some() && !paused && self.hp > 0 {
            self.advance_rx78(player,party,map,apcs,now,dt)?;
        }
        if self.lantern_runner.is_some() && !paused && self.hp>0 {
            self.advance_lantern_runner(player,party,map,now,dt)?;
        }
        self.advance_projectiles(player, party, map, now)?;
        if self.rx78_detonated() && party.controller {self.finish_rx78(party,now)?;}
        if self.lantern_detonated() && party.controller {self.finish_lantern_runner(party,now)?;}
        self.initialize_native_projectiles(player,party,apcs,now)?;
        self.native_character_contacts(player,party,apcs,rules,effects,now)?;
        if self.info.monster_index==82 {
            for o in &mut self.objects.instances {
                if let Some(child)=o.take_jol_explosion(){self.objects.jol_explosions.push(child);}
            }
            self.publish_jol(player,party,now)?;
        }
        if !paused && self.attaches_on_contact() {
            self.advance_attachment(player,party,map,now,dt,rules,effects)?;
        }
        let team = self.team();
        let hero_team = player.runtime.combat_team();
        let participating = player.runtime.scene_allows_hit();
        let collides = |player: &PlayerCharacter, boxes: &[[i32; 6]], p, right| {
            let r = &player.runtime;
            if !r.can_receive_checked_hit() {
                return None;
            }
            r.resources.motions.current_frame().and_then(|target| {
                intersect_animation_boxes(
                    boxes,
                    p,
                    right,
                    &target.damage_boxes,
                    r.position(),
                    GetDirection(&r.resources) == MovementDirection::Right,
                )
            })
        };
        let mut apc_hits = Vec::new();
        let mut player_hits = Vec::new();
        let owner = self.position();
        for o in &mut self.objects.instances {
            // 6CA31A、6CA372 在受体控制端提交每次收紧，使用独立 ATK，不再次命中接触框。
            if !o.dead && let Some(id) = o.leg_target() && Some(id) != player.runtime.network_identity
                && let Some(remote) = party.others.iter().find(|p|p.runtime.network_identity==Some(id)) {
                // 6CA311 非受体控制席只推进收紧循环，不重复扣血。
                o.leg_attack(remote,map,now)?;
            }
            if !o.dead
                && o.definition.index == 30028
                && let Some((attack, count)) = o.leg_attack(player, map, now)?
            {
                let [x, y, _] = o.position();
                let center = [x, y + 1, GetZPos(&player.runtime) + 55];
                let hit = Contact {
                    bounds: CollisionBox {
                        origin: center.map(|v| v as f32),
                        size: [0.; 3],
                    },
                    direction: o.direction(GetXPos(&player.runtime)),
                    facing: facing(o.motion.right),
                    custom: o.hit_effect,
                };
                let (stuck, _) = Self::strike(
                    (&self.data, o.object_flags(), stuck_on_attack),
                    &stats
                        .as_ref()
                        .unwrap_or(&self.data.attacker)
                        .monster_projectile(o),
                    identity,
                    StrikeOrigin {
                        object: o.position(),
                        owner,
                    },
                    party.equipment_hits,
                    player,
                    rules,
                    &attack,
                    count as usize,
                    hit,
                    effects,
                )?;
                player_hits.push(stuck);
            }
            if !o.dead
                && !o.has_native_contact()
                && !o.target_reports_contact()
                && o.attack_enabled
                && o.attack.is_some()
                // 4FEDBC…4FEE44 由物件 ATK 和运行时队伍决定。MAP 的 hostile 仅标记清房敌人。
                && participating
                && o.can_attack_with_source(team,hero_team,&self.reaction.runtime,false)
                && let Some(bounds) =
                    collides(player, o.attack_box_slice(), o.position(), o.motion.right)
                && AddHitObject(
                    &mut o.history,
                    player
                        .runtime
                        .network_identity
                        .map_or(0, |v| u32::from(v[0])),
                )
            {
                use crate::combat::character_hit::HitCharacter;
                if player.runtime.can_calculate_hit_damage() && player.intercept_projectile(o, bounds)? {
                    continue;
                }
                let Some(attack) = &o.attack else { continue };
                let before = player.runtime.hp.value;
                let (stuck, _) = Self::strike_packet(
                    (&self.data, o.object_flags(), stuck_on_attack),
                    &stats.as_ref().unwrap_or(&self.data.attacker).monster_projectile(o),
                    (o.peer_id.unwrap_or(identity), identity),
                    StrikeOrigin {object:o.position(), owner},
                    party.equipment_hits,
                    player,
                    rules,
                    attack,
                    o.history.objects.len(),
                    Contact {
                        bounds,
                        direction: o.direction(GetXPos(&player.runtime)),
                        facing: facing(o.motion.right),
                        custom: o.hit_effect,
                    },
                    effects,
                    None,
                    None,
                )?;
                #[cfg(test)]
                if let Some(hits) = &mut self.audit_object_hits {
                    hits.push(native_contact::ObjectStrike::sample(o, now, stuck, before, player.runtime.hp.value));
                }
                if player.runtime.hp.value < before && attack.is_hit_number_increasing && !player.charging_stand_alone() {
                    party.score.add(actor, 6, -1);
                }
                player_hits.push(stuck);
                if !stuck
                    && !o.temporary_hit()
                    && IsMyControlObject(&player.runtime)
                    && let Some(target) = player.runtime.network_identity
                    && let Some(order) = &mut self.summoner_support {
                    order.record_mark_contact(target, bounds);
                }
                o.native_contact(player,stuck,now)?;
                // 623830 的 +268 先登记活动目标，第三个参数只传给公共后续回调。
                if o.definition.index==267 && let (Some(id),Some(target))=(o.peer_id,player.runtime.network_identity)
                    && o.bind_cage(target,player.runtime.position(),now)? {
                    o.record_hit(target);
                    if !party.others.is_empty() {
                        party.hits.push(crate::global::network::SendHitObjectPacket(
                            player, id, target, bounds, stuck,
                        ));
                    }
                    continue;
                }
                if !stuck {
                    if o.definition.index == 30009
                        && let (Some(id), Some(target)) =
                            (o.peer_id, player.runtime.network_identity)
                    {
                        let packet = crate::global::network::SendHitObjectPacketWithNoStuck(
                            player, id, target, bounds,
                        );
                        if o.bind_bronze(&packet, player.runtime.position(), now)? {
                            o.record_hit(target);
                            if !party.others.is_empty(){party.hits.push(packet);}
                            continue;
                        }
                    }
                    if o.definition.index == 30028 {
                        o.grab_leg_contact(player, now)?;
                        if !party.others.is_empty()
                            && let (Some(id), Some(target)) = (o.peer_id, o.leg_target())
                        {
                            party.hits.push(
                                crate::global::network::SendHitObjectPacketWithNoStuck(
                                    player, id, target, bounds,
                                ),
                            );
                        }
                    }
                    if let Some(id) = player.runtime.network_identity { o.record_hit(id); }
                }
                o.hit_result(now, stuck)?;
                let r = &mut player.runtime;
                o.resolve_piercing(0, || {
                    next_time_random(None, &mut r.damage.random.borrow_mut(), &mut r.damage.clock)
                })?;
            }
            // 投射物按真正的目标身份记录命中，友方 APC 与玩家在同一角色域内仍是不同的对象。
            for (n, a) in apcs.iter_mut().enumerate() {
                if o.dead || !o.attack_enabled { break; }
                if o.has_native_contact() || o.target_reports_contact() {continue;}
                if a.acknowledged || a.unsummoning() || !IsMyControlObject(&a.player.runtime)
                    || !o.can_attack_with_source(team,a.team,&self.reaction.runtime,false) { continue; }
                if o.attack.is_none() { break; }
                let Some(bounds) = collides(&a.player, o.attack_box_slice(), o.position(), o.motion.right)
                    else { continue };
                let [domain, uid] = a.identity();
                if !AddHitObject(
                    &mut o.history,
                    crate::global::network::GetObjectId([domain, uid]),
                ) {
                    continue;
                }
                use crate::combat::character_hit::HitCharacter;
                if a.player.runtime.can_calculate_hit_damage() && a.player.intercept_projectile(o, bounds)? {
                    break;
                }
                let Some(attack) = &o.attack else { break };
                let before = a.player.runtime.hp.value;
                let direction = o.direction(GetXPos(&a.player.runtime));
                let (stuck, _) = Self::strike_packet(
                    (&self.data, o.object_flags(), stuck_on_attack),
                    &stats.as_ref().unwrap_or(&self.data.attacker).monster_projectile(o),
                    (o.peer_id.unwrap_or(identity), identity),
                    StrikeOrigin {object:o.position(),owner},
                    &mut vec![], &mut a.player, rules, attack, o.history.objects.len(),
                    Contact { bounds, direction, facing: facing(o.motion.right), custom: o.hit_effect },
                    effects, None, None,
                )?;
                apc_hits.push((n, before, stuck));
                o.native_contact(&mut a.player, stuck, now)?;
                if o.definition.index == 267
                    && let Some(id) = o.peer_id
                    && o.bind_cage([domain, uid], a.player.runtime.position(), now)?
                {
                    o.record_hit([domain, uid]);
                    if !party.others.is_empty() {
                        party.hits.push(crate::global::network::SendHitObjectPacket(
                            &mut a.player,
                            id,
                            [domain, uid],
                            bounds,
                            stuck,
                        ));
                    }
                    break;
                }
                if !stuck {
                    o.record_hit([domain, uid]);
                }
                o.hit_result(now, stuck)?;
                let r = &mut a.player.runtime;
                o.resolve_piercing(0, || {
                    next_time_random(None, &mut r.damage.random.borrow_mut(), &mut r.damage.clock)
                })?;
            }
        }
        // 本轮命中回调产生的定向命令必须在实例回收前交给对应的角色。
        if !player_hits.is_empty() || !apc_hits.is_empty() {
            self.objects.resolve_directed(now)?;
        }
        if party.controller && !retired {
            for stuck in player_hits {
                self.actor_ai_event(player, ai::Event::Attack(stuck), now)?;
            }
        }
        for (index, before, stuck) in apc_hits {
            if !stuck {
                apcs[index].monster_event(self, before, true, now)?;
            }
            if party.controller {
                self.actor_ai_event(&apcs[index].player, ai::Event::Attack(stuck), now)?;
            }
        }
        if !self.objects.instances.is_empty() {
            party.projectile_count = self.objects.instances.len();
        }
        if self.dragon_hidden() || self.air_detonated() || self.rx78_detonated() || self.lantern_detonated(){return Ok(())}
        if self.active() && self.hp>0 && !player.runtime.hp.dead && participating && self.nen_flower.is_some() && !self.enemy_of_character(player,hero_team) {
            self.attacked(player,rules,now,effects,party)?;
        }
        if self.active() && self.hp > 0 && !player.runtime.hp.dead && participating && self.team()==hero_team && self.nen_flower.is_none()
            && !self.enemy_of_character(player,hero_team) && player.whip_friend_attack(true).is_some() {
            // 739698 只有允许友方受击的角色本体进入，不能让同行的其他投射物越过敌我过滤。
            self.attacked_by(player,rules,now,effects,party,None)?;
        }
        if self.active() && self.hp > 0 && !player.runtime.hp.dead && participating && self.enemy_of_character(player, hero_team) {
            let previous = self.state;
            self.attacked(player, rules, now, effects, party)?;
            // 受击事件切到另一招时，旧动画进入的帧不能用作新动作的投掷或攻击帧。
            if self.state != previous && matches!(self.state, State::Attack(_)) {
                return Ok(());
            }
        }
        if party.controller && !paused && self.held_by_desperado() && self.state==State::Damage {
            self.land_desperado(now)?;
        }
        if self.hp == 0 || paused {
            return Ok(());
        }
        if let Some(states) = &self.statuses {
            use crate::character::active_status::ActiveStatus;
            let sleeping = states.has(ActiveStatus::Sleep);
            if states.immobilized() || sleeping {
                self.walking_velocity = [0.; 2];
                // 眩晕只阻止自主行动。状态 3、4 仍须结算硬直、落地和反弹。
                if party.controller && states.has(ActiveStatus::Stun) {
                    self.finish_reaction(now)?;
                } else if sleeping && party.controller && !states.immobilized() {
                    self.advance_sleep(now)?;
                }
                return Ok(());
            }
        }
        if self.data.doll.is_some() {self.advance_doll_motion(map,dt,party.controller)?;}
        if self.eye_closed() {
            self.advance_closed_eye(player, party, apcs, now)?;
            return Ok(());
        }
        if let State::Jump(phase)=self.state {
            self.advance_monster_jump(phase,player,party,apcs,map,now,dt,&mut entered)?;
            if self.directional_jump() {return Ok(())}
            // 81CF38…81CF7B 只在第三帧起允许跳跃本体命中。换入状态六时已清空记录，
            // 上升段不接触，长帧跨入下落段也不能追算前两帧的攻击框。
            if !matches!(self.state, State::Jump(_))
                || GetAnimationFrameIndex(&self.animation).is_none_or(|f| f < 3)
            {
                return Ok(());
            }
            entered.retain(|&f| f>=3);
        }
        if matches!(self.state, State::Attack(_)) {
            if self.attaches_on_contact() && self.bite_packet().is_some() { return Ok(()); }
            if self.info.monster_index==1039 && self.bite_packet().is_some() {
                return self.advance_sister(player,party,map,now);
            }
            if self.hold_warp.is_some()
                && (self.advance_hold(player, party, map, now, rules, effects)?
                    || self.advance_warp(player, party.others, map, party.controller, now)?) {
                return Ok(());
            }
            if self.tree_grab_slot().is_some() {
                for &frame in &entered {
                    self.contact_body_frame(player,party,map,now,rules,effects,frame)?;
                    if self.bite_target().is_some() {return Ok(())}
                }
                self.contact_body(player,party,map,now,rules,effects)?;
                if self.bite_target().is_some() {return Ok(())}
                // 819943…81998E 抓空只在原状态八换 ETC 6，不发送松手状态十八。
                if IsEnd(&self.animation) {
                    self.set_extra(6,now,&mut vec![])?;
                    return Ok(())
                }
            }
            if self.hold_slot().is_some() || self.ice_tiger_slot().is_some() {
                if self.info.monster_index==1039 || self.ice_tiger_slot().is_some() || self.bantu_grab_slot().is_some() {
                    for &frame in &entered {
                        self.contact_body_frame(player,party,map,now,rules,effects,frame)?;
                        if self.hold_slot().is_none() && self.ice_tiger_slot().is_none() {return Ok(())}
                    }
                }
                self.contact_body(player, party, map, now, rules, effects)?;
                if self.hold_packet().is_some() || self.bite_packet().is_some() || !matches!(self.state,State::Attack(_)) {return Ok(())}
            }
            if self.data.attack_motion.bantu.is_some() && self.bite_packet().is_some() {
                return self.advance_bantu(player,party,map,rules,effects,now);
            }
            if self.tree.is_some() && self.bite_packet().is_some() {
                return self.advance_tree_grab(player,party,map,rules,effects,now);
            }
            if self.bite_hit(player, party, map, rules, effects, now)? {
                return Ok(());
            }
            let target = self.action_target().and_then(|key| player.objects.action_scene().iter()
                .find(|a| a.key == key).map(|a| a.position)).unwrap_or_else(|| player.runtime.position());
            if party.controller && self.info.monster_index==50062 && let State::Attack(i)=self.state
                && self.data.skills[i].index==2 && self.native.aim.is_none() {
                self.lock_bomb_target(player.objects.action_scene(),now)?;
                if self.state!=State::Attack(i){return Ok(());}
            }
            if self.burrowing() {
                return self.advance_burrow(player,party,now);
            }
            self.derived_effects(player,now)?;
            if self.lotus.is_some() { self.lotus_frame(player,party,apcs,now,&mut entered)?; }
            self.magma_frames(player,now)?;
            if party.controller {
                self.derived_frame(player,party,now,target)?;
            }
            if party.controller && native_rtti::evil_eye(self.info.monster_index) {
                let aim = self.live_target(player, party, apcs).map(|(_,pos)|pos);
                self.eye_frame(map, player, party, now, &mut entered, aim)?;
            }
            let rolling = self.rolling_hunter();
            let launching = rolling
                && party.controller
                && self.attack_motion.axes.is_none()
                && self.attack_motion.extra.is_none()
                && GetAnimationFrameIndex(&self.animation).is_some_and(|f| f >= 1);
            let target = if launching {
                self.rolling_hunter_goal(player, party, apcs)
            } else {
                target
            };
            if self.data.zepplin.as_ref().is_some_and(|p| p.cannon) {
                self.advance_zepplin_cannon(player, party, map, now, dt)?;
                // 8365F0 仅接管发射时机，Fire.ani 的本体框仍走同一条判交路径。
                if !self.zepplin_firing() { return Ok(()); }
            } else if self.advance_attack_motion(
                map,
                now,
                dt,
                &mut entered,
                party.controller,
                target,
                player.runtime.footprint,
                &mut player.runtime.damage.random.borrow_mut(),
            )? {
                return Ok(());
            }
            if rolling {self.rolling_hunter_frame(player,party,map,now,launching)?;}
        }
        if self.act_movement.is_some() && self.advance_act_movement(
            map, now, dt, &mut entered, party.controller, &party.passive_scene(player.objects.action_scene(), self), &mut player.runtime.damage.random.borrow_mut(),
        )? {
            return Ok(());
        }
        if let Some(exec) = &mut self.act_movement {
            if !party.others.is_empty(){
                for p in exec.targets.packets.drain(..) {party.summons.created.push(p.message()?);}
            } else {exec.targets.packets.clear();}
            for (packet, params, time) in exec.winds.drain(..) {
                party.winds.install(&packet, params, time);
                if !party.others.is_empty() {
                    party.summons.created.push(packet.message()?);
                }
            }
        }
        for (_, origin, _, command) in self.objects.outputs.extract_if(.., |v| matches!(v.3, crate::action::Command::Flash(_))) {
            if let crate::action::Command::Flash(parameters) = command {
                player.effects.act_flash(origin, now, parameters);
            }
        }
        if party.controller && !self.attack_body().creations.is_empty()
        {
            self.act_creations(player, party, now)?;
            if let Some(next) = self.act_movement.as_mut().and_then(|e| e.pending.take()) {
                return self.switch(next, now);
            }
        }
        self.append_act_hits(player,apcs,rules,effects,party,now)?;
        // AECEB4..AECF16 对 211 调用 +67C。50BDE6 只由控制者注销无频道行的召唤物。
        if party.controller
            && let State::Attack(_) = self.state
            && let Some(end) = self.attack_body().destroy
            && GetAnimationFrameIndex(&self.animation)
                .or_else(|| entered.last().copied())
                .is_some_and(|f| f >= end)
        {
            if self.is_map_monster() {
                self.request_act_destroy(now)?;
                return Ok(());
            }
            if !party.others.is_empty() {
                party.summons.removed.push(dnf_protocol::peer::ObjectMessage::Destroy(self.identity()).message()?);
            }
            self.confirm_death()?;
            self.death = None;
            return Ok(());
        }
        if let State::Attack(i) = self.state
            && !self.data.skills[i].stationary.is_empty()
            && let Some(frame) = GetAnimationFrameIndex(&self.animation)
        {
            self.throw_stationary(player, party, i, now, frame)?;
        }
        if let State::Attack(i) = self.state
            && !self.data.skills[i].throws.is_empty()
            && !self.cannon_shot() && !self.zepplin_firing()
            && let Some(frame) = GetAnimationFrameIndex(&self.animation)
        {
            // 509BAE 只读本次动画推进后的 +F8，长帧越过多个阈值时按声明顺序处理。
            self.throw_at(player, party, i, now, frame)?;
        }
        if let State::Attack(i) = self.state
            && let Some(frame) = GetAnimationFrameIndex(&self.animation)
        {
            let skill = &self.data.skills[i];
            let sounds = &skill.throw_sounds;
            if !sounds.is_empty() && (!skill.throws.is_empty() || !skill.stationary.is_empty()) {
                let base = self.thrown.len() - skill.stationary.len() - sounds.len();
                for (played, (after, tag)) in self.thrown[base..].iter_mut().zip(sounds) {
                    if !*played && frame > *after {
                        *played = true;
                        player.runtime.resources.play(tag);
                    }
                }
            }
        }
        // 夜叉的 JumpAttack 使用跳跃主体和原槽一的攻击资料，命中结算和普通攻击共用。
        let contact_state = self.state;
        // 附加攻击没有普通技能下标，使用自身 ATK 和当前 ANI，仍只走一遍公共判交。
        // 7D06AE 安装的冲刺攻击只在当前主体有攻击框时参加通用判交。
        let rush_attack = self.tempester_rush_attack().cloned();
        let special_contact = self.zepplin_pressing() || rush_attack.is_some() || (self.illusion_rank>0 && contact_state==State::Waiting) || self.legion_sliding() || (contact_state == State::Custom(0) && golem::spirit(self.info.monster_index))
            || (self.casillas.is_some() && self.data.extra_contact(contact_state).is_some());
        let contact_slot = match contact_state {
            State::Attack(i) => Some(i),
            State::Jump(_) => self.data.attack_slot(1),
            State::Custom(0|3|7) if self.nugol.is_some()=>self.installed_attack,
            State::Moving | State::Waiting if self.hakudo_dog() => self.installed_attack,
            _ => self.wing_bite_slot(),
        };
        if contact_slot.is_some() || special_contact {
            let data = self.data.clone();
            let skill = contact_slot.map(|i| self.attack_skill(&data.skills,i));
            let heading = self.air_heading().cloned();
            let custom_attack = rush_attack.as_deref().or(heading.as_ref()).or_else(|| data.extra_contact(contact_state));
            let replacement = self.changed_motion.clone();
            // 换附加动作后攻击信息仍从原槽取得，帧事件与当前主体使用同一份动作。
            let motion = replacement.as_deref().unwrap_or_else(||self.attack_motion.body(&data,self.state));
            // AED23E → 43E6F0 清除命中记录。停在同一帧时仍可相交，但不能再次重置。
            let active =
                GetAnimationFrameIndex(&self.animation).filter(|f| entered.last() != Some(f));
            for (f, entering) in entered
                .into_iter()
                .map(|f| (f, true))
                .chain(active.map(|f| (f, false)))
            {
                if rush_attack.is_some() && self.animation.clip.frames.get(f).is_none_or(|frame| frame.attack_boxes.is_empty()) { continue; }
                let reset_spine = entering && self.reset_nugol_contact(f);
                if reset_spine || entering && self.act_movement.as_ref().filter(|e|e.evaluated)
                    .map_or_else(||motion.resets.contains(&f),|e|e.resets.contains(&f)) {
                    self.consumed = false;
                    self.champion_contacts.clear();
                    self.grass_history.reset_for_attack();
                    if let Some(contacts) = self.act_movement.as_mut().and_then(|e| e.contacts.as_mut()) {
                        contacts.reset();
                    }
                }
                let attack = custom_attack.or_else(|| skill?.active_attack(motion, self.act_movement.as_deref(), f));
                let Some(attack) = attack else {
                    continue;
                };
                // 本席角色是否已受击不限制队友的接触回报。逐帧记录实际启用的本体攻击框。
                if party.controller && !party.others.is_empty() && attack.attack_enemy
                    && !self.animation.clip.frames[f].attack_boxes.is_empty()
                {
                    let position = self.position();
                    if let Some(contacts) = self.act_movement.as_mut().and_then(|e| e.contacts.as_mut()) {
                        contacts.observe(f, position, self.right);
                    }
                }
                if self.consumed {
                    continue;
                }
                let enchant = self.enchanted_attack(attack);
                let attack = enchant.as_ref().unwrap_or(attack);
                if party.controller {
                    let contacts = self.contact_monsters(player, party, f, attack);
                    if !contacts.is_empty() {
                        party.monster_hit = Some(contacts);
                        return Ok(());
                    }
                }
                if !attack.attack_enemy { continue; }
                if self.pounce_contact() && self.hostile && !self.reaction.runtime.contrite() {
                    self.contact_body_frame(player,party,map,now,rules,effects,f)?;
                    if self.bite_target().is_some() {return Ok(())}
                    if self.consumed {continue;}
                }
                // 507FA0 由攻击者控制席处理本体命中，目标控制席继续结算自己的受击和 HP。
                if party.controller && self.hold_slot().is_none()
                    && (self.illusion_rank>0 || self.display().attack_status().is_some() || self.contact_thunder().is_some() || self.twilight_attack()) {
                    let targets = std::iter::once((&*player,hero_team))
                        .chain(party.others.iter().map(|p|(*p,p.runtime.combat_team())))
                        .chain(apcs.iter().filter(|a|!a.acknowledged && !a.unsummoning()).map(|a|(&a.player,a.team)))
                        .filter(|(p,team)| self.attacks_team(*team,0x111)
                            && collides(p,&self.animation.clip.frames[f].attack_boxes,self.position(),self.right).is_some())
                        .filter_map(|(p,_)|Some((p.runtime.network_identity?,p.runtime.position()))).collect::<Vec<_>>();
                    if self.illusion_rank>0 && !targets.is_empty() && self.detonate_illusion(player,now)? {
                        return Ok(());
                    }
                    for (id,position) in targets {
                        if self.champion_contacts.insert(id) {
                            self.roll_twilight(id, || player.runtime.damage.random_value());
                            self.roll_thunder(position, || player.runtime.damage.random_value());
                            self.champion_actor_hit(player,apcs,party.others,party.summons,id)?;
                        }
                    }
                }
                // 角色受击由目标控制端结算，其他端只播放 05、0C、14，不能把 APC 的受击转给玩家装备。
                for a in apcs.iter_mut() {
                    if a.acknowledged
                        || a.unsummoning()
                        || !self.attacks_team(a.team, 0x111)
                        || !IsMyControlObject(&a.player.runtime)
                    {
                        continue;
                    }
                    let Some(bounds) = collides(
                        &a.player, &self.animation.clip.frames[f].attack_boxes, self.position(), self.right,
                    ) else { continue };
                    let before = a.player.runtime.hp.value;
                    let direction = HitDirectionContext {
                        hit_direction: attack.hit_direction,
                        attacker_flags: MONSTER,
                        attacker_x: self.position()[0],
                        target_x: GetXPos(&a.player.runtime),
                        attacker_facing: facing(self.right),
                        attacker_horizontal_motion: 0,
                    }
                    .direction();
                    self.ador_contact(now);
                    let (stuck, pause) = Self::strike_packet(
                        (&data, MONSTER, stuck_on_attack), stats.as_ref().unwrap_or(&data.attacker), (identity,identity),
                        self.position(), &mut vec![], &mut a.player, rules, attack, 1,
                        Contact { bounds, direction, facing: facing(self.right), custom: None }, effects,
                        None, Some((self, party.controller, party.hits)),
                    )?;
                    if let Some(ms) = pause { self.pause_object(ms, now)?; }
                    self.kane_hit_speech();
                    if self.bones.is_some() {self.looger_hit(party.controller,stuck,now)?;}
                    let changed = self.jump_contact(now)?;
                    self.braze_contact(&mut a.player.runtime.appendages,stuck,now);
                    if !stuck {
                        if party.controller && self.wing_impact(now)? {return Ok(())}
                        a.monster_event(self, before, true, now)?;
                    }
                    if party.controller {
                        self.actor_event(&a.player, ai::Event::Attack(stuck), now)?;
                        self.contact_frame(f);
                        if self.state != contact_state {return Ok(())}
                    }
                    self.consumed = true;
                    if changed { return Ok(()); }
                }
                if self.hold_slot().is_some() || self.tree_grab_slot().is_some() || self.pounce_contact() || !self.hostile || !participating || player.runtime.hp.dead || self.reaction.runtime.contrite() {
                    continue;
                }
                let Some(bounds) = collides(
                    player,
                    &self.animation.clip.frames[f].attack_boxes,
                    self.position(),
                    self.right,
                ) else {
                    continue;
                };
                let before = player.runtime.hp.value;
                self.ador_contact(now);
                let (stuck, pause) = Self::strike_packet(
                    (&data, MONSTER, stuck_on_attack),
                    stats.as_ref().unwrap_or(&data.attacker),
                    (identity, identity),
                    self.position(),
                    party.equipment_hits,
                    player,
                    rules,
                    attack,
                    1,
                    Contact {
                        bounds,
                        direction: HitDirectionContext {
                            hit_direction: attack.hit_direction,
                            attacker_flags: MONSTER,
                            attacker_x: self.position()[0],
                            target_x: GetXPos(&player.runtime),
                            attacker_facing: facing(self.right),
                            attacker_horizontal_motion: 0,
                        }
                        .direction(),
                        facing: facing(self.right),
                        custom: None,
                    },
                    effects,
                    None, Some((self, party.controller, party.hits)),
                )?;
                if let Some(ms) = pause { self.pause_object(ms, now)?; }
                if player.runtime.hp.value < before && attack.is_hit_number_increasing && !player.charging_stand_alone() {
                    party.score.add(actor, 6, -1);
                }
                if party.controller {
                    self.actor_event(player, ai::Event::Attack(stuck), now)?;
                    self.contact_frame(f);
                    if self.state!=contact_state{return Ok(())}
                }
                // 换主体后，本轮旧帧号不能再索引新 ANI。
                self.kane_hit_speech();
                if self.bones.is_some() {self.looger_hit(party.controller,stuck,now)?;}
                if self.jump_contact(now)? { self.consumed=true;return Ok(()); }
                self.braze_contact(&mut player.runtime.appendages,stuck,now);
                self.magma_contact(player,party,attack,bounds,stuck,now)?;
                if !stuck && party.controller && self.wing_impact(now)? {return Ok(())}
                if !stuck && party.controller && self.try_bite(map, player, now)? {
                    return Ok(());
                }
                self.consumed = true;
            }
        }
        if !party.controller {
            return Ok(());
        }
        // 7F5CF0 在公共更新后消费 17 的末帧，不能让通用 Custom 提前回到状态零。
        if self.huntress.is_some() && matches!(self.state, State::Custom(0 | 1)) {return Ok(())}
        // 836C96、8367C2 使用各自的结束条件，不能让 Press.ani 的末帧提前切回待机。
        if self.zepplin.is_some() && matches!(self.state, State::Custom(_)) { return Ok(()); }
        if self.nugol_busy() && matches!(self.state, State::Waiting | State::Custom(_)) {return Ok(())}
        if self.tree_busy(now)? || self.shouting() { return Ok(()); }
        if self.piper.is_some() && self.finish_rat_wave(now)? {return Ok(())}
        if self.casillas.is_some() && self.next_slash(now)? {return Ok(())}
        if self.info.monster_index == 1034 || self.cold_protected() {
            if matches!(self.state, State::Attack(_)) && IsEnd(&self.animation) {
                self.switch(State::Waiting, now)?;
            }
            return Ok(());
        }
        if matches!(self.state,State::Jump(_)) { return Ok(()); }
        if self.finish_reaction(now)? {
            return Ok(());
        }
        if self.lord.as_ref().is_some_and(|s|s.returning || self.state==State::Custom(0)){return Ok(())}
        if self.dragon_busy() {return Ok(())}
        if self.golem.is_some() && self.golem_action(map,dt,now,player)? {return Ok(())}
        if self.legion_sliding() {
            if GetAnimationFrameIndex(&self.animation).is_some_and(|f| f > 1)
                || IsEnd(&self.animation)
            {
                self.switch(State::Waiting, now)?;
            }
            return Ok(());
        }
        if self.air_controls_motion() || self.rx78.as_ref().is_some_and(|r|r.order.is_some() || self.info.monster_index!=60002) {return Ok(());}
        if self.knight_defending() || self.vilmark_busy() {return Ok(());}
        if self.state==State::Spirit(18) {return Ok(())}
        if self.info.monster_index == 1038 && self.state == State::Custom(1) {return Ok(())}
        if self.data.doll.is_some() || self.darksteel_holds_attack() {return Ok(());}
        if self.dogri_controlling() {return Ok(())}
        if self.drake_controls_action() {return Ok(())}
        if let State::Ritual(r) = self.state {
            if !IsEnd(&self.animation) {
                return Ok(());
            }
            if r == Ritual::TombStoneRain {
                self.start_shower(player, party, now)?;
            }
            if r == Ritual::Sacrifice {
                self.native.sacrifice = true;
                return Ok(());
            }
            return self.switch(State::Waiting, now);
        }
        // 87DCB4 在 50D200 前检查独立计时器，允许尚未播完的状态八再次进入自身。
        if self.data.seal.is_some() {
            if IsEnd(&self.animation) && matches!(self.state, State::Attack(_)) {
                self.switch(State::Waiting, now)?;
            }
            return self.advance_seal(party, now);
        }
        if self.buffalo.is_some() && self.buffalo_action(player,map,dt,now)? {return Ok(())}
        if self.dingo_guarding() || self.szak_guarding() {return Ok(())}
        if matches!(self.state, State::Sitting | State::Attack(_) | State::Custom(_))
            && !(self.state==State::Sitting && self.has_native_ai_mode() && self.native_ai_mode_due(now)) {
            if !IsEnd(&self.animation) && (!self.attack_body().command_only || self.command_pending()) {
                return Ok(());
            }
            if self.finish_knight_attack(party.controller,now)? {return Ok(());}
            if self.lotus.is_some() && self.lotus_next(now, ||player.runtime.damage.random_value())? {return Ok(());}
            if self.white_casting() { return self.switch(State::Held, now); }
            // 7AC9C3 → 4BAB60 在 4CC5A7 前只接受状态 0。空帧 ACT 的 05h 待机须独立交付。
            let empty_sit = self.state == State::Sitting && self.animation.clip.frames.is_empty();
            self.switch(State::Waiting, now)?;
            if empty_sit { return Ok(()); }
            // 原生 +194 先于基类的下一轮选招，已到期的指令须先有一次待机更新。
            if self.drake_command_due(now){return Ok(())}
        }
        if let Some(destination) = self.bell_destination(now) {
            self.control.target = None;
            self.refresh_target_regeneration();
            return self.move_to(map, destination, dt, now);
        }
        if self.king_next_attack(now)? { return Ok(()); }
        if self.request_naias_recovery(now)? {return Ok(());}
        if native_rtti::devourer(self.info.monster_index) && self.native_ai_mode_due(now) {
            self.devourer_target(party, now)?;
        }
        // 50B716…50B776 在选取候选前推进检查时钟，目标尚未进入视野也一样。
        // 849A20 与 50B716 共用检查时钟，837 生成的伊凡也按 MOB 的攻击间隔抽取。
        let periodic = self.hall().is_none() && (self.is_map_monster() || self.rune.is_some() || self.rx78.is_some() || self.air_machine.is_some() || self.lantern_runner.is_some() || self.ivan() || self.cold.is_some() || self.dragon.is_some() || self.starfish_actor() || self.data.lower_spirit.is_some() || self.data.summon_skill.is_some()) && self.data.delay.is_some();
        let draw = || {
            let mut clock = player.runtime.damage.clock;
            next_time_random(None, &mut player.runtime.damage.random.borrow_mut(), &mut clock)
        };
        // 820410 按原槽 12 到 15 顺序检查。前一项已提交状态 8 时，+2A8 阻止后续请求。
        if self.state==State::Waiting && self.native_ai_mode_due(now)
            && let Some(mut chances)=self.data.attack_motion.lotus {
            self.advance_native_ai_mode_base(self.control.target.is_some(),now)?;
            if self.native_ai_mode.mode!=23 {self.change_native_ai_mode(23,now)?;}
            // 820305 的槽 14 读取条件回调调整后的 +3010。
            if let Some(value) = self.lotus_chance { chances[2] = value; }
            let mut selected = None;
            for (offset, chance) in chances.into_iter().enumerate() {
                if ((draw() % 300) as i32) < chance && let Some(i)=self.data.attack_slot(12+offset) {
                    selected = Some(i);
                    break;
                }
            }
            self.lotus_mind_enabled(std::iter::once(&*player).chain(party.others.iter().copied())
                .chain(apcs.iter().filter(|a| !a.acknowledged && !a.unsummoning()).map(|a| &a.player)));
            if let Some(i) = selected { return self.switch(State::Attack(i), now); }
        }
        let check_attack = |m: &mut Self| {
            periodic && m.data.action.is_none() && m.attack_check(now, draw)
        };
        let [x, y, _] = self.position();
        let action_target = self.action_target();
        let hero = std::iter::once(&*player)
            .chain(party.others.iter().copied())
            .chain(apcs.iter().filter(|a| !a.acknowledged && !a.unsummoning()).map(|a| &a.player))
            .find(|p| !p.runtime.hp.dead && p.runtime.network_identity.map(crate::action::Key::Character) == action_target);
        let other = party
            .before
            .iter()
            .chain(party.after)
            .find(|m| m.active() && !m.acknowledged && m.hp > 0
                && Some(crate::action::Key::Monster(m.identity())) == action_target);
        let target = if let Some(m) = other {
            m.position()
        } else if let Some(p) = hero {
            p.runtime.position()
        } else {
            self.refresh_target_regeneration();
            check_attack(self);
            if self.tree.is_some() && self.tree_mode(None,now,draw)? {return Ok(())}
            if self.native_ai_mode_due(now) {
                if self.cold.is_some() { self.cold_mode(false, now, draw)?; if self.state==State::Custom(0) {return Ok(());} }
                if self.rebirth.is_some() { self.rebirth_mode(false, now)?; }
                if native_rtti::evil_eye(self.info.monster_index) { self.eye_mode(false, now, draw)?; }
                if island_goblin::ranged(self.info.monster_index) && self.island_mode(None,map.columns() as i32*16,now,draw)? {return Ok(())}
                self.advance_soldier_mode(false, now)?;
                if self.starfish_actor() {self.starfish_mode(false,now)?;}
                if self.sorceress.is_some() { self.sorceress_mode(false, now, draw)?; }
                if self.data.statue.is_some(){self.statue_mode(false,now)?;}
                if self.dragon.is_some(){self.dragon_mode(false,now,draw)?;}
                if self.golem.is_some(){self.golem_ai_mode(false,now)?;}
                if self.doll_master.is_some() {
                    self.doll_ai_mode(false,now)?;
                    self.track_golem(party,now);
                }
                self.advance_ghoul_goliath_ai(false,now,draw)?;
                if self.advance_ador_ai(false,now)? {return Ok(())}
                self.advance_robot_ai(None, now)?;
                if self.advance_underfoot_ai(None,now)? {return Ok(())}
            }
            // 空目标时仍可执行已提交的目的地及不依赖敌人的移动模式。
            if self.data.action.is_some() {
                return self.script_walk(map, dt, now, || player.runtime.damage.random_value());
            }
            if self.rooted() {return Ok(())}
            if self.has_native_ai_mode() {
                if self.native_ai_mode.mode==14 {
                    self.native_mode_walk(map,None,now,||player.runtime.damage.random_value())?;
                    self.walking_velocity=[0.;2];return Ok(())
                }
                let choose_jump=self.warrior_jump().is_some() && self.pending_walk(now).is_none();
                if let Some(request) = self.destination_request(now)? {
                    return self.commit_destination(request, now);
                }
                let walk=self.native_mode_walk(map,None,now,||player.runtime.damage.random_value())?;
                if self.start_spider_jump(walk,now)? {return Ok(())}
                if choose_jump && self.try_warrior_jump(map,walk,now,||player.runtime.damage.random_value())? {return Ok(())}
                return self.move_to(map,walk,dt,now);
            }
            if self.hall().is_some() {
                return self.advance_city_hall(now);
            }
            // 50ED3E 更新目标与 501948 重选方向分开。视野边缘失去目标不会撤回已提交的速度。
            if self.state == State::Moving && let Some(walk) = self.pending_walk(now) {
                return self.move_to(map, walk, dt, now);
            }
            self.control.heading = None;
            return self.switch(State::Waiting, now);
        };
        self.refresh_target_regeneration();
        if self.tree.is_some() && self.tree_mode(Some(target),now,draw)? {return Ok(())}
        if self.native_ai_mode_due(now) {
            if self.cold.is_some() { self.cold_mode(true, now, draw)?; if self.state==State::Custom(0) {return Ok(());} }
            if self.rebirth.is_some() { self.rebirth_mode(true, now)?; }
            if native_rtti::evil_eye(self.info.monster_index) { self.eye_mode(true, now, draw)?; }
            if island_goblin::ranged(self.info.monster_index) && self.island_mode(Some(target),map.columns() as i32*16,now,draw)? {return Ok(())}
            self.advance_soldier_mode(true, now)?;
            if self.starfish_actor() {self.starfish_mode(true,now)?;}
            if self.sorceress.is_some() && self.sorceress_mode(true, now, draw)? { return Ok(()); }
            if self.data.statue.is_some(){self.statue_mode(true,now)?;}
            if self.dragon.is_some(){self.dragon_mode(true,now,draw)?;}
            if self.golem.is_some(){self.golem_ai_mode(true,now)?;}
            if self.doll_master.is_some(){self.doll_ai_mode(true,now)?;}
            self.advance_ghoul_goliath_ai(true,now,draw)?;
            if self.advance_ador_ai(true,now)? {return Ok(())}
            self.advance_robot_ai(Some(target), now)?;
            if self.advance_underfoot_ai(Some(target),now)? {return Ok(())}
        }
        if self.has_native_ai_mode() && self.native_ai_mode.mode==14 {
            self.native_mode_walk(map,Some(target),now,||player.runtime.damage.random_value())?;
            self.walking_velocity=[0.;2];return Ok(())
        }
        if self.hall().is_some() {
            return self.advance_city_hall(now);
        }
        // 501935 → 50195D → 501967。保留前两步的待发请求，普通攻击若成功则覆盖它。
        let destination = self.destination_request(now)?;
        // 501F32…501F3B 的零视野直接通过，不能在目标选定后重新要求坐标完全相等。
        self.awake |= self
            .current_sight().filter(|&v|v!=0)
            .is_none_or(|v| ((x - target[0]) as f32).hypot((y - target[1]) as f32) <= v as f32);
        if !self.awake && self.data.action.is_none() {
            check_attack(self);
            if let Some(request) = destination { return self.commit_destination(request, now); }
            return Ok(());
        }
        // 848A20 追击开关时跟随横向速度，不用角色位置覆盖朝向。
        if self.tree.is_none() && self.zepplin.is_none() && !native_rtti::base_facing(self.info.monster_index) && !vehicle::vehicle(self.info.monster_index)
            && !self.kagel_chasing_switch() && !matches!(self.info.monster_index,76|78) {
            self.right = self.data.direction(self.facing.standing(self.right, x, target[0], self.walking_velocity[0]));
        }
        if self.doll_master.is_some() && self.native_ai_mode_due(now) {
            if self.choose_doll_cast(target,hero,now,draw)? {return Ok(())}
            self.track_golem(party,now);
        }
        if self.data.native.is_some() && self.data.action.is_none() {
            let slot = if check_attack(self) || !periodic {
                let size = match other {
                    Some(m) => m.data.width,
                    None => hero.unwrap().runtime.footprint,
                };
                Some(self.native_candidates(target, now, size))
            } else {
                None
            };
            self.native_decision(map, dt, now, target, slot, || {
                player.runtime.damage.random_value()
            })?;
            return self.aim_vehicle(map, now, player, party);
        }
        if self.data.action.is_some() {
            return self.script_walk(map, dt, now, || player.runtime.damage.random_value());
        }
        // 50195D 先选方向，501967 再抽取攻击。切换攻击时丢弃方向，不额外走一步。
        let choose_jump=self.warrior_jump().is_some() && self.pending_walk(now).is_none();
        let walk = if matches!(destination, Some(underfoot::DestinationRequest::Attack(_))) || self.rooted() {Walk::Direction([0;2])}
            else if matches!(self.info.monster_index,76|78){self.hammer_walk(map,now,draw)}
            else if self.has_native_ai_mode() {self.native_mode_walk(map,Some(target),now,draw)?}
            else {self.tracking_walk(map, target, now, draw)};
        if choose_jump && self.try_warrior_jump(map,walk,now,draw)? {return Ok(())}
        // 冷却中的动作不参与抽取，避免随机通过范围检查时把同一条移动命令反复切回待机。
        if !self.hakudo_dog() && (check_attack(self) || (!periodic && now.wrapping_sub(self.next_attack) >= 0)) {
            // 500550、500562 在 501967 前已提交速度。沿用实际可通行方向检查前后攻击范围。
            self.walk_velocity(map, walk, 0)?;
            let mut candidates = Vec::new();
            let mut targets = Vec::new();
            if !self.data.attack_kinds.is_empty() || self.data.attack_motion.kinol.is_some() {
                use events::AttackTarget as T;
                targets.extend(
                    std::iter::once(&*player)
                        .chain(party.others.iter().copied())
                        .filter(|p| p.runtime.scene_allows_hit())
                        .filter_map(|p| T::actor(p, p.runtime.combat_team())),
                );
                targets.extend(
                    party
                        .before
                        .iter()
                        .chain(party.after)
                        .filter_map(T::monster),
                );
                targets.extend(
                    apcs.iter()
                        .filter(|a| !a.acknowledged && !a.unsummoning())
                        .filter_map(|a| T::actor(&a.player, a.team)),
                );
            }
            // 852A71…852B2F 在基础攻击之外发起的两种落雷不受普通攻击开关控制。
            if self.data.attack_motion.kinol.is_some() && draw() % 100 < 5 {
                self.queue_kinol_command(false);
            } else if self.data.attack_motion.kinol.is_some() {
                if draw() % 100 < 15 {
                    return self.kinol_targets(&targets,party,draw);
                }
                let slot = if draw() % 100 < 8 { Some(2) } else if draw() % 100 < 8 { Some(1) } else { None };
                if let Some(index) = slot && let Some(i) = self.data.attack_slot(index) {
                    let arg = if index == 1 {
                        // 852880…8528D2 在目标附近最多重新取样一百次。
                        let mut point = self.footprint();
                        point.position = target;
                        for _ in 0..=100 {
                            point.position[1] = target[1] + (draw() % 100) as i32 - 50;
                            if IsMovablePosCollisionObject(map, &point, 0, &[]) {
                                break;
                            }
                        }
                        point.position[1]
                    } else {
                        ((draw() % 5) as i32 + 7) * 10
                    };
                    self.switch(State::Attack(i), now)?;
                    self.attack_motion.line = Some(arg);
                    return Ok(());
                }
            }
            if self.rune_blocked(party) {return self.move_to(map, walk, dt, now);}
            for offset in 0..self.data.skills.len() {
                let i = if periodic {
                    offset
                } else {
                    (self.skill + offset) % self.data.skills.len()
                };
                let skill = &self.data.skills[i];
                // 7F7796 只在第 3 行读 +304C，跳过时不消耗该行随机数。
                if skill.index==3 && self.info.monster_index==1091 && !self.huntress_scream {continue;}
                if skill.index==2 && crime_buffalo::general(self.info.monster_index) {continue;}
                if self.info.monster_index==1039 && !self.sister_ready(now) {continue;}
                if skill.index == 4 && !self.kane_ready(now) {continue;}
                if !self.vilmark_slot_enabled(skill.index) {continue;}
                if !self.braze_attack_enabled(skill.index) {continue;}
                if self.info.monster_index==904 && !self.king_slot_enabled(skill.index){continue;}
                if self.knight_attack_enabled(skill.index,now)==Some(false) {continue;}
                if self.vapor_attack_enabled(skill.index,now)==Some(false) {continue;}
                let cooldown=summoner_support::cooltime(self.attack_cooltime(i),self.summoner_cooldown(now));
                if !self.attack_timers[i].ready(cooldown, now) {
                    continue;
                }
                let reaches = if let Some(kind) = self.data.attack_kinds.get(skill.index) {
                    self.attack_kind(skill, kind, targets.iter().chain(party.map_targets), draw)
                } else if !self.data.attack_kinds.is_empty() {
                    // 50B78B…50B7B3 枚举 +2610，不按攻击动画数量补查额外槽。
                    continue;
                } else if let Some(m) = other {
                    m.animation.current_frame().is_some_and(|f| {
                        self.reaches_frame(skill, target, m.data.width[1], &f.damage_boxes, m.right)
                    })
                } else {
                    hero.is_some_and(|p| self.reaches(skill, p))
                };
                if reaches {
                    if periodic {
                        candidates.push(i);
                        continue;
                    }
                    if skill.index==2 && self.warrior.is_some() && !self.can_slam(player,party,apcs,now) {
                        return self.switch(State::Waiting,now);
                    }
                    self.skill = i + 1;
                    self.next_attack = now.wrapping_add(
                        self.data
                            .delay
                            .unwrap_or_else(|| skill.motion.clip.duration_ms()),
                    );
                    return self.switch(State::Attack(i), now);
                }
            }
            // 50B7F1…50B83F 在非空候选表中无符号取余，只有一个候选也消耗随机数。
            if !candidates.is_empty() {
                let choice = player.runtime.damage.random_value() as usize % candidates.len();
                // 867748 在 50B83F 选出攻击以后才判断追摔。86775D 失败回零，不从其余候选补选。
                if self.warrior.is_some() && self.data.skills[candidates[choice]].index==2
                    && !self.can_slam(player,party,apcs,now) {
                    return self.switch(State::Waiting,now);
                }
                if self.info.monster_index == 1086 {return self.rune_attack(candidates[choice], now);}
                if self.lord.is_some() {return self.lord_attack(candidates[choice],target,now)}
                if self.dragon.is_some() {return self.dragon_attack(candidates[choice],target,player,party,now)}
                // 83950B 在进入状态八时再次按目标位置设置朝向，X 相等时向左。
                if self.zombie.is_some() {
                    self.right = x < target[0];
                    self.switch(State::Attack(candidates[choice]), now)?;
                    return self.publish_eye_seed(player, party);
                }
                return self.switch(State::Attack(candidates[choice]), now);
            }
        }
        if let Some(request) = destination { return self.commit_destination(request, now); }
        if self.start_spider_jump(walk,now)? {return Ok(())}
        self.move_to(map, walk, dt, now)
    }

    /// 505E20 直追。5062F0 按 B2C390 返回的下一格覆盖初始攻击范围给出的两轴方向。
    fn approach_direction(&mut self, map: &CNRDMap, target: [i32; 3]) -> [i32; 2] {
        let here = self.position();
        if self.data.attack_kinds.is_empty() || self.data.walk.is_none() {
            return std::array::from_fn(|i| (target[i] - here[i]).signum());
        }
        let mut goal = [target[0], target[1]];
        // 50605A…506166 先按保持距离调整横向目标格，使用 +8 的纵深修正距离。
        if let Some(keep) = self.data.keep_distance {
            let side = if here[0] > target[0] { 1 } else { -1 };
            let distance = f64::from(crate::global::motion::GetDistanceObject(here, target, false));
            let mut column = (target[0] + side * keep) / 16;
            if distance > 0.3 * f64::from(keep) {
                if distance <= 1.4 * f64::from(keep) {
                    column = here[0] / 16;
                }
                column += side;
            }
            goal[0] = column * 16;
        }
        self.control.path.monster_direction(
            map, self.footprint(), goal, self.data.floating_height, &self.passage,
        )
    }

    /// 5004F0 提交方向时即可得到两轴速度，检查攻击范围前不推进坐标或安装步行动画。
    fn walk_velocity(&mut self, map: &CNRDMap, destination: Walk, dt: i32) -> Result<bool> {
        let held = self
            .statuses
            .as_ref()
            .is_some_and(|s| s.has(crate::character::active_status::ActiveStatus::Hold));
        if held {
            self.walking_velocity = [0.; 2];
        }
        let moved = !held && self.data.walk.is_some() && self.follow(map, destination, dt)?;
        // 4CA509 移动状态自身也受 +2FC0 限制，未启动或停止时保留方向。
        // 831500 的车辆只读取 +E8。水平速度落在停止区间时保留车辆朝向。
        if moved && (((self.facing.by_target || self.zepplin.is_some() || vehicle::vehicle(self.info.monster_index))
            && self.walking_velocity[0].abs() > 5.)
            || ((self.rider.is_some() || self.kagel_chasing_switch()) && self.walking_velocity[0]!=0.)) {
            self.right = self.walking_velocity[0] > 0.;
        }
        Ok(moved)
    }

    /// 509027 与普通追踪共用行走、束缚、地图碰撞和状态同步。
    fn move_to(&mut self, map: &CNRDMap, destination: impl Into<Walk>, dt: i32, now: i32) -> Result<()> {
        let moved = self.walk_velocity(map, destination.into(), dt)?;
        self.switch(if moved { State::Moving } else { State::Waiting }, now)
    }
}

/// MAP 常规行和条件行的怪物类型。练习场与普通房间使用相同的编号。
fn map_monster_type(kind: &str) -> Result<u8> {
    match kind {
        "[normal]" => Ok(0),
        "[champion]" => Ok(1),
        "[super champion]" => Ok(2),
        "[boss]" => Ok(3),
        other => anyhow::bail!("unknown monster type {other}"),
    }
}

impl MapCatalog {
    /// DungeonLoader 读取八个整数和复制、类型两组声明。返回本房所有行及下一可用实例编号。
    pub fn monster_rows(
        &self,
        entry: &super::DungeonEntry,
        map: u16,
        members: usize,
        first: u16,
        targets: &[i32],
    ) -> Result<(Vec<MapMonster>, u16)> {
        ensure!((1..=4).contains(&members), "invalid party size");
        let basis = entry
            .script()
            .basis_level
            .context("missing dungeon level")?;
        let mut uid = first;
        let mut monsters = vec![];
        let dungeon = &self
            .maps
            .get(&map)
            .context("missing monster MAP")?
            .map
            .dungeon;
        let ordinary = dungeon.monsters.iter().enumerate();
        let mut extra = Vec::new();
        for &id in targets {
            let before = extra.len();
            for (i, row) in dungeon
                .monster_condition
                .iter()
                .enumerate()
                .filter(|(_, r)| r.index == id)
            {
                extra.push((dungeon.monsters.len() + i, row));
            }
            ensure!(
                extra.len() > before,
                "missing hunt monster {id} on MAP {map}"
            );
        }
        for (line, row) in ordinary.chain(extra) {
            let copies = match row.copy_type.as_str() {
                "[fixed]" => 1,
                "[ratio]" => members,
                "[half]" => members.div_ceil(2),
                other => anyhow::bail!("unknown monster copy type {other}"),
            };
            let level = if row.auto_level != 0 {
                basis
                    .checked_add(row.level)
                    .context("monster level overflow")?
            } else {
                row.level
            };
            ensure!((1..=255).contains(&level), "invalid monster level {level}");
            let kind = map_monster_type(&row.monster_type.kind)?;
            for _ in 0..copies {
                let monster = MapMonster {
                    prefix: 0,
                    list_index: line.try_into()?,
                    monster_unique_id: uid,
                    monster_index: row.index.try_into()?,
                    monster_level: level as u8,
                    monster_type: kind,
                    is_box_monster: 0,
                    box_index: 0,
                };
                monsters.push(monster);
                uid = uid.checked_add(1).context("monster UID overflow")?;
            }
        }
        // 494F64 从独立行号取队伍与坐标，普通 MAP 的静态行须小于 64。
        for (line,row) in dungeon.ai_characters.iter().enumerate(){
            ensure!(line<64,"invalid static APC placement");
            let monster_type=match row.monster_type.kind.as_str(){
                "[normal]"=>5,"[champion]"=>6,"[super champion]"=>7,"[boss]"=>8,
                other=>anyhow::bail!("invalid APC type {other}")
            };
            monsters.push(MapMonster{prefix:0,list_index:line.try_into()?,monster_unique_id:uid,
                monster_index:row.index.try_into()?,monster_level:*self.apc_levels.get(&row.index)
                    .with_context(||format!("unregistered APC {}",row.index))?,
                monster_type,is_box_monster:0,box_index:0});
            uid=uid.checked_add(1).context("APC UID overflow")?;
        }
        ensure!(monsters.len() <= 255, "too many monster instances");
        Ok((monsters, uid))
    }
}

impl Monster {
    /// 先推进在场物件，再处理预警、落地与延时创建。物件独立于来源怪物的当前招式。
    fn advance_projectiles(&mut self,player:&mut PlayerCharacter,party:&mut PartyFrame<'_>,map:&CNRDMap,now:i32)->Result<()> {
        // 64928F、649388 取雨区自身 +50 时钟，怪物本体的命中暂停不停止已登记的雨区。
        if self.native.shower.is_some() {
            self.advance_shower(player, party, map, now)?;
        }
        self.objects.install_native_monster(self.identity(),self.info.monster_index.into(),self.info.monster_type,!self.acknowledged);
        // 运行中的物件按实际来源取得场景，不以创建者所属类或打包批次筛选。
        if !self.objects.instances.is_empty() && self.death.is_none() {
            let scene=self.vapor.scene.clone();
            self.objects.install_monster_source(self.instance_candidate(),if scene.is_empty(){player.objects.action_scene()}else{&scene});
        }
        let creator = self.identity();
        // 空对象表没有属性消费者。预警发射可在本次更新中入队，保留首次需要时读取属性的入口。
        let mut stats = (!self.objects.instances.is_empty()).then(|| self.attack_values());
        if let Some(values) = &stats {
            for o in &mut self.objects.instances {
                if o.definition.index==30009 {
                    o.follow_bronze(std::iter::once(&*player).chain(party.others.iter().copied())
                        .map(|p|(p.runtime.network_identity,p.runtime.position())))?;
                }
                o.refresh_oil_creator(creator, !self.acknowledged, values);
            }
        }
        self.objects.reserved_summons.clear();
        if !self.objects.instances.is_empty() {
            self.objects.reserved_summons.extend(player.objects.summon_ids.iter().copied());
            self.objects.reserved_summons.extend(player.objects.instances.iter().flat_map(|o|std::iter::once(o.id as u16).chain(o.peer_id.map(|id|id[1]))));
        }
        self.objects
            .advance_on_map(now, self.position(), self.hp > 0, Some(map))?;
        if self.drake.is_some(){self.advance_drake_objects(player,party,now)?;}
        // 静止的透明末帧仍占用房间身份，离开逐帧跟踪表时不发送注销。
        self.objects.compact_finished(|id| { party.summons.shots.remove(&id); });
        for id in self.objects.instances.iter().filter_map(|o| o.peer_id)
            .filter(|id| id[0] == dnf_protocol::peer::passive_network(party.seat))
        {
            if player.objects.summon_ids.insert(id[1]) {
                party.summons.shots.insert(id);
            }
        }
        if !self.objects.instances.is_empty() {
            self.publish_followups(player,party,now)?;
            self.advance_mirrors(player,party,now)?;
        }
        for warning in std::mem::take(&mut self.objects.warning_shots) {
            let uid = summon::allocate(player,&Default::default())?;
            let id = [dnf_protocol::peer::passive_network(party.seat),uid];
            let message = self.objects.fire_warning(warning,id,now)?;
            let team=self.team();
            let values = stats.get_or_insert_with(|| self.attack_values());
            if let Some(child)=self.objects.instances.last_mut() {
                child.team=Some(team.into());
                child.inherit_monster(values);
                child.set_monster_creator(creator);
            }
            self.objects.published.insert(id);
            party.summons.shots.insert(id);
            player.objects.summon_ids.insert(uid);
            if !party.others.is_empty() {party.summons.created.push(message);}
        }
        if !self.objects.jol_explosions.is_empty() {self.publish_jol(player,party,now)?;}
        if !self.objects.landed.is_empty() {
            self.publish_impacts(player, party, now)?;
        }
        for child in std::mem::take(&mut self.objects.native_children) {
            self.native_stationary(player,party,now,child.source,child.definition,child.position,child.right.into(),child.level,false)?;
        }
        // 粒子由实际物件类决定，派生物和接收端共用同一入口。
        for o in &mut self.objects.instances {
            o.native_particles(&mut player.particles, now)?;
            player.particles.advance_motion_emitters(o, now)?;
        }
        Ok(())
    }
}

#[cfg(test)]
include!("battle_hooks_test.rs");
