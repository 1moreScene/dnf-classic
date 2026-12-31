//! 73E260、73E7DB、73EA30、73F59C、74105D、742520…7430BF。每帧只由控制席提交下一状态。
use crate::character::damage::FallKind;
use crate::jobs::constants::mage as skill_id;
use crate::global::motion::{GetOppositeDirection, GetVelocity};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::GetIntData;
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::passive_object::device;

impl Devices {
    /// 73A58B 与 69054E 一次触发三次独立爆炸，方向随机数只由原控制席取得。
    pub(super) fn explode(
        &self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        index: u16,
        origin: [i32; 3],
    ) -> Result<()> {
        let positions = if index == 23051 {
            [(-50, 50), (30, 80), (60, 40)]
        } else {
            [(-36, 20), (18, 55), (0, 140)]
        };
        for (dx, dz) in positions {
            let right = r.damage.random_value() % 2 != 0;
            self.create(
                r,
                m,
                w,
                index,
                [
                    origin[0] + if self.right { dx } else { -dx },
                    origin[1],
                    origin[2] + dz,
                ],
                right,
            )?;
        }
        Ok(())
    }

    /// 装置的生命周期可超过施术者状态。按原实例号取出事件，再经公共创建函数登记派生物。
    fn objects(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        if self.templates.is_empty() || w.instances.is_empty() {
            return Ok(());
        }
        if self.active == Some(skill_id::FUSION_CRAFT) && self.stage == DEVICE_OPERATE {
            self.fusion_children(r, m, w)?;
        }
        if !IsMyControlObject(r) {
            return Ok(());
        }
        if self.active == Some(skill_id::FLUORE_COLLIDER)
            && let Some(owner) = r.network_identity
        {
            w.collider_targets(owner, r.resources.now_ms, &mut self.notifications)?;
        }
        if self.active == Some(skill_id::FUSION_CRAFT)
            && let Some(owner) = r.network_identity
        {
            w.fluore_targets(owner, r.resources.now_ms, &mut self.notifications)?;
        }
        let mut events = Vec::new();
        for o in &mut w.instances {
            if o.dead
                || !o.isMyControlObject()
                || !matches!(o.definition.index, device::ANTI_GRAVITY_STARTER | device::MEGA_DRILL | device::FLUORE_COLLIDER | device::HEATING_FURNACE | 23058)
            {
                continue;
            }
            if let Some(kind) = o.take_device_event() {
                events.push((o.id, kind, o.position(), o.motion.right, o.level));
            }
        }
        for (id, kind, mut at, right, grade) in events {
            match kind {
                23050 => {
                    self.notify(
                        w.instances
                            .iter()
                            .find(|o| o.id == id)
                            .and_then(|o| o.network_identity()),
                        crate::passive_object::device::GRAVITY_END,
                        [],
                    );
                    at[2] += 60;
                    self.create(r, m, w, 23050, at, right)?;
                }
                23053 => {
                    let mut landing = at;
                    landing[2] = 0;
                    if grade == 0 {
                        landing[0] += if right { 65 } else { -65 };
                    }
                    self.create(r, m, w, 23053, landing, right)?;
                    if grade != 0 {
                        continue;
                    }
                    self.drill_end(r, m, w, at)?;
                }
                23055 => self.explode(r, m, w, 23055, at)?,
                23057 | 23059..=23061 => self.furnace_explode(r, m, w, id, kind as u16, false)?,
                _ => continue,
            }
            if let Some(o) = w.instances.iter_mut().find(|o| o.id == id) {
                o.destroy()?;
            }
        }
        Ok(())
    }

