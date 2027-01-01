//! 被动对象的共享定义和独立实例。发射器、角色与每个对象各自拥有时间轴。
use crate::character::active_status::ActiveStatus;
use crate::global::animation::{
    AniLayerListSize, AnimationProc, CreateAnimation, GetAnifRotateAngle,
    GetAnimationFrameIndex, IsEnd, ProcAnimation, Rewind, SetAnimationCurrentTimeByFrame,
    SetfRotateAngle,
};
use crate::global::attack::{GetCustomAttackInfo, SetCurrentAttackPower};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetXPos, GetZPos, IsBoss};
/// 4AAABA…4AAB61 的公共动作编号。派生物件同号仍由各自的状态接收函数解释。
pub(crate) mod state {
    pub(crate) const STAND: u8 = 0;
    pub(crate) const DAMAGE: u8 = 1;
    /// 4AC22D 的普通物件与 49C213 的地图物件从不同位置开始读取自定义动作。
    pub(crate) const FIRST_CUSTOM: u8 = 2;
    pub(crate) const MAP_FIRST_CUSTOM: u8 = 3;
}

mod additional;
mod at_mechanic_feedback;
mod ranger_hawk;
mod frame_afterimages;
pub(crate) mod at_spitfire_lightning;
mod fighter;
pub(crate) use fighter::HitGroup;
mod nen_flower;
pub(crate) mod mechanic_air;
mod magic_mirror;
mod mage;
pub(crate) use mage::devices as device;
pub(crate) use mage::CNChaser;
mod source_creation;
mod doll;
mod skeleton_head;
mod ghoul_skull;
mod decoy;
mod broom_spin;
mod grappler;
pub(crate) use grappler::{SpikeClips, SpikeTargets, SpikeTrail, ThrowClips};
mod graphic_motion;
mod darksteel;
mod lotus;
mod cage;
mod hit_pause;
mod inactive;
mod swordman_wave;
pub(crate) mod wave_area;
pub use wave_area::HoldTarget;
pub(crate) mod wave_eye;
pub(crate) mod reflect_guard;
pub(crate) use swordman_wave::OwnedSpawn;
mod dual_sword;
pub(crate) mod heavy;
pub(crate) mod at_launcher;
mod launcher;
mod launcher_cannon;
mod mechanic;
pub(crate) mod launcher_satellite;
pub(crate) mod launcher_bomb;
mod launcher_laser;
mod launcher_extruder;
pub mod breakable;
mod contact;
mod contact_creation;
pub(crate) use contact_creation::BodyContact;
mod damage;
mod factory;

/// 5B85A0 只匹配原 CNShootingStarExp 工厂成员，独立的宇宙恶魔爆炸类不在此列。
pub(crate) fn shooting_star_explosion(index: u32) -> bool {
    matches!(index, 30067 | 30363 | 40005 | 40008 | 48031)
}
mod aim;
pub use aim::AimTarget;
pub(crate) use aim::{aim, Cone as AimCone, aim_horizontal};
pub(crate) mod native_rtti;
mod sunken;
mod falling_stone;
mod blizzard;
mod drop_bomb;
mod bone;
/// 4FA8F0 的无 PTL 分支和子对象共用同一个房间创建队列。
pub(crate) use sunken::Creation as NativeChildCreation;
mod native_summon;
mod rune;
mod overgrowth;
mod temporary;
mod silver;
mod spitfire_tail;
pub(crate) mod at_spitfire_reinforcement;
mod direct;
mod exorcist_weapon;
pub(crate) mod exorcist_mastery;
mod removal;
pub use removal::SubmittedRemoval;
mod multiple_contacts;
pub(crate) use multiple_contacts::ContactHistory;
pub(crate) use temporary::CNTemporaryHitData;
pub(crate) use native_summon::packet as native_summon_packet;
mod trident;
pub(crate) mod launch_jol;
mod vapor;
mod fireball;
mod nugol_ball;
mod grenade;
mod spitfire_napalm;
pub(crate) mod mechanic_gseries;
mod at_spitfire_emp;
mod at_ranger;
pub use at_ranger::{TWIN_BLADE, TWIN_TRACE, TWIN_GUN, TWIN_DASH_GUN, TWIN_JUMP_GUN};
pub(crate) mod at_mechanic;
mod mechanic_gaebolg;
mod room_follow;
mod spitfire_squad;
mod spitfire_squad_rose;
pub(crate) use spitfire_squad_rose::{ROSE_MANAGER, ROSE_LAST};
mod spitfire_tactical;
pub use spitfire_tactical::niel::SnipingHud;
pub(crate) mod reflection;
mod meteor;
mod status_aura;
mod native_motion;
pub(crate) use vapor::{NativeTarget, NativeTargetAction, NativeTargetCommand, NativeHit};
mod explosive_oil;
mod higher_spirit;
mod sword_rain;
mod spike_king;
mod ice_missile;
mod boomerang;
mod eruption;
mod hellbenter;
pub(crate) mod crusader_attacks;
mod apocalypse;
pub(crate) mod exorcist_field;
pub use exorcist_field::priest_field_object;
pub(crate) mod priest_monk;
mod will_driver;
pub(crate) mod equipment_creation;
pub(crate) mod exorcist_magic;
mod priest_area;
mod khazan;
pub(crate) mod epidemic_rasa;
pub(crate) mod kalla;
mod vane;
pub(crate) mod ghost_drive;
pub(crate) mod tombstone;
pub(crate) mod blache;
pub mod fairy;
mod homing;
/// 4A60D0 的平面角供普通弹体与追击速度共用。
pub(crate) fn projectile_direction(from:[i32;3],to:[i32;3])->i32{homing::direction(from,to)}
mod ice_wave;
mod lifecycle;
pub(crate) use lifecycle::{LandingChild, RemovalChild};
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
    particle::{Emitter, ParticleMotion},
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
    ani::Animation,
    particle::ParticleDocument,
    passive_object::{PassiveObjectDocument, relative},
};
use std::{collections::BTreeMap, sync::Arc};

pub use factory::VineBinding;
pub mod visibility;
mod warning;
mod map_native;
mod backbone;
pub use backbone::MapGravity;
mod map_child;
mod dropping_rock;
/// 4F97E2 先存单精度，4F9830 的抗性为整数操作数，差值再存单精度。攻击物件和宠物冲刺共用。
pub(crate) fn piercing_stops(power: i32, resistance: i32, mut draw: impl FnMut() -> u32) -> bool {
    let effective = (f64::from(power as f32) - f64::from(resistance)) as f32;
    power == 0 || f64::from(effective) * 100. <= f64::from(draw() % 10000)
}

mod mantis;
mod creature;
mod nen_guard;
pub(crate) use nen_guard::{NEN_GUARD, SPIRAL_NEN};
pub use map_native::native_map_object;
pub use warning::MAGIC_TARGET_WARNING;
pub(crate) use warning::{MonsterWarning, Warning, WarningMarker};

#[derive(Clone)]
pub(crate) struct AttachedClip {
    path: String,
    clip: Arc<AnimationClip>,
    pub(crate) frame: i32,
    layer: i32,
}
#[derive(Clone)]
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
impl AttachedAnimation {
    /// A297 AD6FA0 以节点 +8 的层号取首个匹配项，列表位置另由 A1057 处理。
    #[allow(non_snake_case)]
    fn getLayerAnimation(layers: &[Self], number: i32) -> Option<&CNRDAnimation> {
        layers.iter().find(|node| node.layer == number).map(|node| &node.clock)
    }

    /// 需要同步选择时刻或恢复播放时，按同一有符号层号借用首个子动画。
    fn layer_animation_mut(layers: &mut [Self], number: i32) -> Option<&mut CNRDAnimation> {
        layers.iter_mut().find(|node| node.layer == number).map(|node| &mut node.clock)
    }

    /// A276 ADB150 比较节点 +8 的有符号层号，移除该层全部节点。此列表拥有时钟。
    #[allow(non_snake_case)]
    fn removeLayerAnimation(layers: &mut Vec<Self>, number: i32) {
        layers.retain(|node| node.layer != number);
    }
}
impl AttachedClip {
    /// 470F5B 对附加动作表的帧也执行 ADDAC0，只修改本次装配持有的剪辑。
    pub(crate) fn scale_boxes(&mut self, rate: f32) {
        if rate != 1. {
            Arc::make_mut(&mut self.clip).scale_boxes(rate);
        }
    }

    /// A93 408920 按动作声明次序登记对象自有的动画。每个实例单独起算，绘制属性只写入节点。
    #[allow(non_snake_case)]
    fn addCustomAnimation(
        &self,
        attached: &mut Vec<AttachedAnimation>,
        now: i32,
        ground: bool,
    ) -> Result<()> {
        let mut node = self.start(now, 0.)?;
        node.ground = ground;
        attached.push(node);
        Ok(())
    }

