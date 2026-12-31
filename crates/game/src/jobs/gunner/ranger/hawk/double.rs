//! 角色 41 [0,左右,上下] 投掷和 41 [1] 接枪。动作与飞行实例的寿命相互独立。
use crate::jobs::constants::job;
use crate::character::movement_control::RateSource;
use crate::global::animation::GetCurrentFrameIndex;
use crate::global::motion::GetOppositeDirection;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::{
    character::runtime_resources::CharacterResources,
    passive_object::{ObjectDefinition, ObjectWorld, PassiveObject},
    skill::CNRDSkill,
};
use dnf_protocol::peer::StationaryObjectPacket;
use std::sync::Arc;
pub(in crate::jobs::gunner) use crate::jobs::constants::gunner::DOUBLE_GUNHAWK as SKILL;
/// 41 的首项区分投掷与接枪；投掷轮次另作 SKL 列偏移。
const THROW: i32 = 0;
const CATCH: i32 = 1;
const FIRST_THROW: i32 = 0;

pub(in crate::jobs) const INDEX: u16 = PassiveObject::DOUBLE_GUNHAWK;

pub(in crate::jobs) struct DoubleGunhawk {
    definition: Arc<ObjectDefinition>,
    catch: EffectClip,
    first: usize,
    stage: i32,
    facing: MovementDirection,
    angle: i32,
    pending: bool,
    catching: bool,
    received: [bool; 2],
}

/// 71FCB1…71FDF4 两份附加区。按原位置写入有符号角、八个无符号 WORD。
fn data(
    s: &CNRDSkill,
    m: &mut SkillModifierChain,
    n: u8,
    stage: i32,
    angle: i32,
) -> Result<[u8; 20]> {
    let mut read = |i| GetIntData(s, i, Some(m));
    let offset = read(5 + stage) / 2;
    let yaw = if n == 0 {
        angle - offset
    } else {
        angle + offset
    };
    let mut bytes = [0; 20];
    bytes[..2].copy_from_slice(&[n, stage as u8]);
    bytes[2..4].copy_from_slice(&i16::try_from(yaw)?.to_le_bytes());
    let values = [
        read(0),
        read(14 + stage),
        read(1),
        read(2) / 2,
        read(3) / 2,
        read(8 + stage),
        read(11 + stage),
        read(19),
    ];
    for (dest, value) in bytes[4..].chunks_exact_mut(2).zip(values) {
        dest.copy_from_slice(&u16::try_from(value)?.to_le_bytes());
    }
    Ok(bytes)
}

/// 7263B3 对应 41，独立于 51 技能编号。
pub(in crate::jobs) fn state() -> CharacterState {
    CharacterState::for_job(GunnerState::DoubleGunhawk)
}

/// 72630A 首次使用与后续匹配共享技能命令，同状态内不再次扣除消耗。
pub(super) fn enable(
    s: &SkillAvailabilityState,
    a: &mut impl SkillAvailabilityAccess,
) -> Result<()> {
    let ground = matches!(s.state, CharacterState::Standing | CharacterState::Running);
    a.set_optional_skill_enabled(SKILL, ground)
}

