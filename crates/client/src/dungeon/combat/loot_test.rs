/// 从真实地图、CHR 和装备层推进抛落与拾取，检查窗口操作、点数通知和重复通知。
#[test]
fn dungeon_loot_scene() -> Result<()> {
    use crate::{canvas::Canvas, font::Font, game_ui::GameUi};
    use dnf_game::dungeon::buildings::DropMotion;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut room, mut active) = crate::dungeon::room_fixture_test::setup(&mut assets, 0)?;
    GameUi::mount(&mut assets)?;
    assets.load_chinese_numbered_strings()?;
    let mut ui = GameUi::default();
    let capture = |canvas: &Canvas, name: &str| -> Result<()> {
        if let Some(dir) = std::env::var_os("DNF_LOOT_CAPTURE") {
            canvas.save(&std::path::PathBuf::from(dir).join(format!("{name}.png")))?;
        }
        Ok(())
    };
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    let origin = active.player.runtime.position();
    room.world.follow_world([origin[0], origin[1]]);
    for (uid, index) in [(1, 0), (2, 1199), (3, 3037), (4, 27675), (5, 10114)] {
        let item = GroundItem {
            uid,
            index,
            additional: if uid == 1 {
                231
            } else if uid == 3 {
                17
            } else {
                1
            },
            durability: 0,
            enhance: 0,
            value: 0,
            owner: u16::MAX,
        };
        let motion =
            DropMotion::monster(1, std::num::NonZeroU32::new(5).unwrap(), &item, origin, 0);
        room.combat.place_drop(&assets, item, motion, 0)?;
    }
    let map = &room.world.collision_map().clone();
    assert_eq!(
        room.combat
            .before_input(&mut active.player.runtime, map, 150)?,
        None
    );
    assert_eq!(room.combat.loot.sounds, ["ITEM_DROP"; 5]);
    assert_eq!(room.combat.ground[&2].frame, 25);
    assert_eq!(room.combat.ground[&1].frame, 27);
    assert_eq!(gold_field(99), (26, "GOLD_DROP1"));
    assert_eq!(gold_field(100), (27, "GOLD_DROP2"));
    assert_eq!(gold_field(499), (27, "GOLD_DROP2"));
    assert_eq!(gold_field(500), (25, "GOLD_DROP2"));
    assert!(
        room.combat
            .ground
            .values()
            .all(|d| d.rotation.abs() > 0. && d.layer() == Layer::Normal)
    );
    room.scene(&mut assets, &mut font, &active)?
        .render(&mut assets, &mut font, &mut canvas)?;
    room.combat
        .before_input(&mut active.player.runtime, map, 1100)?;
    assert!(room.combat.ground.values().all(|d| d.motion.is_none()));
    let area = map
        .walkable_area(active.player.runtime.collision_footprint())
        .unwrap();
    assert!(
        room.combat
            .ground
            .values()
            .all(|d| area.contains([d.position[0], d.position[1]]))
    );
    assert_eq!(room.combat.loot.sounds.last(), Some(&"GOLD_DROP2"));
    assert_eq!(room.combat.ground[&1].label, "231G");
    assert_eq!(room.combat.ground[&3].label, "无色小晶块(17个)");
    assert!(room.combat.ground.values().all(|d| !d.label.is_empty()));
    let mut landed = room.scene(&mut assets, &mut font, &active)?;
    landed.render(&mut assets, &mut font, &mut canvas)?;
    capture(&canvas, "landed")?;
    for d in room.combat.ground.values_mut() {
        d.position = [origin[0] + 100, origin[1], 0];
    }
    assert_eq!(
        room.combat
            .before_input(&mut active.player.runtime, map, 1150)?,
        None
    );
    assert_eq!(room.combat.loot.selected, None);
    // 空中按 Y 排序，落地后前、后、同 Y 均在角色主体下方，文字保留在场景上方。
    for dy in [-1, 0, 1] {
        let d = room.combat.ground.get_mut(&5).unwrap();
        d.position = [origin[0], origin[1] + dy, 0];
        assert_eq!(d.layer(), Layer::Bottom);
        let frame = room.scene(&mut assets, &mut font, &active)?;
        let body = frame.local_body.context("missing local body")?.0.index();
        assert!(frame.find("drop-5")?.index() < frame.foreground.start);
        assert!(frame.foreground.start <= body);
        assert!(frame.find("drop-name-5")?.index() >= frame.foreground.end);
        room.combat.ground.get_mut(&5).unwrap().position[2] = 1;
        let frame = room.scene(&mut assets, &mut font, &active)?;
        let body = frame.local_body.context("missing local body")?.0.index();
        assert_eq!(frame.find("drop-5")?.index() < body, dy < 0);
    }
    room.combat.ground.get_mut(&5).unwrap().position = origin;
    let uid = room
        .combat
        .before_input(&mut active.player.runtime, map, 2600)?
        .context("no pickup target")?;
    assert_eq!(uid, 5);
    let mut near = room.scene(&mut assets, &mut font, &active)?;
    assert_eq!(
        near.sprite_outlines.get(&near.find("drop-5")?.index()),
        Some(&[255, 240, 0])
    );
    assert!(matches!(
        near.state(near.find("drop-name-5")?)?.text_layout,
        Some(crate::scene::TextLayout::Popup { selected: true })
    ));
    assert!(matches!(
        near.state(near.find("drop-name-1")?)?.text_layout,
        Some(crate::scene::TextLayout::Popup { selected: false })
    ));
    near.render(&mut assets, &mut font, &mut canvas)?;
    capture(&canvas, "near")?;
    let gate = dnf_game::dungeon::PathGate {
        direction: Direction::Up,
        position: [origin[0], origin[1]],
        object: 0,
        destination: Some([1, 0]),
    };
    assert!(RoomCombat::drop_in_gate(&room.combat.ground, &gate));
    assert!(!RoomCombat::drop_in_gate(&room.combat.ground, &dnf_game::dungeon::PathGate {
        position: [origin[0] - 100, origin[1]],
        ..gate.clone()
    }));
    room.combat.ground.get_mut(&1).unwrap().position = origin;
    assert!(room.combat.ground.values().all(|d| d.sparkle_at > 2600));
    room.combat
        .deaths
        .advance(2600, active.player.particles.quality)?;
    assert!(!room.combat.deaths.scene.particles.is_empty());
    let actor = &mut active.player;
    actor.update(
        2600,
        &[LogicalKey::Attack as i32].into_iter().collect(),
        Some(map),
    )?;
    actor.apply_notifications(None)?;
    assert_eq!(actor.runtime.action.state, CharacterState::PickUp);
    room.combat.begin_pickup(uid, origin, &mut room.commands)?;
    assert_eq!(room.loot_choice(), Some(10114));
    let mut rendered = room.scene(&mut assets, &mut font, &active)?;
    ui.draw_loot_choice(&mut rendered, &mut assets, &mut font, &room)?;
    rendered.render(&mut assets, &mut font, &mut canvas)?;
    for action in ["loot:cancel", "loot:accept", "loot:roll"] {
        room.combat.begin_pickup(uid, origin, &mut room.commands)?;
        assert!(room.loot_click(action));
        assert!(!room.choosing_loot());
        if action != "loot:cancel" {
            let (opcode, body) = room.commands.pop().unwrap();
            assert_eq!(opcode, GET_ITEM);
            let (parsed, roll) = GetItem::parse_choice(&body)?;
            assert_eq!(
                (parsed.uid, parsed.kind, roll),
                (uid, 4, action == "loot:roll")
            );
        }
    }
    let positions = [Some([origin[0], origin[1]]), None, None, None];
    let at = [origin[0], origin[1]];
    let gates = std::slice::from_ref(&gate);
    room.combat.battle.monsters.clear();
    room.combat.battle.apcs.clear();
    assert!(room.combat.walk_to_gate(gates, at).is_none());
    assert!(room.combat.gate_request(gates, positions, at, 500).is_none());
    assert!(!room.combat.moving);
    assert!(room.combat.loot.pickups.is_empty());
    let mut body = uid.to_le_bytes().to_vec();
    body.extend([9, 0, 87, 0, 45, 0, 9, 0, 9, 0, 0, 0, 0, 0, 0]);
    for _ in 0..2 {
        room.combat
            .confirm_pickup(&mut Reader::new(&body), 0, &mut assets)?;
    }
    assert_eq!(room.combat.ground.len(), 4);
    assert!(room.combat.gate_request(gates, positions, at, 500).is_none());
    assert!(!room.combat.moving);
    assert!(RoomCombat::drop_in_gate(&room.combat.ground, &gate));
    assert_eq!(room.combat.loot.selected, None);
    assert_eq!(room.combat.loot.pickups.len(), 1);
    assert_eq!(room.combat.loot.dice.len(), 1);
    assert!(
        room.combat
            .loot
            .sounds
            .ends_with(&["DICE_ROLL", "DICE_GET", "ITEM_PICK"])
    );
    room.scene(&mut assets, &mut font, &active)?
        .render(&mut assets, &mut font, &mut canvas)?;
    for now in [2700, 2801, 2900] {
        active.player.update(now, &Default::default(), Some(map))?;
        active.player.apply_notifications(None)?;
    }
    assert_eq!(active.player.runtime.action.state, CharacterState::Standing);
    let mut start_y = None;
    for now in [3099, 3100, 3250, 3400, 3999, 4000] {
        room.combat
            .before_input(&mut active.player.runtime, map, now)?;
        let mut rendered = room.scene(&mut assets, &mut font, &active)?;
        let icon = rendered.find("pickup-0-0");
        if now < 3100 || now >= 4000 {
            assert!(icon.is_err());
        } else {
            let icon = icon?;
            assert!(rendered.local_body.unwrap().0.index() < icon.index());
            assert!(icon.index() < rendered.foreground.end);
            let y = rendered.state(icon)?.position[1];
            let first = *start_y.get_or_insert(y);
            assert_eq!(first - y, ((now - 3100) / 10).min(30));
            rendered.render(&mut assets, &mut font, &mut canvas)?;
            if now == 3250 {
                capture(&canvas, "rise")?;
            }
        }
    }
    assert!(room.combat.loot.pickups.is_empty());
    let mut gold = vec![1, 0, 9, 0, 1, 231, 0, 0, 0, 0];
    gold.extend([0; 19]);
    room.combat
        .confirm_pickup(&mut Reader::new(&gold), 0, &mut assets)?;
    assert!(!RoomCombat::drop_in_gate(&room.combat.ground, &gate));
    assert!(room.combat.gate_request(gates, positions, at, 500).is_none());
    assert_eq!(
        room.combat.gate_request(gates, positions, at, 501).unwrap().position,
        [1, 0]
    );
    assert!(room.combat.moving);
    assert!(room.combat.gate_request(gates, positions, at, 502).is_none());
    let mut rendered = room.scene(&mut assets, &mut font, &active)?;
    for i in 0..4 {
        rendered.find(&format!("pickup-0-{i}"))?;
    }
    rendered.render(&mut assets, &mut font, &mut canvas)?;
    capture(&canvas, "gold")?;
    let direct = [3, 0, 9, 0, 0, 0, 0, 0, 9, 0, 9, 0, 0, 0, 0, 0, 0];
    room.combat
        .confirm_pickup(&mut Reader::new(&direct), 0, &mut assets)?;
    room.pickup_notices(&assets, active.actor_id, &mut ui)?;
    assert_eq!(room.combat.loot.sounds.last(), Some(&"GET_ITEM"));
    let rendered = room.scene(&mut assets, &mut font, &active)?;
    rendered.find("pickup-1-0")?;
    room.combat
        .before_input(&mut active.player.runtime, map, 4900)?;
    assert!(room.combat.loot.pickups.is_empty());
    Ok(())
}

