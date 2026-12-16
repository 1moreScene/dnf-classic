//! 通知 29 建立的普通怪物实例。动画、受击框、攻击框和投掷帧共用同一个动作时钟。
mod control;
pub mod death;
mod health;
mod hit;
use dnf_pvf::monster::MonsterTables;
pub use health::MonsterDifficulty;
mod peer;
mod reaction;
pub(super) use reaction::Rules as ReactionRules;
mod summon;
use super::{MapCatalog, Room};
use crate::combat::hit_dispatch::quantize_hit_contact;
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
    Archive, ani::Animation, attack::AttackDocument, monster::MonsterDocument as Doc,
    passive_object::relative,
};
use std::{collections::BTreeMap, sync::Arc};

// 4FEC00 的怪物类别。
const MONSTER: u32 = 0x211;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Waiting,
    Moving,
    Attack(usize),
    Knockback(usize),
    Damage,
    Sitting,
    Down,
}

struct Motion {
    body: String,
    layers: Vec<String>,
    clip: Arc<AnimationClip>,
}
struct Throw {
    object: Projectile,
    frame: usize,
    offset: [i32; 3],
    life: i32,
}
struct Skill {
    motion: Motion,
    attack: Option<AttackInfo>,
    throw: Option<Throw>,
}
/// 怪物表和通知 29 共同决定头像、分类、名称及精英前缀。
pub struct MonsterDisplay {
    pub name: dnf_pvf::character::TextValue,
    pub face: Option<(String, i32)>,
    pub categories: Vec<usize>,
    pub element: Option<usize>,
}

struct Template {
    display: MonsterDisplay,
    idle: Motion,
    walk: Option<Motion>,
    damage: [Option<Motion>; 2],
    sitting: Option<Motion>,
    reaction: reaction::Parameters,
    down: Option<Motion>,
    skills: Vec<Skill>,
    width: [i32; 2],
    movement_rate: i32,
    attack_speed: Option<i32>,
    sight: Option<i32>,
    delay: Option<i32>,
    attacker: AttackerDamageProperties,
    defender: DefenderDamageProperties,
    piercing_resistance: i32,
    hp: i32,
    weight: i32,
    die_effect: Option<[i32; 3]>,
}
pub struct Monster {
    data: Arc<Template>,
    pub info: MapMonster,
    pub hp: i32,
    pub state: State,
    pub animation: CNRDAnimation,
    pub right: bool,
    pub hostile: bool,
    pub acknowledged: bool,
    death: Option<death::Death>,
    /// 4C176D 拷贝最近一次命中的接触框。最后一击读取前三个坐标。
    contact: Option<[i32; 3]>,
    reaction: reaction::Reaction,
    pub objects: ObjectWorld,
    position: [f32; 3],
    walking_velocity: [f32; 2],
    awake: bool,
    consumed: bool,
    next_attack: i32,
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
    roster: control::Roster,
    tables: Arc<MonsterTables>,
    reaction_rules: Arc<ReactionRules>,
    pub gauge_reference_hp: i32,
    /// 本地攻击者刚命中的目标与命中前生命。远端 0C 只更新已选目标的读数。
    pub target_hit: Option<([u16; 2], i32)>,
    summons: summon::Registry,
    pub monsters: Vec<Monster>,
    pub effects: Vec<HitEffect>,
    pub death_effects: Vec<death::DeathEffect>,
    rules: DamageRules,
    pub hits: Vec<HitPacket>,
    pub received_hits: usize,
    pub received_object_hits: usize,
    pub score: super::score::Score,
}

/// 同一帧只有怪物控制者可以推进决策及写入怪物生命。各角色自行判断本人攻击框和受击框。
struct PartyFrame<'a> {
    controller: bool,
    others: &'a [&'a PlayerCharacter],
    before: &'a [Monster],
    seat: u8,
    summons: &'a mut summon::Registry,
    after: &'a [Monster],
    monster_hit: Option<HitPacket>,
    target_hit: &'a mut Option<([u16; 2], i32)>,
    hits: &'a mut Vec<HitPacket>,
    score: &'a mut super::score::Score,
}

