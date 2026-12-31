//! 远程格挡、复仇反击及双鹰回旋。入口与阶段由角色状态驱动，受击响应仅存活一击。
use crate::character::active_status::ActiveStatus;
use crate::jobs::constants::job;
use crate::jobs::constants::gunner as skill_id;
use crate::global::animation::{GetCurrentFrameIndex, SetfRotateAngle};
use crate::global::attack::{GetAttackType, SetCurrentAttackBonusRate};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::GunnerState;
use crate::{
    character::{
        StateRequest, StateRequestQueue,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        charge::ChargeTime,
        motion_player::AttackSelection,
        movement::MovementDirection,
        runtime::CharacterRuntime,
        skill_availability::{SkillAvailabilityAccess, SkillAvailabilityState},
        skill_control::PlayerSkillInput,
        state::{CharacterState, PauseKind},
    },
    combat::{character_hit::DefenseHit, defense_response::DefenseResponse},
    jobs::{
        basic,
        player::{EffectAnimation, PlayerEffects},
    },
    passive_object::{EffectClip, ObjectWorld},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result};
use dnf_pvf::Archive;

pub(in crate::jobs) mod double;

/// 712FCD 反击状态的 05 参数。挡枪动作不带这个参数。
const COUNTER_READY: i32 = 0;
const COUNTER_FIRE: i32 = 1;

#[cfg(test)]
#[path = "hawk_test.rs"]
mod tests;

/// 702BB1、722443、7255C7、72630A 男女两套角色均由本职业的已学技能打开窗口。
pub(in crate::jobs) fn enable(
    s: &SkillAvailabilityState,
    a: &mut impl SkillAvailabilityAccess,
) -> Result<()> {
    double::enable(s, a)?;
    a.set_optional_skill_enabled(
        skill_id::BULLET_GUARD,
        matches!(s.state, CharacterState::Standing | CharacterState::Running),
    )?;
    a.set_optional_skill_enabled(skill_id::COUNTER_SHOOT, s.state == CharacterState::Knockback)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Guard,
    Ready,
    Fire,
}

pub(in crate::jobs) struct RangerHawk {
    pub(in crate::jobs) double: double::DoubleGunhawk,
    phase: Phase,
    first: usize,
    guard: EffectClip,
    shoot: EffectClip,
    attack: u32,
    event: i32,
    remaining: Option<i32>,
}

/// 原 51F090 独立对象不继承角色的后续移动、转向或动作时间缩放。
fn graphic(
    world: &mut ObjectWorld,
    clip: &EffectClip,
    position: [i32; 3],
    mirrored: bool,
    angle: f32,
    now: i32,
) -> Result<()> {
    // 70975A、71FB93、71373A 都按场景时间推进，角色退出动作后只保留尚未播完的帧。
    let mut effect = clip.CreateDrawOnlyObject(now, position, !mirrored)?;
    SetfRotateAngle(&mut effect.animation, angle);
    world.effects.push(effect);
    Ok(())
}

impl RangerHawk {
    /// 换房先清回旋枪资格，再检查格挡、反击或双鹰回旋是否应立即退出。
    pub(in crate::jobs) fn clear_room(&mut self, r: &CharacterRuntime) -> bool {
        self.double.reset();
        self.handles(GetState(&r.action)) || GetState(&r.action) == double::state()
    }

