//! 活动角色持有的真实主体时间轴与当前攻击资料；绘制、动作完成和碰撞读取同一实例。
use super::{action_entry::ActionMotion, lifecycle::MotionSnapshot};
use crate::{
    animation::{AnimationClip, AnimationFrame, CNRDAnimation},
    attack::AttackInfo,
    combat::hit_history::HitHistory,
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
/// 每个角色分别持有实例，原声明可共享；切换主体选择本身不重置被选中的时间轴。
#[derive(Debug)]
pub struct CharacterMotionPlayer {
    character_path: String,
    declaration: Document,
    bodies: BTreeMap<BodyMotion, BodyInstance>,
    selected: Option<BodyMotion>,
    /// 原 +49E/+4A0，运行时覆盖不修改帧声明，也不属于一次性防御响应。
    damage_type_override: Option<i16>,
    pub(super) equipment_super_armor: Option<i32>,
    attack_resources: BTreeMap<AttackSelection, AttackInfo>,
    additional_bodies: BTreeMap<BodyMotion, Vec<Arc<AnimationClip>>>,
    pub attack: AttackInfo,
    pub hit_history: HitHistory,
    pub(crate) sounds: Vec<String>,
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
                        animation: CNRDAnimation::new(clip, now_ms)?,
                    },
                );
            }
        }
        Ok(Self {
            character_path: character_path.into(),
            declaration,
            bodies,
            selected: None,
            damage_type_override: None,
            equipment_super_armor: None,
            attack_resources: BTreeMap::new(),
            additional_bodies: BTreeMap::new(),
            attack: AttackInfo::default(),
            hit_history: HitHistory::default(),
            sounds: Vec::new(),
        })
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
                animation: CNRDAnimation::new(Arc::new(clip), now_ms)?,
            });
        }
        Ok(key)
    }
    /// 资源查询不创建临时动画；未声明的路径按原可空资源接口返回 None。
    pub fn body_motion(&self, action: ActionMotion, index: usize) -> Option<BodyMotion> {
        let key = BodyMotion { action, index };
        self.bodies.contains_key(&key).then_some(key)
    }
    /// 880430 创建指定动作帧的独立时钟，不切换角色当前动作、触发声音或安装攻击。
    pub(crate) fn snapshot_frame(&self, motion:BodyMotion, frame:usize, now:i32)->Result<CNRDAnimation>{
        let body=self.bodies.get(&motion).context("snapshot motion missing")?;
        let mut a=CNRDAnimation::new(body.animation.clip.clone(),now)?;
        a.set_frame(frame)?;
        Ok(a)
    }
    /// 79B8C5 实例旋转只改变显示，不修改共享动作的三轴判定框。
    pub(crate) fn set_rotation(&mut self, radians:f32) {
        if let Some(a)=self.current_mut(){a.rotation=radians;}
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
        Ok(body.animation.frame_time_ms(frame))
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
    pub fn select_body(&mut self, motion: Option<BodyMotion>) -> Result<()> {
        if let Some(key) = motion {
            anyhow::ensure!(
                self.bodies.contains_key(&key),
                "unloaded character body motion"
            );
        }
        self.selected = motion;
        Ok(())
    }
    /// 当前选择及时间轴供动作、绘制和碰撞共同借用，避免 UI 另起一份角色时钟。
    pub fn current(&self) -> Option<(BodyMotion, &CNRDAnimation)> {
        self.selected
            .and_then(|key| self.bodies.get(&key).map(|body| (key, &body.animation)))
    }
    /// 原路径仅用于资源与绘制绑定，动作判定不通过文件名推断当前状态。
    pub fn current_path(&self) -> Option<&str> {
        self.selected
            .and_then(|key| self.bodies.get(&key).map(|body| body.path.as_str()))
    }
    /// 当前实例可变借用只用于原公共时间轴消费者。
    fn current_mut(&mut self) -> Option<&mut CNRDAnimation> {
        self.selected
            .and_then(|key| self.bodies.get_mut(&key).map(|body| &mut body.animation))
    }
    /// 推进当前主体，返回实际进入帧，供声音与帧参数消费者接入。
    pub fn advance(&mut self, now_ms: i32) -> Result<Vec<usize>> {
        self.enter_frames(|animation| animation.advance(now_ms))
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
            .map_or_else(|| Ok(()), |animation| animation.restart(now_ms))
    }
    /// 原暂停/恢复消费者，跳跃各阶段与其它公共动作共用。
    pub fn set_paused(&mut self, paused: bool, now_ms: i32) -> Result<Vec<usize>> {
        if paused {
            self.enter_frames(|animation| animation.set_paused(true, now_ms))
        } else {
            // 恢复的时间定位与调速相同，不能重播命中暂停前已经经过的帧。
            self.current_mut().map_or_else(
                || Ok(Vec::new()),
                |animation| animation.set_paused(false, now_ms),
            )
        }
    }
    /// 原速度变更保留已用时间与局部重复，不重建资源或丢失阶段。
    pub fn change_speed(&mut self, percent: f32, now_ms: i32) -> Result<Vec<usize>> {
        // ADE170 换算已用时间时会从头定位。重建缓存经过的帧并未实际播放，
        // 例如圣职者第四击在安装攻速后还要 restart，首帧声音只应由后者提交。
        self.current_mut().map_or_else(
            || Ok(Vec::new()),
            |animation| animation.change_speed(percent, now_ms),
        )
    }
    /// 阶段定位调用同一个公共时间轴，不直接修改绘制帧或攻击框的另一份缓存。
    pub fn seek_frame(&mut self, frame: i32, now_ms: i32) -> Result<Vec<usize>> {
        self.enter_frames(|animation| animation.seek_to_frame(frame, now_ms))
    }
    /// 完成链快照来自当前实际主体，Jump 身份由资源字段确定，不比较路径文本。
    pub fn motion_snapshot(&self) -> Option<MotionSnapshot> {
        self.current().map(|(key, animation)| MotionSnapshot {
            frame: animation.frame.map_or(-1, |frame| frame as i32),
            finished: animation.finished,
            is_jump_motion: key.action == ActionMotion::Jump,
        })
    }
    /// 命中几何与绘制使用此处相同的当前帧，不能为攻击独立推进帧号。
    pub fn current_frame(&self) -> Option<&AnimationFrame> {
        self.current()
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
    pub(crate) fn object_damage_type(&self) -> Option<i16> {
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
            clock.advance(now_ms)?;
            let elapsed = clock.frame_start_ms.wrapping_add(clock.frame_elapsed_ms());
            clock.seek_elapsed(elapsed, now_ms)?;
            clock.advance(now_ms)?;
        }
        Ok(())
    }
    /// 原 4BF5E0/4DBD90 装入装备附加主体；当前消费者要求与绘制已验证的同帧时间轴一致。
    pub fn install_additional_bodies(
        &mut self,
        motion: BodyMotion,
        clips: Vec<Arc<AnimationClip>>,
    ) -> Result<()> {
        let body = self
            .bodies
            .get(&motion)
            .context("additional body owner missing")?;
        for clip in &clips {
            anyhow::ensure!(
                clip.frames.len() == body.animation.clip.frames.len(),
                "additional body frame count requires independent animation lifecycle"
            );
            anyhow::ensure!(
                clip.frames
                    .iter()
                    .zip(&body.animation.clip.frames)
                    .all(|(a, b)| a.delay_ms == b.delay_ms),
                "additional body timing differs from owner"
            );
        }
        self.additional_bodies.insert(motion, clips);
        Ok(())
    }
    /// 原 4BDEA0 先检查当前主体，再检查其附加 ANI；所有框使用绘制器正在使用的同一帧号。
    pub fn current_attack_boxes(&self) -> Vec<[i32; 6]> {
        let Some((key, clock)) = self.current() else {
            return Vec::new();
        };
        let Some(frame) = clock.frame else {
            return Vec::new();
        };
        let mut boxes = clock.clip.frames[frame].attack_boxes.clone();
        if let Some(clips) = self.additional_bodies.get(&key) {
            for clip in clips {
                boxes.extend_from_slice(&clip.frames[frame].attack_boxes);
            }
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
