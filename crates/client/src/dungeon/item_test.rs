//! 以真实注册表、洛兰房间和物品控制端验证所有未过期的召唤模板。
use super::*;
use dnf_game::character::item_cool_time::StackableCoolTimes;
use dnf_protocol::dungeon::Notification;

/// 逐件安装，按原时钟推进召唤阵，验证战斗对象、NPC 显示和到期时间。
#[test]
#[ignore]
fn consumable_summons() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut actor) = meteor_test::setup(&mut assets, 0)?;
    let mut font = crate::font::Font::new(assets.font()?)?;
    let mut canvas = crate::canvas::Canvas::new(640, 480)?;
    let pvf = &assets.pvf;
    scene.await_finish()?;
    scene.confirm(
        &assets,
        &MapCatalog::load(pvf)?,
        &Notification::FinishLoading.frame()?,
        0,
    )?;
    let mut counts = [0usize; 4];
    let mut ids = Vec::new();
    for (&id, stk) in &actor.catalog.1.stackables {
        let Some(c) = stk.consumable.as_ref() else {
            continue;
        };
        if c.stats.is_some() || c.enchant.is_some() {
            continue;
        }
        let kind = if c.npc.is_some() {
            2
        } else if c.experience.is_some() {
            3
        } else {
            usize::from(c.summon.unwrap().apc)
        };
        counts[kind] += 1;
        if stk.usable_in_dungeon(id, 60, dnf_game::inventory::unix_seconds()) {
            ids.push(id);
        }
    }
    assert_eq!(counts, [25, 31, 1, 16]);
    assert_eq!(ids.len(), 59);
    let mut errors = Vec::new();
    let mut times = StackableCoolTimes::default();
    for id in ids {
        let run = (|| -> Result<()> {
            let pvf = &assets.pvf;
            scene.used_stackable(&mut actor, pvf, id, 0, &mut times)?;
            let c = actor.catalog.1.stackables[&id].consumable.as_ref().unwrap();
            if let Some(s) = c.summon {
                let count = scene.combat.battle.apcs.len();
                scene.update_auras(&mut actor, pvf, 0)?;
                scene.update_auras(&mut actor, pvf, 1500)?;
                ensure!(
                    scene
                        .summons
                        .0
                        .iter()
                        .any(|m| m.index == s.index && m.in_battle),
                    "no battle object"
                );
                if s.apc {
                    ensure!(
                        scene.combat.battle.apcs.len() == count + 1,
                        "APC not installed"
                    );
                    // 真实战斗在画面生成前装载 2E 的角色层，不能让缺失的外观令离屏测试跳过主体。
                    scene.combat.prepare_apc_views(&mut assets)?;
                    ensure!(
                        !scene.combat.apc_views[count].character.name.is_empty(),
                        "empty APC name"
                    );
                }
            } else if c.npc.is_some() {
                let npc = scene.npcs.last_mut().context("NPC not installed")?;
                npc.advance(1000)?;
                ensure!(npc.end == 300000, "wrong NPC end time");
            } else if let Some(e) = c.experience {
                let mut ui = crate::game_ui::GameUi::default();
                ui.item_effects.insert(id, e.duration_ms);
                scene.status_hud.experience = ui.experience_percent(&mut assets)?;
                ensure!(scene.status_hud.experience == Some(100), "wrong rate");
            }
            let mut draw = scene.scene(&mut assets, &mut font, &actor)?;
            for a in &scene.combat.battle.apcs {
                let prefix = format!("apc-{}", a.identity()[1]);
                for field in ["name", "level", "gauge-0", "gauge-1", "gauge-2", "gauge-3"] {
                    draw.find(&format!("{prefix}-{field}"))?;
                }
            }
            draw.render(&mut assets, &mut font, &mut canvas)?;
            if !scene.combat.battle.apcs.is_empty()
                && let Some(path) = std::env::var_os("DNF_APC_OUTPUT")
            {
                canvas.save(&std::path::Path::new(&path).join(format!("item-{id}.png")))?;
            }
            if !scene.npcs.is_empty() {
                scene.advance_npcs(299999)?;
                assert_eq!(scene.npcs.len(), 1);
                scene.advance_npcs(300000)?;
                assert!(scene.npcs.is_empty());
            }
            Ok(())
        })();
        if let Err(e) = run {
            errors.push(format!("{id}: {e:#}"));
        }
        scene.summons = Default::default();
        scene.combat.battle.apcs.clear();
        scene.combat.apc_views.clear();
        scene.npcs.clear();
        scene.status_hud = Default::default();
    }
    assert!(errors.is_empty(), "{errors:#?}");
    Ok(())
}

