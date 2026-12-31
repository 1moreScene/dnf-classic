//! 749788 暗影斗篷、74ADFC 变异苍蝇拍。捕获列表只认一轮动作内的网络对象号。
#[derive(Clone, Copy, PartialEq, Eq)]
enum MantleStage {
    Preparing,
    Thrown,
    Tightening,
    Exploded,
}
use crate::jobs::constants::mage as skill_id;
use crate::character::movement_control::RateSource;
use crate::global::animation::{GetAnimationFrameIndex, GetCurrentAnimation, GetFrameStartTime, IsEnd};
use crate::global::attack::SetCustomDamageType;
use crate::global::motion::{GetUniformVelocity, SetZVelocity, SetZVelocityByHeight};
use crate::global::object::{GetDirection, GetZPos, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetPower};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::character::{grab::Suspension, runtime::DefenseEvent};

const MANTLE: [&str; 4] = [
    "character/mage/effect/animation/blackmantle/002_up_n.ani",
    "character/mage/effect/animation/blackmantle/002_down_d.ani",
    "character/mage/effect/animation/blackmantle/001_down_n.ani",
    "character/mage/effect/animation/blackmantle/001_up_d.ani",
];
const CLOUD: &str = "character/mage/effect/animation/blackmantle/cloud.ani";
const BOTTOM: [&str; 2] = [
    "character/mage/effect/animation/transformflapper/bottom_down.ani",
    "character/mage/effect/animation/transformflapper/bottom_up.ani",
];
const FLAP: [[&str; 2]; 2] = [
    [
        "character/mage/effect/animation/transformflapper/flyflap_n1.ani",
        "character/mage/effect/animation/transformflapper/flyflap_d1.ani",
    ],
    [
        "character/mage/effect/animation/transformflapper/flyflap_n2.ani",
        "character/mage/effect/animation/transformflapper/flyflap_d2.ani",
    ],
];
const SUCCESS1: &str = "character/mage/effect/animation/familiar/flashsuccess1.ani";
const SUCCESS2: &str = "character/mage/effect/animation/familiar/flashsuccess2.ani";
const FLASH: [[&str; 4]; 4] = [
    [
        "character/mage/effect/animation/familiar/flashfail.ani",
        "",
        "character/mage/effect/animation/transformflapper/fail_n.ani",
        "character/mage/effect/animation/transformflapper/fail_d.ani",
    ],
    [
        SUCCESS1,
        SUCCESS2,
        "character/mage/effect/animation/transformflapper/success_n.ani",
        "character/mage/effect/animation/transformflapper/success_d.ani",
    ],
    [
        "character/mage/effect/animation/familiar/flashgreat1.ani",
        "character/mage/effect/animation/familiar/flashgreat2.ani",
        "character/mage/effect/animation/transformflapper/great_n.ani",
        "character/mage/effect/animation/transformflapper/great_d.ani",
    ],
    [
        SUCCESS1,
        SUCCESS2,
        "character/mage/effect/animation/blackmantle/success_n.ani",
        "character/mage/effect/animation/blackmantle/success_d.ani",
    ],
];

pub(super) enum Action {
    Mantle(Mantle),
    Flapper {
        air: bool,
        falling: bool,
        grade: i32,
    },
}
pub(super) struct Mantle {
    stage: MantleStage,
    protection_frame: i32,
    invincible: bool,
    targets: Vec<([u16; 2], Caught)>,
    effects: Vec<u64>,
}
struct Caught {
    hold: Suspension,
    center: [i32; 2],
    tightened: bool,
    moving: Option<([i32; 3], i32)>,
}
impl Caught {
    /// 5D5580 保存放出时的目标与收拢中心，之后施放者移动不改变该中心。
    fn new(r: &CharacterRuntime, p: [i32; 3], facing: MovementDirection) -> Self {
        let [x, y, _] = r.position();
        let a = crate::global::attack::GetCurrentAttackInfo(&r.resources.motions);
        Self {
            hold: Suspension {
                origin: p,
                position: p,
                facing,
                impulse: Some([a.push_aside, a.lift_up]),
                shakeable: false,
                protect_target: true,
                attached_at: None,
            },
            center: [
                x + if GetDirection(&r.resources) == MovementDirection::Right {
                    100
                } else {
                    -100
                },
                y,
            ],
            tightened: false,
            moving: None,
        }
    }
    /// 5D5620 在 10…12 帧只约束超出半径的目标，13 帧起按主体实际时间收拢至第 14 帧。
    fn advance(&mut self, frame: usize, t: i32, end: i32, a: &crate::attack::AttackInfo) {
        self.hold.impulse = Some([a.push_aside, a.lift_up]);
        let [x, y] = self.center;
        let [u, v, z] = self.hold.position;
        if (10..13).contains(&frame) && !self.tightened {
            self.tightened = true;
            let dx = (u - x) as f64;
            let dy = (v - y) as f64;
            if dx.hypot(dy) > 76. {
                let angle = crate::global::math::Atan2(dy, dx);
                self.hold.position = [
                    x + (70. * crate::global::math::Cos(angle)) as i32,
                    y + (30. * crate::global::math::Sin(angle)) as i32,
                    z,
                ];
            }
        }
        if frame >= 13 {
            let (p, start) = *self.moving.get_or_insert((self.hold.position, t));
            for (index, dst) in self.center.into_iter().enumerate() {
                self.hold.position[index] = if end <= t {
                    dst
                } else {
                    GetUniformVelocity(p[index] as f32, dst as f32, t - start, end - start)
                };
            }
        }
    }
}

