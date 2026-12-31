//! 78EAFC、797EDE。崩山击以准备动作时间决定第二段参数，落地血气另由 63 决定。

pub(super) const PREPARE: i32 = 0;
pub(super) const JUMP: i32 = 1;

use crate::jobs::constants::swordman as skill_id;
use crate::global::animation::{GetFrameStartTime, IsEnd};
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, GetXPos, IsMyControlObject};
use crate::global::skill::GetIntData;
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::{
    character::action_entry::ActionEntryEnvironment,
    interval_timer::IntervalTimer,
    numeric::truncate_i32,
    random::{interpolate_curve, interpolate_range},
    world::{CNRDMap, PassiveObjectCollision},
};
use crate::jobs::constants::swordman::HOP_SMASH as ID;
const SUB: u16 = 20050;
pub(super) const LAYERS: [&str; 2] = ["hopsmash/sword", "hopsmash/smash"];
#[derive(Default)]
pub(super) struct HopSmash {
    power: Option<i32>,
    range: [i32; 2],
    start: i32,
    distance: i32,
    height: i32,
    landed: bool,
    voiced: bool,
    attacks: Option<IntervalTimer>,
    received: bool,
}
/// 43F720 与其他职业动作使用同样的取整。
fn linear(a: i32, b: i32, n: i32, total: i32) -> i32 {
    GetUniformVelocity(a as f32, b as f32, n, total)
}
impl HopSmash {
    /// 崩山击的起跳距离依据主体动画的进度，不能改用墙钟或普通状态计时器。
    pub(super) fn hold_progress(&self, res: &CharacterResources) -> SkillHold {
        if self.power.is_none() && let Some((_, m)) = res.current_motion() {
            let [a, b] = self.range;
            SkillHold::active(m.frame_start_ms + m.frame_elapsed_ms() - a, b - a)
        } else {
            SkillHold::default()
        }
    }
    /// 78EBE8 只在准备段读取技能键。收包端不会用自己的按键改变跳跃距离。
    pub(super) fn step(
        &self,
        c: &CommonActionControl,
        res: &CharacterResources,
        down: bool,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        let m = res.current_motion().context("missing hop body")?.1;
        if self.power.is_none() {
            let elapsed = m.frame_start_ms + m.frame_elapsed_ms();
            let [a, b] = self.range;
            if !down || elapsed >= b {
                AddSetStatePacketActiveObject(
                    queue,
                    c.state,
                    vec![JUMP, linear(0, 100, elapsed - a, b - a)],
                    0,
                    true,
                );
            }
        } else if IsEnd(m) {
            AddSetStatePacketActiveObject(queue, Action::Standing, vec![], 0, true);
        }
        Ok(true)
    }
    /// 789C6F 和 5FC5F0。接收的大小是 WORD，5FC835 用 D74BCC 转回比例。
    fn blood(&self, v: &mut Values<'_>) -> Option<(i32, [u8; 16])> {
        let power = self.power?;
        if v.rank(skill_id::BLOODY_VIGOROUS) <= 0 || v.rank(ID) <= 0 {
            return None;
        }
        let mut data = [0; 16];
        data[0..4].copy_from_slice(&(v.level(ID, 2) as f32 * 0.1).to_le_bytes());
        let level = v.level(ID, 3) + if v.rank(skill_id::BLEEDING_MASTERY) > 0 { v.level(skill_id::BLEEDING_MASTERY, 0) } else { 0 };
        data[4..6].copy_from_slice(&(level as u16).to_le_bytes());
        data[6..10].copy_from_slice(&v.level(ID, 4).to_le_bytes());
        data[10..14].copy_from_slice(&v.level(ID, 5).to_le_bytes());
        let [a, b] = self.range;
        let size = linear(v.level(ID, 6), v.level(ID, 7), power - a, b - a);
        data[14..].copy_from_slice(&(size as u16).to_le_bytes());
        Some((v.damage(ID, 1), data))
    }
}
impl Techniques {
    /// 793780…7937F0 仅出手段回站立时读取当时的 S10，消息 0 暂时关闭受击框。
    pub(in crate::jobs) fn leave_hop(
        &self,
        r: &mut CharacterRuntime,
        next: Action,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        if GetState(&r.action).job::<State>() == Some(State::HopSmash)
            && self.hop.power.is_some()
            && next == Action::Standing
        {
            let duration = GetIntData(&r.skills.skills[&ID], 10, Some(modifier));
            r.start_defense_event(
                crate::character::runtime::DefenseEvent::DisableDamageBox,
                duration,
            )?;
        }
        Ok(())
    }