impl Throw {
    /// 905C8F 的发射帧与被动对象模板来自同一 attack index 的声明。
    fn load(pvf: &Archive, path: &str, mob: &Doc, index: usize) -> Result<Option<Self>> {
        for row in mob.0.iter().filter(|d| d.tag == "[throw attack]") {
            let arg = |name: &str| {
                row.values
                    .iter()
                    .position(|v| v == name)
                    .and_then(|i| row.values.get(i + 1))
            };
            if arg("[attack index]").and_then(|v| v.parse::<usize>().ok()) != Some(index) {
                continue;
            }
            let Some(particle) = arg("[passive object filename]")
                .filter(|n| n.to_ascii_lowercase().ends_with(".ptl"))
            else {
                continue;
            };
            let num = |name: &str| -> Result<i32> {
                Ok(arg(name).with_context(|| name.to_string())?.parse()?)
            };
            let source = if num("[object type]")? == 0 {
                particle.to_ascii_lowercase()
            } else {
                relative(path, particle)?
            };
            let object =
                Projectile::load(pvf, num("[passive object index]")?.try_into()?, &source)?;
            let Some(life) = object.lifetime() else {
                continue;
            };
            return Ok(Some(Self {
                object,
                frame: num("[throw frame]")?.try_into()?,
                life,
                offset: [
                    num("[passive object start x cood]")?,
                    num("[passive object start y cood]")?,
                    num("[passive object start z cood]")?,
                ],
            }));
        }
        Ok(None)
    }
}

enum Origin {
    Map(MonsterDifficulty, u32),
    Summon(summon::Growth),
}

