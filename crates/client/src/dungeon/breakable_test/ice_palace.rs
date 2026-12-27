//! 冰雪宫殿从原图被动对象到怪物表的实际派发。
use super::*;
use dnf_protocol::{
    dungeon::MapCreateInfo,
    peer::{MAP_OBJECT_NETWORK, SUMMON_MONSTER, SummonPacket},
};

/// 只保留本次要检查的怪物，物件声明和门的行号按 MAP 原样取得。
fn palace(assets: &mut Assets, map: u16) -> Result<(DungeonScene, ActiveCharacter)> {
    let (mut scene, mut active) = benchmark_room::setup_monsters(assets, 0, 0, (6, 44))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut monsters = vec![];
    if map == 9108 {
        monsters.push(MapMonster {
            prefix: 0,
            list_index: 0,
            monster_unique_id: 10000,
            monster_index: 61704,
            monster_level: 50,
            monster_type: 3,
            is_box_monster: 0,
            box_index: 0,
        });
    }
    scene.entry.loading_room()?.start.info = MapInfo::Create(MapCreateInfo {
        map_index: map,
        items: vec![],
        hell_enabled: 0,
        monsters,
    });
    load_object_room(&mut scene, &active, assets, &maps, map)?;
    scene.combat = combat::RoomCombat::load(assets, &maps, scene.entry.loading_room()?, false, 0)?;
    scene
        .combat
        .battle
        .install_control(active.actor_id, None, 0);
    active.player.runtime.hit_enabled = false;
    Ok((scene, active))
}

/// 按 DungeonScene 的房间、角色和战斗更新顺序推进，保留跨帧的创建与退场。
pub(super) fn tick(
    scene: &mut DungeonScene,
    active: &mut ActiveCharacter,
    assets: &mut Assets,
    now: i32,
) -> Result<()> {
    active.player.runtime.resources.now_ms = now;
    scene.update_auras(active, &assets.pvf, now)?;
    active
        .player
        .update(now, &Default::default(), Some(scene.world.collision_map()))?;
    active.player.advance_particles(&assets.pvf)?;
    scene.collect_objects(active)?;
    scene.apply_object_actions(active, &assets.pvf, now)?;
    scene.advance_battle(active, now, assets)?;
    Ok(())
}

/// 按原距离启动倒计时，超过十秒才应生成会参与实际战斗的冰奈斯。
#[test]
fn ice_palace_ice() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for (map, index, mob) in [(9102, 8800, 1022), (9104, 8809, 50078)] {
        let (mut scene, mut active) = palace(&mut assets, map)?;
        let maps = MapCatalog::load(&assets.pvf)?;
        let (row, &[_, x, y, z]) = maps.maps[&map]
            .map
            .passive_objects
            .iter()
            .enumerate()
            .find(|(_, o)| o[0] == index as i32)
            .unwrap();
        let source = [MAP_OBJECT_NETWORK, row as u16];
        let pos = [x, y, z];
        for (a, n) in active.player.runtime.physics.axes.iter_mut().zip(pos) {
            a.position = n as f32;
        }
        for now in [0, 1, 10000, 10001, 10002, 10003, 10500] {
            active.player.runtime.resources.now_ms = now;
            scene.update_auras(&mut active, &assets.pvf, now)?;
            scene.collect_objects(&mut active)?;
            scene.apply_object_actions(&mut active, &assets.pvf, now)?;
            if now <= 10000 {
                assert!(scene.combat.battle.monsters.is_empty());
                assert!(scene.summons.0.is_empty());
            }
            if now >= 10001 {
                let expected = if index == 8800 { 2 } else { 1 };
                assert_eq!(scene.summons.0.len(), expected);
                assert!(
                    scene
                        .summons
                        .0
                        .iter()
                        .all(|s| s.summoner()[0] == MAP_OBJECT_NETWORK
                            && s.index == u32::from(mob)
                            && s.in_battle == (now > 10001))
                );
            }
        }
        let m = scene
            .combat
            .battle
            .monsters
            .iter()
            .find(|m| m.source() == Some(source))
            .context("missing monster summoned by the ice block")?;
        assert_eq!(
            (m.info.monster_index, m.info.monster_level, m.team()),
            (mob, 50, 100)
        );
        assert!(scene.summons.0.iter().all(|s| s.in_battle && s.map_source));
        // 8800 和 8809 的 16h 登记后继续等待自主选招，保持原 MAP 身份，不手动切攻击。
        let mut seen = std::collections::BTreeSet::new();
        for now in (10520..=30520).step_by(20) {
            tick(&mut scene, &mut active, &mut assets, now)?;
            for child in &scene.combat.battle.monsters {
                if child.source() == Some(source)
                    && let dnf_game::dungeon::battle::State::Attack(slot) = child.state
                {
                    seen.insert(slot);
                }
            }
        }
        assert!(!seen.is_empty(), "冰块 {index} 孵化的 {mob} 未发动攻击");
        eprintln!("冰块 {index} 孵化的 {mob} 自主选招 {seen:?}");
    }
    Ok(())
}

