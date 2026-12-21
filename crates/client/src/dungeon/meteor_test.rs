//! 使用洛兰的 MAP 与正式装备调度，验证飞行和爆炸对象在战斗里的绘制及命中。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_game::character::{
    action_entry::ActionEntryEnvironment,
    attribute_record::AttributeRecord,
    equipment_effects::{EquipmentEvent, EventContext, probability_draw},
    motion_player::AttackSelection,
};
use dnf_protocol::{
    Character,
    dungeon::{
        DungeonInfo, MapCreateInfo, MapInfo, MapMonster, Notification, SelectDungeon, StartMap,
    },
    player::{CharacterDetails, CharacterStats, EquippedItem},
};
use dnf_pvf::town::WorldMap;

// WDM 选图门与 DGN 编号的对应关系见 docs/resources/return-town.md。
pub(super) const LORIEN: (i32, u16) = (1, 1);
pub(super) const ASTRAY_THIEF: (i32, u16) = (7, 50);

/// 使用真实登记的入口、普通怪物和确定性房间种子，避免以抽取次数作为通过条件。
pub(super) fn setup(assets: &mut Assets, draw: u32) -> Result<(DungeonScene, ActiveCharacter)> {
    setup_monsters(assets, draw, 1, LORIEN)
}

/// 按 WDM、DGN 和起始 MAP 取得场景与怪物资料，在同一出生点安排不同网络编号的同种怪物。
pub(super) fn setup_monsters(
    assets: &mut Assets,
    draw: u32,
    count: u16,
    (gate, dungeon_index): (i32, u16),
) -> Result<(DungeonScene, ActiveCharacter)> {
    for manifest in [
        "character",
        "appearance",
        "job",
        "initial-skill",
        "throw",
        "town",
        "town-object",
        "town-area",
        "town-player",
        "game-ui",
        "dungeon",
    ] {
        assets.mount(&format!("{manifest}-resources.json"))?;
    }
    let maps = MapCatalog::load(&assets.pvf)?;
    let world = WorldMap::load(&assets.pvf, gate)?;
    let mut entry = DungeonEntry::select(
        &assets.pvf,
        &world,
        50,
        SelectDungeon {
            dungeon_index,
            dungeon_difficulty: 0,
            mode: 0,
        },
    )?;
    let [x, y] = entry.script().mazes[0].boss_map[0];
    let info = DungeonInfo {
        dungeon_index,
        dungeon_difficulty: 0,
        maze_index: 0,
        boss_position: [x as u8, y as u8],
        seal_door_position: Default::default(),
    };
    let layout = maps.layout(entry.script(), info.clone())?;
    entry.notify(
        &assets.pvf,
        &maps,
        &Notification::DungeonInfo(info).frame()?,
    )?;
    let (position, ids) = layout.starts.first().context("missing start")?;
    let index = ids[0];
    let map = &maps.maps[&index].map;
    let monster = MapMonster {
        prefix: 0,
        list_index: 0,
        monster_unique_id: 10000,
        monster_index: map
            .dungeon
            .placement(0)
            .context("missing placement")?
            .index
            .try_into()?,
        monster_level: 60,
        monster_type: 0,
        is_box_monster: 0,
        box_index: 0,
    };
    let seed = (0..10000)
        .find(|&s| probability_draw(s, draw) < 200)
        .unwrap();
    let start = StartMap {
        position: *position,
        map_random_seed: seed,
        dungeon_flags: 0,
        info: MapInfo::Create(MapCreateInfo {
            map_index: index,
            monsters: (0..count).map(|i| MapMonster {
                monster_unique_id: monster.monster_unique_id + i,
                ..monster.clone()
            }).collect(),
            items: vec![],
            hell_enabled: 0,
        }),
    };
    entry.notify(&assets.pvf, &maps, &Notification::StartMap(start).frame()?)?;
    let character = Character {
        slot: 0,
        name: String::new(),
        job: 0,
        growth: 0,
        level: 50,
        pvp_grade: 0,
        appearance: vec![dnf_protocol::Appearance {
            slot: 9,
            item: 27675,
            attribute: 0,
            look: 0,
            enchant: 0,
        }],
    };
    let details = swordman_details(assets, 9, 50)?;
    let mut active =
        ActiveCharacter::enter(assets.equipment()?, &assets.pvf, &character, &details, 0)?;
    active.player.runtime.controlling = true;
    active.player.runtime.damage.clock = || 0;
    let scene = DungeonScene::load(assets, entry, &maps, &mut active, character, 0, 0)?;
    Ok((scene, active))
}