    /// A62 4088B0 先取声明槽，再查这个物件仍持有的实例。绘制层号和节点排列均不充当槽号。
    #[allow(non_snake_case)]
    fn getCustomAnimation<'a>(
        declarations: &[Self],
        attached: &'a [AttachedAnimation],
        index: usize,
    ) -> Option<&'a CNRDAnimation> {
        let clip = declarations.get(index)?;
        attached.iter().find(|node| clip.owns(&node.clock)).map(|node| &node.clock)
    }

    /// AE3770 只遍历动作声明的附层，按未缩放的原剪辑匹配。
    pub(crate) fn owns(&self, clock: &CNRDAnimation) -> bool {
        Arc::ptr_eq(&self.clip, clock.source_clip())
    }

    /// ACT 附件从进入指定主体帧的时刻单独起算，同一模板的实例不共享时钟。
    pub(crate) fn start(&self, now: i32, rotation: f32) -> Result<AttachedAnimation> {
        let mut clock = CreateAnimation(self.clip.clone(), now)?;
        SetfRotateAngle(&mut clock, rotation);
        ProcAnimation(&mut clock, now)?;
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
pub(crate) struct ResourceCheck {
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
    pub(crate) fn animation(&mut self, archive: &Archive, path: &str) -> Result<Option<Arc<AnimationClip>>> {
        self.animation_source(archive, path)?
            .map(|ani| AnimationClip::from_animation(&ani).map(Arc::new))
            .transpose()
    }
    /// 主体帧的图像和碰撞资料使用同一次解析，二者对缺失或截断的 ANI 保持相同处理。
    pub(crate) fn animation_source(&mut self, archive: &Archive, path: &str) -> Result<Option<Animation>> {
        if path.is_empty() || self.missing(archive, path) {
            return Ok(None);
        }
        let bytes = archive.read(path)?;
        match Animation::parse_for_playback(&bytes) {
            Ok(ani) => Ok(Some(ani)),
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

/// 地图加载时从同一份基础动作取得首帧图层和需要参与命中回调的标志。
pub struct MapLayers {
    pub primary: Option<usize>,
    pub paths: Vec<String>,
    pub attack_trigger: bool,
    /// 仅有外部行为的 ACT 仍是 WHICH PASSIVE 的候选，保留 MAP 行号供跨对象指令选择。
    pub external_behavior: bool,
    /// 基础 ACT 能转至带有召唤声明的附加动作，需要保留实例及触发器。
    pub custom_summon: bool,
    /// 无碰撞框、由角色选择触发创建的 ACT。
    pub character_creation: bool,
    /// 动作监听场景中其他对象离场时，必须在首份场景快照建立时登记实例。
    pub observes_removal: bool,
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
    /// 51EF52 取主体的攻击框。ACT 用 RESET 重开命中记录即可持续攻击，无需成功回调。
    fn repeating_attack(&self) -> bool {
        self.program.as_ref().is_some_and(|p| {
            !p.observes_attack_success()
                && p.declarations().any(|c| matches!(c, Command::AttackRect(None)))
        }) && self.clip.as_ref().is_some_and(|clip| {
            clip.frames.iter().any(|frame| !frame.attack_boxes.is_empty())
        })
    }
    /// 有 ATK 且以命中驱动行为或重置攻击框的 MAP 行需要活动实例。仅待机关闭框的物件保留原入口。
    fn attack_trigger(&self, document: &PassiveObjectDocument) -> bool {
        document.attack.as_deref().is_some_and(|path| !path.is_empty())
            && (self.program.as_ref().is_some_and(Program::observes_attack_success)
                || self.repeating_attack())
    }
    /// 取已装载的主体和首帧附层，同时保留命中触发资格，避免为检查触发器重复读取 ACT。
    pub fn map_layers(
        archive: &Archive,
        owner: &str,
        document: &PassiveObjectDocument,
    ) -> Result<MapLayers> {
        let mut check = ResourceCheck::default();
        let action = Self::basic(archive, owner, document, &mut check)?;
        let attack_trigger = action.attack_trigger(document);
        let external_behavior = action.program.as_ref()
            .is_some_and(|p| p.external_only() && p.has_behavior(0));
        let mut custom_summon = false;
        if action.program.as_ref().is_some_and(|p| p.declarations().any(|cmd|
            matches!(cmd, Command::SetAction(ActionTarget::Custom(_)) | Command::AtEnd(ActionTarget::Custom(_)))
        )) {
            for name in document.actions.iter().filter(|n| !n.is_empty()) {
                let path = relative(owner, name)?;
                if check.missing(archive, &path) { continue; }
                let doc = crate::action::playback_document(&archive.read(&path)?)?;
                if doc.behaviors.iter().flatten().any(|row| row.tag == "[SUMMON MONSTER]") {
                    custom_summon = true;
                    break;
                }
            }
        }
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
        Ok(MapLayers {
            primary: layers.iter().position(|a| a.1),
            paths: layers.into_iter().map(|a| a.2).collect(),
            attack_trigger,
            external_behavior,
            custom_summon,
            character_creation: action.program.as_ref().is_some_and(Program::character_creation),
            observes_removal: action.program.as_ref().is_some_and(Program::observes_removal),
        })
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
            let doc = crate::action::playback_document(&archive.read(&act_path)?)?;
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
    map_native: Option<Box<map_native::Definition>>,
    /// 493C05 的 +944 只设在特殊行重新构造的 CNMapObject 上。
    map_fallback: bool,
    class: factory::Class,
    breakable: Option<breakable::Definition>,
    /// 登记此声明的来源 OBJ 编号。独立末动作保留来源，不另造 LST 编号。
    pub index: u32,
    pub owner: String,
    pub document: PassiveObjectDocument,
    /// 900762 将 OBJ 的 [layer] 写入定义 +14。4AC846 复制到实例 +C4，与运动 PTL 的层无关。
    pub map_layer: dnf_pvf::town::Layer,
    /// ADE024 仅结束缺失的附层。保留路径供校验，不能借用其他目录中的 ANI。
    pub missing_effects: Vec<String>,
    pub resource_issues: Vec<String>,
    destroy_particle: Option<String>,
    strict: bool,
    basic: ObjectAction,
    actions: Vec<Option<ObjectAction>>,
    last_action: Option<Arc<ObjectDefinition>>,
    /// 4ABD02 的 +159。普通 OBJ 不使用独立动作的动画结束标志。
    pooled_auto_remove: Option<bool>,
    thunder_variants: Option<Box<[AttachedClip; 2]>>,
    reinforcement_child: Option<Arc<ObjectDefinition>>,
    pub attack: Option<AttackInfo>,
}
impl ObjectDefinition {
    /// 6B578E、6B583F 注册的前后两层共用工厂解析出的相对路径。
    pub(crate) fn blast_animations(&self) -> impl Iterator<Item = &str> {
        let layers: &[AttachedClip] = match &self.class {
            factory::Class::Blast(layers) => layers,
            _ => &[],
        };
        layers.iter().map(|layer| layer.path.as_str())
    }

    /// A317 4AC2FA 默认攻击保留在当前定义中，切换运行时攻击和追加索引都不改此借用。
    #[allow(non_snake_case)]
    pub(crate) fn getDefaultAttackInfo(&self) -> Option<&AttackInfo> {
        self.attack.as_ref()
    }


    /// 537A00 从 OBJ 的额外 ATK 表按原槽取值。怪物投掷物与已生成对象共用相对路径与空槽处理。
    pub(crate) fn additional_attack(&self, a: &Archive, i: usize) -> Result<Option<AttackInfo>> {
        let name = self.document.attacks.get(i).context("invalid OBJ attack index")?;
        if name.is_empty() {
            return Ok(None);
        }
        ResourceCheck {
            strict: self.strict,
            ..Default::default()
        }
        .attack(a, &relative(&self.owner, name)?)
    }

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
            map_layer: dnf_pvf::town::Layer::Normal,
            missing_effects: Vec::new(),
            basic: ObjectAction::load(archive, owner, last, true, check)?,
            resource_issues: Vec::new(),
            destroy_particle: None,
            strict: check.strict,
            actions: Vec::new(),
            last_action: None,
            class: factory::Class::Generic,
            map_native: None,
            map_fallback: false,
            breakable: None,
            pooled_auto_remove: Some(auto_remove),
            thunder_variants: None,
            reinforcement_child: None,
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
            archive,
            index.into(),
            owner,
            last,
            !IsBoss(monster_type),
            &mut ResourceCheck::default(),
        )?;
        Ok(def.basic.clip.is_some().then_some(def))
    }

    /// 读取已编译的动作，供创建回放逐项匹配，不能把行为的声明直接当成执行。
    pub(crate) fn commands(&self) -> impl Iterator<Item = &Command> {
        self.basic.program.iter().flat_map(|p| p.declarations())
    }

    /// 地图行的普通 2E 复核原 OBJ、位置和一次性自毁行为。17 先到时仍可从 MAP 验证。
    pub fn declares_map_apc(
        pvf: &Archive, map: &dnf_pvf::town::Map, gates: usize, p: &dnf_protocol::peer::SummonActorPacket,
    ) -> Result<bool> {
        use dnf_protocol::peer::{APC_NETWORK, MAP_OBJECT_NETWORK, SummonActor};
        if p.source[0] != MAP_OBJECT_NETWORK || p.identity[0] != APC_NETWORK || p.identity[1] == u16::MAX
            || p.actor != SummonActor::Apc || p.stat != 0 || !p.right
        {
            return Ok(false);
        }
        // 493C1B 先登记普通物件和当前通道，特殊行接在二者之后。通道本身不能充当召唤来源。
        let row = usize::from(p.source[1]);
        let (index, at, special) = if let Some(&[index, x, y, z]) = map.passive_objects.get(row) {
            (index, [x, y, z], false)
        } else if let Some(object) = row.checked_sub(map.passive_objects.len() + gates)
            .and_then(|i| map.dungeon.special_passive_objects.get(i))
        {
            (object.index, object.position, true)
        } else {
            return Ok(false);
        };
        let def = Self::load_map(pvf, index.try_into()?, special)?;
        let team = def.document.team.filter(|&v| v != -1);
        Ok(def.commands().any(|c| matches!(c, Command::Destroy))
            && def.commands().any(|c| matches!(c, Command::Summon(s) if s.declares_map_apc(at, team, p))))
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
        // 4ACF86 装入 +7A0。4ADBC9 在销毁时跳过空指针，不能等到场景推进才抛出缺档错误。
        let destroy_particle = if let Some(name) = document.destroy_particle.as_deref().filter(|s| !s.is_empty()) {
            let path = relative(&owner, name)?;
            if strict {
                archive.find(&path)?;
                Some(path)
            } else {
                (!check.missing(archive, &path)).then_some(path)
            }
        } else {
            None
        };
        let mut class = factory::Class::load(archive, index, &owner, &document)?;
        class.attach(archive, &owner, &document, &mut basic, &mut check)?;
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
            map_fallback: false,
            map_native: map_native::Definition::load(archive, index, &owner, &document)?,
            breakable: breakable::Definition::load(archive, index, &owner, &document)?,
            thunder_variants,
            reinforcement_child: at_spitfire_reinforcement::child(archive, index)?,
            missing_effects,
            resource_issues: check.issues,
            destroy_particle,
            strict,
            index,
            // 90DBAE 初始化为 1。声明存在时使用 899760 的公共层表。
            map_layer: document.layer.as_deref().map_or(
                Ok(dnf_pvf::town::Layer::Normal), dnf_pvf::town::Layer::parse,
            )?,
            document,
            owner,
            basic,
            actions,
            last_action,
            pooled_auto_remove: None,
            attack,
        })
    }
    /// 同一帧内召唤并销毁时，按回收前的动作槽核验指令。
    pub(crate) fn program_at(&self, target: ActionTarget) -> Option<&Program> {
        self.action(target)?.program.as_ref()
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
        let particle = Arc::new(crate::global::particle::GetParticleInfo(archive, path)?);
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
    /// 4B07E0 实体发射器共用弹道采样。15 需要实际角度和创建者时先取样再登记网络身份。
    pub(crate) fn sample(&self, clock: &mut Emitter, now: i32, origin: [f32; 3],
        right: bool, random: impl FnMut() -> u32) -> Result<Vec<crate::particle::Spawn>> {
        clock.advance(&self.particle, now, origin, right, 0, random)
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
        let spawns = self.sample(clock, now, origin, right, random)?;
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
#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord)]
pub enum GraphicObject {
    Network([u16;2]),
    Animation(u64),
}
/// 51F18F…51F1FB 只决定注册时插入引用对象的前后，不跟随其坐标。
#[derive(Clone,Copy,Debug)]
pub struct GraphicReference {
    pub object:GraphicObject,
    pub before:bool,
}
/// 公共成功接触回调保留目标的原身高和地图身份，不能由当前碰撞框顶点替代。
pub(crate) struct ContactTarget {
    pub position:[i32;3],
    pub height:i32,
    pub identity:Option<[u16;2]>,
}
/// 纯绘制注册顺序不参与身份、命中、随机数或联机结算。
fn graphic_registration()->u64 {
    static NEXT:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed)
}
/// 549050 的地图裁剪边界。左右为世界横坐标，上下为世界纵深和高度。缺边时延伸到当前视口。
#[derive(Default)]
pub struct WorldClip {
    pub left: Option<i32>,
    pub right: Option<i32>,
    pub top: Option<[i32; 2]>,
    pub bottom: Option<[i32; 2]>,
}
/// 4BA680 创建的独立 ANI，原对象销毁后仍由场景推进。
pub struct WorldAnimation {
    /// 6AC322 绘制独立光线时才启用，附层和后续图形不继承该矩形。
    pub world_clip: Option<Box<WorldClip>>,
    /// 70A266、899760 的独立图形实例层，未指定时保留原有地面和普通层。
    explicit_layer: Option<dnf_pvf::town::Layer>,
    /// 659FF0、65A040 可由创建者和后继物件先后缩短同一独立图形的期限。
    next_motion: Option<Box<graphic_motion::NextMotion>>,
    /// 698AD0 的延时声音绑定独立图形，主体提前退出时仍能按图形时钟播放。
    delayed_sound:Option<(i32,&'static str)>,
    /// 6C1DE0 前层绘制成功后才允许属性生效；通常的独立图形没有提交回调。
    pub draw_gate:Option<crate::action::DrawGate>,
    pub registration:u64,
    pub reference:Option<GraphicReference>,
    /// 4084D0写入+CC，4084B0将其加到Y供51C210排序，不改变绘制坐标。
    pub depth_offset:i32,
    /// 4A8C30的附层随独立图形保存和注销，不能再次登记成地图节点。
    pub attached:Vec<AttachedAnimation>,
    /// 521B70 绑定创建者后仍按动画自己的纵深排序，方向在绑定前复制一次。
    pub follow_offset: Option<[i32; 3]>,
    /// 521B70 的参照可以是实际受击者。空值时仍跟随所属角色。
    pub follow_target: Option<Identity>,
    /// 64BDA2 轨迹段的实例透明度，共享原帧不能被一个投射物改写。
    pub alpha: Option<u8>,
    /// 51F090 独立注册的动画按自身脚底 Y 排序，其余仍跟随创建者绘制。
    pub independent: bool,
    /// 750F4A 通过图形实例的属性将层覆盖为 [bottom]，不改变 ANI 资源和命中框。
    pub ground: bool,
    pub scale: f32,
    pub path: &'static str,
    pub position: [i32; 3],
    pub right: bool,
    pub animation: CNRDAnimation,
}
impl WorldAnimation {
    /// 7197CC 由附层给出延迟。以注册后的动画经过时间为准，跨帧或暂停后仍只触发一次。
    pub(crate) fn delay_sound(&mut self, delay:i32, sound:&'static str) {
        self.delayed_sound=Some((delay,sound));
    }
    /// 51F090 登记前按图形的 +28 → +0C 选层，不改变所属角色或其他同名实例。
    pub(crate) fn set_map_layer(&mut self, layer: dnf_pvf::town::Layer) {
        self.explicit_layer = Some(layer);
    }
    /// 899760、54EDB0 的地图排序和位置投影读取同一实例层。
    pub fn map_layer(&self) -> dnf_pvf::town::Layer {
        use dnf_pvf::town::Layer;
        self.explicit_layer.unwrap_or(if self.ground { Layer::Bottom } else { Layer::Normal })
    }

    /// 521B70 绑定后的图形持有三轴差值。参照消失时停止跟随并保留最后位置。
    fn advance_follow(&mut self,base:Option<[i32;3]>) {
        if let Some(offset)=self.follow_offset {
            if let Some(base)=base {
                self.position=std::array::from_fn(|i|base[i].wrapping_add(offset[i]));
            } else {
                self.follow_offset=None;
            }
        }
    }
    /// 独立图形及其附层分别推进原时钟，附层不延长主体生命周期。
    pub fn advance(&mut self,now:i32)->Result<()> {
        AnimationProc(&mut self.animation, now)?;
        for layer in &mut self.attached {
            AnimationProc(&mut layer.clock, now)?;
        }
        self.attached.retain(|layer| !IsEnd(&layer.clock));
        Ok(())
    }
}
#[derive(Debug)]
pub(crate) struct EffectClip {
    pub path: &'static str,
    clip: Arc<AnimationClip>,
}
impl EffectClip {
    /// 复制后再修改指定帧，保证共用同一 ANI 的其他技能和已播放的实例不受影响。
    pub(crate) fn set_frame_flip_type(
        &mut self,
        frames: std::ops::Range<usize>,
        flip: i16,
    ) -> Result<()> {
        Arc::make_mut(&mut self.clip).set_frame_flip_type(frames, flip)
    }

    /// ADDDB0(1) + AD8030(0) 的无图单帧。主体提供寿命，显示与层序完全来自 4A8C30 的附层。
    fn empty_body(delay_ms:i32)->Self {
        let frame=crate::animation::AnimationFrame {
            image_rate_x:None, flip_override:None, delay_ms, loop_target:None, loop_repetitions:0, flag:None, shadow:None,
            sound:None, damage_type:None, attack_boxes:Vec::new(), damage_boxes:Vec::new(),
        };
        Self{path:"",clip:Arc::new(AnimationClip{frames:vec![frame],looping:false})}
    }
    /// 51F090 的独立 ANI 复用场景粒子绘制器；朝向和图层属于实例，不回写共享模板。
    pub(crate) fn emit(&self, scene: &mut crate::particle_scene::ParticleScene, position: [i32; 3], right: bool, layer: Option<&str>, now: i32) -> Result<()> {
        let clock=self.start(now)?;
        let p=scene.animation(self.path,&clock.clip,position,now)?;
        p.motion.right=right;
        if let Some(layer)=layer {Arc::make_mut(&mut p.document).layer=Some(layer.to_owned());}
        Ok(())
    }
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
        let mut clock = CreateAnimation(self.clip.clone(), now)?;
        ProcAnimation(&mut clock, now)?;
        Ok(clock)
    }
    /// 51F090 在登记时引用地图对象的前后节点；创建后的坐标仍由图形自身保存。
    pub fn referenced(&self,now:i32,position:[i32;3],right:bool,reference:Option<GraphicReference>)->Result<WorldAnimation> {
        let mut effect=self.CreateDrawOnlyObject(now,position,right)?;
        crate::global::animation::AddObjectTarget(&mut effect, reference);
        Ok(effect)
    }
    /// 按创建瞬间的方向、坐标放置动画，默认随所属对象的绘制批次提交。
    pub(crate) fn instantiate(&self, now: i32, position: [i32; 3], right: bool) -> Result<WorldAnimation> {
        Ok(WorldAnimation {
            world_clip: None,
            explicit_layer: None,
            next_motion: None,
            delayed_sound:None,
            draw_gate:None,
            registration:graphic_registration(),
            reference:None,
            depth_offset:0,
            attached:Vec::new(),
            follow_offset: None,
            follow_target: None,
            alpha: None,
            independent: false,
            ground: false,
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

/// 69D040 的 CNDrawTail 保留路径采样点，绘制使用各段独立的原 ANI。
pub(crate) struct DrawTail {
    layers: Arc<Vec<(EffectClip, i32)>>,
    percent: Option<u16>,
    pub frames: Vec<WorldAnimation>,
    points: std::collections::VecDeque<[f32; 3]>,
}
impl DrawTail {
    /// 为每个实例建立自己的轨迹和播放时钟。
    pub fn new(layers: Arc<Vec<(EffectClip, i32)>>, pos: [f32; 3]) -> Self {
        Self {
            layers,
            percent: None,
            frames: vec![],
            points: std::collections::VecDeque::from([pos]),
        }
    }
    /// 69D27B、69D2E5 分别改变每个尾迹帧的显示比例和逐段整数距离。
    pub(crate) fn resize(&mut self, percent: u16) {
        self.percent = Some(percent);
    }
    /// 87E660、87EDC0 在折线上按照各层距离取点，最末层以外的历史不再保留。
    fn advance(&mut self, pos: [f32; 3], now: i32, right: bool) -> Result<()> {
        if self.points.front() != Some(&pos) {
            self.points.push_front(pos);
        }
        let mut i = 0;
        let mut distance = 0.;
        for (k, (clip, spacing)) in self.layers.iter().enumerate() {
            distance += self.percent.map_or(*spacing, |percent| {
                (f64::from(*spacing) * f64::from(percent) * f64::from(0.01_f32)) as i32
            }) as f32;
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
                        let mut layer = clip.CreatePooledObject(now, p, right)?;
                        layer.scale = self.percent.map_or(1., |p| f32::from(p) * 0.01);
                        self.frames.push(layer);
                    }
                    let frame = &mut self.frames[k];
                    frame.position = p;
                    ProcAnimation(&mut frame.animation, now)?;
                    if IsEnd(&frame.animation) {
                        Rewind(&mut frame.animation, now)?;
                        ProcAnimation(&mut frame.animation, now)?;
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
#[derive(Clone)]
pub(crate) struct Projectile {
    pub definition: Arc<ObjectDefinition>,
    particle: ParticleDocument,
}
impl Projectile {
    /// 4496A0 后只写直线 X 轴的两个端点，其余轴和寿命保留初值。
    pub(crate) fn linear(pvf: &Archive, index:u32, speed:i32) -> Result<Self> {
        let mut particle=ParticleDocument::default();
        particle.axes[0].kind="[straight line]".into();
        crate::global::particle::SetSpeedToMoveParticle(&mut particle, 0, speed);
        Ok(Self {definition:Arc::new(ObjectDefinition::load(pvf,index)?),particle})
    }

    /// 4FA8F0 克隆原 PTL 的全部字段，调用者只改本次独立副本，不污染其他施法实例。
    pub(crate) fn parameters(&self) -> &ParticleDocument { &self.particle }

    /// 需要完整三轴和重力的原生生产者保留原模板定义，只替换运动副本。
    pub(crate) fn with_parameters(&self, particle: ParticleDocument) -> Self {
        Self {definition:self.definition.clone(),particle}
    }

    /// 800373 读取粒子模板的平面旋转角。
    pub(crate) fn initial_yaw(&self) -> Result<i16> {
        Ok(self.particle.rotation[0].try_into()?)
    }
    /// +2CC 复制 PTL 的俯仰，平面旋转由发射者另行覆盖。
    pub(crate) fn pitch(&self) -> i32 { self.particle.rotation[1] }
    /// 84FE67 先截断一次上抛往返时间，再乘二。修改当前弹体的副本。
    pub(crate) fn aimed(&self, from: [i32; 3], to: [i32; 3], distance: i32) -> Result<(Self,i16)> {
        self.aimed_polar(homing::direction(from, to) as i16, distance)
    }
    /// 84FF13 从已失效目标的记录取角度、距离，使用同一 PTL 时间换算速度。
    pub(crate) fn aimed_polar(&self, angle: i16, distance: i32) -> Result<(Self,i16)> {
        let time = self.aim_time()?;
        // 84877E 先按原 PTL 飞行时间求速度，随后限速并根据实际距离重写 Z 轴起速。
        if self.definition.index==30370 {
            return Ok((self.hodor_bomb((distance*1000/time).min(180),if distance>200 {400}else{200}),angle));
        }
        Ok((self.with_speed(distance * 1000 / time), angle))
    }
    /// 8487A6、8487ED。Z 初速只写首端点，末端点沿用原 PTL。
    pub(crate) fn hodor_bomb(&self,speed:i32,lift:i32)->Self {
        let mut shot=self.with_speed(speed);
        shot.particle.axes[2].first[0]=lift;
        shot
    }
    /// 84FE89 使用 PTL 自己的重力及 Z 初速。
    pub(crate) fn aim_time(&self) -> Result<i32> {
        ensure!(self.particle.gravity > 0, "invalid projectile gravity");
        // 847638 先截断 2Vz/g 的毫秒值，847652 的 E7AA38 为 1.7。
        let flight = 2000 * self.particle.axes[2].first[0] / self.particle.gravity;
        let time = if self.definition.index == 30023 {
            (f64::from(flight) * 1.7) as i32
        } else {
            2 * flight
        };
        ensure!(time > 0, "invalid projectile duration");
        Ok(time)
    }
    /// 84FF09 和 84FF63 同时写入直线轴的两个端点。
    pub(crate) fn with_speed(&self, speed: i32) -> Self {
        let mut doc = self.clone();
        crate::global::particle::SetSpeedToMoveParticle(&mut doc.particle, 0, speed);
        doc
    }
    /// 509D6A 经 +2CC 传完整 PTL。6CC644 落地与 6750F4 引信各自切换爆炸，主体末帧回收。
    pub(crate) fn ends_on_explosion_animation(&self) -> bool {
        matches!(self.definition.class, factory::Class::CNNugolBall(_) | factory::Class::CNGrenade(_))
    }

    /// 509D6A 用完整运动块创建。落地派生、提前注销和 6D240A 的变速返程都要保留投射物身份。
    pub(crate) fn needs_throw_identity(&self) -> bool {
        matches!(self.definition.class, factory::Class::CNFireMissile(..)
            | factory::Class::CNMyojinFake | factory::Class::CNBoomerang { .. }
            | factory::Class::CNDarkElfSpiritHunterArrow { .. })
    }

    /// 怪物投掷物使用 PTL 自身的存活时间。
    pub(crate) fn lifetime(&self) -> Option<i32> {
        self.particle.life
    }
    /// OBJ 从编号表装载，PTL 在施放者目录解析。
    pub fn load(a: &Archive, index: u32, path: &str) -> Result<Self> {
        Self::load_with_attack(a, index, path, None)
    }

    /// 6CAB52 在首次推进时按创建者取额外攻击资料。仅在创建者由模板确定时提前装入专用副本。
    pub(crate) fn load_with_attack(a: &Archive, index: u32, path: &str, slot: Option<usize>) -> Result<Self> {
        let particle = crate::global::particle::GetParticleInfo(a, path)?;
        ensure!(
            particle.diagnostics.is_empty(),
            "invalid projectile particle {path}"
        );
        let mut definition = ObjectDefinition::load(a, index)?;
        if let Some(i) = slot {
            definition.attack = GetCustomAttackInfo(&definition, a, i)?;
        }
        Ok(Self { definition: Arc::new(definition), particle })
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
        self.fire_at_level(world, now, position, right, life, angles, 0)
    }
    /// 4FA8F0 在原生构造前传入本次创建参数，不能先以零构造后遗漏派生初始化。
    pub(crate) fn fire_at_level<'a>(
        &self, world: &'a mut ObjectWorld, now: i32, position: [i32; 3], right: bool,
        life: i32, angles: [i32; 2], level: i32,
    ) -> Result<&'a mut PassiveObject> {
        let mut doc = self.particle.clone();
        // 未声明 life 的原生 PTL 由落地或对象动画回收，不补造一个超时时间。
        doc.life = (life>=0).then_some(life);
        let spawn = crate::particle::Spawn {
            object: 0,
            at: now,
            position: position.map(|v| v as f32),
            rotation: [angles[0] as f32, angles[1] as f32, doc.rotation[2] as f32],
            variation: Default::default(),
        };
        world.spawn_with_bounds(
            self.definition.clone(),
            Some(Arc::new(doc)),
            ParticleMotion::new(spawn, right),
            // 43D898 未打开中心边界时，落地保留的物件允许从场外进入，足迹仍走 +B8。
            !matches!(self.definition.class,factory::Class::CNDrakeChain),
            level,
        )?;
        world.instances.last_mut().context("missing projectile")
    }
}

/// 4FA3A0 的固定长度数据由派生类选定。到发布时才取得控制者的网络号。
pub(crate) enum StationaryCreation {
    ShockWaveArea(dnf_protocol::peer::StationaryObjectPacket<13>, Identity),
    WaveSpinArea(dnf_protocol::peer::StationaryObjectPacket<14>),
    VeiledCut(dnf_protocol::peer::StationaryObjectPacket<14>, Identity),
    WillDriver(dnf_protocol::peer::StationaryObjectPacket<6>),
    EarthBreak(dnf_protocol::peer::StationaryObjectPacket<9>),
    KallaFire(dnf_protocol::peer::StationaryObjectPacket<7>),
    Additional(dnf_protocol::peer::StationaryObjectPacket<0>,Vec<u8>),
    SunBurst(dnf_protocol::peer::StationaryObjectPacket<2>,Identity),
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

pub struct PassiveObject {
    /// 练习场已排队的本地接触持有强引用，实例自身只记弱引用，避免复用编号时错投。
    pub(crate) queued_contacts: std::sync::Weak<()>,
    pub(crate) mechanic_air: Option<Box<mechanic_air::Field>>,
    hold_targets:Arc<[HoldTarget]>,
    doll:Option<doll::State>,
    pub(crate) pending_source_parameters:Option<Vec<u8>>,
    gunhawk: Option<Box<ranger_hawk::Flight>>,
    launcher_bomb: Option<Box<launcher_bomb::Flight>>,
    native_targets: Arc<[NativeTarget]>,
    native_physics: Option<native_motion::Physics>,
    cloud: Option<vapor::CloudState>,
    meteor: Option<Box<meteor::State>>,
    status_aura: Option<status_aura::Aura>,
    fireball: fireball::Fireball,
    bubble: Option<vapor::BubbleState>,
    steam: Option<vapor::SteamState>,
    native_target_commands: Vec<NativeTargetCommand>,
    native_hits: Vec<NativeHit>,
    single_contact: Option<Box<direct::Contact>>,
    multiple_contacts: Option<Box<multiple_contacts::MultipleContacts>>,
    /// 构造中的公共首帧装配和世界 +194 派生更新分开，装配不提前消费原生一次性标志。
    class_updates: bool,
    native_monster: Option<native_rtti::Creator>,
    sunken: Option<sunken::Instance>,
    overgrowth: Option<overgrowth::Instance>,
    temporary: Option<temporary::Instance>,
    native_children: Vec<sunken::Creation>,
    oil: explosive_oil::State,
    pub(crate) independent: bool,
    pub(crate) creature: Option<crate::creature::Attack>,
    creature_motion: Option<Box<creature::State>>,
    column: Option<hellbenter::Column>,
    pub(crate) pending_flash:Option<crate::character::action_effects::FlashScreen>,
    /// 600F60 第二参数，控制投影检查。仅在提交闪光时读取。
    pub(crate) flash_check_view: bool,
    motion_sound_group: Option<(i32, Option<i32>)>,
    /// 4084F0 写入 +D0，只移动对象声源。4A89D8 每帧按当前方向更新 +16C。
    sound_offset_x: i32,
    pub(crate) motion_emitters:Vec<crate::particle_scene::MotionEmitter>,
    vane: Option<vane::Wind>,
    khazan:Option<Box<khazan::Field>>,
    rasa:Option<Box<epidemic_rasa::Child>>,
    pub(crate) crusader_attack: Option<Box<crusader_attacks::Instance>>,
    apocalypse: Option<Box<apocalypse::Field>>,
    shadow: Option<Box<priest_monk::Pursuit>>,
    hurricane: Option<Box<priest_monk::Hurricane>>,
    pub(crate) will_driver: Option<Box<will_driver::Field>>,
    pub(crate) inherited_attack: Option<crate::combat::character_damage::InheritedAttack>,
    stage: breakable::Stage,
    vine_targets: Vec<VineBinding>,
    warning: Option<warning::Warning>,
    ice_wave: Option<Box<ice_wave::IceWave>>,
    falling: Option<warning::Falling>,
    snow_emitted: bool,
    class_emitted: bool,
    rune: Option<Box<rune::Instance>>,
    drop_bomb_child_received: bool,
    field_fired:bool,
    head_impacts: u8,
    // 外层表示已经检查地图，内层为空表示搜索失败。
    rebound_origin: Option<Option<[i32;2]>>,
    ice_pillar: Option<Box<swordman_wave::Pillar>>,
    wave_area: Option<Box<wave_area::Instance>>,
    eye: Option<Box<wave_eye::Object>>,
    bronze: Option<Box<BronzeBinding>>,
    cage: Option<Box<cage::Binding>>,
    leg: Option<Box<lotus::Binding>>,
    mirror: Option<Box<magic_mirror::Mirror>>,
    bead: Option<Box<reflect_guard::Bead>>,
    hit_pause: Option<crate::character::damage::HitPause>,
    /// 原+214的实例构造覆盖；未覆盖时沿已证Class初始化。
    native_hit_pause:Option<bool>,
    /// 51F090 单独注册、由当前物件持有的无碰撞动画，按各自的世界坐标提交。
    pub scene_effects: Vec<WorldAnimation>,
    contact_effects: Vec<WorldAnimation>,
    contact_created: bool,
    jol: Option<Arc<launch_jol::Parameters>>,
    jol_contact: Option<[i32;3]>,
    tombstone_dug: bool,
    kalla: Option<Box<kalla::State>>,
    rock_hit: bool,
    last_class_reset: i32,
    visual_index: usize,
    next_visual: Option<i32>,
    hit_reset: Option<(i32,i32,u8)>,
    sword_rain: Option<Box<sword_rain::Timers>>,
    king_beams: Option<Box<[spike_king::Beam]>>,
    vehicle_emitter:Option<Box<crate::particle::Emitter>>,
    origin_height: i32,
    pub(crate) source_level: i32,
    /// 控制席托管的地图后代保留原来源等级，父物件注销后不改用角色的异常状态属性。
    pub map_source_level: Option<i32>,
    scene: Arc<[Candidate]>,
    owner: Option<Identity>,
    remote: bool,
    /// 4FA528 取真正发起创建的席位，可能与原始攻击者不同。更新场景快照时保留。
    separate_control: Option<bool>,
    append_hits: Vec<(Identity, crate::collision::CollisionBox)>,
    /// 同帧先执行 AEF913 的全部接触，再执行紧随其后的 ACT 销毁。
    pending_append_removal: bool,
    pending_behaviors: Vec<([u16; 2], usize)>,
    master: Option<Key>,
    /// 944E5F 写入 +514。装备回调创建的物件不能再触发穿戴者的攻击成功事件。
    pub(crate) equipment_source: bool,
    pub(crate) hit_target: Option<Key>,
    /// 13 在本帧的 PTL 更新之前击中角色。紧随其后的销毁沿用命中时位置。
    pub(crate) peer_contact_ms: Option<i32>,
    speech: Option<(i32, String)>,
    /// 原生指定接触由 4FAF50 的实际受体消费，可能要等到角色、APC 或怪物的处理阶段。
    pending_contact: bool,
    /// 4AB330 移动碰撞单独登记，4AB741 只结束这一批碰撞。
    pending_move_collision: bool,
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
    /// 4FA519 的控制者网络域可不同于4ADA00末动作自身的21h登记域。
    creation_controller: Option<Identity>,
    /// 5F4A20/5F4A60 仅在一次human armor接触六回调期间暂存+320反应。
    mage_reaction: Option<i32>,
    fixed_damage_scale: f32,
    mage_flame:Option<mage::Flame>,
    mage_device:Option<Box<mage::Device>>,
    mage_storm:Option<Box<mage::StormObject>>,
    mage_potion:Option<Box<mage::Potion>>,
    mage_shower:Option<Box<mage::Shower>>,
    mage_halloween:Option<mage::Halloween>,
    mage_enhanced:Option<mage::Enhanced>,
    pub(crate) mage_chaser:Option<Box<mage::CNChaser>>,
    mage_chaser_explosion: Option<f32>,
    mage_projectile:Option<Box<mage::ProjectileState>>,
    black_hole:Option<Box<mage::BlackHole>>,
    decoy:Option<decoy::Decoy>,
    source_children:Vec<source_creation::Creation>,
    pub(crate) creation: Option<dnf_protocol::peer::PassiveObjectPacket>,
    /// 本帧提交角色 05h 之前，发射动作已经登记了这份 15h。
    pub(crate) emitted_before_state: Option<usize>,
    pub(crate) particle_creation: Option<Box<dnf_protocol::peer::PassiveObjectPacket<dnf_protocol::peer::ParticleMovement>>>,
    /// 93B820 一次发射的首个本地物件号。两次受击即使同毫秒也不得合包。
    pub(crate) particle_batch: Option<u32>,
    pub(crate) stationary_creation: Option<Box<StationaryCreation>>,
    pub(crate) dual_hits: Option<Box<dual_sword::DualHits>>,
    /// CNGunnerSubWeaponBullet 的火焰阶段与空中射击的延迟接触只属于本实例。
    satellite: Option<Box<launcher_satellite::CNSateLaserManager>>,
    ancient_trigger: Option<Box<at_launcher::Trigger>>,
    sub_weapon: Option<Box<heavy::Bullet>>,
    /// 仅控制端在发布创建后持有待发送状态。带身份且无发送队列的是远端实例。
    pub(crate) action_requests: Option<Vec<u8>>,
    pub body_boxes: Vec<[i32; 6]>,
    pub(crate) collision: Option<Arc<CollisionAnimations>>,
    /// 679B74 取对象自己保存的声音，经 4498C0 播放，不替换接收方的 ATK 声音。
    pub(crate) success_sound: Option<String>,
    /// 679B30 的枪弹命中回调与普通 4AA6D0 分开。
    pub(crate) gunner_bullet: bool,
    /// 678797 解除运动后只由当前主体 ANI 的结束位回收。
    pub(crate) gunner_area: bool,
    pub(crate) desperado: bool,
    // 679A2D 致死按每枚弹体创建时的等级和技能来源取值。
    pub(crate) sudden_death: Option<crate::jobs::gunner::ranger_awakening::SuddenDeath>,
    pub(crate) gunner_rotation:Option<f32>,
    pub(crate) gunner_headshot:Option<Arc<[EffectClip;2]>>,
    gunner_ammo:Option<Box<silver::ElementalBullet>>,
    piercing_trail: Option<Box<spitfire_tail::Trail>>,
    reinforcement_hits: Option<Box<at_spitfire_reinforcement::Pending>>,
    gunner_arrow:Option<Box<silver::Arrow>>,
    /// 创建时由发射者的 +330 资源选择逻辑提供，飞行期间不再读取发射者当前动作。
    pub hit_effect: Option<&'static str>,
    pub piercing_power: Option<i32>,
    vanish_on_collision: bool,
    pub level: i32,
    pub id: u32,
    pub hp: Option<i32>,
    pub(crate) direct_contacts: Option<Arc<crate::combat::direct::DirectContacts>>,
    emp_links: Option<Arc<at_spitfire_lightning::Lightning>>,
    pub history: HitHistory,
    pub motion: ParticleMotion,
    pub particle: Option<Arc<ParticleDocument>>,
    pub animation: Option<CNRDAnimation>,
    pub definition: Arc<ObjectDefinition>,
    pub dead: bool,
    pub width: Option<[i32; 2]>,
    /// 43E430 读取的 +1F0 是实例字段，换动作时可改变通行高度，无需改写共享 OBJ。
    pub(crate) floating_height: i32,
    pub pass_type: Option<String>,
    pub(crate) passage: crate::world::ObjectPassList,
    pub team: Option<i32>,
    pub homing: bool,
    tracking: Option<Box<homing::Tracking>>,
    /// 保留 PTL 偏移之外的物理轴。+94 读合成坐标，522130 写下一帧的速度。
    particle_axis: Option<Box<crate::physics::MotionAxis>>,
    indexes_created: bool,
    frame_sound_played: bool,
    pub attached: Vec<AttachedAnimation>,
    /// AE4932…AE497B 已挂载到的主体帧。附层播放完毕或主体回绕都不重置。
    attachment_frame: Option<i32>,
    destroying: bool,
    removal: removal::Removal,
    /// 终止运动但保留原实例供 17h 及其 15h 后继核对。
    awaiting_removal: bool,
    /// 944736 的 +268 只申请爆炸，当前判交批次仍使用飞行 ATK 和原受体历史。
    pending_impact: bool,
    vars: BTreeMap<String, i32>,
    random: SeededRandom,
    pub attack: Option<AttackInfo>,
    next_action: Option<ActionTarget>,
    face_movement: bool,
    motion_path: Option<String>,
    failed_animation: bool,
    additional: additional::Parameters,
    pub attack_enabled: bool,
    /// 攻击席按原计时器判交，收件席按本段实际允许的次数和受体核对可靠 13h。
    notified_contacts: Option<Box<direct::ContactSeries>>,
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
struct BronzeBinding {
    target: Identity,
    offset: [i32;3],
    start: i32,
    life: i32,
}

impl PassiveObject {
    /// A122 43E4A0 只改变当前被动对象受击框。AF14B0 的 RESET 不进入写入分支。
    #[allow(non_snake_case)]
    pub(crate) fn setEnableDamageBox(&mut self, enabled: bool) {
        self.damage_box_enabled = enabled;
    }

    /// A123 43E480 攻击框独立于受击框、有效状态与后续销毁请求。
    #[allow(non_snake_case)]
    pub(crate) fn setEnableAttackBox(&mut self, enabled: bool) {
        self.attack_enabled = enabled;
    }

    /// A312 43EDF0 只取 +7F4 的接收状态，未接收过状态时不从当前动作倒推。
    #[allow(non_snake_case)]
    pub(crate) fn getState(&self) -> Option<u8> {
        self.received_state
    }

    /// A318 43ED20 取当前直接父对象，过房重新绑定后不再返回旧来源。
    #[allow(non_snake_case)]
    pub(crate) fn getParent(&self) -> Option<Key> {
        self.master
    }

    /// 4AA360 在发射时取直接来源，避免首个更新或对端命中时重新套用已撤销的光环。
    pub fn inherit_monster(&mut self, stats: &crate::combat::damage::AttackerDamageProperties) {
        self.inherited_attack = Some(crate::combat::character_damage::InheritedAttack::monster(stats));
        self.source_level = i32::from(stats.level as u8);
    }

    /// 605DB0 在创建者设置时读取格斗家技能 52 的原表；原参数仍是对象本次等级。
    pub(crate) fn set_factory_parameter(&mut self,level:i32) {
        self.level=level;
        if matches!(self.definition.class,factory::Class::RedRock){
            self.attack.get_or_insert_with(AttackInfo::default).damage=factory::level_value(&self.definition.document.int_data,level,1) as f32;
        }
        if let factory::Class::CNThrowWebByMonster(skill) = &self.definition.class {
            let attack = self.attack.get_or_insert_with(AttackInfo::default);
            SetCurrentAttackPower(attack, (crate::global::skill::GetLevelData(skill, 2, level, None) / 3) as f32);
            attack.active_status[0] = crate::attack::AttackActiveStatus {
                status: ActiveStatus::Bless as i32,
                probability: crate::global::skill::GetIntData(skill, 0, None) as f32 * 0.5,
                level: crate::global::skill::GetIntData(skill, 1, None),
                duration: 4000,
                parameters: vec![],
            };
        }
    }

    /// 4AA360 的直接创建者与控制席位分开保存，销毁后继仍可回到原怪物。
    pub(crate) fn set_monster_creator(&mut self,identity:Identity) {
        self.master=Some(Key::Monster(identity));
        // 4ACFAE 保存基础 ATK 的三项等级，4AA444 在直接父对象为怪物时用原偏移加父等级。
        // 只修正来自基础表的非空项，重复登记不累加，也不覆盖派生类已替换的异常。
        if let (Some(base),Some(current))=(self.definition.getDefaultAttackInfo(),&mut self.attack) {
            for (raw,slot) in base.active_status.iter().zip(&mut current.active_status) {
                if !raw.is_empty() && raw.status==slot.status && raw.level==slot.level {
                    slot.level=raw.level.wrapping_add(self.source_level);
                }
            }
        }
    }

    /// AF1ACA 在角色已经处于状态九时才登记，离开动作仍走相同的解绑路径。
    pub fn hold_down_animation(&mut self, key: Key) {
        if !self.held.contains(&key) {
            self.held.push(key);
        }
    }
    /// 5FB410 逐个写入七个 ETC 动作。普通动作着色仍仅影响主体。
    pub fn layer_color(&self,main:bool)->Option<[u8;4]>{
        if let Some(alpha)=self.wall_alpha() {return Some([255,255,255,alpha]);}
        if main {self.action_color()}else{None}
    }
    /// AE331C..AE33A5 将动作颜色传给主体 ANI，透明度在 700 毫秒内由 100 变为 220。
    pub fn action_color(&self) -> Option<[u8; 4]> {
        if let factory::Class::CNFallingStoneSpark(_, duration) = self.definition.class {
            // 6CE886、4A6F47 只对主体插值；+E0 上的独立附层保留自己的颜色。
            let age = self.last.wrapping_sub(self.motion.spawn.at);
            return Some([255, 255, 255, GetUniformVelocity(255., 0., age, duration) as u8]);
        }
        if let Some(color)=self.flash_color(){return Some(color);}
        if let Some(color)=self.grenade_color(){return Some(color);}
        let (start, [r, g, b]) = self.action_color?;
        let elapsed = self.last.wrapping_sub(start);
        let alpha = GetUniformVelocity(100., 220., elapsed, 700);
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
        } else if matches!(self.definition.class, factory::Class::ChargedLaser(_)) {
            &self.attached[..AniLayerListSize(&self.attached).min(1)]
        } else {
            &self.attached
        }
    }
    /// 6CBC60 从零开始，每段水平间隔一百。段共享时钟，攻击框取主 ANI 的长框。
    pub fn laser_segments(&self) -> impl Iterator<Item = ([i32;2], &AttachedAnimation)> {
        // 6C8650 水平间隔一百，6C8950 的两层小激光在投影平面每段上移三十。
        let (skip,count) = match self.definition.class {
            factory::Class::Laser(_) => (0,self.level),
            factory::Class::ChargedLaser(_) => (1,self.level),
            _ => (0,0),
        };
        let dx = if self.motion.right { 100 } else { -100 };
        let stride = if self.definition.index == 30304 {[0,30]} else {[dx,0]};
        // 6C86A5、6C86CC 先挂同一坐标的两张，再递增段偏移。图像共享时钟，不复制命中。
        (0..count).flat_map(move |i| {
            let offset = stride.map(|v| i * v);
            self.attached.iter().skip(skip).map(move |a| (offset, a))
        })
    }
    /// 初次接收 15h 后由发射者控制。普通攻击 PTL 的后续归属见 transfer_projectiles。
    pub(crate) fn receive_projectile(&mut self,id: Identity) {
        self.peer_id = Some(id);
        self.remote = true;
    }
    /// 6C0860、521B70 只在非 STUCK 的角色命中时重启 PTL 并安装 ETC 0。
    pub(crate) fn bind_bronze(&mut self,packet:&dnf_protocol::peer::HitPacket,position:[i32;3],now:i32)->Result<bool>{
        let factory::Class::CNBronzeGolemBullets(layer,_)=&self.definition.class else{return Ok(false)};
        if self.dead || !self.attack_enabled || packet.stuck || self.peer_id!=Some(packet.attacker)
            || self.bronze.is_some(){return Ok(false)}
        let Some(life)=self.particle.as_ref().and_then(|p|p.life) else{return Ok(false)};
        let bounds=crate::combat::hit_receive::hit_contact(packet);
        let mut rng=SeededRandom{seed:crate::combat::hit_receive::hit_receive_seed(packet) as u32};
        let z=(bounds.origin[2]+bounds.size[2]*0.5) as i32+(rng.next_value()%6) as i32-3;
        let offset=[(rng.next_value()%6) as i32-3,1,z-position[2]];
        self.install_motion(layer.path.clone(),Some(layer.clip.clone()),now)?;
        self.bronze=Some(Box::new(BronzeBinding{target:packet.target,offset,start:now,life}));
        self.setEnableAttackBox(false);
        self.particle=None;
        self.motion.velocity=[0.;3];
        self.motion.position=std::array::from_fn(|i|(position[i]+offset[i]) as f32);
        Ok(true)
    }

    /// 6C07C0 目标先注销便撤销关联，只有仍附着的弹体在寿命结束时生成 30045。
    pub(crate) fn follow_bronze(&mut self,actors:impl Iterator<Item=(Option<Identity>,[i32;3])>)->Result<()>{
        let Some(b)=&self.bronze else{return Ok(())};
        if let Some((_,position))=actors.into_iter().find(|(id,_)|*id==Some(b.target)){
            self.motion.position=std::array::from_fn(|i|(position[i]+b.offset[i]) as f32);
        }else{
            self.bronze=None;
            self.destroy()?;
        }
        Ok(())
    }

    /// 6C88E7、6CB868 检查的是子弹自身的帧和动作结束位，独立于怪物收招。
    pub(crate) fn followup(&self, check_time: bool) -> Option<(Arc<ObjectDefinition>,i32)> {
        if self.class_emitted { return None; }
        match &self.definition.class {
            // 6B957F 先跳过公共更新中已销毁的弹体，再从 +884 取创建参数。
            factory::Class::CNFireMissile(_, child) if !self.dead && GetZPos(self) <= 0
                => Some((child.clone(), self.level)),
            factory::Class::CNFireBallCommon(_,child) if !check_time || self.contact_created=>Some((child.clone(),self.level)),
            factory::Class::Mine(active,child,level) if self.inherited_attack.is_some()
                && (!check_time || !self.attack_enabled && if active.is_some() {
                    self.animation.as_ref()?.finished
                } else {
                    self.attached.iter().all(|a| IsEnd(&a.clock))
                }) => Some((child.clone(),*level)),
            factory::Class::EyeFloor(_,child) if !check_time ||
                self.animation.as_ref()?.frame.is_some_and(|n| n>=3) => Some((child.clone(),10)),
            factory::Class::CNBronzeGolemBullets(_,child) if !self.dead &&
                self.bronze.as_ref().is_some_and(|b|!check_time || self.last.wrapping_sub(b.start)>=b.life)
                =>Some((child.clone(),0)),
            factory::Class::CNKagelBomb(_,child) if !check_time ||
                self.motion_path.is_some() && self.animation.as_ref()?.finished => Some((child.clone(),0)),
            _ => None
        }
    }
    /// 6CB58A 炸弹在请求爆炸后注销，30303 继续播放结束动作。
    pub(crate) fn finish_followup(&mut self) -> Result<()> {
        self.class_emitted = true;
        if matches!(self.definition.class, factory::Class::CNFireMissile(..)) {
            return self.finish_projectile();
        }
        // 6C8923…6C893E 在地面预警创建小激光后由原物件发声，两端共用一次性标记。
        if matches!(self.definition.class, factory::Class::EyeFloor(..)) {
            self.class_sound("STONE_LASER_FIRE");
        }
        if matches!(self.definition.class, factory::Class::CNKagelBomb(..) | factory::Class::CNBronzeGolemBullets(..) | factory::Class::Mine(..)) { self.destroy()?; }
        Ok(())
    }
    /// 6CB520 和 6C07C0 取投放者和弹体当前方向。6B95A9 与 60D664 从物件自身按方向 4 创建。
    pub(crate) fn followup_source(
        &self,
        master: Option<Identity>,
        parent: Identity,
    ) -> (Identity, dnf_protocol::peer::ObjectDirection) {
        use factory::Class;
        match self.definition.class {
            Class::CNKagelBomb(..) | Class::CNBronzeGolemBullets(..)
            | Class::CNFireBallCommon(..) | Class::Mine(Some(_), ..) => {
                (master.unwrap_or(parent), self.motion.right.into())
            }
            // 6B95A9、60D674 交给 +2CC 的方向 4 由 4FA927 转成父物件当前朝向再送入 4FA3A0。
            Class::CNFireMissile(..) | Class::Mine(None, ..) => (parent, self.motion.right.into()),
            _ => (parent, true.into()),
        }
    }
    /// 身体碰撞对象使用被抛者的当前受击框，其余对象使用自身 ANI。
    pub fn attack_boxes(&self) -> Vec<[i32; 6]> {
        self.attack_box_slice().to_vec()
    }
    /// 同一帧可能检查多个目标，直接借用已安装的碰撞框。
    pub(crate) fn attack_box_slice(&self) -> &[[i32; 6]] {
        if self.stopping() || self.awaiting_removal {return &[];}
        if let Some(boxes) = self.gaebolg_attack_boxes() {return boxes;}
        if self.exclusive_contact() {
            return &[];
        }
        if self.body_target.is_some() {
            return &self.body_boxes;
        }
        if let Some(c)=self.mage_device.as_ref().and_then(|d|d.collider.as_ref()) {return &c.boxes;}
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
        if let Some(direction) = self.single_contact.as_ref().and_then(|s| s.animated.as_ref()).map(|a| a.direction) {
            return direction;
        }
        // 5F3890 从对象朝向调用 449870，方向与受击者坐标无关。
        if matches!(self.definition.class, factory::Class::ReleaseWave) {
            return if self.motion.right { MovementDirection::Left } else { MovementDirection::Right };
        }
        HitDirectionContext {
            hit_direction: self.attack.as_ref().map_or(0, |a| a.hit_direction),
            attacker_flags: 0,
            attacker_x: GetXPos(self),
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
    /// 场景引用只使用已经登记的地图身份，不将各创建者的本地对象下标混作同一节点。
    pub fn network_identity(&self)->Option<[u16;2]> {
        self.peer_id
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
    /// 对象工厂建立的独立动画在本帧移交给场景，之后不随注册者的销毁而消失。
    pub(crate) fn register_independent_effect(&mut self, effect: WorldAnimation) {
        self.contact_effects.push(effect);
    }
    /// 6761B2、678797…678AF2 乱射及疯狂屠戮将已发射的武器 OBJ 换成定点攻击。
    /// 保留原 15h 的取样块、对象身份、命中历史与弹药，解除 521F20 的物理运动。
    pub(crate) fn install_area_bullet(&mut self, clip: &EffectClip, rotation: f32, now: i32) -> Result<()> {
        self.play_effect_motion(clip, now)?;
        self.particle = None;
        self.motion.velocity = [0.; 3];
        self.vanish_on_collision = false;
        self.collision = None;
        self.gunner_area = true;
        self.gunner_rotation = Some(rotation);
        Ok(())
    }
    /// 原生对象预先装载的额外动作也通过 +FC 入口重建时钟和挂接层。
    pub(crate) fn play_effect_motion(&mut self, clip:&EffectClip, now:i32)->Result<()> {
        self.install_motion(clip.path.to_owned(), Some(clip.clip.clone()), now)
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
        self.motion_sound_group = Some((group,None));
        self.outputs.push((self.id, self.position(), self.motion.right,
            Command::MotionSound(group, Some(tag.into()))));
    }

    /// 690502、69051A 同一动作在两个独立声组上播放，第二次 +118 不能停掉第一组。
    fn play_motion_sound_pair(&mut self, first:(i32,&str), second:(i32,&str)) {
        self.play_motion_sound(first.0,first.1);
        self.add_motion_sound(second.0, second.1);
    }

    /// 6819B3 已启动的伴随声仍属于子动画，增加主循环声时不重新播放它。
    fn add_motion_sound(&mut self, group: i32, tag: &str) {
        if let Some((first, None)) = self.motion_sound_group {
            self.motion_sound_group = Some((first, Some(group)));
            self.outputs.push((self.id, self.position(), self.motion.right,
                Command::MotionSound(group, Some(tag.into()))));
        } else {
            self.play_motion_sound(group, tag);
        }
    }

    /// 643250..643257 退出循环即停止。取走组号后不再重复停止。
    fn stop_motion_sound(&mut self) {
        if let Some((first,second)) = self.motion_sound_group.take() {
            for group in std::iter::once(first).chain(second) {
                self.outputs.push((self.id, self.position(), self.motion.right,
                    Command::MotionSound(group, None)));
            }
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
        let mut clock = clip.map(|clip| CreateAnimation(clip, now)).transpose()?;
        self.pending_frames = clock
            .as_mut()
            .map(|v| ProcAnimation(v, now))
            .transpose()?
            .unwrap_or_default();
        self.motion_path = Some(path);
        self.animation = clock;
        self.attached.clear();
        self.attachment_frame = None;
        Ok(())
    }
    /// 876F4A 只检查直接的角色来源。嵌套物件不得借由原攻击者改队。
    pub(crate) fn direct_character_team(&self,group:impl FnOnce(Identity)->Option<u16>)->Option<u16> {
        match self.master {
            Some(Key::Character(id))=>group(id),
            None=>self.owner.and_then(group),
            _=>None,
        }
    }
    /// 4AA510 乘当前 +5D8 和每个额外 ATK 的固定值。额外行按需加载，不能改写共享定义。
    pub(crate) fn scale_fixed_damage(&mut self, scale: f32) {
        self.fixed_damage_scale *= scale;
        if let Some(attack) = &mut self.attack {
            attack.damage *= scale;
        }
    }
    /// 每次安装 ATK 都更新对象本身并清空历史，其他共享定义的实例不受影响。
    pub fn select_attack(&mut self, a: &Archive, index: Option<usize>) -> Result<()> {
        let def = &self.definition;
        self.attack = if let Some(i) = index {
            crate::global::attack::GetCustomAttackInfo(def, a, i)?
        } else {
            crate::global::attack::GetDefaultAttackInfo(def).cloned()
        };
        if let Some(attack) = &mut self.attack { attack.damage *= self.fixed_damage_scale; }
        self.history.reset_for_attack();
        Ok(())
    }
    /// 4A89D8…4A8A35 将当前坐标与声源横向偏移合成，4A5FA5 把该位置交给 BEA100。
    fn sound_position(&self) -> [i32; 3] {
        let [x, y, z] = self.position();
        [
            crate::global::motion::GetDistancePos(x, self.motion.right, self.sound_offset_x),
            y,
            z,
        ]
    }

    /// 4A8B07、4A8B24 由同一对象分别消费主动画和当前附层，AD8290 的播放位随动画实例独立。
    fn animation_sounds(&mut self) {
        let position = self.sound_position();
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
                    controller: self.creation_controller.or(self.peer_id),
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
    /// 4ADBC9…4ADC33 重置销毁粒子，写入世界坐标后只调用一次 +5C。场景只接收这一批。
    fn emit_destroy_particle(&mut self) -> Result<()> {
        if let Some(path) = &self.definition.destroy_particle {
            let position = self.position();
            let offset = self.destroy_particle_offset();
            self.outputs.push((
                self.id,
                std::array::from_fn(|i| position[i].wrapping_add(offset[i])),
                self.motion.right,
                Command::ParticleAt(path.clone()),
            ));
        }
        Ok(())
    }
    /// 609D20 关闭 +158 的活动位，场景按普通注销清理；不执行 +170 的 DESTROY 动作和 17h 请求。
    pub(crate) fn deactivate(&mut self) {
        self.dead = true;
        self.retire_baekho();
        self.stop_object_loop();
        self.stop_motion_sound();
    }
    /// 6D1340 的 +268 在公共贯穿处理前清除命中的 21h 物件。
    pub(crate) fn erases_objects(&self) -> bool {
        matches!(self.definition.class, factory::Class::CNToyEraser(_))
    }
    /// 5EFBE0 仅清除活动位，场景移除和本帧提前发布时都不能合成 17h。
    pub(crate) fn disarmed(&self) -> bool {
        self.dead && !self.destroying && self.disarms_on_hit()
    }
    /// 6D1420 由注销触发，受击停用和主动销毁都保留同一次烟尘、音效和范围检查。
    fn remove_eraser(&mut self, now: i32) -> Result<()> {
        if let factory::Class::CNToyEraser(clips) = &self.definition.class {
            self.contact_effects.push(clips[0].CreateDrawOnlyObject(now, self.position(), self.motion.right)?);
            self.class_sound("NORMALTOY_ERASER");
            self.class_emitted = true;
        }
        Ok(())
    }
    /// +170(0) → 4A5DD0 只允许当前控制席发出 17h。已登记的副本保留到 9459A1 实际收包。
    pub(in crate::passive_object) fn request_native_removal(&mut self) -> Result<()> {
        if self.native_controls() {
            self.destroy()?;
        }
        Ok(())
    }
    /// 同一对象被多个条件终止时销毁副作用只执行一次。
    pub fn destroy(&mut self) -> Result<()> {
        crate::global::projectile::SendDestroyPacketPassiveObject(self)
    }
    /// 已经接收过 4A5DD0(1) 的 17h 时，保留注销动作和后继，但不再回送。
    pub(crate) fn destroy_with_request(&mut self, request: bool) -> Result<()> {
        if self.dead {
            return Ok(());
        }
        if self.wall_hp().is_some() {self.class_sound("CHILLINGF_ICEWALL_OUT");}
        // 61DF50…61DF78 在回退物件的 +170 检查 +945，未释放时先经 +3C0 提交绑定。
        if self.definition.map_fallback && !self.stage.released && self.release_map(self.last)? {
            return Ok(());
        }
        if self.definition.index==267 {self.class_sound("JAIL_BREAK");}
        // 656C40 在自身离场回调且只在自身离场时播放落沙音。
        if matches!(self.definition.class, factory::Class::CNThrowSand) {
            self.class_sound("SAND_DROP");
        }
        // 62FF60 的 +168 在注销自身时使用 DB9028 的声音标签。
        if self.definition.index == 270 { self.class_sound("CHANDELIER_BROKEN"); }
        self.remove_grass();
        self.remove_drop_bomb();
        self.stop_gaebolg();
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
            && request
            && self.action_requests.is_none()
            && !self.remote
        {
            self.messages.push(DestroyObjectPacket(id).message());
        }
        self.dead = true;
        self.retire_baekho();
        self.stop_motion_sound();
        self.release_spike_trail();
        self.finish_arrow(self.last)?;
        self.frost_disappear()?;
        self.remove_eraser(self.last)?;
        if (!self.awaiting_removal && matches!(self.definition.class, factory::Class::DangerousGas { .. }))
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
        if !self.finish_rock() && !self.finish_blizzard() && !matches!(self.definition.class, factory::Class::RedRock) {
            self.emit_destroy_particle()?;
        }
        let d = &self.definition.document;
        // CNFallingBone 的直系创建者先于预警退场，公用移除队列保留消失位置和归属。
        if d.destroy.action == "[object create after destroy]"
            && !matches!(self.definition.class, factory::Class::CNFallingBone(_)) {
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
    /// 67765A、679068、67917B 将技能和弹种的修正叠在当前弹体上，不改发射模板。
    pub(crate) fn add_piercing_power(&mut self, delta:i32) {
        if let Some(power)=&mut self.piercing_power {*power=power.wrapping_add(delta);}
    }
    /// 原 4AA713..4AA75E、4F97C0：控制端减目标贯穿抗性，百分值乘 100 严格大于万分抽样才继续穿行。
    pub(crate) fn stops_on_hit(&self, resistance: i32, mut draw: impl FnMut() -> u32) -> bool {
        !self.dead
            && !matches!(self.definition.class, factory::Class::Mine(..) | factory::Class::CNDroppingRockTrigger(_))
            && self.piercing_power.is_some_and(|power| piercing_stops(power,resistance,&mut draw))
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
        if self.finish_chaser_contact(stuck)? {return Ok(());}
        // 6948F0 在 4AA6D0 分辨 STUCK 之前消费可空的冰块破碎粒子。
        if self.definition.index==23066 {self.frost_spin_impact(false);}
        // 697290 在基类 4AA6D0 的 STUCK 分支之前处理首次接触，待父对象发出派生 15h 后才注销。
        let stop=if self.definition.index==23058 && self.furnace_contact()? {false}else{stop};
        // 6D1340 的 +11C(0) 先于 4AA6D0，在等待创建席 17h 期间也要停声。
        if self.erases_objects() {
            self.stop_motion_sound();
        }
        // 633420 覆盖整个 +268，触发器不走普通穿刺与命中停顿。
        if self.definition.index == 1032 && !self.definition.map_fallback {
            self.stage.native.contacted = !self.remote;
            return Ok(());
        }
        // 60D690 和 5F0E80 都覆盖整个 +268。直接接触和怪物物件共用换动画入口。
        if matches!(self.definition.class, factory::Class::Mine(..)) {
            return self.hit_result(self.last, stuck);
        }
        self.pause_for_hit();
        // 6BA870 在基类 STUCK 判断前调用 6BA750。
        if stuck && self.ghoul_skull_contact(self.last)? {return Ok(());}
        self.hit_result(self.last, stuck)?;
        if stop && !self.submit_stop() {
            self.destroy()?;
        }
        self.finish_native_contact_attempt()?;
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
    /// 4FB700、4FF2C0 从实际属性来源读取关系附加，计算完敌我之后仍检查物件自己的 ATK 许可。
    pub fn can_attack_with_source(&self,team:u16,target:u16,source:&crate::character::damage::DamageRuntime,
        confused:bool)->bool {
        if !source.contrite(){return self.can_attack_relation(team.into(),target.into(),confused);}
        let team=self.candidate().team.and_then(|id|u16::try_from(id).ok()).unwrap_or(team);
        !self.device_attack() && self.fairy().is_none() && self.attack.as_ref().is_some_and(|a|{
            if source.enemy_relation(team,target,team!=target){a.attack_enemy}else{a.attack_friend}
        })
    }
    /// 只有真实通知命中才执行成功触发器。
    pub fn hit(&mut self, now: i32) -> Result<()> {
        self.hit_result(now, false)
    }
    /// 944736 把 STUCK 一并传给 +268，先执行无条件的接触表现，再分派成功事件。
    pub(crate) fn hit_result(&mut self, now: i32, stuck: bool) -> Result<()> {
        if self.dead {
            return Ok(());
        }
        if !stuck && self.crusader_attack.is_some() {
            self.spear_contact();
        }
        self.gaebolg_pause(now);
        self.class_contact(now)?;
        // 6BE880 在区分 STUCK 前由控制端请求注销。和原生定点命中共用 17h 的防重与回送。
        if !self.remote && self.temporary_hit() {
            self.temporary_contact()?;
        }
        // 60D690 直接换附层，5F0E80 直接换主体。两者都不读取 STUCK，报警结束后才发射爆炸。
        if self.pressure_hit(now)? {return Ok(())}
        if let factory::Class::Mine(Some(clip), ..) = &self.definition.class {
            if self.attack_enabled {
                let path = clip.path.clone();
                let clip = clip.clip.clone();
                self.setEnableAttackBox(false);
                self.install_motion(path, Some(clip), now)?;
            }
            return Ok(());
        }
        if stuck {
            return Ok(());
        }
        if self.additional.priest_field.is_some() {self.hyunmoo_hit(now)?;}
        if self.ghoul_skull_contact(now)? { return Ok(()); }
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
            ActionTarget::Stand => state::STAND,
            // 4FD0C5 只写入 +484 的低字节。下标仍是 ACT 表下标，不是状态号。
            ActionTarget::Custom(index) => (index as u8).wrapping_add(self.definition.first_custom_state()),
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
        if self.black_hole.is_some() {return self.black_hole_state(state,now);}
        if self.additional.aim.is_some(){return self.scope_state(state,now);}
        if self.flash_state(state,now)? {return Ok(());}
        if self.additional.twin.is_some() { return self.twin_state(state, now); }
        if self.additional.emp.is_some() && self.emp_state(state,now)? {return Ok(());}
        if self.definition.index==mechanic_gseries::CORONA_BULLET {return self.g_explode(state,now);}
        if self.rose_grenade_state(state,now)? {return Ok(());}
        if self.grenade_state(state,now)? {return Ok(());}
        if self.ancient_trigger.is_some() && self.ancient_state(state, now)? { return Ok(()); }
        if self.stinger_state(state,now)? {return Ok(());}
        if self.nugol_ball_state(state,now)? {return Ok(());}
        if self.overgrowth_action_state(state,now)? {return Ok(());}
        if self.additional.priest_magic.is_some() {
            return self.priest_magic_state(state, now);
        }
        if self.apocalypse.is_some() { return self.apocalypse_state(state, now); }
        if self.will_driver.is_some() {
            return self.driver_state(state, now);
        }
        let target = match state {
            state::STAND => ActionTarget::Stand,
            state::DAMAGE => anyhow::bail!("damage state requires damage arguments"),
            _ => ActionTarget::Custom(usize::from(
                state.checked_sub(self.definition.first_custom_state()).context("reserved object state")?,
            )),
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
            .map(|clip| CreateAnimation(clip, now))
            .transpose()?;
        self.pending_frames = self
            .animation
            .as_mut()
            .map(|v| ProcAnimation(v, now))
            .transpose()?
            .unwrap_or_default();
        if let Some(name) = a.program.as_ref().and_then(|p| p.default_attack.as_ref()) {
            self.attack = a.attacks.get(name).cloned();
        }
        // 旧动作尚未收到的 13 不得沿用新动作的 ATK。
        self.append_hits.clear();
        // AE6C30 在进入新动作前清空 +80、+84。起手 ANI 的命中不能作为新 ACT 的 LAST ATTACKSUCCESS。
        if self.native_monster.is_some() && matches!(self.definition.class, factory::Class::Generic) {
            self.attacker = None;
            self.hit_target = None;
        }
        self.held.clear();
        self.force_positions.clear();
        self.action = target;
        self.motion_path = None;
        self.failed_animation = !a.path.is_empty() && a.clip.is_none();
        self.next_action = a.at_end(target);
        self.started = false;
        self.attached.clear();
        self.attachment_frame = None;
        self.state.switch_action(target, a.program.as_ref(), now);
        self.history.reset_for_attack();
        self.setEnableAttackBox(true);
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
                .and_then(|v| GetAnimationFrameIndex(v))
                .map_or(-1, |f| f as i32)
        };
        if matches!(event, Event::Frame(_)) {
            self.sound("[on frame]", Some(frame));
        }
        let a = self
            .definition
            .action(self.action)
            .context("missing installed ACT")?;
        let bomb = matches!(self.definition.class, factory::Class::CNKagelBombSub(..));
        if matches!(event, Event::Frame(_))
            && !a.attached.is_empty()
            && self.attachment_frame.is_none_or(|last| frame > last)
            && (!bomb || GetZPos(self) == 0)
        {
            // 按声明槽补挂跨过的帧，同一 ANI 可以声明多次。保留原槽号及同层顺序。
            let last = self.attachment_frame;
            let before = AniLayerListSize(&self.attached);
            for (slot, sub) in a.attached.iter().enumerate() {
                if sub.frame > frame || last.is_some_and(|f| sub.frame <= f) {
                    continue;
                }
                let mut layer = sub.start(
                    now,
                    self.animation
                        .as_ref()
                        .map_or(0., |a| GetAnifRotateAngle(a)),
                )?;
                // 655581 和 65A80A 写入刚挂好的实例。start_class 时首帧还没有安装附层。
                match (&self.definition.class,slot) {
                    // 6AE5F4、6AE607 只展开法阵两层，主体和第一附层不翻转。
                    (factory::Class::CNRisingArea, 1 | 2) => layer.clock.set_flip_type(3),
                    (factory::Class::CNSuplexCyclonSub,0|1)=>layer.clock.set_flip_type(1),
                    (factory::Class::CNWildCannonSpikeExp(_),3)=>layer.clock.set_flip_type(4),
                    _=>(),
                }
                // 6CB8EB 空中不挂附件，前两层的 +104 第六参为 1，闪光为 0。
                layer.ground = matches!(&self.definition.class,
                    factory::Class::CNKagelBombSub(_, ground) if ground.contains(&slot));
                self.attached.push(layer);
            }
            self.attachment_frame = Some(frame);
            if before != AniLayerListSize(&self.attached) {
                self.attached.sort_by_key(|s| s.layer);
            }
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
            data.controller = self.creation_controller.or(self.peer_id);
        }
        if !data.choices.is_empty() {
            data.index = data.choices[self.random.next_value() as usize % data.choices.len()];
        }
        if let Some(v) = data.coordinates.take() {
            data.position = v.each_ref().map(|n| n.draw(&mut self.random));
            // 预警的 15h 晚于 33h 到达。保留原 POS 范围，不能按观察席自己的抽样值验包。
            if self.remote && data.warning_parameters.is_some() {
                data.coordinates = Some(v);
            }
        }
        if let Some(v) = &data.warning_parameters {
            data.warning = Some(v.each_ref().map(|n| n.draw(&mut self.random)));
        }
        let declared_map_position=data.map_position;
        let declared_object_z=data.object_z;
        // AEB98A…AEB9B3 明示方向优先。追踪物件以自身朝向落下子物件时，两席可能在不同帧转身。
        let follow_direction = self.remote && self.homing && data.direction.is_none()
            && (data.my_direction || target.key == me.key)
            && data.particle.is_empty() && data.warning.is_none();
        data.place(me, target, creator);
        if follow_direction {
            // 944F66…944FA7 把 15h 的朝向交给 +C8，不能将本席预测的左右值当作脚本常量。
            data.direction = None;
        }
        // 944CEE使用控制端15中的位置。预测侧只对声明的USE MAP POS检查绝对值，
        // 不能把place已经换算过的相对POS误作静态地图坐标。
        if self.remote {data.map_position=declared_map_position;data.object_z=declared_object_z;}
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
                Command::AddLayer(_) | Command::RemoveLayer(_) | Command::Grabable(_) | Command::Category(..) | Command::Casting(_) | Command::HpAura(_) | Command::IceAura(_) | Command::PartyTarget(_) | Command::RandomTarget | Command::SelectedTarget(_) | Command::CurseAura(_) | Command::FaceTarget(_) | Command::DamageCheck(_) | Command::Knockback | Command::Overturn | Command::Hold
                | Command::Down { .. }
                | Command::DamageState(_)
                | Command::AppendHit(_)
                | Command::Appendage(_)
                | Command::Force(_) => {}
                Command::ForcedPosition(_) => anyhow::bail!("force target must be active"),
                Command::DamageBox(enabled) => {
                    // AF14B0 的 RESET 不写 +49D。
                    if let Some(on) = enabled {
                        self.setEnableDamageBox(on);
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
                Command::Destroy => {
                    if self.native_monster.is_some() && self.native_controls()
                        && !self.append_hits.is_empty() && self.monster_appends_hit()
                    {
                        self.pending_append_removal = true;
                        return Ok(());
                    }
                    return self.destroy();
                }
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
                    let mut entered = SetAnimationCurrentTimeByFrame(clock, n, now)?;
                    entered.extend(ProcAnimation(clock, now)?);
                    self.pending_frames = entered.into_iter().skip_while(|&f| f < target).collect();
                }
                Command::AttackRect(None) => self.history.reset_for_attack(),
                Command::AttackRect(Some(v)) => self.setEnableAttackBox(v),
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
                Command::Speech(text) => self.speech = Some((now, text)),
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
                | Command::ParticleAt(_)
                | Command::IndexedParticle(..)
                | Command::AttachedParticle(_)
                | Command::GasParticle(_)
                | Command::StopSound
                | Command::MotionSound(..)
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
    /// 539A70 的发言跟随说话者，换动作不重播，到期或对象销毁即隐藏。
    pub fn speech(&self) -> Option<&str> {
        let (start, message) = self.speech.as_ref()?;
        (!self.dead && self.last.wrapping_sub(*start) < 3000).then_some(message.as_str())
    }

    /// A470 4A9980 追溯的是控制者。实例在创建和归属更新时已解析控制席，保留独立控制覆盖。
    #[allow(non_snake_case)]
    pub fn isMyControlObject(&self) -> bool {
        !self.remote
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
        alive: bool,
        map: Option<&crate::world::CNRDMap>,
        bodies: &[MovementBody],
        effects: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        use crate::particle::ParticleStep;
        let delta = now.wrapping_sub(self.last);
        ensure!(delta >= 0, "object clock moved backwards");
        self.advance_gaebolg_pause(now, delta)?;
        let delta = self.hit_pause_elapsed(now, delta)?;
        self.last = now;
        let age = now.wrapping_sub(self.motion.spawn.at);
        let definition = self.definition.clone();
        let doc = &definition.document;
        // 4AAEDA 在本轮检查控制权。观察席已先到达终点时，接管者只注销既有物件，不重复碰撞。
        if !self.dead && self.awaiting_removal && !self.remote
            && let Some(Key::Monster(owner)) = self.master
            && self.follows_monster_control(owner)
        {
            return self.destroy();
        }
        // 900D81…900E0C 的四种销毁条件均不检查父对象存活。
        if self.dead || self.awaiting_removal || self.hit_pause.is_some() {
            return Ok(());
        }
        if self.dual_hits.is_some() && self.remote {
            self.advance_remote_dual(now);
        }
        if self.pending_impact {
            // 观察席在 13h 后保留接触点，等待同一物件的 05h，不能多走一帧或自行切换。
            if !self.native_controls() {
                return Ok(());
            }
            self.pending_impact = false;
            self.apply_impact_request(now)?;
        }
        if self.shadow.is_some() {
            return self.advance_shadow(age);
        }
        // 67B723 远端先登记指定受体，仍需等实际运动片段到达才隐藏子弹。
        if self.exclusive_contact() && self.single_contact.as_ref().is_none_or(|s| s.animated.is_none())
            && self.sub_weapon.is_none() && !(self.remote && self.additional.g0.is_some()) {
            return self.advance_single_contact();
        }
        if self.is_skeleton_head() && GetZPos(self) == 0 {
            self.head_impacts = 0;
            self.setEnableAttackBox(false);
        }
        // 6201F0 的 +1AC 重置命中历史。起手超过第 4 帧时改用第一份附加动画。
        if matches!(self.definition.index,30529|30533) {
            if age.wrapping_sub(self.stage.rat_reset)>3000 {
                self.history.reset_for_attack();
                self.stage.rat_reset=age;
            }
            if self.motion_path.is_none()
                && self
                    .animation
                    .as_ref()
                    .and_then(|a| GetAnimationFrameIndex(a))
                    .is_some_and(|i| i > 4)
            {
                self.switch_map_motion(Some(0), now)?;
            }
        }
        // 620150 仅在等于 D7 时请求销毁，常规 30 秒生命仍由原 PTL 和 OBJ 处理。
        if self.definition.index==30534 && self.definition.document.int_data.get(7)==Some(&self.stage.tower_hits) {
            self.destroy()?;
            return Ok(());
        }
        if self.rune.is_some() {
            self.update_rune(age, alive)?;
            if self.dead {return Ok(())}
        }
        if matches!(definition.class,factory::Class::CNSacrificeOfDrakeSlower) {
            // 6C7F90 与能力附加使用同一 OBJ 时长和角色坐标。
            if age>=doc.int_data[1]{return self.destroy()}
            self.motion.position=std::array::from_fn(|i|parent[i] as f32+self.motion.spawn.position[i]);
        }
        if self.gunhawk.is_some() {
            self.advance_gunhawk(now,delta,parent)?;
            if self.dead { return Ok(()); }
        }
        self.advance_native_map(now, map)?;
        if (self.gunner_bullet || matches!(definition.class,factory::Class::CNBlackRoseBulletRifle | factory::Class::CNTempesterGunBullet(_))) && self.gunner_rotation.is_none() {
            // 521FDB/4A2350 保存的是本次已取样运动块；15 接收端同样沿 944F1F 安装。
            let angles = self.motion.spawn.rotation;
            let rotation = crate::particle::screen_rotation([angles[0], angles[1]]);
            self.gunner_rotation = Some(rotation);
            if let Some(clock) = &mut self.animation {
                SetfRotateAngle(clock, rotation);
            }
            for layer in &mut self.attached {
                SetfRotateAngle(&mut layer.clock, rotation);
            }
        }
        // 6B5230 在更新时取直接来源的平面坐标，攻击框和两层动画均随之移动。
        if matches!(definition.class, factory::Class::Blast(_)) && matches!(self.level, 1..=3) {
            self.motion.position = [parent[0] as f32, parent[1] as f32, 0.];
        }
        // 6CB09F 即使没有位移也调用 +B8，原地被挡时经 +170 回收。
        if matches!(definition.class, factory::Class::IceWaveUp)
            && !self.can_move_to(self.position(), map, bodies, &mut None)
        {
            return self.destroy();
        }
        // 6CC4B5 停止原运动。保留原 PTL 供紧随 05 的 09 校验，不再位移。
        let stopped = matches!(definition.class, factory::Class::CNNugolBall(_))
            && self.getState() == Some(3);
        let mut expired = false;
        if let Some(p) = &self.particle && !stopped {
            let previous = self.motion.position;
            let step = if matches!(definition.class, factory::Class::CNSpiralNen(_)) {
                // 654BAE 由直接来源的存活位决定注销，运动局部坐标由 PTL 对同一年龄积分。
                if !alive { return self.destroy(); }
                let mut origin=parent.map(|v|v as f32);
                origin[2]+=50.;
                self.motion.step_from(p,now,origin)?
            } else if matches!(definition.class, factory::Class::AraclothoMissile(_)) {
                self.advance_guided_particle(now, delta)?
            } else if matches!(definition.class, factory::Class::CNMantis(_)) {
                self.step_mantis(now, delta)?
            } else if self.tracking.is_some() {
                self.advance_homing_particle(now, age, delta)?
            } else {
                self.motion.step(p, now)?
            };
            // 6949D0 在读取本次物理位置后检查 Z。落地消失前必须保留真实高度，包括跨帧的负值。
            if definition.index == 23066 && GetZPos(self) <= 0 {
                self.frost_spin_impact(true);
            }
            // 93D2B0、93D453 均清除运动存活位。专用投掷和 ACT 投掷在分派地图边界前保留首次终点。
            // 675F10 的首次落地还须经过 +288 和 676E71 扣次，不能提前进入等待注销。
            // 自然到期则由 679204 跳过地形回调，依然保留来源以接收控制席已经发出的 15h。
            if step != ParticleStep::Moving
                && !(step == ParticleStep::Landed && self.flame_bullet())
                && self.hold_for_removal()
            {
                return Ok(());
            }
            if step == ParticleStep::Expired {
                // 679204…679219 到达 PTL 寿命后不再取此前贯穿目标或地形的弩箭记录。
                self.gunner_arrow = None;
                // 69B0B0 由控制席先发爆炸 15，再发父弹 17。副本同帧先走完寿命时仍需核对来源。
                if self.jol.is_some() && !self.native_controls() {return Ok(())}
                if definition.program_at(self.action).is_none() {
                    return self.finish_projectile();
                }
                // 4A8B4D 先执行 AE7840，4AAEF5 再由控制席检查 PTL 存活位。
                // 到期同帧的 ACT 仍可创建子物件，接收端保留来源等待原 17h。
                expired = true;
            }
            // 远端已经过 675F10 时保留第一次终点，继续走原寿命检查，17 和自然到期只注销一次。
            if self.gunner_arrow.as_ref().is_some_and(|arrow| arrow.terrain) {
                self.motion.position = previous;
                self.motion.velocity = [0.; 3];
                return Ok(());
            }
            if let Some(tail) = &mut self.tail {
                tail.advance(self.motion.position, now, self.motion.right)?;
            }
            if matches!(self.definition.class, factory::Class::KallaShadow(_)) && GetZPos(self) <= 0
            {
                self.move_collision(now)?;
                return self.destroy();
            }
            if matches!(self.definition.class, factory::Class::OnLand(..)) && GetZPos(self) <= 0 {
                self.class_emitted = true;
                return self.destroy();
            }
            let rolling = matches!(self.definition.class, factory::Class::RedRock)
                && !self.class_emitted
                && GetZPos(self) <= 0;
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
            let obstructed = !self.can_move_to(position, map, bodies, &mut other);
            let blocked = obstructed || position[2] < 0;
            if blocked && special { self.flame_terrain(position); }
            if blocked && self.jol.is_some() && !self.native_controls() {
                self.motion.position=previous;
                return Ok(());
            }
            if blocked || step == ParticleStep::Landed {
                self.jol_move_collision();
            }
            // 6D0823、6952B0 在本帧运动后以 Z 判断碎冰和落地爆炸。[pierce] 也可能直接越过地面。
            if (step == ParticleStep::Landed || position[2] <= 0)
                && matches!(definition.class, factory::Class::CNSpiritHigherWaterIce(_) | factory::Class::HalloweenBuster(_) | factory::Class::CNNapalmBomb(_)) {
                self.motion.position[2] = 0.;
            } else if matches!(definition.class, factory::Class::CNNugolBall(_))
                && (obstructed || position[2] <= 0 || step == ParticleStep::Landed)
            {
                // 6CC2B0 先提交状态三，再由控制席校正受阻的运动块。单纯落地走 6CC644。
                self.burst_nugol_ball(now)?;
                if obstructed && !self.remote && let Some(map) = map {
                    self.stop_bomb(map, bodies, now, None)?;
                }
            } else if (blocked || step==ParticleStep::Landed || position[2]<=0) && self.cannon_contact() {
                // 600580 满蓄时截住原弹，在本次物件遍历结束后统一创建 22239。
                return Ok(());
            } else if self.launcher_bomb.is_some() && (step == ParticleStep::Landed || position[2] <= 0) {
                // 683443 由子弹的状态三接管落地，不按一般 PTL 落地直接销毁。
                self.motion.position[2] = 0.;
            } else if blocked && definition.index==mechanic_gseries::CORONA_BULLET {
                self.g_bullet_contact(now)?;
            } else if matches!(definition.class,factory::Class::CNBlackRoseBulletGrenade(_))
                && (blocked || step==ParticleStep::Landed || position[2]<=0) {
                self.motion.position[2]=self.motion.position[2].max(0.);
                self.rose_grenade_contact(now)?;
            } else if blocked && matches!(definition.class,factory::Class::CNGrenade(_)) {
                self.grenade_blocked(map,bodies,now)?;
            } else if blocked && self.spiner_collision(previous, map, bodies, now)? {
                // 6307E0 已处理新运动块，不能继续按投射物销毁或回写旧速度。
                self.move_collision(now)?;
            } else if blocked && self.is_skeleton_head() {
                if !self.remote && let Some(map)=map {self.bounce_head(map,bodies,now)?;}
            } else if blocked && matches!(definition.class,factory::Class::ProvocationDollCreater(_)) {
                if !self.remote && let Some(map)=map {self.stop_doll(map,bodies,now)?;}
            } else if blocked && matches!(definition.class, factory::Class::CNKagelBomb(..)) {
                // 6CB5A0 的 +288 取消各轴速度并保留重力，不走普通墙面销毁。
                if !self.remote && let Some(map) = map {
                    self.stop_bomb(map, bodies, now, None)?;
                }
            } else if blocked && special {
                self.move_collision(now)?;
                if self.dead {
                    return Ok(());
                }
                // 675F10 的墙面和地面附层仍只播放一次，等待 17h 期间运动已经停止。
                let waiting = self.hold_for_removal();
                if waiting && !self.flame_bullet() {
                    return Ok(());
                }
                if !self.arrow_terrain() && let Some(clips) = &self.collision {
                    let clip = if position[2] <= 0 {
                        &clips.floor
                    } else {
                        &clips.wall
                    };
                    effects.push(clip.CreatePooledObject(now, position, self.motion.right)?);
                }
                if waiting {
                    return Ok(());
                }
                return self.finish_projectile();
            } else if blocked {
                // 52329D 先以本帧实际碰撞位置通知 +288，销毁附层和直达命中都使用该坐标。
                let stop = self.blocked(other, now, !obstructed && position[2] < 0)?;
                // 同帧 ACT 也可能在 [DESTROY] 前提交 [APPEND HIT]，留到受体遍历完再注销。
                let pending = self.pending_move_collision || self.pending_contact || self.pending_append_removal;
                if stop && !self.dead && !pending && !self.hold_for_removal() {
                    self.finish_projectile()?;
                }
                // 5232B8 只对模式一回退坐标。普通投射物的接收端应在本帧碰撞点接收 17h。
                if self.dead || pending || stop {
                    return Ok(());
                }
                self.motion.position = previous;
                self.motion.velocity = [0.; 3];
                if step == ParticleStep::Landed {
                    return self.finish_projectile();
                }
            } else if step == ParticleStep::Landed && !special && !rolling {
                self.move_collision(now)?;
                return self.finish_projectile();
            }
        } else if !self.gunner_area && self.gunhawk.is_none() {
            // 662570 的两轴已经按自己的加速时限积分，不能在这里重复位移。
            let rolling = self.stone_acceleration();
            for i in 0..3 {
                let gravity = doc.under_gravity && i == 2;
                let mut axis = crate::physics::MotionAxis {
                    position: self.motion.position[i],
                    velocity: self.motion.velocity[i],
                    acceleration: if i == 0 {
                        self.uranium_acceleration().unwrap_or_else(|| self.mage_device.as_ref().map_or(rolling, |d|d.x_acceleration))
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
                    if i==0 && let Some(d)=&mut self.mage_device {d.x_acceleration=0;}
                    if self.blocked(other, now, false)? {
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
        if self.stage.cover.is_some() {
            self.advance_map_cover(now)?;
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
            if self.sub_weapon.is_some() { self.advance_sub_weapon(now, alive, parent)?; }
            // 同一毫秒的 +194 仍会运行；外部定位帧不依赖时钟再次前进。
            self.before_class_update()?;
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
            ProcAnimation(&mut sub.clock, now)?;
        }
        // 6B8303 读取独立显示动画的结束位，附层回收后将无法触发自然注销。
        self.advance_explosive_oil()?;
        if self.dead {
            return Ok(());
        }
        // 639CF0 的第一附层结束位须在附层回收之前读取。
        // 5FB950 按 CNPokeThrowSub 的 ETC 0 结束位回收，与脚本声明的主体结束条件分开。
        if matches!(self.definition.class, factory::Class::CNPokeThrowSub)
            && self
                .attached
                .iter()
                .any(|sub| sub.layer == 1 && IsEnd(&sub.clock))
        {
            return self.destroy();
        }
        if matches!(self.definition.class, factory::Class::AshenForkSub)
            && self
                .attached
                .iter()
                .any(|sub| sub.layer == 1 && IsEnd(&sub.clock))
        {
            self.class_emitted = true;
        }
        // 4A8CDE 仅将第七参非零的层交给 4A8880 自动卸下。6D0759 的冰柱光层和
        // 643DF1 收招前的剑阵随主体停在末帧，直到显式卸下或主体注销。
        let keep_layers = match self.definition.class {
            // 65242A 在退场阶段直接跳地面槽的第五帧，该槽由整个罩持有。
            factory::Class::CNNenGuard(_) | factory::Class::CNVehomosNenGuard(_)
            | factory::Class::CNVehomosNenGuardReverse(_)
            | factory::Class::CNFallingStone(_) | factory::Class::CNFallingStoneSpark(..) => true,
            factory::Class::HundredSword(_) => !self.class_emitted,
            // 699517 第七参同为零，夜猫的 +108 由 6994BC 在下一次换段时显式触发。
            factory::Class::Device(_) | factory::Class::CNSpiritHigherWaterIce(_) | factory::Class::LaunchBlackCat(_) => true,
            _ => false,
        };
        if !keep_layers {
            self.attached
                .retain(|sub| !IsEnd(&sub.clock) || !sub.clock.detach_on_finish);
        }
        if !self.advance_action_events(now)? {
            return Ok(());
        }
        self.advance_force(map, bodies);
        if self.gunhawk.is_some() {self.sample_gunhawk(now)?;}
        // 4A8980 的统一运动、ANI 与 ACT 均先于 +194；派生类仍先于 4AAE90 的回收检查。
        if self.sub_weapon.is_some() { self.advance_sub_weapon(now, alive, parent)?; }
        if self.hurricane.is_some() {
            self.advance_hurricane(age)?;
            if self.dead { return Ok(()); }
        }
        self.before_class_update()?;
        if self.dead { return Ok(()); }
        if self.gunner_area && self.animation.as_ref().is_some_and(|a| IsEnd(a)) {
            // 678EFA…678F16 由动画而非原平射 PTL 的寿命决定退场。
            return self.finish_projectile();
        }
        if expired && self.native_controls() {
            return self.destroy();
        }
        if self.failed_animation || self.animation.as_ref().is_some_and(|a| IsEnd(a)) {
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
            // 4AAB91…4AABB5、4AAD47 仅申请注销，接收端的 ANI 可能先结束。
            "[on end of animation]"
                if self.failed_animation || self.animation.as_ref().is_some_and(|v| IsEnd(v)) =>
            {
                self.request_native_removal()?
            }
            "[z pos equal zero]" if GetZPos(self) == 0
                && (!matches!(self.definition.class, factory::Class::CNFallingBone(_)) || self.native_controls())
                => self.destroy()?,
            "[not destroy and z pos equal zero]"
                if GetZPos(self) == 0 && !self.indexes_created =>
            {
                if self.definition.document.destroy.action == "[object create after destroy]" {
                    // 6C8195 以创建参数锁定落点，长帧跨越地面不能令子物件漂移。
                    if matches!(definition.class,factory::Class::CNDrakeChain){self.motion.position[0]=self.level as f32;}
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
        in_view: impl FnOnce([i32; 3]) -> bool,
    ) {
        if let Some((point, shake)) = world.view_shake.take()
            && in_view(point)
        {
            crate::global::effects::SetMyShake(self, now, shake);
        }
        self.consume(&mut world.outputs, now);
    }

    /// 548E20 用本次请求覆盖时长和幅度。零幅度同时清除上次的偏移。
    pub(crate) fn request(&mut self, now: i32, [amount, duration]: [i32; 2]) {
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
            crate::global::effects::SetMyShake(self, now, [*amount, *duration]);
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
/// 同一帧所有来源共享活动表。已注销来源仍可能有末动作，首次读取时才追加本体。
#[derive(Default)]
struct WorldScene {
    actors: Arc<[Candidate]>,
    retired: Option<(Candidate, std::sync::OnceLock<Vec<Candidate>>)>,
}

impl From<Arc<[Candidate]>> for WorldScene {
    /// 换场景时丢弃上一帧已展开的来源及坐标。
    fn from(actors: Arc<[Candidate]>) -> Self {
        Self { actors, retired: None }
    }
}

impl std::ops::Deref for WorldScene {
    type Target = [Candidate];

    /// 如有存续物件，保留直接来源在活动表末尾的原顺序。
    fn deref(&self) -> &[Candidate] {
        let Some((source, cache)) = &self.retired else { return &self.actors };
        cache.get_or_init(|| {
            let mut rows = Vec::with_capacity(self.actors.len() + 1);
            rows.extend(self.actors.iter().copied().filter(|c| c.key != source.key));
            rows.push(*source);
            rows
        })
    }
}

/// 6D1420 以注销时的场景信息遍历所有登记表。保留原发射席，不能取怪物换主后的控制者。
pub(crate) struct EraserRemoval {
    pub position: [i32; 3],
    pub right: bool,
    pub team: Option<i32>,
    pub radius: i32,
    pub clips: Arc<[EffectClip; 3]>,
    pub remote_network: Option<u16>,
    pub triggered: bool,
}

#[derive(Default)]
pub struct ObjectWorld {
    /// 仅角色的战场物件登记表携带当前等级的生命倍率和从属对象倍率。
    pub(crate) owner_hp_scaling: Option<(f32, f32)>,
    /// 已从场景注销、尚有本地练习命中在途的原实例。不再更新、绘制或参与判交。
    pub(crate) retired_contacts: Vec<PassiveObject>,
    /// 枪口贴墙时，4FA610 已先于 +288 发射。只保存本轮已移出场景的直线弹创建参数。
    pub(crate) retired_shots: Vec<(dnf_protocol::peer::PassiveObjectPacket, Option<usize>)>,
    /// 4A9950、4A9960 的创建范围，独立房间间不共享。
    creating_equipment: bool,
    emp_debris: Vec<at_spitfire_emp::Debris>,
    /// FE8208 的交替震屏位由同一场景的玩家及 APC 共享，独立房间和回放各用自己的实例。
    shower_shake:Option<Arc<std::sync::atomic::AtomicBool>>,
    /// 51C2F0 的世界 +12C 清零后停止新的落雪，场内已有的预警仍按原时钟推进。
    pub map_cleared: bool,
    /// 6D1534 在原物件注销后扫描场内被动对象。创建者保留位置和效果直到战斗层汇合各角色物件。
    pub(crate) erasers: Vec<EraserRemoval>,
    backbone: backbone::Room,
    pub(crate) plant_targets: Arc<[breakable::plants::Target]>,
    map_device_children: Vec<map_child::Child>,
    /// 通知 29 的原房间种子，与 94464D 的每击种子分开。
    pub map_random_seed: u32,
    vine_audio: Vec<Identity>,
    creation_limits:Option<(Key,Arc<[i32]>)>,
    source_creations:source_creation::Sources,
    doll_declarations:Vec<doll::Declaration>,
    doll_ready:Vec<dnf_protocol::peer::SummonPacket>,
    /// 观察席按实际通过 16h 工厂的档位登记 23039、23038，无人偶的伪造爆炸不能通过。
    pub(crate) doll_explosions:[std::cell::Cell<u32>;2],
    /// 738170 的一次施法只允许创建一批召唤阵，随房间物件表销毁。
    pub(crate) casillas_command: Option<[i32;4]>,
    pub(crate) skill_circle: Option<crate::character::equipment_effects::summon::SkillCircle>,
    native_targets: Arc<[NativeTarget]>,
    native_target_commands: Vec<(Candidate, NativeTargetCommand)>,
    native_monster: Option<native_rtti::Creator>,
    pub(crate) native_children: Vec<sunken::Creation>,
    pub(crate) jol_explosions: Vec<launch_jol::Explosion>,
    native_summons: native_summon::Sources,
    pub(crate) owner_attack: Option<crate::combat::character_damage::InheritedAttack>,
    /// 仅保存仍有待处理创建请求的已移除父对象。键是世界内完整实例号，不复用 15 的低十六位。
    pending_sources: std::collections::HashMap<u32, lifecycle::CreationSource>,
    pub(crate) warning_shots: Vec<warning::Warning>,
    /// 记录本房已核验的光系运动参数。复制包与原物件注销可能来自不同席位。
    light_motions: Vec<reflection::ProjectileSnapshot>,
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
    /// A4ADD0 本轮选敌与怪物生命条共用的场景基准 HP。
    pub(crate) reference_hp: Option<i32>,
    /// 680F10 当前视口投影只参与纵向重复层的裁剪。
    pub(crate) screen_origin_y: Option<i32>,
    /// 114F90C 场景这一帧的效果档，独立推进的物件没有场景时沿用上次档位。
    pub(crate) effect_grade: Option<usize>,
    /// 7A6F80 的 +51C 选敌门与 +308 受击门分开。无伪装目标时无需分配快照。
    pub(crate) camouflaged_targets: Option<Arc<[Key]>>,
    /// 51DB91 在控制席和观察席分别解除角色共享命中表中的离场身份。
    owner_hit_table: fighter::OwnerHitTable,
    scene: WorldScene,
    /// 共享活动对象表中应排到末尾的直接来源，仅在生成 OBJ 快照时展开。
    source_last: Option<Key>,
    owner: Option<Identity>,
    pub(crate) remote: bool,
    messages: Vec<PeerMessage>,
    pub directed: Vec<(Candidate, Candidate, Command)>,
    /// 4ADB1E 的短末动作可能在 16 到达前结束，保留该房已移除来源的原声明与坐标。
    pub(crate) last_sources: Vec<(Candidate, Arc<ObjectDefinition>, ActionTarget)>,
    expected_children: Vec<(Identity, crate::action::Create)>,
    /// 通知 32 只授权当前房间该角色的一次复活冲击波，切换房间随对象表一起释放。
    pub(crate) awaiting_revival_blast: bool,
    expected_removals: Vec<lifecycle::RemovalChild>,
    /// 6B7000 销毁产生后继的对象号，发 15 之前必须先让接收端登记对应的 17。
    pub(crate) removal_parents: Vec<Identity>,
    contact_children: Vec<contact_creation::ContactChild>,
    body_children: Vec<contact_creation::BodyChild>,
    /// 69B030 需要先广播触发它的命中，独立于运动碰撞产生的普通 15h。
    pub(crate) contact_messages: Vec<PeerMessage>,
    released_vines: Vec<VineBinding>,
    /// 550997 本轮从旧图选出的随行实例及其安置方式，按本地实例号索引。
    room_followers: std::collections::BTreeMap<u32, room_follow::RoomFollow>,
    /// 只登记本机已经发出创建的对象，远端接收和删除绝不回送。
    pub(crate) published: std::collections::BTreeSet<[u16; 2]>,
    /// 单帧临时表，按世界复用排序缓冲，保持 17 按原登记号顺序发出。
    pub(crate) live_peer_ids: Vec<Identity>,
    inactive: BTreeMap<Identity, inactive::Inactive>,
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
    /// 6DB380、703D2B 只枚举 +198 指向指定来源的在场技能物件，避免为一次计数重建 ACT 判定资料。
    pub(crate) fn owned_skill_objects(&self, index:u32, owner:Option<Identity>) -> impl Iterator<Item=&PassiveObject> {
        let master=owner.map(Key::Character);
        self.instances.iter().filter(move |o| !o.dead && o.definition.index==index && o.getParent()==master)
    }

    /// 换房时物件不会逐个走销毁事件。只把旧物件的停声命令留在新房首次收音之前。
    pub(crate) fn reset_for_room(&mut self) {
        self.view_shake = None;
        let mut previous = std::mem::take(self);
        self.creation_limits=previous.creation_limits.take();
        self.owner_hp_scaling = previous.owner_hp_scaling;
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
        if id[0]!=dnf_protocol::peer::MAP_OBJECT_NETWORK {return None;}
        let o = self.instances.iter().find(|o| o.dead && o.peer_id.is_some_and(|parent|parent[1]==id[1]) && o.definition.last_action.is_some())?;
        let mut me=o.candidate();me.network=Some(id);
        Some((me, o.definition.last_action.as_deref()?))
    }
    /// 4ADA00 在移除回调内同步登记末动作；网络下一条行为可早于本端下一次物理更新。
    pub(crate) fn realize_last_action(&mut self,id:Identity,now:i32)->Result<bool> {
        if id[0]!=dnf_protocol::peer::MAP_OBJECT_NETWORK {return Ok(false);}
        let Some(index)=self.instances.iter().position(|o|o.dead && o.peer_id.is_some_and(|parent|parent[1]==id[1]) && o.definition.last_action.is_some()) else {return Ok(false)};
        let mut source=self.instances.remove(index);
        let last=source.definition.last_action.clone().unwrap();
        if let Some(saved) = source.creation_source() {
            self.pending_sources.insert(source.id, saved);
        }
        self.messages.append(&mut source.messages);self.outputs.append(&mut source.outputs);
        self.spawn_last_action(last,source.position(),source.motion.right,Some(id),source.creation_controller.or(source.peer_id),now)?;
        Ok(true)
    }

    /// 普通帧和网络移除回调共用同一末动作创建器，复用来源UID并保留固定登记顺序。
    fn spawn_last_action(&mut self,last:Arc<ObjectDefinition>,position:[i32;3],right:bool,source:Option<Identity>,controller:Option<Identity>,now:i32)->Result<()> {
        if let Some([network,uid])=source {
            self.create_stationary(last.clone(),position,right,0,now,(network,Some(uid)))?;
            let actor=self.instances.last_mut().context("missing MAP last action")?;
            actor.creation_controller=controller;
            for (_,_,_,command) in &mut actor.outputs {
                if let Command::Create(request)=command {request.controller=controller;}
            }
            self.last_sources.push((actor.candidate(),last,ActionTarget::Stand));
        }else {
            self.create(last,position.map(|n|n as f32),right,now)?;
        }
        // 4ADB1E登记时已经执行零帧；其中ME行为也必须交公共定向分派，不能直接漏入绘制输出。
        self.resolve_directed(now)?;
        self.collect_outputs();
        Ok(())
    }

    /// 末动作只持有房间当前的候选快照，已死的父对象不再参与 WHICH 检查。
    pub(crate) fn install_last_scene(&mut self, owner:Identity, scene:Arc<[Candidate]>) {
        self.owner = Some(owner);
        self.source_last = None;
        self.scene = scene.into();
    }
    /// 怪物 ACT 的目标检查与物件触发器读取同一帧的场景，避免重新收集所有对象。
    pub(crate) fn action_scene(&self) -> &[crate::action::Candidate] {
        &self.scene
    }
    /// 已发出的普通攻击保留原受击资格，只有查询 +51C 的选敌入口排除这些对象。
    pub(crate) fn target_camouflaged(&self,key:Key)->bool{
        self.camouflaged_targets.as_ref().is_some_and(|ids|ids.contains(&key))
    }
    /// 4AAF80 在创建当帧读取 AI 当前目标；仅目标实际变化时复制共享快照，避免逐帧重扫并复制场景。
    pub(crate) fn update_ai_target(&mut self,key:Key,target:Option<Key>) {
        if let Some(index)=self.scene.iter().position(|c|c.key==key)
            && self.scene[index].ai_target!=target {
            if self.scene.retired.is_some() {
                self.scene = Arc::<[Candidate]>::from(&*self.scene).into();
            }
            Arc::make_mut(&mut self.scene.actors)[index].ai_target=target;
        }
    }
    /// 活动怪物共用剔除 OBJ 的房间表，创建物件时仍按原顺序把直接来源放在其他活动对象之后。
    pub(crate) fn share_monster_source(&mut self, key: Key, actors: Arc<[Candidate]>) {
        self.scene = actors.into();
        self.source_last = Some(key);
    }

    /// 只接收已剔除 OBJ 的共享表，注销后仍按原来源身份构造物件快照。
    pub(crate) fn share_retired_source(&mut self, me: Candidate, actors: Arc<[Candidate]>) {
        self.source_last = None;
        self.scene = WorldScene { actors, retired: Some((me, Default::default())) };
    }

    /// 4AC169 沿直接来源读取等级。仅更新怪物自己的场景，不重写换主前已发射物件的控制标志。
    pub(crate) fn install_monster_source(&mut self, me: Candidate, scene:&[Candidate]) {
        self.source_last = None;
        let mut actors = Vec::with_capacity(scene.len() + 1);
        // AFE35E → AED095 允许怪物生成的物件转发行为给 MAP 行和角色创建的物件。
        // 独立表的本地序号都可能从零开始，角色保留所属身份，无主 MAP 行以网络身份区分。
        let sends = self.instances.iter().any(|o| !o.dead
            && o.definition.program_at(o.action).is_some_and(|p| {
                p.declarations().any(|c| matches!(c, Command::SendBehavior(_)))
            }));
        actors.extend(scene.iter().copied().filter_map(|mut c| {
            if c.key == me.key { return None; }
            if let Key::Passive(owner, local) = c.key {
                let id = c.network?;
                if !sends || !c.alive {
                    return None;
                }
                if id[0] == dnf_protocol::peer::MAP_OBJECT_NETWORK {
                    c.key = Key::Passive(Some(id), local);
                } else if !matches!(owner, Some([0x111, _])) {
                    return None;
                }
            }
            Some(c)
        }));
        actors.push(me);
        self.scene = Arc::<[Candidate]>::from(actors).into();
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
    /// 46C050、4AA971 在进入装备效果时设置来源。失败和嵌套创建都须恢复上一层。
    fn with_equipment_source<T>(&mut self, create: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let previous = std::mem::replace(&mut self.creating_equipment, true);
        let result = create(self);
        self.creating_equipment = previous;
        result
    }

    /// 4FA435 取当前装备回调标志。同一 OBJ 也可能由技能创建，不能用编号判断来源。
    pub fn create_equipment_stationary(
        &mut self,
        definition: Arc<ObjectDefinition>,
        position: [i32; 3],
        right: bool,
        level: i32,
        now: i32,
        binding: Option<(u16, Option<u16>)>,
    ) -> Result<u32> {
        self.with_equipment_source(|world| match binding {
            Some(net) => world.create_stationary(definition, position, right, level, now, net),
            None => world.create_at_level(definition, position.map(|v| v as f32), right, now, level),
        })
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
            return self.with_equipment_source(|w| w.warning(archive, origin, target, right, effect, now));
        }
        if effect.particle.is_empty() {
            self.create_equipment_stationary(
                ObjectDefinition::load(archive, effect.index)?.into(),
                target,
                right,
                effect.level,
                now,
                None,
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
            && !self.inactive.values().any(|row| row.local_id() == first as u16)
            && !self.instances.iter().any(|o| {
                o.id as u16 == first as u16
                    || (!self.remote && o.peer_id.is_some_and(|id| id[1] == first as u16))
            }) {
            first
        } else {
            let mut occupied = self.reserved_summons.clone();
            occupied.extend(&self.summon_ids);
            occupied.extend(self.inactive.values().map(inactive::Inactive::local_id));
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
        crate::global::projectile::AddObject(self,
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
            .map(|clip| CreateAnimation(clip, now))
            .transpose()?;
        let pending_frames = animation
            .as_mut()
            .map(|v| ProcAnimation(v, now))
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
            self.source_creations.reset(id);
        }
        // 4AA360 只读取直接父对象。换装后出生的二级对象仍取其父 OBJ 的旧值。
        let parent = match master {
            Some(Key::Passive(owner, id)) if owner == self.owner =>
                self.instances.iter().find(|p| p.id == id),
            _ => None,
        };
        let saved = match master {
            Some(Key::Passive(owner, id)) if owner == self.owner && parent.is_none() =>
                self.pending_sources.get(&id),
            _ => None,
        };
        let map_source_level = parent.and_then(|p| p.map_source_level)
            .or_else(|| saved.and_then(|s| s.map_level));
        let inherited_attack = match master {
            Some(Key::Character(id)) if Some(id) == self.owner => self.owner_attack,
            _ => parent.and_then(|p| p.inherited_attack).or_else(|| saved.and_then(|s| s.attack)),
        };
        // 4AC169 默认一级。能读取直接父对象时避免再次遍历全场。
        let source_level = inherited_attack.map(|a| i32::from(a.level))
            .or_else(|| parent.map(|p| p.source_level))
            .or(map_source_level)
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
            hold_targets:self.hold_targets.clone(),
            native_targets: self.native_targets.clone(),
            native_physics: None,
            cloud: None,
            meteor: None,
            status_aura: None,
            fireball: Default::default(),
            bubble: None,
            steam: None,
            native_target_commands: Vec::new(),
            native_hits: Vec::new(),
            single_contact: None,
            multiple_contacts: None,
            class_updates: false,
            mechanic_air: None,
            native_monster: self.native_monster,
            sunken: None,
            overgrowth: None,
            temporary: None,
            native_children: Vec::new(),
            inherited_attack,
            source_level,
            // 怪物自己的物件表也使用 Passive(None, id)。跨表的直接地图来源由 15h 父身份确认。
            map_source_level,
            warning: None,
            falling: None,
            ice_wave: None,
            snow_emitted: false,
            vine_targets: Vec::new(),
            column: None,
            pending_flash:None,
            flash_check_view: true,
            motion_sound_group: None,
            sound_offset_x: 0,
            motion_emitters:Vec::new(),
            class_emitted: false,
            rune: None,
            drop_bomb_child_received: false,
            field_fired:false,
            head_impacts: 0,
            rebound_origin: None,
            independent: false,
            creature: None,
            creature_motion:None,
            ice_pillar: None,
            wave_area: None,
            eye: None,
            bronze: None,
            cage: None,
            leg: None,
            mirror: None,
            bead: None,
            hit_pause: None,
            native_hit_pause:None,
            scene_effects: Vec::new(),
            contact_effects: Vec::new(),
            contact_created: false,
            jol:None, jol_contact:None,
            crusader_attack: None,
            apocalypse: None,
            shadow: None,
            hurricane: None,
            will_driver: None,
            khazan:None,
            rasa:None,
            tombstone_dug: false,
            kalla: None,
            rock_hit: false,
            oil: explosive_oil::State::from_parent(parent),
            last_class_reset: now,
            queued_contacts: Default::default(),
            visual_index: 0,
            next_visual: None,
            hit_reset: None,
            sword_rain: None,
            king_beams: None,
            vane: None,
            vehicle_emitter:None,
            origin_height: 0,
            scene: self.snapshot(),
            owner: self.owner,
            remote: self.remote,
            separate_control: None,
            append_hits: Vec::new(),
            pending_append_removal: false,
            pending_behaviors: Vec::new(),
            master,
            equipment_source: self.creating_equipment,
            hit_target: None,
            peer_contact_ms: None,
            speech: None,
            pending_contact: false,
            pending_move_collision: false,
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
            creation_controller:None,
            mage_reaction:None,
            fixed_damage_scale:1.,
            mage_flame:None,
            mage_device:None,
            mage_storm:None,
            mage_potion:None,
            mage_shower:None,
            mage_halloween:None,
            mage_enhanced:None,
            mage_chaser:None,
            mage_chaser_explosion:None,
            mage_projectile:None,
            black_hole:None,
            decoy:None,
            source_children:Vec::new(),
            creation: None,
            emitted_before_state: None,
            particle_creation: None,
            particle_batch: None,
            stationary_creation: None,
            satellite: None,
            ancient_trigger: None,
            sub_weapon: None,
            pending_source_parameters:None,
            gunhawk:None,
            launcher_bomb:None,
            doll:None,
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
            gunner_area: false,
            desperado: false,
            sudden_death: None,
            gunner_rotation:None,
            gunner_headshot:None,
            gunner_ammo:None,
            piercing_trail: None,
            reinforcement_hits: None,
            gunner_arrow:None,
            piercing_power: definition.document.piercing_power,
            // 6BCA70安装OBJ后清+538，普通对象仍取4AD85A装入的脚本默认值。
            vanish_on_collision: !matches!(definition.class,factory::Class::SnowFall)
                && definition.document.vanish_on_collision.unwrap_or(true),
            width: definition.document.width,
            floating_height: definition.document.floating_height.unwrap_or_default(),
            pass_type: crate::world::PassType::initial(definition.index, &definition.document)
                .map(str::to_owned),
            passage: crate::world::ObjectPassList::for_object(definition.index),
            // 4AD9CE 先装 OBJ 队伍，944E75 → 4AA383 再从直接父对象复制。地图物件没有这次覆盖。
            team: if let Some(key) = master {
                parent.and_then(|p| p.team)
                    .or_else(|| saved.and_then(|s| s.team))
                    .or_else(|| self.scene.iter().find(|c| c.key == key)?.team)
            } else {
                definition.document.team.filter(|&team| team != -1)
                    .or_else(|| definition.document.trap.then_some(200))
            },
            tracking: None,
            particle_axis: None,
            indexes_created: false,
            frame_sound_played: false,
            homing: definition
                .document
                .homing
                .as_ref()
                .is_some_and(|h| h.enabled),
            destroying: false,
            removal: Default::default(),
            awaiting_removal: false,
            pending_impact: false,
            notified_contacts: None,
            attached: Vec::new(),
            attachment_frame: None,
            vars: BTreeMap::new(),
            random: SeededRandom {
                seed: INITIAL_GLOBAL_RANDOM_SEED.wrapping_add(self.next),
            },
            attack: a
                .program
                .as_ref()
                .and_then(|p| p.default_attack.as_ref())
                .and_then(|key| a.attacks.get(key))
                .or_else(|| definition.getDefaultAttackInfo())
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
            direct_contacts: None,
            emp_links: None,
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
        object.start_status_aura()?;
        object.start_explosive_oil(now)?;
        object.start_map_attachments(now)?;
        self.backbone.active |= matches!(object.definition.index, 1027 | 1032)
            && !object.definition.map_fallback;
        object.start_rock_trigger(&self.instances, now);
        object.sound("[after object create]", None);
        let (parent, alive) = object.master_position(object.position(), true);
        object.update(now, parent, alive)?;
        object.class_updates = true;
        if object.particle.is_some() && object.wisp_light_source() {
            self.register_light_motion(&object,now)?;
        }
        self.instances.push(object);
        // 51F090登记新对象后才派发+164；+168的移除通知不与此合并。
        let added=self.instances.last().expect("registered passive object").candidate();
        for watcher in &mut self.instances {watcher.darksteel_added(added,now)?;}
        Ok(self.next)
    }
    /// 收取创建或命中回调产生的命令，无须再推进一次物理或触发器。
    pub(crate) fn collect_outputs(&mut self) {
        for object in &mut self.instances {
            self.effects.append(&mut object.contact_effects);
            // 从角色物品直接创建的投掷物已在 4A5DD0 排入 17h，不能在 publish_removals 再投递一次。
            if let Some(id) = object.peer_id
                && (object.disarmed()
                    || object.dead && matches!(object.master, Some(Key::Character(_)))
                        && object.messages.iter().any(|m| m.opcode == dnf_protocol::peer::DESTROY_OBJECT))
            {
                self.published.remove(&id);
            }
            if let factory::Class::CNToyEraser(clips)=&object.definition.class
                && object.dead && std::mem::take(&mut object.class_emitted)
            {
                self.erasers.push(EraserRemoval {
                    position: object.position(), right: object.motion.right, team: object.team,
                    radius: object.definition.document.int_data[0], clips: clips.clone(),
                    remote_network: object.peer_id.filter(|_| object.remote).map(|id| id[0]),
                    triggered: false,
                });
            }
            object.native_targets = self.native_targets.clone();
            object.native_monster = self.native_monster;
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
            // 6B7584 先停声，6B7590 → 4A5DD0(0) 仅由创建席发出 17h。观察席保留身份等包。
            if !object.native_controls() {
                self.outputs.push((owner, object.position(), object.motion.right, Command::StopSound));
                return object.finish_projectile();
            }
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
    /// 6052C0 注销时由控制席生成爆炸；相邻爆裂种子分别经过自己的注销，不递归进入场景更新。
    fn explode_seeds(&mut self,mut pending:Vec<u32>)->Result<()> {
        while let Some(id)=pending.pop() {
            let Some(seed)=self.instances.iter_mut().find(|o|o.id==id) else {continue};
            let factory::Class::DendroidSeed(Some(child))=&seed.definition.class else {continue};
            let [x,y,z]=seed.position();
            if let Some(Key::Monster(owner))=seed.master && !seed.remote {
                self.landed.push((owner,child.clone(),0,[x,y,z.max(0)],None));
            }
            for other in &mut self.instances {
                if other.dead || other.remote || other.definition.index!=30031 {continue}
                let [a,b,c]=other.position();
                if (z-c).abs()<50 && crate::global::motion::GetDistanceObject([x,y,0],[a,b,0], false)<50 {
                    other.destroy()?;
                    pending.push(other.id);
                }
            }
        }
        Ok(())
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
        // 51DE10 在本轮所有收件之后才让 17h 标记的弹体退出场景。
        for o in &mut self.instances {
            if o.removal == removal::Removal::Inactive {
                o.destroy_with_request(false)?;
            }
        }
        for (_, animation, _) in &mut self.map_animations {
            ProcAnimation(&mut animation.clock, now)?;
        }
        self.map_animations.retain(|(_, a, _)| !IsEnd(&a.clock));
        for effect in &mut self.effects {
            if effect.follow_offset.is_some() {
                let base=match effect.follow_target {
                    Some(id)=>self.scene.iter().find(|o|o.network==Some(id) && o.alive).map(|o|o.position),
                    None=>Some(parent),
                };
                effect.advance_follow(base);
            }
            if effect.next_motion.is_some() {
                effect.advance_motion(now, &mut self.outputs)?;
            }
            effect.advance(now)?;
            // 698B0E → 4D9A80 查无图主体的已过时长，暂停期间不应按墙上时钟播出尾音。
            if let Some((delay,sound))=effect.delayed_sound && effect.animation.frame_start_ms.saturating_add(effect.animation.frame_elapsed_ms())>=delay {
                self.outputs.push((0,effect.position,effect.right,Command::Sound(sound.into())));
                effect.delayed_sound=None;
            }
        }
        self.effects.retain(|e| !IsEnd(&e.animation));
        let mut dolls=Vec::new();
        let mut warnings = Vec::new();
        let mut impacts = Vec::new();
        let mut bombs = Vec::new();
        let mut has_priest_fields=false;
        let mut has_cannon=false;
        let mut has_wall=false;
        let mut g0_children = Vec::new();
        let mut has_emp=false;
        if !self.emp_debris.is_empty() {self.advance_emp_debris(now)?;}
        let mut mage_explosions = Vec::new();
        let mut flash_explosions = Vec::new();
        let mut frost_explosions = Vec::new();
        let mut bullet_explosions = Vec::new();
        let mut removed_seeds = Vec::new();
        let mut device_children = Vec::new();
        // 仅有附层或末动作输出时仍推进其生命周期，避免给空实例表复制全房候选及触发器。
        let context = (!self.instances.is_empty()).then(|| (self.snapshot(), self.trigger_scene()));
        for object in &mut self.instances {
            let (scene, triggers) = context.as_ref().unwrap();
            has_emp |= object.additional.emp.is_some();
            has_cannon |= object.definition.index==22238;
            has_wall |= object.definition.index == u32::from(crate::jobs::mage::ICE_WALL)
                || object.definition.index == u32::from(Self::ICE_WALL_PIECE);
            self.effects.append(&mut object.contact_effects);
            object.hold_targets=self.hold_targets.clone();
            if let Some(h)=&mut object.hurricane {h.reference_hp=self.reference_hp;}
            object.state.flags.room = triggers.clone();
            object.scene = scene.clone();
            object.flush_behaviors(now)?;
            object.bend_grass(now, &self.bodies)?;
            object.advance_trap(now)?;
            let (pos, live) = object.master_position(parent, alive);
            for effect in &mut object.scene_effects {
                effect.advance_follow(live.then_some(pos));
            }
            if !object.dead && object.khazan.is_some() {
                object.initialize_field(source.as_mut())?;
            }
            if !object.dead {object.advance_status_aura(now);}
            if let (Some(grade), Some(flight)) = (self.effect_grade, &mut object.gunhawk) {
                flight.quality = grade;
            }
            object.update_on_map(now, pos, live, map, &self.bodies, &mut self.effects)?;
            if !object.dead && object.ancient_trigger.is_some() { object.advance_ancient(now, live)?; }
            if !object.dead && matches!(object.definition.class, factory::Class::SweepingLegOfLotus(_))
                && let Some(map) = map
            {
                object.advance_sweeping_leg(now, pos[1], map.columns() as i32 * 16)?;
            }
            if object.dead && matches!(object.definition.class,factory::Class::DendroidSeed(Some(_))) {
                removed_seeds.push(object.id);
            }
            if !object.dead && object.stage.native.trigger.is_some() && let Some(map) = map {
                object.advance_rock_trigger(now, map, &self.bodies, &mut device_children)?;
            }
            if !object.dead && object.plant_device() {
                object.advance_plant(now, &self.plant_targets, &mut device_children)?;
            }
            if !object.dead && matches!(object.definition.class, factory::Class::Mine(None, ..)) {
                object.advance_pressure_mine(&mut device_children)?;
            }
            if !object.dead && (object.is_skeleton_head() || object.is_kagel_bomb()) {
                object.rebound_origin=map.map(|map|object.rebound_origin(map,&self.bodies));
            }
            if let Some(declaration)=object.advance_doll()? {dolls.push(declaration);}
            if !object.dead && let Some(mut laser) = object.satellite.take() {
                laser.set_view(self.screen_origin_y);
                let shake = laser.advance(object, now, self.reference_hp, &mut self.effects);
                object.satellite = Some(laser);
                if let Some(s) = shake? {
                    self.view_shake = Some((object.position(), s));
                }
            }
            if !object.dead && object.launcher_bomb.is_some() && object.hit_pause.is_none() {
                object.advance_launcher_bomb(now,source.as_mut())?;
            }
            if !object.dead && object.mage_potion.is_some() {object.advance_potion(now,source.as_mut())?;}
            if !object.dead && object.animation.as_ref().is_some_and(|a| IsEnd(a)) {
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
            if !object.dead && object.crusader_attack.is_some() {
                if let Some(shake) = object.advance_crusader_attack(now, live, &self.bodies, map)? {
                    self.view_shake = Some((object.position(), shake));
                }
            }
            if !object.dead && object.apocalypse.is_some() {
                if let Some(shake) = object.advance_apocalypse(now, &mut self.effects)? {
                    self.view_shake = Some((object.position(), shake));
                }
            }
            if !object.dead && object.additional.priest_field.is_some() {
                has_priest_fields=true;
                object.advance_priest(now,pos,live,self.reference_hp)?;
            }
            if !object.dead && object.additional.baekho_orb.is_some() {object.advance_baekho_orb(now);}
            if !object.dead && object.additional.priest_magic.is_some() {
                object.update_priest_magic(now)?;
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
                        dnf_protocol::peer::ObjectDirection::Neutral,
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
            if !object.dead && !object.awaiting_removal {
                object.update_class(now, &mut self.effects,map,&self.bodies,source.as_ref())?;
                if object.definition.index == u32::from(at_mechanic::BODY) { object.collect_g0_children(&mut g0_children); }
                if object.mage_shower.is_some() {object.advance_shower(now,self.shower_shake.as_deref())?;}
                if object.mage_projectile.is_some() {
                    object.advance_elemental_projectile(now,pos,&mut self.effects)?;
                }
                object.animation_sounds();
            }
            if object.additional.mine.is_some() && let Some(blast)=object.flash_explosion(false) {
                object.additional.mine.as_mut().unwrap().published=true;
                flash_explosions.push(blast);
            }
            if let Some(blast)=object.take_flame_terrain() {bullet_explosions.push(blast);}
            if let Some(blast)=object.take_frost_explosion() {frost_explosions.push(blast);}
            if let Some(child)=object.take_jol_explosion() {
                if child.mage {
                    mage_explosions.push(child);
                } else {
                    self.jol_explosions.push(child);
                }
            }
            self.native_children.append(&mut object.native_children);
            if !object.dead
                && object.animation.as_ref().is_some_and(|clock| IsEnd(clock))
                && !(object.remote && object.peer_id.is_some())
                && let Some(warning) = object.warning.take()
            {
                if object.separate_control == Some(true) {
                    self.warning_shots.push(warning);
                } else {
                    warnings.push((warning, object.equipment_source));
                }
                object.destroy()?;
            }
            // 6CB7F0 的 ETC 0 结束后，角色和 APC 在自己的对象表投放爆炸，先交付 15h 再收取 17h。
            if object.native_controls() && let Some(child) = RemovalChild::character_bomb(object, true) {
                bombs.push(child);
                object.finish_followup()?;
            }
            // 629A60 的火弹登记在机关控制席的物件表。6B95A9 使用弹体本身作父对象，和怪物投射共用落地判据。
            if object.map_source_level.is_some() && object.native_controls()
                && matches!(object.definition.class, factory::Class::CNFireMissile(..))
                && let Some((definition, level)) = object.followup(true)
            {
                let (_, direction) = object.followup_source(None, object.local_identity());
                impacts.push((definition, object.position(), level, object.peer_id, object.candidate().key, direction));
                object.finish_followup()?;
            } else if !object.dead && let Some(spark) = object.falling_stone_impact()? {
                let [x, y, _] = object.position();
                impacts.push((spark, [x, y, 0], 0, object.peer_id, object.candidate().key,
                    object.motion.right.into()));
            } else if !object.dead && let Some(definition) = object.advance_falling(now)? {
                let [x, y, _] = object.position();
                impacts.push((
                    definition,
                    [x, y, 0],
                    object.impact_level(),
                    object.peer_id,
                    object.candidate().key,
                    dnf_protocol::peer::ObjectDirection::Neutral,
                ));
            }
        }
        for child in bombs {
            crate::global::projectile::SendCreatePassiveObjectPacketFromPassive(self, child, now)?;
        }
        if has_priest_fields {self.flush_priest_fields(now)?;}
        if has_wall {self.update_wall_children(now)?;}
        if has_emp {self.finish_emp_step(now)?;}
        if has_cannon {self.advance_cannon(now)?;}
        self.spawn_flash_explosions(flash_explosions,now)?;
        for blast in bullet_explosions {
            if let Some(message)=self.create_flame(blast,now)? {self.messages.push(message);}
        }
        for blast in frost_explosions {
            if let Some(msg)=self.publish_frost_explosion(blast,now)? {self.messages.push(msg);}
        }
        if !removed_seeds.is_empty() { self.explode_seeds(removed_seeds)?; }
        for declaration in dolls {self.collect_doll(declaration);}
        // 6BBD66 先创建，6BBD8B 后回收。接收方在 17 到来之前仍可据父对象核验。
        for (definition, pos, level, network, master, direction) in impacts {
            if let Some(parent) = network {
                crate::global::projectile::SendCreatePassiveObjectPacketFromPassivePos(self,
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
        for child in mage_explosions {
            self.create_mage_explosion(child, now)?;
        }
        self.create_device_children(device_children, now)?;
        for child in g0_children { child.spawn(self, now, true)?; }
        self.create_source_children(now)?;
        self.create_meteor_children(now)?;
        self.create_overgrowth_hits(now)?;
        self.create_cloud_warnings(now)?;
        self.advance_bones(now, map)?;
        self.snow_children(now)?;
        self.resolve_directed(now)?;
        self.retire_objects(now, warnings)
    }
}

#[cfg(test)]
#[path = "passive_object/layers_test.rs"]
mod members_test;
