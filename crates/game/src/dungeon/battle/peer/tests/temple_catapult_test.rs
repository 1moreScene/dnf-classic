//! 神殿外围 3003 的龙头炮，核对原始槽、实际时钟、后坐和场景对象。
use super::*;
use crate::particle_scene::{ParticleScene, Visual};

/// 3003 摆放下标 6 按基准等级生成，保留原始摆放位置和通行数据。
fn pair() -> Result<(Archive, Room, Battle, Battle)> {
    let (pvf, mut room, _, group) = placement_fixture(3003, 6, 30)?;
    room.monster_difficulty.dungeon_index = Some(21);
    let maps = MapCatalog::load(&pvf)?;
    let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
    let mut peer = Battle::load(&pvf, &maps, &room, false, 0)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    for b in [&mut host, &mut peer] {
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 0);
        assert_eq!(m.info.monster_index, 270);
        assert_eq!(m.position(), [793, 302, 0]);
    }
    Ok((pvf, room, host, peer))
}

/// 场景烟雾独立于主动画和两层蓄力，不能随车辆后坐而移动。
fn smoke(scene: &ParticleScene) -> Vec<([f32; 3], bool)> {
    scene
        .particles
        .iter()
        .filter(
            |p| matches!(&p.visual, Visual::Animation(path, _) if path.ends_with("/firesmoke.ani")),
        )
        .map(|p| (p.motion.spawn.position, p.motion.right))
        .collect()
}

/// 使用 270 的原攻击表，区分 5018D5 的思考和 501948 的方向时钟。
#[test]
fn temple_catapult_ai() -> Result<()> {
    let (_, _, mut host, _) = pair()?;
    let m = &mut host.monsters[0];
    m.right = false;
    assert_eq!(
        m.native_candidates([588, 345, 0], 10000, [20, 12]),
        [(0, Some(2000.), 0.), (1, Some(6000.), 0.)]
    );
    for target in [[587, 345, 0], [588, 346, 0], [799, 302, 0]] {
        assert_eq!(
            m.native_candidates(target, 10000, [20, 12]),
            [(0, None, 0.), (1, None, 0.)]
        );
    }
    for (now, target, sample, mode) in [
        (333, true, None, 0),
        (334, true, None, 13),
        (668, true, None, 4),
        (1002, true, Some(9), 5),
        (1336, true, Some(2), 5),
        (1670, true, Some(1), 4),
        (2004, false, None, 13),
    ] {
        m.control.target = target.then_some(crate::action::Key::Character([0x111, 11]));
        m.tick_native_ai_mode(now);
        let mut draws = sample.into_iter();
        m.vehicle_mode(now, || draws.next().unwrap())?;
        assert!(draws.next().is_none());
        assert_eq!(m.native_ai_mode.mode, mode);
    }
    Ok(())
}

/// 角色在射程内随车移动，不调用切换动作接口，确认两槽在真实房间均能自然发射。
#[test]
fn temple_catapult_natural() -> Result<()> {
    let (pvf, room, mut host, _) = pair()?;
    host.install_control(11, None, 0);
    let mut a = actor(&pvf, 11, [650, 302, 0])?;
    a.runtime.hit_enabled = false;
    a.runtime.attack_enabled = false;
    a.runtime.damage.random.borrow_mut().seed = 17;
    let mut seen = [false; 2];
    for now in (0..=120000).step_by(20) {
        let m = &host.monsters[0];
        let [x, y, _] = m.position();
        a.runtime.physics.axes[0].position = (x + if x > 240 { -140 } else { 140 }) as f32;
        a.runtime.physics.axes[1].position = y as f32;
        a.runtime.resources.now_ms = now;
        host.update(&mut a, &room.collision, now, &[])?;
        let m = &host.monsters[0];
        if let State::Attack(i) = m.state
            && m.thrown.first() == Some(&true)
        {
            seen[m.data.skills[i].index] = true;
            if seen == [true; 2] {
                break;
            }
        }
    }
    assert_eq!(seen, [true; 2]);
    Ok(())
}

