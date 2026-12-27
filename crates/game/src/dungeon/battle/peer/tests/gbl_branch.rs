//! 阿拉德分部。以本服 Script.pvf 走真实的物件计时和两席收发。
use super::*;
use crate::passive_object::ObjectDefinition;
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, ParticleMovement, PassiveObjectPacket, passive_network,
};
use std::collections::BTreeSet;

/// 复用同一份 PVF 目录。
fn branch_data() -> (&'static Archive, &'static MapCatalog) {
    static DATA: std::sync::LazyLock<(Archive, MapCatalog)> = std::sync::LazyLock::new(|| {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &Default::default(),
        )
        .unwrap();
        let maps = MapCatalog::load(&pvf).unwrap();
        (pvf, maps)
    });
    let (pvf, maps) = &*DATA;
    (pvf, maps)
}

/// 本组共用只读原始目录，每一次回放仍拥有独立的房间、怪物、控制席及发射时钟。
fn branch_room(
    map: u16,
    row: u8,
    level: u8,
) -> Result<(&'static Archive, Room, Battle, dnf_protocol::party::Party)> {
    let (pvf, maps) = branch_data();
    let (room, battle, group) = placement_with_maps(pvf, maps, map, row, level)?;
    Ok((pvf, room, battle, group))
}

/// 8415 的第二个触发器必须等满 1500 ms。销毁之后也要保留移动子物件的发送席和 PTL 声明。
#[test]
fn chief_book() -> Result<()> {
    let (pvf, room, mut host, group) = branch_room(13008, 4, 48)?;
    let (_, _, mut peer, _) = branch_room(13008, 4, 48)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let pos = [420, 230, 90];
    let mut local = actor(pvf, 11, pos)?;
    let mut remote = actor(pvf, 22, pos)?;
    let net = passive_network(0);
    for (b, is_remote) in [(&mut host, false), (&mut peer, true)] {
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 0);
        let world = &mut m.objects;
        world.remote = is_remote;
        world.create_stationary(
            Arc::new(ObjectDefinition::load(pvf, 8415)?),
            pos,
            false,
            0,
            0,
            (net, Some(17)),
        )?;
        world.remote = false;
    }
    let mut received = 0;
    for now in [0, 1499, 1500, 1550] {
        for (b, player) in [(&mut host, &mut local), (&mut peer, &mut remote)] {
            let world = &mut b.monsters[0].objects;
            world.advance(now, pos, true)?;
            world.resolve_directed(now)?;
            b.resolve_last_actions(pvf, &room.collision, player, now)?;
        }
        for msg in host.monsters[0].objects.take_messages() {
            if msg.opcode == DO_BEHAVIOR {
                let packet = BehaviorPacket::decode_body(&msg.body)?;
                assert!(peer.receive_monster_behavior(11, &packet, now)?);
                continue;
            }
            if msg.opcode != CREATE_PASSIVE_OBJECT {
                continue;
            }
            assert_eq!(now, 1500);
            let mut p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
            assert_eq!(p.index, 8414);
            assert_eq!(p.owner, [net, 17]);
            assert_eq!(p.motion.position, [415, 230, 90]);
            assert!(!p.motion.right);
            assert!(!peer.receive_monster_moving_child(pvf, 22, &p, now)?);
            p.motion.first[0][0] += 1;
            assert!(!peer.receive_monster_moving_child(pvf, 11, &p, now)?);
            p.motion.first[0][0] -= 1;
            assert!(peer.receive_monster_moving_child(pvf, 11, &p, now)?);
            assert!(!peer.receive_monster_moving_child(pvf, 11, &p, now)?);
            received += 1;
        }
        assert!(
            !peer.monsters[0]
                .objects
                .take_messages()
                .iter()
                .any(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        );
    }
    assert_eq!(received, 1);
    for b in [&host, &peer] {
        let shot = b.monsters[0]
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 8414)
            .context("缺少发射的书")?;
        assert!(shot.position()[0] < 415);
        assert!(!shot.attack_boxes().is_empty());
    }
    Ok(())
}

/// 雷击、冰柱的独立特效按脚底坐标登记。接收席只推进生命周期，不重复发送销毁请求。
#[test]
fn higher_spirit() -> Result<()> {
    let (pvf, _, _, _) = branch_room(13013, 1, 50)?;
    let pos = [321, 230, 150];
    let net = passive_network(0);
    for remote in [true, false] {
        for right in [true, false] {
            for index in [30560, 30561] {
                let mut world = ObjectWorld::default();
                world.remote = remote;
                world.create_stationary(
                    Arc::new(ObjectDefinition::load(pvf, index)?),
                    pos,
                    right,
                    0,
                    0,
                    (net, Some(66)),
                )?;
                let active = if index == 30560 {
                    vec![0, 239, 240, 480, 720]
                } else {
                    vec![0, 399, 400, 480]
                };
                for now in active {
                    world.advance(now, pos, true)?;
                    let o = world.instances.first().context("提前销毁")?;
                    if index == 30560 {
                        if now == 0 {
                            assert_eq!(world.effects.len(), 1);
                        }
                        assert!(!o.attack_boxes().is_empty());
                    } else {
                        assert_eq!(o.object_layers().len(), 1, "冰柱附层 {now}");
                        assert_eq!(o.attack_boxes().is_empty(), now < 400);
                        assert_eq!(o.position()[2] < pos[2], now > 400);
                    }
                    assert!(
                        world.effects.iter().all(|e| e.right == right
                            && e.position == [321, 230, 0]
                            && e.independent)
                    );
                }
                world.advance(721, pos, true)?;
                if index == 30561 {
                    assert_eq!(world.effects.len(), 2);
                    assert!(
                        world.effects.iter().all(|e| e.right == right
                            && e.position == [321, 230, 0]
                            && e.independent)
                    );
                }
                assert_eq!(
                    world
                        .take_messages()
                        .iter()
                        .filter(|m| m.opcode == DESTROY_OBJECT)
                        .count(),
                    usize::from(!remote)
                );
                assert_eq!(
                    world.instances.iter().any(|o| !o.dead),
                    index == 30560 && remote
                );
            }
        }
    }
    Ok(())
}

