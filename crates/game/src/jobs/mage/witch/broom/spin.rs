//! 状态 37。控制端决定出手方向和连按频率，观察席消费 05、04、1A 和 15。

pub(super) const WINDUP: i32 = 0;
pub(super) const SPINNING: i32 = 1;
pub(super) const LANDING: i32 = 2;

use crate::jobs::constants::mage::{self as skill_id, BROOM_SPIN};

use crate::character::movement_control::RateSource;
use crate::global::attack::{SetCurrentAttackBonusRate, SetCurrentAttackeDamageAct};
use crate::global::motion::{GetUniformVelocity, GetVelocity, SetZVelocity};
use crate::global::object::{GetDirection, GetObjectTime, GetZPos, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetPower};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::global::status::IsSetActiveStatus;
use super::*;
use crate::character::{equipment_effects::Restore, recovery::RecoveryVisual};

const READY: &str = "character/mage/effect/animation/broomspin/ready.ani";
const ATTACK: &str = "character/mage/effect/animation/broomspin/attack.ani";
const DELAY: &str = "character/mage/effect/animation/broomspin/delay.ani";

pub(super) struct Spin {
    stage: i32,
    timer: IntervalTimer,
    repeat: RepeatInput,
    duration: i32,
    delayed: bool,
    recovered: bool,
    dizzy: bool,
}
impl Spin {
    /// 73DE3D 只在转动主体存在时触发周期命中。
    pub(super) fn attacking(&self) -> bool {
        self.stage == SPINNING && !self.delayed
    }
    /// 73F44C 自动重复键不追加第二次按下。
    pub(super) fn press(&mut self, elapsed: i32) {
        self.repeat.press(elapsed);
    }
}

impl Broom {
    /// 749BA3 与 749F53 的前摇、攻击和失衡分别使用独立图形及两个随身附层。
    pub(super) fn load_spin(
        &mut self,
        a: &Archive,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if !learned(r, skill_id::BROOM_SPIN) || self.crash.is_some() {
            return Ok(());
        }
        for path in [ATTACK, DELAY] {
            self.layer(a, r, fx, path)?;
        }
        self.clips.insert(READY, EffectClip::load(a, READY)?);
        for hp in [true, false] {
            let clip = RecoveryVisual::clip(a, hp)?;
            self.clips.insert(clip.path, clip);
        }
        self.crash = Some(Template {
            definition: Arc::new(ObjectDefinition::load(a, u32::from(BROOM_SPIN_CRASH))?),
            particle: None,
        });
        Ok(())
    }

