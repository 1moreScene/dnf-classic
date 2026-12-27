//! 六职业共用的角色构造、控制和通知接收。
mod context;
pub use context::ContextSkills;

use crate::combat::target_kind::TargetKind;
use super::basic::{BasicJob, LaunchPhase};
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

pub struct PlayerEffects {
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
    pub frame_afterimages: Option<crate::character::action_effects::FrameAfterimages>,
    pub tails: Vec<crate::character::action_effects::CNDrawTail>,
    pub flashes: Vec<crate::character::action_effects::FlashScreen>,
    pub mono_layer: Option<crate::character::action_effects::MonoLayer>,
    pub(crate) bursts: Vec<(&'static str, [i32; 3], bool, i32)>,
    pub recovery: Vec<crate::character::recovery::RecoveryVisual>,
    pub animations: Vec<EffectAnimation>,
    /// 由附加状态控制的层使用自己的时钟，不能在角色换动作时撤销。
    pub(crate) persistent_slots: std::collections::BTreeSet<usize>,
    melee_start: usize,
    pub(super) melee_end: usize,
    pub body: crate::character::action_effects::ActionEffects,
}
impl PlayerEffects {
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
    fn start(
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

pub struct PlayerCharacter {
    /// 上一份完整属性的最终上限。成长通知的临时数值不覆盖它。
    session_maxima: Option<(i32, i32)>,
    pvp_table: Option<std::sync::Arc<dnf_pvf::parameter::PvpEqualization>>,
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
    mage:Option<super::mage::native::Mage>,
    smasher: Option<super::priest::smasher::Smasher>,
    pub(crate) will_driver: Option<super::priest::will_driver::WillDriver>,
    gunner: Option<super::gunner::Gunner>,
    fighter: Option<super::fighter::Fighter>,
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
    /// CNDecoy的加速与强制17从受体自己的世界输出，远端发射物仍保留原角色来源。
    fn consume_passive_attack(&mut self,object:&mut crate::passive_object::PassiveObject,source:Option<&CharacterRuntime>)->Result<()> {
        object.consume_decoy(&mut self.runtime,&mut self.objects,source)
    }
    /// 公共命中读取本体的同一个执行器。
    fn runtime(&self) -> &CharacterRuntime {
        &self.runtime
    }
    /// 公共扣血和状态队列直接修改本体。
    fn runtime_mut(&mut self) -> &mut CharacterRuntime {
        &mut self.runtime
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
    /// 946D55 在控制端与接收端分别扣一次承受次数，耗尽时同帧解除附加对象。
    fn receive_hit_appendages(&mut self, attack: &crate::attack::AttackInfo, stuck: bool) -> Result<()> {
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
    /// 将原 +48 的组合标识保存在职业状态参数中。
    fn contact(
        &mut self,
        target: &mut dyn crate::combat::character_hit::HitCharacter,
        bounds: crate::collision::CollisionBox,
    ) -> Result<()> {
        if let Profession::Swordman(s) = &mut self.profession
            && s.techniques.grab.trying(&self.runtime)
            && let Some(id) = target.runtime().network_identity
            // APC 的 13 由施放端发送，副本只记录试探命中的身份，仍须等同一目标的 05。
            && (crate::character::grab::Grab::can_confirm(&self.runtime, target, 1)?
                || (!self.runtime.controlling && (self.skill_environment.modifier.ai.is_some()
                    || target.skill_source().modifier.ai.is_some())
                    && crate::character::grab::Grab::can_grab(target, 1)?))
        {
            s.techniques.grab.contact(&mut self.runtime, id, bounds);
        }
        if let Some(id) = target.runtime().network_identity {
            self.dual_contact(id, target.runtime().position(), bounds)?;
        }
        if let (Some(s), Some([network, object])) =
            (&mut self.smasher, target.runtime().network_identity)
        {
            s.contact(
                &mut self.runtime,
                target,
                (u32::from(network) << 16) | u32::from(object),
            )?;
        }
        Ok(())
    }
    /// 5B85A0 按 CNShootingStarExp 的原工厂成员清除 CNFireBomb，不按特效名称判断。
    fn passive_contact(&mut self,index:u32) {
        if matches!(index,30067|30363|40005|40008|48031) && let Some(bomb)=&mut self.fire_bomb {bomb.explosion_contact();}
    }
    /// 4DC770 本体成功且 ATK +1C 有效时尝试武器磨损。77D030 在受击后复位。
    fn hit_notification(
        &mut self,
        callback: crate::combat::hit_receive::HitCallback,
        stuck: bool,
    ) -> Result<()> {
        if callback==crate::combat::hit_receive::HitCallback::Attacker
            && let Some(melee)=&mut self.melee {
            melee.hit(&mut self.runtime,&mut self.skill_environment.modifier)?;
        }
        if callback==crate::combat::hit_receive::HitCallback::Attacker
            && let Some(fighter)=&mut self.fighter {
            fighter.hit(&mut self.runtime,&mut self.effects,stuck)?;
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
        let Profession::Swordman(s) = &mut self.profession else { return Ok(false) };
        s.techniques.receive_moon(&mut self.runtime, &self.objects, &mut self.skill_environment.modifier, packet)
    }
    /// 6485A0、5C5650 共享拘束查询。邪光波动阵不改变坐标，不动明王阵将敌人浮到目标高度。
    pub fn wave_hold(&self,id:[u16;2])->Option<Option<[i32;3]>>{
        self.body_hold(id).map(|hold| hold.map(|h| h.position))
    }
    /// 5B93B0 可仅维持状态九，5C5650 还要传递浮空位置及移除时的冲击参数。
    pub fn body_hold(&self,id:[u16;2])->Option<Option<crate::character::grab::Suspension>> {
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
        if hold.is_some_and(|h| h.active)
            || r.personal_cast().is_some_and(|cast| cast.skill == id)
        {
            return SkillShortcut::InputOnly;
        }
        if let (Profession::Swordman(s), WeaponSubType::Swordman(kind)) = (&self.profession, self.weapon)
            && let Some(action) = s.techniques.follow_up(
                r, id, s.attack_state, kind, &mut self.skill_environment.modifier,
            )
        {
            return action;
        }
        if !skill.enabled_for_state {
            return SkillShortcut::Disabled;
        }
        if id == 66 && self.mage.as_ref().is_some_and(|m| m.pierce.accepting_presses()) {
            return SkillShortcut::InputOnly;
        }
        SkillShortcut::Use(SkillUseOptions::STANDARD)
    }

    /// 查询当前角色、武器及已学技能对应的持续按键状态。不写入技能参数或发送状态请求。
    pub fn skill_hold(&mut self, id: i32) -> Option<SkillHold> {
        let r = &self.runtime;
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
            return mage.caster.skill_hold(r, id, &mut self.skill_environment.modifier);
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
        matches!(&self.profession, Profession::Swordman(s) if self.runtime.common_skills.active(88) || s.techniques.has_live_swamp())
    }

    /// 场地物件和角色自身的光环共用房间活动对象列表，无来源时不触发额外遍历。
    pub fn has_auras(&self) -> bool {
        self.needs_aura_target_kinds()
            || self.runtime.common_skills.active(super::swordman::buff::DOT_AREA)
            || self.objects.object_auras().next().is_some()
            || self.objects.instances.iter().any(|o|!o.dead && o.rasa_binding().is_some())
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
        self.usage.mp.value = self.skill_environment.maximum_mp / divisor;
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
        let paths = numbered_paths(&archive.read(&self.skill_list)?)?;
        let job = self.skill_environment.job.try_into()?;
        let mut loaded = Vec::new();
        for &index in self.runtime.skills.skills.keys() {
            let path = paths
                .get(&(index as u32))
                .context("missing PVP skill path")?;
            let doc = SkillDocument::parse(&archive.read(&format!("skill/{path}"))?)?;
            loaded.push((index, SkillDataTables::from_document(&doc, job, 4)?));
        }
        self.skill_environment.modifier.mode = 4;
        // 78EA2A、79F568、79F5BF 的技能生命消耗和恢复上限取基准行，4BCAEE 在场景 4 跳过自然恢复倍率。
        self.runtime.regeneration_scene.hp_scale = f64::from(table.row(table.reference_level)[2]);
        self.pvp_table = Some(table.clone());
        for (index, data) in loaded {
            let skill = self.runtime.skills.skills.get_mut(&index).unwrap();
            self.skill_environment
                .skill_maximum_levels
                .insert(index, data.maximum_level);
            skill.register_pvp(self.runtime.level.into(), table);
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
        self.profession.refresh(&mut self.runtime)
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
        let Profession::Swordman(s) = &mut self.profession else { return None };
        s.techniques.illusion.notification.take()
    }
    /// 原 5C37C0 的两字节法师通知在本机消费后交给公共对等发布器。
    pub(crate) fn take_mage_effects(&mut self)->Vec<dnf_protocol::peer::SkillEffectPacket<2>> {
        self.mage.as_mut().map_or_else(Vec::new,|m|std::mem::take(&mut m.pierce.notifications))
    }
    /// 945D8B 经 CNMage+2B0 读取原 WORD，不将二字节速度误解析成其他职业的一字节模式。
    pub fn receive_mage_effect(&mut self,p:dnf_protocol::peer::SkillEffectPacket<2>)->Result<bool> {
        let Some(mage)=&mut self.mage else{return Ok(false)};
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

    /// 15 定点技能物件只接受发送席位的空闲编号，具体附加数据由职业验证。
    pub fn receive_skill_object(&mut self, p: dnf_protocol::peer::StationaryObjectPacket<6>, seat:u8, now:i32) -> Result<bool> {
        if p.identity[0] != dnf_protocol::peer::passive_network(seat) || p.identity[1]==u16::MAX
            || self.objects.instances.iter().any(|o|o.peer_id==Some(p.identity)) {
            return Ok(false);
        }
        let Some(skill)=&mut self.will_driver else {return Ok(false)};
        let WeaponSubType::Priest(kind) = self.weapon else { return Ok(false) };
        skill.receive(&self.runtime, &mut self.objects, &mut self.skill_environment.modifier, kind, now, p)
    }

    /// 944F0D 的法师完整 PTL 入口保留变速、重力与角度，不经直线投射物缩减编码。
    pub fn receive_mage_moving(&mut self,p:dnf_protocol::peer::PassiveObjectPacket<dnf_protocol::peer::ParticleMovement>,seat:u8,_now:i32)->Result<bool> {
        let Some(mage)=&self.mage else{return Ok(false)};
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
    /// 94500B 按原类固定宽度读取强化星弹，概率档位不能在接收端再次抽样。
    pub fn receive_mage_stationary<const N:usize>(&mut self,p:dnf_protocol::peer::StationaryObjectPacket<N>,seat:u8,_now:i32)->Result<bool> {
        let Some(mage)=&mut self.mage else{return Ok(false)};
        if p.index==23001 {return mage.warp.receive(&self.runtime,&mut self.skill_environment.modifier,&mut self.objects,&p,seat);}
        mage.spells.receive_stationary(&self.runtime,&mut self.objects,&mut self.skill_environment.modifier,p,seat)
    }
    /// 752A02 的普通和大成功各有固定前缀宽度，错误长度不进入对象工厂。
    pub fn receive_mage_stationary_body(&mut self,body:&[u8],seat:u8,now:i32)->Result<bool> {
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<0>::decode_body(body) {
            return self.receive_mage_stationary(p,seat,now);
        }
        if let Ok(p)=dnf_protocol::peer::StationaryObjectPacket::<4>::decode_body(body) {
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
                object.install_mage_parameters(&self.runtime,&mut self.skill_environment.modifier,&data)?;
            }
        }
        Ok(())
    }
    /// 被动对象创建通知经职业持有的工厂资源进入当前场景。
    pub fn receive_passive(&mut self, p: dnf_protocol::peer::PassiveObjectPacket) -> Result<()> {
        use crate::passive_object::ObjectFactory;
        let factories = [
            self.gunner.as_ref().map(|f| f as &dyn ObjectFactory),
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
    /// 副本中的杰克爆弹等起手结束才瞄准，只在有待发射实例时查询敌方几何。
    pub fn set_projectile_targets(&mut self, battle:&crate::dungeon::battle::Battle) {
        if self.missile.is_none() { return; }
        let targets = self.objects.has_mage_projectile().then(|| battle.projectile_targets(self));
        if let Some(missile) = &mut self.missile {
            missile.targets = targets.unwrap_or_default();
        }
    }
    /// 场景提供敌对角色，只在释放当帧使用当前快照。
    pub fn set_aim_targets<'a>(&mut self, enemies: impl Iterator<Item = &'a CharacterRuntime>) {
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
        self.sync_swordman_grab(target, key, map, out)
    }

    /// APC 与玩家共用抓取身份、跟随和释放。这里不推进其他职业的附加对象。
    fn sync_swordman_grab(
        &mut self,
        target: &mut Self,
        id: u32,
        map: &crate::world::CNRDMap,
        out: Option<&mut Vec<dnf_protocol::nudp::PeerMessage>>,
    ) -> Result<Option<crate::collision::CollisionBox>> {
        let Profession::Swordman(s) = &mut self.profession else {
            return Ok(None);
        };
        s.techniques.grab.sync(&self.runtime, target, id, map, out)
    }

    /// 决斗与离线对打使用同一附加对象。命中由职业指定控制端，目标只发自己的状态。
    pub fn sync_target_with(
        &mut self,
        target: &mut Self,
        id: u32,
        map: &crate::world::CNRDMap,
        out: Option<&mut Vec<dnf_protocol::nudp::PeerMessage>>,
    ) -> Result<Option<crate::collision::CollisionBox>> {
        let hit = if matches!(self.profession, Profession::Swordman(_)) {
            self.sync_swordman_grab(target, id, map, out)?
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
            .filter(|o| o.body_target == Some(id) && !o.dead)
        {
            o.follow_thrown_body(t)?;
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
    /// USERINFO 与 SKILL_INFO 都先更新学习表，再以当前穿戴和临时来源重算。
    pub fn install_skills_with_equipment(
        &mut self,
        archive: &Archive,
        skills: &[[u8; 2]],
        equipment: &[crate::character::character_entry::SkillLevelAdjustment],
    ) -> Result<()> {
        let missing: BTreeSet<_> = skills
            .iter()
            .map(|v| i32::from(v[0]))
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
                if let Some(table) = &self.pvp_table {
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
        if let Some(mage)=&mut self.mage {mage.load(archive,&mut self.runtime,&mut self.effects)?;}
        if matches!(self.profession, Profession::Basic(BasicJob::Priest))
            && self.will_driver.is_none()
            && self.runtime.skills.skills.contains_key(&super::priest::will_driver::SKILL)
        {
            self.will_driver = Some(super::priest::will_driver::WillDriver::load(archive, &mut self.runtime)?);
        }
        self.profession.refresh(&mut self.runtime)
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
    /// 查询职业射击表，非枪手没有该表。
    pub fn gun_parameters(&self) -> Option<&[i32; 10]> {
        self.gunner.as_ref().map(|g| g.columns())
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
        let gunner = match (&self.profession, weapon) {
            (Profession::Basic(job), WeaponSubType::Gunner(gun)) => {
                Some(super::gunner::Gunner::load(archive, *job, gun)?)
            }
            _ => None,
        };
        self.avatar_effect.restore_sound(&mut self.runtime);
        self.skill_environment.weapon_multipliers =
            Self::install_weapon_tables(&mut self.runtime, document, kind)?;
        if let (Profession::Swordman(s), WeaponSubType::Swordman(kind)) = (&mut self.profession, weapon) {
            s.job.input_state.weapon_kind = kind;
        }
        self.gunner = gunner;
        self.weapon = weapon;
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
            jump_attack_speed: base_attributes.action_speed("[attack speed]")?,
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
        let mut maximums = BTreeMap::new();
        for (index, path) in numbered_paths(&archive.read(&skill_list)?)? {
            let index = i32::try_from(index)?;
            // 初始职业只实例化已学习技能及公共允许表实际访问的技能，未学习声明由详情通知按需装载。
            if matches!(profession, Profession::Basic(_))
                && !learned.contains_key(&index)
                // 5BDE50 未掌握重甲或板甲也要读 SKL 的惩罚列，仍保留学习等级零。
                && !matches!(index, 169 | 170 | 173 | 174 | 175 | 176 | 180 | 190)
            {
                continue;
            }
            let path = format!("skill/{path}");
            let source = SkillDocument::parse(&archive.read(&path)?)
                .with_context(|| format!("load {path}"))?;
            let data = SkillDataTables::from_document(&source, usize::from(id), 0)?;
            maximums.insert(index, data.maximum_level);
            let mut skill = CNRDSkill::new(index, data);
            skill.set_learned_level(learned.get(&index).copied().unwrap_or(0));
            if skill.level > 0 {
                skill.command_bindings = SkillCommandBindings::from_document(
                    &source,
                    0,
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
            mode: 3,
            slots: std::array::from_fn(|_| SkillModifierSlot::default()),
            ai: None,
        };
        let skill_environment = PlayerSkillEnvironment {
            now_ms,
            actor_elapsed_ms: 0,
            limit_control_start: None,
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
            skill_mp_multiplier: 1.,
            cool_time_multiplier: 1.,
            skill_maximum_levels: maximums,
            consumed_mp: 0,
            inventory: Default::default(),
            failure_motion: Default::default(),
            tower_cube: false,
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
        profession.refresh(&mut runtime)?;
        Ok(Self {
            session_maxima: None,
            pvp_table: None,
            avatar_effect: Default::default(),
            missile,
            mage:matches!(profession,Profession::Basic(BasicJob::Mage)).then(Default::default),
            smasher,
            will_driver: None,
            objects: Default::default(),
            particles: Default::default(),
            launch_phase: LaunchPhase::Complete,
            mage_dash_hit: false,
            fighter,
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
                skill_cutscenes: Vec::new(),
                status_layers: vec![],
                following: vec![],
                stationary: vec![],
                flying: vec![],
                flying_objects: vec![],
                afterimages: vec![],
                frame_afterimages: None,
                tails: vec![],
                flashes: vec![],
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
                melee_end: effects.len(),
                animations: effects,
                persistent_slots: Default::default(),
                melee_start: paths.len(),
                body: Default::default(),
            },
            upper_attack,
            melee,
            weapon,
        })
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
        let mut base = self.runtime.defense.query_with_protection(attacker, self.runtime.common_skills.phased)?;
        if let Some(attack) = attack && base.kind != 3 {
            base.damage_percent = self.runtime.common_skills.barrier_percent(attack, base.damage_percent);
        }
        Ok(match &mut self.profession {
            Profession::Swordman(s) => s
                .defense
                .apply(base, self.runtime.action.state.native_code()),
            Profession::Basic(_) => base,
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
        self.skill_environment.dead = self.runtime.hp.dead;
        if self.usage.mp.value > self.skill_environment.maximum_mp {
            self.usage
                .mp
                .assign(self.usage.mp.value, true, &mut self.skill_environment);
        }
        Ok(())
    }
    /// 完整属性生效的统一入口。先更新公共消费者，再按最终上限变化刷新当前值。
    pub fn on_attributes_changed(&mut self, in_dungeon: bool, level_up: bool) -> Result<()> {
        self.refresh_attributes()?;
        let hp = self.runtime.attributes.integer("[hp max]")?;
        let mp = self.skill_environment.maximum_mp;
        let Some((old_hp, old_mp)) = self.session_maxima.replace((hp, mp)) else {
            // 首份完整属性由入场初始化当前值。
            return Ok(());
        };
        if !self.runtime.controlling || self.runtime.hp.dead {
            return Ok(());
        }
        if in_dungeon {
            // 423ECC 只对升级发起即时请求，普通战斗属性重算不能治疗或额外发包。
            if level_up {
                self.skill_environment.controlling = self.runtime.controlling;
                self.runtime.request_hp(hp, true)?;
                self.usage
                    .mp
                    .request(mp, true, &mut self.skill_environment)?;
            }
            return Ok(());
        }
        // 城镇使用最终上限和当前体力，重复详情不补给。
        self.apply_stamina(level_up || mp != old_mp, level_up || hp != old_hp)?;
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
        if let Some(table) = &self.pvp_table {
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
        self.profession.refresh(&mut self.runtime)
    }

    /// +1DC 返回施放者的实际等级，只有这个值变动时才重登技能的换算参数。
    pub fn update_level(&mut self, level: i8) {
        if self.runtime.level == level {
            return;
        }
        self.runtime.level = level;
        if let Some(table) = &self.pvp_table {
            for skill in self.runtime.skills.skills.values_mut() {
                skill.register_pvp(level.into(), table);
            }
        }
    }
    /// 4CAA67..4CAB10 → 4BAC8E，普通地面两次着地分别选 11/12 号公共粒子。
    pub fn advance_particles(&mut self, archive: &Archive) -> Result<()> {
        self.particles.bind_random(&self.runtime.damage);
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
        let height = self.runtime.height;
        let res = &mut self.runtime.resources;
        res.statuses
            .advance_visuals(archive, &mut self.particles, position, height, res.now_ms)?;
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
            if let ActionOutput::DamageLanding(phase) = event
                && !(2..=10).contains(&res.surface.dungeon_index)
            {
                let path = if *phase == DamagePhase::Motion {
                    "common/commoneffect/particle/dustdownlarge.ptl"
                } else {
                    "common/commoneffect/particle/dustdownsmall.ptl"
                };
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
                .normal_attack(&self.runtime, self.runtime.action.attack_index)
                .combo
                .get(self.runtime.action.attack_index as usize)
                .copied(),
        };
        self.skill_environment.now_ms = now_ms;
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
        let control = self.runtime.process_common_commands(
            held,
            combo,
            self.gunner
                .as_ref()
                .is_some_and(|g| g.owns_jump_completion()),
        )?;
        self.skill_environment.input_direction = self.runtime.resources.input_directions[0];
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
        self.effects.flashes.retain(|flash| flash.sample(now_ms).is_some());
        if self.effects.mono_layer.as_ref().is_some_and(|layer| layer.expired(now_ms)) {
            self.effects.mono_layer = None;
        }
        self.effects.following.retain(|e| !e.animation.finished);
        if let Some(gunner) = &mut self.gunner {
            gunner.update(
                &mut self.runtime,
                &mut self.objects,
                &mut self.effects.following,
                &mut self.skill_environment.modifier,
            )?;
        }
        Casting::update_gauge(&mut self.runtime, &mut self.effects.following)?;
        super::common::select_party_target(&mut self.runtime,&mut self.skill_environment)?;
        Casting::update(&mut self.runtime);
        if let Some(mage)=&mut self.mage {mage.advance(&mut self.runtime,self.weapon,&mut self.effects,&mut self.objects)?;}
        super::common::advance(self, held)?;
        self.advance_super_armor()?;
        if let Some(fighter)=&mut self.fighter {fighter.advance_lifecycle(&mut self.runtime)?;}
        if let Some(s) = &mut self.smasher {
            s.update(&mut self.runtime)?;
        }
        if let Some(s) = &mut self.will_driver {
            let WeaponSubType::Priest(kind) = self.weapon else { anyhow::bail!("invalid WillDriver job") };
            s.update(&mut self.runtime, &mut self.objects, &mut self.skill_environment, kind, held)?;
        }
        self.objects.advance_with_source(now_ms, self.runtime.position(), !self.runtime.hp.dead, map,
            Some(crate::skill::SkillSource { skills: &self.runtime.skills, modifier: &mut self.skill_environment.modifier }))?;
        if let Some(missile) = &self.missile
            && self.runtime.controlling && self.objects.has_pending_aim()
        {
            self.objects.initialize_aimed_projectiles(&missile.targets,
                self.runtime.resources.facing == crate::character::movement::MovementDirection::Right, true, now_ms)?;
        }
        self.install_source_parameters()?;
        // 6431E0 在对象换段时只提交一次，闪屏随后在角色已有的可视区和寿命检查中推进。
        self.effects.flashes.extend(self.objects.instances.iter_mut().filter_map(|o|o.pending_flash.take()));
        if let Profession::Swordman(s)=&mut self.profession {
            s.techniques.advance_asura(&mut self.runtime, &mut self.effects, &mut self.skill_environment.modifier)?;
            s.techniques.advance_ghosts(&mut self.runtime, &mut self.effects, &mut self.objects,
                &mut self.skill_environment.modifier, &mut s.job.input_state, map)?;
        }
        control.process_back_step(
            &mut PlayerSkillControl {
                input: &mut self.runtime.skill_input,
                skills: &mut self.runtime.skills,
                checker: &self.runtime.checker,
                usage: &mut self.usage,
                environment: &mut self.skill_environment,
            },
            &mut self.runtime.queue,
        )?;
        let mage_commands=crate::character::actions::CommonCommandMatches::from_checker(&self.runtime.checker,&self.runtime.bindings);
        if let Some(fighter)=&mut self.fighter {fighter.advance_periodic(&mut self.runtime,&mut self.effects,mage_commands.jump)?;}
        let mage_elapsed=self.runtime.elapsed_ms();
        let basic_attack=mage_commands.attack;
        if let Some(mage)=&mut self.mage {mage.warp.prepare_input(&mut self.runtime,map,&objects,&mut self.skill_environment.modifier)?;}
        let mut input = PlayerSkillControl {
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
                let requested = match &mut self.will_driver {
                    Some(driver) => driver.process(&control, &mut input, &mut self.runtime.queue,
                        self.runtime.skill_effects.priest_13)?,
                    None => false,
                };
                let requested=if let Some(mage)=&mut self.mage {
                    requested || mage.process(&control,&mut input,&mut self.runtime.queue,held,&self.runtime.resources,mage_commands,mage_elapsed)?
                } else {requested};
                let requested=requested || j.gunner() && super::gunner::windmill::Windmill::process_window(
                    &control,&mut input,&mut self.runtime.queue,basic_attack)?;
                let requested=requested || self.fighter.is_some() && super::fighter::Fighter::process(
                    &control,&mut input,&mut self.runtime.queue)?;
                if !requested {
                    j.process(&control, &mut input, &mut self.runtime.queue)?;
                }
            }
        }
        if let Some(mage)=&mut self.mage {mage.pierce.flush(&mut self.runtime)?;}
        for effect in &mut self.effects.animations {
            if effect.attached {
                effect.animation.advance(now_ms)?;
                if let Some(tag) = effect.animation.take_frame_sound() {
                    self.runtime.resources.play(tag);
                }
                if effect.animation.finished {
                    effect.attached = false;
                }
            }
        }
        self.launch_phase
            .update(&mut self.runtime, &mut self.effects, self.weapon)?;
        if let Some(m)=&mut self.melee {m.advance(&mut self.runtime,&mut self.effects)?;}
        if let Some(fighter)=&mut self.fighter {fighter.advance(&mut self.runtime,&mut self.skill_environment.modifier)?;}
        let state = self.runtime.action.state;
        if (matches!(self.profession,Profession::Basic(job) if state==job.launch().state)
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
            self.runtime.skill_wear(rate, effect);
        }
        // 4E9DCB → 4BBCA0 在技能磨损后写入当前技能号。
        self.runtime.action.current_attack_skill = index;
        if auto_cooltime == 1 {
            let duration_override_ms = if matches!(self.profession, Profession::Swordman(_)) {
                if self.runtime.common_skills.active(88) && (20..=22).contains(&index) {
                    super::swordman::techniques::wave_eye::cool_time(&self.runtime,&mut self.skill_environment,index)
                } else { super::swordman::techniques::berserker::cool_time(&self.runtime,
                    &mut self.skill_environment, index, i32::from(notification.level))? }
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
        self.effects.body.receive_skill(&self.runtime, kind);
        if self.skill_environment.modifier.ai.is_none() {
            self.effects.skill_cutscenes.push((index, self.runtime.resources.facing));
        }
        Ok(())
    }
    /// 房间物件销毁前先退出绑定旧目标或旧坐标的动作，角色与 APC 走同一清理路径。
    pub fn leave_room_objects(&mut self, now: i32) -> Result<()> {
        self.runtime.common_skills.leave_room();
        self.effects.frame_afterimages=None;
        self.effects.flashes.clear();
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
        self.runtime.leave_room_objects(now)
    }
    /// 远端换段可能早于本地准备动作的末帧，按收包时的地形重查该方向的可达位置。
    pub(crate) fn receive_state_on_map(&mut self, request: &StateRequest, map: &CNRDMap) -> Result<()> {
        if request.state.job::<SwordmanState>() == Some(SwordmanState::GhostStepSlash)
            && request.arguments == [1] && self.runtime.action.state == request.state
            && let Profession::Swordman(s) = &mut self.profession {
            s.techniques.prepare_slash_move(&self.runtime, &self.objects, Some(map), &mut self.skill_environment.modifier);
        }
        self.receive_state(request)
    }
    /// 公共收状态先保存命中停顿，再进入所属职业的状态分派。
    pub fn receive_state(&mut self, request: &StateRequest) -> Result<()> {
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
        let pause = self.runtime.suspend_hit_pause_for_state()?;
        let temporary = !self.runtime.character.temporary_skill_levels.is_empty();
        let result = self.receive_state_entry(request);
        if std::mem::take(&mut self.runtime.resources.temporary_levels_cleared) {
            self.runtime.skills.clear_temporary_levels();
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
    /// 78572B 对怪物和角色使用相同的组合身份和接触框。
    pub(crate) fn grab_contact(&mut self, target: [u16; 2], bounds: crate::collision::CollisionBox) {
        if let Profession::Swordman(s) = &mut self.profession {
            s.techniques.grab.contact(&mut self.runtime, target, bounds);
        }
    }
    /// 785A38 命中回调注册吸附，每个实例拥有独立的命中计时。
    pub(crate) fn draw_contact(&mut self,id:[u16;2],kind:TargetKind,key:u32){
        if let Profession::Swordman(s)=&mut self.profession {s.techniques.draw_contact(&self.runtime,id,kind,key);}
    }

    /// 有效接触使用当帧相交范围，和受击随机计数分开处理。
    pub(crate) fn draw_contact_effect(&mut self,bounds:crate::collision::CollisionBox,y:i32)->Result<()> {
        if let Profession::Swordman(s)=&self.profession {
            s.techniques.rave_contact_effect(&mut self.runtime,&mut self.objects,bounds,y)?;
        }
        Ok(())
    }

    /// 返回 5AC9A0 的目标点和两轴速度，动作中断时自动解除绑定。
    pub(crate) fn suction(&self,id:[u16;2])->Option<SuctionTarget>{
        let Profession::Swordman(s)=&self.profession else{return None};
        s.techniques.suction(&self.runtime,id)
    }

    /// 职业解析自己的确认参数，场景只验证组合身份、阵营、控制端和之前的接触。
    pub fn peer_grab_request(&self, state: u8, args: &[i32]) -> Option<[u16; 2]> {
        let action = CharacterState::from_native(state.into());
        let key = match &self.profession {
            Profession::Swordman(_) => match (action.job::<SwordmanState>(), args) {
                (Some(SwordmanState::VaneSlash), &[1, key, _, _, _])
                | (Some(SwordmanState::BloodLust), &[1, 31, key]) => key,
                _ => return None,
            },
            _ if self.smasher.is_some() && action == super::priest::smasher::state() => {
                let &[1, key] = args else { return None };
                key
            }
            _ => return None,
        };
        Some([(key as u32 >> 16) as u16, key as u16])
    }

    /// 只有收到已验证的确认状态才能把非控制端的试探转为抓取，不能在接收旧 13 时自行发起。
    pub fn bind_peer_grab(&mut self, target: [u16; 2], state: u8) -> bool {
        if self.runtime.action.state != CharacterState::from_native(state.into()) || self.runtime.controlling {
            return false;
        }
        match &mut self.profession {
            Profession::Swordman(s) => s.techniques.grab.bind_peer(&self.runtime, u32::from(target[0]) << 16 | u32::from(target[1])),
            _ => self.smasher.is_some(),
        }
    }

    /// 4FAF50 的主动直击只绑定本次职业动作已经确认的目标。
    pub fn receive_direct(&mut self, id: [u16; 2]) -> bool {
        let hits = &mut self.runtime.common_skills.delayed_hits;
        if !self.runtime.controlling && hits.started && hits.targets.contains_key(&id) {
            return hits.received.insert(id);
        }
        let Profession::Swordman(s) = &mut self.profession else {return false};
        !self.runtime.controlling && s.techniques.grab.receive_direct(u32::from(id[0]) << 16 | u32::from(id[1]))
    }

    /// 当前施放者实际抓取的网络对象。未施放时不遍历怪物的受击框。
    pub fn grab_target(&self) -> Option<u32> {
        let Profession::Swordman(s) = &self.profession else {
            return None;
        };
        s.techniques.grab.target()
    }
    /// 785280、785410 将受击参数和目标一同交给场景，打断也保留对应的释放速度。
    pub(crate) fn grab_release_speed(&self) -> [i32; 2] {
        let Profession::Swordman(s) = &self.profession else { unreachable!() };
        s.techniques.grab.release_speed()
    }
    /// 抓取期间从怪物本帧状态表同步出血标志，使用组合身份防止错绑。
    pub(crate) fn observe_grab_status(&mut self, target: [u16; 2], bleeding: bool) {
        if let Profession::Swordman(s) = &mut self.profession {
            s.techniques.grab.observe_status(u32::from(target[0]) << 16 | u32::from(target[1]), bleeding);
        }
    }
    /// 场景按目标身份查询抓取位置，失去所有者或被打断即解抓。
    pub(crate) fn grab_position(
        &self,
        target: [u16; 2],
        origin: [i32; 3],
        height: i32,
    ) -> Option<[i32; 3]> {
        let key = (u32::from(target[0]) << 16) | u32::from(target[1]);
        let Profession::Swordman(s) = &self.profession else {
            return None;
        };
        s.techniques.grab.follow(&self.runtime, key, origin, height)
    }
    /// 4FAF50 指定受击者的攻击不再与其他怪物判交。
    pub(crate) fn direct_contact(
        &mut self,
        target: [u16; 2],
        y: i32,
    ) -> Option<crate::collision::CollisionBox> {
        let key = (u32::from(target[0]) << 16) | u32::from(target[1]);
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
        if let Profession::Swordman(s) = &mut self.profession {
            s.defense.finish_hit();
        }
    }
    /// 7855BF 仅角色自己的跳跃攻击登记命中。被动对象命中不得重新登记。
    pub(crate) fn jump_contact(&mut self, target: [u16; 2], landed: bool, height: i32) {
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
        // 6D9160 在每次安装 ATK 时都查有效位；早于本帧更新的 05 也必须看到驱散或新副本清理。
        if let Some(fighter)=&self.fighter {fighter.refresh_attack_scale(&mut self.runtime);}
        let state = request.state;
        if let Profession::Swordman(s) = &mut self.profession {
            s.techniques.leave_wave_area(&mut self.runtime,&mut self.objects,state)?;
        }
        if matches!(self.runtime.action.state, CharacterState::JobSpecific(_)) {
            self.runtime.common_skills.gauge_ms=None;
        }
        self.runtime.resources.reset_frame_sounds();
        if self.runtime.action.state == CharacterState::Down && state != CharacterState::Down {
            let res = &mut self.runtime.resources;
            res.motions.set_paused(false, res.now_ms)?;
            res.motions.set_damage_type_override(None, res.now_ms)?;
        }
        if self.runtime.casting.is_some() && state != CharacterState::Casting {
            if let Some(mage)=&mut self.mage {mage.caster.clear(&mut self.runtime,&mut self.effects);}
            // 7931DC 准备刻印时若被打断，离开施法就开始冷却。正常释放则延后至关闭。
            if matches!(self.profession, Profession::Swordman(_))
                && self.runtime.casting.is_some_and(|c| c.skill == 47 && c.phase == crate::character::state::CastingPhase::Preparing)
            {
                self.runtime.skills.start_cool_time(47, CoolTimeRequest {
                    level: -1, multiplier: 1., duration_override_ms: None,
                    now_ms: self.runtime.resources.now_ms,
                }, Some(&mut self.skill_environment.owner()))?;
            }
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
                s.techniques.leave(&mut self.runtime, &mut self.effects)?;
                s.techniques.exit_ghost(&mut self.runtime, &mut self.effects, state)?;
            }
        }
        if let Some(fighter)=&mut self.fighter {fighter.leave(&mut self.runtime,&mut self.effects);}
        super::common::exit(self, request)?;
        if let Some(s) = &mut self.smasher {
            s.exit(&self.runtime, state, &mut self.effects);
        }
        if let Some(s) = &self.will_driver
            && s.placed_on_exit(&self.runtime, &mut self.objects)?
        {
            let index = super::priest::will_driver::SKILL;
            let level = self.runtime.skills.skills[&index].level;
            self.runtime.skill_effects.priest_13 = true;
            self.runtime.skills.start_cool_time(index, CoolTimeRequest {
                level, multiplier: 1., duration_override_ms: None,
                now_ms: self.runtime.resources.now_ms,
            }, Some(&mut self.skill_environment.owner()))?;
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
            return self.finish_state(state);
        }
        let melee = self.melee.as_mut().filter(|motion| motion.handles(state));
        match &mut self.profession {
            Profession::Basic(job) => {
                let previous_state=self.runtime.action.state;
                // 70CE6D..70CE94 的状态 28 先改写成普攻；后续同状态请求只携带射击方向。
                let shooting_skill = job.gunner()
                    && state.job::<super::gunner::GunnerState>()
                        == Some(super::gunner::GunnerState::NormalAttackSkill);
                let shot_skill = if shooting_skill {
                    ensure!(
                        matches!(request.arguments.as_slice(),[1,super::gunner::HEAD_SHOT|super::gunner::LIFT_SHOT]),
                        "unsupported shooting skill"
                    );
                    Some(request.arguments[1])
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
                if super::fighter::Fighter::handles(state)
                    && let Some(fighter)=&mut self.fighter
                {
                    fighter.enter(&mut self.runtime,entry,&mut self.skill_environment.modifier,&mut self.effects)?;
                } else if *job==BasicJob::Mage && state==CharacterState::Casting && self.mage.is_some() {
                    let mage=self.mage.as_mut().unwrap();
                    let (cast,fraction)=mage.caster.enter(&mut self.runtime,entry,
                        &mut self.skill_environment.modifier,&mut self.effects)?;
                    if cast.skill==super::mage::MAGIC_MISSILE {
                        self.missile.as_ref().context("missing magic missile")?.entered(&mut self.runtime,cast,
                            &mut self.skill_environment.modifier,&mut self.effects,&mut self.objects,false)?;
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
                        let table = job.normal_attack(&self.runtime, index);
                        self.runtime.character.attack_release_motion = table.release;
                        self.runtime.character.attack_forward_motion = table.forward;
                    }
                    if state == CharacterState::DashAttack
                        && let Some(gunner) = &mut self.gunner
                    {
                        gunner.prepare_slide(&mut self.runtime)?;
                    }
                    self.runtime.enter_common_action(entry)?;
                    match job {
                        BasicJob::Fighter => super::fighter::attack_sounds(&mut self.runtime),
                        BasicJob::Mage => super::mage::attack_sounds(&mut self.runtime),
                        BasicJob::Priest => super::priest::attack_sounds(&mut self.runtime),
                        BasicJob::Gunner | BasicJob::AtGunner => {}
                    }
                }
                if let Some(gunner) = &mut self.gunner {
                    gunner.enter(
                        &mut self.runtime,
                        &mut self.objects,
                        &request.arguments,
                        shot_skill,
                        previous_state,
                        &mut self.skill_environment.modifier,
                    )?;
                }
                job.refresh(&mut self.runtime)?;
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
        if let Some(mage)=&mut self.mage {mage.after_entry(&mut self.runtime,self.weapon,&mut self.skill_environment.modifier,&mut self.effects)?;}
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
