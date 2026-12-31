//! 复用离屏场景装配，检查地图特殊物件和角色实际攻击帧。
use super::{room_fixture_test::setup, *};
use crate::{canvas::Canvas, font::Font};
use dnf_protocol::dungeon::{MapInfo, MapMonster};

#[path = "breakable_test/fortress_objects_test.rs"]
mod fortress_objects;
#[path = "breakable_test/antberr_test.rs"]
mod antberr;
#[path = "breakable_test/ice_palace_test.rs"]
mod ice_palace;
#[path = "breakable_test/charnak_test.rs"]
mod charnak;
#[path = "breakable_test/ridge_test.rs"]
mod ridge;
#[path = "breakable_test/palace_test.rs"]
mod palace;
#[path = "breakable_test/vehemos_test.rs"]
mod vehemos;
#[path = "breakable_test/spine_test.rs"]
mod spine;

/// 熔岩穴的原 MAP 行必须转为动态池，正式每帧属性入口施加低跳与灼伤，离屏绘制仍可见。
#[test]
fn underfoot_magma_scene() -> Result<()> {
    use dnf_game::character::active_status::ActiveStatus;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = setup(&mut assets, 0)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let (&map, source) = maps.maps.iter().find(|(_, m)| {
        m.map.dungeon.dungeons.contains(&34)
            && m.map.passive_objects.iter().any(|r| r[0] == 1056)
    }).context("missing MagmaSwamp MAP")?;
    let expected = source.map.passive_objects.iter().filter(|r| r[0] == 1056).count();
    load_object_room(&mut scene, &active, &mut assets, &maps, map)?;
    scene.world.advance_traps(&assets.pvf, 0, [].into(), false, None)?;
    let traps = scene.world.traps.as_ref().context("missing MAP world")?;
    assert!(traps.field_movement);
    let pools = traps.world.instances.iter().filter(|o| o.definition.index == 1056).collect::<Vec<_>>();
    assert_eq!(pools.len(), expected);
    let point = pools[0].position();
    assert!(!scene.world.objects.iter().any(|o| o.id == 1056));
    for (axis, x) in active.player.runtime.physics.axes.iter_mut().zip(point) {
        axis.position = x as f32;
    }
    active.player.runtime.controlling = true;
    // 原夹具为 50 级。此处使用低等级受体，避免等级差抵抗掩盖静止计时器的边界。
    active.player.runtime.level = 1;
    for now in [0, 1000, 1001] {
        active.player.runtime.resources.now_ms = now;
        scene.update_auras(&mut active, &assets.pvf, now)?;
        assert_eq!(active.player.runtime.has_active_status(ActiveStatus::Burn), now > 1000);
    }
    scene.world.follow_world([point[0], point[1]]);
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    scene.scene(&mut assets, &mut font, &active)?.render(&mut assets, &mut font, &mut canvas)?;
    Ok(())
}

/// 同一普攻由 CHR 的武器槽安装 hit info，草使用真实 ANI，拒绝时不能占用历史。
#[test]
fn breakable_grass() -> Result<()> {
    use dnf_game::character::{action_entry::ActionMotion, motion_player::AttackSelection};
    use dnf_game::passive_object::ObjectDefinition;
    use dnf_game::{character::movement::MovementDirection, passive_object::ObjectWorld};
    use dnf_protocol::peer::MAP_OBJECT_NETWORK;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (scene, mut active) = setup(&mut assets, 0)?;
    let battle = &scene.combat.battle;
    let pvf = &assets.pvf;
    let (_, doc) = dnf_pvf::character::Document::for_job(pvf, 0)?;
    let player = &mut active.player;
    use dnf_game::character::weapon::SwordmanWeapon::*;
    for kind in [Blunt, ShortSword, Katana, GreatSword, Sword] {
        player.change_weapon(pvf, &doc, kind.index())?;
        let r = &mut player.runtime;
        r.network_identity = Some([0x111, 11]);
        r.controlling = true;
        r.attack_enabled = true;
        r.resources.facing = MovementDirection::Right;
        let motions = &mut r.resources.motions;
        let body = motions.body_motion(ActionMotion::NormalAttack, 0).unwrap();
        motions.setCurrentAnimation(Some(body))?;
        let mut frames = Vec::new();
        for i in 0..motions.getCurrentAnimation().unwrap().1.clip.frames.len() {
            motions.seek_frame(i as i32, 0)?;
            motions.advance(0)?;
            frames.extend(motions.current_attack_boxes().into_iter().map(|b| (i, b)));
        }
        let (i, b) = frames
            .into_iter()
            .min_by_key(|(_, b)| b[2])
            .context("missing equipment attack boxes")?;
        motions.seek_frame(i as i32, 0)?;
        motions.advance(0)?;
        let atk = motions
            .attack_resource(pvf, AttackSelection::Normal(0))?
            .cloned()
            .unwrap();
        r.resources.install_attack(Some(&atk));
        assert_eq!(r.resources.motions.attack.blood, kind != Blunt);
        let mut map = ObjectWorld::default();
        let [x, y, z] = r.position();
        let point = [x + b[0] + b[3] / 2, y + b[1] + b[4] / 2, z + b[2]];
        for index in 243..=250 {
            map.create_stationary(
                ObjectDefinition::load(pvf, index)?.into(),
                point,
                true,
                0,
                0,
                (MAP_OBJECT_NETWORK, Some(index as u16)),
            )?;
        }
        let mut hits = vec![];
        for _ in 0..2 {
            battle.attack_map_objects(player, &mut map, &mut hits)?;
        }
        let history = &player.runtime.resources.motions.hit_history.objects;
        assert_eq!(
            history.len(),
            if kind == Blunt { 0 } else { 8 },
            "kind={kind:?} box={b:?}"
        );
        assert!(map.instances.iter().all(|o| !o.dead));
        assert!(map.take_messages().is_empty());
        player.runtime.resources.install_attack(Some(&atk));
        battle.attack_map_objects(player, &mut map, &mut hits)?;
        assert!(map.instances.iter().all(|o| o.dead == (kind != Blunt)));
        assert_eq!(map.take_messages().len(), if kind == Blunt { 0 } else { 8 });
        assert!(hits.is_empty());
        if kind == Blunt {
            // 显式 hit info 覆盖 CHR，验证判据独立于职业和武器槽。
            let atk =
                dnf_game::attack::AttackInfo::from_script(b"[hit info] `[cut]` `[blood]` 0 1")?;
            player.runtime.resources.install_attack(Some(&atk));
            battle.attack_map_objects(player, &mut map, &mut hits)?;
            assert_eq!(
                player.runtime.resources.motions.hit_history.objects.len(),
                8
            );
        }
    }
    Ok(())
}

/// 第二脊椎普通行使用真实普攻判交，离屏绘制受击前和破裂中两帧，最后检查通行。
#[test]
fn breakable_starfish_room() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = setup(&mut assets, 0)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let m = &maps.maps[&4001];
    let room = scene.entry.loading_room()?;
    room.map_index = 4001;
    room.collision = dnf_game::world::CNRDMap::load(&assets.pvf, &m.path, &m.map)?;
    let mut world = MapScene::load_dungeon(&mut assets, &maps, room)?;
    world.advance_traps(&assets.pvf, 0, [].into(), false, None)?;
    let before = world.collision_map().passive_objects.len();
    let traps = world.traps.as_ref().unwrap();
    assert!(traps.has_eggs);
    let i = traps.world.instances.iter().position(|o| o.definition.index == 1024).unwrap();
    let [x, y, _] = traps.world.instances[i].position();
    world.follow_world([x, y]);
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    world.scene_with_objects(&mut assets, &[], |_, _, _| Ok(()))?
        .render(&mut assets, &mut font, &mut canvas)?;
    let traps = world.traps.as_mut().unwrap();
    super::room_fixture_test::place_attack(&assets, &mut active, [x, y])?;
    let mut hits = vec![];
    scene.combat.battle.attack_map_objects(&mut active.player, &mut traps.world, &mut hits)?;
    let egg = &mut traps.world.instances[i];
    assert!(hits.iter().any(|p| p.target == egg.local_identity()));
    let hp = egg.hp.unwrap();
    assert!(hp < 300);
    let now = active.player.runtime.resources.now_ms;
    if hp > 0 {
        egg.damage(hp, true, now)?;
    }
    for elapsed in [600, 900] {
        world.advance_traps(&assets.pvf, now + elapsed, [].into(), false,
            Some((0, &mut active.player.objects)))?;
        world.scene_with_objects(&mut assets, &[], |_, _, _| Ok(()))?
            .render(&mut assets, &mut font, &mut canvas)?;
        assert_eq!(world.collision_map().passive_objects.len(), before - usize::from(elapsed == 900));
    }
    Ok(())
}

/// 斯卡萨巢穴的龙蛋破裂后按编号创建液体，只有切换到消失动作才使用另一张图集。
#[test]
fn breakable_scasa_egg_fluid() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = setup(&mut assets, 0)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let room = scene.entry.loading_room()?;
    room.map_index = 9302;
    let m = &maps.maps[&room.map_index];
    room.collision = dnf_game::world::CNRDMap::load(&assets.pvf, &m.path, &m.map)?;
    scene.world = MapScene::load_dungeon(&mut assets, &maps, room)?;
    scene.world.advance_traps(&assets.pvf, 0, [].into(), false, None)?;
    let egg = scene.world.traps.as_mut().unwrap().world.instances.iter_mut()
        .find(|o| o.definition.index == 8143).context("missing ScasaEgg")?;
    let [x, y, _] = egg.position();
    egg.damage(egg.hp.unwrap(), true, 0)?;
    scene.world.follow_world([x, y]);
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    let mut seen = std::collections::BTreeSet::new();
    for now in (0..=13000).step_by(50) {
        let player = &mut active.player;
        scene.world.advance_traps(&assets.pvf, now, [].into(), false, Some((0, &mut player.objects)))?;
        player.objects.advance_on_map(now, player.runtime.position(), true, Some(scene.world.collision_map()))?;
        player.particles.advance(&assets.pvf, &mut player.objects, now)?;
        let Some(fluid) = player.objects.instances.iter().find(|o| o.definition.index == 8146 && !o.dead) else {
            continue;
        };
        if seen.insert(fluid.animation_path().to_ascii_lowercase()) {
            scene.scene(&mut assets, &mut font, &active)?.render(&mut assets, &mut font, &mut canvas)?;
        }
    }
    for name in ["scasaegg_fluid.ani", "scasaegg_fluiddisappear.ani"] {
        assert!(seen.iter().any(|path| path.ends_with(name)), "{name}: {seen:?}");
    }
    Ok(())
}

/// 冰宫入口的冰柱来自普通行，打碎后沿 OBJ、PTL、ANI 实际绘制碎片。
#[test]
fn breakable_ice_column() -> Result<()> {
    use dnf_game::particle_scene::{ParticleRandom, Visual};

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, _) = setup(&mut assets, 0)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let (&index, m) = maps
        .maps
        .iter()
        .find(|(_, m)| {
            m.path
                .to_ascii_lowercase()
                .ends_with("icepalace/(2,1)icepalacestart.map")
        })
        .context("missing IcePalace start map")?;
    let room = scene.entry.loading_room()?;
    room.map_index = index;
    room.collision = dnf_game::world::CNRDMap::load(&assets.pvf, &m.path, &m.map)?;
    let mut world = MapScene::load_dungeon(&mut assets, &maps, room)?;
    world.advance_traps(&assets.pvf, 0, std::sync::Arc::from([]), false, None)?;
    let traps = world.traps.as_mut().context("missing MAP objects")?;
    // 固定随机时钟和显示档位，避免碎片随机生成在地面以下，首帧就被回收。
    let random = ParticleRandom {
        clock: || 0,
        ..Default::default()
    };
    traps.particles.configure(Default::default(), &random);
    traps.particles.set_effect_rate(2);
    let column = traps
        .world
        .instances
        .iter_mut()
        .find(|o| o.definition.index == 8152)
        .context("missing IceColumn")?;
    let [x, y, _] = column.position();
    column.damage(column.definition.document.hp_max.unwrap(), true, 10)?;
    assert!(column.dead);
    world.advance_traps(&assets.pvf, 10, std::sync::Arc::from([]), false, None)?;
    let particles = &world.traps.as_ref().unwrap().particles.particles;
    assert!(particles.iter().any(|p| {
        matches!(&p.visual, Visual::Animation(path, _) if path.to_ascii_lowercase().contains("icecolumnparticle"))
    }));
    world.follow_world([x, y]);
    let mut font = Font::new(assets.font()?)?;
    world
        .scene_with_objects(&mut assets, &[], |_, _, _| Ok(()))?
        .render(&mut assets, &mut font, &mut Canvas::mobile()?)?;
    Ok(())
}

