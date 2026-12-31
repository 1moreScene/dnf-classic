//! 活动角色的资源与动作环境；主体时钟、当前攻击资料和物理入口共用实际实例。
use crate::global::attack::{GetAttackInfoHitDelayRateDamager, SetAttackInfoHitDelayRateDamager, SetCurrentAttackeHitStunTime};
use crate::global::animation::{
    CurrentAnimationProc, GetCurrentAnimation, GetCurrentFrameIndex, GetCustomAni,
    GetFrameStartTime,
};
use crate::global::attack::SetCurrentAttackInfo;
use crate::global::object::{GetCastSpeed, GetDirection, GetObjectWeight};
use super::{
    action_entry::{ActionEntryEnvironment, ActionMotion, ActionSound, CommonActionState},
    character_entry::{CharacterEntryEnvironment, MovementSurface},
    ground_motion::GroundMotionEnvironment,
    motion_player::{AttackSelection, BodyMotion, CharacterMotionPlayer},
    movement::MovementDirection,
    movement_control::MovementEnvironment,
    state::CharacterState,
};
use crate::{attack::AttackInfo, jobs::JumpFrames, physics::GravityParameters};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;
use std::collections::BTreeMap;

/// 动作环境消费已经由角色属性所有者求值的属性，不能用 UI 动画速度代替。
#[derive(Clone, Copy, Debug)]
pub struct RuntimeAttributes {
    pub movement_speed: i32,
    pub attack_speed: i32,
    pub jump_attack_speed: i32,
    pub cast_speed: i32,
    pub jump_speed: i32,
    pub jump_power: i32,
    pub weight: i32,
    pub gravity: GravityParameters,
    pub axis_modifiers: [f32; 2],
}
#[derive(Clone, Debug)]
pub enum ActionOutput {
    SoundResource(String),
    StatusLoop(String, i32),
    GlobalSound(String),
    StopSoundGroup(i32),
    WalkingLoop(String),
    RunningLoop(String),
    LandingEffect,
    DamageLanding(super::state::DamagePhase),
    RunningEnded,
    DamageRecovered,
}

/// 角色构造函数保存的动作与受击语音，空串保留原版不播放的语义。
#[derive(Default)]
pub struct CharacterSounds {
    pub attack: &'static str,
    pub jump: &'static str,
    pub back_step: &'static str,
    pub jump_attack: &'static str,
    pub dash_attack: &'static str,
    pub damage: &'static str,
    /// +2C80 与 +2C9C 分别由 +688 和 +68C 使用。
    pub no_mana: &'static str,
    pub cool_time: &'static str,
}