/// 使用同一套太刀装备与角色属性构造副本内的本机和对端鬼剑士。
pub(super) fn swordman_details(assets: &Assets, actor_id: u16, level: i8) -> Result<CharacterDetails> {
    let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, 0)?;
    Ok(CharacterDetails {
        actor_id,
        experience: 0,
        stats: CharacterStats::new(AttributeRecord::for_level(&doc, level, 0)?.wire(100))?,
        equipment: vec![EquippedItem {
            slot: 9,
            id: 27675,
            durability: 35,
            attribute: 0,
            look: 0,
            enchant: 0,
            additional: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        }],
        skills: vec![],
        creature_level: 0,
        extensions: [0; 3],
    })
}

/// 同一帧保留地图和角色，移除这一件物体再绘制，检查该物体自身确实产生可见像素。
fn visible(
    scene: &DungeonScene,
    active: &mut ActiveCharacter,
    assets: &mut Assets,
    font: &mut Font,
    index: usize,
) -> Result<usize> {
    let mut canvas = Canvas::new(640, 480)?;
    scene
        .scene(assets, font, active)?
        .render(assets, font, &mut canvas)?;
    let removed = active.player.objects.instances.remove(index);
    let mut particles = vec![];
    if removed.definition.index == 48031 {
        // ShootingStarExp.ani 只有攻击框。只去掉爆炸自身的三组粒子，保留飞行尾焰。
        use dnf_game::particle_scene::Visual;
        for (i, particle) in std::mem::take(&mut active.player.particles.particles)
            .into_iter()
            .enumerate()
        {
            let path = match &particle.visual {
                Visual::Animation(path, _) | Visual::Image(path, _) => path.to_ascii_lowercase(),
                _ => String::new(),
            };
            if [
                "bigexp",
                "fireexplosionparticle",
                "expsmoke",
                "shootingstarexpetc",
            ]
            .iter()
            .any(|name| path.contains(name))
            {
                particles.push((i, particle));
            } else {
                active.player.particles.particles.push(particle);
            }
        }
    }
    let mut other = Canvas::new(640, 480)?;
    scene
        .scene(assets, font, active)?
        .render(assets, font, &mut other)?;
    let count = canvas
        .pixels
        .iter()
        .zip(&other.pixels)
        .filter(|(a, b)| a != b)
        .count();
    if count > 0
        && let Some(path) = std::env::var_os("DNF_HIT_OUTPUT")
    {
        canvas.save(
            &std::path::Path::new(&path).join(format!("meteor-{}.png", removed.definition.index)),
        )?;
    }
    for (i, p) in particles {
        active.player.particles.particles.insert(i, p);
    }
    active.player.objects.instances.insert(index, removed);
    Ok(count)
}

