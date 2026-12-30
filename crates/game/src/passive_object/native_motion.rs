//! 5228A0 的普通物理 04 与 942B3D→520F60 的对象消费者；不把追踪运动伪装成 PTL 09。
use super::*;
use dnf_protocol::peer::{MotionPacket, passive_network};

pub(super) struct Physics {
    sent: Option<(MotionPacket, i32)>,
    received: Option<MotionPacket>,
}

impl PassiveObject {
    /// 原派生类使用 522130 的普通三轴时启用公共物理收发，创建时不更改 15 的控制席位。
    pub(super) fn enable_native_physics(&mut self) {
        self.native_physics = Some(Physics {
            sent: None,
            received: None,
        });
    }

    /// +4C 返回同一物理实例，位置和速度由当前三轴读取，零加速度沿用通用初始化的无限剩余时间。
    fn native_motion_packet(&self, owner: Identity, room: [u8; 2]) -> Option<MotionPacket> {
        if self.dead || self.remote || self.native_physics.is_none() {
            return None;
        }
        Some(MotionPacket {
            object: self.peer_id?,
            owner,
            room,
            position: self.motion.position,
            velocity: self.motion.velocity,
            acceleration: [0,0,self.z_acceleration.unwrap_or(0)],
            remaining: [-1; 3],
            direction: self.motion.right.into(),
        })
    }
}

impl ObjectWorld {
    /// 增量按实际对象双标识查自己的基准，不能借同一发射者的另一颗物件继续解码。
    pub fn native_motion(&self, identity: Identity) -> Option<MotionPacket> {
        self.instances
            .iter()
            .find(|o| !o.dead && o.peer_id == Some(identity))?
            .native_physics
            .as_ref()?
            .received
    }

    /// 只有实际 15 创建席位发布物件物理；怪物 06 换主不把仍在场的旧发射物转给新席位。
    pub fn collect_native_motion(
        &mut self,
        owner: Identity,
        room: [u8; 2],
        seat: u8,
        now: i32,
        out: &mut Vec<PeerMessage>,
    ) {
        for o in &mut self.instances {
            if o.peer_id.is_none_or(|id| id[0] != passive_network(seat)) {
                continue;
            }
            let Some(packet) = o.native_motion_packet(owner, room) else {
                continue;
            };
            packet.collect(&mut o.native_physics.as_mut().unwrap().sent, now, out);
        }
    }

    /// 942BC4 查对象，942BD9 查房间，942C03 查实际控制者，最后交同一 520F60 物理记录。
    pub(crate) fn receive_native_motion(
        &mut self,
        sender: u16,
        seat: u8,
        packet: &MotionPacket,
    ) -> Result<Option<bool>> {
        let Some(o) = self
            .instances
            .iter_mut()
            .find(|o| o.peer_id == Some(packet.object) && o.native_physics.is_some())
        else {
            return Ok(None);
        };
        if o.dead
            || !o.remote
            || packet.owner != [0x111, sender]
            || packet.object[0] != passive_network(seat)
            || packet
                .position
                .into_iter()
                .chain(packet.velocity)
                .any(|v| !v.is_finite())
            || (packet.acceleration != [0,0,o.z_acceleration.unwrap_or(0)]
                && !o.accepts_hyunmoo_gravity(packet.acceleration))
            || packet.remaining != [-1; 3]
            || packet.direction > 4
        {
            return Ok(Some(false));
        }
        o.native_physics.as_mut().unwrap().received = Some(*packet);
        // 6AB333 的扑咬和 6AB7EE 的松口都在状态内部换重力，两端动画可能相差一帧。
        if o.additional.priest_field.is_some() {
            o.z_acceleration=(packet.acceleration[2]!=0).then_some(packet.acceleration[2]);
        }
        o.motion.position = packet.position;
        o.motion.velocity = packet.velocity;
        if packet.direction < 2 {
            o.motion.right = packet.direction == 1;
        }
        Ok(Some(true))
    }
}
