//! 4FA3A0、4FA519 的静止子物件。场地与怪物使用各自的发包席位，保留真实父对象和攻击来源。
use super::*;
use dnf_protocol::peer::{MAP_OBJECT_NETWORK, StationaryObjectPacket, passive_network};

/// 4FA3A0 请求保留实际父对象、附加字节和当时的队伍。子物件可以比发射者更晚离场。
pub(super) struct Child {
    source: Candidate,
    right: bool,
    def: Arc<ObjectDefinition>,
    position: [i32; 3],
    level: i32,
    scale: Option<u16>,
    inherited_attack: Option<crate::combat::character_damage::InheritedAttack>,
    source_level: i32,
}

impl PassiveObject {
    /// 4FA8F0 按父对象朝向折算，直接调用 4FA3A0 的物件可以另选左右。
    pub(super) fn device_child(
        &self,
        def: &Arc<ObjectDefinition>,
        level: i32,
        position: [i32; 3],
        right: bool,
        scale: Option<u16>,
    ) -> Child {
        let mut source = self.candidate();
        if let Some(Key::Monster(id)) = self.master {
            source.key = Key::Passive(Some(id), self.id);
        }
        Child {
            right,
            source,
            def: def.clone(),
            position,
            level,
            scale,
            inherited_attack: self.inherited_attack,
            source_level: self.source_level,
        }
    }
}

impl Child {
    /// 4AA360 按直接父对象继承来源快照。MAP 与角色的对象表分离，不能从控制者重新读取属性。
    pub(super) fn install(
        &self,
        world: &mut ObjectWorld,
        id: Option<Identity>,
        remote: bool,
        now: i32,
    ) -> Result<()> {
        let old = std::mem::replace(&mut world.remote, remote);
        let result = world.stationary_with_binding(
            ObjectSpawn {
                definition: self.def.clone(),
                level: self.level,
                master: Some(self.source.key),
            },
            self.position,
            self.right,
            now,
            id.map(|[net, uid]| (net, Some(uid))),
        );
        world.remote = old;
        result?;
        let o = world.instances.last_mut().context("missing device child")?;
        o.team = self.source.team;
        o.stage.plant_attack = matches!(self.source.key, Key::Passive(Some(_), _));
        o.source_level = self.source_level;
        o.inherited_attack = self.inherited_attack;
        if !o.stage.plant_attack {
            o.map_source_level = Some(self.source_level);
        }
        // 控制端与 publish_creations 一样通过 published 在命中后统一发 17，避免 destroy 再排一次。
        if !remote && id.is_some() {
            o.action_requests = Some(Vec::new());
        }
        if let Some(s) = self.scale {
            o.apply_creation_data(&s.to_le_bytes())?;
        }
        Ok(())
    }

    /// 4FA519 根据本席分配对象号，1070 额外携带两个字节的百分比。
    fn publish(&self, world: &mut ObjectWorld, net: u16, now: i32) -> Result<PeerMessage> {
        let identity = world.allocate_summon(net, now)?;
        self.install(world, Some(identity), false, now)?;
        world.published.insert(identity);
        let data = self.scale.map(u16::to_le_bytes);
        Ok(StationaryObjectPacket {
            owner: self.source.network,
            identity,
            index: self.def.index as u16,
            parameter: self.level,
            direction: self.right.into(),
            position: self.position.map(|v| v as i16),
            data: [],
        }
        .message_with_additional_data(data.as_ref().map_or(&[], |v| v.as_slice())))
    }
}

impl ObjectWorld {
    /// 先发 15h，再由父实例的输出队列提交 17h。MAP 后继需等控制席位的编号表可用。
    pub(super) fn create_device_children(&mut self, children: Vec<Child>, now: i32) -> Result<()> {
        for c in children {
            match c.source.network {
                Some([MAP_OBJECT_NETWORK, _]) => self.map_device_children.push(c),
                Some([net, _]) => {
                    let message = c.publish(self, net, now)?;
                    self.messages.push(message);
                }
                None => c.install(self, None, false, now)?,
            }
        }
        Ok(())
    }

    /// MAP 行的 15h 在相应 17h 前交付，即使上面的物理循环已经回收了该行。
    pub(super) fn publish_map_devices(
        &mut self,
        seat: u8,
        actor: &mut ObjectWorld,
        now: i32,
    ) -> Result<()> {
        // 同一个机关在同一次 +194 连续交付全部后继。每组只查一次 17、移动一次队尾。
        let mut children = std::mem::take(&mut self.map_device_children);
        for group in children.chunk_by(|a, b| a.source.network == b.source.network) {
            let parent = group[0].source.network;
            let at = self
                .messages
                .iter()
                .position(|m| {
                    m.opcode == dnf_protocol::peer::DESTROY_OBJECT
                        && DestroyObjectPacket::decode_body(&m.body)
                            .is_ok_and(|p| Some(p.0) == parent)
                })
                .unwrap_or(self.messages.len());
            self.messages.reserve(group.len());
            for c in group {
                self.messages
                    .push(c.publish(actor, passive_network(seat), now)?);
            }
            self.messages[at..].rotate_right(group.len());
        }
        children.clear();
        self.map_device_children = children;
        Ok(())
    }
}
