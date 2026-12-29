//! 767B50 → 76E4AB → 7627EB。技能输入、主体动作和 15 的创建资料。
use super::PriestState;
use crate::{
    character::{
        StateRequestQueue,
        change_weapon_color::CNChangeWeaponColor,
        weapon::PriestWeapon,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        movement::MovementDirection,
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

pub(crate) const SKILL: i32 = 13;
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
    phase: u8,
    emitted: bool,
    bindings: Vec<crate::input::KeyBinding>,
    decided: bool,
    pub(crate) notification: Option<SkillEffectPacket<1>>,
    pub(crate) layers: Vec<crate::passive_object::AttachedClip>,
}

impl WillDriver {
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
        self.bindings.clear();
        if input
            .input
            .match_skill(
                SKILL,
                input.skills,
                input.checker,
                Some(&mut self.bindings),
                input.environment,
            )?
            .is_none()
        {
            return Ok(false);
        }
        basic::request_matched_skill(input, queue, SKILL, state(), &[i32::from(placed)])
    }

    /// 只给持有技能的角色加载两段主体和共用的物件模板。
    pub(crate) fn load(a: &Archive, r: &mut CharacterRuntime) -> Result<Self> {
        for index in [12, 13] {
            r.resources
                .motions
                .load_extra(a, index, r.resources.now_ms)?;
        }
        Ok(Self {
            definition: Arc::new(ObjectDefinition::load(a, INDEX.into())?),
            phase: 0,
            emitted: false,
            bindings: Vec::new(),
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
        ensure!(
            matches!(entry.arguments.as_slice(), [0 | 1]),
            "invalid WillDriver phase"
        );
        self.phase = entry.arguments[0] as u8;
        self.emitted = false;
        self.decided = false;
        basic::begin_extra(r, 12 + usize::from(self.phase), None)?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .set_rates([2; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        if self.phase == 0 {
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
        if r.action.state != state() || self.phase != 0 {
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
        let skill = r.skills.skills.get(&SKILL).context("missing WillDriver")?;
        ensure!(skill.level > 0, "invalid WillDriver source");
        let value = skill.level_data(i32::from(kind), skill.level, Some(modifier)) as u16;
        let diameter = skill.static_data(4, Some(modifier)) as u16;
        let mut data = [self.phase, kind as u8, 0, 0, 0, 0];
        data[2..4].copy_from_slice(&value.to_le_bytes());
        data[4..].copy_from_slice(&diameter.to_le_bytes());
        Ok((skill.static_data(3, Some(modifier)), data))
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
        if r.action.state != state() || r.movement.pause_kind == PauseKind::Full {
            return Ok(());
        }
        let Some(motion) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        if r.controlling && self.phase == 1 && !self.decided {
            let remove = env
                .bindings
                .all_down(&self.bindings, held, &r.resources.shortcut_down);
            if motion.frame >= if remove { 3 } else { 1 } {
                if !self.effect(r, world, env, remove)? {
                    return Ok(());
                }
                self.notification = r.network_identity.map(|identity| SkillEffectPacket {
                    identity,
                    skill: SKILL as u8,
                    data: [u8::from(remove)],
                });
                if remove {
                    r.queue
                        .request(CharacterState::Standing, vec![], 0, true, false);
                    return Ok(());
                }
            }
        }
        if r.controlling
            && !self.emitted
            && ((self.phase == 0 && motion.frame >= 3) || (self.phase == 1 && self.decided))
        {
            let right = r.resources.facing == MovementDirection::Right;
            let mut position = r.position();
            let (x, y) = if self.phase == 0 { (37, 7) } else { (70, 0) };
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
        if r.controlling
            && ((self.phase == 0 && motion.frame >= 5) || (self.phase == 1 && motion.finished))
        {
            r.queue
                .request(CharacterState::Standing, vec![], 0, r.controlling, false);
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
        if r.action.state != state()
            || self.phase != 1
            || self.decided
            || !r.skill_effects.priest_13
        {
            return Ok(false);
        }
        self.decided = true;
        let now = r.resources.now_ms;
        if let Some(o) = world.instances.iter_mut().find(|o| o.driver_present()) {
            o.receive_action_state(4, now)?;
        }
        if remove {
            self.emitted = true;
            r.skill_effects.priest_13 = false;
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
                crate::skill::CoolTimeRequest {
                    level,
                    multiplier: 1.,
                    duration_override_ms: None,
                    now_ms: now,
                },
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
        if r.controlling
            || r.hp.dead
            || r.action.state != state()
            || (self.phase == 1 && !self.decided)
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
        if self.phase == 1 {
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
