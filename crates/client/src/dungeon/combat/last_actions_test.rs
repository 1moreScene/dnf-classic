//! 复用地下城加载和离屏绘制入口，检查原图动态物件与末动作附层。
use super::*;
use crate::dungeon::benchmark_room::{ASTRAY_THIEF, setup_level};
use crate::{canvas::Canvas, font::Font};

/// 按指定地图的实际摆放替换测试房间记录，保留副本相机和战斗消息入口。
fn room_fixture(
    assets: &mut Assets,
    index: u16,
    level: u8,
) -> Result<(DungeonScene, ActiveCharacter)> {
    room_fixture_level(assets, index, level, 50)
}

/// 测试角色和地图怪物使用各自的等级，保留角色真实基础属性。
fn room_fixture_level(
    assets: &mut Assets, index: u16, level: u8, actor_level: i8,
) -> Result<(DungeonScene, ActiveCharacter)> {
    let (mut dungeon, active) = setup_level(assets, 0, 1, ASTRAY_THIEF, 27675, actor_level)?;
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
        if placement.monster_type.kind == "[boss]" {
            row.monster_type = 3;
        }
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
        scene.advance_battle(&mut active, now, &mut assets)?;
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
    replay_pathgates(false)
}

/// 已在场的幼龙和复活骑士都由清房回执触发退场，门的动画和通行判定共同恢复。
#[cfg(all(debug_assertions, not(feature = "packaged")))]
#[test]
fn gm_summon_pathgates() -> Result<()> {
    replay_pathgates(true)
}

/// 在同一组真实地图上分别验证普通死亡与 GM 清房。
fn replay_pathgates(gm: bool) -> Result<()> {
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
            scene.advance_battle(&mut active, now, &mut assets)?;
            let clear = scene.combat.battle.open();
            assert_eq!(scene.combat.gates_open, clear, "MAP {index} 时刻 {now}");
            assert_eq!(&attachments(&scene), if clear { &open } else { &closed });
            if now < trigger {
                assert!(clear);
            }
        }
        assert!(!scene.combat.battle.open());
        assert!(scene.combat.walk_to_gate(&gates, at).is_none());
        #[cfg(all(debug_assertions, not(feature = "packaged")))]
        if gm {
            scene.gm_clear_enemies()?;
            let now = trigger + 200;
            active.player.runtime.resources.now_ms = now;
            scene.advance_battle(&mut active, now, &mut assets)?;
            assert!(scene.combat.gates_open && scene.combat.battle.open());
            assert_eq!(attachments(&scene), open);
            assert_eq!(scene.combat.walk_to_gate(&gates, at).unwrap().position,
                       gate.destination.unwrap().map(|v| v as u8));
            assert!(!scene.commands.iter().any(|(op, _)| *op == DIE_MONSTER));
            continue;
        }
        assert!(!gm);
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
            scene.advance_battle(&mut active, now, &mut assets)?;
            assert_eq!(
                &attachments(&scene),
                if keep == 0 { &open } else { &closed }
            );
            assert_eq!(
                scene
                    .combat
                    .walk_to_gate(&gates, at)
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
            let mut with = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut with)?;
            for name in names {
                let node = scene.find(&name)?;
                scene.set_alpha(node, 0)?;
                let mut without = Canvas::mobile()?;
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
    // 投石车退场也会通知同房间的栅栏。保持正式场景的存活怪物快照，避免空表误报全灭。
    let monsters = |scene: &DungeonScene| {
        scene.combat.battle.monsters.iter().filter_map(|m| m.object_candidate())
            .collect::<std::sync::Arc<[_]>>()
    };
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
            .advance_traps(&assets.pvf, 0, monsters(scene), remote, None)?;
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
            .advance_traps(&assets.pvf, now, monsters(&host), false, None)?;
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
            .advance_traps(&assets.pvf, now, monsters(&peer), true, None)?;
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
        let mut with = Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut with)?;
        if let Some(root) = std::env::var_os("DNF_SCASA_FRAMES") {
            with.save(&std::path::PathBuf::from(root).join(format!("{slot}.png")))?;
        }
        let node = scene.find(&name)?;
        scene.set_alpha(node, 0)?;
        let mut without = Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut without)?;
        assert!(with.pixels != without.pixels, "{slot} {name}");
    }
    Ok(())
}