/// 巨像原槽三的三道地震经过同一动作的创建表，起身波接收者不能挡住或放宽声明。
#[test]
fn colossus_waves() -> Result<()> {
    let (pvf, room, mut host, group) = branch_room(13005, 0, 48)?;
    let (_, _, mut peer, _) = branch_room(13005, 0, 48)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let [x, y, _] = host.monsters[0].position();
    let mut local = actor(pvf, 11, [x + 90, y, 0])?;
    let mut remote = actor(pvf, 22, [x + 140, y, 0])?;
    for (m, p) in [
        (&mut host.monsters[0], &mut local),
        (&mut peer.monsters[0], &mut remote),
    ] {
        p.runtime.hit_enabled = false;
        m.set_master(Some(11), 0);
        m.right = true;
        m.control.target = Some(crate::action::Key::Character([0x111, 11]));
        m.switch(State::Attack(m.data.attack_slot(3).unwrap()), 0)?;
    }
    let mut waves = vec![];
    for now in (0..=2000).step_by(20) {
        local.runtime.resources.now_ms = now;
        host.update(&mut local, &room.collision, now, &[&remote])?;
        for msg in std::mem::take(&mut host.summons.created) {
            if msg.opcode == DO_BEHAVIOR {
                let packet = BehaviorPacket::decode_body(&msg.body)?;
                assert!(peer.receive_monster_behavior(11, &packet, now)?);
                continue;
            }
            if msg.opcode != CREATE_PASSIVE_OBJECT {
                continue;
            }
            let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
            assert_eq!(p.index, 30022);
            assert_eq!(peer.receive_get_up(11, &p, now)?, None);
            let mut wrong = p.clone();
            wrong.parameter += 1;
            assert!(!peer.receive_monster_creation(
                11,
                p.owner.unwrap(),
                p.identity,
                &wrong.message(),
                now,
                &remote.objects
            )?);
            assert!(peer.receive_monster_creation(
                11,
                p.owner.unwrap(),
                p.identity,
                &msg,
                now,
                &remote.objects
            )?);
            assert!(!peer.receive_monster_creation(
                11,
                p.owner.unwrap(),
                p.identity,
                &msg,
                now,
                &remote.objects
            )?);
            waves.push(p.position[0] as i32 - x);
        }
        if waves.len() == 3 {
            break;
        }
    }
    assert_eq!(waves, [80, 180, 280]);
    Ok(())
}

/// 1028 经怪物 ACT 创建时命中后保留，下一次更新在原表内产生 48012 和 1029，错误的变体不占用接收次数。
#[test]
fn dropping_rock_trigger() -> Result<()> {
    let (pvf, room, mut host, group) = branch_room(13013, 1, 50)?;
    let (_, _, mut peer, _) = branch_room(13013, 1, 50)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut remote = actor(pvf, 22, [450, 240, 0])?;
    let net = passive_network(0);
    let def = Arc::new(ObjectDefinition::load(pvf, 1028)?);
    let packet = (0..=u16::MAX)
        .map(|random_seed| HitPacket {
            attacker: [net, 19],
            target: [0x111, 22],
            contact_x_bits: 450f32.to_bits(),
            contact_remaining: [240, 0, 1, 1, 1],
            stuck: false,
            random_seed,
        })
        .find(|p| {
            crate::random::room_random(
                crate::combat::hit_receive::hit_receive_seed(p) as u32,
                0x9350,
                100,
            ) < 30
        })
        .unwrap();
    for (b, is_remote) in [(&mut host, false), (&mut peer, true)] {
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 0);
        let id = m.identity();
        let world = &mut m.objects;
        world.remote = is_remote;
        world.stationary_with_binding(
            crate::passive_object::ObjectSpawn {
                definition: def.clone(),
                level: 0,
                master: Some(crate::action::Key::Monster(id)),
            },
            [450, 240, 0],
            true,
            0,
            Some((net, Some(19))),
        )?;
        world.remote = false;
        let o = &mut world.instances[0];
        assert!(o.has_native_contact());
        o.native_notified_hit(&packet, 1)?;
        assert!(!o.dead);
        world.advance_on_map(20, [450, 240, 0], true, Some(&room.collision))?;
    }
    let world = &mut host.monsters[0].objects;
    assert!(!world.instances.iter().any(|o| o.definition.index == 1028));
    let mut count = 0;
    for msg in world.take_messages() {
        if msg.opcode != CREATE_PASSIVE_OBJECT {
            continue;
        }
        let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
        assert_eq!(p.owner, Some([net, 19]));
        assert!(matches!(p.index, 48012 | 1029));
        let mut bad = p.clone();
        bad.parameter = 8;
        assert_eq!(
            peer.receive_device_creation(11, None, &mut remote.objects, &bad, 20)?,
            Some(false)
        );
        assert_eq!(
            peer.receive_device_creation(11, None, &mut remote.objects, &p, 20)?,
            Some(true)
        );
        assert_eq!(
            peer.receive_device_creation(11, None, &mut remote.objects, &p, 20)?,
            Some(false)
        );
        count += 1;
    }
    assert_eq!(count, world.instances.len());
    assert_eq!(count + 1, peer.monsters[0].objects.instances.len());
    Ok(())
}

/// 由原 Action.ai 选择，覆盖满血、半血以下、近中远区间及任务模板缺少第十二槽的分支。
#[test]
fn attack_ranges() -> Result<()> {
    for (map, row, level, cases) in [
        (
            13005,
            0,
            48,
            vec![
                (100, 90, 5, Some(3)),
                (100, 90, 31, Some(0)),
                (100, 300, 0, None),
                (49, 300, 0, Some(2)),
                (49, 90, 95, Some(5)),
            ],
        ),
        (
            13008,
            4,
            48,
            vec![
                (100, 60, 0, Some(0)),
                (100, 200, 10, Some(1)),
                (100, 200, 30, Some(2)),
                (49, 200, 90, Some(3)),
            ],
        ),
        (
            13013,
            1,
            50,
            vec![
                (100, 60, 5, Some(8)),
                (100, 60, 20, Some(9)),
                (100, 60, 40, Some(0)),
                (100, 60, 55, Some(1)),
                (100, 60, 70, Some(2)),
                (100, 60, 80, Some(3)),
                (100, 160, 15, Some(5)),
                (100, 160, 50, Some(10)),
                (100, 160, 80, Some(12)),
                (100, 250, 30, Some(11)),
                (100, 250, 75, Some(4)),
            ],
        ),
        (
            13058,
            1,
            50,
            vec![(100, 160, 80, None), (100, 250, 75, Some(4))],
        ),
    ] {
        let (_, _, mut battle, _) = branch_room(map, row, level)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        m.switch(State::Waiting, 0)?;
        m.right = true;
        let [x, y, _] = m.position();
        for (i, (hp, distance, roll, expected)) in cases.into_iter().enumerate() {
            m.hp = m.max_hp() * hp / 100;
            let target = [x + distance, y, 0];
            let mut rolls = [0, roll].into_iter();
            let selected = m.decide_attack(
                target,
                0,
                5000 + 5000 * i as i32,
                || rolls.next().unwrap_or_default(),
                |m, q| m.query(q, target),
            );
            assert_eq!(
                selected.map(|index| m.data.skills[index].index),
                expected,
                "map={map} hp={hp} dx={distance} 随机数={roll}"
            );
        }
    }
    Ok(())
}

