//! 融合后 56409 的原攻击二。两席经实际战斗、物件、收包入口收发预警和落石。
use super::*;
use crate::dungeon::equipment::tests::{party_room, transfer};
use dnf_protocol::{
    party::Party,
    peer::{
        BehaviorPacket, CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DO_BEHAVIOR, DestroyObjectPacket,
        HIT, HitPacket, MotionPacket, ObjectMessage, PassiveObjectHeader, SetStatePacket,
    },
};

/// 只把融合结果放进 7103 首行。按 04/05 选择攻击，再交回房主。
fn stone_room(
    assets: &mut Assets,
    maps: &MapCatalog,
    id: u16,
    handoff: bool,
) -> Result<(DungeonScene, ActiveCharacter)> {
    let (mut scene, mut active) = party_room(assets, id, 0)?;
    let (mut source, _) = setup_level(assets, 0, 1, ASTRAY_THIEF, 27675, 60)?;
    let room = source.entry.loading_room()?;
    room.map_index = 7103;
    room.gates.clear();
    let entry = &maps.maps[&7103];
    room.collision = dnf_game::world::CNRDMap::load(&assets.pvf, &entry.path, &entry.map)?;
    let MapInfo::Create(data) = &mut room.start.info else {
        unreachable!()
    };
    data.map_index = 7103;
    data.monsters.truncate(1);
    let first = &mut data.monsters[0];
    first.list_index = 0;
    first.monster_index = 56409;
    first.monster_level = 58;
    scene.world = MapScene::load_dungeon(assets, maps, room)?;
    scene.combat = RoomCombat::load(assets, maps, room, false, 100)?;
    let party = Party {
        id: 1,
        title: 0,
        capacity: 2,
        members: [Some(9), Some(10), None, None],
        leader: 0,
    };
    let battle = &mut scene.combat.battle;
    let object = battle.monsters[0].identity();
    let sender = if id == 9 { 10 } else { 9 };
    battle.install_control(
        id,
        Some(Party {
            leader: u8::from(id == 9),
            ..party
        }),
        100,
    );
    let map = scene.world.collision_map();
    // 与游戏层的 7103 回放共用世界坐标，避免把世界落点再经过屏幕反投影。
    let point = [700, 300];
    assert!(battle.receive_object(
        sender,
        ObjectMessage::Motion(MotionPacket {
            object,
            owner: [0x111, sender],
            room: [0; 2],
            position: [point[0] as f32, point[1] as f32, 0.],
            velocity: [0.; 3],
            acceleration: [0; 3],
            remaining: [-1; 3],
            direction: 1
        }),
        map
    )?);
    assert!(battle.receive_object(
        sender,
        ObjectMessage::State(SetStatePacket {
            network_id: object[0],
            object_id: object[1],
            state: 8,
            arguments: vec![2]
        }),
        map
    )?);
    battle.install_control(id, Some(party), 100);
    for a in [&mut active, &mut scene.others[0].active] {
        let r = &mut a.player.runtime;
        r.attributes.set_base("[hp max]", 1_000_000)?;
        r.assign_hp(1_000_000, true);
        r.attributes.set_base("[stuck resistance]", -100_000)?;
        r.damage.clock = || 0;
        r.attack_enabled = false;
        // 用相对距离决定 2000 ms 时怪物是否换主。已经发出的物件仍由创建席保管。
        let x = point[0]
            + if a.actor_id == 9 {
                -300
            } else if handoff {
                -170
            } else {
                -500
            };
        for (axis, value) in r.physics.axes.iter_mut().zip([x, point[1], 0]) {
            axis.position = value as f32;
            axis.velocity = 0.;
        }
    }
    scene.world.follow_world([point[0] - 300, point[1]]);
    scene.outgoing.clear();
    Ok((scene, active))
}

/// 对落石预警、首击、二次五连落石和触地火花逐个核对 15 / 17 与收包后的场景实例。
#[test]
fn noirpera_stone_party() -> Result<()> {
    replay_stones(false)?;
    replay_stones(true)
}