/// 悲鸣洞穴从实际 MAP、场景候选、物件时钟和怪物更新进入离屏绘制。
#[test]
fn screaming_cave_scene() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    for (index, end) in [(6801, 100), (6802, 21000), (6803, 35000)] {
        let (mut dungeon, mut active) = room_fixture(&mut assets, index, 56)?;
        dungeon.world.follow_world([680, 250]);
        if index == 6802 {
            // Buffalo_Sit.act → Flash.ptl → Flash.ani 引用公共恢复贴图，走地下城实际挂载表。
            let path = "sprite/common/commoneffect/status_effect/hpre.img";
            assert!(assets.sprite_count(path)? > 0);
            assets.sprite(path, 0)?;
        }
        if index == 6803 {
            let mut source = dungeon
                .world
                .objects
                .iter()
                .find(|o| o.id == 1067)
                .unwrap()
                .clone();
            assert!(!source.siroco_scream(0, false));
            assert!(!source.siroco_scream(10000, false));
            assert!(source.siroco_scream(10020, false));
            assert!(!source.siroco_scream(20040, true));
            assert!(!source.siroco_scream(20060, false));
        }
        let mut speech = false;
        for now in (0..=end).step_by(20) {
            active.player.runtime.resources.now_ms = now;
            dungeon.update_auras(&mut active, &assets.pvf, now)?;
            dungeon.apply_object_actions(&mut active, &assets.pvf, now)?;
            dungeon.advance_battle(&mut active, now, &mut assets)?;
            let speaking = index==6802 && dungeon.world.traps.iter().flat_map(|t|&t.world.instances)
                .any(|o|(8647..=8650).contains(&o.definition.index) && o.speech().is_some());
            let first_speech = speaking && !speech;
            speech |= speaking;
            if now == end && index == 6802 {
                assert!(speech);
            }
            if first_speech || now == 0 || now == end || matches!(now, 6000 | 16000 | 18000 | 19500 | 20300) {
                let mut scene = dungeon.scene(&mut assets, &mut font, &mut active)?;
                let mut canvas = Canvas::mobile()?;
                scene.render(&mut assets, &mut font, &mut canvas)?;
                let count = |id| {
                    dungeon
                        .combat
                        .battle
                        .monsters
                        .iter()
                        .filter(|m| m.hp > 0 && m.info.monster_index == id)
                        .count()
                };
                match (index, now) {
                    (6801, 0) | (6802, 0) => {
                        let world = &dungeon.world.traps.as_ref().unwrap().world;
                        let ids = if index == 6801 {
                            1064..=1064
                        } else {
                            8647..=8650
                        };
                        assert_eq!(
                            world
                                .instances
                                .iter()
                                .filter(|o| ids.contains(&o.definition.index))
                                .count(),
                            if index == 6801 { 6 } else { 4 }
                        );
                    }
                    (6801, 100) => assert_eq!(
                        dungeon
                            .world
                            .traps
                            .as_ref()
                            .unwrap()
                            .world
                            .map_animations
                            .len(),
                        2
                    ),
                    (6802, 18000) => assert_eq!(count(61144), 4),
                    (6802, 19500) => assert_eq!(count(61144), 0),
                    (6802, 20300) => assert_eq!(count(61145), 4),
                    (6803, 0) => assert!(dungeon.world.objects.iter().any(|o| o.id == 8666)),
                    _ => {}
                }
                if index == 6801 && now == 0 {
                    let victim = dungeon
                        .world
                        .traps
                        .as_mut()
                        .unwrap()
                        .world
                        .instances
                        .iter_mut()
                        .find(|o| o.definition.index == 1064)
                        .unwrap();
                    victim.damage(20000, true, 0)?;
                }
            }
        }
    }
    Ok(())
}

