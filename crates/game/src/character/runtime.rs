//! 公共活动角色执行器；输入、状态请求、物理和主体实例在同一所有者内组合，职业入口另行接入。
use super::{
    StateRequest, StateRequestQueue,
    action_entry::{ActionEntryEnvironment, ActionEntryRequest, ActionMotion, CommonActionState},
    actions::{CommonActionControl, CommonCommandMatches},
    character_entry::CharacterActionState,
    input::CharacterCommandBindings,
    lifecycle::{CommonActionLifecycle, LifecycleEffect},
    movement::{MovementDirection, StickDirection, movement_directions},
    movement_control::{MovementAxisControl, MovementControlState},
    runtime_resources::{CharacterResources, RuntimeAttributes},
    skill_availability::{SkillAvailabilityContext, SkillAvailabilityState},
    state::{
        CastingPhase, CastingStyle, CharacterState, DamagePhase, GravityMode, JumpMode, JumpPhase,
        PauseKind,
    },
};
use crate::{
    command::CNCommandChecker,
    jobs::{CharacterJob, JumpFrames},
    physics::{AxisMotionState, MotionAxis, control::PhysicsControlState, round_coordinate},
    skill::{SkillCollection, commands::SkillCommandBindings, input::SkillInputCollection},
    world::{CNRDMap, CollisionFootprint, PassiveObjectCollision},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;
use std::collections::{BTreeMap, BTreeSet};

pub mod skill_on;
mod stick;

/// 4BE380 对象事件表的受击框和霸体命令。
#[derive(Clone, Copy)]
pub(crate) enum DefenseEvent {
    DisableDamageBox = 0,
    SuperArmor = 2,
}

impl CharacterRuntime {
    /// 43E3F0 读取当前战斗队伍，决斗场分组和地下城临时分组各自维护。
    pub fn combat_team(&self)->u16 {
        self.pvp_group.unwrap_or_else(||self.dungeon_team.get())
    }

    /// 4776F0 的属性附加只由受体控制席建立；5E6900结束首个同类后立即刷新原属性读取。
    pub(crate) fn change_element_tolerance(&mut self,change:Option<dnf_pvf::equipment::ChangeStatus>,sound:Option<&str>)->Result<()> {
        if !self.controlling {return Ok(())}
        if let Some(change)=change {self.appendages.append_element_tolerance(change);}
        else {self.appendages.remove_element_tolerance();}
        self.refresh_base_attributes()?;
        if let Some(sound)=sound {self.resources.play(sound);}
        Ok(())
    }

    /// B48BA0 立即分派开启事件，B48B70 另排一次相同命令的关闭事件。
    pub(crate) fn start_defense_event(&mut self, event: DefenseEvent, duration: i32) -> Result<()> {
        self.dispatch_defense_event(event, true)?;
        self.defense_events.schedule(self.resources.now_ms,duration,event);
        Ok(())
    }

    /// 4BE24D 取反后调用 +2F4。4BE2DA 仅在 +300、+304 与目标状态不同时写 +2FC。
    fn dispatch_defense_event(&mut self, event: DefenseEvent, enable: bool) -> Result<()> {
        match event {
            DefenseEvent::DisableDamageBox => self.damage_box_enabled = !enable,
            DefenseEvent::SuperArmor => {
                let motions = &mut self.resources.motions;
                if (motions.object_damage_type() == Some(1)) != enable {
                    motions.set_damage_type_override(enable.then_some(1), self.resources.now_ms)?;
                }
            }
        }
        Ok(())
    }

    /// B48E50 驱动延时回调。按入队顺序处理同时到期的命令，新副本撤销剩余项。
    pub(crate) fn advance_defense_events(&mut self, reset: bool) -> Result<()> {
        let ready=if reset {self.defense_events.drain_all().collect()}
            else {self.defense_events.drain_ready(self.resources.now_ms)};
        for event in ready {
            self.dispatch_defense_event(event,false)?;
        }
        Ok(())
    }
}

pub struct CharacterRuntime {
    pub(super) target_cursor: super::target_cursor::TargetCursor,
    defense_events: crate::object_events::TimedEvents<DefenseEvent>,
    pub common_skills: crate::jobs::common::CommonSkills,
    /// 43FB80 写入本机分级。接收端按本机环境选资源，不从来源角色的网络数据读取。
    pub age_type: crate::age_type::AgeType,
    pub(crate) kalla_contacts: Vec<crate::passive_object::kalla::Contact>,
    pub skill_effects: skill_on::SkillEffects,
    pub level: i8,
    pub hit_enabled: bool,
    pub damage_box_enabled: bool,
    pub appendages: crate::action::appendage::Appendages,
    force_position: bool,
    held_by_object: bool,
    pub(crate) throw_hidden: bool,
    /// 7A7E00/7A7E10 对应原 +2C7E；当前已证实的 5BBA50 消费者在此位为一时禁止破碎粒子。
    pub(crate) native_2c7e: bool,
    suspension: Option<super::grab::Suspension>,
    pub(crate) desperado_cast: Option<std::sync::Weak<crate::jobs::gunner::ranger_awakening::Targets>>,
    pub(crate) desperado_victim: Option<Box<crate::jobs::gunner::ranger_awakening::ActorContact>>,
    pub attack_enabled: bool,
    character_path: String,
    clock_origin_ms: i32,
    pub attributes: super::attributes::CharacterAttributes,
    pub hp: super::hp::HpState,
    pub hp_outputs: Vec<super::hp::HpOutput>,
    pub regeneration: super::regeneration::RegenerationState,
    pub regeneration_clock: super::regeneration::RegenerationClock,
    pub regeneration_scene: super::runtime_regeneration::RegenerationScene,
    /// 对象标识由场景注册，尚未入场时不得发送伪造的 HP 通知。
    pub network_identity: Option<[u16; 2]>,
    /// 56C5AA 场内角色的 +1D0。未上场、已离场和保护中的角色不参与召唤物索敌。
    pub pvp_group: Option<u16>,
    /// 43E3E0 的地下城队伍。远端角色也随房间内同一次状态 05 更新，保留独立的决斗场席位。
    pub(crate) dungeon_team: std::cell::Cell<u16>,
    /// 4EF703…4EF87B 生命首次归零时保存角色坐标，场景按在场同组角色决定是否播放。
    pub pvp_death_position: Option<[i32; 3]>,
    /// 4FC500 从角色模板 +AF8 复制到对象 +4CC，和装备的面板攻击分开。
    pub attack_damage_rate: f32,
    /// 原 +2124 由 4C0570 初始化为一，与 HP 死亡标记分开。
    pub overkill_protection_eligible: bool,
    pub death_outputs: Vec<super::death::DeathOutput>,
    pub casting: Option<super::casting::Casting>,
    pub height: i32,
    /// +394 第零帧左右边距的较大值，与 +15C 高度分别读取。
    pub idle_half_width: Option<i32>,
    pub damage: super::damage::DamageRuntime,
    pub defense: crate::combat::defense_response::CharacterDefense,
    /// 439FF5 默认启用 +214。4F9368 和 4FB89D 仅用它约束碰撞申请的部分暂停。
    pub hit_pause_enabled: bool,
    pub hit_pause: Option<super::damage::HitPause>,
    pub action: CommonActionState,
    pub character: CharacterActionState,
    pub resources: CharacterResources,
    pub movement: MovementControlState,
    /// 本机当前摇杆档位及上一帧是否使用了插值速度，不放进对等对象的物理记录。
    stick: Option<StickDirection>,
    stick_applied: bool,
    pub physics: PhysicsControlState,
    pub queue: StateRequestQueue,
    pub checker: CNCommandChecker,
    pub bindings: CharacterCommandBindings,
    pub skills: SkillCollection,
    pub skill_input: SkillInputCollection,
    // 保留已移出输入集合的指令句柄，避免重学时向公共检查器重复注册。
    inactive_commands: BTreeMap<i32, SkillCommandBindings>,
    pub footprint: [i32; 2],
    /// 43E430 取得的 +1F0，不随跳跃时的世界 Z 改变。
    pub floating_height: i32,
    pub attack_buffer: i32,
    pub next_attack_override: i32,
    pub horizontal_motion: AxisMotionState,
    pub vertical_motion: AxisMotionState,
    pub controlling: bool,
    /// 4DA6B0 选出的地面对象仅对本轮本机指令有效。
    pub pickup_target: Option<u16>,
}
/// 所属职业/对象构造器提供的初始资料，公共执行器不内置某职业的参数。
pub struct RuntimeDefinition<'a> {
    pub level: i8,
    pub grow_type: u8,
    pub damage_frames: super::damage::DamageFrames,
    pub character_path: &'a str,
    pub attributes: RuntimeAttributes,
    pub jump_frames: JumpFrames,
    pub character_action: CharacterActionState,
    pub dash_attack_deceleration_frame: i32,
    pub footprint: [i32; 2],
    pub object_flags: u32,
}
impl CharacterRuntime {
    /// AF0643 仅本机角色先请求站立。5BF220 的音效和前层动画在各端登记。
    pub fn attach_object_appendage(
        &mut self,
        pvf: &Archive,
        source: crate::action::Candidate,
        effect: crate::action::Appendage,
        now: i32,
    ) -> Result<bool> {
        if self.hp.dead {
            return Ok(false);
        }
        let mind = matches!(effect, crate::action::Appendage::MindControl(_));
        self.appendages.attach(source, effect, now);
        if mind {
            self.appendages.advance_visuals(pvf, now)?;
            self.resources
                .outputs
                .push(super::runtime_resources::ActionOutput::StatusLoop(
                    "CHANGE_MIND".to_owned(),
                    0,
                ));
        }
        Ok(mind && self.controlling)
    }
    /// 受体负责计时，控制端才提交坐标及 HP。远端保留附加属性和传播时钟。
    pub fn advance_appendages(
        &mut self,
        me: crate::action::Candidate,
        scene: &[crate::action::Candidate],
        now: i32,
        map: &CNRDMap,
        objects: &[PassiveObjectCollision],
    ) -> Result<Vec<crate::action::appendage::Spread>> {
        let foot = self.collision_footprint();
        let update = self.appendages.advance(me, scene, now, |position| {
            map.can_place_character(
                &CollisionFootprint { position, ..foot },
                self.floating_height,
                objects,
            )
        });
        if update.mind_ended {
            self.resources.stop_sound_group(0);
        }
        self.damage.disease_numbers.extend(update.disease_numbers);
        if self.controlling {
            if let Some(pos) = update.position {
                for (axis, value) in self.physics.axes[..2].iter_mut().zip(pos) {
                    axis.position = value as f32;
                }
            }
            if update.damage != 0 {
                self.request_hp(self.hp.value.saturating_sub(update.damage), false)?;
            }
        }
        if !self.attributes.elemental_weak.is_empty() {
            self.appendages.elemental_weak.project(&mut self.attributes.elemental_weak);
        }
        Ok(update.spread)
    }

