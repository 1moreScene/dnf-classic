//! 复用地下城加载和离屏绘制入口，检查原图动态物件与末动作附层。
use super::*;
use crate::dungeon::meteor_test::{ASTRAY_THIEF, setup_monsters};
use crate::{canvas::Canvas, font::Font};

/// 按指定地图的实际摆放替换测试房间记录，保留副本相机和战斗消息入口。
fn room_fixture(
    assets: &mut Assets,
    index: u16,
    level: u8,
) -> Result<(DungeonScene, ActiveCharacter)> {
    let (mut dungeon, active) = setup_monsters(assets, 0, 1, ASTRAY_THIEF)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let room = dungeon.entry.loading_room()?;
    room.map_index = index;
    room.gates.clear();
    let entry = &maps.maps[&index];
    room.collision = dnf_game::world::CNRDMap::load(&assets.pvf, &entry.path, &entry.map)?;
    let MapInfo::Create(data) = &mut room.start.info else {
        unreachable!()
    };
    data.map_index = index;
    let template = data.monsters[0].clone();
    data.monsters.clear();
    for (i, placement) in entry.map.dungeon.monsters.iter().enumerate() {
        let mut row = template.clone();
        row.list_index = i.try_into()?;
        row.monster_unique_id += u16::try_from(i)?;
        row.monster_index = placement.index.try_into()?;
        row.monster_level = level;
        data.monsters.push(row);
    }
    dungeon.world = MapScene::load_dungeon(assets, &maps, room)?;
    dungeon.combat.battle = Battle::load(&assets.pvf, &maps, room, false, 0)?;
    dungeon
        .combat
        .battle
        .install_control(active.actor_id, None, 0);
    Ok((dungeon, active))
}

/// 9310 原图的四枚活蛋在领主死亡后继续孵化，幼龙创建当帧即死且不重复报告频道击杀。
#[test]
fn last_actions_boss_room() -> Result<()> {
    use dnf_pvf::town::dungeon::DungeonScript;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = room_fixture(&mut assets, 9310, 60)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let script = DungeonScript::load(&assets.pvf, 45)?;
    let boss_position = script.mazes[0].boss_map[0].map(|v| v as u8);
    let layout = maps.layout(
        &script,
        DungeonInfo {
            dungeon_index: 45,
            dungeon_difficulty: 0,
            maze_index: 0,
            boss_position,
            seal_door_position: Default::default(),
        },
    )?;
    let room = scene.entry.loading_room()?;
    let mut start = room.start.clone();
    start.position = boss_position;
    let MapInfo::Create(data) = &mut start.info else {
        unreachable!()
    };
    data.monsters[0].monster_type = 3;
    let uid = data.monsters[0].monster_unique_id;
    *room = layout.room(&assets.pvf, &maps, &script, start)?;
    scene.world = MapScene::load_dungeon(&mut assets, &maps, room)?;
    scene.combat.battle = Battle::load(&assets.pvf, &maps, room, false, 0)?;
    scene
        .combat
        .battle
        .install_control(active.actor_id, None, 0);
    for now in [0, 4999, 5000, 5010, 5100, 5400, 5500] {
        active.player.runtime.resources.now_ms = now;
        scene.world.advance_traps(
            &assets.pvf,
            now,
            [].into(),
            false,
            Some((0, &mut active.player.objects)),
        )?;
        scene.apply_object_actions(&mut active, &assets.pvf, now)?;
        if now == 0 {
            scene.combat.battle.monsters[0].confirm_death()?;
            let [lo, hi] = uid.to_le_bytes();
            let check = Frame {
                kind: 0,
                opcode: BOSS_CHECK,
                body: vec![1, 1, lo, hi],
            };
            scene.battle_frame(&mut assets, &check, 0, &mut active)?;
        }
        let battle = &scene.combat.battle;
        assert!(battle.open());
        if now == 5100 {
            assert_eq!(battle.monsters.len(), 5);
            for m in &battle.monsters[1..] {
                assert_eq!((m.info.monster_index, m.hp), (61455, 0));
            }
        }
        scene.advance_battle(&mut active, now, &BTreeSet::new(), &mut assets)?;
    }
    assert_eq!(scene.combat.battle.monsters.len(), 1);
    assert!(
        !scene
            .commands
            .iter()
            .any(|(code, _)| matches!(*code, DIE_MONSTER | BOSS_CHECK))
    );
    Ok(())
}