/// 注入攻击成功事件，保留条件抽取、预警、控制端碰撞、战斗结算及动画消费者。
#[test]
fn elemental_hit_meteor() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = setup(&mut assets, 0)?;
    let mut font = Font::new(assets.font()?)?;
    let m = &scene.combat.battle.monsters[0];
    let [x, y, _] = m.position();
    scene.world.follow_world([x, y]);
    let initial = m.hp;
    let resources = &mut active.player.runtime.resources;
    let handle = resources.load_attack(&assets.pvf, AttackSelection::Normal(0))?;
    resources.install_attack_info(handle)?;
    let attack = &resources.motions.attack;
    assert!(attack.elemental_properties.contains(&0));
    let ctx = EventContext {
        target: Some(m.identity()),
        ..EventContext::from_attack(attack)
    };
    scene.event(
        &mut active,
        &assets.pvf,
        EquipmentEvent::AttackSuccess,
        ctx,
        0,
    )?;
    let mut seen = std::collections::BTreeMap::new();
    let mut reports = vec![];
    let mut identities = std::collections::BTreeMap::new();
    let mut started = std::collections::BTreeMap::new();
    for now in (0..=4200).step_by(16) {
        let player = &mut active.player;
        player.update(now, &Default::default(), Some(scene.world.collision_map()))?;
        player.advance_particles(&assets.pvf)?;
        let battle = &mut scene.combat.battle;
        battle.update(player, scene.world.collision_map(), now, &[])?;
        let monster = &mut battle.monsters[0];
        for p in monster.take_damage_reports() {
            eprintln!("report {now} {p:?}");
            reports.push(p);
        }
        for i in 0..active.player.objects.instances.len() {
            let o = &active.player.objects.instances[i];
            let id = o.definition.index;
            identities.insert(o.local_identity(), id);
            let elapsed = now - *started.entry(id).or_insert(now);
            if !seen.contains_key(&id)
                && elapsed
                    >= match id {
                        48012 => 160,
                        48030 => 720,
                        _ => 176,
                    }
            {
                let n = visible(&scene, &mut active, &mut assets, &mut font, i)?;
                if n > 0 {
                    seen.insert(id, n);
                }
            }
        }
    }
    eprintln!(
        "visible {seen:?} hp {initial} -> {}",
        scene.combat.battle.monsters[0].hp
    );
    for id in [48012, 48030, 48031] {
        assert!(seen.contains_key(&id), "missing {id}");
    }
    assert!(scene.combat.battle.monsters[0].hp < initial);
    for id in [48030, 48031] {
        let hits = reports
            .iter()
            .filter(|p| {
                identities.get(&p.attacker) == Some(&id)
                    && p.applied > 0
                    && p.target == scene.combat.battle.monsters[0].identity()
            })
            .count();
        assert_eq!(hits, 1, "damage from {id}, identities {identities:?}");
    }
    assert!(active.player.objects.instances.is_empty());
    Ok(())
}

/// 以真实普攻第一段的攻击框对齐受击位置，供怪物和 APC 共用。
pub(super) fn place_attack(assets: &Assets, active: &mut ActiveCharacter, [x, y]: [i32; 2]) -> Result<()> {
    use dnf_game::character::{action_entry::ActionMotion, movement::MovementDirection};
    let r = &mut active.player.runtime;
    let resources = &mut r.resources;
    resources.facing = MovementDirection::Right;
    let handle = resources.load_attack(&assets.pvf, AttackSelection::Normal(0))?;
    resources.install_attack_info(handle)?;
    let motions = &mut resources.motions;
    let key = motions
        .body_motion(ActionMotion::NormalAttack, 0)
        .context("normal motion")?;
    motions.select_body(Some(key))?;
    let frames = motions.current().unwrap().1.clip.frames.len();
    let mut placed = false;
    for i in 0..frames {
        motions.seek_frame(i.try_into()?, 0)?;
        motions.advance(0)?;
        if let Some([dx, dy, _, w, d, _]) = motions.current_attack_boxes().first().copied() {
            r.physics.axes[0].position = (x - dx - w / 2) as f32;
            r.physics.axes[1].position = (y - dy - d / 2) as f32;
            placed = true;
            break;
        }
    }
    assert!(placed);
    r.attack_enabled = true;
    Ok(())
}