/// 用洛兰 108 的实际特殊物件排布验证通知绑定、破坏、粒子、通行和隐藏怪的绘制。
#[test]
fn breakable_room() -> Result<()> {
    use dnf_protocol::dungeon::MapItem;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = setup(&mut assets, 0)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let (&index, m) = maps
        .maps
        .iter()
        .find(|(_, m)| m.path.to_ascii_lowercase().ends_with("lorien/108.map"))
        .unwrap();
    let room = scene.entry.loading_room()?;
    room.map_index = index;
    room.collision = dnf_game::world::CNRDMap::load(&assets.pvf, &m.path, &m.map)?;
    let offset = m.map.passive_objects.len() + room.gates.len();
    let MapInfo::Create(data) = &mut room.start.info else {
        unreachable!()
    };
    data.map_index = index;
    data.items.push(MapItem {
        script_line_num: 0,
        item_unique_id: 3,
        item_index: 1000,
        data: 1,
        durability: 0,
        amplify_type: 0,
        amplify_value: 0,
    });
    data.monsters.push(MapMonster {
        prefix: 0,
        list_index: 1,
        monster_unique_id: 10001,
        monster_index: 10,
        monster_level: 2,
        monster_type: 0,
        is_box_monster: 1,
        box_index: 2,
    });
    scene.world = MapScene::load_dungeon(&mut assets, &maps, room)?;
    scene.bind_map_contents(&active)?;
    scene
        .world
        .advance_traps(&assets.pvf, 0, std::sync::Arc::from([]), false, None)?;
    let before = scene.world.collision_map().passive_objects.len();
    let count = scene.combat.battle.monsters.len();
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    {
        scene.combat.battle.install_control(active.actor_id, None, 0);
        scene.gm_clear_enemies()?;
        assert_eq!(scene.combat.battle.monsters.len(), count);
    }
    assert!(
        scene.combat.inspect()["ground"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let traps = scene.world.traps.as_mut().unwrap();
    for row in [offset + 1, offset + 2] {
        let object = traps
            .world
            .instances
            .iter_mut()
            .find(|o| o.local_identity()[1] as usize == row)
            .context("missing MAP row")?;
        object.damage(1, true, 10)?;
    }
    scene.release_map_contents(&assets, 10)?;
    assert!(scene.combat.inspect()["ground"][0][1][2].as_i64().unwrap() > 0);
    scene.bind_map_contents(&active)?;
    scene.release_map_contents(&assets, 10)?;
    assert_eq!(
        scene.world.collision_map().passive_objects.len() + 1,
        before
    );
    assert_eq!(scene.combat.battle.monsters.len(), count + 1);
    assert_eq!(
        scene.combat.inspect()["ground"].as_array().unwrap().len(),
        1
    );
    scene
        .world
        .advance_traps(&assets.pvf, 10, std::sync::Arc::from([]), false, None)?;
    scene.world.follow_world([500, 220]);
    let mut font = Font::new(assets.font()?)?;
    scene.scene(&mut assets, &mut font, &mut active)?.render(
        &mut assets,
        &mut font,
        &mut Canvas::desktop()?,
    )?;
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    {
        use dnf_protocol::dungeon::{DIE_MONSTER, DieMonster, MONSTER_DIED, MonsterDied};
        // 容器打开后才能处理预留的 UID。核对实际战斗命令、死亡确认和门状态。
        let confirm = |uid| -> Result<Frame> {
            Ok(Frame {
                kind: 0,
                opcode: MONSTER_DIED,
                body: MonsterDied { uid, drops: vec![], marks: 0, boss: None }.body()?,
            })
        };
        scene.battle_frame(&mut assets, &confirm(10000)?, 0, &mut active)?;
        assert!(scene.combat.battle.monsters[count].hp > 0);
        scene.gm_clear_enemies()?;
        for now in [310, 410] {
            active.player.runtime.resources.now_ms = now;
            scene.advance_battle(&mut active, now, &mut assets)?;
        }
        let reports = scene.commands.iter().filter(|(op, _)| *op == DIE_MONSTER)
            .map(|(_, body)| DieMonster::parse(body)).collect::<Result<Vec<_>>>()?;
        assert_eq!(reports.len(), 1);
        assert_eq!((reports[0].uid, reports[0].killer), (10001, active.actor_id));
        assert!(!scene.combat.battle.open());
        scene.battle_frame(&mut assets, &confirm(10001)?, 0, &mut active)?;
        assert!(scene.combat.battle.open());
    }
    Ok(())
}

impl DungeonScene {
    /// 等候真实战斗推进到给定的物件创建，不单独前移怪物或动画时钟。
    pub(crate) fn has_monster_object(&self, index: u32) -> bool {
        self.combat.battle.monsters.iter().any(|m| {
            m.objects
                .instances
                .iter()
                .any(|o| !o.dead && o.definition.index == index)
        })
    }
    /// 两端只预装脚本与攻击资料。控制端输入命中，副本完全从 13、状态包和 15、17 更新。
    pub(crate) fn fixture_devices(
        &mut self,
        pvf: &dnf_pvf::Archive,
        active: &mut ActiveCharacter,
        phase: u64,
    ) -> Result<()> {
        use dnf_game::passive_object::ObjectDefinition;
        use dnf_protocol::peer::{HitPacket, MAP_OBJECT_NETWORK, ObjectMessage};
        let host = self.combat.battle.is_host();
        let now = active.player.runtime.resources.now_ms;
        let row: u16 = (self.world.map.passive_objects.len()
            + self.entry.room().context("room")?.gates.len()
            + self.world.map.dungeon.special_passive_objects.len())
        .try_into()?;
        let world = &mut self.world.traps.get_or_insert_with(Default::default).world;
        let player = if host != (phase == 10) {
            &mut active.player
        } else {
            &mut self.others.first_mut().context("host")?.active.player
        };
        let [x, y, _] = player.runtime.position();
        if phase == 11 || phase == 12 {
            let mut kills = std::collections::BTreeMap::new();
            for (offset, index) in [30397, 30398].into_iter().enumerate() {
                let def = ObjectDefinition::load(pvf, index)?;
                if phase == 11 {
                    world.install_map_control(std::sync::Arc::from([]), !host);
                    world.create_stationary(
                        def.into(),
                        [x + 110, y, 0],
                        true,
                        0,
                        now,
                        (MAP_OBJECT_NETWORK, Some(row + offset as u16)),
                    )?;
                } else {
                    ensure!(host, "only host can open gates");
                    for &target in &def.document.int_data[2..] {
                        kills.insert(target, 1);
                    }
                }
            }
            if phase == 12 {
                world.update_gate_keepers(&kills, now + 1000)?;
                self.collect_objects(active)?;
            }
            return Ok(());
        }
        if phase == 13 {
            let room = self.entry.room().context("missing room")?;
            let battle = &mut self.combat.battle;
            let mut info = battle
                .monsters
                .last()
                .context("missing caster row")?
                .info
                .clone();
            battle.monsters.clear();
            info.monster_index = 50012;
            info.is_box_monster = 1;
            info.monster_level = 29;
            battle.release_box_monster(pvf, room, info, [x, y, 0], now)?;
            if host {
                let caster = &mut battle.monsters[0];
                caster.hp = caster.max_hp() / 2;
            }
            return Ok(());
        }
        if phase == 10 {
            let room = self.entry.room().context("missing room")?;
            // 频道只确认本房存活 UID 的 06。测试仅替换两端怪物模板，不向频道登记伪造身份。
            // 载具排在首位，靠近队员，首次分配时由队员接手。其余怪物不参与本场测试。
            let monsters = &mut self.combat.battle.monsters;
            ensure!(monsters.len() >= 2, "missing map monsters");
            let vehicle = monsters.pop().unwrap().info.monster_unique_id;
            let mechanic = monsters.pop().unwrap().info.monster_unique_id;
            monsters.clear();
            for (index, uid) in [(270, vehicle), (263, mechanic)] {
                let info = MapMonster {
                    monster_index: index,
                    monster_level: 29,
                    monster_unique_id: uid,
                    is_box_monster: 1,
                    list_index: 0,
                    box_index: 0,
                    prefix: 0,
                    monster_type: 0,
                };
                self.combat
                    .battle
                    .release_box_monster(pvf, room, info, [x, y, 0], now)?;
            }
            // 客端没有损伤输入，须收到控制者 0C 才能看到相同的初始值。
            if host {
                let v = self
                    .combat
                    .battle
                    .monsters
                    .first_mut()
                    .context("missing vehicle")?;
                v.hp = v.max_hp() / 10;
            }
            return Ok(());
        }
        if (6..=9).contains(&phase) {
            // 每个发射器单独推进到第一次命中原版概率条件，队员只装配 MAP 行。
            let seat = self.local_seat.unwrap_or_default();
            if phase == 6 && host {
                return Ok(());
            }
            {
                world.install_map_control(std::sync::Arc::from([]), !host);
                for (i, index) in [
                    1015, 8496, 1037, 1038, 1039, 1041, 1042, 1043, 1045, 1046, 1047,
                ]
                .into_iter()
                .enumerate()
                {
                    let batch = match i {
                        0..=1 => 7,
                        2..=6 => 8,
                        _ => 9,
                    };
                    if host && phase != batch {
                        continue;
                    }
                    world.create_stationary(
                        ObjectDefinition::load(pvf, index)?.into(),
                        [x, y - 15, 0],
                        true,
                        self.entry
                            .script()
                            .minimum_required_level
                            .context("dungeon level")?,
                        if host { now - 200 * 5001 } else { now },
                        (MAP_OBJECT_NETWORK, Some(row + i as u16)),
                    )?;
                }
                if !host {
                    return Ok(());
                }
            }
            ensure!(host, "only controller can activate devices");
            let slots = std::mem::take(&mut world.instances);
            let mut retained = Vec::new();
            for o in slots {
                let slot = o.local_identity()[1].checked_sub(row);
                if !matches!(
                    (phase, slot),
                    (7, Some(0..=1)) | (8, Some(2..=6)) | (9, Some(7..=10))
                ) {
                    retained.push(o);
                    continue;
                }
                let index = o.definition.index;
                let mut target = o.candidate();
                let identity = player.runtime.network_identity.context("missing host")?;
                target.key = dnf_game::action::Key::Character(identity);
                target.kind = dnf_game::action::Kind::Character(0);
                target.network = Some(identity);
                target.team = Some(0);
                target.position = [x, y, 0];
                world.instances.push(o);
                world.install_map_control(std::sync::Arc::from([target]), false);
                let before = player.objects.instances.len();
                for n in 1..=200 {
                    let clock = now - (200 - n) * 5001;
                    world
                        .advance_on_map(clock, [0; 3], true, None)
                        .context("device clock")?;
                    world
                        .update_devices(pvf, seat, &mut player.objects, clock)
                        .context("device decision")?;
                    world.route_map_children(seat, &mut player.objects);
                    player
                        .advance_particles(pvf)
                        .context("deliver device object")?;
                    if player.objects.instances.len() > before
                        || (matches!(index, 1037 | 1041 | 1045)
                            && world.instances[0].device_attack())
                    {
                        break;
                    }
                    ensure!(
                        n < 200,
                        "no device activation {index} at {:?} target [{x},{y}] messages {}",
                        world.instances[0].position(),
                        world.take_messages().len()
                    );
                }
                retained.append(&mut world.instances);
            }
            world.instances = retained;
            self.collect_objects(active)?;
            return Ok(());
        }
        if phase == 0 {
            world.install_map_control(std::sync::Arc::from([]), !host);
            for (i, index) in [240, 818, 1026, 1015, 8496]
                .into_iter()
                .chain(1036..=1047)
                .enumerate()
            {
                world.create_stationary(
                    ObjectDefinition::load(pvf, index)?.into(),
                    [x + 110, y, 0],
                    true,
                    self.entry
                        .script()
                        .minimum_required_level
                        .context("dungeon level")?,
                    now,
                    (MAP_OBJECT_NETWORK, Some(row + i as u16)),
                )?;
            }
        }
        if phase == 0 || phase == 2 || phase == 4 {
            player.runtime.attack_enabled = true;
            let atk = dnf_game::attack::AttackInfo::from_script(b"[damage] 10 [attack enemy] 1")?;
            player.runtime.resources.install_attack(Some(&atk));
            player.runtime.resources.motions.hit_history.objects.clear();
            return Ok(());
        }
        ensure!(host, "only host may hit");
        for n in 0..3 {
            let p = HitPacket {
                attacker: player.runtime.network_identity.context("host id")?,
                target: [MAP_OBJECT_NETWORK, row + n],
                contact_x_bits: ((x + 110) as f32).to_bits(),
                contact_remaining: [0; 5],
                random_seed: 0,
                stuck: false,
            };
            ensure!(
                self.combat.battle.receive_map_hit(player, world, &p)?,
                "device hit rejected {n}"
            );
            self.outgoing.push(ObjectMessage::Hit(p).message()?);
        }
        if phase == 1 || phase == 3 {
            for o in world
                .instances
                .iter_mut()
                .filter(|o| o.local_identity()[1] >= row + 3 && !o.dead)
            {
                let hp = o.hp.context("device durability")?;
                o.damage(if phase == 1 { hp * 3 / 4 } else { hp }, true, now)?;
            }
        }
        world.route_map_children(self.local_seat.unwrap_or_default(), &mut player.objects);
        player.advance_particles(pvf)?;
        self.collect_objects(active)?;
        Ok(())
    }

    /// 两端装载同一确定的普通箱子，只有控制端提供一次破坏输入，远端不调用伤害或吸收。
    pub(crate) fn fixture_breakable(
        &mut self,
        pvf: &dnf_pvf::Archive,
        active: &mut ActiveCharacter,
        hit: bool,
    ) -> Result<()> {
        use dnf_game::passive_object::ObjectDefinition;
        use dnf_protocol::peer::MAP_OBJECT_NETWORK;
        let host = self.combat.battle.is_host();
        let pos = if host {
            active.player.runtime.position()
        } else {
            self.others
                .first()
                .context("missing host")?
                .active
                .player
                .runtime
                .position()
        };
        let now = active.player.runtime.resources.now_ms;
        let traps = self.world.traps.get_or_insert_with(Default::default);
        let world = &mut traps.world;
        let row = (self.world.map.passive_objects.len()
            + self.entry.room().unwrap().gates.len()
            + self.world.map.dungeon.special_passive_objects.len())
        .try_into()?;
        if hit {
            ensure!(host, "guest cannot destroy fixture");
            let o = world
                .instances
                .iter_mut()
                .find(|o| o.local_identity() == [MAP_OBJECT_NETWORK, row])
                .context("missing barrel")?;
            o.damage(1, true, now)?;
            world.route_map_children(
                self.local_seat.unwrap_or_default(),
                &mut active.player.objects,
            );
            self.collect_objects(active)?;
        } else {
            world.install_map_control(std::sync::Arc::from([]), !host);
            world.create_stationary(
                ObjectDefinition::load(pvf, 221)?.into(),
                pos,
                true,
                0,
                now,
                (MAP_OBJECT_NETWORK, Some(row)),
            )?;
            world
                .instances
                .last_mut()
                .unwrap()
                .bind_trap(pvf, 2510, 1)?;
            // 两端预置同一份通知 29 的绑定，实际释放时机只由网络状态决定。
            traps.contents.insert(
                row,
                dnf_game::dungeon::buildings::Contents {
                    position: pos,
                    seed: self
                        .entry
                        .room()
                        .context("missing room")?
                        .start
                        .map_random_seed,
                    height: 100,
                    items: vec![dnf_protocol::dungeon::MapItem {
                        script_line_num: 0,
                        item_unique_id: 1234,
                        item_index: 1000,
                        data: 1,
                        durability: 0,
                        amplify_type: 0,
                        amplify_value: 0,
                    }],
                    ..Default::default()
                },
            );
        }
        Ok(())
    }
}

/// 用实际龙头动画和 ATK 命中玩家。同一轮喷火只扣一次 HP。
#[test]
fn breakable_flame_contact() -> Result<()> {
    use dnf_game::passive_object::{ObjectDefinition, ObjectWorld};
    use dnf_protocol::peer::{MAP_OBJECT_NETWORK, SetStatePacket};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = setup(&mut assets, 0)?;
    let player = &mut active.player;
    let r = &mut player.runtime;
    r.controlling = true;
    r.network_identity = Some([0x111, 11]);
    let now = r.resources.now_ms;
    let [x, y, _] = r.position();
    let mut world = ObjectWorld::default();
    world.install_map_control(std::sync::Arc::from([]), true);
    world.create_stationary(
        ObjectDefinition::load(&assets.pvf, 1037)?.into(),
        [x - 80, y, 0],
        true,
        1,
        now,
        (MAP_OBJECT_NETWORK, Some(8)),
    )?;
    world.receive_object_state(
        &SetStatePacket {
            network_id: MAP_OBJECT_NETWORK,
            object_id: 8,
            state: 3,
            arguments: vec![],
        },
        now,
    )?;
    let o = &world.instances[0];
    assert!(
        o.character_contact(r).is_some(),
        "{:?} {:?}",
        o.attack_boxes(),
        r.position()
    );
    let hp = r.hp.value;
    scene.world.traps.get_or_insert_with(Default::default).world = world;
    scene.attack_dungeon_fields(&mut active)?;
    let after = active.player.runtime.hp.value;
    assert!(after < hp, "HP {hp} -> {after}");
    scene.attack_dungeon_fields(&mut active)?;
    assert_eq!(active.player.runtime.hp.value, after);
    Ok(())
}

/// 对真实 ANI 执行吸收，验证用同一销毁门抑制第二次触发。
#[test]
fn breakable_fairy() -> Result<()> {
    use dnf_game::passive_object::ObjectDefinition;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = setup(&mut assets, 0)?;
    let r = &mut active.player.runtime;
    r.network_identity = Some([0x111, 11]);
    r.controlling = true;
    let now = r.resources.now_ms;
    let pos = r.position();
    let world = &mut active.player.objects;
    world.create_stationary(
        ObjectDefinition::load(&assets.pvf, 2510)?.into(),
        pos,
        true,
        0,
        now,
        (0x112, Some(77)),
    )?;
    let o = &world.instances[0];
    assert_eq!(o.position()[2], 50);
    assert_eq!(o.attached.len(), 2);
    assert!(o.attack.is_some() && !o.attack_boxes().is_empty());
    scene.attack_fairies(&mut active, &assets.pvf)?;
    let o = &mut active.player.objects.instances[0];
    assert!(
        o.dead,
        "position {:?}, attack {:?}, target {:?} boxes {:?}",
        o.position(),
        o.attack_boxes(),
        pos,
        active
            .player
            .runtime
            .resources
            .motions
            .current_frame()
            .map(|f| &f.damage_boxes)
    );
    assert!(o.claim_fairy(dnf_game::action::Kind::Character(0), &active.effects, now)?.is_none());
    assert!(
        active
            .player
            .runtime
            .has_active_status(dnf_game::character::active_status::ActiveStatus::Bless)
    );
    Ok(())
}

/// 逐模板读取实际等级和动画，另验证一秒恢复、超时撤销以及两种异常。
#[test]
fn breakable_fairy_effects() -> Result<()> {
    use dnf_game::character::active_status::ActiveStatus;
    use dnf_game::passive_object::{ObjectDefinition, fairy::Fairy};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = setup(&mut assets, 0)?;
    active.player.runtime.network_identity = Some([0x111, 11]);
    active.player.runtime.controlling = true;
    let p = dnf_protocol::peer::HitPacket {
        attacker: [0xf000, 7],
        target: [0x111, 11],
        contact_x_bits: 0,
        contact_remaining: [0; 5],
        random_seed: 0,
        stuck: false,
    };
    for kind in 20..=26 {
        for tail in [0, 1, 2, 10, 11, 12] {
            let index = kind * 100 + tail;
            let def = ObjectDefinition::load(&assets.pvf, index)?;
            let f = Fairy::from_index(index).unwrap();
            assert_eq!(f.group, tail >= 10);
            let effect = f.effect(&def.document.int_data)?;
            if tail != 2 {
                continue;
            }
            let a = &mut active;
            let hp = a.player.runtime.attributes.integer("[hp max]")?;
            let mp = a.player.skill_environment.maximum_mp;
            a.player.runtime.hp.value = 1;
            a.player.usage.mp.value = 0;
            let now = a.player.runtime.resources.now_ms;
            let animations = a.player.effects.recovery.len();
            scene.grant_fairy(a, &assets.pvf, &p, false, effect)?;
            a.effects.advance_restores(&mut a.player, now + 1000)?;
            a.effects.buffs.sync(&mut a.player, &assets.pvf, now)?;
            let r = &a.player.runtime;
            match kind {
                20..=22 => {
                    let paths: Vec<_> = a.player.effects.recovery[animations..]
                        .iter()
                        .map(|v| v.effect.path.as_str())
                        .collect();
                    let heal = "common/commoneffect/animation/heal.ani";
                    let mp_up = "common/commoneffect/animation/mpup.ani";
                    assert_eq!(
                        paths,
                        match kind {
                            20 => vec![heal],
                            21 => vec![mp_up],
                            _ => vec![heal, mp_up],
                        }
                    );
                    assert_eq!(r.hp.value, if kind == 21 { 1 } else { hp });
                    assert_eq!(a.player.usage.mp.value, if kind == 20 { 0 } else { mp });
                }
                23 => assert_eq!(r.resources.motions.damage_type(), 1),
                24 => {
                    assert!(r.defense.protected);
                    assert_eq!(a.player.effects.equipment_alpha, Some(0x64));
                    assert!(r.invincible_brightness().is_some());
                }
                25 => assert!(r.has_active_status(ActiveStatus::Bless)),
                26 => assert!(r.has_active_status(ActiveStatus::Haste)),
                _ => unreachable!(),
            }
            a.effects
                .buffs
                .sync(&mut a.player, &assets.pvf, now + 30001)?;
            assert!(!a.player.runtime.defense.protected);
            assert!(a.player.runtime.invincible_brightness().is_none());
        }
    }
    Ok(())
}

/// 洛兰通知 29 通过实际门切换地图，角色效果保留原期限，旧房的物件和范围不续用。
#[test]
fn breakable_fairy_change_room() -> Result<()> {
    use dnf_game::character::active_status::ActiveStatus;
    use dnf_game::passive_object::{ObjectDefinition, fairy::Fairy};
    use dnf_protocol::dungeon::{MapCreateInfo, Notification, StartMap};
    use dnf_pvf::equipment::EquipmentEffect;
    use dnf_pvf::ui::Parameters;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = setup(&mut assets, 0)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    scene.entry.release_loading()?;
    let target = active.player.runtime.network_identity.unwrap();
    let packet = dnf_protocol::peer::HitPacket {
        attacker: [0xf000, 7],
        target,
        contact_x_bits: 0,
        contact_remaining: [0; 5],
        random_seed: 0,
        stuck: false,
    };
    active.player.runtime.hp.value = 1;
    for id in [2002, 2300, 2400, 2500, 2600] {
        let f = Fairy::from_index(id).unwrap();
        let def = ObjectDefinition::load(&assets.pvf, id)?;
        scene.grant_fairy(
            &mut active,
            &assets.pvf,
            &packet,
            f.group,
            f.effect(&def.document.int_data)?,
        )?;
    }
    let initial = active
        .player
        .runtime
        .attributes
        .integer("[physical attack]")?;
    for (kind, value, duration) in [(0, 10., 1000), (4, 20., 2000), (10, -10., 2000)] {
        let effect = EquipmentEffect::Stat(dnf_game::global::status::CreateChangeStatus(
            kind,
            false,
            value,
        ));
        active.effects.apply_change(&effect, duration, 0);
    }
    scene.update_auras(&mut active, &assets.pvf, 0)?;
    active.player.advance_particles(&assets.pvf)?;
    let before = scene.scene(&mut assets, &mut font, &active)?;
    assert!(before.find("hud:status:0:moving").is_ok());
    assert!(before.find("hud:status:1:moving").is_ok());
    assert!(before.find("hud:status:2:moving").is_err());
    let layout = scene.entry.layout().unwrap();
    let old = scene.combat.position;
    let next = layout
        .rooms
        .iter()
        .find(|r| r.exits.contains(&old))
        .unwrap();
    let start = StartMap {
        position: next.position,
        map_random_seed: 1,
        dungeon_flags: 0,
        info: MapInfo::Create(MapCreateInfo {
            map_index: next.maps[0],
            monsters: vec![],
            items: vec![],
            hell_enabled: 0,
        }),
    };
    scene.change_room(
        &mut assets,
        &maps,
        &Notification::StartMap(start).frame()?,
        &mut active,
        &mut Default::default(),
        500,
    )?;
    assert_ne!(old, scene.combat.position);
    active.player.runtime.resources.now_ms = 500;
    scene.update_auras(&mut active, &assets.pvf, 500)?;
    active.player.advance_particles(&assets.pvf)?;
    let r = &active.player.runtime;
    assert!(r.hp.value > 1);
    assert_eq!(r.attributes.integer("[physical attack]")?, initial + 10);
    assert!(r.defense.protected);
    assert_eq!(r.resources.motions.damage_type(), 1);
    assert!(r.invincible_brightness().is_some());
    for kind in [ActiveStatus::Bless, ActiveStatus::Haste] {
        let instance = &r.resources.statuses.get(kind).instances[0];
        assert_eq!(instance.started, 0);
        assert!(instance.source.identity.is_none());
    }
    assert!(
        r.resources
            .statuses
            .layers()
            .any(|l| l.owner == Some(ActiveStatus::Haste))
    );
    let mut after = scene.scene(&mut assets, &mut font, &active)?;
    let mut canvas = Canvas::mobile()?;
    for (index, expected) in [1, 0x3c].into_iter().enumerate() {
        let id = after.find(&format!("hud:status:{index}:1"))?;
        let Parameters::Image(img) = after.parameters(id)? else {
            panic!()
        };
        assert_eq!(img.sprite.frame, expected);
        after.pointer = Some(after.state(id)?.position);
        let help = after
            .render_help(&mut assets, &mut font, &mut canvas, true, None)?
            .unwrap();
        assert_eq!(help.control, id);
        let text = if index == 0 {
            format!(
                "{} : +10\n{} : +20",
                assets.strings.getStr(0x151)?,
                assets.strings.getStr(0x155)?
            )
        } else {
            format!("{} : -10", assets.strings.getStr(0x174)?)
        };
        assert_eq!(help.text, text);
    }
    for now in [1000, 2000, 2250, 6999, 7000] {
        active.player.runtime.resources.now_ms = now;
        scene.update_auras(&mut active, &assets.pvf, now)?;
        let view = scene.scene(&mut assets, &mut font, &active)?;
        assert_eq!(view.find("hud:status:0:1").is_ok(), now < 2000);
        assert_eq!(view.find("hud:status:0:moving").is_ok(), now == 2000);
        assert_eq!(active.player.runtime.defense.protected, now < 7000);
        assert_eq!(
            active.player.runtime.resources.motions.damage_type() == 1,
            now < 7000
        );
    }
    assert!(active.player.effects.equipment_alpha.is_none());
    assert!(
        active
            .player
            .particles
            .particles
            .iter()
            .any(|p| p.document.max_count == 16)
    );
    Ok(())
}

/// 6360E0 的首个一秒、三秒显示窗和下一轮十秒，使用原始表引用和字面量走离屏绘制。
#[test]
fn breakable_fairy_hint() -> Result<()> {
    use dnf_game::passive_object::ObjectDefinition;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (scene, mut active) = setup(&mut assets, 0)?;
    let mut font = Font::new(assets.font()?)?;
    let [x, y, _] = active.player.runtime.position();
    let pos = [x + 100, y, 0];
    for index in [2002, 2510] {
        active.player.objects.create_stationary(
            ObjectDefinition::load(&assets.pvf, index)?.into(),
            pos,
            true,
            0,
            0,
            (0x112, Some(index as u16)),
        )?;
    }
    for (now, shown) in [
        (999, false),
        (1000, true),
        (3999, true),
        (4000, false),
        (10999, false),
        (11000, true),
    ] {
        active.player.objects.advance_on_map(now, pos, true, None)?;
        assert_eq!(active.player.objects.instances.len(), 2);
        for o in &active.player.objects.instances {
            assert_eq!(
                o.fairy_hint().is_some(),
                shown,
                "{} at {now}",
                o.definition.index
            );
        }
        if shown {
            scene.scene(&mut assets, &mut font, &mut active)?.render(
                &mut assets,
                &mut font,
                &mut Canvas::mobile()?,
            )?;
        }
    }
    Ok(())
}

/// 按目标 MAP 的通道坐标建房，防止起始房的门区覆盖场内物件。
fn load_object_room(
    scene: &mut DungeonScene,
    active: &ActiveCharacter,
    assets: &mut Assets,
    maps: &MapCatalog,
    map: u16,
) -> Result<()> {
    use dnf_game::{dungeon::path_gates, world::CNRDMap};
    let m = &maps.maps[&map];
    // 用所测 MAP 的形状与通道坐标重建门。沿用起点的门会把关闭的门区叠到 1013 的滚石上。
    let objects = scene.entry.script().pathgate_object.unwrap();
    let boss = scene
        .entry
        .layout()
        .unwrap()
        .info
        .boss_position
        .map(i32::from);
    let room = scene.entry.loading_room()?;
    let dungeon = &m.map.dungeon;
    room.gates = path_gates(
        objects,
        dungeon.pathgate_pos.unwrap(),
        dungeon.greed[0][0],
        room.start.position.map(i32::from),
        boss,
    );
    room.map_index = map;
    room.collision = CNRDMap::load(&assets.pvf, &m.path, &m.map)?;
    scene.world = MapScene::load_dungeon(assets, maps, room)?;
    scene.bind_map_contents(active)
}

/// 4609 的两只眼睛在状态 9 保留 Die.ani 本色，单色重画独立消退，频道 38 注销主体。
#[test]
fn floating_castle_eye_pixels() -> Result<()> {
    use dnf_protocol::{dungeon::MapCreateInfo, party::Party, peer::{ObjectMessage, SetStatePacket}};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = setup(&mut assets, 0)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    let host = active.actor_id.wrapping_add(1);
    let party = Party { id: 1, title: 0, capacity: 4, leader: 0,
        members: [Some(host), Some(active.actor_id), None, None] };
    for row in [8, 9] {
        let index = maps.maps[&4609].map.dungeon.placement(row).unwrap().index;
        scene.entry.loading_room()?.start.info = MapInfo::Create(MapCreateInfo {
            map_index: 4609, items: vec![], hell_enabled: 0,
            monsters: vec![MapMonster {
                prefix: 0, list_index: row, monster_unique_id: 10000, monster_index: index.try_into()?,
                monster_level: 27, monster_type: 3, is_box_monster: 0, box_index: 0,
            }],
        });
        load_object_room(&mut scene, &active, &mut assets, &maps, 4609)?;
        scene.combat = combat::RoomCombat::load(&mut assets, &maps, scene.entry.loading_room()?, false, 0)?;
        let b = &mut scene.combat.battle;
        b.install_control(active.actor_id, Some(party), 0);
        let [owner, uid] = b.monsters[0].identity();
        assert!(b.receive_object(host, ObjectMessage::State(SetStatePacket {
            network_id: owner, object_id: uid, state: 5, arguments: vec![2],
        }), &scene.world.collision_map)?);
        for now in [0, 500, 1000] {
            scene.combat.battle.update(&mut active.player, &scene.world.collision_map, now, &[])?;
            let m = &scene.combat.battle.monsters[0];
            let layer = m.body_layer();
            assert!(m.layers()[layer].ends_with("/die.ani"));
            let [x, y, _] = m.position();
            scene.world.follow_world([x, y]);
            let mut view = scene.scene(&mut assets, &mut font, &active)?;
            let c = view.find(&format!("mob-{owner}-{uid}-{layer}"))?;
            let mut with = Canvas::mobile()?;
            let mut base = Canvas::mobile()?;
            let mut hidden = Canvas::mobile()?;
            view.render(&mut assets, &mut font, &mut with)?;
            view.states[c.index()].animation_overlay = None;
            view.render(&mut assets, &mut font, &mut base)?;
            view.set_alpha(c, 0)?;
            view.render(&mut assets, &mut font, &mut hidden)?;
            assert_eq!(with.pixels != base.pixels, now < 1000, "{index} {now}");
            assert!(base.pixels != hidden.pixels, "{index} {now}");
        }
        scene.combat.battle.monsters[0].confirm_death()?;
        assert!(!scene.combat.battle.monsters[0].visible());
    }
    Ok(())
}

/// 白色废墟的冰面无 [trap] 与耐久，按原 MAP 行和当前帧命中，恢复后同一角色可再次触发。
#[test]
fn breakable_ice_field() -> Result<()> {
    use crate::audio::{AudioProcessor, Group, RATE};
    use dnf_game::character::{runtime_resources::ActionOutput, state::CharacterState};
    use dnf_protocol::peer::MAP_OBJECT_NETWORK;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = room_fixture_test::setup_monsters(&mut assets, 0, 1, (6, 43))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    let mut count = 0;
    for map in [9202, 9204, 9207] {
        load_object_room(&mut scene, &active, &mut assets, &maps, map)?;
        let now = active.player.runtime.resources.now_ms;
        scene
            .world
            .advance_traps(&assets.pvf, now, [].into(), false, None)?;
        assert!(!scene.world.objects.iter().any(|o| o.id == 8018));
        for (row, &[id, x, y, z]) in maps.maps[&map].map.passive_objects.iter().enumerate() {
            if id != 8018 {
                continue;
            }
            count += 1;
            let index = scene
                .world
                .traps
                .as_ref()
                .unwrap()
                .world
                .instances
                .iter()
                .position(|o| o.local_identity() == [MAP_OBJECT_NETWORK, row as u16])
                .unwrap();
            let o = &scene.world.traps.as_ref().unwrap().world.instances[index];
            assert_eq!(o.definition.index, 8018);
            assert_eq!(o.position(), [x, y, z]);
            assert!(o.device_attack() && !o.definition.document.trap);
            let r = &mut active.player.runtime;
            r.network_identity = Some([0x111, active.actor_id]);
            assert!(r.teleport(scene.world.collision_map(), [x, y, z + 100]));
            assert!(o.character_contact(r).is_none());
            assert!(r.teleport(scene.world.collision_map(), [x, y, z]));
            assert!(o.character_contact(r).is_some());
            if count != 1 {
                continue;
            }
            let hp = r.hp.value;
            scene.world.follow_world([x, y]);
            let mut initial = None;
            for (elapsed, ready) in [(0, true), (1, false), (2199, false), (2200, true)] {
                let time = now + elapsed;
                active.player.runtime.resources.now_ms = time;
                scene
                    .world
                    .advance_traps(&assets.pvf, time, [].into(), false, None)?;
                let o = &scene.world.traps.as_ref().unwrap().world.instances[index];
                assert_eq!(o.device_attack(), ready, "{elapsed} {}", o.animation_path());
                assert_eq!(o.character_contact(&active.player.runtime).is_some(), ready);
                scene
                    .world
                    .scene_with_objects(&mut assets, &[], |_, _, _| Ok(()))?
                    .render(&mut assets, &mut font, &mut canvas)?;
                if elapsed == 0 {
                    initial = Some(canvas.pixels.clone());
                } else if elapsed == 1 {
                    assert!(initial.as_ref() != Some(&canvas.pixels));
                }
                scene.attack_members(&mut active, &assets.pvf)?;
                let r = &mut active.player.runtime;
                assert_eq!(r.hp.value, hp);
                let sounds = r.resources.drain_outputs();
                let hit = sounds.iter().find_map(|v| match v {
                    ActionOutput::SoundResource(tag) if tag == "BALL_MISS" => Some(tag),
                    _ => None,
                });
                assert_eq!(hit.is_some(), ready);
                if elapsed == 0 {
                    let mut mixer = AudioProcessor::open(&root)?;
                    mixer.play(hit.unwrap(), Group::Object(1, -1), None)?;
                    let mut samples = vec![[0.; 2]; RATE as usize];
                    mixer.mix(&mut samples)?;
                    assert!(samples.iter().flatten().any(|s| s.abs() > 0.001));
                }
                assert_eq!(r.pending_request().is_some(), ready, "{elapsed}");
                if ready {
                    let request = r.queue.pending.take().unwrap();
                    assert_eq!(request.state, CharacterState::Damage);
                    assert_eq!(&request.arguments[3..], &[200, 500]);
                }
            }
        }
    }
    assert_eq!(count, 5);
    Ok(())
}

/// 房主判定队员踩中冰面，队员按 13 结算浮空，双方按同一 MAP 身份切换并恢复攻击框。
#[test]
fn breakable_ice_field_party() -> Result<()> {
    use super::equipment::tests::{party_room, transfer};
    use dnf_game::character::state::CharacterState;
    use dnf_protocol::peer::{HIT, HP_DAMAGE, HitPacket};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
    let (mut peer, mut other) = party_room(&mut assets, 10, 0)?;
    let (mut source, actor) = room_fixture_test::setup_monsters(&mut assets, 0, 1, (6, 43))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let now = local.player.runtime.resources.now_ms;
    for (scene, remote) in [(&mut host, false), (&mut peer, true)] {
        load_object_room(&mut source, &actor, &mut assets, &maps, 9204)?;
        std::mem::swap(&mut scene.world, &mut source.world);
        scene
            .world
            .advance_traps(&assets.pvf, now, [].into(), remote, None)?;
        scene.outgoing.clear();
    }
    let ice = |s: &DungeonScene| {
        s.world
            .traps
            .as_ref()
            .unwrap()
            .world
            .instances
            .iter()
            .position(|o| o.definition.index == 8018)
            .unwrap()
    };
    let o = &host.world.traps.as_ref().unwrap().world.instances[ice(&host)];
    let pos = o.position();
    let id = o.local_identity();
    // 判交时从房主保存的队员副本取 STUCK 随机数，固定系统时钟以重放成功命中。
    host.others[0].active.player.runtime.damage.clock = || 0;
    assert!(
        host.others[0]
            .active
            .player
            .runtime
            .teleport(host.world.collision_map(), pos)
    );
    assert!(
        other
            .player
            .runtime
            .teleport(peer.world.collision_map(), pos)
    );
    assert!(o.character_contact(&local.player.runtime).is_none());
    let hp = other.player.runtime.hp.value;
    peer.attack_members(&mut other, &assets.pvf)?;
    assert!(peer.outgoing.is_empty() && other.player.runtime.pending_request().is_none());
    host.attack_members(&mut local, &assets.pvf)?;
    host.collect_objects(&mut local)?;
    let mut hits = 0;
    for msg in transfer(0, std::mem::take(&mut host.outgoing))? {
        assert_ne!(msg.opcode, HP_DAMAGE);
        if msg.opcode == HIT {
            let hit = HitPacket::decode_body(&msg.body)?;
            assert_eq!(hit.attacker, id);
            assert_eq!(Some(hit.target), other.player.runtime.network_identity);
            assert!(!hit.stuck);
            hits += 1;
        }
        assert!(peer.receive(9, msg, &mut other, &assets.pvf)?);
    }
    assert_eq!(hits, 1);
    other.player.apply_state_notification(None)?;
    assert_eq!(other.player.runtime.action.state, CharacterState::Damage);
    assert!(other.player.runtime.physics.axes[2].velocity > 0.);
    assert_eq!(other.player.runtime.hp.value, hp);
    for scene in [&host, &peer] {
        assert!(!scene.world.traps.as_ref().unwrap().world.instances[ice(scene)].device_attack());
    }
    let time = now + 2200;
    other.player.runtime.resources.now_ms = time;
    for (scene, remote) in [(&mut host, false), (&mut peer, true)] {
        scene
            .world
            .advance_traps(&assets.pvf, time, [].into(), remote, None)?;
    }
    assert!(
        peer.world
            .traps
            .as_mut()
            .unwrap()
            .world
            .take_messages()
            .is_empty()
    );
    host.collect_objects(&mut local)?;
    for msg in transfer(0, std::mem::take(&mut host.outgoing))? {
        assert!(peer.receive(9, msg, &mut other, &assets.pvf)?);
    }
    for scene in [&host, &peer] {
        assert!(scene.world.traps.as_ref().unwrap().world.instances[ice(scene)].device_attack());
    }
    Ok(())
}

/// 格拉卡的地图时钟必须允许滚石离开自己的足迹，破坏后立即解除阻挡。
#[test]
fn breakable_rolling_stone() -> Result<()> {
    use dnf_game::particle_scene::{ParticleRandom, Visual};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = super::benchmark_room::setup_monsters(&mut assets, 0, 1, (2, 7))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    // 1011 取下方的滚石，上方的滚石旁还有其他物件。
    for (map, index, row) in [
        (1014, 263, 0),
        (1020, 264, 0),
        (1007, 1018, 0),
        (1011, 262, 1),
        (1013, 1017, 0),
    ] {
        load_object_room(&mut scene, &active, &mut assets, &maps, map)?;
        let world = &mut scene.world;
        world.advance_traps(&assets.pvf, 0, [].into(), false, None)?;
        let traps = world.traps.as_ref().unwrap();
        let stone = traps
            .world
            .instances
            .iter()
            .filter(|o| o.definition.index == index)
            .nth(row)
            .unwrap();
        let id = stone.local_identity();
        let [x, y, _] = stone.position();
        let v = stone.motion.velocity[0];
        world.advance_traps(&assets.pvf, 50, [].into(), false, None)?;
        let traps = world.traps.as_mut().unwrap();
        let stone = traps
            .world
            .instances
            .iter()
            .find(|o| o.local_identity() == id)
            .context("missing stone after movement")?;
        let pos = stone.position();
        match index {
            263 | 1018 => assert!(v < 0. && pos[0] < x),
            // 1020 的两颗相邻滚石正在移动，均处于 PASS ALL。
            264 => assert!(v > 0. && pos[0] > x && stone.device_attack()),
            _ => assert_eq!(pos[0], x),
        }
        let mut foot = active.player.runtime.collision_footprint();
        foot.position = pos;
        assert_eq!(
            world.collision_map().can_place_character(&foot, 0, &[]),
            v != 0.,
            "MAP {map}"
        );
        super::room_fixture_test::place_attack(&assets, &mut active, [pos[0], y])?;
        let traps = world.traps.as_mut().unwrap();
        let mut hits = vec![];
        scene
            .combat
            .battle
            .attack_map_objects(&mut active.player, &mut traps.world, &mut hits)?;
        assert_eq!(hits.iter().filter(|p| p.target == id).count(), 1);
        assert!(
            traps
                .world
                .instances
                .iter()
                .any(|o| o.local_identity() == id && o.dead)
        );
        // 62E570 在击碎位置播放 OBJ 声明的破碎粒子。大小滚石使用不同的碎片 ANI。
        let random = ParticleRandom { clock: || 0, ..Default::default() };
        traps.particles.configure(Default::default(), &random);
        traps.particles.set_effect_rate(2);
        traps.particles.advance(&assets.pvf, &mut traps.world, 50)?;
        let piece = if matches!(index, 1017 | 1018) { "rollingstonepieces0" } else { "rollingstonepiece0" };
        assert!(traps.particles.particles.iter().any(|p| {
            matches!(&p.visual, Visual::Animation(path, _) if path.contains(piece))
        }), "MAP {map}, OBJ {index}");
        world.follow_world([pos[0], y]);
        world.scene_with_objects(&mut assets, &[], |_, _, _| Ok(()))?
            .render(&mut assets, &mut font, &mut Canvas::mobile()?)?;
        world.refresh_map_collision();
        assert!(
            world.collision_map().can_place_character(&foot, 0, &[]),
            "MAP {map}, {pos:?}"
        );
    }
    Ok(())
}

/// 固定镜头对照移除滚石前后的离屏像素，同时核对 ANI 和实际控件锚点。
fn stone_frame(
    scene: &DungeonScene,
    active: &ActiveCharacter,
    assets: &mut Assets,
    font: &mut Font,
    id: [u16; 2],
) -> Result<(i32, usize)> {
    let stone = scene
        .world
        .traps
        .as_ref()
        .unwrap()
        .world
        .instances
        .iter()
        .find(|o| o.local_identity() == id && !o.dead)
        .context("missing live stone")?;
    let expected = scene.world.screen_position(stone.position(), Layer::Normal);
    let mut view = scene.scene(assets, font, active)?;
    let control = view.map_animations.iter().flatten().copied().find(|&c| {
        matches!(view.parameters(c),Ok(dnf_pvf::ui::Parameters::Animation{path}) if path==stone.animation_path())
            && view.state(c).unwrap().position == expected
    }).context("stone not drawn at its world position")?;
    let frame = view.state(control)?.animation.as_ref().unwrap().frame;
    assert_eq!(stone.animation.as_ref().unwrap().frame, Some(frame));
    let mut with = Canvas::mobile()?;
    view.render(assets, font, &mut with)?;
    view.set_alpha(control, 0)?;
    let mut without = Canvas::mobile()?;
    view.render(assets, font, &mut without)?;
    assert!(with.pixels != without.pixels);
    Ok((expected[0], frame))
}

/// 真实地图控制端受击后持续推进，非致命一击必须让出原位置，遇到地图边缘后定格。
#[test]
fn breakable_rolling_stone_animation() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = super::benchmark_room::setup_monsters(&mut assets, 0, 1, (2, 7))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    load_object_room(&mut scene, &active, &mut assets, &maps, 1011)?;
    let mut font = Font::new(assets.font()?)?;
    scene.update_auras(&mut active, &assets.pvf, 0)?;
    let stone = scene
        .world
        .traps
        .as_ref()
        .unwrap()
        .world
        .instances
        .iter()
        .filter(|o| o.definition.index == 262)
        .nth(1)
        .unwrap();
    let id = stone.local_identity();
    let hp = stone.hp.unwrap();
    let start = stone.position();
    let width = stone.width.unwrap()[0];
    let [x, y, _] = start;
    scene.world.follow_world([x, y]);
    let idle = stone_frame(&scene, &active, &mut assets, &mut font, id)?;
    let mut foot = active.player.runtime.collision_footprint();
    foot.position = start;
    assert!(
        !scene
            .world
            .collision_map()
            .can_place_character(&foot, 0, &[])
    );
    active.player.runtime.resources.now_ms = 500;
    scene.update_auras(&mut active, &assets.pvf, 500)?;
    assert_eq!(
        stone_frame(&scene, &active, &mut assets, &mut font, id)?,
        idle
    );
    // 同一把武器仅降低攻击力，保留真实接触、伤害公式和控制端机关更新。
    super::room_fixture_test::place_attack(&assets, &mut active, [x, y])?;
    let atk = &mut active.player.runtime.resources.motions.attack;
    atk.weapon_damage_apply = false;
    atk.damage = 0.;
    atk.absolute_damage = 100;
    let traps = scene.world.traps.as_mut().unwrap();
    scene
        .combat
        .battle
        .attack_map_objects(&mut active.player, &mut traps.world, &mut vec![])?;
    let stone = traps
        .world
        .instances
        .iter()
        .find(|o| o.local_identity() == id)
        .unwrap();
    let speed = stone.motion.velocity[0];
    assert!(stone.hp.unwrap() < hp && stone.hp.unwrap() > 0 && speed > 0.);
    let moving = stone_frame(&scene, &active, &mut assets, &mut font, id)?;
    assert_eq!(moving, (idle.0, 7 - idle.1));
    let mut stopped = None;
    for tick in 1..=150 {
        let now = 500 + tick * 16;
        active.player.runtime.resources.now_ms = now;
        scene.update_auras(&mut active, &assets.pvf, now)?;
        let stone = scene
            .world
            .traps
            .as_ref()
            .unwrap()
            .world
            .instances
            .iter()
            .find(|o| o.local_identity() == id)
            .context("lost rolling stone")?;
        let clock = stone.animation.as_ref().unwrap();
        let v = stone.motion.velocity[0];
        if v == 0. {
            assert!(clock.IsPause() && !stone.device_attack());
            let stop = (stone.position(), clock.frame);
            assert!(stop.0[0] - x > width);
            assert_eq!(*stopped.get_or_insert(stop), stop);
            continue;
        }
        assert!(!clock.IsPause() && stone.device_attack());
        assert_eq!(clock.speed_percent, v.abs());
        if tick == 40 {
            let distance = stone.position()[0] - x;
            eprintln!("MAP 1011: 640ms dx={distance} speed={speed}->{v}");
            assert!(distance > width && v < speed);
            assert!(
                scene
                    .world
                    .collision_map()
                    .can_place_character(&foot, 0, &[])
            );
            let visible = stone_frame(&scene, &active, &mut assets, &mut font, id)?;
            assert_eq!(visible.0 - moving.0, distance);
            assert_ne!(visible.1, moving.1);
        }
    }
    let (end, _) = stopped.context("stone never stopped")?;
    foot.position = end;
    assert!(
        !scene
            .world
            .collision_map()
            .can_place_character(&foot, 0, &[])
    );
    eprintln!("MAP 1011: {start:?} -> {end:?}");
    Ok(())
}

/// 从实际 MAP 的候选组逐组建立封印门。隔离常驻怪物，用同一客户端检查守护者和正式成员的首帧。
#[test]
fn hellparty_room_views() -> Result<()> {
    use dnf_game::dungeon::battle::MonsterDifficulty;
    use dnf_protocol::dungeon::MapCreateInfo;
    use dnf_pvf::town::{
        dungeon::DungeonScript, dungeon_map::SpecialObjectContent, hellparty::HellParty,
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = setup(&mut assets, 0)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let rules = HellParty::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    let mut seen = std::collections::BTreeSet::new();
    for (&id, map) in &maps.maps {
        let Some(gate) = map.map.dungeon.special_passive_objects.first() else {
            continue;
        };
        let Some(rows) = gate.contents.iter().find_map(|c| match c {
            SpecialObjectContent::HellParty(rows) => Some(rows),
            _ => None,
        }) else {
            continue;
        };
        for &[key, _, wave] in rows {
            if !seen.insert(key) {
                continue;
            }
            let group = &rules.groups[&u16::try_from(key)?];
            let room = scene.entry.loading_room()?;
            room.map_index = id;
            room.gates.clear();
            room.collision = dnf_game::world::CNRDMap::load(&assets.pvf, &map.path, &map.map)?;
            room.monster_difficulty = MonsterDifficulty::new(
                &DungeonScript {
                    basis_level: Some(50),
                    ..Default::default()
                },
                0,
            )?;
            room.start.dungeon_flags = group.grade;
            let mut monsters = Vec::new();
            for &(index, apc) in &group.members {
                monsters.push(MapMonster {
                    prefix: wave.try_into()?,
                    list_index: monsters.len().try_into()?,
                    monster_unique_id: 10000 + monsters.len() as u16,
                    monster_index: index,
                    monster_type: if apc { 5 } else { 0 },
                    monster_level: 50,
                    is_box_monster: 1,
                    box_index: 0,
                });
            }
            room.start.info = MapInfo::Create(MapCreateInfo {
                map_index: id,
                monsters,
                items: vec![],
                hell_enabled: 1,
            });
            let label = || format!("MAP {id} group {key}");
            scene.world = MapScene::load_dungeon(&mut assets, &maps, room).with_context(label)?;
            if seen.len() == 1 {
                // 独立建房不经过选角和升级，仍须能解码共享的职业与升级图像。
                for path in [
                    "passiveobject/actionobject/monster/bwanga/animation/crash.ani",
                    "passiveobject/actionobject/breakableobject/animation/totem_areaappear1.ani",
                ] {
                    let clip = assets.animation(path)?;
                    for (image, index) in clip.frames.iter().filter_map(|f| f.image.as_ref()) {
                        assets.sprite(image, *index)?;
                    }
                }
            }
            scene.combat =
                combat::RoomCombat::load(&mut assets, &maps, room, false, 0).with_context(label)?;
            scene
                .combat
                .battle
                .install_control(active.actor_id, None, 0);
            scene.bind_map_contents(&active)?;
            scene
                .world
                .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
            let [x, y, _] = gate.position;
            scene.world.follow_world([x, y]);
            for now in [0, 1, 2, 3] {
                let traps = &mut scene.world.traps.as_mut().context("missing traps")?.world;
                let door = traps
                    .instances
                    .iter_mut()
                    .find(|o| o.definition.index as i32 == gate.index)
                    .context("missing door")?;
                let battle = &mut scene.combat.battle;
                if now == 1 || now == 3 {
                    assert!(!door.damage_boxes().is_empty());
                    door.damage(if now == 1 { door.hp.unwrap() } else { 1 }, true, now)?;
                }
                if now == 2 {
                    assert_eq!(battle.monsters.len(), 4);
                    for m in &mut battle.monsters {
                        m.acknowledged = true;
                    }
                }
                battle
                    .update_map_summons(
                        &assets.pvf,
                        &scene.world.collision_map,
                        &mut active.player,
                        traps,
                        now,
                    )
                    .with_context(label)?;
                assert_eq!(battle.hell_waves.take_start(), now == 3);
                if now == 3 {
                    assert_eq!(
                        battle
                            .monsters
                            .iter()
                            .filter(|m| m.info.prefix != 0)
                            .count()
                            + battle.apcs.len(),
                        group.members.len()
                    );
                    scene
                        .combat
                        .prepare_apc_views(&mut assets)
                        .with_context(label)?;
                }
                if now != 2 {
                    scene
                        .scene(&mut assets, &mut font, &active)
                        .with_context(label)?
                        .render(&mut assets, &mut font, &mut canvas)
                        .with_context(label)?;
                }
            }
        }
    }
    assert_eq!(seen.len(), 71);
    Ok(())
}

/// 以守护者投掷物的真实 OBJ 为入口。双向分别隐藏主体和附层，核对怪物绘制器的像素。
#[test]
fn hellparty_magic_stick_pixels() -> Result<()> {
    use dnf_game::passive_object::ObjectDefinition;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, active) = setup(&mut assets, 0)?;
    let mut font = Font::new(assets.font()?)?;
    let definition = std::sync::Arc::new(ObjectDefinition::load(&assets.pvf, 30504)?);
    let mut reference = Canvas::mobile()?;
    let mut absent = Canvas::mobile()?;
    for right in [false, true] {
        let mob = &mut scene.combat.battle.monsters[0];
        let [owner, uid] = mob.identity();
        let [x, y, _] = mob.position();
        scene.world.follow_world([x, y]);
        mob.objects.instances.clear();
        let id = mob
            .objects
            .create(definition.clone(), [x as f32, y as f32, 60.], right, 0)?;
        let body = format!("mob-{owner}-{uid}-object-{id}");
        let layer = format!("{body}-layer-0");
        let mut visible = [false; 2];
        for time in (0..=1000).step_by(16) {
            let objects = &mut scene.combat.battle.monsters[0].objects;
            objects.advance_on_map(time, [0; 3], true, Some(&scene.world.collision_map))?;
            let mut frame = scene.scene(&mut assets, &mut font, &active)?;
            frame.render(&mut assets, &mut font, &mut reference)?;
            for (i, name) in [&body, &layer].into_iter().enumerate() {
                if visible[i] {
                    continue;
                }
                let Ok(control) = frame.find(name) else {
                    continue;
                };
                frame.set_alpha(control, 0)?;
                frame.render(&mut assets, &mut font, &mut absent)?;
                visible[i] = reference.pixels != absent.pixels;
                frame.set_alpha(control, 255)?;
            }
            if visible == [true; 2] {
                break;
            }
        }
        assert_eq!(visible, [true; 2], "right={right}");
    }
    Ok(())
}

/// 炼狱的封印格是原点，普通请求在收到通知 29 前无法区分普通模式和随机深渊。
#[test]
fn hellparty_random_origin() -> Result<()> {
    use dnf_protocol::dungeon::{
        DungeonInfo, MapCreateInfo, Notification, SelectDungeon, StartMap,
    };
    use dnf_pvf::town::WorldMap;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let assets = Assets::open(&root)?;
    let pvf = &assets.pvf;
    let maps = MapCatalog::load(pvf)?;
    let world = WorldMap::load(pvf, 4)?;
    for enabled in [false, true] {
        let mut entry = DungeonEntry::select(
            pvf,
            &world,
            60,
            SelectDungeon {
                dungeon_index: 23,
                dungeon_difficulty: 0,
                mode: 0,
            },
        )?;
        let (pos, seal) = entry.script().seal(0).context("missing seal")?;
        assert_eq!(pos, [0, 0]);
        let info = DungeonInfo {
            dungeon_index: 23,
            dungeon_difficulty: 0,
            maze_index: 0,
            boss_position: entry.script().mazes[0].boss_map[0].map(|n| n as u8),
            seal_door_position: pos,
        };
        entry.notify(pvf, &maps, &Notification::DungeonInfo(info).frame()?)?;
        let sealed = |instance: &DungeonEntry| {
            instance
                .layout()
                .unwrap()
                .rooms
                .iter()
                .any(|room| room.position == pos && room.maps.contains(&seal))
        };
        assert!(!sealed(&entry));
        let (position, ids) = &entry.layout().unwrap().starts[0];
        let start = StartMap {
            position: *position,
            map_random_seed: 0,
            dungeon_flags: if enabled { 3 } else { 0 },
            info: MapInfo::Create(MapCreateInfo {
                map_index: ids[0],
                monsters: vec![],
                items: vec![],
                hell_enabled: enabled.into(),
            }),
        };
        entry.notify(pvf, &maps, &Notification::StartMap(start).frame()?)?;
        assert_eq!(sealed(&entry), enabled);
    }
    Ok(())
}

/// 挂载真实房间，比较移除召唤阵前后的像素，并逐层核对牛头兵和牛头械王的实例比例。
#[test]
fn vilmark_room_views() -> Result<()> {
    use dnf_protocol::dungeon::MapCreateInfo;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = setup(&mut assets, 0)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    let mut without = Canvas::mobile()?;
    for (id, delay, index, scale) in [
        (5202, 0, 50070, 1.),
        (5202, 2000, 5006, 1.),
        (5203, 6000, 16, 0.4),
        (5206, 0, 17, 1.55),
    ] {
        let placement = maps.maps[&id].map.dungeon.placement(0).unwrap();
        scene.entry.loading_room()?.start.info = MapInfo::Create(MapCreateInfo {
            map_index: id,
            monsters: vec![MapMonster {
                prefix: 0,
                list_index: 0,
                monster_unique_id: 10000,
                monster_index: placement.index.try_into()?,
                monster_level: 52,
                monster_type: if id == 5206 { 3 } else { 0 },
                is_box_monster: 0,
                box_index: 0,
            }],
            items: vec![],
            hell_enabled: 0,
        });
        load_object_room(&mut scene, &active, &mut assets, &maps, id)?;
        scene.combat =
            combat::RoomCombat::load(&mut assets, &maps, scene.entry.loading_room()?, false, 0)?;
        for image in [
            "common/commoneffect/enchant", "monster/lugaru/equipment/heart_mask_1",
            "monster/lugaru/equipment/heart_mask_2", "monster/lugaru/equipment/heart_glow_eyes",
            "monster/tau/firebreath", "monster/tau/metacowmagiccircle", "monster/tau/shield",
        ] {
            assert!(assets.sprite_count(&format!("sprite/{image}.img"))? > 0, "{image}");
        }
        scene
            .combat
            .battle
            .install_control(active.actor_id, None, 0);
        scene.bind_map_contents(&active)?;
        let mut spell = false;
        let mut body = false;
        for now in [0].into_iter().chain((delay + 1..delay + 2000).step_by(32)) {
            scene.world.advance_traps(
                &assets.pvf,
                now,
                [].into(),
                false,
                Some((0, &mut active.player.objects)),
            )?;
            let traps = &mut scene.world.traps.as_mut().unwrap().world;
            let battle = &mut scene.combat.battle;
            battle.update_map_summons(
                &assets.pvf,
                &scene.world.collision_map,
                &mut active.player,
                traps,
                now,
            )?;
            let mob = battle
                .monsters
                .iter()
                .find(|m| m.info.monster_index == index);
            let circle = battle.monster_circles().first();
            if let Some(m) = mob {
                let [x, y, _] = m.position();
                let [owner, uid] = m.identity();
                let n = m.layers().len();
                scene.world.follow_world([x, y]);
                let mut view = scene.scene(&mut assets, &mut font, &active)?;
                view.render(&mut assets, &mut font, &mut canvas)?;
                for i in 0..n {
                    let c = view.find(&format!("mob-{owner}-{uid}-{i}"))?;
                    assert!(
                        (view.players[c.index()].as_ref().unwrap().visual_scale - scale).abs()
                            < 1e-6
                    );
                    view.set_alpha(c, 0)?;
                }
                view.render(&mut assets, &mut font, &mut without)?;
                assert!(canvas.pixels != without.pixels);
                if matches!(index, 5006 | 50070) {
                    // 保留正常外观，单独移除 AD8760 重绘，检查普通脉动、上校残影和共同的预警。
                    assert!(active.player.runtime.teleport(&scene.world.collision_map, [x, y, 0]));
                    // 三只伊凡会同时命中测试角色。保留受击反应，避免角色先死亡而丢失目标。
                    active.player.runtime.attributes.set_base("[hp max]", 1_000_000)?;
                    active.player.runtime.assign_hp(1_000_000, true);
                    // 在 50B6DC 的入场攻击保护期内完成两次条件采样，避免选招打断状态零。
                    let half = now + 1200;
                    let alone = now + 2600;
                    let mut warned = false;
                    let mut chased = false;
                    for t in (now..now+16000).step_by(20) {
                        // 满血接敌需保持常态。降到半血后让 51CF90 自行更新两列。
                        if t == half {
                            let m = scene.combat.battle.monsters.iter_mut()
                                .find(|m| m.identity() == [owner, uid]).unwrap();
                            assert_eq!(m.hp, m.max_hp());
                            m.hp = m.max_hp() / 2;
                        }
                        if index == 5006 && t == alone {
                            // 同轮生成的伊凡和进入视野的上校都算同伴。逐个结算后再观察落单分支。
                            let group = &mut scene.combat.battle.monsters;
                            let current = group.iter().find(|m| m.identity() == [owner,uid]).unwrap();
                            assert!(matches!(current.ai_condition(), Some([0, 1 | 2])),
                                "{:?} {:?}",current.state,current.ai_condition());
                            for ally in group.iter_mut().filter(|m| m.identity() != [owner,uid]) {
                                ally.confirm_death()?;
                            }
                        }
                        if t > now {
                            scene.combat.battle.update(&mut active.player, &scene.world.collision_map, t, &[])?;
                        }
                        let m = scene.combat.battle.monsters.iter()
                            .find(|m| m.identity() == [owner, uid]).unwrap();
                        if t < half || index == 5006 && t < alone {
                            assert!(m.frenzy_color().is_none());
                            assert!(m.ivan_overlay(true).is_none_or(|(_, rgba)| rgba[3] < 150));
                        }
                        let front = index == 5006 || t != now;
                        let Some((_, color)) = m.ivan_overlay(front) else { continue };
                        let tint = m.frenzy_color();
                        if t != now && (color[3] != 150 || warned && tint.is_none()) { continue; }
                        let [mx,my,_] = m.position();
                        let layer = m.body_layer();
                        scene.world.follow_world([mx, my]);
                        let mut view = scene.scene(&mut assets, &mut font, &active)?;
                        view.render(&mut assets, &mut font, &mut canvas)?;
                        let c = view.find(&format!("mob-{owner}-{uid}-{layer}"))?;
                        assert_eq!(view.states[c.index()].animation_overlay, tint.map(|rgba|(2,rgba)));
                        for i in 0..n {
                            let overlay = view.find(&format!("mob-ivan-{owner}-{uid}-{front}-{i}"))?;
                            assert_eq!(view.states[overlay.index()].animation_color,Some(color));
                            view.set_alpha(overlay,0)?;
                        }
                        view.render(&mut assets, &mut font, &mut without)?;
                        assert!(canvas.pixels != without.pixels, "伊凡整身预警 {t}");
                        if tint.is_some() {
                            view.states[c.index()].animation_overlay = None;
                            view.render(&mut assets, &mut font, &mut canvas)?;
                            assert!(canvas.pixels != without.pixels, "伊凡主体预警 {t}");
                            chased = true;
                            break;
                        }
                        warned |= color[3] == 150;
                    }
                    assert!(warned && chased, "MOB {index} 预警 {warned} 追击 {chased} {:?} {:?}",
                        active.player.runtime.position(),scene.combat.battle.monsters.iter().map(|m|
                            (m.identity(),m.position(),m.hp,m.ai_condition())).collect::<Vec<_>>());
                }
                if scale != 1. {
                    // 把同一体型预乘到原 ANI 帧，逐像素对比实例缩放的主体、装备与霸体。
                    for right in [true, false] {
                        let m = scene.combat.battle.monsters.iter_mut()
                            .find(|m| m.info.monster_index == index).unwrap();
                        m.right = right;
                        m.armor = Some(dnf_game::character::action_effects::ArmorFrame {
                            scale_delta: 0., color: [255, 0, 0], hit_offset: None,
                        });
                        let mut view = scene.scene(&mut assets, &mut font, &active)?;
                        view.render(&mut assets, &mut font, &mut canvas)?;
                        for i in 0..n {
                            let c = view.find(&format!("mob-{owner}-{uid}-{i}"))?;
                            let player = view.players[c.index()].as_mut().unwrap();
                            for frame in &mut std::sync::Arc::make_mut(&mut player.clip).frames {
                                frame.scale = frame.scale.map(|axis| axis * player.visual_scale);
                            }
                            player.visual_scale = 1.;
                        }
                        view.render(&mut assets, &mut font, &mut without)?;
                        assert!(canvas.pixels == without.pixels, "MOB {index} right={right}");
                        view.actor_effects.clear();
                        view.render(&mut assets, &mut font, &mut without)?;
                        assert!(canvas.pixels != without.pixels, "MOB {index} missing armor");
                    }
                }
                body = true;
            } else if !spell && let Some(c) = circle {
                assert_eq!(c.layers.len(), 3);
                let [x, y, _] = c.position;
                scene.world.follow_world([x, y]);
                let mut view = scene.scene(&mut assets, &mut font, &active)?;
                view.render(&mut assets, &mut font, &mut canvas)?;
                for n in 0..3 {
                    if let Ok(c) = view.find(&format!("monster-circle-0-{n}")) {
                        view.set_alpha(c, 0)?;
                    }
                }
                view.render(&mut assets, &mut font, &mut without)?;
                spell = canvas.pixels != without.pixels;
            } else {
                continue;
            }
            if let Some(dir) = std::env::var_os("VILMARK_FRAMES") {
                canvas.save(&std::path::PathBuf::from(dir).join(format!("{id}-{now}.png")))?;
            }
            if body {
                break;
            }
        }
        assert_eq!((spell, body), (delay > 0, true), "MAP {id}");
    }
    Ok(())
}

/// 4405 的特殊摆放必须通过真实武器框，五次抛出各自运动的头骨，最后一次才发散碎片。
#[test]
fn underfoot_skeleton_pile_contact() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = setup(&mut assets, 0)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    load_object_room(&mut scene, &active, &mut assets, &maps, 4405)?;
    scene
        .world
        .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
    let pile = scene
        .world
        .traps
        .as_ref()
        .unwrap()
        .world
        .instances
        .iter()
        .find(|o| o.definition.index == 818)
        .context("4405 skeleton pile")?;
    let [x, y, z] = pile.position();
    let id = pile.local_identity();
    scene.world.follow_world([x, y]);
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    super::room_fixture_test::place_attack(&assets, &mut active, [x, y])?;
    let mut now = active.player.runtime.resources.now_ms;
    for n in 1..=6 {
        active
            .player
            .runtime
            .resources
            .motions
            .hit_history
            .reset_for_attack();
        let traps = scene.world.traps.as_mut().unwrap();
        let mut hits = vec![];
        scene
            .combat
            .battle
            .attack_map_objects(&mut active.player, &mut traps.world, &mut hits)?;
        assert_eq!(hits.iter().filter(|p| p.target == id).count(), 1, "hit {n}");
        scene.world.advance_traps(
            &assets.pvf,
            now,
            [].into(),
            false,
            Some((0, &mut active.player.objects)),
        )?;
        active.player.advance_particles(&assets.pvf)?;
        let skulls = active
            .player
            .objects
            .instances
            .iter()
            .filter(|o| o.definition.index == 30095)
            .collect::<Vec<_>>();
        assert_eq!(skulls.len(), n.min(5));
        if n <= 5 {
            assert_eq!(skulls.last().unwrap().position(), [x, y + 4, z + 40]);
            assert!(skulls.last().unwrap().device_attack());
        }
        let pile = scene
            .world
            .traps
            .as_ref()
            .unwrap()
            .world
            .instances
            .iter()
            .find(|o| o.local_identity() == id && !o.dead);
        assert_eq!(pile.is_some(), n < 6);
        if let Some(p) = pile {
            assert_eq!(p.attached.is_empty(), n == 5);
        }
        if n == 1 {
            // 保留 103 × 51 的真实骨堆足迹。首步结束时头骨仍在足迹内，不能先拆掉再测飞行。
            now += 40;
            active.player.runtime.resources.now_ms = now;
            active.player.objects.advance_on_map(
                now,
                [x, y, 0],
                true,
                Some(scene.world.collision_map()),
            )?;
            let skull = active
                .player
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == 30095 && !o.dead)
                .context("head blocked by its own pile")?;
            assert!(
                skull.position()[0] > x
                    && skull.position()[0] < x + 51
                    && skull.position()[2] > z + 40
            );
            scene.scene(&mut assets, &mut font, &active)?.render(
                &mut assets,
                &mut font,
                &mut canvas,
            )?;
            let mut base = Canvas::mobile()?;
            let moving = std::mem::take(&mut active.player.objects.instances);
            scene.scene(&mut assets, &mut font, &active)?.render(
                &mut assets,
                &mut font,
                &mut base,
            )?;
            assert!(canvas.pixels != base.pixels, "missing thrown head");
            active.player.objects.instances = moving;
        }
    }
    active.player.objects.advance(now + 80, [x, y, 0], true)?;
    scene.world.advance_traps(
        &assets.pvf,
        now + 80,
        [].into(),
        false,
        Some((0, &mut active.player.objects)),
    )?;
    assert!(
        active
            .player
            .objects
            .instances
            .iter()
            .any(|o| o.definition.index == 30095 && o.position()[0] > x)
    );
    scene
        .scene(&mut assets, &mut font, &active)?
        .render(&mut assets, &mut font, &mut canvas)?;
    let parts = std::mem::take(&mut scene.world.traps.as_mut().unwrap().particles.particles);
    assert!(!parts.is_empty(), "missing skeleton pile PTL");
    let mut base = Canvas::mobile()?;
    scene
        .scene(&mut assets, &mut font, &active)?
        .render(&mut assets, &mut font, &mut base)?;
    assert!(canvas.pixels != base.pixels, "missing rendered scatter");
    // 飞行中的骨头命中后移出活动表，独立的 SkullSub 仍须画完。
    let i = active
        .player
        .objects
        .instances
        .iter()
        .position(|o| o.definition.index == 30095)
        .unwrap();
    let mut head = active.player.objects.instances.remove(i);
    let [sx, sy, _] = head.position();
    let r = &mut active.player.runtime;
    r.attributes.set_base("[hp max]", 1000000)?;
    r.assign_hp(1000000, true);
    r.attributes.set_base("[stuck resistance]", -100000)?;
    r.physics.axes[0].position = sx as f32;
    r.physics.axes[1].position = sy as f32;
    r.resources.now_ms = now + 80;
    assert!(head.character_contact(r).is_some());
    scene.attack_devices_objects(
        &mut active.player,
        std::slice::from_mut(&mut head),
        &active.rules,
    )?;
    assert!(head.dead && active.player.runtime.hp.value < 1000000);
    active.player.objects.instances.push(head);
    active.player.objects.advance(now + 100, [x, y, 0], true)?;
    let effects = &active.player.objects.effects;
    let i = effects
        .iter()
        .position(|e| e.path.ends_with("/skullsub.ani"))
        .context("missing SkullSub")?;
    scene
        .scene(&mut assets, &mut font, &active)?
        .render(&mut assets, &mut font, &mut canvas)?;
    active.player.objects.effects.remove(i);
    scene
        .scene(&mut assets, &mut font, &active)?
        .render(&mut assets, &mut font, &mut base)?;
    assert!(canvas.pixels != base.pixels, "missing SkullSub pixels");
    Ok(())
}

