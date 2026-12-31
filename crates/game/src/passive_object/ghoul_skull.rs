//! 6057D0 的 CNGhoulSkull 使用原 PTL，反弹时仅替换运动块，碰撞时创建独立碎裂动画。
use super::*;
use dnf_protocol::peer::SetParticlePacket;

impl PassiveObject {
    /// 6BA750 先播放碎裂声音。控制端登记独立动画并发出 17，原物件退出不能同时回收新动画。
    pub(super) fn ghoul_skull_contact(&mut self, now: i32) -> Result<bool> {
        let def = self.definition.clone();
        let factory::Class::CNGhoulSkull(clip) = &def.class else {
            return Ok(false);
        };
        if self.dead || self.class_emitted {
            return Ok(true);
        }
        self.class_emitted = true;
        self.class_sound("SKULL_BREAK");
        if self.native_controls() {
            self.contact_effects
                .push(clip.CreateDrawOnlyObject(now, self.position(), true)?);
            self.destroy()?;
        }
        Ok(true)
    }

    /// 6BA94C 只衰减原块 +22、+26 的 Z 速度两端。x87 乘法先扩展单精度常量再截断。
    fn ghoul_rebound(
        &mut self,
        position: [i32; 3],
        received: Option<&[u8; 103]>,
        now: i32,
    ) -> Result<bool> {
        let Some(mut doc) = self.particle.clone() else {
            return Ok(false);
        };
        let z = &mut Arc::make_mut(&mut doc).axes[2].first;
        for speed in z {
            *speed = (f64::from(*speed) * f64::from(0.7_f32)) as i32;
        }
        let motion = super::moving::movement(&doc, position, self.motion.right)?;
        let bytes = motion.raw_block();
        if received.is_some_and(|r| r != &bytes) {
            return Ok(false);
        }
        if received.is_none()
            && let Some(identity) = self.peer_id
        {
            self.messages.push(
                SetParticlePacket {
                    identity,
                    motion: Some((bytes, 0)),
                }
                .message(),
            );
        }
        self.install_particle_motion(doc, &motion, 0, now)?;
        self.head_impacts += 1;
        Ok(true)
    }

    /// 6BA8A0 落地前三次使用同一个对象号，起点取当前 XY 和高度一，第四次碎裂。
    pub(super) fn land_ghoul_skull(&mut self, now: i32) -> Result<()> {
        if self.head_impacts >= 3 {
            self.ghoul_skull_contact(now)?;
        } else {
            let [x, y, _] = self.position();
            if !self.ghoul_rebound([x, y, 1], None, now)? {
                self.head_impacts += 1;
            }
        }
        Ok(())
    }

    /// 943511 仅接收当前实例的下一次 09。水平直线按原方向和寿命限制位置，其他字段逐字节复算。
    pub(super) fn receive_ghoul_skull(&mut self, bytes: [u8; 103], now: i32) -> Result<bool> {
        if self.head_impacts >= 3 || self.class_emitted {
            return Ok(false);
        }
        let Some(doc) = self.particle.as_ref() else {
            return Ok(false);
        };
        let pos: [i32; 3] = std::array::from_fn(|i| {
            i32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap())
        });
        let origin = self
            .motion
            .spawn
            .position
            .map(crate::physics::round_coordinate);
        let dx =
            (i64::from(pos[0]) - i64::from(origin[0])) * if self.motion.right { 1 } else { -1 };
        let speed = doc.axes[0].first.into_iter().max().unwrap_or_default();
        if pos[2] != 1
            || pos[1] != origin[1]
            || dx < 0
            || dx * 1000 > i64::from(speed) * i64::from(doc.life.unwrap_or(0))
        {
            return Ok(false);
        }
        self.ghoul_rebound(pos, Some(&bytes), now)
    }
}

/// 两端从 818 的原生命中建立待创建项。水平相等仍按 15h 的布尔朝向验收，三次 09 不换对象号。
#[test]
fn underfoot_skeleton_pile_particle_peer() -> Result<()> {
    use dnf_protocol::peer::{
        DESTROY_OBJECT, MAP_OBJECT_NETWORK, ParticleMovement, PassiveObjectPacket, SET_PARTICLE,
    };
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let pile = Arc::new(ObjectDefinition::load(&pvf, 818)?);
    for source in [200, 300, 400] {
        let mut host = ObjectWorld::default();
        let mut peer = ObjectWorld::default();
        for (actor, remote) in [(&mut host, false), (&mut peer, true)] {
            actor.install_scene([0x111, 11], remote, [].into());
            let mut world = ObjectWorld::default();
            world.install_map_control([].into(), remote);
            world.create_stationary(
                pile.clone(),
                [300, 200, 0],
                true,
                40,
                0,
                (MAP_OBJECT_NETWORK, Some(9)),
            )?;
            let pile = &mut world.instances[0];
            pile.bind_map_geometry(0, None);
            pile.map_contact(false, true, source, 0)?;
            actor.install_bodies(vec![MovementBody::passive(pile)].into());
            world.route_map_children(0, actor);
            crate::particle_scene::ParticleScene::default().advance(&pvf, actor, 0)?;
        }
        let messages = host.take_messages();
        let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&messages[0].body)?;
        assert_eq!(p.motion.right, source <= 300);
        assert!(peer.receive_moving_child(&pvf, &p, 0)?);
        assert!(!peer.receive_moving_child(&pvf, &p, 0)?);
        let mut velocities = Vec::new();
        let mut removed = false;
        for now in (10..=4000).step_by(10) {
            host.advance(now, [0; 3], true)?;
            peer.advance(now, [0; 3], true)?;
            for msg in host.take_messages() {
                if msg.opcode == SET_PARTICLE {
                    let p = SetParticlePacket::decode_body(&msg.body)?;
                    let mut bad = p.clone();
                    bad.motion.as_mut().unwrap().0[34] ^= 1;
                    assert!(!peer.receive_particle_change(&bad, now)?);
                    assert!(peer.receive_particle_change(&p, now)?);
                    assert!(!peer.receive_particle_change(&p, now)?);
                    let bytes = p.motion.unwrap().0;
                    velocities.push(i32::from_le_bytes(bytes[34..38].try_into()?));
                } else if msg.opcode == DESTROY_OBJECT {
                    peer.receive_destroy(p.identity)?;
                    removed = true;
                }
            }
            if removed {
                break;
            }
            assert_eq!(host.instances[0].position(), peer.instances[0].position());
        }
        assert_eq!(velocities, [139, 97, 67]);
        assert!(removed);
        host.advance(4010, [0; 3], true)?;
        assert!(host.instances.is_empty() && host.effects.is_empty());
        assert!(peer.take_messages().is_empty());
    }
    Ok(())
}
