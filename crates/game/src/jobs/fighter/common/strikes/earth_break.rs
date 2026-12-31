//! 6F3E9F、6E475A 的跃进与两次 4FA8F0。命中、附层、翻转和结束沿用 CNEarthBreak。
use crate::character::movement_control::RateSource;
use crate::global::animation::GetFrameStartTime;
use crate::global::motion::{FindLastMovablePos, GetUniformVelocity};
use crate::global::object::{GetDirection, GetState, GetZPos, IsMyControlObject};
use crate::global::skill::{
    GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel,
};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::{
    action::{Command, Key},
    numeric::truncate_i32,
    passive_object::{ObjectDefinition, ObjectSpawn, StationaryCreation},
    random::interpolate_curve,
};
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket, passive_network};
use std::sync::Arc;

const OBJECTS: [u16; 2] = [21031, 21032];

pub(super) struct EarthBreak {
    templates: [Arc<ObjectDefinition>; 2],
    layer: usize,
    start: [i32; 3],
    distance: [i32; 3],
    recovery: i32,
    landed: bool,
    received: [bool; 2],
    peer_position: Option<[i16; 3]>,
}

impl EarthBreak {
    /// 6F4000 使用主体缓存，21031/21032 单独装入各自的 OBJ、ATK 和 ETC。
    pub(super) fn load(
        pvf: &Archive,
        fx: &mut Vec<EffectAnimation>,
        now: i32,
        first: usize,
    ) -> Result<Self> {
        Ok(Self {
            templates: [
                Arc::new(ObjectDefinition::load(pvf, u32::from(OBJECTS[0]))?),
                Arc::new(ObjectDefinition::load(pvf, u32::from(OBJECTS[1]))?),
            ],
            layer: layers(
                pvf,
                fx,
                &["character/fighter/effect/animation/earthbreakhit.ani"],
                now,
                first,
            )?,
            start: [0; 3],
            distance: [0; 3],
            recovery: 0,
            landed: false,
            received: [false; 2],
            peer_position: None,
        })
    }

    /// 原 05 只发送纵向键，位移端点与动作结束后的恢复时间在双方分别从 SKL 锁存。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        vertical: i32,
        req: ActionEntryRequest,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        let s = GetSkill(&r.skills, EARTH)
            .filter(|s| s.level > 0)
            .context("unlearned EarthBreak")?;
        self.distance = [
            GetIntData(s, 0, Some(m)),
            match vertical {
                2 => -GetIntData(s, 2, Some(m)),
                3 => GetIntData(s, 2, Some(m)),
                _ => 0,
            },
            GetIntData(s, 1, Some(m)),
        ];
        self.start = r.position();
        self.recovery = GetLevelData(s, 4, s.level, Some(m));
        self.landed = false;
        self.received = [false; 2];
        self.peer_position = None;
        basic::begin_extra(r, 66, None)?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Attack as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::finish_motion(r, req)?;
        r.resources.play("FT_JUMP");
        Ok(())
    }

    /// 6E4907..6E4A49 的附加区。内圈的 FLOAT 是减一百的百分数，外圈写固定伤害。
    fn data(r: &CharacterRuntime, m: &mut SkillModifierChain, index: usize) -> Result<[u8; 9]> {
        let s = GetSkill(&r.skills, EARTH)
            .filter(|s| s.level > 0)
            .context("EarthBreak not learned")?;
        let mut data = [0; 9];
        let amount = if index == 0 {
            data[0] = 1;
            GetAttackBonusRate(s, 0, Some(m)).wrapping_sub(100)
        } else {
            GetPower(s, 1, Some(m))
        };
        data[1..5].copy_from_slice(&(amount as f32).to_le_bytes());
        data[5..7].copy_from_slice(&(GetLevelData(s, 2, s.level, Some(m)) as u16).to_le_bytes());
        data[7..9].copy_from_slice(&(GetLevelData(s, 3, s.level, Some(m)) as u16).to_le_bytes());
        Ok(data)
    }

    /// 4FA8F0 → 4FA3A0 定点创建，64E0D0 在实例上写数据。15 副本不再排队发布。
    fn spawn(
        &self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        slot: usize,
        packet: StationaryObjectPacket<9>,
        peer: bool,
    ) -> Result<()> {
        let id = w.stationary_with_binding(
            ObjectSpawn {
                definition: self.templates[slot].clone(),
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
            .context("missing CNEarthBreak")?;
        obj.apply_creation_data(&packet.data)?;
        if !peer && packet.owner.is_some() {
            obj.stationary_creation = Some(Box::new(StationaryCreation::EarthBreak(packet)));
        }
        Ok(())
    }

    /// 6E477B 对主体帧一、二、四求实际时间。XY 逐轴检查碰撞，落地帧只写 Z，不能补齐被阻挡的位移。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        map: Option<&CNRDMap>,
        objects: &[PassiveObjectCollision],
    ) -> Result<()> {
        let body = r
            .resources
            .current_motion()
            .context("missing EarthBreak motion")?
            .1;
        let t = body.frame_start_ms.wrapping_add(body.frame_elapsed_ms());
        let duration =
            truncate_i32(f64::from(body.clip.duration_ms()) / f64::from(body.speed_percent) * 100.);
        if !self.landed {
            let [begin, apex, end] = [1, 2, 4].map(|i| GetFrameStartTime(body, i));
            let right = GetDirection(&r.resources) == Direction::Right;
            let sign = if right { 1 } else { -1 };
            if t < begin {
                return Ok(());
            }
            if t < end {
                for axis in 0..2 {
                    let d =
                        GetUniformVelocity(0., self.distance[axis] as f32, t - begin, end - begin);
                    let goal = self.start[axis].wrapping_add(if axis == 0 { d * sign } else { d });
                    r.physics.axes[axis].position =
                        FindLastMovablePos(r, axis, goal, map, objects) as f32;
                }
                let height = self.distance[2] as f32;
                let z = if t < apex {
                    interpolate_curve(0., height, t - begin, apex - begin, true)
                } else {
                    interpolate_curve(height, 0., t - apex, end - apex, false)
                };
                r.physics.axes[2].position = truncate_i32(z) as f32;
                return Ok(());
            }
            self.landed = true;
            r.resources.play("FT_KMKANG");
            r.resources.play("FLAMES_EXPLOSION");
            r.physics.axes[2].position = 0.;
            if IsMyControlObject(r) {
                let [x, y, _] = r.position();
                for (slot, index) in OBJECTS.into_iter().enumerate() {
                    if !w.permits_creation(r.network_identity.map(Key::Character), index.into()) {
                        continue;
                    }
                    let packet = StationaryObjectPacket {
                        owner: r.network_identity,
                        identity: [u16::MAX, 0],
                        index,
                        parameter: 0,
                        direction: right.into(),
                        position: [(x + 50 * sign) as i16, (y + 15) as i16, 0],
                        data: Self::data(r, m, slot)?,
                    };
                    self.spawn(r, w, slot, packet, false)?;
                }
            }
            if let Some(shake) = GetSkill(&r.skills, EARTH).and_then(|s| s.shake_screen(-1)) {
                w.outputs
                    .push((0, r.position(), right, Command::Shake(shake)));
            }
            fx.attach_melee_range(r, 1., [0; 2], self.layer..self.layer + 1)?;
        }
        if IsMyControlObject(r) && t >= duration.wrapping_add(self.recovery) {
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
        }
        Ok(())
    }
}