/// 首轮预警由房主下发。重新分配怪物控制权不能抹掉尚未落地的预警或转移子物件的网络域。
fn replay_stones(handoff: bool) -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut maps = MapCatalog::load(&assets.pvf)?;
    maps.maps.get_mut(&7103).unwrap().map.dungeon.monsters[0].index = 56409;
    let (mut host, mut local) = stone_room(&mut assets, &maps, 9, handoff)?;
    let (mut peer, mut guest) = stone_room(&mut assets, &maps, 10, handoff)?;
    let landing = local.player.runtime.position();
    let waiting = guest.player.runtime.position();
    let monster = host.combat.battle.monsters[0].identity();
    let mut declared = false;
    let mut changed = false;
    let mut created = BTreeMap::new();
    let mut removed = BTreeSet::new();
    let mut hits = BTreeSet::new();
    let mut rendered = BTreeSet::new();
    let mut font = Font::new(assets.font()?)?;
    let mut end = None;
    for now in (110..=8500).step_by(10) {
        let hp = [local.player.runtime.hp.value, guest.player.runtime.hp.value];
        for (d, a) in [(&mut host, &mut local), (&mut peer, &mut guest)] {
            for role in [&mut *a, &mut d.others[0].active] {
                role.player.runtime.resources.now_ms = now;
                // 房主接首击，队员接后续落石。其余落石穿过空位，覆盖触地回收。
                let follow = end.is_some();
                role.player.runtime.hit_enabled = if role.actor_id == 9 {
                    !hits.contains(&8854)
                } else {
                    follow && !hits.contains(&8856)
                };
                if role.actor_id == 10 {
                    let point = if follow && !hits.contains(&8856) {
                        landing
                    } else {
                        waiting
                    };
                    role.player.runtime.physics.axes[0].position = point[0] as f32;
                }
            }
            d.update_auras(a, &assets.pvf, now)?;
            d.advance_battle(a, now, &mut assets)?;
            d.collect_objects(a)?;
        }
        for msg in transfer(0, std::mem::take(&mut host.outgoing))? {
            match msg.opcode {
                DO_BEHAVIOR => {
                    let p = BehaviorPacket::decode_body(&msg.body)?;
                    if p.source == monster && p.action == [9, 2] {
                        assert_eq!(
                            p.targets.into_iter().collect::<BTreeSet<_>>(),
                            BTreeSet::from([[0x111, 9], [0x111, 10]])
                        );
                        declared = true;
                    }
                }
                CREATE_PASSIVE_OBJECT => {
                    let p = PassiveObjectHeader::decode(&msg.body)?;
                    if matches!(p.index, 48012 | 8854 | 8856 | 30389) {
                        assert!(created.insert(p.identity, p.index).is_none());
                        assert!(declared, "物件创建早于受体声明");
                        if p.index == 8856 {
                            end.get_or_insert(now + 2600);
                        }
                    }
                }
                DESTROY_OBJECT => {
                    let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                    if created.contains_key(&id) {
                        assert!(removed.insert(id));
                    }
                }
                HIT => {
                    let p = HitPacket::decode_body(&msg.body)?;
                    if let Some(&index) = created.get(&p.attacker) {
                        assert_eq!(index, 8854);
                        assert!(
                            hits.insert(index) && !p.stuck && local.player.runtime.hp.value < hp[0]
                        );
                    }
                }
                _ => {}
            }
            assert!(
                peer.receive(9, msg.clone(), &mut guest, &assets.pvf)?,
                "{now}: {msg:?}"
            );
            if msg.opcode == CREATE_PASSIVE_OBJECT {
                assert!(!peer.receive(9, msg, &mut guest, &assets.pvf)?);
            }
        }
        for msg in transfer(1, std::mem::take(&mut peer.outgoing))? {
            if msg.opcode == HIT {
                let p = HitPacket::decode_body(&msg.body)?;
                if let Some(&index) = created.get(&p.attacker) {
                    assert_eq!(index, 8856);
                    assert!(
                        hits.insert(index) && !p.stuck && guest.player.runtime.hp.value < hp[1]
                    );
                }
            }
            let accepted = host.receive(10, msg.clone(), &mut local, &assets.pvf)?;
            if !accepted && msg.opcode == dnf_protocol::peer::MONSTER_AI_CONDITION {
                // 换主时重复发布未变化的两列，接收入口只返回是否发生变化。
                let m = &host.combat.battle.monsters[0];
                assert_eq!(m.master(), Some(10));
                for row in dnf_protocol::peer::MonsterAICondition::decode_body(&msg.body)? {
                    assert_eq!(
                        (row.object, Some([row.hp, row.allies])),
                        (monster, m.ai_condition())
                    );
                }
            } else {
                assert!(accepted, "{now}: {msg:?}");
            }
        }
        changed |= host.combat.battle.monsters[0].master() == Some(10);
        for m in &host.combat.battle.monsters {
            for o in m
                .objects
                .instances
                .iter()
                .filter(|o| !o.dead && matches!(o.definition.index, 8856 | 30389))
            {
                if (o.definition.index == 8856 && o.position()[2] > 150)
                    || (o.definition.index == 30389
                        && o.layer_color(true).is_none_or(|v| v[3] >= 200))
                    || !rendered.insert(o.definition.index)
                {
                    continue;
                }
                let mut scene = host.scene(&mut assets, &mut font, &local)?;
                let [owner, uid] = m.identity();
                let prefix = format!("mob-{owner}-{uid}-object-{}", o.id);
                let main = scene
                    .document
                    .controls
                    .iter()
                    .position(|c| c.name == prefix)
                    .context("未绘制落石主体")?;
                assert_eq!(scene.states[main].animation_color, o.layer_color(true));
                for (i, control) in scene.document.controls.iter().enumerate() {
                    if control.name.starts_with(&format!("{prefix}-layer-")) {
                        assert!(scene.states[i].animation_color.is_none());
                    }
                }
                let mut full = Canvas::desktop()?;
                scene.render(&mut assets, &mut font, &mut full)?;
            }
        }
        if end.is_some_and(|t| now >= t) {
            break;
        }
    }
    assert_eq!(changed, handoff);
    for (index, expected) in [(48012, 7), (8854, 2), (8856, 5), (30389, 5)] {
        assert_eq!(
            created.values().filter(|&&i| i == index).count(),
            expected,
            "{index}, {created:?} hits {hits:?}"
        );
    }
    assert!(hits.contains(&8854) && hits.contains(&8856), "{hits:?}");
    assert_eq!(rendered, BTreeSet::from([8856, 30389]));
    assert_eq!(removed, created.keys().copied().collect());
    for d in [&host, &peer] {
        assert!(
            d.combat
                .battle
                .monsters
                .iter()
                .flat_map(|m| &m.objects.instances)
                .all(|o| !created.contains_key(&o.local_identity()))
        );
    }
    Ok(())
}
