//! 活动角色持有的真实主体时间轴与当前攻击资料；绘制、动作完成和碰撞读取同一实例。
use crate::global::animation::{
    AnimationSetPause, CreateAnimation, GetAnimationFrameIndex, GetFrameStartTime, IsEnd,
    ProcAnimation, Rewind, SetAnimationCurrentTimeByFrame, SetAnimationFrameIndex,
    SetfRotateAngle,
};
use super::{action_entry::ActionMotion, lifecycle::MotionSnapshot};
use crate::{
    animation::{AnimationClip, AnimationFrame, CNRDAnimation},
    attack::AttackInfo,
    combat::hit_history::HitHistory,
    passive_object::visibility::{BodySize, FrameBounds},
};
use anyhow::{Context, Result};
use dnf_pvf::{
    Archive,
    ani::Animation,
    character::{Document, Paths, resolve_path},
};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BodyMotion {
    pub action: ActionMotion,
    /// 原本表内段号，不能把技能编号或另一张 ATK 表的下标填入这里。
    pub index: usize,
}

#[cfg(test)]
mod native_extent_tests {
    use super::*;

    /// 将原 CPU 夹具的帧框逐项装入正式动画结构，不由被测最大值反推期待数据。
    fn clip(frames:&serde_json::Value)->AnimationClip {
        AnimationClip {looping:false,frames:frames.as_array().unwrap().iter().map(|boxes|AnimationFrame {
            image_rate_x:None,flip_override:None,delay_ms:10,loop_target:None,loop_repetitions:0,flag:None,shadow:None,sound:None,damage_type:None,
            attack_boxes:boxes.as_array().unwrap().iter().map(|bounds|std::array::from_fn(|i|bounds[i].as_i64().unwrap() as i32)).collect(),
            damage_boxes:Vec::new(),
        }).collect()}
    }

