//! 天空城的定点落雷通过 ACT 选中角色，两席分别核对预警、直击和回收。
use super::*;
use crate::dungeon::equipment::tests::{party_room, transfer};
use dnf_game::global::animation::CurrentAnimationProc;
use dnf_protocol::party::Party;
use dnf_protocol::peer::{
    BehaviorPacket, CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DO_BEHAVIOR, DestroyObjectPacket, HIT,
    HP_DAMAGE, HitPacket, MAP_OBJECT_NETWORK, PassiveObjectHeader, StationaryObjectPacket,
    WarningData,
};

/// 16202 的七只 61413 减少一只时才触发。两名角色均离开预警点，仍由房主发出选中目标的直击。
#[test]
fn sky_flash_party() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let row = maps.maps[&16202]
        .map
        .passive_objects
        .iter()
        .position(|p| p[0] == 8487)
        .unwrap();
    let parent = [MAP_OBJECT_NETWORK, row.try_into()?];
    let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
    let (mut peer, mut guest) = party_room(&mut assets, 10, 0)?;
    for (scene, actor) in [(&mut host, &local), (&mut peer, &guest)] {
        let (room, _) = room_fixture(&mut assets, 16202, 60)?;
        scene.world = room.world;
        scene.combat.battle = room.combat.battle;
        let party = Party {
            id: 1,
            title: 0,
            capacity: 2,
            members: [Some(9), Some(10), None, None],
            leader: 0,
        };
        scene.combat.battle.install_control(
            actor.actor_id,
            Some(party),
            actor.player.runtime.resources.now_ms,
        );
        let monsters = &scene.combat.battle.monsters;
        assert_eq!(
            monsters
                .iter()
                .filter(|m| m.info.monster_index == 61413)
                .count(),
            7
        );
        assert_eq!(
            monsters
                .iter()
                .filter(|m| m.info.monster_index == 61412)
                .count(),
            3
        );
        scene.outgoing.clear();
    }
    for a in [
        &mut local,
        &mut host.others[0].active,
        &mut guest,
        &mut peer.others[0].active,
    ] {
        let r = &mut a.player.runtime;
        // 直击的绝对伤害为一万，提高生命上限以便逐次核对两份 13h 和 14h。
        r.attributes.set_base("[hp max]", 1_000_000)?;
        r.assign_hp(1_000_000, true);
        r.damage.clock = || 0;
        r.attributes.set_base("[stuck resistance]", -100000)?;
        r.physics.axes[0].position = if a.actor_id == 9 { 300. } else { 1250. };
        r.physics.axes[1].position = 330.;
    }
    let initial = guest.player.runtime.hp.value;
    let start = local.player.runtime.resources.now_ms;
    let mut warnings = vec![];
    let mut bolts = vec![];
    let mut removed = vec![];
    let mut claimed = vec![];
    let mut hits = 0;
    let mut reports = 0;
    for dt in (0..=1800).step_by(20) {
        let now = start + dt;
        for (scene, active) in [(&mut host, &mut local), (&mut peer, &mut guest)] {
            if dt == 100 {
                let monsters = &mut scene.combat.battle.monsters;
                monsters.remove(
                    monsters
                        .iter()
                        .position(|m| m.info.monster_index == 61413)
                        .unwrap(),
                );
            }
            for a in [&mut *active, &mut scene.others[0].active] {
                let r = &mut a.player.runtime.resources;
                r.now_ms = now;
                CurrentAnimationProc(&mut r.motions, now)?;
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
            scene.attack_members(active, &assets.pvf)?;
        }
        let messages = transfer(0, std::mem::take(&mut host.outgoing))?;
        // 提前送达的 13h 即使落点与对象完全正确，也不可越过 33h 的目标登记。
        for msg in messages.iter().filter(|m| m.opcode == HIT) {
            assert!(!peer.receive(9, msg.clone(), &mut guest, &assets.pvf)?);
        }
        for msg in messages {
            let op = msg.opcode;
            if op == CREATE_PASSIVE_OBJECT {
                let h = PassiveObjectHeader::decode(&msg.body)?;
                if h.index == 48012 {
                    let p = StationaryObjectPacket::<24>::decode_body(&msg.body)?;
                    assert_eq!(h.owner, Some(parent));
                    let data = WarningData::header(&p.data)?;
                    assert_eq!(
                        (data.index, data.speed, data.position),
                        (8498, 400, [800, 330, 0])
                    );
                    assert!(dt >= 100);
                    warnings.push(h.identity);
                } else if h.index == 8498 {
                    assert!(dt > 100);
                    assert_eq!(h.owner, Some(parent));
                    assert!(!h.moving);
                    let o = local
                        .player
                        .objects
                        .instances
                        .iter()
                        .find(|o| o.local_identity() == h.identity)
                        .context("预警后没有生成定点落雷")?;
                    assert!(o.map_append_hit_only() && !o.target_controlled_field());
                    // 4AD9CE 先读 8498 的队伍，4AA383 再覆盖为 8487 的实际队伍。
                    let source = host
                        .world
                        .traps
                        .as_ref()
                        .unwrap()
                        .world
                        .instances
                        .iter()
                        .find(|o| o.local_identity() == parent)
                        .context("落雷创建时缺少来源机关")?;
                    assert_eq!(o.definition.document.team, Some(100));
                    assert_eq!(source.definition.document.team, None);
                    assert_eq!(o.team, source.team);
                    bolts.push(h.identity);
                }
            }
            if op == DO_BEHAVIOR {
                let p = BehaviorPacket::decode_body(&msg.body)?;
                if bolts.contains(&p.source) && p.behavior == 0 {
                    claimed.extend(p.targets.into_iter().map(|t| (p.source, t)));
                }
            }
            if op == DESTROY_OBJECT {
                removed.push(DestroyObjectPacket::decode_body(&msg.body)?.0);
            }
            if op == HIT {
                let mut p = HitPacket::decode_body(&msg.body)?;
                assert!(claimed.contains(&(p.attacker, p.target)));
                if Some(p.target) == guest.player.runtime.network_identity {
                    let mut wrong = msg.clone();
                    p.contact_remaining[0] += 1;
                    wrong.body = p.encode_body();
                    assert!(!peer.receive(9, wrong, &mut guest, &assets.pvf)?);
                    hits += 1;
                }
            }
            assert!(
                peer.receive(9, msg.clone(), &mut guest, &assets.pvf)?,
                "房主 {op:x}，{dt} ms"
            );
            if op == HIT {
                assert!(!peer.receive(9, msg, &mut guest, &assets.pvf)?);
            }
        }
        for msg in transfer(1, std::mem::take(&mut peer.outgoing))? {
            let op = msg.opcode;
            assert_ne!(op, HIT);
            if op == HP_DAMAGE {
                reports += 1;
            }
            assert!(
                host.receive(10, msg, &mut local, &assets.pvf)?,
                "队员 {op:x}，{dt} ms"
            );
        }
    }
    assert_eq!(warnings.len(), 2);
    assert_eq!(bolts.len(), 2);
    assert!(warnings.iter().chain(&bolts).all(|id| removed.contains(id)));
    assert!(hits > 0);
    assert_eq!(reports, hits);
    assert!(guest.player.runtime.hp.value < initial);
    assert_eq!(
        host.others[0].active.player.runtime.hp.value,
        guest.player.runtime.hp.value
    );
    Ok(())
}