/// 在白色废墟找出角色能站立、前方却被阻挡的位置，经过真实物品安装检查 APC 能迈出第一步。
#[test]
#[ignore]
fn consumable_summons_blocked() -> Result<()> {
    use dnf_game::{character::movement::MovementDirection, world::CNRDMap};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut actor) = meteor_test::setup(&mut assets, 0)?;
    scene.entry.release_loading()?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut owner = actor.player.runtime.collision_footprint();
    let mut checked = 0;
    for entry in maps
        .maps
        .values()
        .filter(|e| e.map.dungeon.dungeons.contains(&43))
    {
        let map = CNRDMap::load(&assets.pvf, &entry.path, &entry.map)?;
        for (facing, dx) in [
            (MovementDirection::Right, 75),
            (MovementDirection::Left, -75),
        ] {
            let mut positions = (0..map.rows() as i32 * 12).step_by(6).flat_map(|y| {
                (75..map.columns() as i32 * 16 - 75)
                    .step_by(6)
                    .map(move |x| [x, y])
            });
            let Some([x, y]) = positions.find(|&[x, y]| {
                owner.position = [x, y, 0];
                if !map.can_place_character(&owner, 0, &[]) {
                    return false;
                }
                owner.position[0] += dx;
                !map.can_place_character(&owner, 0, &[])
            }) else {
                continue;
            };
            scene.world.collision_map = map.clone();
            actor.player.runtime.physics.axes[0].position = x as f32;
            actor.player.runtime.physics.axes[1].position = y as f32;
            actor.player.runtime.resources.facing = facing;
            scene.used_stackable(&mut actor, &assets.pvf, 2600029, 0, &mut Default::default())?;
            scene.update_auras(&mut actor, &assets.pvf, 0)?;
            let a = scene.combat.battle.apcs.last().context("missing APC")?;
            let r = &a.player.runtime;
            let mut foot = r.collision_footprint();
            let msg = scene
                .outgoing
                .iter()
                .rev()
                .find(|p| p.opcode == dnf_protocol::peer::CREATE_APC)
                .context("missing 2Eh")?;
            let raw = dnf_protocol::peer::SummonActorPacket::decode(msg.opcode, &msg.body)?
                .position
                .map(i32::from);
            assert_eq!(raw, [x + dx, y, 0]);
            foot.position = raw;
            if map.can_place_character(&foot, r.floating_height, &[]) {
                assert_eq!(r.position(), raw);
                continue;
            }
            foot.position = r.position();
            assert_eq!(scene.summons.0.last().unwrap().position, foot.position);
            assert!(
                map.can_place_character(&foot, r.floating_height, &[]),
                "{} {raw:?} {foot:?}",
                entry.path
            );
            let [u, v, z] = foot.position;
            assert!(
                [[u - 1, v, z], [u + 1, v, z], [u, v - 1, z], [u, v + 1, z]]
                    .into_iter()
                    .any(|p| {
                        foot.position = p;
                        map.can_place_character(&foot, r.floating_height, &[])
                    })
            );
            eprintln!("{} {raw:?} -> {:?}", entry.path, r.position());
            checked += 1;
        }
        if checked >= 2 {
            break;
        }
    }
    assert!(checked >= 2);
    Ok(())
}

