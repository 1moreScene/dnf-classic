//! 6F5883、6E5824、6E8FD9，武神强踢的踩地、蓄力与终结踢共用角色第 61 号状态。
use dnf_pvf::equipment::change_status as stat;
use crate::global::skill::GetSkillLevel;
use crate::character::movement_control::RateSource;
use crate::global::animation::GetCurrentFrameIndex;
use crate::global::attack::SetCurrentAttackPower;
use crate::global::effects::SetShake;
use crate::global::input::IsEnterCommand;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetObjectTime, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetPower, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::FighterState;
use crate::{
    action::{Command, Key},
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryEnvironment, ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        charge::ChargeTime,
        equipment_effects::{AuraActor, AuraChanges, CNRDAuraModule},
        motion_player::AttackSelection,
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        pull::{PullActor, PullField},
        repeat_input::RepeatInput,
        runtime::CharacterRuntime,
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        state::{CharacterState, PauseKind},
    },
    interval_timer::IntervalTimer,
    jobs::{
        basic,
        player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    },
    passive_object::{ObjectDefinition, ObjectSpawn, ObjectWorld, StationaryCreation},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{SkillEffectPacket, StationaryObjectPacket};
use dnf_pvf::{
    Archive,
    equipment::ItemAura,
};
use std::sync::Arc;

#[cfg(test)]
#[path = "strongest_test.rs"]
mod tests;
mod visual;

crate::character::state::numeric_substate!(KickStage, Stamp, {
    Stamp = 0,
    Charge = 1,
    Kick = 2
});

pub(in crate::jobs) const STAMP: u16 = 21022;
pub(super) use crate::jobs::constants::fighter::STRONGEST_LOW_KICK as SKILL;

struct Charge {
    limit: i32,
    ready: bool,
    pressed: bool,
    repeat: RepeatInput,
    sample: IntervalTimer,
    pull: PullField,
    slow: CNRDAuraModule,
    rates: [f32; 3],
}

pub(in crate::jobs) struct StrongestLowKick {
    attack: u32,
    attack_key: usize,
    offset: i32,
    radius: i32,
    stamp: Arc<ObjectDefinition>,
    stamped: bool,
    received: bool,
    stage: Option<KickStage>,
    charge: Option<Box<Charge>>,
    visual: visual::Layers,
    contacted: bool,
    pending: bool,
    speeds: Vec<SkillEffectPacket<2>>,
}

impl StrongestLowKick {
    /// 6F5883、6F5BB8 的 CHR 槽和 9292F0 从 fighter.sd 取的吸附中心偏移。
    pub(super) fn load(
        pvf: &Archive,
        r: &mut CharacterRuntime,
        effects: &mut Vec<EffectAnimation>,
        first: usize,
    ) -> Result<Self> {
        for i in 28..=30 {
            r.resources.motions.load_extra(pvf, i, r.resources.now_ms)?;
        }
        let sd = dnf_pvf::sd::Document::parse(&pvf.read("data/skill/fighter.sd")?)?;
        Ok(Self {
            attack: r
                .resources
                .load_attack(pvf, AttackSelection::Extra(20))?
                .context("missing StrongestLowKick ATK")?,
            attack_key: r.bindings.attack,
            offset: sd.int("slk x offset")?,
            radius: 0,
            stamp: Arc::new(ObjectDefinition::load(pvf, STAMP.into())?),
            stamped: false,
            received: false,
            stage: None,
            charge: None,
            visual: visual::Layers::load(pvf, effects, r.resources.now_ms, first)?,
            contacted: false,
            pending: false,
            speeds: vec![],
        })
    }

    /// 角色状态号与其他职业独立。
    pub(super) fn handles(state: CharacterState) -> bool {
        state.job::<FighterState>() == Some(FighterState::StrongestLowKick)
    }