/// 6952E5 从父物件取实际附加字节。测试原怪物 PTL 穿过地面，后继不读取未提供的角色蓄力。
#[test]
fn buster_explosion() -> Result<()> {
    let (pvf, room, _, _) = branch_room(13013, 1, 50)?;
    let net = passive_network(0);
    let pos = [810, 234, 300];
    let def = Arc::new(ObjectDefinition::load(pvf, 23013)?);
    let particle = crate::passive_object::load_motion(
        pvf,
        "monster/newmonsters/gbl/isadora/particle/shootingstarpath.ptl",
    )?;
    let mut host = ObjectWorld::default();
    let mut peer = ObjectWorld::default();
    let mut scene = crate::particle_scene::ParticleScene::default();
    let mut count = 0;
    let mut trail = false;
    let mut explosion = false;
    for (world, remote) in [(&mut host, false), (&mut peer, true)] {
        world.remote = remote;
        world.spawn_registered(
            crate::passive_object::ObjectSpawn {
                definition: def.clone(),
                level: 45,
                master: Some(crate::action::Key::Monster([0x211, 10000])),
            },
            Some(particle.clone()),
            crate::passive_object::moving::initial_motion(
                &crate::passive_object::moving::movement(&particle, pos, false)?,
                0,
            ),
            false,
            Some((net, Some(10))),
        )?;
        world.remote = false;
    }
    for now in (0..2500).step_by(20) {
        for world in [&mut host, &mut peer] {
            world.advance_on_map(now, pos, true, Some(&room.collision))?;
        }
        for o in &mut host.instances {
            let before = scene.particles.len();
            scene.advance_motion_emitters(o, now)?;
            if scene.particles.len() > before {
                trail |= o.definition.index == 23013;
                explosion |= o.definition.index == 23014;
            }
        }
        for m in host.take_messages() {
            if m.opcode != CREATE_PASSIVE_OBJECT {
                continue;
            }
            let p = StationaryObjectPacket::<0>::decode_body(&m.body)?;
            assert_eq!(p.owner, Some([net, 10]));
            assert_eq!((p.index, p.parameter, p.position[2]), (23014, 45, 0));
            let mut wrong = p.clone();
            wrong.position[2] = 1;
            assert_eq!(
                peer.receive_registered_child(pvf, &wrong, now)?,
                Some(false)
            );
            assert_eq!(peer.receive_registered_child(pvf, &p, now)?, Some(true));
            assert_ne!(peer.receive_registered_child(pvf, &p, now)?, Some(true));
            count += 1;
        }
        assert!(peer.take_messages().is_empty());
    }
    assert!(trail && explosion);
    assert_eq!(count, 1);
    Ok(())
}

/// 走原始攻击槽和 16h 召唤流程，不能在怪物摆放表中改写成未声明的精灵。
fn cast_child(map: u16, row: u8, level: u8, slot: usize) -> Result<Monster> {
    let (pvf, room, mut b, _) = branch_room(map, row, level)?;
    b.install_control(11, None, 0);
    let m = &mut b.monsters[0];
    let owner = m.identity();
    let [x, y, _] = m.position();
    let mut p = actor(pvf, 11, [x + 60, y, 0])?;
    p.runtime.hit_enabled = false;
    m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
    for now in (0..5000).step_by(20) {
        p.runtime.resources.now_ms = now;
        b.update(&mut p, &room.collision, now, &[])?;
        b.resolve_act_summons(pvf, &room.collision, &mut p, now)?;
        if b.monsters.len() > 1 {
            break;
        }
    }
    let spirit = b.monsters.get_mut(1).context("召唤未交付")?;
    assert_eq!(spirit.source(), Some(owner));
    Ok(b.monsters.remove(1))
}

/// 通过实际 ACT 召唤，检查 16h 的来源、精灵原装备和入口，蓝章鱼保留两个空动作后的原槽。
#[test]
fn summoned_monsters() -> Result<()> {
    for (map, row, level, slot, child) in [
        (13005, 0, 48, 5, 60100),
        (13013, 1, 50, 5, 60103),
        (13058, 1, 50, 10, 60115),
    ] {
        let mut spirit = cast_child(map, row, level, slot)?;
        assert_eq!(spirit.info.monster_index, child);
        if child == 60100 {
            assert!(spirit.starfish_actor());
            assert!(spirit.data.attack_slot(2).is_some() && spirit.data.attack_slot(3).is_some());
            continue;
        }
        let glow = if child == 60103 {
            "magewaterglow"
        } else {
            "magelightglow"
        };
        assert!(
            spirit.layers().iter().any(|s| s.contains(glow)),
            "{:?}",
            spirit.layers()
        );
        assert!(spirit.data.lower_spirit.is_some());
        assert_eq!(spirit.data.naias.is_some(), child == 60103);
        if child == 60103 {
            spirit.switch(State::Down, 5000)?;
            assert!(
                spirit
                    .objects
                    .effects
                    .iter()
                    .any(|e| e.path == "monster/spirit/wateranimation/die.ani" && e.independent)
            );
            assert!(
                spirit
                    .object_audio()
                    .any(|(_, tag)| tag == Some("WATERSOUL_DIE"))
            );
        }
    }
    Ok(())
}

/// Telleport2 的 23001 使用移动 15h，吞食时只有二十行的 WarpOnDamage 不能把 32 级钳制到末行。
#[test]
fn isadora_decoy() -> Result<()> {
    let (pvf, room, mut host, group) = branch_room(13013, 1, 50)?;
    let (_, _, mut peer, _) = branch_room(13013, 1, 50)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let [x, y, _] = host.monsters[0].position();
    let mut local = actor(pvf, 11, [x + 90, y, 0])?;
    let mut remote = actor(pvf, 22, [x + 140, y, 0])?;
    for (m, p) in [
        (&mut host.monsters[0], &mut local),
        (&mut peer.monsters[0], &mut remote),
    ] {
        p.runtime.hit_enabled = false;
        m.set_master(Some(11), 0);
        m.right = true;
        m.control.target = Some(crate::action::Key::Character([0x111, 11]));
        m.switch(State::Attack(m.data.attack_slot(7).unwrap()), 0)?;
    }
    let mut id = None;
    for now in (0..=200).step_by(20) {
        local.runtime.resources.now_ms = now;
        host.update(&mut local, &room.collision, now, &[&remote])?;
        for msg in std::mem::take(&mut host.summons.created) {
            if msg.opcode == DO_BEHAVIOR {
                let packet = BehaviorPacket::decode_body(&msg.body)?;
                assert!(peer.receive_monster_behavior(11, &packet, now)?);
                continue;
            }
            if msg.opcode != CREATE_PASSIVE_OBJECT {
                continue;
            }
            let Ok(p) = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body) else {
                continue;
            };
            assert_eq!(
                (p.index, p.parameter, p.motion.position[2]),
                (23001, 32, 100)
            );
            assert!(peer.receive_monster_creation(
                11,
                p.owner,
                p.identity,
                &msg,
                now,
                &remote.objects
            )?);
            id = Some(p.identity);
        }
        if id.is_some() {
            break;
        }
    }
    let id = id.context("未发出瞬移替身")?;
    for (b, p) in [(&mut host, &mut local), (&mut peer, &mut remote)] {
        let o = b.monsters[0]
            .objects
            .instances
            .iter()
            .find(|o| o.network_identity() == Some(id))
            .context("替身未登记")?;
        let (duration, changes) = o.decoy_spirit_changes().context("怪物来源缺少技能表")?;
        assert_eq!(duration, 0);
        assert_eq!(changes.len(), 4);
        assert!(changes.iter().all(|v| v.value == 0.));
        let mut spirit = cast_child(13013, 1, 50, 5)?;
        assert_eq!(
            spirit.receive_ador_decoy_state(17, &id.map(i32::from), 5000)?,
            Some(true)
        );
        assert_eq!(spirit.receive_ador_decoy_state(18, &[], 5020)?, Some(true));
        b.monsters.push(spirit);
        b.consume_ador_decoys(p, &[], 5020)?;
        assert!(b.monsters[1].changes.is_empty());
        assert!(
            !b.monsters[0]
                .objects
                .instances
                .iter()
                .any(|o| o.network_identity() == Some(id) && !o.dead)
        );
    }
    Ok(())
}