    /// AE4470 位置无效时只保留原来的平面坐标。AE3F10 清除绑定后恢复固定重力。
    pub fn apply_forced_position(
        &mut self,
        position: Option<[i32; 3]>,
        map: &CNRDMap,
        objects: &[PassiveObjectCollision],
    ) -> Result<()> {
        if !self.controlling {
            return Ok(());
        }
        if let Some(position) = position.filter(|_| super::grab::Grab::eligible(self)) {
            let foot = CollisionFootprint {
                position,
                ..self.collision_footprint()
            };
            let valid = map.can_place_character(&foot, self.floating_height, objects);
            self.action.set_gravity(
                GravityMode::Explicit,
                0,
                &mut self.physics,
                &mut self.resources,
            )?;
            for (i, (axis, value)) in self.physics.axes.iter_mut().zip(position).enumerate() {
                if valid || i == 2 {
                    axis.position = value as f32;
                }
            }
            self.force_position = true;
        } else {
            self.release_forced_position()?;
        }
        Ok(())
    }
    /// 4ED0AE 的状态零分支由本机和远端各自执行，移动、攻击、死亡时保留当前动作。
    pub fn refresh_room_motion(&mut self, clear: bool) -> Result<()> {
        if self.action.state == CharacterState::Standing && self.action.waiting && !self.hp.dead {
            self.resources.refresh_waiting(clear)?;
        }
        Ok(())
    }

    /// 838247…83827F 每轮只维护状态九受体的覆盖。839170、死亡和过图解除约束时立即失效，
    /// 各自独立的装备、技能与防御事件不需要保存或恢复旧值。
    pub(crate) fn suspension_protected(&self) -> bool {
        self.action.state == CharacterState::Down && !self.hp.dead
            && self.suspension.is_some_and(|s| s.protect_target)
    }

    /// +2F4 的受击框开关与指定受体的直接伤害检查分开。
    pub fn damage_box_active(&self) -> bool {
        self.damage_box_enabled && !self.suspension_protected()
    }

    /// 5C57F1 对两端的状态九目标都写入坐标，5C580A 随后校正朝向。已收状态四的副本不再跟随。
    pub fn follow_suspension(&mut self, hold: Option<super::grab::Suspension>) {
        self.suspension = hold.filter(|_| {
            !self.hp.dead && (self.controlling || self.action.state == CharacterState::Down)
        });
        self.resources.statuses.set_object_shake(self.suspension.is_some_and(|s| s.shakeable));
        if let Some(binding) = self.suspension {
            self.resources.facing = binding.facing;
            for (axis, value) in self.physics.axes.iter_mut().zip(binding.position) {
                axis.position = value as f32;
            }
        }
    }

