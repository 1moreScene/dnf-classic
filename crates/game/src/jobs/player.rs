//! 六职业共用的角色构造、控制和通知接收。
mod context;
mod fighter_projectiles;
mod fighter_strikes;
mod nen_aura;
mod revival;
pub use context::{ContextCommand, ContextSkills, ShortcutStatus};

use crate::combat::target_kind::TargetKind;
use super::basic::{BasicJob, LaunchPhase};
use super::gunner::at_ranger_sonic::AirRaid;
use super::melee::{Melee, MeleeMotion};
use super::swordman::{
    CNSwordman, SwordmanComboContext,
    state::{SwordmanAttackState, SwordmanState},
    upper_slash::{UpperSlashAnimation, UpperSlashEnvironment, UpperSlashState},
};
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
        skill_availability::SkillAvailabilityContext,
        skill_control::PlayerSkillControl,
        skill_use::{SkillShortcut, SkillUseOptions, SkillUseState},
        state::{CharacterState, PauseKind},
    },
    combat::mp::MpState,
    jobs::CharacterJob,
    physics::GravityParameters,
    skill::{
        CNRDSkill, CoolTimeRequest, SkillDataSource, SkillDataTables, SkillModifierChain,
        SkillModifierSlot, SkillValueModifier, commands::SkillCommandBindings,
    },
    world::CNRDMap,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::{
    Archive, ani::Animation, appearance::numbered_paths, character::Document, skill::SkillDocument,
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
    /// 4C9216..4C9250 只向 +104 末参为真的在场附层通知新速度，沿用当前进度。
    pub(super) fn inherit_speed(&mut self, r: &CharacterRuntime) -> Result<()> {
        if self.attached {
            self.animation.change_speed(r.resources.animation_percent, r.resources.now_ms)?;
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
    /// 600F60 的第二个参数决定是否检查视口。保留全屏闪光的真实发生点，画面外不会抑制全屏分支。
    pub(crate) fn flash_screen(&mut self, check_view: bool, flash: crate::character::action_effects::FlashScreen) {
        if check_view { self.flashes.push(flash); } else { self.screen_flashes.push(flash); }
    }

    /// 652870 跳到闪屏的最后一段，或按 +64(0) 直接注销。保留同帧其他来源的实例。
    pub(crate) fn finish_screen_flash(&mut self, src: crate::character::action_effects::FlashScreen, fade: Option<i32>) {
        let Some(i) = self.screen_flashes.iter().position(|f| f.origin==src.origin && f.start==src.start
            && f.spans==src.spans && f.layer==src.layer && f.rgba==src.rgba && f.effect==src.effect) else {return};
        if let Some(now)=fade {
            if now.wrapping_sub(src.start) < src.spans[0]+src.spans[1] {
                let f=&mut self.screen_flashes[i];
                f.start=now;
                f.spans=[0,0,src.spans[2]];
            }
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
        for e in &mut *group { e.attached = false; }
        let Some(full) = full else {return Ok(())};
        let index = usize::from(full) * 2;
        for e in &mut group[index..index + 2] {
            e.animation.restart(r.resources.now_ms)?;
            e.animation.set_speed(100.)?;
            e.animation.advance(r.resources.now_ms)?;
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
        for (i, layer) in self.animations.iter_mut().enumerate().skip(self.melee_start) {
            if !self.persistent_slots.contains(&i) { layer.attached = false; }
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
            e.animation.restart(now)?;
            e.animation.set_speed(r.resources.animation_percent)?;
            e.animation.seek_elapsed(elapsed, now)?;
            e.animation.advance(now)?;
            e.attached = !e.animation.finished;
        }
        Ok(())
    }
}
struct EffectEnvironment<'a> {
    effects: &'a mut PlayerEffects,
    motions: &'a mut crate::character::motion_player::CharacterMotionPlayer,
    modifier: &'a mut SkillModifierChain,
    now_ms: i32,
    animation_percent: f32,
}
impl SkillValueModifier for EffectEnvironment<'_> {
    /// 攻击等级列和其它技能值共用所有者的实际修正链。
    fn modify(&mut self, value: i32, index: i32, source: SkillDataSource, skill: i32) -> i32 {
        self.modifier.modify(value, index, source, skill)
    }
}
impl UpperSlashEnvironment for EffectEnvironment<'_> {
    /// 两份原缓存 ANI 同时保留自己的缩放状态。
    fn set_effect_scale(&mut self, animation: UpperSlashAnimation, scale: f32) -> Result<()> {
        self.effects.animations[match animation {
            UpperSlashAnimation::First => 0,
            UpperSlashAnimation::Second => 1,
        }]
        .scale = scale;
        Ok(())
    }
    /// +2FC 的第二个参数是覆盖类别，独立于 +2DE0 的一次性防御。
    fn set_super_armor(&mut self, enabled: bool, parameter: bool) -> Result<()> {
        self.motions
            .set_damage_type_override(enabled.then_some(i16::from(parameter)), self.now_ms)
    }
    /// 原 attach 重置并启动同一缓存实例，末项一继承角色动画速度。
    fn attach_first_effect(&mut self, offset: [i32; 2]) -> Result<()> {
        let first = &mut self.effects.animations[0];
        first.attached = true;
        first.offset = offset;
        first.animation.restart(self.now_ms)?;
        first
            .animation
            .change_speed(self.animation_percent, self.now_ms)?;
        first.animation.advance(self.now_ms)?;
        Ok(())
    }
    /// 缓存结束位独立于当前是否仍在附加列表。
    fn first_effect_finished(&self) -> bool {
        self.effects.animations[0].animation.finished
    }
    /// 移除不销毁缓存，下次上挑继续使用同一个实例。
    fn remove_effect(&mut self, animation: UpperSlashAnimation) -> Result<()> {
        self.effects.animations[match animation {
            UpperSlashAnimation::First => 0,
            UpperSlashAnimation::Second => 1,
        }]
        .attached = false;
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
    mage_dash_hit: bool,
    missile: Option<super::mage::missile::MagicMissile>,
    pub(super) mage:Option<super::mage::native::Mage>,
    pub(crate) exorcist: Option<Box<super::priest::exorcist::Exorcist>>,
    pub(crate) blessings: Option<Box<super::priest::crusader::Blessings>>,
    priest_cast: Option<super::priest::cast::PriestCast>,
    pub(in crate::jobs) monk: Option<Box<super::priest::monk::Monk>>,
    priest_physical: Option<Box<super::priest::physical::Physical>>,
    pub(in crate::jobs) smasher: Option<super::priest::smasher::Smasher>,
    priest_awakening: Option<super::priest::monk::awakening::Awakening>,
    pub(crate) exorcist_mastery: super::priest::exorcist_mastery::Masteries,
    pub(crate) crusader_attacks: Option<Box<super::priest::crusader::attacks::Attacks>>,
    pub(crate) awakening_recipient: Option<Box<super::priest::crusader::awakening::Recipient>>,
    pub(crate) crusader_awakening: Option<Box<super::priest::crusader::awakening::Awakening>>,
    pub(in crate::jobs) priest_apparition: Option<super::priest::monk::apparition::Apparition>,
    pub(crate) will_driver: Option<super::priest::will_driver::WillDriver>,
    pub(in crate::jobs) random_shoot: Option<super::gunner::at_ranger_dance::RandomShoot>,
    pub(crate) desperado: Option<super::gunner::ranger_awakening::Desperado>,
    ranger_hawk: Option<super::gunner::ranger_hawk::RangerHawk>,
    pub(crate) ranger_rapid: Option<super::gunner::ranger_rapid::Rapid>,
    pub(in crate::jobs) gunner: Option<super::gunner::Gunner>,
    pub(in crate::jobs) tactical: Option<super::gunner::spitfire_tactical::Tactical>,
    pub(crate) at_mechanic: Option<Box<super::at_gunner::at_mechanic::AtMechanic>>,
    pub(crate) mechanic_awakening: Option<Box<super::gunner::mechanic::awakening::Awakening>>,
    pub(crate) mechanic_air: Option<super::gunner::mechanic::air::Air>,
    pub(crate) gseries: Option<Box<super::gunner::mechanic::gseries::GSeries>>,
    pub(crate) ordnance: Option<super::gunner::ordnance::Ordnance>,
    pub(super) emp_storm: Option<super::at_gunner::at_spitfire::EmpStorm>,
    pub(in crate::jobs) spitfire_squad: Option<super::gunner::spitfire_squad::Squad>,
    pub(in crate::jobs) satellite: Option<super::gunner::launcher_satellite::Satellite>,
    pub(super) at_launcher: Option<super::at_gunner::at_launcher::AncientTrigger>,
    heavy: Option<super::gunner::heavy::Heavy>,
    twin: Option<Box<super::at_gunner::at_ranger::TwinGunblade>>,
    veiled_cut: Option<Box<super::at_gunner::at_ranger_cut::VeiledCut>>,
    punisher: Option<super::gunner::punisher::Punisher>,
    gunner_hold: Option<(crate::character::grab::Grab, [i32; 3])>,
    /// 9447B5 受体尾回调发生时刻，下一次同步受体位置时交给当前拘束。
    held_impact: Option<i32>,
    pub(in crate::jobs) fighter: Option<super::fighter::Fighter>,
    pub(crate) fighter_illusions: super::fighter::illusion::Pending,
    profession: Profession,
    skill_list: String,
    upper_attack: u32,
    melee: Option<MeleeMotion>,
    weapon: WeaponSubType,
}
enum Profession {
    Swordman(Box<Swordman>),
    Basic(BasicJob),
}
pub struct Swordman {
    pub defense: super::swordman::defense::SwordmanDefense,
    job: CNSwordman,
    techniques: super::swordman::techniques::Techniques,
    attack_state: SwordmanAttackState,
    upper_slash: Option<UpperSlashState>,
}
impl Profession {
    /// 职业刷新只修改本实例的输入集合。
    fn refresh(&self, r: &mut CharacterRuntime) -> Result<()> {
        match self {
            Self::Swordman(s) => r.refresh_availability(&s.job),
            Self::Basic(j) => j.refresh(r),
        }
    }
}
impl crate::combat::character_hit::HitCharacter for PlayerCharacter {
    /// 6E0699 寸拳只将有效伤害目标登记到命中表。
    fn body_checks_defense(&self) -> bool {
        use super::fighter::FighterState;
        self.fighter.is_some() && self.runtime.action.state.job::<FighterState>() == Some(FighterState::ClosePunch)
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
        if let Some(s) = &mut self.priest_apparition {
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
            if let Some(s)=&mut self.monk {
                s.sidewind_contact(&mut self.runtime,&mut self.skill_environment.modifier,position[0]);
                if !stuck {
                    s.body_hit(&self.runtime,target,position)?;
                }
                s.hurricane_roll_hit(&self.runtime,&mut self.objects,target,position,bounds)?;
                if let Some(shadow)=&mut self.priest_apparition {
                    s.pursuit(&self.runtime,&mut self.skill_environment.modifier,&mut self.objects,shadow,target,position,bounds)?;
                }
            }
            self.dance_contact(target,position)?;
            if !stuck {
                self.priest_weapon_hit(target,position,bounds,false)?;
                if !target_controls { self.expect_priest_damage(target, bounds); }
            }
        }
        let Some(f)=&mut self.fighter else{return Ok(())};
        match stage {
            HitCallback::AttackerBefore=>{
                f.striker.before(&mut self.runtime);
                f.suplex.holds.spike_contact_damage(&mut self.runtime,&mut self.skill_environment.modifier,target);
            }
            HitCallback::Attacker=>{
                f.striker.adjust_distance(&mut self.runtime,position);
                if stuck { return Ok(()); }
                f.strikes.crash_contact(&self.runtime,&mut self.objects,bounds,position[1])?;
                f.striker.contact(&self.runtime,&mut self.objects,&mut self.skill_environment.modifier,target,position[1],bounds,controller,target_controls)?;
            }
            _=>{}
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
        if let Some(s)=&self.monk {
            s.damage_pose(&self.runtime,&self.skill_environment.modifier,attack,z);
        }
    }
    /// 708125 角色和怪物共用的本体击倒出口。等级与装备取本次受体命中时的值。
    fn body_fall_arguments(&mut self, direction:crate::character::movement::MovementDirection,
        previous:Option<crate::character::state::DamagePhase>) -> Option<Vec<i32>> {
        let raid = self.melee.as_ref()?.air_raid.as_ref()?;
        raid.fall_arguments(&self.runtime, &mut self.skill_environment.modifier, direction, previous)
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
        if index == 20054 && let Profession::Swordman(s) = &mut self.profession {
            s.techniques.balls.soul_kill(&self.runtime, point, height);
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
    fn has_hit_appendages(&self)->bool{
        (self.ordnance.is_some() && self.runtime.controlling && self.runtime.skills.skills.get(&42).is_some_and(|s|s.level>0))
            || self.runtime.common_skills.barrier.is_some() || (self.fighter.is_some() && self.runtime.controlling
            && self.runtime.skills.skills.get(&65).is_some_and(|s|s.level>0))
    }
    /// 946D55 在控制端与接收端分别扣一次承受次数，耗尽时同帧解除附加对象。
    fn receive_hit_appendages(&mut self, attack: &crate::attack::AttackInfo, stuck: bool) -> Result<()> {
        if self.ordnance.is_some() { self.crisis_hit(attack)?; }
        if self.fighter.is_some() {
            crate::jobs::fighter::brawler::on_hit(self,attack)?;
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
        if let Some(s)=&mut self.monk {s.before_hit(&mut self.runtime,hit);}
        if self.fighter.is_some(){self.try_nen_shield(hit)?;}
        if let Some(hawk) = &mut self.ranger_hawk {
            hawk.before_hit(&mut self.runtime, &mut self.skill_environment.modifier, &mut self.objects, hit)?;
        }
        if let Profession::Swordman(s) = &mut self.profession {
            s.defense.guard_damage_percent = s.techniques.defend(
                &mut self.runtime,
                &mut self.usage,
                &mut self.skill_environment,
                hit,
            )?;
            s.techniques.asura.check_mind_flash(&self.runtime, hit, s.defense.guard_damage_percent.is_some());
            s.defense.super_armor[0] = s.defense.guard_damage_percent.is_none()
                && s.techniques.hit_back(&self.runtime, &mut self.usage, &mut self.skill_environment, hit)?;
        }
        Ok(())
    }
    /// 786080 调用公共受击处理后，角色控制端才把本次反击发布给攻击对象。
    fn after_defense(&mut self, attacker: [u16; 2]) -> Result<Option<i32>> {
        if let Some(s)=&mut self.monk {s.after_hit();}

        if let Some(f)=&mut self.fighter {f.flower.shield.after_hit(&self.runtime);}
        if let Some(hawk) = &mut self.ranger_hawk { hawk.finish_hit(); }
        if let Profession::Swordman(s) = &mut self.profession {
            s.techniques.asura.mind_flash(&mut self.runtime, &mut self.skill_environment.modifier,
                &mut self.effects, &self.objects, attacker)?;
        }
        if let Profession::Swordman(s) = &mut self.profession
            && s.defense.super_armor[0]
        {
            return s.techniques.request_hit_back(&mut self.runtime, attacker);
        }
        Ok(None)
    }
    /// 6E0BE8 使用受击方的防御响应，6E0FE8 另检查 +310 和 4F91C0。
    fn body_status_contact(&mut self,target:&mut dyn crate::combat::character_hit::HitCharacter,bounds:crate::collision::CollisionBox,stuck:bool)->Result<()>{
        if self.crusader_attacks.is_some() && !stuck {
            let t=target.runtime_mut();
            if let Some(id)=t.network_identity && !t.hp.dead {
                let grounded=t.action.state!=CharacterState::Damage && (t.floating_height>0 || t.position()[2]<=0);
                self.crusader_impact(id,t.position(),t.height,TargetKind::HumanArmor,
                    if grounded { Some(t.knockback_recovery()?) } else { None }, &mut t.damage)?;
            }
        }
        if self.tactical.is_some() && !stuck{
            let t=target.runtime();
            if let Some(id)=t.network_identity && !t.hp.dead{
                self.c4_contact(crate::action::Key::Character(id),t.position(),t.height,TargetKind::HumanArmor,true,bounds)?;
            }
        }
        if self.tackle_active() && !stuck {
            let defense=target.defense_against(1,&self.runtime.resources.motions.attack)?;
            let t=target.runtime();
            if defense.kind==0 && t.hit_damage_type()==0 && t.resources.motions.body_motion(crate::character::action_entry::ActionMotion::DamageDown,0).is_some()
                && let Some(id)=t.network_identity {self.tackle_body(id)?;}
        }
        if self.neck_active() && !stuck {
            let t=target.runtime_mut();
            if let Some(id)=t.network_identity && t.can_receive_checked_hit(){
                self.neck_contact(id,t.position(),t.height,TargetKind::HumanArmor,false,
                    t.action.state==CharacterState::Damage || t.floating_height<=0 && t.position()[2]>0,t.resources.facing,&mut t.damage)?;
            }
        }
        if !self.brawler_striking(){return Ok(());}
        let defense=target.defense_against(1,&self.runtime.resources.motions.attack)?;
        let t=target.runtime_mut();
        let accepts=t.can_receive_checked_hit() && defense.kind!=2;
        let x=t.position()[0];
        self.brawler_contact(bounds,stuck,defense.damage_percent,Some(super::fighter::brawler_strikes::Contact{
            damage:&mut t.damage,kind:crate::combat::target_kind::TargetKind::HumanArmor,
            can_pull:true,accepts,x,facing:t.resources.facing,
        }))
    }
    /// 6E0323 的踏击使用实际接触点和目标脚底纵深，普通命中与 STUCK 都交付。
    fn attack_contact_point(&mut self, bounds: crate::collision::CollisionBox, y: i32) -> Result<()> {
        if let Some(fighter) = &mut self.fighter {
            fighter.grappler.contact(&self.runtime, &mut self.objects, bounds, y)?;
            fighter.strikes.contact(&mut self.runtime, &mut self.objects, bounds, y)?;
            fighter.strongest.contact(&self.runtime, &mut self.effects, &mut self.objects, bounds,
                self.skill_environment.modifier.ai.is_none())?;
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
        if target.runtime().controlling && let Some(s)=&self.desperado
            && let Some(lift)=s.crash_lift(&self.runtime, &mut self.skill_environment.modifier, target.runtime().position()[2])
            && crate::character::grab::GrabCheck::IgnoreGrabFlag.contact(target,1)?
        {
            target.runtime_mut().queue.request(CharacterState::Damage,vec![4,0,0,0,lift],0,true,false);
        }
        self.mage_melee_contact(bounds,target.runtime().position(),target.runtime().network_identity)?;
        if self.mage.is_some() && let Some(id)=target.runtime().network_identity {
            let t=target.runtime();
            self.chaser_character_hit(id,t.resources.facing==self.runtime.resources.facing)?;
            self.teana_hit(id,t.position(),t.height)?;
        }
        self.record_palm_body(target)?;
        if self.probing_grab()
            && let Some(id) = target.runtime().network_identity
            // APC 的 13 由施放端发送，副本只记录试探命中的身份，仍须等同一目标的 05。
            && (self.runtime.controlling && self.runtime.queue.pending.is_none()
                || (!self.runtime.controlling && (self.skill_environment.modifier.ai.is_some()
                    || target.skill_source().modifier.ai.is_some() || self.holds_until_release()
                    || self.exorcist.as_ref().is_some_and(|x|x.probing(&self.runtime)))))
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
                    self.grab_contact_with_state(id, bounds, t.action.state == CharacterState::Damage,
                        t.resources.statuses.abnormal_count(), t.position(), t.resources.facing, t.resources.motions.mount_offset())?;
                    self.observe_grab_body(id,t.position(),t.height);
                    if self.holds_until_release() && let Some(mage) = &mut self.mage {
                        let key = (u32::from(id[0]) << 16) | u32::from(id[1]);
                        mage.battle.attach_spear(key, target.runtime_mut());
                    }
                } else if t.can_receive_checked_hit() {
                    self.grab_resisted(id,t.position(),t.resources.facing,false,bounds)?;
                    self.observe_grab_body(id,t.position(),t.height);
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
        if matches!(index,30067|30363|40005|40008|48031) && let Some(bomb)=&mut self.fire_bomb {bomb.explosion_contact();}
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
        // 5A67D5 读取本次 13 的 STUCK，无碰撞时没有这次回调。
        if callback==crate::combat::hit_receive::HitCallback::Attacker && stuck && self.runtime.controlling
            && self.runtime.has_weapon_effect(33061) && !self.runtime.hp.dead
            && self.runtime.action.state.job::<super::mage::MageState>()==Some(super::mage::MageState::Swing)
            && self.runtime.damage.random_value()%100<5 {
            self.runtime.request_hp(0,true)?;
        }
        if callback==crate::combat::hit_receive::HitCallback::Attacker
            && let Some(melee)=&mut self.melee {
            melee.hit(&mut self.runtime,&mut self.skill_environment.modifier,stuck)?;
        }
        if callback==crate::combat::hit_receive::HitCallback::Attacker
            && let Some(fighter)=&mut self.fighter {
            fighter.hit(&mut self.runtime,&mut self.effects,stuck,&mut self.objects)?;
        }
        if callback == crate::combat::hit_receive::HitCallback::Attacker
            && !stuck && !self.runtime.hp.dead && self.runtime.resources.motions.attack.weapon_damage_apply
        {
            self.runtime.request_wear(9, -1);
        }
        if callback == crate::combat::hit_receive::HitCallback::Attacker
            && !stuck
            && matches!(self.profession, Profession::Basic(BasicJob::Mage))
            && self.runtime.action.state == CharacterState::DashAttack
        {
            self.runtime.resources.play("WZ_DASH_HIT");
            self.mage_dash_hit = true;
        }
        if callback == crate::combat::hit_receive::HitCallback::TargetAfter {
            if self.runtime.action.state == CharacterState::Down {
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
    /// 状态十四公共成功回调在职业实例上安装缓存与独立附层，不在 common 中保存 Fighter 资源。
    pub(super) fn finish_fighter_buff(&mut self,id:i32)->Result<()> {
        self.fighter.as_mut().context("missing Fighter buff executor")?
            .finish_buff(id,&mut self.runtime,&mut self.effects)
    }
    /// 5C5650 按当前拘束对象的时钟绘制附层。
    pub fn wave_visuals(&self)->impl Iterator<Item=&crate::passive_object::WorldAnimation>{
        let caster=if let Profession::Swordman(s)=&self.profession{Some(&s.techniques.wave_area)}else{None};
        caster.into_iter().flat_map(|s|s.visuals())
    }
    /// 737410 在动作正常收招后登记职业附层。
    pub(super) fn finish_mage_buff(&mut self,id:i32)->Result<()>{
        if let Some(mage)=&mut self.mage {mage.buffs.begin(&mut self.runtime,&mut self.effects,id)?;}
        Ok(())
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
        if self.fighter.is_some() && i32::from(packet.skill) == super::fighter::brawler::TAUNT {
            return super::fighter::brawler::receive_taunt(self, packet);
        }
        if self.fighter.is_some() {return super::fighter::nen_buff::receive_tiger(self,packet);}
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
        if self.exorcist.is_some() && let Some(hold)=self.objects.instances.iter().find_map(|o|o.hyunmoo_hold(id)) {
            return Some(hold);
        }
        if self.crusader_attacks.is_some() && let Some(h)=self.objects.instances.iter().find_map(|o|o.spear_hold(id)) {
            return Some(Some(h));
        }
        if self.heavy.is_some() && let Some(h)=self.objects.instances.iter().find_map(|o|o.extruder_hold(id)) {return Some(Some(h));}
        if let Some(mage)=&self.mage {
            if self.objects.instances.iter().any(|o|o.holds_collider_target(id,self.runtime.resources.now_ms)){return Some(None);}
            return mage.broom.hold(&self.runtime,id).map(Some);
        }
        if let Some(f)=&self.fighter {
            if self.runtime.hp.dead {return None;}
            if let Some(s)=f.suplex.holds.storm_hold(&self.objects,id){return Some(Some(s));}
            if let Some(lock)=f.grappler.locks.get(&id){return lock.hold().map(Some);}
            return f.suplex.holds.suspension(&self.runtime,&self.objects,id).map(Some);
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

    /// 仅预览本次快捷键的用途。动作阶段来自控制者，续按不会提前提交状态或重置冷却。
    pub fn skill_shortcut(&mut self, id: i32) -> (SkillShortcut, Option<SkillHold>) {
        let hold = self.skill_hold(id);
        (self.shortcut_action(id, hold), hold)
    }

    /// 施放、追加操作和持续按住共用角色实例，同一帧只查询一次蓄力阶段。
    fn shortcut_action(&mut self, id: i32, hold: Option<SkillHold>) -> SkillShortcut {
        let r = &self.runtime;
        let Some(skill) = r.skills.skills.get(&id) else { return SkillShortcut::Disabled };
        if !r.controlling || r.hp.dead || r.movement.pause_kind == PauseKind::Full
            || !r.accepts_shortcuts() || skill.level <= 0
            || skill.data.skill_type != crate::skill::SkillType::Active
        {
            return SkillShortcut::Disabled;
        }
        // 56B360 已记录发动键。蓄力中重新按住只补回该键的物理状态，B47150 仍核对原绑定组。
        if hold.is_some_and(|h| h.active) {
            return SkillShortcut::InputOnly;
        }
        // 凡是再次走 56B360 的输入都服从同一允许位，快捷栏不能绕过角色的接续帧。
        if !skill.enabled_for_state {
            return SkillShortcut::Disabled;
        }
        if self.priest_awakening.is_some() && id == super::priest::monk::awakening::PUNCH
            && r.action.state == super::priest::monk::awakening::state()
        {
            return SkillShortcut::InputOnly;
        }
        // 703920、722D1B 触屏预览与输入都在已满时关闭新的设置，不中断本次蓄力。
        if self.ordnance.as_ref().is_some_and(|o|o.robots>=30)
            && super::gunner::mechanic::robots::SET_SKILLS.contains(&id) {
            return SkillShortcut::Disabled;
        }
        // 724CB4 加农炮与发动入口共用手炮检查，切换武器后同步更新触屏快捷栏。
        if id == 73 && self.gunner.is_some() && hold.is_none() {
            return SkillShortcut::Disabled;
        }
        if self.monk.as_ref().is_some_and(|s|s.continuation(r,id)) {return SkillShortcut::InputOnly;}
        // 726C34 缺少原机体时，桌面和触屏预览与实际 +78C 入口共用同一项检查。
        if id == 96 && self.skill_environment.job == 5
            && (self.at_mechanic.is_none() || !super::gunner::mechanic::gseries::can_start_g0(self)) {
            return SkillShortcut::Disabled;
        }
        if let Some(mode)=self.gseries.as_ref().and_then(|g|g.shortcut(id,r.resources.now_ms,&self.objects)){return mode;}
        if let Some(t) = &self.twin && let Some(action) = t.shortcut(r, id) {
            return action;
        }
        // 72842B 登炮后再次匹配只增加连按次数，不检查首次施放的冷却和材料。
        if id == super::at_gunner::at_launcher::SKILL && r.action.state == super::at_gunner::at_launcher::state()
            && let Some(cannon) = &self.at_launcher {
            return if cannon.firing(&self.objects) { SkillShortcut::InputOnly } else { SkillShortcut::Disabled };
        }
        // 723B68 已经存在队伍时 56B360 只提交集中火力，触控与桌面共用同一允许位。
        if id == super::gunner::spitfire_squad::ROSE
            && self.spitfire_squad.is_some() && self.objects.black_rose_available()
        {
            return SkillShortcut::InputOnly;
        }
        // 724133…72420C 已装填时只查 +3930 间隔，不再调用 +78C。空仓才走装填消耗。
        if self.ordnance.is_some()
            && let Some(slot) = super::gunner::ordnance::GRENADE_SKILLS.iter().position(|&v| v == id)
            && r.skill_effects.grenades[slot].0 > 0
        {
            return if r.skill_effects.grenade_ready(id, r.elapsed_ms()) {
                SkillShortcut::InputOnly
            } else {
                SkillShortcut::Disabled
            };
        }
        if id==77 && self.tactical.as_ref().is_some_and(|t|t.c4.active){
            return SkillShortcut::Use(crate::character::skill_use::SkillUseOptions::NO_COST);
        }
        if id==78 && let Some(t)=&self.tactical && t.niel.scope.is_some(){
            return if self.objects.instances.iter().any(|o|!o.dead && Some(o.id)==t.niel.scope && o.scope_ready(r.resources.now_ms)){
                SkillShortcut::InputOnly
            }else{SkillShortcut::Disabled};
        }
        if id==51 && self.ranger_hawk.is_some() && r.action.state==super::gunner::ranger_hawk::double::state() {
            return SkillShortcut::InputOnly;
        }
        if id == 64 && let Some(s) = &self.desperado {
            if s.can_repeat() { return SkillShortcut::InputOnly; }
            if r.resources.gunner_weapon == Some(crate::character::weapon::GunnerWeapon::HandCannon) {
                return SkillShortcut::Disabled;
            }
        }
        if id==15 && let Some(rapid)=&self.ranger_rapid && rapid.walking() {
            return SkillShortcut::InputOnly;
        }
        if id==72 && self.gunner.is_some() && let Some(kind)=r.resources.gunner_weapon
            && skill.static_data(4+i32::from(kind),Some(&mut self.skill_environment.modifier))<=0 {
            return SkillShortcut::Disabled;
        }
        if id == 9 && self.random_shoot.as_ref().is_some_and(|d| d.active())
            || id == 12 && self.heavy.as_ref().is_some_and(|h| h.firing_gatling())
            || r.personal_cast().is_some_and(|cast| cast.skill == id)
        {
            return SkillShortcut::InputOnly;
        }
        if let (Profession::Swordman(s), WeaponSubType::Swordman(kind)) = (&self.profession, self.weapon)
            && let Some(action) = s.techniques.shortcut_usage(
                r, id, s.attack_state, kind, &mut self.skill_environment.modifier,
            )
        {
            return action;
        }
        if id == 10 && self.priest_cast.is_some()
            && r.hp.value <= super::priest::cast::hp_cost(skill, &mut self.skill_environment.modifier,
                r.regeneration_scene.hp_scale) {
            return SkillShortcut::Disabled;
        }
        if self.exorcist.as_ref().is_some_and(|x| x.continuation(r,id)) {
            return SkillShortcut::InputOnly;
        }
        if id == 71 && self.charging_strongest() || self.repeating_random_kick(id) {
            return SkillShortcut::InputOnly;
        }
        if let Some(mage) = &self.mage {
            use super::mage::{battle_mage::teana, summoner};
            if mage.devices.accepts(id) || id == 66 && mage.pierce.accepting_presses() {
                return SkillShortcut::InputOnly;
            }
            if id == 37 && r.common_skills.active(id) {
                return SkillShortcut::Use(SkillUseOptions::NO_COST);
            }
            if id == 10 && !mage.chaser.can_press()
                || id == teana::TEANA && !matches!(
                    teana::missing_chasers(skill, &mut self.skill_environment.modifier, &mage.chaser),
                    Ok(0)
                )
            {
                return SkillShortcut::Disabled;
            }
            if let Some(action) = summoner::shortcut(skill, r, &self.skill_environment) {
                return action;
            }
        }
        SkillShortcut::Use(SkillUseOptions::STANDARD)
    }

    /// 查询当前角色、武器及已学技能对应的持续按键状态。不写入技能参数或发送状态请求。
    pub fn skill_hold(&mut self, id: i32) -> Option<SkillHold> {
        if let Some(x) = &self.exorcist && let Some(hold) = x.hold(&self.runtime, id) {
            return Some(hold);
        }
        if id==77 && let Some(t)=&self.tactical{return Some(t.c4.hold(&self.runtime,&self.objects));}
        if id==73 && let Some(g)=&self.gunner {return g.cannon_hold(&self.runtime);}
        if matches!(self.skill_environment.job,2|5) && id==53 {return self.napalm_hold();}
        let r = &self.runtime;
        if id == 3 && r.common_skills.active(100) && let Some(t) = &self.twin {
            return Some(t.hold(r));
        }
        if let Some(f)=&self.fighter && id==18 {return Some(f.suplex.holds.spire_hold(r));}
        if let Some(f) = &self.fighter && id == super::fighter::grappler::strikes::TACKLE {
            return Some(f.grappler.hold(r));
        }
        if let Some(f) = &self.fighter && id == 12 {
            return f.projectiles.skill_hold(r);
        }
        if matches!(self.skill_environment.job, 2 | 5) && id==50 {
            return Some(super::gunner::mechanic::commands::Commands::hold(r,&mut self.skill_environment.modifier));
        }
        if let Some(o) = &self.ordnance && id == 28 && matches!(self.skill_environment.job, 2 | 5) {
            return Some(o.mechanic.hold(r,&mut self.skill_environment.modifier));
        }
        if let Some(h) = &self.heavy && let Some(hold) = h.skill_hold(r, id) {
            return Some(hold);
        }
        if id == super::common::QUICK {
            return Some(if r.action.state == CharacterState::QuickStanding {
                SkillHold::active(
                    crate::character::charge::ChargeTime::elapsed(&r.resources),
                    r.common_skills.quick_standing_limit(),
                )
            } else {
                SkillHold::default()
            });
        }
        if let (Profession::Swordman(s), WeaponSubType::Swordman(kind)) = (&self.profession, self.weapon) {
            return s.techniques.skill_hold(r, kind, &mut self.skill_environment.modifier, id);
        }
        if let Some(mage) = &self.mage {
            if id == 14 {return mage.melee.skill_hold(r);}
            if id == 68 {return mage.battle.skill_hold(r);}
            return mage.caster.skill_hold(r, id, &mut self.skill_environment.modifier);
        }
        if id == 73 && let Some(s) = &self.crusader_attacks {
            return Some(s.hold(r));
        }
        if id == super::priest::will_driver::SKILL && self.will_driver.is_some() {
            return Some(SkillHold {
                active: r.action.state == super::priest::will_driver::state(),
                progress: 0.,
            });
        }
        None
    }

    /// 5AC550 同帧多个施放者先共用目标快照，完成扫描后再交付位移。
    pub(crate) fn collect_pulls(&mut self, now: i32, actors: &[crate::character::pull::PullActor],
        output: &mut Vec<([u16; 2], [i32; 2])>) {
        if self.at_launcher.is_some() {
            for o in &mut self.objects.instances {
                if !o.dead && o.definition.index == 22270 { o.ancient_pulls(now, actors, output); }
            }
        }
        if let Some(s)=&mut self.monk {s.contacts.advance(now,actors,output);}
        if let Some(p)=self.monk.as_mut().and_then(|s|s.pull.as_mut())
            && let Some(a)=actors.iter().find(|a|Some(a.point.identity)==self.runtime.network_identity) {
            // 5ABE35 有方向标志的实例随当前面向投影到世界坐标，不能累计取反。
            let local=p.offset[0];
            if self.runtime.resources.facing==crate::character::movement::MovementDirection::Left {p.offset[0]=-local;}
            p.advance(now,a.point,actors,output);
            p.offset[0]=local;
        }
        if self.crusader_attacks.is_some() {
            self.objects.collect_deflect_pulls(now,actors,output);
        }
        self.objects.collect_black_hole_pulls(now,actors,output);
        if self.mage.is_some(){
            for o in &mut self.objects.instances{
                if !o.dead && o.definition.index==23054 {o.collider_pulls(now,actors,output);}
            }
        }
        if let Some(mage)=&mut self.mage{mage.devices.pull(now,&self.runtime,actors,output);}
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

    /// 5C9A10 读取攻击速度光环中目标的怪物类别和标签。
    pub(crate) fn needs_aura_target_kinds(&self)->bool{
        self.exorcist.is_some() && self.objects.instances.iter().any(|o|!o.dead && matches!(o.definition.index,24010|24019)) ||
        self.charging_strongest() || matches!(&self.profession, Profession::Swordman(s) if self.runtime.common_skills.active(88) || s.techniques.has_live_swamp())
    }

    /// 场地物件和角色自身的光环共用房间活动对象列表，无来源时不触发额外遍历。
    pub fn has_auras(&self) -> bool {
        self.needs_aura_target_kinds()
            || self.awakening_recipient.is_some()
            || self.runtime.has_baekho()
            || self.runtime.fountain_aura().is_some()
            || self.robotics(self.runtime.resources.now_ms).is_some()
            || self.crusader_awakening.is_some() && self.runtime.skills.skills.get(&86).is_some_and(|s|s.level>0)
            || self.satellite.is_some() && self.runtime.skills.skills.get(&65).is_some_and(|s| s.level > 0)
            || (self.mage.is_some() && self.runtime.skills.skills.get(&48).is_some_and(|s|s.level>0))
            || self.runtime.common_skills.active(super::swordman::buff::DOT_AREA)
            || self.mechanic_awakening.is_some() && self.objects.instances.iter().any(|o|
                !o.dead && o.definition.index==u32::from(super::gunner::mechanic::awakening::OBJECT))
            || self.objects.object_auras().next().is_some()
            || self.objects.instances.iter().any(|o|!o.dead && (o.rasa_binding().is_some() || o.c4_target().is_some()))
            || (matches!(self.profession, Profession::Swordman(_))
                && self
                    .runtime
                    .skills
                    .skills
                    .get(&89)
                    .is_some_and(|s| s.level > 0))
    }

    /// 以本帧的施法者身份和队伍为准。接收端只投影能力，不额外发送命中或扣血。
    pub(crate) fn advance_skill_auras(
        &mut self,
        now: i32,
        owner: crate::character::equipment_effects::AuraActor,
        actors: &[crate::character::equipment_effects::AuraActor],
        changes: &mut crate::character::equipment_effects::AuraChanges,
    ) {
        if let Some(s) = &mut self.satellite {
            s.scan(&self.runtime, &mut self.skill_environment, now, owner, actors, changes);
        }
        super::priest::crusader::fountain(&mut self.runtime, now, owner, actors, changes);
        if let Some(s) = &mut self.crusader_awakening {
            s.advance_faith(&self.runtime, &mut self.skill_environment.modifier, now, owner, actors, changes);
        }
        if self.charging_strongest() && let Some(f)=&mut self.fighter {
            f.strongest.scan(now,owner,actors,changes);
        }
        if let Profession::Swordman(s) = &mut self.profession {
            s.techniques.eye.scan(now, owner, actors, changes);
            s.techniques.scan_swamp(now, owner, actors, changes);
            super::swordman::techniques::asura::scan_dot_area(&mut self.runtime, now, owner, actors, changes);
            s.techniques.dark_aura.advance(
                self.runtime.skills.skills.get(&89),
                &mut self.skill_environment,
                now,
                owner,
                actors,
                changes,
            );
        }
    }
    /// 地下城 42B5E8、决斗场 434D24 共用存活状态、生命魔法恢复与站立动作。
    pub fn revive(&mut self, divisor:i32)->Result<()> {
        anyhow::ensure!(divisor>0,"invalid revival divisor");
        let runtime=&mut self.runtime;
        // 4CA0D0 的死亡动作会暂停主体并同时关闭攻击和受击。
        if runtime.action.state == crate::character::state::CharacterState::Dead {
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

    /// 进入场景 4 时重读模式声明。技能实例、学习等级、实际穿戴和快捷栏分别保留。
    pub fn install_pvp_skills(
        &mut self,
        archive: &Archive,
        table: &std::sync::Arc<dnf_pvf::parameter::PvpEqualization>,
        equipment: &[crate::character::character_entry::SkillLevelAdjustment],
    ) -> Result<()> {
        self.install_scene_skills(archive, 4, Some(table), equipment)
    }

    /// 场景 10 在入塔时换表，过层保留技能实例、冷却与临时等级。
    pub fn install_tower_skills(
        &mut self, archive: &Archive, table: &dnf_pvf::parameter::TowerEqualization,
        equipment: &[crate::character::character_entry::SkillLevelAdjustment],
    ) -> Result<()> {
        self.install_scene_skills(archive, 10, None, equipment)?;
        self.register_tower(table, 0)
    }

    /// 4952D7、B09150 在装配后登记。塔中技能按无对象的等级列计算，生命上限另按角色队伍取列。
    pub(crate) fn register_tower(&mut self, table: &dnf_pvf::parameter::TowerEqualization, team: u16) -> Result<()> {
        self.register_tower_level(table, team, self.runtime.level.into())
    }

    /// B08F50 登记等级与角色实际等级可以不同，生命和技能均取登记行。
    pub(crate) fn register_tower_level(
        &mut self, table: &dnf_pvf::parameter::TowerEqualization, team: u16, level: i32,
    ) -> Result<()> {
        let hp = table.rate(level, 2, team, 0x111);
        self.skill_environment.tower_cube = table.tower_cube;
        self.skill_environment.tower_consumables_only=Some(table.consumables_only);
        self.runtime.attributes.register_hp_scale(hp)?;
        self.runtime.regeneration_scene.hp_scale = f64::from(hp);
        self.skill_table = Some(table.skills.clone());
        for skill in self.runtime.skills.skills.values_mut() {
            skill.register_pvp(level, &table.skills);
        }
        self.on_attributes_changed(true, false)?;
        if !self.runtime.hp.dead {
            self.runtime.hp = crate::character::hp::initial_hp(&self.runtime.attributes)?;
        }
        Ok(())
    }

    /// 角色已在城镇装配，重读 SKL 的场景覆盖段。原档指令在各段相同，保留已有按键句柄。
    fn install_scene_skills(
        &mut self, archive: &Archive, mode: i32,
        table: Option<&std::sync::Arc<dnf_pvf::parameter::PvpEqualization>>,
        equipment: &[crate::character::character_entry::SkillLevelAdjustment],
    ) -> Result<()> {
        let paths = numbered_paths(&archive.read(&self.skill_list)?)?;
        let job = self.skill_environment.job.try_into()?;
        let mut loaded = Vec::new();
        for &index in self.runtime.skills.skills.keys() {
            let path = paths
                .get(&(index as u32))
                .context("missing scene skill path")?;
            let doc = SkillDocument::parse(&archive.read(&format!("skill/{path}"))?)?;
            loaded.push((index, SkillDataTables::from_document(&doc, job, mode.try_into()?)?));
        }
        self.skill_environment.modifier.mode = mode;
        // 首个动作更新前也可能收到 13 或 2D，先安装 441A70 的同一模式。
        self.runtime.resources.statuses.mode = mode;
        // 78EA2A、79F568、79F5BF 的技能生命消耗和恢复上限取基准行，4BCAEE 在场景 4 跳过自然恢复倍率。
        if let Some(table) = table {
            let level = table.reference_level;
            self.runtime.regeneration_scene.hp_scale = f64::from(table.row(level)[2]);
            self.skill_table = Some(table.clone());
        }
        for (index, data) in loaded {
            let skill = self.runtime.skills.skills.get_mut(&index).unwrap();
            self.skill_environment
                .skill_maximum_levels
                .insert(index, data.maximum_level);
            if let Some(table) = table {
                skill.register_pvp(self.runtime.level.into(), table);
            }
            skill.data = data;
        }
        self.runtime.skills.recalculate_levels(
            self.skill_environment.job,
            &self.skill_environment.skill_maximum_levels,
            equipment,
            &self.runtime.character.temporary_skill_levels,
            &mut self.skill_environment.modifier,
        );
        if matches!(self.profession, Profession::Swordman(_)) {
            super::swordman::buff::refresh_wear(&mut self.runtime, &mut self.skill_environment);
        }
        if self.gunner.is_some() {
            super::gunner::ammo::load(archive, &mut self.runtime, &mut self.effects, self.skill_environment.job == 5)?;
            if self.skill_environment.job == 5 && self.twin.is_none()
                && self.runtime.skills.skills.get(&100).is_some_and(|s| s.level > 0) {
                self.twin = Some(Box::new(super::at_gunner::at_ranger::TwinGunblade::load(
                    archive, &mut self.runtime, &mut self.effects)?));
            }
        }
        self.refresh_player_skills()
    }

    /// 待机角色和参战者共用场景表，进入战场后才开始受击保护和恢复计时。
    pub fn enter_pvp(&mut self, archive: &Archive) -> Result<()> {
        self.runtime.damage.enter_pvp(archive)?;
        self.runtime.reset_pvp_protection()?;
        self.runtime.regeneration_scene.pvp_elapsed_ms = Some(0);
        Ok(())
    }

    /// B1C906、434EB5 在交战和本人复活时调用 4E0950。仅对已学技能启动正值及关联冷却。
    pub fn pvp_start_cool_times(&mut self, now_ms: i32) -> Result<()> {
        let skills = &mut self.runtime.skills;
        for index in skills.skills.keys().copied().collect::<Vec<_>>() {
            let s = &skills.skills[&index];
            let duration = s.start_cool_time_ms(-1);
            if s.level > 0 && duration > 0 {
                skills.start_cool_time(
                    index,
                    CoolTimeRequest {
                        level: -1,
                        multiplier: 1.,
                        duration_override_ms: Some(duration),
                        now_ms,
                    },
                    None,
                )?;
            }
        }
        Ok(())
    }

    /// 本地怪物直击没有对等收包，只有存在按命中抽样的技能时才构造接触通知。
    pub(crate) fn needs_defense_seed(&self, stuck: bool) -> bool {
        self.runtime.controlling && matches!(self.profession, Profession::Swordman(_))
            && ((!stuck && self.runtime.common_skills.active(super::swordman::buff::AUTO_GUARD))
                || self.runtime.skills.skills.get(&7).is_some_and(|s| s.level > 0))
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
    pub fn weapon_sub_type(&self) -> i32 {
        self.weapon.native_code()
    }

    /// 跨职业判断保留职业分组，避免把相同编号的不同武器视为同一类。
    pub fn weapon(&self) -> WeaponSubType {
        self.weapon
    }

    /// 6B3F00 取武器槽的额外动作 12，缓存已解析换装路径，脱离后物件独立持有。
    pub fn install_driver_layers(&mut self, layers:impl Iterator<Item=Result<(i32,String,Arc<crate::animation::AnimationClip>)>>)->Result<()> {
        if let Some(s)=&mut self.will_driver {
            s.layers=layers.map(|v| {
                let (priority,path,clip)=v?;
                Ok(crate::passive_object::AttachedClip::weapon(path,clip,priority))
            }).collect::<Result<_>>()?;
        }
        Ok(())
    }

    /// 1A 的职业效果先在控制端执行，同一段只发一次。
    pub(crate) fn take_swordman_effect(&mut self) -> Option<dnf_protocol::peer::SkillEffectPacket<1>> {
        if let Some(h) = &mut self.heavy { return h.notification.take(); }
        let Profession::Swordman(s) = &mut self.profession else { return None };
        s.techniques.illusion.notification.take()
    }
    /// 原 5C37C0 的两字节法师通知在本机消费后交给公共对等发布器。
    pub(crate) fn take_mage_effects(&mut self)->Vec<dnf_protocol::peer::SkillEffectPacket<2>> {
        self.mage.as_mut().map_or_else(Vec::new,|m|std::mem::take(&mut m.pierce.notifications))
    }
    /// 73A11B 的暗影斗篷通知包含被拘束者的网络号和对象号。
    pub fn receive_mantle(&mut self,p:dnf_protocol::peer::SkillEffectPacket<4>)->Result<bool> {
        let Some(mage)=&mut self.mage else{return Ok(false)};
        mage.broom.receive(&mut self.runtime,self.weapon,&mut self.skill_environment.modifier,&mut self.effects,&mut self.objects,p)
    }
    /// 945D8B 经 CNMage+2B0 读取原 WORD，不将二字节速度误解析成其他职业的一字节模式。
    pub fn receive_mage_effect(&mut self,p:dnf_protocol::peer::SkillEffectPacket<2>)->Result<bool> {
        let Some(mage)=&mut self.mage else{return Ok(false)};
        if matches!(p.skill,91|98) {return mage.broom.receive(&mut self.runtime,self.weapon,&mut self.skill_environment.modifier,&mut self.effects,&mut self.objects,p);}
        mage.pierce.receive(&mut self.runtime,p,&mut self.skill_environment.modifier)
    }

    /// 5C6660 只让当前攻击的控制角色累计蓄血，命中伤害由实际结算方提供。
    pub(crate) fn absorb_hit(&mut self,kind:TargetKind,pos:[i32;3]){
        if let Profession::Swordman(s)=&mut self.profession {
            s.techniques.hell.hit(&mut self.runtime,&mut self.skill_environment.modifier,kind,pos,&mut s.techniques.balls);
        }
    }

    /// 77EAF0 只返回仍在蓄血且尚未开始终结动作的角色。
    pub fn absorbing_blood(&self)->bool {
        !self.runtime.hp.dead && self.runtime.common_skills.meter.as_ref().is_some_and(|m|m.skill==85)
            && self.runtime.action.state.job::<SwordmanState>()!=Some(SwordmanState::HellbenterFinish)
    }

    /// 5C69B0 只为出血目标计时，已结束的目标会在同一扫描移除。
    pub fn advance_bleeding_absorption(&mut self,now:i32,casters:&[([u16;2],[i32;3])],targets:impl Iterator<Item=([u16;2],[i32;3])>){
        if let Profession::Swordman(s)=&mut self.profession{
            s.techniques.hell.observe(&mut self.runtime,&mut self.skill_environment.modifier,now,casters,targets,&mut s.techniques.balls);
        }
    }
    /// 5C3F20 控制端每百毫秒维护一次出血敌人表。
    pub fn observe_bleeding_enemies(&mut self,now:i32,list:impl Iterator<Item=[u16;2]>){
        if let Profession::Swordman(s)=&mut self.profession{
            s.techniques.balls.observe(&self.runtime,now,list);
        }
    }
    /// 5C4140 只有造成死亡且在上次扫描中出血的敌人进入回血队列。
    pub(crate) fn frenzy_kill(&mut self,id:[u16;2],pos:[i32;3],max_hp:i32){
        if let Profession::Swordman(s)=&mut self.profession{
            s.techniques.balls.kill(&mut self.runtime,&mut self.skill_environment.modifier,id,pos,max_hp);
        }
    }
    /// 5C3CA0 回血量只由攻击控制者结算，接收方播放血球。
    pub(crate) fn take_frenzy_heals(&mut self)->Vec<dnf_protocol::peer::SkillEffectPacket<10>>{
        if let Profession::Swordman(s)=&mut self.profession {std::mem::take(&mut s.techniques.balls.messages)}else{vec![]}
    }
    /// 786B41 将原始三坐标和整数生命值送入移动对象。
    pub fn receive_frenzy_heal(&mut self,p:dnf_protocol::peer::SkillEffectPacket<10>)->bool{
        if let Profession::Swordman(s)=&mut self.profession {
            return s.techniques.balls.receive_heal(&self.runtime,p);
        }
        false
    }

    /// 63A0C0 只有本机控制的怖拉修本体击杀会触发，沼泽、同主其他物件和补充伤害不重复发球。
    pub fn object_kill(&mut self, attacker: [u16; 2], position: [i32; 3], height: i32) {
        use crate::combat::character_hit::HitCharacter;
        if self.runtime.controlling && let Some(o) = self.objects.instances.iter()
            .find(|o| o.local_identity() == attacker)
        {
            self.object_defeated_target(o.definition.index as u32, position, height);
        }
    }

    /// 同一击可能产生多颗血球，按创建顺序发送。
    pub(crate) fn take_absorptions(&mut self)->Vec<dnf_protocol::peer::SkillEffectPacket<6>>{
        if let Profession::Swordman(s)=&mut self.profession {std::mem::take(&mut s.techniques.balls.coordinates)}else{vec![]}
    }

    /// 786C26、786CF6 由技能 85、87 共用三项短坐标。
    pub fn receive_absorption(&mut self,p:dnf_protocol::peer::SkillEffectPacket<6>)->bool{
        if let Profession::Swordman(s)=&mut self.profession {
            if p.skill == 87 {
                return s.techniques.balls.receive_soul(&self.runtime, p);
            }
            return s.techniques.hell.receive(&mut self.runtime,&mut self.skill_environment.modifier,p,&mut s.techniques.balls);
        }
        false
    }

    /// 1A 由实际角色接收，职业入口根据当前状态、技能和阶段检查附加字节。
    pub fn receive_skill_effect(&mut self,p:dnf_protocol::peer::SkillEffectPacket<1>)->Result<bool>{
        if p.skill == 100 && let Some(t) = &mut self.twin { return t.receive_effect(&self.runtime, p); }
        if self.skill_environment.job == 5 && i32::from(p.skill) == super::gunner::at_launcher_overheat::OVERHEAT {
            return Ok(self.receive_overheat_effect(p));
        }
        if self.mage.is_some() && p.skill==84 {return self.receive_combo_mastery(p);}
        if let Some(mage)=&mut self.mage && p.skill==91 {
            return mage.broom.receive(&mut self.runtime,self.weapon,&mut self.skill_environment.modifier,&mut self.effects,&mut self.objects,p);
        }
        if self.mage.is_some() && p.skill==97 {return Ok(super::mage::witch::receive_candy(&mut self.runtime,p));}
        if self.fighter.is_some() && p.skill==72{return self.receive_nen_shield(p);}
        if let Some(h) = &mut self.heavy {
            if self.runtime.controlling || self.runtime.hp.dead || Some(p.identity) != self.runtime.network_identity
                || p.skill != 12 { return Ok(false); }
            return h.receive_direction(&mut self.runtime, &mut self.effects, p.data[0]);
        }
        if let Profession::Swordman(s) = &mut self.profession {
            if self.runtime.controlling || self.runtime.hp.dead || Some(p.identity) != self.runtime.network_identity {
                return Ok(false);
            }
            return s.techniques.illusion.receive_effect(&mut self.runtime, p);
        }
        if self.runtime.controlling || self.runtime.hp.dead || Some(p.identity)!=self.runtime.network_identity
            || i32::from(p.skill)!=super::priest::will_driver::SKILL || p.data[0]>1 {return Ok(false);}
        let Some(s)=&mut self.will_driver else{return Ok(false)};
        s.effect(&mut self.runtime,&mut self.objects,&mut self.skill_environment,p.data[0]==1)
    }

    /// 离屏观察端复用本房 15 的去重记录，创建和销毁若同帧到达仍能验证实际接收。
    pub fn received_twin_objects(&self) -> impl Iterator<Item=(u16,[u16;2])> + '_ {
        self.twin.iter().flat_map(|t| t.seen.iter().map(|(id, index)| (*index,*id)))
    }

    /// 15 定点技能物件只接受发送席位的空闲编号，具体附加数据由职业验证。
    pub fn receive_skill_object<const N: usize>(&mut self, p: dnf_protocol::peer::StationaryObjectPacket<N>, seat:u8, now:i32) -> Result<bool> {
        if p.identity[0] != dnf_protocol::peer::passive_network(seat) || p.identity[1]==u16::MAX
            || self.objects.instances.iter().any(|o|o.peer_id==Some(p.identity)) {
            return Ok(false);
        }
        if p.index==super::gunner::ranger_hawk::double::INDEX && let Some(hawk)=&mut self.ranger_hawk {
            return hawk.double.receive(&self.runtime,&mut self.skill_environment.modifier,&mut self.objects,p,now,self.particles.quality as usize);
        }
        if matches!(p.index, 22273..=22277) && let Some(t) = &mut self.twin {
            return t.receive(&self.runtime, &mut self.skill_environment.modifier, &mut self.objects, p, now);
        }
        if matches!(p.index, 22263..=22268) && let Some(cut) = &mut self.veiled_cut {
            return cut.receive(&self.runtime, &mut self.skill_environment.modifier, &mut self.objects, p, now);
        }
        if let Some(t)=&mut self.tactical && matches!(p.index,22242..=22246) {
            return t.receive(&self.runtime,&mut self.skill_environment.modifier,&mut self.objects,p,now);
        }
        if matches!(p.index, 22269 | 22271 | 22272) && let Some(a) = &mut self.at_mechanic {
            return a.receive(&mut self.runtime, &mut self.skill_environment.modifier, &mut self.objects, &mut self.effects, p, now);
        }
        if p.index == super::gunner::mechanic::awakening::OBJECT && let Some(a) = &mut self.mechanic_awakening {
            return a.receive(&self.runtime, &mut self.skill_environment.modifier, &mut self.objects, p, now);
        }
        if let Some(f) = &mut self.fighter {
            if p.index==48028 && N==4 {
                if self.runtime.controlling || self.runtime.hp.dead || p.owner.is_none() || p.owner!=self.runtime.network_identity
                    || p.direction!=dnf_protocol::peer::ObjectDirection::Neutral {return Ok(false);}
                let Some(&damage)=f.grappler.bodies.get(&(p.parameter as u32)) else{return Ok(false)};
                if p.data.as_slice()!=damage.to_le_bytes(){return Ok(false);}
                f.suplex.holds.tackle_body(&self.runtime,&mut self.objects,p.parameter as u32,damage,Some(p.identity))?;
                f.grappler.bodies.remove(&(p.parameter as u32));
                return Ok(true);
            }
            if p.index == super::fighter::brawler_strikes::BRICK_SUB {
                return f.brawler_strikes.receive(&self.runtime, &mut self.objects, p);
            }
            if p.index==super::fighter::nen_flower::BLAST{
                return f.flower.receive(&self.runtime,&mut self.skill_environment.modifier,&mut self.objects,p);
            }
            return f.suplex.receive(&self.runtime, &mut self.skill_environment.modifier, &mut self.objects, p);
        }
        if matches!(p.index, 24027 | 24028) {
            return self.receive_priest_mastery(p,now);
        }
        if matches!(p.index, 24004 | 24005 | 24023 | 24026)
            && let Some(s) = &mut self.crusader_attacks {
            return s.receive_stationary(&self.runtime, &mut self.objects,
                &mut self.skill_environment.modifier, p);
        }
        if matches!(p.index, 24003 | 24032) && let Some(area) = &mut self.effects.priest_evil {
            return area.receive(&self.runtime, &mut self.objects, p, now);
        }
        if matches!(p.index,24006|24024) && let Some(s)=&mut self.monk {
            return s.receive_object(&self.runtime,&mut self.skill_environment.modifier,&mut self.objects,p,now);
        }
        if p.index == super::priest::physical::WAVE && let Some(physical) = &mut self.priest_physical {
            return physical.receive(&mut self.runtime, &mut self.skill_environment.modifier,
                &mut self.objects, &mut self.effects, p, now);
        }
        if p.index == super::priest::crusader::awakening::OBJECT
            && let Some(s) = &mut self.crusader_awakening {
            return s.receive(&self.runtime, &mut self.objects, p, now);
        }
        if matches!(p.index, 24007 | 24008 | 24025) && let Some(s) = &mut self.priest_apparition {
            return s.receive(&self.runtime, &mut self.objects, &mut self.skill_environment.modifier, p, now);
        }
        let Some(skill)=&mut self.will_driver else {return Ok(false)};
        let WeaponSubType::Priest(kind) = self.weapon else { return Ok(false) };
        let Ok(data) = p.data.as_slice().try_into() else {return Ok(false)};
        let p = dnf_protocol::peer::StationaryObjectPacket {
            owner: p.owner, identity: p.identity, index: p.index, parameter: p.parameter,
            direction: p.direction, position: p.position, data,
        };
        skill.receive(&self.runtime, &mut self.objects, &mut self.skill_environment.modifier, kind, now, p)
    }

    /// 764543 的胜利之矛来自角色，接收端以原技能和 PTL 共同核对。
    pub fn receive_spear_of_victory(&mut self,
        p: dnf_protocol::peer::PassiveObjectPacket<dnf_protocol::peer::ParticleMovement>, seat: u8,
    ) -> Result<bool> {
        let Some(s) = &mut self.crusader_attacks else { return Ok(false) };
        s.receive_spear(&self.runtime, &mut self.objects, &mut self.skill_environment.modifier, p, seat)
    }
    /// 944F0D 接收枪炮师运动块或预警。附加区仅由持有原技能资源的角色核验。
    pub fn receive_launcher_bomb(&mut self, body: &[u8], seat: u8) -> Result<bool> {
        let Some(heavy) = &mut self.heavy else { return Ok(false) };
        heavy.receive_bomb(&self.runtime, &mut self.objects, body, seat)
    }
    /// 944F0D 的法师完整 PTL 入口保留变速、重力与角度，不经直线投射物缩减编码。
    pub fn receive_mage_moving(&mut self,p:dnf_protocol::peer::PassiveObjectPacket<dnf_protocol::peer::ParticleMovement>,seat:u8,_now:i32)->Result<bool> {
        let Some(mage)=&self.mage else{return Ok(false)};
        if matches!(p.index,23018|30552){
            if self.runtime.controlling {return Ok(false)}
            return mage.support.receive_moving(&self.runtime,&mut self.objects,&mut self.skill_environment.modifier,p,seat);
        }
        if p.index==23066 {return mage.devices.receive_moving(&self.runtime,&mut self.objects,&mut self.skill_environment.modifier,p,seat);}
        if p.index==23012 {return mage.dark.receive_moving(&self.runtime,&mut self.objects,&mut self.skill_environment.modifier,p,seat);}
        if (23033..=23036).contains(&p.index) {return mage.awakening.receive_moving(&self.runtime,&mut self.objects,&mut self.skill_environment.modifier,p,seat,self.particles.quality);}
        mage.spells.receive_moving(&self.runtime,&mut self.objects,&mut self.skill_environment.modifier,p,seat)
    }
    /// 观察席用已登记物件或当前职业的真实模板校验运动。两条发送连接的先后顺序彼此独立。
    pub(crate) fn copied_light(
        &self, packet: &dnf_protocol::peer::PassiveObjectPacket<dnf_protocol::peer::ParticleMovement>,
    ) -> Result<Option<crate::passive_object::reflection::ProjectileSnapshot>> {
        if let Some(shot) = self.objects.light_motion(packet) { return Ok(Some(shot)); }
        let Some(mage) = &self.mage else {return Ok(None)};
        mage.spells.copied_light(&self.runtime, &self.skill_environment.modifier, packet)
    }
    /// 27 号施法先接收预警，带缩放选项的真实后继必须匹配这份声明。
    pub fn receive_mage_warning(&mut self,p:dnf_protocol::peer::StationaryObjectPacket<129>,seat:u8,_now:i32)->Result<bool> {
        let Some(mage)=&self.mage else{return Ok(false)};
        mage.spells.receive_warning(&self.runtime,&mut self.objects,p,seat)
    }
    /// 6CBE6D 的实际子物件在受检创建后立即补齐来源参数，早到的命中不会看到空 ATK。
    pub fn receive_source_warning_child(&mut self,p:&dnf_protocol::peer::WarningChild,now:i32)->Result<bool> {
        let accepted=self.objects.receive_warning_child(p,now)?;
        if accepted {self.install_source_parameters()?;}
        Ok(accepted)
    }
    /// 原生后继15先匹配本角色持有的生产者，再沿原控制席位和来源参数安装。
    pub fn receive_source_child<const N:usize>(&mut self,p:&dnf_protocol::peer::StationaryObjectPacket<N>,seat:u8,now:i32)->Result<Option<bool>> {
        if !self.objects.owns_source_child(p) {return Ok(None);}
        let accepted=self.objects.receive_source_child(p,dnf_protocol::peer::passive_network(seat),now)?;
        if accepted {self.install_source_parameters()?;}
        Ok(Some(accepted))
    }
    /// 94500B 卫星射线按是否附带命中率变化读取不同长度的附加区。
    pub fn receive_satellite(&mut self, body: &[u8], seat: u8) -> Result<bool> {
        let Some(s) = &mut self.satellite else { return Ok(false) };
        let (p, data) = dnf_protocol::peer::StationaryObjectPacket::<0>::decode_stationary_data(body)?;
        s.receive(&self.runtime, &mut self.objects, p, data, seat)
    }

    /// 724684、665FB0 的附加区为六个 WORD，接收方还会核对来源与当前动作。
    pub fn receive_extruder(&mut self, p: dnf_protocol::peer::StationaryObjectPacket<12>, seat:u8)->Result<bool>{
        let Some(h)=&mut self.heavy else {return Ok(false)};
        h.receive_flame(&self.runtime, &mut self.skill_environment.modifier, &mut self.objects, &p, seat)
    }
    /// 94500B 普通定点创建共用身份校验，载荷由实际职业和当前动作解释。
    pub fn receive_gunner_stationary(&mut self, p: dnf_protocol::peer::StationaryObjectPacket<0>, seat: u8) -> Result<bool> {
        if self.runtime.controlling || p.owner != self.runtime.network_identity || p.owner.is_none()
            || p.identity[0] != dnf_protocol::peer::passive_network(seat) || p.identity[1] == u16::MAX
            || self.objects.instances.iter().any(|o| o.network_identity() == Some(p.identity)) {
            return Ok(false);
        }
        if p.index == 22207 && let Some(t) = &mut self.punisher {
            return t.receive_shock(&self.runtime, &mut self.skill_environment.modifier, &mut self.objects, p);
        }
        if matches!(p.index, 22017 | 22201 | 22204) && let Some(h) = &mut self.heavy {
            return h.receive_flame(&self.runtime, &mut self.skill_environment.modifier, &mut self.objects, &p, seat);
        }
        Ok(false)
    }

    /// 94500B 按原类固定宽度读取强化星弹，概率档位不能在接收端再次抽样。
    pub fn receive_mage_stationary<const N:usize>(&mut self,p:dnf_protocol::peer::StationaryObjectPacket<N>,seat:u8,_now:i32)->Result<bool> {
        let Some(mage)=&mut self.mage else{return Ok(false)};
        if matches!((p.index,N),(30550,27)|(30551,21)|(48011,25)) || (p.index==48012 && N==41 && p.data[..2]==23019u16.to_le_bytes()) {
            if self.runtime.controlling {return Ok(false)}
            return mage.support.receive(&self.runtime,&mut self.objects,&mut self.skill_environment.modifier,p,seat);
        }
        if p.index==48012 {return mage.storm.receive_warning(&self.runtime,&mage.spells,&mut self.objects,&mut self.skill_environment.modifier,p,seat);}
        if (23047..=23067).contains(&p.index) {return mage.devices.receive(&self.runtime,&mut self.skill_environment.modifier,&mut self.objects,p,seat);}
        if p.index==23001 {return mage.warp.receive(&self.runtime,&mut self.skill_environment.modifier,&mut self.objects,&p,seat);}
        if matches!(p.index,23002..=23006|23030|23037){return mage.chaser.receive(&self.runtime,&mut self.skill_environment.modifier,&mut self.objects,p,seat);}
        if matches!(p.index,23028|23031|23032){return mage.battle.impacts.receive(&self.runtime,&mut self.skill_environment.modifier,&mut self.objects,&p,seat);}
        if p.index==23040 {return mage.broom.receive_crash(&self.runtime,&mut self.skill_environment.modifier,&mut self.objects,&p,seat);}
        if matches!(p.index,23015|23025) {return mage.dark.receive_stationary(&self.runtime,&mut self.objects,&mut self.skill_environment.modifier,p,seat);}
        mage.spells.receive_stationary(&self.runtime,&mut self.objects,&mut self.skill_environment.modifier,p,seat)
    }
    /// 752A02 的普通和大成功各有固定前缀宽度，错误长度不进入对象工厂。
    pub fn receive_mage_stationary_body(&mut self,body:&[u8],seat:u8,now:i32)->Result<bool> {
        // 94500B 装置各自的附加区长度由发送分支确定，雪人弹另走粒子协议。
        macro_rules! device {
            ($n:literal,$index:pat) => {
                if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<$n>::decode_body(body)
                    && matches!(p.index,$index) {return self.receive_mage_stationary(p,seat,now);}
            };
        }
        device!(0,23053|23067);
        device!(2,23047|23050|23051|23055|23057|23059|23060|23061|23063|23065);
        device!(3,23059|23060|23002..=23006);
        device!(21,23058);
        device!(23,23058);
        device!(8,23052|23056);
        device!(14,23062);
        device!(33,23054);
        device!(46,23054);
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<27>::decode_body(body)
            && p.index==30550 {return self.receive_mage_stationary(p,seat,now);}
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<21>::decode_body(body)
            && p.index==30551 {return self.receive_mage_stationary(p,seat,now);}
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<25>::decode_body(body)
            && p.index==48011 {return self.receive_mage_stationary(p,seat,now);}
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<41>::decode_body(body)
            && p.index==48012 && p.data[..2]==23019u16.to_le_bytes(){return self.receive_mage_stationary(p,seat,now);}
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<2>::decode_body(body)
            && matches!(p.index,23002..=23006|23037) {return self.receive_mage_stationary(p,seat,now);}
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<4>::decode_body(body)
            && p.index==23030 {return self.receive_mage_stationary(p,seat,now);}
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<23>::decode_body(body)
            && p.index==23041 {return self.receive_mage_stationary(p,seat,now);}
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<3>::decode_body(body)
            && p.index==23046 {return self.receive_mage_stationary(p,seat,now);}
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<2>::decode_body(body)
            && matches!(p.index,23038|23039) {return self.receive_doll_explosion(p,seat);}
        let mut source=crate::skill::SkillSource{skills:&self.runtime.skills,modifier:&mut self.skill_environment.modifier};
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<2>::decode_body(body)
            && matches!(p.index,23042|23045) {return self.objects.receive_potion_child(p,seat,now,&mut source);}
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<15>::decode_body(body)
            && p.index==23044 {return self.objects.receive_potion_child(p,seat,now,&mut source);}
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<33>::decode_body(body)
            && p.index==23044 {return self.objects.receive_potion_child(p,seat,now,&mut source);}
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<37>::decode_body(body)
            && p.index==23024 {return self.receive_bellatrix_explosion(p,seat);}
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<24>::decode_body(body)
            && p.index==48012 {return self.receive_mage_stationary(p,seat,now);}
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<34>::decode_body(body)
            && p.index==48012 {return self.receive_mage_stationary(p,seat,now);}
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<20>::decode_body(body)
            && p.index==23021 {return self.receive_mage_stationary(p,seat,now);}
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<8>::decode_body(body)
            && p.index==23027 {return self.receive_mage_stationary(p,seat,now);}
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<0>::decode_body(body)
            && p.index==23022 {return self.objects.receive_wall_piece(p,seat,now);}
        if let Some(owner)=self.runtime.network_identity
            && let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<2>::decode_with_secondary(body,owner)
            && p.index==23015 {return self.receive_mage_stationary(p,seat,now);}
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<18>::decode_body(body)
            && p.index==23025 {return self.receive_mage_stationary(p,seat,now);}
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<22>::decode_body(body) {
            if p.index!=23026 || p.owner!=self.runtime.network_identity || self.runtime.controlling {return Ok(false);}
            return self.objects.receive_frost_explosion(p,dnf_protocol::peer::passive_network(seat),now);
        }
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<2>::decode_body(body) {
            if !matches!(p.index,23011|23031|23032) {return Ok(false);}
            return self.receive_mage_stationary(p,seat,now);
        }
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<0>::decode_body(body) {
            return self.receive_mage_stationary(p,seat,now);
        }
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<4>::decode_body(body) {
            if p.index==23028 {return self.receive_mage_stationary(p,seat,now);}
            if p.index != 23016 || self.runtime.controlling || p.owner != self.runtime.network_identity {
                return Ok(false);
            }
            return self.objects.receive_mage_explosion(p,dnf_protocol::peer::passive_network(seat),now);
        }
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<6>::decode_body(body) {
            return self.receive_mage_stationary(p,seat,now);
        }
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<10>::decode_body(body) {
            return self.receive_mage_stationary(p,seat,now);
        }
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<39>::decode_body(body) {
            return self.receive_mage_stationary(p,seat,now);
        }
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<52>::decode_body(body) {
            return self.receive_mage_stationary(p,seat,now);
        }
        Ok(false)
    }
    /// 预警结束后新建的物件在参加碰撞前读取真实来源，附加字节只消费一次。
    pub(crate) fn install_source_parameters(&mut self)->Result<()> {
        for object in &mut self.objects.instances {
            if let Some(data)=object.pending_source_parameters.take() {
                if object.definition.index == 22206 {
                    object.start_uranium(super::gunner::launcher::power_rate(&self.runtime), &data)?;
                } else {
                    object.install_mage_parameters(&self.runtime,&mut self.skill_environment.modifier,&data)?;
                }
            }
        }
        Ok(())
    }
    /// 技能效果通知 1A 只启动走射的延时发射，不创建接收端本地弹体。
    pub fn receive_walk_shoot(&mut self,p:dnf_protocol::peer::SkillEffectPacket<0>)->bool {
        let (Some(rapid),Some(gun))=(&mut self.ranger_rapid,&self.gunner) else{return false};
        rapid.receive_effect(&self.runtime,gun,&mut self.skill_environment.modifier,p)
    }
    /// 70F795 的 15 保留 PTL 的落地方式。与普通装备投射物共用完整运动资料，不接受其它席位或第二发。
    pub fn receive_steyr_projectile(
        &mut self,
        p: dnf_protocol::peer::PassiveObjectPacket<dnf_protocol::peer::ParticleMovement>,
        seat: u8,
    ) -> Result<bool> {
        let Some(h) = &self.heavy else { return Ok(false) };
        if self.runtime.controlling || self.runtime.network_identity != Some(p.owner) || p.index != 22203
            || p.identity[0] != dnf_protocol::peer::passive_network(seat) || p.identity[1] == u16::MAX
            || !h.steyr.pending.load(std::sync::atomic::Ordering::Relaxed)
            || self.objects.instances.iter().any(|o| o.network_identity() == Some(p.identity))
        {
            return Ok(false);
        }
        h.steyr.create(&self.runtime, &mut self.skill_environment.modifier, &mut self.objects, Some(p))?;
        Ok(true)
    }

    /// 15h 的发射原点与角色中心不同。只有本次已启用的发射器能声明地图边界外的原点。
    pub(crate) fn permits_area_emission(
        &mut self,
        map: &crate::world::CNRDMap,
        p: &dnf_protocol::peer::PassiveObjectPacket,
    ) -> Result<bool> {
        use crate::passive_object::ObjectFactory;
        let Some(gun) = &self.gunner else { return Ok(false) };
        if self.runtime.controlling || self.runtime.network_identity != Some(p.owner) || !gun.supports(p.index) {
            return Ok(false);
        }
        if let Some(dance) = &self.random_shoot && dance.active() {
            return dance.permits_origin(&self.runtime, &mut self.skill_environment.modifier, map, p.motion.position);
        }
        let walking = self.ranger_rapid.as_ref().and_then(|s| s.walking_skill(&self.runtime));
        if walking == Some(64) && !self.desperado.as_ref().is_some_and(|s| s.can_repeat()) {
            return Ok(false);
        }
        Ok(gun.permits_muzzle_origin(&self.runtime, map, p, walking.is_some()))
    }

    /// 接收已登记的被动对象发射器。
    pub fn receive_passive(&mut self, p: dnf_protocol::peer::PassiveObjectPacket) -> Result<()> {
        use crate::passive_object::ObjectFactory;
        if let (Some(t), Some(gun)) = (&mut self.punisher, &self.gunner)
            && t.shot_target().is_some() && gun.supports(p.index) {
            return t.receive_bullet(&mut self.runtime, &mut self.objects, &mut self.skill_environment.modifier, gun, p);
        }
        if let (Some(dance), Some(gun)) = (&mut self.random_shoot, &self.gunner)
            && dance.active() && gun.supports(p.index) {
            return dance.receive(&mut self.runtime, &mut self.objects, &mut self.skill_environment.modifier, gun, p);
        }
        if let (Some(s), Some(gun)) = (&mut self.desperado, &self.gunner)
            && gun.supports(p.index) && s.receive(&mut self.runtime, &mut self.objects,
                &mut self.skill_environment.modifier, gun, &p)? {
            return Ok(());
        }
        if let (Some(rapid),Some(gun))=(&mut self.ranger_rapid,&self.gunner) && gun.supports(p.index)
            && rapid.receive(&mut self.runtime,&mut self.objects,&mut self.skill_environment.modifier,gun,&p)? {
            return Ok(())
        }
        let factories = [
            self.gunner.as_ref().map(|f| f as &dyn ObjectFactory),
            self.heavy.as_ref().map(|f| f as &dyn ObjectFactory),
            self.missile.as_ref().map(|f| f as &dyn ObjectFactory),
        ];
        factories
            .into_iter()
            .flatten()
            .find(|f| f.supports(p.index))
            .context("unexpected passive object")?
            .receive(
                &mut self.runtime,
                &mut self.objects,
                &mut self.skill_environment.modifier,
                p,
            )
    }
    /// 74E9A0 星弹在创建前瞄准。杰克爆弹、冰霜雪人则由场上的物件请求本帧敌方几何。
    pub fn set_projectile_targets(&mut self, battle:&crate::dungeon::battle::Battle) {
        if self.ranger_rapid.as_ref().is_some_and(|v|v.walking()) {
            let targets=battle.projectile_targets(self);
            if let Some(gun)=&mut self.gunner {gun.rapid.targets=targets;}
            return;
        }
        if self.at_mechanic.as_ref().is_some_and(|a| a.aiming()) {
            let targets = battle.g0_targets(self);
            self.at_mechanic.as_mut().unwrap().targets = targets;
        }
        if self.gunner.as_ref().is_some_and(|g|g.aiming_cannon()){
            let targets=battle.projectile_targets(self);
            self.gunner.as_mut().unwrap().cannon.targets=targets;
        }
        if self.heavy.as_ref().is_some_and(|h| h.steyr_aim()) {
            let targets=battle.projectile_targets(self);
            self.heavy.as_mut().unwrap().steyr.targets=targets;
        }
        if self.missile.is_none() { return; }
        let preparing = self.runtime.casting.is_some_and(|c| c.item_style == 0
            && c.skill == super::mage::MAGIC_MISSILE && c.phase == crate::character::state::CastingPhase::Preparing);
        let targets = (preparing || self.objects.has_mage_projectile()).then(|| battle.projectile_targets(self));
        if let Some(missile) = &mut self.missile {
            missile.targets = targets.unwrap_or_default();
        }
    }
    /// 场景提供敌对角色，只在释放当帧使用当前快照。
    pub fn set_aim_targets<'a>(&mut self, enemies: impl Iterator<Item = &'a CharacterRuntime>) {
        if self.ranger_rapid.as_ref().is_some_and(|v|v.walking()) && let Some(gun)=&mut self.gunner {
            gun.rapid.targets.clear();
            gun.rapid.targets.extend(enemies.filter_map(crate::passive_object::AimTarget::character));
            return;
        }
        if self.at_mechanic.as_ref().is_some_and(|a| a.aiming()) {
            return self.g0_player_targets(enemies);
        }
        if let Some(g)=&mut self.gunner && g.aiming_cannon(){
            g.cannon.targets.clear();
            g.cannon.targets.extend(enemies.filter_map(crate::passive_object::AimTarget::character));
            return;
        }
        if let Some(h)=&mut self.heavy {
            h.steyr.targets.clear();
            if h.steyr_aim(){ h.steyr.targets.extend(enemies.filter_map(crate::passive_object::AimTarget::character)); }
            return;
        }
        if let Some(missile) = &mut self.missile {
            missile.targets.clear();
            missile
                .targets
                .extend(enemies.filter_map(crate::passive_object::AimTarget::character));
        }
    }
    /// 在双方状态通知生效后更新抓取关系。直接命中仍由场景通过公共分派编码。
    pub fn sync_target(
        &mut self,
        target: &mut Self,
        id: u32,
        map: &crate::world::CNRDMap,
    ) -> Result<Option<crate::collision::CollisionBox>> {
        self.sync_target_with(target, id, map, None)
    }

    /// 地图 APC 参与的双向抓取以目标的完整组合身份匹配试探，不使用碰撞历史的局部编号。
    pub fn sync_apc_grab(
        &mut self,
        target: &mut Self,
        map: &crate::world::CNRDMap,
        out: Option<&mut Vec<dnf_protocol::nudp::PeerMessage>>,
    ) -> Result<Option<crate::collision::CollisionBox>> {
        let Some([domain, uid]) = target.runtime.network_identity else {
            return Ok(None);
        };
        let key = u32::from(domain) << 16 | u32::from(uid);
        self.sync_monk_landing(&target.runtime)?;
        if self.smasher.is_some() {
            return self.sync_target_with(target, key, map, out);
        }
        self.sync_job_grab(target, key, map, out)
    }

    /// APC 与玩家共用抓取身份、跟随和释放。这里不推进其他职业的附加对象。
    fn sync_job_grab(
        &mut self,
        target: &mut Self,
        id: u32,
        map: &crate::world::CNRDMap,
        out: Option<&mut Vec<dnf_protocol::nudp::PeerMessage>>,
    ) -> Result<Option<crate::collision::CollisionBox>> {
        if let Some(x)=&mut self.exorcist && x.tracks(id) {
            return x.sync(&self.runtime,target,id,map,out);
        }
        if let Some(key) = target.runtime.network_identity
            && let Some(contact) = self.dance_direct(key) {
            return Ok(Some(contact));
        }
        if let Some(f) = &mut self.fighter {
            let t = &target.runtime;
            if !t.hp.dead && t.action.state == CharacterState::Damage
                && t.damage.landed_after_bounce(t.action.damage_phase)
                && let Some(identity) = t.network_identity {
                f.suplex.holds.landing(&self.runtime,&mut self.skill_environment.modifier,&mut self.objects,identity,t.position())?;
            }
            f.suplex.brawler.track_character(&mut self.runtime,id,&target.runtime);
            let hit = f.suplex.sync(&self.runtime, target, id, map, out)?;
            if hit.is_none() && target.runtime.network_identity.is_some_and(|k| self.fighter_direct_target(k)) {
                return Ok(self.direct_contact(target.runtime.network_identity.unwrap(),target.runtime.position()[1]));
            }
            return Ok(hit);
        }
        if let Some(mage)=&mut self.mage {return mage.battle.sync(&self.runtime,target,id,map,out);}
        if self.punisher.is_some() {
            self.sync_gunner_grab(target, id, map, out)?;
            return Ok(None);
        }
        let Profession::Swordman(s) = &mut self.profession else {
            return Ok(None);
        };
        s.techniques.grab.sync(&self.runtime, target, id, map, out)
    }

    /// 946D55 → 729440 只更新当前受体对应的附加对象。受击者和攻击者可以分属不同控制席。
    pub(crate) fn grab_impact(&self, key: u32, now: i32) {
        if let Some(h) = &self.heavy {
            h.impact(key, now);
        }
    }

    /// 5D4ED0 按已确认的组合身份维持受体状态九。保存首次原点及解抓阶段，打断后仍能恢复。
    fn sync_gunner_grab(
        &mut self, target: &mut Self, id: u32, map: &CNRDMap,
        mut out: Option<&mut Vec<dnf_protocol::nudp::PeerMessage>>,
    ) -> Result<()> {
        use crate::character::{grab::Grab, movement::MovementDirection};
        if let Some((g, _)) = self.gunner_hold && g.target != id {
            // 前一受体注销后不会再进入逐个同步，不能让旧原点阻止下一次已确认的抓取。
            let previous = [(g.target >> 16) as u16, g.target as u16];
            if self.grab_target() != Some(id) || self.objects.snapshot().iter().any(|c| c.network == Some(previous)) {
                return Ok(());
            }
            self.gunner_hold = None;
        }
        if self.grab_target() == Some(id) && !self.runtime.hp.dead && !target.runtime.hp.dead {
            let mut held = self.gunner_hold.map(|(g, _)| g);
            let impact = target.held_impact.take();
            if held.is_none() {
                self.check_grab_wall(id, map, target.runtime.collision_footprint(), target.runtime.floating_height);
            } else if let Some(at) = impact {
                self.grab_impact(id, at);
            }
            Grab::maintain(&mut held, target, id, out.as_deref_mut())?;
            if let Some(g) = held {
                self.gunner_hold = Some((g, self.grab_release()));
                let t = &mut target.runtime;
                if let Some([x,y,z]) = self.grab_position([(id >> 16) as u16, id as u16], g.origin, t.height) {
                    let [ox,oy,oz] = self.runtime.position();
                    if t.action.state == CharacterState::Down {
                        let dx = if self.runtime.resources.facing == MovementDirection::Right { x-ox } else { ox-x };
                        Grab::follow(&self.runtime, t, [dx,y-oy,z-oz])?;
                        if let Some(p) = &mut self.punisher { p.pose(&self.runtime, t)?; }
                    }
                    return Ok(());
                }
            }
        }
        if let Some((g, release)) = self.gunner_hold.take() {
            self.lose_gunner_target(id);
            g.release_phase(map, &self.runtime, &mut target.runtime, release)?;
            if target.runtime.controlling { target.apply_state_notification(out)?; }
        }
        Ok(())
    }

    /// +538、+530、+534 使用实时受体阶段。玩家与 APC 无论有无抓取均可被观察。
    fn sync_monk_landing(&mut self,t:&CharacterRuntime)->Result<()>{
        if self.monk.is_some()&&!t.hp.dead && let Some(id)=t.network_identity{
            let landed=t.action.state==CharacterState::Damage&&t.damage.landed_after_bounce(t.action.damage_phase);
            self.check_landing(id,t.position(),landed,self.runtime.resources.now_ms)?;
        }
        Ok(())
    }
    /// 决斗与离线对打使用同一附加对象。命中由职业指定控制端，目标只发自己的状态。
    pub fn sync_target_with(
        &mut self,
        target: &mut Self,
        id: u32,
        map: &crate::world::CNRDMap,
        out: Option<&mut Vec<dnf_protocol::nudp::PeerMessage>>,
    ) -> Result<Option<crate::collision::CollisionBox>> {
        self.sync_monk_landing(&target.runtime)?;
        let hit = if self.exorcist.as_ref().is_some_and(|x|x.tracks(id)) ||
            matches!(self.profession, Profession::Swordman(_) | Profession::Basic(BasicJob::Gunner | BasicJob::AtGunner | BasicJob::Fighter | BasicJob::Mage)) {
            self.sync_job_grab(target, id, map, out)?
        } else if let Some(s) = &mut self.smasher {
            s.sync(&mut self.runtime, &mut self.objects, target, id, map,out)?
        } else {
            None
        };
        let t = &target.runtime;
        let hit = hit.or_else(|| t.network_identity.and_then(|id|
            self.runtime.ghost_slash_contact(id, t.position(), t.height)));
        for o in self
            .objects
            .instances
            .iter_mut()
            .filter(|o| o.body_target == Some(id) && !o.dead && o.definition.index!=23029)
        {
            o.follow_thrown_body(t)?;
            if o.thrown_by_skill() && let Some(target)=t.network_identity {
                o.follow_throw(target,crate::combat::hit_history::HitHistory::party_target(target),t.position(),
                    t.resources.facing==crate::character::movement::MovementDirection::Right,t.height,t.resources.attributes.weight,
                    t.horizontal_motion==crate::physics::AxisMotionState::Blocked,self.runtime.resources.now_ms,&mut self.objects.effects)?;
            }
        }
        Ok(hit)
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
            Profession::Swordman(_) => 46,
            Profession::Basic(j) => j.launch().skill,
        }
    }
    /// 诊断输出使用本职业真实的攻击子状态。
    pub fn attack_state_code(&self) -> i32 {
        match &self.profession {
            Profession::Swordman(s) => s.attack_state.native_code(),
            Profession::Basic(_) => self.runtime.action.current_attack_skill,
        }
    }
    /// 职业只提供对应技能目录，正式资料与初装复用公共命令绑定和可用性刷新。
    pub fn install_skills(&mut self, archive: &Archive, skills: &[[u8; 2]]) -> Result<()> {
        self.install_skills_with_equipment(archive, skills, &[])
    }
    /// 4D5000 先取得技能实例。角色详情与 AIC 共用按需装载，返回新增编号供安装失败时撤销。
    pub(crate) fn load_skill_instances(
        &mut self,
        archive: &Archive,
        indexes: impl Iterator<Item = i32>,
    ) -> Result<BTreeSet<i32>> {
        let missing: BTreeSet<_> = indexes
            .filter(|id| !self.runtime.skills.skills.contains_key(id))
            .collect();
        if !missing.is_empty() {
            let paths = numbered_paths(&archive.read(&self.skill_list)?)?;
            let mut loaded = Vec::new();
            for &index in &missing {
                let path = paths
                    .get(&(index as u32))
                    .context("unknown learned skill")?;
                let source = SkillDocument::parse(&archive.read(&format!("skill/{path}"))?)?;
                let data = SkillDataTables::from_document(
                    &source,
                    self.skill_environment.job.try_into()?,
                    self.skill_environment.modifier.mode.try_into()?,
                )?;
                let mut skill = CNRDSkill::new(index, data);
                if let Some(table) = &self.skill_table {
                    skill.register_pvp(self.runtime.level.into(), table);
                }
                loaded.push((index, skill));
            }
            for (index, skill) in loaded {
                let max = skill.data.maximum_level;
                self.runtime.skills.skills.insert(index, skill);
                self.skill_environment
                    .skill_maximum_levels
                    .insert(index, max);
            }
        }
        Ok(missing)
    }
    /// USERINFO 与 SKILL_INFO 都先更新学习表，再以当前穿戴和临时来源重算。
    pub fn install_skills_with_equipment(
        &mut self,
        archive: &Archive,
        skills: &[[u8; 2]],
        equipment: &[crate::character::character_entry::SkillLevelAdjustment],
    ) -> Result<()> {
        let missing = self.load_skill_instances(archive, skills.iter().map(|v| i32::from(v[0])))?;
        if let Err(error) = self
            .runtime
            .install_skill_levels(archive, &self.skill_list, skills)
        {
            // 重复编号或无效指令不能把本次临时装载的技能留给下一份详情通知。
            for index in missing {
                self.runtime.skills.skills.remove(&index);
                self.skill_environment.skill_maximum_levels.remove(&index);
            }
            return Err(error);
        }
        if let Some(h) = &mut self.heavy {
            h.draw_atk.load(archive, &mut self.runtime, self.skill_environment.job == 5)?;
            if self.skill_environment.job == 2 && self.runtime.skills.skills.contains_key(&62) {
                super::gunner::launcher::load_buff(archive,&mut self.effects,self.runtime.resources.now_ms)?;
            }
        }
        self.runtime.skills.recalculate_levels(
            self.skill_environment.job,
            &self.skill_environment.skill_maximum_levels,
            equipment,
            &self.runtime.character.temporary_skill_levels,
            &mut self.skill_environment.modifier,
        );
        if let Profession::Swordman(s) = &mut self.profession {
            super::swordman::buff::refresh_wear(&mut self.runtime, &mut self.skill_environment);
            s.techniques.load(archive, &mut self.runtime, &mut self.effects)?;
        }
        if self.gunner.is_some() {
            super::gunner::ammo::load(archive, &mut self.runtime, &mut self.effects, self.skill_environment.job == 5)?;
            if self.skill_environment.job == 5 && self.twin.is_none()
                && self.runtime.skills.skills.get(&100).is_some_and(|s| s.level > 0) {
                self.twin = Some(Box::new(super::at_gunner::at_ranger::TwinGunblade::load(
                    archive, &mut self.runtime, &mut self.effects)?));
            }
        }
        // 首次学会 G 系才装载六个 OBJ 和 G1.ptl。刷新技能、装备时保持当前机体与计时器。
        if self.gunner.is_some() && self.gseries.is_none()
            && (79..=81).any(|id| self.runtime.skills.skills.get(&id).is_some_and(|s| s.level > 0)) {
            self.gseries = Some(Box::new(super::gunner::mechanic::gseries::GSeries::load(
                archive, self.skill_environment.job == 5)?));
        }
        // 没有学会 96 的角色无需分配 22269 的 69 个动作、子弹、烟迹和锁定贴图。
        if self.skill_environment.job == 5 && self.at_mechanic.is_none()
            && self.runtime.skills.skills.get(&96).is_some_and(|s| s.level > 0) {
            self.at_mechanic = Some(Box::new(
                super::at_gunner::at_mechanic::AtMechanic::load(archive, &mut self.runtime)?));
        }
        // 只在男枪手学会 67 或 68 后装入机械战神的角色动作、附层和 22228 工厂。
        if self.skill_environment.job == 2 && self.mechanic_awakening.is_none()
            && [super::gunner::mechanic::awakening::PUNCH, super::gunner::mechanic::awakening::SPIRIT]
                .iter().any(|id| self.runtime.skills.skills.get(id).is_some_and(|s| s.level > 0)) {
            self.mechanic_awakening = Some(Box::new(
                super::gunner::mechanic::awakening::Awakening::load(archive, &mut self.runtime)?));
        }
        if self.skill_environment.job == 2 && self.satellite.is_none()
            && [54, 65].iter().any(|id| self.runtime.skills.skills.contains_key(id)) {
            self.satellite = Some(super::gunner::launcher_satellite::Satellite::load(archive, &mut self.runtime, &mut self.effects)?);
        }
        if (matches!(self.skill_environment.job, 2 | 5) && self.runtime.skills.skills.contains_key(&48))
            || (self.skill_environment.job == 2
                && self.runtime.skills.skills.contains_key(&super::gunner::spitfire_squad::ROSE)) {
            if self.spitfire_squad.is_none() {
                self.spitfire_squad=Some(super::gunner::spitfire_squad::Squad::load(archive,&mut self.runtime,&mut self.effects,self.skill_environment.job == 5)?);
            }
            if self.skill_environment.job==2 && let Some(s)=&mut self.spitfire_squad {s.learn(archive,&mut self.runtime,&mut self.effects)?;}
        }
        if self.skill_environment.job == 5 && self.at_launcher.is_none()
            && self.runtime.skills.skills.get(&97).is_some_and(|s| s.level > 0) {
            self.at_launcher = Some(super::at_gunner::at_launcher::AncientTrigger::load(archive, &mut self.runtime)?);
        }
        if self.skill_environment.job == 5 && self.emp_storm.is_none()
            && self.runtime.skills.skills.get(&98).is_some_and(|s| s.level > 0) {
            self.emp_storm = Some(super::at_gunner::at_spitfire::EmpStorm::load(archive)?);
        }
        if self.skill_environment.job == 5 && self.veiled_cut.is_none()
            && self.runtime.skills.skills.contains_key(&super::at_gunner::at_ranger_cut::SKILL) {
            self.veiled_cut = Some(super::at_gunner::at_ranger_cut::VeiledCut::load(archive)?);
        }
        if let Some(mage)=&mut self.mage {mage.load(archive,&mut self.runtime,&mut self.effects)?;}
        if let Some(physical) = &mut self.priest_physical {
            physical.learn(archive, &mut self.runtime)?;
        }
        if self.skill_environment.job == 4 {
            super::priest::crusader::Blessings::load(&mut self.blessings,archive,&mut self.runtime,&mut self.effects)?;
        }
        if self.skill_environment.job == 4 && self.priest_cast.is_none()
            && self.runtime.skills.skills.keys().any(|id| super::priest::cast::SPELLS.contains(id)) {
            self.priest_cast = Some(super::priest::cast::PriestCast::load(
                archive, &mut self.runtime, &mut self.effects.animations)?);
        }
        if self.skill_environment.job == 4 && self.exorcist.is_none()
            && super::priest::exorcist::needed(&self.runtime) {
            self.exorcist = Some(Box::new(super::priest::exorcist::Exorcist::load(
                archive, &mut self.runtime, &mut self.effects)?));
        }
        if matches!(self.profession, Profession::Basic(BasicJob::Priest)) {
            if self.monk.is_none() && super::priest::monk::needed(&self.runtime) {
                self.monk=Some(Box::new(super::priest::monk::Monk::load(archive,&mut self.runtime,&mut self.effects)?));
            }
            super::priest::monk::awakening::Awakening::load(
                &mut self.priest_awakening, archive, &mut self.runtime, &mut self.effects)?;
            super::priest::crusader::awakening::Awakening::load(
                &mut self.crusader_awakening, archive, &mut self.runtime)?;
        }
        if self.skill_environment.job == 4 {
            self.exorcist_mastery.load(archive, &mut self.runtime)?;
            super::priest::evil::load(archive, &self.runtime, &mut self.effects)?;
        }
        if matches!(self.profession, Profession::Basic(BasicJob::Priest))
            && super::priest::crusader::attacks::available(&self.runtime) {
            self.crusader_attacks.get_or_insert_with(Default::default)
                .load(archive, &mut self.runtime, &mut self.effects)?;
        }
        if self.skill_environment.job == 4 {
            super::priest::monk::apparition::Apparition::load(&mut self.priest_apparition, archive,
                &mut self.runtime, &mut self.effects)?;
        }
        if matches!(self.profession, Profession::Basic(BasicJob::Priest))
            && self.will_driver.is_none()
            && self.runtime.skills.skills.contains_key(&super::priest::will_driver::SKILL)
        {
            self.will_driver = Some(super::priest::will_driver::WillDriver::load(archive, &mut self.runtime, &mut self.effects)?);
        }
        self.refresh_player_skills()
    }
    /// 46EAC0 → 4E7980 将记录留在动作临时表，重算从当前装备等级开始。
    pub fn equipment_skill_level(&mut self, job: &str, skill: i32, amount: i32) {
        use crate::character::character_entry::SkillLevelAdjustment;
        let job = if job == "common" {
            SkillLevelAdjustment::COMMON_JOB
        } else if let Some(n) = dnf_pvf::equipment::JOBS
            .iter()
            .position(|s| s.trim_matches(['[', ']']) == job)
        {
            n as i32
        } else {
            return;
        };
        let r = &mut self.runtime;
        r.character
            .temporary_skill_levels
            .push(SkillLevelAdjustment { job, skill, amount });
        r.skills.clear_temporary_levels();
        r.skills.apply_level_adjustments(
            self.skill_environment.job,
            &self.skill_environment.skill_maximum_levels,
            &r.character.temporary_skill_levels,
        );
        if matches!(self.profession, Profession::Swordman(_)) {
            super::swordman::buff::refresh_wear(r, &mut self.skill_environment);
        }
        self.refresh_job_passives();
    }
    /// 用全职业共用属性所有者读取 CHR 初始段；等级成长和装备追加不在此入口套算。
    pub fn load_initial(
        archive: &Archive,
        position: [f32; 3],
        weapon_kind: usize,
        now_ms: i32,
    ) -> Result<Self> {
        Self::load_level(archive, position, weapon_kind, now_ms, 1, 0)
    }
    /// 706660 在装备实例改变时更新射击表，和动作、技能的武器子类切换相互独立。
    pub fn install_weapon_data(&mut self, values: &[i32]) {
        if let Some(gunner) = &mut self.gunner {
            gunner.install_equipment(values);
        }
    }
    /// 70633D 将这些动作交给主动画的 ADE670 有序插入，不重复画成角色前景。
    pub fn equipment_animation_slots(&self) -> std::ops::Range<usize> {
        self.heavy.as_ref().map_or(0..0, |h|h.equipment_slots())
    }
    /// 查询职业射击表，非枪手没有该表。
    pub fn gun_parameters(&self) -> Option<&[i32; 10]> {
        self.gunner.as_ref().map(|g| g.columns())
    }
    /// 70ABB4 反击本体命中时才查技能，普通弹体沿用创建时的快照。
    pub(crate) fn sudden_death_contact(&mut self, index:Option<usize>, target:[u16;2], position:[i32;3],
        hp:i32, human:bool, seed:u32, contact:crate::collision::CollisionBox) -> Result<bool> {
        let counter=self.gunner.as_ref().filter(|_| self.skill_environment.job==2 && self.runtime.action.state.job::<super::gunner::GunnerState>()==Some(super::gunner::GunnerState::CounterShoot));
        super::gunner::ranger_awakening::sudden_death_contact(&mut self.objects,index,&mut self.runtime,
            &mut self.skill_environment.modifier,counter.map(|g|&g.sudden_death),target,position,hp,human,seed,contact)
    }
    /// 以真实等级和转职属性构建活动角色；初次 HP/MP 与后续重算各自遵守原生命周期。
    pub fn load_level(
        archive: &Archive,
        position: [f32; 3],
        weapon_kind: usize,
        now_ms: i32,
        level: i8,
        grow_type: u8,
    ) -> Result<Self> {
        Self::load_job(archive, 0, position, weapon_kind, now_ms, level, grow_type)
    }
    /// 同一次武器子类选择同时更新声音、命中资料、技能消耗和冷却倍率。
    fn install_weapon_tables(
        runtime: &mut CharacterRuntime,
        document: &Document,
        weapon_kind: usize,
    ) -> Result<[f32; 4]> {
        runtime.resources.weapon_wav = document
            .weapon_wav
            .get(weapon_kind)
            .context("weapon sound table missing")?
            .iter()
            .map(|value| match value {
                dnf_pvf::character::TextValue::Literal { text } => Ok(text.clone()),
                _ => anyhow::bail!("unresolved character weapon sound"),
            })
            .collect::<Result<_>>()?;
        runtime.resources.character_hit_info = Some(
            crate::combat::hit_reaction::CharacterHitInfo::from_declaration(
                document
                    .weapon_hit_info
                    .as_ref()
                    .and_then(|values| values.get(weapon_kind))
                    .context("weapon hit information missing")?,
            )?,
        );
        let weapon_multipliers = document
            .weapon_skill_info
            .as_ref()
            .context("weapon skill table missing")?
            .get(weapon_kind)
            .context("weapon type outside CHR table")?
            .parameters
            .map(|value| value as f32);
        Ok(weapon_multipliers)
    }

    /// 483F30 的 +6B4。CNSwordman 77D3C0 只对武器读取疾影手的生效等级和第零列。
    pub fn equipment_cool_time(&mut self, equipment: &dnf_pvf::equipment::Equipment) -> i32 {
        let duration = equipment
            .parameters
            .as_ref()
            .and_then(|p| p.cool_time)
            .unwrap_or_default();
        if matches!(self.profession, Profession::Swordman(_))
            && equipment.slot == 9
            && let Some(skill) = self.runtime.skills.skills.get(&37)
            && skill.level > 0
        {
            let percent = skill.level_data(0, skill.level, Some(&mut self.skill_environment));
            return duration.wrapping_mul(percent) / 100;
        }
        duration
    }

    /// 488CB8 仅在战斗中主动申请穿脱时查询。已经受理的装备更新不再按到达时的动作拒绝。
    pub fn can_change_equipment(&self, slot: u16) -> bool {
        match self.weapon {
            WeaponSubType::Gunner(_) => super::gunner::can_change_equipment(slot, self.runtime.action.state),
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
        let weapon = WeaponSubType::from_native(self.skill_environment.job.try_into()?, kind.try_into()?)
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

    /// 角色列表、正式会话、动作和打击验证统一按职业编号装载。
    pub fn load_job(
        archive: &Archive,
        id: u8,
        position: [f32; 3],
        weapon_kind: usize,
        now_ms: i32,
        level: i8,
        grow_type: u8,
    ) -> Result<Self> {
        Self::load_job_in_mode(archive, id, position, weapon_kind, now_ms, level, grow_type, 3)
    }

    /// 依 91E7F4 的模式段选择同时准备初始技能、快捷栏和指令，后续补装沿用同一场景。
    pub fn load_job_in_mode(
        archive: &Archive, id: u8, position: [f32; 3], weapon_kind: usize,
        now_ms: i32, level: i8, grow_type: u8, mode: i32,
    ) -> Result<Self> {
        let scene = usize::try_from(mode)?;
        let weapon = WeaponSubType::from_native(id, weapon_kind.try_into()?)
            .context("invalid weapon sub type for job")?;
        let (path, document) = Document::for_job(archive, id)?;
        let lists = numbered_paths(&archive.read("skill/skilllist.lst")?)?;
        let skill_list = format!(
            "skill/{}",
            lists
                .get(&u32::from(id))
                .context("job skill list missing")?
        );
        let profession = match weapon {
            WeaponSubType::Swordman(kind) => {
                let mut job = CNSwordman::new();
                job.input_state.weapon_kind = kind;
                Profession::Swordman(Box::new(Swordman {
                    job,
                    defense: Default::default(),
                    techniques: Default::default(),
                    attack_state: SwordmanAttackState::Normal,
                    upper_slash: None,
                }))
            }
            WeaponSubType::Fighter(_) => Profession::Basic(BasicJob::Fighter),
            WeaponSubType::Gunner(_) if id == 5 => Profession::Basic(BasicJob::AtGunner),
            WeaponSubType::Gunner(_) => Profession::Basic(BasicJob::Gunner),
            WeaponSubType::Mage(_) => Profession::Basic(BasicJob::Mage),
            WeaponSubType::Priest(_) => Profession::Basic(BasicJob::Priest),
        };
        let table = match &profession {
            Profession::Swordman(s) => s.job.action_table(),
            Profession::Basic(j) => j.table(),
        };
        let initial = document
            .initial
            .as_ref()
            .context("character initial values missing")?;
        let base_attributes = crate::character::attributes::CharacterAttributes::from_level(
            &document, level, grow_type,
        )?;
        let value = |tag: &str| base_attributes.integer(tag);
        let jump_speed = document
            .jump_speed
            .context("character jump speed missing")?;
        let attributes = RuntimeAttributes {
            // 构造和公共属性重算共用原最终速度 getter，不能在进入首个动作前装入零/负速度。
            movement_speed: base_attributes.action_speed("[move speed]")?,
            attack_speed: base_attributes.action_speed("[attack speed]")?,
            jump_attack_speed: base_attributes.attack_speed_without_weapon()?,
            cast_speed: base_attributes.action_speed("[cast speed]")?,
            jump_speed,
            jump_power: value("[jump power]")?,
            weight: value("[weight]")?,
            // 原 4BDB60 激活普通无高度约束对象时写入 -1500，再由 4C9260 消费属性倍率。
            gravity: GravityParameters {
                base_gravity: crate::physics::BASE_GRAVITY,
                actor_adjustment: 0,
                map_adjustment: Some(0),
                jump_speed,
                jump_speed_multiplier: 1.,
            },
            axis_modifiers: [1.; 2],
        };
        let definition = RuntimeDefinition {
            // 等级和转职由角色资料提供，公共执行器按同一份资料装载自身属性。
            level,
            grow_type,
            // 原 7840EF..78422F 分别将五个保护整数写成 2、2、2、3、4。
            damage_frames: crate::character::damage::DamageFrames {
                airborne_hold: 2,
                airborne_end: 2,
                landing_start: 2,
                landing_end: 3,
                recovery_start: 4,
            },
            character_path: &path,
            attributes,
            jump_frames: table.jump,
            // 所属职业初始化的普通攻击位移与冲刺减速帧。
            character_action: CharacterActionState {
                // 4E563B 公共构造写入 +2D90=1，735DA3 的 CNMage 构造再清零。
                running_loop_enabled: !matches!(profession, Profession::Basic(BasicJob::Mage)),
                attack_release_motion: table.release,
                attack_forward_motion: table.forward,
                temporary_skill_levels: Vec::new(),
            },
            dash_attack_deceleration_frame: table.dash,
            footprint: document.width,
            // 7A7830 → 4E5380 的角色初始化 +B4=111；211 属于另一种对象，不能套用。
            object_flags: 0x111,
        };
        let mut runtime = CharacterRuntime::load(archive, definition, position, now_ms)?;
        super::common::load(archive, &mut runtime)?;
        // 所属职业构造器安装角色死亡声音，不由公共角色层按职业猜测名称。
        runtime.resources.death_sound = table.death.to_owned();
        runtime.action.attack_sound = table.sounds.attack.into();
        runtime.resources.sounds = table.sounds;
        let weapon_multipliers = Self::install_weapon_tables(&mut runtime, &document, weapon_kind)?;
        runtime.refresh_base_attributes()?;
        let upper_attack = match &profession {
            Profession::Swordman(_) => runtime
                .resources
                .load_attack(
                    archive,
                    crate::character::motion_player::AttackSelection::Extra(11),
                )?
                .context("UpperSlash ATK missing")?,
            Profession::Basic(j) => j.load(&mut runtime, archive)?,
        };
        let key_indexes =
            dnf_pvf::skill::command_key_indexes(&archive.read("skill/rdarkeyindex.dat")?)?;
        let learned: BTreeMap<_, _> = initial
            .skills
            .as_ref()
            .context("initial skills missing")?
            .iter()
            .map(|skill| (skill.skill, skill.level))
            .collect();
        runtime.resources.statuses.mode = mode;
        let mut maximums = BTreeMap::new();
        for (index, path) in numbered_paths(&archive.read(&skill_list)?)? {
            let index = i32::try_from(index)?;
            // 初始职业只实例化已学习技能及公共允许表实际访问的技能，未学习声明由详情通知按需装载。
            if matches!(profession, Profession::Basic(_))
                && !learned.contains_key(&index)
                // 679B05 受援后的普通射击向当前枪手查询爆炎弹 S2。沿用零级实例以保留模式和技能等级上限。
                && !(matches!(id, 2 | 5) && index == 1)
                // 5BDE50 未掌握重甲或板甲也要读 SKL 的惩罚列，仍保留学习等级零。
                && !matches!(index, 169 | 170 | 173 | 174 | 175 | 176 | 180 | 190)
            {
                continue;
            }
            let path = format!("skill/{path}");
            let source = SkillDocument::parse(&archive.read(&path)?)
                .with_context(|| format!("load {path}"))?;
            let data = SkillDataTables::from_document(&source, usize::from(id), scene)?;
            maximums.insert(index, data.maximum_level);
            let mut skill = CNRDSkill::new(index, data);
            skill.set_learned_level(learned.get(&index).copied().unwrap_or(0));
            if skill.level > 0 {
                skill.command_bindings = SkillCommandBindings::from_document(
                    &source,
                    scene,
                    &key_indexes,
                    &mut runtime.checker,
                )?;
            }
            runtime.skills.skills.insert(index, skill);
        }
        // 未进入网络会话的角色按原声明分配。正式入场由通知 19 覆盖，包括玩家保存的空槽。
        let mut occupied = [false; dnf_protocol::skill::SKILL_SLOT_COUNT];
        runtime.skill_input.entries.resize(occupied.len(), None);
        for entry in initial
            .skills
            .as_deref()
            .unwrap_or_default()
            .iter()
            .filter(|s| s.level > 0)
        {
            let skill = runtime
                .skills
                .skills
                .get(&entry.skill)
                .context("missing initial skill")?;
            let slot = crate::skill::slots::allocate_slot(
                entry.skill.try_into()?,
                &skill.data,
                &occupied,
            )?;
            occupied[slot as usize] = true;
            runtime.skill_input.entries[slot as usize] = Some(entry.skill);
        }
        let maximum_mp = value("[mp max]")?;
        let modifier = SkillModifierChain {
            job: id.into(),
            mode,
            slots: std::array::from_fn(|_| SkillModifierSlot::default()),
            ai: None,
        };
        let skill_environment = PlayerSkillEnvironment {
            summon_counts: Default::default(),
            summoner: Default::default(),
            now_ms,
            actor_elapsed_ms: 0,
            limit_control_start: None,
            mp_protection_start: None,
            network_identity: None,
            maximum_mp,
            job: id.into(),
            controlling: true,
            dead: false,
            input_direction: crate::character::movement::MovementDirection::Stopped,
            facing: crate::character::movement::MovementDirection::Right,
            bindings: CharacterInputBindings::fixed(),
            modifier,
            weapon_multipliers,
            cancel_mp: None,
            skill_mp_multiplier: 1.,
            cool_time_multiplier: 1.,
            skill_maximum_levels: maximums,
            consumed_mp: 0,
            inventory: Default::default(),
            failure_motion: Default::default(),
            tower_cube: false,
            tower_consumables_only:None,
            channel_seed: now_ms as u32,
            outputs: Vec::new(),
        };
        let mut effects = Vec::new();
        let paths: &[&str] = match &profession {
            Profession::Swordman(_) => &[
                "character/swordman/effect/animation/upperslash1.ani",
                "character/swordman/effect/animation/upperslash2.ani",
            ],
            Profession::Basic(j) => j.launch().effects,
        };
        let melee = match profession {
            Profession::Swordman(_) => Some(Melee::HardAttack),
            Profession::Basic(BasicJob::Fighter) => Some(Melee::SingleKick),
            Profession::Basic(BasicJob::Gunner) => Some(Melee::FastKnee { female:false }),
            Profession::Basic(BasicJob::AtGunner) => Some(Melee::FastKnee { female:true }),
            _ => None,
        }
        .map(|kind| kind.load(archive, &mut runtime))
        .transpose()?;
        let mut missile = None;
        let mut smasher = None;
        let melee_paths = match profession {
            Profession::Basic(BasicJob::Mage) => {
                missile = Some(super::mage::missile::MagicMissile::load(
                    archive,
                    &mut runtime,
                )?);
                super::mage::missile::EFFECTS
            }
            Profession::Basic(BasicJob::Priest) => {
                smasher = Some(super::priest::smasher::Smasher::load(
                    archive,
                    &mut runtime,
                )?);
                super::priest::smasher::EFFECTS
            }
            _ => melee.as_ref().map_or(&[][..], MeleeMotion::paths),
        };
        for &path in paths.iter().chain(melee_paths) {
            let source = Animation::parse(&archive.read(path)?)?;
            effects.push(EffectAnimation {
                variation: None,
                ground: false,
                alpha: None,
                layer: if effects.len()<paths.len(){1}else{melee.as_ref().map_or(1,|m|m.layer(effects.len()-paths.len()))},
                path: path.to_owned(),
                animation: CNRDAnimation::new(
                    Arc::new(AnimationClip::from_animation(&source)?),
                    now_ms,
                )?,
                attached: false,
                offset: [0; 2],
                scale: 1.,
            });
        }
        let fighter=if matches!(profession,Profession::Basic(BasicJob::Fighter)) {
            Some(super::fighter::Fighter::load(archive,&mut runtime,&mut effects,paths.len())?)
        } else {None};
        let is_gunner = matches!(&profession, Profession::Basic(job) if job.gunner());
        let female_gunner = matches!(profession, Profession::Basic(BasicJob::AtGunner));
        let melee_end = effects.len();
        let mut actor = Self {
            twin: None,
            veiled_cut: None,
            random_shoot: is_gunner.then(|| super::gunner::at_ranger_dance::RandomShoot::load(
                archive, &mut runtime, &mut effects, female_gunner)).transpose()?,
            desperado: (is_gunner && !female_gunner).then(|| super::gunner::ranger_awakening::Desperado::load(archive, &mut runtime, &mut effects)).transpose()?,
            ranger_hawk: is_gunner.then(|| super::gunner::ranger_hawk::RangerHawk::load(archive, &mut runtime, &mut effects, female_gunner)).transpose()?,
            satellite: None,
            spitfire_squad: None,
            tactical: is_gunner.then(||super::gunner::spitfire_tactical::Tactical::load(archive,&mut runtime)).transpose()?,
            at_mechanic: None,
            mechanic_awakening: None,
            emp_storm: None,
            // 717A60、718BCF 两性共用 59/83，女枪在同一施法分支切换语音。
            mechanic_air: is_gunner.then(|| super::gunner::mechanic::air::Air::load(archive, &mut runtime)).transpose()?,
            ranger_rapid: is_gunner.then(||super::gunner::ranger_rapid::Rapid::load(archive,&mut runtime)).transpose()?,
            gseries: None,
            ordnance: is_gunner.then(|| super::gunner::ordnance::Ordnance::load(archive, &mut runtime, female_gunner)).transpose()?,
            at_launcher: None,
            heavy: is_gunner.then(|| super::gunner::heavy::Heavy::load(archive, &mut runtime, female_gunner)).transpose()?,
            punisher: is_gunner.then(|| super::gunner::punisher::Punisher::load(archive, &mut runtime, &mut effects, female_gunner)).transpose()?,
            gunner_hold: None,
            held_impact: None,
            session_maxima: None,
            equipment_skills: Default::default(),
            skill_table: None,
            avatar_effect: Default::default(),
            missile,
            mage:matches!(profession,Profession::Basic(BasicJob::Mage)).then(Default::default),
            blessings: None,
            priest_cast: None,
            monk: None,
            priest_physical: None,
            smasher,
            exorcist: None,
            priest_awakening: None,
            exorcist_mastery: Default::default(),
            crusader_attacks: None,
            awakening_recipient: None,
            crusader_awakening: None,
            priest_apparition: None,
            will_driver: None,
            objects: Default::default(),
            particles: Default::default(),
            launch_phase: LaunchPhase::Complete,
            mage_dash_hit: false,
            fighter,
            fighter_illusions: Default::default(),
            camera_return:None,
            gunner: match (&profession, weapon) {
                (Profession::Basic(job), WeaponSubType::Gunner(gun)) => {
                    Some(super::gunner::Gunner::load(archive, *job, gun)?)
                }
                _ => None,
            },
            profession,
            skill_list,
            runtime,
            fire_bomb: None,
            cube_events: Default::default(),
            usage: SkillUseState {
                mp: MpState::initialized(maximum_mp),
                pause_kind: PauseKind::None,
                use_counts: BTreeMap::new(),
                has_inventory: true,
                item_decrease_block_limit_ms: 0,
                skill_hooks_active: false,
                counted_skill_uses: 0,
                skill_use_mark: 0,
                skill_use_followup_count: 0,
            },
            skill_environment,
            effects: PlayerEffects {
                priest_evil: None,
                camera_zoom:None,
                skill_cutscenes: Vec::new(),
                status_layers: vec![],
                following: vec![],
                stationary: vec![],
                flying: vec![],
                flying_objects: vec![],
                afterimages: vec![],
                shadow_boxers: Vec::new(),
                frame_afterimages: None,
                tails: vec![],
                flashes: vec![],
                screen_flashes: vec![],
                screen_animations: vec![],
                mono_layer: None,
                bursts: vec![],
                recovery: vec![],
                equipment_alpha: None,
                camouflaged: false,
                repeated: Vec::new(),
                body_overlay: None,
                body_pass: None,
                motion_color: None,
                action_color: None,
                melee_end,
                animations: effects,
                gunner_layers: None,
                launcher_buff: None,
                ranger_layers: None,
                persistent_slots: Default::default(),
                melee_start: paths.len(),
                body: Default::default(),
            },
            upper_attack,
            melee,
            weapon,
        };
        if is_gunner {
            if let WeaponSubType::Gunner(kind) = weapon {actor.runtime.resources.gunner_weapon=Some(kind);}
            super::gunner::ranger::load(archive,&actor.runtime,&mut actor.effects,female_gunner)?;
            super::gunner::ammo::load(archive, &mut actor.runtime, &mut actor.effects, female_gunner)?;
        }
        if actor.smasher.is_some() {
            actor.priest_physical = Some(Box::new(super::priest::physical::Physical::load(
                archive, &mut actor.runtime, &mut actor.effects)?));
        }
        actor.profession.refresh(&mut actor.runtime)?;
        Ok(actor)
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
        if let Some(s)=&self.monk {s.defend(&self.runtime,&mut self.skill_environment.modifier,&mut base);}
        if let Some(attack) = attack && base.kind != 3 {
            self.runtime.protection_defense(attack, &mut base);
            base.damage_percent = self.runtime.common_skills.barrier_percent(attack, base.damage_percent);
            if self.fighter.as_ref().is_some_and(|f|f.flower.shield.blocked()){base.damage_percent=0;}
        }
        Ok(match &mut self.profession {
            Profession::Swordman(s) => s
                .defense
                .apply(base, self.runtime.action.state.native_code()),
            Profession::Basic(_) => self.ranger_hawk.as_ref().map_or(base, |hawk| hawk.defend(base)),
        })
    }
    /// 过图新建 ObjectWorld 时也要提供当前攻击资料，不能等下次换装才赋值。
    pub fn refresh_object_source(&mut self) -> Result<()> {
        self.objects.owner_attack = Some(crate::combat::character_damage::InheritedAttack::capture(
            &self.runtime.attributes, self.runtime.level,
        )?);
        Ok(())
    }
    /// 原属性重算末尾共用 HP/MP 实际写入；MP 写入不钳制，增加最大值不回满。
    pub fn refresh_attributes(&mut self) -> Result<()> {
        self.runtime.refresh_base_attributes()?;
        self.refresh_object_source()?;
        self.skill_environment.maximum_mp = self.runtime.attributes.integer("[mp max]")?;
        self.skill_environment.cool_time_multiplier = self.runtime.attributes.cool_time_multiplier;
        self.skill_environment.dead = self.runtime.hp.dead;
        if self.usage.mp.value > self.skill_environment.maximum_mp {
            self.usage
                .mp
                .assign(self.usage.mp.value, true, &mut self.skill_environment);
        }
        Ok(())
    }
    /// 完整属性生效的统一入口。普通穿戴和成长不会触发限时附加的比例换算。
    pub fn on_attributes_changed(&mut self, in_dungeon: bool, level_up: bool) -> Result<()> {
        self.commit_attributes(if in_dungeon {
            AttributeChange::Dungeon { level_up }
        } else {
            AttributeChange::Town { level_up }
        })
    }

    /// 5DF3E0、5DF830 在 +36C(2) 前用旧上限保存两个单精度比例，不能使用重算后已钳制的 HP。
    pub(crate) fn change_maximum_bonus(
        &mut self,
        rebuild: impl FnOnce(&mut crate::character::attributes::CharacterAttributes) -> Result<()>,
    ) -> Result<()> {
        let a = &mut self.runtime.attributes;
        let change = AttributeChange::MaximumBonus {
            hp_ratio: self.runtime.hp.value as f32 / a.integer("[hp max]")? as f32,
            mp_ratio: self.usage.mp.value as f32 / a.integer("[mp max]")? as f32,
        };
        rebuild(a)?;
        self.commit_attributes(change)
    }

    /// 先更新所有属性消费者，升级和按比例调整共用受体的 +40C、+414 即时请求。
    fn commit_attributes(&mut self, change: AttributeChange) -> Result<()> {
        self.refresh_attributes()?;
        let hp = self.runtime.attributes.integer("[hp max]")?;
        let mp = self.skill_environment.maximum_mp;
        let previous = self.session_maxima.replace((hp, mp));
        if !self.runtime.controlling || self.runtime.hp.dead {
            return Ok(());
        }
        let (hp, mp) = match (change, previous) {
            (AttributeChange::MaximumBonus { hp_ratio, mp_ratio }, _) => {
                // 两次乘积先存为 f32 再交 449F70。只有 HP 有一点下限，MP 可以为零。
                use crate::physics::round_coordinate;
                (round_coordinate(hp_ratio * hp as f32).max(1), round_coordinate(mp_ratio * mp as f32))
            }
            (AttributeChange::Town { level_up }, Some((old_hp, old_mp))) => {
                return self.apply_stamina(level_up || mp != old_mp, level_up || hp != old_hp);
            }
            (AttributeChange::Dungeon { level_up: true }, Some(_)) => (hp, mp),
            // 首份详情由入场初始化。副本普通重算只更新上限。
            _ => return Ok(()),
        };
        self.skill_environment.controlling = self.runtime.controlling;
        self.skill_environment.network_identity = self.runtime.network_identity;
        self.runtime.request_hp(hp, true)?;
        self.usage.mp.request(mp, true, &mut self.skill_environment)?;
        Ok(())
    }
    /// 重装所属 CHR 的真实初始属性；不重建角色或回满当前 HP/MP。
    pub fn reload_initial_attributes(&mut self, archive: &Archive) -> Result<()> {
        self.runtime.reload_initial_attributes(archive)?;
        self.refresh_attributes()
    }
    /// 角色自身成长共用公共装载器；职业层只刷新其已有 MP、动作和技能可用性消费者。
    pub fn recalculate_attributes(
        &mut self,
        archive: &Archive,
        level: i8,
        grow_type: u8,
    ) -> Result<()> {
        let attributes = self.growth_attributes(archive, level, grow_type)?;
        self.apply_growth_attributes(attributes)
    }

    /// 角色进度先于详情到达时，仍然按当前场景生成基础属性，装备由调用方叠加一次。
    pub fn growth_attributes(
        &self,
        archive: &Archive,
        level: i8,
        grow_type: u8,
    ) -> Result<crate::character::attributes::CharacterAttributes> {
        if self.skill_environment.modifier.mode == 4 && let Some(table) = &self.skill_table {
            let (_, doc) = dnf_pvf::character::Document::for_job(
                archive,
                self.skill_environment.job.try_into()?,
            )?;
            crate::character::attributes::CharacterAttributes::from_pvp(
                &doc, level, grow_type, None, table,
            )
        } else {
            self.runtime.growth_attributes(archive, level, grow_type)
        }
    }

    /// 4DE6AE 只作本地实际写入，不从城镇发起战斗 HP 或 MP 请求。
    pub fn apply_stamina(&mut self, mp: bool, hp: bool) -> Result<()> {
        if mp {
            let value = self
                .runtime
                .attributes
                .stamina_value(self.skill_environment.maximum_mp);
            self.usage
                .mp
                .assign(value, true, &mut self.skill_environment);
        }
        if hp {
            let value = self
                .runtime
                .attributes
                .stamina_value(self.runtime.attributes.integer("[hp max]")?);
            self.runtime.assign_hp(value, true);
        }
        Ok(())
    }

    /// 身份和进度的临时成长值只刷新公共消费者，最终上限变化等完整属性到达后判定。
    pub fn apply_growth_attributes(
        &mut self,
        attributes: crate::character::attributes::CharacterAttributes,
    ) -> Result<()> {
        self.update_level(attributes.level);
        self.runtime.attributes = attributes;
        self.refresh_attributes()?;
        self.refresh_player_skills()
    }

    /// +1DC 返回施放者的实际等级，只有这个值变动时才重登技能的换算参数。
    pub fn update_level(&mut self, level: i8) {
        if self.runtime.level == level {
            return;
        }
        self.runtime.level = level;
        if let Some(table) = &self.skill_table {
            for skill in self.runtime.skills.skills.values_mut() {
                skill.register_pvp(level.into(), table);
            }
        }
    }
    /// 4E3E10 经职业 +784（753860、779560 等）用有效等级重建常驻能力，不重放限时附加和出招。
    fn refresh_job_passives(&mut self) {
        if self.mage.is_some() {
            super::mage::elementalist::refresh_passive(
                &mut self.runtime,
                &mut self.skill_environment.modifier,
            );
        }
        if self.fighter.is_some() {
            super::fighter::buff::refresh_passive(
                &mut self.runtime,
                &mut self.skill_environment.modifier,
            );
        }
        if self.skill_environment.job == 4 {
            let modifier = &mut self.skill_environment.modifier;
            super::priest::monk::technical(&mut self.runtime, modifier);
            super::priest::crusader::refresh_passive(&mut self.runtime, modifier);
        }
    }

    /// 技能重装、升级和进入决斗场会重新生成允许表，72D55D 在公共表之后核对扫把和空中阶段。
    fn refresh_player_skills(&mut self) -> Result<()> {
        self.refresh_job_passives();
        self.profession.refresh(&mut self.runtime)?;
        if let Some(a) = &self.priest_awakening {
            a.prepare(&mut self.runtime, &mut self.skill_environment)?;
        }
        if let Some(t) = &self.twin { t.refresh(&mut self.runtime)?; }
        if let Some(mage) = &mut self.mage {
            mage.broom.refresh(&mut self.runtime, self.weapon)?;
        }
        Ok(())
    }
    /// 4CAA67..4CAB10 → 4BAC8E，普通地面两次着地分别选 11/12 号公共粒子。
    pub fn advance_particles(&mut self, archive: &Archive) -> Result<()> {
        self.particles.bind_random(&self.runtime.damage);
        if self.fighter.is_some(){
            for o in &mut self.objects.instances {
                if !o.dead {o.render_grappler_layers(self.particles.quality as usize)?;}
            }
        }
        if let Some(mage)=&mut self.mage {
            mage.buffs.emit(&self.runtime,&mut self.particles)?;
            mage.teana.emit(&self.runtime,&mut self.particles)?;
        }
        if let Some(mage)=&mut self.mage {mage.broom.emit(&self.runtime,&mut self.particles)?;}
        self.runtime.emit_appendage_particles(&mut self.particles)?;
        if let Profession::Swordman(s)=&mut self.profession {
            s.techniques.asura.particles(&self.runtime, &mut self.particles)?;
            s.techniques.blache_particles(&mut self.objects, &mut self.particles, self.runtime.resources.now_ms)?;
        }
        for (path, point, right, start) in self.effects.bursts.drain(..) {
            let source = crate::particle_scene::GraphicSource::load(archive, path)?;
            self.particles.emit_at(&source, point, right, start)?;
        }
        for effect in &mut self.effects.recovery {
            effect.advance(archive, &mut self.runtime, &mut self.particles)?;
        }
        self.effects.recovery.retain(|v| !v.effect.animation.finished);
        use crate::character::{
            movement::MovementDirection, runtime_resources::ActionOutput, state::DamagePhase,
        };
        let position = self.runtime.position();
        let res = &mut self.runtime.resources;
        res.statuses
            .advance_visuals(archive, &mut self.particles, position, res.facing == MovementDirection::Right, res.now_ms)?;
        self.runtime
            .appendages
            .advance_visuals(archive, res.now_ms)?;
        self.avatar_effect
            .advance(&mut self.runtime, &mut self.particles)?;
        self.effects
            .body
            .advance(&mut self.runtime, &mut self.particles)?;
        let res = &self.runtime.resources;
        for event in &res.outputs {
            if let ActionOutput::DamageLanding(phase) = event {
                let path = res.surface.landing_particle(*phase == DamagePhase::Motion);
                self.objects.outputs.push((
                    0,
                    self.runtime.position(),
                    res.facing == MovementDirection::Right,
                    crate::action::Command::Particle(path.into(), [0; 3]),
                ));
            }
        }
        let res = &mut self.runtime.resources;
        res.outputs.extend(
            res.motions
                .sounds
                .drain(..)
                .map(ActionOutput::SoundResource),
        );
        res.outputs
            .retain(|event| !matches!(event, ActionOutput::DamageLanding(_)));
        self.particles
            .advance(archive, &mut self.objects, self.runtime.resources.now_ms)
    }
    /// 一个真实对象按时间、共享输入、公共指令和职业 Z 顺序执行，状态仍通过请求/接收边界应用。
    pub fn update(
        &mut self,
        now_ms: i32,
        held: &BTreeSet<i32>,
        map: Option<&CNRDMap>,
    ) -> Result<()> {
        // 本机在本帧动作提交后消费，远端在收包后立即消费。无界面时不积压旧帧通知。
        self.effects.skill_cutscenes.clear();
        self.advance_fire_bomb(now_ms)?;
        self.skill_environment.maximum_mp = self.runtime.attributes.integer("[mp max]")?;
        self.skill_environment.cool_time_multiplier = self.runtime.attributes.cool_time_multiplier;
        self.skill_environment.dead = self.runtime.hp.dead;
        self.skill_environment.failure_motion.update(now_ms)?;
        let previous_now = self.runtime.resources.now_ms;
        let paused = self.runtime.hit_pause.is_some();
        let elapsed = self.runtime.hit_pause_elapsed(now_ms)?;
        // 4A7960 只冻结上一帧已存在的附层。动作回调可能在本帧创建或重启同一个槽的动画，
        // 因此在分派职业动作之前结算本段暂停，不能把新动画送回 previous_now。
        if paused {
            let frozen_until = now_ms.wrapping_sub(elapsed);
            for layer in self.effects.animations.iter_mut().filter(|e| e.attached) {
                layer.animation.advance_frozen(previous_now, frozen_until)?;
            }
        }
        // 同一次逐轴积分使用相同的活动物件列表，下一帧重新读取创建、销毁和脚本修改。
        let objects = self
            .objects
            .instances
            .iter()
            .filter_map(crate::world::PassiveObjectCollision::from_instance)
            .collect::<Vec<_>>();
        self.runtime.apply_shake_feedback(map, &objects)?;
        self.runtime.advance_with_objects(elapsed, map, &objects)?;
        self.runtime.advance_brawler_target(now_ms,map,&objects);
        let combo = match &self.profession {
            Profession::Swordman(s) => s.job.combo_accept_frame(
                SwordmanComboContext {
                    attack_skill: s.attack_state,
                    weapon_kind: s.job.input_state.weapon_kind,
                    alternate_combo: s.techniques.frenzy_combo,
                },
                self.runtime.action.attack_index,
            )?,
            Profession::Basic(j) => j
                .normal_attack(&self.runtime, self.runtime.action.attack_index, &self.skill_environment.modifier)
                .combo
                .get(self.runtime.action.attack_index as usize)
                .copied(),
        };
        self.skill_environment.now_ms = now_ms;
        self.skill_environment.mp_protection_start.take_if(|start| {
            now_ms.wrapping_sub(*start) >= self.usage.mp.decrease_block_limit_ms
        });
        self.skill_environment.controlling = self.runtime.controlling;
        self.runtime.advance_common_frame(
            now_ms,
            &mut self.usage.mp,
            &mut self.skill_environment,
        )?;
        if let Profession::Swordman(s) = &mut self.profession {
            s.techniques.refresh_stand_alone(&mut self.runtime, &mut s.job.input_state,
                &mut self.skill_environment.modifier)?;
            s.techniques.update_frame_commands(
                &mut self.runtime,
                combo,
                s.attack_state,
                s.job.input_state.weapon_kind,
                &mut self.skill_environment.modifier,
            )?;
        }
        if let Some(melee)=&mut self.melee {melee.frame_commands(&mut self.runtime)?;}
        if let Some(fighter) = &mut self.fighter {
            fighter.strikes.prepare(&mut self.runtime)?;
            fighter.strongest.prepare(&mut self.runtime)?;
            fighter.prepare_shift(&mut self.runtime)?;
            fighter.venom.prepare(&mut self.runtime, &self.objects)?;
        }
        if let Some(a) = &mut self.priest_awakening {
            a.advance(&mut self.runtime, &mut self.effects, &mut self.objects,
                self.particles.frame().local_owner && self.skill_environment.modifier.ai.is_none())?;
        }
        if let Some(gun) = &self.at_launcher { gun.prepare(&mut self.runtime)?; }
        if let Some(heavy) = &self.heavy {
            heavy.prepare_commands(&mut self.runtime)?;
        }
        if let Some(hawk) = &self.ranger_hawk {
            hawk.double.prepare_commands(&mut self.runtime)?;
        }
        // 瞄准间隔刚到时就同步开放 X、Z 和 78，避免仲裁后才开窗而丢失按下沿。
        if let Some(t) = &self.tactical {
            t.niel.allow_fire(&mut self.runtime, &self.objects)?;
        }
        if let Some(a) = &self.priest_awakening {
            a.prepare(&mut self.runtime, &mut self.skill_environment)?;
        }
        if let Some(physical) = &mut self.priest_physical {
            physical.prepare(&mut self.runtime)?;
        }
        let control = self.runtime.process_common_commands(
            held,
            combo,
            self.gunner
                .as_ref()
                .is_some_and(|g| g.owns_jump_completion()),
            // 男女神枪手共用滑铲。摇杆向上、向下允许相同的左右偏移，仍由拔枪末帧决定是否下射。
            self.gunner.is_some(),
        )?;
        self.skill_environment.input_direction = self.runtime.resources.input_directions[0];
        self.runtime.advance_target_cursor(elapsed)?;
        self.skill_environment.facing = self.runtime.resources.facing;
        self.runtime.resources.advance_frame_sounds();
        if matches!(self.profession, Profession::Basic(BasicJob::Mage)) {
            super::mage::update_mage(&mut self.runtime, self.mage_dash_hit)?;
        }
        // 4EE8C9 在到达期限时清除计时显示，同时解除技能入口限制。
        if self
            .skill_environment
            .limit_control_start
            .is_some_and(|start| {
                now_ms.wrapping_sub(start) >= self.usage.item_decrease_block_limit_ms
            })
        {
            self.end_limit_control();
        }
        for effect in &mut self.effects.following {
            effect.animation.advance(now_ms)?;
        }
        self.effects.afterimages.retain(|a|a.color(now_ms).is_some());
        if self.effects.frame_afterimages.is_some() {
            let layers=self.effects.snapshot_layers();
            let frames=self.effects.frame_afterimages.as_mut().unwrap();
            frames.advance(&self.runtime,layers)?;
            if frames.finished(){self.effects.frame_afterimages=None;}
        }
        self.advance_awakening_auras(now_ms)?;
        self.effects.flashes.retain(|flash| flash.sample(now_ms).is_some());
        self.effects.screen_flashes.retain(|flash| flash.sample(now_ms).is_some());
        for a in &mut self.effects.screen_animations {a.clock.advance(now_ms)?;}
        self.effects.screen_animations.retain(|a|!a.clock.finished);
        if self.effects.mono_layer.as_ref().is_some_and(|layer| layer.expired(now_ms)) {
            self.effects.mono_layer = None;
        }
        self.effects.following.retain(|e| !e.animation.finished);
        if let (Some(s), Some(gun)) = (&mut self.desperado, &self.gunner) {
            s.advance(&mut self.runtime, &mut self.objects, &mut self.effects, &mut self.skill_environment, gun, map)?;
        }
        if let Some(gunner) = &mut self.gunner {
            gunner.sample_napalm(&self.runtime,&self.skill_environment,held);
            gunner.update(
                &mut self.runtime,
                &mut self.objects,
                &mut self.effects,
                &mut self.skill_environment.modifier,
                self.particles.frame(),
            )?;
        }
        if let Some(t) = &mut self.twin {
            t.advance(&mut self.runtime, &mut self.effects, &mut self.objects, &mut self.skill_environment.modifier,
                self.particles.frame().local_owner, self.gunner.as_ref().context("missing gun")?)?;
        }
        if let (Some(rapid),Some(gun))=(&mut self.ranger_rapid,&self.gunner){
            rapid.advance(&mut self.runtime,&mut self.objects,&mut self.effects,&mut self.skill_environment.modifier,gun)?;
        }
        if let Some(gun) = &mut self.at_launcher { gun.advance(&mut self.runtime, &self.objects, map); }
        if let Some(h) = &mut self.heavy {
            h.advance(&mut self.runtime, &mut self.skill_environment.modifier, &mut self.effects,
                &mut self.objects, held, &mut self.particles)?;
        }
        if let (Some(dance), Some(gun)) = (&mut self.random_shoot, &self.gunner) {
            dance.advance(&mut self.runtime, &mut self.objects, &mut self.skill_environment.modifier,
                gun, self.particles.quality)?;
        }
        if let Some(hawk) = &mut self.ranger_hawk {
            hawk.advance(&mut self.runtime, &mut self.skill_environment.modifier, &mut self.effects, &mut self.objects)?;
            if let Some(gun)=&self.gunner {
                hawk.double.advance(&mut self.runtime,&mut self.skill_environment.modifier,&mut self.objects,gun,self.particles.quality as usize)?;
            }
        }
        if let Some(s) = &mut self.spitfire_squad {
            s.advance(&mut self.runtime,&mut self.skill_environment.modifier,&mut self.objects,&mut self.particles,
                &mut self.effects,self.gunner.as_ref().context("missing gun")?)?;
        }
        if let Some(a) = &mut self.at_mechanic {
            a.advance(&mut self.runtime, &mut self.skill_environment.modifier, &mut self.objects, &mut self.effects, held, map)?;
        }
        if let Some(a) = &mut self.mechanic_awakening {
            a.advance(&mut self.runtime, &mut self.skill_environment.modifier, &mut self.objects)?;
        }
        if let Some(o) = &mut self.ordnance {
            let down = o.mechanic.keys.held_by(&self.skill_environment.bindings,held,&self.runtime.resources);
            o.advance(&mut self.runtime, &mut self.skill_environment.modifier, &mut self.objects,down,&mut self.effects)?;
        }
        if let Some(t) = &mut self.punisher {
            t.advance(&mut self.runtime, &mut self.skill_environment.modifier, &mut self.objects,
                map, self.gunner.as_ref().context("missing gun")?, self.veiled_cut.as_deref_mut())?;
        }
        if let Some(g)=&mut self.gseries{g.advance(&mut self.runtime,&mut self.skill_environment.modifier,&mut self.objects)?;}
        Casting::update_gauge(&mut self.runtime, &mut self.effects.following)?;
        super::common::select_party_target(&mut self.runtime,&mut self.skill_environment)?;
        if self.fighter.is_some() {
            self.advance_nen_attack(held, map)?;
            self.advance_nen_flower()?;
        }
        let aiming=if let Some(o)=&self.ordnance {
            o.mechanic.commands.aiming(&mut self.runtime,&mut self.skill_environment,held)?
        }else{false};
        if !aiming {Casting::update(&mut self.runtime);}
        self.repeat_throw();
        if let Some(mage)=&mut self.mage {
            mage.awakening.quality=self.particles.quality;
            mage.advance(&mut self.runtime,self.weapon,&mut self.effects,&mut self.objects,&mut self.skill_environment.modifier)?;
            if let Some(map)=map {mage.battle.check_exit(&self.runtime,map);}
        }
        super::common::advance(self, held)?;
        // 71ABF6 的状态恢复必须在本帧的公共限时附加对象回收后、再次读取技能输入前完成。
        if let Some(t) = &mut self.twin { t.prepare(&mut self.runtime, &mut self.effects)?; }
        if let Some(mage)=&mut self.mage {mage.buffs.advance(&mut self.runtime,&mut self.skill_environment,&mut self.effects)?;}
        self.advance_super_armor()?;
        self.advance_fighting_aura();
        self.advance_priest_attack()?;
        if let Some(fighter) = &mut self.fighter {
            fighter.advance_lifecycle(&mut self.runtime)?;
            fighter.status.advance(&mut self.runtime, &mut self.skill_environment,
                &mut self.effects, &mut self.particles, &mut self.objects)?;

        }
        if let (Some(x), WeaponSubType::Priest(kind)) = (&mut self.exorcist, self.weapon) {
            x.update(&mut self.runtime, &mut self.skill_environment, &mut self.effects,
                &mut self.objects, held, kind)?;
        }
        if let Some(physical) = &mut self.priest_physical {
            physical.advance(&mut self.runtime, &mut self.skill_environment.modifier,
                &mut self.effects, &mut self.objects)?;
        }
        if let Some(s)=&mut self.monk {
            s.advance(&mut self.runtime,&mut self.skill_environment.modifier,&mut self.effects,&mut self.objects)?;
        }
        if let Some(s) = &mut self.smasher {
            s.update(&mut self.runtime)?;
        }
        if let Some(s) = &mut self.crusader_attacks {
            s.update(&mut self.runtime, &mut self.objects, &mut self.skill_environment,
                held, &mut self.effects, &mut self.particles)?;
        }
        if let Some(cast) = &mut self.crusader_awakening {
            cast.advance(&mut self.runtime);
        }
        if let Some(s) = &mut self.priest_apparition {
            s.update(&mut self.runtime, &mut self.effects, &mut self.objects, &mut self.skill_environment, &mut self.particles)?;
        }
        if let Some(s) = &mut self.will_driver {
            let WeaponSubType::Priest(kind) = self.weapon else { anyhow::bail!("invalid WillDriver job") };
            s.attacks.advance(&mut self.runtime)?;
            s.update(&mut self.runtime, &mut self.objects, &mut self.skill_environment, kind, held)?;
        }
        if let Some(h) = &self.heavy {
            h.update_stinger_input(&self.runtime, &self.skill_environment.bindings, held, &mut self.objects);
        }
        if let Some(s) = &mut self.satellite {
            s.advance_marks(now_ms)?;
            self.objects.screen_origin_y = self.particles.frame().origins.map(|v| v[0][1]);
        }
        if self.heavy.is_some(){
            self.objects.advance_steyr(&self.runtime,&mut self.skill_environment.modifier)?;
        }
        // 66300C 使用当前效果档，自动切档不重置已经启动的对象计时器。
        self.objects.effect_grade = Some(self.particles.quality);
        if let Some(at) = self.runtime.common_skills.purify_runes_at.take() {
            self.objects.purify_runes(at)?;
        }
        self.objects.advance_with_source(now_ms, self.runtime.position(), !self.runtime.hp.dead, map,
            Some(crate::skill::SkillSource { skills: &self.runtime.skills, modifier: &mut self.skill_environment.modifier }))?;
        if let Some(h) = &mut self.heavy {
            h.disjoin_stinger(&self.runtime, &mut self.objects, &mut self.particles)?;
        }
        if self.mage.is_some(){
            for o in &mut self.objects.instances{
                if o.definition.index==23054 {o.collider_graphics(&mut self.particles,now_ms)?;}
                if matches!(o.definition.index,23062|23063|23065|23067) {o.fusion_graphics(&mut self.particles,now_ms)?;}
                if o.gravity_direct(){o.gravity_smoke(&mut self.particles,now_ms)?;}
            }
        }
        if let Some(fighter) = &mut self.fighter { fighter.aura.prepare(&mut self.runtime, &self.objects)?; }
        if let Some(missile) = &self.missile
            && self.runtime.controlling && self.objects.has_pending_aim()
        {
            self.objects.initialize_aimed_projectiles(&missile.targets,
                self.runtime.resources.facing == crate::character::movement::MovementDirection::Right, true, now_ms)?;
        }
        self.install_source_parameters()?;
        // 6431E0 在对象换段时只提交一次，闪屏随后在角色已有的可视区和寿命检查中推进。
        for object in &mut self.objects.instances {
            if let Some(flash) = object.pending_flash.take() {
                self.effects.flash_screen(object.flash_check_view, flash);
            }
        }
        if let Some(x) = &mut self.exorcist && self.runtime.controlling && self.skill_environment.modifier.ai.is_none() {
            x.magic.objects.feedback(&mut self.objects, &mut self.effects, now_ms);
        }
        if self.skill_environment.job == 5 {
            self.objects.g0_feedback(&mut self.effects, now_ms,
                self.runtime.controlling && self.skill_environment.modifier.ai.is_none());
        }
        if self.mechanic_awakening.is_some() && self.runtime.controlling
            && self.skill_environment.modifier.ai.is_none()
        {
            self.effects.receive_gaebolg_zoom(&mut self.objects, now_ms, |_| true);
        }
        if self.emp_storm.is_some() && self.runtime.controlling {
            for object in &mut self.objects.instances {object.emp_zoom(&mut self.effects,now_ms);}
        }
        if let Profession::Swordman(s)=&mut self.profession {
            s.techniques.advance_asura(&mut self.runtime, &mut self.effects, &mut self.skill_environment.modifier)?;
            s.techniques.advance_ghosts(&mut self.runtime, &mut self.effects, &mut self.objects,
                &mut self.skill_environment.modifier, &mut s.job.input_state, map)?;
        }
        control.process_back_step(
            &mut PlayerSkillControl {
                after_use: None,
                input: &mut self.runtime.skill_input,
                skills: &mut self.runtime.skills,
                checker: &self.runtime.checker,
                usage: &mut self.usage,
                environment: &mut self.skill_environment,
            },
            &mut self.runtime.queue,
        )?;
        let mage_commands=crate::character::actions::CommonCommandMatches::from_checker(&self.runtime.checker,&self.runtime.bindings);
        if self.blessings.is_some() { self.advance_blessings(mage_commands.jump)?; }
        if let Some(fighter) = &mut self.fighter {
            fighter.combo.prepare(&mut self.runtime, &mut self.skill_environment, &self.objects, map)?;
            fighter.advance_periodic(&mut self.runtime, &mut self.effects, mage_commands, &mut self.skill_environment.modifier)?;
            fighter.striker.advance(&mut self.runtime, &mut self.objects, map, &objects)?;
        }
        let gseries_position=self.runtime.position();
        let mage_elapsed=self.runtime.elapsed_ms();
        if self.mage.is_some() {self.process_chasers()?;}
        let basic_attack=mage_commands.attack;
        if let Some(mage)=&mut self.mage {mage.warp.prepare_input(&mut self.runtime,map,&objects,&mut self.skill_environment.modifier)?;}
        if let Some(mage)=&mut self.mage {
            mage.broom.flight_input(&mut self.runtime,self.weapon,&mut self.skill_environment.modifier,&mut self.effects,&mut self.objects,held,mage_commands)?;
        }
        self.check_fighting_spirit()?;
        let baekho = self.exorcist.as_ref().map(|_| self.baekho_placement());
        let mut dance_random = self.random_shoot.as_ref()
            .map(|_| (self.runtime.damage.random.clone(), self.runtime.damage.clock));
        let g0_active = self.at_mechanic.is_some() && self.runtime.attributes.grow_type == 3
            && super::gunner::mechanic::gseries::can_start_g0(self);
        let mut overstrain = None;
        let mut after_use = |skills: &crate::skill::SkillCollection, id, env: &mut PlayerSkillEnvironment| {
            overstrain = super::fighter::brawler::overstrain(skills,id,env,&mut self.runtime.damage);
            overstrain.is_none()
        };
        if self.mage.is_some() {
            self.skill_environment.summoner.hp = [self.runtime.hp.value,self.runtime.attributes.integer("[hp max]")?];
        }
        let mut input = PlayerSkillControl {
            after_use: if self.fighter.is_some() {Some(&mut after_use)} else {None},
            input: &mut self.runtime.skill_input,
            skills: &mut self.runtime.skills,
            checker: &self.runtime.checker,
            usage: &mut self.usage,
            environment: &mut self.skill_environment,
        };
        super::common::process(&control, &mut input, &mut self.runtime.queue, &mut self.runtime.common_skills)?;
        match &mut self.profession {
            Profession::Swordman(s) => {
                if !s.techniques.process(
                    &control, s.attack_state, s.job.input_state.weapon_kind, &mut input, &mut self.runtime.queue,
                    held, &mut self.runtime.resources, &mut self.effects,
                    crate::character::actions::CommonCommandMatches::from_checker(&self.runtime.checker,&self.runtime.bindings).attack,
                    self.runtime.hp.value,self.runtime.regeneration_scene.hp_scale, self.runtime.attributes.integer("[hp max]")?, &self.runtime.common_skills,
                )? {
                    s.job.process(
                    &control,
                        s.attack_state,
                        &mut input,
                        &mut self.runtime.queue,
                    )?;
                }
                s.techniques.advance_eye(&mut self.runtime, &mut self.effects, self.particles.quality)?;
                s.techniques.advance_frenzy_visual(&self.runtime, &mut self.effects)?;
                s.techniques.advance_balls(&mut self.runtime,&mut self.effects,&mut self.skill_environment.modifier, self.particles.quality as usize)?;
                s.techniques.draw_hell(&mut self.runtime,&mut self.effects)?;
                s.techniques.advance_rave(&mut self.runtime,&mut self.effects,&mut self.objects,&mut self.skill_environment.modifier)?;
                s.techniques.advance_stand_alone(&mut self.runtime, &mut self.effects,
                    &mut self.objects, &mut self.skill_environment.modifier)?;
                s.techniques.advance_outrage(&mut self.runtime,&mut self.effects,&mut self.objects,map,&objects)?;
                s.techniques.advance_hop(&mut self.runtime,&mut self.objects,&mut self.skill_environment.modifier,map,&objects)?;
                s.techniques.advance_cast_armor(&mut self.runtime)?;
                s.techniques.advance_wave_area(&mut self.runtime, &mut self.effects, &mut self.skill_environment.modifier, &mut self.objects)?;
                s.techniques.advance_bead(&mut self.runtime, &mut self.effects, &mut self.skill_environment.modifier, &mut self.objects)?;
                s.techniques.advance_charge(&mut self.runtime, &mut self.effects, &mut self.skill_environment.modifier, &mut self.objects)?;
                s.techniques.advance_blood(&mut self.runtime, &mut self.skill_environment.modifier, &mut self.objects)?;
                s.techniques.advance_vane(&mut self.runtime,&mut self.effects,&mut self.skill_environment.modifier,&mut self.objects)?;
                s.techniques.advance_gore(&mut self.runtime,&self.effects,&mut self.skill_environment.modifier,&mut self.objects)?;
                s.techniques.advance_hundred(self.particles.quality, &mut self.runtime, &mut self.effects, &mut self.skill_environment.modifier, &mut self.objects)?;
                s.techniques.advance_ashen(&mut self.runtime, &mut self.effects, &mut self.skill_environment.modifier, &mut self.objects)?;
                s.techniques.advance_guard(&mut self.runtime, &mut self.effects,
                    &mut self.skill_environment.modifier, s.job.input_state.weapon_kind, &mut self.objects)?;
                s.techniques.emit(&mut self.runtime,&mut self.objects,&mut self.skill_environment.modifier,s.job.input_state.weapon_kind)?;
            }
            Profession::Basic(j) => {
                let requested = matches!(j, BasicJob::Priest) && super::priest::cast::process(
                    &control, &mut input, &mut self.runtime.queue, self.runtime.hp.value,
                    self.runtime.regeneration_scene.hp_scale, baekho, &self.objects)?;
                let requested = requested || self.priest_physical.is_some()
                    && super::priest::physical::process(&control, &mut input, &mut self.runtime.queue)?;
                let requested = requested || self.priest_apparition.is_some()
                    && super::priest::monk::apparition::process(&control, &mut input, &mut self.runtime.queue)?;
                let requested = requested || match &mut self.will_driver {
                    Some(driver) => driver.process(&control, &mut input, &mut self.runtime.queue,
                        self.runtime.skill_effects.priest_13)?,
                    None => false,
                };
                let requested = requested || if let Some(x) = &mut self.exorcist {
                    x.process(&control, &mut input, &mut self.runtime.queue,
                        &self.runtime.common_skills, mage_commands, now_ms)?
                } else { false };
                let requested = requested || if let Some(s)=&mut self.monk {
                    // 7687F1、7689A2 和 767EB5 读取当前状态的 +1E28，独立于角色创建时间。
                    let state_elapsed=self.runtime.resources.now_ms.wrapping_sub(self.runtime.resources.state_started_ms);
                    s.process(&control,&mut input,&mut self.runtime.queue,mage_commands,
                        self.runtime.skill_effects.priest_13,state_elapsed,self.runtime.regeneration_clock,self.runtime.resources.attributes.attack_speed)?
                } else {false};
                let requested = requested || if let Some(a) = &mut self.priest_awakening {
                    a.process(&control, &mut input, &mut self.runtime.queue, basic_attack,
                        self.runtime.skill_effects.priest_13)?
                } else { false };
                let requested = requested || if let Some(s) = &self.blessings {
                    s.process(&control, &mut input, &mut self.runtime.queue)?
                } else { false };
                let requested = requested || if let Some(s) = &mut self.crusader_attacks {
                    s.process(&control, &mut input, &mut self.runtime.queue, mage_commands.jump)?
                } else { false };
                let requested = requested || if let Some(cast) = &self.crusader_awakening {
                    cast.process(&control, &mut input, &mut self.runtime.queue)?
                } else { false };
                let requested = requested || if let Some(t) = &mut self.twin {
                    t.process(&control, &mut input, &mut self.runtime.queue, held, &self.runtime.resources,
                        mage_commands, self.runtime.common_skills.active(100))?
                } else { false };
                let requested=if let Some(mage)=&mut self.mage {
                    requested || mage.process(&control,&mut input,&mut self.runtime.queue,held,&self.runtime.resources,mage_commands,mage_elapsed,self.runtime.common_skills.active(37),self.runtime.common_skills.active(30))?
                } else {requested};
                // 7215CA…721FA1 的近身技与射击先于 7224F8 的重火器、机器人和弹药查询。
                let requested=requested || j.gunner() && super::gunner::windmill::Windmill::process_window(
                    &control,&mut input,&mut self.runtime.queue,basic_attack)?;
                let requested=requested || j.gunner() && j.process(&control, &mut input, &mut self.runtime.queue)?;
                let requested=requested||if let (Some(rapid),Some(gun))=(&mut self.ranger_rapid,&self.gunner){
                    rapid.process(&control,&mut input,&mut self.runtime.queue,&mut self.runtime.resources,gun,mage_commands)?
                }else{false};
                let requested = requested || if let (Some(dance), Some((rng, clock))) =
                    (&mut self.random_shoot, &mut dance_random) {
                    dance.process(&control, &mut input, &mut self.runtime.queue, mage_commands, mage_elapsed,
                        &self.runtime.resources, self.runtime.movement.animation_rate,
                        || crate::random::next_time_random(None, &mut rng.borrow_mut(), clock))?
                } else { false };
                let requested = requested || self.desperado.is_some() && super::gunner::ranger_awakening::process(
                    &control, &mut input, &mut self.runtime.queue, self.runtime.resources.gunner_weapon)?;
                let requested = requested || if let Some(hawk) = &mut self.ranger_hawk {
                    hawk.process(&control, &mut input, &mut self.runtime.queue)?
                        || hawk.double.process(&control,&mut input,&mut self.runtime.queue,&self.runtime.resources,basic_attack)?
                } else {false};
                let requested = requested || if let Some(g) = &mut self.gunner {
                    g.process_napalm(&control,&mut input,&mut self.runtime.queue)?
                        || g.process_cannon(&control,&mut input,&mut self.runtime.queue,held,&self.runtime.resources,self.runtime.network_identity)?
                } else {false};
                let requested = requested || if let Some(h) = &mut self.heavy {
                    h.process(&control, &mut input, &mut self.runtime.queue, held, &self.runtime.resources)?
                } else { false };
                let requested = requested || if let Some(s)=&mut self.spitfire_squad {
                    s.process(&control,&mut input,&mut self.runtime.queue,&self.objects)?
                } else {false};
                let requested = requested || if let Some(o) = &mut self.ordnance {
                    o.process(&control, &mut input, &mut self.runtime.queue, &self.runtime.resources,
                        &self.runtime.skill_effects, mage_elapsed)?
                } else { false };
                let requested = requested || if let Some(h) = &self.heavy {
                    h.process_uranium(&control, &mut input, &mut self.runtime.queue)?
                } else { false };
                let requested = requested || self.satellite.is_some()
                    && super::gunner::launcher_satellite::process(&control, &mut input, &mut self.runtime.queue)?;
                let requested = requested || if let Some(t)=&mut self.tactical {
                    t.process(&control,&mut input,&mut self.runtime.queue,mage_commands)?
                } else {false};
                let requested = requested || if let Some(g)=&mut self.gseries {
                    g.process(&control,&mut input,&mut self.runtime.queue,now_ms,gseries_position,&mut self.objects)?
                }else{false};
                let requested = requested || self.mechanic_air.is_some()
                    && super::gunner::mechanic::air::process(&control, &mut input, &mut self.runtime.queue)?;
                let requested = requested || self.at_mechanic.is_some()
                    && self.runtime.attributes.grow_type == 3
                    && super::at_gunner::at_mechanic::AtMechanic::process(
                        &control, &mut input, &mut self.runtime.queue, g0_active)?;
                let requested = requested || self.mechanic_awakening.is_some()
                    && super::gunner::mechanic::awakening::Awakening::process(&control, &mut input, &mut self.runtime.queue)?;
                let requested = requested || j.gunner()
                    && super::gunner::ammo::process(&control, &mut input, &mut self.runtime.queue)?;
                let requested = requested || if let Some(gun) = &self.at_launcher
                    && self.runtime.attributes.grow_type == 2 {
                    gun.process(&control, &mut input, &mut self.runtime.queue, basic_attack,
                        &mut self.objects, self.runtime.resources.now_ms)?
                } else { false };
                let requested = requested || self.emp_storm.is_some() && self.runtime.attributes.grow_type == 4
                    && super::at_gunner::at_spitfire::process(&control, &mut input, &mut self.runtime.queue)?;
                let requested = requested || if let Some(fighter) = &mut self.fighter {
                    fighter.process(&control, self.runtime.resources.input_directions[1], &mut input, &mut self.runtime.queue)?
                        || fighter.suplex.holds.process(&control,&mut input,&mut self.runtime.queue,held,&self.runtime.resources,mage_commands)?
                        || fighter.grappler.process(&control, &mut input, &mut self.runtime.queue, held, &self.runtime.resources)?
                } else {false};
                if !requested && !j.gunner() {
                    j.process(&control, &mut input, &mut self.runtime.queue)?;
                }
            }
        }
        // 76A04B 传递本帧按键样本，先于同帧的 05 提交，禁止滞后到下一段出拳。
        if let Some(s)=&mut self.monk {s.sample(&mut self.runtime,&mut self.skill_environment.modifier)?;}
        if let Some(t)=&mut self.tactical{
            t.c4.advance(&mut self.runtime,&mut self.skill_environment,&mut self.objects,&mut self.effects,held)?;
            t.niel.advance(&mut self.runtime,&mut self.skill_environment.modifier,&mut self.objects,&mut self.effects,map,elapsed,self.particles.quality)?;
        }
        if let Some(a) = &mut self.priest_awakening {
            a.success(&self.runtime, &mut self.effects)?;
        }
        if let Some(level)=overstrain {super::fighter::brawler::stun(self,level)?;}
        if let (Some(rapid),Some(gun))=(&mut self.ranger_rapid,&self.gunner){
            rapid.flush_walk(&self.runtime,gun,&mut self.skill_environment.modifier);
        }
        if let Some(mage)=&mut self.mage {
            mage.pierce.flush(&mut self.runtime)?;
            super::mage::summoner::advance(&mut self.runtime, &mut self.skill_environment.summoner)?;
        }
        if self.mage.is_some() && self.runtime.controlling && self.runtime.queue.unsent().is_some() {
            super::mage::witch::prepare(&mut self.runtime,&mut self.skill_environment.modifier)?;
        }
        for effect in &mut self.effects.animations {
            if effect.attached {
                effect.animation.advance(now_ms)?;
                if let Some(tag) = effect.animation.take_frame_sound() {
                    self.runtime.resources.play(tag);
                }
                if effect.animation.finished && effect.animation.detach_on_finish {
                    effect.attached = false;
                }
            }
        }
        self.launch_phase
            .update(&mut self.runtime, &mut self.effects, self.weapon)?;
        if let Some(m) = &mut self.melee {
            m.advance(&mut self.runtime, &mut self.effects)?;
            if let Some(raid) = &mut m.air_raid {
                raid.advance(&mut self.runtime, &mut self.skill_environment.modifier, map, &objects)?;
            }
        }
        if let Some(fighter) = &mut self.fighter {
            let modifier = &mut self.skill_environment.modifier;
            fighter.projectiles.advance(&mut self.runtime, &mut self.objects, &mut self.effects, modifier)?;
            fighter.venom.advance(&mut self.runtime, &mut self.objects, &mut self.effects, modifier)?;
            fighter.strongest.advance(&mut self.runtime, &mut self.effects, &mut self.objects, modifier)?;
            fighter.advance(&mut self.runtime, modifier)?;
            fighter.grappler.update_effects(&mut self.runtime,&mut self.objects,&mut self.effects)?;
            fighter.suplex.holds.lift(&mut self.runtime,&self.objects,map);
            fighter.suplex.advance(&mut self.runtime, &mut self.skill_environment, &mut self.usage.mp, &mut self.objects, &mut self.effects)?;
            if let Some(map)=map {fighter.suplex.brawler.check_exit(&self.runtime,map,&objects);}
            fighter.strikes.advance(&mut self.runtime, &mut self.skill_environment.modifier, &mut self.effects, &mut self.objects, map, &objects)?;
        }
        let state = self.runtime.action.state;
        if (matches!(self.profession,Profession::Basic(job) if state==job.launch().state)
                && !self.heavy.as_ref().is_some_and(|h| h.confirmed())
            || self
                .melee
                .as_ref()
                .is_some_and(|motion| motion.state() == state && !(matches!(&self.profession,Profession::Swordman(s) if s.techniques.charged_attack(state)))))
            && self
                .runtime
                .resources
                .motions
                .motion_snapshot()
                .is_some_and(|m| m.finished)
        {
            self.runtime.queue.request(
                CharacterState::Standing,
                Vec::new(),
                0,
                self.runtime.controlling,
                false,
            );
        }
        if let Profession::Swordman(s) = &mut self.profession
            && let Some(upper) = &mut s.upper_slash
            && self.runtime.action.state == CharacterState::NormalAttack
            && s.attack_state == SwordmanAttackState::UpperSlash
        {
            let frame = self
                .runtime
                .resources
                .motions
                .motion_snapshot()
                .map_or(-1, |motion| motion.frame);
            upper.update(
                frame,
                Some(s.job.input_state.weapon_kind),
                &mut EffectEnvironment {
                    effects: &mut self.effects,
                    motions: &mut self.runtime.resources.motions,
                    modifier: &mut self.skill_environment.modifier,
                    now_ms,
                    animation_percent: self.runtime.resources.animation_percent,
                },
            )?;
        }
        // 原绘制检查会在动作切换后选择时间零处的帧，不能让新 Move/Jump 主体空一帧。
        self.runtime.resources.motions.advance(now_ms)?;
        // 844096 被抛者以自身双标识创建身体碰撞物，逐帧读取本人动作。
        for o in self.objects.instances.iter_mut().filter(|o| !o.dead && o.definition.index == 30250 && o.body_target.is_some()) {
            o.follow_thrown_body(&self.runtime)?;
        }
        Ok(())
    }
    /// 本地验证接收层和实际对等接收层共用此技能通知入口，冷却在接收时启动。
    pub fn receive_skill_use(
        &mut self,
        notification: &crate::character::skill_use::SkillUseNotification,
    ) -> Result<()> {
        let index = i32::from(notification.skill);
        let skill = self
            .runtime
            .skills
            .skills
            .get(&index)
            .context("received skill instance missing")?;
        // 77DAF5 再次使用开关技能的通知只结束效果，不重复扣除材料。
        if self.runtime.common_skills.sustained_for(index, self.runtime.resources.now_ms).is_some() {
            // 4E4700 移除维持技能前，先结算到关闭时刻。
            super::common::advance_maintain_mp(self, true)?;
            return super::common::stop_sustain(&mut self.runtime, &mut self.skill_environment, index);
        }
        let wear = skill.data.durability_decrease_rate.map(|rate| (rate, skill.data.weapon_effect_type));
        let kind = skill.data.skill_type;
        // 4E9F54 同一接收入口负责本机与 18h 以外的技能使用通知。按 SKL 逐组派发。
        if skill.data.consume_items.iter().any(|c| c.item == 0xbdd) {
            use crate::character::skill_use::SkillUseEnvironment;
            let second = skill.data.learning.second_type();
            for (item, count) in self.skill_environment.item_requirements(skill)? {
                if item == 0xbdd {
                    self.cube_events.get_mut().push((count, second));
                }
            }
        }
        let auto_cooltime = skill.data.auto_cooltime_apply;
        // 945C54 → 77DA70 → 4D1490 → 4E9CE0。仅控制者在耐久和冷却前遍历实际穿戴的 23 个部位。
        if self.runtime.controlling {
            use crate::character::equipment_effects::attack::SkillUseEffect;
            let modifier = &mut self.skill_environment.modifier;
            for i in 0..modifier.slots.len() {
                match modifier.slots[i].skill_use_effect(index) {
                    Some(SkillUseEffect::WaveMark) if matches!(self.profession, Profession::Swordman(_)) => {
                        let now = self.runtime.resources.now_ms;
                        super::swordman::techniques::asura::grant_mark(&mut self.runtime, modifier, now)?;
                    }
                    _ => {}
                }
            }
        }
        if let Some((rate, effect)) = wear {
            let percent = super::gunner::at_launcher_overheat::wear_percent(
                &self.runtime, &mut self.skill_environment.modifier, index,
            );
            self.runtime.skill_wear_with_percent(rate, effect, percent);
        }
        // 4E9DCB → 4BBCA0 在技能磨损后写入当前技能号。
        self.runtime.action.current_attack_skill = index;
        if auto_cooltime == 1 {
            let duration_override_ms = if self.twin.is_some() && self.runtime.common_skills.active(100) {
                super::at_gunner::at_ranger::cooldown(&self.runtime, &mut self.skill_environment.modifier, index)
            } else if matches!(self.profession, Profession::Swordman(_)) {
                if self.runtime.common_skills.active(88) && (20..=22).contains(&index) {
                    super::swordman::techniques::wave_eye::cool_time(&self.runtime,&mut self.skill_environment,index)
                } else { super::swordman::techniques::berserker::cool_time(&self.runtime,
                    &mut self.skill_environment, index, i32::from(notification.level))? }
            } else if self.mage.is_some() {
                super::mage::buffs::cool_time(&self.runtime,&mut self.skill_environment,index,i32::from(notification.level))?
            } else {None};
            self.runtime.skills.start_cool_time(
                index,
                CoolTimeRequest {
                    level: i32::from(notification.level),
                    multiplier: 1.,
                    duration_override_ms,
                    now_ms: self.runtime.resources.now_ms,
                },
                Some(&mut self.skill_environment.owner()),
            )?;
        } else if auto_cooltime == -1 {
            let now = self.runtime.resources.now_ms;
            self.runtime.skills.reset_cool_time(index, &mut || now)?;
        }
        // 945C54 先按本次指令优惠结算冷却，945C75、945CDB 再经 56BA90 清除 +3C8。
        // 封印后 561800 直接返回，不会在下次快捷键查询时替上一次使用清理该标志。
        if notification.run_skill_hooks {
            self.runtime
                .skills
                .skills
                .get_mut(&index)
                .context("received skill instance missing")?
                .command_advantage = false;
        }
        if let Some(mage)=&mut self.mage {
            mage.buffs.used(&mut self.runtime,&mut self.skill_environment,&mut self.effects,index)?;
        }
        if let Some(fighter) = &mut self.fighter {
            fighter.status.used(&mut self.runtime, &mut self.skill_environment, &mut self.effects, index, kind)?;
        }
        self.observe_fighting_spirit(index)?;
        if index==42 && self.ordnance.is_some() { self.crisis_used()?; }
        if let Some(a) = &mut self.priest_awakening {
            a.used(&mut self.runtime, &mut self.skill_environment, &mut self.effects, index, kind)?;
        }
        self.effects.body.receive_skill(&self.runtime, kind);
        if self.skill_environment.modifier.ai.is_none() {
            self.effects.skill_cutscenes.push((index, self.runtime.resources.facing));
        }
        Ok(())
    }
    /// 48F8FF 调 +F8 取得跟随坐标。6D9E98 仅在状态六十且龙头尚存在时覆盖公共坐标。
    pub fn camera_position(&self)->[i32;3] {
        if let Some(pos) = self.at_mechanic.as_ref().and_then(|a| a.camera()) { return pos; }
        if let Some(pos) = self.at_launcher.as_ref().and_then(|g| g.camera(&self.runtime, &self.objects)) { return pos; }
        if let Some(pos)=self.tactical.as_ref().and_then(|t|t.niel.focus){return pos;}
        if let Some(pos)=self.mine_camera(){return pos;}
        if self.runtime.action.state.job::<super::fighter::FighterState>()==Some(super::fighter::FighterState::LightningDragon)
            && let Some(pos)=self.lightning_dragon_position() {return pos;}
        let body=self.runtime.position();
        if let Some(point)=self.mage.as_ref().and_then(|m|m.storm.camera(&self.runtime)){return point;}
        if let Some(pos)=self.mage.as_ref().and_then(|m|m.awakening.camera_position(&self.runtime)){return pos;}
        if self.runtime.action.state.job::<super::mage::MageState>()==Some(super::mage::MageState::CasillasSword)
            && let Some([x,y,_])=self.skill_environment.summoner.camera {return [x,y,body[2]];}
        self.camera_return.as_ref().map_or(body,|camera|camera.position(body,self.runtime.resources.now_ms))
    }
    /// 停止当前房间的圣职者近战与抓取。换房时先解除持有，不能将已注销的对象身份交到下一房间。
    fn leave_priest_melee(&mut self) -> Result<()> {
        self.exorcist_mastery.clear_reports();
        if let Some(s)=&mut self.monk {
            s.clear_room();
            if super::priest::monk::handles(self.runtime.action.state){
                self.runtime.queue.clear();
                self.receive_state(&StateRequest{state:CharacterState::Standing,arguments:vec![],priority:0,sent:true})?;
            }
        }
        let Some(smasher) = &mut self.smasher else { return Ok(()) };
        smasher.leave_room();
        let state = self.runtime.action.state;
        if super::priest::physical::handles(state)
            || state == super::priest::smasher::state()
            || state == super::priest::launch().state
        {
            self.runtime.queue.clear();
            self.receive_state(&StateRequest {
                state: CharacterState::Standing, arguments: vec![], priority: 0, sent: true,
            })?;
        }
        Ok(())
    }
    /// 完整离开副本时同时清除装弹和投掷间隔。普通换房只保留装弹数。
    pub fn clear_object_effects(&mut self) -> Result<()> {
        if let Some(s) = &mut self.priest_apparition {
            s.clear(&mut self.runtime,&mut self.effects);
        }
        self.leave_driver_scene(true)?;
        self.awakening_recipient = None;
        if let Some(cast) = &mut self.crusader_awakening {
            cast.reset();
            if self.runtime.action.state == super::priest::crusader::awakening::state() {
                self.runtime.queue.clear();
                self.receive_state(&StateRequest { state: CharacterState::Standing,
                    arguments: vec![], priority: 0, sent: true })?;
            }
        }
        self.leave_priest_melee()?;
        super::priest::evil::leave(&mut self.effects);
        if let Some(a) = &mut self.priest_awakening {
            a.reset(&mut self.skill_environment);
            if self.runtime.action.state == super::priest::monk::awakening::state() {
                self.runtime.queue.clear();
                self.receive_state(&StateRequest { state: CharacterState::Standing,
                    arguments: vec![], priority: 0, sent: true })?;
            }
        }
        self.objects.cancel_room_followers();
        if let Some(s) = &mut self.satellite {
            s.leave(&mut self.runtime, &mut self.effects, false);
            s.reset(&mut self.runtime);
        }
        if let Some(h) = &mut self.heavy { h.clear_steyr(); }
        if let Some(a) = &mut self.at_mechanic { a.leave(&mut self.effects, &mut self.objects, true); }
        if let Some(dance) = &mut self.random_shoot {
            dance.leave(&mut self.runtime, CharacterState::Standing, &mut self.effects);
        }
        if let Some(a) = &mut self.mechanic_awakening { a.reset(&mut self.effects); }
        if let Some(mage)=&mut self.mage {
            mage.teana.clear(&mut self.runtime,&mut self.effects,&mut mage.chaser)?;
            mage.chaser.clear(&mut self.runtime,&mut self.effects);
        }
        self.effects.camera_zoom = None;
        self.camera_return=None;
        self.effects.screen_animations.clear();
        if let Some(f) = &mut self.fighter {
            f.strongest.reset(&mut self.runtime,&mut self.effects)?;
            f.suplex.reset(&mut self.runtime,&mut self.effects)?; f.grappler.locks.clear(); f.aura.reset(); f.projectiles.nen.reset_room();
            f.status.reset(&mut self.effects);
            self.fighter_illusions.clear();
            self.reset_nen_flower();
            if let Some(f) = &mut self.fighter { f.venom.reset(&mut self.runtime); }
        }
        if let Some(o) = &mut self.ordnance {
            if let Some(g)=&mut self.gseries {g.clear(&mut self.runtime);}
            o.reset(&mut self.runtime, true);
            if let Some(air) = &mut self.mechanic_air { air.reset(); }
            self.gunner_hold = None;
        }
        self.effects.recovery.clear();
        self.runtime.clear_object_effects()?;
        // 首房和决斗场将在此后重建实际属性，须先补回被清空的常驻行。
        self.refresh_job_passives();
        Ok(())
    }
    /// 房间物件销毁前先退出绑定旧目标或旧坐标的动作，角色与 APC 走同一清理路径。
    pub fn leave_room_objects(&mut self, now: i32) -> Result<()> {
        if self.crusader_attacks.as_mut().is_some_and(|v|v.exit_room(&self.runtime)) {
            self.runtime.queue.clear();
            self.receive_state(&StateRequest{state:CharacterState::Standing,arguments:vec![],priority:0,sent:true})?;
        }
        self.runtime.sync_baekho(false,now);
        self.awakening_recipient = None;
        if let Some(b)=&mut self.blessings {
            b.leave_room(&mut self.effects);
            if self.runtime.action.state == CharacterState::for_job(super::priest::PriestState::HealWind)
                || self.runtime.casting.is_some_and(|cast| cast.item_style==0 && matches!(cast.skill,19..=24|45)) {
                self.runtime.queue.clear();
                self.receive_state(&StateRequest{state:CharacterState::Standing,arguments:vec![],priority:0,sent:true})?;
            }
        }
        if let Some(cast) = &mut self.crusader_awakening {
            cast.reset();
            if self.runtime.action.state == super::priest::crusader::awakening::state() {
                self.runtime.queue.clear();
                self.receive_state(&StateRequest { state: CharacterState::Standing,
                    arguments: vec![], priority: 0, sent: true })?;
            }
        }
        self.leave_priest_melee()?;
        if let Some(a) = &mut self.priest_awakening {
            a.reset(&mut self.skill_environment);
            if self.runtime.action.state == super::priest::monk::awakening::state() {
                self.runtime.queue.clear();
                self.receive_state(&StateRequest { state: CharacterState::Standing,
                    arguments: vec![], priority: 0, sent: true })?;
            }
        }
        if let Some(x) = &mut self.exorcist {
            let leave = x.active(&self.runtime);
            x.reset();
            if leave {
                self.runtime.queue.clear();
                self.receive_state(&StateRequest {state:CharacterState::Standing,arguments:vec![],priority:0,sent:true})?;
            }
        }
        self.objects.cancel_room_followers();
        if !self.runtime.hp.dead {
            self.objects.prepare_room_followers();
        }
        // 7012D0 → 7013FA 换房复位对等封印位，技能栏本人的 +338 保留，由 71AB36 再同步。
        self.runtime.skill_effects.overheat_sealed = false;
        if let Some(s) = &mut self.priest_apparition
            && s.leave_room(&self.runtime,&mut self.effects) {
            self.runtime.queue.clear();
            self.receive_state(&StateRequest{state:CharacterState::Standing,arguments:vec![],priority:0,sent:true})?;
        }
        self.leave_driver_scene(false)?;
        if let Some(s)=&mut self.spitfire_squad && s.clear_room(&self.runtime){
            self.runtime.queue.clear();
            self.receive_state(&StateRequest{state:CharacterState::Standing,arguments:vec![],priority:0,sent:true})?;
        }
        if let Some(t)=&mut self.tactical{
            t.c4.clear_room(&mut self.runtime,&mut self.skill_environment,&mut self.objects)?;
            if self.runtime.action.state.job::<super::gunner::GunnerState>()==Some(super::gunner::GunnerState::C4Remote){
                self.runtime.queue.clear();
                self.receive_state(&StateRequest{state:CharacterState::Standing,arguments:vec![],priority:0,sent:true})?;
            }
        }
        if let Some(h) = &mut self.heavy { h.clear_steyr(); }
        if let Some(g) = &mut self.gunner {
            g.end_cannon_draw(&mut self.runtime)?;
            if g.cancel_cannon(&mut self.effects) && self.runtime.action.state == CharacterState::NormalAttack {
                self.runtime.queue.clear();
                self.receive_state(&StateRequest {
                    state: CharacterState::Standing, arguments: vec![], priority: 0, sent: true,
                })?;
            }
        }
        self.reset_napalm()?;
        if let Some(raid) = self.melee.as_mut().and_then(|m| m.air_raid.as_mut())
            && raid.leave_room(&mut self.runtime) {
            self.receive_state(&StateRequest {
                state: CharacterState::Standing, arguments: vec![], priority: 0, sent: true,
            })?;
        }
        if let Some(h) = &mut self.heavy && (h.reset_bombs(&self.runtime) || h.laser_active()) {
            self.runtime.queue.clear();
            self.receive_state(&StateRequest {state:CharacterState::Standing,arguments:vec![],priority:0,sent:true})?;
        }
        if let Some(a) = &mut self.at_mechanic { a.leave(&mut self.effects, &mut self.objects, true); }
        if let Some(gun) = &mut self.at_launcher { gun.leave(&mut self.runtime, &mut self.objects); }
        if let Some(rapid)=&mut self.ranger_rapid && rapid.active() {
            rapid.notification=None;
            self.runtime.queue.clear();
            self.receive_state(&StateRequest {state:CharacterState::Standing,arguments:vec![],priority:0,sent:true})?;
        }
        if let Some(t) = &mut self.twin {
            t.room(&mut self.effects);
            if super::at_gunner::at_ranger::handles(self.runtime.action.state) {
                self.runtime.queue.clear();
                self.receive_state(&StateRequest {state:CharacterState::Standing,arguments:vec![],priority:0,sent:true})?;
            }
        }
        if let Some(hawk)=&mut self.ranger_hawk {
            hawk.double.reset();
            if hawk.handles(self.runtime.action.state) || self.runtime.action.state==super::gunner::ranger_hawk::double::state() {
                self.runtime.queue.clear();
                self.receive_state(&StateRequest {state:CharacterState::Standing,arguments:vec![],priority:0,sent:true})?;
            }
        }
        self.runtime.resources.statuses.emp.clear();
        if let Some(a) = &mut self.mechanic_awakening { a.reset(&mut self.effects); }
        self.runtime.damage.brawler=Default::default();
        if let Some(f)=&mut self.fighter{f.brawler_strikes.lose_targets();}
        self.effects.camera_zoom=None;
        if let Some(f) = &mut self.fighter {
            f.strongest.reset(&mut self.runtime,&mut self.effects)?;
            f.status.leave_room(&mut self.runtime, &mut self.effects, &mut self.skill_environment)?;
        }
        if self.priest_cast.is_some() && self.runtime.casting.is_some_and(|c|
            c.item_style == 0 && super::priest::cast::SPELLS.contains(&c.skill)) {
            self.runtime.queue.clear();
            self.receive_state(&StateRequest {
                state: CharacterState::Standing, arguments: vec![], priority: 0, sent: true,
            })?;
        }
        self.runtime.common_skills.leave_room();
        if let Some(mage)=&mut self.mage {
            mage.buffs.leave_room();
            mage.spells.potions.reset();
            self.skill_environment.summoner=Default::default();
            self.objects.casillas_command=None;
            self.objects.skill_circle=None;
            mage.summoning.reset();
            mage.support.leave_room();
            mage.melee.leave_room();
            mage.battle.leave_room(&mut self.runtime,&mut self.effects)?;
            mage.broom.leave_room(&mut self.runtime,&mut self.effects)?;
            mage.teana.leave_room(&mut self.runtime,&mut self.effects,&mut mage.chaser)?;
            mage.chaser.leave_room(&mut self.runtime,&mut self.effects);
            mage.warp.leave_room();
            mage.devices.leave_room(&mut self.runtime,&mut self.effects)?;
            self.runtime.drop_target_cursor();
            // 旧房间的攻击或蓄力不能继续命中新场景的目标。走正常离开入口卸掉附层与受击覆盖。
            if self.runtime.casting.is_some() || self.runtime.action.state.job::<super::mage::MageState>().is_some() {
                mage.caster.clear(&mut self.runtime,&mut self.effects);
                self.runtime.queue.clear();
                self.receive_state(&StateRequest {state:CharacterState::Standing,arguments:vec![],priority:0,sent:true})?;
            }
        }
        if self.fighter.is_some() {
            self.fighter_illusions.clear();
            self.reset_nen_flower();
            if let Some(f) = &mut self.fighter {
                f.suplex.holds.throw_cooldown(&mut self.runtime,&mut self.skill_environment,CharacterState::Standing)?;
                f.suplex.reset(&mut self.runtime,&mut self.effects)?;
                f.grappler.locks.clear();
                f.aura.reset();
            }
            if self.runtime.action.state.job::<super::fighter::FighterState>().is_some()
                || self.runtime.casting.is_some_and(|c| c.item_style == 0 && matches!(c.skill, 8 | 12 | 13 | 15 | 16 | 30 | 31 | 36 | 40 | 42 | 55 | 69)) {
                self.runtime.queue.clear();
                self.receive_state(&StateRequest {
                    state: CharacterState::Standing, arguments: Vec::new(), priority: 0, sent: true,
                })?;
            }
        }
        if let Some(f)=&mut self.fighter { f.venom.reset(&mut self.runtime); }
        if let Some(o) = &mut self.ordnance {
            if let Some(s) = &mut self.satellite { s.reset(&mut self.runtime); }
            super::gunner::ammo::detach(&mut self.effects);
            if let Some(g)=&mut self.gseries {g.clear(&mut self.runtime);}
            o.reset(&mut self.runtime, false);
            if let Some(air) = &mut self.mechanic_air { air.reset(); }
            if let Some(emp) = &mut self.emp_storm { emp.clear(); }
            self.gunner_hold = None;
            // 51F313 → 704D00 → 4BDD8A 以状态零入场，28 转成的普攻也须退出。
            if matches!(self.runtime.action.state, CharacterState::JobSpecific(_) | CharacterState::Buff
                    | CharacterState::NormalAttack | CharacterState::DashAttack | CharacterState::JumpAttack)
                || self.satellite.is_some() && self.runtime.casting.is_some_and(|c| c.item_style == 0 && c.skill == 54)
                || self.emp_storm.is_some() && self.runtime.casting.is_some_and(|c| c.item_style == 0 && c.skill == 98)
                || self.runtime.casting.is_some_and(|c| c.item_style == 0 && matches!(c.skill, 1 | 2 | 27 | 30 | 31 | 38 | 43 | 50 | 56..=59 | 76..=81 | 83)) {
                self.runtime.queue.clear();
                self.receive_state(&StateRequest {
                    state: CharacterState::Standing, arguments: Vec::new(), priority: 0, sent: true,
                })?;
            }
        }
        self.effects.frame_afterimages=None;
        self.effects.flashes.clear();
        self.effects.screen_flashes.clear();
        self.effects.screen_animations.clear();
        self.effects.tails.clear();
        self.effects.bursts.clear();
        if matches!(self.profession, Profession::Swordman(_)) {
            if matches!(
                self.runtime.action.state.job::<SwordmanState>(),
                Some(
                    SwordmanState::VaneSlash | SwordmanState::BloodLust | SwordmanState::GrandWave | SwordmanState::ReflectGuard
                        | SwordmanState::HundredSwordReady
                        | SwordmanState::StandAloneWave
                        | SwordmanState::HundredSwordMove
                        | SwordmanState::HundredSwordFinish
                        | SwordmanState::GhostStepSlash
                        | SwordmanState::ShockWaveArea
                        | SwordmanState::WaveSpinAreaBomb
                )
            ) || self.runtime.casting.is_some_and(|c|c.skill==74 && c.item_style==0) {
                self.runtime.queue.clear();
                self.receive_state(&StateRequest {
                    state: CharacterState::Standing,
                    arguments: vec![],
                    priority: 0,
                    sent: true,
                })?;
            }
            if let Profession::Swordman(s) = &mut self.profession {
                self.runtime.common_skills.waves.leave_room();
                s.techniques.forget_room(&mut self.effects);
            }
        }
        self.camera_return=None;
        if let Some(f)=&mut self.fighter { f.projectiles.nen.reset_room(); }
        self.runtime.leave_room_objects(now)
    }
    /// 远端换段可能早于本地准备动作的末帧，按收包时的地形重查该方向的可达位置。
    pub(crate) fn receive_state_on_map(&mut self, request: &StateRequest, map: &CNRDMap) -> Result<()> {
        if let Some(gun) = &mut self.at_launcher { gun.check_exit(&self.runtime, map); }
        if let Some(mage)=&mut self.mage {mage.battle.check_exit(&self.runtime,map);}
        if let Some(f)=&mut self.fighter && self.runtime.action.state.job::<super::fighter::FighterState>()==Some(super::fighter::FighterState::Mount) {
            let active = self.objects.instances.iter().filter_map(crate::world::PassiveObjectCollision::from_instance).collect::<Vec<_>>();
            f.suplex.brawler.check_exit(&self.runtime,map,&active);
        }
        if request.state.job::<SwordmanState>() == Some(SwordmanState::GhostStepSlash)
            && request.arguments == [1] && self.runtime.action.state == request.state
            && let Profession::Swordman(s) = &mut self.profession {
            s.techniques.prepare_slash_move(&self.runtime, &self.objects, Some(map), &mut self.skill_environment.modifier);
        }
        if let Some(t) = &mut self.punisher {
            t.prepare_shot(&self.runtime, &self.objects, Some(map), request);
        }
        if request.state.job::<super::gunner::GunnerState>() == Some(super::gunner::GunnerState::AirRaid)
            && let Some(raid) = self.melee.as_mut().and_then(|m| m.air_raid.as_mut())
            && AirRaid::accepts(&self.runtime, request) {
            let active = self.objects.instances.iter().filter_map(crate::world::PassiveObjectCollision::from_instance).collect::<Vec<_>>();
            raid.prepare(&self.runtime, &mut self.skill_environment.modifier, Some(map), &active);
        }
        self.receive_state(request)
    }
    /// 公共收状态先保存命中停顿，再进入所属职业的状态分派。
    pub fn receive_state(&mut self, request: &StateRequest) -> Result<()> {
        if let Some(x)=&self.exorcist {x.validate(&self.runtime,request)?;}
        if let Some(s)=&self.smasher {
            if request.state==super::priest::smasher::state(){
                ensure!(s.accepts(&self.runtime,&request.arguments),"invalid smasher transition");
            }
            super::priest::physical::validate(&self.runtime,request)?;
        }
        if let Some(s)=&self.monk && super::priest::monk::handles(request.state) {
            ensure!(s.decode(&self.runtime,request.state,&request.arguments,&self.skill_environment.modifier).is_some(),"invalid infighter sequence");
        }
        // 76AF60…76AFBC 拒绝重复交付，不能因错误的 05 丢失已经登记的读条或创建。
        if matches!(self.profession, Profession::Basic(BasicJob::Priest))
            && request.state == super::priest::crusader::awakening::state()
        {
            ensure!(self.crusader_awakening.as_ref()
                .is_some_and(|a| a.accepts(&self.runtime, &request.arguments)), "invalid Apocalypse sequence");
        }
        // 76A3DE…76A63A 在拆除旧附层和暂停之前检查段号，拒绝重复或越段的 05。
        if matches!(self.profession, Profession::Basic(BasicJob::Priest))
            && request.state == super::priest::monk::awakening::state()
        {
            ensure!(self.priest_awakening.as_ref()
                .is_some_and(|a| a.accepts(&self.runtime, &request.arguments)), "invalid BigBangPunch sequence");
        }
        // 先核对阶段再撤旧动作，旧包、错误席位和无机体的 43 不能复位 79。
        if self.gunner.is_some() && request.state == super::at_gunner::at_mechanic::state() {
            ensure!(self.at_mechanic.as_ref().is_some_and(|a| a.accepts(&request.arguments))
                && (request.arguments != [0] || super::gunner::mechanic::gseries::can_start_g0(self)),
                "invalid G0 sequence");
        }
        if self.gunner.is_some() && request.state == super::at_gunner::at_launcher::state() {
            ensure!(self.at_launcher.as_ref().is_some_and(|gun|
                gun.accepts(&self.runtime, &request.arguments, &self.objects)), "invalid Ancient Trigger state");
        }
        if let Some(rapid)=&self.ranger_rapid {
            ensure!(rapid.accepts(&self.runtime,request),"invalid WalkShoot or MultiHeadShot transition");
        }
        if matches!(self.profession, Profession::Basic(BasicJob::AtGunner))
            && super::at_gunner::at_ranger::handles(request.state) {
            anyhow::ensure!(self.twin.as_ref().is_some_and(|t| t.accepts(&self.runtime, request)),
                "invalid TwinGunblade transition");
        }
        if self.gunner.is_some() && request.state.job::<super::gunner::GunnerState>() == Some(super::gunner::GunnerState::AirRaid) {
            ensure!(AirRaid::accepts(&self.runtime, request), "invalid AirRaid transition");
        }
        // 723E56 和 7112B5 检查男枪手本人已学的技能与无参状态。无效 05h 不得撤销原动作或重置创建资格。
        if self.gunner.is_some() && request.state.job::<super::gunner::GunnerState>() == Some(super::gunner::GunnerState::GaebolgPunch) {
            ensure!(self.mechanic_awakening.is_some() && request.arguments.is_empty()
                && self.runtime.skills.skills.get(&super::gunner::mechanic::awakening::PUNCH).is_some_and(|s| s.level > 0)
                && self.runtime.action.state != request.state, "invalid GaebolgPunch transition");
        }
        // 70BE00…70BE30 瞬踢退出只停发，状态二十八沿原连续链保留该附加对象。
        let stop_frame_afterimages=matches!(self.profession,Profession::Basic(job) if job.gunner())
            && ((self.runtime.action.state.job::<super::gunner::GunnerState>()==Some(super::gunner::GunnerState::FastKnee)
                && request.state.job::<super::gunner::GunnerState>()!=Some(super::gunner::GunnerState::NormalAttackSkill))
                // 70BAE9 浮空弹退出拔枪段（包括同状态换发射段）也停止新增快照。
                || (self.runtime.action.state==CharacterState::NormalAttack
                    && self.gunner.as_ref().is_some_and(|g|g.shooting_skill())));
        if let Profession::Swordman(s) = &self.profession
            && matches!(request.state.job::<SwordmanState>(), Some(SwordmanState::VaneSlash | SwordmanState::BloodLust))
        {
            ensure!(
                s.techniques.grab.accepts(&self.runtime, request),
                "invalid swordman grab target"
            );
        }
        if let Some(f) = &self.fighter && super::fighter::throw::Suplex::handles(request.state) {
            ensure!(f.suplex.accepts(&self.runtime, request), "invalid suplex transition {:?} -> {:?} {:?}", self.runtime.action.state, request.state, request.arguments);
        }
        if let Some(f) = &self.fighter && super::fighter::grappler::strikes::Strikes::handles(request.state) {
            ensure!(f.grappler.accepts(&self.runtime, request.state, &request.arguments), "invalid grappler strike");
        }
        if let Some(dance) = &self.random_shoot && dance.handles(request.state) {
            ensure!(dance.accepts(&self.runtime, request), "invalid RandomShoot transition");
        }
        if self.ordnance.is_some() && super::gunner::ranger_awakening::Desperado::handles(request.state, &request.arguments) {
            ensure!(self.desperado.as_ref().is_some_and(|s| s.accepts(&self.runtime, request)), "invalid Desperado transition");
        }
        if let Some(hawk)=&self.ranger_hawk && request.state==super::gunner::ranger_hawk::double::state() {
            ensure!(hawk.double.accepts(&self.runtime,self.gunner.as_ref().context("missing gun")?,request),"invalid DoubleGunhawk transition");
        }
        if let Some(hawk) = &self.ranger_hawk && hawk.handles(request.state) {
            ensure!(hawk.accepts(&self.runtime, request), "invalid gunner transition");
        }
        if let Some(t) = &self.punisher && t.handles(request.state) {
            ensure!(t.accepts(&self.runtime, request), "invalid tread shoot transition");
        }
        let pause = self.runtime.suspend_hit_pause_for_state()?;
        let temporary = !self.runtime.character.temporary_skill_levels.is_empty();
        let newly_dead = self.blessings.is_some() && request.state == CharacterState::Dead
            && self.runtime.action.state != CharacterState::Dead;
        let result = self.receive_state_entry(request).and_then(|()| {
            if newly_dead {self.sacrifice_soul()?;}
            Ok(())
        });
        if std::mem::take(&mut self.runtime.resources.temporary_levels_cleared) {
            self.runtime.skills.clear_temporary_levels();
        }
        if temporary && self.runtime.character.temporary_skill_levels.is_empty() {
            self.refresh_job_passives();
        }
        if temporary
            && self.runtime.character.temporary_skill_levels.is_empty()
            && matches!(self.profession, Profession::Swordman(_))
        {
            super::swordman::buff::refresh_wear(&mut self.runtime, &mut self.skill_environment);
        }
        self.runtime
            .restore_hit_pause_after_state(pause, request.state)?;
        // 4A8B20 → AD8290 对新挂接附层检查零时刻的当前帧。实例内的播放位保证同帧更新不重复。
        if result.is_ok() {
            if let Some(melee)=&mut self.melee {melee.state_entered(&self.runtime,&mut self.skill_environment.modifier);}
            if stop_frame_afterimages && let Some(frames)=&mut self.effects.frame_afterimages {frames.stop();}
            for layer in self.effects.animations.iter_mut().filter(|e| e.attached) {
                if let Some(tag) = layer.animation.take_frame_sound() {
                    self.runtime.resources.play(tag);
                }
            }
        }
        result
    }
    /// 角色和怪物的 13 命中回调只在试探期额外查询抓取防御。
    pub(crate) fn probing_grab(&self) -> bool {
        if self.exorcist.as_ref().is_some_and(|x|x.probing(&self.runtime)){return true;}
        self.smasher.as_ref().is_some_and(|s|s.trying(&self.runtime))
            || matches!(&self.profession, Profession::Swordman(s) if s.techniques.grab.trying(&self.runtime))
            || self.mage.as_ref().is_some_and(|m| m.broom.collecting() || m.battle.checking())
            || self.fighter.as_ref().is_some_and(|f| f.suplex.trying())
            || self.punisher.as_ref().is_some_and(|t| t.trying(&self.runtime))
            || self.heavy.as_ref().is_some_and(|h| h.trying(&self.runtime))
    }

    /// 在试探和首帧绑定时沿用同一虚表入口。70A4F8 踏射传零，70A713 的 BBQ 传一。
    pub(crate) fn grab_check(&self) -> crate::character::grab::GrabCheck {
        if self.exorcist.as_ref().is_some_and(|x|x.atomic(&self.runtime)){return crate::character::grab::GrabCheck::Unarmored;}
        use crate::character::grab::GrabCheck;
        if let Some(f) = &self.fighter {
            return f.suplex.grab_check();
        }
        if self.punisher.as_ref().is_some_and(|t| t.trying(&self.runtime) || t.target().is_some()) {
            return GrabCheck::IgnoreGrabFlag;
        }
        // 73705C、737218 均调用 +310，圆舞棍 736F9D 仍走 +30C(1)。
        if self.holds_until_release() || self.mage.as_ref().is_some_and(|m| m.broom.collecting()) {
            return GrabCheck::Hittable;
        }
        GrabCheck::Standard
    }

    /// 6DF7CF 在取试探结果时读取受体状态，普通拳与派生不能提前在输入阶段选择。
    pub(crate) fn grab_contact_with_state(
        &mut self, target:[u16;2], bounds:crate::collision::CollisionBox, damage:bool,
        count:i32, position:[i32;3], facing:crate::character::movement::MovementDirection, offset:Option<i32>,
    ) -> Result<()> {
        if let Some(mage)=&mut self.mage && mage.broom.collecting() {
            mage.broom.contact(&mut self.runtime,target,position,facing);
            return Ok(());
        }
        if let Some(f)=&mut self.fighter && f.suplex.brawler.trying() {
            return f.suplex.brawler.contact(&mut self.runtime,&mut self.usage,&mut self.skill_environment,
                target, damage, count, position, facing, offset);
        }
        if let Some(f)=&mut self.fighter && f.suplex.holds.trying() {
            use super::fighter::throw::holds::GrabKind;
            if f.suplex.holds.admit(&mut self.runtime, &mut self.objects, target, position, GrabKind::Grabbable, bounds)? {
                return Ok(());
            }
            f.suplex.holds.contact(&mut self.runtime,target,damage,facing,true,false);
            return Ok(());
        }
        if let Some(f) = &mut self.fighter && f.suplex.trying() {
            f.suplex.contact_facing(&mut self.runtime, target, facing);
            return Ok(());
        }
        self.grab_contact(target,bounds);
        Ok(())
    }

    /// 6E881C 与 6E7B17 在当前帧重新查目标，异常过期后不沿用试探时的数量。
    pub(crate) fn observe_abnormal_count(&mut self,target:[u16;2],count:i32) {
        if let Some(f)=&mut self.fighter {
            f.suplex.brawler.observe(u32::from(target[0])<<16|u32::from(target[1]),count);
        }
    }

    /// 78572B 对怪物和角色使用相同的组合身份和接触框。
    pub(crate) fn grab_contact(&mut self, target: [u16; 2], bounds: crate::collision::CollisionBox) {
        if let Some(x)=&mut self.exorcist && x.probing(&self.runtime) {x.contact(&mut self.runtime,target);return;}
        if let Some(s)=&mut self.smasher {
            s.contact(&mut self.runtime,u32::from(target[0])<<16|u32::from(target[1]));
            return;
        }
        if let Some(mage)=&mut self.mage {mage.battle.grab(&mut self.runtime,target);return;}
        if let Profession::Swordman(s) = &mut self.profession {
            s.techniques.grab.contact(&mut self.runtime, target, bounds);
        } else if let Some(f) = &mut self.fighter {
            f.suplex.contact(&mut self.runtime, target);
        } else if let Some(t) = &mut self.punisher && t.trying(&self.runtime) {
            t.contact(&mut self.runtime, target);
        } else if let Some(h) = &mut self.heavy && h.trying(&self.runtime) {
            h.contact(&mut self.runtime, target);
        }
    }
    /// 785A38 命中回调注册吸附，每个实例拥有独立的命中计时。
    pub(crate) fn draw_contact(&mut self,id:[u16;2],kind:TargetKind,key:u32){
        if let Profession::Swordman(s)=&mut self.profession {s.techniques.draw_contact(&self.runtime,id,kind,key);}
    }

    /// 锁链截击只登记本次动作实际命中且能被吸附的受体。
    pub(crate) fn twin_contact(&mut self, id: [u16; 2], pos: [i32; 3], can_pull: bool) {
        if let Some(t) = &mut self.twin { t.contact(&self.runtime, id, pos, can_pull); }
    }

    /// 6855E1、6858BD、685DB8 先取主视角，再由物件类型选择本地刀光或闪屏。
    pub(crate) fn twin_object_contact(&mut self, i:usize, bounds:crate::collision::CollisionBox)->Result<()> {
        if self.particles.frame().local_owner && let Some(t)=&mut self.twin {
            let index=self.objects.instances[i].definition.index;
            t.object_impact(&self.runtime,&mut self.effects,&mut self.objects,index,bounds)?;
        }
        Ok(())
    }

    /// 有效接触使用当帧相交范围，和受击随机计数分开处理。
    pub(crate) fn draw_contact_effect(&mut self,bounds:crate::collision::CollisionBox,y:i32,movable:bool)->Result<()> {
        if let Some(t) = &mut self.twin { t.impact(&self.runtime, &mut self.objects, bounds, y, self.particles.frame().local_owner, movable)?; }
        if let Profession::Swordman(s)=&self.profession {
            s.techniques.rave_contact_effect(&mut self.runtime,&mut self.objects,bounds,y)?;
        }
        Ok(())
    }

    /// 返回 5AC9A0 的目标点和两轴速度，动作中断时自动解除绑定。
    pub(crate) fn suction(&self,id:[u16;2])->Option<SuctionTarget>{
        if let Some(t) = &self.twin { return t.suction(&self.runtime, id); }
        let Profession::Swordman(s)=&self.profession else{return None};
        s.techniques.suction(&self.runtime,id)
    }

    /// 职业解析自己的确认参数，场景只验证组合身份、阵营、控制端和之前的接触。
    pub fn peer_grab_request(&self, state: u8, args: &[i32]) -> Option<[u16; 2]> {
        let action = CharacterState::from_native(state.into());
        let key = match &self.profession {
            Profession::Basic(BasicJob::Mage) => match (action.job::<super::mage::MageState>(),args){
                (Some(super::mage::MageState::PokeThrow), &[1,key])=>key,_=>return None
            },
            Profession::Basic(BasicJob::Fighter) => match (action.job::<super::fighter::FighterState>(), args) {
                (Some(super::fighter::FighterState::Suplex), &[key, 0 | 1]) => key,
                (Some(super::fighter::FighterState::ThrowEnemy), &[0,key])
                | (Some(super::fighter::FighterState::HoldUp), &[1,key])
                | (Some(super::fighter::FighterState::Typhoon), &[0|1,key])
                | (Some(super::fighter::FighterState::SuplexCyclone), &[0|2,key,0|1])=>key,
                (Some(super::fighter::FighterState::LegSuplex), &[0|1,n,u])=>return Some([n.try_into().ok()?,u.try_into().ok()?]),
                (Some(super::fighter::FighterState::GrabExplosion), &[1,net,id]) =>
                    return Some([net.try_into().ok()?,id.try_into().ok()?]),
                (Some(super::fighter::FighterState::Mount), &[0,key,0|1]) => key,
                _ => return None,
            },
            Profession::Swordman(_) => match (action.job::<SwordmanState>(), args) {
                (Some(SwordmanState::VaneSlash), &[1, key, _, _, _])
                | (Some(SwordmanState::BloodLust), &[1, 31, key]) => key,
                _ => return None,
            },
            Profession::Basic(BasicJob::Gunner | BasicJob::AtGunner) => match (action.job::<super::gunner::GunnerState>(), args) {
                (Some(super::gunner::GunnerState::TreadShoot), &[0, key]) => key,
                (Some(super::gunner::GunnerState::AerialKnee), &[14, network, uid]) =>
                    return Some([network.try_into().ok()?, uid.try_into().ok()?]),
                _ => return None,
            },
            _ if self.exorcist.is_some() && action.job::<super::priest::PriestState>()==Some(super::priest::PriestState::HomeRun) => {
                let &[1,key,time]=args else{return None};
                if time<0 {return None;}
                key
            }
            _ if self.smasher.is_some() && action == super::priest::smasher::state() => {
                let &[1, key] = args else { return None };
                key
            }
            _ => return None,
        };
        Some([(key as u32 >> 16) as u16, key as u16])
    }

    /// 6EFD36、6E8070 和 6EA5B9 的两项开关均为一，伏虎各次直击仍检查防御和 STUCK。
    pub fn checked_direct_hit(&self) -> bool {
        self.runtime.common_skills.delayed_hits.direct_offset.is_some() || self.dance_striking() || self.fighter.is_some() && self.runtime.action.state.job::<super::fighter::FighterState>()==Some(super::fighter::FighterState::Mount)
    }

    /// 763622、763917 的两次直击检查受体 +308，但不抽 STUCK。只供已经选出直击点的主体调用。
    pub fn direct_hit_flags(&self) -> [bool; 2] {
        if self.exorcist.is_some() && self.runtime.action.state.job::<super::priest::PriestState>()
            == Some(super::priest::PriestState::HomeRun)
        {
            [true, false]
        } else {
            [self.checked_direct_hit(); 2]
        }
    }

    /// 73589D 的两个检查开关都为零，接收时仍须核对已抓取的唯一身份。
    pub(crate) fn poke_throw_direct(&self) -> bool {
        self.mage.as_ref().is_some_and(|mage| mage.battle.target().is_some())
    }

    /// 已验证受体身份后为需要倒地图像的职业动作提供本帧姿态。
    pub fn bind_peer_grab_pose(&mut self, target:&CharacterRuntime) {
        if !self.runtime.controlling && let Some(f)=&mut self.fighter {f.suplex.brawler.bind_pose(target);}
    }

    /// 只有收到已验证的确认状态才能把非控制端的试探转为抓取，不能在接收旧 13 时自行发起。
    pub fn bind_peer_grab(&mut self, target: [u16; 2], state: u8) -> bool {
        if self.runtime.controlling { return false; }
        let action = CharacterState::from_native(state.into());
        let key = u32::from(target[0]) << 16 | u32::from(target[1]);
        if action==self.runtime.action.state && action.job::<super::priest::PriestState>()==Some(super::priest::PriestState::HomeRun)
            && let Some(x)=&mut self.exorcist {return x.bind_peer(&self.runtime,key);}
        if let Some(mage)=&mut self.mage && action.job::<super::mage::MageState>()==Some(super::mage::MageState::PokeThrow){return mage.battle.poke.bind(key);}
        if let Some(f)=&mut self.fighter && f.suplex.brawler.trying() {
            return f.suplex.brawler.bind_peer(action,key);
        }
        if let Some(f)=&mut self.fighter && f.suplex.holds.active() {return f.suplex.holds.bind(action,key);}
        if let Some(f) = &mut self.fighter && action.job::<super::fighter::FighterState>() == Some(super::fighter::FighterState::Suplex) {
            return f.suplex.bind_peer(key);
        }
        if let Some(t) = &mut self.punisher && action.job::<super::gunner::GunnerState>() == Some(super::gunner::GunnerState::TreadShoot) {
            return t.bind_peer(&self.runtime, key);
        }
        if let Some(h) = &mut self.heavy && action.job::<super::gunner::GunnerState>() == Some(super::gunner::GunnerState::AerialKnee) {
            return h.bind_peer(&self.runtime, key);
        }
        if self.runtime.action.state != action {
            return false;
        }
        match &mut self.profession {
            Profession::Swordman(s) => s.techniques.grab.bind_peer(&self.runtime, u32::from(target[0]) << 16 | u32::from(target[1])),
            _ => self.smasher.as_ref().is_some_and(|s|s.trying(&self.runtime)),
        }
    }

    /// 70D8C0 确认后从膝撞第二帧继续判交。枪手抓取只跟随受体，不消费 4FAF50 的直击次数。
    pub fn held_knee_contact(&self, id: [u16; 2]) -> bool {
        !self.runtime.controlling && self.heavy.as_ref().is_some_and(|h| {
            h.confirmed() && h.target() == Some(u32::from(id[0]) << 16 | u32::from(id[1]))
        })
    }

    /// 4FAF50 的主动直击只绑定本次职业动作已经确认的目标。
    pub fn receive_direct(&mut self, id: [u16; 2]) -> bool {
        if !self.runtime.controlling && let Some(x)=&mut self.exorcist && x.receive_direct(u32::from(id[0])<<16 | u32::from(id[1])) {return true;}
        let hits = &mut self.runtime.common_skills.delayed_hits;
        if !self.runtime.controlling && hits.started && hits.targets.contains_key(&id) {
            return hits.received.insert(id);
        }
        if let Some(mage)=&mut self.mage {return !self.runtime.controlling && mage.battle.poke.strike(u32::from(id[0])<<16|u32::from(id[1]),true);}
        if let Some(f) = &mut self.fighter {
            if f.combo.receive_direct(&self.runtime,id) {return true;}
            return !self.runtime.controlling && f.suplex.strike(u32::from(id[0]) << 16 | u32::from(id[1]), true);
        }
        let Profession::Swordman(s) = &mut self.profession else {return false};
        !self.runtime.controlling && s.techniques.grab.receive_direct(u32::from(id[0]) << 16 | u32::from(id[1]))
    }

    /// 多目标抓取按组合身份逐个核对附着状态。
    pub(crate) fn holds_target(&self,key:u32)->bool{
        if self.exorcist.as_ref().is_some_and(|x|x.holds(key)){return true;}
        self.grab_target()==Some(key)||self.mage.as_ref().is_some_and(|v|v.battle.holds(&self.runtime,key))
    }
    /// 当前施放者实际抓取的网络对象。未施放时不遍历怪物的受击框。
    pub fn grab_target(&self) -> Option<u32> {
        if let Some(key)=self.exorcist.as_ref().and_then(|x|x.target()){return Some(key);}
        match &self.profession {
            Profession::Basic(BasicJob::Priest)=>self.smasher.as_ref()?.target(&self.runtime),
            Profession::Basic(BasicJob::Mage)=>self.mage.as_ref()?.battle.target(),
            Profession::Basic(BasicJob::Fighter) => self.fighter.as_ref()?.suplex.target(),
            Profession::Swordman(s) => s.techniques.grab.target(),
            _ => self.punisher.as_ref().and_then(|t| t.target())
                .or_else(|| self.heavy.as_ref().and_then(|h| h.target())),
        }
    }
    /// 5CD864 在背摔强化下不反转受体；姿势和释放参数取同一个方向。
    pub(crate) fn held_facing(&self) -> crate::character::movement::MovementDirection {
        let facing = self.runtime.resources.facing;
        if self.fighter.as_ref().is_some_and(|f| f.suplex.same_facing()) {facing} else {facing.opposite()}
    }

    /// 5D11C0 首次绑定时按受体实际底面试探落点。角色与怪物使用同一个墙边判定。
    pub(crate) fn check_grab_wall(&self, key:u32, map:&CNRDMap, foot:crate::world::CollisionFootprint, height:i32) {
        if let Some(h) = &self.heavy && h.target() == Some(key) {
            h.check_wall(&self.runtime, map, foot, height);
        }
    }
    /// 受体死亡或不再属于当前活动表后，清除对应的后续射击资格。
    fn lose_gunner_target(&mut self, key:u32) {
        if let Some(p) = &mut self.punisher { p.lost(key, self.runtime.controlling); }
        if let Some(h) = &mut self.heavy { h.lost(key, self.runtime.controlling); }
    }
    /// 只在抓取中按组合身份查询本帧活动表，不把不可再次抓取的状态九视为已离场。
    pub(crate) fn check_grab_target(&mut self, scene:&[crate::action::Candidate]) {
        if let Some(s)=&mut self.smasher {s.retain_target(scene);}
        if let Some(mage)=&mut self.mage {mage.battle.retain_targets(scene);}
        if let Some(f)=&mut self.fighter {
            f.suplex.holds.prune(scene);
            f.grappler.locks.retain(|id,_|scene.iter().any(|c|c.network==Some(*id)&&c.alive&&c.hp!=Some(0)));
            for o in &mut self.objects.instances {
                if o.thrown_by_skill() && !o.dead && !scene.iter().any(|c|c.alive && c.hp!=Some(0) &&
                    c.network.is_some_and(|[n,u]|o.body_target==Some((u32::from(n)<<16)|u32::from(u)))) {
                    o.body_target=None;
                }
            }
        }
        if (self.fighter.is_some() || self.punisher.is_some()) && let Some(key) = self.grab_target() {
            let id = [(key >> 16) as u16, key as u16];
            let found = scene.iter().find(|c| c.network == Some(id));
            if let Some(f) = &mut self.fighter {
                // 6E5BB2 背摔仍保留死亡受体，6E7769 伏虎则在 +400 返回真时立即清掉引用。
                if found.is_none() || (f.suplex.holds.active() || f.suplex.brawler.needs_living_target())
                    && found.is_some_and(|t|!t.alive || t.hp.is_some_and(|hp|hp<=0)) { f.suplex.lost(key); }
                else if let Some(t)=found { f.suplex.brawler.track_target(&mut self.runtime,t.position); }
            } else if !found.is_some_and(|c| c.alive && c.hp.is_none_or(|hp|hp>0)) {
                self.lose_gunner_target(key);
            }
        }
    }
    /// 6DDFA0 抛投第二段才产生最终的水平速度和浮空力。
    pub(crate) fn fighter_release(&self)->Option<[i32;3]>{
        if let Some(v)=self.exorcist.as_ref().and_then(|x|x.release()){return Some(v);}
        self.fighter.as_ref()?.suplex.holds.release}
    /// 5D80E0 仅煌龙偃月的附加状态在解除时补交致死请求。
    pub(crate) fn holds_until_release(&self)->bool {
        self.mage.is_some() && self.runtime.action.state.job::<super::mage::MageState>()==Some(super::mage::MageState::DragonSpear)
    }
    /// 状态四的第三项由抓取动作决定，未指定时沿用普通击飞。
    pub(crate) fn grab_release_mode(&self)->i32{self.fighter.as_ref().map_or(1,|f|f.suplex.holds.release_mode())}

    /// 785280、785410 将受击参数和目标一同交给场景，打断也保留对应的释放速度。
    pub(crate) fn grab_release(&self) -> [i32; 3] {
        if let Some(v)=self.exorcist.as_ref().and_then(|x|x.release()){return v;}
        if let Some(s)=&self.smasher {return s.release_speed();}
        if let Some(mage)=&self.mage {return if mage.battle.target().is_some(){[1,0,100]}else{[1,300,300]};}
        if let Some(f)=&self.fighter { return f.suplex.holds.release.unwrap_or_else(||f.suplex.brawler.release()); }
        if self.punisher.as_ref().and_then(|t| t.target()).is_some() { return [2, 0, 0]; }
        let [push, lift] = match &self.profession {
            Profession::Swordman(s) => s.techniques.grab.release_speed(),
            _ => self.heavy.as_ref().expect("gunner grab").release_speed(),
        };
        [0, push, lift]
    }
    /// 抓取期间从怪物本帧状态表同步出血标志，使用组合身份防止错绑。
    pub(crate) fn observe_grab_status(&mut self, target: [u16; 2], bleeding: bool) {
        if let Profession::Swordman(s) = &mut self.profession {
            s.techniques.grab.observe_status(u32::from(target[0]) << 16 | u32::from(target[1]), bleeding);
        }
    }
    /// 无双击的受体先退出抓取再取得末击坐标，仍以当前所有者为准。
    pub(crate) fn grab_landing(&self, target:u32)->Option<[i32;3]> {
        self.exorcist.as_ref()?.landing(&self.runtime,target)
    }
    /// 场景按目标身份查询抓取位置，失去所有者或被打断即解抓。
    pub(crate) fn grab_position(
        &self,
        target: [u16; 2],
        origin: [i32; 3],
        height: i32,
    ) -> Option<[i32; 3]> {
        let key = (u32::from(target[0]) << 16) | u32::from(target[1]);
        match &self.profession {
            Profession::Basic(BasicJob::Priest)=>self.exorcist.as_ref().and_then(|x|x.position(&self.runtime,key,origin,height))
                .or_else(||self.smasher.as_ref()?.follow(&self.runtime,key,height)),
            Profession::Basic(BasicJob::Mage)=>self.mage.as_ref()?.battle.position(&self.runtime,key,height),
            Profession::Basic(BasicJob::Fighter) => self.fighter.as_ref()?.suplex.follow(&self.runtime, key, height),
            Profession::Swordman(s) => s.techniques.grab.follow(&self.runtime, key, origin, height),
            _ => self.punisher.as_ref().and_then(|t| t.follow(&self.runtime, key))
                .or_else(|| self.heavy.as_ref().and_then(|h| h.follow(&self.runtime, key, origin, height))),
        }
    }
    /// 5D4F72 只有踏射的抓取者会按受体重量触发踩踏声。
    pub(crate) fn tread_step_sounds(&self) -> bool {
        self.punisher.as_ref().is_some_and(|t| t.stomps())
    }
    /// CNTrodden 按施放帧切换受击动作，BBQ 维持状态九的普通受击姿势。
    pub(crate) fn grab_frame(&self) -> Option<crate::character::grab::GrabFrame> {
        if self.holds_until_release() || self.smasher.as_ref().is_some_and(|s|s.target(&self.runtime).is_some()) {
            return Some(crate::character::grab::GrabFrame::Damage1);
        }
        if let Some(f) = &self.fighter {return f.suplex.brawler.frame(&self.runtime);}
        self.punisher.as_ref().and_then(|t| t.grab_frame(&self.runtime))
            .or_else(|| self.heavy.as_ref()?.target().map(|_| crate::character::grab::GrabFrame::Damage1))
    }
    /// 5CD7E0 返回本帧受体姿态，6DDA34 在解绑前留下供受体控制端查询的地图落点。
    pub(crate) fn grab_pose(&self, y: i32, height: i32) -> Option<crate::character::grab::GrabPose> {
        if let Some(mage)=&self.mage{return mage.battle.pose(&self.runtime);}
        self.fighter.as_ref()?.suplex.pose(&self.runtime, y, height)
    }
    /// 捕获时所有命中均要查来源，挥击的周围普通命中仍按通常受体处理。
    pub fn home_run_confirmation(&self,id:[u16;2])->bool {
        self.exorcist.as_ref().is_some_and(|x|x.needs_home_confirmation((u32::from(id[0])<<16)|u32::from(id[1])))
    }
    /// 星落打 763917 经 4FAF50 的两个参数为一和零，解抓完成仍须认可这一次直击。
    pub(crate) fn home_run_direct(&self, id:[u16;2])->bool{
        self.exorcist.as_ref().is_some_and(|x| x.strike_target((u32::from(id[0])<<16)|u32::from(id[1])))
    }
    /// 4FAF50 指定受击者的攻击不再与其他怪物判交。
    pub(crate) fn direct_contact(
        &mut self,
        target: [u16; 2],
        y: i32,
    ) -> Option<crate::collision::CollisionBox> {
        let key = (u32::from(target[0]) << 16) | u32::from(target[1]);
        if let Some(x)=&mut self.exorcist && let Some(hit)=x.direct(&self.runtime,key,y){return Some(hit);}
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
            // 78585E 检查当前职业子状态 +333C，切回普攻后不能沿用之前的技能通知。
            if self.runtime.action.state == CharacterState::NormalAttack
                && s.attack_state != SwordmanAttackState::WeaponCombo && !s.techniques.frenzy_combo
            {
                return Ok(());
            }
            s.techniques.dual_contact(
                &self.runtime,
                &mut self.objects,
                s.job.input_state.weapon_kind,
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
        !self.runtime.controlling
            && s.techniques
                .receive_dual(&mut self.objects, p, self.runtime.resources.now_ms)
    }
    /// 对等端只接受已习得技能对应的对象顺序、暂停种类和时长，不能由远端任意指定持续时间。
    pub(crate) fn accepts_pause(&self, pair: &[dnf_protocol::peer::ObjectPause; 2]) -> bool {
        !self.runtime.controlling
            && self.runtime.network_identity == Some(pair[0].identity)
            && matches!(self.profession, Profession::Swordman(_))
            && self
                .runtime
                .skills
                .skills
                .get(&7)
                .is_some_and(|s| s.level > 0)
            && *pair == super::swordman::techniques::hit_back_pauses(pair.map(|p| p.identity))
    }

    /// 77D030 只撤销本次防御覆盖。
    pub(crate) fn finish_guard(&mut self) {
        if let Some(hawk) = &mut self.ranger_hawk { hawk.finish_hit(); }
        if let Profession::Swordman(s) = &mut self.profession {
            s.defense.finish_hit();
        }
    }
    /// 7855BF 仅角色自己的跳跃攻击登记命中。被动对象命中不得重新登记。
    pub(crate) fn jump_contact(&mut self, target: [u16; 2], landed: bool, height: i32) {
        if let Some(s)=&mut self.monk{s.contact_landing(target,landed,height,self.runtime.resources.now_ms);}
        if self.runtime.action.state == CharacterState::JumpAttack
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
        if let Some(s)=&mut self.monk{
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

    /// 职业入口在公共收状态暂停处理之内执行，不能直接从发送请求处跳入。
    fn receive_state_entry(&mut self, request: &StateRequest) -> Result<()> {
        if self.skill_environment.job == 4 {
            self.exorcist_mastery.before_entry(&mut self.runtime, request)?;
        }
        if let Some(mage)=&mut self.mage {
            mage.broom.before_entry(&mut self.runtime,request,&mut self.skill_environment.modifier,&mut self.effects,&mut self.objects)?;
            mage.teana.quality=self.particles.quality;
            mage.teana.before_entry(request.state,&mut self.runtime,&mut self.effects,&mut mage.chaser);
        }
        // 6D9160 在每次安装 ATK 时都查有效位；早于本帧更新的 05 也必须看到驱散或新副本清理。
        if let Some(fighter)=&self.fighter {fighter.refresh_attack_scale(&mut self.runtime);}
        let state = request.state;
        if let Some(b) = &mut self.blessings {
            b.leave(&mut self.runtime,&mut self.effects,state,&request.arguments);
        }
        if let Some(g)=&mut self.gunner {
            g.end_cannon_draw(&mut self.runtime)?;
            if state != CharacterState::NormalAttack { g.cancel_cannon(&mut self.effects); }
        }
        if let Profession::Swordman(s) = &mut self.profession {
            s.techniques.leave_wave_area(&mut self.runtime,&mut self.objects,state)?;
        }
        if matches!(self.runtime.action.state, CharacterState::JobSpecific(_)) {
            self.runtime.set_skill_gauge(None, false);
        }
        self.runtime.resources.reset_frame_sounds();
        if self.runtime.action.state == CharacterState::Down && state != CharacterState::Down {
            let res = &mut self.runtime.resources;
            res.motions.set_paused(false, res.now_ms)?;
            res.motions.set_damage_type_override(None, res.now_ms)?;
        }
        if let Some(t)=&mut self.tactical{
            t.c4.transition(&mut self.runtime,&mut self.skill_environment,&mut self.objects,&mut self.effects,state)?;
        }
        if let Some(dance) = &mut self.random_shoot {
            dance.leave(&mut self.runtime, state, &mut self.effects);
        }
        if let Some(s) = &mut self.crusader_attacks {
            s.leave(&mut self.runtime, &mut self.effects, &mut self.objects,
                state == CharacterState::Casting && request.arguments == [1])?;
        }
        if self.punisher.is_some() { super::gunner::ammo::detach(&mut self.effects); }
        if let Some(s) = &mut self.satellite {
            s.leave(&mut self.runtime, &mut self.effects, state == CharacterState::Casting && request.arguments == [1]);
        }
        if let Some(t) = &mut self.twin { t.leave(&mut self.runtime, &mut self.effects, state); }
        super::gunner::ranger::detach(&mut self.effects,state);
        let mobile=if let Some(mage)=&mut self.mage && self.runtime.casting.is_some() {
            mage.transition(&mut self.runtime,&mut self.skill_environment,state)?
        } else {false};
        if self.heavy.is_some() && self.runtime.casting.is_some_and(|c| c.skill == 45)
            && (state != CharacterState::Casting || request.arguments.first() == Some(&0)) {
            self.runtime.clear_target_cursor();
        }
        // 连续 05 中若另一技能的准备向量直接接替旧动作，就在覆盖前释放上一套施法资源。
        // 同一施法的选点、出手、天雷及极冰盛宴的多段准备仍保留旧实例。
        let replace_cast = (self.mage.is_some() || self.skill_environment.job == 4)
            && state == CharacterState::Casting
            && matches!(request.arguments.as_slice(), [0,style,id,_,_,_,_,_,..]
                if self.runtime.casting.is_some_and(|c| c.item_style != *style || c.skill != *id));
        if self.runtime.casting.is_some() && (state != CharacterState::Casting || replace_cast) && !mobile {
            if let Some(t)=&mut self.tactical && let Some(pos)=t.leave(&mut self.runtime,&mut self.effects,&mut self.objects)?{
                self.camera_return=Some(super::camera::Return::new(pos,self.runtime.resources.now_ms,300));
            }
            if let Some(emp) = &mut self.emp_storm { emp.clear(); }
            if matches!(self.skill_environment.job, 2 | 5) && self.runtime.casting.is_some_and(|c|c.skill==50 && c.phase==crate::character::state::CastingPhase::Preparing) {
                self.runtime.drop_target_cursor();
            }
            if let Some(cast) = &self.priest_cast {
                cast.clear(&mut self.effects);
            }
            super::gunner::ammo::leave(&mut self.runtime, &mut self.skill_environment)?;
            if let Some(mage)=&mut self.mage {mage.clear_cast(&mut self.runtime,&mut self.effects)?;}
            // 7931DC 准备刻印时若被打断，离开施法就开始冷却。正常释放则延后至关闭。
            if matches!(self.profession, Profession::Swordman(_))
                && self.runtime.casting.is_some_and(|c| c.skill == 47 && c.phase == crate::character::state::CastingPhase::Preparing)
            {
                self.runtime.skills.start_cool_time(47, CoolTimeRequest {
                    level: -1, multiplier: 1., duration_override_ms: None,
                    now_ms: self.runtime.resources.now_ms,
                }, Some(&mut self.skill_environment.owner()))?;
            }
            if let Some(f)=&mut self.fighter { f.projectiles.nen.leave_cast(&mut self.objects)?; }
            self.runtime.casting = None;
            self.effects.clear_phase();
        }
        // 进入公共增益、快速起身或投掷物也会离开职业动作。
        if let Profession::Swordman(s)=&mut self.profession {
            // 7930A0、792EE0 离开整套动作才开始冷却，连段内部重入不能启动。
            // 799C19 松手开始冷却，793B1B 在未出手就中断时补记。
            let ending = if self.runtime.action.state.job::<SwordmanState>() == Some(SwordmanState::GrandWave)
                && s.techniques.grand.phase != 2
                && (state != self.runtime.action.state || request.arguments.first() == Some(&2)) {
                Some(50)
            } else if self.runtime.action.state.job::<SwordmanState>() == Some(SwordmanState::TripleSlash)
                && state != self.runtime.action.state {
                Some(8)
            } else if self.runtime.action.state.job::<SwordmanState>() == Some(SwordmanState::RapidMoveSlash)
                && state != self.runtime.action.state {
                Some(72)
            } else if self.runtime.action.state == CharacterState::NormalAttack
                && state != CharacterState::NormalAttack
                && s.techniques.finish_combo(&mut self.runtime) {
                Some(67)
            } else {
                None
            };
            if let Some(index) = ending
                && let Some(skill) = self.runtime.skills.skills.get(&index)
                && skill.level > 0 {
                self.runtime.skills.start_cool_time(index, CoolTimeRequest {
                    level: skill.level, multiplier: 1., duration_override_ms: None,
                    now_ms: self.runtime.resources.now_ms,
                }, Some(&mut self.skill_environment.owner()))?;
            }
            // 793BAD 连段不摘除上一段的月光斩，离开状态 42 才同时摘除三层。
            // 793196 波动爆发转入出手段时保留两层动画和霸体，离开状态 10 才清除。
            let release_wave = state == CharacterState::Casting
                && request.arguments.as_slice() == [1]
                && self.runtime.casting.is_some_and(|c| c.item_style == 0 && c.skill == 32);
            if state != self.runtime.action.state
                || (state.job::<SwordmanState>() != Some(SwordmanState::MoonlightSlash) && !release_wave)
            {
                s.techniques.leave_hop(&mut self.runtime, state, &mut self.skill_environment.modifier)?;
                s.techniques.leave(&mut self.runtime, &mut self.effects)?;
                s.techniques.exit_ghost(&mut self.runtime, &mut self.effects, state)?;
            }
        }
        if let (Some(rapid),Some(gun))=(&mut self.ranger_rapid,&self.gunner){
            rapid.leave(&mut self.runtime,&mut self.skill_environment,&mut self.effects,gun,state)?;
        }
        if let Some(s) = &mut self.desperado {
            s.leave(&mut self.runtime, &mut self.effects, &mut self.objects, request, &mut self.skill_environment.modifier)?;
        }
        if let Some(gun) = &mut self.at_launcher && self.runtime.action.state == super::at_gunner::at_launcher::state()
            && state != self.runtime.action.state {
            if self.runtime.controlling && let Some(origin) = gun.camera(&self.runtime, &self.objects) {
                self.camera_return = Some(super::camera::Return::new(origin, self.runtime.resources.now_ms, 200));
            }
            gun.leave(&mut self.runtime, &mut self.objects);
        }
        if let Some(h) = &mut self.heavy {
            h.leave(&mut self.runtime, request, &mut self.effects, &mut self.objects)?;
        }
        if let Some(hawk) = &mut self.ranger_hawk {
            hawk.leave(&self.runtime, &mut self.effects);
            hawk.double.leave(&self.runtime,&mut self.effects);
        }
        if let Some(a) = &mut self.at_mechanic
            && (state == CharacterState::Dead || self.runtime.action.state == super::at_gunner::at_mechanic::state() && state != super::at_gunner::at_mechanic::state()) {
            a.leave(&mut self.effects, &mut self.objects, state == CharacterState::Dead);
        }
        if let Some(s)=&mut self.spitfire_squad {s.leave(&self.runtime,&mut self.effects);}
        if let Some(a) = &mut self.mechanic_awakening {
            if state == CharacterState::Dead { a.reset(&mut self.effects); }
            else if self.runtime.action.state.job::<super::gunner::GunnerState>() == Some(super::gunner::GunnerState::GaebolgPunch) {
                a.leave(&mut self.effects);
            }
        }
        if let Some(o) = &mut self.ordnance {
            o.leave(&mut self.runtime, state, &mut self.skill_environment, &mut self.effects, &mut self.objects)?;
        }
        if let Some(t) = &mut self.punisher {
            t.leave(&mut self.runtime, state, &mut self.effects)?;
        }
        if self.runtime.controlling && state!=self.runtime.action.state && let Some(origin)=self.mine_camera(){
            self.camera_return=Some(super::camera::Return::new(origin,self.runtime.resources.now_ms,300));
        }
        if self.runtime.action.state.job::<super::fighter::FighterState>() == Some(super::fighter::FighterState::LightningDragon)
            && state != self.runtime.action.state {
            // 650CD7 只在主人控制端保存龙头的最后坐标。退出前取得，不能在销毁之后再查找。
            if self.runtime.controlling && let Some(origin)=self.lightning_dragon_position() {
                self.camera_return=Some(super::camera::Return::new(origin,self.runtime.resources.now_ms,500));
            }
            let fighter=self.fighter.as_mut().context("missing dragon owner")?;
            fighter.projectiles.leave_dragon(&mut self.objects)?;
            self.runtime.resources.outputs.push(crate::character::runtime_resources::ActionOutput::StopSoundGroup(25));
            self.effects.clear_phase();
        }
        if let Some(fighter)=&mut self.fighter {fighter.leave(&mut self.runtime,&mut self.effects,state,&mut self.skill_environment)?;}
        if let Some(s) = &self.priest_apparition {
            s.detach_cast(&self.runtime,&mut self.effects);
        }
        if self.runtime.action.state == CharacterState::Casting && self.effects.priest_evil.is_some() {
            super::priest::evil::leave(&mut self.effects);
        }
        super::common::exit(self, request)?;
        if let Some(x) = &mut self.exorcist {
            x.exit(&mut self.runtime, state, &mut self.effects, &mut self.objects)?;
        }
        if let Some(s) = &mut self.smasher {
            s.exit(&mut self.runtime, state, &mut self.effects, &mut self.skill_environment.modifier)?;
        }
        if let Some(physical) = &mut self.priest_physical {
            physical.exit(&mut self.runtime, state, &mut self.skill_environment.modifier, &mut self.effects)?;
        }
        if let Some(a) = &mut self.priest_awakening {
            a.leave(&self.runtime, &mut self.effects, state);
        }
        if let Some(cast) = &mut self.crusader_awakening {
            cast.leave(&mut self.runtime, &mut self.effects);
            if state == CharacterState::Dead { cast.reset(); }
        }
        if let Some(s)=&mut self.monk {s.leave(&mut self.runtime,&mut self.effects,state)?;}
        if let Some(s) = &self.will_driver && self.runtime.action.state == CharacterState::NormalAttack {
            s.attacks.leave(&mut self.effects);
        }
        if let Some(s) = &self.will_driver
            && s.placed_on_exit(&self.runtime, &mut self.objects)?
        {
            let index = super::priest::will_driver::SKILL;
            let level = self.runtime.skills.skills[&index].level;
            super::priest::will_driver::WillDriver::place(&mut self.runtime, &mut self.skill_environment.modifier)?;
            self.runtime.skills.start_cool_time(index, CoolTimeRequest {
                level, multiplier: 1., duration_override_ms: None,
                now_ms: self.runtime.resources.now_ms,
            }, Some(&mut self.skill_environment.owner()))?;
        }
        if state == CharacterState::Dead && let Some(s) = &mut self.priest_apparition {
            s.clear(&mut self.runtime, &mut self.effects);
        }
        if state == CharacterState::Dead && let Some(s) = &mut self.will_driver {
            s.reset(&mut self.runtime, &mut self.effects);
        }
        if let Some(motion) = &self.melee
            && motion.handles(self.runtime.action.state)
        {
            self.effects.clear_phase();
        }
        if matches!(state, CharacterState::Buff | CharacterState::QuickStanding) {
            super::common::enter(self, request)?;
            self.profession.refresh(&mut self.runtime)?;
            return self.finish_state(state);
        }
        // 4E8AED 在职业动作分派前处理投掷物。第二段只带阶段号，由首段决定施法种类。
        if state == CharacterState::Casting
            && (matches!(request.arguments.as_slice(), [0, 1 | 2, ..])
                || (request.arguments == [1]
                    && self.runtime.casting.is_some_and(|c| c.item_style != 0)))
        {
            Casting::enter(
                &mut self.runtime,
                ActionEntryRequest {
                    state,
                    arguments: request.arguments.clone(),
                    reset_state_timer: true,
                    reset_body_motion: true,
                },
            )?;
            if self.fighter.is_some() && self.runtime.common_skills.active(super::fighter::brawler::DOUBLE_THROW) {
                Casting::double_throw(&mut self.runtime)?;
            }
            return self.finish_state(state);
        }
        if self.at_mechanic.is_some() && state == super::at_gunner::at_mechanic::state()
            && request.arguments == [1] {
            super::gunner::mechanic::gseries::start_g0(self)?;
        }
        let melee = self.melee.as_mut().filter(|motion| motion.handles(state));
        match &mut self.profession {
            Profession::Basic(job) => {
                // 职业枚举是值，释放阶段可以同时访问施法者、本次场景与受体的投递队列。
                let basic_job = *job;
                let job = &basic_job;
                let previous_state=self.runtime.action.state;
                // 70CE6D..70CE94 的状态 28 先改写成普攻；后续同状态请求只携带射击方向。
                let shooting_skill = job.gunner()
                    && state.job::<super::gunner::GunnerState>()
                        == Some(super::gunner::GunnerState::NormalAttackSkill);
                let shot_skill = if shooting_skill {
                    ensure!(
                        matches!(request.arguments.as_slice(),
                            [1,super::gunner::HEAD_SHOT|super::gunner::LIFT_SHOT|super::gunner::ranger::TURNING_SHOOT|73]
                            |[0,super::gunner::ranger::FAST_SHOOT])
                            || request.arguments==[1,53],
                        "unsupported shooting skill"
                    );
                    let binding = request.arguments[1];
                    ensure!(
                        [binding, super::gunner::ranger::use_index(binding)].into_iter()
                            .all(|id| self.runtime.skills.skills.get(&id).is_some_and(|s| s.level > 0)),
                        "missing shooting skill"
                    );
                    Some(binding)
                }else{None};
                let state = if shooting_skill {
                    CharacterState::NormalAttack
                } else {
                    state
                };
                let entry = ActionEntryRequest {
                    state,
                    arguments: request.arguments.clone(),
                    reset_state_timer: true,
                    reset_body_motion: true,
                };
                let z = job.launch();
                self.launch_phase = LaunchPhase::Complete;
                if self.runtime.action.state == z.state {
                    for (i,e) in self.effects.animations.iter_mut().enumerate() {
                        if !self.effects.persistent_slots.contains(&i) { e.attached = false; }
                    }
                }
                if *job == BasicJob::Mage && state == CharacterState::DashAttack {
                    self.mage_dash_hit = super::mage::finish_attack_enabled(&self.runtime);
                }
                if let Some(t) = &mut self.twin && super::at_gunner::at_ranger::handles(state) {
                    t.enter(&mut self.runtime, entry, &mut self.skill_environment.modifier, &mut self.effects,
                        &mut self.objects, self.gunner.as_ref().context("missing gun")?)?;
                } else if let Some(t) = &mut self.punisher && t.handles(state) {
                    t.enter(&mut self.runtime, entry, &mut self.skill_environment.modifier,
                        &mut self.effects, &mut self.objects, self.gunner.as_ref().context("missing gun")?, self.weapon, &mut self.particles)?;
                } else if let Some(dance) = &mut self.random_shoot && dance.handles(state) {
                    dance.enter(&mut self.runtime, entry, &mut self.skill_environment.modifier, &mut self.effects,
                        self.gunner.as_ref().context("missing gun")?, self.particles.quality)?;
                } else if let Some(s) = &mut self.desperado
                    && super::gunner::ranger_awakening::Desperado::handles(state, &entry.arguments) {
                    s.enter(&mut self.runtime, entry, &mut self.skill_environment.modifier, &mut self.effects,
                        self.gunner.as_ref().context("missing gun")?)?;
                } else if let Some(hawk)=&mut self.ranger_hawk && state==super::gunner::ranger_hawk::double::state() {
                    hawk.double.enter(&mut self.runtime,entry,&mut self.skill_environment.modifier,&mut self.effects,
                        self.gunner.as_ref().context("missing gun")?,&mut self.objects,self.particles.quality as usize)?;
                } else if let Some(hawk) = &mut self.ranger_hawk && hawk.handles(state) {
                    hawk.enter(&mut self.runtime, entry, &mut self.skill_environment.modifier, &mut self.effects)?;
                } else if let Some(s) = &mut self.satellite && super::gunner::launcher_satellite::handles(&self.runtime, &entry) {
                    s.enter(&mut self.runtime, entry, &mut self.skill_environment, &mut self.effects, &mut self.objects)?;
                } else if let Some(h) = &mut self.heavy && h.casts_uranium(&self.runtime, &entry) {
                    h.cast_uranium(&mut self.runtime, entry, &mut self.skill_environment.modifier, &mut self.objects)?;
                } else if let Some(gun) = &mut self.at_launcher && state == super::at_gunner::at_launcher::state() {
                    gun.enter(&mut self.runtime, entry, &mut self.skill_environment.modifier, &mut self.objects)?;
                } else if let Some(h) = &mut self.heavy && h.handles(&entry) {
                    h.enter(&mut self.runtime, entry, &mut self.skill_environment.modifier, &mut self.effects, &mut self.objects)?;
                } else if let Some(s)=&mut self.spitfire_squad
                    && s.enter(&mut self.runtime,entry.clone(),&mut self.skill_environment.modifier,
                        &mut self.effects,self.gunner.as_ref().context("missing gun")?,&mut self.objects)? {
                } else if let Some(t)=&mut self.tactical
                    && t.enter(&mut self.runtime,entry.clone(),&mut self.skill_environment,&mut self.objects,&mut self.effects,self.particles.quality)? {
                } else if let Some(a) = &mut self.at_mechanic && state == super::at_gunner::at_mechanic::state() {
                    a.enter(&mut self.runtime, entry, &mut self.skill_environment, &mut self.effects)?;
                } else if let Some(a) = &mut self.mechanic_awakening
                    && state.job::<super::gunner::GunnerState>() == Some(super::gunner::GunnerState::GaebolgPunch) {
                    a.enter(&mut self.runtime, entry, &mut self.effects)?;
                } else if let Some(g)=&mut self.gseries
                    && g.enter(&mut self.runtime,entry.clone(),&mut self.skill_environment,&mut self.objects)? {
                } else if let Some(air) = &mut self.mechanic_air
                    && air.enter(&mut self.runtime, entry.clone(), &mut self.skill_environment, &mut self.objects)? {
                } else if let Some(o) = &mut self.ordnance
                    && o.enter(&mut self.runtime, entry.clone(), &mut self.skill_environment, &mut self.effects, &mut self.objects)? {
                } else if let Some(emp) = &mut self.emp_storm
                    && emp.enter(&mut self.runtime, &entry, &mut self.skill_environment, &mut self.objects)? {
                } else if let (Some(rapid),Some(gun))=(&mut self.ranger_rapid,&self.gunner) && rapid.handles(&entry) {
                    rapid.enter(&mut self.runtime,entry,&mut self.skill_environment.modifier,&mut self.effects,&mut self.objects,gun)?;
                } else if job.gunner() && super::gunner::ammo::handles(&self.runtime, &entry) {
                    super::gunner::ammo::cast(&mut self.runtime, entry, &mut self.skill_environment)?;
                } else if (state == CharacterState::Casting
                    || state.job::<super::fighter::FighterState>() == Some(super::fighter::FighterState::LightningDragon))
                    && let Some(fighter) = &mut self.fighter {
                    if fighter.suplex.holds.cannon_cast(&self.runtime,&entry) {
                        fighter.suplex.holds.enter_cannon(&mut self.runtime,entry,&mut self.skill_environment.modifier,&mut self.objects)?;
                    } else if super::fighter::illusion::handles(&self.runtime, &entry) {
                        self.fighter_illusions.enter(&mut self.runtime, entry, &mut self.skill_environment.modifier)?;
                    } else if super::fighter::nen_buff::handles(&self.runtime, &entry) {
                        super::fighter::nen_buff::enter(&mut self.runtime, entry, &mut self.skill_environment.modifier)?;
                    } else if fighter.aura.handles(&self.runtime, &entry) {
                        fighter.aura.enter(&mut self.runtime, entry, &mut self.skill_environment.modifier, &mut self.objects, self.particles.quality)?;
                    } else {
                        fighter.projectiles.enter(&mut self.runtime, entry, &mut self.effects,
                            &mut self.skill_environment.modifier, &mut self.objects, self.particles.quality)?;
                    }
                } else if super::fighter::Fighter::handles(state)
                    && let Some(fighter)=&mut self.fighter
                {
                    fighter.combo.bind_target(&entry, &self.objects);
                    fighter.enter(&mut self.runtime,entry,&mut self.skill_environment.modifier,&mut self.effects,&mut self.objects,self.particles.quality)?;
                } else if *job==BasicJob::Mage && state==CharacterState::Casting && self.mage.is_some() {
                    let mage=self.mage.as_mut().unwrap();
                    let (cast,fraction)=mage.caster.enter(&mut self.runtime,entry,
                        &mut self.skill_environment.modifier,&mut self.effects)?;
                    if matches!(cast.skill,43|99|101) {
                        mage.spells.potions.enter(&self.runtime,cast,&request.arguments,&mut self.effects)?;
                    }
                    if matches!(cast.skill,49|50|81) {
                        mage.support.cast(&mut self.runtime,cast,&mut self.skill_environment.modifier,&mut self.effects,&mut self.objects)?;
                    } else if matches!(cast.skill,26|31|58) {
                        mage.dark.cast(&mut self.runtime,cast,fraction,&request.arguments,&mut self.skill_environment.modifier,&mut self.effects,&mut self.objects)?;
                    } else if matches!(cast.skill,55|56|59) {
                        mage.storm.cast(&mut self.runtime,cast,fraction,&request.arguments,&mut self.skill_environment.modifier,&mut self.effects,&mut self.objects,&mage.spells)?;
                    } else if cast.skill==74 {
                        mage.awakening.cast(&mut self.runtime,cast,fraction,&request.arguments,&mut self.skill_environment.modifier,&mut self.effects,&mut self.objects)?;
                    } else if cast.skill==104 {
                        mage.devices.drill_cast(&mut self.runtime,cast,&request.arguments,&mut self.skill_environment.modifier,&mut self.objects)?;
                    } else if matches!(cast.skill,28|41|97) {
                        mage.buffs.cast(&mut self.runtime,&mut self.skill_environment.modifier,cast,&request.arguments,&mut self.effects,&mut self.objects)?;
                    } else if cast.skill==super::mage::MAGIC_MISSILE {
                        self.missile.as_ref().context("missing magic missile")?.entered(&mut self.runtime,cast,
                            &mut self.skill_environment.modifier,&mut self.effects,&mut self.objects,false,fraction)?;
                    } else {
                        mage.spells.entered(&mut self.runtime,cast,fraction,mage.caster.air,&mut self.skill_environment.modifier,&mut self.objects)?;
                    }
                } else if *job==BasicJob::Mage && let Some(mage)=&mut self.mage
                    && mage.enter(&mut self.runtime,entry.clone(),self.weapon,&mut self.skill_environment.modifier,&mut self.effects,&mut self.objects)? {
                } else if state == CharacterState::Casting
                    && let Some(missile) = &self.missile
                {
                    missile.enter(
                        &mut self.runtime,
                        entry,
                        &mut self.skill_environment.modifier,
                        &mut self.effects,
                        &mut self.objects,
                    )?;
                } else if let (Some(x), WeaponSubType::Priest(kind)) = (&mut self.exorcist, self.weapon)
                    && x.enter(&mut self.runtime, entry.clone(), &mut self.skill_environment,
                        &mut self.effects, &mut self.objects, kind)? {
                } else if state == super::priest::monk::awakening::state()
                    && let Some(a) = &mut self.priest_awakening
                {
                    a.enter(&mut self.runtime, entry, &mut self.skill_environment.modifier,
                        &mut self.effects, &mut self.objects)?;
                } else if let Some(s) = &mut self.crusader_attacks
                    && s.handles(&self.runtime, &entry) {
                    s.enter(&mut self.runtime, entry, &mut self.skill_environment.modifier,
                        &mut self.effects, &mut self.objects)?;
                } else if self.blessings.is_some()
                    && super::priest::crusader::Blessings::accepts(&self.runtime,state,&entry.arguments) {
                    self.enter_blessing(entry)?;
                } else if let Some(cast) = &self.priest_cast
                    && super::priest::cast::handles(&self.runtime, &entry)
                {
                    cast.enter(&mut self.runtime, entry, &mut self.skill_environment, &mut self.usage,
                        &mut self.effects, &mut self.objects)?;
                } else if super::priest::physical::handles(state)
                    && let Some(physical) = &mut self.priest_physical
                {
                    physical.enter(&mut self.runtime, entry, &mut self.skill_environment.modifier, &mut self.effects)?;
                    if let Some(s)=&mut self.monk {s.physical_entry(&mut self.runtime,&mut self.skill_environment.modifier)?;}
                } else if state == super::priest::crusader::awakening::state()
                    && let Some(cast) = &mut self.crusader_awakening {
                    cast.enter(&mut self.runtime, &mut self.skill_environment.modifier,
                        entry, &mut self.effects, &mut self.objects)?;
                } else if super::priest::monk::handles(state) && let Some(s)=&mut self.monk {
                    s.enter(&mut self.runtime,entry,&mut self.skill_environment.modifier,&mut self.effects)?;
                } else if let Some(s) = &mut self.priest_apparition
                    && super::priest::monk::apparition::handles(&self.runtime, &entry) {
                    s.enter(&mut self.runtime, entry, &mut self.skill_environment, &mut self.effects, &mut self.objects)?;
                } else if state == super::priest::will_driver::state()
                    && let Some(s) = &mut self.will_driver
                {
                    s.enter(&mut self.runtime, entry)?;
                } else if state == super::priest::smasher::state()
                    && let Some(s) = &mut self.smasher
                {
                    s.enter(
                        &mut self.runtime,
                        entry,
                        &mut self.skill_environment.modifier,
                        &mut self.effects,
                        &mut self.objects,
                    )?;
                } else if job.gunner() && state.job::<super::gunner::GunnerState>() == Some(super::gunner::GunnerState::AirRaid) {
                    let raid = melee.and_then(|m| m.air_raid.as_mut()).context("missing AirRaid motion")?;
                    raid.enter(&mut self.runtime, entry, &mut self.skill_environment.modifier, &mut self.effects, &mut self.objects)?;
                } else if let Some(motion) = melee {
                    motion.enter(
                        &mut self.runtime,
                        entry,
                        &mut self.skill_environment.modifier,
                        &mut self.effects,
                        self.particles.quality,
                    )?;
                } else if *job == BasicJob::Mage
                    && state.job::<super::mage::MageState>() == Some(super::mage::MageState::Tumble)
                {
                    super::mage::tumble(&mut self.runtime, entry)?;
                } else if state == z.state {
                    self.launch_phase = job.enter(
                        &mut self.runtime,
                        entry,
                        self.upper_attack,
                        &mut self.skill_environment.modifier,
                    )?;
                    if !matches!(self.launch_phase, LaunchPhase::AntiairUpper) {
                        self.effects.attach(&self.runtime, 1., 0)?;
                    }
                } else {
                    ensure!(
                        !matches!(state, CharacterState::JobSpecific(_)),
                        "unknown job state"
                    );
                    // 职业在 4D16D0 → 4E88D0 前写入参数，公共入口按朝向、方向键和攻速安装运动。
                    if state == CharacterState::NormalAttack {
                        let index = *entry
                            .arguments
                            .first()
                            .context("normal attack index missing")?;
                        let table = job.normal_attack(&self.runtime, index, &self.skill_environment.modifier);
                        self.runtime.character.attack_release_motion = table.release;
                        self.runtime.character.attack_forward_motion = table.forward;
                    }
                    if state == CharacterState::DashAttack
                        && let Some(gunner) = &mut self.gunner
                    {
                        gunner.prepare_slide(&mut self.runtime)?;
                    }
                    if *job == BasicJob::Priest {
                        self.exorcist_mastery.select(&mut self.runtime, &entry)?;
                        if let Some(driver) = &mut self.will_driver {
                            driver.attacks.select(&mut self.runtime, &entry, &mut self.skill_environment.modifier)?;
                        }
                    }
                    if let Some(fighter) = &self.fighter {
                        fighter.aura.select(&mut self.runtime, &entry);
                    }
                    if let Some(mage) = &self.mage {
                        mage.battle.select(&mut self.runtime, &entry);
                    }
                    // 712CDA…712D85 从劫击直接进入空中段，跳过起跳准备仍须恢复普通跳跃参数。
                    if job.gunner() && state == CharacterState::Jump
                        && previous_state.job::<super::gunner::GunnerState>() == Some(super::gunner::GunnerState::AirRaid) {
                        self.runtime.action.prepare_normal_jump();
                        self.runtime.action.jump_attack_count = 0;
                        self.runtime.action.jump_attack_limit = 1;
                    }
                    self.runtime.enter_common_action(entry)?;
                    match job {
                        BasicJob::Fighter => super::fighter::attack_sounds(&mut self.runtime),
                        BasicJob::Mage => super::mage::attack_sounds(&mut self.runtime),
                        BasicJob::Priest => {
                            if state == CharacterState::DashAttack && let Some(physical) = &mut self.priest_physical {
                                physical.dash(&mut self.runtime)?;
                            }
                            let fist = if let Some(driver) = &mut self.will_driver {
                                driver.attacks.after_entry(&mut self.runtime, &self.skill_environment.modifier, &mut self.effects)?
                            } else { false };
                            if !fist && !self.exorcist_mastery.after_entry(&mut self.runtime, &mut self.skill_environment.modifier)? {
                                super::priest::attack_sounds(&mut self.runtime);
                            }
                        }
                        BasicJob::Gunner | BasicJob::AtGunner => {}
                    }
                }
                if let Some(cut) = &mut self.veiled_cut {
                    cut.enter(&self.runtime, previous_state, &request.arguments,
                        &mut self.skill_environment.modifier, &mut self.objects)?;
                }
                if let Some(gunner) = &mut self.gunner {
                    gunner.enter(
                        &mut self.runtime,
                        &mut self.objects,
                        &request.arguments,
                        shot_skill,
                        previous_state,
                        &mut self.skill_environment.modifier,
                        &mut self.effects,
                    )?;
                }
                if let Some(mage)=&mut self.mage {
                    mage.broom.after_entry(&mut self.runtime,self.weapon,&mut self.skill_environment.modifier,&mut self.effects,&mut self.objects,previous_state,&request.arguments)?;
                }
                job.refresh(&mut self.runtime)?;
                if let Some(t) = &self.twin && state == CharacterState::Running {
                    t.running(&mut self.runtime, &mut self.effects)?;
                }
                if let Some(t) = &self.twin { t.refresh(&mut self.runtime)?; }
                if let Some(s) = &self.smasher {
                    s.refresh(&mut self.runtime)?;
                }
                if self
                    .gunner
                    .as_ref()
                    .is_some_and(|gunner| gunner.shooting_skill())
                {
                    let modifier = &mut self.skill_environment.modifier;
                    if *job == BasicJob::AtGunner {
                        disable_cancel(&super::at_gunner::CNAtGunner, &mut self.runtime, modifier)?;
                    } else {
                        disable_cancel(&super::gunner::CNGunner, &mut self.runtime, modifier)?;
                    }
                }
            }
            Profession::Swordman(s) => {
                if state==CharacterState::Casting {
                    s.techniques.enter_cast(&mut self.runtime,&mut self.effects,&mut self.skill_environment.modifier,request)?;
                    s.techniques.emit(&mut self.runtime,&mut self.objects,&mut self.skill_environment.modifier,s.job.input_state.weapon_kind)?;
                    s.techniques.advance_cast_armor(&mut self.runtime)?;
                    self.runtime.refresh_availability(&s.job)?;
                    // 79E738 在公共状态刷新之后单独设置 +2330，只有落碑出手时允许跳跃中止。
                    if self.runtime.controlling && self.runtime.casting.is_some_and(|c|
                        c.skill==44 && c.phase==crate::character::state::CastingPhase::Casting) {
                        self.runtime.checker.commands[self.runtime.bindings.jump].enabled=true;
                    }
                    return self.finish_state(state);
                }
                let mut requested = state;
                let mut arguments = request.arguments.clone();
                if state.job::<SwordmanState>() == Some(SwordmanState::NormalAttackSkill) {
                    requested = CharacterState::NormalAttack;
                }
                let technique = super::swordman::techniques::Techniques::handles(requested)
                    || (requested.job::<SwordmanState>()==Some(SwordmanState::HardAttack)
                         && request.arguments.first().is_some_and(|&n|n!=0));
                ensure!(
                    technique || melee.is_some() || !matches!(requested, CharacterState::JobSpecific(_)),
                    "unsupported swordman state in basic actions"
                );
                if self.runtime.action.state == CharacterState::NormalAttack
                    && s.attack_state == SwordmanAttackState::UpperSlash
                    && let Some(upper) = &mut s.upper_slash
                {
                    upper.leave(&mut EffectEnvironment {
                        effects: &mut self.effects,
                        motions: &mut self.runtime.resources.motions,
                        modifier: &mut self.skill_environment.modifier,
                        now_ms: self.runtime.resources.now_ms,
                        animation_percent: self.runtime.resources.animation_percent,
                    })?;
                }
                // 792F1C..792F2C：离开状态八时，原职业入口明确将 +333C 写回负一。
                if self.runtime.action.state == CharacterState::NormalAttack
                    && requested != CharacterState::NormalAttack
                {
                    s.attack_state = SwordmanAttackState::Normal;
                }
                if technique {
                    s.techniques.enter(
                        &mut self.runtime, &mut self.effects, &mut self.skill_environment.modifier,
                        s.job.input_state.weapon_kind, request,
                    )?;
                    // 79A614 把本次阶段写回 +3BB8，78271F 仅开放月光斩前两段的续招键。
                    if state.job::<SwordmanState>() == Some(SwordmanState::MoonlightSlash) {
                        s.job.input_state.moonlight_slash_phase =
                            super::swordman::state::MoonlightSlashPhase::from_native(request.arguments[0]);
                    }
                    if state.job::<SwordmanState>() == Some(SwordmanState::StandAloneWave) {
                        s.job.input_state.stand_alone_wave_phase =
                            super::swordman::state::StandAloneWavePhase::from_native(request.arguments[0]);
                    }
                    s.techniques.advance_hundred(self.particles.quality, &mut self.runtime, &mut self.effects, &mut self.skill_environment.modifier, &mut self.objects)?;
                    s.techniques.emit(&mut self.runtime,&mut self.objects,&mut self.skill_environment.modifier,s.job.input_state.weapon_kind)?;
                    if state.job::<SwordmanState>() == Some(SwordmanState::GhostStepSlash) {
                        s.techniques.commit_slash_stage(&mut self.runtime, &mut self.effects, &mut self.objects)?;
                    }
                    self.runtime.refresh_availability(&s.job)?;
                    return self.finish_state(state);
                }
                if let Some(motion) = melee {
                    motion.enter(
                        &mut self.runtime,
                        ActionEntryRequest {
                            state,
                            arguments,
                            reset_state_timer: true,
                            reset_body_motion: true,
                        },
                        &mut self.skill_environment.modifier,
                        &mut self.effects,
                        self.particles.quality,
                    )?;
                    self.runtime.refresh_availability(&s.job)?;
                    return self.finish_state(state);
                }
                if requested == CharacterState::NormalAttack {
                    ensure!(!arguments.is_empty(), "normal attack index missing");
                    s.attack_state =
                        SwordmanAttackState::from_native(arguments.get(1).copied().unwrap_or(-1));
                }
                s.techniques.prepare(&mut self.runtime, requested, &arguments, s.job.input_state.weapon_kind, &mut self.skill_environment.modifier)?;
                // 793E4C 保存 +20E4，793E9E 暂换，79CFF9 在公共入口之后立即恢复。
                let upper = requested == CharacterState::NormalAttack
                    && s.attack_state == SwordmanAttackState::UpperSlash;
                let saved = upper.then(|| {
                    std::mem::replace(
                        &mut self.runtime.action.attack_sound,
                        "SM_UPPER_SLASH".into(),
                    )
                });
                let entered = self.runtime.enter_common_action(ActionEntryRequest {
                    state: requested,
                    arguments: std::mem::take(&mut arguments),
                    reset_state_timer: true,
                    reset_body_motion: true,
                });
                self.runtime.resources.attack_motion = None;
                if let Some(sound) = saved {
                    self.runtime.action.attack_sound = sound;
                }
                entered?;
                self.runtime.refresh_availability(&s.job)?;
                if requested == CharacterState::NormalAttack
                    && !matches!(
                        s.attack_state,
                        SwordmanAttackState::Normal | SwordmanAttackState::WeaponCombo
                    )
                {
                    // 79D01C..79D039：技能攻击完成公共入口后明确关闭职业取消表。
                    disable_cancel(
                        &s.job,
                        &mut self.runtime,
                        &mut self.skill_environment.modifier,
                    )?;
                }
                if requested == CharacterState::NormalAttack
                    && s.attack_state == SwordmanAttackState::UpperSlash
                {
                    self.runtime
                        .resources
                        .install_attack_info(Some(self.upper_attack))?;
                    let skill = self
                        .runtime
                        .skills
                        .skills
                        .get(&46)
                        .context("UpperSlash skill missing")?;
                    let attributes = &mut self.runtime.resources;
                    let mut attack = std::mem::take(&mut attributes.motions.attack);
                    let started = UpperSlashState::begin(
                        skill,
                        &mut attack,
                        Some(s.job.input_state.weapon_kind),
                        &mut EffectEnvironment {
                            effects: &mut self.effects,
                            motions: &mut attributes.motions,
                            modifier: &mut self.skill_environment.modifier,
                            now_ms: attributes.now_ms,
                            animation_percent: attributes.animation_percent,
                        },
                    );
                    attributes.motions.attack = attack;
                    s.upper_slash = Some(started?);
                }
                s.techniques.after_common(
                    &mut self.runtime, &mut self.effects, &mut self.skill_environment.modifier,
                    s.job.input_state.weapon_kind, s.attack_state, request,
                )?;
                super::swordman::attack_sounds(&mut self.runtime, upper);
            }
        }
        self.finish_state(state)
    }
    /// 按收到的原状态号确认请求，即使职业将其改写为普攻也不改变报文身份。
    fn finish_state(&mut self, state: CharacterState) -> Result<()> {
        if let Some(a) = &self.priest_awakening {
            a.prepare(&mut self.runtime, &mut self.skill_environment)?;
        }
        if let Some(mage)=&mut self.mage {
            mage.after_entry(&mut self.runtime,self.weapon,&mut self.skill_environment.modifier,&mut self.effects)?;
            mage.broom.refresh(&mut self.runtime,self.weapon)?;
        }
        if let Some(fighter) = &mut self.fighter {
            fighter.aura.after_entry(&mut self.runtime, &mut self.skill_environment.modifier, &mut self.effects)?;
            fighter.strikes.after_entry(&mut self.runtime, &mut self.skill_environment.modifier)?;
            fighter.strongest.prepare(&mut self.runtime)?;
            fighter.status.after_entry(&mut self.runtime, &mut self.effects)?;
            fighter.prepare_shift(&mut self.runtime)?;
            fighter.combo.drain(&mut self.objects);
            fighter.flower.shield.after_entry(&mut self.runtime,&mut self.skill_environment.modifier);
            super::fighter::buff::refresh_passive(&mut self.runtime, &mut self.skill_environment.modifier);
        }
        self.runtime.queue.acknowledge(state);
        self.runtime
            .resources
            .motions
            .advance(self.runtime.resources.now_ms)?;
        // 首段状态可能在本帧更新后才收到。零时长登记在首次绘制前就已读满，动作仍按补时推进。
        if matches!(state, CharacterState::Casting | CharacterState::Buff) {
            Casting::update_gauge(&mut self.runtime, &mut self.effects.following)?;
        }
        Ok(())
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
fn disable_cancel(
    job: &impl CharacterJob,
    r: &mut CharacterRuntime,
    modifier: &mut SkillModifierChain,
) -> Result<()> {
    r.common_skills.cancel_requested = false;
    let mut availability = r.availability_state();
    job.set_cancel_availability(
        &mut availability,
        false,
        &mut SkillAvailabilityContext {
            skills: &mut r.skills,
            entries: &r.skill_input.entries,
            checker: &mut r.checker,
            bindings: &mut r.bindings,
            modifier: Some(modifier),
        },
    )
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
            let mut animation = crate::animation::CNRDAnimation::new(clip.into(), now)?;
            animation.advance(now)?;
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


impl crate::passive_object::PassiveObject {
    /// 6B6337、6B6462 以被投掷者的受击框替换本体攻击框，恢复阶段移除碰撞物。
    pub(crate) fn follow_thrown_body(&mut self, t: &CharacterRuntime) -> Result<()> {
        if t.action.state != CharacterState::Damage
            || t.hp.dead
            || t.action.damage_phase == crate::character::state::DamagePhase::Recovery
        {
            self.destroy()?;
        } else {
            self.copy_body_boxes(
                t.position(),
                t.resources.facing == crate::character::movement::MovementDirection::Right,
                t.resources.motions.current_frame(),
            );
        }
        Ok(())
    }
}

#[cfg(test)]
#[path="fighter/cycles_tests.rs"]
mod fighter_cycles_tests;

impl PlayerCharacter {
    /// 5A6410、5A6510 和 5A6630 各自读取所属职业的动作和段号。
    pub fn equipment_combo(&self) -> Option<crate::character::equipment_effects::attack::Combo> {
        use crate::character::equipment_effects::attack::Combo;
        use crate::jobs::fighter::FighterState;
        let r = &self.runtime;
        match &self.profession {
            Profession::Swordman(s)
                if r.action.state.job::<SwordmanState>() == Some(SwordmanState::TripleSlash)
                    && s.techniques.phase == 2 =>
            {
                Some(Combo::TripleSlash)
            }
            Profession::Basic(BasicJob::Fighter)
                if matches!(
                    r.action.state.job::<FighterState>(),
                    Some(FighterState::Suplex | FighterState::JumpSuplex | FighterState::Mount)
                ) =>
            {
                Some(Combo::EarthQuake)
            }
            Profession::Basic(BasicJob::Priest)
                if r.action.state == CharacterState::NormalAttack && r.action.attack_index >= 3 =>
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
                    power: s.level_data(0, 5, None) - 100,
                    duration: s.level_data(1, 5, None),
                }
                .apply(r, r.resources.now_ms, false)?;
            }
            _ => {}
        }
        Ok(())
    }
}