/// 884D54、88500D、88499D 沿实际地面物品与 46 请求验证视野升级和自动拾取。
#[test]
fn creature_fetch_loot() -> Result<()> {
    use crate::audio::SceneAudio;
    use dnf_game::dungeon::buildings::DropMotion;
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets=Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    let (mut room,mut active)=crate::dungeon::room_fixture_test::setup(&mut assets,0)?;
    let owner=active.actor_id;
    let mut ui=crate::dungeon::creature::tests::equipped(&assets,owner,63025)?;
    let mut audio=SceneAudio::default();
    let origin=active.player.runtime.position();
    let item=GroundItem{uid:1,index:0,additional:231,durability:0,enhance:0,value:0,owner:u16::MAX};
    // 两件同位置的金币，先收较小编号。第二次请求不能让第一件重新进入搜索结果。
    for uid in [1, 2] {
        let item = GroundItem { uid, ..item };
        let motion = DropMotion::monster(1, std::num::NonZeroU32::new(5).unwrap(), &item, origin, 0);
        room.combat.place_drop(&assets, item, motion, 0)?;
        let drop = room.combat.ground.get_mut(&uid).unwrap();
        drop.motion = None;
        drop.position = [origin[0] - 200, origin[1], 0];
    }
    ui.data.creatures.get_mut(&1).unwrap().level=19;
    for t in [0,200] {
        room.advance_creatures(&mut assets,&mut active,&mut ui,&mut audio,t)?;
        assert!(room.creatures[&owner].fetch.target.is_none());
    }
    ui.data.creatures.get_mut(&1).unwrap().level=20;
    room.advance_creatures(&mut assets,&mut active,&mut ui,&mut audio,400)?;
    assert_eq!(room.creatures[&owner].fetch.target,Some(1));
    for t in (420..6000).step_by(20) {
        room.advance_creatures(&mut assets,&mut active,&mut ui,&mut audio,t)?;
    }
    let sent=room.commands.iter().filter(|(id,_)|*id==GET_ITEM).collect::<Vec<_>>();
    assert_eq!(sent.len(), 2);
    for (entry, uid) in sent.into_iter().zip([1, 2]) {
        let request = GetItem::parse(&entry.1)?;
        assert_eq!(request.uid, uid);
        assert_eq!(request.item_position, request.actor_position);
    }
    assert_eq!(active.player.runtime.position(),origin);
    assert_eq!(room.creatures[&owner].fetch.sent, std::collections::BTreeSet::from([1, 2]));
    // 第一件确认后只撤销自身。第二件仍可由玩家主动请求，宠物不能替玩家做此选择。
    let mut gold = vec![1, 0, 9, 0, 1, 231, 0, 0, 0, 0];
    gold.extend([0; 19]);
    room.combat.confirm_pickup(&mut Reader::new(&gold), 0, &mut assets)?;
    room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, 6000)?;
    assert_eq!(room.creatures[&owner].fetch.sent, std::collections::BTreeSet::from([2]));
    room.commands.clear();
    room.combat.begin_pickup(2, origin, &mut room.commands)?;
    assert_eq!(room.commands.len(), 1);
    assert_eq!(GetItem::parse(&room.commands[0].1)?.uid, 2);
    // change_room 的同一重置入口。下房复用的地面编号应可再次锁定。
    room.creatures.get_mut(&owner).unwrap().reset_position();
    room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, 6020)?;
    assert!(room.creatures[&owner].fetch.sent.is_empty());
    room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, 6220)?;
    assert_eq!(room.creatures[&owner].fetch.target, Some(2));
    Ok(())
}