    /// 5B93B0、5C5850 由角色和 APC 的目标控制者提交状态。浮空的附加对象与 ACT 的 SET POS FORCE 各自解绑。
    pub fn update_body_hold(
        &mut self,
        suspension: Option<super::grab::Suspension>,
        map: &CNRDMap,
        held: bool,
        stand: bool,
        down: Option<[i32; 5]>,
    ) -> bool {
        use CharacterState::{Damage, Down};
        let previous = self.suspension;
        self.follow_suspension(suspension);
        if !self.controlling || self.hp.dead {
            return self.update_object_hold(held, stand, down);
        }
        if suspension.is_some() {
            self.held_by_object = true;
            return self.action.state != Down
                && self.queue.request(Down, vec![0, 0], 3, true, false);
        }
        if let Some(binding) = previous {
            self.held_by_object = false;
            let (position, args) =
                binding.release(map, self.collision_footprint(), self.floating_height);
            for (axis, value) in self.physics.axes.iter_mut().zip(position) {
                axis.position = value as f32;
            }
            // 5B9711 已由其他命中带离状态九时，不能再覆盖状态四或再次施加初速度。
            if !held && self.action.state == Down {
                return if let Some(args) = args {
                    self.queue.request(Damage, args.to_vec(), 3, true, false)
                } else {
                    self.queue.request(CharacterState::Standing, vec![], 0, true, false)
                };
            }
        }
        self.update_object_hold(held, stand, down)
    }

    /// AED94E、AE4025 控制端维持状态九。显式 STAND 撤销登记，来源消失时 AE6956 请求状态四。
    pub fn update_object_hold(&mut self, held: bool, stand: bool, down: Option<[i32; 5]>) -> bool {
        use CharacterState::{Damage, Dead, Down, PickUp, Standing};
        if !self.controlling || self.hp.dead {
            self.held_by_object = false;
            return false;
        }
        let previous = std::mem::replace(&mut self.held_by_object, held);
        let state = self.action.state;
        if let Some(args) = down {
            self.queue.request(Damage, args.to_vec(), 3, true, false)
        } else if held && !matches!(state, Down | Dead | PickUp) {
            self.queue.request(Down, vec![], 3, true, false)
        } else if !held && stand {
            self.queue.request(Standing, vec![], 0, true, false)
        } else if !held && previous && state == Down {
            self.queue.request(
                Damage,
                vec![self.resources.facing as i32, 1, 1, 0, 0],
                3,
                true,
                false,
            )
        } else {
            false
        }
    }

    /// 解除最后一条绑定，只恢复由 SET POS FORCE 接管过的重力。
    fn release_forced_position(&mut self) -> Result<()> {
        if self.force_position {
            self.action.set_gravity(
                GravityMode::Fixed,
                0,
                &mut self.physics,
                &mut self.resources,
            )?;
            self.force_position = false;
        }
        Ok(())
    }

    /// 新副本重置角色效果，房间之间的移动只处理地图对象关系。
    pub fn clear_object_effects(&mut self) -> Result<()> {
        self.leave_room_objects(self.resources.now_ms)?;
        self.appendages = Default::default();
        self.attributes.element_tolerances.clear();
        self.skill_effects.clear();
        self.resources.motions.detach_weapon(false);
        self.advance_defense_events(true)?;
        self.common_skills.clear();
        self.native_2c7e=false;
        self.resources.motions.set_equipment_super_armor(false,self.resources.now_ms)?;
        self.resources.motions.set_appendage_armor_scale(0.);
        self.resources.class_hit_scale=1.;
        self.resources.motions.temporary_equipment.clear();
        self.resources.enchantments.clear();
        self.resources.status_enchantment = None;
        // 778F41、7605EF 的 CNChangeHp、CNChangeMp 和受体附层同去留。过门不移除它们。
        self.damage.delayed.retain(|row| !row.attached);
        self.resources.weapon_attack_change = None;
        self.resources.attack_changes.clear();
        self.resources.weapon_colors.clear();
        Ok(())
    }

    /// 54D240 → 4C9380 仅对当前普通或固定重力重新计算，显式加速度保留至状态切换。
    pub fn set_map_gravity(&mut self, adjustment: i32) -> Result<()> {
        let gravity = &mut self.resources.attributes.gravity;
        if gravity.map_adjustment != Some(adjustment) {
            gravity.map_adjustment = Some(adjustment);
            let mode = self.action.gravity_mode;
            if matches!(mode, GravityMode::Fixed | GravityMode::WeightAdjusted) {
                self.action.set_gravity(mode, 0, &mut self.physics, &mut self.resources)?;
            }
        }
        Ok(())
    }

    /// 角色仍存活时不重置武器附魔、技能和附加属性的期限。
    pub fn leave_room_objects(&mut self, now: i32) -> Result<()> {
        self.dungeon_team.set(0);
        self.desperado_cast = None;
        self.end_desperado_actor();
        self.drop_target_cursor();
        if self.resources.attributes.gravity.map_adjustment.is_some() {
            self.set_map_gravity(0)?;
        }
        self.common_skills.super_armor.leave_room();
        self.resources.motions.set_equipment_super_armor(false,now)?;
        self.damage.labels = Default::default();
        if self.appendages.has_mind_control() {
            self.resources.stop_sound_group(0);
        }
        self.appendages.change_room(now);
        self.attributes.elemental_weak.clear();
        self.kalla_contacts.clear();
        self.common_skills.delayed_hits=Default::default();
        self.common_skills.preparing_item=None;
        self.common_skills.released_item=None;
        self.common_skills.mastery_target=None;
        self.resources.advance_enchantments(now);
        self.damage_box_enabled = true;
        self.held_by_object = false;
        self.suspension = None;
        self.throw_hidden = false;
        self.resources.statuses.set_object_shake(false);
        self.release_forced_position()
    }

    /// 角色移动和抓取解除共用当前角色的地面足迹。
    pub fn collision_footprint(&self) -> CollisionFootprint {
        CollisionFootprint {
            position: self.position(),
            width: self.footprint[0],
            depth: self.footprint[1],
            team: self.combat_team().into(),
            bounded_by_map: true,
        }
    }

