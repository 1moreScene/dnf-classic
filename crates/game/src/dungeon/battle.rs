//! 通知 29 建立的普通怪物实例。动画、受击框、攻击框和投掷帧共用同一个动作时钟。
mod ai;
mod events;
mod act;
mod wind;
mod attack_motion;
mod zealot;
mod city_hall;
mod last_action;
mod revival_actors;
mod vehicle;
pub use zealot::Ritual;
mod apc;
mod path;
pub use apc::Apc;
mod commands;
mod come_in;
mod control;
mod condition;
pub mod death;
mod equipment;
mod monster_equipment;
#[cfg(test)]
mod monster_equipment_test;
mod field;
mod health;
mod height;
mod grab;
mod hit;
mod object_hit;
mod immediate;
mod mp;
use dnf_pvf::monster::MonsterTables;
pub use health::MonsterDifficulty;
mod peer;
mod reaction;
mod summon;
mod hellparty;
pub use hellparty::HellWaves;
use super::{MapCatalog, Room};
use crate::character::equipment_effects::{EquipmentEvent, EventContext, object_distance};
use crate::combat::hit_dispatch::{StuckAttackValues, quantize_hit_contact};
use crate::{
    animation::{AnimationClip, CNRDAnimation},
    attack::AttackInfo,
    character::movement::MovementDirection,
    collision::{CollisionBox, intersect_animation_boxes},
    combat::{
        character_damage::character_counter_attack,
        character_hit::InitialEnvironment,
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
    reaction: reaction::Rules,
    frames: crate::animation::bounds::BodyFrames,
}

impl MonsterResources {
    /// 服务端读取地图目录时不加载 NPK，实际战斗创建模板时才解析首帧。
    pub(super) fn load(pvf: &Archive) -> Result<Self> {
        Ok(Self { reaction: reaction::Rules::load(pvf)?, frames: Default::default() })
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    ComeIn,
    Waiting,
    Moving,
    Attack(usize),
    Ritual(Ritual),
    Knockback(usize),
    Damage,
    Sitting,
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
    queries_passive: bool,
    creations: Vec<act::Creation>,
    movement: Option<Box<crate::action::Program>>,
    colors: BTreeMap<usize, crate::action::ColorChange>,
    destroy: Option<usize>,
    attached: Vec<(crate::passive_object::AttachedClip, [i32; 2])>,
    sounds: Option<Box<crate::action::FrameSounds>>,
    messages: Option<Box<crate::action::Program>>,
    triggers: crate::action::FrameTriggers,
    body: String,
    layers: Vec<String>,
    variations: Vec<Option<[u32; 2]>>,
    clip: Arc<AnimationClip>,
    frame_attacks: BTreeMap<usize, AttackInfo>,
    attack_enabled: BTreeMap<usize, bool>,
    resets: std::collections::BTreeSet<usize>,
}
type AttachedLayers = Vec<(crate::passive_object::AttachedAnimation, [i32; 2])>;

impl Motion {
    /// AE4932…AE497B 到达或跨过指定帧只安装一次，主体循环不重复创建。
    fn attach_frames(&self, layers: &mut AttachedLayers, next: &mut usize, frames: &[usize], now: i32, rotation: f32) -> Result<()> {
        let before = layers.len();
        for &frame in frames {
            while let Some((clip, offset)) = self.attached.get(*next)
                && clip.frame <= frame as i32
            {
                layers.push((clip.start(now, rotation)?, *offset));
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
            sub.clock.advance(now)?;
        }
        layers.retain(|(sub, _)| !sub.clock.finished);
        Ok(())
    }
}

struct Throw {
    object: Projectile,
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
}
impl Skill {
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
            .map(|(_, a)| a)
            .or(self.attack.as_ref())
    }
}

/// 5144C0 的冷却值属于模板，50E5BF…50E685 的计时器和开始标记属于每个实例。
#[derive(Clone, Copy)]
enum AttackTimer {
    Disabled,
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
            Self::Running(t) => now.wrapping_sub(t),
            _ => 0,
        };
        if elapsed > cooltime {
            *self = Self::Ready;
        }
        matches!(self, Self::Ready)
    }
    /// 50E5CD 跳过零值，正在计时的同一槽位不重复启动。
    fn start(&mut self, cooltime: i32, now: i32) {
        if cooltime != 0 && !matches!(self, Self::Running(_)) {
            *self = Self::Running(now);
        }
    }
}
/// 怪物表和通知 29 共同决定头像、分类、名称及精英前缀。
pub struct MonsterDisplay {
    pub name: dnf_pvf::character::TextValue,
    pub face: Option<(String, i32)>,
    pub categories: Vec<usize>,
    pub element: Option<usize>,
}

