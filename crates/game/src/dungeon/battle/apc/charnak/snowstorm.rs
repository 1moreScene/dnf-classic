//! 20607 的两个 2.key 各有冷却。只送入 13h 上的接触事件，按键号由 Event.ai 自己选。
use super::*;
use crate::{collision::CollisionBox, combat::character_hit::receive_initial_character_hit};

/// 用原 16018 的 20607 及一名受击者检验冷却边界，原图自然碰撞在客户端单独覆盖。
#[test]
fn charnak_snowstorm_cooldown() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let maps = MapCatalog::load(&pvf)?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let entry = DungeonEntry::select(
        &pvf,
        &WorldMap::load(&pvf, 6)?,
        60,
        SelectDungeon {
            dungeon_index: 141,
            dungeon_difficulty: 0,
            mode: 0,
        },
    )?;
    let map_index = 16018;
    let map = &maps.maps[&map_index];
    let (mut monsters, _) = maps.monster_rows(&entry, map_index, 1, 10000, &[])?;
    monsters.retain(|m| m.monster_index == 20607);
    let room = Room {
        shadow_type: Default::default(),
        map_index,
        gates: vec![],
        start_area: None,
        collision: CNRDMap::load(&pvf, &map.path, &map.map)?,
        monster_difficulty: MonsterDifficulty::new(entry.script(), 0)?,
        start: create_map([0; 2], map_index, monsters),
    };
    let mut b = Battle::load_with_equipment(&pvf, &maps, &room, false, 0, Some(&catalog))?;
    b.install_control(11, None, 0);
    let [x, y, _] = b.apcs[0].player.runtime.position();
    let mut target =
        PlayerCharacter::load_job(&pvf, 0, [(x + 48) as f32, y as f32, 0.], 0, 0, 60, 0)?;
    let id = [0x111, 11];
    target.runtime.network_identity = Some(id);
    target.runtime.damage.clock = || 0;
    b.apcs[0].player.runtime.damage.clock = || 0;
    for (now, stuck, expected) in [
        (100, true, None),
        (200, false, Some(200)),
        (799, false, Some(200)),
        (800, false, Some(800)),
        (1400, true, Some(800)),
        (1401, false, Some(1401)),
    ] {
        target.update(now, &Default::default(), Some(&room.collision))?;
        let a = &mut b.apcs[0];
        let source = a.identity();
        let previous = a.player.runtime.hp.value;
        let runtime = &mut a.player.runtime;
        runtime.resources.now_ms = now;
        runtime.resources.motions.hit_history.reset_for_attack();
        runtime.resources.motions.attack = AttackInfo {
            absolute_damage: 1,
            ..Default::default()
        };
        let packet = crate::global::network::SendHitObjectPacket(
            &mut a.player,
            source,
            id,
            CollisionBox::from_bounds([x + 48, y, 20, 8, 8, 8]),
            stuck,
        );
        let hit = receive_initial_character_hit(&packet, &mut a.player, &mut target, &b.rules)?;
        assert!(hit.received);
        if !packet.stuck {
            a.event(&target, previous, false, true, now)?;
        }
        a.advance(Some(Target::Actor(&target)), &room.collision, now, false)?;
        let keys = a.ai.key_use_times();
        assert_eq!(keys[8], None);
        assert_eq!(keys[20], expected, "{now}");
        let count = a.ai.creations.iter().filter(|s| s.index == 48053).count();
        assert_eq!(count, usize::from(expected == Some(now)), "{now}");
        b.create_apc_objects(&pvf, &room.collision, &mut target, &[], now)?;
        assert!(b.apcs[0].ai.creations.is_empty());
    }
    Ok(())
}