    /// 原 4C0570 的公共零值、等待标记一及负一覆盖编号，随后真正执行状态零入口。
    pub fn load(
        archive: &Archive,
        definition: RuntimeDefinition<'_>,
        position: [f32; 3],
        now_ms: i32,
    ) -> Result<Self> {
        let attributes = super::attributes::CharacterAttributes::load_level(
            archive,
            definition.character_path,
            definition.level,
            definition.grow_type,
        )?;
        let hp = super::hp::initial_hp(&attributes)?;
        let resources = CharacterResources::load(
            archive,
            definition.character_path,
            definition.attributes,
            definition.jump_frames,
            now_ms,
            definition.dash_attack_deceleration_frame,
        )?;
        let mut checker =
            CNCommandChecker::from_key_index(&archive.read("skill/rdarkeyindex.dat")?)?;
        let bindings = CharacterCommandBindings::register(&mut checker);
        let mut result = Self {
            level: definition.level,
            hit_enabled: true,
            defense_events: Default::default(),
            damage_box_enabled: true,
            appendages: Default::default(),
            common_skills: Default::default(),
            target_cursor: Default::default(),
            age_type: Default::default(),
            kalla_contacts: Vec::new(),
            skill_effects: Default::default(),
            force_position: false,
            held_by_object: false,
            throw_hidden: false,
            native_2c7e: false,
            suspension: None,
            desperado_cast: None,
            desperado_victim: None,
            attack_enabled: true,
            character_path: definition.character_path.to_owned(),
            clock_origin_ms: now_ms,
            attributes,
            hp,
            hp_outputs: Vec::new(),
            regeneration: super::regeneration::RegenerationState::default(),
            regeneration_clock: super::regeneration::RegenerationClock::new(now_ms),
            regeneration_scene: super::runtime_regeneration::RegenerationScene::without_scene(),
            network_identity: None,
            pvp_group: None,
            dungeon_team: Default::default(),
            pvp_death_position: None,
            attack_damage_rate: 1.,
            overkill_protection_eligible: true,
            death_outputs: Vec::new(),
            casting: None,
            height: 0,
            idle_half_width: None,
            damage: super::damage::DamageRuntime::load(
                archive,
                definition.character_path,
                definition.damage_frames,
            )?,
            hit_pause_enabled: true,
            hit_pause: None,
            defense: crate::combat::defense_response::CharacterDefense::default(),
            action: CommonActionState {
                first_state_argument: None,
                state: CharacterState::Standing,
                waiting: true,
                jump_phase: JumpPhase::Preparing,
                jump_mode: JumpMode::Normal,
                jump_attack_count: 0,
                jump_attack_limit: 0,
                air_turn_lock: 0,
                jump_base_speeds: [[0; 2]; 2],
                attack_index: 0,
                current_attack_skill: -1,
                attack_sound: String::new(),
                gravity_mode: GravityMode::Explicit,
                gravity_damage_tracking: false,
                gravity_damage_total: 0,
                standing_protection: None,
                damage_state_tracking: false,
                damage_state_marked: false,
                down_damage_total: 0,
                damage_state_started_ms: -1,
                damage_phase: DamagePhase::Impact,
                damage_recovery_effect_enabled: false,
                object_flags: definition.object_flags,
            },
            character: definition.character_action,
            resources,
            stick: None,
            stick_applied: false,
            movement: MovementControlState {
                axes: [MovementAxisControl {
                    parameters: super::movement::MovementAxisParameters {
                        straight_speed: 0,
                        diagonal_speed: 0,
                        acceleration: 0,
                    },
                    accept_direction_input: false,
                    stop_at_zero_velocity: false,
                }; 2],
                directions: [MovementDirection::Stopped; 2],
                movement_rate: 0,
                animation_rate: 0,
                rate_sources: [0; 2],
                rate_multipliers: [1.; 2],
                pause_kind: PauseKind::None,
                direction_request_blocked: false,
                preserved_axis: -1,
                preserved_direction: MovementDirection::Stopped,
            },
            physics: PhysicsControlState {
                axes: position.map(|position| MotionAxis {
                    position,
                    velocity: 0.,
                    acceleration: 0,
                    acceleration_remaining_ms: -1,
                }),
                owner_attached: true,
                locally_controlled: true,
                synchronization_needed: 0,
            },
            queue: StateRequestQueue::new(definition.object_flags),
            checker,
            bindings,
            skills: SkillCollection::default(),
            skill_input: SkillInputCollection::default(),
            inactive_commands: BTreeMap::new(),
            footprint: definition.footprint,
            floating_height: 0,
            attack_buffer: 0,
            next_attack_override: -1,
            horizontal_motion: AxisMotionState::Stopped,
            vertical_motion: AxisMotionState::Stopped,
            controlling: true,
            pickup_target: None,
        };
        result.refresh_base_attributes()?;
        result.enter_common_action(ActionEntryRequest {
            state: CharacterState::Standing,
            arguments: Vec::new(),
            reset_state_timer: true,
            reset_body_motion: true,
        })?;
        Ok(result)
    }
    /// 公共 HP 实际写入；当前值、死亡门和属性重算共用此实例。
    pub fn assign_hp(&mut self, value: i32, reset_synchronization: bool) {
        let before = self.hp.value;
        self.hp.assign(
            value,
            reset_synchronization,
            &mut super::hp::CharacterHpEnvironment {
                attributes: &self.attributes,
                outputs: &mut self.hp_outputs,
            },
        );
        self.after_hp_assignment(before);
    }
    /// 4C3FAA 的装备通知和 4EF6E2 的决斗场死亡判定共用本机请求、0C 和伤害同步的实际赋值。
    fn after_hp_assignment(&mut self, before: i32) {
        if self.hp.dead {
            self.action.clear_standing_protection();
        }
        if self.hp.pvp_decrease.is_some() && before > 0 && self.hp.value == 0 {
            // 43E430 的 +1F0 与职业的身高字段不同，起跳的 Z 已由 +A0 计入。
            let [x, y, z] = self.position();
            self.pvp_death_position = Some([x, y, z + self.floating_height / 2]);
        }
        if self.hp.value != before && self.attributes.update_hp_changes(self.hp.value) {
            self.refresh_speeds().expect("initialized speed attributes");
        }
    }
    /// 控制端请求通过原 HP 门及发包次序；尚无场景身份时明确拒绝发起修改。
    pub fn request_hp(&mut self, value: i32, immediate: bool) -> Result<bool> {
        let identity = self
            .network_identity
            .context("HP request actor is not registered in scene")?;
        // 755FF0 在 HP 请求进入死亡和过量伤害检查之前改写下降值，治疗仍交给本人。
        let value = if self.controlling && !self.hp.dead && value < self.hp.value
            && let Some(pool) = &mut self.common_skills.substitute_hp
        {
            *pool = pool.saturating_sub(self.hp.value.saturating_sub(value)).max(0);
            self.hp.value
        } else {
            value
        };
        let value = if self.controlling && !self.hp.dead
            && let Some(delay) = &mut self.common_skills.deferred_death {
            delay.intercept(value)
        } else { value };
        let elapsed_ms = self.elapsed_ms();
        let mut environment = super::hp::CharacterHpRequestEnvironment {
            base: super::hp::CharacterHpEnvironment {
                attributes: &self.attributes,
                outputs: &mut self.hp_outputs,
            },
            controlling: self.controlling,
            identity,
            elapsed_ms,
            overkill_protection_eligible: self.overkill_protection_eligible,
        };
        let accepted = self.hp.submit_request(value, immediate, &mut environment);
        if accepted {
            self.assign_requested_hp(value, false);
        }
        Ok(accepted)
    }