/// 用 9001 的两台投石车构造多领主校验。仅最后一次确认销毁敌方必毁物件，末动作仍执行。
#[test]
fn last_actions_boss_devices() -> Result<()> {
    use dnf_protocol::peer::DESTROY_OBJECT;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = room_fixture(&mut assets, 9001, 41)?;
    scene
        .world
        .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
    let world = &mut scene.world.traps.as_mut().unwrap().world;
    let mut devices = world
        .instances
        .iter_mut()
        .filter(|o| o.definition.index == 8104);
    devices.next().unwrap().team = Some(0);
    assert_eq!(devices.next().unwrap().team, Some(100));
    world.take_messages();
    let initial = scene.combat.battle.monsters.len();
    for last in [0, 1, 1] {
        let m = &mut scene.combat.battle.monsters[usize::from(last)];
        m.info.monster_type = 3;
        m.confirm_death()?;
        let [lo, hi] = m.info.monster_unique_id.to_le_bytes();
        let check = Frame {
            kind: 0,
            opcode: BOSS_CHECK,
            body: vec![1, last, lo, hi],
        };
        scene.battle_frame(&mut assets, &check, 0, &mut active)?;
        let world = &scene.world.traps.as_ref().unwrap().world;
        assert_eq!(
            world
                .instances
                .iter()
                .filter(|o| o.dead && o.definition.index == 8104)
                .count(),
            usize::from(last)
        );
    }
    let messages = scene.world.traps.as_mut().unwrap().world.take_messages();
    assert_eq!(
        messages
            .iter()
            .filter(|m| m.opcode == DESTROY_OBJECT)
            .count(),
        1
    );
    for now in [10, 110] {
        scene
            .world
            .advance_traps(&assets.pvf, now, [].into(), false, None)?;
        scene.apply_object_actions(&mut active, &assets.pvf, now)?;
    }
    assert_eq!(scene.combat.battle.monsters.len(), initial + 1);
    Ok(())
}