/// 真实 MOB 两种炮弹经 05、15、04 回放。接收席只播放场景烟雾，不自行起步或再造弹。
#[test]
fn temple_catapult_fire() -> Result<()> {
    for (slot, right) in [(0, false), (1, true)] {
        let (pvf, room, mut host, mut peer) = pair()?;
        let map = &room.collision;
        let mut a = actor(&pvf, 11, [250, 235, 0])?;
        let mut b = actor(&pvf, 22, [270, 235, 0])?;
        let m = &mut host.monsters[0];
        m.right = right;
        let sign = if right { 1 } else { -1 };
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
        peer.monsters[0].right = right;
        assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
        for m in [m, &mut peer.monsters[0]] {
            assert_eq!(
                m.attached
                    .iter()
                    .map(|(a, o)| (a.layer, *o))
                    .collect::<Vec<_>>(),
                [(100, [0, 0]), (200, [33, -62])]
            );
            assert_eq!(m.native.sounds, ["DRGCANNON_SHOOT"]);
            assert_eq!(m.animation.clip.frames.len(), 18);
        }
        let mut shot = None;
        let mut impact = None;
        let mut after = false;
        for now in (0..=5000).step_by(10) {
            host.update(&mut a, map, now, &[&b])?;
            peer.update(&mut b, map, now, &[&a])?;
            assert!(peer.summons.created.is_empty());
            if let Some(at) = shot {
                if now == at + 100 {
                    after = true;
                    let x = host.monsters[0].position()[0];
                    assert!((x - 793) * sign < 0, "no recoil at {now}");
                    assert_eq!(peer.monsters[0].position(), host.monsters[0].position());
                }
            } else {
                assert_eq!(host.monsters[0].position()[0], 793);
            }
            for msg in std::mem::take(&mut host.summons.created) {
                if msg.opcode != CREATE_PASSIVE_OBJECT {
                    continue;
                }
                if let Ok(p) = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body) {
                    assert_eq!(p.index, 30034);
                    assert!(shot.replace(now).is_none());
                    let m = &host.monsters[0];
                    assert_eq!(m.animation.frame, Some(11));
                    let axes = m.attack_motion.axes.unwrap();
                    assert_eq!(
                        axes[0].velocity,
                        -sign as f32 * 70. * (m.attack_rate() as f32 * 0.001)
                    );
                    assert_eq!((axes[0].acceleration, axes[1].velocity), (0, 0.));
                    assert!(peer.monsters[0].attack_motion.axes.is_none());
                    assert_eq!(
                        m.objects.instances[0].position(),
                        [793 + sign * 70, 302, 50]
                    );
                    for actor in [&a, &b] {
                        assert_eq!(
                            smoke(&actor.particles),
                            [([(793 + sign * 75) as f32, 302., 55.], right)]
                        );
                    }
                    assert!(peer.receive_native_throw(11, &p, map, now)?);
                    assert!(!peer.receive_native_throw(11, &p, map, now)?);
                    let mut packets = vec![];
                    host.monsters[0].collect([0x111, 11], [0; 2], now, &mut packets)?;
                    for msg in packets.into_iter().filter(|v| v.opcode == MOTION) {
                        let p =
                            ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |_| None)?.unwrap();
                        assert!(peer.receive_object(11, p, map)?);
                    }
                    assert_eq!(
                        peer.monsters[0].attack_motion.axes.unwrap()[0].velocity,
                        axes[0].velocity
                    );
                } else {
                    let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                    assert_eq!(p.index, 30035);
                    assert_eq!(p.position[2], 0);
                    assert!(impact.replace(now).is_none());
                    assert_eq!(peer.receive_impact(11, &p, now)?, Some(true));
                    assert_eq!(peer.receive_impact(11, &p, now)?, None);
                }
            }
            if shot.is_some() && !matches!(host.monsters[0].state, State::Attack(_)) {
                assert!(host.monsters[0].attack_motion.axes.is_none());
                assert!(host.monsters[0].attached.is_empty());
                break;
            }
        }
        assert!(shot.is_some() && after);
        assert_eq!(impact.is_some(), slot == 0);
        assert_eq!(smoke(&a.particles).len(), 1);
        a.particles.advance_instances(&mut a.objects, 5001)?;
        assert!(smoke(&a.particles).is_empty());
    }
    Ok(())
}

