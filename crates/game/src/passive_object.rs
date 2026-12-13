//! 被动对象的共享定义和独立实例。发射器、角色与每个对象各自拥有时间轴。
use crate::random::{INITIAL_GLOBAL_RANDOM_SEED, SeededRandom};
use crate::{
    action::{Command, Event, Program, State},
    animation::{AnimationClip, CNRDAnimation},
    attack::AttackInfo,
    character::movement::MovementDirection,
    combat::{hit_direction::HitDirectionContext, hit_history::HitHistory},
    particle::{Emitter, ParticleMotion},
    physics::round_coordinate,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::{
    Archive,
    action::ActionDocument,
    ani::Animation,
    attack::AttackDocument,
    particle::ParticleDocument,
    passive_object::{PassiveObjectDocument, relative},
};
use std::{collections::BTreeMap, sync::Arc};

pub mod visibility;

struct AttachedClip {
    path: String,
    clip: Arc<AnimationClip>,
    frame: i32,
    layer: i32,
}
pub struct AttachedAnimation {
    pub path: String,
    pub clock: CNRDAnimation,
    pub layer: i32,
}
impl AttachedClip {
    /// 附加动画保留自己的帧时间和层次。
    fn load(a: &Archive, owner: &str, name: &str, frame: i32, layer: i32) -> Result<Self> {
        let path = relative(owner, name)?;
        let clip = Arc::new(AnimationClip::from_animation(&Animation::parse(
            &a.read(&path)?,
        )?)?);
        Ok(Self {
            path,
            clip,
            frame,
            layer,
        })
    }
}

pub struct ObjectAction {
    pub path: String,
    pub clip: Option<Arc<AnimationClip>>,
    owner: String,
    attacks: BTreeMap<String, AttackInfo>,
    program: Option<Program>,
    attached: Vec<AttachedClip>,
}
impl ObjectAction {
    /// ACT 的相对路径以 ACT 所在目录为准；普通 ANI 则以 OBJ 为准。
    fn load(archive: &Archive, owner: &str, name: &str, act: bool) -> Result<Self> {
        let (owner, path, program) = if act {
            let act_path = relative(owner, name)?;
            let doc = ActionDocument::parse(&archive.read(&act_path)?)?;
            let path = doc
                .base_animation()
                .filter(|s| !s.is_empty())
                .map(|s| relative(&act_path, s))
                .transpose()?
                .unwrap_or_default();
            let program = Program::compile(&doc).with_context(|| act_path.clone())?;
            (act_path, path, Some(program))
        } else {
            (
                owner.to_owned(),
                if name.is_empty() {
                    String::new()
                } else {
                    relative(owner, name)?
                },
                None,
            )
        };
        let clip = if path.is_empty() {
            None
        } else {
            Some(Arc::new(AnimationClip::from_animation(&Animation::parse(
                &archive.read(&path)?,
            )?)?))
        };
        let mut attacks = BTreeMap::new();
        let mut attached = Vec::new();
        if let Some(p) = &program {
            for name in p.attack_paths().chain(p.default_attack.as_deref()) {
                let raw = archive.read(&relative(&owner, name)?)?;
                attacks.insert(
                    name.to_owned(),
                    AttackInfo::from_document(&AttackDocument::parse(&raw)?)?,
                );
            }
            for sub in &p.sub {
                attached.push(AttachedClip::load(
                    archive, &owner, &sub.path, sub.frame, sub.layer,
                )?);
            }
        }
        Ok(Self {
            owner,
            path,
            program,
            clip,
            attached,
            attacks,
        })
    }
}
pub struct ObjectDefinition {
    pub index: u32,
    pub owner: String,
    pub document: PassiveObjectDocument,
    actions: Vec<Option<ObjectAction>>,
    pub attack: Option<AttackInfo>,
}
impl ObjectDefinition {
    /// 编号经 LST 查找，基础动画、攻击资料分别相对 OBJ 解释。
    pub fn load(archive: &Archive, index: u32) -> Result<Self> {
        let (owner, document) = PassiveObjectDocument::load(archive, index)?;
        Self::from_document(archive, index, owner, document)
    }
    /// 未列入当前 LST 的脚本可按真实路径单独核查，不能冒用另一个官方编号。
    pub fn from_document(
        archive: &Archive,
        index: u32,
        owner: String,
        document: PassiveObjectDocument,
    ) -> Result<Self> {
        let basic = if let Some(name) = document.basic_action.as_deref().filter(|v| !v.is_empty()) {
            ObjectAction::load(archive, &owner, name, true)?
        } else {
            ObjectAction::load(
                archive,
                &owner,
                document.basic_motion.as_deref().unwrap_or_default(),
                false,
            )?
        };
        let mut actions = vec![Some(basic)];
        for name in &document.actions {
            actions.push(if name.is_empty() {
                None
            } else {
                Some(ObjectAction::load(archive, &owner, name, true)?)
            });
        }
        if let Some(last) = document.last_action.as_deref().filter(|s| !s.is_empty()) {
            actions.push(Some(ObjectAction::load(archive, &owner, last, true)?));
        }
        for action in actions.iter_mut().flatten() {
            for (effect, layer) in &document.effects {
                action
                    .attached
                    .push(AttachedClip::load(archive, &owner, effect, 0, *layer)?);
            }
        }
        let attack = if let Some(name) = document.attack.as_deref().filter(|v| !v.is_empty()) {
            let path = relative(&owner, name)?;
            Some(AttackInfo::from_document(&AttackDocument::parse(
                &archive.read(&path)?,
            )?)?)
        } else {
            None
        };
        Ok(Self {
            index,
            document,
            owner,
            actions,
            attack,
        })
    }
    /// 拒绝不存在或明确为空的动作槽位。
    fn action(&self, index: usize) -> Result<&ObjectAction> {
        // [last action] 独立于 [action] 的编号表，不能成为越界的 CUSTOM 槽。
        ensure!(
            index <= self.document.actions.len(),
            "invalid OBJ action index"
        );
        self.actions
            .get(index)
            .and_then(Option::as_ref)
            .context("empty OBJ action")
    }
}
pub struct ObjectEmitter {
    pub particle: Arc<ParticleDocument>,
    definitions: Vec<Arc<ObjectDefinition>>,
    pub piercing_power: Option<i32>,
}
impl ObjectEmitter {
    /// 对象序号按 PTL 表保留，多个发射器不会共享可变实例。
    pub fn load(archive: &Archive, path: &str) -> Result<Self> {
        let particle = Arc::new(ParticleDocument::parse(&archive.read(path)?)?);
        ensure!(
            particle.kind == "[passive object]" && particle.diagnostics.is_empty(),
            "{path}: invalid passive object particle {:?}",
            particle.diagnostics
        );
        let mut definitions = Vec::new();
        for (_, index) in &particle.objects {
            definitions.push(Arc::new(ObjectDefinition::load(
                archive,
                (*index).try_into()?,
            )?));
        }
        Ok(Self {
            particle,
            definitions,
            piercing_power: None,
        })
    }
    /// 发射与推进分开，允许连续发射器跨帧保留已生成数量。
    pub fn emit(
        &self,
        clock: &mut Emitter,
        world: &mut ObjectWorld,
        now: i32,
        origin: [f32; 3],
        right: bool,
        random: impl FnMut() -> f32,
    ) -> Result<()> {
        let spawns = clock.advance(&self.particle, now, origin, right, 0, random)?;
        self.spawn_objects(world, spawns, right)
    }
    /// 场景和职业发射共享实例安装，数量、画质抽样和时刻均由发射时钟提供。
    pub(crate) fn spawn_objects(
        &self,
        world: &mut ObjectWorld,
        spawns: Vec<crate::particle::Spawn>,
        right: bool,
    ) -> Result<()> {
        for spawn in spawns {
            let definition = self.definitions[spawn.object].clone();
            world.spawn(
                definition,
                Some(self.particle.clone()),
                ParticleMotion::new(spawn, right),
            )?;
            if let Some(power) = self.piercing_power {
                world
                    .instances
                    .last_mut()
                    .expect("spawned object")
                    .piercing_power = Some(power);
            }
        }
        Ok(())
    }
}
/// 4BA680 创建的独立 ANI，原对象销毁后仍由场景推进。
pub struct WorldAnimation {
    pub path: &'static str,
    pub position: [i32; 3],
    pub right: bool,
    pub animation: CNRDAnimation,
}
pub(crate) struct EffectClip {
    pub path: &'static str,
    clip: Arc<AnimationClip>,
}
impl EffectClip {
    /// 预载 PVF 片段，同一资源的每次播放各用一个时钟。
    pub fn load(archive: &Archive, path: &'static str) -> Result<Self> {
        let ani = Animation::parse(&archive.read(path)?)?;
        Ok(Self {
            path,
            clip: Arc::new(AnimationClip::from_animation(&ani)?),
        })
    }
    /// 从创建时刻进入首帧。
    pub fn start(&self, now: i32) -> Result<CNRDAnimation> {
        let mut clock = CNRDAnimation::new(self.clip.clone(), now)?;
        clock.advance(now)?;
        Ok(clock)
    }
    /// 51F090 按创建瞬间的方向、坐标加入场景，不随发射者移动。
    pub fn place(&self, now: i32, position: [i32; 3], right: bool) -> Result<WorldAnimation> {
        Ok(WorldAnimation {
            path: self.path,
            position,
            right,
            animation: self.start(now)?,
        })
    }
}
/// 由对象工厂指定的地形接触表现，和 OBJ 销毁粒子、命中角色表现相互独立。
pub(crate) struct CollisionAnimations {
    pub floor: EffectClip,
    pub wall: EffectClip,
}
pub struct PassiveObject {
    pub(crate) collision: Option<Arc<CollisionAnimations>>,
    /// 679B74 取对象自己保存的声音，经 4498C0 播放，不替换接收方的 ATK 声音。
    pub(crate) success_sound: Option<String>,
    /// 创建时由发射者的 +330 资源选择逻辑提供，飞行期间不再读取发射者当前动作。
    pub hit_effect: Option<&'static str>,
    pub piercing_power: Option<i32>,
    pub level: i32,
    pub id: u32,
    pub hp: Option<i32>,
    pub history: HitHistory,
    pub motion: ParticleMotion,
    pub particle: Option<Arc<ParticleDocument>>,
    pub animation: Option<CNRDAnimation>,
    pub definition: Arc<ObjectDefinition>,
    pub dead: bool,
    pub width: Option<[i32; 2]>,
    pub pass_type: Option<String>,
    pub team: Option<i32>,
    pub homing: bool,
    pub attached: Vec<AttachedAnimation>,
    destroying: bool,
    vars: BTreeMap<String, i32>,
    random: SeededRandom,
    pub attack: Option<AttackInfo>,
    next_action: Option<usize>,
    face_movement: bool,
    motion_path: Option<String>,
    pub attack_enabled: bool,
    action: usize,
    state: State,
    started: bool,
    last: i32,
    pending_frames: Vec<usize>,
    outputs: Vec<ObjectOutput>,
    created_particles: Vec<bool>,
}
impl PassiveObject {
    /// 游戏场景内整数坐标复用角色物理取整。
    pub fn position(&self) -> [i32; 3] {
        self.motion.position.map(round_coordinate)
    }
    /// 使用碰撞对象的实际速度及朝向计算方向，包括发射后角色转身。
    pub fn direction(&self, target_x: i32) -> MovementDirection {
        HitDirectionContext {
            hit_direction: self.attack.as_ref().map_or(0, |a| a.hit_direction),
            attacker_flags: 0,
            attacker_x: self.position()[0],
            target_x,
            attacker_facing: if self.motion.right {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            },
            attacker_horizontal_motion: crate::numeric::truncate_i32(f64::from(
                self.motion.velocity[0],
            )),
        }
        .direction()
    }
    /// 本地双角色验证使用独立身份域；组队网络分配不在此处进行。
    pub fn local_identity(&self) -> [u16; 2] {
        [1, self.id as u16]
    }
    /// 取当前主体绘制路径，切换 ACT 后不再沿用首个 ANI。
    pub fn animation_path(&self) -> &str {
        self.motion_path.as_deref().unwrap_or_else(|| {
            &self.definition.actions[self.action]
                .as_ref()
                .expect("installed action")
                .path
        })
    }
    /// 按原下标切换额外 ANI，空路径显式清空，不影响 ACT 表的下标。
    pub fn select_motion(&mut self, a: &Archive, index: usize, now: i32) -> Result<()> {
        let doc = &self.definition;
        let name = doc
            .document
            .motions
            .get(index)
            .context("invalid OBJ motion index")?;
        let motion = ObjectAction::load(a, &doc.owner, name, false)?;
        let mut clock = motion
            .clip
            .map(|clip| CNRDAnimation::new(clip, now))
            .transpose()?;
        self.pending_frames = clock
            .as_mut()
            .map(|v| v.advance(now))
            .transpose()?
            .unwrap_or_default();
        self.motion_path = Some(motion.path);
        self.animation = clock;
        self.attached.clear();
        Ok(())
    }
    /// 每次安装 ATK 都更新对象本身并清空历史，其他共享定义的实例不受影响。
    pub fn select_attack(&mut self, a: &Archive, index: Option<usize>) -> Result<()> {
        let def = &self.definition;
        self.attack = if let Some(i) = index {
            let name = def
                .document
                .attacks
                .get(i)
                .context("invalid OBJ attack index")?;
            if name.is_empty() {
                None
            } else {
                let raw = a.read(&relative(&def.owner, name)?)?;
                Some(AttackInfo::from_document(&AttackDocument::parse(&raw)?)?)
            }
        } else {
            def.attack.clone()
        };
        self.history.reset_for_attack();
        Ok(())
    }
    /// 处理创建、命中和销毁等分类声音；索引负二为空。
    fn sound(&mut self, event: &str, frame: Option<i32>) {
        for s in &self.definition.document.sounds {
            if s.event == event && s.frame == frame && s.index != -2 && !s.name.is_empty() {
                self.outputs.push((
                    self.id,
                    self.position(),
                    self.motion.right,
                    Command::Sound(s.name.clone()),
                ));
            }
        }
    }
    /// 记录原声明的生成请求，外层场景负责取得新的对象编号。
    fn create_indexes(&mut self, attack: bool) {
        let d = &self.definition.document.destroy;
        let indexes = if attack {
            &d.on_attack_indexes
        } else {
            &d.indexes
        };
        for &index in indexes {
            if let Ok(index) = u32::try_from(index) {
                let create = crate::action::Create {
                    base_position: false,
                    coordinates: None,
                    no_effect: false,
                    warning: None,
                    index,
                    choices: Vec::new(),
                    object_z: false,
                    particle: d.particle.clone().unwrap_or_default(),
                    level: 0,
                    position: [0; 3],
                    my_direction: true,
                    map_position: false,
                    direction: None,
                };
                self.outputs.push((
                    self.id,
                    self.position(),
                    self.motion.right,
                    Command::Create(create),
                ));
            }
        }
    }
    /// 同一对象被多个条件终止时销毁副作用只执行一次。
    pub fn destroy(&mut self) -> Result<()> {
        if self.dead {
            return Ok(());
        }
        if !self.destroying {
            self.destroying = true;
            self.event(Event::Destroy, self.last)?;
        }
        if self.dead {
            return Ok(());
        }
        self.dead = true;
        self.sound("[on destroyobject]", None);
        let d = &self.definition.document;
        if let Some(name) = d.destroy_particle.as_deref().filter(|s| !s.is_empty()) {
            self.outputs.push((
                self.id,
                self.position(),
                self.motion.right,
                Command::Particle(relative(&self.definition.owner, name)?, [0; 3]),
            ));
        }
        if d.destroy.action == "[object create after destroy]" {
            self.create_indexes(false);
        }
        Ok(())
    }
    /// 写入实例自身的耐久，跟随无敌与销毁开关均读取声明。
    pub fn damage(&mut self, amount: i32, parent_alive: bool, now: i32) -> Result<()> {
        if self.dead || self.definition.document.following_immortal && parent_alive {
            return Ok(());
        }
        if let Some(hp) = &mut self.hp {
            *hp = hp.saturating_sub(amount.max(0)).max(0);
        }
        self.sound("[on damage]", None);
        self.event(Event::Damage, now)?;
        if self.hp == Some(0) && self.definition.document.hp_destroy {
            self.destroy()?;
        }
        Ok(())
    }
    /// 原 4AA713..4AA75E、4F97C0：控制端减目标贯穿抗性，百分值乘 100 严格大于万分抽样才继续穿行。
    pub(crate) fn stops_on_hit(&self, resistance: i32, mut draw: impl FnMut() -> u32) -> bool {
        !self.dead
            && self.piercing_power.is_some_and(|power| {
                let effective = power as f32 - resistance as f32;
                power == 0 || f64::from(effective) * 100. <= f64::from(draw() % 10000)
            })
    }
    /// 独立的贯穿检查无需等待角色的命中通知返回。
    pub fn resolve_piercing(&mut self, resistance: i32, draw: impl FnMut() -> u32) -> Result<()> {
        if self.stops_on_hit(resistance, draw) {
            self.destroy()?;
        }
        Ok(())
    }
    /// 完成当前对象时刻的成功事件，再落实控制端已经抽样的销毁决定。
    pub(crate) fn complete_hit(&mut self, stuck: bool, stop: bool) -> Result<()> {
        if !stuck {
            self.hit(self.last)?;
        }
        if stop {
            self.destroy()?;
        }
        Ok(())
    }
    /// 只有真实通知命中才执行成功触发器。
    pub fn hit(&mut self, now: i32) -> Result<()> {
        if self.dead {
            return Ok(());
        }
        self.sound("[on attack]", None);
        self.event(Event::AttackSuccess, now)?;
        if self.dead {
            return Ok(());
        }
        match self.definition.document.destroy.on_attack.as_str() {
            "[object create after destroy]" => {
                self.create_indexes(true);
                self.destroy()?;
            }
            "[only destroy]" => self.destroy()?,
            _ => {}
        }
        Ok(())
    }
    /// 在安装新动作前解析资源，设置时间轴与触发器初值。
    fn change_action(&mut self, index: usize, now: i32) -> Result<()> {
        let a = self.definition.action(index)?;
        self.animation = a
            .clip
            .clone()
            .map(|clip| CNRDAnimation::new(clip, now))
            .transpose()?;
        self.pending_frames = self
            .animation
            .as_mut()
            .map(|v| v.advance(now))
            .transpose()?
            .unwrap_or_default();
        if let Some(name) = a.program.as_ref().and_then(|p| p.default_attack.as_ref()) {
            self.attack = a.attacks.get(name).cloned();
        }
        self.action = index;
        self.motion_path = None;
        self.next_action = None;
        self.started = false;
        self.attached.clear();
        self.state = a
            .program
            .as_ref()
            .map(|p| State::new(p, now))
            .unwrap_or_default();
        self.history.reset_for_attack();
        self.attack_enabled = true;
        Ok(())
    }
    /// 行为作用于单个对象；切换动作后停止旧动作事件的剩余执行。
    fn event(&mut self, event: Event, now: i32) -> Result<()> {
        if self.dead {
            return Ok(());
        }
        let frame = if let Event::Frame(f) = event {
            f as i32
        } else {
            self.animation
                .as_ref()
                .and_then(|v| v.frame)
                .map_or(-1, |f| f as i32)
        };
        if matches!(event, Event::Frame(_)) {
            self.sound("[on frame]", Some(frame));
        }
        let a = self.definition.action(self.action)?;
        if matches!(event, Event::Frame(_)) {
            for sub in a.attached.iter().filter(|s| s.frame == frame) {
                let mut clock = CNRDAnimation::new(sub.clip.clone(), now)?;
                clock.advance(now)?;
                self.attached.push(AttachedAnimation {
                    path: sub.path.clone(),
                    clock,
                    layer: sub.layer,
                });
            }
            self.attached.sort_by_key(|s| s.layer);
        }
        let Some(p) = &a.program else { return Ok(()) };
        let subject = crate::action::Subject {
            frame,
            index: self.definition.index,
            z: self.position()[2],
            hp: self.hp,
            max: self.definition.document.hp_max,
        };
        for cmd in self
            .state
            .dispatch(p, event, now, &mut self.vars, &mut self.random, &subject)
        {
            // 同一行为后面的转向或下一次物理推进不能改变已发出命令的原点和朝向。
            let output = |cmd| {
                (
                    self.id,
                    self.motion.position.map(round_coordinate),
                    self.motion.right,
                    cmd,
                )
            };
            match cmd {
                Command::Destroy => return self.destroy(),
                Command::Custom(n) => {
                    return self
                        .change_action(n.checked_add(1).context("invalid custom index")?, now);
                }
                Command::Stand => return self.change_action(0, now),
                Command::Frame(n) => {
                    let clock = self
                        .animation
                        .as_mut()
                        .context("set frame without animation")?;
                    let target = usize::try_from(n)?;
                    ensure!(target < clock.clip.frames.len(), "ACT frame out of range");
                    // 定位时 ANI 从头累计时间。只派发目标及其后同一时刻进入的帧，
                    // 丢弃旧时间轴尚未派发的帧，继续执行本行为余下的命令。
                    let mut entered = clock.seek_to_frame(n, now)?;
                    entered.extend(clock.advance(now)?);
                    self.pending_frames = entered.into_iter().skip_while(|&f| f < target).collect();
                }
                Command::AttackRect(None) => self.history.reset_for_attack(),
                Command::AttackRect(Some(v)) => self.attack_enabled = v,
                Command::Speed(v, mirror) => {
                    for (i, s) in v.into_iter().enumerate() {
                        if let Some(s) = s {
                            self.motion.velocity[i] = s.draw(&mut self.random) as f32
                                * if mirror && i == 0 && !self.motion.right {
                                    -1.
                                } else {
                                    1.
                                };
                        }
                    }
                }
                Command::Restore(n, percent) => {
                    if let (Some(hp), Some(max)) = (&mut self.hp, self.definition.document.hp_max) {
                        let value = if percent {
                            i64::from(max) * i64::from(n) / 100
                        } else {
                            i64::from(n)
                        };
                        *hp = (i64::from(*hp) + value).clamp(0, i64::from(max.max(0))) as i32;
                    }
                }
                Command::Particle(path, offset) => self.outputs.push(output(Command::Particle(
                    relative(&a.owner, &path)?,
                    offset,
                ))),
                Command::Create(mut data) => {
                    if let Some(v) = data.coordinates.take() {
                        data.position = v.map(|n| n.draw(&mut self.random));
                    }
                    if data.base_position && !data.map_position {
                        let mut base = self.motion.spawn.position.map(round_coordinate);
                        if data.object_z {
                            base[2] = self.position()[2];
                        }
                        for (k, n) in data.position.iter_mut().enumerate() {
                            *n = base[k].wrapping_add(
                                if k == 0 && data.my_direction && !self.motion.right {
                                    n.wrapping_neg()
                                } else {
                                    *n
                                },
                            );
                        }
                        data.map_position = true;
                        data.object_z = false;
                    }
                    if !data.choices.is_empty() {
                        data.index =
                            data.choices[self.random.next_value() as usize % data.choices.len()];
                    }
                    if !data.particle.is_empty() {
                        data.particle = relative(&a.owner, &data.particle)?;
                    }
                    self.outputs.push(output(Command::Create(data)));
                }
                Command::Direction(direction) => {
                    self.motion.right = direction.unwrap_or(!self.motion.right)
                }
                Command::FaceMovement(v) => self.face_movement = v,
                Command::RandomDirection => self.motion.right = self.random.next_value() & 1 != 0,
                Command::AtEnd(index) => self.next_action = Some(index),
                Command::ChangeAttack(path) => {
                    self.attack = Some(a.attacks.get(&path).context("missing ACT attack")?.clone());
                    self.history.reset_for_attack();
                }
                Command::Team(team) => self.team = Some(team),
                Command::Homing(enabled) => self.homing = enabled,
                Command::Width(value) => self.width = Some(value),
                Command::PassType(value) => self.pass_type = Some(value),
                Command::Speech(_) | Command::Flash(_) | Command::Sound(_) | Command::Shake(_) => {
                    self.outputs.push(output(cmd))
                }
                Command::Assign(..) | Command::RandomCustom(..) | Command::SelectCustom(..) => {
                    unreachable!("expression consumed during dispatch")
                }
                Command::ResetTrigger(_) | Command::Trigger(..) => {
                    unreachable!("trigger consumed during dispatch")
                }
            }
        }
        Ok(())
    }
    /// 对象时钟不随角色换动作而重置。
    pub(crate) fn update(&mut self, now: i32, parent: [i32; 3], alive: bool) -> Result<()> {
        self.update_on_map(now, parent, alive, None, &mut Vec::new())
    }
    /// 52324E → 675F10 → 6791A0。只在本次运动受阻时按接触点创建一次场景动画。
    fn update_on_map(
        &mut self,
        now: i32,
        parent: [i32; 3],
        alive: bool,
        map: Option<&crate::world::CNRDMap>,
        effects: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        use crate::{particle::ParticleStep, world::CollisionFootprint};
        let delta = now.wrapping_sub(self.last);
        ensure!(delta >= 0, "object clock moved backwards");
        self.last = now;
        let age = now.wrapping_sub(self.motion.spawn.at);
        let doc = &self.definition.document;
        if self.dead
            || (!alive && (doc.die_with_parent || doc.destroy.condition == "[parent dead]"))
            || doc.destroy.time_limit.is_some_and(|t| age >= t)
        {
            return self.destroy();
        }
        if let Some(p) = &self.particle {
            let step = self.motion.step(p, now)?;
            if step == ParticleStep::Expired {
                return self.destroy();
            }
            if let Some(clips) = &self.collision {
                let position = self.position();
                let [width, depth] = self.width.unwrap_or_default();
                let blocked = map.is_some_and(|m| {
                    !m.can_place(&CollisionFootprint {
                        position,
                        width,
                        depth,
                        team: self.team.unwrap_or_default(),
                        bounded_by_map: true,
                    })
                });
                // 43E410 对整数 Z 检查非负，恰好等于零时仍可通行。
                // 675F38 在已经受阻后才以 Z > 0 区分墙和地面。
                if position[2] < 0 || blocked {
                    let clip = if position[2] <= 0 {
                        &clips.floor
                    } else {
                        &clips.wall
                    };
                    let effect = clip.place(now, position, self.motion.right)?;
                    self.destroy()?;
                    effects.push(effect);
                    return Ok(());
                }
            } else if step == ParticleStep::Landed {
                return self.destroy();
            }
        } else {
            for i in 0..3 {
                let gravity = doc.under_gravity && i == 2;
                let mut axis = crate::physics::MotionAxis {
                    position: self.motion.position[i],
                    velocity: self.motion.velocity[i],
                    acceleration: if gravity {
                        crate::physics::BASE_GRAVITY
                    } else {
                        0
                    },
                    acceleration_remaining_ms: -1,
                };
                let mut floor = |z| z >= 0;
                let state = axis.advance(delta, if gravity { Some(&mut floor) } else { None })?;
                self.motion.position[i] = axis.position;
                if state == crate::physics::AxisMotionState::Blocked {
                    self.motion.velocity[i] = 0.;
                    if doc.vanish_on_collision == Some(true) {
                        return self.destroy();
                    }
                } else {
                    self.motion.velocity[i] = axis.velocity;
                }
            }
        }
        if self.face_movement && self.motion.velocity[0] != 0. {
            self.motion.right = self.motion.velocity[0] > 0.;
        }
        if let Some(offset) = doc.follow_parent
            && alive
        {
            self.motion.position = std::array::from_fn(|i| {
                parent[i] as f32
                    + offset[i] as f32
                        * if i == 0 && !self.motion.right {
                            -1.
                        } else {
                            1.
                        }
            });
        }
        let pos = self.position();
        for (created, p) in self.created_particles.iter_mut().zip(&doc.particles) {
            if !*created && age >= p.delay {
                *created = true;
                self.outputs.push((
                    self.id,
                    pos,
                    self.motion.right,
                    Command::Particle(relative(&self.definition.owner, &p.path)?, [0; 3]),
                ));
                if let Some(s) = &p.sound {
                    self.outputs
                        .push((self.id, pos, self.motion.right, Command::Sound(s.clone())));
                }
            }
        }
        if self.started && delta == 0 && self.pending_frames.is_empty() {
            return Ok(());
        }
        if !self.started {
            self.started = true;
            self.event(Event::Enter, now)?;
            if !self.started {
                return Ok(());
            }
        }
        for sub in &mut self.attached {
            sub.clock.advance(now)?;
        }
        self.attached.retain(|sub| !sub.clock.finished);
        let finished = self.animation.as_ref().is_some_and(|v| v.finished);
        let mut frames = std::mem::take(&mut self.pending_frames);
        if let Some(v) = &mut self.animation {
            frames.extend(v.advance(now)?);
        }
        let mut jumps = std::collections::BTreeSet::new();
        'timeline: loop {
            for frame in frames {
                self.event(Event::Frame(frame), now)?;
                if !self.started || self.dead {
                    return Ok(());
                }
                if let Some(&target) = self.pending_frames.first() {
                    // 跳帧的声音和生成原点与目标帧同步。脚本在同一时刻循环跳转时，
                    // 保留待处理帧到下次推进，避免在一次更新中无限执行。
                    if !jumps.insert(target) {
                        return Ok(());
                    }
                    frames = std::mem::take(&mut self.pending_frames);
                    continue 'timeline;
                }
            }
            break;
        }
        if !finished && self.animation.as_ref().is_some_and(|v| v.finished) {
            self.event(Event::End, now)?;
        }
        if !self.started || self.dead {
            return Ok(());
        }
        self.event(Event::Tick, now)?;
        if !self.started || self.dead {
            return Ok(());
        }
        if self.animation.as_ref().is_some_and(|v| v.finished)
            && let Some(action) = self.next_action.take()
        {
            return self.change_action(action, now);
        }
        match self.definition.document.destroy.condition.as_str() {
            "[on end of animation]" if self.animation.as_ref().is_some_and(|v| v.finished) => {
                self.destroy()?
            }
            "[z pos equal zero]" if self.motion.position[2] <= 0. => self.destroy()?,
            "[not destroy and z pos equal zero]" if self.motion.position[2] < 0. => {
                self.motion.position[2] = 0.;
                self.motion.velocity[2] = 0.;
            }
            _ => {}
        }
        Ok(())
    }
}
/// 在命令发出时保存来源、坐标及朝向，场景可在稍后安全消费。
pub type ObjectOutput = (u32, [i32; 3], bool, Command);
#[derive(Default)]
pub struct ObjectWorld {
    pub effects: Vec<WorldAnimation>,
    pub instances: Vec<PassiveObject>,
    pub outputs: Vec<ObjectOutput>,
    next: u32,
}
impl ObjectWorld {
    /// ACT 及场景直接创建的对象不需要额外构造一个虚假的 PTL。
    pub fn create(
        &mut self,
        definition: Arc<ObjectDefinition>,
        position: [f32; 3],
        right: bool,
        now: i32,
    ) -> Result<u32> {
        let spawn = crate::particle::Spawn {
            object: 0,
            at: now,
            position,
            rotation: [0.; 3],
            rate: 1.,
        };
        self.spawn(definition, None, ParticleMotion::new(spawn, right))
    }
    /// 动作、HP、命中历史和父对象状态全部按实例建立。
    pub(crate) fn spawn(
        &mut self,
        definition: Arc<ObjectDefinition>,
        particle: Option<Arc<ParticleDocument>>,
        motion: ParticleMotion,
    ) -> Result<u32> {
        let a = definition.action(0)?;
        let now = motion.spawn.at;
        let mut animation = a
            .clip
            .clone()
            .map(|clip| CNRDAnimation::new(clip, now))
            .transpose()?;
        let pending_frames = animation
            .as_mut()
            .map(|v| v.advance(now))
            .transpose()?
            .unwrap_or_default();
        let state = a
            .program
            .as_ref()
            .map(|p| State::new(p, now))
            .unwrap_or_default();
        self.next = self.next.wrapping_add(1);
        while self
            .instances
            .iter()
            .any(|o| o.id as u16 == self.next as u16)
        {
            ensure!(
                self.instances.len() < 65536,
                "local object identities exhausted"
            );
            self.next = self.next.wrapping_add(1);
        }
        let mut object = PassiveObject {
            hit_effect: None,
            collision: None,
            success_sound: None,
            piercing_power: definition.document.piercing_power,
            width: definition.document.width,
            pass_type: definition.document.pass_type.clone(),
            team: definition.document.team,
            homing: definition
                .document
                .homing
                .as_ref()
                .is_some_and(|h| h.enabled),
            destroying: false,
            attached: Vec::new(),
            vars: BTreeMap::new(),
            random: SeededRandom {
                seed: INITIAL_GLOBAL_RANDOM_SEED.wrapping_add(self.next),
            },
            attack: a
                .program
                .as_ref()
                .and_then(|p| p.default_attack.as_ref())
                .and_then(|key| a.attacks.get(key))
                .or(definition.attack.as_ref())
                .cloned(),
            motion_path: None,
            next_action: None,
            face_movement: false,
            level: 0,
            id: self.next,
            hp: definition.document.hp_max,
            history: HitHistory::default(),
            motion,
            created_particles: vec![false; definition.document.particles.len()],
            particle,
            animation,
            definition,
            dead: false,
            action: 0,
            state,
            attack_enabled: true,
            last: now,
            started: false,
            pending_frames,
            outputs: Vec::new(),
        };
        object.sound("[after object create]", None);
        object.update(now, object.position(), true)?;
        self.instances.push(object);
        Ok(self.next)
    }
    /// 收取创建或命中回调产生的命令，无须再推进一次物理或触发器。
    pub(crate) fn collect_outputs(&mut self) {
        for object in &mut self.instances {
            self.outputs.append(&mut object.outputs);
        }
    }
    /// 在本帧所有实例完成更新后回收，先保存已消亡对象发出的命令。
    pub fn advance(&mut self, now: i32, parent: [i32; 3], alive: bool) -> Result<()> {
        self.advance_on_map(now, parent, alive, None)
    }
    /// 场景和角色共用地图通行检查。已脱离父对象的动画按自己的结束标志回收。
    pub fn advance_on_map(
        &mut self,
        now: i32,
        parent: [i32; 3],
        alive: bool,
        map: Option<&crate::world::CNRDMap>,
    ) -> Result<()> {
        for effect in &mut self.effects {
            effect.animation.advance(now)?;
        }
        self.effects.retain(|e| !e.animation.finished);
        for object in &mut self.instances {
            object.update_on_map(now, parent, alive, map, &mut self.effects)?;
        }
        self.collect_outputs();
        self.instances.retain(|o| !o.dead);
        Ok(())
    }
}