    /// 6DCC9A 开放攻击和技能再次匹配，6E91D7 的单键出脚只在主体达到第六帧后开放。
    pub(in crate::jobs) fn prepare(&self, r: &mut CharacterRuntime) -> Result<()> {
        if !IsMyControlObject(r) || !Self::handles(GetState(&r.action)) || self.charge.is_none() {
            return Ok(());
        }
        r.checker.commands[r.bindings.attack].enabled = true;
        r.checker.commands[r.bindings.skill].enabled = r
            .resources
            .motions
            .motion_snapshot()
            .is_some_and(|f| GetCurrentFrameIndex(&f) >= 6);
        if let Some(s) = r.skills.skills.get_mut(&SKILL) {
            s.setCommandEnable(true, &mut r.checker)?;
        }
        Ok(())
    }

    /// 6E9109 短路检查攻击键和 56B360，追加输入不再次调用技能扣费。
    pub(super) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        q: &mut StateRequestQueue,
    ) -> Result<bool> {
        if matches!(c.state, CharacterState::Standing | CharacterState::Running) {
            return basic::request_skill(
                input,
                q,
                SKILL,
                CharacterState::for_job(FighterState::StrongestLowKick),
                &[KickStage::Stamp.native_code()],
            );
        }
        if Self::handles(c.state)
            && let Some(ch) = &mut self.charge
        {
            ch.pressed = IsEnterCommand(&input.checker.commands[self.attack_key])
                || input.match_skill(SKILL)?.is_some();
        }
        Ok(false)
    }

    /// 6F59D2 在起手保存直径的一半。两种半径、速度和减速修正分别取各自的列。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        req: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        quality: usize,
    ) -> Result<()> {
        let &[raw] = req.arguments.as_slice() else {
            anyhow::bail!("invalid StrongestLowKick arguments")
        };
        let stage = KickStage::from_native(raw);
        ensure!(!matches!(stage, KickStage::Unrecognized(_)), "invalid StrongestLowKick arguments");
        ensure!(
            GetSkillLevel(&r.skills, SKILL) > 0,
            "StrongestLowKick not learned"
        );
        basic::begin_extra(r, 28 + raw as usize, (stage == KickStage::Kick).then_some(self.attack))?;
        r.action.current_attack_skill = SKILL;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .SetStaticSpeedInfo([RateSource::JumpAttack as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        let s = &r.skills.skills[&SKILL];
        if stage == KickStage::Stamp || self.stage.is_none() {
            self.radius = GetLevelData(s, 1, s.level, Some(m)) / 2;
            self.stamped = false;
            self.received = false;
        }
        self.stage = Some(stage);
        if stage == KickStage::Charge {
            let mut repeat = RepeatInput::default();
            repeat.reset(GetObjectTime(r));
            let change = crate::global::status::CreateChangeStatus(
                stat::ATTACK_SPEED,
                true,
                GetLevelData(s, 4, s.level, Some(m)) as f32 * -0.1,
            );
            let slow = CNRDAuraModule::new(
                ItemAura {
                    radius: GetIntData(s, 4, Some(m)) / 2,
                    change,
                },
                None,
                None,
            );
            self.charge = Some(Box::new(Charge {
                limit: GetIntData(s, 0, Some(m)),
                ready: false,
                pressed: false,
                repeat,
                sample: IntervalTimer::new(500, -1, true, false),
                pull: crate::global::motion::AttractToMe(
                    self.radius,
                    [2, 3].map(|i| GetLevelData(s, i, s.level, Some(m))),
                    GetIntData(s, 3, Some(m)),
                ),
                slow,
                rates: [5, 6, 7].map(|i| GetIntData(s, i, Some(m)) as f32 * 0.01),
            }));
        } else if stage == KickStage::Kick {
            self.contacted = false;
            self.pending = false;
            SetCurrentAttackPower(
                &mut r.resources.motions.attack,
                GetPower(s, 0, Some(m)) as f32,
            );
        }
        basic::finish_motion(r, req)?;
        // 6DA070 在状态 61 的三个阶段均先于 4BC280 拒绝抓取。
        r.skill_effects.ungrabbable = true;
        self.visual.enter(r, fx, stage, quality)?;
        self.prepare(r)
    }

    /// 6EDB04 换段时撤掉牵引、光环、循环音与蓄力层，离开状态才撤掉踩地附层。
    pub(super) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        next: CharacterState,
    ) -> Result<()> {
        if self.charge.take().is_some() {
            r.resources.stop_sound_group(26);
        }
        if !Self::handles(next) {
            r.skill_effects.ungrabbable = false;
            self.stage = None;
            self.pending = false;
            self.visual.detach(fx)?;
        }
        Ok(())
    }

    /// 6E588A、4FA8F0 在角色原点向前偏移，传给 21022 的参数为范围半径。
    fn packet(&self, r: &CharacterRuntime) -> StationaryObjectPacket<0> {
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let [x, y, z] = r.position();
        StationaryObjectPacket {
            identity: [u16::MAX, 0],
            index: STAMP,
            owner: r.network_identity,
            position: [x + if right { self.offset } else { -self.offset }, y + 1, z]
                .map(|v| v as i16),
            direction: right.into(),
            parameter: self.radius,
            data: [],
        }
    }

    /// 切房或完整注销时清除未发通知，不能把上一房间的连按速度带入新场景。
    pub(in crate::jobs) fn reset(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        self.speeds.clear();
        if self.stage.is_some() {
            self.leave(r, fx, CharacterState::Standing)?;
        }
        Ok(())
    }

    /// 4FA8F0 的定点 15h 仅在控制端排队，接收端用消息身份绑定同一个原生工厂。
    fn spawn(
        &self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<0>,
    ) -> Result<()> {
        let binding = (!IsMyControlObject(r)).then_some((p.identity[0], Some(p.identity[1])));
        let id = w.stationary_with_binding(
            ObjectSpawn {
                definition: self.stamp.clone(),
                master: p.owner.map(Key::Character),
                level: p.parameter,
            },
            p.position.map(i32::from),
            p.direction.initial_right(),
            r.resources.now_ms,
            binding,
        )?;
        if IsMyControlObject(r) && p.owner.is_some() {
            let obj = w
                .instances
                .iter_mut()
                .find(|o| o.id == id)
                .context("missing CNStrongestLowKickSub")?;
            obj.stationary_creation = Some(Box::new(StationaryCreation::Empty(p, [u16::MAX, 0])));
        }
        Ok(())
    }

    /// 已跨帧进入蓄力时仍可接收起手物件，同一脚在对象自然结束后也不能重复创建。
    pub(in crate::jobs) fn receive_stamp(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<0>,
    ) -> Result<bool> {
        let expected = self.packet(r);
        if IsMyControlObject(r)
            || r.hp.dead
            || self.received
            || !matches!(self.stage, Some(KickStage::Stamp | KickStage::Charge))
            || !Self::handles(GetState(&r.action))
            || p.direction != expected.direction
            || p.position != expected.position
            || p.parameter != expected.parameter
            || !w.permits_creation(p.owner.map(Key::Character), STAMP.into())
        {
            return Ok(false);
        }
        self.spawn(r, w, p)?;
        self.received = true;
        Ok(true)
    }

    /// 6E2251、6D9070 更新现有计时器的周期和吸附速度，保留对象位移的小数余量。
    fn apply_speed(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        speed: i32,
    ) -> Result<()> {
        let ch = self
            .charge
            .as_mut()
            .context("StrongestLowKick speed outside charge")?;
        let mult = (f64::from(speed) * f64::from(0.01_f32)) as f32;
        r.movement.SetStaticSpeedInfo([RateSource::JumpAttack as i32; 2],
            [1000; 2],
            [mult; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        let s = &r.skills.skills[&SKILL];
        ch.pull.speed = [2, 3].map(|i| GetLevelData(s, i, s.level, Some(m)) * speed / 100);
        self.visual.speed(speed);
        Ok(())
    }

    /// 6E9147 每 500 毫秒从最近一秒输入插值，6E91C9 只允许单键或状态时间上限触发终结。
    fn sample(&mut self, r: &mut CharacterRuntime, m: &mut SkillModifierChain) -> Result<()> {
        let ch = self
            .charge
            .as_mut()
            .context("missing StrongestLowKick charge")?;
        let now = GetObjectTime(r);
        if std::mem::take(&mut ch.pressed) {
            ch.repeat.press(now);
        }
        if ch.ready
            && (IsEnterCommand(&r.checker.commands[r.bindings.skill])
                || ChargeTime::elapsed(&r.resources) >= ch.limit)
        {
            AddSetStatePacketActiveObject(&mut r.queue, GetState(&r.action), vec![KickStage::Kick.native_code()], 1, true);
        }
        if ch.sample.isOnEvent(now) {
            let rate = ch.repeat.integer(now, 1000.);
            let s = &r.skills.skills[&SKILL];
            let max = GetIntData(s, 1, Some(m)).wrapping_mul(1000);
            let speed = GetUniformVelocity(100., GetIntData(s, 2, Some(m)) as f32, rate, max);
            self.apply_speed(r, m, speed)?;
            if let Some(identity) = r.network_identity {
                self.speeds.push(SkillEffectPacket {
                    identity,
                    skill: SKILL as u8,
                    data: u16::try_from(speed)?.to_le_bytes(),
                });
            }
        }
        Ok(())
    }

    /// 6E5824、6E5986 所有端均播放到帧附层，只有控制端能够派生定点物件和下一阶段。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        if !Self::handles(GetState(&r.action))
            || r.hp.dead
            || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full
        {
            return Ok(());
        }
        let Some(frame) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        match self.stage {
            Some(KickStage::Stamp) => {
                if GetCurrentFrameIndex(&frame) >= 3 && !self.stamped {
                    if IsMyControlObject(r)
                        && w.permits_creation(r.network_identity.map(Key::Character), STAMP.into())
                    {
                        self.spawn(r, w, self.packet(r))?;
                    }
                    w.outputs.push((
                        0,
                        r.position(),
                        GetDirection(&r.resources) == MovementDirection::Right,
                        Command::Shake([3, 100]),
                    ));
                    self.visual.stamp(r, fx)?;
                    self.stamped = true;
                }
                if frame.finished && IsMyControlObject(r) {
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        GetState(&r.action),
                        vec![KickStage::Charge.native_code()],
                        0,
                        true,
                    );
                }
            }
            Some(KickStage::Charge) => {
                let ch = self
                    .charge
                    .as_mut()
                    .context("missing StrongestLowKick charge")?;
                if GetCurrentFrameIndex(&frame) >= 6 && !ch.ready {
                    self.visual.ready(r, fx)?;
                    ch.ready = true;
                }
                if ch.ready {
                    self.visual.emit(r, fx, self.radius, self.offset)?;
                }
                if IsMyControlObject(r) {
                    self.sample(r, m)?;
                }
            }
            Some(KickStage::Kick) if frame.finished && IsMyControlObject(r) => {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    true,
                );
            }
            _ => {}
        }
        self.visual.sync_speed(r, fx)
    }

    /// 5AC0F0 牵引中心随面向移动，中心高度和纵深不使用踩地 OBJ 的排序偏移。
    pub(in crate::jobs) fn pull(
        &mut self,
        now: i32,
        r: &CharacterRuntime,
        actors: &[PullActor],
        out: &mut Vec<([u16; 2], [i32; 2])>,
    ) {
        if let Some(ch) = &mut self.charge
            && !r.hp.dead
            && Self::handles(GetState(&r.action))
            && let Some(a) = actors
                .iter()
                .find(|a| Some(a.point.identity) == r.network_identity)
        {
            let mut center = a.point;
            center.position[0] += if GetDirection(&r.resources) == MovementDirection::Right {
                self.offset
            } else {
                -self.offset
            };
            ch.pull.advance(now, center, actors, out);
        }
    }

    /// 577E00 的减速以角色为中心，5C9A10 以怪物类别和霸体状态修正同种光环的取值。
    pub(in crate::jobs) fn scan(
        &mut self,
        r:&CharacterRuntime,
        now: i32,
        owner: AuraActor,
        actors: &[AuraActor],
        changes: &mut AuraChanges,
    ) {
        if !self.charging(r) {return;}
        let Some(ch) = &mut self.charge else { return };
        ch.slow.scan_relation(now, owner, actors, 250, true);
        for &id in &ch.slow.members {
            let mut change = ch.slow.aura.change.clone();
            if let Some(&(target, armor)) = changes.targets.get(&id) {
                change.value *= target.slow_rate(armor, ch.rates);
            }
            changes.insert_single(id, 0x3f, change, |old, new| new.abs() >= old.abs());
        }
    }

    /// 6DF8E5 只记录第一下有效命中，接触交集由同一攻击回调的下一步提供。
    pub(super) fn hit(
        &mut self,
        _r: &mut CharacterRuntime,
        _fx: &mut PlayerEffects,
        stuck: bool,
        _w: &mut ObjectWorld,
    ) -> Result<()> {
        if self.stage == Some(KickStage::Kick) && !stuck && !self.contacted {
            self.pending = true;
            self.contacted = true;
        }
        Ok(())
    }

    /// 6DF919 读取真实接触点。6DF9F0 只为本机角色移动镜头，独立于背板的可视范围。
    pub(in crate::jobs) fn contact(
        &mut self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        bounds: crate::collision::CollisionBox,
        player: bool,
    ) -> Result<()> {
        if !std::mem::take(&mut self.pending) {
            return Ok(());
        }
        // 6DF91E..6DF95A 直接读三项浮点起点，不调用 4FF050 去加半宽。
        let origin = bounds
            .origin
            .map(|v| crate::numeric::truncate_i32(f64::from(v)));
        if let Some(shake) = r.skills.skills[&SKILL].shake_screen(-1) {
            SetShake(w, origin, shake);
        }
        self.visual.impact(r, fx, origin)?;
        if IsMyControlObject(r) && player {
            let [x, y, z] = r.position();
            let middle =
                crate::numeric::truncate_i32((f64::from(x) + f64::from(bounds.origin[0])) * 0.5);
            fx.zoom(
                r.resources.now_ms,
                1.5,
                100,
                600,
                [middle, y, z + 60],
                [true; 3],
            );
        }
        Ok(())
    }
}

