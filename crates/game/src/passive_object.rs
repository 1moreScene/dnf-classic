//! 被动对象的共享定义和独立实例。发射器、角色与每个对象各自拥有时间轴。
mod additional;
mod hit_pause;
mod swordman_wave;
pub(crate) mod wave_area;
pub use wave_area::HoldTarget;
pub(crate) mod wave_eye;
pub(crate) mod reflect_guard;
pub(crate) use swordman_wave::OwnedSpawn;
mod dual_sword;
pub mod breakable;
mod contact;
mod contact_creation;
mod damage;
mod factory;
mod eruption;
mod hellbenter;
mod will_driver;
mod khazan;
pub(crate) mod epidemic_rasa;
pub(crate) mod kalla;
mod vane;
pub(crate) mod ghost_drive;
pub(crate) mod tombstone;
pub(crate) mod blache;
pub mod fairy;
mod homing;
mod ice_wave;
mod lifecycle;
pub(crate) mod moving;
pub(crate) use moving::load_motion;
mod position;
use crate::action::{Candidate, Identity, Key, Kind};
use crate::random::{INITIAL_GLOBAL_RANDOM_SEED, SeededRandom};
use crate::{
    action::{ActionTarget, Command, Event, Program, State},
    animation::{AnimationClip, CNRDAnimation},
    attack::AttackInfo,
    character::movement::MovementDirection,
    combat::{hit_direction::HitDirectionContext, hit_history::HitHistory},
    particle::{DEPTH_SCALE, Emitter, ParticleMotion},
    physics::round_coordinate,
};
use anyhow::{Context, Result, ensure};
pub use contact::{MovementBody, movement_contact};
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{BehaviorPacket, DestroyObjectPacket, SET_STATE, SetStatePacket},
};
use dnf_pvf::{
    Archive,
    action::ActionDocument,
    ani::Animation,
    particle::ParticleDocument,
    passive_object::{PassiveObjectDocument, relative},
};
use std::{collections::BTreeMap, sync::Arc};

pub use factory::VineBinding;
pub mod visibility;
mod warning;

#[derive(Clone)]
pub(crate) struct AttachedClip {
    path: String,
    clip: Arc<AnimationClip>,
    pub(crate) frame: i32,
    layer: i32,
}
pub struct AttachedAnimation {
    /// 4A7269..4A72A0 先投影主体，再按朝向处理节点的横向偏移。纵向偏移不翻转。
    pub offset: [i32; 2],
    /// ADDAC0 乘以 ANI 原有的逐帧比例，不覆盖插值目标。
    pub scale: f32,
    /// 4A8C30 写入节点 +19，普通层物件在主体绘制之前统一绘制地面附层。
    pub ground: bool,
    pub path: String,
    pub clock: CNRDAnimation,
    pub layer: i32,
}
impl AttachedClip {
    /// ACT 附件从进入指定主体帧的时刻单独起算，同一模板的实例不共享时钟。
    pub(crate) fn start(&self, now: i32, rotation: f32) -> Result<AttachedAnimation> {
        let mut clock = CNRDAnimation::new(self.clip.clone(), now)?;
        clock.rotation = rotation;
        clock.advance(now)?;
        Ok(AttachedAnimation { offset: [0; 2], scale: 1., ground: false, path: self.path.clone(), clock, layer: self.layer })
    }

    /// 所属 ACT 的相对路径只在装载时解析。缺失的附件不撤销主体。
    pub(crate) fn for_motion(a: &Archive, owner: &str, sub: &crate::action::SubAnimation) -> Result<Option<Self>> {
        let path = relative(owner, &sub.path)?;
        Ok(ResourceCheck::default().animation(a, &path)?.map(|clip| Self {
            path, clip, frame: sub.frame, layer: sub.layer,
        }))
    }

    /// 附加动画保留自己的帧时间和层次。
    fn load(a: &Archive, owner: &str, name: &str, frame: i32, layer: i32) -> Result<Self> {
        let path = relative(owner, name)?;
        let clip = Arc::new(AnimationClip::from_animation(
            &Animation::parse_for_playback(&a.read(&path)?).with_context(|| path.clone())?,
        )?);
        Ok(Self {
            path,
            clip,
            frame,
            layer,
        })
    }
}