/// 洛丝两个血段各自触发命令，右边石像唤醒班图战士，左边石像再按帧召唤五人。
#[test]
fn ice_palace_queen() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = palace(&mut assets, 9108)?;
    let mut parent = None;
    let mut first = std::collections::BTreeMap::new();
    for now in (0..=65000).step_by(25) {
        let m = &mut scene.combat.battle.monsters[0];
        if now == 0 {
            m.hp = m.max_hp() * 60 / 100;
        }
        if now == 9000 {
            assert_eq!(
                scene
                    .summons
                    .0
                    .iter()
                    .filter(|s| s.index == 1013 && s.in_battle)
                    .count(),
                4
            );
            assert!(parent.is_none());
            m.hp = m.max_hp() * 20 / 100;
        }
        tick(&mut scene, &mut active, &mut assets, now)?;
        if let Some(o) = active
            .player
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 8140)
        {
            let (id, _) = parent.get_or_insert((o.local_identity(), now));
            assert_eq!(*id, o.local_identity());
        }
        for s in &scene.summons.0 {
            if s.index == 1013 {
                assert_eq!(s.summoner()[0], MAP_OBJECT_NETWORK);
            }
            if matches!(s.index, 56701 | 56702 | 56703 | 56704 | 56708) {
                let (id, _) = parent.context("未观察到 8140")?;
                assert_eq!(s.summoner(), id);
                assert_eq!((s.team, s.level), (100, 50));
                first.entry(s.index).or_insert(now);
            }
        }
        if first.len() == 5 && scene.summons.0.iter().all(|s| s.in_battle) {
            break;
        }
    }
    let (_, start) = parent.context("未生成 8140")?;
    // EmptyAni2 首帧 1000 ms，后续五帧各 10000 ms。
    for (i, index) in [56701, 56702, 56703, 56704, 56708].into_iter().enumerate() {
        assert_eq!(
            first.get(&index),
            Some(&(start + 1000 + 10000 * i as i32)),
            "{first:?}"
        );
        assert_eq!(
            scene
                .combat
                .battle
                .monsters
                .iter()
                .filter(|m| u32::from(m.info.monster_index) == index)
                .count(),
            1
        );
    }
    assert_eq!(
        scene
            .combat
            .battle
            .monsters
            .iter()
            .filter(|m| m.info.monster_index == 1013)
            .count(),
        4
    );
    Ok(())
}

/// 房主未靠近时先击破冰块。断裂效果不得再执行基本动作的召唤。
#[test]
fn ice_palace_destroy_before_timeout() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = palace(&mut assets, 9102)?;
    scene.update_auras(&mut active, &assets.pvf, 0)?;
    let traps = &mut scene.world.traps.as_mut().unwrap().world;
    let mut count = 0;
    for o in traps
        .instances
        .iter_mut()
        .filter(|o| o.definition.index == 8800)
    {
        assert_eq!(o.hp, Some(3000));
        o.damage(3000, true, 1)?;
        count += 1;
    }
    assert_eq!(count, 4);
    for now in [2, 2500, 10002, 10003] {
        active.player.runtime.resources.now_ms = now;
        scene.update_auras(&mut active, &assets.pvf, now)?;
        scene.apply_object_actions(&mut active, &assets.pvf, now)?;
    }
    assert!(scene.combat.battle.monsters.is_empty() && scene.summons.0.is_empty());
    Ok(())
}

/// 两端用实际席位、形状和角色编号，经过 NUDP 的重发与去重，核对 16h 不会制造第二份召唤。
#[test]
fn ice_palace_party() -> Result<()> {
    use crate::dungeon::equipment::tests::{party_room, transfer};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
    let (mut peer, mut other) = party_room(&mut assets, 10, 0)?;
    let (mut source, actor) = palace(&mut assets, 9102)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let &[_, x, y, z] = maps.maps[&9102]
        .map
        .passive_objects
        .iter()
        .find(|o| o[0] == 8800)
        .unwrap();
    for (scene, remote) in [(&mut host, false), (&mut peer, true)] {
        load_object_room(&mut source, &actor, &mut assets, &maps, 9102)?;
        std::mem::swap(&mut scene.world, &mut source.world);
        scene
            .world
            .advance_traps(&assets.pvf, 0, [].into(), remote, None)?;
        scene.outgoing.clear();
    }
    for a in [&mut local, &mut peer.others[0].active] {
        for (axis, v) in a.player.runtime.physics.axes.iter_mut().zip([x, y, z]) {
            axis.position = v as f32;
        }
    }
    let mut copies = vec![];
    for now in [1, 2, 10001, 10002, 10003, 10004] {
        for (scene, a) in [(&mut peer, &mut other), (&mut host, &mut local)] {
            a.player.runtime.resources.now_ms = now;
            scene.update_auras(a, &assets.pvf, now)?;
            scene.collect_objects(a)?;
            scene.apply_object_actions(a, &assets.pvf, now)?;
        }
        for msg in transfer(0, std::mem::take(&mut host.outgoing))? {
            if msg.opcode == SUMMON_MONSTER {
                let packet = SummonPacket::decode_body(&msg.body)?;
                assert_eq!(packet.source[0], MAP_OBJECT_NETWORK);
                assert_eq!(packet.team, 100);
                assert_eq!(packet.monsters.len(), 1);
                assert_eq!(packet.monsters[0].index, 1022);
                copies.push(msg.clone());
            }
            let opcode = msg.opcode;
            let accepted = peer.receive(9, msg, &mut other, &assets.pvf)?;
            if opcode == SUMMON_MONSTER {
                assert!(accepted);
            }
        }
    }
    assert!(!copies.is_empty());
    for msg in &copies {
        assert!(!peer.receive(9, msg.clone(), &mut other, &assets.pvf)?);
    }
    let summons = |scene: &DungeonScene| {
        scene
            .combat
            .battle
            .monsters
            .iter()
            .filter(|m| m.info.monster_index == 1022)
            .map(|m| (m.identity(), m.team(), m.source(), m.position()))
            .collect::<Vec<_>>()
    };
    assert_eq!(summons(&host).len(), copies.len());
    assert_eq!(summons(&host), summons(&peer));
    Ok(())
}