    /// 4BE21D 和 943C5D 都调用 +410。4C3A6D → 4C5E91 先让受体有效附加修改请求，再钳制和更新生命。
    fn assign_requested_hp(&mut self, requested: i32, reset_synchronization: bool) {
        let value = self.intercept_fountain(requested);
        self.assign_hp(value, reset_synchronization);
    }
    /// 原 case 0x0C 消费实际赋值入口；接收不再请求扣血，也不产生回送包。
    pub fn receive_hp(&mut self, packet: &dnf_protocol::peer::HpPacket) -> Result<()> {
        ensure!(
            self.network_identity == Some(packet.identity),
            "HP notification identity mismatch"
        );
        // 943C57..943C5D 调用 +410(value, 0, 1)，覆盖本机尚未发出的合并请求。
        if self.prior_fountain_request(packet) {
            return Ok(());
        }
        self.sync_fountain_hp(packet);
        self.assign_requested_hp(packet.requested, true);
        Ok(())
    }
    /// 原 case 0x0D 按身份找到对象后调用 +418(value,1)，不经过控制端请求或最大值钳制。
    pub fn receive_mp(
        &mut self,
        packet: &dnf_protocol::peer::MpPacket,
        mp: &mut crate::combat::mp::MpState,
        environment: &mut impl crate::combat::mp::MpEnvironment,
    ) -> Result<bool> {
        ensure!(
            self.network_identity == Some(packet.identity),
            "MP notification identity mismatch"
        );
        Ok(mp.assign(packet.value, true, environment))
    }
    /// 原 actor+20 从对象启动时的零开始，部分/完全暂停均不停止此通知计时器。
    pub fn elapsed_ms(&self) -> i32 {
        self.resources.now_ms.wrapping_sub(self.clock_origin_ms)
    }
    /// 临时速度修正和穿戴重算使用相同的最终 getter，不触发第二次 HP 写入。
    fn refresh_speeds(&mut self) -> Result<()> {
        self.resources.attack_hit_pause_attribute = self.attributes.attack_hit_pause_attribute;
        let attributes = &mut self.resources.attributes;
        // 原 4C8EB0 的四种速度来源消费最终 getter；原始属性及面板倍率仍保留未钳制值。
        attributes.movement_speed = self.attributes.action_speed("[move speed]")?;
        attributes.attack_speed = self.attributes.action_speed("[attack speed]")?;
        // 4C8EEA 的来源三还用于背摔等职业动作，区别于来源二的完整攻速。
        attributes.jump_attack_speed = self.attributes.attack_speed_without_weapon()?;
        attributes.cast_speed = self.attributes.action_speed("[cast speed]")?;
        Ok(())
    }
    /// 应用同一属性所有者的求值结果；重算只钳制 HP，不自动治疗或清除死亡标记。
    pub fn refresh_base_attributes(&mut self) -> Result<()> {
        self.attributes.element_tolerances=self.appendages.element_tolerances().cloned().collect();
        self.appendages.elemental_weak.project(&mut self.attributes.elemental_weak);
        self.attributes.status_modifiers =
            self.resources.statuses.modifiers(self.queue.object_flags);
        let value = |tag| self.attributes.integer(tag);
        let attributes = &mut self.resources.attributes;
        attributes.jump_power = value("[jump power]")?;
        attributes.weight = value("[weight]")?;
        attributes.jump_speed = self.attributes.jump_speed;
        attributes.gravity.jump_speed = self.attributes.jump_speed;
        self.damage.recovery = value("[hit recovery]")?;
        self.hp
            .attributes_changed(&mut super::hp::CharacterHpEnvironment {
                attributes: &self.attributes,
                outputs: &mut self.hp_outputs,
            });
        self.attributes.update_hp_changes(self.hp.value);
        self.refresh_speeds()
    }
    /// 从同一 CHR 重装初始属性并刷新公共消费者；不以属性重装冒充复活或回满。
    pub fn reload_initial_attributes(&mut self, archive: &Archive) -> Result<()> {
        self.attributes
            .reload_initial(archive, &self.character_path)?;
        self.level = self.attributes.level;
        self.refresh_base_attributes()
    }
    /// 按当前职业生成成长记录，留给调用者合并装备后一次性刷新，避免裸装上限短暂钳制 HP。
    pub fn growth_attributes(
        &self,
        archive: &Archive,
        level: i8,
        grow_type: u8,
    ) -> Result<super::attributes::CharacterAttributes> {
        super::attributes::CharacterAttributes::load_level(
            archive,
            &self.character_path,
            level,
            grow_type,
        )
    }
    /// 4F8320 从当前位置逐格前进，遇到墙体或阻挡物时保留上一个可通行坐标。
    pub(crate) fn move_horizontal_to(&mut self,target:i32,map:Option<&CNRDMap>,objects:&[PassiveObjectCollision]){
        self.physics.axes[0].position = self.reachable_horizontal(target,map,objects) as f32;
    }
    /// 4F8320 只求可达位置。状态通知提交前保留原坐标，创建起点物件后再写入结果。
    pub(crate) fn reachable_horizontal(&self,target:i32,map:Option<&CNRDMap>,objects:&[PassiveObjectCollision])->i32{
        self.reachable_axis(0,target,map,objects)
    }
    /// 6E4808、6E484B 共用 4F8320。先把横向结果写回，再从更新后的占地检查纵深。
    pub(crate) fn reachable_axis(&self,axis:usize,target:i32,map:Option<&CNRDMap>,objects:&[PassiveObjectCollision])->i32{
        let Some(map)=map else{return target};
        let mut foot=self.collision_footprint();
        let mut coordinate=foot.position[axis];
        let step=target.cmp(&coordinate) as i32;
        while coordinate!=target {
            foot.position[axis]=coordinate+step;
            if !map.can_place_character(&foot,self.floating_height,objects){break;}
            coordinate+=step;
        }
        coordinate
    }
    /// AEC3E1 先校验目标占地及高度，失败时以三像素间隔搜索半径二百的可通行位置。
    pub fn teleport(&mut self, map: &CNRDMap, [x, y, z]: [i32; 3]) -> bool {
        if z < 0 {
            return false;
        }
        let mut foot = self.collision_footprint();
        let Some([x, y]) = CNRDMap::find_position([x, y], 200, |a, b| {
            let mut p = foot;
            p.position = [a, b, z];
            map.can_place(&p)
        }) else {
            return false;
        };
        foot.position = [x, y, z];
        for (axis, n) in self.physics.axes.iter_mut().zip(foot.position) {
            axis.position = n as f32;
        }
        true
    }
    /// 返回同一物理实例的整数世界坐标，绘制与地图通行使用相同舍入。
    pub fn position(&self) -> [i32; 3] {
        self.physics
            .axes
            .map(|axis| round_coordinate(axis.position))
    }
    /// 所属职业/收包入口调用；此处不因发送了请求就提前改变状态。
    pub fn enter_common_action(&mut self, request: ActionEntryRequest) -> Result<bool> {
        // 通知 32、132 先恢复生命才允许从死亡动作回到站立，拒绝提前抵达的移动。
        if self.action.state == CharacterState::Dead && request.state == CharacterState::Standing && self.hp.dead {
            return Ok(false);
        }
        if self.held_desperado_actor() && request.state != CharacterState::Down {
            self.end_desperado_actor();
        }
        if request.state == CharacterState::Down {
            super::grab::Grab::enter(self, request)?;
            return Ok(true);
        }
        if request.state == CharacterState::Dead {
            return self.enter_death(request);
        }
        let first_output = self.resources.outputs.len();
        let result = if matches!(
            request.state,
            CharacterState::Knockback | CharacterState::Damage
        ) {
            self.enter_damage(request)
        } else {
            self.character.enter_action(
                &mut self.action,
                request,
                &mut self.movement,
                &mut self.physics,
                &mut self.resources,
            )
        };
        // 4CA2D8 仅旧状态 4 转为坐姿或站立时投递命令 0，沿用受身蹲伏的事件队列。
        if result.as_ref().is_ok_and(|accepted| *accepted)
            && self.resources.outputs[first_output..].iter().any(|output| {
                matches!(output, super::runtime_resources::ActionOutput::DamageRecovered)
            })
        {
            self.start_defense_event(
                DefenseEvent::DisableDamageBox,
                self.damage.rule.stand_up_invincible_ms,
            )?;
        }
        if std::mem::take(&mut self.resources.temporary_levels_cleared) {
            self.skills.clear_temporary_levels();
        }
        if result.as_ref().is_ok_and(|accepted| *accepted) {
            self.apply_stick_velocity()?;
        }
        result
    }
    /// 详情给出完整等级表，不带槽号。保留原槽、冷却和指令状态，等 SKILL_INFO 确认新绑定。
    pub fn install_skill_levels(
        &mut self,
        archive: &Archive,
        list_path: &str,
        levels: &[[u8; 2]],
    ) -> Result<()> {
        let mut learned = BTreeMap::new();
        for &[index, level] in levels {
            ensure!(
                learned.insert(i32::from(index), i32::from(level)).is_none(),
                "duplicate learned skill"
            );
        }
        let level = |index: &i32| learned.get(index).copied().unwrap_or(0);
        let mut entries = self.skill_input.entries.clone();
        let mut occupied = [false; dnf_protocol::skill::SKILL_SLOT_COUNT];
        entries.resize(occupied.len(), None);
        for (entry, used) in entries.iter_mut().zip(&mut occupied) {
            *entry = entry.filter(|id| level(id) > 0);
            *used = entry.is_some();
        }
        for &[id, rank] in levels {
            let index = i32::from(id);
            if rank > 0 && !entries.contains(&Some(index)) {
                let data = &self
                    .skills
                    .skills
                    .get(&index)
                    .context("missing learned skill")?
                    .data;
                let slot = crate::skill::slots::allocate_panel_slot(id, data, &occupied)? as usize;
                occupied[slot] = true;
                entries[slot] = Some(index);
            }
        }
        let mut new_commands = BTreeMap::new();
        // 首次学习才解析原声明。先在临时检查器上完成所有可失败的操作。
        let missing = self
            .skills
            .skills
            .iter()
            .filter_map(|(&index, skill)| {
                (skill.levels().learned_level == 0
                    && level(&index) > 0
                    && !self.inactive_commands.contains_key(&index))
                .then_some(index)
            })
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            let paths = dnf_pvf::appearance::numbered_paths(&archive.read(list_path)?)?;
            let keys =
                dnf_pvf::skill::command_key_indexes(&archive.read("skill/rdarkeyindex.dat")?)?;
            let mut checker = self.checker.clone();
            for index in missing {
                let path = paths
                    .get(&u32::try_from(index)?)
                    .context("skill path missing")?;
                let source =
                    dnf_pvf::skill::SkillDocument::parse(&archive.read(&format!("skill/{path}"))?)?;
                new_commands.insert(
                    index,
                    SkillCommandBindings::from_document(&source, self.resources.statuses.mode.try_into()?, &keys, &mut checker)?,
                );
            }
            self.checker = checker;
        }
        for (&index, skill) in &mut self.skills.skills {
            let next = level(&index);
            if skill.levels().learned_level > 0 && next == 0 {
                skill.set_enabled_for_state(false, &mut self.checker)?;
                for &handle in &skill.command_bindings.commands {
                    self.checker.commands[handle].state = 0;
                }
                self.inactive_commands
                    .insert(index, std::mem::take(&mut skill.command_bindings));
                skill.command_advantage = false;
                if self.skill_input.pending_skill == Some(index) {
                    self.skill_input.pending_skill = None;
                }
            } else if skill.levels().learned_level == 0 && next > 0 {
                skill.command_bindings = self
                    .inactive_commands
                    .remove(&index)
                    .or_else(|| new_commands.remove(&index))
                    .context("skill commands missing")?;
                // 未学状态也可能收到职业允许标记，实际指令必须重新同步。
                skill.enabled_for_state = false;
                skill.sync_command_state(&mut self.checker)?;
            }
            skill.set_learned_level(next);
        }
        self.skill_input.entries = entries;
        Ok(())
    }
    /// 完整刷新同一套技能实例与按键记录，不创建仅用于绘制的状态副本。
    pub fn refresh_availability(&mut self, job: &impl CharacterJob) -> Result<()> {
        let mut availability = self.availability_state();
        availability.refresh(
            job,
            &mut SkillAvailabilityContext {
                skills: &mut self.skills,
                entries: &self.skill_input.entries,
                checker: &mut self.checker,
                bindings: &mut self.bindings,
                modifier: None,
            },
        )?;
        self.common_skills.cancel_requested = availability.cancel_requested;
        self.resources.availability_changed = false;
        Ok(())
    }
    /// 公共刷新和职业入口后置取消门共用当前真实状态快照。
    pub fn availability_state(&self) -> SkillAvailabilityState {
        SkillAvailabilityState {
            priest_13: self.skill_effects.priest_13,
            first_state_argument: self.action.first_state_argument,
            controlling: self.controlling,
            skill_input_allowed: true,
            state: self.action.state,
            damage_phase: self.action.damage_phase,
            jump_phase: self.action.jump_phase,
            jump_attack_count: self.action.jump_attack_count,
            jump_attack_limit: self.action.jump_attack_limit,
            air_grenades: self.skill_effects.air_grenades(),
            jump_mode: self.action.jump_mode,
            casting_phase: self
                .casting
                .map_or(CastingPhase::Preparing, |cast| cast.phase),
            casting_style: self.casting.map_or(CastingStyle::Normal, |c| CastingStyle::from_native(c.item_style)),
            casting_skill: self.casting.map_or(-1, |cast| cast.skill),
            cancel_requested: false,
        }
    }
    /// 原物理先积分，再进入角色更新；逐轴通行仍调用同一个 CNRDMap。
    pub fn advance_physics(&mut self, elapsed_ms: i32, map: Option<&CNRDMap>) -> Result<()> {
        self.advance_with_objects(elapsed_ms, map, &[])
    }

    /// 520E18 对 Z 单独查地面，520E2C 对 X/Y 的每一个整数候选点查物件与图块。
    pub(crate) fn advance_with_objects(
        &mut self,
        elapsed_ms: i32,
        map: Option<&CNRDMap>,
        objects: &[PassiveObjectCollision],
    ) -> Result<()> {
        ensure!(elapsed_ms >= 0, "negative character runtime elapsed");
        // 5C57F1 写入的坐标由附加对象维持。移除后从同一坐标交给状态四的重力和速度。
        if (self.suspension.is_some() || self.held_desperado_actor()) && self.action.state == CharacterState::Down {
            return Ok(());
        }
        for axis in 0..3 {
            let mut footprint = self.collision_footprint();
            let mut passable = |coordinate: i32| {
                if axis == 2 {
                    return coordinate >= 0;
                }
                footprint.position[axis] = coordinate;
                map.is_none_or(|map| {
                    map.can_place_character(&footprint, self.floating_height, objects)
                })
            };
            let state = self.physics.axes[axis].advance(elapsed_ms, Some(&mut passable))?;
            if axis == 0 {
                self.horizontal_motion = state;
            } else if axis == 2 {
                self.vertical_motion = state;
            }
        }
        if self.vertical_motion == AxisMotionState::Blocked
            && !matches!(
                self.action.state,
                CharacterState::Jump | CharacterState::JumpAttack | CharacterState::Damage
            )
        {
            self.physics.set_velocity(2, 0.)?;
        }
        Ok(())
    }
    /// 原公共状态帧：死亡请求、恢复、HP 延迟同步、MP 延迟同步；城镇运动另由虚拟角色负责。
    pub fn update_status(
        &mut self,
        now_ms: i32,
        mp: &mut crate::combat::mp::MpState,
        mp_environment: &mut super::player_skill_environment::PlayerSkillEnvironment,
    ) -> Result<()> {
        ensure!(
            now_ms.wrapping_sub(self.resources.now_ms) >= 0,
            "character runtime clock moved backwards"
        );
        self.resources.now_ms = now_ms;
        self.resources.advance_enchantments(now_ms);
        // 角色和 APC 也能在没有地图牵引更新的帧中收到 13h，按受体时间独立解除 39h。
        if !self.appendages.elemental_weak.is_empty() && self.appendages.elemental_weak.expire(now_ms) {
            self.appendages.elemental_weak.project(&mut self.attributes.elemental_weak);
        }
        self.resources.statuses.mode = mp_environment.modifier.mode;
        self.advance_hit_damage(mp, mp_environment)?;
        self.update_active_statuses()?;
        self.advance_desperado_actor();
        self.update_death_request()?;
        self.advance_damage_gravity()?;
        self.update_regeneration(mp, mp_environment)?;
        if self.network_identity.is_some()
            && self.hp.synchronization_started_ms != -1
            && self.hp.synchronization_started_ms.wrapping_add(1000) < self.elapsed_ms()
        {
            self.request_hp(self.hp.value, true)?;
        }
        if self.network_identity.is_some() {
            mp_environment.dead = self.hp.dead;
            mp.flush(mp_environment)?;
        }
        Ok(())
    }
    /// 先推进主体与受击状态，职业可以在指令仲裁前按当前帧更新允许表。
    pub(crate) fn advance_common_frame(
        &mut self,
        now_ms: i32,
        mp: &mut crate::combat::mp::MpState,
        mp_environment: &mut super::player_skill_environment::PlayerSkillEnvironment,
    ) -> Result<()> {
        ensure!(
            now_ms.wrapping_sub(self.resources.now_ms) >= 0,
            "character runtime clock moved backwards"
        );
        self.resources.now_ms = now_ms;
        // 5B9055 的 +40C 两个标志均为零，沿用角色 HP 合并通知。
        if self.appendages.checks_healing() {
            let value = self.appendages.advance_hell_of_heal(now_ms, self.hp.value);
            if self.controlling && !self.hp.dead && value != self.hp.value {
                self.request_hp(value, false)?;
            }
        }
        self.resources.motions.advance(now_ms)?;
        if self.regeneration_scene.pvp_elapsed_ms.is_some() {
            let body = self.resources.motions.current().map(|(motion, _)| motion.action);
            self.damage.advance_protection(body, self.elapsed_ms())?;
        }
        self.update_status(now_ms, mp, mp_environment)?;
        self.update_damage()
    }
    /// 公共指令、步行方向及动画完成链使用同一对象时钟，每帧只采样一次。
    pub(crate) fn process_common_commands(
        &mut self,
        held: &BTreeSet<i32>,
        combo_accept_frame: Option<i32>,
        job_handles_jump_end: bool,
        stick_dash_attack_requires_horizontal: bool,
    ) -> Result<CommonActionControl> {
        let now_ms = self.resources.now_ms;
        self.checker.update(now_ms, held)?;
        use super::active_status::ActiveStatus;
        self.resources.input_directions = if self.resources.statuses.has(ActiveStatus::Hold) {
            [MovementDirection::Stopped; 2]
        } else {
            movement_directions(
                &self.checker,
                self.resources.statuses.has(ActiveStatus::Confuse),
            )
        };
        self.movement
            .update_input_from_environment(&mut self.physics, &mut self.resources)?;
        self.movement
            .refresh_rates(&mut self.physics, &mut self.resources)?;
        self.action.update_ground_motion(
            super::ground_motion::ground_directions(&self.physics),
            &mut self.movement,
            &mut self.physics,
            &mut self.resources,
        )?;
        // 松开摇杆当帧仍可能处于奔跑，停跑请求的优先级低于同帧攻击。
        let using_stick = self.stick.is_some() || self.stick_applied;
        self.apply_stick_velocity()?;
        let stick = self.movement_stick();
        if self.action.state == CharacterState::Standing
            && self.controlling
            && self.resources.input_directions[0] != MovementDirection::Stopped
        {
            self.resources.facing = self.resources.input_directions[0];
        }
        if self.action.state == CharacterState::Running {
            let [horizontal, vertical] = self.resources.input_directions;
            if (horizontal == MovementDirection::Stopped && vertical == MovementDirection::Stopped)
                || (horizontal != MovementDirection::Stopped && horizontal != self.resources.facing)
                || stick.is_some_and(|stick| !stick.running)
            {
                self.queue.request(
                    CharacterState::Standing,
                    Vec::new(),
                    0,
                    self.controlling,
                    false,
                );
            }
        }
        if self.action.state == CharacterState::DashAttack
            && self
                .resources
                .motions
                .motion_snapshot()
                .is_some_and(|motion| motion.finished)
        {
            self.queue.request(
                CharacterState::Standing,
                Vec::new(),
                0,
                self.controlling,
                false,
            );
        }
        let lifecycle = CommonActionLifecycle {
            state: self.action.state,
            controlling: self.controlling,
            // 职业 +490 可以接管空中动作结束，地面阻挡仍必须通过公共落地请求。
            animation: self.resources.motions.motion_snapshot().map(|mut m| {
                if self.action.state == CharacterState::JumpAttack && job_handles_jump_end {
                    m.finished = false;
                }
                m
            }),
            compound_animation: false,
            jump_phase: self.action.jump_phase,
            jump_mode: self.action.jump_mode,
            jump_end_ms: 0,
            now_ms,
            jump_start_frame: self.resources.jump_frames.start,
            jump_fall_frame: self.resources.jump_frames.fall,
            jump_power: self.resources.attributes.jump_power,
            vertical_velocity: self.physics.axes[2].velocity,
            vertical_motion_state: self.vertical_motion,
            desired_horizontal: self.resources.input_directions[0],
            facing: self.resources.facing,
            jump_attack_count: self.action.jump_attack_count,
            air_turn_lock: self.action.air_turn_lock,
        };
        for effect in lifecycle.process_completion(&mut self.queue) {
            match effect {
                LifecycleEffect::SetFacing(direction)
                | LifecycleEffect::SetMotionFacing(direction) => self.resources.facing = direction,
                LifecycleEffect::SeekBodyFrame(frame) => {
                    self.resources.motions.seek_frame(frame, now_ms)?;
                }
                LifecycleEffect::SeekCompoundFrame(_) => {
                    anyhow::bail!("compound runtime animation missing")
                }
            }
        }
        // 58D770 用 4E8439 注册的 +23B8。显式重力由公共物理控制器同步，离开跳跃时随状态恢复。
        if self.controlling && self.resources.worn_ids[16]==20138
            && self.action.state==CharacterState::Jump && self.action.jump_phase==JumpPhase::Airborne
            && self.action.gravity_mode!=GravityMode::Explicit
            && self.checker.commands.get(self.bindings.buff).is_some_and(|command|command.matched()) {
            let gravity=self.resources.gravity_acceleration(false)?.saturating_mul(3);
            self.action.set_gravity(GravityMode::Explicit,gravity,&mut self.physics,&mut self.resources)?;
        }
        let mut control = self.command_context(combo_accept_frame);
        let mut commands = CommonCommandMatches::from_checker(&self.checker, &self.bindings);
        if self.stick.is_some() {
            // 摇杆按圈选走跑，来回跨越水平分界不算键盘双击。保留同帧攻击、跳跃的按下沿。
            commands.dash = [
                stick.is_some_and(|s| s.running) && !commands.attack && !commands.jump,
                false,
            ];
        }
        let allow_dash_attack = !stick_dash_attack_requires_horizontal
            || !using_stick
            || stick.is_some_and(|s| s.running && !s.in_vertical_sector());
        control.process_commands_with_dash_attack(commands, &mut self.queue, allow_dash_attack);
        self.attack_buffer = control.attack_buffer;
        Ok(control)
    }
    /// 职业连段窗口由所属模块提供；其它上下文来自当前真实公共对象。
    pub fn command_context(&self, combo_accept_frame: Option<i32>) -> CommonActionControl {
        CommonActionControl {
            controlling: self.controlling,
            pause_kind: self.movement.pause_kind,
            state: self.action.state,
            dash_motion_available: self
                .resources
                .motion_handle(ActionMotion::Dash, 0)
                .is_some(),
            attack_motion_available: self
                .resources
                .motion_handle(ActionMotion::NormalAttack, 0)
                .is_some(),
            pick_up_instead_of_attack: self.pickup_target.is_some()
                && self.resources.motion_handle(ActionMotion::GetItem, 0).is_some(),
            jump_phase: self.action.jump_phase,
            jump_attack_limit: self.action.jump_attack_limit,
            jump_attack_count: self.action.jump_attack_count,
            attack_index: self.action.attack_index,
            animation_frame: self
                .resources
                .motions
                .motion_snapshot()
                .map_or(-1, |motion| motion.frame),
            combo_accept_frame,
            attack_buffer: self.attack_buffer,
            next_attack_override: self.next_attack_override,
        }
    }
    /// 本地验证或真实传输层均先取得未发送请求，完成提交后再设置发送标记。
    pub fn pending_request(&self) -> Option<&StateRequest> {
        self.queue.unsent()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::player::PlayerCharacter;

    /// 用六份原 CHR 验证待机和休息双向切换，非待机或已死亡时不抢占主体。
    #[test]
    fn room_rest_all_jobs() -> Result<()> {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        for job in 0..=5 {
            let mut player = PlayerCharacter::load_job(&pvf, job, [180., 60., 0.], 0, 0, 1, 0)?;
            player.update(32, &BTreeSet::new(), None)?;
            let actor = &mut player.runtime;
            let motion = |a: &CharacterRuntime| a.resources.motions.current().unwrap().0.action;
            assert_eq!(motion(actor), ActionMotion::Waiting, "job {job}");
            actor.action.waiting = false;
            actor.refresh_room_motion(true)?;
            assert_eq!(motion(actor), ActionMotion::Waiting);
            actor.action.waiting = true;
            actor.hp.dead = true;
            actor.refresh_room_motion(true)?;
            assert_eq!(motion(actor), ActionMotion::Waiting);
            actor.hp.dead = false;
            actor.refresh_room_motion(true)?;
            assert_eq!(motion(actor), ActionMotion::Rest, "job {job}");
            actor.refresh_room_motion(false)?;
            assert_eq!(motion(actor), ActionMotion::Waiting);
        }
        Ok(())
    }
}