/// 51D914 由队员拾取房主所属的精灵，覆盖怪物和玩家物件表，重复 13 不得再次授奖。
#[test]
fn breakable_fairy_party() -> Result<()> {
    use super::equipment::tests::{party_room, transfer};
    use dnf_game::{character::active_status::ActiveStatus, passive_object::ObjectDefinition};
    use dnf_protocol::peer::{DESTROY_OBJECT, HIT, HitPacket, ObjectMessage, passive_network};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for (monster, index, group) in [(true, 2510, true), (false, 2500, false)] {
        let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
        let (mut peer, mut other) = party_room(&mut assets, 10, 0)?;
        let now = other.player.runtime.resources.now_ms;
        let pos = other.player.runtime.position();
        let id = [passive_network(0), 77];
        let definition = std::sync::Arc::new(ObjectDefinition::load(&assets.pvf, index)?);
        for (scene, remote) in [(&mut host, false), (&mut peer, true)] {
            let world = if monster {
                &mut scene.combat.battle.monsters[0].objects
            } else if remote {
                &mut scene.others[0].active.player.objects
            } else {
                &mut local.player.objects
            };
            world.install_map_control([].into(), remote);
            world.create_stationary(definition.clone(), pos, true, 0, now, (id[0], Some(id[1])))?;
            scene.outgoing.clear();
        }
        peer.attack_members(&mut other, &assets.pvf)?;
        assert!(other.player.runtime.has_active_status(ActiveStatus::Bless));
        let packets = transfer(1, std::mem::take(&mut peer.outgoing))?;
        assert!(!packets.iter().any(|m| m.opcode == DESTROY_OBJECT));
        let msg = packets
            .iter()
            .find(|m| m.opcode == HIT)
            .context("missing fairy contact")?;
        let mut p = HitPacket::decode_body(&msg.body)?;
        assert_eq!(p.attacker, id);
        assert_eq!(Some(p.target), other.player.runtime.network_identity);
        let mut forged = p.clone();
        forged.target = local.player.runtime.network_identity.unwrap();
        assert!(!host.receive(
            10,
            ObjectMessage::Hit(forged).message()?,
            &mut local,
            &assets.pvf
        )?);
        assert!(!local.player.runtime.has_active_status(ActiveStatus::Bless));
        // 944736 不因 STUCK 略过精灵回调。
        p.stuck = true;
        assert!(host.receive(
            10,
            ObjectMessage::Hit(p).message()?,
            &mut local,
            &assets.pvf
        )?);
        assert!(
            host.others[0]
                .active
                .player
                .runtime
                .has_active_status(ActiveStatus::Bless)
        );
        assert_eq!(
            local.player.runtime.has_active_status(ActiveStatus::Bless),
            group
        );
        assert!(!host.receive(10, msg.clone(), &mut local, &assets.pvf)?);
        let source = if monster {
            &mut host.combat.battle.monsters[0].objects
        } else {
            &mut local.player.objects
        };
        assert_eq!(
            source
                .take_messages()
                .iter()
                .filter(|m| m.opcode == DESTROY_OBJECT)
                .count(),
            1
        );
        peer.attack_members(&mut other, &assets.pvf)?;
        assert!(!peer.outgoing.iter().any(|m| m.opcode == HIT));
    }
    Ok(())
}