/// 73D993、74B370 读取两套固定攻击和百分比，再写入该攻击已声明的异常槽。
fn attack(r: &mut CharacterRuntime, m: &mut SkillModifierChain, id: i32) -> Result<()> {
    let mantle = id == BLACK_MANTLE;
    let s = &r.skills.skills[&id];
    let pct = GetAttackBonusRate(s, if mantle { 6 } else { 8 }, Some(m));
    let fixed = GetPower(s, 0, Some(m));
    let [chance, lv, time, v] = [1, 2, 3, 4].map(|i| level(r, m, id, i));
    let (probability, rank) = if mantle { (5, 6) } else { (8, 9) };
    let total = chance.wrapping_add(level(r, m, skill_id::FRIENDLY_BLACK_CAT, probability));
    let rank = lv.wrapping_add(level(r, m, skill_id::FRIENDLY_BLACK_CAT, rank));
    let params = if mantle {
        vec![v, level(r, m, id, 5)]
    } else {
        vec![v; 4]
    };
    let atk = &mut r.resources.motions.attack;
    basic::set_skill_damage(atk, pct, fixed)?;
    let slot = &mut atk.active_status[0];
    slot.probability = total as f32 * 0.1;
    slot.level = rank;
    slot.duration = time;
    slot.parameters = params;
    Ok(())
}