    /// 从角色 CHR 取原主体和 ATK。两个手部实例共用原图，各自保留缩放和动画时钟。
    pub(in crate::jobs) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        layers: &mut Vec<EffectAnimation>,
        female: bool,
    ) -> Result<Self> {
        let res = &mut r.resources;
        for motion in [16, 49, 50] {
            res.motions.load_extra(a, motion, res.now_ms)?;
        }
        let attack = res
            .load_attack(a, AttackSelection::Extra(7))?
            .context("missing CounterShoot ATK")?;
        let first = layers.len();
        let hand = "character/gunner/effect/animation/countershoot/hand.ani";
        // 70F19D 从 DDA080 / DDA038 选择。接触火花 7096E3 与受击计算两性共用。
        let guard = if female {
            "character/gunner/effect/animation/bulletguardat.ani"
        } else {
            "character/gunner/effect/animation/bulletguard.ani"
        };
        for (layer, path) in [
            (1, guard),
            (-1, hand),
            (-1, hand),
        ] {
            layers.push(EffectAnimation::cached(a, path, layer, res.now_ms)?);
        }
        Ok(Self {
            double: double::DoubleGunhawk::load(a, r, layers)?,
            phase: Phase::Idle,
            first,
            attack,
            event: 0,
            remaining: None,
            guard: EffectClip::load(a, "character/gunner/effect/animation/bulletguardeffect.ani")?,
            shoot: EffectClip::load(
                a,
                "character/gunner/effect/animation/countershoot/shoot.ani",
            )?,
        })
    }

    /// 对应 722443 和 7255C7，只提交 05，公共技能使用负责 MP、冷却与 19。
    pub(in crate::jobs) fn process(
        &self,
        c: &CommonActionControl,
        input: &mut impl PlayerSkillInput,
        q: &mut StateRequestQueue,
    ) -> Result<bool> {
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        match c.state {
            CharacterState::Standing | CharacterState::Running => basic::request_skill(
                input,
                q,
                skill_id::BULLET_GUARD,
                CharacterState::for_job(GunnerState::BulletGuard),
                &[],
            ),
            CharacterState::Knockback => basic::request_skill(
                input,
                q,
                skill_id::COUNTER_SHOOT,
                CharacterState::for_job(GunnerState::CounterShoot),
                &[COUNTER_READY],
            ),
            _ => Ok(false),
        }
    }

    /// 05 限定职业状态，避免与其他职业的同号状态混淆。
    pub(in crate::jobs) fn handles(&self, state: CharacterState) -> bool {
        matches!(
            state.job::<GunnerState>(),
            Some(GunnerState::BulletGuard | GunnerState::CounterShoot)
        )
    }

    /// 收包时不使用观察端的时钟二次判定。二段必须承接本次准备，避免重复安装攻击资料。
    pub(in crate::jobs) fn accepts(&self, r: &CharacterRuntime, req: &StateRequest) -> bool {
        let learned = |id| GetSkillLevel(&r.skills, id) > 0;
        match (req.state.job::<GunnerState>(), req.arguments.as_slice()) {
            (Some(GunnerState::BulletGuard), []) => {
                learned(skill_id::BULLET_GUARD)
                    && matches!(
                        GetState(&r.action),
                        CharacterState::Standing | CharacterState::Running
                    )
            }
            (Some(GunnerState::CounterShoot), [COUNTER_READY]) => {
                learned(skill_id::COUNTER_SHOOT) && GetState(&r.action) == CharacterState::Knockback
            }
            (Some(GunnerState::CounterShoot), [COUNTER_FIRE]) => {
                self.phase == Phase::Ready && GetState(&r.action) == req.state
            }
            _ => false,
        }
    }

    /// 70F0FF、712FCD。无敌、霸体均由原始 ANI 当前帧决定，不在角色上安装跨动作标记。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
        e: &mut PlayerEffects,
    ) -> Result<()> {
        self.phase = match entry.arguments.as_slice() {
            [] => Phase::Guard,
            [COUNTER_READY] => Phase::Ready,
            _ => Phase::Fire,
        };
        self.event = 0;
        let (motion, attack, source) = match self.phase {
            Phase::Guard => (16, None, 0),
            Phase::Ready => (49, None, 2),
            Phase::Fire => (50, Some(self.attack), 2),
            Phase::Idle => unreachable!(),
        };
        basic::begin_extra(r, motion, attack)?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        let mut speed = 1.;
        if self.phase != Phase::Guard {
            let s = GetSkill(&r.skills, skill_id::COUNTER_SHOOT).context("missing CounterShoot")?;
            if self.phase == Phase::Ready {
                speed = GetLevelData(s, 1, s.level, Some(m)) as f32 * 0.01;
            } else {
                let attack = &mut r.resources.motions.attack;
                SetCurrentAttackBonusRate(
                    attack,
                    GetAttackBonusRate(s, 0, Some(m)).wrapping_sub(100),
                );
                if let Some(stun) = attack.first_empty_status() {
                    stun.status = ActiveStatus::Stun as i32;
                    stun.probability = GetLevelData(s, 2, s.level, Some(m)) as f32 * 0.1;
                    stun.level = GetLevelData(s, 3, s.level, Some(m));
                    stun.duration = GetLevelData(s, 4, s.level, Some(m));
                }
            }
        }
        r.movement.SetStaticSpeedInfo(
            [source; 2],
            [1000; 2],
            [1., speed],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::finish_motion(r, entry)?;
        if self.phase == Phase::Guard {
            PlayerEffects::start(&mut e.animations[self.first..=self.first], r, 1., 0, [0; 2])?;
        }
        Ok(())
    }

    /// 7255FF 在等号处关闭。71FA17 跨过两帧仍各执行一次，观察席只驱动图形。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        e: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        if crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        if IsMyControlObject(r)
            && GetState(&r.action) == CharacterState::Knockback
            && let Some(s) = r
                .skills
                .skills
                .get_mut(&skill_id::COUNTER_SHOOT)
                .filter(|s| s.level > 0 && s.IsCommandEnable())
            && ChargeTime::elapsed(&r.resources) >= GetIntData(s, 0, Some(m))
        {
            s.setCommandEnable(false, &mut r.checker)?;
        }
        if self.phase == Phase::Idle {
            return Ok(());
        }
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        if self.phase == Phase::Fire {
            if GetCurrentFrameIndex(&body) >= 1 && self.event == 0 {
                // 71FA50 以性别在 DD4A74、DD476C 两张手部坐标表之间选择。
                let hands = if m.job == job::AT_GUNNER { [[52, -87], [-38, -84]] } else { [[74, -105], [-60, -93]] };
                for (i, offset) in hands.into_iter().enumerate() {
                    let slot = self.first + 1 + i;
                    PlayerEffects::start(&mut e.animations[slot..=slot], r, 1., 0, offset)?;
                    if i == 1 {
                        e.animations[slot].animation.setImageRate([-1., 1.]);
                    }
                }
                self.event = 1;
            }
            if GetCurrentFrameIndex(&body) >= 2 && self.event == 1 {
                let [x, y, z] = r.position();
                let left = GetDirection(&r.resources) == MovementDirection::Left;
                // 71FAC2、71FB21 分别读 DD4A84/94 或 DD477C/8C 的两对偏移与浮点角度。
                let shots = if m.job == job::AT_GUNNER {
                    [(78, 87, false, 0.), (-57, 87, true, 0.)]
                } else {
                    [(100, 105, false, 0.), (-89, 107, true, f32::from_bits(0x3e322d0e))]
                };
                for (dx, dz, reverse, angle) in shots {
                    graphic(
                        world,
                        &self.shoot,
                        [if left { x - dx } else { x + dx }, y, z + dz],
                        left ^ reverse,
                        angle,
                        r.resources.now_ms,
                    )?;
                }
                r.resources.play("REVENGE_SHOT");
                self.event = 2;
            }
        }
        if IsMyControlObject(r) && body.finished {
            let (next, args) = if self.phase == Phase::Ready {
                (CharacterState::for_job(GunnerState::CounterShoot), vec![COUNTER_FIRE])
            } else {
                (CharacterState::Standing, vec![])
            };
            AddSetStatePacketActiveObject(&mut r.queue, next, args, 0, true);
        }
        Ok(())
    }

    /// 7095E0 先排除活动对象本体、STUCK 和纯辅助攻击，再按本击 ATK 从技能取剩余百分比。
    pub(in crate::jobs) fn before_hit(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        hit: DefenseHit<'_>,
    ) -> Result<()> {
        self.finish_hit();
        if self.phase != Phase::Guard
            || hit.stuck
            || hit.attacker_flags & 0x11 == 0x11
            || !hit.attack.can_counter_attack()
        {
            return Ok(());
        }
        let Some(s) = GetSkill(&r.skills, skill_id::BULLET_GUARD).filter(|s| s.level > 0) else {
            return Ok(());
        };
        let kind = GetAttackType(hit.attack);
        self.remaining = Some(if matches!(kind, 0 | 1) {
            100 - GetLevelData(s, kind, s.level, Some(m))
        } else {
            100
        });
        r.resources.play("SWD_GUARDED");
        graphic(
            world,
            &self.guard,
            hit.contact.center(),
            hit.direction == MovementDirection::Left,
            0.,
            r.resources.now_ms,
        )
    }

    /// 6FD500 对一次接触的多次查询使用同一覆盖。
    pub(in crate::jobs) fn defend(&self, base: DefenseResponse) -> DefenseResponse {
        self.remaining
            .map_or(base, |percent| base.with_guard(percent))
    }

    /// 6FD4E0 单击结束即撤下，不延长到同帧的其他碰撞。
    pub(in crate::jobs) fn finish_hit(&mut self) {
        self.remaining = None;
    }

    /// 主体离开、受击打断和死亡共用此出口。独立图形维持原 ANI 寿命。
    pub(in crate::jobs) fn leave(&mut self, r: &CharacterRuntime, e: &mut PlayerEffects) {
        if !self.handles(GetState(&r.action)) {
            return;
        }
        for layer in &mut e.animations[self.first..self.first + 3] {
            layer.attached = false;
        }
        self.phase = Phase::Idle;
        self.finish_hit();
    }
}
