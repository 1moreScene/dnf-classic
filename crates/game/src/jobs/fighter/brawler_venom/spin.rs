//! 6E38A8、6E231C、64F4E0。连打改变投掷间隔，物件类型与运动随机量仅在控制端抽取。
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetObjectTime, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill};
use super::*;
use crate::{
    character::repeat_input::RepeatInput,
    interval_timer::IntervalTimer,
    passive_object::{AttachedClip, HitGroup, moving},
};
use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket};
use dnf_pvf::particle::ParticleDocument;

type Packet = PassiveObjectPacket<ParticleMovement>;

pub(super) struct Spin {
    definition: Arc<ObjectDefinition>,
    clips: Vec<AttachedClip>,
    movement: Arc<ParticleDocument>,
    pub(super) layer: usize,
    pub(super) pressed: bool,
    pub(super) notice: Option<SkillEffectPacket<2>>,
    repeat: RepeatInput,
    notify: IntervalTimer,
    throwing: IntervalTimer,
    next_period: i32,
    count: i32,
    emitted: i32,
    targets: HitGroup,
    pub(super) finished: Vec<([u16; 2], i32)>,
}

/// 6DEAA0 的持续控制与 6ECF20 的收招眩晕都取来源当前等级。
fn stun(r: &CharacterRuntime, duration: i32) -> AttackActiveStatus {
    AttackActiveStatus {
        status: ActiveStatus::Stun as i32,
        level: i32::from(r.level),
        probability: 100.,
        duration,
        parameters: vec![],
    }
}

impl Spin {
    /// 6F81C4 将前后四层、地面与高画质附层按原顺序登记。21029 另有八套 OBJ 动作。
    pub(super) fn load(
        pvf: &Archive,
        effects: &mut Vec<EffectAnimation>,
        first: usize,
        now: i32,
    ) -> Result<Self> {
        let definition = Arc::new(ObjectDefinition::load(pvf, JUNK_OBJECT.into())?);
        let clips = (0..definition.document.motions.len())
            .map(|i| definition.fighter_motion(pvf, i, 0))
            .collect::<Result<_>>()?;
        let movement =
            moving::load_motion(pvf, "character/fighter/particle/junkspinthrowobject.ptl")?;
        let layer = super::super::strikes::layers(
            pvf,
            effects,
            &[
                "character/fighter/effect/animation/junkspin/back-dodge.ani",
                "character/fighter/effect/animation/junkspin/back-normal.ani",
                "character/fighter/effect/animation/junkspin/front-normal.ani",
                "character/fighter/effect/animation/junkspin/front-dodge.ani",
                "character/fighter/effect/animation/junkspin/ground.ani",
                "character/fighter/effect/animation/junkspin/ground-effect.ani",
            ],
            now,
            first,
        )?;
        for (i, n) in [-2, -1, 2, 3, 1, 1].into_iter().enumerate() {
            let fx = &mut effects[first + layer + i];
            fx.layer = n;
            fx.ground = i == 4;
        }
        Ok(Self {
            definition,
            clips,
            movement,
            layer,
            pressed: false,
            notice: None,
            repeat: Default::default(),
            notify: IntervalTimer::new(200, -1, false, false),
            throwing: IntervalTimer::new(0, -1, false, false),
            count: 0,
            emitted: 0,
            next_period: 0,
            targets: Default::default(),
            finished: vec![],
        })
    }

    /// 6F809A 以收到的次数初始化投掷时钟，角色暂停时连打仍使用角色 +20 时钟。
    pub(super) fn enter(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        entry: &ActionEntryRequest,
    ) -> Result<()> {
        let s = GetSkill(&r.skills, JUNK)
            .filter(|s| s.level > 0)
            .context("unlearned JunkSpin")?;
        let n = GetAttackBonusRate(s, 0, Some(m));
        ensure!(
            entry.arguments.as_slice() == [n] && n > 0,
            "invalid JunkSpin count"
        );
        self.count = n;
        self.emitted = 0;
        self.pressed = false;
        self.repeat.reset(GetObjectTime(r));
        self.notify.resetInstant(0);
        self.next_period = GetIntData(s, 2, Some(m));
        self.throwing = IntervalTimer::new(self.next_period, -1, true, false);
        self.throwing.resetInstant(0);
        self.targets = HitGroup::initial(stun(r, GetIntData(s, 7, Some(m))));
        Ok(())
    }