impl Broom {
    /// 两套动作共用成功标记图形的资源，但每次进入都重置当前实例的时钟、位置与翻转。
    pub(super) fn load_dark(
        &mut self,
        a: &Archive,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if learned(r, BLACK_MANTLE) && !self.clips.contains_key(CLOUD) {
            for p in MANTLE.into_iter().chain([CLOUD]) {
                self.clips.insert(p, EffectClip::load(a, p)?);
            }
            for p in FLASH[3] {
                self.layer(a, r, fx, p)?;
            }
        }
        if learned(r, skill_id::TRANSFORM_FLAPPER) && !self.clips.contains_key(BOTTOM[0]) {
            for p in BOTTOM {
                self.clips.insert(p, EffectClip::load(a, p)?);
            }
            for &p in FLASH[..3]
                .iter()
                .flatten()
                .chain(FLAP.iter().flatten())
                .filter(|s| !s.is_empty())
            {
                self.layer(a, r, fx, p)?;
            }
        }
        Ok(())
    }
    /// 749A43 和 74B334 只对第一个精灵闪光调用 4BA080(3)。
    fn familiar(&self, r: &CharacterRuntime, fx: &mut PlayerEffects, index: usize) -> Result<()> {
        for (n, p) in FLASH[index].into_iter().enumerate() {
            if p.is_empty() {
                continue;
            }
            let offset = if index != 3 {
                [65, -70]
            } else if n < 2 {
                [-55, -70]
            } else {
                [-50, -48]
            };
            self.attach(r, fx, p, n as i32 + 1, offset, (n == 0).then_some(3), false)?;
        }
        Ok(())
    }
    /// 749788 取速度源 2 的攻击速度，74ADFC 的地面和空中动作共用源 3 的跳跃攻击速度。
    pub(super) fn enter_dark(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let mantle = entry.state.job::<MageState>() == Some(MageState::BlackMantle);
        let air = !mantle && GetZPos(r) > 0;
        ensure!(
            if mantle {
                learned(r, BLACK_MANTLE) && entry.arguments.is_empty()
            } else {
                learned(r, skill_id::TRANSFORM_FLAPPER) && matches!(entry.arguments.as_slice(), [0..=2])
            },
            "invalid CNMage dark action"
        );
        basic::begin_extra(
            r,
            if mantle { 33 } else { 38 + usize::from(air) },
            Some(self.attacks[&if mantle { 24 } else { 27 }]),
        )?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        if mantle {
            let rate = 1. + level(r, m, BLACK_MANTLE, 7) as f32 * 0.01;
            r.movement.SetStaticSpeedInfo([RateSource::Attack as i32; 2],
                [1000; 2],
                [rate; 2],
                &mut r.physics,
                &mut r.resources,
            )?;
            r.resources.motions.attack.stuck -= level(r, m, 85, 4) as f32 * 0.1;
            self.familiar(r, fx, 3)?;
            r.resources.play("WZ_BLACK_MANTEAU");
            r.common_skills.delayed_hits = Default::default();
            self.dark = Some(Action::Mantle(Mantle {
                stage: MantleStage::Preparing,
                protection_frame: value(r, m, BLACK_MANTLE, 4),
                invincible: value(r, m, BLACK_MANTLE, 5) == 1,
                targets: Vec::new(),
                effects: Vec::new(),
            }));
        } else {
            let grade = entry.arguments[0];
            if !air {
                self.familiar(r, fx, grade as usize)?;
            }
            r.resources.play("WZ_FLAPPER");
            attack(r, m, skill_id::TRANSFORM_FLAPPER)?;
            r.movement
                .SetStaticSpeedInfo([RateSource::JumpAttack as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
            r.action.SetZAccel(
                GravityMode::Explicit,
                if air { 0 } else { -200 },
                &mut r.physics,
                &mut r.resources,
            )?;
            if air {
                SetZVelocity(&mut r.physics, 0.)?;
            } else {
                SetZVelocityByHeight(&mut r.physics, 20)?;
            }
            for (i, p) in FLAP[usize::from(air)].into_iter().enumerate() {
                self.attach(r, fx, p, i as i32 + 1, [0; 2], None, false)?;
            }
            self.dark = Some(Action::Flapper {
                air,
                falling: false,
                grade,
            });
        }
        basic::finish_motion(r, entry)
    }

    /// 7371DF 只在放出后至切攻击前接纳 13h 已确认的目标。
    pub(in crate::jobs) fn collecting(&self) -> bool {
        matches!(self.dark, Some(Action::Mantle(Mantle { stage: MantleStage::Thrown, .. })))
    }
    /// 735940 使用网络身份去重；重复接触不替换拘束附加对象，也不再发通知。
    fn register(
        &mut self,
        r: &mut CharacterRuntime,
        id: [u16; 2],
        position: [i32; 3],
        facing: MovementDirection,
    ) -> bool {
        let Some(Action::Mantle(action)) = &mut self.dark else {
            return false;
        };
        if action.stage != MantleStage::Thrown
            || r.hp.dead
            || Some(id) == r.network_identity
            || id[1] == u16::MAX
            || action.targets.iter().any(|(key, _)| key == &id)
        {
            return false;
        }
        action.targets.push((id, Caught::new(r, position, facing)));
        r.common_skills
            .delayed_hits
            .targets
            .insert(id, (position, 0, true));
        true
    }
    /// 7371DF 本地命中经公共 +310 和 STUCK 判断，成功后向其他席位发送目标身份。
    pub(in crate::jobs) fn contact(
        &mut self,
        r: &mut CharacterRuntime,
        id: [u16; 2],
        position: [i32; 3],
        facing: MovementDirection,
    ) {
        if IsMyControlObject(r) && self.register(r, id, position, facing) {
            let [a, b] = id[0].to_le_bytes();
            let [c, d] = id[1].to_le_bytes();
            self.notify(r, BLACK_MANTLE as u8, [a, b, c, d]);
        }
    }
    /// 73A11B 按场景当前活动对象取目标快照；已经消失的对象不能重新加入。
    pub(super) fn catch(
        &mut self,
        r: &mut CharacterRuntime,
        w: &ObjectWorld,
        id: [u16; 2],
    ) -> bool {
        let Some(t) = w.action_scene().iter().find(|t| {
            t.network == Some(id) && t.alive && !matches!(t.kind, crate::action::Kind::Passive(_))
        }) else {
            return false;
        };
        self.register(
            r,
            id,
            t.position,
            if t.right {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            },
        )
    }
    /// 5D58A0 在收紧动作结束或施法者失效时停止拘束，让受体公共入口执行释放。
    pub(in crate::jobs) fn hold(&self, r: &CharacterRuntime, id: [u16; 2]) -> Option<Suspension> {
        let Some(Action::Mantle(action)) = &self.dark else {
            return None;
        };
        if r.hp.dead || action.stage == MantleStage::Exploded {
            return None;
        }
        action.targets.iter().find(|t| t.0 == id).map(|t| t.1.hold)
    }

    /// 73D76A 三个帧门分别创建四幅独立图形、更换攻击资料、提交一次逐目标直击。
    pub(super) fn advance_dark(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        _fx: &mut PlayerEffects,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        let Some((_, clock)) = GetCurrentAnimation(&r.resources.motions) else {
            return Ok(());
        };
        let now = r.resources.now_ms;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let pos = r.position();
        let frame = GetAnimationFrameIndex(clock).unwrap_or_default();
        let finished = IsEnd(clock);
        let mut back_to_air = false;
        match self.dark.as_mut().unwrap() {
            Action::Mantle(a) => {
                let end = GetFrameStartTime(clock, 14);
                let elapsed = clock.frame_start_ms.wrapping_add(clock.frame_elapsed_ms());
                r.common_skills.delayed_hits.striking = false;
                for (_, target) in &mut a.targets {
                    target.advance(frame, elapsed, end, &r.resources.motions.attack);
                }
                match a.stage {
                    MantleStage::Preparing if frame >= 7 => {
                        a.stage = MantleStage::Thrown;
                        r.resources.play("MANTLE_THROW");
                        for (index, p) in MANTLE.into_iter().enumerate() {
                            let mut effect = self.clips[p].CreateDrawOnlyObject(now, pos, right)?;
                            effect.follow_offset = Some([0; 3]);
                            effect.depth_offset = if index < 2 { -50 } else { 50 };
                            effect
                                .animation
                                .setSpeedRate(r.resources.animation_percent, now)?;
                            a.effects.push(effect.registration);
                            w.effects.push(effect);
                        }
                    }
                    MantleStage::Thrown if frame >= 15 => {
                        a.stage = MantleStage::Tightening;
                        r.resources.play("MANTLE_TIGHTEN");
                        r.resources.install_attack_info(Some(self.attacks[&25]))?;
                        attack(r, m, BLACK_MANTLE)?;
                        r.resources.motions.hit_history.reset_for_attack();
                        r.common_skills.delayed_hits.started = true;
                    }
                    MantleStage::Tightening if frame >= 20 => {
                        a.stage = MantleStage::Exploded;
                        r.resources.play("ASTORM_EXP_DARK");
                        if let Some((_, t)) = a.targets.first() {
                            let [x, y, _] = t.hold.position;
                            w.effects.push(self.clips[CLOUD].CreateDrawOnlyObject(
                                now,
                                [x, y + 1, 0],
                                true,
                            )?);
                        }
                        let hits = &mut r.common_skills.delayed_hits;
                        hits.direct_offset = Some([if right { 1 } else { -1 }, 32]);
                        hits.striking = !hits.targets.is_empty();
                    }
                    _ => (),
                }
                if frame as i32 >= a.protection_frame {
                    if a.invincible {
                        r.damage_box_enabled = false;
                    } else if r.resources.motions.object_damage_type() != Some(1) {
                        SetCustomDamageType(&mut r.resources.motions, Some(1), now)?;
                    }
                }
            }
            Action::Flapper { air, falling, .. } => {
                back_to_air = *air;
                if !*falling && frame >= if *air { 3 } else { 9 } {
                    *falling = true;
                    r.action.SetZAccel(
                        GravityMode::Explicit,
                        -1500,
                        &mut r.physics,
                        &mut r.resources,
                    )?;
                    if !*air {
                        let at = [pos[0] + if right { 130 } else { -130 }, pos[1] + 1, 0];
                        for p in BOTTOM {
                            w.effects.push(self.clips[p].CreateDrawOnlyObject(now, at, true)?);
                        }
                    }
                }
            }
        }
        if finished {
            if back_to_air {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Jump,
                    JumpPhase::Airborne.arguments(JumpMode::Normal, 0),
                    0,
                    r.controlling,
                );
            } else {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    r.controlling,
                );
            }
        }
        Ok(())
    }

    /// 743FA9 中断也解除拘束和动作图形；正常回待机后再挂 S3 的定时保护。
    pub(super) fn end_dark(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        next: CharacterState,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        self.detach(fx);
        self.clear_transform(r);
        if let Some(Action::Mantle(a)) = self.dark.take() {
            w.effects.retain(|e| !a.effects.contains(&e.registration));
            r.common_skills.delayed_hits = Default::default();
            r.damage_box_enabled = true;
            SetCustomDamageType(&mut r.resources.motions, None, r.resources.now_ms)?;
            if next == CharacterState::Standing {
                r.start_defense_event(DefenseEvent::DisableDamageBox, value(r, m, BLACK_MANTLE, 3))?;
            }
        }
        Ok(())
    }
}