/// 近端由炮弹本身命中，远端只落在爆炸范围内，主动画和附层不能提前扣血。
#[test]
fn temple_catapult_contact() -> Result<()> {
    for (slot, x, index) in [(1, 650, 30034), (0, 442, 30035)] {
        let (pvf, room, mut host, _) = pair()?;
        let mut a = actor(&pvf, 11, [x, 302, 0])?;
        let hp = a.runtime.hp.value;
        let m = &mut host.monsters[0];
        m.right = false;
        m.switch(State::Attack(slot), 0)?;
        let mut active = false;
        for now in (0..=5000).step_by(10) {
            a.update(now, &Default::default(), Some(&room.collision))?;
            host.update(&mut a, &room.collision, now, &[])?;
            for o in &host.monsters[0].objects.instances {
                if o.definition.index != index || o.attack_box_slice().is_empty() {
                    continue;
                }
                let atk = o.attack.as_ref().unwrap();
                assert_eq!(atk.hit_wav, "R_BOMB_HIT");
                assert!(atk.attack_enemy && atk.weapon_damage_apply);
                if index == 30035 {
                    assert_eq!(
                        (atk.attack_type, atk.damage_bonus, atk.damage_reaction),
                        (1, 20, 2)
                    );
                    assert_eq!((atk.push_aside, atk.lift_up), (200, 200));
                    assert_eq!(atk.elemental_properties, [0].into());
                } else {
                    assert_eq!((atk.attack_type, atk.damage_reaction), (0, 1));
                    assert!(atk.elemental_properties.is_empty());
                }
                active = true;
            }
            if !active {
                assert_eq!(a.runtime.hp.value, hp);
            }
            if a.runtime.hp.value < hp {
                break;
            }
        }
        assert!(
            active && a.runtime.hp.value < hp,
            "slot={slot} index={index} active={active}"
        );
    }
    Ok(())
}

/// 死亡动作开始不立刻喷射碎片，原 +168 需要本体移除和频道确认，同一次移除只发一批。
#[test]
fn temple_catapult_removed() -> Result<()> {
    let (pvf, room, mut battle, _) = pair()?;
    let mut a = actor(&pvf, 11, [250, 235, 0])?;
    let mut scene = ParticleScene::default();
    let map = &room.collision;
    let m = &mut battle.monsters[0];
    m.switch(State::Attack(0), 0)?;
    m.die()?;
    assert!(m.attached.is_empty());
    assert_eq!(m.object_audio().last(), Some((-1, Some("DRGCANNON_BREAK"))));
    battle.update(&mut a, map, 500, &[])?;
    battle.resolve_monster_summons(&pvf, map, &mut a, &mut scene, 500)?;
    scene.advance_instances(&mut a.objects, 500)?;
    assert!(scene.particles.is_empty());
    battle.monsters[0].confirm_death()?;
    for now in [501, 502] {
        battle.resolve_monster_summons(&pvf, map, &mut a, &mut scene, now)?;
        scene.advance_instances(&mut a.objects, now)?;
        assert_eq!(scene.particles.len(), 13);
        // CATADestroy.ptl 的创建范围是 100×40×60，纵轴再乘 29% 取整。
        for p in &scene.particles {
            let [x, y, z] = p.motion.spawn.position;
            assert!((x - 793.).abs() <= 50. && (y - 302.).abs() <= 5. && (z - 50.).abs() <= 30.);
        }
    }
    Ok(())
}
