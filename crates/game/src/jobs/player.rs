//! 六职业共用的角色构造、控制和通知接收。
mod shortcut;
mod skill_install;
mod load;
mod attributes;
mod update;
mod notifications;
mod grabs;
mod room;
mod state;
use crate::global::animation::{CreateAnimation, CurrentAnimationProc, GetCurrentAnimation, IsEnd, ProcAnimation, Rewind};
use crate::global::attack::SetCustomDamageType;
use crate::global::effects::{EndDrawCastGauge, flashScreen};
use crate::global::motion::GetOppositeDirection;
use crate::global::object::{
    GetDirection, GetObjectTime, GetObjectWeight, GetState, GetYPos, GetZPos,
    IsAiCharacter, IsMyControlObject, getJob,
};
use crate::global::skill::{GetLevelData, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
mod context;
mod creation;
pub use creation::SPEAR_OF_VICTORY;
#[path = "fighter/common/projectiles/character/mod.rs"]
mod fighter_projectiles;
mod revival;
mod skill_effect;
mod state_layers;
pub(crate) use skill_effect::dispatch_target_effect;
mod outgoing_effect;
pub use skill_effect::{dispatch_character_effect,dispatch_profession_effect};
pub use context::{ContextCommand, ContextSkills, ShortcutStatus};

use crate::combat::target_kind::TargetKind;
use super::{BasicJob, basic::LaunchPhase};
use super::gunner::Gunner;
use super::melee::MeleeEnd;
use crate::{
    animation::{AnimationClip, CNRDAnimation},
    character::{
        StateRequest,
        weapon::WeaponSubType,
        action_entry::{ActionEntryEnvironment, ActionEntryRequest},
        casting::Casting,
        character_entry::CharacterActionState,
        input::CharacterInputBindings,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::{CharacterRuntime, RuntimeDefinition},
        runtime_resources::RuntimeAttributes,
        skill_control::PlayerSkillControl,
        skill_use::{SkillShortcut, SkillUseOptions, SkillUseState},
        state::{CharacterState, PauseKind},
    },
    combat::mp::MpState,
    jobs::CharacterJob,
    physics::GravityParameters,
    skill::{
        CNRDSkill, CoolTimeRequest, SkillDataTables, SkillDocuments, SkillModifierChain,
        SkillModifierSlot,
    },
    world::CNRDMap,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::{
    Archive, ani::Animation, appearance::numbered_paths, character::Document,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[derive(Clone)]
pub struct EffectAnimation {
    pub variation: Option<[u32;2]>,
    /// 4A8C30 的地面标志与层号独立，交给地图的地面遍历。
    pub ground: bool,
    /// AD79D0 仅覆盖该附层的帧透明度。
    pub alpha: Option<u8>,
    pub layer: i32,
    pub path: String,
    pub animation: CNRDAnimation,
    pub attached: bool,
    pub offset: [i32; 2],
    pub scale: f32,
}
impl EffectAnimation {
    /// 预载和直接解析的实例共用未挂接时的图层属性，不改变各自的首帧时钟。
    fn detached(path: String, layer: i32, animation: CNRDAnimation) -> Self {
        Self {
            variation: None,
            ground: false,
            alpha: None,
            layer,
            path,
            animation,
            attached: false,
            offset: [0; 2],
            scale: 1.,
        }
    }

    /// 直接读取职业 ANI，不提前执行播放期的第一帧回调。
    pub(in crate::jobs) fn load(a: &Archive, path: String, layer: i32, now: i32) -> Result<Self> {
        let source = Animation::parse(&a.read(&path)?)?;
        let clip = Arc::new(AnimationClip::from_animation(&source)?);
        Ok(Self::detached(path, layer, CreateAnimation(clip, now)?))
    }

    /// 预载角色附层，独立时钟暂不挂接。实际发动时再继承当时的主体速度。
    pub(in crate::jobs) fn cached(a: &Archive, path: &'static str, layer: i32, now: i32) -> Result<Self> {
        let animation = crate::passive_object::EffectClip::load(a, path)?.start(now)?;
        Ok(Self::detached(path.into(), layer, animation))
    }

    /// A275 6FD8D0 → ADB0B0 按已选实例解除挂接。职业缓存仍拥有实例及播放进度。
    #[allow(non_snake_case)]
    pub(super) fn removeLayerAnimation(&mut self) {
        self.attached = false;
    }

    /// 附层独立推进，先提取本次声音，只有声明结束即撤下的实例才解除挂接。
    fn advance_attached(&mut self, now_ms: i32, play: impl FnOnce(&str)) -> Result<()> {
        if !self.attached {
            return Ok(());
        }
        ProcAnimation(&mut self.animation, now_ms)?;
        if let Some(tag) = self.animation.take_frame_sound() {
            play(tag);
        }
        if IsEnd(&self.animation) && self.animation.detach_on_finish {
            self.removeLayerAnimation();
        }
        Ok(())
    }

    /// 4C9216..4C9250 只向 +104 末参为真的在场附层通知新速度，沿用当前进度。
    pub(super) fn inherit_speed(&mut self, r: &CharacterRuntime) -> Result<()> {
        if self.attached {
            self.animation.setSpeedRate(r.resources.animation_percent, r.resources.now_ms)?;
        }
        Ok(())
    }
}
/// 521B70 的跟随对象保留创建时的方向与相对坐标，使用自身的播放时钟。
pub struct FollowingEffect {
    pub variation: [u32; 2],
    pub path: String,
    pub animation: CNRDAnimation,
    pub mirrored: bool,
    pub offset: [i32; 3],
}
/// 世界坐标动画可依附指定对象槽，槽撤销前允许停留在末帧。贴地层按原屏幕地面线裁剪。
pub struct StationaryEffect {
    /// 4C9F20 → 5797D0 分别在角色主体前后调用世界坐标附层的绘制入口。
    pub behind_body: bool,
    pub slot:Option<usize>,
    pub clip_ground:bool,
    pub variation:[u32;2],
    pub path:String,
    pub animation:CNRDAnimation,
    pub mirrored:bool,
    pub position:[i32;3],
}
/// 785C3E 的控制方向和 785CDA 的牵引参数各自有独立的有效期。
pub(crate) struct SuctionTarget {
    pub owner: [u16;2],
    pub face_right: bool,
    pub movement: Option<([i32;2],[i32;2])>,
}

/// 复用同一动画时钟绘制的附加图像，逐份指定相对锚点、帧、倍率及透明度。
pub struct RepeatedFrame {
    pub slot: usize,
    pub offset: [i32; 2],
    pub frame: usize,
    pub scale: f32,
    pub alpha: u8,
}

mod zoom;
pub use zoom::ZoomFrame;
pub struct PlayerEffects {
    pub(super) priest_evil: Option<Box<super::priest::evil::Evil>>,
    camera_zoom:Option<zoom::CameraZoom>,
    /// 4EA0EA 在切换动作前保存技能号与朝向，由同一画面的插图管理器消费。
    pub skill_cutscenes: Vec<(i32, crate::character::movement::MovementDirection)>,
    pub repeated: Vec<RepeatedFrame>,
    pub body_overlay: Option<(i16, [u8;4])>,
    /// AD8760 在指定前景附层之前按纯色重绘完整外观，不改原图的着色与时钟。
    pub body_pass: Option<(usize, [u8; 4])>,
    pub equipment_alpha: Option<u8>,
    /// 7A6F80 读取 +2134 的伪装开关，独立于同队显示的透明度下限。
    pub camouflaged: bool,
    pub motion_color: Option<[u8;4]>,
    pub action_color: Option<crate::action::ColorEffect>,
    /// 5797D0 前后景附加动画使用独立时钟和屏幕偏移，换动作时保留。
    pub status_layers: Vec<EffectAnimation>,
    pub following: Vec<FollowingEffect>,
    /// 独立世界坐标，角色转向和移动时不跟随。
    pub stationary: Vec<StationaryEffect>,
    pub flying: Vec<(StationaryEffect,u8)>,
    /// 51F090 的独立对象在场景中按组首的当前 Y 排序，后面各层只参与这一组的绘制。
    pub flying_objects: Vec<std::ops::Range<usize>>,
    pub afterimages: Vec<crate::character::action_effects::Afterimage>,
    /// 5E09B0 的两组独立延时帧，按 Y 与角色比较后交给主体前后两次绘制。
    pub shadow_boxers: Vec<(crate::character::action_effects::Afterimage, CNRDAnimation)>,
    pub frame_afterimages: Option<crate::character::action_effects::FrameAfterimages>,
    pub tails: Vec<crate::character::action_effects::CNDrawTail>,
    pub flashes: Vec<crate::character::action_effects::FlashScreen>,
    /// 600FC9 第二参数为零的全屏请求不检查发生点的投影，寿命仍由 FlashScreen 管理。
    screen_flashes: Vec<crate::character::action_effects::FlashScreen>,
    pub screen_animations: Vec<crate::character::action_effects::ScreenAnimation>,
    pub mono_layer: Option<crate::character::action_effects::MonoLayer>,
    pub(crate) bursts: Vec<(&'static str, [i32; 3], bool, i32)>,
    pub recovery: Vec<crate::character::recovery::RecoveryVisual>,
    pub animations: Vec<EffectAnimation>,
    /// 只有动作独占的临时槽可以复用，缓存层索引在重载技能后仍然有效。
    state_layers: Vec<state_layers::Slot>,
    /// 由附加状态控制的层使用自己的时钟，不能在角色换动作时撤销。
    pub(crate) persistent_slots: std::collections::BTreeSet<usize>,
    /// 浮空铲和空中射击复用的角色附层。
    pub(crate) gunner_layers: Option<[usize; 2]>,
    pub(crate) launcher_buff: Option<std::ops::Range<usize>>,
    pub(crate) ranger_layers: Option<usize>,
    melee_start: usize,
    pub(super) melee_end: usize,
    pub body: crate::character::action_effects::ActionEffects,
}
impl PlayerEffects {
    /// A781 的角色状态附层。只为本次动作新建实例，随主体当前速度起播，不改动缓存附层。
    #[allow(non_snake_case)]
    pub(in crate::jobs) fn AddStateLayerAnimation(
        &mut self,
        r: &CharacterRuntime,
        layer: i32,
        clip: &crate::passive_object::EffectClip,
        offset: [i32; 2],
    ) -> Result<()> {
        let mut effect = EffectAnimation {
            variation: None,
            ground: false,
            alpha: None,
            layer,
            path: clip.path.into(),
            animation: clip.start(r.resources.now_ms)?,
            attached: true,
            offset,
            scale: 1.,
        };
        effect.inherit_speed(r)?;
        self.push_state_layer(GetState(&r.action), effect);
        Ok(())
    }

    /// 600F60 的第二个参数决定是否检查视口。保留全屏闪光的真实发生点，画面外不会抑制全屏分支。
    pub(crate) fn flash_screen(&mut self, check_view: bool, flash: crate::character::action_effects::FlashScreen) {
        if check_view { crate::global::effects::addFlashScreen(&mut self.flashes, flash); } else { crate::global::effects::addFlashScreen(&mut self.screen_flashes, flash); }
    }

    /// 652870 跳到闪屏的最后一段，或按 +64(0) 直接注销。保留同帧其他来源的实例。
    pub(crate) fn finish_screen_flash(&mut self, src: crate::character::action_effects::FlashScreen, fade: Option<i32>) {
        let Some(i) = self.screen_flashes.iter().position(|f| f.origin==src.origin && f.start==src.start
            && f.spans==src.spans && f.layer==src.layer && f.rgba==src.rgba && f.effect==src.effect) else {return};
        if let Some(now)=fade {
            self.screen_flashes[i].fadeOut(now);
        } else {self.screen_flashes.remove(i);}
    }

    /// 600FCE 跳到 601004 时不经过投影边界。两路仍交由相同的动画采样与混色层绘制。
    pub fn visible_flashes(&self, in_view: impl Fn([i32; 3]) -> bool)
        -> impl Iterator<Item=&crate::character::action_effects::FlashScreen> {
        self.flashes.iter().filter(move |f| in_view(f.origin)).chain(&self.screen_flashes)
    }

    /// 将已独立登记的连续区段从角色层排除，避免角色与场景各画一次。
    pub fn attached_flying(&self) -> impl Iterator<Item = (&StationaryEffect, Option<u8>)> {
        let mut groups = self.flying_objects.iter().peekable();
        self.flying.iter().enumerate().filter_map(move |(i, (e, a))| {
            while groups.peek().is_some_and(|group| group.end <= i) {
                groups.next();
            }
            (!groups.peek().is_some_and(|group| group.contains(&i))).then_some((e, Some(*a)))
        })
    }

    /// 原 4BBD80 继承角色播放速度，按主体已过去的时间选择首个可见帧。
    pub(super) fn attach(&mut self, r: &CharacterRuntime, scale: f32, elapsed: i32) -> Result<()> {
        Self::start(
            &mut self.animations[..self.melee_start],
            r,
            scale,
            elapsed,
            [0; 2],
        )
    }
    /// 额外近战动作只挂接自己的图层，角色打断时由状态退出撤销。
    pub(super) fn attach_melee(
        &mut self,
        r: &CharacterRuntime,
        scale: f32,
        offset: [i32; 2],
    ) -> Result<()> {
        Self::start(
            &mut self.animations[self.melee_start..self.melee_end],
            r,
            scale,
            0,
            offset,
        )
    }
    /// 原 +104 可只挂接当前动作声明的连续图层，其他缓存动作不会一并出现。
    pub(super) fn attach_melee_range(&mut self,r:&CharacterRuntime,scale:f32,offset:[i32;2],range:std::ops::Range<usize>)->Result<()> {
        Self::start(&mut self.animations[self.melee_start+range.start..self.melee_start+range.end],r,scale,0,offset)
    }
    /// 4DFD50 先拆掉同组的四层和声音组 17，再以 100% 速度挂普通或满蓄的两个独立时钟。
    pub(super) fn melee_charge_group(&mut self, r: &mut CharacterRuntime, first: usize,
        full: Option<bool>, offset: [i32; 2]) -> Result<()> {
        self.charge_group(r,self.melee_start+first,full,offset)
    }

    /// 4DFD50 角色的普通与满蓄层使用相同入口，允许近战组之外的职业动作登记首槽。
    pub(super) fn charge_group(&mut self,r:&mut CharacterRuntime,start:usize,
        full:Option<bool>,offset:[i32;2])->Result<()> {
        r.resources.stop_sound_group(17);
        let group = &mut self.animations[start..start + 4];
        for e in &mut *group { e.removeLayerAnimation(); }
        let Some(full) = full else {return Ok(())};
        let index = usize::from(full) * 2;
        for e in &mut group[index..index + 2] {
            Rewind(&mut e.animation, r.resources.now_ms)?;
            e.animation.set_speed(100.)?;
            ProcAnimation(&mut e.animation, r.resources.now_ms)?;
            e.attached = true;
            e.offset = offset;
            e.scale = 1.;
        }
        if full {
            r.resources.play("ENERGY_CHARGE_END");
        } else {
            r.resources.outputs.push(crate::character::runtime_resources::ActionOutput::StatusLoop("ENERGY_CHARGE".into(),17));
        }
        Ok(())
    }

    /// +104 的独立附层跨动作保留，到自身 ANI 结束时由公共帧更新撤下。
    pub(super) fn attach_persistent_melee(&mut self,r:&CharacterRuntime,index:usize)->Result<()> {
        self.persistent_slots.insert(self.melee_start+index);
        self.attach_melee_range(r,1.,[0;2],index..index+1)
    }
    /// 类的运行时帧参数只修改本实例图层，不污染原 ANI 缓存。
    pub(super) fn melee_layer_mut(&mut self,index:usize)->Option<&mut EffectAnimation> {
        self.animations.get_mut(self.melee_start+index).filter(|_|self.melee_start+index<self.melee_end)
    }
    /// 5BA390 捕获当前已挂接附层，顺序交给既有负层、主体、非负层绘制消费者。
    pub(super) fn snapshot_layers(&self)->Vec<(i32,String,[u32;2])> {
        let mut layers:Vec<_>=self.animations.iter().filter(|e|e.attached)
            .map(|e|(e.layer,e.path.clone(),e.variation.unwrap_or([0;2]))).collect();
        layers.sort_by_key(|e|e.0);layers
    }
    /// 连续动作逐段切换缓存，仅启动当前阶段的一层。
    pub(crate) fn phase(&mut self, r: &CharacterRuntime, index: usize) -> Result<()> {
        self.clear_phase();
        let i = self.melee_start + index;
        let layer = self
            .animations
            .get_mut(i..=i)
            .context("missing phase animation")?;
        Self::start(layer, r, 1., 0, [0; 2])
    }
    /// 离开状态时同时解除提前打断和仍在循环的图层。
    pub(crate) fn clear_phase(&mut self) {
        self.clear_layers_from(self.melee_start);
    }
    /// 浮空动作从首层开始，其他近战从各自起始槽开始，均保留持久层。
    pub(super) fn clear_layers_from(&mut self, start: usize) {
        for (i, layer) in self.animations.iter_mut().enumerate().skip(start) {
            if !self.persistent_slots.contains(&i) { layer.removeLayerAnimation(); }
        }
    }
    /// 使用角色的动画速度和当前时钟重启所选图层。
    pub(super) fn start(
        layers: &mut [EffectAnimation],
        r: &CharacterRuntime,
        scale: f32,
        elapsed: i32,
        offset: [i32; 2],
    ) -> Result<()> {
        let now = r.resources.now_ms;
        for e in layers {
            e.offset = offset;
            e.scale = scale;
            Rewind(&mut e.animation, now)?;
            e.animation.set_speed(r.resources.animation_percent)?;
            e.animation.seek_elapsed(elapsed, now)?;
            ProcAnimation(&mut e.animation, now)?;
            e.attached = !IsEnd(&e.animation);
        }
        Ok(())
    }
}
pub use crate::character::charge::SkillHold;

/// 完整属性重算后的当前值处理。限时上限附加必须在重算前保存比例。
enum AttributeChange {
    Town { level_up: bool },
    Dungeon { level_up: bool },
    MaximumBonus { hp_ratio: f32, mp_ratio: f32 },
}

pub struct PlayerCharacter {
    camera_return: Option<super::camera::Return>,
    /// 上一份完整属性的最终上限。成长通知的临时数值不覆盖它。
    session_maxima: Option<(i32, i32)>,
    pub(crate) equipment_skills: crate::character::equipment_effects::specific::EquipmentSkills,
    skill_table: Option<std::sync::Arc<dnf_pvf::parameter::PvpEqualization>>,
    pub avatar_effect: crate::character::avatar_effect::AvatarEffect,
    pub runtime: CharacterRuntime,
    pub fire_bomb: Option<Box<crate::character::fire_bomb::CNFireBomb>>,
    pub usage: SkillUseState,
    pub(crate) cube_events: std::cell::Cell<Vec<(i32, bool)>>,
    pub skill_environment: PlayerSkillEnvironment,
    pub effects: PlayerEffects,
    pub objects: crate::passive_object::ObjectWorld,
    pub particles: crate::particle_scene::ParticleScene,
    launch_phase: LaunchPhase,
    pub(super) mage:Option<super::mage::native::Mage>,
    pub(crate) priest_actions: super::priest::Actions,
    pub(crate) awakening_recipient: Option<Box<super::priest::crusader::awakening::Recipient>>,
    pub(in crate::jobs) gunner: Option<super::gunner::Gunner>,
    pub(crate) gunner_actions: super::gunner::Actions,
    /// 9447B5 受体尾回调发生时刻，下一次同步受体位置时交给当前拘束。
    held_impact: Option<i32>,
    pub(in crate::jobs) fighter: Option<super::fighter::Fighter>,
    profession: Profession,
    skill_list: String,
    launch_attack: u32,
    weapon: WeaponSubType,
}
enum Profession {
    Swordman(Box<Swordman>),
    Basic(BasicJob),
}
pub use super::swordman::Swordman;
impl Profession {
    /// 只借本职业已有的增益执行器。进入与退出共用职业选择，不借用整个角色。
    fn buff_caster<'a>(
        &self, fighter: Option<&'a mut super::fighter::Fighter>,
        mage: Option<&'a mut super::mage::native::Mage>, priest: &'a super::priest::Actions,
    ) -> super::common::BuffCaster<'a> {
        use super::common::BuffCaster;
        match self {
            Self::Swordman(_) => BuffCaster::Swordman,
            Self::Basic(BasicJob::Fighter) => BuffCaster::Fighter(fighter),
            Self::Basic(BasicJob::Mage) => BuffCaster::Mage(mage.map(|m| &mut m.buffs)),
            Self::Basic(BasicJob::Priest) => BuffCaster::Priest(priest.exorcist.as_deref()),
            Self::Basic(job @ (BasicJob::Gunner | BasicJob::AtGunner)) => BuffCaster::Gunner(*job),
        }
    }

    /// 职业刷新只修改本实例的输入集合。
    fn refresh(&self, r: &mut CharacterRuntime) -> Result<()> {
        match self {
            Self::Swordman(s) => r.refresh_availability(&s.job),
            Self::Basic(j) => j.refresh(r),
        }
    }
}
impl crate::character::grab::GrabTarget for PlayerCharacter {
    /// 已消费的冲击不在观察席重放。
    fn take_held_impact(&mut self) -> Option<i32> {
        self.held_impact.take()
    }

    /// 4FD040 只发布已仲裁的状态，施放与 MP 通知仍在各自的时点确认。
    fn apply_state_notification(
        &mut self, out: Option<&mut Vec<dnf_protocol::nudp::PeerMessage>>,
    ) -> Result<()> {
        PlayerCharacter::apply_state_notification(self, out)
    }
}

impl crate::combat::character_hit::HitCharacter for PlayerCharacter {
    /// 6E0699 寸拳只将有效伤害目标登记到命中表。
    fn body_checks_defense(&self) -> bool {
        self.fighter.as_ref().is_some_and(|f| f.striker.body_checks_defense(&self.runtime))
    }
    /// 73975C 只在本体命中活动对象时比较死亡位。
    fn body_life_event(&mut self,stage:crate::combat::hit_receive::HitCallback,target:[u16;2],position:[i32;3],dead:bool,stuck:bool,controlled:bool)->Result<()> {
        if let Some(mage)=&mut self.mage {
            mage.broom.transform(&mut self.runtime,&mut self.skill_environment.modifier,stage,target,position,dead,stuck,controlled)?;
        }
        Ok(())
    }
    /// 75B280 只处理主体攻击的实际暴击，不接受攻击物件的归属替代。
    fn body_critical_report(&mut self,p:&dnf_protocol::peer::HpDamagePacket,position:[i32;3])->Result<()> {
        self.priest_critical_report(p,position)
    }
    /// 9447F1 → 946C70。这一轮仅限本体，5E0BC0 不检查 STUCK 位。
    fn body_attack_appendages(&mut self,target:[u16;2],position:[i32;3],bounds:crate::collision::CollisionBox)->Result<()> {
        if let Some(s) = &mut self.priest_actions.apparition {
            s.contact(&self.runtime, &mut self.objects, target, position, bounds)?;
        }
        Ok(())
    }
    /// DF2044 的 +264 先校正本次攻击，+268 再按各技能的 STUCK 条件分发。
    /// 主体与目标通知经同一接触框推进攻击后续事件。
    fn body_hit_callback(&mut self,stage:crate::combat::hit_receive::HitCallback,target:[u16;2],position:[i32;3],
        bounds:crate::collision::CollisionBox,stuck:bool,controller:Option<u16>,target_controls:bool)->Result<()> {
        use crate::combat::hit_receive::HitCallback;
        // 6E0D7D 对 STUCK 也更新闪电之舞的目标顺序。怪物和角色在这里合流。
        if stage==HitCallback::Attacker {
            if matches!(self.profession,Profession::Basic(BasicJob::Priest)) {
                self.priest_actions.onAttack_Priest(&mut self.runtime, self.weapon,
                    &mut self.skill_environment.modifier, &mut self.objects,
                    target,position,bounds,stuck,target_controls)?;
            }
            self.dance_contact(target,position)?;
        }
        if let Some(f) = &mut self.fighter {
            match stage {
                HitCallback::AttackerBefore => f.onBeforeAttack_Fighter(
                    &mut self.runtime, &mut self.skill_environment.modifier, target),
                HitCallback::Attacker => f.onAttack_Fighter(
                    &mut self.runtime, &mut self.skill_environment.modifier, &mut self.objects,
                    target, position, bounds, stuck, controller, target_controls)?,
                _ => {}
            }
        }
        Ok(())
    }
    /// 6DF002 只对当前主体攻击按目标实际异常槽调整百分比，物件有自己的参数入口。
    fn adjust_contact_attack(&self, attack:&mut crate::attack::AttackInfo, statuses:Option<&crate::character::active_status::ActiveStatuses>) {
        if let Some(f)=&self.fighter {
            f.suplex.brawler.adjust_contact_attack(&self.runtime,&self.skill_environment.modifier,attack,statuses);
        }
    }
    /// 与怪物相同，实际受击回调登记落地观察，不占用抓取资格。
    fn landing_contact(&mut self,id:[u16;2],landed:bool,z:i32){
        self.jump_contact(id,landed,z);
    }
    /// 75B4A0 只修改当前接触的本体 ATK，后续目标、冲击波和远端重放共用同一条件。
    fn adjust_damage_pose_attack(&self, attack:&mut crate::attack::AttackInfo, z:i32) {
        if let Some(s)=&self.priest_actions.monk {
            s.damage_pose(&self.runtime,&self.skill_environment.modifier,attack,z);
        }
    }
    /// 708125 角色和怪物共用的本体击倒出口。等级与装备取本次受体命中时的值。
    fn body_fall_arguments(&mut self, direction:crate::character::movement::MovementDirection,
        previous:Option<crate::character::state::DamagePhase>) -> Option<Vec<i32>> {
        self.gunner.as_ref()?.melee.as_ref()?.fall_arguments(
            &self.runtime, &mut self.skill_environment.modifier, direction, previous,
        )
    }
    /// CNDecoy的加速与强制17从受体自己的世界输出，远端发射物仍保留原角色来源。
    fn consume_passive_attack(&mut self,object:&mut crate::passive_object::PassiveObject,source:Option<&CharacterRuntime>)->Result<()> {
        object.consume_decoy(&mut self.runtime,&mut self.objects,source)
    }
    /// 72C8A0 在目标控制端同步护盾的 MP 消耗，两条直接受击路径使用相同入口。
    fn remaining_damage_percent(&mut self,damage:i32)->Result<Option<i32>>{
        let Some(mage)=&mut self.mage else{return Ok(None)};
        mage.buffs.absorb(&self.runtime,&mut self.skill_environment,&mut self.usage.mp,damage)
    }
    /// 72CC68 只在受击方仍持有蓄力时调用职业倍率。
    fn modify_damage_percent(&mut self,value:i32)->i32 {
        self.mage.as_ref().map_or(value,|mage|mage.incoming_percent(&self.runtime,&mut self.skill_environment.modifier,value))
    }
    /// 公共命中读取本体的同一个执行器。
    fn runtime(&self) -> &CharacterRuntime {
        &self.runtime
    }
    /// 公共扣血和状态队列直接修改本体。
    fn runtime_mut(&mut self) -> &mut CharacterRuntime {
        &mut self.runtime
    }
    /// 739700 友方角色读取 WhipToCharacter，敌方仍用通常的动作 ATK。
    fn friendly_attack(&self) -> Option<&crate::attack::AttackInfo> {self.whip_friend_attack(false)}
    /// 736982 在命中通知的每个副本安装同一组临时能力。
    fn friendly_contact(&mut self,target:&mut CharacterRuntime) {
        if let Some(effect)=self.whip_effect(false) {
            target.common_skills.attach_whip(effect,target.resources.now_ms);
        }
    }
    /// 控制端的角色和 APC 受击也使用物件命中前后的生命变化。
    fn object_defeated_target(&mut self, index: u32, point: [i32; 3], height: i32) {
        if let Profession::Swordman(s) = &mut self.profession {
            s.techniques.balls.object_defeated_target(&self.runtime, index, point, height);
        }
    }
    /// 4FB722 所取施法者与命中计算共用当前装备修正。
    fn skill_source(&mut self) -> crate::skill::SkillSource<'_> {
        crate::skill::SkillSource { skills: &self.runtime.skills, modifier: &mut self.skill_environment.modifier }
    }
    /// 角色目标和怪物共用物件命中附加入口；职业持有的资源不复制给接收者。
    fn apply_object_appendages(&mut self,object:&crate::passive_object::PassiveObject,
                              target:&mut crate::action::appendage::Appendages,now:i32) {
        if let Some(mage)=&self.mage && let Some(weak)=mage.awakening
            .weak_target(&self.runtime,&mut self.skill_environment.modifier,object,now) {
            target.elemental_weak.attach(weak);
        }
    }
    /// 复用职业自己的防御响应，和上挑的主体类别覆盖分开。
    fn defense_response(
        &mut self,
        attacker: u32,
    ) -> Result<crate::combat::defense_response::DefenseResponse> {
        PlayerCharacter::defense_response(self, attacker)
    }
    /// 579990 的第二参数为实际碰撞源，物件不能借用施放者换招后的 ATK。
    fn defense_against(&mut self, attacker: u32, attack: &crate::attack::AttackInfo) -> Result<crate::combat::defense_response::DefenseResponse> {
        self.query_defense(attacker, Some(attack))
    }
    /// 946D55 同时允许剑士屏障、格斗家受击被动，后者的抽签只在控制端进行。
    fn has_hit_appendages(&self) -> bool {
        self.gunner_actions.has_hit_appendages(&self.runtime)
            || self.runtime.common_skills.barrier.is_some()
            || self.fighter.as_ref().is_some_and(|f| f.blood.active(&self.runtime))
    }
    /// 946D55 在控制端与接收端分别扣一次承受次数，耗尽时同帧解除附加对象。
    fn receive_hit_appendages(&mut self, attack: &crate::attack::AttackInfo, stuck: bool) -> Result<()> {
        match self.profession {
            Profession::Basic(job) if job.gunner() => self.crisis_hit(attack)?,
            Profession::Basic(BasicJob::Fighter) => {
                if let Some(f) = &self.fighter {
                    f.blood.on_hit(&mut self.runtime, &mut self.skill_environment.modifier,
                        &mut self.objects, self.particles.frame(), attack)?;
                }
            }
            _ => {}
        }
        if self.runtime.common_skills.barrier.is_some() {
            let kind = self.runtime.hit_damage_type();
            self.runtime.common_skills.barrier_hit(attack, stuck, kind);
            if self.runtime.common_skills.broken_barrier.is_some()
                && let Profession::Swordman(s) = &mut self.profession {
                s.techniques.advance_keiga(&mut self.runtime, &mut self.effects, &mut self.objects)?;
            }
        }
        Ok(())
    }
    /// 784BB0 角色和怪物投射物使用同一次技能检查、消耗和格挡状态请求。
    fn intercept_projectile(
        &mut self,
        source: &mut crate::passive_object::PassiveObject,
        contact: crate::collision::CollisionBox,
    ) -> Result<bool> {
        let Profession::Swordman(s) = &mut self.profession else { return Ok(false) };
        s.techniques.reflect_guard(
            &mut self.runtime, &mut self.usage, &mut self.skill_environment,
            &mut self.objects, source, contact,
        )
    }
    /// 784D5D 的前置受击查询，读取实际 ATK、接触框和本次命中的种子。
    fn before_defense(&mut self, hit: crate::combat::character_hit::DefenseHit<'_>) -> Result<()> {
        if let Some(s)=&mut self.priest_actions.monk {s.before_hit(&mut self.runtime,hit);}
        if let Some(f) = &mut self.fighter {
            f.flower.try_nen_shield(&mut self.runtime, &mut self.skill_environment.modifier,
                &mut self.effects, &mut self.objects, hit)?;
        }
        if let Some(hawk) = &mut self.gunner_actions.ranger_hawk {
            hawk.before_hit(&mut self.runtime, &mut self.skill_environment.modifier, &mut self.objects, hit)?;
        }
        if let Profession::Swordman(s) = &mut self.profession {
            s.before_defense(&mut self.runtime, &mut self.usage, &mut self.skill_environment, hit)?;
        }
        Ok(())
    }
    /// 786080 调用公共受击处理后，角色控制端才把本次反击发布给攻击对象。
    fn after_defense(&mut self, attacker: [u16; 2]) -> Result<Option<i32>> {
        if let Some(s)=&mut self.priest_actions.monk {s.after_hit();}

        if let Some(f)=&mut self.fighter {f.flower.shield.after_hit(&self.runtime);}
        if let Some(hawk) = &mut self.gunner_actions.ranger_hawk { hawk.finish_hit(); }
        if let Profession::Swordman(s) = &mut self.profession {
            return s.after_defense(
                &mut self.runtime, &mut self.skill_environment.modifier, &mut self.effects,
                &self.objects, attacker,
            );
        }
        Ok(None)
    }
    /// 6E0BE8 使用受击方的防御响应，6E0FE8 另检查 +310 和 4F91C0。
    fn body_status_contact(&mut self,target:&mut dyn crate::combat::character_hit::HitCharacter,bounds:crate::collision::CollisionBox,stuck:bool)->Result<()>{
        if self.has_crusader_attack() && !stuck {
            let t = target.runtime_mut();
            if let Some(id) = t.network_identity
                && !t.hp.dead
            {
                let grounded = GetState(&t.action) != CharacterState::Damage
                    && (t.floating_height > 0 || GetZPos(t) <= 0);
                self.crusader_impact(
                    id,
                    t.position(),
                    t.height,
                    TargetKind::HumanArmor,
                    if grounded {
                        Some(t.knockback_recovery()?)
                    } else {
                        None
                    },
                    &mut t.damage,
                )?;
            }
        }
        self.gunner_body_contact(|| target.runtime().body_target(), bounds, stuck)?;
        if self.tackle_active() && !stuck {
            let defense=target.defense_against(1,&self.runtime.resources.motions.attack)?;
            let t=target.runtime();
            if defense.kind==0 && t.hit_damage_type()==0 && t.resources.motions.body_motion(crate::character::action_entry::ActionMotion::DamageDown,0).is_some()
                && let Some(id)=t.network_identity {self.tackle_body(id)?;}
        }
        self.fighter_body_contact(target, bounds, stuck)
    }
    /// 6E0323 的踏击使用实际接触点和目标脚底纵深，普通命中与 STUCK 都交付。
    fn attack_contact_point(&mut self, bounds: crate::collision::CollisionBox, y: i32) -> Result<()> {
        if let Some(fighter) = &mut self.fighter {
            fighter.attack_contact_point(&mut self.runtime, &mut self.effects, &mut self.objects,
                bounds, y, !IsAiCharacter(&self.skill_environment))?;
        }
        Ok(())
    }
    /// 将原 +48 的组合标识保存在职业状态参数中。
    fn contact(
        &mut self,
        target: &mut dyn crate::combat::character_hit::HitCharacter,
        bounds: crate::collision::CollisionBox,
    ) -> Result<()> {
        // 70A563…70A68D 的 +268 主体回调。DesperadoCrash.atk 的 [damage reaction] 是 [none]。
        if IsMyControlObject(target.runtime())
            && let Some(s) = &self.gunner_actions.desperado
            && let Some(lift) = s.crash_lift(
                &self.runtime,
                &mut self.skill_environment.modifier,
                GetZPos(target.runtime()),
            )
            && crate::character::grab::GrabCheck::IgnoreGrabFlag.contact(target, 1)?
        {
            AddSetStatePacketActiveObject(
                &mut target.runtime_mut().queue,
                CharacterState::Damage,
                vec![4, 0, 0, 0, lift],
                0,
                true,
            );
        }
        self.mage_melee_contact(
            bounds,
            target.runtime().position(),
            target.runtime().network_identity,
        )?;
        if self.mage.is_some()
            && let Some(id) = target.runtime().network_identity
        {
            let t = target.runtime();
            self.chaser_character_hit(
                id,
                GetDirection(&t.resources) == GetDirection(&self.runtime.resources),
            )?;
            self.teana_hit(id, t.position(), t.height)?;
        }
        self.record_palm_body(target)?;
        if self.probing_grab()
            && let Some(id) = target.runtime().network_identity
            // APC 的 13 由施放端发送，副本只记录试探命中的身份，仍须等同一目标的 05。
            && (IsMyControlObject(&self.runtime) && self.runtime.queue.pending.is_none()
                || (!IsMyControlObject(&self.runtime) && (self.skill_environment.modifier.ai.is_some()
                    || target.skill_source().modifier.ai.is_some() || self.holds_until_release()
                    || self.priest_actions.exorcist.as_ref().is_some_and(|x|x.probing(&self.runtime)))))
        {
            use crate::character::grab::GrabCheck;
            let check=self.grab_check();
            // 6DFF98 在 +30C 失败后另查 +310，不绕过职业对 +30C 的覆盖。
            let resisted=check==GrabCheck::IgnoreGrabFlag && self.fighter.is_some()
                && !crate::character::grab::Grab::eligible(target.runtime())
                && target.runtime().skill_effects.grab_guard.strong_count() == 0;
            let eligibility=if resisted {GrabCheck::Hittable}else{check};
            if eligibility.contact(target,1)? {
                let t=target.runtime();
                if !resisted {
                    self.grab_contact_with_state(
                        id,
                        bounds,
                        GetState(&t.action) == CharacterState::Damage,
                        t.resources.statuses.abnormal_count(),
                        t.position(),
                        GetDirection(&t.resources),
                        t.resources.motions.mount_offset(),
                    )?;
                    self.observe_grab_body(id, t.position(), t.height);
                    if self.holds_until_release()
                        && let Some(mage) = &mut self.mage
                    {
                        let key = crate::global::network::GetObjectId(id);
                        mage.battle.attach_spear(key, target.runtime_mut());
                    }
                } else if t.can_receive_checked_hit() {
                    self.grab_resisted(
                        id,
                        t.position(),
                        GetDirection(&t.resources),
                        false,
                        bounds,
                    )?;
                    self.observe_grab_body(id, t.position(), t.height);
                }
            }
        }
        if let Some(id) = target.runtime().network_identity {
            self.dual_contact(id, target.runtime().position(), bounds)?;
        }
        Ok(())
    }
    /// 5B85A0 按 CNShootingStarExp 的原工厂成员清除 CNFireBomb，不按特效名称判断。
    fn passive_contact(&mut self,index:u32) {
        if let Some(bomb) = &mut self.fire_bomb {
            bomb.explosion_contact(index);
        }
    }
    /// 754510 与地下城怪物命中共用同一个施法者的目标。
    fn mark_character(&mut self,target:[u16;2],position:[i32;3],height:i32)->Result<()> {
        self.install_target_it(crate::action::Key::Character(target),position,height)
    }
    /// 4DC770 本体成功且 ATK +1C 有效时尝试武器磨损。77D030 在受击后复位。
    fn hit_notification(
        &mut self,
        callback: crate::combat::hit_receive::HitCallback,
        stuck: bool,
    ) -> Result<()> {
        if callback == crate::combat::hit_receive::HitCallback::Attacker {
            if stuck {
                self.runtime.weapon_stuck()?;
            }
            if let Some(melee) = self.gunner.as_mut().and_then(|g| g.melee.as_mut()) {
                melee.hit(&mut self.runtime, &mut self.skill_environment.modifier, stuck)?;
            }
            if let Some(fighter) = &mut self.fighter {
                fighter.hit(&mut self.runtime, &mut self.effects, stuck, &mut self.objects)?;
            }
            if !stuck && !self.runtime.hp.dead && self.runtime.resources.motions.attack.weapon_damage_apply {
                self.runtime.request_wear(9, -1);
            }
            if let Some(mage) = &mut self.mage {
                mage.onAttack_DashAttack(&mut self.runtime, stuck);
            }
        }
        if callback == crate::combat::hit_receive::HitCallback::TargetAfter {
            if GetState(&self.runtime.action) == CharacterState::Down {
                self.held_impact = Some(self.runtime.resources.now_ms);
            }
            self.effects.body.receive_hit(&self.runtime);
            if let Profession::Swordman(s) = &mut self.profession {
                s.defense.finish_hit();
            }
        }
        Ok(())
    }
}
impl PlayerCharacter {
    /// 5C5650 按当前拘束对象的时钟绘制附层。
    pub fn wave_visuals(&self)->impl Iterator<Item=&crate::passive_object::WorldAnimation>{
        let caster=if let Profession::Swordman(s)=&self.profession{Some(&s.techniques.wave_area)}else{None};
        caster.into_iter().flat_map(|s|s.visuals())
    }
    /// 78D28C、79F129 由施放者统一发出 1A。
    pub(crate) fn take_wave_spin_effects(&mut self)->Vec<dnf_protocol::nudp::PeerMessage>{
        if let Profession::Swordman(s)=&mut self.profession {s.techniques.wave_area.drain()}else{Vec::new()}
    }
    /// 786915 由接收角色验证原技能和阶段。
    pub fn receive_wave_spin_effect(&mut self,p:dnf_protocol::peer::WaveSpinEffect)->Result<bool>{
        let Profession::Swordman(s)=&mut self.profession else{return Ok(false)};
        Ok(s.techniques.wave_area.receive(&self.runtime,&mut self.objects,&mut self.skill_environment.modifier,p))
    }
    /// 945CFC 经 78669E 按施法者及当前场景的完整双标识接收目标表。
    pub fn receive_skill_targets(&mut self, packet: dnf_protocol::peer::SkillTargetPacket) -> Result<bool> {
        if let Some(fighter) = &mut self.fighter {
            return fighter.receive_targets(&mut self.runtime, &mut self.skill_environment.modifier,
                &self.objects, packet);
        }
        if let Some(mage)=&mut self.mage {
            return mage.buffs.receive(&mut self.runtime,&mut self.skill_environment.modifier,&self.objects,packet);
        }
        let Profession::Swordman(s) = &mut self.profession else { return Ok(false) };
        s.techniques.receive_moon(&mut self.runtime, &self.objects, &mut self.skill_environment.modifier, packet)
    }
    /// 6485A0、5C5650 共享拘束查询。邪光波动阵不改变坐标，不动明王阵将敌人浮到目标高度。
    pub fn wave_hold(&self,id:[u16;2])->Option<Option<[i32;3]>>{
        self.body_hold(id).map(|hold| hold.map(|h| h.position))
    }
    /// 5B93B0 可仅维持状态九，5C5650 还要传递浮空位置及移除时的冲击参数。
    pub fn body_hold(&self,id:[u16;2])->Option<Option<crate::character::grab::Suspension>> {
        if self.priest_actions.exorcist.is_some() && let Some(hold)=self.objects.instances.iter().find_map(|o|o.hyunmoo_hold(id)) {
            return Some(hold);
        }
        if self.priest_actions.crusader_attacks.is_some() && let Some(h)=self.objects.instances.iter().find_map(|o|o.spear_hold(id)) {
            return Some(Some(h));
        }
        if self.gunner_actions.heavy.is_some() && let Some(h)=self.objects.instances.iter().find_map(|o|o.extruder_hold(id)) {return Some(Some(h));}
        if let Some(mage)=&self.mage {
            if self.objects.instances.iter().any(|o|o.holds_collider_target(id,self.runtime.resources.now_ms)){return Some(None);}
            return mage.broom.hold(&self.runtime,id).map(Some);
        }
        if let Some(f)=&self.fighter {
            return f.body_hold(&self.runtime, &self.objects, id);
        }
        let Profession::Swordman(s)=&self.profession else{return None};
        if self.runtime.common_skills.delayed_hits.targets.get(&id).is_some_and(|t|t.2){return Some(None);}
        if let Some(hold)=s.techniques.wave_area.suspension(&self.runtime,id){return Some(Some(hold));}
        self.objects.instances.iter().any(|o|o.shock_hold(id)).then_some(None)
    }
    /// 77E8A0 无双波蓄势期间单独关闭被击计分，目标仍会扣血和触发受击技能。
    pub fn charging_stand_alone(&self) -> bool {
        matches!(&self.profession, Profession::Swordman(s) if s.techniques.charging_stand_alone(&self.runtime))
    }

    /// 5AC550 的范围牵引和 5AC9A0 的单次接触共用房间目标。接触按记录判断，不能只看当前动作。
    pub(crate) fn needs_pull_targets(&self) -> bool {
        self.priest_actions.monk.as_ref().is_some_and(|m| m.pull.is_some() || !m.contacts.is_empty())
            || self.gunner_actions.at_launcher.as_ref().is_some_and(|gun| gun.has_pulls(&self.objects.instances))
            || self.charging_stand_alone()
            || self.charging_strongest()
            || self.has_device_pull()
            || self.objects.has_deflect_pull()
            || self.objects.has_black_hole_pull()
    }

    /// 5AC550 同帧多个施放者先共用目标快照，完成扫描后再交付位移。
    pub(crate) fn collect_pulls(&mut self, now: i32, actors: &[crate::character::pull::PullActor],
        output: &mut Vec<([u16; 2], [i32; 2])>) {
        if let Some(gun) = &self.gunner_actions.at_launcher {
            gun.collect_pulls(&mut self.objects.instances, now, actors, output);
        }
        if let Some(s)=&mut self.priest_actions.monk {s.contacts.advance(now,actors,output);}
        if let Some(p)=self.priest_actions.monk.as_mut().and_then(|s|s.pull.as_mut())
            && let Some(a)=actors.iter().find(|a|Some(a.point.identity)==self.runtime.network_identity) {
            // 5ABE35 有方向标志的实例随当前面向投影到世界坐标，不能累计取反。
            let local = p.offset[0];
            if GetDirection(&self.runtime.resources)
                == crate::character::movement::MovementDirection::Left
            {
                p.offset[0] = -local;
            }
            p.advance(now, a.point, actors, output);
            p.offset[0] = local;
        }
        if self.priest_actions.crusader_attacks.is_some() {
            self.objects.collect_deflect_pulls(now,actors,output);
        }
        self.objects.collect_black_hole_pulls(now,actors,output);
        if let Some(mage) = &mut self.mage {
            mage.devices.pull(now, &self.runtime, &mut self.objects, actors, output);
        }
        if let Some(f)=&mut self.fighter {f.strongest.pull(now,&self.runtime,actors,output);}
        if let Profession::Swordman(s) = &mut self.profession
            && s.techniques.charging_stand_alone(&self.runtime)
            && let Some(a) = actors.iter().find(|a| Some(a.point.identity) == self.runtime.network_identity)
        {
            s.techniques.scan_stand_alone(&self.runtime, &mut self.skill_environment.modifier,
                a.point, actors, now, output);
        }
    }

    /// 64B580 地图在同一层只需要一次屏幕覆盖，调用端汇总所有施放者。
    pub fn skill_map_layers(&self) -> &[crate::character::action_effects::MapLayerFade] {
        match &self.profession {
            Profession::Swordman(s) => &s.techniques.eye.screens,
            _ => &[],
        }
    }

    /// 6A2800、6AA850 仅驱魔场地需要怪物模板和 APC 分档，不能用所有光环的分类需求代替。
    pub(crate) fn needs_field_target_kinds(&self) -> bool {
        self.priest_actions.exorcist.is_some() && self.objects.needs_field_target_kinds()
    }

    /// 5C9A10 读取攻击速度光环中目标的怪物类别和标签。
    pub(crate) fn needs_aura_target_kinds(&self)->bool{
        self.needs_field_target_kinds() ||
        self.charging_strongest() || matches!(&self.profession, Profession::Swordman(s) if s.techniques.needs_aura_target_kinds(&self.runtime))
    }

    /// 场地物件和角色自身的光环共用房间活动对象列表，无来源时不触发额外遍历。
    pub fn has_auras(&self) -> bool {
        self.needs_aura_target_kinds()
            || self.awakening_recipient.is_some()
            || self.runtime.has_baekho()
            || self.runtime.fountain_aura().is_some()
            || self.robotics(self.runtime.resources.now_ms).is_some()
            || self.priest_actions.has_faith(&self.runtime)
            || self.gunner_actions.active_radar(&self.runtime.skills).is_some()
            || (self.mage.is_some() && super::mage::summoner::Summoning::has_aura(&self.runtime))
            || self.runtime.common_skills.active(super::swordman::buff::DOT_AREA)
            || self.gunner_actions.needs_robotics(&self.objects)
            || self.objects.has_object_auras()
            || matches!(&self.profession, Profession::Swordman(s) if s.has_dark_aura(&self.runtime))
    }

    /// 以本帧的施法者身份和队伍为准。接收端只投影能力，不额外发送命中或扣血。
    pub(crate) fn advance_skill_auras(
        &mut self,
        now: i32,
        owner: crate::character::equipment_effects::AuraActor,
        actors: &[crate::character::equipment_effects::AuraActor],
        changes: &mut crate::character::equipment_effects::AuraChanges,
    ) {
        self.gunner_actions.advance_auras(
            &self.runtime, &mut self.skill_environment, now, owner, actors, changes,
        );
        self.priest_actions.advance_auras(
            &mut self.runtime, &mut self.skill_environment.modifier, now, owner, actors, changes,
        );
        if let Some(f) = &mut self.fighter {
            f.strongest.scan(&self.runtime, now, owner, actors, changes);
        }
        if let Profession::Swordman(s) = &mut self.profession {
            s.advance_auras(&mut self.runtime, &mut self.skill_environment, now, owner, actors, changes);
        }
    }

    /// 地下城 42B5E8、决斗场 434D24 共用存活状态、生命魔法恢复与站立动作。
    pub fn revive(&mut self, divisor:i32)->Result<()> {
        anyhow::ensure!(divisor>0,"invalid revival divisor");
        let runtime=&mut self.runtime;
        // 4CA0D0 的死亡动作会暂停主体并同时关闭攻击和受击。
        if GetState(&runtime.action) == crate::character::state::CharacterState::Dead {
            runtime.resources.motions.set_paused(false, runtime.resources.now_ms)?;
            runtime.attack_enabled = true;
            runtime.hit_enabled = true;
        }
        runtime.hp.dead = false;
        if runtime.regeneration_scene.pvp_elapsed_ms.is_some() {
            runtime.reset_pvp_protection()?;
        }
        runtime.assign_hp(runtime.attributes.integer("[hp max]")? / divisor, true);
        self.skill_environment.dead = false;
        self.skill_environment.mp_protection_start = None;
        self.usage.mp.assign(
            self.skill_environment.maximum_mp / divisor, true, &mut self.skill_environment,
        );
        runtime.enter_common_action(
            crate::character::action_entry::ActionEntryRequest {
                state: crate::character::state::CharacterState::Standing,
                arguments: vec![],
                reset_state_timer: true,
                reset_body_motion: true,
            },
        )?;
        Ok(())
    }

    /// 本地怪物直击没有对等收包，只有存在按命中抽样的技能时才构造接触通知。
    pub(crate) fn needs_defense_seed(&self, stuck: bool) -> bool {
        IsMyControlObject(&self.runtime)
            && matches!(self.profession, Profession::Swordman(_))
            && Swordman::needs_defense_seed(&self.runtime, stuck)
    }

    /// 944C42 经原 +27C 分派给实际攻击角色，使用本次伤害报告对应的技能资料。
    pub(crate) fn critical_change(&mut self) -> Option<super::SkillStatusChange> {
        match self.profession {
            Profession::Swordman(_) => super::swordman::buff::critical(
                &self.runtime.skills, &mut self.skill_environment,
            ),
            Profession::Basic(_) => None,
        }
    }

    /// IRDCharacter 虚表 +644 → 4DCBD0。角色创建和换装时已按当前武器核对 CHR 下标。
    #[allow(non_snake_case)]
    pub fn getWeaponSubType(&self) -> i32 {
        self.weapon.native_code()
    }

    /// 跨职业判断保留职业分组，避免把相同编号的不同武器视为同一类。
    pub fn weapon(&self) -> WeaponSubType {
        self.weapon
    }

    /// 6B3F00 取武器槽的额外动作 12，缓存已解析换装路径，脱离后物件独立持有。
    pub fn install_driver_layers(&mut self, layers:impl Iterator<Item=Result<(i32,String,Arc<crate::animation::AnimationClip>)>>)->Result<()> {
        if let Some(s)=&mut self.priest_actions.will_driver {
            s.layers=layers.map(|v| {
                let (priority,path,clip)=v?;
                Ok(crate::passive_object::AttachedClip::weapon(path,clip,priority))
            }).collect::<Result<_>>()?;
        }
        Ok(())
    }

    /// 74E9A0 星弹在创建前瞄准。杰克爆弹、冰霜雪人则由场上的物件请求本帧敌方几何。
    pub fn set_projectile_targets(&mut self, battle:&crate::dungeon::battle::Battle) {
        if self.gunner_actions.set_projectile_targets(&self.runtime, self.gunner.as_mut(), battle) {
            return;
        }
        if let Some(mage) = &mut self.mage {
            mage.missile.targets = super::mage::missile::MagicMissile::needs_targets(&self.runtime, &self.objects)
                .then(|| battle.projectile_targets(&self.runtime))
                .unwrap_or_default();
        }
    }
    /// 场景提供敌对角色，只在释放当帧使用当前快照。
    pub fn set_aim_targets<'a>(&mut self, enemies: impl Iterator<Item = &'a CharacterRuntime>) {
        let mut enemies = enemies;
        if self.gunner_actions.set_aim_targets(self.gunner.as_mut(), &mut enemies) {
            return;
        }
        if let Some(mage) = &mut self.mage {
            let missile = &mut mage.missile;
            missile.targets.clear();
            missile
                .targets
                .extend(enemies.filter_map(crate::passive_object::AimTarget::character));
        }
    }

    /// 供已明确指定鬼剑士的防御验证修改其私有状态。
    pub fn swordman_mut(&mut self) -> Result<&mut Swordman> {
        match &mut self.profession {
            Profession::Swordman(s) => Ok(s),
            _ => anyhow::bail!("not a swordman"),
        }
    }
    /// 从职业实例取得技能指令对应的编号。
    pub fn z_skill(&self) -> i32 {
        match &self.profession {
            Profession::Swordman(_) => super::swordman::upper_slash::SKILL,
            Profession::Basic(j) => j.launch().skill,
        }
    }
    /// 诊断输出使用本职业真实的攻击子状态。
    pub fn attack_state_code(&self) -> i32 {
        match &self.profession {
            Profession::Swordman(s) => s.combo_context().attack_skill.native_code(),
            Profession::Basic(_) => self.runtime.action.getCurrentSkillIndex(),
        }
    }

    /// 78449E 仅向需要出血目标的职业请求场景扫描。
    pub fn status_scan_due(&self, now: i32) -> Option<crate::character::active_status::ActiveStatus> {
        if !matches!(self.profession,Profession::Swordman(_)) { return None; }
        self.runtime.common_skills.bleeding_mastery.status_scan_due(&self.runtime, now)
    }

    /// 783E17 场景提供坐标，当前生命与有效等级仍由职业读取。
    pub fn refresh_scene_passives(&mut self, now: i32, affected: &[[i32; 3]]) -> Result<()> {
        if !matches!(self.profession,Profession::Swordman(_)) { return Ok(()); }
        super::swordman::techniques::berserker::BleedingMastery::refresh_scene_passives(
            &mut self.runtime, &mut self.skill_environment.modifier, now, affected,
        )
    }

    /// 483F30 的 +6B4。CNSwordman 77D3C0 只对武器读取疾影手的生效等级和第零列。
    pub fn equipment_cool_time(&mut self, equipment: &dnf_pvf::equipment::Equipment) -> i32 {
        let duration = equipment
            .parameters
            .as_ref()
            .and_then(|p| p.cool_time)
            .unwrap_or_default();
        if matches!(self.profession, Profession::Swordman(_)) {
            super::swordman::buff::equipment_cool_time(
                &self.runtime, &mut self.skill_environment, equipment, duration,
            )
        } else { duration }
    }

    /// 488CB8 仅在战斗中主动申请穿脱时查询。已经受理的装备更新不再按到达时的动作拒绝。
    pub fn can_change_equipment(&self, slot: u16) -> bool {
        match self.weapon {
            WeaponSubType::Gunner(_) => super::gunner::can_change_equipment(slot, GetState(&self.runtime.action)),
            _ => true,
        }
    }

    /// 详情重发时仅在子类发生变化后切换，保留 HP、MP、技能冷却及已发射对象。
    pub fn change_weapon(
        &mut self,
        archive: &Archive,
        document: &Document,
        kind: usize,
    ) -> Result<()> {
        let weapon = WeaponSubType::from_native(
            getJob(&self.skill_environment).try_into()?,
            kind.try_into()?,
        )
        .context("invalid weapon sub type for job")?;
        if self.weapon == weapon {
            return Ok(());
        }
        let gun = match weapon {
            WeaponSubType::Gunner(kind) => Some(super::gunner::GunResources::load(archive, kind)?),
            _ => None,
        };
        self.avatar_effect.restore_sound(&mut self.runtime);
        self.skill_environment.weapon_multipliers =
            Self::install_weapon_tables(&mut self.runtime, document, kind)?;
        if let (Profession::Swordman(s), WeaponSubType::Swordman(kind)) = (&mut self.profession, weapon) {
            s.job.input_state.weapon_kind = kind;
        }
        self.runtime.resources.gunner_weapon = match weapon {
            WeaponSubType::Gunner(kind) => Some(kind), _ => None,
        };
        if let Some(gun) = gun {
            self.gunner.as_mut().context("missing gunner")?.install_gun(gun);
        }
        self.weapon = weapon;
        if let Some(mage)=&mut self.mage{mage.broom.refresh(&mut self.runtime,self.weapon)?;}
        Ok(())
    }

    /// 命中资格、反馈和扣血共用公共防御响应。ANI 类别及其覆盖由受击入口另行读取。
    pub fn defense_response(
        &mut self,
        attacker: u32,
    ) -> Result<crate::combat::defense_response::DefenseResponse> {
        self.query_defense(attacker, None)
    }
    /// 4BCF50 → 579990 → 77D060。资格查询只读种类，实际受击还需按 ATK 计算百分比。
    fn query_defense(&mut self, attacker: u32, attack: Option<&crate::attack::AttackInfo>) -> Result<crate::combat::defense_response::DefenseResponse> {
        let mut base = self.runtime.defense.query_with_protection(attacker, self.runtime.common_skills.phased || self.runtime.fountain_protected())?;
        if let Some(s)=&self.priest_actions.monk {s.defend(&self.runtime,&mut self.skill_environment.modifier,&mut base);}
        if let Some(attack) = attack && base.kind != 3 {
            self.runtime.protection_defense(attack, &mut base);
            base.damage_percent = self.runtime.common_skills.barrier_percent(attack, base.damage_percent);
            if self.fighter.as_ref().is_some_and(|f|f.flower.shield.blocked()){base.damage_percent=0;}
        }
        Ok(match &mut self.profession {
            Profession::Swordman(s) => s
                .defense
                .apply(base, GetState(&self.runtime.action).native_code()),
            Profession::Basic(_) => self.gunner_actions.ranger_hawk.as_ref().map_or(base, |hawk| hawk.defend(base)),
        })
    }

    /// 48F8FF 调 +F8 取得跟随坐标。6D9E98 仅在状态六十且龙头尚存在时覆盖公共坐标。
    pub fn camera_position(&self)->[i32;3] {
        if let Some(pos) = self.gunner_actions.camera(&self.runtime, &self.objects) { return pos; }
        if let Some(fighter) = &self.fighter && let Some((origin, _)) = fighter.camera(&self.runtime, &self.objects) {
            return origin;
        }
        let body=self.runtime.position();
        if let Some(mage) = &self.mage
            && let Some(point) = mage.camera_position(&self.runtime, &self.skill_environment, body[2]) {
            return point;
        }
        self.camera_return.as_ref().map_or(body,|camera|camera.position(body,self.runtime.resources.now_ms))
    }

    /// 捕获时所有命中均要查来源，挥击的周围普通命中仍按通常受体处理。
    pub fn home_run_confirmation(&self,id:[u16;2])->bool {
        self.priest_actions.exorcist.as_ref().is_some_and(|x|x.needs_home_confirmation(crate::global::network::GetObjectId(id)))
    }
    /// 星落打 763917 经 4FAF50 的两个参数为一和零，解抓完成仍须认可这一次直击。
    pub(crate) fn home_run_direct(&self, id:[u16;2])->bool{
        self.priest_actions.exorcist.as_ref().is_some_and(|x| x.strike_target(crate::global::network::GetObjectId(id)))
    }
    /// 4FAF50 指定受击者的攻击不再与其他怪物判交。
    pub(crate) fn direct_contact(
        &mut self,
        target: [u16; 2],
        y: i32,
    ) -> Option<crate::collision::CollisionBox> {
        let key = crate::global::network::GetObjectId(target);
        if let Some(x)=&mut self.priest_actions.exorcist && let Some(hit)=x.direct(&self.runtime,key,y){return Some(hit);}
        if let Some(mage)=&mut self.mage{return mage.battle.poke.direct(&self.runtime,key);}
        if let Some(f) = &mut self.fighter { return f.suplex.direct(&self.runtime, key, y); }
        let Profession::Swordman(s) = &mut self.profession else {
            return None;
        };
        s.techniques.grab.direct(&self.runtime, key, y)
    }
    /// 78584E 的本体攻击回调，远端也保存已交付的首击供 1A 验证。
    pub(crate) fn dual_contact(
        &mut self,
        target: [u16; 2],
        position: [i32; 3],
        contact: crate::collision::CollisionBox,
    ) -> Result<()> {
        if let Profession::Swordman(s) = &mut self.profession {
            s.dual_contact(
                &self.runtime,
                &mut self.objects,
                &mut self.skill_environment.modifier,
                target,
                position,
                contact,
            )?;
        }
        Ok(())
    }
    /// 已验证席位的对象数据不再次产生创建消息。
    pub fn receive_dual_hit(&mut self, p: dnf_protocol::peer::DualSwordHitPacket) -> bool {
        let Profession::Swordman(s) = &mut self.profession else {
            return false;
        };
        !IsMyControlObject(&self.runtime)
            && s.techniques
                .receive_dual(&mut self.objects, p, self.runtime.resources.now_ms)
    }
    /// 对等端只接受已习得技能对应的对象顺序、暂停种类和时长，不能由远端任意指定持续时间。
    pub(crate) fn accepts_pause(&self, pair: &[dnf_protocol::peer::ObjectPause; 2]) -> bool {
        !IsMyControlObject(&self.runtime)
            && self.runtime.network_identity == Some(pair[0].identity)
            && matches!(self.profession, Profession::Swordman(_))
            && super::swordman::techniques::Techniques::accepts_pause(&self.runtime, pair)
    }

    /// 77D030 只撤销本次防御覆盖。
    pub(crate) fn finish_guard(&mut self) {
        if let Some(hawk) = &mut self.gunner_actions.ranger_hawk { hawk.finish_hit(); }
        if let Profession::Swordman(s) = &mut self.profession {
            s.defense.finish_hit();
        }
    }
    /// 7855BF 仅角色自己的跳跃攻击登记命中。被动对象命中不得重新登记。
    pub(crate) fn jump_contact(&mut self, target: [u16; 2], landed: bool, height: i32) {
        if let Some(s)=&mut self.priest_actions.monk{s.contact_landing(target,landed,height,self.runtime.resources.now_ms);}
        if GetState(&self.runtime.action) == CharacterState::JumpAttack
            && let Profession::Swordman(s) = &mut self.profession
        {
            s.techniques
                .landing
                .contact(target, landed, height, self.runtime.resources.now_ms);
        }
    }
    /// 7877CA 在本帧目标状态更新后检查着地，不对每个候选重新执行碰撞检测。
    pub(crate) fn check_landing(
        &mut self,
        target: [u16; 2],
        position: [i32; 3],
        landed: bool,
        now: i32,
    ) -> Result<()> {
        if let Some(s)=&mut self.priest_actions.monk{
            s.landing(&self.runtime,&mut self.skill_environment.modifier,&mut self.objects,target,position,landed,now)?;
        }
        if landed && let Some(f)=&mut self.fighter {
            f.suplex.holds.landing(&self.runtime,&mut self.skill_environment.modifier,&mut self.objects,target,position)?;
        }
        if let Profession::Swordman(s) = &mut self.profession {
            s.techniques.landing(
                &self.runtime,
                &mut self.objects,
                target,
                position,
                landed,
                now,
            )?;
        }
        Ok(())
    }
    /// 鬼剑士技能物件交由职业状态、技能等级和对应的运动参数共同验证。
    pub fn receive_mastery_object(&mut self, body: &[u8], seat: u8, now: i32) -> Result<bool> {
        let Profession::Swordman(s) = &mut self.profession else {
            return Ok(false);
        };
        s.techniques.receive(
            &mut self.runtime,
            &mut self.objects,
            &mut self.skill_environment.modifier,
            s.job.input_state.weapon_kind,
            body,
            seat,
            now,
        )
    }

    /// 单机和联机共用先技能、再状态的本机消费顺序。
    pub fn apply_local_notifications(&mut self) -> Result<()> {
        self.apply_notifications(None).map(|_| ())
    }
    /// 同一公共 MP 接收入口供本地通知和实际对等收包使用，写入技能消耗所读的原实例。
    pub fn receive_mp(&mut self, packet: &dnf_protocol::peer::MpPacket) -> Result<bool> {
        self.runtime
            .receive_mp(packet, &mut self.usage.mp, &mut self.skill_environment)
    }
    /// 网络正文先完整解码，再验证对象身份并进入原实际 MP 写入门；不产生回送通知。
    pub fn receive_mp_body(&mut self, body: &[u8]) -> Result<bool> {
        self.receive_mp(&dnf_protocol::peer::MpPacket::decode_body(body)?)
    }
}
/// 79D01C 与 717248 共同通过 +798 关闭技能普攻期间的强制技能。
pub(super) fn disable_cancel(
    job: &impl CharacterJob,
    r: &mut CharacterRuntime,
    modifier: &mut SkillModifierChain,
) -> Result<()> {
    r.common_skills.cancel_requested = false;
    let mut availability = r.availability_state();
    job.set_cancel_availability(&mut availability, false, &mut r.availability_access(Some(modifier)))
}

