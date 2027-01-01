//! 利库天井的地图预警、延迟创建与受击端判交。
use super::*;
use crate::dungeon::equipment::tests::{party_room, transfer};
use dnf_protocol::peer::{
    BehaviorPacket, CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DO_BEHAVIOR, DestroyObjectPacket,
    PassiveObjectHeader, StationaryObjectPacket, WarningChild, WarningData, passive_network,
};
use std::collections::BTreeSet;

/// 保留 9005 第一台投石车的原行号，隔离其他投石车的同帧重叠。房主闪避，队员留在落点。
#[test]
fn ridge_snowball_party() -> Result<()> {
    snowball_contact(false)
}

/// 4F952D 传递 STUCK 时仍交付事件九。队员没有 14h，房主在空中即按命中行为注销该发。
#[test]
fn ridge_snowball_party_stuck() -> Result<()> {
    snowball_contact(true)
}

/// 只改变受体的回避属性，两个席位仍按真实警示、物件、判交和移除顺序推进。
fn snowball_contact(stuck: bool) -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut source, actor) = room_fixture_test::setup_monsters(&mut assets, 0, 1, (6, 42))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let row = maps.maps[&9005]
        .map
        .passive_objects
        .iter()
        .position(|p| p[0] == 8104)
        .unwrap() as u16;
    let parent = [MAP_OBJECT_NETWORK, row];
    let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
    let (mut peer, mut guest) = party_room(&mut assets, 10, 0)?;
    for scene in [&mut host, &mut peer] {
        load_object_room(&mut source, &actor, &mut assets, &maps, 9005)?;
        std::mem::swap(&mut scene.world, &mut source.world);
        scene
            .world
            .objects
            .retain(|o| o.id != 8104 || o.map_row == Some(row));
        scene.outgoing.clear();
    }
    for a in [
        &mut local,
        &mut peer.others[0].active,
        &mut guest,
        &mut host.others[0].active,
    ] {
        let r = &mut a.player.runtime;
        r.damage.clock = || 0;
        r.attributes
            .set_base("[stuck resistance]", if stuck { 100000 } else { -100000 })?;
        let x = if a.actor_id == 9 { 400 } else { 600 };
        for (axis, value) in r.physics.axes.iter_mut().zip([x, 500, 0]) {
            axis.position = value as f32;
        }
    }
    let start = local.player.runtime.resources.now_ms;
    let initial = [local.player.runtime.hp.value, guest.player.runtime.hp.value];
    let mut markers = BTreeSet::new();
    let mut balls = BTreeSet::new();
    let mut removed = BTreeSet::new();
    let mut hit = None;
    let mut on_attack = None;
    let mut reports = 0;
    let mut declared = false;
    for dt in [0, 4999].into_iter().chain((5000..=10000).step_by(20)) {
        let now = start + dt;
        for (scene, active) in [(&mut host, &mut local), (&mut peer, &mut guest)] {
            for a in [&mut *active, &mut scene.others[0].active] {
                let r = &mut a.player.runtime;
                r.resources.now_ms = now;
                if a.actor_id == 9 && !markers.is_empty() {
                    r.physics.axes[0].position = 300.;
                }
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
            if op == DO_BEHAVIOR {
                let b = BehaviorPacket::decode_body(&msg.body)?;
                declared |= b.source == parent && b.action == [10, 0];
                // 零贯穿也能发 17h。额外区分命中触发器 1 与着地触发器 2 的同一销毁行为。
                if balls.contains(&b.source) && b.trigger == 1 {
                    assert_eq!(b.behavior, 1);
                    assert_eq!(b.targets, [b.source]);
                    assert!(on_attack.replace(b.source).is_none());
                }
            }
            if op == CREATE_PASSIVE_OBJECT {
                let p = PassiveObjectHeader::decode(&msg.body)?;
                assert_eq!(p.owner, Some(parent));
                assert_eq!(p.identity[0], passive_network(0));
                if p.index == 48012 {
                    assert!(declared);
                    let mut mark = StationaryObjectPacket::<24>::decode_body(&msg.body)?;
                    let mut child = WarningData::header(&mark.data)?;
                    assert_eq!((child.index, child.position[2]), (8105, 400));
                    assert!(markers.insert(p.identity));
                    // 预警里的高度受 ACT 固定值约束，篡改不应消耗正确声明。
                    child.position[2] -= 1;
                    let mut wrong = mark.clone();
                    wrong.data = child.encode();
                    assert!(!peer.receive(9, wrong.message(), &mut guest, &assets.pvf)?);
                    // 其他 MAP 行没有对应 33h，拒收后原请求仍应可用。
                    mark.owner = Some([MAP_OBJECT_NETWORK, row + 1]);
                    assert!(!peer.receive(9, mark.message(), &mut guest, &assets.pvf)?);
                } else {
                    assert_eq!(p.index, 8105);
                    assert!(balls.insert(p.identity));
                    // 子物件使用标记登记的三轴，不能按收包时角色的新位置重新瞄准。
                    let WarningChild::Stationary(mut ball) = WarningChild::decode(&msg.body)?
                    else {
                        anyhow::bail!("雪球应由无运动 PTL 的预警生成")
                    };
                    assert_eq!(ball.position[2], 400);
                    ball.position[2] -= 1;
                    let wrong = WarningChild::Stationary(ball).message()?;
                    assert!(!peer.receive(9, wrong, &mut guest, &assets.pvf)?);
                }
            }
            if op == DESTROY_OBJECT {
                let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                assert!(markers.contains(&id) || balls.contains(&id));
                assert!(removed.insert(id));
            }
            assert!(
                peer.receive(9, msg.clone(), &mut guest, &assets.pvf)?,
                "房主 {op:x}，{dt} ms"
            );
            if op == CREATE_PASSIVE_OBJECT {
                if markers.len() == 2 && balls.is_empty() {
                    // 两名角色的 33h 声明已经用尽，换新编号也不应再创建预警。
                    let mut extra = StationaryObjectPacket::<24>::decode_body(&msg.body)?;
                    extra.identity[1] += 1;
                    assert!(!peer.receive(9, extra.message(), &mut guest, &assets.pvf)?);
                }
                assert!(!peer.receive(9, msg, &mut guest, &assets.pvf)?);
            }
        }
        for id in balls.difference(&removed) {
            let mut positions = vec![];
            for a in [&local, &peer.others[0].active] {
                let ball = a
                    .player
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.local_identity() == *id)
                    .unwrap();
                assert_eq!(ball.team, Some(100));
                assert!(ball.target_controlled_field() && ball.attacks_field_target(0));
                positions.push(ball.position());
            }
            assert_eq!(positions[0], positions[1]);
        }
        host.attack_members(&mut local, &assets.pvf)?;
        assert!(!host.outgoing.iter().any(|m| m.opcode == HIT));
        peer.attack_members(&mut guest, &assets.pvf)?;
        for msg in transfer(1, std::mem::take(&mut peer.outgoing))? {
            let op = msg.opcode;
            if op == HIT {
                let p = HitPacket::decode_body(&msg.body)?;
                assert!(balls.contains(&p.attacker));
                assert_eq!(p.stuck, stuck);
                assert_eq!(Some(p.target), guest.player.runtime.network_identity);
                assert!(hit.replace(p.attacker).is_none());
            }
            if op == HP_DAMAGE {
                reports += 1;
            }
            assert!(
                host.receive(10, msg, &mut local, &assets.pvf)?,
                "队员 {op:x}，{dt} ms"
            );
            if op == HIT {
                let ball = local
                    .player
                    .objects
                    .instances
                    .iter()
                    .find(|o| Some(o.local_identity()) == hit)
                    .unwrap();
                assert!(
                    ball.dead && ball.position()[2] > 0,
                    "命中帧未注销或已触地，STUCK={stuck}"
                );
            }
        }
        if removed.len() == 4 && peer.others[0].active.player.objects.instances.is_empty() {
            break;
        }
    }
    assert_eq!((markers.len(), balls.len(), removed.len()), (2, 2, 4));
    assert_eq!(reports, usize::from(!stuck));
    assert_eq!(on_attack, hit);
    assert!(removed.contains(&hit.context("未命中队员")?));
    assert_eq!(local.player.runtime.hp.value, initial[0]);
    assert_eq!(guest.player.runtime.hp.value < initial[1], !stuck);
    assert_eq!(
        host.others[0].active.player.runtime.hp.value,
        guest.player.runtime.hp.value
    );
    for a in [&local, &peer.others[0].active] {
        assert!(a.player.objects.instances.is_empty());
    }
    Ok(())
}