/// 两个人偶经过新房和旧房，校验实际绘制、原创建时钟、死亡筛选和身份。
#[test]
#[ignore]
fn consumable_summons_rooms() -> Result<()> {
    use dnf_protocol::dungeon::{MapCreateInfo, MapInfo, StartMap};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = crate::font::Font::new(assets.font()?)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let (mut scene, mut actor) = meteor_test::setup(&mut assets, 0)?;
    let first = scene.combat.position;
    let next = scene
        .entry
        .layout()
        .unwrap()
        .rooms
        .iter()
        .find(|r| r.exits.contains(&first))
        .unwrap();
    let second = next.position;
    let new = MapInfo::Create(MapCreateInfo {
        map_index: next.maps[0],
        monsters: vec![],
        items: vec![],
        hell_enabled: 0,
    });
    scene.entry.release_loading()?;
    let mut times = StackableCoolTimes::default();
    for index in [2600029, 2600034, 1145] {
        scene.used_stackable(&mut actor, &assets.pvf, index, 0, &mut times)?;
    }
    scene.update_auras(&mut actor, &assets.pvf, 0)?;
    scene.update_auras(&mut actor, &assets.pvf, 1500)?;
    scene.combat.prepare_apc_views(&mut assets)?;
    assert_eq!(scene.combat.battle.apcs.len(), 3);
    let a = &mut scene.combat.battle.apcs[0];
    let id = a.identity();
    let hp = a.player.runtime.hp.value / 2;
    let mp = a.player.usage.mp.value / 3;
    a.player.runtime.hp.value = hp;
    a.player.usage.mp.value = mp;
    let master = a.master;
    let mut data = Default::default();
    scene.outgoing.clear();
    for (position, info, now, count) in [(second, new, 2000, 3), (first, MapInfo::Reuse, 63000, 1)]
    {
        scene.change_room(
            &mut assets,
            &maps,
            &Notification::StartMap(StartMap {
                position,
                map_random_seed: now as u32,
                dungeon_flags: 0,
                info,
            })
            .frame()?,
            &mut actor,
            &mut data,
            now,
        )?;
        scene.entry.release_loading()?;
        scene.update_auras(&mut actor, &assets.pvf, now)?;
        assert_eq!(scene.combat.battle.apcs.len(), count);
        assert_eq!(scene.summons.0.len(), count);
        assert_eq!(scene.combat.apc_views.len(), count);
        if count == 1 {
            assert_eq!(
                scene
                    .outgoing
                    .iter()
                    .filter_map(|p| p.destroyed_apc())
                    .count(),
                2
            );
        }
        assert!(
            !scene
                .outgoing
                .iter()
                .any(|p| p.opcode == dnf_protocol::peer::CREATE_APC)
        );
        let a = &scene.combat.battle.apcs[0];
        let r = &a.player.runtime;
        assert_eq!(
            (a.identity(), a.master, r.hp.value, a.player.usage.mp.value),
            (id, master, hp, mp)
        );
        assert_eq!(r.network_identity, Some(id));
        assert_eq!(a.player.skill_environment.network_identity, Some(id));
        assert_eq!(r.resources.statuses.room_seed, now as u32);
        assert_eq!(scene.summons.0[0].position, r.position());
        assert_eq!(scene.summons.0[0].network, Some(id));
        let mut draw = scene.scene(&mut assets, &mut font, &actor)?;
        let prefix = format!("apc-{}", id[1]);
        let name = draw.find(&format!("{prefix}-name"))?;
        assert!(
            !draw
                .state(name)?
                .text
                .as_deref()
                .unwrap_or_default()
                .is_empty()
        );
        let [x, y] = scene.world.screen_position(r.position(), Layer::Normal);
        for (frame, offset, value, key) in [(1, 22, hp, "[hp max]"), (3, 18, mp, "[mp max]")] {
            let fill = draw.find(&format!("{prefix}-gauge-{frame}"))?;
            assert_eq!(draw.state(fill)?.position, [x - 35, y - r.height - offset]);
            assert_eq!(
                draw.visual_clips[&fill.index()][2],
                1 + 69 * value / r.attributes.integer(key)?
            );
        }
        let mut canvas = crate::canvas::Canvas::new(640, 480)?;
        draw.render(&mut assets, &mut font, &mut canvas)?;
        if let Some(path) = std::env::var_os("DNF_APC_OUTPUT") {
            canvas.save(&std::path::Path::new(&path).join(format!("apc-{now}.png")))?;
        }
        if count == 3 {
            scene.combat.battle.apcs[1]
                .player
                .runtime
                .assign_hp(0, false);
        }
    }
    // 到期仍从首次 2E 计时，不能在过门时重新取得 15 分钟。
    scene.update_auras(&mut actor, &assets.pvf, 901500)?;
    assert!(scene.combat.battle.apcs[0].unsummoning());
    scene.update_auras(&mut actor, &assets.pvf, 905000)?;
    assert!(scene.combat.battle.apcs.is_empty());
    assert!(
        scene
            .outgoing
            .iter()
            .any(|p| p.destroyed_apc() == Some(id[1]))
    );
    Ok(())
}

