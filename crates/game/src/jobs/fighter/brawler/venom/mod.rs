//! CNFighter 40、41、45、46。技能输入、主体动作与 OBJ 的独立时钟分开推进。
use crate::jobs::constants::job;
use crate::global::attack::SetCustomDamageType;
use crate::global::motion::SetZVelocity;
use crate::global::object::{GetState, IsMyControlObject, getGrowType};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{FighterState as State, brawler::poison_damage};
use crate::{
    action::{Command, Key},
    attack::AttackActiveStatus,
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        active_status::ActiveStatus,
        movement::MovementDirection as Direction,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::{CharacterRuntime, DefenseEvent},
        runtime_resources::ActionOutput,
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        state::{CharacterState, GravityMode, JumpMode, JumpPhase, PauseKind},
    },
    jobs::{
        basic,
        player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    },
    numeric::truncate_i32,
    passive_object::{EffectClip, ObjectDefinition, ObjectSpawn, ObjectWorld, StationaryCreation},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{SkillEffectPacket, StationaryObjectPacket};
use dnf_pvf::Archive;
use std::sync::Arc;
#[path = "../mine/mod.rs"]
mod mine;
#[path = "../mist/mod.rs"]
mod mist;
#[path = "../spin/mod.rs"]
mod spin;
pub(crate) use mist::Field;
#[cfg(test)]
#[path = "venom_test.rs"]
mod tests;

pub(super) use crate::jobs::constants::fighter::MIST;
pub(super) use crate::jobs::constants::fighter::MINE;
pub(super) use crate::jobs::constants::fighter::JUNK;
pub(crate) const VENOM: u16 = 21028;
pub(crate) const JUNK_OBJECT: u16 = 21029;
pub(crate) const AREA: u16 = 21018;
pub(crate) const BLAST: u16 = 21019;

pub(in crate::jobs) struct Venom {
    mine: mine::Mine,
    spin: spin::Spin,
    mist: mist::Mist,
    finished: std::cell::Cell<Vec<([u16; 2], [AttackActiveStatus; 2])>>,
    pub(in crate::jobs) hidden: std::cell::Cell<bool>,
    quality: usize,
}

/// 4FA3A0 在控制端和接收端使用同一个物件模板。接收方登记真实网络号且不再次发送。
fn stationary<'a>(
    r: &CharacterRuntime,
    w: &'a mut ObjectWorld,
    template: &Arc<ObjectDefinition>,
    packet: StationaryObjectPacket<0>,
    data: Vec<u8>,
    peer: bool,
) -> Result<&'a mut crate::passive_object::PassiveObject> {
    let id = w.stationary_with_binding(
        ObjectSpawn {
            definition: template.clone(),
            master: r.network_identity.map(Key::Character),
            level: packet.parameter,
        },
        packet.position.map(i32::from),
        packet.direction.initial_right(),
        r.resources.now_ms,
        peer.then_some((packet.identity[0], Some(packet.identity[1]))),
    )?;
    let obj = w
        .instances
        .iter_mut()
        .find(|o| o.id == id)
        .context("missing fighter object")?;
    if !peer && packet.owner.is_some() {
        obj.stationary_creation = Some(Box::new(StationaryCreation::Additional(packet, data)));
    }
    Ok(obj)
}

/// 原场景坐标向 WORD 位置字段转换，控制者的网络号由发布器补入。
fn packet(
    r: &CharacterRuntime,
    index: u16,
    parameter: i32,
    position: [i32; 3],
    right: bool,
) -> StationaryObjectPacket<0> {
    StationaryObjectPacket {
        owner: r.network_identity,
        identity: [u16::MAX, 0],
        index,
        parameter,
        position: position.map(|n| n as i16),
        direction: right.into(),
        data: [],
    }
}

/// 将本次命中的概率、等级、持续时间和总量交给公共异常处理器。
fn poison(probability: f32, level: i32, duration: i32, damage: i32) -> AttackActiveStatus {
    AttackActiveStatus {
        status: ActiveStatus::Poison as i32,
        level,
        probability,
        duration,
        parameters: vec![damage],
    }
}

/// 只对拥有控制权的角色请求动作切换，观察席等待 05。
fn next(r: &mut CharacterRuntime, state: CharacterState, args: Vec<i32>) {
    if IsMyControlObject(r) {
        AddSetStatePacketActiveObject(&mut r.queue, state, args, 0, true);
    }
}

