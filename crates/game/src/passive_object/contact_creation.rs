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
    /// 角色目标在 13h 确认后登记实际交集，允许贯穿检查刚刚将父弹标记为死亡。
    pub fn mage_projectile_contact(
        &mut self,
        projectile: u32,
        contact: CollisionBox,
        target_actor: u16,
        local: bool,
        now: i32,
    ) -> Result<()> {
        if let Some(i) = self
            .instances
            .iter()
            .position(|o| o.id == projectile && o.jol.as_ref().is_some_and(|s| s.mage))
        {
            self.contact_creation(i, &contact, Some(target_actor), local, now)?;
        }
        Ok(())
    }

    /// 69B030 的受击者负责实际碰撞，技能和装备共用分配器。装备不执行 +374 参数覆盖。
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
        let spec = o.jol.as_ref().filter(|s| s.mage);
        if o.contact_created || o.particle.is_none() || o.dead && spec.is_none() {
            return Ok(());
        }
        let parent = match o.master {
            Some(Key::Character(id)) => id,
            _ => match o.owner {
                Some(id) => id,
                None => return Ok(()),
            },
        };
        let child = ContactChild {
            controller: controller.unwrap_or(parent[1]),
            definition: explosion.clone(),
            packet: StationaryObjectPacket {
                owner: Some(parent),
                identity: [0; 2],
                index: explosion.index.try_into()?,
                parameter: spec.map_or(0, |s| s.fixed),
                direction: o.motion.right.into(),
                position: contact.center().map(|n| n as i16),
                data: spec.map_or_else(|| launch_jol::explosion_data(1000, 0), |s| s.explosion),
            },
        };
        o.contact_created = true;
        let network = o.peer_id.map(|id| id[0]);
        if local && !self.remote {
            self.publish_contact(child, network, now, true)?;
        } else if controller.is_some() && network.is_some() {
            self.contact_children.push(child);
        }
        Ok(())
    }

    /// 69B0B0 在弹体控制席补发地图碰撞，发布顺序早于父弹注销。
    pub(super) fn create_mage_explosion(
        &mut self,
        e: launch_jol::Explosion,
        now: i32,
    ) -> Result<()> {
        let child = ContactChild {
            controller: e.owner.map_or(0, |id| id[1]),
            packet: StationaryObjectPacket {
                owner: e.owner,
                identity: [0; 2],
                index: e.definition.index.try_into()?,
                parameter: e.fixed,
                direction: e.right.into(),
                position: e.position.map(|v| v as i16),
                data: e.data,
            },
            definition: e.definition,
        };
        self.publish_contact(child, e.network, now, false)
    }

    /// 只有带网络域的创建才发送 15h；离线和同席角色均按相同参数生成一次。
    fn publish_contact(
        &mut self,
        mut child: ContactChild,
        network: Option<u16>,
        now: i32,
        after_hit: bool,
    ) -> Result<()> {
        let id = self.install_contact(&child, network.map(|net| (net, None)), now)?;
        if let Some(net) = network {
            child.packet.identity = [net, id as u16];
            let out = if after_hit {
                &mut self.contact_messages
            } else {
                &mut self.messages
            };
            out.push(child.packet.message());
        }
        Ok(())
    }

    /// 地图碰撞没有前置 13h。只接受同席角色已登记且未消费的弹体、原 09h 轨迹和原技能参数。
    pub(crate) fn receive_mage_explosion(
        &mut self,
        p: StationaryObjectPacket<4>,
        network: u16,
        now: i32,
    ) -> Result<bool> {
        if !self.remote
            || p.identity[0] != network
            || p.identity[1] == u16::MAX
            || p.owner == Some(p.identity)
            || self.instances.iter().any(|o| o.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        let Some(parent) = self.instances.iter_mut().find(|o| {
            o.peer_id.is_some_and(|id| id[0] == network)
                && o.master == p.owner.map(Key::Character)
                && p.direction == o.motion.right.into()
                && o.jol
                    .as_ref()
                    .is_some_and(|s| s.mage && s.fixed == p.parameter)
                && o.accepts_jol_explosion(p.position.map(i32::from), p.data)
        }) else {
            return Ok(false);
        };
        let Some(definition) = parent.mark_jol_explosion() else {
            return Ok(false);
        };
        let child = ContactChild {
            controller: network,
            definition,
            packet: p,
        };
        self.install_contact(&child, Some((network, Some(child.packet.identity[1]))), now)?;
        Ok(true)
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
        if p.identity[1] == u16::MAX
            || p.owner == Some(p.identity)
            || self.instances.iter().any(|o| o.peer_id == Some(p.identity))
        {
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

impl PassiveObject {
    /// 受击席分配的爆炸仍由原攻击者结算，必须核对实例的直接创建者。
    pub fn is_contact_explosion_of(&self, owner: [u16; 2]) -> bool {
        self.definition.index == 23016 && self.master == Some(Key::Character(owner))
    }
}