/// 将同一张图仅撤去 cover 层再绘制，验证透明度和世界坐标实际到达最终像素。
fn chandelier_frame(
    room: &DungeonScene,
    active: &ActiveCharacter,
    assets: &mut Assets,
    font: &mut Font,
    map: u16,
    stage: &str,
    alpha: u8,
) -> Result<()> {
    let mut view = room.scene(assets, font, active)?;
    let lamps = room
        .world
        .traps
        .as_ref()
        .unwrap()
        .world
        .instances
        .iter()
        .filter_map(|o| o.map_cover().map(|(cover, a)| (o, cover, a)));
    let mut ids = vec![];
    for (o, cover, actual) in lamps {
        assert_eq!(actual, alpha, "MAP {map} {stage}");
        let expected = room.world.screen_position(o.position(), Layer::Cover);
        let id = view.map_animations.iter().flatten().copied().find(|&c| {
            matches!(view.parameters(c), Ok(dnf_pvf::ui::Parameters::Animation { path }) if path == &cover.path)
                && view.state(c).unwrap().position == expected
        }).context("missing cover at parent position")?;
        assert_eq!(view.state(id)?.animation_alpha, Some(alpha));
        ids.push(id);
    }
    assert_eq!(ids.len(), if map == 2203 { 6 } else { 7 });
    let mut with = Canvas::mobile()?;
    view.render(assets, font, &mut with)?;
    if let Some(dir) = std::env::var_os("DNF_CHANDELIER_FRAMES") {
        let path = std::path::PathBuf::from(dir).join(format!("{map}-{stage}.png"));
        if path.exists() {
            std::fs::remove_file(&path)?;
        }
        with.save(&path)?;
    }
    for id in ids {
        view.set_alpha(id, 0)?;
    }
    let mut without = Canvas::mobile()?;
    view.render(assets, font, &mut without)?;
    let changed = with
        .pixels
        .iter()
        .zip(&without.pixels)
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(changed > 0, alpha > 0, "MAP {map} {stage}");
    Ok(())
}