/// 仅指定摆放行、原难度、随机种子和角色输入。怪物的初始状态、冷却、目标及攻击事件全部由战斗推进。
struct Encounter {
    room: Room,
    b: Battle,
    p: PlayerCharacter,
    scene: crate::particle_scene::ParticleScene,
    devices: crate::input::BindingInputContext,
    shortcut_at: Option<i32>,
    consumption: Option<i32>,
}

impl Encounter {
    /// 角色使用基础鬼剑士、快捷键施放无色技能的阿修罗或光电鳗测试用的元素师。
    fn start(map: u16, row: u8, difficulty: u8, cube_at: Option<i32>) -> Result<Self> {
        Self::with_player(map, row, difficulty, cube_at, false)
    }

    /// 按通知 29 的直接摆放和 DGN 难度建房，后续参与者经正式召唤入口加入。
    fn with_player(
        map: u16,
        row: u8,
        difficulty: u8,
        shortcut_at: Option<i32>,
        mage: bool,
    ) -> Result<Self> {
        let (pvf, maps) = branch_data();
        let (_, mut room, _, _) = branch_room(map, row, 48)?;
        let dgn = dnf_pvf::town::dungeon::DungeonScript::load(pvf, 110)?;
        room.monster_difficulty = MonsterDifficulty::new(&dgn, difficulty)?;
        room.monster_difficulty.dungeon_index = Some(110);
        let MapInfo::Create(info) = &mut room.start.info else {
            unreachable!()
        };
        if matches!(map, 13013 | 13058) {
            info.monsters[0].monster_type = 3;
            info.monsters[0].monster_level = 50;
        }
        if map == 13001 {
            // 参考服活动 36 追加同一 list_index 的独立记录。保留同位置常驻怪的入场动作。
            let mut event = info.monsters[0].clone();
            event.monster_index = 61728;
            event.monster_unique_id += 1;
            info.monsters.push(event);
        }
        let mut b = Battle::load(pvf, maps, &room, false, 0)?;
        b.install_control(11, None, 0);
        let (job, weapon, growth) = if mage {
            (3, 4, 1)
        } else if shortcut_at.is_some() {
            (0, 1, 4)
        } else {
            (0, 5, 0)
        };
        let mut p = PlayerCharacter::load_job(
            pvf,
            job,
            b.monsters[0].position().map(|v| v as f32),
            weapon,
            0,
            60,
            growth,
        )?;
        p.runtime.network_identity = Some([0x111, 11]);
        p.runtime.damage.clock = || 0;
        // 提高角色生存及普攻伤害，半血阶段由实际普攻打入，保留怪物的防御、受击、回血和硬直。
        if mage {
            p.install_skills(pvf, &[[17, 1]])?;
            Self::bind_shortcut(&mut p, 17)?;
        } else if shortcut_at.is_some() {
            Self::cube_skill(pvf, &mut p)?;
        } else {
            p.runtime.attributes.weapon_attack[0].add_base(1400);
        }
        p.runtime.damage.random.borrow_mut().seed = 123;
        p.runtime.attributes.set_base("[hp max]", 1_000_000)?;
        p.runtime.assign_hp(1_000_000, true);
        Ok(Self {
            room,
            b,
            p,
            scene: Default::default(),
            devices: Default::default(),
            shortcut_at,
            consumption: None,
        })
    }

    /// 同波动阵正式快捷键测试，角色从物品栏消耗材料，交给公共事件入口。
    fn cube_skill(pvf: &Archive, p: &mut PlayerCharacter) -> Result<()> {
        p.install_skills(pvf, &[[47, 1], [57, 1]])?;
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                id: 3037,
                slot: 169,
                additional: 5,
                ..Default::default()
            });
        Self::bind_shortcut(p, 57)
    }

    /// 从已学技能中取出验证使用的技能，交由正式的快捷输入和冷却入口。
    fn bind_shortcut(p: &mut PlayerCharacter, index: i32) -> Result<()> {
        let entries = &mut p.runtime.skill_input.entries;
        let i = entries
            .iter()
            .position(|s| *s == Some(index))
            .context("缺少快捷技能")?;
        entries.swap(i, 0);

        Ok(())
    }

    /// 持续按给定距离陪跑。角色受击与出手均走原碰撞，包含实际存活的怪物和召唤物快照。
    fn step(&mut self, now: i32, follow: usize, distance: i32, swing: bool) -> Result<()> {
        let (pvf, _) = branch_data();
        let m = &self.b.monsters[follow];
        let [x, y, _] = m.position();
        let map = &self.room.collision;
        let dx = if swing || m.right {
            distance
        } else {
            -distance
        };
        let bound = map.columns() as i32 * 16 - 1;
        let xx = if (0..=bound).contains(&(x + dx)) {
            x + dx
        } else {
            x - dx
        };
        let target = [xx, y, 0];
        for (axis, n) in self.p.runtime.physics.axes.iter_mut().take(2).zip(target) {
            axis.position = n as f32;
        }
        let mut keys = BTreeSet::new();
        use crate::character::input::LogicalKey;
        if swing {
            keys.insert(if xx < x {
                LogicalKey::Right
            } else {
                LogicalKey::Left
            } as i32);
            if now % 240 < 100 {
                keys.insert(LogicalKey::Attack as i32);
            }
        }
        if let Some(at) = self.shortcut_at {
            let b = &mut self.p.skill_environment.bindings;
            self.devices.primary.set_key(b.shortcuts[0], now == at);
            keys.extend(b.sample(&mut self.devices, &mut self.p.runtime, true));
        }
        self.p.update(now, &keys, Some(map))?;
        self.p.apply_notifications(None)?;
        if self.p.skill_environment.inventory.take_request().is_some() {
            assert!(
                self.p
                    .cube_events
                    .get_mut()
                    .iter()
                    .any(|(count, _)| *count >= 1)
            );
            self.consumption = Some(now);
        }
        let mut candidates = vec![super::scasa::character(11, 0, self.p.runtime.position())];
        candidates.extend(self.b.monsters.iter().filter_map(Monster::object_candidate));
        self.p
            .objects
            .install_scene([0x111, 11], false, candidates.into());
        self.b.update(&mut self.p, map, now, &[])?;
        assert!(self.p.cube_events.get_mut().is_empty());
        self.b
            .resolve_monster_summons(pvf, map, &mut self.p, &mut self.scene, now)?;
        self.b.resolve_zealots(pvf, map, &mut self.p, now)?;
        Ok(())
    }
}