/// 主体帧到达时播放已确定的声音，或在这一帧读取角色当前的装备资料。
enum FrameSound {
    Tag(String),
    AtPlayback(fn(&CharacterResources) -> Option<&'static str>),
}

/// u32 仅是当前实例池产生的内部资源句柄，不包含原 EXE 地址或脚本状态编号。
pub struct CharacterResources {
    /// A5BD20 的本机系统消息，按类别、编号词条和颜色交给聊天窗口。
    pub local_notices: Vec<(u8, i32, u32)>,
    pub statuses: super::active_status::ActiveStatuses,
    pub(super) end_of_casting: Option<crate::passive_object::EffectClip>,
    pub character_hit_info: Option<crate::combat::hit_reaction::CharacterHitInfo>,
    pub(crate) equipment_damage: super::equipment_effects::damage::HitConditions,
    /// 6FF200 当次命中使用当前 +644，脱手弹体不缓存持有者的新武器。
    pub(crate) gunner_weapon: Option<super::weapon::GunnerWeapon>,
    pub(crate) weapon_mastery: super::mastery::WeaponMastery,
    /// 81FDBC 等检查按部位读取原物品编号，不能从有条件效果的装备反推。
    pub(crate) worn_ids: [u32; 23],
    pub equipment_attacks: Vec<super::equipment_attack::EquipmentAttackAbility>,
    /// 4C5BD0 的攻击行只从有效附加同步，不缓存或强改已安装的动作倍率。
    pub(crate) attack_changes: Vec<dnf_pvf::equipment::ChangeStatus>,
    pub enchantments: Vec<super::equipment_attack::CNEnchantWeapon>,
    pub(crate) status_enchantment: Option<super::equipment_attack::StatusEnchantment>,
    pub(crate) weapon_attack_change: Option<Box<super::equipment_attack::CNStriking>>,
    pub weapon_colors:Vec<super::change_weapon_color::CNChangeWeaponColor>,
    pub death_sound: String,
    pub sounds: CharacterSounds,
    // 4E3E70 的初始武器从 CHR [weapon wav] 按顺序取值。
    pub weapon_wav: Vec<String>,
    /// 7640C7 按投掷帧查询 +1DD4，包括空槽已装入的职业默认武器，空指针才省略装备字段。
    pub(crate) worn_weapon:Option<(u32,u8,u8,usize)>,
    frame_sounds: Vec<(i32, FrameSound)>,
    pub motions: CharacterMotionPlayer,
    body_handles: Vec<BodyMotion>,
    /// 职业 +698、+69C 对应的本次普通攻击或空中攻击替换。只在公共状态入口内有效。
    pub(crate) attack_motion: Option<(ActionMotion, usize, Option<u32>)>,
    attack_handles: Vec<AttackInfo>,
    attack_selections: BTreeMap<AttackSelection, u32>,
    pub attributes: RuntimeAttributes,
    /// 原 +358 属性的当前值，与动作速度 +240 分开复制，默认一。
    pub attack_hit_pause_attribute: f32,
    /// 职业 +1A4 在公共安装之后追加的命中强度倍率；不传给被动对象自己的 ATK 安装。
    pub(crate) class_hit_scale:f32,
    pub jump_frames: JumpFrames,
    pub facing: MovementDirection,
    pub input_directions: [MovementDirection; 2],
    pub now_ms: i32,
    pub state_started_ms: i32,
    /// 4E9927 确认进入请求状态后的次数。连续普攻即使同号、同一毫秒也分别计入。
    pub equipment_state_entries: u64,
    /// 4EE24A 的持续按键查询保留两排物理键状态，独立于一次按下沿。
    pub(crate) shortcut_down: [bool;12],
    pub animation_percent: f32,
    pub surface: MovementSurface,
    pub scene_present: bool,
    pub outputs: Vec<ActionOutput>,
    pub availability_changed: bool,
    pub temporary_levels_cleared: bool,
    pub dash_attack_deceleration_frame: i32,
}
impl CharacterResources {
    /// A597 4ED45F、BC3B90 读当前状态已经过的毫秒。命中停顿只调整同一个状态起点。
    #[allow(non_snake_case)]
    pub fn GetStateTimer(&self) -> i32 {
        self.now_ms.wrapping_sub(self.state_started_ms)
    }

    /// A752 7A7ED0 读取当前职业或变身安装的滑行截止帧。时间由实际动作和攻速计算。
    #[allow(non_snake_case)]
    pub(crate) fn GetDashAttackSlideStopFrame(&self) -> i32 {
        self.dash_attack_deceleration_frame
    }

