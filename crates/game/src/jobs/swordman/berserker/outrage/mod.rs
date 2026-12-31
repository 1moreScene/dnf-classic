//! 7906A2、797AF0、78969A。崩山裂地斩准备、跳斩与落地物件。

pub(super) const LEAP: i32 = 0;
pub(super) const SMASH: i32 = 1;

use crate::jobs::constants::swordman as skill_id;
use crate::character::movement_control::RateSource;
use crate::global::animation::GetFrameStartTime;
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, GetXPos, IsMyControlObject};
use super::*;
use crate::{
    numeric::truncate_i32,
    passive_object::StationaryCreation,
    random::interpolate_curve,
    world::{CNRDMap, PassiveObjectCollision},
};
pub(super) const LAYERS: [&str; 7] = [
    "outragebreak/sword_ready_ldodge",
    "outragebreak/sword_ready_none",
    "outragebreak/sword_slash_ldodge",
    "outragebreak/sword_slash_none",
    "outragebreak/sword_slash_impact_ldodge",
    "outragebreak/sword_slash_impact_none",
    "outragebreak/sword_slash_stone",
];

#[derive(Default)]
pub(super) struct OutRage {
    start: i32,
    distance: i32,
    height: i32,
    landed: bool,
    floor: i32,
    lava: i32,
    count: u8,
    parent: Option<u32>,
    child: bool,
}

impl OutRage {
    /// 78991E 在创建父物件前写入子物件伤害和次数。
    fn data(&self) -> [u8; 5] {
        let mut bytes = [0; 5];
        bytes[..4].copy_from_slice(&self.lava.to_le_bytes());
        bytes[4] = self.count;
        bytes
    }
}

/// 790711 崩山裂地斩的起手与快捷栏使用同一份修正后等级列。
pub(super) fn cost(v: &mut Values<'_>) -> i32 {
    v.level(skill_id::OUTRAGE_BREAK, 3)
}

impl Techniques {
    /// 790711 消耗只发生在准备动作。第二段沿用既有施放，即使中途血之狂暴耗尽也不重复扣费。
    pub(super) fn enter_outrage(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        req: &StateRequest,
    ) -> Result<()> {
        let &[phase @ (LEAP | SMASH)] = req.arguments.as_slice() else {
            anyhow::bail!("invalid outrage phase")
        };
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        ensure!(
            self.loaded.contains(&skill_id::OUTRAGE_BREAK) && v.rank(skill_id::OUTRAGE_BREAK) > 0 && !r.hp.dead,
            "unavailable outrage"
        );
        let cost = cost(&mut v);
        let bonus = v.percent(skill_id::OUTRAGE_BREAK, 0) - 100;
        if phase == LEAP {
            ensure!(r.common_skills.active(skill_id::FRENZY), "outrage requires frenzy");
            if IsMyControlObject(r) {
                ensure!(r.hp.value > cost, "insufficient outrage hp");
                r.request_hp(r.hp.value - cost, true)?;
            }
            self.outrage = OutRage::default();
            r.resources.play("OUTRAGE_READY");
        } else {
            ensure!(
                r.action.state == req.state && self.phase == LEAP,
                "outrage without preparation"
            );
            self.outrage = OutRage {
                start: GetXPos(r),
                distance: v.fixed(skill_id::OUTRAGE_BREAK, 0),
                height: v.fixed(skill_id::OUTRAGE_BREAK, 1),
                floor: v.damage(skill_id::OUTRAGE_BREAK, 1),
                lava: v.damage(skill_id::OUTRAGE_BREAK, 2),
                count: v.fixed(skill_id::OUTRAGE_BREAK, 3).try_into()?,
                ..Default::default()
            };
        }
        self.phase = phase;
        basic::begin_extra(
            r,
            66 + phase as usize,
            (phase == SMASH).then_some(self.attacks[&57]),
        )?;
        r.action.current_attack_skill = skill_id::OUTRAGE_BREAK;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Attack as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        if phase == SMASH {
            SetCurrentAttackBonusRate(&mut r.resources.motions.attack, bonus);
        }
        basic::finish_motion(r, ActionEntryRequest::from(req))?;
        for i in 0..2 {
            self.attach(
                &r.resources,
                fx,
                LAYERS[phase as usize * 2 + i],
                i as i32 + 1,
                [0; 2],
            )?;
        }
        Ok(())
    }