/// 从原图进场，跟踪地图机关、角色异常和自然选招。
#[test]
fn screaming_cave_late_scene() -> Result<()> {
    use dnf_game::{character::active_status::ActiveStatus, dungeon::battle::State};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    for (index, end) in [(6804, 15500), (6805, 10500), (6806, 16000)] {
        let (mut d, mut a) = room_fixture(&mut assets, index, 56)?;
        a.player.runtime.hit_enabled = false;
        d.world.follow_world([680, 250]);
        let mut seen = BTreeSet::new();
        let mut stun = false;
        let mut lifted = false;
        let mut returned = false;
        let initial = d.combat.battle.monsters.len();
        let mut spawned = false;
        let mut looping = false;
        for now in (0..=end).step_by(20) {
            a.player.runtime.resources.now_ms = now;
            d.update_auras(&mut a, &assets.pvf, now)?;
            a.player.objects.advance_on_map(
                now,
                a.player.runtime.position(),
                true,
                Some(d.world.collision_map()),
            )?;
            a.player
                .particles
                .advance(&assets.pvf, &mut a.player.objects, now)?;
            d.apply_object_actions(&mut a, &assets.pvf, now)?;
            d.advance_battle(&mut a, now, &mut assets)?;
            let m = &d.combat.battle.monsters[0];
            for o in a
                .player
                .objects
                .instances
                .iter()
                .chain(d.world.traps.iter().flat_map(|t| &t.world.instances))
                .chain(&m.objects.instances)
            {
                seen.insert(o.definition.index);
            }
            if index == 6804 {
                stun |= a.player.runtime.has_active_status(ActiveStatus::Stun);
                if now > 10000 {
                    lifted |= m.position()[2] >= 10000;
                    returned |= lifted && m.position()[2] < 40 && m.state == State::Attack(0);
                }
            }
            spawned |= d
                .combat
                .battle
                .monsters
                .iter()
                .any(|m| m.info.monster_index == 61149);
            if index == 6806 {
                // 自然选招进入槽 13 后跨过 1068 的首次尖叫，玩家未施加受击反应。
                if looping {
                    assert_eq!(m.state, State::Attack(13), "{now}");
                } else if m.state == State::Attack(13) && now < 15000 {
                    looping = true;
                }
            }
            if now % 2500 == 0 || matches!(now, 900 | 1820 | 14200) || now == end {
                let mut scene = d.scene(&mut assets, &mut font, &mut a)?;
                let mut canvas=Canvas::mobile()?;
                scene.render(&mut assets, &mut font, &mut canvas)?;
                if index==6806 {
                    let m=&d.combat.battle.monsters[0];
                    if matches!(m.state,State::Waiting|State::Attack(11|13)){
                        for name in ["staystones_f.ani","staystones_b.ani"] {
                            assert!(m.attached.iter().any(|(sub,_)|sub.path.ends_with(name) && sub.clock.frame.is_some()),
                                "{now} {:?} {name} looping={} duration={}",m.state,m.animation.clip.looping,m.animation.clip.duration_ms());
                        }
                    }
                }
            }
        }
        match index {
            6804 => {
                assert!(
                    [8668, 8669, 8671, 8665, 8664, 8642, 8640]
                        .iter()
                        .all(|i| seen.contains(i))
                );
                assert!(stun && lifted && returned);
            }
            6805 => {
                assert_eq!(initial, 40);
                assert!(d.combat.battle.monsters.iter().filter(|m| m.hp > 0).count() < initial);
            }
            6806 => assert!(spawned && looping),
            _ => unreachable!(),
        }
    }
    Ok(())
}

