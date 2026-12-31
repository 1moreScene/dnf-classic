//! CNSpiner 的 +288 碰撞回调、运动块和状态顺序。
use crate::global::object::GetZPos;
use super::*;
use crate::world::CNRDMap;
use dnf_protocol::peer::{MAP_OBJECT_NETWORK, SetParticlePacket};

impl PassiveObject {
    /// 630841…6309B4 设置浮空高度、碰撞开关和初始零速运动。
    pub(super) fn start_spiner(&mut self, now: i32) -> Result<()> {
        self.team = Some(100);
        self.vanish_on_collision = false;
        self.bounded = true;
        self.stage.device.reset = now;
        self.stage.mechanism.timer = Some(now);
        self.mechanism_state(2, &[], now)?;
        let mut pos = self.position();
        pos[2] = self
            .definition
            .document
            .floating_height
            .context("missing spiner height")?;
        let doc = self
            .definition
            .breakable
            .as_ref()
            .and_then(|b| b.movement.clone())
            .context("missing spiner movement")?;
        let motion = moving::movement(&doc, pos, true)?;
        self.install_particle_motion(doc, &motion, 0, now)
    }

    /// 630679、6300A4 复制当前运动，只改第一轴两个端点和首个旋转角。
    fn spiner_motion(
        &mut self,
        pos: [i32; 3],
        angle: i32,
        speed: i32,
        now: i32,
        received: Option<&[u8; 103]>,
    ) -> Result<bool> {
        let mut doc = self.particle.clone().context("missing spiner path")?;
        let path = Arc::make_mut(&mut doc);
        crate::global::particle::SetSpeedToMoveParticle(path, 0, speed);
        path.rotation[0] = angle;
        let motion = moving::movement(path, pos, true)?;
        let bytes = motion.raw_block();
        if let Some(expected) = received {
            if expected != &bytes {
                return Ok(false);
            }
        } else if let Some(identity) = self.peer_id {
            self.messages.push(
                SetParticlePacket {
                    identity,
                    motion: Some((bytes, 0)),
                }
                .message(),
            );
        }
        self.install_particle_motion(doc, &motion, 0, now)?;
        Ok(true)
    }

    /// 630652 以旧角为基准，先发 09 再发携带新角度的状态 4。
    pub(super) fn turn_spiner(&mut self, pos: [i32; 3], now: i32) -> Result<()> {
        let angle =
            (self.stage.mechanism.impact + 90 + 45 * (self.random.next_value() % 4) as i32) % 360;
        self.spiner_motion(pos, angle, 100, now, None)?;
        self.device_state(4, vec![angle], now)
    }

    /// 630072 先回待机，再在当前位置换零速运动。下次换向仍从上一次角度开始。
    pub(super) fn stop_spiner(&mut self, now: i32) -> Result<()> {
        self.device_state(2, vec![], now)?;
        self.spiner_motion(self.position(), self.stage.mechanism.impact, 0, now, None)?;
        Ok(())
    }

    /// 6307E0 在基础碰撞回调前请求转向。副本等待房主的 09，禁止把非法位置留给绘制及判交。
    pub(in crate::passive_object) fn spiner_collision(
        &mut self,
        previous: [f32; 3],
        map: Option<&CNRDMap>,
        bodies: &[MovementBody],
        now: i32,
    ) -> Result<bool> {
        if self.kind() != Some(Breakable::Spiner) {
            return Ok(false);
        }
        if !self.remote
            && let Some(pos) = self.particle_origin(map, bodies)
        {
            self.turn_spiner(pos, now)?;
        } else {
            self.motion.position = previous;
        }
        Ok(true)
    }
}

impl ObjectWorld {
    /// 943511 的 MAP 分支只接收在场机关的运动，按原 PTL 复算整块，拒绝越界和非零起始时间。
    pub fn receive_map_particle(
        &mut self,
        p: &SetParticlePacket,
        map: &CNRDMap,
        now: i32,
    ) -> Result<bool> {
        let Some((bytes, 0)) = &p.motion else {
            return Ok(false);
        };
        let Some(o) = self.instances.iter_mut().find(|o| {
            !o.dead
                && o.remote
                && p.identity[0] == MAP_OBJECT_NETWORK
                && o.peer_id == Some(p.identity)
                && o.kind() == Some(Breakable::Spiner)
        }) else {
            return Ok(false);
        };
        let field = |i: usize| i32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
        let pos = [field(0), field(4), field(8)];
        if !map.contains_x(pos[0])
            || pos[1] < 0
            || i64::from(pos[1]) >= map.rows() as i64 * 12
            || pos[2] != GetZPos(o)
            || !o.can_move_to(pos, Some(map), &self.bodies, &mut None)
        {
            return Ok(false);
        }
        let angle = field(76);
        if !(0..360).contains(&angle) {
            return Ok(false);
        }
        let speed = field(18);
        let delta = (angle - o.stage.mechanism.impact).rem_euclid(360);
        match speed {
            100 if matches!(delta, 90 | 135 | 180 | 225) => (),
            0 if delta == 0 && o.stage.mechanism.cycle == 2 => (),
            _ => return Ok(false),
        }
        o.spiner_motion(pos, angle, speed, now, Some(bytes))
    }
}