/// 严格检查停在首个坏引用。播放保留引用所在的槽和诊断，不改用同名文件。
#[derive(Default)]
struct ResourceCheck {
    strict: bool,
    issues: Vec<String>,
}
impl ResourceCheck {
    /// 只允许目录未命中。校验、解密或读取失败不能按空槽处理。
    fn missing(&mut self, archive: &Archive, path: &str) -> bool {
        if !self.strict
            && let Err(error) = archive.find(path)
        {
            self.issues.push(format!("{error:#}"));
            return true;
        }
        false
    }
    /// ADE024 将失败的动画标为结束。越过文件边界时也停止该动画，绝不读取缓冲尾部。
    fn animation(&mut self, archive: &Archive, path: &str) -> Result<Option<Arc<AnimationClip>>> {
        if path.is_empty() || self.missing(archive, path) {
            return Ok(None);
        }
        let bytes = archive.read(path)?;
        match Animation::parse_for_playback(&bytes) {
            Ok(ani) => Ok(Some(Arc::new(AnimationClip::from_animation(&ani)?))),
            Err(e) if !self.strict && e.is::<dnf_pvf::ani::BinaryReadError>() => {
                self.issues.push(format!("{path}: {e:#}"));
                Ok(None)
            }
            Err(e) => Err(e).with_context(|| path.to_string()),
        }
    }
    /// 4ACC3E 取不到攻击信息时不执行复制。
    fn attack(&mut self, archive: &Archive, path: &str) -> Result<Option<AttackInfo>> {
        if self.missing(archive, path) {
            return Ok(None);
        }
        Ok(Some(AttackInfo::from_script(&archive.read(path)?)?))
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
    /// 地图首帧与战斗共用 ACT 优先级，缺失 ACT 不能回退到脚本里的其他 ANI。
    fn basic(
        archive: &Archive,
        owner: &str,
        document: &PassiveObjectDocument,
        check: &mut ResourceCheck,
    ) -> Result<Self> {
        if let Some(name) = document.basic_action.as_deref().filter(|v| !v.is_empty()) {
            ObjectAction::load(archive, owner, name, true, check)
        } else {
            ObjectAction::load(
                archive,
                owner,
                document.basic_motion.as_deref().unwrap_or_default(),
                false,
                check,
            )
        }
    }
    /// 取已装载的主体和首帧附层，坏主体不会使第一个有效附层成为透明判定主体。
    pub fn map_layers(
        archive: &Archive,
        owner: &str,
        document: &PassiveObjectDocument,
    ) -> Result<(Option<usize>, Vec<String>)> {
        let mut check = ResourceCheck::default();
        let action = Self::basic(archive, owner, document, &mut check)?;
        let mut layers = vec![];
        if action.clip.is_some() {
            layers.push((0, true, action.path));
        }
        for sub in action.attached {
            if sub.frame == 0 {
                layers.push((sub.layer, false, sub.path));
            }
        }
        for (name, order) in &document.effects {
            let path = relative(owner, name)?;
            if check.animation(archive, &path)?.is_some() {
                layers.push((*order, false, path));
            }
        }
        layers.sort_by_key(|a| a.0);
        Ok((
            layers.iter().position(|a| a.1),
            layers.into_iter().map(|a| a.2).collect(),
        ))
    }

    /// AE8AA6 先取构造参数，再由 ACT 显式的 AUTOEND 覆盖。额外动作构造时传一。
    fn at_end(&self, target: ActionTarget) -> Option<ActionTarget> {
        self.program
            .as_ref()
            .and_then(|p| p.auto_end)
            .unwrap_or(matches!(target, ActionTarget::Custom(_)))
            .then_some(ActionTarget::Stand)
    }
    /// ACT 的相对路径以 ACT 所在目录为准；普通 ANI 则以 OBJ 为准。
    fn load(
        archive: &Archive,
        owner: &str,
        name: &str,
        act: bool,
        check: &mut ResourceCheck,
    ) -> Result<Self> {
        let (owner, path, program) = if act {
            let act_path = relative(owner, name)?;
            // 4B0E75 返回已构造对象，AE8B59 读取失败不删除动作槽。
            if check.missing(archive, &act_path) {
                return Ok(Self {
                    owner: act_path,
                    path: String::new(),
                    program: None,
                    clip: None,
                    attached: Vec::new(),
                    attacks: BTreeMap::new(),
                });
            }
            let doc = ActionDocument::parse_for_playback(&archive.read(&act_path)?)?;
            let path = doc
                .base_animation()
                .filter(|s| !s.is_empty())
                .map(|s| relative(&act_path, s))
                .transpose()?
                .unwrap_or_default();
            let mut program = Program::compile_for_playback(&doc).with_context(|| act_path.clone())?;
            for create in program.creations_mut() {
                if let Err(error) = create.check_particle(archive, &act_path) {
                    if check.strict {
                        return Err(error).with_context(|| act_path.clone());
                    }
                    check.issues.push(format!("{act_path}: {error:#}"));
                }
            }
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
        let clip = check.animation(archive, &path)?;
        let mut attacks = BTreeMap::new();
        let mut attached = Vec::new();
        if let Some(p) = &program {
            for name in p.attack_paths().chain(p.default_attack.as_deref()) {
                if let Some(info) = check.attack(archive, &relative(&owner, name)?)? {
                    attacks.insert(name.to_owned(), info);
                }
            }
            for sub in &p.sub {
                let path = relative(&owner, &sub.path)?;
                if let Some(clip) = check.animation(archive, &path)? {
                    attached.push(AttachedClip {
                        path,
                        clip,
                        frame: sub.frame,
                        layer: sub.layer,
                    });
                }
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
    class: factory::Class,
    breakable: Option<breakable::Definition>,
    /// 登记此声明的来源 OBJ 编号。独立末动作保留来源，不另造 LST 编号。
    pub index: u32,
    pub owner: String,
    pub document: PassiveObjectDocument,
    /// ADE024 仅结束缺失的附层。保留路径供校验，不能借用其他目录中的 ANI。
    pub missing_effects: Vec<String>,
    pub resource_issues: Vec<String>,
    strict: bool,
    basic: ObjectAction,
    actions: Vec<Option<ObjectAction>>,
    last_action: Option<Arc<ObjectDefinition>>,
    /// 4ABD02 的 +159。普通 OBJ 不使用独立动作的动画结束标志。
    pooled_auto_remove: Option<bool>,
    thunder_variants: Option<Box<[AttachedClip; 2]>>,
    pub attack: Option<AttackInfo>,
}
impl ObjectDefinition {
    /// 4ADA59 与 7AD30C 共用 4B0D20 → 4B0C20，独立 ACT 不复制来源的碰撞和销毁声明。
    fn pooled(
        archive: &Archive,
        index: u32,
        owner: &str,
        last: &str,
        auto_remove: bool,
        check: &mut ResourceCheck,
    ) -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            index,
            owner: owner.into(),
            document: PassiveObjectDocument::default(),
            missing_effects: Vec::new(),
            basic: ObjectAction::load(archive, owner, last, true, check)?,
            resource_issues: Vec::new(),
            strict: check.strict,
            actions: Vec::new(),
            last_action: None,
            class: factory::Class::Generic,
            breakable: None,
            pooled_auto_remove: Some(auto_remove),
            thunder_variants: None,
            attack: None,
        }))
    }

    /// 5125BB 保存相对路径，7AD2E3 在状态五装入。缺失主体时仍由原死亡时钟回收怪物。
    pub(crate) fn monster_last(
        archive: &Archive,
        index: u16,
        monster_type: u8,
        owner: &str,
        last: &str,
    ) -> Result<Option<Arc<Self>>> {
        // 7AD37D..7AD3B9 对 3、8 传零，4AA250 不因 ANI 结束直接撤销该对象。
        let def = Self::pooled(
            archive, index.into(), owner, last, !matches!(monster_type, 3 | 8),
            &mut ResourceCheck::default(),
        )?;
        Ok(def.basic.clip.is_some().then_some(def))
    }

    /// 读取已编译的动作，供创建回放逐项匹配，不能把行为的声明直接当成执行。
    pub(crate) fn commands(&self) -> impl Iterator<Item = &Command> {
        self.basic.program.iter().flat_map(|p| p.declarations())
    }

    /// 独立末动作的召唤声明取基础 ACT。
    pub(crate) fn basic_program(&self) -> Option<&Program> {
        self.basic.program.as_ref()
    }

    /// 只识别由 4B0C20 创建的独立动作，避免把普通 MAP 机关当作死亡来源。
    pub(crate) fn is_pooled(&self) -> bool {
        self.pooled_auto_remove.is_some()
    }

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
        Self::build(archive, index, owner, document, false)
    }
    /// 严格核查直接引用和执行期路径，不把可继续播放计为资源完整。
    pub fn audit_document(
        archive: &Archive,
        index: u32,
        owner: String,
        document: PassiveObjectDocument,
    ) -> Result<Self> {
        Self::build(archive, index, owner, document, true)
    }
    /// 两种调用共享解析顺序、动作编号和派生类装配。
    fn build(
        archive: &Archive,
        index: u32,
        owner: String,
        document: PassiveObjectDocument,
        strict: bool,
    ) -> Result<Self> {
        let mut check = ResourceCheck {
            strict,
            issues: Vec::new(),
        };
        let mut basic = ObjectAction::basic(archive, &owner, &document, &mut check)?;
        // 4ACA26、4ACAE9、4ACB76 分别装入基础动作、额外表和末动作。
        let mut actions = Vec::with_capacity(document.actions.len());
        for name in &document.actions {
            actions.push(if name.is_empty() {
                None
            } else {
                Some(ObjectAction::load(archive, &owner, name, true, &mut check)?)
            });
        }
        let last_action = document
            .last_action
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|last| Self::pooled(archive, index, &owner, last, true, &mut check))
            .transpose()?;
        // 4AD4EC 构造的附层与主体相互独立。只处理目录未命中，已存在条目的读取与解析错误仍上报。
        let mut missing_effects = Vec::new();
        for (effect, layer) in &document.effects {
            let path = relative(&owner, effect)?;
            if archive.find(&path).is_err() {
                missing_effects.push(path);
                continue;
            }
            let clip = AttachedClip::load(archive, &owner, effect, 0, *layer)?;
            for action in std::iter::once(&mut basic).chain(actions.iter_mut().flatten()) {
                action.attached.push(clip.clone());
            }
        }
        let attack = if let Some(name) = document.attack.as_deref().filter(|v| !v.is_empty()) {
            let path = relative(&owner, name)?;
            check.attack(archive, &path)?
        } else {
            None
        };
        let class = factory::Class::load(archive, index, &owner, &document)?;
        class.attach(archive, &owner, &document, &mut basic)?;
        let thunder_variants = if matches!(index, 24012 | 24013) {
            let [second, third, ..] = document.motions.as_slice() else {
                anyhow::bail!("missing thunder motions")
            };
            Some(Box::new([
                AttachedClip::load(archive, &owner, second, 0, 0)?,
                AttachedClip::load(archive, &owner, third, 0, 0)?,
            ]))
        } else {
            None
        };
        Ok(Self {
            class,
            breakable: breakable::Definition::load(archive, index, &owner, &document)?,
            thunder_variants,
            missing_effects,
            resource_issues: check.issues,
            strict,
            index,
            document,
            owner,
            basic,
            actions,
            last_action,
            pooled_auto_remove: None,
            attack,
        })
    }
    /// 43EED0 先比较额外表的实际长度，越界与显式空槽均返回空指针。
    fn action(&self, target: ActionTarget) -> Option<&ObjectAction> {
        match target {
            ActionTarget::Stand => Some(&self.basic),
            ActionTarget::Custom(index) => self.actions.get(index)?.as_ref(),
        }
    }
}
mod peer;
pub(crate) use peer::ObjectFactory;
pub struct ObjectEmitter {
    pub particle: Arc<ParticleDocument>,
    definitions: Vec<Arc<ObjectDefinition>>,
    pub piercing_power: Option<i32>,
}
impl ObjectEmitter {
    /// 对象序号按 PTL 表保留，多个发射器不会共享可变实例。
    pub fn load(archive: &Archive, path: &str) -> Result<Self> {
        let particle = Arc::new(ParticleDocument::parse_for_playback(&archive.read(path)?)?);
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
        random: impl FnMut() -> u32,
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
    /// 521B70 绑定创建者后仍按动画自己的纵深排序，方向在绑定前复制一次。
    pub follow_offset: Option<[i32; 3]>,
    /// 64BDA2 轨迹段的实例透明度，共享原帧不能被一个投射物改写。
    pub alpha: Option<u8>,
    /// 51F090 独立注册的动画按自身脚底 Y 排序，其余仍跟随创建者绘制。
    pub independent: bool,
    pub scale: f32,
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
        let ani = Animation::parse_for_playback(&archive.read(path)?)?;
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
    /// 51F090 直接加入场景的对象按创建位置排序，不随之后的角色移动重排。
    pub fn independent(&self, now: i32, position: [i32; 3], right: bool) -> Result<WorldAnimation> {
        let mut effect = self.place(now, position, right)?;
        effect.independent = true;
        Ok(effect)
    }
    /// 51F090 → 521B70 在独立对象上记录三轴差值，角色换动作不会撤销它。
    pub fn following(&self, now: i32, parent: [i32; 3], offset: [i32; 3], right: bool) -> Result<WorldAnimation> {
        let mut effect = self.independent(now, std::array::from_fn(|i| parent[i] + offset[i]), right)?;
        effect.follow_offset = Some(offset);
        Ok(effect)
    }
    /// 按创建瞬间的方向、坐标放置动画，默认随所属对象的绘制批次提交。
    pub fn place(&self, now: i32, position: [i32; 3], right: bool) -> Result<WorldAnimation> {
        Ok(WorldAnimation {
            follow_offset: None,
            alpha: None,
            independent: false,
            scale: 1.,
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

/// 4E43F0 的候选对象，从场景的敌方对象集合按帧读取。
#[derive(Clone, Copy)]
pub struct AimTarget {
    position: [i32; 3],
    footprint: [i32; 2],
    height: i32,
}
impl AimTarget {
    /// 死亡和已禁用受击的对象不参与方向修正。
    pub fn character(t: &crate::character::runtime::CharacterRuntime) -> Option<Self> {
        (t.hit_enabled && !t.hp.dead).then(|| Self {
            position: t.position(),
            footprint: t.footprint,
            height: t.height,
        })
    }
}
/// 4DCC00 在水平扇区和高度范围内选择横向距离最近的目标，俯仰容差为零的路径。
pub(crate) fn aim_horizontal(
    targets: &[AimTarget],
    origin: [i32; 3],
    right: bool,
    angle: i32,
    limit: i32,
    range: i32,
    size: [i32; 3],
) -> i32 {
    let mut nearest = None;
    for t in targets {
        let [x, y, z] = std::array::from_fn(|i| t.position[i] - origin[i]);
        let distance = (if right { x } else { -x }) + t.footprint[0] + size[0] / 2;
        if distance < 0
            || distance > range + t.footprint[0] * 2 + size[0]
            || z > size[2] / 2
            || z < -size[2] / 2 - t.height * 3 / 4
        {
            continue;
        }
        let margin = t.footprint[1] + size[1] / 2;
        let tangent =
            |a: i32| (distance as f32 * (a as f32).to_radians().tan() * DEPTH_SCALE).trunc() as i32;
        if y < tangent(angle - limit) - margin || y > tangent(angle + limit) + margin {
            continue;
        }
        if nearest.is_none_or(|(d, _)| x.abs() < d) {
            nearest = Some((x.abs(), y));
        }
    }
    if let Some((distance, y)) = nearest
        && distance > 0
    {
        let wanted = (y as f32 / DEPTH_SCALE / distance as f32)
            .atan()
            .to_degrees() as i32;
        return angle + (wanted - angle).clamp(-limit, limit);
    }
    angle
}

/// 69D040 的 CNDrawTail 保留路径采样点，绘制使用各段独立的原 ANI。
pub(crate) struct DrawTail {
    layers: Arc<Vec<(EffectClip, i32)>>,
    pub frames: Vec<WorldAnimation>,
    points: std::collections::VecDeque<[f32; 3]>,
}
impl DrawTail {
    /// 为每个实例建立自己的轨迹和播放时钟。
    pub fn new(layers: Arc<Vec<(EffectClip, i32)>>, pos: [f32; 3]) -> Self {
        Self {
            layers,
            frames: vec![],
            points: std::collections::VecDeque::from([pos]),
        }
    }
    /// 87E660、87EDC0 在折线上按照各层距离取点，最末层以外的历史不再保留。
    fn advance(&mut self, pos: [f32; 3], now: i32, right: bool) -> Result<()> {
        if self.points.front() != Some(&pos) {
            self.points.push_front(pos);
        }
        let mut i = 0;
        let mut distance = 0.;
        for (k, (clip, spacing)) in self.layers.iter().enumerate() {
            distance += *spacing as f32;
            while i + 1 < self.points.len() {
                let a = self.points[i];
                let b = self.points[i + 1];
                let len = (0..3)
                    .map(|axis| (b[axis] - a[axis]).powi(2))
                    .sum::<f32>()
                    .sqrt();
                if len >= distance {
                    let p = std::array::from_fn(|axis| {
                        round_coordinate(a[axis] + (b[axis] - a[axis]) * distance / len)
                    });
                    if self.frames.len() == k {
                        self.frames.push(clip.place(now, p, right)?);
                    }
                    let frame = &mut self.frames[k];
                    frame.position = p;
                    frame.animation.advance(now)?;
                    if frame.animation.finished {
                        frame.animation.restart(now)?;
                        frame.animation.advance(now)?;
                    }
                    break;
                }
                distance -= len;
                i += 1;
            }
        }
        self.points.truncate(i + 2);
        Ok(())
    }
}
/// 4FA610 通过运动数据创建的独立被动对象。资源与每次发射的方向、速度分开。
pub(crate) struct Projectile {
    pub definition: Arc<ObjectDefinition>,
    particle: ParticleDocument,
}
impl Projectile {
    /// 怪物投掷物使用 PTL 自身的存活时间。
    pub(crate) fn lifetime(&self) -> Option<i32> {
        self.particle.life
    }
    /// OBJ 从编号表装载，PTL 在施放者目录解析。
    pub fn load(a: &Archive, index: u32, path: &str) -> Result<Self> {
        let particle = ParticleDocument::parse_for_playback(&a.read(path)?)?;
        ensure!(
            particle.diagnostics.is_empty(),
            "invalid projectile particle {path}"
        );
        Ok(Self {
            definition: Arc::new(ObjectDefinition::load(a, index)?),
            particle,
        })
    }
    /// 专属投掷还使用 PTL 的重力和落地方式，不能按纯直线裁掉这些字段。
    pub(crate) fn movement(
        &self,
        position: [i32; 3],
        right: bool,
        yaw: i16,
    ) -> Result<dnf_protocol::peer::ParticleMovement> {
        let mut m = moving::movement(&self.particle, position, right)?;
        m.rotation[0] = yaw;
        Ok(m)
    }
    /// 605550、605590 对应的落地子对象和参数。
    pub(crate) fn impact(&self) -> Option<(Arc<ObjectDefinition>, i32)> {
        match &self.definition.class {
            factory::Class::OnLand(child, level) => Some((child.clone(), *level)),
            _ => None,
        }
    }
    /// 93C910 读取直线轴的两个变量端点。
    pub fn speed(&self) -> [i32; 2] {
        self.particle.axes[0].first
    }
    /// 未声明透明变化的直线对象保持原始不透明度。
    pub fn alpha(&self) -> [u8; 2] {
        self.particle
            .transparency
            .unwrap_or([100; 2])
            .map(|x| x as u8)
    }
    /// 74E94A 取运动变量一的初值乘以存活毫秒数。
    pub fn range(&self, life: i32) -> i32 {
        self.particle.axes[0].first[0] * life / 1000
    }
    /// 仅修改本次发射的运动副本，保持脚本的终值、变化方式和贯穿参数。
    pub fn fire<'a>(
        &self,
        world: &'a mut ObjectWorld,
        now: i32,
        position: [i32; 3],
        right: bool,
        life: i32,
        angles: [i32; 2],
    ) -> Result<&'a mut PassiveObject> {
        let mut doc = self.particle.clone();
        doc.life = Some(life);
        let spawn = crate::particle::Spawn {
            object: 0,
            at: now,
            position: position.map(|v| v as f32),
            rotation: [angles[0] as f32, angles[1] as f32, 0.],
            variation: Default::default(),
        };
        world.spawn_with_bounds(
            self.definition.clone(),
            Some(Arc::new(doc)),
            ParticleMotion::new(spawn, right),
            true,
            0,
        )?;
        world.instances.last_mut().context("missing projectile")
    }
}

/// 4FA3A0 的固定长度数据由派生类选定。到发布时才取得控制者的网络号。
pub(crate) enum StationaryCreation {
    ShockWaveArea(dnf_protocol::peer::StationaryObjectPacket<13>, Identity),
    WaveSpinArea(dnf_protocol::peer::StationaryObjectPacket<14>),
    WillDriver(dnf_protocol::peer::StationaryObjectPacket<6>),
    KallaFire(dnf_protocol::peer::StationaryObjectPacket<7>),
    Empty(dnf_protocol::peer::StationaryObjectPacket<0>,[u16;2]),
    Target(dnf_protocol::peer::StationaryObjectPacket<4>),
    Explosion(dnf_protocol::peer::StationaryObjectPacket<4>),
    Actor(dnf_protocol::peer::StationaryObjectPacket<4>, [u16; 2]),
    OutRageFloor(dnf_protocol::peer::StationaryObjectPacket<5>),
    OutRageBlood(dnf_protocol::peer::StationaryObjectPacket<1>),
    Hellbenter(dnf_protocol::peer::StationaryObjectPacket<12>),
    GuardWave(dnf_protocol::peer::StationaryObjectPacket<10>),
    WaveEyeSpear(dnf_protocol::peer::StationaryObjectPacket<10>),
    WaveEyeClaw(dnf_protocol::peer::StationaryObjectPacket<9>),
    Vane(dnf_protocol::peer::StationaryObjectPacket<7>, [u16;2]),
    GhostDrive(dnf_protocol::peer::StationaryObjectPacket<10>, [u16;2]),
    Hop(dnf_protocol::peer::StationaryObjectPacket<16>),
    Scaled(dnf_protocol::peer::StationaryObjectPacket<2>),
    BlacheSwamp(dnf_protocol::peer::StationaryObjectPacket<19>),
    Blache(dnf_protocol::peer::StationaryObjectPacket<18>),
}

/// 4AC22D..4AC26E 初始化通用被动对象的 +36C 返回值。状态一另有受击参数。
const FIRST_CUSTOM_STATE: u8 = 2;

pub struct PassiveObject {
    column: Option<hellbenter::Column>,
    pub(crate) pending_flash:Option<crate::character::action_effects::FlashScreen>,
    motion_sound_group: Option<i32>,
    pub(crate) motion_emitters:Vec<crate::particle_scene::MotionEmitter>,
    vane: Option<vane::Wind>,
    khazan:Option<Box<khazan::Field>>,
    rasa:Option<Box<epidemic_rasa::Child>>,
    pub(crate) will_driver: Option<Box<will_driver::Field>>,
    pub(crate) inherited_attack: Option<crate::combat::character_damage::InheritedAttack>,
    stage: breakable::Stage,
    vine_targets: Vec<VineBinding>,
    warning: Option<warning::Warning>,
    ice_wave: Option<Box<ice_wave::IceWave>>,
    falling: Option<warning::Falling>,
    snow_emitted: bool,
    class_emitted: bool,
    ice_pillar: Option<Box<swordman_wave::Pillar>>,
    wave_area: Option<Box<wave_area::Instance>>,
    eye: Option<Box<wave_eye::Object>>,
    bead: Option<Box<reflect_guard::Bead>>,
    hit_pause: Option<crate::character::damage::HitPause>,
    /// 51F090 单独注册、由当前物件持有的无碰撞动画，按各自的世界坐标提交。
    pub scene_effects: Vec<WorldAnimation>,
    contact_effects: Vec<WorldAnimation>,
    contact_created: bool,
    tombstone_dug: bool,
    kalla: Option<Box<kalla::State>>,
    rock_hit: bool,
    last_class_reset: i32,
    visual_index: usize,
    next_visual: Option<i32>,
    hit_reset: Option<(i32,i32,u8)>,
    vehicle_emitter:Option<Box<crate::particle::Emitter>>,
    origin_height: i32,
    pub(crate) source_level: i32,
    scene: Arc<[Candidate]>,
    owner: Option<Identity>,
    remote: bool,
    append_hits: Vec<(Identity, crate::collision::CollisionBox)>,
    pending_behaviors: Vec<([u16; 2], usize)>,
    master: Option<Key>,
    pub(crate) hit_target: Option<Key>,
    pending_contact: bool,
    interceptor: Option<[u16; 2]>,
    held: Vec<Key>,
    force_positions: Vec<(Option<usize>, crate::action::PositionBinding)>,
    pub damage_box_enabled: bool,
    attacker: Option<Key>,
    hp_numbers: Vec<damage::Number>,
    messages: Vec<PeerMessage>,
    action_color: Option<(i32, [u8; 3])>,
    exiting: bool,
    z_acceleration: Option<i32>,
    hit_statuses: Vec<crate::attack::AttackActiveStatus>,
    bounded: bool,
    pub(crate) tail: Option<DrawTail>,
    pub body_target: Option<u32>,
    blast_target: Option<Identity>,
    pub(crate) peer_id: Option<[u16; 2]>,
    pub(crate) creation: Option<dnf_protocol::peer::PassiveObjectPacket>,
    pub(crate) particle_creation: Option<Box<dnf_protocol::peer::PassiveObjectPacket<dnf_protocol::peer::ParticleMovement>>>,
    pub(crate) stationary_creation: Option<Box<StationaryCreation>>,
    pub(crate) dual_hits: Option<Box<dual_sword::DualHits>>,
    /// 仅控制端在发布创建后持有待发送状态。带身份且无发送队列的是远端实例。
    pub(crate) action_requests: Option<Vec<u8>>,
    pub body_boxes: Vec<[i32; 6]>,
    pub(crate) collision: Option<Arc<CollisionAnimations>>,
    /// 679B74 取对象自己保存的声音，经 4498C0 播放，不替换接收方的 ATK 声音。
    pub(crate) success_sound: Option<String>,
    /// 679B30 的枪弹命中回调与普通 4AA6D0 分开。
    pub(crate) gunner_bullet: bool,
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
    pub(crate) passage: crate::world::ObjectPassList,
    pub team: Option<i32>,
    pub homing: bool,
    tracking: Option<Box<homing::Tracking>>,
    indexes_created: bool,
    frame_sound_played: bool,
    pub attached: Vec<AttachedAnimation>,
    destroying: bool,
    vars: BTreeMap<String, i32>,
    random: SeededRandom,
    pub attack: Option<AttackInfo>,
    next_action: Option<ActionTarget>,
    face_movement: bool,
    motion_path: Option<String>,
    failed_animation: bool,
    additional: additional::Parameters,
    pub attack_enabled: bool,
    action: ActionTarget,
    /// 4AAB28、4AAB52 的 +7F4。最后收到的状态与正在播放的动作可以不同。
    pub received_state: Option<u8>,
    state: State,
    started: bool,
    last: i32,
    pending_frames: Vec<usize>,
    outputs: Vec<ObjectOutput>,
    created_particles: Vec<bool>,
}
impl PassiveObject {
    /// 4AA360 在发射时取直接来源，避免首个更新或对端命中时重新套用已撤销的光环。
    pub(crate) fn inherit_monster(&mut self, stats: &crate::combat::damage::AttackerDamageProperties) {
        self.inherited_attack = Some(crate::combat::character_damage::InheritedAttack::monster(stats));
        self.source_level = i32::from(stats.level as u8);
    }

    /// AF1ACA 在角色已经处于状态九时才登记，离开动作仍走相同的解绑路径。
    pub fn hold_down_animation(&mut self, key: Key) {
        if !self.held.contains(&key) {
            self.held.push(key);
        }
    }
    /// AE331C..AE33A5 将动作颜色传给主体 ANI，透明度在 700 毫秒内由 100 变为 220。
    pub fn action_color(&self) -> Option<[u8; 4]> {
        let (start, [r, g, b]) = self.action_color?;
        let elapsed = self.last.wrapping_sub(start);
        let alpha = crate::numeric::truncate_i32(crate::random::interpolate_range(
            100., 220., elapsed, 700,
        ));
        Some([r, g, b, alpha as u8])
    }
    /// 游戏场景内整数坐标复用角色物理取整。
    pub fn position(&self) -> [i32; 3] {
        self.motion.position.map(round_coordinate)
    }
    /// 拖尾的寿命归属飞行物，物件回收时同时移除。
    pub fn tail(&self) -> &[WorldAnimation] {
        self.tail
            .as_ref()
            .map_or(&[], |tail| tail.frames.as_slice())
    }
    /// 激光的附件由分段绘制消费，其余子动画按层级各绘制一次。
    pub fn object_layers(&self) -> &[AttachedAnimation] {
        if matches!(self.definition.class, factory::Class::Laser(_)) {
            &[]
        } else {
            &self.attached
        }
    }
    /// 6CBC60 从零开始，每段水平间隔一百。段共享时钟，攻击框取主 ANI 的长框。
    pub fn laser_segments(&self) -> impl Iterator<Item = (i32, &AttachedAnimation)> {
        let count = if matches!(self.definition.class, factory::Class::Laser(_)) {
            self.level
        } else {
            0
        };
        let stride = if self.motion.right { 100 } else { -100 };
        self.attached
            .first()
            .into_iter()
            .flat_map(move |a| (0..count).map(move |i| (i * stride, a)))
    }
    /// 身体碰撞对象使用被抛者的当前受击框，其余对象使用自身 ANI。
    pub fn attack_boxes(&self) -> Vec<[i32; 6]> {
        self.attack_box_slice().to_vec()
    }
    /// 同一帧可能检查多个目标，直接借用已安装的碰撞框。
    pub(crate) fn attack_box_slice(&self) -> &[[i32; 6]] {
        if self.body_target.is_some() {
            return &self.body_boxes;
        }
        self.animation
            .as_ref()
            .and_then(|a| a.current_frame())
            .map(|f| f.attack_boxes.as_slice())
            .unwrap_or_default()
    }
    /// 4F8D30 取对象类型和当前运动实例的 PTL，定点攻击和本体没有此资格。
    pub(crate) fn is_projectile(&self) -> bool {
        self.object_flags() & 0x21 == 0x21 && self.particle.is_some()
    }

    /// 13 接触后保留可代表此物件提交强制销毁的受击者，随实例一同失效。
    pub(crate) fn allow_interception(&mut self, target: Option<[u16; 2]>) {
        self.interceptor = target;
    }

    /// 使用碰撞对象的实际速度及朝向计算方向，包括发射后角色转身。
    pub fn direction(&self, target_x: i32) -> MovementDirection {
        // 5F3890 从对象朝向调用 449870，方向与受击者坐标无关。
        if matches!(self.definition.class, factory::Class::ReleaseWave) {
            return if self.motion.right { MovementDirection::Left } else { MovementDirection::Right };
        }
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
        self.peer_id.unwrap_or([1, self.id as u16])
    }
    /// 控制端对象只交付一次创建通知，实际网络槽由队伍席位确定。
    pub fn take_creation(
        &mut self,
        network: u16,
    ) -> Option<dnf_protocol::peer::PassiveObjectPacket> {
        let mut packet = self.creation.take()?;
        packet.identity[0] = network;
        self.peer_id = Some(packet.identity);
        self.action_requests = Some(Vec::new());
        Some(packet)
    }
    /// 取当前主体绘制路径，切换 ACT 后不再沿用首个 ANI。
    pub fn animation_path(&self) -> &str {
        self.motion_path.as_deref().unwrap_or_else(|| {
            &self
                .definition
                .action(self.action)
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
        let motion = ObjectAction::load(
            a,
            &doc.owner,
            name,
            false,
            &mut ResourceCheck {
                strict: doc.strict,
                ..Default::default()
            },
        )?;
        self.install_motion(motion.path, motion.clip, now)
    }
    /// 将循环声绑定到当前动作，换动作和提前销毁都由原物件释放。
    fn play_motion_sound(&mut self, group: i32, tag: &str) {
        self.stop_motion_sound();
        self.motion_sound_group = Some(group);
        self.outputs.push((self.id, self.position(), self.motion.right,
            Command::MotionSound(group, Some(tag.into()))));
    }

    /// 643250..643257 退出循环即停止。取走组号后不再重复停止。
    fn stop_motion_sound(&mut self) {
        if let Some(group) = self.motion_sound_group.take() {
            self.outputs.push((self.id, self.position(), self.motion.right,
                Command::MotionSound(group, None)));
        }
    }

    /// 4A9E60 重新安装主体 ANI。直接切换与已经预读的派生类动作使用同一时钟和首帧事件。
    fn install_motion(
        &mut self,
        path: String,
        clip: Option<Arc<AnimationClip>>,
        now: i32,
    ) -> Result<()> {
        self.stop_motion_sound();
        self.motion_emitters.clear();
        self.failed_animation = !path.is_empty() && clip.is_none();
        let mut clock = clip.map(|clip| CNRDAnimation::new(clip, now)).transpose()?;
        self.pending_frames = clock
            .as_mut()
            .map(|v| v.advance(now))
            .transpose()?
            .unwrap_or_default();
        self.motion_path = Some(path);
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
                ResourceCheck {
                    strict: def.strict,
                    ..Default::default()
                }
                .attack(a, &relative(&def.owner, name)?)?
            }
        } else {
            def.attack.clone()
        };
        self.history.reset_for_attack();
        Ok(())
    }
    /// 4A8B07、4A8B24 由同一对象分别消费主动画和当前附层，AD8290 的播放位随动画实例独立。
    fn animation_sounds(&mut self) {
        let position = self.position();
        for animation in self.animation.iter_mut()
            .chain(self.attached.iter_mut().map(|layer| &mut layer.clock))
        {
            if let Some(tag) = animation.take_frame_sound() {
                self.outputs.push((
                    self.id, position, self.motion.right, Command::Sound(tag.to_owned()),
                ));
            }
        }
    }

    /// 处理创建、命中和销毁等分类声音；索引负二为空。
    fn sound(&mut self, event: &str, frame: Option<i32>) {
        // 90105A..90118F 每个事件只有一个槽位，重复写入覆盖旧值。
        if let Some(s) = self
            .definition
            .document
            .sounds
            .iter()
            .rev()
            .find(|s| s.event == event)
        {
            if s.index == -2 || s.name.is_empty() {
                return;
            }
            if let Some(threshold) = s.frame {
                if self.frame_sound_played || frame.is_none_or(|n| n <= threshold) {
                    return;
                }
                self.frame_sound_played = true;
            }
            self.outputs.push((
                self.id,
                self.position(),
                self.motion.right,
                Command::Sound(s.name.clone()),
            ));
        }
    }
    /// 记录原声明的生成请求，外层场景负责取得新的对象编号。
    fn create_indexes(&mut self, attack: bool) {
        // 4AA79B、4AAC3E、4ADC5E 共享 +59C。命中分支已提交时，移除不能重复生成。
        if self.indexes_created {
            return;
        }
        self.indexes_created = true;
        let parent = self.peer_id.and_then(|_| match self.master {
            Some(Key::Character(id) | Key::Monster(id)) => Some(id),
            Some(key) => self.scene.iter().find(|o| o.key == key)?.network,
            None => None,
        });
        if self.remote && parent.is_none() {
            return;
        }
        let d = &self.definition.document.destroy;
        let indexes = if attack {
            &d.on_attack_indexes
        } else {
            &d.indexes
        };
        for &index in indexes {
            if let Ok(index) = u32::try_from(index) {
                let create = crate::action::Create {
                    parent,
                    controller: self.peer_id,
                    master: self.master,
                    target_team: false,
                    base_position: false,
                    coordinates: None,
                    no_effect: false,
                    warning: None,
                    warning_parameters: None,
                    creator_right: self.motion.right,
                    index,
                    choices: Vec::new(),
                    object_z: false,
                    particle: String::new(),
                    level: 0,
                    position: self.position(),
                    my_direction: false,
                    map_position: true,
                    direction: Some(self.motion.right.into()),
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
    /// 4AA6D0 或专用命中回调将声明中的粒子交给场景。
    fn emit_destroy_particle(&mut self) -> Result<()> {
        let d = &self.definition.document;
        if let Some(name) = d.destroy_particle.as_deref().filter(|s| !s.is_empty()) {
            self.outputs.push((
                self.id,
                self.position(),
                self.motion.right,
                Command::Particle(relative(&self.definition.owner, name)?, [0; 3]),
            ));
        }
        Ok(())
    }
    /// 同一对象被多个条件终止时销毁副作用只执行一次。
    pub fn destroy(&mut self) -> Result<()> {
        if self.dead {
            return Ok(());
        }
        self.remove_grass();
        self.stop_object_loop();
        if !self.destroying {
            if self.stage.warning_until.take().is_some() {
                self.map_feedback(2);
            }
            self.destroying = true;
            self.event(Event::Destroy, self.last)?;
        }
        if self.dead {
            return Ok(());
        }
        if let Some(id) = self.peer_id
            && self.action_requests.is_none()
            && !self.remote
        {
            self.messages.push(DestroyObjectPacket(id).message());
        }
        self.dead = true;
        self.stop_motion_sound();
        if matches!(self.definition.class, factory::Class::DangerousGas { .. })
            || (self.class_emitted && matches!(self.definition.class, factory::Class::RedRock))
        {
            self.outputs.push((
                self.id,
                self.position(),
                self.motion.right,
                Command::StopSound,
            ));
        }
        self.sound("[on destroyobject]", None);
        if !matches!(self.definition.class, factory::Class::RedRock) {
            self.emit_destroy_particle()?;
        }
        let d = &self.definition.document;
        if d.destroy.action == "[object create after destroy]" {
            self.create_indexes(false);
        }
        Ok(())
    }
    /// 写入实例自身的耐久，跟随无敌与销毁开关均读取声明。
    pub fn damage(&mut self, amount: i32, parent_alive: bool, now: i32) -> Result<()> {
        self.apply_damage(None, amount, parent_alive, now)
    }
    /// 4AC520 先处理 HP，再由 4FBA4C 注册本次攻击者，包括清空上一次的来源。
    fn apply_damage(
        &mut self,
        source: Option<Key>,
        amount: i32,
        parent_alive: bool,
        now: i32,
    ) -> Result<()> {
        self.damage_contact(source, amount, parent_alive, self.position(), false, now)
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
        self.pause_for_hit();
        if !stuck && self.pressure_hit(self.last)? {
            return Ok(());
        }
        if !stuck {
            self.hit(self.last)?;
        }
        if stop {
            self.destroy()?;
        }
        Ok(())
    }
    /// 交给本次命中的 TARGET 消费，移出后同一条 ACT 请求不再作用到下个目标。
    pub fn take_hit_statuses(&mut self) -> Vec<crate::attack::AttackActiveStatus> {
        std::mem::take(&mut self.hit_statuses)
    }
    /// 4FB700 读取实际攻击物件的队伍。所属角色与目标不同的普通地下城碰撞先按 ATK 分流。
    pub fn can_attack_team(&self, owner_team: i32, target_team: i32) -> bool {
        self.can_attack_relation(owner_team, target_team, false)
    }

    /// 4FB700 对非自身的怪物目标取 +2B8 属性来源的混乱槽，仍遵守 ATK 目标开关。
    pub(crate) fn can_attack_relation(&self, owner_team: i32, target_team: i32, confused: bool) -> bool {
        self.fairy().is_none()
            && !self.device_attack()
            && self.attack.as_ref().is_some_and(|a| {
                if crate::combat::relation::EnemyRelationContext::dungeon(
                    self.candidate().team.unwrap_or(owner_team), target_team, confused, false, 0,
                ) {
                    a.attack_enemy
                } else {
                    a.attack_friend
                }
            })
    }
    /// 只有真实通知命中才执行成功触发器。
    pub fn hit(&mut self, now: i32) -> Result<()> {
        if self.dead {
            return Ok(());
        }
        // 6BE880 的 CNTemporaryHit 在公共命中回调前提交销毁，不能由受控端再发。
        if !self.remote && matches!(self.definition.class, factory::Class::TemporaryHit) {
            self.destroy()?;
        }
        self.class_hit()?;
        self.sound("[on attack]", None);
        self.event(Event::AttackSuccess, now)?;
        if self.dead {
            return Ok(());
        }
        // 4AA7A9 只在值一时创建，是否回收由贯穿、动作或独立销毁条件决定。
        if self.definition.document.destroy.on_attack == "[object create after destroy]" {
            self.create_indexes(true);
        }
        Ok(())
    }
    /// AEDA81..AEDB07 和 AE7A27..AE7A6F 都提交状态号，本地也走相同的接收入口。
    fn request_action(&mut self, target: ActionTarget, now: i32) -> Result<()> {
        let state = match target {
            ActionTarget::Stand => 0,
            // 4FD0C5 只写入 +484 的低字节。下标仍是 ACT 表下标，不是状态号。
            ActionTarget::Custom(index) => (index as u8).wrapping_add(FIRST_CUSTOM_STATE),
        };
        // 对自身发出请求后，原 ACT 的 +290 阻止结束时再次提交。
        self.next_action = None;
        if let Some(requests) = &mut self.action_requests {
            requests.push(state);
        } else if let Some([network_id, object_id]) = self.peer_id {
            if self.remote {
                return Ok(());
            }
            self.messages.push(PeerMessage {
                kind: 2,
                opcode: SET_STATE,
                body: SetStatePacket {
                    network_id,
                    object_id,
                    state,
                    arguments: vec![],
                }
                .encode_body()?,
            });
        }
        self.receive_action_state(state, now)
    }
    /// 4AAABA..4AAB61 仅在找到目标 ACT 后才经 +10C 重设动作、动画和触发器。
    pub fn receive_action_state(&mut self, state: u8, now: i32) -> Result<()> {
        if self.will_driver.is_some() {
            return self.driver_state(state, now);
        }
        let target = match state {
            0 => ActionTarget::Stand,
            1 => anyhow::bail!("damage state requires damage arguments"),
            _ => ActionTarget::Custom(usize::from(state - FIRST_CUSTOM_STATE)),
        };
        let previous = self.received_state.replace(state);
        if target == ActionTarget::Stand
            && (self.action == target || self.definition.basic.program.is_none())
        {
            return Ok(());
        }
        let definition = self.definition.clone();
        let Some(a) = definition.action(target) else {
            // +7F4 仍写入收到的状态。连续逐帧请求同一缺失槽时只输出一次诊断。
            if previous != Some(state) {
                eprintln!("{}: missing ACT for state {state}", self.definition.owner);
            }
            return Ok(());
        };
        // AE6C70..AE6F13 在旧动作拆除时触发；退出行为再请求动作不能重入同一回调。
        if !self.exiting {
            self.exiting = true;
            let result = self.event(Event::Exit, now);
            self.exiting = false;
            result?;
            if self.dead {
                return Ok(());
            }
        }
        self.action_color = None;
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
        // 旧动作尚未收到的 13 不得沿用新动作的 ATK。
        self.append_hits.clear();
        self.held.clear();
        self.force_positions.clear();
        self.action = target;
        self.motion_path = None;
        self.failed_animation = !a.path.is_empty() && a.clip.is_none();
        self.next_action = a.at_end(target);
        self.started = false;
        self.attached.clear();
        self.state.switch_action(target, a.program.as_ref(), now);
        self.history.reset_for_attack();
        self.attack_enabled = true;
        Ok(())
    }
    /// 行为作用于单个对象；切换动作后停止旧动作事件的剩余执行。
    fn event(&mut self, event: Event, now: i32) -> Result<()> {
        self.event_with_removal(event, now, None)
    }
    /// 自身销毁沿用当前对象，外部移除传入离场前的实际对象快照。
    fn event_with_removal(
        &mut self,
        event: Event,
        now: i32,
        removed: Option<&Candidate>,
    ) -> Result<()> {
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
        let a = self
            .definition
            .action(self.action)
            .context("missing installed ACT")?;
        if matches!(event, Event::Frame(_)) {
            for sub in a.attached.iter().filter(|s| s.frame == frame) {
                self.attached.push(sub.start(now, self.animation.as_ref().map_or(0., |a| a.rotation))?);
            }
            self.attached.sort_by_key(|s| s.layer);
        }
        let Some(p) = &a.program else { return Ok(()) };
        let subject = crate::action::Subject {
            frame,
            me: self.candidate(),
            objects: &self.scene,
            master: self.master,
            hit: self.hit_target,
            attacker: self.attacker,
            removed,
        };
        let commands = if self.remote && self.peer_id.is_some() {
            p.frame_commands(event, frame, &mut self.random)
        } else {
            self.state
                .dispatch(p, event, now, &mut self.vars, &mut self.random, &subject)
        };
        self.execute(commands, now)
    }
    /// 用源动作文件解析 PTL，位置和随机编号只抽取一次。
    fn resolve_creation(
        &mut self,
        data: &mut crate::action::Create,
        owner: &str,
        target: Candidate,
    ) -> Result<bool> {
        let me = self.candidate();
        // AEBA74、AEBAED 选取实际创建者。控制端网络号仍取发起这次 ACT 的席位。
        let creator = if data.target_team { target } else { me };
        data.master = Some(creator.key);
        data.creator_right = creator.right;
        if self.peer_id.is_some() {
            data.parent = creator.network;
            data.controller = self.peer_id;
        }
        if !data.choices.is_empty() {
            data.index = data.choices[self.random.next_value() as usize % data.choices.len()];
        }
        if let Some(v) = data.coordinates.take() {
            data.position = v.map(|n| n.draw(&mut self.random));
        }
        if let Some(v) = &data.warning_parameters {
            data.warning = Some(v.each_ref().map(|n| n.draw(&mut self.random)));
        }
        data.place(me, target, creator);
        if !data.particle.is_empty() {
            // B33CB6 使用目录栈。退到根之前的路径无法安全解析，隔离该创建，后续行为仍执行。
            data.particle = match relative(owner, &data.particle) {
                Ok(path) => path,
                Err(_) if !self.definition.strict => return Ok(false),
                Err(error) => return Err(error),
            };
        }
        Ok(true)
    }
    /// 本机事件、对端行为和跨对象命令统一经过相同的动画及物理消费者。
    fn execute(&mut self, commands: Vec<Command>, now: i32) -> Result<()> {
        let definition = self.definition.clone();
        let a = definition
            .action(self.action)
            .context("missing installed ACT")?;
        for cmd in commands {
            // 同一行为后面的转向或下一次物理推进不能改变已发出命令的原点和朝向。
            let (id, position, right) = (self.id, self.position(), self.motion.right);
            let output = |cmd| (id, position, right, cmd);
            match cmd {
                // AEF7E1 的目标需有受击接口，当前普通被动对象无法对自身结算。
                Command::ClearForce => self.force_positions.clear(),
                Command::Hold
                | Command::Down { .. }
                | Command::DamageState(_)
                | Command::AppendHit(_)
                | Command::Appendage(_)
                | Command::Force(_) => {}
                Command::ForcedPosition(_) => anyhow::bail!("force target must be active"),
                Command::DamageBox(enabled) => {
                    // AF14B0 的 RESET 不写 +49D。
                    if let Some(on) = enabled {
                        self.damage_box_enabled = on;
                    }
                }
                Command::SendBehavior(index) => {
                    if !(self.remote && self.peer_id.is_some()) {
                        let n = index.draw(&mut self.random);
                        self.queue_behavior(n.try_into()?)?;
                    }
                }
                Command::Notify(trigger, behavior, targets) => {
                    if let Some(source) = self.peer_id
                        && !self.remote
                    {
                        self.messages.push(
                            BehaviorPacket {
                                source,
                                action: self.action_pair()?,
                                trigger: trigger.try_into()?,
                                behavior: behavior.try_into()?,
                                targets,
                            }
                            .message()?,
                        );
                    }
                }
                command @ (Command::Summon(_) | Command::Teleport(_)) => {
                    self.place(self.candidate(), command)?;
                }
                Command::MoveTo(position) => self.motion.position = position.map(|n| n as f32),
                Command::SpawnSummon(_) | Command::RestoreMp(..) => {}
                Command::Directed(target, command) => match *command {
                    Command::Down {
                        direction,
                        phase,
                        kind,
                        values,
                    } => {
                        if target.alive && !matches!(target.kind, Kind::Passive(_)) {
                            self.held.retain(|k| *k != target.key);
                            let [push, lift] = values.map(|v| v.draw(&mut self.random));
                            let state = Command::DamageState([direction, phase, kind, push, lift]);
                            self.outputs
                                .push(output(Command::Directed(target, Box::new(state))));
                        }
                    }
                    Command::Hold => {
                        if target.alive
                            && !matches!(target.kind, crate::action::Kind::Passive(_))
                            && !self.held.contains(&target.key)
                        {
                            self.held.push(target.key);
                        }
                    }
                    Command::SetAction(ActionTarget::Stand) => {
                        self.held.retain(|k| *k != target.key);
                        self.outputs
                            .push(output(Command::Directed(target, command)));
                    }
                    // AED3DF 只向 IRDMonster、CNAIMonster 或 IRDAICharacter 查询其当前对象。
                    Command::DirectionToTarget => {
                        if matches!(
                            target.kind,
                            crate::action::Kind::Monster(_) | crate::action::Kind::Apc
                        ) && let Some(k) = target.ai_target
                            && let Some(actor) = self.scene.iter().find(|o| o.key == k)
                        {
                            let dir = actor.position[0] > target.position[0];
                            self.outputs.push(output(Command::Directed(
                                target,
                                Box::new(Command::Direction(Some(dir))),
                            )));
                        }
                    }
                    Command::DirectionFromSource(reverse) => {
                        self.outputs.push(output(Command::Directed(
                            target,
                            Box::new(Command::Direction(Some(right ^ reverse))),
                        )));
                    }
                    Command::Force(spec) => self.bind_position(target, spec),
                    Command::AppendHit(offset) => self.append_hit(target, offset),
                    command @ (Command::Teleport(_) | Command::Summon(_)) => {
                        self.place(target, command)?
                    }
                    Command::Create(mut c) => {
                        if !self.resolve_creation(&mut c, &a.owner, target)? {
                            continue;
                        }
                        self.outputs.push((
                            self.id,
                            target.position,
                            target.right,
                            Command::Create(c),
                        ));
                    }
                    Command::Particle(path, offset) => self.outputs.push((
                        self.id,
                        target.position,
                        target.right,
                        Command::Particle(relative(&a.owner, &path)?, offset),
                    )),
                    command => self
                        .outputs
                        .push(output(Command::Directed(target, Box::new(command)))),
                },
                Command::Destroy => return self.destroy(),
                Command::SetAction(target) => return self.request_action(target, now),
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
                // AED1A9 → 43EE70 只改写 +51C。与受击不同，不在这里播放音效或派发 ON DAMAGE。
                Command::SetHp(value) => self.hp = Some(value.draw(&mut self.random)),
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
                    if !self.resolve_creation(&mut data, &a.owner, self.candidate())? {
                        continue;
                    }
                    self.outputs.push((
                        self.id,
                        self.position(),
                        self.motion.right,
                        Command::Create(data),
                    ));
                }
                // 普通 OBJ 没有 AI 当前目标。方向以来源为准时允许对自身取反。
                Command::DirectionToTarget => {}
                Command::DirectionFromSource(reverse) => self.motion.right ^= reverse,
                Command::Direction(direction) => {
                    self.motion.right = direction.unwrap_or(!self.motion.right)
                }
                Command::FaceMovement(v) => self.face_movement = v,
                Command::RandomDirection => self.motion.right = self.random.next_value() & 1 != 0,
                Command::AtEnd(target) => {
                    if let Some(next) = &mut self.next_action {
                        *next = target;
                    }
                }
                Command::ChangeAttack(path) => {
                    self.attack = Some(a.attacks.get(&path).context("missing ACT attack")?.clone());
                    self.history.reset_for_attack();
                }
                Command::Team(team) => self.team = Some(team),
                Command::Homing(enabled) => self.homing = enabled,
                Command::SetColor(rgb) => self.action_color = Some((now, rgb.map(|v| v as u8))),
                Command::ZAcceleration(n) => self.z_acceleration = Some(n.draw(&mut self.random)),
                // AEDA4F 不允许被动对象切到活动对象的攻击状态。AF22AD 等对受体另作类型检查。
                Command::ColorChange(_)
                | Command::ChangeActionFile(..)
                | Command::AttackAction(..)
                | Command::Message(_)
                | Command::LimitControl(_)
                | Command::Camouflage(..)
                | Command::HoldDownAnimation => {}
                Command::ActiveStatus(slot) => self.hit_statuses.push(slot),
                // AF10A0 先转为 CNAIMonster，普通 CNRDPassiveObject 不调用 7AB4E0。
                Command::Outline(_) => {}
                Command::Width(value) => self.width = Some(value),
                Command::PassType(value) => self.pass_type = Some(value),
                Command::FollowingParticle(..)
                | Command::AttachedParticle(_)
                | Command::GasParticle(_)
                | Command::StopSound
                | Command::MotionSound(..)
                | Command::Speech(_)
                | Command::Wind(_)
                | Command::MonsterCreation(_)
                | Command::Flash(_)
                | Command::Sound(_)
                | Command::Shake(_) => self.outputs.push(output(cmd)),
                Command::Assign(..) | Command::RandomCustom(..) | Command::SelectCustom(..) => {
                    unreachable!("expression consumed during dispatch")
                }
                Command::Trigger(..) => {
                    unreachable!("trigger consumed during dispatch")
                }
            }
        }
        Ok(())
    }
    /// 对象时钟不随角色换动作而重置。
    pub(crate) fn update(&mut self, now: i32, parent: [i32; 3], alive: bool) -> Result<()> {
        self.update_on_map(now, parent, alive, None, &[], &mut Vec::new())
    }
    /// 52324E → 675F10 → 6791A0。只在本次运动受阻时按接触点创建一次场景动画。
    fn update_on_map(
        &mut self,
        now: i32,
        parent: [i32; 3],
        _alive: bool,
        map: Option<&crate::world::CNRDMap>,
        bodies: &[MovementBody],
        effects: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        use crate::particle::ParticleStep;
        let delta = now.wrapping_sub(self.last);
        ensure!(delta >= 0, "object clock moved backwards");
        let delta = self.hit_pause_elapsed(now, delta)?;
        self.last = now;
        let age = now.wrapping_sub(self.motion.spawn.at);
        let definition = self.definition.clone();
        let doc = &definition.document;
        // 900D81…900E0C 的四种销毁条件均不检查父对象存活。
        if self.dead || self.hit_pause.is_some() {
            return Ok(());
        }
        // 6B5230 在更新时取直接来源的平面坐标，攻击框和两层动画均随之移动。
        if matches!(definition.class, factory::Class::Blast(_)) && self.level == 2 {
            self.motion.position = [parent[0] as f32, parent[1] as f32, 0.];
        }
        // 6CB09F 即使没有位移也调用 +B8，原地被挡时经 +170 回收。
        if matches!(definition.class, factory::Class::IceWaveUp)
            && !self.can_move_to(self.position(), map, bodies, &mut None)
        {
            return self.destroy();
        }
        if let Some(p) = &self.particle {
            let previous = self.motion.position;
            let step = if self.tracking.is_some() {
                self.advance_homing_particle(now, age, delta)?
            } else {
                self.motion.step(p, now)?
            };
            if step == ParticleStep::Expired {
                return self.destroy();
            }
            if let Some(tail) = &mut self.tail {
                tail.advance(self.motion.position, now, self.motion.right)?;
            }
            if matches!(self.definition.class, factory::Class::KallaShadow(_))
                && self.position()[2] <= 0
            {
                self.move_collision(now)?;
                return self.destroy();
            }
            if matches!(self.definition.class, factory::Class::OnLand(..))
                && self.position()[2] <= 0
            {
                self.class_emitted = true;
                return self.destroy();
            }
            let rolling = matches!(self.definition.class, factory::Class::RedRock)
                && !self.class_emitted
                && self.position()[2] <= 0;
            if rolling {
                self.motion.position[2] = 0.;
                if !self.remote || self.peer_id.is_none() {
                    self.roll_rock(self.position(), now)?;
                } else {
                    // 接收端不以负高度启动第二次移动，等控制端发回 0x09。
                    self.motion.position[0..2].copy_from_slice(&previous[..2]);
                }
            }
            let position = self.position();
            let mut other = None;
            // 专用投射物只在越过地面时切换碰撞动画。普通 PTL 仍遵守自己的落地方式。
            let special = self.bounded_by_map();
            // 52324E..52329D PTL 更新后的坐标先走 +B8，再走 +B4。静止帧同样检查足迹。
            let blocked = !self.can_move_to(position, map, bodies, &mut other) || position[2] < 0;
            if blocked && special {
                self.move_collision(now)?;
                if self.dead {
                    return Ok(());
                }
                if let Some(clips) = &self.collision {
                    let clip = if position[2] <= 0 {
                        &clips.floor
                    } else {
                        &clips.wall
                    };
                    effects.push(clip.place(now, position, self.motion.right)?);
                }
                return self.destroy();
            } else if blocked {
                // 52329D 先以本帧实际碰撞位置通知 +288，销毁附层和直达命中都使用该坐标。
                let stop = self.blocked(other, now)?;
                // 5232B8 只对模式一回退坐标。普通投射物的接收端应在本帧碰撞点接收 17h。
                if self.dead || self.pending_contact || stop {
                    return Ok(());
                }
                self.motion.position = previous;
                self.motion.velocity = [0.; 3];
                if step == ParticleStep::Landed {
                    return self.destroy();
                }
            } else if step == ParticleStep::Landed && !special && !rolling {
                self.move_collision(now)?;
                return self.destroy();
            }
        } else {
            let rolling = self.stone_acceleration();
            for i in 0..3 {
                let gravity = doc.under_gravity && i == 2;
                let mut axis = crate::physics::MotionAxis {
                    position: self.motion.position[i],
                    velocity: self.motion.velocity[i],
                    acceleration: if i == 0 {
                        rolling
                    } else if i == 2 {
                        self.z_acceleration.unwrap_or(if gravity {
                            crate::physics::BASE_GRAVITY
                        } else {
                            0
                        })
                    } else {
                        0
                    },
                    acceleration_remaining_ms: -1,
                };
                let mut point = self.position();
                let mut other = None;
                let mut can_move = |v| {
                    if i == 2 {
                        return v >= 0;
                    }
                    point[i] = v;
                    self.can_move_to(point, map, bodies, &mut other)
                };
                let state = axis.advance(delta, Some(&mut can_move))?;
                self.motion.position[i] = axis.position;
                if state == crate::physics::AxisMotionState::Blocked {
                    self.motion.velocity[i] = 0.;
                    if self.blocked(other, now)? {
                        return Ok(());
                    }
                } else if i == 0 && rolling != 0 {
                    // 长帧跨过零速时停住，不能由减速转成反向加速。
                    let stopped = axis.velocity.signum() != self.motion.velocity[0].signum();
                    self.roll(if stopped { 0. } else { axis.velocity }, now)?;
                } else {
                    self.motion.velocity[i] = axis.velocity;
                }
            }
        }
        if self.face_movement && self.motion.velocity[0] != 0. {
            self.motion.right = self.motion.velocity[0] > 0.;
        }
        if self.particle.is_none() {
            self.advance_homing(age, delta);
        }
        let pos = self.position();
        for (created, p) in self.created_particles.iter_mut().zip(&doc.particles) {
            if !*created && (age as u32) > p.delay as u32 {
                *created = true;
                let path = relative(&self.definition.owner, &p.path)?;
                // 4ABD60 在创建时登记初始位置。4ABEE3 仅为跟随项刷新原点。
                let (origin, command) = match p.follow_parent {
                    Some(offset) => (pos, Command::FollowingParticle(path, offset)),
                    None => (
                        self.motion.spawn.position.map(round_coordinate),
                        Command::Particle(path, [0; 3]),
                    ),
                };
                self.outputs
                    .push((self.id, origin, self.motion.right, command));
                if let Some(s) = &p.sound
                    && !s.is_empty()
                {
                    self.outputs
                        .push((self.id, pos, self.motion.right, Command::Sound(s.clone())));
                }
            }
        }
        if self.started && delta == 0 && self.pending_frames.is_empty() {
            self.advance_force(map, bodies);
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
        // 639CF0 的第一附层结束位须在附层回收之前读取。
        if matches!(self.definition.class, factory::Class::AshenForkSub)
            && self.attached.iter().any(|sub| sub.layer == 1 && sub.clock.finished)
        {
            self.class_emitted = true;
        }
        // 643DF1 由收招显式卸下剑阵附层。在此之前与主层一起停留在第 1 帧。
        if !matches!(self.definition.class, factory::Class::HundredSword(_)) || self.class_emitted {
            self.attached.retain(|sub| !sub.clock.finished);
        }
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
        self.advance_force(map, bodies);
        if self.failed_animation || self.animation.as_ref().is_some_and(|a| a.finished) {
            if self.definition.pooled_auto_remove == Some(true) {
                return self.destroy();
            }
            if self.animation.as_ref().is_none_or(|a| !a.clip.looping)
                && let Some(action) = self.next_action.take()
            {
                return self.request_action(action, now);
            }
        }
        // 4AAE90 先通过 4FD180 推进运动和动作，再由 4AAB70 检查销毁条件。
        if doc.destroy.time_limit.is_some_and(|t| age > t) {
            return self.destroy();
        }
        match doc.destroy.condition.as_str() {
            "[on end of animation]"
                if self.failed_animation || self.animation.as_ref().is_some_and(|v| v.finished) =>
            {
                self.destroy()?
            }
            "[z pos equal zero]" if self.position()[2] == 0 => self.destroy()?,
            "[not destroy and z pos equal zero]"
                if self.position()[2] == 0 && !self.indexes_created =>
            {
                if self.definition.document.destroy.action == "[object create after destroy]" {
                    self.create_indexes(false);
                }
            }
            _ => {}
        }
        Ok(())
    }
}
/// 548E20 和 548E70 的房间镜头震动，时钟和两次抽取都独立于角色运动。
pub struct CameraShake {
    start: i32,
    duration: i32,
    amplitude: i32,
    random: SeededRandom,
    pub offset: [i32; 2],
}
impl Default for CameraShake {
    /// 空房间没有震动。
    fn default() -> Self {
        Self {
            start: 0,
            duration: 0,
            amplitude: 0,
            random: SeededRandom {
                seed: INITIAL_GLOBAL_RANDOM_SEED,
            },
            offset: [0; 2],
        }
    }
}
impl ObjectWorld {
    /// 63C371 最后一次请求保留原物件坐标，交给本端房间相机投影。
    pub(crate) fn shake_in_view(&mut self, position: [i32; 3], shake: [i32; 2]) {
        self.view_shake = Some((position, shake));
    }
}

impl CameraShake {
    /// 51BE10、51BE50 返回场景相机下的屏幕坐标。先检查可见性，再按顺序处理无条件震动。
    pub fn consume_world(
        &mut self,
        world: &mut ObjectWorld,
        now: i32,
        project: impl FnOnce([i32; 3]) -> [i32; 2],
    ) {
        if let Some((point, shake)) = world.view_shake.take() {
            let [x, y] = project(point);
            if (0..640).contains(&x) && (0..480).contains(&y) {
                self.request(now, shake);
            }
        }
        self.consume(&mut world.outputs, now);
    }

    /// 548E20 用本次请求覆盖时长和幅度。零幅度同时清除上次的偏移。
    fn request(&mut self, now: i32, [amount, duration]: [i32; 2]) {
        if duration >= 0 && amount >= 0 {
            self.start = now;
            self.amplitude = amount;
            self.duration = duration;
            if amount == 0 {
                self.offset = [0; 2];
            }
        }
    }

    /// AF07D2 和 6BF499 的两个调用方共用覆盖式计时器，负时长不发请求。
    pub fn consume(&mut self, outputs: &mut Vec<ObjectOutput>, now: i32) {
        outputs.retain(|(_, _, _, cmd)| {
            let Command::Shake([amount, duration]) = cmd else {
                return true;
            };
            self.request(now, [*amount, *duration]);
            false
        });
    }
    /// 548E8B 取闭区间内的两个整数，548ECD 在等于时长时清零。
    pub fn advance(&mut self, now: i32) {
        if self.amplitude == 0 {
            return;
        }
        let width = self.amplitude as u32 * 2 + 1;
        self.offset = std::array::from_fn(|_| {
            let n = crate::random::next_time_random(None, &mut self.random, &mut || now as u32);
            (n % width) as i32 - self.amplitude
        });
        if now.wrapping_sub(self.start) >= self.duration {
            self.offset = [0; 2];
            self.amplitude = 0;
        }
    }
}

/// 在命令发出时保存来源、坐标及朝向，场景可在稍后安全消费。
pub type ObjectOutput = (u32, [i32; 3], bool, Command);

/// 在对象的出生事件之前一起安装定义、创建等级和直接创建者。
pub(crate) struct ObjectSpawn {
    pub definition: Arc<ObjectDefinition>,
    pub level: i32,
    pub master: Option<Key>,
}
#[derive(Default)]
pub struct ObjectWorld {
    pub(crate) owner_attack: Option<crate::combat::character_damage::InheritedAttack>,
    /// 仅保存仍有待处理创建请求的已移除父对象。键是世界内完整实例号，不复用 15 的低十六位。
    pending_attacks: std::collections::HashMap<u32, crate::combat::character_damage::InheritedAttack>,
    pub(crate) landed: Vec<(Identity, Arc<ObjectDefinition>, i32, [i32; 3], Option<bool>)>,
    map_releases: Vec<Identity>,
    /// 945A43..945A7F 只在地图实例实际销毁时产生一次任务事件，不以掉落释放代替销毁。
    pub destroyed_map_objects: Vec<u32>,
    bells: Vec<(i32,[i32;3])>,
    pub map_animations: Vec<([i32; 3], AttachedAnimation, Option<[u8; 4]>)>,
    hp_numbers: Vec<damage::Number>,
    pub(crate) reserved_summons: std::collections::HashSet<u16>,
    summon_random: Option<SeededRandom>,
    departures: Vec<Candidate>,
    shared_triggers: Option<Arc<crate::action::TriggerScene>>,
    bodies: Arc<[MovementBody]>,
    /// 选敌时读取同一帧的受击高度和抓取门，独立于决定通行的碰撞体。
    pub hold_targets: Arc<[HoldTarget]>,
    scene: Arc<[Candidate]>,
    owner: Option<Identity>,
    pub(crate) remote: bool,
    messages: Vec<PeerMessage>,
    pub directed: Vec<(Candidate, Candidate, Command)>,
    /// 4ADB1E 的短末动作可能在 16 到达前结束，保留该房已移除来源的原声明与坐标。
    pub(crate) last_sources: Vec<(Candidate, Arc<ObjectDefinition>)>,
    expected_children: Vec<(Identity, crate::action::Create)>,
    expected_removals: Vec<lifecycle::RemovalChild>,
    contact_children: Vec<contact_creation::ContactChild>,
    released_vines: Vec<VineBinding>,
    /// 只登记本机已经发出创建的对象，远端接收和删除绝不回送。
    pub(crate) published: std::collections::BTreeSet<[u16; 2]>,
    /// 离屏回放区分 17 实际注销的实例与 PTL 自行到期。
    pub received_removals: usize,
    pub effects: Vec<WorldAnimation>,
    pub instances: Vec<PassiveObject>,
    /// 4FA3A0 由原施法角色创建的后继对象，须回到角色端取技能修正和网络归属。
    pub(crate) wave_children: Vec<OwnedSpawn>,
    pub(crate) eye_claws: Vec<wave_eye::Claw>,
    pub(crate) bead_explosions: Vec<reflect_guard::Explosion>,
    pub outputs: Vec<ObjectOutput>,
    view_shake: Option<([i32; 3], [i32; 2])>,
    next: u32,
    /// 51E7F0 同一席位的召唤物和独立物件共用实例号空间。
    pub(crate) summon_ids: std::collections::BTreeSet<u16>,
}
impl ObjectWorld {
    /// 换房时物件不会逐个走销毁事件。只把旧物件的停声命令留在新房首次收音之前。
    pub(crate) fn reset_for_room(&mut self) {
        self.view_shake = None;
        let mut previous = std::mem::take(self);
        for object in &mut previous.instances {
            object.stop_motion_sound();
            previous.outputs.append(&mut object.outputs);
        }
        self.outputs.extend(previous.outputs.into_iter().filter(|(_, _, _, cmd)| {
            matches!(cmd, Command::MotionSound(_, None))
        }));
    }

    /// 可靠 17 和随后 16 可在同一轮收包。若原行尚未清出，按移除时坐标读取末动作。
    pub(crate) fn removed_action(&self, id: Identity) -> Option<(Candidate, &ObjectDefinition)> {
        let o = self.instances.iter().find(|o| o.dead && o.peer_id == Some(id))?;
        Some((o.candidate(), o.definition.last_action.as_deref()?))
    }

    /// 末动作只持有房间当前的候选快照，已死的父对象不再参与 WHICH 检查。
    pub(crate) fn install_last_scene(&mut self, owner:Identity, scene:Arc<[Candidate]>) {
        self.owner = Some(owner);
        self.scene = scene;
    }
    /// 怪物 ACT 的目标检查与物件触发器读取同一帧的场景，避免重新收集所有对象。
    pub(crate) fn action_scene(&self) -> &[crate::action::Candidate] {
        &self.scene
    }
    /// 4AC169 沿直接来源读取等级。仅更新怪物自己的场景，不重写换主前已发射物件的控制标志。
    pub(crate) fn install_monster_source(&mut self, me: Candidate) {
        self.scene = Arc::from([me]);
    }

    /// 用现存角色和召唤物更新 51E7F0 的保留表，离场后不再占用编号。
    pub(crate) fn reserve_summons(&mut self, actors: impl Iterator<Item = Identity>) {
        self.reserved_summons.clear();
        self.reserved_summons.extend(actors.map(|a| a[1]));
    }
    /// 51E81A..51E881 从随机起点环绕 FFFF，跳过已分配被动对象和本批预约号。
    pub fn allocate_summon(&mut self, net: u16, now: i32) -> Result<Identity> {
        let rng = self.summon_random.get_or_insert(SeededRandom {
            seed: INITIAL_GLOBAL_RANDOM_SEED,
        });
        let start = crate::random::next_time_random(None, rng, &mut || now as u32);
        let count = u32::from(u16::MAX);
        let id = (0..count)
            .map(|n| ((start + n) % count) as u16)
            .find(|id| {
                !self.reserved_summons.contains(id)
                    && !self.summon_ids.contains(id)
                    && !self
                        .instances
                        .iter()
                        .any(|o| o.id as u16 == *id || o.peer_id == Some([net, *id]))
            })
            .context("summon object numbers exhausted")?;
        self.reserved_summons.insert(id);
        Ok([net, id])
    }
    /// 46DE72 的无 PTL 创建在控制端分配网络号，受控端保留消息里的原编号。
    pub fn bind_equipment(&mut self, id: u32, identity: [u16; 2]) -> Result<()> {
        ensure!(
            identity[1] != u16::MAX && !self.instances.iter().any(|o| o.peer_id == Some(identity)),
            "duplicate equipment object identity"
        );
        let obj = self
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing equipment object")?;
        ensure!(obj.peer_id.is_none(), "equipment object already bound");
        obj.peer_id = Some(identity);
        Ok(())
    }
    /// 46DE1D 空路径使用目标原坐标，非空路径由 45A1F0 从装备目录加载并经过 4FA8F0 朝向换算。
    pub fn create_equipment(
        &mut self,
        archive: &Archive,
        effect: &dnf_pvf::equipment::PassiveObjectEffect,
        origin: [i32; 3],
        target: [i32; 3],
        right: bool,
        now: i32,
    ) -> Result<u32> {
        if effect.mode != 0 {
            return self.warning(archive, origin, target, right, effect, now);
        }
        if effect.particle.is_empty() {
            self.create_at_level(
                ObjectDefinition::load(archive, effect.index)?.into(),
                target.map(|n| n as f32),
                right,
                now,
                effect.level,
            )
        } else {
            self.create_equipment_particle(archive, effect, origin, right, now, None)
        }
    }

    /// 瞬时攻击与持久对象共用编号空间。瞬时攻击仅保留本次通知的标识。
    pub fn allocate_id(&mut self) -> Result<u16> {
        // 显式绑定的网络号可能与本机自增号不同。控制端后续绑定预警也使用这个号，需同时避开两者。
        let first = self.next.wrapping_add(1);
        self.next = if first as u16 != u16::MAX
            && !self.reserved_summons.contains(&(first as u16))
            && !self.summon_ids.contains(&(first as u16))
            && !self.instances.iter().any(|o| {
                o.id as u16 == first as u16
                    || (!self.remote && o.peer_id.is_some_and(|id| id[1] == first as u16))
            }) {
            first
        } else {
            let mut occupied = self.reserved_summons.clone();
            occupied.extend(&self.summon_ids);
            occupied.insert(u16::MAX);
            for obj in &self.instances {
                occupied.insert(obj.id as u16);
                if !self.remote
                    && let Some(peer) = obj.peer_id
                {
                    occupied.insert(peer[1]);
                }
            }
            (0..=u16::MAX)
                .map(|step| first.wrapping_add(u32::from(step)))
                .find(|id| !occupied.contains(&(*id as u16)))
                .context("local object identities exhausted")?
        };
        Ok(self.next as u16)
    }
    /// ACT 及场景直接创建的对象不需要额外构造一个虚假的 PTL。
    pub fn create(
        &mut self,
        definition: Arc<ObjectDefinition>,
        position: [f32; 3],
        right: bool,
        now: i32,
    ) -> Result<u32> {
        self.create_at_level(definition, position, right, now, 0)
    }
    /// 等级在出生事件和首帧 ACT 之前安装，预警结束与落地产生的对象继承发射等级。
    pub(crate) fn create_at_level(
        &mut self,
        definition: Arc<ObjectDefinition>,
        position: [f32; 3],
        right: bool,
        now: i32,
        level: i32,
    ) -> Result<u32> {
        let spawn = crate::particle::Spawn {
            object: 0,
            at: now,
            position,
            rotation: [0.; 3],
            variation: Default::default(),
        };
        self.spawn_with_bounds(
            definition,
            None,
            ParticleMotion::new(spawn, right),
            false,
            level,
        )
    }
    /// 动作、HP、命中历史和父对象状态全部按实例建立。
    pub(crate) fn spawn(
        &mut self,
        definition: Arc<ObjectDefinition>,
        particle: Option<Arc<ParticleDocument>>,
        motion: ParticleMotion,
    ) -> Result<u32> {
        self.spawn_with_bounds(definition, particle, motion, false, 0)
    }
    /// 创建即执行首帧运动，直线投射物必须在此之前启用世界坐标换算和边界检查。
    pub(crate) fn spawn_with_bounds(
        &mut self,
        definition: Arc<ObjectDefinition>,
        particle: Option<Arc<ParticleDocument>>,
        motion: ParticleMotion,
        bounded: bool,
        level: i32,
    ) -> Result<u32> {
        self.spawn_registered(
            ObjectSpawn {
                definition,
                level,
                master: self.owner.map(Key::Character),
            },
            particle,
            motion,
            bounded,
            None,
        )
    }
    /// 将控制者及网络编号安装在首帧 ACT 之前，避免受控端自行执行 ON SET ACTION。
    pub(crate) fn spawn_registered(
        &mut self,
        ObjectSpawn {
            definition,
            level,
            master,
        }: ObjectSpawn,
        particle: Option<Arc<ParticleDocument>>,
        motion: ParticleMotion,
        bounded: bool,
        binding: Option<(u16, Option<u16>)>,
    ) -> Result<u32> {
        // 对象号 0xffff 保留，剩余编号全部在用时不能再循环寻找空号。
        ensure!(
            self.instances.len() < usize::from(u16::MAX),
            "local object identities exhausted"
        );
        let a = &definition.basic;
        let failed_animation = !a.path.is_empty() && a.clip.is_none();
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
        let mut state = a
            .program
            .as_ref()
            .map(|p| State::new(p, now))
            .unwrap_or_default();
        state.install_actions(
            definition
                .actions
                .iter()
                .map(|a| a.as_ref()?.program.as_ref()),
        );
        state.flags.room = self.trigger_scene();
        self.allocate_id()?;
        let peer_id = binding.map(|(net, id)| [net, id.unwrap_or(self.next as u16)]);
        if let Some(id) = peer_id {
            ensure!(
                id[1] != u16::MAX && !self.instances.iter().any(|o| o.peer_id == Some(id)),
                "invalid object identity"
            );
            self.expected_children
                .retain(|(parent, c)| *parent != id && c.controller != Some(id));
        }
        // 4AA360 只读取直接父对象。换装后出生的二级对象仍取其父 OBJ 的旧值。
        let parent = match master {
            Some(Key::Passive(owner, id)) if owner == self.owner =>
                self.instances.iter().find(|p| p.id == id),
            _ => None,
        };
        let inherited_attack = match master {
            Some(Key::Character(id)) if Some(id) == self.owner => self.owner_attack,
            Some(Key::Passive(owner,id)) if owner == self.owner && parent.is_none() =>
                self.pending_attacks.get(&id).copied(),
            _ => parent.and_then(|p| p.inherited_attack),
        };
        // 4AC169 默认一级。能读取直接父对象时避免再次遍历全场。
        let source_level = inherited_attack.map(|a| i32::from(a.level))
            .or_else(|| parent.map(|p| p.source_level))
            .or_else(|| {
                let mut current = master?;
                for _ in 0..self.scene.len() {
                    let parent = self.scene.iter().find(|v| v.key == current)?;
                    if !matches!(parent.kind, Kind::Passive(_)) {
                        return Some(parent.level);
                    }
                    current = parent.master?;
                }
                None
            }).unwrap_or(1);
        let mut object = PassiveObject {
            inherited_attack,
            source_level,
            warning: None,
            falling: None,
            ice_wave: None,
            snow_emitted: false,
            vine_targets: Vec::new(),
            column: None,
            pending_flash:None,
            motion_sound_group: None,
            motion_emitters:Vec::new(),
            class_emitted: false,
            ice_pillar: None,
            wave_area: None,
            eye: None,
            bead: None,
            hit_pause: None,
            scene_effects: Vec::new(),
            contact_effects: Vec::new(),
            contact_created: false,
            will_driver: None,
            khazan:None,
            rasa:None,
            tombstone_dug: false,
            kalla: None,
            rock_hit: false,
            last_class_reset: now,
            visual_index: 0,
            next_visual: None,
            hit_reset: None,
            vane: None,
            vehicle_emitter:None,
            origin_height: 0,
            scene: self.snapshot(),
            owner: self.owner,
            remote: self.remote,
            append_hits: Vec::new(),
            pending_behaviors: Vec::new(),
            master,
            hit_target: None,
            pending_contact: false,
            interceptor: None,
            held: Vec::new(),
            force_positions: Vec::new(),
            damage_box_enabled: true,
            attacker: None,
            hp_numbers: vec![],
            messages: Vec::new(),
            action_color: None,
            exiting: false,
            z_acceleration: None,
            hit_statuses: vec![],
            peer_id,
            creation: None,
            particle_creation: None,
            stationary_creation: None,
            dual_hits: None,
            action_requests: None,
            bounded,
            tail: None,
            body_target: None,
            blast_target: None,
            body_boxes: vec![],
            hit_effect: None,
            collision: None,
            success_sound: None,
            gunner_bullet: false,
            piercing_power: definition.document.piercing_power,
            width: definition.document.width,
            pass_type: definition.document.pass_type.clone(),
            passage: Default::default(),
            // 4AD9CE 先装 OBJ 队伍，944E75 → 4AA383 再从直接父对象复制。地图物件没有这次覆盖。
            team: if let Some(key) = master {
                parent.and_then(|p| p.team)
                    .or_else(|| self.scene.iter().find(|c| c.key == key)?.team)
            } else {
                definition.document.team.filter(|&team| team != -1)
                    .or_else(|| definition.document.trap.then_some(200))
            },
            tracking: None,
            indexes_created: false,
            frame_sound_played: false,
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
            failed_animation,
            additional: Default::default(),
            next_action: a.at_end(ActionTarget::Stand),
            face_movement: false,
            level,
            id: self.next,
            hp: definition.durability(),
            stage: Default::default(),
            history: HitHistory::default(),
            motion,
            created_particles: vec![false; definition.document.particles.len()],
            particle,
            animation,
            definition,
            dead: false,
            action: ActionTarget::Stand,
            received_state: None,
            state,
            attack_enabled: true,
            last: now,
            started: false,
            pending_frames,
            outputs: Vec::new(),
        };
        object.start_homing();
        object.start_class()?;
        object.start_map_attachments(now)?;
        object.sound("[after object create]", None);
        let (parent, alive) = object.master_position(object.position(), true);
        object.update(now, parent, alive)?;
        self.instances.push(object);
        Ok(self.next)
    }
    /// 收取创建或命中回调产生的命令，无须再推进一次物理或触发器。
    pub(crate) fn collect_outputs(&mut self) {
        for object in &mut self.instances {
            self.effects.append(&mut object.contact_effects);
            if let Some(warning) = object.stage.warning.take() {
                self.map_animations.push((warning.0, warning.1, None));
            }
            if let Some(c) = object.stage.expected.take()
                && let Some(id) = object.peer_id
            {
                self.expected_children.push((id, c));
            }
            if std::mem::take(&mut object.stage.bell)
                && let Some(team) = object.team
            {
                self.bells.push((team, object.position()));
            }
            if std::mem::take(&mut object.stage.pending)
                && let Some(id) = object.peer_id
            {
                self.map_releases.push(id);
            }
            if let Some(heart) = object.stage.heart.take() {
                let mut pos = object.position();
                if object.fairy().is_some_and(|f| f.deathmatch()) { pos[2] = 0; }
                self.map_animations.push((pos, heart, None));
            }
            if let Some(last) = object.stage.last.take() {
                let mut pos = object.position();
                // 638810 只给上方的消失动画传入三色，地面动画保留帧本色。
                let color = object.fairy().filter(|f| f.deathmatch()).map(|_| {
                    pos[2] -= 5;
                    let d = &object.definition.document.int_data;
                    [d[9] as u8, d[10] as u8, d[11] as u8, 255]
                });
                self.map_animations.push((pos, last, color));
            }
            self.messages.append(&mut object.messages);
            self.hp_numbers.append(&mut object.hp_numbers);
            self.outputs.append(&mut object.outputs);
        }
    }
    /// 气体发射结束时立即通知网络和音频。销毁行为产生的其他命令留给下一次正常收集。
    pub(crate) fn finish_gas(&mut self, owner: u32) -> Result<()> {
        if let Some(object) = self.instances.iter_mut().find(|o| o.id == owner && !o.dead) {
            object.destroy()?;
            self.messages.append(&mut object.messages);
            if let Some(i) = object
                .outputs
                .iter()
                .position(|(_, _, _, cmd)| matches!(cmd, Command::StopSound))
            {
                self.outputs.push(object.outputs.remove(i));
            }
        }
        Ok(())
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
        self.advance_with_source(now, parent, alive, map, None)
    }
    /// 来源存在时，物件在原调用点临时借用当前技能数据，避免把装备状态复制到每个实例。
    pub(crate) fn advance_with_source(
        &mut self,
        now: i32,
        parent: [i32; 3],
        alive: bool,
        map: Option<&crate::world::CNRDMap>,
        mut source: Option<crate::skill::SkillSource<'_>>,
    ) -> Result<()> {
        for (_, animation, _) in &mut self.map_animations {
            animation.clock.advance(now)?;
        }
        self.map_animations.retain(|(_, a, _)| !a.clock.finished);
        for effect in &mut self.effects {
            if let Some(offset) = effect.follow_offset {
                effect.position = std::array::from_fn(|i| parent[i] + offset[i]);
            }
            effect.animation.advance(now)?;
        }
        self.effects.retain(|e| !e.animation.finished);
        let mut last_actions = Vec::new();
        let mut warnings = Vec::new();
        let mut impacts = Vec::new();
        let scene = self.snapshot();
        let triggers = self.trigger_scene();
        for object in &mut self.instances {
            self.effects.append(&mut object.contact_effects);
            object.state.flags.room = triggers.clone();
            object.scene = scene.clone();
            object.flush_behaviors(now)?;
            object.bend_grass(now, &self.bodies)?;
            object.advance_trap(now)?;
            let (pos, live) = object.master_position(parent, alive);
            if !object.dead && object.khazan.is_some() {
                object.initialize_field(source.as_mut())?;
            }
            object.update_on_map(now, pos, live, map, &self.bodies, &mut self.effects)?;
            if !object.dead && object.animation.as_ref().is_some_and(|a| a.finished) {
                object.finish_pool_motion(now)?;
            }
            if object.bead.is_some() {
                object.advance_bead(now, &mut self.bead_explosions)?;
            }
            if !object.dead && object.rasa.is_some(){
                object.advance_rasa_child(now,alive,live,source.as_mut())?;
            }
            if !object.dead && object.wave_area.is_some() {
                object.advance_wave_area(now,parent,alive)?;
            }
            if !object.dead && object.will_driver.is_some() {
                object.update_driver(now, live)?;
            }
            if let factory::Class::OnLand(child, level) = &object.definition.class
                && std::mem::take(&mut object.class_emitted)
            {
                let [x, y, _] = object.position();
                if let Some(id) = object.peer_id {
                    if self.published.contains(&id) {
                        self.landed.push((id, child.clone(), *level, [x, y, 0], None));
                    }
                } else {
                    impacts.push((
                        child.clone(),
                        [x, y, 0],
                        *level,
                        None,
                        object.candidate().key,
                    ));
                }
            }
            if !object.dead && object.eye.is_some() {
                object.advance_eye(now, pos, &mut self.eye_claws, &mut self.effects)?;
            }
            if !object.dead && object.ice_wave.is_some() {
                object.update_ice_wave(now, map, &self.bodies)?;
            }
            if !object.dead
                && (object.ice_pillar.is_some()
                    || matches!(object.definition.class, factory::Class::FireWaveBig(_)))
            {
                object.advance_swordman_wave(now, map, &self.bodies, &mut self.wave_children)?;
            }
            if !object.dead {
                object.update_class(now, &mut self.effects)?;
                object.animation_sounds();
            }
            if !object.dead
                && object
                    .animation
                    .as_ref()
                    .is_some_and(|clock| clock.finished)
                && !(object.remote && object.peer_id.is_some())
                && let Some(warning) = object.warning.take()
            {
                warnings.push(warning);
                object.destroy()?;
            }
            if !object.dead
                && let Some(definition) = object.advance_falling(now)?
            {
                let [x, y, _] = object.position();
                impacts.push((
                    definition,
                    [x, y, 0],
                    object.impact_level(),
                    object.peer_id,
                    object.candidate().key,
                ));
            }
        }
        // 6BBD66 先创建，6BBD8B 后回收。接收方在 17 到来之前仍可据父对象核验。
        for (definition, pos, level, network, master) in impacts {
            let direction = dnf_protocol::peer::ObjectDirection::Neutral;
            if let Some(parent) = network {
                self.send_child(
                    parent,
                    parent[0],
                    ObjectSpawn {
                        definition,
                        level,
                        master: Some(master),
                    },
                    pos,
                    direction,
                    now,
                )?;
            } else {
                self.stationary_with_binding(
                    ObjectSpawn { definition, level, master: Some(master) },
                    pos, direction.initial_right(), now, None,
                )?;
            }
        }
        self.snow_children(now)?;
        self.resolve_directed(now)?;
        self.notify_removals(now)?;
        self.create_removal_children(now)?;
        for object in &mut self.instances {
            if object.dead && object.bead.is_some() {
                object.remove_bead(now, &mut self.effects)?;
            }
        }
        for object in &self.instances {
            if object.dead
                && let Some(last) = &object.definition.last_action
            {
                let source = object.peer_id.filter(|id| id[0] == dnf_protocol::peer::MAP_OBJECT_NETWORK
                    && last.commands().any(|c| matches!(c, Command::Summon(_))));
                last_actions.push((last.clone(), object.position(), object.motion.right, source));
            }
        }
        // 6CBEB9 的子对象创建先于标记销毁请求。
        for item in warnings {
            self.finish_warning(item, now)?;
        }
        self.collect_outputs();
        for o in self.instances.iter_mut().filter(|o| o.dead) {
            if o.destroying && !o.definition.is_pooled()
                && o.peer_id.is_some_and(|id| id[0] == dnf_protocol::peer::MAP_OBJECT_NETWORK)
            {
                self.destroyed_map_objects.push(o.definition.index);
            }
            self.released_vines
                .extend(o.vine_targets.drain(..).map(|mut v| {
                    v.ended = true;
                    v
                }));
        }
        self.preserve_creation_sources();
        self.instances.retain(|o| !o.dead);
        let existing = self.instances.len();

        // 4ADA00..4ADB66 在移出场景时另建对象，沿用移除时的整数坐标和朝向。
        for (last, position, right, source) in last_actions {
            if let Some([network, uid]) = source {
                self.create_stationary(last.clone(), position, right, 0, now, (network, Some(uid)))?;
                let actor = self.instances.last().context("missing MAP last action")?;
                self.last_sources.push((actor.candidate(), last));
            } else {
                self.create(last, position.map(|n| n as f32), right, now)?;
            }
        }
        for actor in &mut self.instances[existing..] {
            self.outputs.append(&mut actor.outputs);
        }
        Ok(())
    }
}