impl PlayerCharacter {
    /// 6F5A38 开始登记牵引，6EDB04 换段时立即释放。
    pub fn charging_strongest(&self) -> bool {
        self.profession.fighter().is_some_and(|f| f.strongest.charging(&self.runtime))
    }

    /// 5C37C0 本地先应用速度，发送侧只提取一次。
    pub(crate) fn take_strongest_speeds(&mut self) -> Vec<SkillEffectPacket<2>> {
        self.profession.fighter_mut()
            .map(|f| std::mem::take(&mut f.strongest.speeds))
            .unwrap_or_default()
    }

    /// 6E2251 的两字节速度不重置主体和命中记录，不能借此进入新状态。
    pub fn receive_strongest_speed(&mut self, p: SkillEffectPacket<2>) -> Result<bool> {
        let Some(f) = self.profession.fighter_mut() else { return Ok(false) };
        f.strongest.receive_speed(&mut self.runtime, &mut self.skill_environment.modifier,
            &mut self.effects, p)
    }
}

impl StrongestLowKick {
    /// 6F5A38 仅当前阶段允许牵引和连按，死亡与换段立即取消。
    pub(in crate::jobs) fn charging(&self, r: &CharacterRuntime) -> bool {
        !r.hp.dead && Self::handles(GetState(&r.action)) && self.charge.is_some()
    }

    /// 6E2251 速度仅更新已开始的动作，不能重启出手或创建命中记录。
    fn receive_speed(
        &mut self, r: &mut CharacterRuntime, m: &mut SkillModifierChain, effects: &mut PlayerEffects,
        p: SkillEffectPacket<2>,
    ) -> Result<bool> {
        if IsMyControlObject(r) || Some(p.identity) != r.network_identity
            || p.skill != SKILL as u8 || !self.charging(r) {
            return Ok(false);
        }
        let speed = i32::from(u16::from_le_bytes(p.data));
        let Some(skill) = GetSkill(&r.skills, SKILL) else { return Ok(false) };
        if speed < 100 || speed > GetIntData(skill, 2, Some(m)) {
            return Ok(false);
        }
        self.apply_speed(r, m, speed)?;
        self.visual.sync_speed(r, effects)?;
        Ok(true)
    }
}
