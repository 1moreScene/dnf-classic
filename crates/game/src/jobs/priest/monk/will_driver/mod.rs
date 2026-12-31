//! 767B50 → 76E4AB → 7627EB。技能输入、主体动作和 15 的创建资料。
use dnf_pvf::equipment::change_status as stat;
crate::character::state::numeric_substate!(DriverPhase, Plant, {
    Plant = 0,
    Replant = 1,
});
use crate::character::movement_control::RateSource;
use crate::global::animation::GetCurrentFrameIndex;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{PriestState, monk::basic_attack::BasicAttack};
use crate::jobs::player::PlayerEffects;
use crate::{
    character::{
        StateRequestQueue,
        change_weapon_color::CNChangeWeaponColor,
        weapon::PriestWeapon,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        movement::MovementDirection,
        charge::ChargeInput,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_availability::{SkillAvailabilityAccess, SkillAvailabilityState},
        skill_control::PlayerSkillControl,
        state::{CharacterState, PauseKind},
    },
    jobs::basic,
    passive_object::{ObjectDefinition, ObjectWorld, StationaryCreation},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{ObjectDirection, SkillEffectPacket, StationaryObjectPacket};
use dnf_pvf::Archive;
use std::sync::Arc;

pub(crate) use crate::jobs::constants::priest::WILL_DRIVER as SKILL;
pub(crate) const INDEX: u16 = 24002;

/// 只有圣职者将职业状态 27 解释为意念驱动。
pub(crate) fn state() -> CharacterState {
    CharacterState::for_job(PriestState::WillDriver)
}

/// 站立、奔跑分别对应 0 和 11。没有学习时仍允许省略技能实例。
pub(crate) fn availability(
    s: &SkillAvailabilityState,
    access: &mut impl SkillAvailabilityAccess,
) -> Result<()> {
    access.set_optional_skill_enabled(
        SKILL,
        matches!(s.state, CharacterState::Standing | CharacterState::Running),
    )
}

pub(crate) struct WillDriver {
    definition: Arc<ObjectDefinition>,
    pub(in crate::jobs) attacks: BasicAttack,
    phase: DriverPhase,
    emitted: bool,
    bindings: ChargeInput,
    decided: bool,
    pub(crate) notification: Option<SkillEffectPacket<1>>,
    pub(crate) layers: Vec<crate::passive_object::AttachedClip>,
}

impl WillDriver {
    /// 75E2C9…75E3DA 将武器层交给物件，三项个人增益与场地的同队属性分开。
    pub(in crate::jobs) fn place(r: &mut CharacterRuntime, m: &mut SkillModifierChain) -> Result<()> {
        if !r.resources.motions.isCarryWeapon() {
            return Ok(());
        }
        let skill = GetSkill(&r.skills, SKILL).context("missing WillDriver")?;
        let changes = [(stat::ATTACK_SPEED, false), (stat::MOVE_SPEED, false), (stat::JUMP_POWER, true)].into_iter().enumerate()
            .map(|(column, (kind, percent))| {
                let raw = GetIntData(skill, column as i32, Some(m)) as f32;
                crate::global::status::CreateChangeStatus(
                    kind,
                    percent,
                    if percent {raw * 0.1} else {raw},
                )
            }).collect();
        r.resources.motions.setCarryWeapon(false);
        r.common_skills.linked_changes.insert(SKILL, changes);
        Ok(())
    }

    /// 75E202…75E226 恢复当前穿戴层并撤销 +3490，不影响其他角色施加的增益。
    pub(in crate::jobs) fn restore(r: &mut CharacterRuntime) {
        r.resources.motions.setCarryWeapon(true);
        r.common_skills.linked_changes.remove(&SKILL);
    }

    /// 75E770 在公共重置之后恢复武器。未交付的按键判断和上一图的附层不得跨场景重放。
    pub(in crate::jobs) fn reset(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects) {
        Self::restore(r);
        self.leave_room(fx);
    }

    /// 55073D 在普通换房跳过 +35C；舍弃本图输入和附层，保留离手标记及 +3490。
    fn leave_room(&mut self, fx: &mut PlayerEffects) {
        self.notification = None;
        self.bindings.clear();
        self.attacks.leave(fx);
    }

    /// 767BC0 使用 +333C 的反值。保留 56B360 输出的快捷键或最后一组指令。
    pub(crate) fn process(
        &mut self,
        control: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        placed: bool,
    ) -> Result<bool> {
        if !basic::ground_skill_allowed(control) || control.state == CharacterState::NormalAttack {
            return Ok(false);
        }
        if !self.bindings.matched(input, SKILL)? {
            return Ok(false);
        }
        basic::request_matched_skill(input, queue, SKILL, state(), &[if placed { DriverPhase::Replant } else { DriverPhase::Plant }.native_code()])
    }

    /// 只给持有技能的角色加载两段主体和共用的物件模板。
    pub(crate) fn load(a: &Archive, r: &mut CharacterRuntime, fx: &mut PlayerEffects) -> Result<Self> {
        for index in [12, 13] {
            r.resources
                .motions
                .load_extra(a, index, r.resources.now_ms)?;
        }
        Ok(Self {
            definition: Arc::new(ObjectDefinition::load(a, INDEX.into())?),
            attacks: BasicAttack::load(a, r, fx)?,
            phase: DriverPhase::Plant,
            emitted: false,
            bindings: ChargeInput::default(),
            decided: false,
            notification: None,
            layers: Vec::new(),
        })
    }

    /// 76E4AB 的两段动作都禁止方向输入，伤害由生成的物件执行。
    pub(crate) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
    ) -> Result<()> {
        let &[value] = entry.arguments.as_slice() else {
            anyhow::bail!("invalid WillDriver phase");
        };
        let phase = DriverPhase::from_native(value);
        ensure!(!matches!(phase, DriverPhase::Unrecognized(_)), "invalid WillDriver phase");
        self.phase = phase;
        self.emitted = false;
        self.decided = false;
        basic::begin_extra(r, 12 + self.phase.native_code() as usize, None)?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Attack as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        if self.phase == DriverPhase::Plant {
            r.resources.play("PR_DRIVER");
        }
        basic::finish_motion(r, entry)
    }

    /// 76BCC6 受击打断时仍查询已落地的物件。落地前取消不会启动冷却。
    pub(crate) fn placed_on_exit(
        &self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
    ) -> Result<bool> {
        if GetState(&r.action) != state() || self.phase != DriverPhase::Plant {
            return Ok(false);
        }
        let Some(o) = world.instances.iter_mut().find(|o| o.driver_present()) else {
            return Ok(false);
        };
        o.place_weapon(&self.layers, r.resources.now_ms)?;
        Ok(true)
    }

    /// 757D80 按原字宽写入 6 字节，等级列的下标是武器种类。
    fn parameters(
        &self,
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        kind: PriestWeapon,
    ) -> Result<(i32, [u8; 6])> {
        let skill = GetSkill(&r.skills, SKILL).context("missing WillDriver")?;
        ensure!(skill.level > 0, "invalid WillDriver source");
        let value = GetLevelData(skill, i32::from(kind), skill.level, Some(modifier)) as u16;
        let diameter = GetIntData(skill, 4, Some(modifier)) as u16;
        let mut data = [self.phase.native_code() as u8, kind as u8, 0, 0, 0, 0];
        data[2..4].copy_from_slice(&value.to_le_bytes());
        data[4..].copy_from_slice(&diameter.to_le_bytes());
        Ok((GetIntData(skill, 3, Some(modifier)), data))
    }

    /// 76280D 跨过第三帧也只创建一次。受控端由 15 创建，不能按本机动画重复发射。
    pub(crate) fn update(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        env: &mut PlayerSkillEnvironment,
        kind: PriestWeapon,
        held: &std::collections::BTreeSet<i32>,
    ) -> Result<()> {
        if GetState(&r.action) != state() || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        let Some(motion) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        // 767D1B 的短按分支跳过本次 +168 结束检查。重插刚定位第 4 帧，
        // 不能用定位前的结束位提前提交站立，否则远端会先收到 05 再收到 15。
        let already_decided = self.decided;
        if IsMyControlObject(r) && self.phase == DriverPhase::Replant && !self.decided {
            let remove = self.bindings.isDownSkillLastKey(&env.bindings, held, &r.resources);
            if GetCurrentFrameIndex(&motion) >= if remove { 3 } else { 1 } {
                if !self.effect(r, world, env, remove)? {
                    return Ok(());
                }
                self.notification = r.network_identity.map(|identity| SkillEffectPacket {
                    identity,
                    skill: SKILL as u8,
                    data: [u8::from(remove)],
                });
                if remove {
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        CharacterState::Standing,
                        vec![],
                        0,
                        true,
                    );
                    return Ok(());
                }
            }
        }
        if IsMyControlObject(r)
            && !self.emitted
            && ((self.phase == DriverPhase::Plant && GetCurrentFrameIndex(&motion) >= 3)
                || (self.phase == DriverPhase::Replant && self.decided))
        {
            let right = GetDirection(&r.resources) == MovementDirection::Right;
            let mut position = r.position();
            let (x, y) = if self.phase == DriverPhase::Plant { (37, 7) } else { (70, 0) };
            position[0] += if right { x } else { -x };
            position[1] += y;
            let (parameter, data) = self.parameters(r, &mut env.modifier, kind)?;
            let packet = StationaryObjectPacket {
                owner: r.network_identity,
                identity: [0; 2],
                index: INDEX,
                parameter,
                position: position.map(|v| v as i16),
                direction: if right {
                    ObjectDirection::Right
                } else {
                    ObjectDirection::Left
                },
                data,
            };
            self.create(world, r.resources.now_ms, packet, false)?;
            self.emitted = true;
        }
        // 767C49 不等第一段 ANI 的两个 10000 毫秒占位帧结束。
        if IsMyControlObject(r)
            && ((self.phase == DriverPhase::Plant && GetCurrentFrameIndex(&motion) >= 5)
                || (self.phase == DriverPhase::Replant && already_decided && motion.finished))
        {
            AddSetStatePacketActiveObject(
                &mut r.queue,
                CharacterState::Standing,
                vec![],
                0,
                r.controlling,
            );
        }
        Ok(())
    }

    /// 76136D..7614AF 由同一条 1A 决定收回或再次打入。角色控制者才负责后续 15。
    pub(crate) fn effect(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        env: &mut PlayerSkillEnvironment,
        remove: bool,
    ) -> Result<bool> {
        if GetState(&r.action) != state()
            || self.phase != DriverPhase::Replant
            || self.decided
            || r.resources.motions.isCarryWeapon()
        {
            return Ok(false);
        }
        self.decided = true;
        let now = r.resources.now_ms;
        if let Some(o) = world.instances.iter_mut().find(|o| o.driver_present()) {
            o.receive_action_state(crate::passive_object::PassiveObject::WILL_DRIVER_REMOVED, now)?;
        }
        if remove {
            self.emitted = true;
            Self::restore(r);
            // 76140F → 77BF50 使用普通附加 +50，只有武器层的 +98 消费，不登记属性行。
            let fade = CNChangeWeaponColor::fade_in(SKILL, now, 500);
            r.common_skills.append_projection(SKILL, now, fade.duration, Vec::new());
            r.resources.weapon_colors.push(fade);
            r.resources.play("PR_RETAKE");
            r.resources.play("WD_WEAPON");
        } else {
            r.resources.motions.seek_frame(4, now)?;
            let level = r.skills.skills[&SKILL].level;
            r.skills.start_cool_time(
                SKILL,
                crate::skill::CoolTimeRequest::standard(level, now),
                Some(&mut env.owner()),
            )?;
        }
        Ok(true)
    }

    /// 收到的静态列和等级列都必须与本机一致，同一个动作只接受一次。
    pub(crate) fn receive(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        kind: PriestWeapon,
        now: i32,
        p: StationaryObjectPacket<6>,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || r.hp.dead
            || GetState(&r.action) != state()
            || (self.phase == DriverPhase::Replant && !self.decided)
            || self.emitted
            || p.index != INDEX
            || !p.direction.horizontal()
            || p.owner != r.network_identity
            || (p.parameter, p.data) != self.parameters(r, modifier, kind)?
        {
            return Ok(false);
        }
        self.create(world, now, p, true)?;
        self.emitted = true;
        Ok(true)
    }

    /// 本地与回放共用对象构造。发布时才由席位分配网络号。
    fn create(
        &self,
        world: &mut ObjectWorld,
        now: i32,
        p: StationaryObjectPacket<6>,
        remote: bool,
    ) -> Result<()> {
        let id = world.create_at_level(
            self.definition.clone(),
            p.position.map(f32::from),
            p.direction == ObjectDirection::Right,
            now,
            p.parameter,
        )?;
        let o = world
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing WillDriver object")?;
        o.install_driver(p.data)?;
        if self.phase == DriverPhase::Replant {
            o.place_weapon(&self.layers, now)?;
        }
        if remote {
            o.peer_id = Some(p.identity);
        } else if p.owner.is_some() {
            o.action_requests = Some(Vec::new());
            o.stationary_creation = Some(Box::new(StationaryCreation::WillDriver(p)));
        }
        Ok(())
    }
}

impl crate::jobs::player::PlayerCharacter {
    /// 普通过门只结束旧图动作。清场和 550778、5507D0 调用 +35C 时才恢复武器。
    pub(crate) fn leave_driver_scene(&mut self, restore: bool) -> Result<()> {
        if self.priest_actions.will_driver.is_none() {
            return Ok(());
        }
        let current = GetState(&self.runtime.action);
        if current == state()
            || !self.runtime.resources.motions.isCarryWeapon()
                && matches!(current, CharacterState::NormalAttack | CharacterState::JumpAttack)
        {
            self.runtime.queue.clear();
            self.receive_state(&crate::character::StateRequest {
                state: CharacterState::Standing,
                arguments: Vec::new(),
                priority: 0,
                sent: true,
            })?;
        }
        if let Some(driver) = &mut self.priest_actions.will_driver {
            if restore {
                driver.reset(&mut self.runtime, &mut self.effects);
            } else {
                driver.leave_room(&mut self.effects);
            }
        }
        // 当前可能已经是站立，下一房没有额外 05 来刷新 +333C 的职业允许位。
        self.runtime.refresh_availability(&super::CNPriest)
    }
}
