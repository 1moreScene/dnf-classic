//! 雪山雀瑟，普通攻击命中后由原事件 AI 选中独立的按键流。两席均从原图建房。
use super::*;
use dnf_game::character::active_status::{ActiveStatus, ActiveStatusSource};
use dnf_game::{dungeon::battle::MonsterDifficulty, world::CNRDMap};
use dnf_protocol::{
    dungeon::{MapCreateInfo, MapInfo, SelectDungeon, StartMap},
    party::Party,
    peer::{ActiveStatusPacket, CREATE_PASSIVE_OBJECT, SET_ACTIVE_STATUS, StationaryObjectPacket},
};
use dnf_pvf::{equipment::Catalog, town::WorldMap};

/// 只用触地当帧的物件攻击框试碰一名站立角色，绕开前一拳带来的受击保护。
fn landing_hit(
    pvf: &dnf_pvf::Archive,
    actor: &mut PlayerCharacter,
    now: i32,
    rules: &DamageRules,
) -> Result<()> {
    let mut objects = std::mem::take(&mut actor.objects.instances);
    let snow = &mut objects[0];
    let mut target =
        PlayerCharacter::load_job(pvf, 0, snow.position().map(|v| v as f32), 0, 0, 60, 0)?;
    target.runtime.network_identity = Some([0x111, 11]);
    target.runtime.damage.clock = || 0;
    target.update(now, &Default::default(), None)?;
    actor.runtime.resources.now_ms = now;
    let mut clock = actor.runtime.damage.clock;
    let packet = attempt_player_hit(
        actor,
        &mut target,
        Some(snow),
        None,
        [0, 1],
        HitTiming {
            last_hit: None,
            last_stuck: &mut -1,
            clock: &mut clock,
        },
    )?
    .context("落雪触地当帧没有发生碰撞")?;
    assert_eq!(packet.attacker, snow.local_identity());
    assert!(!packet.stuck);
    // 同一触地接触的独立受体样本。每次只重放一份 13h，不再通过判交或写入攻击历史。
    // 原 EXE 的 4BD2D5 和 524430 给出最后成功、首次失败及生效时长。抽样之前有一次命中特效抽取。
    for (level, intelligence, resistance, seed, roll, duration) in [
        (45, 122, 0, 6180, 4122, 2999),
        (45, 122, 0, 583, 4123, 0),
        (45, 122, 50, 11518, 2061, 2999),
        (45, 122, 50, 884, 2062, 0),
        (52, 141, 0, 4816, 2390, 1945),
        (52, 141, 0, 1678, 2391, 0),
        (52, 141, 50, 93, 1195, 1945),
        (52, 141, 50, 39301, 1196, 0),
        (60, 163, 0, 18213, 413, 742),
        (60, 163, 0, 3711, 414, 0),
        (60, 163, 50, 11172, 206, 742),
        (60, 163, 50, 3028, 207, 0),
        (60, 163, 100, 11819, 0, 0),
    ] {
        let mut victim =
            PlayerCharacter::load_job(pvf, 0, snow.position().map(|v| v as f32), 0, 0, level, 0)?;
        victim.runtime.network_identity = Some(packet.target);
        victim.runtime.damage.clock = || 0;
        victim.update(now, &Default::default(), None)?;
        let attr = &mut victim.runtime.attributes;
        assert_eq!(attr.primary_stats()?[1], intelligence);
        attr.add_base("[freeze resistance]", resistance)?;
        assert_eq!(ActiveStatus::Freeze.resistance(attr)?, resistance);
        let hp = victim.runtime.hp.value;
        let mut rng = dnf_game::random::SeededRandom { seed };
        rng.next_value();
        assert_eq!(rng.next_value() % 10000, roll);
        victim.runtime.damage.random.borrow_mut().seed = seed;
        let result = receive_attack_hit(&packet, actor, &mut victim, rules, Some(snow))?;
        let report = result.report.context("未收到 14h")?;
        assert_eq!(report.attacker, snow.local_identity());
        assert!(report.applied > 0 && report.hp == hp - report.applied);
        assert_eq!(victim.runtime.hp.value, report.hp);
        assert_eq!(
            victim.runtime.has_active_status(ActiveStatus::Freeze),
            duration > 0,
            "等级 {level} 抗性 {resistance} 抽样 {roll}"
        );
        let queue = &victim.runtime.resources.statuses.outgoing;
        if duration == 0 {
            assert!(queue.is_empty());
            continue;
        }
        assert_eq!(queue.len(), 1);
        let message = queue[0].message()?;
        assert_eq!((message.kind, message.opcode), (1, SET_ACTIVE_STATUS));
        let status = ActiveStatusPacket::decode_body(&message.body)?;
        assert_eq!(
            (status.status, status.level, status.duration),
            (1, 45, duration)
        );
        assert_eq!(
            (status.source, status.parent),
            (actor.runtime.network_identity, None)
        );
        assert_eq!(status.target, packet.target);
        assert!(status.parameters.is_empty());
        let source = ActiveStatusSource::character(&actor.runtime)?;
        assert!(
            victim
                .runtime
                .receive_active_status(&status, source)
                .is_err()
        );
        // 观察席接触 13h 不结算 HP 和冰冻，0Eh 的时长由受体控制席换算一次。
        let mut copy =
            PlayerCharacter::load_job(pvf, 0, snow.position().map(|v| v as f32), 0, 0, level, 0)?;
        copy.runtime.network_identity = Some(packet.target);
        copy.runtime.controlling = false;
        copy.update(now, &Default::default(), None)?;
        let echo = receive_attack_hit(&packet, actor, &mut copy, rules, Some(snow))?;
        assert!(echo.received && echo.report.is_none());
        assert_eq!(copy.runtime.hp.value, hp);
        assert!(!copy.runtime.has_active_status(ActiveStatus::Freeze));
        let invalid = ActiveStatusSource {
            identity: Some(snow.local_identity()),
            ..source
        };
        assert!(
            copy.runtime
                .receive_active_status(&status, invalid)
                .is_err()
        );
        assert!(copy.runtime.receive_active_status(&status, source)?);
        let states = &copy.runtime.resources.statuses;
        assert!(states.outgoing.is_empty());
        let frozen = &states.get(ActiveStatus::Freeze).instances[0];
        assert_eq!((frozen.level, frozen.duration), (45, i32::from(duration)));
        assert_eq!(frozen.source.identity, actor.runtime.network_identity);
    }
    actor.objects.instances = objects;
    Ok(())
}

