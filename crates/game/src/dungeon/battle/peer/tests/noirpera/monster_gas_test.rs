//! 冰奈斯反击的气体由怪物物件表登记，烟雾进入角色共用粒子场景。
use super::*;
use crate::{action::Command, particle_scene::ParticleScene};
use dnf_protocol::peer::{DESTROY_OBJECT, DestroyObjectPacket, ObjectMessage};

/// FreezeGas 的整数槽一、二均为零。观察席应按同一物件的 13h 施加冰冻，不扣生命。
#[test]
fn monster_gas_peer_damage() -> Result<()> {
    use crate::character::active_status::ActiveStatus;
    let (_, room, mut host, mut peer, mut victim, mut controller) = water_fixture(true)?;
    std::mem::swap(
        &mut victim.runtime.network_identity,
        &mut controller.runtime.network_identity,
    );
    let pos = host.monsters[0].position();
    for (axis, value) in victim.runtime.physics.axes.iter_mut().zip(pos) {
        axis.position = value as f32;
    }
    let map = &room.collision;
    let hp = victim.runtime.hp.value;
    host.monsters[0].naias_counter(true, true, || 4);
    let mut identity = None;
    for now in (0..290).step_by(10) {
        victim.update(now, &Default::default(), None)?;
        host.update(&mut controller, map, now, &[&victim])?;
        let mut out = Vec::new();
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            if msg.opcode == CREATE_PASSIVE_OBJECT {
                let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                assert_eq!(p.index, 48023);
                assert_eq!(peer.receive_naias(11, &p, now)?, Some(true));
                let gas = &peer.monsters[0].objects.instances[0];
                let attack = gas.attack.as_ref().context("冰冻气体 ATK")?;
                assert_eq!(attack.damage, 0.);
                assert_eq!(attack.active_status[0].status, ActiveStatus::Freeze as i32);
                assert_eq!(attack.active_status[0].probability, 100.);
                identity = Some(p.identity);
            } else if msg.opcode == HIT {
                let p = HitPacket::decode_body(&msg.body)?;
                assert_eq!(Some(p.attacker), identity);
                assert_eq!(p.target, [0x111, 22]);
                assert!(!p.stuck);
                assert_eq!(victim.runtime.hp.value, hp);
                assert_eq!(
                    peer.receive_native_contact(22, &p, &mut victim, map, now)?,
                    Some(false)
                );
                assert!(!victim.runtime.has_active_status(ActiveStatus::Freeze));
                assert_eq!(
                    peer.receive_native_contact(11, &p, &mut victim, map, now)?,
                    Some(true)
                );
                assert_eq!(victim.runtime.hp.value, hp);
                assert!(victim.runtime.has_active_status(ActiveStatus::Freeze));
                return Ok(());
            }
        }
    }
    anyhow::bail!("未收到冰冻气体 13h")
}

/// 824350 发射后换主并确认施法者死亡。两端均按 6B756D 停止发射，只有创建席发送一次 17h。
#[test]
fn monster_gas_after_death() -> Result<()> {
    let (pvf, room, mut host, mut peer, mut p, remote) = water_fixture(true)?;
    p.runtime.hit_enabled = false;
    host.monsters[0].naias_counter(true, true, || 4);
    host.update(&mut p, &room.collision, 0, &[&remote])?;
    let mut out = Vec::new();
    host.collect_peer([0x111, 11], [0; 2], 0, &mut out)?;
    let sent = transfer(0, out)?;
    let gas = sent
        .iter()
        .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .context("冰冻气体")?;
    let packet = StationaryObjectPacket::<0>::decode_body(&gas.body)?;
    assert_eq!((packet.index, packet.parameter), (48023, 10));
    assert_eq!(peer.receive_naias(11, &packet, 0)?, Some(true));
    let mut scenes = [ParticleScene::default(), ParticleScene::default()];
    for (battle, scene) in [&mut host, &mut peer].into_iter().zip(&mut scenes) {
        let m = &mut battle.monsters[0];
        scene.set_effect_rate(2);
        m.objects.collect_outputs();
        let o = m
            .objects
            .instances
            .iter()
            .find(|o| o.peer_id == Some(packet.identity))
            .unwrap();
        assert_eq!(o.attack_boxes(), [[-90, -25, 0, 187, 52, 70]]);
        assert!(
            m.objects
                .outputs
                .iter()
                .any(|v| matches!(&v.3, Command::Sound(s) if s == "CLOUD_KILL_LOOP"))
        );
        scene.advance_monster_particles(&pvf, &mut m.objects, &mut m.object_particles, 0)?;
        assert_eq!(m.object_particles.as_ref().unwrap().generator_count(), 1);
        assert!(!scene.particles.is_empty());
        m.set_master(Some(22), 0);
        m.confirm_death()?;
        // 93D580 先达到数量上限，第一粒在零时刻，第三十粒在 290ms。
        for now in [100, 289, 290] {
            m.objects
                .advance_on_map(now, m.position(), false, Some(&room.collision))?;
            scene.advance_instances(&mut m.objects, now)?;
            scene.advance_monster_particles(&pvf, &mut m.objects, &mut m.object_particles, now)?;
            assert_eq!(m.object_particles.is_some(), now < 290);
            assert_eq!(
                m.objects
                    .outputs
                    .iter()
                    .filter(|v| matches!(v.3, Command::StopSound))
                    .count(),
                usize::from(now == 290)
            );
        }
        assert!(!scene.particles.is_empty());
    }
    let retained = peer.monsters[0]
        .objects
        .instances
        .iter()
        .find(|o| o.peer_id == Some(packet.identity))
        .unwrap();
    assert!(!retained.dead && retained.attack_boxes().is_empty());
    let mut out = Vec::new();
    host.collect_peer([0x111, 11], [0; 2], 290, &mut out)?;
    let sent = transfer(0, out)?;
    let mut removed = sent.iter().filter(|m| m.opcode == DESTROY_OBJECT);
    let id = DestroyObjectPacket::decode_body(&removed.next().context("气体注销")?.body)?.0;
    assert_eq!(id, packet.identity);
    assert!(removed.next().is_none());
    for (sender, accepted) in [(22, false), (11, true), (11, false)] {
        assert_eq!(
            peer.receive_object(sender, ObjectMessage::Destroy(id), &room.collision)?,
            accepted
        );
    }
    for (battle, scene) in [&mut host, &mut peer].into_iter().zip(&mut scenes) {
        let m = &mut battle.monsters[0];
        m.objects
            .advance_on_map(291, m.position(), false, Some(&room.collision))?;
        assert_eq!(
            m.objects
                .outputs
                .iter()
                .filter(|v| matches!(v.3, Command::StopSound))
                .count(),
            1
        );
        scene.advance_instances(&mut m.objects, 4291)?;
        assert!(scene.particles.is_empty());
        assert!(!battle.has_object(id));
    }
    Ok(())
}
