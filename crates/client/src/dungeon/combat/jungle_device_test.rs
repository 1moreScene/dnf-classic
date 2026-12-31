//! 树精丛林植物机关独立击杀的频道报告和门状态。
use super::*;

/// 只把末只怪物放到机关上。攻击者对植物发 13h，怪物从头至尾没有受到角色的攻击。
#[test]
fn jungle_plant_device_death() -> Result<()> {
    use dnf_protocol::{
        Frame,
        dungeon::{DIE_MONSTER, DieMonster, MONSTER_DIED, MonsterDied},
        peer::HitPacket,
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for (index, device, victim) in [(3216, 1006, 5002), (3216, 1007, 5002), (3204, 1023, 500)] {
        let (mut d, mut a) = benchmark_room::setup_monsters(&mut assets, 0, 1, (4, 22))?;
        let mut maps = MapCatalog::load(&assets.pvf)?;
        let layout = d.entry.layout().context("layout")?;
        let pos = layout
            .rooms
            .iter()
            .find(|r| r.maps.contains(&index))
            .unwrap()
            .position;
        let (rows, _) = maps.monster_rows(&d.entry, index, 1, 10000, &[])?;
        let map = &mut maps.maps.get_mut(&index).unwrap().map;
        let &[_, x, y, z] = map.passive_objects.iter().find(|r| r[0] == device).unwrap();
        let (row, target) = map
            .dungeon
            .monsters
            .iter_mut()
            .enumerate()
            .find(|(_, m)| m.index == victim)
            .unwrap();
        target.position = [x, y, z];
        let mut start = d.entry.room().unwrap().start.clone();
        start.position = pos;
        let MapInfo::Create(data) = &mut start.info else {
            unreachable!()
        };
        data.map_index = index;
        data.monsters[0] = rows
            .into_iter()
            .find(|m| usize::from(m.list_index) == row)
            .unwrap();
        let uid = data.monsters[0].monster_unique_id;
        let next = layout.room(&assets.pvf, &maps, d.entry.script(), start)?;
        let room = d.entry.loading_room()?;
        *room = next;
        d.world = MapScene::load_dungeon(&mut assets, &maps, room)?;
        d.combat = RoomCombat::load(&mut assets, &maps, room, false, 0)?;
        d.combat.battle.install_control(a.actor_id, None, 0);
        d.await_finish()?;
        d.confirm(&mut assets, &maps, &Notification::FinishLoading.frame()?, 0)?;
        a.player.runtime.damage.clock = || 7;
        d.combat
            .battle
            .update(&mut a.player, d.world.collision_map(), 0, &[])?;
        d.combat.battle.monsters[0].hp = 1;
        d.world
            .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
        let world = &mut d.world.traps.as_mut().unwrap().world;
        let plant = world
            .instances
            .iter()
            .find(|o| o.definition.index == device as u32 && o.position() == [x, y, z])
            .unwrap();
        let packet = HitPacket {
            attacker: [0x111, a.actor_id],
            target: plant.local_identity(),
            contact_x_bits: (x as f32).to_bits(),
            contact_remaining: [y as i16, 0, 8, 8, 8],
            stuck: false,
            random_seed: 2,
        };
        a.player.runtime.attack_enabled = true;
        a.player
            .runtime
            .resources
            .motions
            .attack
            .elemental_properties = BTreeSet::from([0]);
        a.player.runtime.resources.motions.attack.attack_enemy = true;
        a.player
            .runtime
            .resources
            .motions
            .attack
            .weapon_damage_apply = true;
        assert!(
            d.combat
                .battle
                .receive_map_hit(&mut a.player, world, &packet)?
        );
        a.player.runtime.attack_enabled = false;
        for now in (0..=1600).step_by(20) {
            a.player.runtime.resources.now_ms = now;
            d.world.advance_traps(
                &assets.pvf,
                now,
                [].into(),
                false,
                Some((0, &mut a.player.objects)),
            )?;
            a.player
                .objects
                .advance(now, a.player.runtime.position(), true)?;
            d.combat.battle.monsters[0].animation.advance(now)?;
            d.attack_dungeon_fields(&mut a)?;
            if d.combat
                .battle
                .hits
                .iter()
                .any(|p| p.target == [0x211, uid])
            {
                break;
            }
        }
        // 51D914 由受体控制席登记 13h。攻击来源始终是机关子物件，不从有条件的 14h 反推。
        let hit = d
            .combat
            .battle
            .hits
            .iter()
            .find(|p| p.target == [0x211, uid])
            .with_context(|| format!("机关 {device} 未向末只怪物交付 13h"))?;
        assert!(!hit.stuck, "device {device}");
        assert_ne!(hit.attacker, packet.attacker);
        let target = &mut d.combat.battle.monsters[0];
        assert_eq!(target.master(), Some(a.actor_id));
        let reports = target.take_damage_reports();
        let source = a
            .player
            .objects
            .instances
            .iter()
            .find(|o| o.local_identity() == hit.attacker)
            .context("未找到交付 13h 的机关子物件")?;
        assert!(
            matches!(source.definition.index, 1070 | 40006) && source.target_controlled_field()
        );
        let attack = source.attack.as_ref().context("缺少机关攻击资料")?;
        assert!(attack.has_damage());
        if source.definition.index == 40006 {
            // EarthFireL.atk 的 [burn] 在 4C1D5B 越过即时 14h，5AEF26 随后累计扣血。
            assert_eq!(attack.hit_attack_type, 2);
            assert!(reports.is_empty());
            assert_eq!(target.hp, 1);
        } else {
            // HallucinationFlowerFireExplosion.atk 的 [blow] 直接结算并报告一次。
            assert_eq!(attack.hit_attack_type, 0);
            assert_eq!(reports.len(), 1);
            assert_eq!((reports[0].attacker, reports[0].target), (hit.attacker, hit.target));
            assert!(reports[0].damage > 0);
            assert_eq!((target.hp, reports[0].applied), (0, 1));
        }
        let start = a.player.runtime.resources.now_ms;
        for now in (start + 20..=5000).step_by(20) {
            a.player.runtime.resources.now_ms = now;
            d.advance_battle(&mut a, now, &mut assets)?;
            let hp = d.combat.battle.monsters[0].hp;
            if hp > 0 {
                assert!(!d.commands.iter().any(|(op, _)| *op == DIE_MONSTER));
            }
            // 4C1CDA 的 3E8h 时长结束时必须已实际扣除初始 1 HP。
            if now == start + 1000 {
                assert_eq!(hp, 0, "device {device}");
            }
        }
        assert_eq!(d.combat.battle.monsters[0].hp, 0);
        let reports = d
            .commands
            .iter()
            .filter(|(op, _)| *op == DIE_MONSTER)
            .map(|(_, b)| DieMonster::parse(b))
            .collect::<Result<Vec<_>>>()?;
        assert_eq!(reports.len(), 1);
        let cmd = &reports[0];
        assert_eq!((cmd.uid, cmd.killer), (uid, u16::MAX));
        assert!(cmd.contributions.is_empty());
        let [tx, ty, _] = d.combat.battle.monsters[0].position();
        assert_eq!(cmd.position, [tx as u16, ty as u16], "device {device}");
        assert!(!d.combat.gates_open && !d.combat.battle.open());
        // Python 第一趟交给真实频道。第二趟用频道返回的原始 38，独立运行时使用同格式的无掉落确认。
        let mut frame = Frame {
            kind: 0,
            opcode: MONSTER_DIED,
            body: MonsterDied {
                uid,
                drops: vec![],
                marks: 0,
                boss: None,
            }
            .body()?,
        };
        if let Some(dir) = std::env::var_os("DNF_JUNGLE_TEST_DIR") {
            let dir = std::path::PathBuf::from(dir);
            let ack = dir.join(format!("{device}.38"));
            if ack.is_file() {
                frame.body = std::fs::read(ack)?;
                assert_eq!(MonsterDied::parse(&frame.body)?.uid, uid);
            } else {
                std::fs::write(dir.join(format!("{device}.42")), cmd.body()?)?;
                continue;
            }
        }
        d.battle_frame(&mut assets, &frame, 0, &mut a)?;
        assert!(d.combat.gates_open && d.combat.battle.open());
    }
    Ok(())
}