    /// 7896E6 的 X 线性插值通过地图碰撞，Z 分两半调用 4D9B30，落地时只创建一份 20043。
    pub(crate) fn advance_outrage(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        map: Option<&CNRDMap>,
        objects: &[PassiveObjectCollision],
    ) -> Result<()> {
        if GetState(&r.action).job::<State>() == Some(State::OutRageBreak)
            && self.phase == SMASH
            && !self.outrage.landed
        {
            let m = r
                .resources
                .current_motion()
                .context("missing outrage body")?
                .1;
            let t = m.frame_start_ms + m.frame_elapsed_ms();
            let end = GetFrameStartTime(m, 5);
            let right = GetDirection(&r.resources) == Direction::Right;
            let sign = if right { 1 } else { -1 };
            let h = &self.outrage;
            if t < end {
                let dx = GetUniformVelocity(0., h.distance as f32, t, end);
                let z = if t < end / 2 {
                    interpolate_curve(0., h.height as f32, t, end / 2, true)
                } else {
                    interpolate_curve(h.height as f32, 0., t - end / 2, end / 2, false)
                };
                r.move_horizontal_to(h.start + sign * dx, map, objects);
                r.physics.axes[2].position = truncate_i32(z) as f32;
            } else {
                self.outrage.landed = true;
                r.physics.axes[2].position = 0.;
                r.resources.play("OUTRAGE_SWING");
                r.resources.play("CCRASH_CRASH");
                for (i, layer) in [3, 4, 6].into_iter().enumerate() {
                    self.attach(
                        &r.resources,
                        fx,
                        LAYERS[i + 4],
                        layer,
                        if layer == 6 { [121, 10] } else { [0; 2] },
                    )?;
                }
                w.outputs.push((
                    0,
                    r.position(),
                    right,
                    crate::action::Command::Shake([5, 300]),
                ));
                // 78983D、7899BE 施放者与接收者各播一轮碎石，只有控制端发出地裂对象。
                let mut pos = r.position();
                pos[0] += sign * 150;
                w.outputs.push((
                    0,
                    pos,
                    right,
                    crate::action::Command::Particle(
                        "character/swordman/effect/particle/outragebreak_stone_part.ptl".into(),
                        [0; 3],
                    ),
                ));
                if IsMyControlObject(r) {
                    self.spawn_outrage(r, w, pos, right, None, r.resources.now_ms, 20043)?;
                }
            }
        }
        if IsMyControlObject(r)
            && !self.outrage.child
            && let Some(id) = self.outrage.parent
            && let Some(o) = w.instances.iter().find(|o| o.id == id)
            && o.floor_erupting()
        {
            self.spawn_outrage(
                r,
                w,
                o.position(),
                o.motion.right,
                None,
                r.resources.now_ms,
                20044,
            )?;
        }
        Ok(())
    }

    /// 6478E6 到第二附层第四帧由控制端另行分配网络编号。子物件继承父物件的三轴位置。
    fn spawn_outrage(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        pos: [i32; 3],
        right: bool,
        identity: Option<[u16; 2]>,
        now: i32,
        index: u16,
    ) -> Result<()> {
        let def = self.objects[&index].clone();
        let h = &mut self.outrage;
        let parameter = if index == 20043 { h.floor } else { h.lava };
        let id = if let Some([net, obj]) = identity {
            w.create_stationary(def, pos, right, parameter, now, (net, Some(obj)))?
        } else {
            w.create_at_level(def, pos.map(|x| x as f32), right, now, parameter)?
        };
        let o = w
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing outrage object")?;
        if index == 20043 {
            h.parent = Some(id);
        } else {
            h.child = true;
            o.install_lava(h.count, now)?;
        }
        o.emit_independent(now, &mut w.effects)?;
        if identity.is_none()
            && let Some(owner) = r.network_identity
        {
            let direction = if right {
                ObjectDirection::Right
            } else {
                ObjectDirection::Left
            };
            let position = pos.map(|x| x as i16);
            let identity = o.local_identity();
            o.stationary_creation = Some(Box::new(if index == 20043 {
                StationaryCreation::OutRageFloor(StationaryObjectPacket {
                    owner: Some(owner),
                    identity,
                    index,
                    parameter,
                    position,
                    direction,
                    data: h.data(),
                })
            } else {
                StationaryCreation::OutRageBlood(StationaryObjectPacket {
                    owner: Some(owner),
                    identity,
                    index,
                    parameter,
                    position,
                    direction,
                    data: [h.count],
                })
            }));
        }
        Ok(())
    }

    /// 647500、647370 分读五字节和一字节，独立拒绝重复创建或替换子物件参数。
    pub(super) fn receive_outrage(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        body: &[u8],
        seat: u8,
        now: i32,
        index: u16,
    ) -> Result<bool> {
        let h = &self.outrage;
        let (owner, identity, pos, dir) = if index == 20043 {
            let p = StationaryObjectPacket::<5>::decode_body(body)?;
            if h.parent.is_some()
                || GetState(&r.action).job::<State>() != Some(State::OutRageBreak)
                || self.phase != SMASH
                || p.parameter != h.floor
                || p.data != h.data()
            {
                return Ok(false);
            }
            (p.owner, p.identity, p.position, p.direction)
        } else {
            let p = StationaryObjectPacket::<1>::decode_body(body)?;
            let Some(floor) = w.instances.iter().find(|o| Some(o.id) == h.parent) else {
                return Ok(false);
            };
            if h.child
                || p.parameter != h.lava
                || p.data != [h.count]
                || p.position.map(i32::from) != floor.position()
                || (p.direction == ObjectDirection::Right) != floor.motion.right
            {
                return Ok(false);
            }
            (p.owner, p.identity, p.position, p.direction)
        };
        if IsMyControlObject(r)
            || owner != r.network_identity
            || identity[0] != passive_network(seat)
            || identity[1] == u16::MAX
            || !dir.horizontal()
            || w.instances.iter().any(|o| o.local_identity() == identity)
        {
            return Ok(false);
        }
        self.spawn_outrage(
            r,
            w,
            pos.map(i32::from),
            dir == ObjectDirection::Right,
            Some(identity),
            now,
            index,
        )?;
        Ok(true)
    }
}