/// 5202 上校在角色接近前后均不能满血引爆。半血后无攻击归属的 42 必须等 38 才开门。
#[test]
fn vilmark_ivan_gate() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = room_fixture(&mut assets, 5202, 52)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let script = dnf_pvf::town::dungeon::DungeonScript::load(&assets.pvf, 1500)?;
    let maze = &script.mazes[0];
    let room = scene.entry.loading_room()?;
    let pos = [1, 0];
    room.gates = dnf_game::dungeon::path_gates(
        script.pathgate_object.unwrap(), maps.maps[&5202].map.dungeon.pathgate_pos.unwrap(),
        maze.cell(pos)?, pos, maze.boss_map[0],
    );
    scene.world = MapScene::load_dungeon(&mut assets, &maps, room)?;
    let gates = room.gates.clone();
    let right = gates.iter().position(|g| g.direction == Direction::Right).unwrap();
    let [gx, gy, w, h] = gates[right].area();
    let center = [gx + w / 2, gy + h / 2];
    let door = |scene: &DungeonScene| {
        let objects = &scene.world.objects;
        objects[objects.len() - gates.len() + right].animations.iter()
            .map(|a| a.path.clone()).collect::<Vec<_>>()
    };
    let closed = door(&scene);
    let m = &scene.combat.battle.monsters[0];
    let uid = m.info.monster_unique_id;
    assert_eq!(m.info.monster_index, 50070);
    let [x, y, _] = m.position();
    assert!(active.player.runtime.teleport(scene.world.collision_map(), [x + 20, y, 0]));
    // 角色在攻击距离内原地等待，保留真实受击并保证低血量检查时还有活目标。
    active.player.runtime.attributes.set_base("[hp max]", 1_000_000)?;
    active.player.runtime.assign_hp(1_000_000, true);
    let mut phases = Vec::new();
    for now in (0..=16000).step_by(20) {
        if now == 4000 {
            let m = &mut scene.combat.battle.monsters[0];
            assert_eq!(m.hp, m.max_hp());
            assert_eq!(m.ai_condition(), Some([2, 0]));
            m.hp = m.max_hp() / 2;
        }
        active.player.runtime.resources.now_ms = now;
        scene.advance_battle(&mut active, now, &mut assets)?;
        assert!(!scene.combat.gates_open);
        let m = &scene.combat.battle.monsters[0];
        if now % 1000 == 0 {
            phases.push((now, active.player.runtime.position(), active.player.runtime.hp.dead,
                m.position(), m.hp, m.ai_condition(), m.ivan_overlay(true), m.frenzy_color()));
        }
        if scene.commands.iter().any(|(op, _)| *op == DIE_MONSTER) {
            assert!(now > 4000);
            break;
        }
    }
    let reports = scene.commands.iter().filter(|(op, _)| *op == DIE_MONSTER)
        .map(|(_, bytes)| DieMonster::parse(bytes)).collect::<Result<Vec<_>>>()?;
    assert_eq!(reports.len(), 1, "{phases:?}");
    assert_eq!((reports[0].uid, reports[0].killer), (uid, u16::MAX));
    assert!(scene.combat.walk_to_gate(&gates, center).is_none());
    let frame = Frame { kind: 0, opcode: MONSTER_DIED,
        body: MonsterDied { uid, drops: vec![], marks: 0, boss: None }.body()? };
    scene.battle_frame(&mut assets, &frame, 0, &mut active)?;
    assert!(scene.combat.gates_open && scene.combat.battle.open());
    assert_ne!(door(&scene), closed);
    assert_eq!(scene.combat.walk_to_gate(&gates, center).unwrap().position, [2, 0]);
    scene.battle_frame(&mut assets, &frame, 0, &mut active)?;
    assert_eq!(scene.gate_kills[&50070], 1);
    Ok(())
}

/// 精灵在末动作所属场景内，角色自身没有生成任何精灵。
#[test]
fn screaming_cave_fairies() -> Result<()> {
    use dnf_game::passive_object::ObjectDefinition;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for index in [2011, 2311, 2410, 2512, 2612] {
        let (mut d, mut a) = room_fixture(&mut assets, 6803, 56)?;
        let now = a.player.runtime.resources.now_ms;
        let pos = a.player.runtime.position();
        let m = &mut d.combat.battle.monsters[0];
        m.objects.create_stationary(
            ObjectDefinition::load(&assets.pvf, index)?.into(),
            pos,
            true,
            0,
            now,
            (dnf_protocol::peer::passive_network(0), Some(77)),
        )?;
        d.attack_members(&mut a, &assets.pvf)?;
        let o = &mut d.combat.battle.monsters[0].objects.instances[0];
        assert!(
            o.dead
                && o.claim_fairy(dnf_game::action::Kind::Character(0), &a.effects, now)?
                    .is_none(),
            "OBJ {index}"
        );
        if index == 2512 {
            assert!(
                a.player
                    .runtime
                    .has_active_status(dnf_game::character::active_status::ActiveStatus::Bless)
            );
        }
    }
    Ok(())
}