impl DoubleGunhawk {
    /// 7133CB、71361A、662800 主体与被动对象分别载入角色、物件模板。
    pub(in crate::jobs) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        layers: &mut Vec<EffectAnimation>,
    ) -> Result<Self> {
        let res = &mut r.resources;
        for motion in [51, 52] {
            res.motions.load_extra(a, motion, res.now_ms)?;
        }
        let first = layers.len();
        let gun = "character/gunner/effect/animation/doublegunhawk/gun.ani";
        for (layer, path) in [
            (1, gun),
            (-1, gun),
            (
                1,
                "character/gunner/effect/animation/doublegunhawk/throw.ani",
            ),
        ] {
            layers.push(EffectAnimation::cached(a, path, layer, res.now_ms)?);
        }
        Ok(Self {
            definition: Arc::new(ObjectDefinition::load(a, INDEX.into())?),
            catch: EffectClip::load(
                a,
                "character/gunner/effect/animation/doublegunhawk/catch.ani",
            )?,
            first,
            stage: FIRST_THROW,
            facing: MovementDirection::Stopped,
            angle: 0,
            pending: false,
            catching: false,
            received: [false; 2],
        })
    }

    /// 726417…7264F8 在接枪动作的第 2 帧就检查续投，先于本帧按键仲裁刷新。
    pub(in crate::jobs) fn prepare_commands(&self, r: &mut CharacterRuntime) -> Result<()> {
        use crate::character::skill_availability::BasicCommand;
        if self.catching
            && GetState(&r.action) == state()
            && crate::global::state::GetPauseType(&r.movement) != PauseKind::Full
        {
            r.set_follow_up_commands(SKILL, 2, &[BasicCommand::Attack])?;
        }
        Ok(())
    }

    /// 726417…7264F8 只在接枪末帧响应攻击或技能键。技能按键匹配方向优先。
    pub(in crate::jobs) fn process(
        &self,
        c: &CommonActionControl,
        input: &mut impl PlayerSkillInput,
        q: &mut StateRequestQueue,
        res: &CharacterResources,
        attack: bool,
    ) -> Result<bool> {
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        let y = res.input_directions[1] as i32;
        if matches!(c.state, CharacterState::Standing | CharacterState::Running) {
            return basic::request_skill(
                input,
                q,
                SKILL,
                state(),
                &[THROW, GetDirection(res) as i32, y],
            );
        }
        if c.state != state() || !self.catching || self.stage >= PassiveObject::LAST_GUNHAWK_THROW || c.animation_frame < 2 {
            return Ok(false);
        }
        let direction = match input.match_skill(SKILL)? {
            Some(d) => d,
            None if attack => res.input_directions[0],
            None => return Ok(false),
        };
        let face = if direction == MovementDirection::Stopped {
            GetDirection(res)
        } else {
            direction
        };
        Ok(AddSetStatePacketActiveObject(
            q,
            state(),
            vec![THROW, face as i32, y],
            1,
            true,
        ))
    }

    /// 6FFAC0 普攻的 +3414 只允许 −1 和 11。
    fn catchable(r: &CharacterRuntime, gun: &super::super::Gunner) -> bool {
        matches!(
            GetState(&r.action),
            CharacterState::Standing | CharacterState::Running | CharacterState::Knockback
        ) || (GetState(&r.action) == CharacterState::NormalAttack && gun.can_catch_gunhawk())
    }

    /// 状态包与角色来源匹配。枪体距离由控制席判定，接收端允许动画时钟相差一个网络周期。
    pub(in crate::jobs) fn accepts(
        &self,
        r: &CharacterRuntime,
        gun: &super::super::Gunner,
        req: &StateRequest,
    ) -> bool {
        if GetSkillLevel(&r.skills, SKILL) <= 0 {
            return false;
        }
        match req.arguments.as_slice() {
            [THROW, 0 | 1, 2..=4] => {
                matches!(
                    GetState(&r.action),
                    CharacterState::Standing | CharacterState::Running
                ) || GetState(&r.action) == state() && self.catching && self.stage < PassiveObject::LAST_GUNHAWK_THROW
            }
            [CATCH] => {
                self.stage < PassiveObject::LAST_GUNHAWK_THROW && self.received.into_iter().any(|b| b) && Self::catchable(r, gun)
            }
            _ => false,
        }
    }

    /// 713271、713572 分别设置拔枪时钟、接枪反冲及独立图形。两枚枪回程时只切一次角色状态。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
        e: &mut PlayerEffects,
        gun: &super::super::Gunner,
        w: &mut ObjectWorld,
        quality: usize,
    ) -> Result<()> {
        let rethrow = GetState(&r.action) == state();
        self.catching = entry.arguments == [CATCH];
        basic::begin_extra(r, if self.catching { 52 } else { 51 }, None)?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        let s = GetSkill(&r.skills, SKILL).context("missing DoubleGunhawk")?;
        let rate;
        let x;
        if self.catching {
            self.received = [false; 2];
            crate::global::motion::SetCurrentDirection(self.facing, &r.movement, &mut r.resources.facing);
            let speed = GetIntData(s, 17, Some(m));
            let acceleration = GetIntData(s, 18, Some(m));
            basic::decelerate(r, 0, speed, acceleration)?;
            x = GetOppositeDirection(self.facing);
            rate = 1000;
            if IsMyControlObject(r) {
                for o in w.instances.iter_mut().filter(|o| o.caught_gunhawk()) {
                    o.destroy()?;
                }
            }
        } else {
            self.stage = if rethrow { self.stage + 1 } else { FIRST_THROW };
            self.facing = if entry.arguments[1] == 1 {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
            crate::global::motion::SetCurrentDirection(self.facing, &r.movement, &mut r.resources.facing);
            self.angle = match entry.arguments[2] {
                2 => -GetIntData(s, 4, Some(m)),
                3 => GetIntData(s, 4, Some(m)),
                _ => 0,
            };
            self.pending = IsMyControlObject(r);
            self.received = [false; 2];
            x = MovementDirection::Stopped;
            rate = gun.draw_rate(r);
        }
        basic::directions(r, [x, MovementDirection::Stopped])?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Fixed as i32; 2], [rate; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::finish_motion(r, entry)?;
        // 713520、713640 共用 DD4AA8 与 DD47A0。7134D3 与 71369A 的附层、独立对象纵轴相反。
        let (hands, throw, voices) = if m.job == job::AT_GUNNER {
            ([[7, -70], [-25, -93]], [-10, 22], ["FG_DGUNHAWK_FIRST", "FG_DGUNHAWK_SEC", "FG_DGUNHAWK_THIRD"])
        } else {
            ([[-13, -108], [-37, -119]], [0; 2], ["GN_DGUNHAWK_FIRST", "GN_DGUNHAWK_SEC", "GN_DGUNHAWK_THIRD"])
        };
        for (i, offset) in hands.into_iter().enumerate() {
            let k = self.first + i;
            PlayerEffects::start(&mut e.animations[k..=k], r, 1., 0, offset)?;
        }
        if self.catching {
            if quality > 0 {
                let [x, y, z] = r.position();
                let dx = if self.facing == MovementDirection::Left { -throw[0] } else { throw[0] };
                graphic(
                    w,
                    &self.catch,
                    [x + dx, y, z - throw[1]],
                    self.facing == MovementDirection::Left,
                    0.,
                    r.resources.now_ms,
                )?;
            }
            r.resources.play("GUNHAWK_GUN");
        } else {
            if quality > 0 {
                let k = self.first + 2;
                PlayerEffects::start(&mut e.animations[k..=k], r, 1., 0, throw)?;
            }
            r.resources.play(voices[self.stage as usize]);
        }
        Ok(())
    }

    /// 4FA3A0 定点创建，速度与加速度由派生对象读取附加区之后自行设置。
    fn spawn(
        &self,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<0>,
        bytes: [u8; 20],
        now: i32,
        quality: usize,
        send: bool,
    ) -> Result<()> {
        let bonus = p.parameter;
        crate::global::projectile::SendCreatePassiveObjectPacket(
            w,             self.definition.clone(), p, bytes.to_vec(), now, send,
            |o, data| o.start_gunhawk(data.try_into().context("invalid DoubleGunhawk data")?, bonus, quality, now),
        )?;
        Ok(())
    }

    /// 94500B 复查来源、枪序号、轮次与相应 SKL 输入。创建身份由共享接收入口核对。
    pub(in crate::jobs) fn receive<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<N>,
        now: i32,
        quality: usize,
    ) -> Result<bool> {
        if N != 20
            || IsMyControlObject(r)
            || GetState(&r.action) != state()
            || self.catching
            || p.owner.is_none()
            || p.owner != r.network_identity
            || p.data[0] > 1
            || self.received[p.data[0] as usize]
            || p.direction != (self.facing == MovementDirection::Right).into()
        {
            return Ok(false);
        }
        let n = p.data[0];
        let s = &r.skills.skills[&SKILL];
        let bytes = data(s, m, n, self.stage, self.angle)?;
        if bytes.as_slice() != p.data
            || GetAttackBonusRate(s, self.stage, Some(m)) - 100 != p.parameter
        {
            return Ok(false);
        }
        let packet = StationaryObjectPacket {
            index: p.index,
            identity: p.identity,
            owner: p.owner,
            parameter: p.parameter,
            position: p.position,
            direction: p.direction,
            data: [],
        };
        self.spawn(w, packet, bytes, now, quality, false)?;
        self.received[n as usize] = true;
        Ok(true)
    }

    /// 71FC4F 投掷的第 1 帧才取当前等级和装备。662D13 接枪资格在角色切回普通状态后仍可检查。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        gun: &super::super::Gunner,
        quality: usize,
    ) -> Result<()> {
        if crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        if GetState(&r.action) != state() {
            if IsMyControlObject(r)
                && self.stage < PassiveObject::LAST_GUNHAWK_THROW
                && self.received.into_iter().any(|b| b)
                && Self::catchable(r, gun)
                && w.instances.iter().any(|o| o.gunhawk_in_reach(r.position()))
            {
                AddSetStatePacketActiveObject(&mut r.queue, state(), vec![CATCH], 3, true);
            }
            return Ok(());
        }
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        if self.pending && IsMyControlObject(r) && GetCurrentFrameIndex(&body) >= 1 {
            let right = self.facing == MovementDirection::Right;
            let [x, y, z] = r.position();
            let s = &r.skills.skills[&SKILL];
            // 71FE19 的 DD4A9C / DD4794 是两支枪的共同原点，第一支反向使用 Y 分量。
            let [dx, dy, dz] = if m.job == job::AT_GUNNER { [70, 10, 88] } else { [80, 10, 110] };
            for n in 0..2u8 {
                let bytes = data(s, m, n, self.stage, self.angle)?;
                let parameter = GetAttackBonusRate(s, self.stage, Some(m)) - 100;
                let packet = StationaryObjectPacket {
                    owner: r.network_identity,
                    identity: [u16::MAX; 2],
                    parameter,
                    index: INDEX,
                    direction: right.into(),
                    position: [
                        x + if right { dx } else { -dx },
                        y + if n == 0 { -dy } else { dy },
                        z + dz,
                    ]
                    .map(|v| v as i16),
                    data: [],
                };
                self.spawn(w, packet, bytes, r.resources.now_ms, quality, true)?;
                self.received[n as usize] = true;
            }
            self.pending = false;
        }
        if body.finished && IsMyControlObject(r) {
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
        }
        Ok(())
    }

    /// 角色退出时只卸下手上的层。发射完毕的对象由其自己的回程计时器处理。
    pub(in crate::jobs) fn leave(&mut self, r: &CharacterRuntime, e: &mut PlayerEffects) {
        if GetState(&r.action) == state() {
            self.pending = false;
            for l in &mut e.animations[self.first..self.first + 3] {
                l.attached = false;
            }
        }
    }

    /// 过图注销原房间所有接枪资格，不能继承一个尚未提交的 15。
    pub(in crate::jobs) fn reset(&mut self) {
        self.pending = false;
        self.catching = false;
        self.received = [false; 2];
    }
}
