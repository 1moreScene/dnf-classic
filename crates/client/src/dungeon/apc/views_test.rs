//! 通过客户端的实际建房入口检查首帧所需的角色和词条资源。
use super::super::{combat::RoomCombat, *};
use dnf_game::{dungeon::battle::MonsterDifficulty, world::CNRDMap};
use dnf_protocol::dungeon::{MapCreateInfo, MapInfo, MapMonster, StartMap};
use dnf_pvf::monster::MonsterDocument;
use std::collections::BTreeSet;

impl DungeonScene {
    /// 两进程共用原档地图行建立一名 APC，沿用已经连通的房间种子和真实席位。
    pub(crate) fn fixture_apc(
        &mut self,
        assets: &mut Assets,
        maps: &MapCatalog,
        index: i32,
        now: i32,
    ) -> Result<()> {
        ensure!(
            self.ready() && self.combat.battle.apcs.is_empty(),
            "test room"
        );
        let current = self.entry.room().context("test room missing")?;
        let (map_index, i) = maps
            .maps
            .iter()
            .find_map(|(&id, entry)| {
                entry
                    .map
                    .dungeon
                    .ai_characters
                    .iter()
                    .position(|row| row.index == index)
                    .map(|i| (id, i))
            })
            .context("test map APC")?;
        let list = "aicharacter/aicharacter.lst";
        let paths = dnf_pvf::appearance::numbered_paths(&assets.pvf.read(list)?)?;
        let path = relative(list, paths.get(&(index as u32)).context("test APC script")?)?;
        let doc = MonsterDocument::parse(&assets.pvf.read(&path)?)?;
        let actor = MapMonster {
            prefix: 0,
            list_index: i.try_into()?,
            monster_unique_id: 10000,
            monster_index: index.try_into()?,
            monster_level: doc.field("[minimum info]")?.integer(5)?.try_into()?,
            monster_type: 5,
            is_box_monster: 0,
            box_index: 0,
        };
        let room = Room {
            shadow_type: Default::default(),
            map_index,
            gates: vec![],
            start_area: None,
            collision: current.collision.clone(),
            monster_difficulty: current.monster_difficulty,
            start: StartMap {
                position: current.start.position,
                map_random_seed: current.start.map_random_seed,
                dungeon_flags: current.start.dungeon_flags,
                info: MapInfo::Create(MapCreateInfo {
                    map_index,
                    monsters: vec![actor],
                    items: vec![],
                    hell_enabled: 0,
                }),
            },
        };
        let mut tmp = RoomCombat::load(assets, maps, &room, false, now)?;
        tmp.battle.enter_from(&self.combat.battle, now);
        ensure!(tmp.battle.apcs.len() == 1, "test APC missing");
        self.combat.apc_views.append(&mut tmp.apc_views);
        self.combat.battle.apcs.append(&mut tmp.battle.apcs);
        Ok(())
    }

    /// 只能在当前控制客户端给 APC 请求异常，接收方没有注入入口。
    pub(crate) fn fixture_controlled_apc(
        &mut self,
    ) -> Result<&mut dnf_game::jobs::player::PlayerCharacter> {
        let a = self.combat.battle.apcs.first_mut().context("test APC")?;
        ensure!(a.player.runtime.controlling, "test authority");
        Ok(&mut a.player)
    }
}