/// 琳恩退场后漩涡按各自 ANI 时钟持续播放，主体回到同一帧时附层仍在变化。
#[test]
fn screaming_cave_hollow() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let (mut d, mut a) = room_fixture(&mut assets, 6803, 56)?;
    a.player.runtime.hit_enabled = false;
    let mut pos = a.player.runtime.position();
    pos[0] += 100;
    pos[2] = 60;
    d.world.follow_world([pos[0], pos[1]]);
    let m = &mut d.combat.battle.monsters[3];
    m.confirm_death()?;
    m.objects.create_stationary(
        dnf_game::passive_object::ObjectDefinition::load(&assets.pvf, 8632)?.into(),
        pos,
        true,
        60,
        0,
        (dnf_protocol::peer::passive_network(0), Some(77)),
    )?;
    let mut previous = None;
    let mut exploded = false;
    for now in (0..=11500).step_by(20) {
        a.player.runtime.resources.now_ms = now;
        d.update_auras(&mut a, &assets.pvf, now)?;
        d.apply_object_actions(&mut a, &assets.pvf, now)?;
        d.advance_battle(&mut a, now, &mut assets)?;
        let m = &d.combat.battle.monsters[3];
        let o = m
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 8632);
        if now >= 10000 {
            assert!(o.is_none());
            exploded |= m
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == 8633);
            continue;
        }
        let o = o.context("missing MNHStay")?;
        assert_eq!(o.attached.len(), 3, "{now}");
        assert_eq!(
            o.animation.as_ref().unwrap().frame,
            Some((now / 100 % 3) as usize)
        );
        for (sub, frame) in o
            .attached
            .iter()
            .zip([now / 100 % 4, now / 80 % 8, now / 100 % 8])
        {
            assert_eq!(sub.clock.frame, Some(frame as usize), "{} {now}", sub.path);
        }
        if matches!(now, 0 | 300 | 9000 | 9300 | 9900) {
            let [owner, uid] = m.identity();
            let name = format!("mob-{owner}-{uid}-object-{}", o.id);
            let mut scene = d.scene(&mut assets, &mut font, &mut a)?;
            for state in &mut scene.states {
                state.visible = false;
            }
            for key in
                std::iter::once(name.clone()).chain((0..3).map(|j| format!("{name}-layer-{j}")))
            {
                let id = scene.find(&key)?;
                scene.states[id.index()].visible = true;
            }
            let mut canvas = Canvas::mobile()?;
            scene.render_frame(&mut assets, &mut font, &mut canvas)?;
            assert!(canvas.pixels.iter().any(|p| *p != canvas.pixels[0]));
            if let Some(last) = previous {
                assert!(canvas.pixels != last, "{now}");
            }
            previous = Some(canvas.pixels);
        }
    }
    assert!(exploded);
    Ok(())
}