/// 同时推进原 MAP 的房主和副本。向下与向左的轨迹会触及下边界或左边界。
#[test]
fn spiner_map_edge() -> Result<()> {
    use dnf_protocol::peer::{SET_PARTICLE, SET_STATE};
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let maps = crate::dungeon::MapCatalog::load(&pvf)?;
    let def = Arc::new(ObjectDefinition::load(&pvf, 270)?);
    for id in [2001, 2004, 2403, 2411] {
        let entry = &maps.maps[&id];
        let map = CNRDMap::load(&pvf, &entry.path, &entry.map)?;
        let (row, &[_, x, y, z]) = entry
            .map
            .passive_objects
            .iter()
            .enumerate()
            .find(|(_, o)| o[0] == 270)
            .unwrap();
        for heading in [90, 135, 180, 225] {
            let mut host = ObjectWorld::default();
            let mut peer = ObjectWorld::default();
            for (world, remote) in [(&mut host, false), (&mut peer, true)] {
                world.install_map_control(Arc::from([]), remote);
                world.create_stationary(
                    def.clone(),
                    [x, y, z],
                    true,
                    0,
                    0,
                    (MAP_OBJECT_NETWORK, Some(row.try_into()?)),
                )?;
                let o = &mut world.instances[0];
                o.bind_map_geometry(0, None);
                assert_eq!(o.position(), [x, y, 50]);
                let mut target = o.candidate();
                target.kind = Kind::Character(0);
                target.key = Key::Character([0x111, 11]);
                target.team = Some(0);
                target.position = [x + 20, y, 0];
                world.install_map_control(Arc::from([target]), remote);
            }
            host.instances[0].random.seed = (0..)
                .find(|&seed| {
                    90 + 45 * ((SeededRandom { seed }).next_value() % 4) as i32 == heading
                })
                .unwrap();
            let mut turns = 0;
            for now in [500, 501]
                .into_iter()
                .chain((517..5501).step_by(16))
                .chain([5501, 5502])
            {
                for world in [&mut host, &mut peer] {
                    world.advance_on_map(now, [0; 3], true, Some(&map))?;
                    world.update_devices(&pvf, 0, &mut ObjectWorld::default(), now)?;
                    assert_eq!(world.instances.len(), 1, "{id} @ {now}");
                    let o = &world.instances[0];
                    assert!(
                        !o.dead && o.position()[2] == 50 && map.can_place(&o.footprint()),
                        "{id} @ {now} {:?}",
                        o.position()
                    );
                }
                assert!(peer.take_messages().is_empty());
                let packets = host.take_messages();
                let order = packets.iter().map(|p| p.opcode).collect::<Vec<_>>();
                if now == 5502 {
                    assert!(order.ends_with(&[SET_STATE, SET_PARTICLE]));
                } else if !order.is_empty() {
                    assert_eq!(order, [SET_PARTICLE, SET_STATE]);
                    turns += 1;
                }
                for msg in packets {
                    match msg.opcode {
                        SET_PARTICLE => {
                            let p = SetParticlePacket::decode_body(&msg.body)?;
                            let mut bad = p.clone();
                            bad.motion.as_mut().unwrap().0[18] ^= 1;
                            assert!(!peer.receive_map_particle(&bad, &map, now)?);
                            assert!(!host.receive_map_particle(&p, &map, now)?);
                            assert!(peer.receive_map_particle(&p, &map, now)?, "{id} @ {now}");
                        }
                        SET_STATE => peer
                            .receive_object_state(&SetStatePacket::decode_body(&msg.body)?, now)?,
                        _ => unreachable!(),
                    }
                }
                let o = &host.instances[0];
                let other = &peer.instances[0];
                assert_eq!(o.position(), other.position());
                assert_eq!(o.motion.velocity, other.motion.velocity);
                assert!(o.device_attack() && !o.attack_boxes().is_empty());
                assert_eq!(
                    o.stage.mechanism.cycle == 4,
                    (501..=5501).contains(&now),
                    "{id} @ {now}"
                );
                assert_eq!(o.device_attack(), other.device_attack());
                if now == 501 {
                    assert_eq!(o.stage.mechanism.impact, heading);
                }
                if now == 1509 && heading == 90 {
                    assert_eq!(o.position(), [x, y + 29, 50]);
                }
                if now == 5502 {
                    assert_eq!(o.motion.velocity, [0.; 3]);
                }
            }
            if id == 2001 && matches!(heading, 90 | 180) {
                assert!(turns >= 2);
            }
        }
    }
    Ok(())
}