impl Venom {
    /// 6F1B1E、6F1C4C、6F801F、6F8056、6F8150 从 CHR 的附加动作表取五套武器共用的主体。
    pub(super) fn load(
        pvf: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut Vec<EffectAnimation>,
        first: usize,
    ) -> Result<Self> {
        let now = r.resources.now_ms;
        for index in [26, 27, 37, 38, 39] {
            r.resources.motions.load_extra(pvf, index, now)?;
        }
        Ok(Self {
            mine: mine::Mine::load(pvf)?,
            spin: spin::Spin::load(pvf, fx, first, now)?,
            mist: mist::Mist::load(pvf, fx, first, now)?,
            quality: 0,
            finished: Default::default(),
            hidden: Default::default(),
        })
    }

    /// 匹配本职业状态，避免同号的其他职业误入。
    pub(super) fn handles(state: CharacterState) -> bool {
        matches!(
            state.job::<State>(),
            Some(
                State::PoisonMist | State::PoisonMistExplosion | State::VenomMine | State::JunkSpin
            )
        )
    }

    /// 6E38F6 的街头风暴连打和 6EC554 的地面毒雾引爆只接受已开启的追加输入。
    pub(super) fn repeating(&self, r: &CharacterRuntime, w: &ObjectWorld, id: i32) -> bool {
        match id {
            JUNK => GetState(&r.action).job::<State>() == Some(State::JunkSpin),
            MIST => matches!(GetState(&r.action), CharacterState::Standing | CharacterState::Running)
                && self.mist.can_detonate(r, w),
            _ => false,
        }
    }

    /// 6EC523 每次输入前核对仍存活的范围对象。重新发动不触发第二次消耗。
    pub(in crate::jobs) fn prepare(&self, r: &mut CharacterRuntime, w: &ObjectWorld) -> Result<()> {
        if !IsMyControlObject(r) {
            return Ok(());
        }
        let allowed = match GetState(&r.action) {
            CharacterState::Standing | CharacterState::Running => self.repeating(r, w, MIST),
            CharacterState::Jump => {
                r.action.jump_phase == JumpPhase::Airborne && r.action.jump_mode == JumpMode::Normal
            }
            _ => return Ok(()),
        };
        if let Some(s) = r.skills.skills.get_mut(&MIST) {
            s.setCommandEnable(allowed, &mut r.checker)?;
        }
        Ok(())
    }

    /// 6E38CD 与 6E38F6 是同一个连打事件的两个来源。
    pub(super) fn press_attack(&mut self, attack: bool) {
        self.spin.pressed = attack;
    }