impl Strikes {
    /// 05 在该帧的 04 之前抵达。6E477B 第一帧开始插值前，起点应取控制席的地面位置。
    pub(in crate::jobs) fn sync_earth_origin(&mut self, r: &CharacterRuntime) {
        if GetState(&r.action).job::<State>() == Some(State::EarthBreak)
            && !self.earth.landed && self.earth.peer_position.is_none()
            && GetZPos(r) == 0
            && let Some((_, body)) = r.resources.current_motion()
            && body.frame_start_ms.wrapping_add(body.frame_elapsed_ms())
                < GetFrameStartTime(body, 1)
        {
            self.earth.start = r.position();
        }
    }

    /// 两条可靠 15 可能先于接收端的第四帧。检查施放状态、位移范围、完整载荷、同一落点及每种对象的唯一性。
    pub(in crate::jobs) fn receive(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: StationaryObjectPacket<9>,
        seat: u8,
    ) -> Result<bool> {
        let Some(slot) = OBJECTS.iter().position(|&id| id == p.index) else {
            return Ok(false);
        };
        let h = &mut self.earth;
        let Some(owner) = r.network_identity else {
            return Ok(false);
        };
        let right = GetDirection(&r.resources) == Direction::Right;
        if IsMyControlObject(r)
            || GetState(&r.action).job::<State>() != Some(State::EarthBreak)
            || p.owner != Some(owner)
            || p.parameter != 0
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.identity == owner
            || h.received[slot]
            || p.direction != ObjectDirection::from(right)
            || p.position[2] != 0
            || h.peer_position
                .is_some_and(|position| position != p.position)
            || w.instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
            || !w.permits_creation(Some(Key::Character(owner)), p.index.into())
            || GetSkillLevel(&r.skills, EARTH) <= 0
            || p.data != EarthBreak::data(r, m, slot)?
        {
            return Ok(false);
        }
        let sign = if right { 1 } else { -1 };
        let displacement = [
            (i32::from(p.position[0]) - h.start[0]) * sign - 50,
            i32::from(p.position[1]) - h.start[1] - 15,
        ];
        if displacement
            .into_iter()
            .enumerate()
            .any(|(axis, d)| !(h.distance[axis].min(0)..=h.distance[axis].max(0)).contains(&d))
        {
            return Ok(false);
        }
        let position = p.position;
        h.spawn(r, w, slot, p, true)?;
        h.received[slot] = true;
        h.peer_position = Some(position);
        Ok(true)
    }
}
