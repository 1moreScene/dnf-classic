//! 地下城通知 32 的复活冲击波走普通 15h，不重复投递生命或物品消息。
use crate::global::object::{GetDirection, IsMyControlObject};
use super::PlayerCharacter;
use crate::{
    action::Key,
    character::{movement::MovementDirection, runtime::DefenseEvent},
    passive_object::{ObjectDefinition, ObjectSpawn},
};
use anyhow::{Context, Result};
use dnf_protocol::peer::{StationaryObjectPacket, passive_network};
use dnf_pvf::Archive;
use std::sync::Arc;

// 42B7ED、42B7EF。6B5957 的模式二跳过保护，模式三还关闭冲击波的攻击。
const BLAST: u16 = 48001;
const REVIVAL: i32 = 1;

/// 同一份 PVF 的各席共用 48001 的声明，物件编号、动画时钟和攻击判定仍按次创建。
#[derive(Clone)]
pub struct RevivalBlast(Arc<ObjectDefinition>);

impl RevivalBlast {
    /// 在读图时解析编号表、OBJ 和附层，避免通知 32 和对等包 15h 在战斗帧同步重读。
    pub fn load(pvf: &Archive) -> Result<Self> {
        Ok(Self(Arc::new(ObjectDefinition::load(pvf, BLAST.into())?)))
    }

    /// 按工厂安装的实际附层预读画面，客户端不再另存资源路径。
    pub fn animations(&self) -> impl Iterator<Item = &str> {
        self.0.blast_animations()
    }
}

impl PlayerCharacter {
    /// 42B7C7 把复活者放回地面。42B7D6 按控制权创建，接收席等待实际的对象编号。
    pub fn revival_blast(&mut self, blast: &RevivalBlast, seat: u8, now: i32) -> Result<()> {
        let r = &mut self.runtime;
        r.physics.axes[2].position = 0.;
        let owner = r.network_identity.context("missing revival owner")?;
        self.objects.awaiting_revival_blast = !IsMyControlObject(r);
        if IsMyControlObject(r) {
            let net = passive_network(seat);
            let spawn = ObjectSpawn {
                definition: blast.0.clone(),
                level: REVIVAL,
                master: Some(Key::Character(owner)),
            };
            let right = GetDirection(&r.resources) == MovementDirection::Right;
            let id = self
                .objects
                .send_child(owner, net, spawn, r.position(), right.into(), now)?;
            self.objects.published.insert([net, id.try_into()?]);
        } else {
            return Ok(());
        }
        // 6B5961、6B597B 立即关闭来源的受击框，2000 毫秒后由公共事件队列恢复。
        r.start_defense_event(DefenseEvent::DisableDamageBox, 2000)
    }

    /// 944CEE 的角色来源与怪物来源分开。位置取控制端落点，角色移动后仍由 6B5230 跟随。
    pub fn receive_revival_blast(
        &mut self,
        blast: &RevivalBlast,
        packet: &StationaryObjectPacket<0>,
        seat: u8,
        now: i32,
    ) -> Result<Option<bool>> {
        if packet.index != BLAST
            || packet.parameter != REVIVAL
            || packet.owner.is_none()
            || packet.owner != self.runtime.network_identity
        {
            return Ok(None);
        }
        if IsMyControlObject(&self.runtime)
            || !self.objects.awaiting_revival_blast
            || packet.identity[0] != passive_network(seat)
            || packet.identity[1] == u16::MAX
            || !packet.direction.horizontal()
            || packet.position[2] != 0
            || self
                .objects
                .instances
                .iter()
                .any(|o| o.network_identity() == Some(packet.identity))
        {
            return Ok(Some(false));
        }
        self.objects.create_stationary(
            blast.0.clone(),
            packet.position.map(i32::from),
            packet.direction.initial_right(),
            REVIVAL,
            now,
            (packet.identity[0], Some(packet.identity[1])),
        )?;
        self.objects.awaiting_revival_blast = false;
        self.runtime
            .start_defense_event(DefenseEvent::DisableDamageBox, 2000)?;
        Ok(Some(true))
    }
}

#[cfg(test)]
#[path = "revival_test.rs"]
mod tests;