/// 只读取当前实际发动的原槽序号，跳过空动作不使蓝章鱼的滚动前移。
fn observed_slot(m: &Monster) -> Option<usize> {
    match m.state {
        State::Attack(i) => Some(m.data.skills[i].index),
        _ => None,
    }
}

/// 同一行的常驻怪与黄金哥布林各自入场，远处无攻击，近处由黄金哥布林自己的动作产生攻击框。
#[test]
fn natural_golden_goblin_entrance() -> Result<()> {
    let mut e = Encounter::start(13001, 0, 0, None)?;
    let mobs = &e.b.monsters;
    assert_eq!(mobs.len(), 2);
    assert_eq!(mobs[0].position(), mobs[1].position());
    assert_eq!(mobs[0].position()[2], 0);
    assert!(mobs[0].data.come_in.is_some());
    assert!(mobs[1].data.come_in.is_none());
    for now in (0..=14000).step_by(20) {
        e.step(now, 1, if now < 4000 { 160 } else { 50 }, false)?;
        let m = &e.b.monsters[1];
        if let Some(slot) = observed_slot(m) {
            assert!(now >= 4000);
            assert_eq!(slot, 0);
            if let Some(f) = m.animation.frame
                && m.data.skills[0].attack_at(m.attack_body(), f).is_some()
                && !m.animation.clip.frames[f].attack_boxes.is_empty()
            {
                return Ok(());
            }
        }
    }
    anyhow::bail!("黄金哥布林未产生有效攻击帧")
}

/// 角色在原攻击矩形以外按快捷键施放消耗无色的波动阵，再近身普通攻击。全部四档分别检查两份事件脚本。
#[test]
fn natural_isadora_events() -> Result<()> {
    let mut failed = Vec::new();
    for map in [13013, 13058] {
        for difficulty in 0..=3 {
            let mut valid = false;
            // 高难度冲刺有机会打断整段普攻。各轮独立进图，必须观测到角色攻击历史才计入样本。
            for (seed, distance) in [(123, -45), (79, 35), (321, -65), (17, 60)] {
                let mut e = Encounter::start(map, 1, difficulty, Some(2120))?;
                e.p.runtime.damage.random.borrow_mut().seed = seed;
                let expected = map == 13058 && difficulty > 0;
                let mut seen = BTreeSet::new();
                let mut effects = vec![];
                let mut contact = false;
                let mut warp = false;
                for now in (0..=20000).step_by(20) {
                    let swing = now >= 5400;
                    let dx = if swing { distance } else { 470 };
                    e.step(now, 0, dx, swing)?;
                    let m = &e.b.monsters[0];
                    let slot = observed_slot(m);
                    assert!(
                        !matches!(slot, Some(6 | 12)),
                        "map={map} rank={difficulty} t={now}"
                    );
                    let hit =
                        e.p.runtime
                            .resources
                            .motions
                            .hit_history
                            .objects
                            .contains(&m.hit_key());
                    contact |= hit;
                    if slot == Some(7) && !warp {
                        assert!(
                            swing && hit && expected,
                            "map={map} rank={difficulty} t={now}"
                        );
                        warp = true;
                    }
                    for o in &m.objects.instances {
                        if matches!(o.definition.index, 8554 | 23001) && seen.insert(o.id) {
                            if o.definition.index == 23001 {
                                assert_eq!(o.level, 32);
                                assert!(o.particle.is_some());
                            }
                            effects.push((o.definition.index, o.position()));
                        }
                    }
                    if effects.len() >= 3 || (!expected && contact && now > 10000) {
                        break;
                    }
                }
                eprintln!(
                    "伊沙杜拉 {map} 难度 {difficulty} 种子 {seed} 消耗 {:?} 普攻接触 {contact} 瞬移 {effects:?}",
                    e.consumption
                );
                assert_eq!(e.consumption, Some(2120));
                if !contact || warp != expected {
                    continue;
                }
                if expected {
                    assert_eq!(
                        effects.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
                        [8554, 23001, 8554]
                    );
                    assert_eq!(&effects[0].1[..2], &effects[1].1[..2]);
                    // TELEPORT 的随机点可能被地图拒绝。只把实际换位且在新位置重建特效的一轮计作成功。
                    assert_eq!(effects[2].1, e.b.monsters[0].position());
                    if effects[0].1 == effects[2].1 {
                        continue;
                    }
                } else {
                    assert!(effects.is_empty());
                }
                valid = true;
                break;
            }
            if !valid {
                failed.push((map, difficulty));
            }
        }
    }
    assert!(failed.is_empty(), "未触发 {failed:?}");
    Ok(())
}

/// 任务领主先自行召唤精灵，遭普攻后瞬移。精灵须自行绑定并在 10 秒的 PTL 期限前吞食原草人。
#[test]
fn natural_decoy_meal() -> Result<()> {
    let mut e = Encounter::start(13058, 1, 1, None)?;
    let mut decoy = None;
    let mut followers = BTreeSet::new();
    for now in (0..=25000).step_by(20) {
        e.step(now, 0, if now < 7000 { 150 } else { -45 }, now >= 7000)?;
        let owner = &e.b.monsters[0];
        if decoy.is_none()
            && let Some(o) = owner
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == 23001)
        {
            assert_eq!(observed_slot(owner), Some(7));
            decoy = Some((now, o.id));
        }
        let Some((born, id)) = decoy else {
            continue;
        };
        for child in e.b.monsters.iter().skip(1) {
            match child.state {
                State::Spirit(17) => {
                    followers.insert(child.identity());
                }
                State::Spirit(18) => {
                    assert!(followers.contains(&child.identity()));
                    assert_eq!(child.source(), Some(owner.identity()));
                    assert!(child.changes.is_empty());
                    assert!(now - born < 10000);
                    assert!(
                        !owner
                            .objects
                            .instances
                            .iter()
                            .any(|o| o.id == id && !o.dead)
                    );
                    eprintln!(
                        "草人交付 {born} ms，精灵 {} 吞食 {now} ms",
                        child.info.monster_index
                    );
                    return Ok(());
                }
                _ => {}
            }
        }
    }
    anyhow::bail!("草人 {decoy:?}，追赶精灵 {followers:?} 未能完成吞食")
}