/// 黑暗玄廊和城主宫殿使用同一开关。三次实际命中放下灯，十次再升起，换房重读高度。
#[test]
fn chandelier_room_switch() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) =
        super::benchmark_room::setup_monsters(&mut assets, 0, 1, (3, 14))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    for (map, initial) in [(2203, 170), (2402, 96)] {
        load_object_room(&mut scene, &active, &mut assets, &maps, map)?;
        scene
            .world
            .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
        let world = &mut scene.world.traps.as_mut().unwrap().world;
        let i = world
            .instances
            .iter()
            .position(|o| o.definition.index == 889)
            .unwrap();
        let [x, y, _] = world.instances[i].position();
        let id = world.instances[i].local_identity();
        let left = world.instances[i].animation_path().to_owned();
        scene.combat.battle.sync_chandeliers(world, 0)?;
        scene.world.follow_world([x, y]);
        super::room_fixture_test::place_attack(&assets, &mut active, [x, y])?;
        chandelier_frame(
            &scene,
            &active,
            &mut assets,
            &mut font,
            map,
            "start",
            initial,
        )?;
        let mut now = 0;
        for (count, stage, expected) in [(3, "down", 0), (10, "up", 170)] {
            let world = &mut scene.world.traps.as_mut().unwrap().world;
            let before = world.instances[i].animation_path().to_owned();
            for n in 1..=count {
                super::room_fixture_test::place_attack(&assets, &mut active, [x, y])?;
                let mut hits = vec![];
                scene
                    .combat
                    .battle
                    .attack_map_objects(&mut active.player, world, &mut hits)?;
                assert!(hits.iter().any(|h| h.target == id), "MAP {map} {stage} {n}");
                assert_eq!(world.instances[i].animation_path() != before, n == count);
                scene.combat.battle.sync_chandeliers(world, now)?;
            }
            assert_eq!(world.instances[i].animation_path() == left, expected == 170);
            for step in 1..=35 {
                now += 20;
                scene.world.advance_traps(
                    &assets.pvf,
                    now,
                    [].into(),
                    false,
                    Some((0, &mut active.player.objects)),
                )?;
                if step == 20 {
                    // 升降途中取公共物理轴的整数高度，逐盏检查原始透明度和实际画面。
                    let z = scene
                        .world
                        .traps
                        .as_ref()
                        .unwrap()
                        .world
                        .instances
                        .iter()
                        .find(|o| o.map_cover().is_some())
                        .unwrap()
                        .position()[2];
                    let alpha = ((z - 150) * 255 / 450) as u8;
                    assert!(alpha > 0 && alpha < if expected == 0 { initial } else { expected });
                    chandelier_frame(
                        &scene,
                        &active,
                        &mut assets,
                        &mut font,
                        map,
                        &format!("{stage}-moving"),
                        alpha,
                    )?;
                }
            }
            chandelier_frame(
                &scene,
                &active,
                &mut assets,
                &mut font,
                map,
                stage,
                expected,
            )?;
        }
    }
    Ok(())
}