    /// 6EA6B8、6EA7D0 由控制者锁定次数。6EC4CF 空中发动和 6EC554 地面引爆分开。
    pub(super) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        q: &mut StateRequestQueue,
    ) -> Result<bool> {
        if c.state.job::<State>() == Some(State::JunkSpin) {
            self.spin.pressed |= input.match_skill(JUNK)?.is_some();
            return Ok(false);
        }
        if c.state == CharacterState::Jump {
            return basic::request_skill(
                input,
                q,
                MIST,
                CharacterState::for_job(State::PoisonMist),
                &[],
            );
        }
        if !matches!(c.state, CharacterState::Standing | CharacterState::Running) {
            return Ok(false);
        }
        for (id, state) in [(MINE, State::VenomMine), (JUNK, State::JunkSpin)] {
            if input.match_skill(id)?.is_none() {
                continue;
            }
            let s = &input.skills.skills[&id];
            let m = &mut input.environment.modifier;
            let args = if id == MINE {
                vec![mine::THROW_MINES, GetLevelData(s, 1, s.level, Some(m))]
            } else {
                vec![GetAttackBonusRate(s, 0, Some(m))]
            };
            if basic::request_matched_skill(input, q, id, CharacterState::for_job(state), &args)? {
                return Ok(true);
            }
        }
        Ok(input.match_skill(MIST)?.is_some()
            && AddSetStatePacketActiveObject(
                q,
                CharacterState::for_job(State::PoisonMistExplosion),
                vec![],
                1,
                true,
            ))
    }

    /// 分支分别选用攻击速度或施放速度，主体、装备层与职业层使用同一时钟。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        quality: usize,
    ) -> Result<()> {
        self.quality = quality;
        let (id, motion, rate) = match entry.state.job::<State>() {
            Some(State::VenomMine) => (MINE, self.mine.enter(r, m, &entry)?, 2),
            Some(State::JunkSpin) => {
                self.spin.enter(r, m, &entry)?;
                (JUNK, 39, 2)
            }
            Some(State::PoisonMist | State::PoisonMistExplosion) => {
                (MIST, self.mist.enter(r, m, &entry)?, 4)
            }
            _ => anyhow::bail!("invalid brawler state"),
        };
        basic::begin_extra(r, motion, None)?;
        r.action.current_attack_skill = id;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        r.movement.SetStaticSpeedInfo(
            [rate; 2],
            [1000; 2],
            [1.; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        if motion == 26 {
            SetZVelocity(&mut r.physics, 0.)?;
            r.action
                .SetZAccel(GravityMode::Explicit, 0, &mut r.physics, &mut r.resources)?;
            r.resources.play("FT_POISON_MIST");
        }
        if id == JUNK {
            SetCustomDamageType(&mut r.resources.motions, Some(1), r.resources.now_ms)?;
            r.resources
                .outputs
                .push(ActionOutput::StatusLoop("JS_TYPHOON_LOOP".into(), 24));
        }
        basic::finish_motion(r, entry)?;
        if id == MIST {
            let layer = self.mist.layer + motion - 26;
            fx.attach_melee_range(r, 1., [0; 2], layer..layer + 1)?;
        } else if id == JUNK {
            let layer = self.spin.layer;
            fx.attach_melee_range(r, 1., [0; 2], layer..layer + 5 + usize::from(quality > 1))?;
        }
        Ok(())
    }

    /// 6E2CE8 的阶段分派。范围对象与独立图形不随角色收招停止。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        self.mine.flight(r, w, self.quality)?;
        self.mist.advance_area(r, w, fx, self.quality)?;
        if crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        match GetState(&r.action).job::<State>() {
            Some(State::VenomMine) => self.mine.advance(r, w, m),
            Some(State::JunkSpin) => self.spin.advance(r, w, fx, m),
            Some(State::PoisonMist | State::PoisonMistExplosion) => self.mist.advance(r, w, m),
            _ => Ok(()),
        }
    }

    /// 6ECD31 只有正常返回站立才开受击保护。捶地循环重入时保留尚未爆炸的雷。
    pub(super) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        state: CharacterState,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        match GetState(&r.action).job::<State>() {
            Some(State::VenomMine) if state != GetState(&r.action) => {
                self.mine.clear();
                if state == CharacterState::Standing {
                    r.start_defense_event(
                        DefenseEvent::DisableDamageBox,
                        GetIntData(&r.skills.skills[&MINE], 2, Some(m)),
                    )?;
                }
            }
            Some(State::JunkSpin) => {
                r.resources.outputs.push(ActionOutput::StopSoundGroup(24));
                SetCustomDamageType(&mut r.resources.motions, None, r.resources.now_ms)?;
                self.spin.finish();
                self.finished.set(
                    self.spin
                        .finished
                        .drain(..)
                        .filter_map(|(id, index)| {
                            spin::Spin::final_statuses(r, m, index).map(|slots| (id, slots))
                        })
                        .collect(),
                );
            }
            _ => {}
        }
        Ok(())
    }

    /// 切换房间丢弃仍在旧场景排队的对象、计时器与连按记录。
    pub(in crate::jobs) fn reset(&mut self, r: &mut CharacterRuntime) {
        self.mine.reset();
        self.spin.reset();
        self.mist.reset(r);
        self.finished.set(vec![]);
        self.hidden.set(false);
    }

    /// 944CEE 校验空附加区和毒雾的十八字节参数，不接受来自其他席的对象。
    pub(in crate::jobs) fn receive(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: StationaryObjectPacket<0>,
        data: &[u8],
    ) -> Result<bool> {
        if !p.direction.horizontal()
            || !w.permits_creation(r.network_identity.map(Key::Character), p.index.into())
        {
            return Ok(false);
        }
        match p.index {
            VENOM if data.is_empty() => self.mine.spawn(r, w, m, p, true),
            AREA => self.mist.create(r, w, m, p, Some(data)),
            BLAST => self.mist.blast(r, w, p, data, true, self.quality),
            _ => Ok(false),
        }
    }

    /// 移动物件与定点物件由原 15 的移动标志区分。
    pub(in crate::jobs) fn receive_moving(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: dnf_protocol::peer::PassiveObjectPacket<dnf_protocol::peer::ParticleMovement>,
    ) -> Result<bool> {
        self.spin.spawn(r, w, m, p, true)
    }
}

