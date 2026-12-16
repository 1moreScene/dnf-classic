//! 六职业共用的角色构造、控制和通知接收。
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
        action_entry::{ActionEntryEnvironment, ActionEntryRequest},
        casting::Casting,
        character_entry::CharacterActionState,
        input::CharacterInputBindings,
        player_skill_environment::{PlayerSkillEnvironment, PlayerSkillOutput},
        runtime::{CharacterRuntime, RuntimeDefinition},
        runtime_resources::RuntimeAttributes,
        skill_availability::SkillAvailabilityContext,
        skill_control::PlayerSkillControl,
        skill_use::SkillUseState,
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
    Archive,
    ani::Animation,
    appearance::numbered_paths,
    character::Document,
    skill::{SkillDocument, SkillValue},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub struct EffectAnimation {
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
pub struct PlayerEffects {
    pub equipment_alpha: Option<u8>,
    pub action_color: Option<crate::action::ColorEffect>,
    pub following: Vec<FollowingEffect>,
    pub animations: Vec<EffectAnimation>,
    melee_start: usize,
    pub body: crate::character::action_effects::ActionEffects,
}
impl PlayerEffects {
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
            &mut self.animations[self.melee_start..],
            r,
            scale,
            0,
            offset,
        )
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
        for layer in &mut self.animations[self.melee_start..] {
            layer.attached = false;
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

pub struct PlayerCharacter {
    /// 上一份完整属性的最终上限。成长通知的临时数值不覆盖它。
    session_maxima: Option<(i32, i32)>,
    pub avatar_effect: crate::character::avatar_effect::AvatarEffect,
    pub runtime: CharacterRuntime,
    pub usage: SkillUseState,
    pub skill_environment: PlayerSkillEnvironment,
    pub effects: PlayerEffects,
    pub objects: crate::passive_object::ObjectWorld,
    pub particles: crate::particle_scene::ParticleScene,
    launch_phase: LaunchPhase,
    mage_dash_hit: bool,
    missile: Option<super::mage::missile::MagicMissile>,
    smasher: Option<super::priest::smasher::Smasher>,
    gunner: Option<super::gunner::Gunner>,
    profession: Profession,
    skill_list: String,
    upper_attack: u32,
    melee: Option<MeleeMotion>,
    weapon_kind: usize,
}
enum Profession {
    Swordman(Box<Swordman>),
    Basic(BasicJob),
}
pub struct Swordman {
    pub defense: super::swordman::defense::SwordmanDefense,
    job: CNSwordman,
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
    /// 公共命中读取本体的同一个执行器。
    fn runtime(&self) -> &CharacterRuntime {
        &self.runtime
    }
    /// 公共扣血和状态队列直接修改本体。
    fn runtime_mut(&mut self) -> &mut CharacterRuntime {
        &mut self.runtime
    }
    /// 复用职业自己的防御响应，和上挑的主体类别覆盖分开。
    fn defense_response(
        &mut self,
        attacker: u32,
    ) -> Result<crate::combat::defense_response::DefenseResponse> {
        PlayerCharacter::defense_response(self, attacker)
    }
    /// 将原 +48 的组合标识保存在职业状态参数中。
    fn contact(
        &mut self,
        target: &mut dyn crate::combat::character_hit::HitCharacter,
    ) -> Result<()> {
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
    /// 原 77D030→4DAB50 的受击后复位；其它已开放动作没有额外前置效果。
    fn hit_notification(
        &mut self,
        callback: crate::combat::hit_receive::HitCallback,
        stuck: bool,
    ) -> Result<()> {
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
    /// 被动对象创建通知经职业持有的工厂资源进入当前场景。
    pub fn receive_passive(&mut self, p: dnf_protocol::peer::PassiveObjectPacket) -> Result<()> {
        self.missile
            .as_ref()
            .context("unexpected passive object")?
            .receive(
                &mut self.runtime,
                &mut self.objects,
                &mut self.skill_environment.modifier,
                p,
            )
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
        let hit = if let Some(s) = &mut self.smasher {
            s.sync(&mut self.runtime, &mut self.objects, target, id, map)?
        } else {
            None
        };
        let t = &target.runtime;
        for o in self
            .objects
            .instances
            .iter_mut()
            .filter(|o| o.body_target == Some(id) && !o.dead)
        {
            if t.action.state != CharacterState::Damage
                || t.hp.dead
                || t.action.damage_phase == crate::character::state::DamagePhase::Recovery
            {
                o.destroy()?;
            } else {
                o.motion.position = t.position().map(|v| v as f32);
                o.motion.right =
                    t.resources.facing == crate::character::movement::MovementDirection::Right;
                o.body_boxes = t
                    .resources
                    .motions
                    .current_frame()
                    .map(|f| f.damage_boxes.clone())
                    .unwrap_or_default();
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
                loaded.push((
                    index,
                    CNRDSkill::new(index, SkillDataTables::from_document(&source, 0, 0)?),
                    maximum_level(&source)?,
                ));
            }
            for (index, skill, max) in loaded {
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
        );
        self.profession.refresh(&mut self.runtime)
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

    /// 详情重发时仅在子类发生变化后切换，保留 HP、MP、技能冷却及已发射对象。
    pub fn change_weapon(
        &mut self,
        archive: &Archive,
        document: &Document,
        kind: usize,
    ) -> Result<()> {
        if self.weapon_kind == kind {
            return Ok(());
        }
        let gunner = match &self.profession {
            Profession::Basic(job) if job.gunner() => {
                Some(super::gunner::Gunner::load(archive, *job, kind)?)
            }
            _ => None,
        };
        self.avatar_effect.restore_sound(&mut self.runtime);
        self.skill_environment.weapon_multipliers =
            Self::install_weapon_tables(&mut self.runtime, document, kind)?;
        if let Profession::Swordman(s) = &mut self.profession {
            s.job.input_state.weapon_kind = kind.try_into()?;
        }
        self.gunner = gunner;
        self.weapon_kind = kind;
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
        let (path, document) = Document::for_job(archive, id)?;
        let lists = numbered_paths(&archive.read("skill/skilllist.lst")?)?;
        let skill_list = format!(
            "skill/{}",
            lists
                .get(&u32::from(id))
                .context("job skill list missing")?
        );
        let profession = match id {
            0 => {
                let mut job = CNSwordman::new();
                job.input_state.weapon_kind = i32::try_from(weapon_kind)?;
                Profession::Swordman(Box::new(Swordman {
                    job,
                    defense: Default::default(),
                    attack_state: SwordmanAttackState::Normal,
                    upper_slash: None,
                }))
            }
            1 => Profession::Basic(BasicJob::Fighter),
            2 => Profession::Basic(BasicJob::Gunner),
            3 => Profession::Basic(BasicJob::Mage),
            4 => Profession::Basic(BasicJob::Priest),
            5 => Profession::Basic(BasicJob::AtGunner),
            _ => anyhow::bail!("unsupported job"),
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
                && !matches!(index, 169 | 170 | 175 | 176 | 180 | 190)
            {
                continue;
            }
            let path = format!("skill/{path}");
            let source = SkillDocument::parse(&archive.read(&path)?)
                .with_context(|| format!("load {path}"))?;
            let data = SkillDataTables::from_document(&source, 0, 0)?;
            let maximum = maximum_level(&source)?;
            maximums.insert(index, maximum);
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
        profession.refresh(&mut runtime)?;
        Ok(Self {
            session_maxima: None,
            avatar_effect: Default::default(),
            missile,
            smasher,
            objects: Default::default(),
            particles: Default::default(),
            launch_phase: LaunchPhase::Complete,
            mage_dash_hit: false,
            gunner: match &profession {
                Profession::Basic(job) if job.gunner() => {
                    Some(super::gunner::Gunner::load(archive, *job, weapon_kind)?)
                }
                _ => None,
            },
            profession,
            skill_list,
            runtime,
            usage: SkillUseState {
                mp: MpState::initialized(maximum_mp),
                pause_kind: PauseKind::None,
                use_counts: BTreeMap::new(),
                has_inventory: false,
                item_decrease_block_limit_ms: 0,
                skill_hooks_active: false,
                counted_skill_uses: 0,
                skill_use_mark: 0,
                skill_use_followup_count: 0,
            },
            skill_environment,
            effects: PlayerEffects {
                following: vec![],
                equipment_alpha: None,
                action_color: None,
                animations: effects,
                melee_start: paths.len(),
                body: Default::default(),
            },
            upper_attack,
            melee,
            weapon_kind,
        })
    }
    /// 命中资格、反馈和扣血共用公共防御响应。ANI 类别及其覆盖由受击入口另行读取。
    pub fn defense_response(
        &mut self,
        attacker: u32,
    ) -> Result<crate::combat::defense_response::DefenseResponse> {
        let base = self.runtime.defense.query(attacker)?;
        Ok(match &mut self.profession {
            Profession::Swordman(s) => s
                .defense
                .apply(base, self.runtime.action.state.native_code()),
            Profession::Basic(_) => base,
        })
    }
    /// 原属性重算末尾共用 HP/MP 实际写入；MP 写入不钳制，增加最大值不回满。
    pub fn refresh_attributes(&mut self) -> Result<()> {
        self.runtime.refresh_base_attributes()?;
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
        // 城镇 4DE6AE 依次直接写入 MP 和 HP。体力 100 时取最终上限，重复详情不补给。
        if level_up || mp != old_mp {
            self.usage.mp.assign(mp, true, &mut self.skill_environment);
        }
        if level_up || hp != old_hp {
            self.runtime.assign_hp(hp, true);
        }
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
        let attributes = self.runtime.growth_attributes(archive, level, grow_type)?;
        self.apply_growth_attributes(attributes)
    }
    /// 身份和进度的临时成长值只刷新公共消费者，最终上限变化等完整属性到达后判定。
    pub fn apply_growth_attributes(
        &mut self,
        attributes: crate::character::attributes::CharacterAttributes,
    ) -> Result<()> {
        self.runtime.level = attributes.level;
        self.runtime.attributes = attributes;
        self.refresh_attributes()?;
        self.profession.refresh(&mut self.runtime)
    }
    /// 4CAA67..4CAB10 → 4BAC8E，普通地面两次着地分别选 11/12 号公共粒子。
    pub fn advance_particles(&mut self, archive: &Archive) -> Result<()> {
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
                && !(2..=10).contains(&res.surface.terrain_kind)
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
        self.skill_environment.maximum_mp = self.runtime.attributes.integer("[mp max]")?;
        self.skill_environment.dead = self.runtime.hp.dead;
        let previous_now = self.runtime.resources.now_ms;
        let pause_end = self.runtime.hit_pause.map(|pause| pause.until_ms);
        let elapsed = self.runtime.hit_pause_elapsed(now_ms)?;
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
                    weapon_kind: self.weapon_kind,
                    alternate_combo: false,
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
        let control = self.runtime.update_common(
            now_ms,
            held,
            combo,
            self.gunner
                .as_ref()
                .is_some_and(|g| g.owns_jump_completion()),
            &mut self.usage.mp,
            &mut self.skill_environment,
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
            self.skill_environment.limit_control_start = None;
            self.effects.following.retain(|e| e.path != Self::SILENCE);
        }
        for effect in &mut self.effects.following {
            effect.animation.advance(now_ms)?;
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
        Casting::update(&mut self.runtime);
        if let Some(s) = &mut self.smasher {
            s.update(&mut self.runtime)?;
        }
        self.objects
            .advance_on_map(now_ms, self.runtime.position(), !self.runtime.hp.dead, map)?;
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
        let mut input = PlayerSkillControl {
            input: &mut self.runtime.skill_input,
            skills: &mut self.runtime.skills,
            checker: &self.runtime.checker,
            usage: &mut self.usage,
            environment: &mut self.skill_environment,
        };
        match &mut self.profession {
            Profession::Swordman(s) => {
                s.job.process(
                    &control,
                    s.attack_state,
                    &mut input,
                    &mut self.runtime.queue,
                )?;
            }
            Profession::Basic(j) => {
                j.process(&control, &mut input, &mut self.runtime.queue)?;
            }
        }
        for effect in &mut self.effects.animations {
            if effect.attached {
                if let Some(end) = pause_end {
                    effect.animation.set_paused(true, previous_now)?;
                    if self.runtime.hit_pause.is_none() {
                        effect.animation.set_paused(false, end)?;
                    }
                }
                effect.animation.advance(now_ms)?;
                if effect.animation.finished {
                    effect.attached = false;
                }
            }
        }
        self.launch_phase
            .update(&mut self.runtime, &mut self.effects, self.weapon_kind)?;
        let state = self.runtime.action.state;
        if (matches!(self.profession,Profession::Basic(job) if state==job.launch().state)
            || self
                .melee
                .as_ref()
                .is_some_and(|motion| motion.state() == state))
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
                self.weapon_kind as i32,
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
        let kind = skill.data.skill_type;
        if skill.data.auto_cooltime_apply == 1 {
            self.runtime.skills.start_cool_time(
                index,
                CoolTimeRequest {
                    level: i32::from(notification.level),
                    multiplier: 1.,
                    duration_override_ms: None,
                    now_ms: self.runtime.resources.now_ms,
                },
                Some(&mut self.skill_environment.owner()),
            )?;
        } else if skill.data.auto_cooltime_apply == -1 {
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
        Ok(())
    }
    /// 公共收状态先保存命中停顿，再进入所属职业的状态分派。
    pub fn receive_state(&mut self, request: &StateRequest) -> Result<()> {
        let pause = self.runtime.suspend_hit_pause_for_state()?;
        let result = self.receive_state_entry(request);
        self.runtime
            .restore_hit_pause_after_state(pause, request.state)?;
        result
    }
    /// 职业入口在公共收状态暂停处理之内执行，不能直接从发送请求处跳入。
    fn receive_state_entry(&mut self, request: &StateRequest) -> Result<()> {
        let state = request.state;
        self.runtime.resources.reset_frame_sounds();
        if self.runtime.action.state == CharacterState::Down && state != CharacterState::Down {
            let res = &mut self.runtime.resources;
            res.motions.set_paused(false, res.now_ms)?;
            res.motions.set_damage_type_override(None, res.now_ms)?;
        }
        if self.runtime.casting.is_some() && state != CharacterState::Casting {
            self.runtime.casting = None;
            self.effects.clear_phase();
        }
        if let Some(s) = &mut self.smasher {
            s.exit(&self.runtime, state, &mut self.effects);
        }
        if let Some(motion) = &self.melee
            && self.runtime.action.state == motion.state()
        {
            for effect in &mut self.effects.animations[self.effects.melee_start..] {
                effect.attached = false;
            }
        }
        let melee = self.melee.as_ref().filter(|motion| state == motion.state());
        match &mut self.profession {
            Profession::Basic(job) => {
                // 70CE6D..70CE94 的状态 28 先改写成普攻；后续同状态请求只携带射击方向。
                let lift_shot = job.gunner()
                    && state.job::<super::gunner::GunnerState>()
                        == Some(super::gunner::GunnerState::NormalAttackSkill);
                let state = if lift_shot {
                    ensure!(
                        request.arguments == [1, super::gunner::LIFT_SHOT],
                        "unsupported shooting skill"
                    );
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
                    for e in &mut self.effects.animations {
                        e.attached = false;
                    }
                }
                if *job == BasicJob::Mage && state == CharacterState::DashAttack {
                    self.mage_dash_hit = super::mage::finish_attack_enabled(&self.runtime);
                }
                if state == CharacterState::Casting
                    && let Some(missile) = &self.missile
                {
                    missile.enter(
                        &mut self.runtime,
                        entry,
                        &mut self.skill_environment.modifier,
                        &mut self.effects,
                        &mut self.objects,
                    )?;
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
                        &request.arguments,
                        lift_shot,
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
                let mut requested = state;
                let mut arguments = request.arguments.clone();
                if state.job::<SwordmanState>() == Some(SwordmanState::NormalAttackSkill) {
                    requested = CharacterState::NormalAttack;
                }
                ensure!(
                    melee.is_some() || !matches!(requested, CharacterState::JobSpecific(_)),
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
                    )?;
                    self.runtime.refresh_availability(&s.job)?;
                    return self.finish_state(state);
                }
                if requested == CharacterState::NormalAttack {
                    ensure!(!arguments.is_empty(), "normal attack index missing");
                    s.attack_state =
                        SwordmanAttackState::from_native(arguments.get(1).copied().unwrap_or(-1));
                }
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
                    let started = UpperSlashState::begin_pve(
                        skill,
                        &mut attack,
                        self.weapon_kind as i32,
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
                super::swordman::attack_sounds(&mut self.runtime, upper);
            }
        }
        self.finish_state(state)
    }
    /// 按收到的原状态号确认请求，即使职业将其改写为普攻也不改变报文身份。
    fn finish_state(&mut self, state: CharacterState) -> Result<()> {
        self.runtime.queue.acknowledge(state);
        self.runtime
            .resources
            .motions
            .advance(self.runtime.resources.now_ms)?;
        // 首段状态可能在本帧更新后才收到。零时长登记在首次绘制前就已读满，动作仍按补时推进。
        if state == CharacterState::Casting {
            Casting::update_gauge(&mut self.runtime, &mut self.effects.following)?;
        }
        Ok(())
    }
    /// 基础验证的本地收发边界先应用真实技能通知，再应用该帧状态请求；不伪称已接入在线战斗传输。
    pub fn apply_local_notifications(&mut self) -> Result<()> {
        let outputs = self.skill_environment.drain_outputs();
        for output in &outputs {
            match output {
                PlayerSkillOutput::Used(notification) => self.receive_skill_use(notification)?,
                PlayerSkillOutput::Mp(packet) => {
                    self.receive_mp(packet)?;
                }
                _ => {}
            }
        }
        if let Some(request) = self.runtime.pending_request().cloned() {
            self.runtime.queue.mark_sent();
            self.receive_state(&request)?;
        }
        Ok(())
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

/// 同一技能声明的最大等级供初次装载与后续学习共用。
fn maximum_level(source: &SkillDocument) -> Result<i32> {
    Ok(source
        .declarations_for_mode(0)?
        .filter_map(|item| match (item.tag.as_str(), &item.value) {
            ("[maximum level]", SkillValue::Integers(values)) => values.first().copied(),
            _ => None,
        })
        .last()
        .unwrap_or(0))
}

impl PlayerCharacter {
    const SILENCE: &'static str = "common/commoneffect/animation/status_effect/silence.ani";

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