impl PlayerCharacter {
    const SILENCE: &'static str = "common/commoneffect/animation/status_effect/silence.ani";

    /// 4E2130 清除限制计时及同一张循环动画，允许到时与物品解除共用。
    pub(crate) fn end_limit_control(&mut self) {
        self.skill_environment.limit_control_start = None;
        self.effects.following.retain(|e| e.path != Self::SILENCE);
    }

    /// AF0794、4DD390 重启控制计时，已有的循环动画不重复装入。
    pub fn limit_control(
        &mut self,
        archive: &dnf_pvf::Archive,
        duration: i32,
        now: i32,
    ) -> Result<()> {
        if duration == -1 {
            return Ok(());
        }
        if !self
            .effects
            .following
            .iter()
            .any(|e| e.path == Self::SILENCE)
        {
            let ani = dnf_pvf::ani::Animation::parse_for_playback(&archive.read(Self::SILENCE)?)?;
            let clip = crate::animation::AnimationClip::from_animation(&ani)?;
            let mut animation = CreateAnimation(clip.into(), now)?;
            ProcAnimation(&mut animation, now)?;
            self.effects.following.push(FollowingEffect {
                path: Self::SILENCE.into(),
                animation,
                variation: [0; 2],
                offset: [0; 3],
                mirrored: false,
            });
        }
        self.runtime.resources.outputs.push(
            crate::character::runtime_resources::ActionOutput::SoundResource(
                "CHANGE_SILENCE".into(),
            ),
        );
        self.skill_environment.limit_control_start = Some(now);
        self.usage.item_decrease_block_limit_ms = duration;
        Ok(())
    }
}