impl Venom {
    /// 6D9F02 退出 45 之前读取角色朝向及抛雷动作的实际镜头位置。
    pub(super) fn mine_camera(&self, r: &CharacterRuntime) -> [i32; 3] {
        self.mine.camera(r)
    }

    /// 945D8B 核对空正文的施放者，6E2717 决定当前毒雾能否引爆。
    fn receive_mist(
        &mut self, r: &mut CharacterRuntime, world: &mut ObjectWorld, p: SkillEffectPacket<0>,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || Some(p.identity) != r.network_identity
            || p.skill != MIST as u8
        {
            return Ok(false);
        }
        self.mist.detonate(r, world)
    }

    /// 6E231C 只按观察端的当前动作接收连打速度。
    fn receive_speed(
        &mut self, r: &mut CharacterRuntime, effects: &mut PlayerEffects,
        modifier: &mut SkillModifierChain, p: SkillEffectPacket<2>,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || Some(p.identity) != r.network_identity
            || p.skill != JUNK as u8
        {
            return Ok(false);
        }
        self.spin.speed(
            r,
            effects,
            modifier,
            i32::from(u16::from_le_bytes(p.data)),
        )
    }
}

impl PlayerCharacter {
    /// 1A 在本地已执行，通知发布器只取走一次。
    pub(crate) fn take_venom_effects(&mut self) -> Vec<dnf_protocol::nudp::PeerMessage> {
        let Some(f) = self.profession.fighter_mut() else {
            return Vec::new();
        };
        let mut out = vec![];
        if let Some(p) = f.venom.mist.notice.take() {
            out.push(p.message());
        }
        if let Some(p) = f.venom.spin.notice.take() {
            out.push(p.message());
        }
        out
    }

    /// 945D8B 命中角色双标识和技能号才进入 6E2717。
    pub fn receive_poison_mist(&mut self, p: SkillEffectPacket<0>) -> Result<bool> {
        let Some(f) = self.profession.fighter_mut() else {
            return Ok(false);
        };
        f.venom.receive_mist(&mut self.runtime, &mut self.objects, p)
    }

    /// 6E231C 从同席 1A 读取连打速度，观察者不重新采集按键。
    pub fn receive_junk_speed(&mut self, p: SkillEffectPacket<2>) -> Result<bool> {
        let Some(f) = self.profession.fighter_mut() else {
            return Ok(false);
        };
        f.venom.receive_speed(&mut self.runtime, &mut self.effects,
            &mut self.skill_environment.modifier, p)
    }

    /// 653410 只有当前有效范围才能向公共队伍表报告。
    pub(crate) fn mist_field(&self) -> Option<&Field> {
        self.profession.fighter()?
            .venom
            .mist
            .field(self.runtime.resources.now_ms)
    }

    /// 6D8D50 对同队职业为街霸的目标设置或移除伪装。
    pub(crate) fn set_mist_hidden(&self, on: bool) {
        if let Some(f) = self.profession.fighter() {
            f.venom
                .hidden
                .set(on && getGrowType(&self.runtime.attributes) == job::fighter::BRAWLER);
        }
    }

    /// 公共伪装消费者按同样的三个有效角色状态决定透明度与装备层。
    pub(crate) fn mist_hidden(&self) -> bool {
        self.profession.fighter().is_some_and(|f| f.venom.hidden.get())
    }

    /// 由本席控制的目标消费本帧范围请求，远程玩家引用只读，不能复用上一帧的目标。
    pub(crate) fn take_mist_pulse(&self) -> Option<Field> {
        self.profession.fighter()?.venom.mist.pulse.take()
    }

    /// 6ECD9C 一次性提取已经锁定物件种类的目标与收招状态。
    pub(crate) fn take_spin_targets(&self) -> Vec<([u16; 2], [AttackActiveStatus; 2])> {
        self.profession.fighter()
            .map(|f| f.venom.finished.take())
            .unwrap_or_default()
    }
}