impl Template {
    /// 7C22C0 以模板、等级创建主体，动作引用在各自 MOB 或 EQU 所在目录下解析。
    fn load(
        pvf: &Archive,
        paths: &BTreeMap<u32, String>,
        info: &MapMonster,
        tables: &MonsterTables,
        rules: &ReactionRules,
        origin: Origin,
    ) -> Result<Self> {
        let (path, mob) = Doc::load(pvf, paths, info.monster_index)?;
        let level = info.monster_level;
        let mut params = tables.row(mob.ability_table()?, level.into())?;
        let (difficulty, element) = match origin {
            Origin::Summon(growth) => {
                growth.apply(&mob, &mut params)?;
                (None, None)
            }
            Origin::Map(difficulty, seed) => (
                Some(difficulty),
                matches!(info.monster_type, 1 | 2).then(|| health::champion_element(&mob, seed)),
            ),
        };
        health::apply_abilities(&mob, &mut params, info.monster_type == 3)?;
        let categories = mob.categories();
        let hp = health::maximum_hp(tables, &params, &categories, info.monster_type, difficulty)?;
        ensure!(hp > 0, "invalid initial monster HP {hp} in {path}");
        let display = MonsterDisplay {
            name: mob.name()?,
            face: mob.face()?,
            categories,
            element,
        };
        let mut equipment = vec![];
        if let Some(equ) = mob.get("[equipment]") {
            for item in equ
                .values
                .iter()
                .filter(|s| s.to_ascii_lowercase().ends_with(".equ"))
            {
                let owner = relative("equipment/equipment.lst", item)?;
                let layer = Doc::parse(&pvf.read(&owner)?)?;
                if let Some(z) = layer.get("[LAYER]") {
                    equipment.push((z.integer(0)?, owner, layer));
                }
            }
        }
        let motion = |tag: &str, index: usize| -> Result<Option<Motion>> {
            let source = if let Some(source) = mob.resource(&path, tag, index)? {
                source
            } else {
                let action = tag.replace("motion", "action");
                let action = if tag == "[attack motion]" && mob.get(&action).is_none() {
                    "[action list]"
                } else {
                    &action
                };
                let Some(owner) = mob.resource(&path, action, index)? else {
                    return Ok(None);
                };
                let doc = dnf_pvf::action::ActionDocument::parse(&pvf.read(&owner)?)?;
                let Some(ani) = doc.base_animation().filter(|v| !v.is_empty()) else {
                    return Ok(None);
                };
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
            let mut layers = vec![(0, source.clone())];
            for (z, owner, d) in &equipment {
                if let Some(p) = d.resource(owner, tag, index)?
                    && p.ends_with(".ani")
                {
                    layers.push((*z, p));
                }
            }
            layers.sort_by_key(|v| v.0);
            Ok(Some(Motion {
                body: source,
                layers: layers.into_iter().map(|v| v.1).collect(),
                clip: Arc::new(AnimationClip::from_animation(&ani)?),
            }))
        };
        let mut skills = vec![];
        if let Some(row) = mob
            .get("[attack motion]")
            .or_else(|| mob.get("[attack action]"))
            .or_else(|| mob.get("[action list]"))
        {
            for i in 0..row.values.len() {
                let Some(motion) = motion("[attack motion]", i)? else {
                    continue;
                };
                let attack = mob
                    .resource(&path, "[attack info]", i)?
                    .filter(|s| s.ends_with(".atk"))
                    .map(|p| AttackInfo::from_document(&AttackDocument::parse(&pvf.read(&p)?)?))
                    .transpose()?;
                let throw = Throw::load(pvf, &path, &mob, i)?;
                if attack.is_some() || throw.is_some() {
                    skills.push(Skill {
                        motion,
                        attack,
                        throw,
                    });
                }
            }
        }
        let optional = |tag: &str| mob.get(tag).map(|d| d.integer(0)).transpose();
        let idle = motion("[waiting motion]", 0)?
            .with_context(|| format!("missing waiting ANI {path}"))?;
        // 新式 MOB 未声明地面足迹时，以待机主体受击框的宽深参与本地移动检查。
        let width = if let Some(d) = mob.get("[width]") {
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
        let down = motion("[down motion]", 0)?;
        let reaction = rules.parameters(&mob, level, down.as_ref())?;
        Ok(Self {
            idle,
            walk: motion("[move motion]", 0)?,
            damage: [
                motion("[damage motion 1]", 0)?,
                motion("[damage motion 2]", 0)?,
            ],
            sitting: motion("[sit motion]", 0)?,
            reaction,
            down,
            width,
            movement_rate: if mob.get("[move speed]").is_some() {
                mob.scaled("[move speed]", level.into())?.max(1)
            } else {
                0
            },
            attack_speed: mob
                .get("[attack speed]")
                .map(|_| mob.scaled("[attack speed]", level.into()))
                .transpose()?,
            sight: optional("[sight]")?,
            delay: optional("[attack delay]")?,
            attacker: AttackerDamageProperties::base(
                MONSTER,
                level as i8,
                [params[1], params[3]],
                [params[7] as f32, params[9] as f32],
            ),
            defender: DefenderDamageProperties::base(
                MONSTER,
                level as i8,
                [params[2], params[4]],
                [params[8], params[10]],
            ),
            piercing_resistance: mob
                .get("[piercing resistance]")
                .map(|_| mob.scaled("[piercing resistance]", level.into()))
                .transpose()?
                .unwrap_or_default(),
            hp,
            display,
            weight: mob.scaled("[weight]", level.into())?,
            die_effect: mob.die_effect()?,
            skills,
        })
    }
    /// 可选动作缺省时维持主体可见，攻击动作只接受已装入的索引。
    fn motion(&self, state: State) -> &Motion {
        match state {
            State::Moving => self.walk.as_ref(),
            State::Knockback(i) => self.damage[i].as_ref(),
            State::Damage | State::Down => self.down.as_ref(),
            State::Sitting => self.sitting.as_ref(),
            State::Attack(i) => Some(&self.skills[i].motion),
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
        let mut monsters = vec![];
        if !reuse && let MapInfo::Create(data) | MapInfo::Recreate(data) = &room.start.info {
            let rows = &catalog.maps[&room.map_index].map.dungeon;
            let paths = Doc::paths(pvf)?;
            let mut cache = BTreeMap::new();
            let mut seen = std::collections::BTreeSet::new();
            for m in &data.monsters {
                let row = rows
                    .placement(m.list_index)
                    .context("unknown map placement")?;
                ensure!(
                    row.index == i32::from(m.monster_index) && seen.insert(m.monster_unique_id),
                    "invalid spawn"
                );
                let key = (m.monster_index, m.monster_level, m.monster_type);
                if let std::collections::btree_map::Entry::Vacant(slot) = cache.entry(key) {
                    slot.insert(Arc::new(
                        Template::load(
                            pvf,
                            &paths,
                            m,
                            &catalog.monster_tables,
                            &catalog.reaction_rules,
                            Origin::Map(room.monster_difficulty, room.start.map_random_seed),
                        )
                        .with_context(|| format!("MOB {key:?}"))?,
                    ));
                }
                let data = cache[&key].clone();
                monsters.push(Monster::spawn(
                    data,
                    m.clone(),
                    row.position,
                    rows.hostile(m.list_index),
                    now,
                )?);
            }
        }
        let mut score = super::score::Score::default();
        score.spawn(monsters.len());
        Ok(Self {
            monsters,
            roster: Default::default(),
            tables: catalog.monster_tables.clone(),
            reaction_rules: catalog.reaction_rules.clone(),
            gauge_reference_hp: catalog
                .monster_tables
                .row(0, room.monster_difficulty.basis)?[5],
            target_hit: None,
            summons: Default::default(),
            score,
            effects: Vec::new(),
            death_effects: Vec::new(),
            rules: DamageRules::load(pvf)?,
            hits: Vec::new(),
            received_hits: 0,
            received_object_hits: 0,
        })
    }
    /// 只有服务端确认全部死亡才允许触发门，不能从本地 HP 推断。
    pub fn open(&self) -> bool {
        self.monsters
            .iter()
            .all(|m| !m.is_map_monster() || !m.hostile || m.acknowledged)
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
        self.death_effects.clear();
        self.retire_summons(player, others);
        self.distribute(player, others, now);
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
                controller,
                others,
                seat,
                summons: &mut self.summons,
                before,
                after,
                monster_hit: None,
                target_hit: &mut self.target_hit,
                hits: &mut self.hits,
                score: &mut self.score,
            };
            if controller {
                m.take_control(now)?;
                m.check_lifetime(now)?;
            }
            m.advance(player, map, &self.rules, now, &mut self.effects, &mut party)?;
            if let Some(packet) = party.monster_hit.take()
                && self.monster_hit(player, self.roster.local, &packet, now)?
                && !others.is_empty()
            {
                self.hits.push(packet);
            }
        }
        let mut deaths = vec![];
        for m in &mut self.monsters {
            m.advance_death(now, &mut self.death_effects);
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
        Ok(deaths)
    }
}

struct MonsterHit {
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
        let animation = CNRDAnimation::new(data.idle.clip.clone(), now)?;
        Ok(Self {
            hp: data.hp,
            reaction: reaction::Reaction::new(&data.reaction),
            info,
            summon: None,
            data,
            animation,
            state: State::Waiting,
            right: false,
            hostile,
            acknowledged: false,
            death: None,
            contact: None,
            objects: ObjectWorld::default(),
            position: position.map(|v| v as f32),
            walking_velocity: [0.; 2],
            awake: false,
            consumed: false,
            next_attack: now,
            last: None,
            skill: 0,
            killer: None,
            overkill: None,
            state_changed: true,
            sync: Default::default(),
            control: Default::default(),
        })
    }

    /// HUD、对等包和死亡时钟都使用同一个最终最大生命值。
    pub fn max_hp(&self) -> i32 {
        self.data.hp
    }

    /// 只读展示资料，实例 HP 与控制权始终归实际对象所有。
    pub fn display(&self) -> &MonsterDisplay {
        &self.data.display
    }

    /// 物理坐标截断规则与角色一致。
    pub fn position(&self) -> [i32; 3] {
        self.position.map(|v| v as i32)
    }
    /// 按图层序返回主体和装备动画。
    pub fn layers(&self) -> &[String] {
        &self.data.motion(self.state).layers
    }
    /// 控制端清场和远端频道通知都通过相同的倒地动作创建死亡时钟。
    fn die(&mut self) -> Result<()> {
        if self.hp > 0 {
            self.switch(
                State::Down,
                self.last.unwrap_or(self.animation.frame_start_ms),
            )?;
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
    /// 50E979 驱动主体退出，不能等待倒地 ANI 的长停留帧。
    pub fn visible(&self) -> bool {
        self.hp > 0
            || !self.death_ready()
                && (self.is_map_monster() || !self.acknowledged)
                && self.alpha() > 0
    }
    /// 同一次移动不重复重置时钟，受击和攻击重新进入时重置命中闩锁。
    fn switch(&mut self, state: State, now: i32) -> Result<()> {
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
            let mut clip = self.data.motion(state).clip.clone();
            if state == State::Down && clip.looping {
                Arc::make_mut(&mut clip).looping = false;
            }
            self.animation = CNRDAnimation::new(clip, now)?;
            // 4CB892 的普通攻击使用来源 2。4CA5AF 和 4CAC25 的受击动作重新使用固定原速。
            if let State::Attack(_) = state
                && let Some(rate) = self.data.attack_speed
            {
                self.animation.set_speed(
                    crate::character::movement_control::animation_speed_percent(rate.max(1)),
                )?;
            }
            self.state = state;
            self.state_changed = true;
            self.consumed = false;
            self.animation.advance(now)?;
        }
        Ok(())
    }
    /// 原 4CA1AF、4C8C80 使用状态 0 的直行和斜行参数，移动属性为千分比。04 发送同一速度。
    fn follow(&mut self, map: &CNRDMap, target: [i32; 3], dt: i32) -> Result<bool> {
        use crate::character::movement::walking_parameters;
        use crate::physics::{AxisMotionState, MotionAxis};
        let start = self.position;
        let diagonal = (0..2).all(|i| start[i] != target[i] as f32);
        let mut footprint = self.footprint();
        for (axis, params) in walking_parameters([1.; 2])?.into_iter().enumerate() {
            let delta = target[axis] as f32 - start[axis];
            self.walking_velocity[axis] = 0.;
            if delta == 0. {
                continue;
            }
            let direction = match (axis, delta > 0.) {
                (0, true) => MovementDirection::Right,
                (0, false) => MovementDirection::Left,
                (_, true) => MovementDirection::Down,
                (_, false) => MovementDirection::Up,
            };
            let mut motion = MotionAxis {
                position: start[axis],
                velocity: params
                    .resolve(direction, diagonal, self.data.movement_rate)
                    .velocity,
                acceleration: 0,
                acceleration_remaining_ms: 0,
            };
            let result = motion.advance(
                dt,
                Some(&mut |value| {
                    footprint.position[axis] = value;
                    map.can_place_character(&footprint, footprint.position[2], &[])
                }),
            )?;
            if result != AxisMotionState::Blocked {
                self.walking_velocity[axis] = motion.velocity;
            }
            if (motion.position - start[axis]).abs() >= delta.abs() {
                self.position[axis] = target[axis] as f32;
            } else {
                self.position[axis] = motion.position;
            }
            footprint.position[axis] = self.position[axis] as i32;
        }
        Ok(start != self.position)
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
        if let Some(t) = &skill.throw
            && (p[0] - m[0]).abs() <= t.object.range(t.life)
            && (p[1] - m[1]).abs() <= depth
        {
            return true;
        }
        skill.motion.clip.frames.iter().any(|f| {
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
    ) -> Result<()> {
        let r = &mut player.runtime;
        let Some(target) = self.animation.current_frame() else {
            return Ok(());
        };
        if !matches!(target.damage_type, None | Some(0 | 1)) {
            return Ok(());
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
        let source = if r.attack_enabled
            && r.resources.motions.attack.attack_enemy
            && !r.resources.motions.hit_history.objects.contains(&key)
            && let Some(bounds) = contact(
                &r.resources.motions.current_attack_boxes(),
                r.position(),
                right,
            ) {
            Some((body, bounds, true))
        } else {
            player.objects.instances.iter().find_map(|o| {
                if o.dead
                    || !o.attack_enabled
                    || !o.attack.as_ref().is_some_and(|a| a.attack_enemy)
                    || o.history.objects.contains(&key)
                {
                    return None;
                }
                let bounds = contact(&o.attack_boxes(), o.position(), o.motion.right)?;
                Some((o.local_identity(), bounds, o.peer_id.is_some()))
            })
        };
        let Some((attacker, bounds, registered)) = source else {
            return Ok(());
        };
        let (contact_x_bits, contact_remaining) = quantize_hit_contact(bounds);
        let packet = HitPacket {
            attacker,
            target: self.identity(),
            contact_x_bits,
            contact_remaining,
            stuck: false,
            random_seed: next_time_random(
                None,
                &mut r.damage.random.borrow_mut(),
                &mut r.damage.clock,
            ) as u16,
        };
        let before = self.hp;
        if self.receive_attack(
            player,
            &packet,
            party.controller,
            rules,
            effects,
            Some((party.score, now)),
        )? {
            *party.target_hit = Some((self.identity(), before));
            if registered && !party.others.is_empty() {
                party.hits.push(packet);
            }
        }
        Ok(())
    }

    /// 角色本地碰撞和可靠 13 通知使用同一套攻击属性、接触特效、受击和死亡逻辑。
    fn apply_hit(
        &mut self,
        player: &mut PlayerCharacter,
        rules: &DamageRules,
        event: MonsterHit,
        effects: &mut Vec<HitEffect>,
    ) -> Result<()> {
        let MonsterHit {
            attack,
            hit,
            now,
            controller,
            seed,
        } = event;
        let r = &mut player.runtime;
        r.resources.play(&attack.hit_wav);
        if attack.weapon_damage_apply || attack.damage > 0. || attack.absolute_damage > 0 {
            self.contact = Some(hit.bounds.origin.map(|v| v as i32));
            effects.push(hit.effect(&attack, self.position()[1], player));
        }
        let r = &mut player.runtime;
        if !controller {
            self.pause_reaction(attack.hit_integer, now)?;
            return Ok(());
        }
        // 7ACD43 → 4700D0、501600。独立对象取 +2B8 的角色归属，本体与投射物共用。
        if attack.weapon_damage_apply || attack.damage > 0. || attack.absolute_damage > 0 {
            self.control.attacker = r.network_identity.map(|id| id[1]);
        }
        let mut event = DamageEvent::initial_character(
            seed,
            100,
            HitDirectionContext::back_attack(&attack, hit.direction, facing(self.right)),
            matches!(self.state, State::Attack(_)),
        );
        event.target_rate_categories = [false, false, true];
        let mut defender = self.data.defender.clone();
        for (v, e) in defender
            .elemental_resistance
            .iter_mut()
            .zip(r.attributes.elemental_damage)
        {
            *v -= e.integer();
        }
        let input = DamageCalculationInput {
            attack: attack.clone(),
            attacker: AttackerDamageProperties::initial_character(
                &r.attributes,
                r.queue.object_flags,
                r.level,
            )?,
            defender,
            event,
            rules: rules.clone(),
        };
        let damage = input.calculate(&mut InitialEnvironment)?.damage;
        self.apply_damage(
            damage,
            r.network_identity.map(|id| id[1]),
            &attack,
            hit.direction,
            r.attributes.hit_stun.integer(),
            now,
        )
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
        let requested = self.hp.saturating_sub(damage.max(0));
        if crate::character::hp::fatal_overkill(self.hp, requested, self.data.hp) {
            self.overkill = owner;
        }
        self.hp = requested.max(0);
        self.awake = true;
        if self.hp == 0 {
            self.killer = owner;
            self.switch(State::Down, now)?;
            if let Some(d) = &mut self.death {
                d.hit(attack, direction);
            }
        } else {
            self.react(attack, direction, rigidity, now)?;
        }
        Ok(())
    }
    /// 怪物本体和投掷物共用角色的防御、伤害、HP 和受击动作请求。
    fn strike(
        source: &Template,
        uid: u16,
        player: &mut PlayerCharacter,
        rules: &DamageRules,
        attack: &AttackInfo,
        hit: Contact,
        effects: &mut Vec<HitEffect>,
    ) -> Result<()> {
        let response = player.defense_response(uid.into())?;
        let r = &mut player.runtime;
        if !r.can_calculate_hit_damage() || r.hp.dead {
            return Ok(());
        }
        let direction = hit.direction;
        if response.kind != 2 {
            r.resources.play(&attack.hit_wav);
            r.pause_for_hit(attack.hit_integer)?;
            if attack.weapon_damage_apply || attack.damage > 0. || attack.absolute_damage > 0 {
                effects.push(hit.effect(attack, player.runtime.position()[1], player));
            }
        }
        let r = &mut player.runtime;
        if response.damage_percent > 0 {
            let seed =
                next_time_random(None, &mut r.damage.random.borrow_mut(), &mut r.damage.clock);
            let event = DamageEvent::initial_character(
                seed,
                response.damage_percent,
                direction != r.resources.facing,
                character_counter_attack(attack, r.action.state),
            );
            let input = DamageCalculationInput {
                attack: attack.clone(),
                attacker: source.attacker.clone(),
                defender: DefenderDamageProperties::initial_character(
                    &r.attributes,
                    r.queue.object_flags,
                    r.level,
                )?,
                event,
                rules: rules.clone(),
            };
            let damage = input.calculate(&mut InitialEnvironment)?.damage;
            r.apply_direct_hit_damage(attack, damage)?;
        }
        if attack.damage_reaction != 0 {
            let response = player.defense_response(uid.into())?;
            player
                .runtime
                .receive_hit_reaction(attack, response, direction, 0)?;
        }
        Ok(())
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
    ) -> Result<()> {
        let dt = now
            .wrapping_sub(self.last.replace(now).unwrap_or(now))
            .max(0);
        self.advance_reaction(map, now, dt, party.controller)?;
        let entered = self.animation.advance(now)?;
        self.advance_reaction_frame(now)?;
        if self.hp > 0 && party.controller && self.advance_launch(map, dt)? {
            return Ok(());
        }
        let uid = self.info.monster_unique_id;
        let actor = player
            .runtime
            .network_identity
            .context("missing battle actor")?[1];
        self.objects
            .advance_on_map(now, self.position(), self.hp > 0, Some(map))?;
        let hostile = self.hostile;
        let collides = |player: &PlayerCharacter, boxes: &[[i32; 6]], p, right| {
            let r = &player.runtime;
            if !hostile || !r.hit_enabled {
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
        for o in &mut self.objects.instances {
            if !o.dead
                && o.attack_enabled
                && let Some(attack) = &o.attack
                && let Some(bounds) =
                    collides(player, &o.attack_boxes(), o.position(), o.motion.right)
                && o.history.objects.insert(
                    player
                        .runtime
                        .network_identity
                        .map_or(0, |v| u32::from(v[0])),
                )
            {
                let before = player.runtime.hp.value;
                Self::strike(
                    &self.data,
                    uid,
                    player,
                    rules,
                    attack,
                    Contact {
                        bounds,
                        direction: o.direction(player.runtime.position()[0]),
                        facing: facing(o.motion.right),
                        custom: o.hit_effect,
                    },
                    effects,
                )?;
                if player.runtime.hp.value < before && attack.is_hit_number_increasing {
                    party.score.add(actor, 6, -1);
                }
                o.hit(now)?;
                let r = &mut player.runtime;
                o.resolve_piercing(0, || {
                    next_time_random(None, &mut r.damage.random.borrow_mut(), &mut r.damage.clock)
                })?;
            }
        }
        if self.summon.is_some() && self.hp > 0 {
            party.monster_hit = self.projectile_contact(player, party);
            if party.monster_hit.is_some() {
                return Ok(());
            }
        }
        if self.hostile && self.hp > 0 && !player.runtime.hp.dead {
            self.attacked(player, rules, now, effects, party)?;
        }
        if self.hp == 0 {
            return Ok(());
        }
        if let State::Attack(i) = self.state
            && !self.consumed
        {
            let skill = &self.data.skills[i];
            if let Some(t) = &skill.throw
                && (entered.contains(&t.frame) || self.animation.frame == Some(t.frame))
            {
                let mut p = self.position();
                p[0] += if self.right {
                    t.offset[0]
                } else {
                    -t.offset[0]
                };
                p[1] += t.offset[1];
                p[2] += t.offset[2];
                self.throw_at(player, party, i, now, p)?;
            } else if party.controller
                && skill.attack.is_some()
                && let Some(packet) = self.contact_monster(player, party, skill, &entered)
            {
                party.monster_hit = Some(packet);
                return Ok(());
            } else if let Some(attack) = &skill.attack
                && let Some(bounds) =
                    entered
                        .into_iter()
                        .chain(self.animation.frame)
                        .find_map(|f| {
                            collides(
                                player,
                                &skill.motion.clip.frames[f].attack_boxes,
                                self.position(),
                                self.right,
                            )
                        })
            {
                let before = player.runtime.hp.value;
                Self::strike(
                    &self.data,
                    uid,
                    player,
                    rules,
                    attack,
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
                if player.runtime.hp.value < before && attack.is_hit_number_increasing {
                    party.score.add(actor, 6, -1);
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
        if matches!(self.state, State::Sitting | State::Attack(_)) {
            if !self.animation.finished {
                return Ok(());
            }
            self.switch(State::Waiting, now)?;
        }
        let [x, y, _] = self.position();
        self.control.target = None;
        let hero = std::iter::once(&*player)
            .chain(party.others.iter().copied())
            .filter(|p| self.hostile && !p.runtime.hp.dead)
            .min_by_key(|p| {
                let [tx, ty, _] = p.runtime.position();
                (
                    i64::from(x - tx).pow(2) + i64::from(y - ty).pow(2),
                    p.runtime.network_identity,
                )
            });
        let distance = |[tx, ty, _]: [i32; 3]| i64::from(x - tx).pow(2) + i64::from(y - ty).pow(2);
        let other = party
            .before
            .iter()
            .chain(party.after)
            .filter(|m| self.opposes(m))
            .min_by_key(|m| (distance(m.position()), m.identity()))
            .filter(|m| {
                hero.is_none_or(|p| distance(m.position()) < distance(p.runtime.position()))
            });
        let target = if let Some(m) = other {
            m.position()
        } else if let Some(p) = hero {
            self.control.target = p.runtime.network_identity.map(|id| id[1]);
            p.runtime.position()
        } else {
            return self.switch(State::Waiting, now);
        };
        self.awake |= self
            .data
            .sight
            .is_none_or(|v| ((x - target[0]) as f32).hypot((y - target[1]) as f32) <= v as f32);
        if !self.awake {
            return Ok(());
        }
        self.right = target[0] >= x;
        for offset in 0..self.data.skills.len() {
            let i = (self.skill + offset) % self.data.skills.len();
            let skill = &self.data.skills[i];
            let reaches = if let Some(m) = other {
                m.animation.current_frame().is_some_and(|f| {
                    self.reaches_frame(skill, target, m.data.width[1], &f.damage_boxes, m.right)
                })
            } else {
                hero.is_some_and(|p| self.reaches(skill, p))
            };
            if reaches {
                if now.wrapping_sub(self.next_attack) >= 0 {
                    self.skill = i + 1;
                    self.next_attack = now.wrapping_add(
                        self.data
                            .delay
                            .unwrap_or_else(|| self.data.skills[i].motion.clip.duration_ms()),
                    );
                    return self.switch(State::Attack(i), now);
                }
                return self.switch(State::Waiting, now);
            }
        }
        let moved = self.data.walk.is_some() && self.follow(map, target, dt)?;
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
        ensure!(monsters.len() <= 255, "too many monster instances");
        Ok((monsters, uid))
    }
}