    /// 原 4DECC0 → 4BEBD0 的公共安装：复制来源、清空历史、补 CHR 缺省并依部位追加装备。
    pub fn install_attack(&mut self, attack: Option<&AttackInfo>) {
        self.motions.install_attack(attack);
        if let Some(info) = self.character_hit_info {
            info.install(&mut self.motions.attack);
        }
        super::equipment_attack::install_equipment_attacks(&mut self.motions.attack, &self.equipment_attacks);
        self.weapon_mastery.install(&mut self.motions.attack);
        for enchantment in &self.enchantments {
            enchantment.install(&mut self.motions.attack, self.now_ms);
        }
        if attack.is_some() {
            super::equipment_attack::install_attack_changes(&mut self.motions.attack, &self.attack_changes);
        }
        if attack.is_some() && let Some(v) = &self.weapon_attack_change {
            v.install(&mut self.motions.attack, self.now_ms);
        }
        if attack.is_some() && let Some(status) = &self.status_enchantment {
            status.install(&mut self.motions.attack, self.now_ms);
        }
        // 4DEE82..4DEF06 在 4BEBD0 复制、补 CHR 缺省与装备追加之后，只修正正数停顿。
        // 原 FSUBR 后先写回 f32，再以 x87 的整数乘法和 CRT 向零截断求值。
        let attack = &mut self.motions.attack;
        let pause = attack.hit_integer;
        if pause > 0 {
            let multiplier = 2.0_f32 - self.attack_hit_pause_attribute;
            SetCurrentAttackeHitStunTime(attack, crate::numeric::truncate_i32(f64::from(pause) * f64::from(multiplier)));
        }
        let rate = (f64::from(GetAttackInfoHitDelayRateDamager(attack)) * f64::from(self.class_hit_scale)) as f32;
        SetAttackInfoHitDelayRateDamager(attack, rate);
    }
    /// 4ED0EA…4ED20E 仅在 Waiting 和 Rest 之间切换，不重复重置动作，也不覆盖职业主体。
    pub(crate) fn refresh_waiting(&mut self, clear: bool) -> Result<()> {
        let Some(rest) = self.scene_waiting_body_motion() else {
            return Ok(());
        };
        let Some(waiting) = self.motion_handle(ActionMotion::Waiting, 0) else {
            return Ok(());
        };
        let (from, to) = if clear {
            (waiting, rest)
        } else {
            (rest, waiting)
        };
        if from != to
            && GetCurrentAnimation(&self.motions)
                .is_some_and(|(key, _)| self.body_handles[from as usize] == key)
        {
            self.install_body_motion(Some(to))?;
            CharacterEntryEnvironment::reset_body_motion(self)?;
            CurrentAnimationProc(&mut self.motions, self.now_ms)?;
        }
        Ok(())
    }

    /// 从所属职业 CHR 建立真实主体池，攻击资料仍按本表下标分别缓存。
    pub fn load(
        archive: &Archive,
        path: &str,
        attributes: RuntimeAttributes,
        jump_frames: JumpFrames,
        now_ms: i32,
        dash_attack_deceleration_frame: i32,
    ) -> Result<Self> {
        let motions = CharacterMotionPlayer::load(archive, path, now_ms)?;
        let body_handles = motions.body_motions().map(|(key, _)| key).collect();
        let mut result = Self {
            local_notices: Vec::new(),
            statuses: super::active_status::ActiveStatuses::load(archive)?,
            end_of_casting: None,
            character_hit_info: None,
            attack_hit_pause_attribute: 1.,
            class_hit_scale:1.,
            gunner_weapon: None,
            weapon_mastery: Default::default(),
            worn_ids: [0; 23],
            equipment_attacks: Vec::new(),
            attack_changes: Vec::new(),
            equipment_damage: Default::default(),
            enchantments: Vec::new(),
            status_enchantment: None,
            weapon_attack_change: None,
            weapon_colors:Vec::new(),
            death_sound: String::new(),
            sounds: CharacterSounds::default(),
            weapon_wav: Vec::new(),
            worn_weapon:None,
            frame_sounds: Vec::new(),
            motions,
            body_handles,
            attack_motion: None,
            attack_handles: Vec::new(),
            attack_selections: BTreeMap::new(),
            attributes,
            jump_frames,
            facing: MovementDirection::Right,
            input_directions: [MovementDirection::Stopped; 2],
            now_ms,
            state_started_ms: now_ms,
            equipment_state_entries: 0,
            shortcut_down: [false;12],
            animation_percent: 100.0,
            surface: MovementSurface::default(),
            scene_present: false,
            outputs: Vec::new(),
            availability_changed: false,
            temporary_levels_cleared: false,
            dash_attack_deceleration_frame,
        };
        for index in 0..result.motions.normal_attack_count() {
            result.load_attack(archive, AttackSelection::Normal(index))?;
        }
        for selection in [AttackSelection::Jump, AttackSelection::Dash] {
            result.load_attack(archive, selection)?;
        }
        Ok(result)
    }
    /// 4498C0 的警告音不带角色坐标。
    pub fn alert(&mut self) {
        self.outputs.push(ActionOutput::GlobalSound("ALERT_1".into()));
    }