/// 从每种已登记的静态 APC 第一条地图记录构造独立创建通知。
#[test]
fn ai_map_views() -> Result<()> {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
    let mut assets = Assets::open(root)?;
    for manifest in [
        "character-resources.json",
        "appearance-resources.json",
        "job-resources.json",
        "initial-skill-resources.json",
        "throw-resources.json",
        "town-resources.json",
        "town-object-resources.json",
        "town-player-resources.json",
        "character-action-resources.json",
    ] {
        assets.mount(manifest)?;
    }
    let maps = MapCatalog::load(&assets.pvf)?;
    let list = "aicharacter/aicharacter.lst";
    let paths = dnf_pvf::appearance::numbered_paths(&assets.pvf.read(list)?)?;
    let mut seen = BTreeSet::new();
    let mut errors = vec![];
    for (&map_index, entry) in &maps.maps {
        let mut monsters = vec![];
        for (i, row) in entry.map.dungeon.ai_characters.iter().enumerate() {
            let Some(name) = paths.get(&(row.index as u32)) else {
                continue;
            };
            if !seen.insert(row.index) {
                continue;
            }
            let path = relative(list, name)?;
            let doc = MonsterDocument::parse(&assets.pvf.read(&path)?)?;
            let monster_level = doc.field("[minimum info]")?.integer(5)?.try_into()?;
            monsters.push(MapMonster {
                prefix: 0,
                list_index: i.try_into()?,
                monster_unique_id: 10000 + u16::try_from(i)?,
                monster_index: row.index.try_into()?,
                monster_level,
                monster_type: 5,
                is_box_monster: 0,
                box_index: 0,
            });
        }
        if monsters.is_empty() {
            continue;
        }
        let count = monsters.len();
        let room = Room {
            shadow_type: Default::default(),
            map_index,
            gates: vec![],
            start_area: None,
            collision: CNRDMap::load(&assets.pvf, &entry.path, &entry.map)?,
            monster_difficulty: MonsterDifficulty::new(
                &dnf_pvf::town::dungeon::DungeonScript {
                    basis_level: Some(1),
                    ..Default::default()
                },
                0,
            )?,
            start: StartMap {
                position: [0; 2],
                map_random_seed: 0,
                dungeon_flags: 0,
                info: MapInfo::Create(MapCreateInfo {
                    map_index,
                    monsters,
                    items: vec![],
                    hell_enabled: 0,
                }),
            },
        };
        match RoomCombat::load(&mut assets, &maps, &room, false, 0) {
            Ok(combat) => assert_eq!(combat.battle.apcs.len(), count),
            Err(e) => errors.push(format!("{map_index} {e:#}")),
        }
    }
    assert_eq!(seen.len(), 89);
    assert!(
        errors.is_empty(),
        "{} views: {:?}",
        errors.len(),
        &errors[..errors.len().min(8)]
    );
    Ok(())
}

/// 从地图与 AIC 登记表共同选取可加载的敌方 APC。
fn hostile_apc_index(assets: &Assets, maps: &MapCatalog) -> Result<i32> {
    let paths = dnf_pvf::appearance::numbered_paths(&assets.pvf.read("aicharacter/aicharacter.lst")?)?;
    maps.maps.values().flat_map(|e| &e.map.dungeon.ai_characters)
        .find(|a| a.team == "[monster]" && paths.contains_key(&(a.index as u32)))
        .map(|a| a.index)
        .context("no hostile APC")
}

/// 实际本机普攻选中敌方 APC，校验角色域身份、血量、头像与死亡闪烁。
#[test]
#[ignore]
fn consumable_summons_enemy_gauge() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = meteor_test::setup(&mut assets, 0)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    scene.entry.release_loading()?;
    let index = hostile_apc_index(&assets, &maps)?;
    scene.fixture_apc(&mut assets, &maps, index, 0)?;
    let [x, y, _] = active.player.runtime.position();
    let a = &mut scene.combat.battle.apcs[0];
    assert!(a.hostile() && a.player.runtime.controlling);
    let id = a.identity();
    let r = &mut a.player.runtime;
    r.physics.axes[0].position = (x + 60) as f32;
    r.physics.axes[1].position = y as f32;
    r.damage.clock = || 0;
    r.resources.motions.advance(0)?;
    let before = r.hp.value;
    assert!(r.hit_enabled && r.damage_box_enabled);
    assert!(!r.resources.motions.current_frame().unwrap().damage_boxes.is_empty());
    meteor_test::place_attack(&assets, &mut active, [x + 60, y])?;
    // 本例验证成功命中，固定消除随机 STUCK，保留真实 ANI 相交、13 和扣血。
    active.player.runtime.resources.motions.attack.stuck = -100.;
    scene.attack_apcs(&mut active, 0)?;
    assert_eq!(scene.combat.battle.target_hit, Some((id, before)));
    scene.combat.update_gauge(&assets, 0)?;
    let hp = scene.combat.battle.apcs[0].player.runtime.hp.value;
    assert!(hp < before);
    let gauge = scene.combat.gauge.as_ref().unwrap().inspect();
    assert_eq!(gauge["hp"], hp);
    assert!(gauge["label"].as_str().unwrap().contains(&scene.combat.apc_views[0].character.name));
    let mut font = crate::font::Font::new(assets.font()?)?;
    let mut draw = scene.scene(&mut assets, &mut font, &active)?;
    scene.draw_monster_hp(&mut draw, &mut assets, &mut font)?;
    draw.find("monster_hp_name")?;
    draw.find("monster_hp_back")?;
    let slot = scene.combat.apc_views[0].character.slot;
    draw.find(&format!("monster_hp_face:{slot}-0"))?;
    let mut canvas = crate::canvas::Canvas::new(640, 480)?;
    draw.render(&mut assets, &mut font, &mut canvas)?;
    // 头像中部应出现实际装扮像素，不能只有底图和边缘。
    let center = (47..59).flat_map(|y| (12..24).map(move |x| y * 640 + x))
        .map(|i| canvas.pixels[i]).collect::<BTreeSet<_>>();
    assert!(center.len() > 1, "empty APC portrait");
    if let Some(path) = std::env::var_os("DNF_APC_OUTPUT") {
        canvas.save(&std::path::Path::new(&path).join("enemy.png"))?;
    }
    scene.combat.battle.apcs[0].player.runtime.assign_hp(0, true);
    scene.combat.update_gauge(&assets, 100)?;
    assert_eq!(scene.combat.gauge.as_ref().unwrap().inspect()["dead"], true);
    Ok(())
}