/// 5509EA 在 FFFE 处绕回，不能与角色、静态 APC 或先移交的随行 APC 重号。
#[test]
#[ignore]
fn consumable_summons_ids() -> Result<()> {
    use std::collections::BTreeMap;
    let ids = dnf_game::dungeon::battle::Battle::apc_room_ids(
        [Some(9), Some(10), None, None],
        [65534, 8].into_iter(),
        &BTreeMap::from([(65534, 9), (0, 10), (8, 9), (12, 7)]),
    )?;
    assert_eq!(ids, BTreeMap::from([(65534, 0), (0, 1), (8, 11)]));
    Ok(())
}

/// 从物品使用结果走到武器层，逐像素比较两个朝向的持续帧和到期帧。
#[test]
#[ignore]
fn consumable_weapon_pixels() -> Result<()> {
    use dnf_game::{attack::AttackInfo, character::movement::MovementDirection};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = crate::font::Font::new(assets.font()?)?;
    let mut times = StackableCoolTimes::default();
    let (mut scene, mut actor) = meteor_test::setup(&mut assets, 0)?;
    scene.await_finish()?;
    scene.confirm(
        &assets,
        &MapCatalog::load(&assets.pvf)?,
        &Notification::FinishLoading.frame()?,
        0,
    )?;
    let resistance = actor
        .player
        .runtime
        .attributes
        .integer("[dark resistance]")?;
    let mut render =
        |scene: &DungeonScene, actor: &ActiveCharacter, assets: &mut Assets| -> Result<_> {
            let mut canvas = crate::canvas::Canvas::new(640, 480)?;
            scene
                .scene(assets, &mut font, actor)?
                .render(assets, &mut font, &mut canvas)?;
            Ok(canvas.pixels)
        };
    for facing in [MovementDirection::Right, MovementDirection::Left] {
        actor.player.runtime.resources.facing = facing;
        let original = render(&scene, &actor, &mut assets)?;
        for (item, element, ms) in [
            (1017, Some(0), 60000),
            (1018, Some(1), 60000),
            (1082, Some(2), 60000),
            (1091, None, 30000),
        ] {
            actor.player.runtime.resources.now_ms = 0;
            scene.used_stackable(&mut actor, &assets.pvf, item, 0, &mut times)?;
            let effect = *actor
                .player
                .runtime
                .resources
                .enchantments
                .last()
                .context("missing enchant")?;
            assert!(effect.color(0).is_none());
            assert_eq!(
                actor
                    .player
                    .runtime
                    .attributes
                    .integer("[dark resistance]")?,
                resistance + if item == 1082 { 10 } else { 0 }
            );
            let mut atk = AttackInfo::default();
            effect.install(&mut atk, 250);
            assert!(atk.elemental_properties.is_empty());
            atk.weapon_damage_apply = true;
            effect.install(&mut atk, 250);
            assert_eq!(atk.elemental_properties.len(), 1);
            if let Some(element) = element {
                assert!(atk.elemental_properties.contains(&element));
            }
            actor.player.runtime.resources.now_ms = 250;
            let changed = render(&scene, &actor, &mut assets)?;
            assert!(original != changed, "weapon pixels {item}");
            assert!(effect.color(ms - 1).is_some() && effect.color(ms).is_none());
            actor.player.runtime.resources.advance_enchantments(ms);
            actor
                .projection
                .expire_stats(&mut actor.player.runtime.attributes, ms)?;
            assert!(actor.player.runtime.resources.enchantments.is_empty());
            assert!(original == render(&scene, &actor, &mut assets)?);
        }
    }
    scene.used_stackable(&mut actor, &assets.pvf, 1025, 0, &mut times)?;
    let blast = actor
        .player
        .objects
        .instances
        .last()
        .context("missing blast")?;
    assert_eq!(blast.definition.index, 48001);
    assert_eq!(blast.position(), actor.player.runtime.position());
    assert!(times.cooling(1025, actor.catalog.1.stackables[&1025].cool_time, 9999));
    Ok(())
}