    /// 749AA3 分别安装准备、旋转、落地。第二段重入使用角色实时方向，未重入取 S10。
    pub(super) fn enter_spin(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        weapon: WeaponSubType,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let [stage] = entry.arguments.as_slice() else {
            anyhow::bail!("invalid BroomSpin arguments")
        };
        let stage = *stage;
        ensure!(
            learned(r, skill_id::BROOM_SPIN) && (WINDUP..=LANDING).contains(&stage),
            "invalid BroomSpin stage"
        );
        let previous = self.spin.as_ref().map(|s| s.stage);
        ensure!(
            previous.is_some() || weapon == WeaponSubType::Mage(MageWeapon::Broom),
            "BroomSpin requires a broom"
        );
        ensure!(
            stage != LANDING || previous == Some(SPINNING),
            "BroomSpin landing without attack"
        );
        let now = r.resources.now_ms;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let pos = r.position();
        let x = GetVelocity(&r.physics, 0).abs() as i32;
        let facing = GetDirection(&r.resources);
        self.detach(fx);
        self.expected_crash = None;
        let mut spin = Spin {
            stage,
            timer: IntervalTimer::new(value(r, m, skill_id::BROOM_SPIN, 1), -1, false, false),
            repeat: Default::default(),
            duration: value(r, m, skill_id::BROOM_SPIN, 0),
            delayed: false,
            recovered: false,
            dizzy: false,
        };
        basic::begin_extra(
            r,
            [34, 35, 37][stage as usize],
            (stage == SPINNING).then(|| self.attacks[&26]),
        )?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Fixed as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        if stage < LANDING {
            r.action
                .SetZAccel(GravityMode::Explicit, 0, &mut r.physics, &mut r.resources)?;
        }
        match stage {
            WINDUP => {
                CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
                basic::directions(r, [MovementDirection::Stopped; 2])?;
                SetZVelocity(&mut r.physics, 0.)?;
                w.effects
                    .push(self.clips[READY].CreateDrawOnlyObject(now, pos, right)?);
            }
            SPINNING => {
                let col = if previous.is_none() {
                    10
                } else if r.resources.input_directions[0] == facing {
                    9
                } else if r.resources.input_directions[0] == MovementDirection::Stopped {
                    8
                } else {
                    7
                };
                let (dx, dz) = if IsMyControlObject(r) {
                    velocity(value(r, m, skill_id::BROOM_SPIN, 6), value(r, m, skill_id::BROOM_SPIN, col))
                } else {
                    (0, 0.)
                };
                axis(r, 0, [dx; 2], false)?;
                axis(r, 1, [0; 2], false)?;
                SetZVelocity(&mut r.physics, -dz.trunc())?;
                basic::directions(r, [facing, MovementDirection::Stopped])?;
                SetCurrentAttackBonusRate(
                    &mut r.resources.motions.attack,
                    GetAttackBonusRate(&r.skills.skills[&BROOM_SPIN], 0, Some(m)) - 100,
                );
                if learned(r, skill_id::FRIENDLY_FLUORESCENT) {
                    let [probability, base, duration, power] =
                        [4, 5, 6, 7].map(|col| level(r, m, skill_id::FRIENDLY_FLUORESCENT, col));
                    let delta = level(r, m, skill_id::BROOM_SPIN, 2);
                    if let Some(slot) = r.resources.motions.attack.first_empty_status() {
                        slot.status = ActiveStatus::Lightning as i32;
                        slot.probability = probability as f32 * 0.1;
                        slot.level = base.wrapping_add(delta);
                        slot.duration = duration;
                        slot.parameters = vec![power];
                    }
                }
                self.attach(r, fx, ATTACK, 1, [0, 0], None, false)?;
                spin.repeat.reset(GetObjectTime(r));
            }
            _ => {
                spin.timer = IntervalTimer::new(100, -1, true, true);
                basic::decelerate(r, 0, x, -x * 1000 / 400)?;
                axis(r, 1, [0; 2], false)?;
                basic::directions(r, [facing, MovementDirection::Stopped])?;
                // 74A0D9 的 +88(2,0) 先落到地面，再从脚底放置冲击。
                r.physics.axes[2].position = 0.;
                let pos = r.position();
                SetZVelocity(&mut r.physics, 0.)?;
                r.action.SetZAccel(
                    GravityMode::WeightAdjusted,
                    0,
                    &mut r.physics,
                    &mut r.resources,
                )?;
                let damage = GetPower(&r.skills.skills[&BROOM_SPIN], 1, Some(m));
                if IsMyControlObject(r) {
                    Spells::stationary(
                        self.crash.as_ref().context("missing BroomSpinCrash")?,
                        r,
                        w,
                        damage,
                        pos,
                        right.into(),
                        &[],
                        m,
                        None,
                    )?;
                    if r.network_identity.is_some() {
                        let mut status = ActiveStatus::Confuse.parameters(
                            &r.resources.statuses.table,
                            i32::from(r.level),
                            r.queue.object_flags,
                        );
                        status.probability = value(r, m, 98, 4) as f32 * 0.1;
                        status.duration = value(r, m, skill_id::BROOM_SPIN, 5);
                        IsSetActiveStatus(r, &status, ActiveStatusSource::character(r)?)?;
                    }
                } else {
                    self.expected_crash = Some((damage, right));
                }
                if let Some(shake) = r.skills.skills[&BROOM_SPIN].shake_screen(-1) {
                    w.outputs
                        .push((0, pos, right, crate::action::Command::Shake(shake)));
                }
                r.resources.play("WZ_BROOM_SPIN_LANDING");
            }
        }
        if previous.is_none() {
            r.resources.play("WZ_BROOM_SPIN");
        }
        basic::finish_motion(r, entry)?;
        self.spin = Some(spin);
        Ok(())
    }

    /// 73A1DA 只清命中历史，不重置旋转主体。B2FA40 更新周期时保留上一次触发时间。
    pub(super) fn interval(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        ms: i32,
    ) -> Result<bool> {
        let Some(spin) = self.spin.as_mut().filter(|s| s.attacking()) else {
            return Ok(false);
        };
        let base = value(r, m, skill_id::BROOM_SPIN, 1);
        if ms <= 0 || ms < value(r, m, skill_id::BROOM_SPIN, 2) || ms > base {
            return Ok(false);
        }
        r.resources.motions.hit_history.reset_for_attack();
        spin.timer.setParameter(ms, -1, false, false);
        r.movement.SetStaticSpeedInfo([RateSource::Fixed as i32; 2],
            [1000; 2],
            [1., base as f32 / ms as f32],
            &mut r.physics,
            &mut r.resources,
        )?;
        Ok(true)
    }