    /// +68C 经 +118 播放对象语音。技能和穿戴冷却共用。
    pub fn cool_time_failure(&mut self) {
        self.play(self.sounds.cool_time);
    }

    /// +688 使用无坐标的 4498C0，缺材料和 MP 不足共用。
    pub fn resource_failure(&mut self) {
        self.outputs.push(ActionOutput::GlobalSound(self.sounds.no_mana.into()));
    }

    /// 对象播放入口 4A5F60 过滤空标签。保留各次调用顺序和相同名称的独立请求。
    pub fn play(&mut self, tag: &str) {
        if !tag.is_empty() {
            self.outputs
                .push(ActionOutput::SoundResource(tag.to_owned()));
        }
    }
    /// 4E40CA..4E412F 的 CHR 表越界和空槽均不替换成其他武器的声音。
    pub(crate) fn weapon_sound(&self, slot: usize) -> String {
        self.weapon_wav.get(slot).cloned().unwrap_or_default()
    }
    /// 给当前攻击资料副本安装命中声音，空挥时只播挥动声。
    pub(crate) fn weapon_attack(&mut self, swing: usize, hit: usize) {
        self.play(&self.weapon_sound(swing));
        self.motions.attack.hit_wav = self.weapon_sound(hit);
    }
    /// 职业更新中的主体帧下限与一次性标志。提前离开时不再交付。
    pub(crate) fn sound_at_frame(&mut self, frame: i32, tag: impl Into<String>) {
        self.frame_sounds.push((frame, FrameSound::Tag(tag.into())));
    }
    /// 71BE5A、71CDBC 先检查帧，再向角色查询武器。和固定标签共用一次性帧事件。
    pub(crate) fn sound_at_frame_with(&mut self, frame: i32, resolve: fn(&Self) -> Option<&'static str>) {
        self.frame_sounds.push((frame, FrameSound::AtPlayback(resolve)));
    }
    /// 切换或重入动作只清未触发的帧请求，已产生的声音仍要交付。
    pub(crate) fn reset_frame_sounds(&mut self) {
        self.frame_sounds.clear();
    }
    /// 读取真实主体帧，跨帧时也只发一次。暂停和同帧刷新不会重复发声。
    pub(crate) fn advance_frame_sounds(&mut self) {
        if self.frame_sounds.is_empty() {
            return;
        }
        let Some(body) = self.motions.motion_snapshot() else {
            return;
        };
        let mut sounds = std::mem::take(&mut self.frame_sounds);
        sounds.retain(|(frame, sound)| {
            if GetCurrentFrameIndex(&body) < *frame {
                return true;
            }
            match sound {
                FrameSound::Tag(tag) => self.play(tag),
                FrameSound::AtPlayback(resolve) => {
                    if let Some(tag) = resolve(self) {
                        self.play(tag);
                    }
                }
            }
            false
        });
        self.frame_sounds = sounds;
    }
    /// 职业额外攻击同样使用共同 ATK 装载器；安装时始终复制并清除两份命中历史。
    pub fn load_attack(
        &mut self,
        archive: &Archive,
        selection: AttackSelection,
    ) -> Result<Option<u32>> {
        if let Some(handle) = self.attack_selections.get(&selection) {
            return Ok(Some(*handle));
        }
        let Some(attack) = self.motions.attack_resource(archive, selection)?.cloned() else {
            return Ok(None);
        };
        let handle = u32::try_from(self.attack_handles.len())?;
        self.attack_handles.push(attack);
        self.attack_selections.insert(selection, handle);
        Ok(Some(handle))
    }
    /// 通过类型化资源身份查内部句柄，空资源不会回退到列表首项。
    pub fn motion_handle(&self, action: ActionMotion, index: usize) -> Option<u32> {
        self.body_handles
            .iter()
            .position(|key| *key == BodyMotion { action, index })
            .and_then(|index| u32::try_from(index).ok())
    }
    /// 当前主体只暴露同一时钟，绘制方据此同步装备帧，不另开攻击计时器。
    pub fn current_motion(&self) -> Option<(BodyMotion, &crate::animation::CNRDAnimation)> {
        GetCurrentAnimation(&self.motions)
    }
    /// 外部接入方按顺序消费真实动作输出，资源层不伪造声音已播放或特效已绘制。
    pub fn drain_outputs(&mut self) -> Vec<ActionOutput> {
        std::mem::take(&mut self.outputs)
    }
}
impl MovementEnvironment for CharacterResources {
    /// 原 4C8EB0 按四种来源读取已求值属性。
    fn rate_for_source(&mut self, source: i32) -> i32 {
        use super::movement_control::RateSource;
        match source {
            n if n == RateSource::Movement as i32 => self.attributes.movement_speed,
            n if n == RateSource::Attack as i32 => self.attributes.attack_speed,
            n if n == RateSource::JumpAttack as i32 => self.attributes.jump_attack_speed,
            n if n == RateSource::Cast as i32 => GetCastSpeed(&self.attributes),
            _ => 1000,
        }
    }
    /// 真正修改当前 CNRDAnimation 的速度，帧、攻击框与绘制读取同一结果。
    fn set_animation_speed(&mut self, percent: f32) -> Result<()> {
        self.animation_percent = percent;
        self.motions.change_speed(percent, self.now_ms)?;
        self.statuses.change_hit_speed(percent, self.now_ms)
    }
    /// 输入方向由当前共享检查器采样后提供。
    fn input_direction(&mut self, axis: usize) -> MovementDirection {
        self.input_directions[axis]
    }
}
impl ActionEntryEnvironment for CharacterResources {
    /// 4BAA60 的公共状态门与命中、移动、绘制读取同一个活动对象。
    fn has_status(&mut self, status: i32) -> bool {
        super::active_status::ActiveStatus::from_id(status).is_ok_and(|k| self.statuses.has(k))
    }
    /// 声音输出由客户端统一设备消费者处理。
    fn stop_sound_group(&mut self, group: i32) {
        self.outputs.push(ActionOutput::StopSoundGroup(group));
    }
    /// 主体句柄来自实际 CHR 的动作和下标。
    fn body_motion(&mut self, motion: ActionMotion, index: i32) -> Option<u32> {
        if let Some((action, extra, _)) = self.attack_motion
            && action == motion
        {
            let body = GetCustomAni(&self.motions, extra)?;
            return self.motion_handle(ActionMotion::Extra, extra).or_else(|| {
                let id = u32::try_from(self.body_handles.len()).ok()?;
                self.body_handles.push(body);
                Some(id)
            });
        }
        usize::try_from(index)
            .ok()
            .and_then(|index| self.motion_handle(motion, index))
    }
    /// 当前装入的六职业 CHR 使用独立 ANI，未装入复合实例时明确返回空。
    fn compound_motion(&mut self, _motion: ActionMotion, _index: i32) -> Option<u32> {
        None
    }
    /// 原主体选择和调速分开；选择本身不重置原实例的播放状态。
    fn install_body_motion(&mut self, motion: Option<u32>) -> Result<()> {
        let motion = motion
            .map(|handle| {
                self.body_handles
                    .get(handle as usize)
                    .copied()
                    .context("invalid body motion handle")
            })
            .transpose()?;
        self.motions.setCurrentAnimation(motion)?;
        self.motions
            .change_speed(self.animation_percent, self.now_ms)?;
        Ok(())
    }
    /// 不能将未实现的非空复合句柄静默当作独立动画。
    fn install_compound_motion(&mut self, motion: Option<u32>) -> Result<()> {
        ensure!(
            motion.is_none(),
            "compound character animation is not loaded"
        );
        Ok(())
    }
    /// 判断实际选中的主体实例。
    fn has_body_motion(&self) -> bool {
        GetCurrentAnimation(&self.motions).is_some()
    }
    /// 当前资源所有者没有复合实例。
    fn has_compound_motion(&self) -> bool {
        false
    }
    /// 三张攻击表分别按所属类型查找，编号不会与主体句柄混用。
    fn attack_info(&mut self, motion: ActionMotion, index: i32) -> Option<u32> {
        if let Some((action, _, Some(attack))) = self.attack_motion
            && action == motion
        {
            return Some(attack);
        }
        let selection = match motion {
            ActionMotion::NormalAttack => AttackSelection::Normal(usize::try_from(index).ok()?),
            ActionMotion::JumpAttack => AttackSelection::Jump,
            ActionMotion::DashAttack => AttackSelection::Dash,
            _ => return None,
        };
        self.attack_selections.get(&selection).copied()
    }
    /// 安装当前实际攻击资料，无论来源是否重复都清理攻击历史。
    fn install_attack_info(&mut self, attack: Option<u32>) -> Result<()> {
        let attack = attack
            .map(|handle| {
                self.attack_handles
                    .get(handle as usize)
                    .cloned()
                    .context("invalid attack info handle")
            })
            .transpose()?;
        SetCurrentAttackInfo(self, attack.as_ref());
        Ok(())
    }
    /// 属性所有者提供已经求值的逐轴修正。
    fn axis_modifier(&mut self, axis: usize) -> f32 {
        self.attributes.axis_modifiers[axis]
    }
    /// 职业接口提供自身跳跃帧，公共环境不判断职业编号。
    fn jump_frames(&mut self) -> JumpFrames {
        self.jump_frames
    }
    /// 角色朝向与水平物理方向分别持有。
    fn facing(&mut self) -> MovementDirection {
        GetDirection(self)
    }
    /// CHR 跳跃速度及属性修正的实际结果。
    fn jump_speed(&mut self) -> i32 {
        self.attributes.jump_speed
    }
    /// 当前属性所有者提供的重量。
    fn weight(&mut self) -> i32 {
        GetObjectWeight(&self.attributes)
    }
    /// 复用已逐指令核对的公共重力计算。
    fn gravity_acceleration(&mut self, fixed: bool) -> Result<i32> {
        self.attributes.gravity.acceleration(fixed)
    }
    /// 主体定位与碰撞几何共用同一时间轴。
    fn seek_body_frame(&mut self, frame: i32) -> Result<()> {
        self.motions.seek_frame(frame, self.now_ms)?;
        Ok(())
    }
    /// 非空复合动画尚未装入，不能伪造定位成功。
    fn seek_compound_frame(&mut self, _frame: i32) -> Result<()> {
        anyhow::bail!("compound character animation is not loaded")
    }
    /// 暂停与恢复真正的主体时钟。
    fn pause_body_motion(&mut self, paused: bool) -> Result<()> {
        self.motions.set_paused(paused, self.now_ms)?;
        Ok(())
    }
    /// 当前没有复合实例。
    fn pause_compound_motion(&mut self, _paused: bool) -> Result<()> {
        anyhow::bail!("compound character animation is not loaded")
    }
    /// 重复进入动作时复位同一主体实例。
    fn restart_body_motion(&mut self) -> Result<()> {
        self.motions.restart(self.now_ms)
    }
    /// 保存动作声音事件，不能在动作逻辑中操作音频设备。
    fn play_action_sound(&mut self, sound: ActionSound) {
        self.play(match sound {
            ActionSound::JumpStart => "JUMP_START",
            ActionSound::JumpEnd => "JUMP_END",
            ActionSound::CharacterJumpStart => self.sounds.jump,
            ActionSound::SpecialJumpStart => self.sounds.back_step,
            // 六份初始构造表的 +2070 均写入空串。
            ActionSound::CharacterJumpEnd => "",
            ActionSound::JumpAttack => self.sounds.jump_attack,
        });
    }
    /// 声明声音保持原资源名。
    fn play_attack_sound(&mut self, sound: &str) {
        self.play(sound);
    }
    /// 普通站立角色没有外部高度约束。
    fn standing_height_constraint(&mut self) -> i32 {
        0
    }
    /// 无约束时该返回值不会被公共入口读取。
    fn standing_height_target(&mut self) -> i32 {
        0
    }
    /// 场景所有者明确设置关联状态。
    fn has_scene(&self) -> bool {
        self.scene_present
    }
    /// 落地特效请求交给客户端对象消费者。
    fn emit_landing_effect(&mut self) -> Result<()> {
        self.outputs.push(ActionOutput::LandingEffect);
        Ok(())
    }
    /// 统一输出恢复通知，保留公共入口时序。
    fn notify_damage_recovery(&mut self) {
        self.outputs.push(ActionOutput::DamageRecovered);
    }
    /// 状态计时器基于当前对象毫秒时钟。
    #[allow(non_snake_case)]
    fn ResetStateTimer(&mut self) {
        self.state_started_ms = self.now_ms;
    }
    /// 没有注册观察者的槽位不产生额外业务；装备和附加效果后续由其自身容器注册。
    fn state_entered(
        &mut self,
        _slot: usize,
        _state: CharacterState,
        _actor: &mut CommonActionState,
    ) {
    }
}
impl CharacterEntryEnvironment for CharacterResources {
    /// 当前资源属于本地控制实例，远端实例使用自己的控制环境。
    fn is_local_actor(&self) -> bool {
        true
    }
    /// 奔跑结束通知保持原后处理顺序。
    fn notify_running_ended(&mut self) {
        self.outputs.push(ActionOutput::RunningEnded);
    }
    /// 读取场景所有者的地形参数。
    fn running_surface(&mut self) -> Result<MovementSurface> {
        Ok(self.surface)
    }
    /// 循环声仍交统一输出消费者。
    fn play_running_loop(&mut self, resource: &str) {
        self.outputs
            .push(ActionOutput::RunningLoop(resource.to_owned()));
    }
    /// 冲刺攻击使用职业声音声明。
    fn play_dash_attack_sound(&mut self) {
        self.play(self.sounds.dash_attack);
    }
    /// 使用当前实际速度下的 ANI 帧时间，避免按任意固定时长减速。
    fn dash_attack_deceleration_time(&mut self) -> Result<i32> {
        Ok(GetFrameStartTime(
            GetCurrentAnimation(&self.motions)
                .context("dash attack body missing")?
                .1,
            self.GetDashAttackSlideStopFrame(),
        ))
    }
    /// 4EADEA、4F1CB6 装入角色 +2490，+600 → 7A7D10 取出独立 Rest 实例。
    fn scene_waiting_body_motion(&mut self) -> Option<u32> {
        self.motion_handle(ActionMotion::Rest, 0)
    }
    /// 当前基础验证场景沿用普通等待动作。
    fn scene_kind(&mut self) -> i32 {
        1
    }
    /// 复位接口与重建接口仍操作同一个实例。
    fn reset_body_motion(&mut self) -> Result<()> {
        self.motions.restart(self.now_ms)
    }
    /// 所有者在角色入口返回后立即刷新同一套技能/指令对象，不能创建第二份允许状态。
    fn refresh_skill_availability(&mut self, _actor: &mut CommonActionState) -> Result<()> {
        self.availability_changed = true;
        Ok(())
    }
    /// 4E992C 的十九槽循环只登记一次，穿戴表由 EquipmentEffects 按顺序分派。
    fn character_state_event(&mut self, slot: usize, _actor: &mut CommonActionState) {
        if slot == 0 {
            self.equipment_state_entries = self.equipment_state_entries.wrapping_add(1);
        }
    }
    /// 动作环境借用结束后由角色立即恢复穿戴等级。
    fn recalculate_skill_levels(&mut self) -> Result<()> {
        self.temporary_levels_cleared = true;
        Ok(())
    }
}
impl GroundMotionEnvironment for CharacterResources {
    /// 当前没有已装入的复合资源。
    fn current_compound_motion(&self) -> Option<u32> {
        None
    }
    /// 不允许把复合复位静默映射到主体复位。
    fn reset_compound_motion(&mut self) -> Result<()> {
        anyhow::bail!("compound character animation is not loaded")
    }
    /// 步行和奔跑读取同一场景地形。
    fn walking_surface(&mut self) -> Result<MovementSurface> {
        Ok(self.surface)
    }
    /// 保存原步行循环声音请求。
    fn play_walking_loop(&mut self, resource: &str) {
        self.outputs
            .push(ActionOutput::WalkingLoop(resource.to_owned()));
    }
}