impl PlayerCharacter {
    /// 5C2BC0 只分派已挂接的持续伤害，不创建攻击框或重复派发受击。
    pub(crate) fn damage_aura(&mut self,now:i32,divisor:f32,
        actors:&[crate::character::equipment_effects::AuraActor],sizes:&BTreeMap<[u16;2],crate::passive_object::visibility::BodySize>,
        changes:&mut Vec<([u16;2],crate::character::equipment_effects::Restore)>)->Result<()> {
        if let Profession::Swordman(s)=&self.profession {
            s.techniques.asura.damage_targets(&mut self.runtime,&mut self.particles,now,divisor,actors,sizes,changes)?;
        }
        Ok(())
    }
    /// 对应 77D74C，供房间在创建目标表以前检查是否存在有效范围。
    pub(crate) fn has_damage_aura(&self)->bool {
        !self.runtime.hp.dead && self.runtime.common_skills.active(super::swordman::buff::DOT_AREA)
    }
}

#[cfg(test)]
#[path="fighter/cycles_test.rs"]
mod fighter_cycles_tests;

impl PlayerCharacter {
    /// 5A6410、5A6510 和 5A6630 各自读取所属职业的动作和段号。
    pub fn equipment_combo(&self) -> Option<crate::character::equipment_effects::attack::Combo> {
        use crate::character::equipment_effects::attack::Combo;
        let r = &self.runtime;
        match &self.profession {
            Profession::Swordman(s) => s.equipment_combo(r),
            Profession::Basic(BasicJob::Fighter) => super::fighter::Fighter::equipment_combo(r),
            Profession::Basic(BasicJob::Priest)
                if GetState(&r.action) == CharacterState::NormalAttack
                    && r.action.getAttackIndex() >= 3 =>
            {
                Some(Combo::PriestFinish)
            }
            _ => None,
        }
    }
}

impl PlayerCharacter {
    /// 5A1E60、5A1F90 的赠送技能只取指定等级，不消耗学习等级、MP 和技能冷却。
    pub fn equipment_spell(&mut self, pvf: &dnf_pvf::Archive, item: u32) -> Result<()> {
        let r = &mut self.runtime;
        match item {
            10092 | 33630 => {
                if let Some(mage) = &mut self.mage {
                    let m = &mut self.skill_environment.modifier;
                    let skill = self.equipment_skills.lookup(pvf, m.mode, 3, 41)?;
                    mage.buffs.equipment_book(
                        pvf,
                        r,
                        m,
                        skill,
                        if item == 10092 { 6 } else { 2 },
                    )?;
                }
            }
            10094 => {
                let s = self.equipment_skills.lookup(
                    pvf,
                    self.skill_environment.modifier.mode,
                    1,
                    30,
                )?;
                super::fighter::nen_buff::Personal::Light {
                    power: GetLevelData(s, 0, 5, None) - 100,
                    duration: GetLevelData(s, 1, 5, None),
                }
                .apply(r, r.resources.now_ms, false)?;
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "player/layers_test.rs"]
mod members_test;
