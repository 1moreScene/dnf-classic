//! 844EA0 的投掷附加效果。状态 17 的主体先结束，受体仍须独立推进到落地。
use crate::character::damage::FallKind;
use crate::global::motion::{GetVelocity, IsMovablePosCollisionObject};
use crate::global::object::{GetObjectWeight, GetState, GetZPos, IsMyControlObject};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::character::state::{CharacterState, GravityMode};
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket, passive_network};

/// 844096 在被抛者名下创建空附加区预警，不等同于技能使用的有附加区报文。
pub(super) const THROW_WARNING: u16 = crate::passive_object::MAGIC_TARGET_WARNING as u16;

pub(super) struct Throw {
    target: [u16; 2],
    phase: Phase,
}
enum Phase {
    Contact,
    Rising(i32),
    Suspended(i32),
    Falling,
    Received([i16; 2]),
}

/// 6B5A7C 将创建参数拆为网络号和对象号。
pub(super) fn packed(id: [u16; 2]) -> i32 {
    i32::from(id[0]) << 16 | i32::from(id[1])
}

impl Throw {
    /// 17 只登记抓中的受体，尚未到抛出帧时不改变重力。
    pub(super) fn new(target: [u16; 2]) -> Self {
        Self {
            target,
            phase: Phase::Contact,
        }
    }
    /// 8429B0 从抛出而非离开屏幕的时刻启动七秒计时。
    pub(super) fn launch(&mut self, now: i32) {
        self.phase = Phase::Rising(now);
    }
}

/// 6B5C9C 取第一个四字节参数。6B5E39 的缺省重量分界和修正来自同一个构造器。
fn bind_body(player: &mut PlayerCharacter, target: [u16; 2], value: u32) -> Result<()> {
    let o = player
        .objects
        .instances
        .last_mut()
        .context("missing thrown body")?;
    let r = &player.runtime;
    let key = packed(target) as u32;
    o.install_body_hit(key, key, value, GetObjectWeight(&r.resources.attributes))?;
    o.follow_thrown_body(r)
}

