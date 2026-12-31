//! 72828B、715DB7。女枪手只负责发动、登炮、输入和退场，炮体由 22270 独立推进。
use crate::jobs::constants::job;
use crate::character::movement_control::RateSource;
use crate::global::motion::{IsMovablePosCollisionObject};
use crate::global::object::{GetDirection, GetState, GetYPos, IsMyControlObject, getGrowType};
use crate::global::skill::{GetIntData, GetPower, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::{
    action::Key,
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        charge::ChargeTime,
        movement::MovementDirection,
        runtime::CharacterRuntime,
        skill_control::PlayerSkillInput,
        state::{CharacterState, JumpMode, JumpPhase, PauseKind},
    },
    jobs::{
        basic,
        gunner::{GunnerState, launcher},
    },
    passive_object::{ObjectDefinition, ObjectWorld, PassiveObject, at_launcher::{GAUGE_FULL, MAIN_BEAM, SUB_BEAM, Parameters}},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{SkillEffectPacket, StationaryObjectPacket, passive_network};
use dnf_pvf::Archive;
use std::sync::Arc;

pub(in crate::jobs) use crate::jobs::constants::at_gunner::ANCIENT_TRIGGER as SKILL;
const OBJECT: u16 = 22270;
#[cfg(test)]
#[path = "ancient_trigger_test.rs"]
mod tests;

/// 715DB7 状态 44 的两个子状态共用职业映射。
pub(in crate::jobs) fn state() -> CharacterState {
    CharacterState::for_job(GunnerState::AncientTrigger)
}

/// 44 的首项区分装置召出和乘坐。
const SUMMON: i32 = 0;
const RIDE: i32 = 1;

pub(in crate::jobs) struct AncientTrigger {
    definition: Arc<ObjectDefinition>,
    id: Option<u32>,
    origin: Option<[i32; 3]>,
    release: Option<([i32; 3], [i32; 3])>,
    last_camera: Option<i32>,
}

impl AncientTrigger {
    /// 只有女枪装入 64 和 65，不改变男枪的同号动作。
    pub(in crate::jobs) fn load(a: &Archive, r: &mut CharacterRuntime) -> Result<Self> {
        for i in [64, 65] {
            r.resources.motions.load_extra(a, i, r.resources.now_ms)?;
        }
        Ok(Self {
            definition: Arc::new(ObjectDefinition::load(a, OBJECT.into())?),
            id: None,
            origin: None,
            release: None,
            last_camera: None,
        })
    }

    /// 65CADE 已经给该炮体附加牵引。按装入的定义核对，不限于当前登炮的单个实例。
    fn pulling(&self, object: &PassiveObject) -> bool {
        object.definition.index == self.definition.index && object.has_ancient_pull()
    }

    /// 房间筛选和实际交付使用同一份接触记录，不依赖女枪此时是否仍在登炮。
    pub(in crate::jobs) fn has_pulls(&self, objects: &[PassiveObject]) -> bool {
        objects.iter().any(|o| self.pulling(o))
    }

    /// 5AC180 按各炮体的实际接触记录向当前 Y 坐标移动。
    pub(in crate::jobs) fn collect_pulls(
        &self,
        objects: &mut [PassiveObject],
        now: i32,
        targets: &[crate::character::pull::PullActor],
        output: &mut Vec<([u16; 2], [i32; 2])>,
    ) {
        for o in objects {
            if self.pulling(o) {
                o.ancient_pulls(now, targets, output);
            }
        }
    }

    /// 702C07 的 +3CB8 仅在登炮后重新开放 97 和普通攻击，沿用指令仲裁。
    pub(in crate::jobs) fn prepare(&self, r: &mut CharacterRuntime) -> Result<()> {
        if IsMyControlObject(r)
            && self.origin.is_some()
            && GetState(&r.action) == state()
            && crate::global::state::GetPauseType(&r.movement) != PauseKind::Full
        {
            use crate::character::skill_availability::BasicCommand;
            r.set_follow_up_commands(SKILL, 0, &[BasicCommand::Attack])?;
        }
        Ok(())
    }

    /// 7282AF 开始时才消费技能，后续连按每次检查至多记一笔。
    pub(in crate::jobs) fn process(
        &self,
        c: &CommonActionControl,
        input: &mut impl PlayerSkillInput,
        queue: &mut StateRequestQueue,
        attack: bool,
        w: &mut ObjectWorld,
        now: i32,
    ) -> Result<bool> {
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        if matches!(c.state, CharacterState::Standing | CharacterState::Running)
            && input.match_skill(SKILL)?.is_some()
        {
            return basic::request_matched_skill(input, queue, SKILL, state(), &[SUMMON]);
        }
        if c.state == state()
            && self.origin.is_some()
            && let Some(o) = w
                .instances
                .iter_mut()
                .find(|o| Some(o.id) == self.id && !o.dead)
            && o.received_state == Some(MAIN_BEAM)
            && (attack || input.match_skill(SKILL)?.is_some())
        {
            o.press_ancient_trigger(now)?;
        }
        Ok(false)
    }

    /// 715E58…715FD8 在创建瞬间读取四个静态列、三个固定伤害和当前潜能爆发。
    fn parameters(r: &CharacterRuntime, m: &mut SkillModifierChain) -> Result<Parameters> {
        let s = GetSkill(&r.skills, SKILL)
            .filter(|s| s.level > 0)
            .context("missing Ancient Trigger")?;
        let [duration, count, presses, dragon] = [0, 1, 2, 3].map(|i| GetIntData(s, i, Some(m)));
        let damage = [0, 1, 2].map(|i| launcher::power(r, GetPower(s, i, Some(m))));
        let p = Parameters {
            duration: duration.try_into()?,
            count: count.try_into()?,
            presses: presses.try_into()?,
            dragon: dragon as f32 * 0.01,
            damage,
            stuck: -launcher::accuracy(r),
        };
        p.validate()?;
        Ok(p)
    }

    /// 4FA8F0 与 944CEE 在同一工厂安装创建参数，接收端不再读取本机技能列。
    fn spawn(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        packet: StationaryObjectPacket<0>,
        params: Parameters,
        data: Vec<u8>,
        local: bool,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let id = crate::global::projectile::SendCreatePassiveObjectPacket(
            w,             self.definition.clone(),
            packet,
            data,
            now,
            IsMyControlObject(r),
            |o, _| {
                o.start_ancient_trigger(params, now)?;
                o.ancient_view(local);
                Ok(())
            },
        )?;
        self.id = Some(id);
        Ok(())
    }

    /// 72828B、728369 两个阶段只能依次进入。角色的状态包不允许越过创建通知直接登炮。
    pub(in crate::jobs) fn accepts(
        &self,
        r: &CharacterRuntime,
        arguments: &[i32],
        w: &ObjectWorld,
    ) -> bool {
        if r.hp.dead || getGrowType(&r.attributes) != job::gunner::LAUNCHER || GetSkillLevel(&r.skills, SKILL) <= 0 {
            return false;
        }
        match arguments {
            [SUMMON] => {
                self.id.is_none()
                    && matches!(
                        GetState(&r.action),
                        CharacterState::Standing | CharacterState::Running
                    )
            }
            [RIDE] => {
                GetState(&r.action) == state()
                    && self.origin.is_none()
                    && crate::global::object::GetPassiveObjectByState(self.object(w), 4).is_some()
            }
            _ => false,
        }
    }

    /// 715DCA 先停两轴并安装动作。乘炮时记录原坐标，固定类别与 ANI 的霸体分别处理。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        request: ActionEntryRequest,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let &[phase] = request.arguments.as_slice() else {
            anyhow::bail!("invalid Ancient Trigger state")
        };
        ensure!(matches!(phase, SUMMON | RIDE), "invalid Ancient Trigger phase");
        let ride = phase == RIDE;
        ensure!(
            !ride || self.origin.is_none() && self.id.is_some(),
            "missing Ancient Trigger"
        );
        basic::begin_extra(r, 64 + phase as usize, None)?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        r.movement
            .SetStaticSpeedInfo([RateSource::JumpAttack as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        if ride {
            let o = self.object(w).context("missing mount")?;
            let [x, y, z] = o.position();
            self.origin = Some(r.position());
            self.release = None;
            for (axis, v) in r.physics.axes.iter_mut().zip([
                x + if o.motion.right { -62 } else { 62 },
                y,
                z + 50,
            ]) {
                axis.position = v as f32;
            }
            r.action.ZStop(&mut r.physics, &mut r.resources)?;
            r.skill_effects.ungrabbable = true;
        } else {
            self.id = None;
            if IsMyControlObject(r)
                && w.permits_creation(r.network_identity.map(Key::Character), OBJECT.into())
            {
                let [x, y, z] = r.position();
                let pos = [
                    x + if GetDirection(&r.resources) == MovementDirection::Right {
                        -50
                    } else {
                        50
                    },
                    y,
                    z,
                ];
                let params = Self::parameters(r, m)?;
                let [x, y, z] = pos;
                let packet = StationaryObjectPacket {
                    owner: r.network_identity,
                    identity: [u16::MAX; 2],
                    index: OBJECT,
                    parameter: params.damage[0],
                    direction: (GetDirection(&r.resources) == MovementDirection::Right).into(),
                    position: [x.try_into()?, y.try_into()?, z.try_into()?],
                    data: [],
                };
                self.spawn(r, w, packet, params, params.encode(), m.ai.is_none())?;
            }
        }
        basic::finish_motion(r, request)
    }

    /// 70B6E6 失效对象不再控制角色。对象号只在本房间有效。
    fn object<'a>(&self, w: &'a ObjectWorld) -> Option<&'a PassiveObject> {
        let id = self.id?;
        w.instances
            .iter()
            .find(|o| o.id == id && !o.dead && o.definition.index == u32::from(OBJECT))
    }

    /// 72842B 快捷栏与手机轮盘仅在炮体仍处于主炮阶段时提供再次输入。
    pub(in crate::jobs) fn firing(&self, w: &ObjectWorld) -> bool {
        self.origin.is_some() && crate::global::object::GetPassiveObjectByState(self.object(w), 5).is_some()
    }

    /// 72835B…7284F1 动作 64 的结束位不能提前替代炮体通知。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        w: &ObjectWorld,
        map: Option<&crate::world::CNRDMap>,
    ) {
        if GetState(&r.action) == state() {
            if let Some(o) = self.object(w) {
                self.last_camera = o.ancient_camera_x(r.resources.now_ms);
            }
            if let Some(map) = map {
                self.check_exit(r, map);
            }
        }
        if !IsMyControlObject(r)
            || GetState(&r.action) != state()
            || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full
        {
            return;
        }
        match (self.origin, self.object(w)) {
            (None, Some(o)) if o.received_state == Some(SUB_BEAM) => {
                AddSetStatePacketActiveObject(&mut r.queue, state(), vec![RIDE], 0, true);
            }
            (None, None) if ChargeTime::elapsed(&r.resources) >= 3000 => {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    true,
                );
            }
            (Some(_), None) => {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Jump,
                    JumpPhase::Airborne.arguments(JumpMode::Normal, 100),
                    0,
                    true,
                );
            }
            _ => {}
        }
    }

    /// 70CE28 → 4A6770 第七项是搜索上限。落点缓存只适用于未移动的炮位，网络校正后重新搜索。
    pub(in crate::jobs) fn check_exit(
        &mut self,
        r: &CharacterRuntime,
        map: &crate::world::CNRDMap,
    ) {
        let Some(origin) = self.origin else { return };
        let foot = r.collision_footprint();
        if self.release.is_some_and(|(at, _)| at == foot.position) {
            return;
        }
        self.release = if foot.position[2] >= 0
            && IsMovablePosCollisionObject(map, &foot, r.floating_height, &[])
        {
            None
        } else {
            Some((
                foot.position,
                crate::global::motion::MoveToNearMovablePos(map, foot, r.floating_height, origin, 200),
            ))
        };
    }

    /// 6FF8B1 只移动相机，物件、操作者与判交原点保持各自坐标。
    pub(in crate::jobs) fn camera(
        &self,
        r: &CharacterRuntime,
        w: &ObjectWorld,
    ) -> Option<[i32; 3]> {
        let x = self
            .object(w)
            .and_then(|o| o.ancient_camera_x(r.resources.now_ms))
            .or(self.last_camera)?;
        Some([x, GetYPos(r), 0])
    }

    /// 70CDCE 中断、死亡和换房均撤销绑定，已发出的对象经自身 6 退场。
    pub(in crate::jobs) fn leave(&mut self, r: &mut CharacterRuntime, w: &mut ObjectWorld) {
        self.last_camera = None;
        if self.origin.take().is_some() {
            r.skill_effects.ungrabbable = false;
            if let Some((at, pos)) = self.release.take()
                && r.position() == at
            {
                for (axis, v) in r.physics.axes.iter_mut().zip(pos) {
                    axis.position = v as f32;
                }
            }
        }
        if let Some(id) = self.id.take()
            && let Some(o) = w.instances.iter_mut().find(|o| o.id == id)
        {
            o.detach_ancient_trigger();
        }
    }

    /// 15h 核对来源、相对朝向、炮体控制域和唯一性，拒绝跨动作或重复创建。
    pub(in crate::jobs) fn receive(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        body: &[u8],
        seat: u8,
    ) -> Result<bool> {
        let (p, data) = StationaryObjectPacket::decode_stationary_data(body)?;
        if IsMyControlObject(r)
            || r.hp.dead
            || GetState(&r.action) != state()
            || self.id.is_some()
            || p.index != OBJECT
            || p.owner.is_none()
            || p.owner != r.network_identity
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.direction != (GetDirection(&r.resources) == MovementDirection::Right).into()
            || w.instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
        {
            return Ok(false);
        }
        let Ok(params) = Parameters::decode(p.parameter, data) else {
            return Ok(false);
        };
        self.spawn(r, w, p, params, data.to_vec(), false)?;
        Ok(true)
    }
}

impl crate::jobs::player::PlayerCharacter {
    /// 944CEE 物件 22270 的附加区只交给女枪手。
    pub fn receive_ancient_trigger(&mut self, body: &[u8], seat: u8) -> Result<bool> {
        let Some(gun) = &mut self.gunner_actions.at_launcher else {
            return Ok(false);
        };
        gun.receive(&self.runtime, &mut self.objects, body, seat)
    }
    /// 945CFC 先按物件身份匹配；0 负责离场，1 到 3 只更新蓄电。
    pub fn receive_ancient_effect(&mut self, p: SkillEffectPacket<0>) -> Result<bool> {
        if IsMyControlObject(&self.runtime) || p.skill > GAUGE_FULL {
            return Ok(false);
        }
        let Some(o) = self.objects.instances.iter_mut().find(|o| {
            !o.dead
                && o.definition.index == u32::from(OBJECT)
                && o.network_identity() == Some(p.identity)
        }) else {
            return Ok(false);
        };
        o.ancient_effect(p.skill, self.runtime.resources.now_ms)
    }
}