/// 冲刺真实命中后检查左右移动弹。两种攻击的投射物来自各自的成功回调。
#[test]
fn natural_isadora_dash() -> Result<()> {
    for map in [13013, 13058] {
        let mut e = Encounter::start(map, 1, 0, None)?;
        let mut pairs = BTreeSet::new();
        let mut seen = BTreeSet::new();
        let mut health = None;
        for now in (0..=48000).step_by(20) {
            let prev = e.p.runtime.hp.value;
            e.step(now, 0, 50, false)?;
            let m = &e.b.monsters[0];
            let Some(slot @ (8 | 9)) = observed_slot(m) else {
                health = None;
                continue;
            };
            let start = *health.get_or_insert(prev);
            let mut heights = vec![];
            for o in &m.objects.instances {
                if o.definition.index == 8508 && seen.insert(o.id) {
                    assert_eq!(o.level, if slot == 8 { 45 } else { 40 });
                    assert!(o.particle.is_some());
                    heights.push(o.position()[2]);
                }
            }
            if !heights.is_empty() {
                assert!(
                    e.p.runtime.hp.value < start,
                    "map={map} slot={slot} t={now}"
                );
                assert!(heights.chunks(2).all(|v| v == [30, 80]));
                pairs.insert(slot);
            }
            if pairs.len() == 2 {
                break;
            }
        }
        assert_eq!(pairs, BTreeSet::from([8, 9]), "map={map}");
    }
    Ok(())
}

/// 两种领主均经法阵建立原召唤物。先给精灵两个攻击距离，最后拉远至精灵爆炸矩形。
#[test]
fn natural_spirit_bomb() -> Result<()> {
    for map in [13013, 13058] {
        let mut casts = BTreeSet::new();
        let mut attacks = BTreeSet::new();
        let mut falling = false;
        let mut wave = false;
        let mut exploded = 0;
        let mut stars = [0; 2];
        let mut rock = false;
        let required = BTreeSet::from([(60103, 0), (60103, 1), (60115, 0)]);
        // 精灵可能刚出生就受到献祭。分场观测两种精灵各自有机会出手后的结果，每一波仍按同一场的存活数断言。
        'rooms: for (seed, first) in [(123, 60103), (79, 60115), (321, 60103), (17, 60115)] {
            let mut e = Encounter::start(map, 1, 0, None)?;
            e.p.runtime.damage.random.borrow_mut().seed = seed;
            let mut seen = BTreeSet::new();
            for now in (0..=60000).step_by(20) {
                let alive = |id| {
                    e.b.monsters
                        .iter()
                        .position(|m| m.info.monster_index == id && m.hp > 0)
                };
                let (follow, distance) = if now < 15000 {
                    (0, 145)
                } else if let Some(i) = alive(60115).filter(|_| first == 60115 && now < 22000) {
                    (i, 55)
                } else if let Some(i) = alive(60103).filter(|_| now < 32000) {
                    (i, if now < 22000 { 60 } else { 175 })
                } else if let Some(i) = alive(60115).filter(|_| now < 39000) {
                    (i, 65)
                } else {
                    (0, 248)
                };
                let before =
                    e.b.monsters
                        .iter()
                        .skip(1)
                        .filter(|m| m.hp > 0)
                        .map(Monster::identity)
                        .collect::<Vec<_>>();
                e.step(now, follow, distance, false)?;
                let owner = &e.b.monsters[0];
                if let Some(slot) = observed_slot(owner) {
                    casts.insert(slot);
                }
                for m in e.b.monsters.iter().skip(1) {
                    assert_eq!(m.source(), Some(owner.identity()));
                    let id = m.info.monster_index;
                    assert!(matches!(id, 60103 | 60115));
                    if let Some(slot) = observed_slot(m) {
                        attacks.insert((id, slot));
                    }
                    wave |= id == 60103
                        && m.objects
                            .instances
                            .iter()
                            .any(|o| o.definition.index == 30094);
                }
                let mut hits = [0; 2];
                for o in &owner.objects.instances {
                    falling |= o.definition.index == 30561
                        && o.position()[2] < 150
                        && !o.attack_boxes().is_empty();
                    if !seen.insert(o.id) {
                        continue;
                    }
                    match o.definition.index {
                        1028 => rock = true,
                        23013 => stars[0] += 1,
                        23014 => stars[1] += 1,
                        30560 => hits[0] += 1,
                        30561 => {
                            assert_eq!(o.level, 40);
                            hits[1] += 1;
                        }
                        _ => {}
                    }
                }
                if hits != [0, 0] {
                    assert_eq!(observed_slot(owner), Some(11));
                    assert!(!before.is_empty());
                    assert_eq!(hits, [before.len() * 2; 2]);
                    assert!(
                        e.b.monsters
                            .iter()
                            .filter(|m| before.contains(&m.identity()))
                            .all(|m| m.hp <= 0)
                    );
                    exploded += before.len();
                }
                if exploded > 0
                    && falling
                    && wave
                    && rock
                    && attacks == required
                    && (map != 13013 || stars[1] >= 5)
                    && stars[0] == stars[1]
                {
                    break 'rooms;
                }
            }
        }
        eprintln!(
            "伊沙杜拉 {map} 原槽 {casts:?}，精灵 {attacks:?} 冰波 {wave} 爆炸 {exploded} 下落 {falling} 星弹 {stars:?}"
        );
        assert!(casts.is_superset(&BTreeSet::from([4, 5, 10, 11])));
        assert_eq!(attacks, required);
        assert!(wave && rock && exploded > 0 && falling);
        if map == 13013 {
            assert!(casts.contains(&12));
            assert!(stars[0] >= 5);
            assert_eq!(stars[0], stars[1]);
        } else {
            assert!(!casts.contains(&12));
            assert_eq!(stars, [0, 0]);
        }
    }
    Ok(())
}

