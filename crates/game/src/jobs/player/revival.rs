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

// 42B7ED、42B7EF。6B5957 的模式二跳过保护，模式三还关闭冲击波的攻击。
const BLAST: u16 = 48001;
const REVIVAL: i32 = 1;

impl PlayerCharacter {
    /// 42B7C7 把复活者放回地面。42B7D6 按控制权创建，接收席等待实际的对象编号。
    pub fn revival_blast(&mut self, pvf: &Archive, seat: u8, now: i32) -> Result<()> {
        let r = &mut self.runtime;
        r.physics.axes[2].position = 0.;
        let owner = r.network_identity.context("missing revival owner")?;
        self.objects.awaiting_revival_blast = !IsMyControlObject(r);
        if IsMyControlObject(r) {
            let net = passive_network(seat);
            let spawn = ObjectSpawn {
                definition: ObjectDefinition::load(pvf, BLAST.into())?.into(),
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
        pvf: &Archive,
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
            ObjectDefinition::load(pvf, BLAST.into())?.into(),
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
mod tests {
    use super::*;

    /// 控制席发一次 15h，观察席收到 32 后才能按直接来源接受一次。两边的冲击波均跟随复活者。
    #[test]
    fn status_icon_revival_blast() -> Result<()> {
        let a = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &Default::default(),
        )?;
        let owner = [0x111, 11];
        let create = |remote| -> Result<PlayerCharacter> {
            let mut p = PlayerCharacter::load_job(&a, 0, [300., 300., 0.], 0, 0, 60, 0)?;
            p.runtime.network_identity = Some(owner);
            p.objects.install_scene(owner, remote, [].into());
            p.runtime.controlling = !remote;
            p.update(0, &Default::default(), None)?;
            p.runtime.physics.axes[2].position = 48.;
            Ok(p)
        };
        let mut local = create(false)?;
        let mut remote = create(true)?;
        local.revival_blast(&a, 1, 0)?;
        let messages = local.objects.take_messages();
        assert_eq!(messages.len(), 1);
        let packet = StationaryObjectPacket::<0>::decode_body(&messages[0].body)?;
        assert_eq!(
            (packet.owner, packet.index, packet.parameter),
            (Some(owner), 48001, 1)
        );
        assert_eq!(packet.position, [300, 300, 0]);
        assert_eq!(
            remote.receive_revival_blast(&a, &packet, 1, 0)?,
            Some(false)
        );
        remote.revival_blast(&a, 1, 0)?;
        assert!(remote.objects.instances.is_empty() && remote.objects.take_messages().is_empty());
        assert_eq!(
            remote.receive_revival_blast(&a, &packet, 0, 0)?,
            Some(false)
        );
        assert_eq!(remote.receive_revival_blast(&a, &packet, 1, 0)?, Some(true));
        assert_eq!(
            remote.receive_revival_blast(&a, &packet, 1, 0)?,
            Some(false)
        );
        for p in [&mut local, &mut remote] {
            assert_eq!(p.runtime.position()[2], 0);
            p.objects.advance(10, [340, 330, 10], true)?;
            let wave = &p.objects.instances[0];
            assert_eq!(wave.network_identity(), Some(packet.identity));
            assert_eq!(wave.position(), [340, 330, 0]);
            assert_eq!(wave.attached.len(), 2);
            assert!(wave.attack_enabled);
            for t in [1999, 2000] {
                p.runtime.resources.now_ms = t;
                p.runtime.advance_defense_events(false)?;
                assert_eq!(p.runtime.damage_box_enabled, t == 2000);
            }
        }
        remote.revival_blast(&a, 1, 2000)?;
        remote.leave_room_objects(2000)?;
        // dungeon/entry.rs 的换房顺序先退出职业动作，再在新房放置时重建物件表。
        remote.objects.reset_for_room();
        assert!(!remote.objects.awaiting_revival_blast);
        Ok(())
    }
}