/// 6805 自然吞食后隔离同一只幼虫的主体，按实际输出像素对比同一帧的原尺寸。
#[test]
fn screaming_cave_larva_size() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let (mut d, mut a) = room_fixture(&mut assets, 6805, 56)?;
    a.player.runtime.hit_enabled = false;
    for now in (0..=10500).step_by(20) {
        a.player.runtime.resources.now_ms = now;
        d.update_auras(&mut a, &assets.pvf, now)?;
        d.apply_object_actions(&mut a, &assets.pvf, now)?;
        d.advance_battle(&mut a, now, &mut assets)?;
        let Some(m) = d.combat.battle.monsters.iter().find(|m| {
            m.info.monster_index == 61147 && m.hp > 0 && m.animation.image_rate == Some([1.1; 2])
        }) else {
            continue;
        };
        let [owner, uid] = m.identity();
        let key = format!("mob-{owner}-{uid}-{}", m.body_layer());
        let mut original = m.animation.clone();
        original.image_rate = None;
        let [x, y, _] = m.position();
        let mirror = !m.right;
        d.world.follow_world([x, y]);
        let mut scene = d.scene(&mut assets, &mut font, &mut a)?;
        let id = scene.find(&key)?;
        for state in &mut scene.states {
            state.visible = false;
        }
        scene.states[id.index()].visible = true;
        let mut sizes = vec![];
        for (scale, baseline) in [(1.1, false), (0.6, true)] {
            if baseline {
                scene.sync_game_animation(id, &original, mirror, 1.)?;
            }
            let player = scene.players[id.index()].as_ref().unwrap();
            assert_eq!(player.scaled_visual().scale, [scale; 2]);
            let mut canvas = Canvas::mobile()?;
            scene.render_frame(&mut assets, &mut font, &mut canvas)?;
            let mut min = [canvas.width, canvas.height];
            let mut max = [0, 0];
            for (i, _) in canvas
                .pixels
                .iter()
                .enumerate()
                .filter(|(_, p)| **p != canvas.pixels[0])
            {
                for (axis, pos) in [i % canvas.width, i / canvas.width].into_iter().enumerate() {
                    min[axis] = min[axis].min(pos);
                    max[axis] = max[axis].max(pos);
                }
            }
            assert!(min[0] <= max[0] && min[1] <= max[1]);
            sizes.push([max[0] - min[0] + 1, max[1] - min[1] + 1]);
        }
        for axis in 0..2 {
            // 离散像素的两侧边缘取整后，应与 110/60 的比例一致。
            let expected = sizes[1][axis] as f32 * 1.1 / 0.6;
            assert!((sizes[0][axis] as f32 - expected).abs() <= 2., "{sizes:?}");
        }
        return Ok(());
    }
    anyhow::bail!("6805 未出现完成首次成长的幼虫")
}

/// 六十级玩家收到抓咬后只隐藏出血层重绘，命中血花、人物和怪物保持不变。
#[test]
fn vilmark_bleeding_pixels() -> Result<()> {
    use dnf_game::age_type::AgeType;
    use dnf_game::character::active_status::ActiveStatus::Bleeding;
    use dnf_protocol::peer::{ObjectMessage, SetStatePacket};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    // 离线副本没有 423B41 的频道分级。先取 Citris 启动年龄，再用相同受击帧核对 5267D7 的分级 2。
    let visible_age = AgeType::from_user_age(AgeType::CITRIS_USER_AGE);
    assets.age_type = visible_age;
    let mut font = Font::new(assets.font()?)?;
    let (mut dungeon, mut active) = room_fixture_level(&mut assets, 5201, 51, 60)?;
    let map = dungeon.world.collision_map();
    let battle = &mut dungeon.combat.battle;
    battle.monsters.truncate(1);
    let other = active.actor_id + 1;
    battle.install_control(
        active.actor_id,
        Some(dnf_protocol::party::Party {
            id: 1,
            title: 0,
            capacity: 4,
            members: [Some(other), Some(active.actor_id), None, None],
            leader: 0,
        }),
        0,
    );
    let [network_id, object_id] = battle.monsters[0].identity();
    let [x, y, _] = battle.monsters[0].position();
    let id = active.player.runtime.network_identity.unwrap();
    assert!(active.player.runtime.teleport(map, [x - 30, y, 0]));
    assert!(battle.receive_object(
        other,
        ObjectMessage::State(SetStatePacket {
            network_id,
            object_id,
            state: 17,
            arguments: id.map(i32::from).to_vec(),
        }),
        map
    )?);
    let now = battle.monsters[0].animation.clip.duration_ms();
    active.player.runtime.damage.clock = || 0;
    active.player.runtime.damage.random.borrow_mut().seed = 4022;
    active.player.runtime.resources.now_ms = now;
    battle.update(&mut active.player, map, now, &[])?;
    assert!(active.player.runtime.has_active_status(Bleeding));
    dungeon.world.follow_world([x, y]);
    let mut changed = 0;
    for dt in (0..1000).step_by(50) {
        active.player.runtime.resources.now_ms = now + dt;
        active.player.advance_particles(&assets.pvf)?;
        let mut scene = dungeon.scene(&mut assets, &mut font, &mut active)?;
        let mut with = Canvas::desktop()?;
        assert_eq!([with.width, with.height], [854, 480]);
        scene.render(&mut assets, &mut font, &mut with)?;
        let node = scene.find("actor-status-0-0")?;
        assert!(matches!(&scene.specs[node.index()], dnf_pvf::ui::Parameters::Animation { path }
            if path == "common/activestatus/animation/bleeding.ani"));
        scene.set_alpha(node, 0)?;
        let mut without = Canvas::desktop()?;
        scene.render(&mut assets, &mut font, &mut without)?;
        if with.pixels != without.pixels {
            if changed == 0 {
                assets.age_type = AgeType::Teen;
                let mut teen = dungeon.scene(&mut assets, &mut font, &active)?;
                assert!(active.player.runtime.has_active_status(Bleeding));
                assert!(teen.find_all("actor-status-0-0").is_empty());
                let mut filtered = Canvas::desktop()?;
                teen.render(&mut assets, &mut font, &mut filtered)?;
                assert!(filtered.pixels == without.pixels, "青少年分级不应改变出血层之外的像素");
                assets.age_type = visible_age;
            }
            changed += 1;
        }
    }
    assert!(changed > 0);
    Ok(())
}

