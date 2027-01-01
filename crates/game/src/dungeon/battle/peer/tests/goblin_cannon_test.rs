//! 16108 哥布林炮弹以飞行终点为召唤坐标，原地停留的云雾不代替召唤出的怪物。
use super::*;
use dnf_protocol::peer::SummonPacket;

/// 逐一进入 56507 的全部原槽。帧步跨过 Z ≤ 1 时仍须派发召唤和云雾，各对象只清理一次。
#[test]
fn goblin_cannon_landing() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    for (slot, count) in [
        3, 3, 3, 3, 3, 6, 6, 6, 9, 6, 15, 4, 5, 5, 3, 3, 3, 4, 4, 4, 4, 25,
    ]
    .into_iter()
    .enumerate()
    {
        let (room, mut battle, group) = placement_with_maps(pvf, maps, 16108, 0, 60)?;
        let mut peer = Battle::load(pvf, maps, &room, false, 0)?;
        battle.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_index, 56507);
        m.set_master(Some(11), 0);
        let [x, y, _] = m.position();
        let target = super::candidate_test::character(11, 0, [x - 300, y, 0]);
        let mut player = actor(pvf, 11, target.position)?;
        player.runtime.hit_enabled = false;
        player
            .objects
            .install_scene([0x111, 11], false, Arc::from([target]));
        m.control.target = Some(target.key);
        m.right = false;
        m.next_think = 10000;
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
        let mut scene = crate::particle_scene::ParticleScene::default();
        let mut shots = BTreeMap::new();
        let mut clouds = std::collections::BTreeSet::new();
        let mut received = std::collections::BTreeSet::new();
        for now in (0..=9000).step_by(20) {
            player.runtime.resources.now_ms = now;
            battle.monsters[0].next_attack = i32::MAX;
            battle.update(&mut player, &room.collision, now, &[])?;
            battle.resolve_monster_summons(pvf, &room.collision, &mut player, &mut scene, now)?;
            for o in &battle.monsters[0].objects.instances {
                if o.definition.index == 8554 {
                    assert!(o.attack_boxes().is_empty());
                    clouds.insert(o.local_identity());
                    continue;
                }
                let index = match o.definition.index {
                    8347 => 61513,
                    8356..=8361 => o.definition.index - 8356 + 61514,
                    8365 => 61521,
                    id => panic!("slot={slot} unexpected OBJ {id}"),
                };
                assert!(o.attack_boxes().is_empty());
                let id = o.local_identity();
                if shots.insert(id, index).is_none() {
                    let expected =
                        last_action::Source::load(11, o.candidate(), &o.definition)?.unwrap();
                    peer.summons.last_sources.insert(id, expected);
                }
            }
            for msg in std::mem::take(&mut battle.summons.last_messages) {
                let p = SummonPacket::decode_body(&msg.body)?;
                let row = &p.monsters[0];
                assert!(received.insert(p.source));
                assert_eq!(u32::from(row.index), shots[&p.source]);
                assert_eq!((row.level, p.team, row.position[2]), (60, 100, 0));
                assert!(i32::from(row.position[0]) < x - 28);
                // 观察席尚未推进到落地帧，允许原动作执行时的 XY，拒绝改写固定 Z、队伍和重放。
                let mut altered = p.clone();
                altered.monsters[0].position[2] = 1;
                assert!(!peer.receive_summon(pvf, &room.collision, &player, altered, now)?);
                let mut altered = p.clone();
                altered.team = 200;
                assert!(!peer.receive_summon(pvf, &room.collision, &player, altered, now)?);
                assert!(peer.receive_summon(pvf, &room.collision, &player, p.clone(), now)?);
                assert!(!peer.receive_summon(pvf, &room.collision, &player, p, now)?);
            }
            battle.finish_solo_frame()?;
            if received.len() == count && battle.monsters[0].objects.instances.is_empty() {
                break;
            }
        }
        assert_eq!(
            (shots.len(), clouds.len(), received.len()),
            (count, count, count),
            "slot={slot}"
        );
        assert_eq!(peer.monsters.len(), count + 1);
        assert!(
            battle.monsters[0].objects.instances.is_empty(),
            "slot={slot}"
        );
    }
    Ok(())
}