    /// 73F59C 的钻车只接受横向，重复命中沿用主体攻击与历史，不再发一份物件攻击。
    fn drive(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
        elapsed: i32,
    ) -> Result<()> {
        if !self.looping && elapsed >= 1000 {
            self.looping = true;
            r.resources.stop_sound_group(28);
            r.resources
                .outputs
                .push(ActionOutput::StatusLoop("MEGA_DRILL_LOOP".into(), 28));
        }
        self.drill_work(r, m, e)?;
        if !IsMyControlObject(r) {
            if let Some(o) = w
                .instances
                .iter_mut()
                .rev()
                .find(|o| !o.dead && o.definition.index == device::MEGA_DRILL)
            {
                o.motion.position = r.position().map(|x| x as f32);
                o.motion.right = GetDirection(&r.resources) == MovementDirection::Right;
            }
            return Ok(());
        }
        let s = &r.skills.skills[&skill_id::MEGA_DRILL];
        let mut dir = r.resources.input_directions[0];
        if dir == GetOppositeDirection(GetDirection(&r.resources)) {
            dir = MovementDirection::Stopped;
        }
        if self.drive_direction != Some(dir) {
            let speed = GetVelocity(&r.physics, 0).abs() as i32;
            if dir == MovementDirection::Stopped {
                let decel = GetIntData(s, 12, Some(m));
                basic::decelerate(r, 0, speed, decel)?;
                basic::directions(
                    r,
                    [
                        self.drive_direction.unwrap_or(dir),
                        MovementDirection::Stopped,
                    ],
                )?;
            } else {
                use crate::character::{
                    movement::MovementAxisParameters, movement_control::MovementAxisControl,
                };
                let start = speed.max(GetIntData(s, 9, Some(m)));
                let max = GetIntData(s, 10, Some(m));
                let acceleration = GetIntData(s, 11, Some(m));
                let duration = (max - start)
                    .wrapping_mul(1000)
                    .checked_div(acceleration)
                    .context("invalid drill acceleration")?;
                r.movement.SetStaticMoveInfo(
                    0,
                    MovementAxisControl {
                        parameters: MovementAxisParameters {
                            straight_speed: start,
                            diagonal_speed: start,
                            acceleration,
                        },
                        accept_direction_input: false,
                        stop_at_zero_velocity: false,
                    },
                    &mut r.physics,
                )?;
                basic::directions(r, [dir, MovementDirection::Stopped])?;
                r.physics.set_acceleration_remaining(0, duration)?;
            }
            self.drive_direction = Some(dir);
        }
        let pos = r.position();
        let o = w
            .instances
            .iter_mut()
            .rev()
            .find(|o| !o.dead && o.definition.index == device::MEGA_DRILL);
        let stop =
            elapsed >= self.duration || o.as_ref().is_none_or(|o| o.hp.is_some_and(|hp| hp <= 0));
        if let Some(o) = o {
            o.motion.position = pos.map(|v| v as f32);
            if stop {
                o.destroy()?;
            }
        }
        if stop && !self.ended {
            self.ended = true;
            self.drill_end(r, m, w, pos)?;
            AddSetStatePacketActiveObject(
                &mut r.queue,
                CharacterState::Damage,
                FallKind::Distance.impact(0, 20),
                0,
                true,
            );
        }
        Ok(())
    }