/// 由试探帧和 APC 受击框确定最远接触位置，验证空挥、不可抓取、命中和释放。
#[test]
fn swordman_vane_apc() -> Result<()> {
    use dnf_game::character::{
        StateRequest, movement::MovementDirection, runtime_resources::ActionOutput,
        state::CharacterState,
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = equipment::tests::party_room(&mut assets, 9, 0)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    scene.combat.battle.monsters.clear();
    let index = hostile_apc_index(&assets, &maps)?;
    active.player.install_skills(&assets.pvf, &[[58, 1]])?;
    let state = CharacterState::JobSpecific(32);
    let mut now = 100;
    for (outside, immune, stuck) in [
        (true, false, false), (false, true, false), (false, false, true), (false, false, false),
    ] {
        scene.combat.battle.apcs.clear();
        scene.combat.apc_views.clear();
        scene.fixture_apc(&mut assets, &maps, index, now)?;
        let a = &mut scene.combat.battle.apcs[0];
        let id = a.identity();
        let target = &mut a.player.runtime;
        target.resources.facing = MovementDirection::Right;
        target.resources.motions.advance(now)?;
        target.queue.enabled = !immune;
        let left = target.resources.motions.current_frame().unwrap().damage_boxes.iter()
            .map(|b| b[0]).min().unwrap();
        let p = &mut active.player;
        p.runtime.resources.facing = MovementDirection::Right;
        p.receive_state(&StateRequest { state, arguments: vec![0], priority: 0, sent: true })?;
        let motions = &mut p.runtime.resources.motions;
        motions.attack.stuck = if stuck { 200. } else { -100. };
        let mut reach = None;
        for frame in 0..motions.current().unwrap().1.clip.frames.len() {
            motions.seek_frame(frame.try_into()?, now)?;
            motions.advance(now)?;
            for [x, _, _, w, _, _] in motions.current_attack_boxes() {
                reach = Some(reach.unwrap_or(i32::MIN).max(x + w));
            }
        }
        motions.seek_frame(0, now)?;
        let [x, y, _] = p.runtime.position();
        target.physics.axes[0].position = (x + reach.unwrap() - left + i32::from(outside)) as f32;
        target.physics.axes[1].position = y as f32;
        target.physics.axes[2].position = 0.;
        let success = !(outside || immune || stuck);
        let mut lifted = false;
        let mut smash = false;
        let mut wind = false;
        let mut directs = 0;
        for _ in 0..250 {
            now += 10;
            active.player.update(now, &Default::default(), None)?;
            active.player.apply_before_collisions(None)?;
            scene.attack_apcs(&mut active, now)?;
            let packets = scene.combat.battle.hits.drain(..)
                .filter(|hit| Some(hit.attacker) == active.player.runtime.network_identity && hit.target == id)
                .count();
            let a = &mut scene.combat.battle.apcs[0];
            let p = &mut active.player;
            if let Some(key) = p.grab_target() {
                assert!(success);
                assert_eq!(key, u32::from(id[0]) << 16 | u32::from(id[1]));
                directs += packets;
            }
            let t = &a.player.runtime;
            lifted |= t.action.state == CharacterState::Down && t.position()[2] > 0;
            smash |= p.runtime.resources.drain_outputs().iter().any(|o|
                matches!(o, ActionOutput::SoundResource(tag) if tag == "SM_YEOLPA_DOWN"));
            wind |= p.objects.instances.iter().any(|o| o.definition.index == 20022);
            if p.runtime.action.state != state { break; }
        }
        assert_eq!(active.player.runtime.action.state, CharacterState::Standing);
        assert_eq!(scene.combat.battle.apcs[0].last_hit.is_some(), !outside);
        assert_eq!((lifted, smash, wind, directs), (success, success, success, if success { 2 } else { 0 }));
        assert_ne!(scene.combat.battle.apcs[0].player.runtime.action.state, CharacterState::Down);
    }
    Ok(())
}