/// 半血分支由角色实际击伤触发。验证三种书阵每一本的二次发射时刻和攻击框。
#[test]
fn natural_chief_books() -> Result<()> {
    let mut e = Encounter::start(13008, 4, 0, None)?;
    let mut seen = BTreeSet::new();
    let mut casts = BTreeMap::new();
    let mut due = BTreeMap::new();
    let mut launched = 0;
    for now in (0..=48000).step_by(20) {
        let m = &e.b.monsters[0];
        let swing = m.hp > m.max_hp() / 2;
        e.step(
            now,
            0,
            if swing {
                -45
            } else if now < 9000 {
                350
            } else {
                150
            },
            swing,
        )?;
        let m = &e.b.monsters[0];
        for o in &m.objects.instances {
            if !seen.insert(o.id) {
                continue;
            }
            match o.definition.index {
                8415 => {
                    let slot = observed_slot(m).context("书本缺少所属施法")?;
                    if slot == 3 {
                        assert!(m.hp < m.max_hp() / 2);
                    }
                    *casts.entry(slot).or_insert(0) += 1;
                    *due.entry(now + 1500).or_insert(0) += 1;
                }
                8414 => {
                    assert!(!o.attack_boxes().is_empty());
                    let remaining = due.get_mut(&now).context("没有对应的 8415")?;
                    *remaining -= 1;
                    if *remaining == 0 {
                        due.remove(&now);
                    }
                    launched += 1;
                }
                _ => {}
            }
        }
        assert!(!due.contains_key(&now), "到期书本没有发射 {now}");
        if casts.len() == 3
            && due.is_empty()
            && casts
                .iter()
                .all(|(k, n)| n % if *k == 3 { 12 } else { 5 } == 0)
        {
            break;
        }
    }
    eprintln!("馆长书阵 {casts:?}，实际发射 {launched}");
    assert_eq!(casts.keys().copied().collect::<Vec<_>>(), [1, 2, 3]);
    assert!(due.is_empty());
    assert_eq!(casts.values().copied().sum::<i32>(), launched);
    assert_eq!([casts[&1] % 5, casts[&2] % 5, casts[&3] % 12], [0; 3]);
    Ok(())
}

/// 巨像先经普通攻击降血，检查波动、实际附加的三项属性、召唤物的来源和后续滚动。
#[test]
fn natural_colossus() -> Result<()> {
    let mut e = Encounter::start(13005, 0, 0, None)?;
    let mut casts = BTreeSet::new();
    let mut rolls = BTreeSet::new();
    let mut waves = BTreeSet::new();
    let mut rates = [100; 3];
    for now in (0..=60000).step_by(20) {
        let m = &e.b.monsters[0];
        let swing = m.hp > m.max_hp() / 2;
        let (follow, dx) = if swing {
            (0, -45)
        } else if let Some(i) =
            e.b.monsters
                .iter()
                .position(|m| m.info.monster_index == 60100 && m.hp > 0)
        {
            (i, 90)
        } else {
            (0, 150)
        };
        e.step(now, follow, dx, swing)?;
        let owner = &e.b.monsters[0];
        if let Some(slot) = observed_slot(owner) {
            if matches!(slot, 2 | 5) && !casts.contains(&slot) {
                assert!(owner.hp <= owner.max_hp() / 2);
            }
            casts.insert(slot);
        }
        for o in owner
            .objects
            .instances
            .iter()
            .filter(|o| o.definition.index == 30022)
        {
            waves.insert(o.id);
        }
        // ACT [hit recovery] 的原名映射到 30，怪物受击恢复读取 34，不能把两者混用。
        rates = [10, 11, 34].map(|i| owner.equipment_value(i, 100));
        if rates[0] > 100 {
            let actual = owner
                .act_attributes
                .iter()
                .flat_map(|a| a.changes())
                .map(|c| (c.kind, c.percent, c.value as i32))
                .collect::<Vec<_>>();
            assert_eq!(actual, [(10, true, 80), (11, true, 80), (30, true, 10000)]);
        }
        for child in e.b.monsters.iter().skip(1) {
            assert_eq!(child.source(), Some(owner.identity()));
            assert_eq!(child.info.monster_index, 60100);
            if let Some(slot) = observed_slot(child) {
                rolls.insert(slot);
            }
        }
        if rates[0] > 100 && !rolls.is_empty() && waves.len() >= 3 {
            break;
        }
    }
    eprintln!(
        "巨像原槽 {casts:?}，地震 {} 能力 {rates:?} 蓝章鱼 {rolls:?}",
        waves.len()
    );
    assert_eq!(casts, BTreeSet::from([0, 2, 3, 5]));
    assert!(waves.len() >= 3);
    let speed = (100.0 * f64::from(1.0_f32 + 80.0 * 0.01)) as i32;
    assert_eq!(rates, [speed, speed, 100]);
    assert_eq!(rolls, BTreeSet::from([3]));
    Ok(())
}

/// 网炮只在进入原攻击矩形且冷却到期后自行发射，束缚来自角色与移动 8503 真实接触。
#[test]
fn natural_web_cannon() -> Result<()> {
    use crate::character::active_status::ActiveStatus;
    let mut e = Encounter::start(13002, 6, 0, None)?;
    let mut seen = BTreeSet::new();
    let mut moved = false;
    let mut held = false;
    let mut first = BTreeMap::new();
    for now in (0..=96000).step_by(20) {
        e.step(now, 0, 125, false)?;
        let m = &e.b.monsters[0];
        for o in m
            .objects
            .instances
            .iter()
            .filter(|o| o.definition.index == 8503)
        {
            if seen.insert(o.id) {
                assert_eq!(observed_slot(m), Some(0));
                assert_eq!(o.level, 50);
                assert!(o.particle.is_some());
                first.insert(o.id, o.position());
            }
            moved |= first[&o.id][0] != o.position()[0];
        }
        held |= e.p.runtime.has_active_status(ActiveStatus::Hold);
        if held && moved {
            break;
        }
    }
    eprintln!(
        "网炮发射 {} 移动 {moved} 束缚 {held} 角色 HP {}",
        seen.len(),
        e.p.runtime.hp.value
    );
    assert!(moved && held);
    Ok(())
}

/// 远区让领主自行施放 Buster，角色留在触发器头顶，等待实际 13h 触发落石。
#[test]
fn natural_dropping_rocks() -> Result<()> {
    let mut e = Encounter::start(13013, 1, 0, None)?;
    let mut trigger = false;
    let mut drop = false;
    let mut mark = false;
    let mut first = None;
    for now in (0..=80000).step_by(20) {
        e.step(now, 0, 250, false)?;
        let m = &e.b.monsters[0];
        for o in &m.objects.instances {
            match o.definition.index {
                1028 if !trigger => {
                    assert_eq!(observed_slot(m), Some(4));
                    trigger = true;
                    first = Some(now);
                }
                1029 => {
                    assert!(trigger);
                    drop = true;
                }
                48012 => {
                    assert!(trigger);
                    mark = true;
                }
                _ => {}
            }
        }
        if drop && mark {
            break;
        }
    }
    eprintln!("落石触发器 {first:?} 标记 {mark} 落石 {drop}");
    assert!(trigger && drop && mark);
    Ok(())
}