    /// 79801D 攻速、距离、高度和段数使用四对独立静态列。
    pub(super) fn enter_hop(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        kind: SwordmanWeapon,
        request: &StateRequest,
    ) -> Result<()> {
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        ensure!(
            self.loaded.contains(&ID) && v.rank(ID) > 0,
            "unlearned hop smash"
        );
        let mut hop = HopSmash {
            range: [v.fixed(ID, 0), v.fixed(ID, 1)],
            ..Default::default()
        };
        let power = match request.arguments.as_slice() {
            [PREPARE] => None,
            [JUMP, n @ 0..=100] => Some(*n),
            _ => anyhow::bail!("invalid hop smash"),
        };
        hop.power = power;
        let percent = v.percent(ID, 0);
        let mut factor = 1.;
        let (attack, hits) = if let Some(n) = power {
            hop.start = GetXPos(r);
            hop.distance = linear(v.fixed(ID, 2), v.fixed(ID, 3), n, 100);
            hop.height = linear(v.fixed(ID, 4), v.fixed(ID, 5), n, 100);
            factor = interpolate_range(
                v.fixed(ID, 6) as f32 * 0.01,
                v.fixed(ID, 7) as f32 * 0.01,
                n,
                100,
            ) as f32;
            let hits = linear(v.fixed(ID, 8), v.fixed(ID, 9), n, 100);
            ensure!(hits > 0, "invalid hop smash count");
            (Some(self.attacks[&if hits == 1 { 26 } else { 25 }]), Some(hits))
        } else {
            (None, None)
        };
        basic::begin_extra(r, if power.is_some() { 27 } else { 26 }, attack)?;
        r.action.current_attack_skill = ID;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        r.action.SetZAccel(
            if power.is_some() {
                GravityMode::Explicit
            } else {
                GravityMode::WeightAdjusted
            },
            0,
            &mut r.physics,
            &mut r.resources,
        )?;
        r.movement.SetStaticSpeedInfo(
            [if power.is_some() { 2 } else { 0 }; 2],
            [1000; 2],
            [factor; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        if power.is_some() {
            SetCurrentAttackBonusRate(&mut r.resources.motions.attack, percent - 100);
        }
        basic::finish_motion(
            r,
            ActionEntryRequest::from(request),
        )?;
        if let Some(hits) = hits {
            // 7980F8..798135 从主体第 3 帧起算，第一击已经安装，余下各击按原计划时刻推进。
            let m = r.resources.current_motion().context("missing hop body")?.1;
            let a = GetFrameStartTime(m, 3);
            let interval = (GetFrameStartTime(m, 5) - a) / hits;
            let mut timer = IntervalTimer::new(interval, hits - 1, false, false);
            timer.resetInstant(a);
            hop.attacks = Some(timer);
            r.resources.weapon_attack(0, 2);
            for (i, name) in LAYERS.iter().enumerate() {
                self.attach(&r.resources, fx, name, i as i32 + 1, [0; 2])?;
                let layer = &mut fx.animations[self.layers[*name]];
                layer.animation.setImageRate([if kind == GreatSword { 1.2 } else { 1. }, 1.]);
            }
        }
        self.hop = hop;
        Ok(())
    }
    /// 789A5D、4F8320 逐像素检查水平路径，起跳与下降的高度分别走 BC7430 的减速和加速。
    pub(crate) fn advance_hop(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        map: Option<&CNRDMap>,
        objects: &[PassiveObjectCollision],
    ) -> Result<()> {
        let h = &mut self.hop;
        if GetState(&r.action).job::<State>() != Some(State::HopSmash) || h.power.is_none() {
            return Ok(());
        }
        let attacks = h.attacks.as_ref().context("missing hop attack timer")?;
        let m = r.resources.current_motion().context("missing hop body")?.1;
        let t = m.frame_start_ms + m.frame_elapsed_ms();
        let (a, b) = (GetFrameStartTime(m, 2), GetFrameStartTime(m, 4));
        let right = GetDirection(&r.resources) == Direction::Right;
        if !h.landed {
            if t < b {
                let mid = truncate_i32(f64::from(h.distance) * f64::from(0.8f32));
                let (dx, z) = if t < a {
                    (
                        linear(0, mid, t, a),
                        interpolate_curve(0., h.height as f32, t, a, true),
                    )
                } else {
                    if !h.voiced {
                        h.voiced = true;
                        let sound = r.resources.weapon_sound(0);
                        r.resources.play(&sound);
                        r.resources.play("SM_BOONGSAN");
                    }
                    (
                        linear(mid, h.distance, t - a, b - a),
                        interpolate_curve(h.height as f32, 0., t - a, b - a, false),
                    )
                };
                r.move_horizontal_to(h.start + if right { dx } else { -dx }, map, objects);
                r.physics.axes[2].position = truncate_i32(z) as f32;
            } else {
                h.landed = true;
                r.physics.axes[2].position = 0.;
                let shake = match attacks.getEventMaxCount() {
                    0 => [2, 100],
                    1 => [3, 200],
                    _ => [5, 300],
                };
                world
                    .outputs
                    .push((0, r.position(), right, crate::action::Command::Shake(shake)));
                if IsMyControlObject(r)
                    && let Some((parameter, data)) = h.blood(&mut Values {
                        skills: &r.skills,
                        modifier,
                    })
                {
                    let mut pos = r.position();
                    pos[0] += if right { 123 } else { -123 };
                    pos[1] += 1;
                    let id = world.create_at_level(
                        self.objects[&SUB].clone(),
                        pos.map(|x| x as f32),
                        right,
                        r.resources.now_ms,
                        parameter,
                    )?;
                    let obj = world
                        .instances
                        .iter_mut()
                        .find(|o| o.id == id)
                        .context("missing hop object")?;
                    obj.apply_creation_data(&data)?;
                    obj.emit_independent(r.resources.now_ms, &mut world.effects)?;
                    if let Some(owner) = r.network_identity {
                        let p = StationaryObjectPacket {
                            owner: Some(owner),
                            identity: obj.local_identity(),
                            index: SUB,
                            parameter,
                            position: pos.map(|x| x as i16),
                            direction: if right {
                                ObjectDirection::Right
                            } else {
                                ObjectDirection::Left
                            },
                            data,
                        };
                        obj.stationary_creation =
                            Some(Box::new(crate::passive_object::StationaryCreation::Hop(p)));
                    }
                }
            }
        }
        // 789E0A..789E26 迟帧也只检查一次。仅最后一次事件更换末击 ATK。
        if let Some(attacks) = &mut h.attacks && attacks.isOnEvent(t) {
            if attacks.isEnd() {
                r.resources.install_attack_info(Some(self.attacks[&26]))?;
                SetCurrentAttackBonusRate(
                    &mut r.resources.motions.attack,
                    Values {
                        skills: &r.skills,
                        modifier,
                    }
                    .percent(ID, 0)
                        - 100,
                );
                r.resources.weapon_attack(0, 2);
            } else {
                r.resources.motions.hit_history.reset_for_attack();
            }
        }
        Ok(())
    }
    /// 944CEE 只接收有血气旺盛且当前跳跃段允许的落地对象。
    pub(super) fn receive_hop(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let p = StationaryObjectPacket::<16>::decode_body(body)?;
        if IsMyControlObject(r)
            || self.hop.received
            || p.owner.is_none()
            || p.owner != r.network_identity
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || !p.direction.horizontal()
            || GetState(&r.action).job::<State>() != Some(State::HopSmash)
            || world
                .instances
                .iter()
                .any(|o| o.local_identity() == p.identity)
            || self.hop.blood(&mut Values {
                skills: &r.skills,
                modifier,
            }) != Some((p.parameter, p.data))
        {
            return Ok(false);
        }
        let id = world.create_stationary(
            self.objects[&SUB].clone(),
            p.position.map(i32::from),
            p.direction.initial_right(),
            p.parameter,
            now,
            (p.identity[0], Some(p.identity[1])),
        )?;
        let obj=world.instances.iter_mut().find(|o| o.id == id).context("missing hop replica")?;
        obj.apply_creation_data(&p.data)?;
        obj.emit_independent(now,&mut world.effects)?;
        self.hop.received = true;
        Ok(true)
    }
}

#[cfg(test)]
include!("attack_test.rs");