    /// 742B9A、742FBD 安装与使用之间等待物件的状态门。物件被拦截时按原一秒超时收招。
    fn ready(
        &self,
        r: &mut CharacterRuntime,
        w: &ObjectWorld,
        index: u32,
        next: MageState,
        elapsed: i32,
    ) {
        let object = w
            .instances
            .iter()
            .rev()
            .find(|o| !o.dead && o.definition.index == index);
        if let Some(o) = object {
            if o.machine_ready() {
                let args = if next == MegaDrill {
                    o.position()[..2].to_vec()
                } else {
                    Vec::new()
                };
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::for_job(next),
                    args,
                    0,
                    true,
                );
            }
        } else if elapsed >= 1000 {
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
        }
    }

    /// 73EA30 在每个制作节点切换主体与附层。观察席不再自行创建装置。
    fn craft(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
        elapsed: i32,
    ) -> Result<()> {
        if elapsed >= FUSION_ENDS[self.fusion] {
            if self.fusion + 1 < FUSION_ENDS.len() {
                self.fusion_stage(r, m, e, w, self.fusion + 1)?;
            } else if IsMyControlObject(r) {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    true,
                );
            }
        }
        Ok(())
    }

    /// 装置状态与首次施法均使用公共状态时钟，停顿不重启已进入的动作。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        self.objects(r, m, w)?;
        self.fusion_recoil(r, e, w)?;
        if self.pending_exit {
            self.pending_exit = false;
            for o in &mut w.instances {
                if !o.dead {
                    o.finish_fusion_device(r.resources.now_ms);
                    if o.definition.index == device::FUSION_END {
                        o.finish_pluto(r.resources.now_ms)?;
                    }
                }
            }
            if IsMyControlObject(r) {
                for o in &mut w.instances {
                    if !o.dead && matches!(o.definition.index, device::MEGA_DRILL | device::FLUORE_COLLIDER | device::HEATING_FURNACE) {
                        o.destroy()?;
                    }
                }
            }
        }
        let Some(id) = self.active else { return Ok(()) };
        if crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        let elapsed = ChargeTime::elapsed(&r.resources);
        if id == skill_id::MEGA_DRILL && GetState(&r.action) == CharacterState::Casting {
            if IsMyControlObject(r)
                && r.casting
                    .is_some_and(|c| c.skill == skill_id::MEGA_DRILL && c.phase == CastingPhase::Casting)
            {
                self.ready(r, w, device::MEGA_DRILL, MegaDrill, elapsed);
            }
            return Ok(());
        }
        let Some(state) = GetState(&r.action).job::<MageState>() else {
            return Ok(());
        };
        if state == MegaDrill {
            return self.drive(r, m, e, w, elapsed);
        }
        if state == FusionCraft && self.stage == DEVICE_OPERATE {
            return self.craft(r, m, e, w, elapsed);
        }
        if !IsMyControlObject(r) {
            return Ok(());
        }
        let mut args = None;
        match state {
            AntiGravityStarter => match self.stage {
                DEVICE_PREPARE | DEVICE_OPERATE if elapsed >= self.duration => args = Some(vec![self.stage + 1]),
                DEVICE_CREATE => args = Some(vec![DEVICE_RELEASE, GetIntData(&r.skills.skills[&skill_id::ANTI_GRAVITY_STARTER], 6, Some(m))]),
                DEVICE_RELEASE if elapsed >= self.duration => {
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        CharacterState::Standing,
                        vec![],
                        0,
                        true,
                    );
                }
                _ => {}
            },
            FluoreColliderCast if self.stage == DEVICE_OPERATE => {
                self.ready(r, w, device::FLUORE_COLLIDER, FluoreCollider, elapsed)
            }
            HeatingFurnaceCast if self.stage == DEVICE_CREATE => {
                self.ready(r, w, device::HEATING_FURNACE, HeatingFurnace, elapsed)
            }
            HeatingFurnaceCast | FluoreColliderCast if elapsed >= self.duration => {
                args = Some(vec![self.stage + 1])
            }
            HeatingFurnace | FluoreCollider => {
                let index = if state == HeatingFurnace {
                    device::HEATING_FURNACE
                } else {
                    device::FLUORE_COLLIDER
                };
                if let Some(o) = w
                    .instances
                    .iter_mut()
                    .rev()
                    .find(|o| !o.dead && o.definition.index == index)
                {
                    if id == skill_id::FLUORE_COLLIDER {
                        self.collider_work(r, m, w)?;
                    } else {
                        let slot = o.id;
                        if self.jump {
                            self.jump = false;
                            self.furnace_explode(
                                r,
                                m,
                                w,
                                slot,
                                if self.grade == 2 { 23061 } else { 23057 },
                                true,
                            )?;
                            if let Some(o) = w.instances.iter_mut().find(|o| o.id == slot) {
                                o.destroy()?;
                            }
                        } else {
                            self.furnace_work(r, m, w, slot)?;
                        }
                    }
                } else if state == HeatingFurnace {
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        CharacterState::Standing,
                        vec![],
                        0,
                        true,
                    );
                } else {
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        CharacterState::Damage,
                        FallKind::Distance.impact(0, 20),
                        0,
                        true,
                    );
                }
            }
            FusionCraft
                if r.resources
                    .motions
                    .motion_snapshot()
                    .is_some_and(|a| a.finished) =>
            {
                args = Some(vec![DEVICE_OPERATE])
            }
            _ => {}
        }
        if let Some(args) = args {
            AddSetStatePacketActiveObject(&mut r.queue, GetState(&r.action), args, 1, true);
        }
        Ok(())
    }
}