/// 核对所有脚本声明、同一药剂续期、不同药剂叠加、最大值和脱离场景后的投影。
#[test]
#[ignore]
fn consumable_item_stats() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut actor) = meteor_test::setup(&mut assets, 0)?;
    let pvf = &assets.pvf;
    let mut times = StackableCoolTimes::default();
    let mut count = 0;
    let mut available = 0;
    let tsv = std::fs::read_to_string(root.join("../docs/pvf-script/items/consumables.tsv"))?;
    for line in tsv.lines().filter(|row| row.contains("[stat change]")) {
        let id: u32 = line.split_once('\t').unwrap().0.parse()?;
        let s = &actor.catalog.1.stackables[&id];
        assert!(
            s.consumable.as_ref().is_some_and(|c| c.stats.is_some()),
            "{id}"
        );
        count += 1;
        if s.usable_in_dungeon(id, 60, dnf_game::inventory::unix_seconds()) {
            available += 1;
        }
    }
    assert_eq!((count, available), (94, 85));
    let value = |a: &ActiveCharacter, key: &str| a.player.runtime.attributes.integer(key);
    let base = value(&actor, "[fire resistance]")?;
    let light = value(&actor, "[light resistance]")?;
    scene.used_stackable(&mut actor, pvf, 1020, 0, &mut times)?;
    scene.used_stackable(&mut actor, pvf, 1024, 10000, &mut times)?;
    assert_eq!(value(&actor, "[fire resistance]")?, base + 45);
    assert_eq!(value(&actor, "[light resistance]")?, light + 15);
    actor.player.runtime.resources.now_ms = 20000;
    scene.used_stackable(&mut actor, pvf, 1020, 20000, &mut times)?;
    assert_eq!(value(&actor, "[fire resistance]")?, base + 45);
    scene.update_auras(&mut actor, pvf, 60000)?;
    assert_eq!(value(&actor, "[fire resistance]")?, base + 30);
    scene.update_auras(&mut actor, pvf, 80000)?;
    assert_eq!(value(&actor, "[fire resistance]")?, base);
    let base = value(&actor, "[physical attack]")?;
    let hp = value(&actor, "[hp max]")?;
    // 同类力量药覆盖圣水的力量行，保留圣水的体力行。
    let defense = value(&actor, "[physical defense]")?;
    actor.player.runtime.resources.now_ms = 0;
    scene.used_stackable(&mut actor, pvf, 1007, 90000, &mut times)?;
    scene.used_stackable(&mut actor, pvf, 7099, 100000, &mut times)?;
    assert_eq!(value(&actor, "[physical attack]")?, base + 50);
    assert_eq!(value(&actor, "[physical defense]")?, defense + 10);
    scene.used_stackable(&mut actor, pvf, 7159, 110000, &mut times)?;
    scene.update_auras(&mut actor, pvf, 300000)?;
    assert_eq!(value(&actor, "[physical attack]")?, base);
    assert_eq!(value(&actor, "[physical defense]")?, defense + 10);
    let active = [(2600002, 12000), (2600000, 10000)].into();
    actor.projection.restore_stats(
        &mut actor.player.runtime.attributes,
        &actor.catalog,
        &active,
        9000,
        0,
        false,
    )?;
    assert_eq!(value(&actor, "[physical attack]")?, base + 30);
    assert_eq!(value(&actor, "[hp max]")?, hp + 400);
    scene.update_auras(&mut actor, pvf, 1000)?;
    assert_eq!(value(&actor, "[hp max]")?, hp);
    assert_eq!(value(&actor, "[physical attack]")?, base + 30);
    scene.update_auras(&mut actor, pvf, 3000)?;
    assert_eq!(value(&actor, "[physical attack]")?, base);
    Ok(())
}