    /// 6E231C 使用 WORD 速度同时更新主体、装备层和职业附层，保留本轮已过的时间。
    pub(super) fn speed(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        m: &mut SkillModifierChain,
        value: i32,
    ) -> Result<bool> {
        if GetState(&r.action).job::<State>() != Some(State::JunkSpin) {
            return Ok(false);
        }
        let s = &r.skills.skills[&JUNK];
        if !(100..=GetIntData(s, 1, Some(m))).contains(&value) {
            return Ok(false);
        }
        let now = r.resources.now_ms;
        r.resources.motions.change_speed(value as f32, now)?;
        for i in self.layer..self.layer + 6 {
            if let Some(l) = fx.melee_layer_mut(i)
                && l.attached
            {
                l.animation.setSpeedRate(value as f32, now)?;
            }
        }
        self.next_period = GetIntData(s, 2, Some(m)) * 100 / value;
        Ok(true)
    }

    /// 6E39E8 只生成这一帧到期的一次投掷，最后一次结束才请求站立。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        // 6E38B9 在控制权检查之前持续提交 SKL 震屏。
        if let Some(shake) = r.skills.skills[&JUNK].shake_screen(-1) {
            w.outputs.push((
                0,
                r.position(),
                GetDirection(&r.resources) == Direction::Right,
                Command::Shake(shake),
            ));
        }
        if !IsMyControlObject(r) {
            return Ok(());
        }
        let elapsed = r.resources.GetStateTimer();
        if std::mem::take(&mut self.pressed) {
            self.repeat.press(GetObjectTime(r));
        }
        if self.emitted >= self.count {
            next(r, CharacterState::Standing, vec![]);
            return Ok(());
        }
        {
            let s = &r.skills.skills[&JUNK];
            let speed = GetUniformVelocity(
                100.,
                GetIntData(s, 1, Some(m)) as f32,
                self.repeat.integer(GetObjectTime(r), 1000.),
                GetIntData(s, 0, Some(m)) * 1000,
            );
            if r.resources
                .current_motion()
                .is_some_and(|(_, a)| a.speed_percent != speed as f32)
                && self.notify.isOnEvent(elapsed)
                && self.speed(r, fx, m, speed)?
            {
                self.notice = r.network_identity.map(|identity| SkillEffectPacket {
                    identity,
                    skill: JUNK as u8,
                    data: (speed as u16).to_le_bytes(),
                });
            }
        }
        if self.throwing.isOnEvent(elapsed) {
            // 6E39FF 清计时器之后，6E3A04 读取 +3A28 重设下个周期。
            self.throwing.setParameter(self.next_period, -1, true, false);
            let s = &r.skills.skills[&JUNK];
            let [x, y, z, common, rare] = [3, 4, 5, 6, 8].map(|k| GetIntData(s, k, Some(m)));
            ensure!(
                [x, y, z, common, rare].into_iter().all(|n| n > 0),
                "invalid JunkSpin PTL ranges"
            );
            let odds = GetAttackBonusRate(s, 9, Some(m));
            let [px, py, pz] = r.position();
            let mut draw = |n: i32| (r.damage.random_value() % n as u32) as i32;
            let right = draw(2) != 0;
            let mut motion = moving::movement(
                &self.movement,
                [px + if right { 45 } else { -45 }, py, pz + 111],
                right,
            )?;
            motion.first[0][0] += draw(x);
            motion.first[1][0] += if draw(2) != 0 { draw(y) } else { -draw(y) };
            motion.first[2][0] += draw(z);
            let parameter = if draw(100) < odds {
                draw(rare)
            } else {
                rare + draw(common)
            };
            let p = Packet {
                owner: r.network_identity.unwrap_or([u16::MAX, 0]),
                identity: [u16::MAX, 0],
                secondary: [u16::MAX, 0],
                index: JUNK_OBJECT,
                parameter,
                motion,
                data: Vec::new(),
            };
            ensure!(
                self.spawn(r, w, m, p, false)?,
                "invalid local JunkSpin throw"
            );
        }
        Ok(())
    }

    /// 944F0D 只允许控制席修改 PTL 三个首项，核对其余字段并复用本机的运动积分。
    pub(super) fn spawn(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: Packet,
        peer: bool,
    ) -> Result<bool> {
        if GetState(&r.action).job::<State>() != Some(State::JunkSpin)
            || self.emitted >= self.count
            || p.secondary != [u16::MAX, 0]
            || !p.data.is_empty()
            || !w.permits_creation(r.network_identity.map(Key::Character), JUNK_OBJECT.into())
        {
            return Ok(false);
        }
        let s = &r.skills.skills[&JUNK];
        let rare = GetIntData(s, 8, Some(m));
        if !(0..rare + GetIntData(s, 6, Some(m))).contains(&p.parameter) {
            return Ok(false);
        }
        let Some(clip) = self.clips.get(p.parameter as usize) else {
            return Ok(false);
        };
        let [x, y, z] = r.position();
        let mut doc = (*self.movement).clone();
        for i in 0..3 {
            let max = GetIntData(s, i as i32 + 3, Some(m));
            let Some(delta) = p.motion.first[i][0].checked_sub(doc.axes[i].first[0]) else {
                return Ok(false);
            };
            if max <= 0 || delta >= max || delta < if i == 1 { 1 - max } else { 0 } {
                return Ok(false);
            }
            doc.axes[i].first[0] = p.motion.first[i][0];
        }
        let right = p.motion.right;
        if moving::movement(&doc, [x + if right { 45 } else { -45 }, y, z + 111], right)?
            != p.motion
        {
            return Ok(false);
        }
        let damage = GetPower(s, if matches!(p.parameter, 0 | 1) { 3 } else { 6 }, Some(m));
        let now = r.resources.now_ms;
        w.skill_motion(self.definition.clone(), Arc::new(doc), p, now, peer)?;
        let obj = w.instances.last_mut().context("missing JunkSpinObject")?;
        obj.fighter_heading(clip, now)?;
        obj.attack
            .as_mut()
            .context("missing JunkSpin attack")?
            .damage = damage as f32;
        obj.bind_group(&self.targets);
        self.emitted += 1;
        Ok(true)
    }

    /// 6ECD9C 收招时按首次命中的物件选 4/5 或 7/8 列，收招后到达的飞行物不再追加控制。
    pub(super) fn finish(&mut self) {
        self.finished.extend(self.targets.finish());
        self.pressed = false;
        self.count = 0;
    }

    /// 6ECF20、6ED030 按结算时的有效技能取毒伤和等级。
    pub(super) fn final_statuses(
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        index: i32,
    ) -> Option<[AttackActiveStatus; 2]> {
        let s = GetSkill(&r.skills, JUNK)?;
        // 64F438 在编号 0、1 时写入真，6ECE69 的非零分支取 7、8。
        let i = if matches!(index, 0 | 1) { 7 } else { 4 };
        let power = GetPower(s, 2, Some(m));
        Some([
            stun(r, GetIntData(s, 9, Some(m))),
            poison(
                GetLevelData(s, i, s.level, Some(m)) as f32,
                GetLevelData(s, i + 1, s.level, Some(m)),
                GetLevelData(s, 1, s.level, Some(m)),
                poison_damage(r, m, power),
            ),
        ])
    }

    /// 清除本房间尚未消费的通知和失去目标的状态。
    pub(super) fn reset(&mut self) {
        self.finish();
        self.finished.clear();
        self.notice = None;
    }
}