/// 两种地图行只保留 20607，试验目标与雀瑟分开站立，以区分 PTL 指针为空时的坐标路径。
#[test]
fn charnak_snowstorm_contacts() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let assets = Assets::open(&root)?;
    let pvf = &assets.pvf;
    let maps = MapCatalog::load(pvf)?;
    let catalog = Catalog::load_runtime(pvf)?;
    let rules = DamageRules::load(pvf)?;
    let entry = DungeonEntry::select(
        pvf,
        &WorldMap::load(pvf, 6)?,
        60,
        SelectDungeon {
            dungeon_index: 141,
            dungeon_difficulty: 0,
            mode: 0,
        },
    )?;
    for (map_index, kind) in [(16018, 5), (16024, 8)] {
        let map = &maps.maps[&map_index];
        let (mut monsters, _) = maps.monster_rows(&entry, map_index, 2, 10000, &[])?;
        monsters.retain(|m| m.monster_index == 20607);
        assert_eq!(monsters.len(), 1);
        assert_eq!(monsters[0].monster_type, kind);
        let room = Room {
            shadow_type: Default::default(),
            map_index,
            gates: vec![],
            start_area: None,
            collision: CNRDMap::load(pvf, &map.path, &map.map)?,
            monster_difficulty: MonsterDifficulty::new(entry.script(), 0)?,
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
        let mut host = Battle::load_with_equipment(pvf, &maps, &room, false, 0, Some(&catalog))?;
        let mut peer = Battle::load_with_equipment(pvf, &maps, &room, false, 0, Some(&catalog))?;
        let party = Party {
            id: 1,
            title: 0,
            capacity: 2,
            members: [Some(11), Some(22), None, None],
            leader: 0,
        };
        for (battle, seat) in [(&mut host, 11), (&mut peer, 22)] {
            battle.install_control(seat, Some(party.clone()), 0);
            let a = &mut battle.apcs[0];
            a.player.runtime.damage.clock = || 0;
            let keys = &a.ai.scripts.character.keys;
            assert_eq!((&*keys[8].name, keys[8].cooltime), ("snowstorm", 5000));
            assert_eq!(
                (&*keys[20].name, keys[20].cooltime),
                ("attacksnowstorm", 600)
            );
            assert_eq!(keys[20].file, keys[8].file);
        }
        let [x, y, _] = host.apcs[0].player.runtime.position();
        let mut local =
            PlayerCharacter::load_job(pvf, 0, [(x + 48) as f32, y as f32, 0.], 0, 0, 60, 0)?;
        local.runtime.network_identity = Some([0x111, 11]);
        local.runtime.damage.clock = || 0;
        let mut other =
            PlayerCharacter::load_job(pvf, 0, [(x + 900) as f32, y as f32, 0.], 0, 0, 60, 0)?;
        other.runtime.network_identity = Some([0x111, 22]);
        let mut last = None;
        let mut stuck = -1;
        let mut contact = None;
        let mut start = None;
        let mut states = std::collections::BTreeSet::new();
        for now in (0..=15000).step_by(10) {
            local.update(now, &Default::default(), Some(&room.collision))?;
            host.update(&mut local, &room.collision, now, &[&other])?;
            host.create_apc_objects(pvf, &room.collision, &mut local, &[&other], now)?;
            let mut messages = vec![];
            host.collect_peer([0x111, 11], [0; 2], now, &mut messages)?;
            if let Some(m) = messages.iter().find(|m| m.opcode == CREATE_PASSIVE_OBJECT) {
                let created = StationaryObjectPacket::<0>::decode_body(&m.body)?;
                let actor = &host.apcs[0];
                assert_eq!(
                    (created.owner, created.index, created.parameter),
                    (Some(actor.identity()), 48053, 0)
                );
                assert!(contact.is_some_and(|at| at < now));
                let [tx, ty, tz] = local.runtime.position();
                assert_ne!(actor.player.runtime.position()[0], tx);
                assert_eq!(created.position.map(i32::from), [tx, ty, tz + 100]);
                assert!(!peer.receive_apc_object(pvf, 22, now, None, Some(&created))?);
                assert!(peer.receive_apc_object(pvf, 11, now, None, Some(&created))?);
                assert!(!peer.receive_apc_object(pvf, 11, now, None, Some(&created))?);
                start = Some(now);
                break;
            }
            let actor = &mut host.apcs[0];
            states.insert(actor.player.runtime.action.state.native_code());
            let hits = exchange(
                None,
                actor,
                &mut local,
                &rules,
                &mut last,
                &mut stuck,
                Exchange::Frame(&room.collision, None),
                now,
                &mut host.effects,
            )?;
            if hits
                .iter()
                .any(|p| p.attacker == actor.identity() && !p.stuck)
            {
                contact = Some(now);
            }
        }
        let now = start
            .with_context(|| format!("MAP {map_index}, 状态 {states:?}, 最近命中 {contact:?}"))?;
        for b in [&mut host, &mut peer] {
            let actor = &mut b.apcs[0].player;
            assert_eq!(actor.runtime.attack_damage_rate, 0.1);
            let objects = &actor.objects;
            let o = &objects.instances[0];
            assert_eq!(o.definition.index, 48053);
            assert_eq!(
                o.candidate().master,
                actor
                    .runtime
                    .network_identity
                    .map(dnf_game::action::Key::Character)
            );
            assert!(o.hp.is_none());
            let attack = o.attack.as_ref().context("缺少 ColdBoySnowFall.atk")?;
            assert_eq!(attack.damage, 50.);
            let freeze = &attack.active_status[0];
            assert_eq!(
                (freeze.probability, freeze.level, freeze.duration),
                (40., 45, 3000)
            );
            let mut frames = std::collections::BTreeSet::new();
            for dt in (0..=1400).step_by(10) {
                let objects = &mut actor.objects;
                objects.advance(now + dt, [x, y, 0], true)?;
                assert!(objects.instances.len() <= 1);
                if let Some(obj) = objects.instances.first() {
                    let frame =
                        obj.animation
                            .as_ref()
                            .and_then(|a| a.frame)
                            .with_context(|| {
                                format!("地图 {map_index} 第 {dt} 毫秒的雪落动画无帧号")
                            })?;
                    if frame > 0 {
                        assert_eq!(obj.position()[2], 0);
                    }
                    assert_eq!(
                        obj.attack_boxes().len(),
                        match frame {
                            0 => 2,
                            1 | 2 => 1,
                            _ => 0,
                        }
                    );
                    if frames.insert(frame) && frame == 1 && actor.runtime.controlling {
                        landing_hit(pvf, actor, now + dt, &rules)?;
                    }
                }
            }
            let objects = &actor.objects;
            assert_eq!(frames, (0..=6).collect());
            assert_eq!(
                objects
                    .outputs
                    .iter()
                    .filter(|(_, _, _, cmd)| {
                        matches!(cmd, dnf_game::action::Command::Sound(s) if s == "R_SNOW_SLIDE")
                    })
                    .count(),
                1
            );
            assert!(objects.instances.is_empty());
        }
    }
    Ok(())
}