/// 清掉地图怪后，龙蛋孵化或复仇骑士复活。门的附件和过门请求必须同时关闭、同时恢复。
#[test]
fn last_actions_pathgates() -> Result<()> {
    use dnf_game::dungeon::path_gates;
    use dnf_pvf::town::dungeon::DungeonScript;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    for (dungeon, index, level, pos, trigger) in
        [(45, 9309, 55, [1, 0], 5000), (63, 16205, 60, [5, 0], 10000)]
    {
        let (mut scene, mut active) = room_fixture(&mut assets, index, level)?;
        let script = DungeonScript::load(&assets.pvf, dungeon)?;
        let room = scene.entry.loading_room()?;
        let map = &maps.maps[&room.map_index].map.dungeon;
        room.gates = path_gates(
            script.pathgate_object.unwrap(),
            map.pathgate_pos.unwrap(),
            map.greed[0][0],
            pos,
            script.mazes[0].boss_map[0],
        );
        scene.world = MapScene::load_dungeon(&mut assets, &maps, room)?;
        let gates = room.gates.clone();
        let gate = gates
            .iter()
            .find(|g| g.direction == Direction::Left)
            .unwrap();
        let [x, y, w, h] = gate.area();
        let at = [x + w / 2, y + h / 2];
        let held = BTreeSet::from([LogicalKey::Left as i32]);
        let attachments = |scene: &DungeonScene| {
            let objects = &scene.world.objects;
            objects[objects.len() - gates.len()..]
                .iter()
                .map(|o| {
                    o.animations
                        .iter()
                        .map(|a| a.path.clone())
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        };
        let closed = attachments(&scene);
        let uids: Vec<_> = scene
            .combat
            .battle
            .monsters
            .iter()
            .map(|m| m.info.monster_unique_id)
            .collect();
        for uid in uids {
            assert!(!scene.combat.gates_open);
            let death = MonsterDied {
                uid,
                drops: vec![],
                marks: 0,
                boss: None,
            };
            let frame = Frame {
                kind: 0,
                opcode: MONSTER_DIED,
                body: death.body()?,
            };
            scene.battle_frame(&mut assets, &frame, 0, &mut active)?;
        }
        let open = attachments(&scene);
        assert_ne!(open, closed);
        for now in [0, 400, trigger - 1, trigger, trigger + 10, trigger + 100] {
            active.player.runtime.resources.now_ms = now;
            scene.world.advance_traps(
                &assets.pvf,
                now,
                [].into(),
                false,
                Some((0, &mut active.player.objects)),
            )?;
            scene.apply_object_actions(&mut active, &assets.pvf, now)?;
            scene.advance_battle(&mut active, now, &BTreeSet::new(), &mut assets)?;
            let clear = scene.combat.battle.open();
            assert_eq!(scene.combat.gates_open, clear, "MAP {index} 时刻 {now}");
            assert_eq!(&attachments(&scene), if clear { &open } else { &closed });
            if now < trigger {
                assert!(clear);
            }
        }
        assert!(!scene.combat.battle.open());
        assert!(scene.combat.gate_request(&gates, at, &held).is_none());
        // 保留最后一只敌人时门仍关闭。普通召唤物生命耗尽后没有频道 38。
        for (delay, keep) in [(200, 1), (300, 0)] {
            let mut alive = 0;
            for m in &mut scene.combat.battle.monsters {
                if !m.is_map_monster() && m.hostile && m.hp > 0 {
                    alive += 1;
                    if alive > keep {
                        m.hp = 0;
                    }
                }
            }
            assert!(alive > keep);
            let now = trigger + delay;
            active.player.runtime.resources.now_ms = now;
            scene.advance_battle(&mut active, now, &BTreeSet::new(), &mut assets)?;
            assert_eq!(
                &attachments(&scene),
                if keep == 0 { &open } else { &closed }
            );
            assert_eq!(
                scene
                    .combat
                    .gate_request(&gates, at, &held)
                    .map(|req| req.position),
                (keep == 0).then(|| gate.destination.unwrap().map(|v| v as u8))
            );
        }
    }
    Ok(())
}

/// 从两张实际 MAP 破坏全部投石车，核对普通地图行和末动作召唤各自的数量与位置。
#[test]
fn last_actions_catapults() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for (index, count) in [(9001, 2), (9005, 4)] {
        let (mut dungeon, mut active) = room_fixture(&mut assets, index, 41)?;
        let initial = dungeon.combat.battle.monsters.len();
        assert_eq!(
            dungeon
                .combat
                .battle
                .monsters
                .iter()
                .filter(|m| m.info.monster_index == 56705)
                .count(),
            usize::from(index == 9005)
        );
        let mut origins = vec![];
        for now in [0, 10, 109, 110, 500] {
            dungeon.world.advance_traps(
                &assets.pvf,
                now,
                std::sync::Arc::from([]),
                false,
                Some((0, &mut active.player.objects)),
            )?;
            dungeon.apply_object_actions(&mut active, &assets.pvf, now)?;
            if now == 0 {
                for o in &mut dungeon.world.traps.as_mut().unwrap().world.instances {
                    if o.definition.index == 8104 {
                        let [x, y, _] = o.position();
                        origins.push([x - 20, y, 60]);
                        o.damage(4000, true, 10)?;
                    }
                }
                assert_eq!(origins.len(), count);
            }
            let battle = &dungeon.combat.battle;
            assert_eq!(
                battle.monsters.len(),
                initial + if now >= 110 { count } else { 0 }
            );
            for m in &battle.monsters[initial..] {
                assert!(origins.contains(&m.position()));
                assert_eq!(m.info.monster_index, 56705);
            }
        }
    }
    Ok(())
}

/// 隐去 Count.ani 后比较同一帧像素，死亡本体不可见以后仍需绘制独立倒计时。
#[test]
fn last_actions_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    for index in [16205, 7104, 7106] {
        let (mut dungeon, mut active) = room_fixture(&mut assets, index, 60)?;
        let m = &mut dungeon.combat.battle.monsters[0];
        let [x, y, _] = m.position();
        dungeon.world.follow_world([x, y]);
        m.confirm_death()?;
        if index == 16205 {
            assert_eq!(dungeon.combat.battle.monsters.len(), 3);
            for m in &mut dungeon.combat.battle.monsters[1..] {
                m.confirm_death()?;
            }
        }
        for now in [0, 400, 1500, 9999, 10000] {
            dungeon.world.advance_traps(
                &assets.pvf,
                now,
                std::sync::Arc::from([]),
                false,
                Some((0, &mut active.player.objects)),
            )?;
            let battle = &mut dungeon.combat.battle;
            let map = dungeon.world.collision_map();
            battle.update(&mut active.player, map, now, &[])?;
            battle.resolve_monster_summons(
                &assets.pvf,
                map,
                &mut active.player,
                &mut dungeon.combat.deaths.scene,
                now,
            )?;
            if index == 16205 {
                assert_eq!(battle.open(), now < 10000);
                assert_eq!(
                    battle.monsters.iter().filter(|m| m.hp > 0).count(),
                    if now < 10000 { 0 } else { 3 }
                );
            }
            if index == 7106 && now == 1500 {
                assert_eq!(battle.monsters[2].info.monster_index, 61423);
            }
            let m = &battle.monsters[0];
            let [domain, id] = m.identity();
            let mut names = vec![];
            if index == 16205 && now > 0 && now < 10000 {
                let o = m
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 8076)
                    .context("missing countdown")?;
                assert!(
                    o.object_layers()
                        .iter()
                        .any(|s| s.path.to_lowercase().ends_with("count.ani"))
                );
                names.push(format!("mob-{domain}-{id}-object-{}-layer-0", o.id));
            } else if index != 16205 && now == 400 {
                let o = m
                    .objects
                    .instances
                    .first()
                    .context("missing last animation")?;
                names.push(format!("mob-{domain}-{id}-object-{}", o.id));
            }
            let mut scene = dungeon.scene(&mut assets, &mut font, &mut active)?;
            let mut with = Canvas::new(640, 480)?;
            scene.render(&mut assets, &mut font, &mut with)?;
            for name in names {
                let node = scene.find(&name)?;
                scene.set_alpha(node, 0)?;
                let mut without = Canvas::new(640, 480)?;
                scene.render(&mut assets, &mut font, &mut without)?;
                assert!(with.pixels != without.pixels, "{index} {now} {name}");
            }
        }
    }
    Ok(())
}

