//! 69B030 在目标控制端请求创建，4A9980 仍按直接创建者查找新物件的控制端。
use super::*;
use crate::collision::CollisionBox;
use dnf_protocol::peer::StationaryObjectPacket;

pub(super) struct ContactChild {
    controller: u16,
    definition: Arc<ObjectDefinition>,
    packet: StationaryObjectPacket<4>,
}

impl ObjectWorld {
    /// 69ADA0 和 944FFD 的空附加数据路径。装备携带 PTL，不执行技能的 +374 参数覆盖。
    pub(crate) fn contact_creation(
        &mut self,
        i: usize,
        contact: &CollisionBox,
        controller: Option<u16>,
        local: bool,
        now: i32,
    ) -> Result<()> {
        let o = &mut self.instances[i];
        let factory::Class::LaunchJol { explosion, .. } = &o.definition.class else {
            return Ok(());
        };
        if o.contact_created || o.particle.is_none() || o.dead {
            return Ok(());
        }
        let Some(parent) = o.owner else { return Ok(()) };
        // 69AE5E、69AEA5 分别取 +888 和 +880。DC6340 比最近的 0.06f 大一个单精度单位。
        let scale =
            crate::numeric::truncate_i32(1000. * f64::from(f32::from_bits(0x3d75_c290))) as u16;
        let [lo, hi] = scale.to_le_bytes();
        let mut child = ContactChild {
            controller: controller.unwrap_or(parent[1]),
            definition: explosion.clone(),
            packet: StationaryObjectPacket {
                owner: Some(parent),
                identity: [0; 2],
                index: explosion.index.try_into()?,
                parameter: 0,
                direction: o.motion.right.into(),
                position: contact.center().map(|n| n as i16),
                data: [lo, hi, 0, 0],
            },
        };
        o.contact_created = true;
        let network = o.peer_id.map(|id| id[0]);
        if local && !self.remote {
            let id = self.install_contact(&child, network.map(|net| (net, None)), now)?;
            if let Some(net) = network {
                child.packet.identity = [net, id as u16];
                self.messages.push(child.packet.message());
            }
        } else if controller.is_some() && network.is_some() {
            self.contact_children.push(child);
        }
        Ok(())
    }

    /// 4FA3A0 选择原创建者，沿用其当前九项攻击资料。94500B 再覆盖缩放和攻击加成。
    fn install_contact(
        &mut self,
        child: &ContactChild,
        binding: Option<(u16, Option<u16>)>,
        now: i32,
    ) -> Result<u32> {
        let p = &child.packet;
        let id = self.stationary_with_binding(
            ObjectSpawn {
                definition: child.definition.clone(),
                level: p.parameter,
                master: p.owner.map(Key::Character),
            },
            p.position.map(i32::from),
            p.direction.initial_right(),
            now,
            binding,
        )?;
        self.instances
            .last_mut()
            .unwrap()
            .apply_creation_data(&p.data)?;
        Ok(id)
    }

    /// 其他队员的攻击命中本机控制的怪物。51E7F0 从本机分配编号，物件仍放入攻击者所在的集合。
    pub fn send_contact_children(
        &mut self,
        actor: u16,
        network: u16,
        allocator: &mut ObjectWorld,
        now: i32,
        out: &mut Vec<PeerMessage>,
    ) -> Result<()> {
        while let Some(i) = self
            .contact_children
            .iter()
            .position(|c| c.controller == actor)
        {
            let mut child = self.contact_children.remove(i);
            let uid = allocator.allocate_id()?;
            child.packet.identity = [network, uid];
            self.install_contact(&child, Some((network, Some(uid))), now)?;
            out.push(child.packet.message());
        }
        Ok(())
    }

    /// 接收方必须先见到 13 的有效命中。校验命中当时的控制端、归属、坐标、朝向和全部附加数据。
    pub fn receive_contact_child(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<4>,
        now: i32,
    ) -> Result<bool> {
        if self.instances.iter().any(|o| o.peer_id == Some(p.identity)) {
            return Ok(false);
        }
        let Some(i) = self.contact_children.iter().position(|c| {
            c.controller == sender
                && c.packet
                    == StationaryObjectPacket {
                        identity: [0; 2],
                        ..p.clone()
                    }
        }) else {
            return Ok(false);
        };
        let child = self.contact_children.remove(i);
        self.install_contact(&child, Some((p.identity[0], Some(p.identity[1]))), now)?;
        Ok(true)
    }
}