/// 实际普攻动作的武器框与怪物相交，由控制端接收分派事件四和零，不直接写入装备事件。
#[test]
fn elemental_hit_contact() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = setup(&mut assets, 1)?;
    let m = &scene.combat.battle.monsters[0];
    let [x, y, _] = m.position();
    scene.world.follow_world([x, y]);
    let id = m.identity();
    let before = m.hp;
    place_attack(&assets, &mut active, [x, y])?;
    let battle = &mut scene.combat.battle;
    battle.update(&mut active.player, scene.world.collision_map(), 0, &[])?;
    let events = std::mem::take(&mut battle.equipment_hits);
    assert_eq!(
        events
            .iter()
            .map(|(event, _)| event.code())
            .collect::<Vec<_>>(),
        [4, 0]
    );
    assert!(battle.monsters[0].hp < before);
    assert!(battle.effects.iter().any(|hit| hit.element_mask == 0x20));
    let mut plain = crate::hit_layers::HitLayers::default();
    plain.advance(
        battle.effects.iter().cloned().map(|mut hit| {
            hit.element_mask = 0;
            hit
        }),
        &mut assets,
        0,
    )?;
    scene
        .combat
        .impacts
        .advance(battle.effects.drain(..), &mut assets, 0)?;
    let mut font = Font::new(assets.font()?)?;
    let mut frame = Canvas::new(640, 480)?;
    let mut other = Canvas::new(640, 480)?;
    scene
        .scene(&mut assets, &mut font, &mut active)?
        .render(&mut assets, &mut font, &mut frame)?;
    std::mem::swap(&mut scene.combat.impacts, &mut plain);
    scene
        .scene(&mut assets, &mut font, &mut active)?
        .render(&mut assets, &mut font, &mut other)?;
    std::mem::swap(&mut scene.combat.impacts, &mut plain);
    let pixels = frame
        .pixels
        .iter()
        .zip(other.pixels.iter())
        .filter(|(a, b)| a != b)
        .count();
    eprintln!(
        "contact: fire pixels {pixels}, hp {before} -> {}",
        scene.combat.battle.monsters[0].hp
    );
    assert!(pixels > 0);
    if let Some(path) = std::env::var_os("DNF_HIT_OUTPUT") {
        frame.save(&std::path::Path::new(&path).join("contact.png"))?;
    }
    for (event, ctx) in events {
        assert_eq!(ctx.target, Some(id));
        assert_eq!(ctx.elements, [0]);
        scene.event(&mut active, &assets.pvf, event, ctx, 0)?;
    }
    assert!(
        active
            .player
            .objects
            .instances
            .iter()
            .any(|o| o.definition.index == 48012)
    );
    // 保留普攻造成的实际击退和受击状态，继续同一局，分离刀身和后续物件的扣血。
    let _ = scene.combat.battle.monsters[0].take_damage_reports();
    let after = scene.combat.battle.monsters[0].hp;
    let mut sources = std::collections::BTreeMap::new();
    let mut damage = vec![];
    for now in (16..=4200).step_by(16) {
        let player = &mut active.player;
        player.update(now, &Default::default(), Some(scene.world.collision_map()))?;
        player.advance_particles(&assets.pvf)?;
        for object in &player.objects.instances {
            sources.insert(object.local_identity(), object.definition.index);
        }
        let battle = &mut scene.combat.battle;
        battle.update(player, scene.world.collision_map(), now, &[])?;
        for p in battle.monsters[0].take_damage_reports() {
            if p.target == id
                && let Some(&index) = sources.get(&p.attacker)
            {
                damage.push((index, p.applied));
            }
        }
    }
    let hp = scene.combat.battle.monsters[0].hp;
    eprintln!("after weapon {after}, object damage {damage:?}, hp {hp}");
    assert!(
        hp < after
            && damage
                .iter()
                .any(|&(index, amount)| index == 48031 && amount > 0)
    );
    Ok(())
}