    /// 拔击换向先移除旧框、再安装新框。主体的受击框始终只缩放一次。
    #[test]
    fn gunner_launcher_scaled_draw() -> Result<()> {
        let a = Archive::open(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"), &Default::default())?;
        let (path, _) = Document::for_job(&a, 2)?;
        let mut motions = CharacterMotionPlayer::load(&a, &path, 0)?;
        let motion = motions.load_extra(&a, 17, 0)?;
        motions.setCurrentAnimation(Some(motion))?;
        let boxes = [vec![[8,-15,6,25,30,40]], vec![[16,-15,14,30,30,20]]];
        motions.replace_attack_boxes(2, &boxes)?;
        motions.current_mut().unwrap().set_action_size(Some(1.5));
        let scaled = motions.getCurrentAnimation().unwrap().1.clip.clone();
        motions.replace_attack_boxes(2, &[vec![], vec![]])?;
        motions.replace_attack_boxes(2, &boxes)?;
        for (before, after) in scaled.frames.iter().zip(&motions.getCurrentAnimation().unwrap().1.clip.frames) {
            assert_eq!(before.damage_boxes, after.damage_boxes);
            assert_eq!(before.attack_boxes, after.attack_boxes);
        }
        Ok(())
    }

    /// 原 24 组带超大非第五帧的记录，验证按武器层读取指定帧，空武器不误用主体范围。
    #[test]
    fn noirpera_mage_thrust_extent()->Result<()> {
        let a=Archive::open(concat!(env!("CARGO_MANIFEST_DIR"),"/../../dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
        let document:serde_json::Value=serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"),"/../../docs/pvf-script/evidence/noirpera-mage-native.json"))?)?;
        let mut motions=CharacterMotionPlayer::load(&a,"character/mage/mage.chr",0)?;
        motions.load_extra(&a,1,0)?;motions.load_extra(&a,29,0)?;
        for row in document["thrust_extent"].as_array().unwrap() {
            let key=BodyMotion {action:ActionMotion::Extra,index:if row["powder"].as_bool().unwrap(){29}else{1}};
            motions.bodies.get_mut(&key).unwrap().animation.clip=Arc::new(clip(&row["body"]));
            motions.weapon_bodies.clear();
            if row["weapon"].as_bool().unwrap() {
                motions.install_weapon_bodies(key,row["weapons"].as_array().unwrap().iter().map(|v|Arc::new(clip(v))).collect())?;
            }
            assert_eq!(motions.weapon_attack_extent(key,5,true),row["maximum"].as_i64().unwrap() as i32,"{row}");
        }
        Ok(())
    }
}
impl BodyMotion {
    /// CHR 与 LAY 使用同一个动作标签和表内下标，所有投掷组保留各自声明。
    pub fn declaration(self)->(&'static str,Option<usize>) {
        use ActionMotion::*;
        let tag=match self.action {
            Waiting=>"[waiting motion]",Rest=>"[rest motion]",Moving=>"[move motion]",GetItem=>"[getitem motion]",
            Buff=>"[buff motion]",Sitting=>"[sit motion]",Jump=>"[jump motion]",JumpAttack=>"[jumpattack motion]",
            Dash=>"[dash motion]",DashAttack=>"[dashattack motion]",NormalAttack=>"[attack motion]",
            Damage1=>"[damage motion 1]",Damage2=>"[damage motion 2]",DamageDown=>"[down motion]",Overturn=>"[overturn motion]",
            Extra=>"[etc motion]",ThrowPrepare=>match self.index {1=>"[throw motion 2-1]",2=>"[throw motion 3-1]",3=>"[throw motion 4-1]",_=>"[throw motion 1-1]"},
            ThrowRelease=>match self.index {1=>"[throw motion 2-2]",2=>"[throw motion 3-2]",3=>"[throw motion 4-2]",_=>"[throw motion 1-2]"},
        };
        (tag,matches!(self.action,NormalAttack|Extra).then_some(self.index))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AttackSelection {
    Normal(usize),
    Jump,
    Dash,
    Extra(usize),
}
#[derive(Debug)]
struct BodyInstance {
    path: String,
    animation: CNRDAnimation,
}
/// 临时替换只占用指定主体的一帧。动作已经切换时仍能准确撤销，保留其它帧和装备变化。
pub(crate) struct AttackBoxOverride {
    motion: BodyMotion,
    frame: usize,
    original: Vec<[i32; 6]>,
}
/// 每个角色分别持有实例，原声明可共享；切换主体选择本身不重置被选中的时间轴。
#[derive(Debug)]
pub struct CharacterMotionPlayer {
    /// 6EFAC8 取穿戴后实际皮肤的倒地末帧，装备附层不参与定位。
    pub down_width_left:Option<[i32;2]>,
    character_path: String,
    declaration: Document,
    bodies: BTreeMap<BodyMotion, BodyInstance>,
    /// ADE330 直接建立的主体及同步附层，与装备表索引分开登记。
    independent_layers: BTreeMap<BodyMotion, Vec<String>>,
    /// 职业虚函数对等待、行走、攻击等动作的替换，选择实例时查询。
    replacements: BTreeMap<BodyMotion, BodyMotion>,
    /// +394 待机主体首帧的测量结果。身体切换不沿用前一种外观的高度或发射范围。
    waiting_sizes: BTreeMap<BodyMotion, BodySize>,
    /// AD61F0 的实际主体图边。换动作、换帧不能沿用前一个姿势的边距。
    image_bounds: Option<(BodyMotion, usize, FrameBounds)>,
    selected: Option<BodyMotion>,
    /// 原 +49E/+4A0，运行时覆盖不修改帧声明，也不属于一次性防御响应。
    damage_type_override: Option<i16>,
    pub(super) equipment_super_armor: Option<i32>,
    appendage_armor_scale: f32,
    attack_resources: BTreeMap<AttackSelection, AttackInfo>,
    additional_bodies: BTreeMap<BodyMotion, Vec<Arc<AnimationClip>>>,
    weapon_bodies: BTreeMap<BodyMotion, Vec<Arc<AnimationClip>>>,
    /// +554 卸下的正式武器仍保留原编号及 ANI 缓存，恢复时直接复用。
    detached_weapon: bool,
    weapon_layers: BTreeMap<BodyMotion, Vec<usize>>,
    /// 779ABA 保存每个动作未经扩展的攻击框，避免反复学习或切换装备时累加。
    attack_extents: BTreeMap<BodyMotion, ([i32; 4], Arc<AnimationClip>)>,
    /// 登记需要读图的帧，值只保留本次装入武器的最大右边距。
    weapon_right: BTreeMap<(BodyMotion, usize), i32>,
    pub temporary_equipment:super::temporary_equipment::TemporaryEquipment,
    pub attack: AttackInfo,
    pub hit_history: HitHistory,
    pub(crate) sounds: Vec<String>,
}

impl super::runtime::CharacterRuntime {
    const WAITING_BODY: BodyMotion = BodyMotion { action: ActionMotion::Waiting, index: 0 };

    /// 7560A5、755F0B 用负一使原身高失效。
    const INVALID_OBJECT_HEIGHT: i32 = -1;

    /// A66 4086F0 设置高度。失效时在本次换装或变身内按 4CBDCB 的待机主体重新取值。
    /// 当前 CHR 已缓存首帧的测量值，粒子半宽与身高必须一起切换，绝不推进动画取帧。
    #[allow(non_snake_case)]
    pub(crate) fn setObjectHeight(&mut self, height: i32) {
        if height != Self::INVALID_OBJECT_HEIGHT {
            self.height = height;
            return;
        }
        let motions = &self.resources.motions;
        let key = motions.replacements.get(&Self::WAITING_BODY).copied().unwrap_or(Self::WAITING_BODY);
        if let Some(size) = motions.waiting_sizes.get(&key) {
            self.height = size.height;
            self.idle_half_width = size.idle_half_width;
        }
    }

    /// 换装刷新原待机主体时仍按当前映射选取身高。变身期间更新的原外观在解除时生效。
    pub fn install_waiting_bounds(&mut self, bounds: FrameBounds) {
        self.resources.motions.image_bounds = Some((Self::WAITING_BODY, 0, bounds));
        self.resources.motions.waiting_sizes.insert(Self::WAITING_BODY, BodySize {
            height: bounds.top,
            idle_half_width: Some(bounds.half_width()),
        });
        self.setObjectHeight(Self::INVALID_OBJECT_HEIGHT);
    }

    /// 7560A5、755F0B 清除 +15C 后重选待机主体，不回拨已经开始的收招动画。
    pub(crate) fn replace_bodies(&mut self, mappings: impl IntoIterator<Item = (BodyMotion, BodyMotion)>) {
        let motions = &mut self.resources.motions;
        if !motions.replacements.contains_key(&Self::WAITING_BODY) {
            motions.waiting_sizes.insert(Self::WAITING_BODY, BodySize {
                height: self.height,
                idle_half_width: self.idle_half_width,
            });
        }
        motions.replacements.clear();
        motions.replacements.extend(mappings);
        self.setObjectHeight(Self::INVALID_OBJECT_HEIGHT);
    }
}

impl CharacterMotionPlayer {
    /// 从所属职业 CHR 装入所需主体 ANI；不把鬼剑士三段普攻或跳跃帧写进公共装载器。
    pub fn load(archive: &Archive, character_path: &str, now_ms: i32) -> Result<Self> {
        let declaration = Document::parse(&archive.read(character_path)?)?;
        let mut bodies = BTreeMap::new();
        for (action, tag) in [
            (ActionMotion::Waiting, "[waiting motion]"),
            (ActionMotion::Rest, "[rest motion]"),
            (ActionMotion::Moving, "[move motion]"),
            (ActionMotion::GetItem, "[getitem motion]"),
            (ActionMotion::Buff, "[buff motion]"),
            (ActionMotion::Sitting, "[sit motion]"),
            (ActionMotion::Jump, "[jump motion]"),
            (ActionMotion::JumpAttack, "[jumpattack motion]"),
            (ActionMotion::Dash, "[dash motion]"),
            (ActionMotion::DashAttack, "[dashattack motion]"),
            (ActionMotion::NormalAttack, "[attack motion]"),
            (ActionMotion::Damage1, "[damage motion 1]"),
            (ActionMotion::Damage2, "[damage motion 2]"),
            (ActionMotion::DamageDown, "[down motion]"),
            (ActionMotion::Overturn, "[overturn motion]"),
        ] {
            let Some(paths) = declaration.motions.get(tag) else {
                continue;
            };
            let count = match paths {
                Paths::Single { .. } => 1,
                Paths::List { paths } => paths.len(),
            };
            for index in 0..count {
                let declaration_index = matches!(paths, Paths::List { .. }).then_some(index);
                let Some(declared) = declaration.motion(tag, declaration_index)? else {
                    continue;
                };
                let path =
                    resolve_path(character_path, declared)?.context("empty resolved body path")?;
                let source = Animation::parse(&archive.read(&path)?)?;
                let clip = Arc::new(AnimationClip::from_animation(&source)?);
                // 原 4EA990 各字段分别构造实例，即使路径相同也不能合并播放状态。
                bodies.insert(
                    BodyMotion { action, index },
                    BodyInstance {
                        path,
                        animation: CreateAnimation(clip, now_ms)?,
                    },
                );
            }
        }
        Ok(Self {
            down_width_left:None,
            character_path: character_path.into(),
            declaration,
            bodies,
            independent_layers: BTreeMap::new(),
            replacements: BTreeMap::new(),
            waiting_sizes: BTreeMap::new(),
            image_bounds: None,
            selected: None,
            damage_type_override: None,
            equipment_super_armor: None,
            appendage_armor_scale: 0.,
            attack_resources: BTreeMap::new(),
            additional_bodies: BTreeMap::new(),
            weapon_bodies: BTreeMap::new(),
            detached_weapon: false,
            weapon_layers: BTreeMap::new(),
            attack_extents: BTreeMap::new(),
            weapon_right: BTreeMap::new(),
            temporary_equipment:Default::default(),
            attack: AttackInfo::default(),
            hit_history: HitHistory::default(),
            sounds: Vec::new(),
        })
    }
    /// 6EFAEB 与怪物共用锚点投影，未装入末帧时不伪造图片尺寸。
    pub(crate) fn mount_offset(&self)->Option<i32> {
        self.down_width_left.map(super::grab::Grab::mount_offset)
    }
    /// 按职业入口引用的 etc motion 下标延迟建立主体，保留原空槽与编号。
    pub fn load_extra(
        &mut self,
        archive: &Archive,
        index: usize,
        now_ms: i32,
    ) -> Result<BodyMotion> {
        self.load_declared(
            archive,
            ActionMotion::Extra,
            index,
            "[etc motion]",
            Some(index),
            now_ms,
        )
    }
    /// 投掷动作在 CHR 中按独立标签声明，与额外动作共用资源缓存。
    pub(crate) fn load_declared(
        &mut self,
        archive: &Archive,
        action: ActionMotion,
        index: usize,
        tag: &str,
        slot: Option<usize>,
        now_ms: i32,
    ) -> Result<BodyMotion> {
        let key = BodyMotion { action, index };
        if let std::collections::btree_map::Entry::Vacant(entry) = self.bodies.entry(key) {
            let motion = self
                .declaration
                .motion(tag, slot)?
                .with_context(|| format!("missing motion {tag}"))?;
            let path = resolve_path(&self.character_path, motion)?.context("empty etc motion")?;
            let clip = AnimationClip::from_animation(&Animation::parse(&archive.read(&path)?)?)?;
            entry.insert(BodyInstance {
                path,
                animation: CreateAnimation(Arc::new(clip), now_ms)?,
            });
        }
        Ok(key)
    }
    /// 7460DE 等直接构造主体和附加 ANI。内部句柄排在全部 CHR 声明之后，不占脚本空槽。
    pub(crate) fn load_independent_body(
        &mut self, archive: &Archive, layers: Vec<String>, now_ms: i32,
    ) -> Result<BodyMotion> {
        let path = layers.first().context("empty independent body")?.clone();
        if let Some((&key, _)) = self.independent_layers.iter().find(|(_, existing)| **existing == layers) {
            return Ok(key);
        }
        let start = match self.declaration.motions.get("[etc motion]") {
            Some(Paths::List { paths }) => paths.len(),
            Some(Paths::Single { .. }) => 1,
            None => 0,
        };
        let key = BodyMotion { action: ActionMotion::Extra, index: start + self.independent_layers.len() };
        let load = |name: &str| -> Result<_> {
            Ok(Arc::new(AnimationClip::from_animation(&Animation::parse(&archive.read(name)?)?)?))
        };
        let animation = CreateAnimation(load(&path)?, now_ms)?;
        let additional = layers.iter().skip(1).map(|name| load(name)).collect::<Result<_>>()?;
        self.bodies.insert(key, BodyInstance { path, animation });
        self.install_additional_bodies(key, additional)?;
        self.independent_layers.insert(key, layers);
        Ok(key)
    }
    /// 变身主体只用自己绑定的层，换装重新建图时同样走这个入口。
    pub fn independent_layers(&self, key: BodyMotion) -> Option<&[String]> {
        self.independent_layers.get(&key).map(Vec::as_slice)
    }
    /// 7AA210 直接选取独立待机主体，排除发光层、武器层和受击框。纯内存归档不打开磁盘资源。
    pub(crate) fn measure_waiting_body(
        &mut self, archive: &Archive, key: BodyMotion, manifests: &[&str],
    ) -> Result<()> {
        if archive.source_directory().is_none() {
            return Ok(());
        }
        let path = &self.bodies.get(&key).context("missing waiting body")?.path;
        let frame = crate::animation::bounds::BodyFrames::default().first(archive, manifests, path, 1.)?;
        self.waiting_sizes.insert(key, BodySize {
            height: frame.map_or(0, |bounds| bounds.top),
            idle_half_width: frame.map(|bounds| bounds.half_width()),
        });
        Ok(())
    }
    /// 资源查询不创建临时动画；未声明的路径按原可空资源接口返回 None。
    pub fn body_motion(&self, action: ActionMotion, index: usize) -> Option<BodyMotion> {
        let key = BodyMotion { action, index };
        self.bodies.contains_key(&key).then_some(key)
    }
    /// 880430 创建指定动作帧的独立时钟，不切换角色当前动作、触发声音或安装攻击。
    pub(crate) fn snapshot_frame(
        &self,
        motion: BodyMotion,
        frame: usize,
        now: i32,
    ) -> Result<CNRDAnimation> {
        let body = self
            .bodies
            .get(&motion)
            .context("snapshot motion missing")?;
        let mut a = CreateAnimation(body.animation.clip.clone(), now)?;
        SetAnimationFrameIndex(&mut a, frame)?;
        Ok(a)
    }
    /// 79B8C5 实例旋转只改变显示，不修改共享动作的三轴判定框。
    pub(crate) fn set_rotation(&mut self, radians: f32) {
        if let Some(a) = self.current_mut() {
            SetfRotateAngle(a, radians);
        }
    }
    /// 7977D4 按命中时记录的毫秒定位角色主体，工具层一并重建帧事件。
    pub(crate) fn seek_elapsed(&mut self, elapsed: i32, now: i32) -> Result<Vec<usize>> {
        self.enter_frames(|animation| animation.seek_elapsed(elapsed, now))
    }
    /// 789277 读取原始 ANI 总时长，用于独立对象的寿命参数。
    pub(crate) fn body_duration(&self, action: ActionMotion, index: usize) -> Result<i32> {
        Ok(self.bodies.get(&BodyMotion { action, index }).context("body motion missing")?.animation.clip.duration_ms())
    }
    /// 70D210 读取切换前的目标实例，不能套用稍后公共入口才设置的攻速。
    pub(crate) fn body_frame_time(
        &self,
        action: ActionMotion,
        index: usize,
        frame: i32,
    ) -> Result<i32> {
        let body = self
            .bodies
            .get(&BodyMotion { action, index })
            .context("body motion missing")?;
        Ok(GetFrameStartTime(&body.animation, frame))
    }
    /// 绘制/资源装入方遍历实际声明的实例，空路径占位不会变成另一个动作资源。
    pub fn body_motions(&self) -> impl Iterator<Item = (BodyMotion, &str)> {
        self.bodies
            .iter()
            .map(|(key, body)| (*key, body.path.as_str()))
    }
    /// 普攻 ATK 表有自己的声明长度；空 ANI、未声明 ANI 或两表长度不同均不能改变攻击槽位。
    pub fn normal_attack_count(&self) -> usize {
        match self.declaration.attack_info.get("[attack info]") {
            Some(Paths::List { paths }) => paths.len(),
            _ => 0,
        }
    }
    /// 选择已有实例，复位、开始、暂停和定位继续由原动作入口分别调用。
    #[allow(non_snake_case)]
    pub fn setCurrentAnimation(&mut self, motion: Option<BodyMotion>) -> Result<()> {
        if let Some(key) = motion {
            anyhow::ensure!(
                self.bodies.contains_key(&key),
                "unloaded character body motion"
            );
        }
        self.selected = motion.map(|key| self.replacements.get(&key).copied().unwrap_or(key));
        Ok(())
    }
    /// 当前选择及时间轴供动作、绘制和碰撞共同借用，避免 UI 另起一份角色时钟。
    #[allow(non_snake_case)]
    pub fn getCurrentAnimation(&self) -> Option<(BodyMotion, &CNRDAnimation)> {
        self.selected
            .and_then(|key| self.bodies.get(&key).map(|body| (key, &body.animation)))
    }
    /// 66B91D 只在需要测量时绑定当前主体图像，不预先解码角色所有动作。
    pub fn install_current_bounds(&mut self, bounds: Option<FrameBounds>) {
        self.image_bounds = self
            .getCurrentAnimation()
            .and_then(|(motion, clock)| Some((motion, GetAnimationFrameIndex(clock)?, bounds?)));
    }
    /// 66BA48 当前帧没有图像时没有可供锁定的图边。
    pub(crate) fn current_bounds(&self) -> Option<FrameBounds> {
        let (key, frame, bounds) = self.image_bounds?;
        let (motion, clock) = self.getCurrentAnimation()?;
        (motion == key && GetAnimationFrameIndex(clock) == Some(frame)).then_some(bounds)
    }
    /// 原路径仅用于资源与绘制绑定，动作判定不通过文件名推断当前状态。
    pub fn current_path(&self) -> Option<&str> {
        self.selected
            .and_then(|key| self.bodies.get(&key).map(|body| body.path.as_str()))
    }
    /// 当前实例可变借用只用于原公共时间轴消费者。
    pub(crate) fn current_mut(&mut self) -> Option<&mut CNRDAnimation> {
        self.selected
            .and_then(|key| self.bodies.get_mut(&key).map(|body| &mut body.animation))
    }
    /// 706D40 按动作实例重建指定帧的攻击框，不改变原 ANI 或角色其他动作。
    pub(crate) fn replace_attack_boxes(&mut self, start: usize, frames: &[Vec<[i32; 6]>]) -> Result<()> {
        let clock = self.current_mut().context("missing attack motion")?;
        Self::write_attack_boxes(clock, start, frames).context("attack frames outside motion")
    }

    /// 76DDD6…76DE9D 将受体当前帧受击框按局部偏移复制到主体。朝向在公共判交时处理。
    pub(crate) fn copy_damage_boxes(
        &mut self,
        frame: usize,
        damage: &[[i32; 6]],
        offset: [i32; 3],
    ) -> Result<AttackBoxOverride> {
        let (motion, clock) = self.getCurrentAnimation().context("missing attack motion")?;
        let source = clock.source_clip().frames.get(frame).context("missing attack frame")?;
        let original = source.attack_boxes.clone();
        let mut boxes = damage.to_vec();
        for bounds in &mut boxes {
            for (origin, delta) in bounds.iter_mut().zip(offset) {
                *origin = origin.checked_add(delta).context("attack box offset overflow")?;
            }
        }
        self.replace_attack_boxes(frame, &[boxes])?;
        Ok(AttackBoxOverride { motion, frame, original })
    }

    /// 主体被卸载或换成帧数更少的动作时，原临时帧已不存在。
    pub(crate) fn restore_attack_boxes(&mut self, saved: AttackBoxOverride) {
        if let Some(body) = self.bodies.get_mut(&saved.motion) {
            Self::write_attack_boxes(&mut body.animation, saved.frame, &[saved.original]);
        }
    }

    /// 安装与撤销共用未缩放的帧表，避免重复应用当前尺寸。
    fn write_attack_boxes(clock: &mut CNRDAnimation, start: usize, frames: &[Vec<[i32; 6]>]) -> Option<()> {
        // ADDC40 已经缩放过的动作必须从原始框重建，避免换向时把受击框再缩放一次。
        let source = clock.source_clip();
        let range = start..start.saturating_add(frames.len());
        let current = source.frames.get(range.clone())?;
        if current.iter().zip(frames).all(|(frame, boxes)| &frame.attack_boxes == boxes) {
            return Some(());
        }
        let mut clip = (**source).clone();
        for (frame, boxes) in clip.frames[range].iter_mut().zip(frames) {
            crate::global::attack::ClearAttackBox(frame);
            frame.attack_boxes.reserve(boxes.len());
            for &bounds in boxes {
                crate::global::attack::AddAttackBox(frame, bounds);
            }
        }
        clock.replace_instance_clip(Arc::new(clip));
        Some(())
    }
    /// 843F07、8440C7 在受体当前 ANI 上撤销或恢复阴影。
    pub(crate) fn set_shadow(&mut self, visible: bool) {
        if let Some(a) = self.current_mut() { a.shadow_override = Some(visible); }
    }
    /// 推进当前主体，返回实际进入帧，供声音与帧参数消费者接入。
    pub fn advance(&mut self, now_ms: i32) -> Result<Vec<usize>> {
        self.enter_frames(|animation| ProcAnimation(animation, now_ms))
    }
    /// 同一时钟返回的实际进入帧是唯一的主体声音来源，场景同步和重复取帧不产生新请求。
    fn enter_frames(
        &mut self,
        step: impl FnOnce(&mut CNRDAnimation) -> Result<Vec<usize>>,
    ) -> Result<Vec<usize>> {
        let Some(key) = self.selected else {
            return Ok(Vec::new());
        };
        let animation = &mut self
            .bodies
            .get_mut(&key)
            .context("missing selected body")?
            .animation;
        let frames = step(animation)?;
        self.sounds.extend(
            frames
                .iter()
                .filter_map(|&index| animation.clip.frames[index].sound.clone()),
        );
        Ok(frames)
    }
    /// 原主体复位独立于选择，相同动作再次进入时也能明确复位同一个实例。
    pub fn restart(&mut self, now_ms: i32) -> Result<()> {
        self.current_mut()
            .map_or_else(|| Ok(()), |animation| Rewind(animation, now_ms))
    }
    /// 原暂停/恢复消费者，跳跃各阶段与其它公共动作共用。
    pub fn set_paused(&mut self, paused: bool, now_ms: i32) -> Result<Vec<usize>> {
        if paused {
            self.enter_frames(|animation| AnimationSetPause(animation, true, now_ms))
        } else {
            // 恢复的时间定位与调速相同，不能重播命中暂停前已经经过的帧。
            self.current_mut().map_or_else(
                || Ok(Vec::new()),
                |animation| AnimationSetPause(animation, false, now_ms),
            )
        }
    }
    /// 原速度变更保留已用时间与局部重复，不重建资源或丢失阶段。
    pub fn change_speed(&mut self, percent: f32, now_ms: i32) -> Result<Vec<usize>> {
        // ADE170 换算已用时间时会从头定位。重建缓存经过的帧并未实际播放，
        // 例如圣职者第四击在安装攻速后还要 restart，首帧声音只应由后者提交。
        self.current_mut().map_or_else(
            || Ok(Vec::new()),
            |animation| animation.setSpeedRate(percent, now_ms),
        )
    }
    /// 阶段定位调用同一个公共时间轴，不直接修改绘制帧或攻击框的另一份缓存。
    pub fn seek_frame(&mut self, frame: i32, now_ms: i32) -> Result<Vec<usize>> {
        self.enter_frames(|animation| SetAnimationCurrentTimeByFrame(animation, frame, now_ms))
    }
    /// 完成链快照来自当前实际主体，Jump 身份由资源字段确定，不比较路径文本。
    pub fn motion_snapshot(&self) -> Option<MotionSnapshot> {
        self.getCurrentAnimation().map(|(key, animation)| MotionSnapshot {
            frame: GetAnimationFrameIndex(animation).map_or(-1, |frame| frame as i32),
            finished: IsEnd(animation),
            is_jump_motion: key.action == ActionMotion::Jump || self.replacements
                .get(&BodyMotion {action: ActionMotion::Jump, index: 0}) == Some(&key),
        })
    }
    /// 命中几何与绘制使用此处相同的当前帧，不能为攻击独立推进帧号。
    pub fn current_frame(&self) -> Option<&AnimationFrame> {
        self.getCurrentAnimation()
            .and_then(|(_, animation)| animation.current_frame())
    }
    /// 原 4A6C80。未声明类别的帧回到 NORMAL，不继承前帧的霸体。
    pub fn frame_damage_type(&self) -> i16 {
        self.current_frame()
            .and_then(|v| v.damage_type)
            .unwrap_or(0)
    }
    /// 4C1B7B、4BE4A3、4FB866 都先检查对象覆盖，再查询当前主体。
    pub fn damage_type(&self) -> i16 {
        self.object_damage_type().unwrap_or_else(|| self.frame_damage_type())
    }
    /// 43E4C0、43E4D0 检查当前对象覆盖，不能用主体动画声明代替。
    pub fn object_damage_type(&self) -> Option<i16> {
        self.damage_type_override.or_else(|| self.equipment_super_armor.map(|_| 1))
    }
    /// 5BB7EB 的装备霸体与技能各自持有覆盖，撤销一方不会取消另一方。
    pub fn set_equipment_super_armor(&mut self, enabled: bool, now_ms: i32) -> Result<()> {
        if self.equipment_super_armor.is_some() && !enabled && self.damage_type_override.is_none() {
            self.restore_frame_time(now_ms)?;
        }
        if enabled {
            self.equipment_super_armor.get_or_insert(now_ms);
        } else {
            self.equipment_super_armor = None;
        }
        Ok(())
    }
    /// 5BB804..5BB84D 的 +21D4 来自各个 CNSuperArmor 更新，绘制器只使用大于一的部分。
    pub(crate) fn set_appendage_armor_scale(&mut self, scale: f32) {
        self.appendage_armor_scale = scale;
    }
    /// 4BC546 读取最后一个附加对象写回的缩放，不按一个最长来源重建起始时刻。
    pub(super) fn appendage_armor_scale(&self) -> f32 {
        (self.appendage_armor_scale - 1.).max(0.)
    }
    /// 4F8D60 关闭已启用的覆盖时按当前已用时间重新定位，不重复投递帧声音。
    pub fn set_damage_type_override(&mut self, kind: Option<i16>, now_ms: i32) -> Result<()> {
        if self.damage_type_override.is_some()
            && kind.is_none()
            && self.equipment_super_armor.is_none()
        {
            self.restore_frame_time(now_ms)?;
        }
        self.damage_type_override = kind;
        Ok(())
    }
    /// 最后一个受击覆盖结束时恢复主体动画的帧时间。
    fn restore_frame_time(&mut self, now_ms: i32) -> Result<()> {
        if let Some(clock) = self.current_mut() {
            ProcAnimation(clock, now_ms)?;
            let elapsed = clock.frame_start_ms.wrapping_add(clock.frame_elapsed_ms());
            clock.seek_elapsed(elapsed, now_ms)?;
            ProcAnimation(clock, now_ms)?;
        }
        Ok(())
    }
    /// 4C78B0/4DBD90 保留附层帧数，复制两套都有的帧延迟；帧号由主体选择。
    pub fn install_additional_bodies(
        &mut self,
        motion: BodyMotion,
        mut clips: Vec<Arc<AnimationClip>>,
    ) -> Result<()> {
        let body = self
            .bodies
            .get(&motion)
            .context("additional body owner missing")?;
        for clip in &mut clips {
            Arc::make_mut(clip).copy_frame_delays_from(&body.animation.clip);
        }
        self.additional_bodies.insert(motion, clips);
        Ok(())
    }
    /// 46EDF0、5B6640 的武器动画集合独立保留，供全帧尺寸和只对武器生效的附加状态读取。
    pub fn install_weapon_bodies(&mut self,motion:BodyMotion,mut clips:Vec<Arc<AnimationClip>>)->Result<()> {
        let body=self.bodies.get(&motion).context("weapon body owner missing")?;
        for clip in &mut clips {
            Arc::make_mut(clip).copy_frame_delays_from(&body.animation.clip);
        }
        for ((key, _), value) in &mut self.weapon_right {
            if *key == motion { *value = 0; }
        }
        self.weapon_bodies.insert(motion,clips);
        Ok(())
    }
    /// 登记原技能用 AD61F0 读取的装备帧。没有登记的动作不触发额外的图像读取。
    pub(crate) fn request_weapon_right(&mut self, motion: BodyMotion, frame: usize) {
        self.weapon_right.entry((motion, frame)).or_default();
    }
    /// 无边距读取者时让逻辑端逐层释放已解析的 ANI，不额外保存所有原帧。
    pub(super) fn needs_weapon_frame(&self, motion: BodyMotion) -> bool {
        self.weapon_right.keys().any(|(key, _)| *key == motion)
    }
    /// 748843…7488D1 从零开始依次比较每份 EquipmentAniSet。帧数不足的层不参与。
    pub fn measure_weapon_layers(
        &mut self, motion: BodyMotion,
        mut measure: impl FnMut(usize, usize) -> Result<crate::passive_object::visibility::FrameBounds>,
    ) -> Result<()> {
        if self.weapon_right.is_empty() { return Ok(()); }
        let Some(clips) = self.weapon_bodies.get(&motion) else { return Ok(()) };
        for (&(key, frame), value) in &mut self.weapon_right {
            if key != motion { continue; }
            let mut maximum = 0;
            for (layer, clip) in clips.iter().enumerate() {
                if frame < clip.frames.len() {
                    maximum = maximum.max(measure(layer, frame)?.right);
                }
            }
            *value = maximum;
        }
        Ok(())
    }
    /// 7488D3 直接读取装备图像最右边距，不将攻击框、主体或技能附层纳入。
    pub(crate) fn weapon_image_right(&self, motion: BodyMotion, frame: usize) -> i32 {
        self.weapon_right.get(&(motion, frame)).copied().unwrap_or_default()
    }
    /// 762579→46EDF0 只枚举实际武器层，保留无武器和该帧没有攻击框的空结果。
    pub(crate) fn weapon_attack_boxes(&self, motion: BodyMotion, frame: usize) -> impl Iterator<Item = &[i32; 6]> {
        self.weapon_bodies.get(&motion).filter(|_|self.isCarryWeapon()).into_iter().flatten()
            .filter_map(move |clip| clip.frames.get(frame)).flat_map(|frame| &frame.attack_boxes)
    }

    /// 779626、7796F6 仅替换主体帧的攻击框及受击类型，原动作的帧长、声音和受击框保持不变。
    pub(crate) fn install_frame_attacks(&mut self, motion: BodyMotion, source: &AnimationClip) -> Result<()> {
        let clock = &mut self.bodies.get_mut(&motion).context("missing attack motion")?.animation;
        let original = clock.source_clip();
        anyhow::ensure!(original.frames.len() == source.frames.len(), "attack frame count mismatch");
        if original.frames.iter().zip(&source.frames).all(|(a, b)|
            a.attack_boxes == b.attack_boxes && a.damage_type == b.damage_type) {
            return Ok(());
        }
        let mut clip = (**original).clone();
        for (frame, data) in clip.frames.iter_mut().zip(&source.frames) {
            frame.attack_boxes.clone_from(&data.attack_boxes);
            frame.damage_type = data.damage_type;
        }
        clock.replace_instance_clip(Arc::new(clip));
        Ok(())
    }
    /// A232 75E0D2 仅切换武器是否在手。第九槽和 ANI 缓存保留，个人属性由意念驱动挂接或撤销。
    #[allow(non_snake_case)]
    pub fn setCarryWeapon(&mut self, carry: bool) {
        self.detached_weapon = !carry;
    }

    /// A233 75A92A 绘制、职业动作和技能状态查询共用同一持械状态。
    #[allow(non_snake_case)]
    pub fn isCarryWeapon(&self) -> bool {
        !self.detached_weapon
    }

    /// 装配外观时记录武器部件在附层中的位置，不能以图像路径区分同图的不同部件。
    pub fn set_weapon_layers(&mut self, key: BodyMotion, layers: impl Iterator<Item = usize>) {
        let positions = layers.collect::<Vec<_>>();
        if positions.is_empty() {
            self.weapon_layers.remove(&key);
        } else {
            self.weapon_layers.insert(key, positions);
        }
    }

    /// 75B6A0 对每帧攻击框按 X 正向、Y 双向、Z 正负方向扩展。只在参数变化时复制实例。
    pub(crate) fn extend_attack_boxes(&mut self, key: BodyMotion, margins: [i32; 4]) -> Result<()> {
        let clock = &mut self.bodies.get_mut(&key).context("missing attack motion")?.animation;
        if margins == [0; 4] {
            if let Some((_, source)) = self.attack_extents.remove(&key) {
                clock.replace_instance_clip(source);
            }
            return Ok(());
        }
        let (previous, source) = self.attack_extents.entry(key)
            .or_insert_with(|| ([0; 4], clock.source_clip().clone()));
        if *previous == margins {
            return Ok(());
        }
        let [width, side, up, down] = margins;
        let mut clip = (**source).clone();
        for bounds in clip.frames.iter_mut().flat_map(|frame| &mut frame.attack_boxes) {
            bounds[3] += width;
            bounds[1] -= side;
            bounds[4] += 2 * side;
            bounds[2] -= down;
            bounds[5] += up + down;
        }
        clock.replace_instance_clip(Arc::new(clip));
        *previous = margins;
        Ok(())
    }

    /// 744DA7→46EDF0 遍历武器层，45E2F0 取同号动作，AD8030 按指定帧号读取攻击框。
    pub(crate) fn weapon_attack_extent(&self,motion:BodyMotion,frame:usize,include_body:bool)->i32 {
        let Some(weapons)=self.weapon_bodies.get(&motion) else {return 0};
        let mut maximum=0;
        for clip in weapons {if let Some(frame)=clip.frames.get(frame) {for b in &frame.attack_boxes {maximum=maximum.max(b[0].saturating_add(b[3]));}}}
        if include_body && let Some(body)=self.bodies.get(&motion) {
            if let Some(frame)=body.animation.clip.frames.get(frame) {for b in &frame.attack_boxes {maximum=maximum.max(b[0].saturating_add(b[3]));}}
        }
        maximum
    }
    /// 原 4BDEA0 先检查当前主体，再检查其附加 ANI；所有框使用绘制器正在使用的同一帧号。
    pub fn current_attack_boxes(&self) -> Vec<[i32; 6]> {
        let Some((key, clock)) = self.getCurrentAnimation() else {
            return Vec::new();
        };
        let Some(frame) = GetAnimationFrameIndex(clock) else {
            return Vec::new();
        };
        let mut boxes = clock.clip.frames[frame].attack_boxes.clone();
        let additional = self.additional_bodies.get(&key);
        if let Some(clips) = additional.or_else(|| self.weapon_bodies.get(&key)) {
            let weapon = self.weapon_layers.get(&key);
            for (index, clip) in clips.iter().enumerate() {
                if !self.isCarryWeapon() && (additional.is_none() || weapon.is_some_and(|v| v.contains(&index))) {
                    continue;
                }
                if let Some(frame) = clip.frames.get(frame) {
                    boxes.extend_from_slice(&frame.attack_boxes);
                }
            }
        }
        for (_,_,_,_,clip) in self.temporary_equipment.layers(key) {
            if let Some(frame)=clip.frames.get(frame) {boxes.extend_from_slice(&frame.attack_boxes);}
        }
        boxes
    }
    /// 从 CHR 的独立 ATK 表延迟装入所需资料，普攻下标不与 etc motion 混用。
    pub fn attack_resource(
        &mut self,
        archive: &Archive,
        selection: AttackSelection,
    ) -> Result<Option<&AttackInfo>> {
        if !self.attack_resources.contains_key(&selection) {
            let (tag, index) = match selection {
                AttackSelection::Normal(index) => ("[attack info]", Some(index)),
                AttackSelection::Jump => ("[jumpattack info]", None),
                AttackSelection::Dash => ("[dashattack info]", None),
                AttackSelection::Extra(index) => ("[etc attack info]", Some(index)),
            };
            let attack = if let Some(declared) = self.declaration.attack(tag, index)? {
                let path = resolve_path(&self.character_path, declared)?
                    .context("empty resolved ATK path")?;
                AttackInfo::from_script(&archive.read(&path)?).with_context(|| path.clone())?
            } else if index.is_some() && self.declaration.attack_info.contains_key(tag) {
                // 原 4F1780 对空的普攻/额外 ATK 列表项调用 43DBA0，再经 4B0B20 保存默认资料。
                // 缺失整个声明仍返回 None；空槽不能省略，否则状态八会保留上一段攻击资料。
                AttackInfo::default()
            } else {
                return Ok(None);
            };
            self.attack_resources.insert(selection, attack);
        }
        Ok(self.attack_resources.get(&selection))
    }
    /// 原 4FD250/43E6F0：每次安装都复制实际攻击资料并清空两份历史，相同来源也不跳过。
    pub fn install_attack(&mut self, attack: Option<&AttackInfo>) {
        self.attack = attack.cloned().unwrap_or_default();
        self.hit_history.reset_for_attack();
    }
}

/// 原4DBD90的较短帧数复制与AD8030越界空层，均经过公共片段和实际角色碰撞消费者。
#[cfg(test)]
#[test]
fn noirpera_fighter_equipment_layer_pairing() -> Result<()> {
    use crate::{animation::AnimationClip,character::{StateRequest,state::CharacterState},jobs::player::PlayerCharacter};
    use std::sync::Arc;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = Archive::open(
        root.join("dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let evidence: serde_json::Value = serde_json::from_slice(&std::fs::read(
        root.join("docs/pvf-script/evidence/fighter-temporary-equipment.json"),
    )?)?;
    let mut actor = PlayerCharacter::load_job(&pvf, 1, [0.; 3], 0, 0, 60, 2)?;
    actor.install_skills(&pvf, &[[80, 20]])?;
    actor.receive_state(&StateRequest {
        state: CharacterState::JobSpecific(51),
        arguments: vec![],
        priority: 1,
        sent: false,
    })?;
    let prototype = actor
        .runtime
        .resources
        .motions
        .getCurrentAnimation()
        .unwrap()
        .1
        .clip
        .frames[0]
        .clone();
    let key = actor.runtime.resources.motions.getCurrentAnimation().unwrap().0;
    for row in evidence["paired_delays"]
        .as_array()
        .context("missing original paired delays")?
    {
        let a = row["main_count"].as_u64().unwrap() as usize;
        let b = row["layer_count"].as_u64().unwrap() as usize;
        let mut main = AnimationClip {
            frames: vec![prototype.clone(); a],
            looping: false,
        };
        let mut layer = AnimationClip {
            frames: vec![prototype.clone(); b],
            looping: false,
        };
        for (i, f) in main.frames.iter_mut().enumerate() {
            f.delay_ms = 80 + i as i32 * 10;
            f.attack_boxes.clear();
        }
        for (i, f) in layer.frames.iter_mut().enumerate() {
            f.delay_ms = 20 + i as i32;
            f.attack_boxes = vec![[99, 0, 0, 1, 1, 1]];
        }
        let mut paired = layer.clone();
        paired.copy_frame_delays_from(&main);
        assert_eq!(
            paired.frames.iter().map(|f| f.delay_ms).collect::<Vec<_>>(),
            row["delays"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_i64().unwrap() as i32)
                .collect::<Vec<_>>()
        );
        if a == 0 {
            continue;
        }
        actor.runtime.resources.motions.current_mut().unwrap().clip = Arc::new(main);
        actor
            .runtime
            .resources
            .motions
            .install_additional_bodies(key, vec![Arc::new(layer)])?;
        for frame in 0..a {
            actor.runtime.resources.motions.current_mut().unwrap().frame = Some(frame);
            assert_eq!(
                actor.runtime.resources.motions.current_attack_boxes().len(),
                usize::from(frame < b),
                "{row} frame {frame}"
            );
        }
    }
    Ok(())
}