/// 接收端不在旧物件 17 和末动作 16 之间推进场景。迟到的普通行为不能匹配已经移走的物件。
#[test]
fn last_actions_map_delivery() -> Result<()> {
    use crate::dungeon::equipment::tests::{party_room, transfer};
    use dnf_protocol::peer::{DESTROY_OBJECT, DO_BEHAVIOR, SUMMON_MONSTER};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
    let (mut peer, mut other) = party_room(&mut assets, 10, 0)?;
    for (scene, remote) in [(&mut host, false), (&mut peer, true)] {
        let (mut actual, _) = room_fixture(&mut assets, 9001, 41)?;
        actual.combat.battle.enter_from(&scene.combat.battle, 0);
        scene.combat.battle = actual.combat.battle;
        scene.world = actual.world;
        scene
            .world
            .advance_traps(&assets.pvf, 0, std::sync::Arc::from([]), remote, None)?;
        scene.outgoing.clear();
    }
    let before = host.combat.battle.monsters.len();
    host.collect_objects(&mut local)?;
    for msg in transfer(0, std::mem::take(&mut host.outgoing))? {
        peer.receive(9, msg, &mut other, &assets.pvf)?;
    }
    let object = host
        .world
        .traps
        .as_mut()
        .unwrap()
        .world
        .instances
        .iter_mut()
        .find(|o| o.definition.index == 8104)
        .unwrap();
    object.damage(4000, true, 10)?;
    let mut delayed = vec![];
    for now in [10, 110] {
        host.world
            .advance_traps(&assets.pvf, now, std::sync::Arc::from([]), false, None)?;
        host.collect_objects(&mut local)?;
        host.apply_object_actions(&mut local, &assets.pvf, now)?;
        host.combat
            .battle
            .collect_peer([0x111, 9], [0; 2], now, &mut host.outgoing)?;
        for msg in transfer(0, std::mem::take(&mut host.outgoing))? {
            match msg.opcode {
                DO_BEHAVIOR => delayed.push(msg),
                DESTROY_OBJECT | SUMMON_MONSTER => {
                    assert!(peer.receive(9, msg, &mut other, &assets.pvf)?)
                }
                _ => {}
            }
        }
    }
    assert!(!delayed.is_empty());
    for msg in &delayed {
        assert!(!peer.receive(9, msg.clone(), &mut other, &assets.pvf)?);
    }
    for now in [110, 210, 500] {
        peer.world
            .advance_traps(&assets.pvf, now, std::sync::Arc::from([]), true, None)?;
        for msg in &delayed {
            assert!(!peer.receive(9, msg.clone(), &mut other, &assets.pvf)?);
        }
        peer.apply_object_actions(&mut other, &assets.pvf, now)?;
        assert_eq!(peer.combat.battle.monsters.len(), before + 1);
        assert_eq!(
            peer.combat.battle.monsters[before].identity(),
            host.combat.battle.monsters[before].identity()
        );
        assert!(peer.summons.0.is_empty());
    }
    Ok(())
}