struct Template {
    scripted_objects: bool,
    last_action: Option<Arc<crate::passive_object::ObjectDefinition>>,
    come_in: Option<Box<come_in::Entry>>,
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
    width: [i32; 2],
    movement_rate: i32,
    attack_speed: i32,
    sight: Option<i32>,
    keep_distance: Option<i32>,
    damage_window: i32,
    attack_kinds: Vec<dnf_pvf::monster::behavior::AttackKind>,
    out_of_targetting: bool,
    delay: Option<i32>,
    attacker: AttackerDamageProperties,
    defender: DefenderDamageProperties,
    resistances: [i32; 18],
    stuck_resistance: i32,
    piercing_resistance: i32,
    hp: i32,
    hp_regeneration: i32,
    hp_regen_rate: [f32; 2],
    mp: mp::Parameters,
    weight: i32,
    die_effect: Option<[i32; 3]>,
}
pub struct Monster {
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
    aura_changes: Vec<dnf_pvf::equipment::ChangeStatus>,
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
    sound_frames: Vec<(State, usize)>,
    pub right: bool,
    pub hostile: bool,
    pub acknowledged: bool,
    death: Option<death::Death>,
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
    grass_history: crate::combat::hit_history::HitHistory,
    /// 当前攻击已投出的对象槽。投掷帧和直接命中独立，换主保留已发记录。
    thrown: Vec<bool>,
    act_movement: Option<Box<act::Movement>>,
    act_vertical: Option<f32>,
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
    condition: Option<[u8; 2]>,
    publish_condition: bool,
    attack_timers: Vec<AttackTimer>,
    last: Option<i32>,
    skill: usize,
    killer: Option<u16>,
    overkill: Option<u16>,
    state_changed: bool,
    sync: peer::Replica,
    control: control::Master,
    summon: Option<summon::Summon>,
}
pub struct Battle {
    pub hell_waves: HellWaves,
    /// 同类附加保留原来源和生效时数值，直到离开范围或对象被移除。
    aura_changes: crate::character::equipment_effects::AuraChanges,
    summon_basis: i32,
    boss_room: bool,
    /// 548380 的脚本组选择与 502F70 的召唤成长分开，召唤物和地图行共用场景难度。
    ai_difficulty: u8,
    pub apcs:Vec<Apc>,
    immediate_attacks: BTreeMap<u16, AttackInfo>,
    map_targets:Vec<events::AttackTarget>,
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
    monster_hit: Option<HitPacket>,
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
                if let Some(life) = object.lifetime() {
                    result.push(Self {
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

enum Origin {
    MapEntrance(MonsterDifficulty, u32),
    Map(MonsterDifficulty, u32),
    Summon(summon::Growth, u8),
}

impl Template {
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
        origin: Origin,
    ) -> Result<Self> {
        let (path, mob) = Doc::load(pvf, paths, info.monster_index)?;
        let level = info.monster_level;
        let mut params = tables.row(mob.ability_table()?, level.into())?;
        // 926BE0 读取原始能力表和恢复端点，后续召唤成长只改变最终上限。
        let hp_regeneration = mp::Parameters::hp_regeneration(&mob, params[5], level.into())?;
        let regeneration = mp::Parameters::regeneration(&mob, params[6], level.into())?;
        let entrance = matches!(origin, Origin::MapEntrance(..));
        let (difficulty, element, ai_difficulty) = match origin {
            Origin::Summon(growth, ai_difficulty) => {
                growth.apply(&mob, &mut params)?;
                (None, None, ai_difficulty)
            }
            Origin::Map(difficulty, seed) | Origin::MapEntrance(difficulty, seed) => (
                Some(difficulty),
                matches!(info.monster_type, 1 | 2).then(|| health::champion_element(&mob, seed)),
                difficulty.difficulty,
            ),
        };
        let mut rates = health::apply_abilities(&mob, &mut params, info.monster_type == 3)?;
        if let Some(difficulty) = difficulty {
            difficulty.apply_speeds(tables, level.into(), &mut rates);
        }
        let categories = mob.categories();
        let hp = health::maximum_hp(tables, &params, &categories, info.monster_type, difficulty)?;
        ensure!(hp > 0, "invalid initial monster HP {hp} in {path}");
        let display = MonsterDisplay {
            name: mob.name()?,
            face: mob.face()?,
            categories,
            element,
        };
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
        // 只装载已随战斗资源收集的 MOB。通行、风力和行为分派不依赖这份物件清单。
        let scripted_objects = difficulty.is_some() && include_str!("battle/monster_act_objects.txt")
            .lines().any(|mob| mob == path);
        let pending=std::cell::RefCell::new(std::collections::BTreeSet::new());
        let load_motion = |tag: &str, index: usize, replacement:Option<&str>| -> Result<Option<Motion>> {
            let mut attached = Vec::new();
            let mut sounds = None;
            let mut messages = None;
            let mut triggers = crate::action::FrameTriggers::default();
            let mut frame_attacks = BTreeMap::new();
            let mut changes = crate::action::FrameAttacks::default();
            let mut creations = Vec::new();
            let mut movement = None;
            let mut queries_passive = false;
            let source = if replacement.is_none() && let Some(source) = mob.resource(&path, tag, index)? {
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
                let doc = dnf_pvf::action::ActionDocument::parse_for_playback(&pvf.read(&owner)?)?;
                let Some(ani) = doc.base_animation().filter(|v| !v.is_empty()) else {
                    return Ok(None);
                };
                let presentation = crate::action::Motion::playback(&doc)
                    .with_context(|| owner.clone())?;
                for sub in &presentation.sub {
                    if let Some(clip) = crate::passive_object::AttachedClip::for_motion(pvf, &owner, sub)? {
                        attached.push((clip, sub.offset));
                    }
                }
                attached.sort_by_key(|(clip, _)| clip.frame);
                sounds = presentation.into_sounds();
                messages = crate::action::Program::monster_messages(&doc);
                triggers =
                    crate::action::FrameTriggers::read(&doc).with_context(|| owner.clone())?;
                if scripted_objects || tag=="[attack motion]" || doc.behaviors.iter().flatten().any(|d|d.tag=="[CHANGE ACTION FILE]"){
                    queries_passive = revival_actors::queries_passive(&doc);
                    movement = act::movement(&doc, scripted_summon, difficulty.is_some(), scripted_objects)
                        .with_context(|| owner.clone())?;
                    if let Some(program)=&mut movement{
                        if scripted_objects {
                            program.bind_monster_objects(&owner, |data| {
                                let index = creations.len();
                                creations.push(act::Creation::load(pvf, &owner, None, data, &creations)?);
                                Ok(index)
                            })?;
                        }
                        program.resolve_action_files(&owner,|slot,file|{pending.borrow_mut().insert((slot,file.to_owned()));})?;
                    }
                }
                if tag == "[attack motion]" {
                    changes = if scripted_summon {
                        crate::action::Program::attack_frames(&doc, true)
                    } else {
                        crate::action::Program::frame_attacks(&doc)
                    }.with_context(|| owner.clone())?;
                    for (frame, data) in changes.creations {
                        creations.push(act::Creation::load(pvf, &owner, Some(frame), data, &creations)?);
                    }
                    for (frame, name) in changes.files {
                        let atk = relative(&owner, &name)?;
                        frame_attacks.insert(
                            frame,
                            AttackInfo::from_script(&pvf.read(&atk)?).with_context(|| atk)?,
                        );
                    }
                }
                relative(&owner, ani)?
            };
            if !source.ends_with(".ani") {
                return Ok(None);
            }
            // 4C9660 允许 ACT 没有实际可用的坐下主体，直接恢复站立。
            if tag == "[sit motion]" && pvf.find(&source).is_err() {
                return Ok(None);
            }
            let ani = Animation::parse(&pvf.read(&source)?).with_context(|| source.clone())?;
            let mut layers = vec![(0, source.clone(), None)];
            for (owner, variation, parts) in equipment.values() {
                for part in parts {
                    if let Some(name) = part.motions.get(tag).and_then(|v| v.get(index))
                        && !name.is_empty()
                    {
                        let path = relative(owner, name)?;
                        // 同版 MetaCowAxe 声明了不存在的 FireBreath.ani，空层不能替换主体。
                        if path.ends_with(".ani") && pvf.find(&path).is_ok() {
                            layers.push((part.layer, path, *variation));
                        }
                    }
                }
            }
            layers.sort_by_key(|v| v.0);
            let (layers, variations) = layers.into_iter().map(|(_, path, v)| (path, v)).unzip();
            Ok(Some(Motion {
                queries_passive,
                creations,
                movement,
                colors: changes.colors,
                destroy: changes.destroy,
                attached,
                sounds,
                messages,
                triggers,
                frame_attacks,
                attack_enabled: changes.enabled,
                resets: changes.resets,
                body: source,
                layers,
                variations,
                clip: Arc::new(AnimationClip::from_animation(&ani)?),
            }))
        };
        let motion=|tag:&str,index:usize|load_motion(tag,index,None);
        let come_in = if entrance {
            Some(Box::new(come_in::Entry::load(&mob, &path, |file| {
                load_motion("[come in motion]", 0, Some(file))
            })?))
        } else {
            None
        };
        let mut skills = vec![];
        let mut continuations = vec![];
        let throws = mob.throws()?;
        let mut kinds = mob.attack_kinds()?;
        let cooltimes = mob.cooltimes()?;
        let id = info.monster_index;
        let hall = city_hall::Parameters::load(pvf, &mob, id)?;
        let native = if zealot::believer(id) || vehicle::vehicle(id) || hall.is_some() {
            let mut extra = BTreeMap::new();
            if let Some(row) = mob.last("[etc motion]") {
                for i in 0..row.values.len() {
                    // 仅预载本派生类实际引用的附加槽。Dawn 的空闲维修槽引用本档未提供的文件。
                    let used = if hall.is_some() {
                        i <= 3
                    } else if vehicle::vehicle(id) {
                        i <= 1
                    } else {
                        match i {
                            0 => matches!(id, 260 | 264 | 60102),
                            1 => matches!(id, 263 | 55008),
                            2 => matches!(
                                id,
                                261 | 262 | 265 | 266 | 55024 | 61433 | 61434 | 50012 | 56417
                            ),
                            4..=6 => true,
                            _ => false,
                        }
                    };
                    if used
                        && !row.values[i].is_empty()
                        && let Some(m) = motion("[etc motion]", i)?
                    {
                        extra.insert(i, m);
                    }
                }
            }
            Some(Box::new(zealot::Native {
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
                let Some(motion) = motion("[attack motion]", i)? else {
                    continue;
                };
                let attack = mob
                    .resource(&path, "[attack info]", i)?
                    .filter(|s| s.ends_with(".atk"))
                    .map(|p| AttackInfo::from_script(&pvf.read(&p)?).with_context(|| p))
                    .transpose()?;
                let mut throws = Throw::load(pvf, &path, &throws, i)?;
                attack_motion::projectiles(pvf, id, i, &mut throws)?;
                if let Some(data) = &native {
                    vehicle::projectiles(pvf, id, i, data.parameter, &mut throws)?;
                }
                let primary = (i == 0 && native.as_ref().is_some_and(|n| n.hall.is_some()))
                    || attack.is_some()
                    || !motion.frame_attacks.is_empty()
                    || !motion.creations.is_empty()
                    || action.is_some() && motion.movement.as_ref().is_some_and(|p|
                        (0..row.values.len()).any(|next|p.attack_successor(next)))
                    || scripted_summon
                    || !throws.is_empty()
                    || (id == 273 && matches!(i, 3 | 4))
                    || (matches!(id, 50012 | 56417) && i == 3);
                if primary || action.is_some() {
                    if let Some(kind) = kinds.get_mut(i) {
                        events::include_attack_boxes(&mut kind.ranges, &motion.clip);
                    }
                    let group = if primary { &mut skills } else { &mut continuations };
                    group.push(Skill {
                        index: i,
                        // 511958…5119D8 未声明攻击种类时按动作数量建表，初始允许使用。
                        enabled: kinds.get(i).is_none_or(|row| row.enabled),
                        cooltime: cooltimes.get(i).copied().unwrap_or_default(),
                        motion,
                        attack,
                        throws,
                    });
                }
            }
        }
        let optional = |tag: &str| mob.last(tag).map(|d| d.integer(0)).transpose();
        // 纯动作也可能是 SET ACTION 的收招。只沿已装入的动作展开，不能将空槽当成新攻击。
        continuations.retain(|next| skills.iter().any(|s| {
            s.motion.movement.as_ref().is_some_and(|p| p.attack_successor(next.index))
        }));
        if !continuations.is_empty() {
            skills.extend(continuations);
            skills.sort_by_key(|skill| skill.index);
        }
        let idle = motion("[waiting motion]", 0)?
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
        let mut resistances = [0; 18];
        for kind in crate::character::active_status::ActiveStatus::ALL {
            if let Some(tag) = kind.resistance_tag()
                && mob.get(tag).is_some()
            {
                resistances[kind as usize] = mob.scaled(tag, level.into())?;
            }
        }
        let down = motion("[down motion]", 0)?;
        let reaction = resources.reaction.parameters(&mob, info, rates.recovery)?;
        let body = height::Body::load(pvf, resources, &mob, &path, &idle, id)?;
        let mut defender = DefenderDamageProperties::base(
            MONSTER,
            level as i8,
            [params[2], params[4]],
            [params[8], params[10]],
        );
        defender.elemental_resistance = mob.elemental_resistances(level.into())?;
        let walk = motion("[move motion]", 0)?;
        let damage = [
            motion("[damage motion 1]", 0)?,
            motion("[damage motion 2]", 0)?,
        ];
        let sitting = motion("[sit motion]", 0)?;
        let attack_motion = attack_motion::Parameters::load(info, &mob, pvf, &path, motion)?;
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
                T::JumpAttack=>("[jump attack motion]",0),
                T::Overturn=>("[overturn motion]",0),
                T::Current=>unreachable!(),
            };
            let value=load_motion(tag,index,Some(&file))?.with_context(||format!("missing motion {file}"))?;
            action_files.insert((slot,file),Arc::new(value));
        }
        let last_action = mob.last("[last action]")
            .and_then(|row| row.values.first())
            .filter(|path| !path.is_empty())
            .map(|last| crate::passive_object::ObjectDefinition::monster_last(
                pvf, id, info.monster_type, &path, last,
            ))
            .transpose()?
            .flatten();
        Ok(Self {
            last_action,
            scripted_objects,
            come_in,
            action_files,
            drop_offset: Self::drop_offset(&mob, id)?,
            action,
            durability: mob.durability()?,
            facing: mob.facing()?,
            armor_rates: DamageEvent::armor_rates(&display.categories),
            physical_stuck_bonus: mob.physical_stuck_bonus(level.into())?,
            // 904CA7 → 5130FA 从 MOB +3D8 取布尔值，不用怪物类别代替。
            hell_monster: optional("[hell monster]")?.unwrap_or_default() != 0,
            body,
            idle,
            attack_motion,
            native,
            walk,
            damage,
            sitting,
            reaction,
            down,
            width,
            movement_rate: rates.movement,
            attack_speed: rates.attack,
            sight: optional("[sight]")?,
            floating_height: optional("[floating height]")?.unwrap_or_default(),
            damage_window: optional("[set damage check]")?.unwrap_or_default(),
            attack_kinds: kinds,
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
            State::ComeIn => self.come_in.as_ref().map(|entry| &entry.motion),
            State::Moving => self.walk.as_ref(),
            State::Knockback(i) => self.damage[i].as_ref(),
            State::Held => self.damage[0].as_ref(),
            State::Damage | State::Down => self.down.as_ref(),
            State::Sitting => self.sitting.as_ref(),
            State::Attack(i) => Some(&self.skills[i].motion),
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
        if !reuse && let MapInfo::Create(data) | MapInfo::Recreate(data) = &room.start.info {
            let rows = &catalog.maps[&room.map_index].map.dungeon;
            let seal = |m: &MapMonster| -> Result<[i32; 3]> {
                let row = rows.special_passive_objects.get(usize::from(m.box_index))
                    .filter(|o| o.contents.iter().any(|c|
                        matches!(c, dnf_pvf::town::dungeon_map::SpecialObjectContent::HellParty(_))))
                    .context("missing hell party object")?;
                ensure!(data.hell_enabled == 1 && room.start.dungeon_flags != 0
                    && m.is_box_monster == 1, "unbound hell party member");
                Ok(row.position)
            };
            let paths = Doc::paths(pvf)?;
            let mut cache = BTreeMap::new();
            let mut seen = std::collections::BTreeSet::new();
            if data.monsters.iter().any(MapMonster::is_apc){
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
                        Apc::from_scripts(
                            pvf,
                            equipment,
                            &rules,
                            script,
                            m.clone(),
                            seal(m)?,
                            100,
                            now,
                        )
                    } else {
                        let row = rows
                            .ai_characters
                            .get(usize::from(m.list_index))
                            .context("unknown APC placement")?;
                        ensure!(
                            m.list_index < 64 && row.index == i32::from(m.monster_index),
                            "invalid APC spawn"
                        );
                        Apc::load(pvf, equipment, &rules, script, m.clone(), row, now)
                    }
                        .with_context(||format!("APC {}",m.monster_index))?;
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
                    let row = rows
                        .placement(m.list_index)
                        .context("unknown map placement")?;
                    ensure!(row.index == i32::from(m.monster_index), "invalid spawn");
                    row.position
                } else {
                    seal(m)?
                };
                let (position, entrance) = come_in::placement(m, position);
                let key = (m.monster_index, m.monster_level, m.monster_type, entrance);
                if let std::collections::btree_map::Entry::Vacant(slot) = cache.entry(key) {
                    slot.insert(Arc::new(
                        Template::load(
                            pvf,
                            &paths,
                            m,
                            &catalog.monster_tables,
                            &catalog.monster_resources,
                            if entrance {
                                Origin::MapEntrance(room.monster_difficulty, room.start.map_random_seed)
                            } else {
                                Origin::Map(room.monster_difficulty, room.start.map_random_seed)
                            },
                        )
                        .with_context(|| format!("MOB {key:?}"))?,
                    ));
                }
                let data = cache[&key].clone();
                if m.prefix == 0 {
                    monsters.push(Monster::spawn(data, m.clone(), position, rows.hostile(m.list_index), now)?);
                } else {
                    hell_waves.waiting.entry(m.prefix).or_default().0.push((m.clone(), data));
                }
            }
        }
        let mut score = super::score::Score::default();
        score.spawn(monsters.len()+apcs.iter().filter(|a|a.hostile()).count());
        Ok(Self {
            hell_waves,
            apcs,
            monsters,
            ai_difficulty: room.monster_difficulty.difficulty,
            summon_basis: room.monster_difficulty.basis,
            boss_room: room.monster_difficulty.boss_position == Some(room.start.position),
            aura_changes: Default::default(),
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
            &Doc::paths(pvf)?,
            &m,
            &self.tables,
            &self.monster_resources,
            Origin::Map(room.monster_difficulty, room.start.map_random_seed),
        )?;
        let mut monster = Monster::spawn(Arc::new(template), m, point, true, now)?;
        let extra = self
            .roster
            .members
            .iter()
            .flatten()
            .count()
            .saturating_sub(1) as i32;
        monster.sight = monster.data.sight.map(|s| s.wrapping_add(50 * extra));
        monster.set_master(Some(self.roster.host), now);
        self.check_spawn_after_boss(&mut monster)?;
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
        self.score.tick(now);
        self.equipment_hits.clear();
        self.death_effects.clear();
        self.retire_summons(player, others);
        self.distribute(player, others, now);
        // 门的 TIL 和场景物件已安装，先校正控制对象，再让 AI、碰撞和 04 使用同一位置。
        for m in &mut self.monsters {
            if m.active() && m.master() == Some(self.roster.local) && m.control.check_position {
                m.control.check_position = false;
                m.resolve_blocked_position(map);
            }
        }
        self.advance_wind(player, map, now);
        self.prepare_ai_events(player, others, now)?;
        self.resolve_controlled_areas(player, now, !others.is_empty())?;
        self.advance_dual_hit(player, now, !others.is_empty())?;
        let player_object_count = player.objects.instances.len();
        let seat = self
            .roster
            .members
            .iter()
            .position(|a| *a == Some(self.roster.local))
            .context("missing battle seat")? as u8;
        for i in 0..self.monsters.len() {
            let (before, rest) = self.monsters.split_at_mut(i);
            let (m, after) = rest.split_first_mut().unwrap();
            if !m.active() {
                m.animation.advance(now)?;
                continue;
            }
            let controller = m.master() == Some(self.roster.local);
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
            if controller {
                m.take_control(now)?;
                if m.control.pending_sweep {
                    m.finish_boss_sweep()?;
                }
                m.check_lifetime(now)?;
            }
            m.advance_equipment(now, controller)?;
            m.advance(player, map, &self.rules, now, &mut self.effects, &mut party, &mut self.apcs)?;
            if m.native.hall.is_some() {
                m.finish_city_hall_frame(now);
            }
            player.check_landing(m.identity(), m.position(), m.landed_after_bounce(), now)?;
            if m.active() && !m.acknowledged && m.hp>0 {
                for a in &mut self.apcs{
                    if (a.team==0 || self.roster.groups.is_some()) && !a.acknowledged && !a.unsummoning() && a.player.runtime.controlling
                        && !a.player.runtime.hp.dead && m.enemy_of_character(&a.player, a.team) {
                        let hp = a.player.runtime.hp.value;
                        if m.attacked(&mut a.player,&self.rules,now,&mut self.effects,&mut party)? {
                            a.monster_event(m, hp, false, now)?;
                        }
                        if m.hp==0{break;}
                    }
                }
            }
            for (state, frame) in m.sound_frames.drain(..) {
                if let Some(sounds) = &m
                    .changed_motion
                    .as_deref()
                    .filter(|_| m.state == state)
                    .unwrap_or_else(|| m.data.motion(state))
                    .sounds
                    && let Some(tag) =
                        sounds.choose(frame as i32, &mut player.runtime.damage.random.borrow_mut())
                {
                    player.runtime.resources.play(tag);
                }
            }
            let projectiles = party.projectile_count;
            if let Some(packet) = party.monster_hit.take()
                && self.monster_hit(player, self.roster.local, &packet, now)?
                && !others.is_empty()
            {
                self.hits.push(packet);
            }
            if projectiles != 0 {
                self.resolve_projectiles(i, projectiles, player, now, !others.is_empty())?;
            }
        }
        player.objects.finish_area_hits();
        for a in &mut self.apcs {
            if a.player.runtime.controlling { a.player.objects.finish_area_hits(); }
        }
        self.dispatch_commands(player,now);
        let mut deaths = vec![];
        for m in &mut self.monsters {
            m.advance_death(now, &mut self.death_effects);
            m.update_armor(now);
            if let Some(killer) = m.overkill.take()
                && m.is_map_monster()
            {
                self.score.add(killer, 3, 1);
            }
            // killer 只在控制端实际扣到零时写入。若同批收包中 13 后紧跟 06，仍需提交已发生的击杀。
            if m.is_map_monster()
                && !m.acknowledged
                && m.death_ready()
                && let Some(killer) = m.killer.take()
            {
                deaths.push((m.info.clone(), killer));
            }
        }
        self.finish_summons()?;
        self.advance_apcs(player,others,map,now,&mut deaths)?;
        self.update_conditions(now);
        Ok(deaths)
    }
}

struct MonsterHit {
    object: Option<usize>,
    immediate_owner: Option<[u16; 2]>,
    immediate_index: Option<u16>,
    attacker: [u16; 2],
    attack: AttackInfo,
    hit: Contact,
    now: i32,
    controller: bool,
    seed: u32,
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
        let direction = if attack.hit_attack_type == 1 {
            self.facing.opposite()
        } else {
            self.direction
        };
        let damage = &mut player.runtime.damage;
        let large =
            next_time_random(None, &mut damage.random.borrow_mut(), &mut damage.clock) & 1 == 0;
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
    /// 通知 29 和 16 共用 MOB 参数、初始动画、命中历史及控制时钟。
    fn spawn(
        data: Arc<Template>,
        info: MapMonster,
        position: [i32; 3],
        hostile: bool,
        now: i32,
    ) -> Result<Self> {
        let state = if data.come_in.is_some() { State::ComeIn } else { State::Waiting };
        let animation = CNRDAnimation::new(data.motion(state).clip.clone(), now)?;
        let mut monster = Self {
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
            aura_changes: Vec::new(),
            held: None,
            wave_held: None,
            suction: None,
            attack_motion: Default::default(),
            reaction: reaction::Reaction::new(&data.reaction),
            sight: data.sight,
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
            right: true,
            hostile,
            acknowledged: false,
            death: None,
            contact: None,
            objects: ObjectWorld::default(),
            object_particles: None,
            position: position.map(|v| v as f32),
            walking_velocity: [0.; 2],
            field: Default::default(),
            awake: false,
            consumed: false,
            grass_history: Default::default(),
            thrown: Vec::new(),
            act_movement: data.motion(state).movement.as_deref()
                .map(|p| Box::new(act::Movement::new(p, now))),
            act_vertical: None,
            act_color: None,
            column_hit:None,
            next_attack: now,
            outline: Default::default(),
            armor: None,
            created: now,
            next_think: now,
            next_destination: now,
            destination_mode: None,
            ai_events: events::Events::new(data.damage_window, now),
            route: apc::movement::Route::new(now),

            bell: None,
            native: Default::default(),
            condition: None,
            publish_condition: false,
            last: None,
            skill: 0,
            killer: None,
            overkill: None,
            state_changed: true,
            sync: Default::default(),
            control: Default::default(),
        };
        if state == State::ComeIn {
            monster.prepare_entrance(now)?;
        }
        if monster.hall().is_some() {
            monster.native.hall = Some(Box::new(city_hall::Instance::new(now)));
        }
        monster.start_commands(now);
        monster.action_trigger(crate::action::Event::Enter,now);
        Ok(monster)
    }

    /// 固定类的零移速单位仍可声明移动动作，不能以受击框宽度将 MAP 锚点推回可行走区域。
    fn fixed_position(&self) -> bool {
        self.data.movement_rate == 0 && self.data.display.categories.contains(&24)
    }

    /// HUD、对等包和死亡时钟都使用同一个最终最大生命值。
    pub fn max_hp(&self) -> i32 {
        self.equipment_value(13, self.data.hp).max(1)
    }

    /// 只读展示资料，实例 HP 与控制权始终归实际对象所有。
    pub fn display(&self) -> &MonsterDisplay {
        &self.data.display
    }

    /// 4CBE14 取待机主体首帧测量身高，不随当前动作和装备图层变化。
    pub fn idle_body(&self) -> &str {
        &self.data.idle.body
    }

    /// 与角色共用 DamageRuntime，显示时不必从当前动作或评分推测上一击。
    pub fn hit_labels(&self) -> &crate::combat::hit_effect::HitLabels {
        &self.reaction.runtime.labels
    }

    /// 4AB050 与 4AB130 读取活动对象和怪物表，按战斗身份保留地图怪物与已登记召唤物。
    pub fn object_candidate(&self) -> Option<crate::action::Candidate> {
        (self.active() && !self.acknowledged && self.hp > 0).then(|| self.instance_candidate())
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
            ai_target: self.control.target,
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
        let offset = self.data.drop_offset;
        [x.wrapping_add(offset), y.wrapping_add(offset), z]
    }
    /// 受击判定与描边读取同一个主体 ANI 帧。
    fn super_armor(&self) -> bool {
        // 5B944C 在受控期间覆盖受击类型，5B96FB 解除，防止普攻打断牵引。
        self.state == State::Held && self.suction.is_some()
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
        let declared = self.super_armor();
        self.armor = self.outline.sample(declared, declared, now.wrapping_sub(self.created), 0.);
    }
    /// 装备可能有负图层，缩放只能作用于主体所在层。
    pub fn body_layer(&self) -> usize {
        let motion = self.attack_body();
        motion.layers.iter().position(|p| p == &motion.body).expect("monster body")
    }
    /// 8151D0 的构造参数和 EQU 的 variation 都属于当前装备，不能按 ANI 路径共用。
    pub fn layer_variation(&self, layer: usize) -> Option<[u32; 2]> {
        self.attack_body().variations[layer]
    }
    /// 按图层序返回主体和装备动画。
    pub fn layers(&self) -> &[String] {
        &self.attack_body().layers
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
        self.acknowledged = true;
        Ok(())
    }
    /// 5AB919 使用怪物自己的动作时钟读取主体颜色及缩放。
    pub fn action_color(&self) -> Option<([u8; 4], f32)> {
        let now=self.last.unwrap_or(self.created);
        let base=self.act_color.as_ref().and_then(|c|c.sample(now));
        // 5C6610、5C6870 命中附加效果存活 600 毫秒，首尾分别渐入、淡出 100 毫秒。
        if let Some(age)=self.column_hit.and_then(|hit|hit.age(now)){
            let alpha=120*age.min(600-age).min(100)/100;
            return Some(([255,255,255,alpha as u8],base.map_or(1.,|(_,scale)|scale)));
        }
        base
    }
    /// 50E979 驱动主体退出，不能等待倒地 ANI 的长停留帧。
    pub fn visible(&self) -> bool {
        self.hp > 0
            || !self.death_ready()
                && (self.is_map_monster() || !self.acknowledged)
                && self.alpha() > 0
    }
    /// 4C8EB0 的来源 1 同时用于轴速度和步行动画，最终属性至少为 1。
    fn movement_rate(&self) -> i32 {
        let rate = self.modified("[move speed]", self.data.movement_rate);
        if self.native.berserk {
            ((rate as f32 * 1.3) as i32).max(1)
        } else {
            rate.max(1)
        }
    }

    /// 4CC35A 步行取来源 1，4CB892 普通攻击取来源 2。待机、受击和倒地保留新时钟原速。
    fn motion_speed(&self, state: State) -> Option<f32> {
        let rate = match state {
            State::Moving => self.movement_rate(),
            State::Attack(_) => self.modified("[attack speed]", self.data.attack_speed).max(1),
            _ => return None,
        };
        Some(crate::character::movement_control::animation_speed_percent(rate))
    }

    /// 同一次移动不重复重置时钟，受击和攻击重新进入时重置命中闩锁。
    fn switch(&mut self, state: State, now: i32) -> Result<()> {
        self.switch_at(state, now, None)
    }

    /// 阶段切换先定位主体再触发事件，避免反弹、躺地时重复触发首帧。
    fn switch_at(&mut self, state: State, now: i32, seek: Option<i32>) -> Result<()> {
        if state != self.state
            || matches!(
                state,
                State::Knockback(_) | State::Damage | State::Attack(_)
            )
        {
            if !matches!(state, State::Knockback(_) | State::Damage) {
                self.reaction.clear();
            }
            self.death = (state == State::Down && !self.summon.as_ref().is_some_and(|s| s.exiting))
                .then(|| death::Death::new(self, now));
            self.action_trigger(crate::action::Event::Exit,now);
            if matches!(state, State::Damage | State::Down | State::Held) {
                self.act_vertical = None;
            } else if self.position[2] > 0. && self.attack_motion.axes.is_some() {
                self.act_vertical = self.attack_motion.axes.map(|axes| axes[2].velocity);
            }
            self.entrance_object = None;
            self.start_attack_motion(now);
            self.changed_motion = self.action_files.get(&self.action_slot(state)).cloned();
            let mut clip = self.initial_attack_body(state).clip.clone();
            if state == State::Down && clip.looping {
                Arc::make_mut(&mut clip).looping = false;
            }
            self.animation = CNRDAnimation::new(clip, now)?;
            self.attached.clear();
            self.next_attachment = 0;
            if let Some(speed) = self.motion_speed(state) {
                self.animation.set_speed(speed)?;
            }
            let previous = std::mem::replace(&mut self.state, state);
            if state != State::Moving {
                self.walking_velocity = [0.; 2];
            }
            if !matches!(state, State::Moving | State::Waiting) {
                self.native.movement = None;
            }
            if self.data.native.is_some() { self.enter_native(previous,now)?; }
            self.start_commands(now);
            self.state_changed = true;
            self.consumed = false;
            self.grass_history.reset_for_attack();
            self.thrown.clear();
            self.act_movement = self
                .attack_body()
                .movement
                .as_deref()
                .map(|program| Box::new(act::Movement::new(program, now)));
            if let State::Attack(i) = state {
                let skill = &self.data.skills[i];
                self.thrown.resize(
                    skill.throws.len() + self.attack_body().creations.len(),
                    false,
                );
                self.attack_timers[i].start(self.data.skills[i].cooltime, now);
            }
            let frames = if let Some(first) = seek {
                self.animation.seek_to_frame(first, now)?;
                self.animation.advance(now)?.into_iter().filter(|&i| i as i32 >= first).collect()
            } else {
                self.animation.advance(now)?
            };
            if let Some(exec) = &mut self.act_movement {
                exec.initial.extend(frames.iter().copied());
            }
            self.enter_triggers(&frames, now, true)?;
        }
        Ok(())
    }
    /// 状态包保留 MOB 原始动作下标，换文件和触发器指向同一个槽。
    fn action_slot(&self, state: State) -> crate::action::TriggerAction {
        use crate::action::TriggerAction as T;
        match state {
            State::Ritual(r) => T::Custom(r.motion()),
            State::Attack(i) => T::Attack(self.data.skills[i].index),
            State::ComeIn => T::Current,
            State::Waiting => T::Stay,
            State::Moving => T::Move,
            State::Knockback(i) => T::Damage(i),
            State::Held => T::Damage(0),
            State::Damage | State::Down => T::Down,
            State::Sitting => T::Sit,
        }
    }
    /// AE3670 的开关、时钟与当前动作分离，受击和攻击成功同样可写其他动作。
    fn action_trigger(&mut self, event: crate::action::Event, now: i32) {
        use crate::action::Event;
        let action = self.action_slot(self.state);
        if event == Event::Damage && let Some(exec) = &mut self.act_movement {
            exec.damage += 1;
        }
        if event == Event::AttackSuccess
            && let Some(exec) = &mut self.act_movement
        {
            exec.successes.push(exec.hit.take());
        }
        let frame = match event {
            Event::Frame(n) => n as i32,
            _ => self.animation.frame.map_or(-1, |n| n as i32),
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
        if installing {self.action_trigger(Event::Enter,now);}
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

            if motion.sounds.as_ref().is_some_and(|sounds| sounds.contains(frame)) {
                self.sound_frames.push((self.state, frame));
            }
        }
        let next = self.next_attachment;
        motion.attach_frames(&mut self.attached, &mut self.next_attachment, frames, now, self.animation.rotation)?;
        // 4C9213 → AE3CA0 同时调整主体和已挂接的 ACT 子动画。
        if self.next_attachment != next {
            for (sub, _) in &mut self.attached {
                sub.clock.change_speed(self.animation.speed_percent, now)?;
            }
        }
        Ok(())
    }

    /// 先推进已有附层，再安装本次刚经过的帧，避免新建的时钟重复走过同一段时间。
    fn advance_layers(&mut self, frames: &[usize], now: i32) -> Result<()> {
        Motion::advance_layers(&mut self.attached, now)?;
        self.enter_triggers(frames, now, false)
    }
    /// 原 4CA1AF、4C8C80 使用状态 0 的直行和斜行参数，移动属性为千分比。04 发送同一速度。
    fn follow(&mut self, map: &CNRDMap, target: [i32; 3], dt: i32) -> Result<bool> {
        use crate::character::movement::walking_parameters;
        use crate::physics::{AxisMotionState, MotionAxis, round_coordinate};
        if self.fixed_position() {
            self.walking_velocity = [0.; 2];
            return Ok(false);
        }
        let rate = self.movement_rate();
        let parameters = walking_parameters([1.; 2])?;
        let mut footprint = self.footprint();
        let mut remaining = dt;
        // 只细分匀速位移。按游戏时钟的整毫秒交错推进两轴，拐角和斜转直不会等到下次绘制。
        loop {
            let mut directions = [MovementDirection::Stopped; 2];
            for axis in 0..2 {
                let to = target[axis];
                let from = footprint.position[axis];
                let delta = to as f32 - self.position[axis];
                let previous = self.walking_velocity[axis];
                if delta == 0. || (to == from && previous * delta <= 0.) {
                    continue;
                }
                let positive = delta > 0.;
                // 从静止起步或反向时先检查相邻整数。否则贴墙时不足半像素的步长会被反复当成起步。
                if previous == 0. || (previous > 0.) != positive {
                    let mut next = footprint;
                    next.position[axis] += if positive { 1 } else { -1 };
                    if !map.can_place_instance(&next, self.data.floating_height, &[], &self.passage) {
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
                    map.can_place_instance(&footprint, self.data.floating_height, &[], &self.passage)
                }))?;
                if result == AxisMotionState::Blocked {
                    *velocity = 0.;
                }
                let goal = target[axis] as f32;
                self.position[axis] = if *velocity > 0. {
                    motion.position.min(goal)
                } else if *velocity < 0. {
                    motion.position.max(goal)
                } else {
                    motion.position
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
            && let Some([a, b]) = CNRDMap::find_position([x, y], 300, valid)
        {
            self.position[..2].copy_from_slice(&[a as f32, b as f32]);
            self.walking_velocity = [0.; 2];
            self.native.movement = None;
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
            r.resources.facing == MovementDirection::Right,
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
        &mut self,
        player: &mut PlayerCharacter,
        rules: &DamageRules,
        now: i32,
        effects: &mut Vec<HitEffect>,
        party: &mut PartyFrame<'_>,
        object: Option<usize>,
    ) -> Result<bool> {
        if object.is_none() && self.held.is_some_and(|g| Some(g.owner) == player.runtime.network_identity) {
            player.observe_grab_status(self.identity(), self.statuses.as_ref().is_some_and(|s|
                s.has(crate::character::active_status::ActiveStatus::Bleeding)));
        }
        let slash = object.is_none() && player.runtime.common_skills.delayed_hits.striking;
        let direct = if object.is_none() && self.held.is_some_and(|g|Some(g.owner)==player.runtime.network_identity) {
            player.direct_contact(self.identity(),self.position()[1])
        } else if slash {
            player.runtime.ghost_slash_contact(self.identity(),self.position(),self.hit_height())
        } else { None };
        let r = &mut player.runtime;
        let Some(target) = self.animation.current_frame() else {
            return Ok(false);
        };
        if slash && direct.is_some() && target.damage_boxes.is_empty() {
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
        let right = r.resources.facing == MovementDirection::Right;
        let body = r.network_identity.context("missing hero identity")?;
        let source = if object.is_none() && (r.attack_enabled || direct.is_some())
            && r.resources.motions.attack.attack_enemy
            && !r.resources.motions.hit_history.objects.contains(&key)
            && let Some(bounds) = direct.or_else(||contact(
                &r.resources.motions.current_attack_boxes(),r.position(),right,
            )) {
            Some((
                body, bounds, true, &r.resources.motions.attack,
                r.hit_direction_at(self.position()[0]),
                r.resources.motions.hit_history.objects.len(),
            ))
        } else {
            object.and_then(|i| player.objects.instances.get(i)).and_then(|o| {
                if o.dead
                    || !o.attack_enabled
                    || o.target_controlled_area()
                    || o.excludes_target(self.identity())
                    || !o.can_attack_relation(r.pvp_group.unwrap_or(0).into(), self.team().into(), r.has_active_status(crate::character::active_status::ActiveStatus::Confuse))
                    || o.history.objects.contains(&key)
                {
                    return None;
                }
                let bounds = if let Some(bounds) = o.kalla_contact_point(self.identity())
                    .or_else(||o.rasa_binding().and_then(|_|o.rasa_contact(self.identity(),self.position(),self.hit_height()))) {
                    bounds
                } else if let Some(bounds)=o.shock_contact(self.identity(),self.position(),self.hit_height()) {
                    bounds
                } else if o.blast_target(self.identity()) {
                    let [x,y,z] = o.position();
                    crate::collision::CollisionBox::from_bounds([x,y,z,0,0,0])
                } else if o.will_driver.is_some() {
                    o.driver_contact(self.position())?
                } else {
                    contact(o.attack_box_slice(), o.position(), o.motion.right)?
                };
                Some((
                    o.local_identity(), bounds, o.peer_id.is_some(), o.attack.as_ref()?,
                    o.direction(self.position()[0]), o.history.objects.len(),
                ))
            })
        };
        let Some((attacker, bounds, registered, attack, direction, count)) = source else {
            return Ok(false);
        };
        // 788B50 → 4FAF50 仍检查 +308，关闭第二次 STUCK 及其随机数消耗。
        let stuck = if slash && direct.is_some() {
            false
        } else {
            let rate = self.stuck_chance(
                attack, direction, count, body, attacker == body, r.attributes.stuck_on_attack, now,
            );
            StuckAttackValues::roll(rate, || r.damage.random_value())
        };
        let packet = hit::contact_packet(player, attacker, self.identity(), bounds, stuck);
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
            return Ok(success);
        }
        Ok(false)
    }

    /// 角色本地碰撞和可靠 13 通知使用同一套攻击属性、接触特效、受击和死亡逻辑。
    fn apply_hit(
        &mut self,
        player: &mut PlayerCharacter,
        rules: &DamageRules,
        event: MonsterHit,
        effects: &mut Vec<HitEffect>,
    ) -> Result<Option<crate::combat::damage::DamageCalculationResult>> {
        let MonsterHit {
            object,
            immediate_owner,
            immediate_index,
            attacker,
            attack,
            hit,
            now,
            controller,
            seed,
        } = event;
        let display_only = self.hp == 0
            && immediate_index == Some(crate::character::active_status::StatusAttack::ABSOLUTE);
        let damaging = attack.weapon_damage_apply || attack.damage > 0. || attack.absolute_damage > 0;
        if display_only {
            // 主击已完成死亡处理。仅控制端计算追加段，其他端等待同一个 14。
            if !controller {
                return Ok(None);
            }
        } else {
            player.runtime.resources.play(&attack.hit_wav);
            self.record_hit_labels(&attack, hit.direction, now);
            if damaging {
                self.contact = Some(hit.bounds.origin.map(|v| v as i32));
                effects.push(hit.effect(&attack, self.position()[1], player));
            }
            if !controller {
                self.pause_reaction(attack.hit_integer, now)?;
                // 464970 在装备拥有端也查询目标 +314，只读预估，不提交 HP 和命中历史。
                if !player.runtime.controlling || Some(attacker) != player.runtime.network_identity {
                    return Ok(None);
                }
            }
        }
        let r = &mut player.runtime;
        // 7ACD43 → 4700D0、501600。独立对象取 +2B8 的角色归属，本体与投射物共用。
        let source = if immediate_index.is_some() {
            immediate_owner
        } else {
            r.network_identity
        };
        let owner = source.filter(|id| id[0] == 0x111).map(|id| id[1]);
        if controller && !display_only {
            if damaging && owner.is_some() {
                self.control.attacker = owner;
            }
            self.attack_statuses(r, &attack, attacker, None, now)?;
        }
        let mut event = DamageEvent::initial_character(
            seed,
            100,
            HitDirectionContext::back_attack(&attack, hit.direction, facing(self.right)),
            matches!(self.state, State::Attack(_)),
        );
        event.target_rate_categories = self.data.armor_rates;
        event.hp_damage_addition = attack.weakness_damage(
            r.resources.statuses.room_seed,
            self.hp,
            Some((self.info.monster_type, self.data.hell_monster)),
        );
        let mut history = self.sync.last_hit.clone();
        event.additional_hit_bonus = history.record(now, source.unwrap_or(attacker), damaging && !display_only);
        let mut defender = self.defense_values();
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
        if Some(attacker) == r.network_identity {
            r.apply_equipment_hit(&mut input, self.position());
        }
        let mut value = input.calculate(&mut InitialEnvironment)?;
        value.damage = self.data.durability.hit(value.damage);
        if !controller {
            return Ok(Some(value));
        }
        let before = self.hp;
        if !display_only {
            self.sync.last_hit = history;
            let was_down = self.state == State::Damage;
            self.apply_damage(
                value.damage,
                owner.or(self.control.attacker),
                &attack,
                hit.direction,
                r.attributes.hit_stun.integer(),
                now,
            )?;
            self.sleep_after_hit(was_down, now)?;
            if self.hp < before && let Some(id) = source {
                self.record_damage(id, value.damage);
            }
        }
        if damaging {
            let report = crate::combat::damage_number::report(
                attacker,
                self.identity(),
                hit.bounds,
                value,
                before,
                self.hp,
                0,
            );
            self.sync.reports.push(report);
            // 944C2E 在伤害结算之后才调用 +27C，非控制端的伤害预估不会经过此处。
            if report.critical && source.is_some() && source == player.runtime.network_identity {
                self.critical_change(player, now);
            }
            if self.hp > 0
                && let Some(states) = &mut self.statuses
                && let Some(owner) = source
                && !matches!(
                    immediate_index,
                    Some(crate::character::active_status::StatusAttack::LIGHTNING)
                )
            {
                states.lightning_hit(owner, hit.bounds);
            }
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
        // 4C1A40 在受击触发器、扣血和换动作之前查询目标，延迟扣血也使用本击结果。
        let counter = self.counter_attack(attack);
        if let Some(row) = crate::character::equipment_effects::Restore::from_hit(attack, damage, now) {
            self.sync.delayed.push((row, owner));
            self.awake = true;
            return self.react(attack, direction, rigidity, counter, now);
        }
        self.action_trigger(crate::action::Event::Damage,now);
        self.ai_events.window.add_damage(damage, now);
        let requested = self.hp.saturating_sub(damage.max(0));
        if crate::character::hp::fatal_overkill(self.hp, requested, self.max_hp()) {
            self.reaction.runtime.labels.overkill(now);
            self.overkill = owner;
        }
        self.hp = requested.max(0);
        self.awake = true;
        if self.hp == 0 {
            self.killer = owner;
            self.switch(State::Down, now)?;
            if attack.reacts_to_hit(self.human_armor()) && let Some(d) = &mut self.death {
                d.hit(attack, direction);
            }
        } else {
            self.react(attack, direction, rigidity, counter, now)?;
        }
        Ok(())
    }
    /// 怪物本体和投掷物共用角色的防御、伤害、HP 和受击动作请求。
    fn strike(
        (source, attacker_flags, stuck_on_attack): (&Template, u32, f32),
        attacker: &AttackerDamageProperties,
        identity: [u16; 2],
        position: [i32; 3],
        events: &mut Vec<(EquipmentEvent, EventContext)>,
        player: &mut PlayerCharacter,
        rules: &DamageRules,
        attack: &AttackInfo,
        hit_count: usize,
        hit: Contact,
        effects: &mut Vec<HitEffect>,
    ) -> Result<(bool, Option<i32>)> {
        let uid = identity[1];
        let r = &mut player.runtime;
        if !r.can_calculate_hit_damage() || r.hp.dead || r.protected() {
            return Ok((false, None));
        }
        let back_attack = HitDirectionContext::back_attack(attack, hit.direction, r.resources.facing);
        let rate = StuckAttackValues::from(attack).chance(
            hit_count as i32,
            r.damage.last_hit.recent_other(r.resources.now_ms, identity),
            back_attack,
            stuck_on_attack,
            r.stuck_defense(back_attack)?,
            None,
        );
        let stuck = StuckAttackValues::roll(rate, || r.damage.random_value());
        use crate::combat::character_hit::HitCharacter;
        // 94464D 在每次命中时写 +10A498，不能重复使用地图种子。
        let target = r.network_identity;
        let seed = target.filter(|_| player.needs_defense_seed(stuck)).map(|target| {
            let packet = hit::contact_packet(player, identity, target, hit.bounds, stuck);
            crate::combat::hit_receive::hit_receive_seed(&packet) as u32
        });
        player.before_defense(crate::combat::character_hit::DefenseHit {
            attack,
            direction: hit.direction,
            contact: hit.bounds,
            stuck,
            seed,
            attacker_flags,
        })?;
        let response = player.defense_against(uid.into(), attack)?;
        player.runtime.defense_wear(attack, response, stuck);
        let r = &mut player.runtime;
        if stuck {
            if response.kind != 2 {
                effects.push(HitEffect::stuck(hit.bounds, r.position()[1], hit.direction));
                r.resources.play(attack.hit_sound(true));
            }
            r.on_status_hit(attack, true, true, hit.bounds, identity)?;
            let pause = player.after_defense(identity)?;
            player.finish_guard();
            player.receive_hit_appendages(attack, true)?;
            return Ok((true, pause));
        }
        let before_hit = r.hp.value;
        let direction = hit.direction;
        let mut context = EventContext {
            target: Some(identity),
            categories: source.display.categories.clone(),
            distance: Some(object_distance(r.position(), position)),
            counter: character_counter_attack(attack, r.action.state),
            back_attack,
            ..EventContext::from_attack(attack)
        };
        let counter = context.counter;
        r.damage.labels.hit(r.resources.now_ms, back_attack, counter);
        if response.kind != 2 {
            r.resources.play(attack.hit_sound(false));
            r.pause_for_hit(attack.hit_integer)?;
            if attack.weapon_damage_apply || attack.damage > 0. || attack.absolute_damage > 0 {
                effects.push(hit.effect(attack, player.runtime.position()[1], player));
            }
        }
        let r = &mut player.runtime;
        if attack.active_status.iter().any(|slot| slot.status != 18)
            || r.has_active_status(crate::character::active_status::ActiveStatus::Freeze)
        {
            r.apply_attack_statuses(
                attack,
                crate::character::active_status::ActiveStatusSource {
                    control: Default::default(),
                    identity: Some(identity),
                    parent: None,
                    user: false,
                    level: attacker.level.into(),
                    intelligence: attacker.intelligence as i32,
                },
            )?;
        }
        if response.damage_percent > 0 {
            let seed =
                next_time_random(None, &mut r.damage.random.borrow_mut(), &mut r.damage.clock);
            let mut event = DamageEvent::initial_character(
                seed,
                response.damage_percent,
                direction != r.resources.facing,
                counter,
            );
            event.hp_damage_addition =
                attack.weakness_damage(r.resources.statuses.room_seed, r.hp.value, None);
            event.additional_hit_bonus = r.damage.last_hit.record(
                r.resources.now_ms,
                identity,
                attack.weapon_damage_apply || attack.damage > 0. || attack.absolute_damage > 0,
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
            r.resources
                .equipment_damage
                .defend(&mut input, r.hp.value, || r.attributes.integer("[hp max]"))?;
            let result = input.calculate(&mut InitialEnvironment)?;
            context.damage = result.damage;
            context.critical = result.critical;
            let before = r.hp.value;
            r.apply_hit_damage(attack, result.damage)?;
            if let Some(id) = r.network_identity
                && (attack.weapon_damage_apply || attack.damage > 0. || attack.absolute_damage > 0)
            {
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
        r.on_status_hit(attack, false, true, hit.bounds, identity)?;
        // 4C1B48 与 4C2570 分别分派被击与伤害检查，快照不得被同帧下一击覆盖。
        if attack.weapon_damage_apply
            || attack.damage > 0.
            || attack.absolute_damage > 0
            || attack
                .active_status
                .iter()
                .any(|s| s.status != crate::attack::AttackActiveStatus::default().status)
        {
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
        let pause = player.after_defense(identity)?;
        player.finish_guard();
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
        if self.death.is_some() && self.data.last_action.is_some() {
            self.advance_last_action(party.controller, party.before.iter().chain(party.after))?;
        }
        // 17 注销怪物后，已发射的独立物件继续走自己的 PTL、攻击框和 17。
        if self.acknowledged && !self.is_map_monster() && self.death_ready() {
            self.objects.advance_on_map(now, self.position(), false, Some(map))?;
            party.projectile_count = self.objects.instances.len();
            return Ok(());
        }
        // 4A7960 部分暂停时已脱离主体的投射物仍推进，主体只消耗恢复后的时间。
        let (dt, paused) = self.object_elapsed(now, dt)?;
        if !paused && self.guard_height.is_some() {
            self.advance_guard_height(dt, party.controller);
        }
        if self.state == State::ComeIn {
            if !paused {
                self.advance_entrance(player, party, apcs, now)?;
            }
            return Ok(());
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
        self.sync_hold(now, party.controller)?;
        let held = held || self.state == State::Held;
        let paused=paused || held;
        let mut entered=if held {Vec::new()} else {
            self.advance_reaction(map, now, dt, party.controller)?;
            if !paused { self.advance_act_height(dt, party.controller)?; }
            self.advance_body(now)?
        };
        self.advance_layers(&entered, now)?;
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
                    .map(|p| p.runtime.position()[0])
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
            self.native_frames(player, map, now, &entered, party)?;
            if self.native.shower.is_some() {
                self.advance_shower(player, party, map, now)?;
            }
        }
        if !paused && self.hp > 0 && party.controller && self.advance_launch(map, dt)? {
            return Ok(());
        }
        let identity = self.identity();
        let stuck_on_attack = self.attack_stuck_penalty();
        let stats = (self.statuses.is_some() || self.native.berserk
            || !self.aura_changes.is_empty() || !self.changes.is_empty()).then(|| self.attack_values());
        let actor = player
            .runtime
            .network_identity
            .context("missing battle actor")?[1];
        self.objects
            .advance_on_map(now, self.position(), self.hp > 0, Some(map))?;
        if !self.objects.landed.is_empty() {
            self.publish_impacts(player, party, now)?;
        }
        if self.data.native.is_some() {
            for o in &mut self.objects.instances {
                o.vehicle_particles(&mut player.particles, now)?;
            }
        }
        let team = self.team();
        let hero_team = player.runtime.pvp_group.unwrap_or(0);
        let participating = player.runtime.regeneration_scene.pvp_elapsed_ms.is_none() || player.runtime.pvp_group.is_some();
        let collides = |player: &PlayerCharacter, boxes: &[[i32; 6]], p, right| {
            let r = &player.runtime;
            if !r.hit_enabled || !r.damage_box_enabled || r.hp.dead || r.protected() {
                return None;
            }
            r.resources.motions.current_frame().and_then(|target| {
                intersect_animation_boxes(
                    boxes,
                    p,
                    right,
                    &target.damage_boxes,
                    r.position(),
                    r.resources.facing == MovementDirection::Right,
                )
            })
        };
        let mut apc_hits = Vec::new();
        let mut player_hits = Vec::new();
        for o in &mut self.objects.instances {
            if !o.dead
                && o.attack_enabled
                && o.attack.is_some()
                && self.hostile && participating
                && o.can_attack_team(team.into(), hero_team.into())
                && let Some(bounds) =
                    collides(player, o.attack_box_slice(), o.position(), o.motion.right)
                && o.history.objects.insert(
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
                let (stuck, _) = Self::strike(
                    (&self.data, o.object_flags(), stuck_on_attack),
                    &stats.as_ref().unwrap_or(&self.data.attacker).monster_projectile(o),
                    identity,
                    o.position(),
                    party.equipment_hits,
                    player,
                    rules,
                    attack,
                    o.history.objects.len(),
                    Contact {
                        bounds,
                        direction: o.direction(player.runtime.position()[0]),
                        facing: facing(o.motion.right),
                        custom: o.hit_effect,
                    },
                    effects,
                )?;
                if player.runtime.hp.value < before && attack.is_hit_number_increasing && !player.charging_stand_alone() {
                    party.score.add(actor, 6, -1);
                }
                player_hits.push(stuck);
                if !stuck {
                    o.hit(now)?;
                }
                let r = &mut player.runtime;
                o.resolve_piercing(0, || {
                    next_time_random(None, &mut r.damage.random.borrow_mut(), &mut r.damage.clock)
                })?;
            }
            // 投射物按真正的目标身份记录命中，友方 APC 与玩家在同一角色域内仍是不同的对象。
            for (n, a) in apcs.iter_mut().enumerate() {
                if o.dead || !o.attack_enabled { break; }
                if a.acknowledged || a.unsummoning() || !a.player.runtime.controlling
                    || a.team == team || !o.can_attack_team(team.into(), a.team.into()) { continue; }
                if o.attack.is_none() { break; }
                let Some(bounds) = collides(&a.player, o.attack_box_slice(), o.position(), o.motion.right)
                    else { continue };
                let [domain, uid] = a.identity();
                if !o.history.objects.insert((u32::from(domain) << 16) | u32::from(uid)) { continue; }
                use crate::combat::character_hit::HitCharacter;
                if a.player.runtime.can_calculate_hit_damage() && a.player.intercept_projectile(o, bounds)? {
                    break;
                }
                let Some(attack) = &o.attack else { break };
                let before = a.player.runtime.hp.value;
                let direction = o.direction(a.player.runtime.position()[0]);
                let (stuck, _) = Self::strike(
                    (&self.data, o.object_flags(), stuck_on_attack), &stats.as_ref().unwrap_or(&self.data.attacker).monster_projectile(o), identity, o.position(),
                    &mut vec![], &mut a.player, rules, attack, o.history.objects.len(),
                    Contact { bounds, direction, facing: facing(o.motion.right), custom: o.hit_effect },
                    effects,
                )?;
                apc_hits.push((n, before, stuck));
                if !stuck {
                    o.hit(now)?;
                }
                let r = &mut a.player.runtime;
                o.resolve_piercing(0, || {
                    next_time_random(None, &mut r.damage.random.borrow_mut(), &mut r.damage.clock)
                })?;
            }
        }
        if party.controller {
            for stuck in player_hits {
                self.actor_event(player, ai::Event::Attack(stuck), now)?;
            }
        }
        for (index, before, stuck) in apc_hits {
            if !stuck {
                apcs[index].monster_event(self, before, true, now)?;
            }
            if party.controller {
                self.actor_event(&apcs[index].player, ai::Event::Attack(stuck), now)?;
            }
        }
        if self.hp > 0 && (self.summon.is_some() || self.data.scripted_objects) {
            party.projectile_count = self.objects.instances.len();
        }
        if self.active() && self.hp > 0 && !player.runtime.hp.dead && participating && self.enemy_of_character(player, hero_team) {
            let previous = self.state;
            self.attacked(player, rules, now, effects, party)?;
            // 受击事件切到另一招时，旧动画进入的帧不能用作新动作的投掷或攻击帧。
            if self.state != previous && matches!(self.state, State::Attack(_)) {
                return Ok(());
            }
        }
        if self.hp == 0 || paused {
            return Ok(());
        }
        if let Some(states) = &self.statuses {
            use crate::character::active_status::ActiveStatus;
            let sleeping = states.has(ActiveStatus::Sleep);
            if states.immobilized() || sleeping {
                self.walking_velocity = [0.; 2];
                if sleeping && party.controller && !states.immobilized() {
                    self.advance_sleep(now)?;
                }
                return Ok(());
            }
        }
        if matches!(self.state, State::Attack(_)) {
            if self.bite_hit(player, party, rules, effects, now)? {
                return Ok(());
            }
            let target = self.control.target.and_then(|key| player.objects.action_scene().iter()
                .find(|a| a.key == key).map(|a| a.position)).unwrap_or_else(|| player.runtime.position());
            if self.advance_attack_motion(map, now, dt, &mut entered, party.controller, target,
                &mut player.runtime.damage.random.borrow_mut())? {
                return Ok(());
            }
        }
        if self.act_movement.is_some() && self.advance_act_movement(
            map, now, dt, &mut entered, party.controller, &party.passive_scene(player.objects.action_scene(), self), &mut player.runtime.damage.random.borrow_mut(),
        )? {
            return Ok(());
        }
        if let Some(exec) = &mut self.act_movement {
            for (packet, params, time) in exec.winds.drain(..) {
                party.winds.install(&packet, params, time);
                if !party.others.is_empty() {
                    party.summons.created.push(packet.message()?);
                }
            }
        }
        for (_, origin, _, command) in self.objects.outputs.extract_if(.., |v| matches!(v.3, crate::action::Command::Flash(_))) {
            if let crate::action::Command::Flash([rise, hold, fall, alpha, r, g, b]) = command {
                player.effects.flashes.push(crate::character::action_effects::FlashScreen {
                    origin, start: now, spans: [rise, hold, fall],
                    rgba: [r as u8, g as u8, b as u8, alpha as u8],
                    effect: 0, layer: dnf_pvf::town::Layer::Cover,
                });
            }
        }
        if let State::Attack(i) = self.state
            && party.controller
            && !self.attack_body().creations.is_empty()
            && let Some(frame) = self.animation.frame.or_else(|| entered.last().copied())
        {
            self.act_creations(player, party, i, now, frame)?;
        }
        // AECEB4..AECF16 对 211 调用 +67C。50BDE6 只由控制者注销无频道行的召唤物。
        if party.controller && self.summon.is_some()
            && let State::Attack(_) = self.state
            && let Some(end) = self.attack_body().destroy
            && self.animation.frame.or_else(|| entered.last().copied()).is_some_and(|f| f >= end)
        {
            if !party.others.is_empty() {
                party.summons.removed.push(dnf_protocol::peer::ObjectMessage::Destroy(self.identity()).message()?);
            }
            self.confirm_death()?;
            self.death = None;
            return Ok(());
        }
        if let State::Attack(i) = self.state
            && !self.data.skills[i].throws.is_empty()
            && let Some(frame) = self.animation.frame
        {
            // 509BAE 只读本次动画推进后的 +F8，长帧越过多个阈值时按声明顺序处理。
            self.throw_at(player, party, i, now, frame)?;
        }
        if let State::Attack(i) = self.state {
            let data = self.data.clone();
            let skill = &data.skills[i];
            let replacement = self.changed_motion.clone();
            let motion = replacement.as_deref().unwrap_or(&skill.motion);
            // AED23E → 43E6F0 清除命中记录。停在同一帧时仍可相交，但不能再次重置。
            let active = self.animation.frame.filter(|f| entered.last() != Some(f));
            for (f, entering) in entered
                .into_iter()
                .map(|f| (f, true))
                .chain(active.map(|f| (f, false)))
            {
                if entering && motion.resets.contains(&f) {
                    self.consumed = false;
                    self.grass_history.reset_for_attack();
                }
                if self.consumed {
                    continue;
                }
                let Some(attack) = skill.attack_at(motion, f).filter(|a| a.attack_enemy) else {
                    continue;
                };
                if party.controller
                    && let Some(packet) = self.contact_monster(player, party, f, attack)
                {
                    party.monster_hit = Some(packet);
                    return Ok(());
                }
                // 角色受击由目标控制端结算，其他端只播放 05、0C、14，不能把 APC 的受击转给玩家装备。
                for a in apcs.iter_mut() {
                    if a.acknowledged || a.unsummoning() || a.team == team || !a.player.runtime.controlling {
                        continue;
                    }
                    let Some(bounds) = collides(
                        &a.player, &self.animation.clip.frames[f].attack_boxes, self.position(), self.right,
                    ) else { continue };
                    let before = a.player.runtime.hp.value;
                    let direction = HitDirectionContext {
                        hit_direction: attack.hit_direction, attacker_flags: MONSTER,
                        attacker_x: self.position()[0], target_x: a.player.runtime.position()[0],
                        attacker_facing: facing(self.right), attacker_horizontal_motion: 0,
                    }.direction();
                    let (stuck, pause) = Self::strike(
                        (&self.data, MONSTER, stuck_on_attack), stats.as_ref().unwrap_or(&self.data.attacker), identity,
                        self.position(), &mut vec![], &mut a.player, rules, attack, 1,
                        Contact { bounds, direction, facing: facing(self.right), custom: None }, effects,
                    )?;
                    if let Some(ms) = pause { self.pause_object(ms, now)?; }
                    if !stuck {
                        a.monster_event(self, before, true, now)?;
                    }
                    if party.controller {
                        self.actor_event(&a.player, ai::Event::Attack(stuck), now)?;
                        if self.state != State::Attack(i) {return Ok(())}
                    }
                    self.consumed = true;
                }
                if !self.hostile || !participating || player.runtime.hp.dead {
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
                let (stuck, pause) = Self::strike(
                    (&self.data, MONSTER, stuck_on_attack),
                    stats.as_ref().unwrap_or(&self.data.attacker),
                    identity,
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
                            target_x: player.runtime.position()[0],
                            attacker_facing: facing(self.right),
                            attacker_horizontal_motion: 0,
                        }
                        .direction(),
                        facing: facing(self.right),
                        custom: None,
                    },
                    effects,
                )?;
                if let Some(ms) = pause { self.pause_object(ms, now)?; }
                if player.runtime.hp.value < before && attack.is_hit_number_increasing && !player.charging_stand_alone() {
                    party.score.add(actor, 6, -1);
                }
                if party.controller {
                    self.actor_event(player, ai::Event::Attack(stuck), now)?;
                    if self.state!=State::Attack(i){return Ok(())}
                }
                if !stuck && party.controller && self.try_bite(map, player, now)? {
                    return Ok(());
                }
                if !stuck
                    && party.controller
                    && skill.index == 0
                    && let Some((_, _, chance)) = self.thunder()
                    && player.runtime.damage.random_value() % 100 < chance
                {
                    let [x, y, _] = player.runtime.position();
                    self.native.thunder = Some([x, y]);
                }
                self.consumed = true;
            }
        }
        if !party.controller {
            return Ok(());
        }
        if self.finish_reaction(now)? {
            return Ok(());
        }
        if let State::Ritual(r) = self.state {
            if !self.animation.finished {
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
        if matches!(self.state, State::Sitting | State::Attack(_)) {
            if !self.animation.finished {
                return Ok(());
            }
            self.switch(State::Waiting, now)?;
        }
        if let Some(destination) = self.bell_destination(now) {
            self.control.target = None;
            self.refresh_target_regeneration();
            return self.move_to(map, destination, dt, now);
        }
        // 50B716…50B776 在选取候选前推进检查时钟，目标尚未进入视野也一样。
        let periodic = self.hall().is_none() && self.is_map_monster() && self.data.delay.is_some();
        let check = periodic
            && self.data.action.is_none()
            && self.attack_check(now, || player.runtime.damage.random_value());
        let [x, y, _] = self.position();
        self.control.target = None;
        let focus = self.command_focus(now);
        let hero = std::iter::once(&*player)
            .chain(party.others.iter().copied())
            .filter(|p| !p.runtime.hp.dead && if p.runtime.regeneration_scene.pvp_elapsed_ms.is_some() {
                p.runtime.pvp_group.is_some_and(|id| id != team)
            } else { self.hostile })
            .chain(apcs.iter().filter(|a| a.team != team && !a.acknowledged
                && !a.unsummoning() && !a.player.runtime.hp.dead).map(|a| &a.player))
            .filter(|p| !p.effects.camouflaged && self.sees(p.runtime.position()))
            .min_by_key(|p| {
                let [tx, ty, _] = p.runtime.position();
                (
                    focus.is_some() && p.runtime.network_identity != focus,
                    i64::from(x - tx).pow(2) + i64::from(y - ty).pow(2),
                    p.runtime.network_identity,
                )
            });
        let distance = |[tx, ty, _]: [i32; 3]| i64::from(x - tx).pow(2) + i64::from(y - ty).pow(2);
        let other = party
            .before
            .iter()
            .chain(party.after)
            .filter(|m| !m.data.out_of_targetting && !(200..=204).contains(&m.team())
                && self.opposes(m) && self.sees(m.position()))
            .min_by_key(|m| {
                (
                    focus != Some(m.identity()),
                    distance(m.position()),
                    m.identity(),
                )
            })
            .filter(|m| {
                focus == Some(m.identity())
                    || hero.is_none_or(|p| {
                        (focus.is_none() || p.runtime.network_identity != focus)
                            && distance(m.position()) < distance(p.runtime.position())
                    })
            });
        let target = if let Some(m) = other {
            self.control.target = Some(crate::action::Key::Monster(m.identity()));
            m.position()
        } else if let Some(p) = hero {
            self.control.target = p
                .runtime
                .network_identity
                .map(crate::action::Key::Character);
            p.runtime.position()
        } else {
            self.refresh_target_regeneration();
            self.native.movement = None;
            if self.hall().is_some() {
                return self.advance_city_hall(player, now);
            }
            return self.switch(State::Waiting, now);
        };
        self.refresh_target_regeneration();
        if self.hall().is_some() {
            return self.advance_city_hall(player, now);
        }
        self.awake |= self
            .sight
            .is_none_or(|v| ((x - target[0]) as f32).hypot((y - target[1]) as f32) <= v as f32);
        if !self.awake {
            return Ok(());
        }
        self.right = self
            .facing
            .standing(self.right, x, target[0], self.walking_velocity[0]);
        if self.data.native.is_some() && self.data.action.is_none() {
            let slot = if check || !periodic {
                let size = match other {
                    Some(m) => m.data.width,
                    None => hero.unwrap().runtime.footprint,
                };
                Some(self.native_candidates(target, now, size))
            } else {
                None
            };
            return self.native_decision(map, party, dt, now, target, slot, || {
                player.runtime.damage.random_value()
            });
        }
        if self.data.action.is_some() {
            let width = match other {
                Some(m) => m.data.width[0],
                None => hero.unwrap().runtime.footprint[0],
            };
            let right = other.map_or_else(
                || hero.unwrap().runtime.resources.facing == MovementDirection::Right,
                |m| m.right,
            );

            let target_state = match other {
                Some(m) => i32::from(m.state_packet().state),
                None => hero.unwrap().runtime.action.state.native_code(),
            };
            let destination = self.destination(target, width, right, map, now, || {
                player.runtime.damage.random_value()
            });
            if let Some(slot) = self.decide_attack(
                target,
                target_state,
                now,
                || player.runtime.damage.random_value(),
                |m, q| m.query(q, target),
            ) {
                return self.switch(State::Attack(slot), now);
            }
            return self.move_to(map, destination, dt, now);
        }
        if check || !periodic {
            let mut candidates = Vec::new();
            let mut targets = Vec::new();
            if !self.data.attack_kinds.is_empty() {
                use events::AttackTarget as T;
                targets.extend(
                    std::iter::once(&*player)
                        .chain(party.others.iter().copied())
                        .filter(|p| p.runtime.regeneration_scene.pvp_elapsed_ms.is_none() || p.runtime.pvp_group.is_some())
                        .filter_map(|p| T::actor(p, p.runtime.pvp_group.unwrap_or(0))),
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
            for offset in 0..self.data.skills.len() {
                let i = if periodic {
                    offset
                } else {
                    (self.skill + offset) % self.data.skills.len()
                };
                let skill = &self.data.skills[i];
                if !self.attack_timers[i].ready(skill.cooltime, now) {
                    continue;
                }
                let reaches = if let Some(kind) = self.data.attack_kinds.get(skill.index) {
                    let mut clock = player.runtime.damage.clock;
                    self.attack_kind(skill, kind, targets.iter().chain(party.map_targets), || {
                        next_time_random(
                            None,
                            &mut player.runtime.damage.random.borrow_mut(),
                            &mut clock,
                        )
                    })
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
                    if now.wrapping_sub(self.next_attack) < 0 {
                        return self.switch(State::Waiting, now);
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
                return self.switch(State::Attack(candidates[choice]), now);
            }
        }
        let point = self.approach_point(map, target);
        self.move_to(map, point, dt, now)
    }

    /// 505E20 直追。5062F0 按 B2C390 返回的下一格覆盖初始攻击范围给出的两轴方向。
    fn approach_point(&mut self, map: &CNRDMap, target: [i32; 3]) -> [i32; 3] {
        if self.data.attack_kinds.is_empty() || self.data.walk.is_none() {
            return target;
        }
        let here = self.position();
        let mut goal = [target[0], target[1]];
        // 50605A…506166 先按保持距离调整横向目标格，使用 +8 的纵深修正距离。
        if let Some(keep) = self.data.keep_distance {
            let side = if here[0] > target[0] { 1 } else { -1 };
            let distance = f64::from(object_distance(here, target));
            let mut column = (target[0] + side * keep) / 16;
            if distance > 0.3 * f64::from(keep) {
                if distance <= 1.4 * f64::from(keep) {
                    column = here[0] / 16;
                }
                column += side;
            }
            goal[0] = column * 16;
        }
        let step = self.control.path.direction(
            map, [here[0], here[1]], goal, self.data.floating_height > 0,
        );
        // 行走器接受世界坐标。保留同向的远端目标，绕障时按下一格的方向走，同格轴停下。
        let mut point = here;
        for (axis, size) in [16, 12].into_iter().enumerate() {
            if step[axis] != 0 {
                point[axis] = if (goal[axis] - here[axis]).signum() == step[axis] {
                    goal[axis]
                } else {
                    here[axis] + step[axis] * size
                };
            }
        }
        point
    }

    /// 509027 与普通追踪共用行走、束缚、地图碰撞和状态同步。
    fn move_to(&mut self, map: &CNRDMap, destination: [i32; 3], dt: i32, now: i32) -> Result<()> {
        let held = self
            .statuses
            .as_ref()
            .is_some_and(|s| s.has(crate::character::active_status::ActiveStatus::Hold));
        if held {
            self.walking_velocity = [0.; 2];
        }
        let moved = !held && self.data.walk.is_some() && self.follow(map, destination, dt)?;
        // 4CA509 移动状态自身也受 +2FC0 限制，未启动或停止时保留方向。
        if moved && self.facing.by_target && self.walking_velocity[0].abs() > 5. {
            self.right = self.walking_velocity[0] > 0.;
        }
        self.switch(if moved { State::Moving } else { State::Waiting }, now)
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
            let kind = match row.monster_type.kind.as_str() {
                "[normal]" => 0,
                "[champion]" => 1,
                "[super champion]" => 2,
                "[boss]" => 3,
                other => anyhow::bail!("unknown monster type {other}"),
            };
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