/// 用实际 6805 布怪按两毫秒步长回放吞食前后各阶段，分开统计战斗、构图和离屏绘制。
#[test]
#[ignore = "性能回放使用优化构建独立运行"]
fn screaming_cave_swarm_profile() -> Result<()> {
    use crate::game_ui::GameUi;
    use std::time::Instant;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    // DungeonScene 每帧给角色和粒子绑定同一随机状态，死亡粒子的时钟同样影响下一次 AI 抽取。
    assets.particle_random.clock = || 0;
    let (mut d, mut a) = room_fixture_level(&mut assets, 6805, 56, 60)?;
    assert_eq!(d.combat.battle.monsters.len(), 40);
    d.await_finish()?;
    d.confirm(
        &assets,
        &MapCatalog::load(&assets.pvf)?,
        &dnf_protocol::dungeon::Notification::FinishLoading.frame()?,
        0,
    )?;
    let mut ui = GameUi::default();
    let mut audio = crate::audio::SceneAudio::default();
    let mut canvas = Canvas::mobile()?;
    let mut gpu = (std::env::var("DNF_RENDERER").as_deref() == Ok("metal"))
        .then(|| crate::canvas::gpu::ProfileDevice::new(&canvas)).transpose()?;
    a.player.runtime.hit_enabled = false;
    a.player.runtime.damage.clock = || 0;
    let mut times = Vec::with_capacity(1000);
    for now in (0..=12000).step_by(2) {
        let start = Instant::now();
        d.update(
            &mut assets,
            &mut a,
            now,
            now as u64,
            true,
            &mut audio,
            &mut ui,
        )?;
        d.commands.clear();
        d.outgoing.clear();
        audio.actor(u32::from(a.actor_id), &mut a.player);
        drop(audio.drain());
        ui.hud.update_gauges(now, a.status().gauges()?, None)?;
        ui.hud.update_sp(now as u64, None)?;
        d.update_balloons(now as u64);
        let simulated = Instant::now();
        let mut scene = d.scene(&mut assets, &mut font, &a)?;
        d.draw_monster_hp(&mut scene, &mut assets, &mut font)?;
        d.draw_score(&mut scene, &mut assets, &font, now)?;
        ui.build_with_dungeon(
            &mut scene, &mut assets, &mut font, &d.view.character,
            Some(&a.status()), Some(&d), |_, _, _| Ok(()),
        )?;
        scene.update_skill_slots(&mut a.player)?;
        let built = Instant::now();
        canvas.begin_frame();
        canvas.gpu_recording = gpu.is_some();
        assets.begin_frame();
        scene.render_frame(&mut assets, &mut font, &mut canvas)?;
        if let Some(device) = &mut gpu {
            device.draw(&mut canvas)?;
            if now % 2000 == 0 {
                device.complete()?;
            }
        } else {
            canvas.finish_frame();
        }
        assets.finish_frame();
        drop(scene);
        let end = Instant::now();
        if now == 0 {
            continue;
        }
        times.push(
            [
                simulated - start,
                built - simulated,
                end - built,
                end - start,
            ]
            .map(|t| t.as_nanos() as u64),
        );
        if now % 2000 == 0 {
            if let Some(device) = &mut gpu {
                device.readback(&mut canvas)?;
            }
            let stats = [0, 1, 2, 3].map(|i| {
                times.sort_unstable_by_key(|t| t[i]);
                [
                    times.iter().map(|t| t[i]).sum::<u64>() / 1000,
                    times[949][i],
                    times[989][i],
                    times[999][i],
                ]
            });
            let mobs = &d.combat.battle.monsters;
            eprintln!(
                "swarm {now} live={} objects={} hp={} pixels={} ns(avg,p95,p99,max) {stats:?}",
                mobs.iter().filter(|m| m.hp > 0).count(),
                mobs.iter()
                    .map(|m| m.objects.instances.len())
                    .sum::<usize>(),
                a.player.runtime.hp.value,
                canvas
                    .pixels
                    .iter()
                    .fold(0u64, |x, &y| x.wrapping_mul(31).wrapping_add(y as u64))
            );
            times.clear();
        }
    }
    Ok(())
}