/// 同时复查常驻房与封印房的两名近战怪。只有各自槽零的 ANI 攻击帧接触角色才视为成功。
#[test]
fn natural_basic_strikes() -> Result<()> {
    for (map, row, id) in [
        (13001, 0, 61101),
        (13003, 0, 61496),
        (60040, 0, 61101),
        (60040, 1, 61496),
    ] {
        let mut e = Encounter::start(map, row, 0, None)?;
        assert_eq!(e.b.monsters[0].info.monster_index, id);
        let mut attack = false;
        let mut contact = false;
        for now in (0..=24000).step_by(20) {
            let hp = e.p.runtime.hp.value;
            e.step(now, 0, 45, false)?;
            let m = &e.b.monsters[0];
            if let Some(slot) = observed_slot(m) {
                assert_eq!(slot, 0);
                if let Some(f) = m.animation.frame
                    && m.data.skills[0].attack_at(m.attack_body(), f).is_some()
                    && !m.animation.clip.frames[f].attack_boxes.is_empty()
                {
                    attack = true;
                }
            }
            if e.p.runtime.hp.value < hp {
                assert!(attack);
                contact = true;
                break;
            }
        }
        assert!(contact, "map={map} row={row} mob={id} 成功攻击帧={attack}");
    }
    Ok(())
}

/// 法阵召唤的雷沃斯应自行发现魔法师实际发射的光球，复制不会吞掉角色原本的三枚投射物。
#[test]
fn natural_wisp_light() -> Result<()> {
    let mut e = Encounter::with_player(13058, 1, 0, None, true)?;
    let mut cast = None;
    let mut shots = 0;
    let mut copied = BTreeSet::new();
    let mut source = None;
    for now in (0..=30000).step_by(20) {
        let wisp =
            e.b.monsters
                .iter()
                .position(|m| m.info.monster_index == 60115 && m.hp > 0);
        let (follow, dx) = if let Some(i) = wisp {
            if cast.is_none() {
                cast = Some(now);
                e.shortcut_at = Some(now);
                source = Some(e.b.monsters[i].identity());
            }
            (i, 145)
        } else {
            (0, 145)
        };
        e.step(now, follow, dx, false)?;
        shots = shots.max(
            e.p.objects
                .instances
                .iter()
                .filter(|o| o.definition.index == 23010)
                .count(),
        );
        for m in e.b.monsters.iter().filter(|m| Some(m.identity()) == source) {
            for o in m
                .objects
                .instances
                .iter()
                .filter(|o| o.definition.index == 23010)
            {
                assert_eq!(m.source(), Some(e.b.monsters[0].identity()));
                assert_eq!(o.team, Some(100));
                copied.insert(o.id);
            }
        }
        if cast.is_some_and(|t| now - t > 3800) {
            break;
        }
    }
    eprintln!("光球施放时刻 {cast:?} 原物件 {shots} 雷沃斯复制 {copied:?}");
    assert_eq!(shots, 3);
    assert_eq!(copied.len(), 1);
    Ok(())
}

/// 13005 的清洁工由 MAP 的 APC 行入场，攻击树区分近身、外圈和目标奔跑三种情况。
#[test]
fn natural_marome() -> Result<()> {
    use crate::character::input::LogicalKey;
    use crate::character::state::CharacterState;
    let (pvf, maps) = branch_data();
    let mut selected = BTreeSet::new();
    let mut outcomes = BTreeSet::new();
    for (run, dx) in [(false, 42), (false, 125), (true, 125)] {
        let (_, mut room, _, _) = branch_room(13005, 0, 48)?;
        let dgn = dnf_pvf::town::dungeon::DungeonScript::load(pvf, 110)?;
        room.monster_difficulty = MonsterDifficulty::new(&dgn, 0)?;
        room.monster_difficulty.dungeon_index = Some(110);
        let MapInfo::Create(info) = &mut room.start.info else {
            unreachable!()
        };
        info.monsters[0].monster_type = 5;
        info.monsters[0].monster_index = 15403;
        let mut b = Battle::load(pvf, maps, &room, false, 0)?;
        b.install_control(11, None, 0);
        b.apcs[0].player.runtime.damage.clock = || 1;
        let mut p = actor(pvf, 11, b.apcs[0].player.runtime.position())?;
        p.runtime.attributes.set_base("[hp max]", 1_000_000)?;
        p.runtime.assign_hp(1_000_000, true);
        let mut last = None;
        for now in (20..=47000).step_by(20) {
            let mut keys = BTreeSet::new();
            if run && (now % 2500 == 100 || (220..2300).contains(&(now % 2500))) {
                keys.insert(LogicalKey::Right as i32);
            }
            p.update(now, &keys, Some(&room.collision))?;
            p.apply_notifications(None)?;
            let [x, y, _] = b.apcs[0].player.runtime.position();
            let max = room.collision.columns() as i32 * 16 - 1;
            p.runtime.physics.axes[0].position = if x + dx <= max { x + dx } else { x - dx } as f32;
            p.runtime.physics.axes[1].position = y as f32;
            let target = p.runtime.action.state;
            b.update(&mut p, &room.collision, now, &[])?;
            b.create_apc_objects(pvf, &room.collision, &mut p, &[], now)?;
            let a = &b.apcs[0];
            for (key, t) in a.ai.key_use_times().iter().enumerate() {
                if *t == Some(now) {
                    if selected.insert(key) {
                        eprintln!("APC {now} run={run} dx={dx} KEY {key} target={target:?}");
                    }
                    if key == 6 {
                        assert_eq!(target, CharacterState::Running);
                    }
                    if key == 3 {
                        assert_ne!(target, CharacterState::Running);
                    }
                    last = Some(key);
                }
            }
            let state = a.player.runtime.action.state;
            if let Some(key) = last
                && matches!(
                    state,
                    CharacterState::NormalAttack
                        | CharacterState::DashAttack
                        | CharacterState::JumpAttack
                )
                && !a
                    .player
                    .runtime
                    .resources
                    .motions
                    .current_attack_boxes()
                    .is_empty()
            {
                outcomes.insert((key, state.native_code()));
                let enough = if dx == 42 {
                    outcomes.contains(&(0, 8)) && outcomes.contains(&(5, 8))
                } else if run {
                    outcomes.contains(&(6, 7))
                } else {
                    outcomes.contains(&(3, 7))
                };
                if enough {
                    break;
                }
            }
        }
        eprintln!("APC {run} dx={dx} KEY {selected:?} 攻击帧 {outcomes:?}");
    }
    assert_eq!(selected, BTreeSet::from([0, 3, 5, 6]));
    assert!(outcomes.is_superset(&BTreeSet::from([(0, 8), (5, 8), (3, 7), (6, 7)])));
    Ok(())
}
