//! 冰冻图腾的普通光环、运动子物件及地图本体分别保留创建者和控制席。
use super::*;
use crate::dungeon::equipment::tests::{party_room, transfer};
use dnf_game::character::active_status::ActiveStatus;
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, HIT, HP_DAMAGE, HitPacket,
    PassiveObjectHeader, passive_network,
};
use std::collections::BTreeSet;

/// 16010 由房主控制图腾。队员先在 8444 的攻击框内，第二轮退到框外但仍在冰冻半径内。
#[test]
fn charnak_totem_party() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let (row, &[_, x, y, _]) = maps.maps[&16010]
        .map
        .passive_objects
        .iter()
        .enumerate()
        .find(|(_, p)| p[0] == 8442)
        .context("16010 缺少冰冻图腾")?;
    let parent = [MAP_OBJECT_NETWORK, row.try_into()?];
    let (mut source, actor) = benchmark_room::setup_level(&mut assets, 0, 0, (6, 141), 27675, 60)?;
    let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
    let (mut peer, mut guest) = party_room(&mut assets, 10, 0)?;
    for scene in [&mut host, &mut peer] {
        load_object_room(&mut source, &actor, &mut assets, &maps, 16010)?;
        std::mem::swap(&mut scene.world, &mut source.world);
        scene.outgoing.clear();
    }
    for a in [
        &mut local,
        &mut peer.others[0].active,
        &mut guest,
        &mut host.others[0].active,
    ] {
        let r = &mut a.player.runtime;
        // 以异常脚本等级作为受体等级，排除等级差抵抗和 STUCK 对本次判交的干扰。
        r.level = 30;
        r.damage.clock = || 0;
        r.attributes.set_base("[stuck resistance]", -100000)?;
        let dx = if a.actor_id == 9 { -300 } else { 80 };
        for (axis, value) in r.physics.axes.iter_mut().zip([x + dx, y, 0]) {
            axis.position = value as f32;
        }
    }
    let initial = [local.player.runtime.hp.value, guest.player.runtime.hp.value];
    let start = local.player.runtime.resources.now_ms;
    let mut aura = None;
    let mut pulses = vec![];
    let mut removed = BTreeSet::new();
    let mut hits = vec![];
    let mut reports = 0;
    let mut freezes = 0;
    for dt in (0..=6800).step_by(20) {
        let now = start + dt;
        if dt == 3400 {
            // 主动画有三块十字形攻击框。斜向离开三块框，按地图纵深折算后仍在 240 内。
            for a in [&mut guest, &mut host.others[0].active] {
                a.player.runtime.physics.axes[0].position = (x + 177) as f32;
                a.player.runtime.physics.axes[1].position = (y - 44) as f32;
            }
        }
        if dt == 6400 {
            let totem = host
                .world
                .traps
                .as_mut()
                .unwrap()
                .world
                .instances
                .iter_mut()
                .find(|o| o.local_identity() == parent)
                .context("图腾提前消失")?;
            totem.damage(totem.hp.unwrap(), true, now)?;
        }
        for (scene, active) in [(&mut host, &mut local), (&mut peer, &mut guest)] {
            for a in [&mut *active, &mut scene.others[0].active] {
                a.player.runtime.resources.now_ms = now;
            }
            scene.update_auras(active, &assets.pvf, now)?;
            scene.apply_object_actions(active, &assets.pvf, now)?;
            for a in [&mut *active, &mut scene.others[0].active] {
                let p = &mut a.player;
                p.objects.advance_on_map(
                    now,
                    p.runtime.position(),
                    true,
                    Some(scene.world.collision_map()),
                )?;
                p.particles.advance(&assets.pvf, &mut p.objects, now)?;
            }
            scene.collect_objects(active)?;
        }
        for msg in transfer(0, std::mem::take(&mut host.outgoing))? {
            let op = msg.opcode;
            if op == CREATE_PASSIVE_OBJECT {
                let p = PassiveObjectHeader::decode(&msg.body)?;
                assert_eq!(p.identity[0], passive_network(0));
                match p.index {
                    8443 => {
                        assert!(!p.moving);
                        assert_eq!(p.owner, Some(parent));
                        assert!(aura.replace(p.identity).is_none());
                    }
                    8444 => {
                        assert!(p.moving);
                        assert_eq!(p.owner, aura);
                        pulses.push((p.identity, dt));
                    }
                    _ => anyhow::bail!("未预期的图腾子物件 {}", p.index),
                }
            }
            if op == DESTROY_OBJECT {
                let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                assert!(removed.insert(id));
            }
            assert!(
                peer.receive(9, msg, &mut guest, &assets.pvf)?,
                "房主 {op:x}，{dt} ms"
            );
        }
        for &(id, created) in &pulses {
            if removed.contains(&id) {
                continue;
            }
            for a in [&local, &peer.others[0].active] {
                let pulse = a
                    .player
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.local_identity() == id)
                    .with_context(|| format!("8444 未按 17h 回收，{dt} ms"))?;
                assert_eq!(pulse.team, Some(100));
                assert!(pulse.map_source_level.is_some());
                assert!(pulse.target_controlled_field() && pulse.attacks_field_target(0));
                // 光环采用定点创建的绝对高度 3，带 PTL 的攻击物件再叠加脚本偏移 2。
                assert_eq!(pulse.position(), [x, y, 3 + 2]);
                assert!(dt - created <= 200);
            }
        }
        host.attack_members(&mut local, &assets.pvf)?;
        assert!(!host.outgoing.iter().any(|m| m.opcode == HIT));
        peer.attack_members(&mut guest, &assets.pvf)?;
        for p in std::mem::take(&mut guest.player.runtime.resources.statuses.outgoing) {
            assert_eq!((p.source, p.parent), (Some(parent), None));
            assert_eq!((p.status, p.level), (ActiveStatus::Freeze as u8, 30));
            assert_eq!(dt, 5000);
            // 8442 未声明眩晕，8443 也不能冒充施加冰冻的 MAP 本体。拒收不应影响真实的 0E。
            let mut wrong_status = p.clone();
            wrong_status.status = ActiveStatus::Stun as u8;
            let mut wrong_owner = p.clone();
            wrong_owner.source = aura;
            for wrong in [wrong_status, wrong_owner] {
                assert!(!matches!(
                    host.receive(10, wrong.message()?, &mut local, &assets.pvf),
                    Ok(true)
                ));
            }
            let observer = &host.others[0].active.player.runtime;
            assert!(!observer.has_active_status(ActiveStatus::Freeze));
            assert!(!observer.has_active_status(ActiveStatus::Stun));
            freezes += 1;
            peer.outgoing.push(p.message()?);
        }
        for msg in transfer(1, std::mem::take(&mut peer.outgoing))? {
            let op = msg.opcode;
            if op == HIT {
                let p = HitPacket::decode_body(&msg.body)?;
                assert!(!p.stuck);
                assert_eq!(Some(p.target), guest.player.runtime.network_identity);
                hits.push(p.attacker);
            }
            if op == HP_DAMAGE {
                reports += 1;
            }
            assert!(
                host.receive(10, msg, &mut local, &assets.pvf)?,
                "队员 {op:x}，{dt} ms"
            );
        }
        if dt == 3400 {
            assert!(guest.player.runtime.hp.value < initial[1]);
            assert!(!guest.player.runtime.has_active_status(ActiveStatus::Freeze));
        }
        if dt == 5100 {
            for a in [&guest, &host.others[0].active] {
                assert!(a.player.runtime.has_active_status(ActiveStatus::Freeze));
            }
        }
    }
    assert_eq!(pulses.len(), 2);
    for (i, &(id, created)) in pulses.iter().enumerate() {
        let due = (i as i32 + 1) * 3000;
        assert!((due..=due + 40).contains(&created));
        assert!(removed.contains(&id));
    }
    assert_eq!(hits, [pulses[0].0]);
    assert_eq!((reports, freezes), (1, 1));
    assert_eq!(local.player.runtime.hp.value, initial[0]);
    assert_eq!(
        host.others[0].active.player.runtime.hp.value,
        guest.player.runtime.hp.value
    );
    assert!(removed.contains(&aura.context("未创建图腾光环")?));
    for a in [&local, &peer.others[0].active] {
        assert!(a.player.objects.instances.is_empty());
    }
    Ok(())
}