#[path = "last_actions/gent_outer_test.rs"]
mod gent_outer;
#[path = "last_actions/gent_south_test.rs"]
mod gent_south;

/// 寒冰潜伏者的 Sit.act 有主体对象但无可见帧。由接收端 05 切换，实测装图与待机恢复。
#[test]
fn charnak_empty_sit_pixels() -> Result<()> {
    use dnf_protocol::peer::{ObjectMessage, SetStatePacket};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let (mut d, mut a) = room_fixture(&mut assets, 9307, 57)?;
    let other = a.actor_id + 1;
    d.combat.battle.install_control(
        a.actor_id,
        Some(dnf_protocol::party::Party {
            id: 1,
            title: 0,
            capacity: 4,
            members: [Some(other), Some(a.actor_id), None, None],
            leader: 0,
        }),
        0,
    );
    let m = &d.combat.battle.monsters[2];
    assert_eq!(m.info.monster_index, 56452);
    let [network_id, object_id] = m.identity();
    let [x, y, _] = m.position();
    d.world.follow_world([x, y]);
    // 新建实例的首轮待机由战斗时钟选帧，重复收到 0 不会重置本轮待机。
    d.combat
        .battle
        .update(&mut a.player, d.world.collision_map(), 0, &[])?;
    for state in [0, 4, 1, 0] {
        assert!(d.combat.battle.receive_object(
            other,
            ObjectMessage::State(SetStatePacket {
                network_id,
                object_id,
                state,
                arguments: if state == 4 {
                    vec![4, 0, 0, 0, 100]
                } else {
                    vec![]
                },
            }),
            d.world.collision_map()
        )?);
        let m = &d.combat.battle.monsters[2];
        let name = format!("mob-{network_id}-{object_id}-{}", m.body_layer());
        assert_eq!(
            m.animation.current_frame().is_some(),
            state != 1,
            "state {state}"
        );
        let mut scene = d.scene(&mut assets, &mut font, &mut a)?;
        let mut canvas = Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut canvas)?;
        if state == 1 {
            assert!(scene.find(&name).is_err());
        } else {
            let id = scene.find(&name)?;
            scene.set_alpha(id, 0)?;
            let mut without = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut without)?;
            assert!(canvas.pixels != without.pixels, "state {state}");
        }
    }
    Ok(())
}

#[path = "last_actions/tau_beast_test.rs"]
mod tau_beast;
#[path = "last_actions/monster_scale_test.rs"]
mod monster_scale;
#[path = "last_actions/hakudo_test.rs"]
mod hakudo;