    /// 73DE2C 到达持续上限切到失衡，73F455 的高度门独立判断，未着地时不能创建冲击。
    pub(super) fn advance_spin(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        let Some(spin) = self.spin.as_mut() else {
            return Ok(());
        };
        let now = r.resources.now_ms;
        let finished = r
            .resources
            .motions
            .motion_snapshot()
            .is_some_and(|s| s.finished);
        match spin.stage {
            WINDUP if finished => {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::for_job(MageState::BroomSpin),
                    vec![SPINNING],
                    1,
                    r.controlling,
                );
            }
            SPINNING => {
                if spin.attacking() {
                    let due = spin.timer.isOnEvent(now) && IsMyControlObject(r);
                    let delay = r.resources.GetStateTimer() >= spin.duration;
                    if due {
                        let rate = spin.repeat.integer(GetObjectTime(r), 1000.);
                        let [base, min, max] = [1, 2, 3].map(|i| value(r, m, skill_id::BROOM_SPIN, i));
                        let ms = GetUniformVelocity(
                            base as f32,
                            min as f32,
                            rate,
                            max.wrapping_mul(1000));
                        if self.interval(r, m, ms)? {
                            self.notify(r, skill_id::BROOM_SPIN as u8, (ms as u16).to_le_bytes());
                        }
                    }
                    if delay {
                        self.spin.as_mut().unwrap().delayed = true;
                        basic::select_extra_motion(r, 36)?;
                        self.attach(r, fx, DELAY, 1, [0, 0], Some(4), false)?;
                        r.resources.play("WZ_BROOM_SPIN_DIZZY");
                        SetCurrentAttackeDamageAct(&mut r.resources.motions.attack, 2);
                        r.resources.motions.hit_history.reset_for_attack();
                    }
                }
                if GetZPos(r) <= 15 {
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        CharacterState::for_job(MageState::BroomSpin),
                        vec![LANDING],
                        1,
                        r.controlling,
                    );
                }
            }
            LANDING => {
                // 73DFDB 仅在滑动时读取 4BAB70(2) 的地形粒子。第一次立即发射。
                if r.movement.directions[0] != MovementDirection::Stopped && spin.timer.isOnEvent(now) {
                    let [x, y, z] = r.position();
                    let right = GetDirection(&r.resources) == MovementDirection::Right;
                    fx.bursts.push((
                        r.resources.surface.movement_particle(),
                        [x + if right { -15 } else { 15 }, y + 5, z],
                        !right,
                        now,
                    ));
                }
                // 73DF91 的语音允许其他来源的混乱；73E11B 的恢复则要求本人的附加实例。
                if !spin.dizzy && r.resources.statuses.has(ActiveStatus::Confuse) {
                    r.resources.play("WZ_DMG_01");
                    r.resources.play("BROOM_SPIN_DIZZY");
                    spin.dizzy = true;
                }
                if !spin.recovered
                    && !r.hp.dead
                    && r.resources
                        .statuses
                        .get(ActiveStatus::Confuse)
                        .instances
                        .iter()
                        .any(|s| s.level > 0 && s.source.identity == r.network_identity)
                {
                    spin.recovered = true;
                    // 73E163 的列选择和 5AEC8E 的首次 HP 量换算独立。44AB70 在决斗场取基准行。
                    let category = if m.mode == 4 { 13 } else { 2 };
                    let hp = r.skills.skills[&BROOM_SPIN].scaled_level_data(
                        3,
                        i32::from(r.level),
                        category,
                        Some(m),
                    );
                    let hp = crate::numeric::truncate_i32(f64::from(
                        hp as f32 * r.regeneration_scene.hp_scale as f32,
                    ));
                    let mp = level(r, m, skill_id::BROOM_SPIN, 4);
                    for (health, delta, path) in [
                        (true, hp, "common/commoneffect/animation/heal.ani"),
                        (false, mp, "common/commoneffect/animation/mpup.ani"),
                    ] {
                        r.damage
                            .delayed
                            .push(Restore::new(health, false, delta, 0, 500, now));
                        fx.recovery.push(RecoveryVisual::from_clip(
                            &self.clips[path],
                            health,
                            r.height,
                            now,
                        )?);
                    }
                }
                if finished {
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        CharacterState::Standing,
                        vec![],
                        0,
                        r.controlling,
                    );
                }
            }
            _ => (),
        }
        Ok(())
    }

    /// 本次落地只核销一次 23040 的实际伤害构造参数和网络号，不在接收端再抽混乱。
    pub(in crate::jobs) fn receive_crash<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: &StationaryObjectPacket<N>,
        seat: u8,
    ) -> Result<bool> {
        let Some((damage, right)) = self.expected_crash else {
            return Ok(false);
        };
        if IsMyControlObject(r)
            || r.hp.dead
            || N != 0
            || p.index != BROOM_SPIN_CRASH
            || p.owner.is_none()
            || p.owner != r.network_identity
            || p.parameter != damage
            || p.direction != right.into()
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.owner == Some(p.identity)
            || w.instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
            || !w.permits_creation(p.owner.map(crate::action::Key::Character), u32::from(BROOM_SPIN_CRASH))
        {
            return Ok(false);
        }
        Spells::stationary(
            self.crash.as_ref().context("missing BroomSpinCrash")?,
            r,
            w,
            damage,
            p.position.map(i32::from),
            p.direction,
            &[],
            m,
            Some(p.identity),
        )?;
        self.expected_crash = None;
        Ok(true)
    }
}