impl Battle {
    /// 843E00…84413A 状态四在本席进入后，由角色控制端选取队伍顺序中第一位其他角色。
    pub(super) fn advance_thrown(
        &mut self,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        let Some(id) = player.runtime.network_identity else {
            return Ok(());
        };
        if !IsMyControlObject(&player.runtime) {
            return Ok(());
        }
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.native.thrown.as_ref().is_some_and(|t| t.target == id))
        else {
            return Ok(());
        };
        let Some(t) = m.native.thrown.as_mut() else {
            return Ok(());
        };
        let r = &mut player.runtime;
        if matches!(t.phase, Phase::Contact | Phase::Received(..)) {
            return Ok(());
        }
        if r.hp.dead || GetState(&r.action) != CharacterState::Damage {
            if std::mem::take(&mut r.throw_hidden) {
                r.resources.motions.set_shadow(true);
                player.effects.camouflaged = false;
            }
            m.native.thrown = None;
            return Ok(());
        }
        match t.phase {
            Phase::Rising(start) if GetZPos(r) > 480 => {
                r.action.SetZAccel(
                    GravityMode::WeightAdjusted,
                    0,
                    &mut r.physics,
                    &mut r.resources,
                )?;
                for axis in 0..3 {
                    r.physics.assign_motion(axis, 0., 0)?;
                }
                r.resources.motions.set_shadow(false);
                r.throw_hidden = true;
                player.effects.camouflaged = true;
                t.phase = Phase::Suspended(start);
            }
            Phase::Rising(_) if GetZPos(r) == 0 && GetVelocity(&r.physics, 2) <= 0. => {
                m.native.thrown = None
            }
            Phase::Suspended(start) if now.wrapping_sub(start) >= 7000 => {
                r.throw_hidden = false;
                player.effects.camouflaged = false;
                r.action.SetZAccel(
                    GravityMode::WeightAdjusted,
                    0,
                    &mut r.physics,
                    &mut r.resources,
                )?;
                t.phase = Phase::Falling;
            }
            Phase::Falling => {
                let [x, y, z] = r.position();
                let point = self
                    .roster
                    .members
                    .iter()
                    .flatten()
                    .find_map(|&actor| {
                        others
                            .iter()
                            .find(|p| p.runtime.network_identity == Some([0x111, actor]))
                            .map(|p| p.runtime.position())
                    })
                    .unwrap_or([x, y, z]);
                let mut foot = r.collision_footprint();
                foot.position[2] = 480;
                let [x, y] = crate::global::motion::SimpleMoveToNearMovablePos([point[0], point[1]], 480, |a, b| {
                    let mut f = foot;
                    f.position[0] = a;
                    f.position[1] = b;
                    IsMovablePosCollisionObject(map, &f, r.floating_height, &[])
                })
                .unwrap_or([x, y]);
                r.physics.axes[0].position = x as f32;
                r.physics.axes[1].position = y as f32;
                r.resources.motions.set_shadow(true);
                r.resources.play("FALL_DOWN");
                let online = !others.is_empty();
                if AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Damage,
                    FallKind::Power.impact(0, 0),
                    3,
                    true,
                ) {
                    player.apply_state_notification(online.then_some(&mut self.summons.created))?;
                }
                let seat = self
                    .roster
                    .members
                    .iter()
                    .position(|n| *n == Some(id[1]))
                    .context("missing thrown seat")?;
                let net = passive_network(seat as u8);
                let defs = &m.data.attack_motion.stationary;
                let pos = [x, y, z];
                let uid = player.objects.create_stationary(
                    defs[&THROWN_BODY].clone(),
                    pos,
                    true,
                    packed(id),
                    now,
                    (net, None),
                )?;
                bind_body(player, id, 255)?;
                if online {
                    self.summons.created.push(
                        StationaryObjectPacket {
                            owner: Some(id),
                            identity: [net, uid as u16],
                            index: THROWN_BODY,
                            parameter: packed(id),
                            direction: ObjectDirection::Neutral,
                            position: pos.map(|v| v as i16),
                            data: 255u32.to_le_bytes(),
                        }
                        .message(),
                    );
                }
                let uid = player.objects.create_stationary(
                    defs[&THROW_WARNING].clone(),
                    [x, y, 0],
                    false,
                    1,
                    now,
                    (net, None),
                )?;
                if online {
                    self.summons.created.push(
                        StationaryObjectPacket {
                            owner: Some(id),
                            identity: [net, uid as u16],
                            index: THROW_WARNING,
                            parameter: 1,
                            direction: ObjectDirection::Left,
                            position: [x as i16, y as i16, 0],
                            data: [],
                        }
                        .message(),
                    );
                }
                m.native.thrown = None;
            }
            _ => {}
        }
        Ok(())
    }

    /// 944CEE 由发射席登记身体和无子对象预警，后者必须与身体使用同一落点。
    pub fn receive_thrown(
        &mut self,
        player: &mut PlayerCharacter,
        seat: u8,
        body: &[u8],
        map: &CNRDMap,
        now: i32,
    ) -> Result<Option<bool>> {
        let Some(id @ [0x111, actor]) = player.runtime.network_identity else {
            return Ok(None);
        };
        let Some(i) = self
            .monsters
            .iter()
            .position(|m| m.native.thrown.as_ref().is_some_and(|t| t.target == id))
        else {
            return Ok(None);
        };
        let h = dnf_protocol::peer::PassiveObjectHeader::decode(body)?;
        let net = passive_network(seat);
        if h.owner != Some(id)
            || actor == self.local_actor()
            || self.roster.members.get(seat as usize) != Some(&Some(actor))
            || h.identity[0] != net
            || h.identity[1] == u16::MAX
            || self.has_object(h.identity)
            || player
                .objects
                .instances
                .iter()
                .any(|o| o.peer_id == Some(h.identity))
        {
            return Ok(Some(false));
        }
        let m = &mut self.monsters[i];
        let t = m.native.thrown.as_mut().unwrap();
        let defs = &m.data.attack_motion.stationary;
        if h.index == THROWN_BODY {
            let Ok(p) = StationaryObjectPacket::<4>::decode_body(body) else {
                return Ok(Some(false));
            };
            let [x, y, z] = p.position.map(i32::from);
            if !matches!(t.phase, Phase::Contact)
                || p.parameter != packed(id)
                || p.direction != ObjectDirection::Neutral
                || p.data != 255u32.to_le_bytes()
                || !(0..map.columns() as i32 * 16).contains(&x)
                || !(0..map.rows() as i32 * 12).contains(&y)
                || z < 0
                || GetState(&player.runtime.action) != CharacterState::Damage
            {
                return Ok(Some(false));
            }
            player.objects.create_stationary(
                defs[&THROWN_BODY].clone(),
                [x, y, z],
                true,
                p.parameter,
                now,
                (net, Some(p.identity[1])),
            )?;
            bind_body(player, id, u32::from_le_bytes(p.data))?;
            t.phase = Phase::Received([p.position[0], p.position[1]]);
        } else if h.index == THROW_WARNING {
            let Phase::Received([x, y]) = t.phase else {
                return Ok(None);
            };
            let Ok(p) = StationaryObjectPacket::<0>::decode_body(body) else {
                return Ok(Some(false));
            };
            if p.parameter != 1 || p.position != [x, y, 0] || p.direction != ObjectDirection::Left {
                return Ok(Some(false));
            }
            player.objects.create_stationary(
                defs[&THROW_WARNING].clone(),
                p.position.map(i32::from),
                false,
                1,
                now,
                (net, Some(p.identity[1])),
            )?;
            m.native.thrown = None;
        } else {
            return Ok(None);
        }
        Ok(Some(true))
    }
}