/// 不指定攻击动作或施法时机，验证原图六只伪装者退场后，祭司能自己找到尸体并使其复活。
#[test]
fn last_actions_priest_ai() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut dungeon, mut active) = room_fixture(&mut assets, 7104, 58)?;
    let battle = &mut dungeon.combat.battle;
    let map = dungeon.world.collision_map();
    let mut origins = vec![];
    for m in &mut battle.monsters {
        if m.info.monster_index == 61000 {
            origins.push(m.position());
            m.confirm_death()?;
        }
    }
    assert_eq!(origins.len(), 6);
    for now in (0..=15000).step_by(20) {
        active.player.runtime.resources.now_ms = now;
        battle.update(&mut active.player, map, now, &[])?;
        battle.resolve_monster_summons(
            &assets.pvf,
            map,
            &mut active.player,
            &mut dungeon.combat.deaths.scene,
            now,
        )?;
        let revived = &battle.monsters[7..];
        if !revived.is_empty() {
            assert!(revived.iter().all(|m| m.info.monster_index == 61000
                && m.info.monster_level == 58
                && m.hp > 0
                && origins.contains(&m.position())));
            return Ok(());
        }
    }
    anyhow::bail!("7104 祭司未复活任何伪装者")
}

/// 按 05 切入原攻击槽，检查 MAP 锚点、攻速、三次跳帧与冰柱的可见像素。
#[test]
fn scasa_pixels() -> Result<()> {
    use dnf_protocol::peer::{ObjectMessage, SetStatePacket};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    for (slot, sample, x) in [(0, 4400, 360), (8, 3200, 790), (20, 3100, 320)] {
        let (mut dungeon, mut active) = room_fixture(&mut assets, 9310, 60)?;
        active.player.runtime.physics.axes[0].position = 550.;
        active.player.runtime.physics.axes[1].position = 270.;
        let map = dungeon.world.collision_map();
        let battle = &mut dungeon.combat.battle;
        let other = active.actor_id + 1;
        battle.install_control(active.actor_id, Some(dnf_protocol::party::Party {
            id: 1, title: 0, capacity: 4, members: [Some(other), Some(active.actor_id), None, None], leader: 0,
        }), 0);
        let [network_id, object_id] = battle.monsters[0].identity();
        assert!(battle.receive_object(other, ObjectMessage::State(SetStatePacket {
            network_id, object_id, state: 8, arguments: vec![slot],
        }), map)?);
        battle.install_control(active.actor_id, None, 0);
        for now in (0..=sample).step_by(20) {
            active.player.runtime.resources.now_ms = now;
            battle.update(&mut active.player, map, now, &[])?;
            active.player.advance_particles(&assets.pvf)?;
            let m = &mut battle.monsters[0];
            assert_eq!(m.position(), [11, 285, 0]);
            active.player.particles.advance_monster_particles(&assets.pvf, &mut m.objects, &mut m.object_particles, now)?;
        }
        let m = &battle.monsters[0];
        assert!(m.attached.len() >= 11);
        assert!(m.attached.iter().all(|(sub, _)| sub.clock.speed_percent == m.animation.speed_percent));
        // 8147 的 Stomping.ani 只有低空判定框，8700 才是地面冲击波。
        if slot == 20 {
            assert!(m.objects.instances.iter().any(|o| o.definition.index == 8147
                && !o.attack_boxes().is_empty()));
        }
        let obj = m.objects.instances.iter().find(|o| o.definition.index == match slot {
            0 => 8148, 8 => 8142, _ => 8700,
        }).context("missing attack object")?;
        let name = format!("mob-{network_id}-{object_id}-object-{}", obj.id);
        dungeon.world.follow_world([x, 285]);
        let mut scene = dungeon.scene(&mut assets, &mut font, &mut active)?;
        let mut with = Canvas::new(640, 480)?;
        scene.render(&mut assets, &mut font, &mut with)?;
        if let Some(root) = std::env::var_os("DNF_SCASA_FRAMES") {
            with.save(&std::path::PathBuf::from(root).join(format!("{slot}.png")))?;
        }
        let node = scene.find(&name)?;
        scene.set_alpha(node, 0)?;
        let mut without = Canvas::new(640, 480)?;
        scene.render(&mut assets, &mut font, &mut without)?;
        assert!(with.pixels != without.pixels, "{slot} {name}");
    }
    Ok(())
}
