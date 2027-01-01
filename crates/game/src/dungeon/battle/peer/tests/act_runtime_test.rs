//! 单行原图摆放。只固定动作入口和外部事件，指令与受体均来自原 PVF。
use super::*;
use crate::action::{Command, Event, Key, Kind};
use dnf_protocol::peer::{
    BehaviorPacket, CREATE_PASSIVE_OBJECT, DO_BEHAVIOR, StationaryObjectPacket,
};

/// 从原动作第零帧进入指定帧，使用真实的怪物受体和控制席。
fn execute(
    b: &mut Battle,
    room: &Room,
    p: &mut PlayerCharacter,
    index: usize,
    frame: usize,
    hit: u32,
) -> Result<()> {
    let mut scene = b
        .monsters
        .iter()
        .filter_map(Monster::object_candidate)
        .collect::<Vec<_>>();
    let m = &mut b.monsters[0];
    m.switch(State::Attack(m.data.attack_slot(index).unwrap()), 0)?;
    if hit != 0 {
        let mut c = scene[0];
        c.network = Some([0x211, 10001]);
        c.key = Key::Monster(c.network.unwrap());
        c.kind = Kind::Monster(hit);
        m.act_movement.as_mut().unwrap().hit = Some(c.key);
        m.action_trigger(Event::AttackSuccess, 1);
        scene.push(c);
    }
    let mut frames = (1..=frame).collect();
    m.advance_act_movement(
        &room.collision,
        1,
        0,
        &mut frames,
        true,
        &scene,
        &mut crate::random::SeededRandom { seed: 1 },
    )?;
    if matches!((m.info.monster_index, index), (56703, 3) | (61111, 1)) {
        let recipients = m
            .objects
            .directed
            .iter()
            .filter_map(|(_, recipient, cmd)| match cmd {
                Command::ActiveStatus(slot) if slot.status == 12 && slot.level == 0 => {
                    recipient.network
                }
                _ => None,
            })
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            recipients,
            b.monsters.iter().map(Monster::identity).collect()
        );
    }
    b.resolve_act_targets(p, &room.collision, 1)
}

/// 16303 的第 4 行是 Jeff。第 9 槽第 5 帧创建六个预警，坐标抽取后各取一次有符号速度。
#[test]
fn status_icon_dimension_warning() -> Result<()> {
    use dnf_protocol::peer::WarningData;
    let (pvf, room, mut host, group) = placement_fixture(16303, 4, 60)?;
    let (_, _, mut peer, _) = placement_fixture(16303, 4, 60)?;
    let mut player = actor(&pvf, 11, host.monsters[0].position())?;
    let other = actor(&pvf, 22, host.monsters[0].position())?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    for b in [&mut host, &mut peer] {
        let m = &mut b.monsters[0];
        assert_eq!(m.info.monster_index, 61813);
        m.set_master(Some(11), 0);
        // 此处只回放 15h，双方的朝向取第 1 帧 SET DIRECTION 已同步后的 LEFT。
        m.right = false;
        m.switch(State::Attack(m.data.attack_slot(9).unwrap()), 0)?;
    }
    execute(&mut host, &room, &mut player, 9, 5, 0)?;
    // 每组顺序为标识、横坐标、速度。同一随机流覆盖 -95、104、零和普通正负值。
    player.runtime.damage.random.borrow_mut().seed = 52018;
    let mut frame = PartyFrame {
        map_targets: &[], controller: true, others: &[&other], before: &[], after: &[], seat: 0,
        winds: &mut host.winds, summons: &mut host.summons, monster_hit: None,
        player_object_count: 0, projectile_count: 0, target_hit: &mut host.target_hit,
        equipment_hits: &mut host.equipment_hits, hits: &mut host.hits, score: &mut host.score,
    };
    host.monsters[0].act_creations(&mut player, &mut frame, 1)?;
    let owner = host.monsters[0].identity();
    let mut speeds = vec![];
    for msg in std::mem::take(&mut host.summons.created) {
        if msg.opcode == DO_BEHAVIOR {
            let packet = BehaviorPacket::decode_body(&msg.body)?;
            assert!(peer.receive_monster_behavior(11, &packet, 1)?);
            continue;
        }
        assert_eq!(msg.opcode, CREATE_PASSIVE_OBJECT);
        let mut packet = StationaryObjectPacket::<24>::decode_body(&msg.body)?;
        let header = WarningData::act_header(&packet.data)?;
        assert_eq!((packet.index, packet.parameter, header.index), (48012, 1, 8247));
        assert_eq!(packet.position, header.position);
        speeds.push(header.speed);
        assert_eq!(WarningData::header(&packet.data).is_ok(), header.speed >= 0);
        for speed in [-96, 105] {
            packet.data = WarningData { speed, ..header }.encode();
            assert!(!peer.receive_monster_creation(11, owner, packet.identity, &packet.message(), 1, &other.objects)?);
        }
        assert!(peer.receive_monster_creation(11, owner, packet.identity, &msg, 1, &other.objects)?);
        assert!(!peer.receive_monster_creation(11, owner, packet.identity, &msg, 1, &other.objects)?);
    }
    assert_eq!(speeds, [-95, 0, -45, 66, 9, 104]);
    for b in [&mut host, &mut peer] {
        let objects = &mut b.monsters[0].objects.instances;
        assert_eq!(objects.len(), speeds.len());
        for (marker, &speed) in objects.iter_mut().zip(&speeds) {
            let clock = marker.animation.as_mut().unwrap();
            assert_eq!(clock.speed_percent, if speed == 0 { 1. } else { f32::from(speed) });
            assert_eq!(clock.finished, speed < 0);
            assert!(clock.advance(0).is_err());
        }
    }
    Ok(())
}

/// 受击和移除触发的独立创建不能依赖当前攻击或空主体的虚构 Tick。33h 在前，15h 只登记一次。
#[test]
fn monster_act_proc_creation() -> Result<()> {
    let (pvf, _, mut b, party) = placement_fixture(6803, 3, 56)?;
    let (_, _, mut peer, _) = placement_fixture(6803, 3, 56)?;
    let mut p = actor(&pvf, 11, b.monsters[0].position())?;
    b.install_control(11, Some(party), 0);
    peer.install_control(22, Some(party), 0);
    for battle in [&mut b, &mut peer] {
        let m = &mut battle.monsters[0];
        m.set_master(Some(11), 0);
        m.switch(State::Waiting, 0)?;
    }
    for now in [1, 2, 3003] {
        b.monsters[0].action_trigger(Event::Damage, now);
        b.advance_proc_actions(&mut p, &[], now)?;
    }
    let owner = b.monsters[0].identity();
    let mut created = 0;
    for msg in std::mem::take(&mut b.summons.created) {
        if msg.opcode == DO_BEHAVIOR {
            let packet = BehaviorPacket::decode_body(&msg.body)?;
            assert_eq!(packet.action, [13, 0]);
            assert!(peer.receive_monster_behavior(11, &packet, 1)?);
        } else if msg.opcode == CREATE_PASSIVE_OBJECT {
            let obj = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
            assert_eq!(obj.index, 8645);
            assert!(!peer.receive_summon_creation(22, owner, obj.identity, &msg, 1)?);
            assert!(peer.receive_summon_creation(11, owner, obj.identity, &msg, 1)?);
            assert!(!peer.receive_summon_creation(11, owner, obj.identity, &msg, 1)?);
            created += 1;
        }
    }
    assert_eq!(created, 1);
    for battle in [&b, &peer] {
        assert_eq!(
            battle.monsters[0].objects.instances[0].definition.index,
            8645
        );
    }
    Ok(())
}

/// 骷髅凯恩按注销的实际实例取坐标，并且同一次事件只恢复一次生命。
#[test]
fn monster_act_unregister() -> Result<()> {
    let (pvf, room, mut b, _) = placement_fixture(6804, 0, 56)?;
    b.install_control(11, None, 0);
    let m = &mut b.monsters[0];
    let mut p = actor(&pvf, 11, m.position())?;
    m.switch(State::Waiting, 0)?;
    let mut info = m.info.clone();
    info.monster_unique_id = 10001;
    let [x, y, _] = m.position();
    let twin = Monster::spawn(m.data.clone(), info, [x + 40, y, 0], true, 0)?;
    m.hp = m.max_hp() / 3;
    let expected = m.hp + m.max_hp() / 10;
    b.monsters.push(twin);
    b.refresh_target_order();
    b.monsters[1].confirm_death()?;
    for now in 1..=2 {
        b.refresh_target_order();
        b.advance_proc_actions(&mut p, &[], now)?;
        b.resolve_act_targets(&mut p, &room.collision, now)?;
    }
    let m = &b.monsters[0];
    assert_eq!(m.hp, expected);
    let objects = &m.objects.instances;
    assert_eq!(objects.len(), 1);
    assert_eq!(objects[0].definition.index, 8635);
    assert_eq!(objects[0].position(), [x + 40, y, 50]);
    Ok(())
}

/// 同帧多个 ME 行为按顺序改 ATK 和重置碰撞，后续进入新动作恢复原槽。
#[test]
fn monster_act_multiple_behaviors() -> Result<()> {
    for (map, row, level, slots, frame, resets) in [
        (6803, 3, 56, vec![0, 2], 4, vec![1, 2, 3, 4]),
        (9305, 2, 57, vec![6], 24, vec![0, 8, 16, 24]),
    ] {
        let (pvf, room, mut b, _) = placement_fixture(map, row, level)?;
        b.install_control(11, None, 0);
        let mut p = actor(&pvf, 11, b.monsters[0].position())?;
        for index in slots {
            execute(&mut b, &room, &mut p, index, frame, 0)?;
            let m = &b.monsters[0];
            let exec = m.act_movement.as_deref().unwrap();
            assert_eq!(exec.resets, resets);
            if map == 6803 {
                let skill = &m.data.skills[m.data.attack_slot(index).unwrap()];
                for (frame, expected) in [(3, (10, 30, 0)), (4, (-10, 200, 500))] {
                    let a = skill
                        .active_attack(m.attack_body(), Some(exec), frame)
                        .unwrap();
                    assert_eq!((a.damage_bonus, a.lift_up, a.push_aside), expected);
                }
            }
        }
    }
    Ok(())
}

/// 直接回血覆盖自身和友方。等级零的加速请求确实交付，但 4BA9DC 在附加前返回。
#[test]
fn monster_act_recovery() -> Result<()> {
    let (pvf, room, mut b, _) = placement_fixture(13032, 0, 50)?;
    b.install_control(11, None, 0);
    let mut p = actor(&pvf, 11, b.monsters[0].position())?;
    execute(&mut b, &room, &mut p, 1, 3, 0)?;
    for (map, row, level, index, hit, percent) in [
        (6805, 0, 56, 0, 61147, 100),
        (6806, 0, 56, 12, 61149, 10),
        (9107, 7, 50, 2, 0, 10),
    ] {
        let (pvf, room, mut b, _) = placement_fixture(map, row, level)?;
        b.install_control(11, None, 0);
        let m = &b.monsters[0];
        let mut p = actor(&pvf, 11, m.position())?;
        if map == 9107 {
            let mut info = m.info.clone();
            info.monster_unique_id = 10001;
            let mut twin = Monster::spawn(m.data.clone(), info, m.position(), true, 0)?;
            twin.set_master(Some(11), 0);
            b.monsters.push(twin);
        }
        for m in &mut b.monsters {
            m.hp = m.max_hp() / 3;
            m.mp.value = 0;
        }
        execute(
            &mut b,
            &room,
            &mut p,
            index,
            if hit == 0 { 9 } else { 0 },
            hit,
        )?;
        for m in &b.monsters {
            assert_eq!(
                m.hp,
                (m.max_hp() / 3 + m.max_hp() * percent / 100).min(m.max_hp())
            );
            if map == 9107 {
                assert_eq!(m.mp(), m.max_mp() / 10);
            }
        }
        if map == 9107 {
            execute(&mut b, &room, &mut p, 3, 9, 0)?;
            for m in &b.monsters {
                assert!(
                    !m.statuses.as_ref().is_some_and(
                        |s| s.has(crate::character::active_status::ActiveStatus::Haste)
                    )
                );
            }
        }
    }
    Ok(())
}

/// 受体控制端使用原 42003，首击严格超过半周期，腾空重计、离场删除、重入新建。
#[test]
fn monster_act_ice() -> Result<()> {
    let (pvf, room, mut b, party) = placement_fixture(9106, 2, 50)?;
    b.install_control(11, Some(party), 0);
    let m = &mut b.monsters[0];
    m.set_master(Some(22), 0);
    let mut p = actor(&pvf, 11, m.position())?;
    execute(&mut b, &room, &mut p, 4, 9, 0)?;
    assert!(
        b.monsters[0]
            .act_layers()
            .any(|(path, _)| path.ends_with("iceauramaster.ani"))
    );
    let x = p.runtime.physics.axes[0].position;
    for (now, dx, z, hit) in [
        (1, 0, 0, false),
        (5001, 0, 0, false),
        (5002, 0, 0, true),
        (6000, 0, 51, false),
        (15003, 0, 0, false),
        (16001, 0, 0, true),
        (17000, 400, 0, false),
        (26002, 400, 0, false),
        (27000, 0, 0, false),
        (32001, 0, 0, true),
    ] {
        p.runtime.physics.axes[0].position = x + dx as f32;
        p.runtime.physics.axes[2].position = z as f32;
        p.runtime.resources.now_ms = now;
        b.advance_monster_auras(&mut p, &[], now)?;
        let contacts = b.take_native_contacts();
        assert_eq!(contacts.len(), usize::from(hit), "{now}");
        if hit {
            let packet = &contacts[0].0;
            assert!(packet.keep_damage_reaction);
            let mut pending = packet.clone();
            let obj = crate::character::active_status::StatusAttack::create(
                &pvf,
                &mut p.objects,
                &mut pending,
                None,
                now,
            )?;
            assert_eq!(obj.attack.as_ref().unwrap().damage, 100.);
            assert_eq!(
                (packet.index, packet.parameter, packet.target),
                (42003, 100, [0x111, 11])
            );
            assert!(b.native_contact_source(11, packet).is_some());
            assert!(b.native_contact_source(22, packet).is_none());
            let mut forged = packet.clone();
            forged.parameter += 1;
            assert!(b.native_contact_source(11, &forged).is_none());
        }
    }
    Ok(())
}

/// 伪装和选敌使用同一个标记，换招不能提前解除。目的地 AI 从未写的攻击成功变量取 -1。
#[test]
fn monster_act_targeting() -> Result<()> {
    let (pvf, room, mut b, _) = placement_fixture(9307, 2, 57)?;
    b.install_control(11, None, 0);
    let mut p = actor(&pvf, 11, b.monsters[0].position())?;
    execute(&mut b, &room, &mut p, 5, 4, 0)?;
    b.monsters[0].switch(State::Waiting, 2)?;
    b.advance_monster_auras(&mut p, &[], 9000)?;
    assert!(b.monsters[0].camouflaged());
    b.advance_monster_auras(&mut p, &[], 9001)?;
    assert!(!b.monsters[0].camouflaged());
    let (_, _, mut b, _) = placement_fixture(13026, 0, 50)?;
    b.install_control(11, None, 0);
    let m = &mut b.monsters[0];
    let [x, y, z] = m.position();
    let far = [x + 700, y, z];
    m.decide_attack(far, 0, 5000, || 0, |m, q| m.query(q, far));
    assert_eq!(m.destination_mode, Some(2));
    let scene = [
        super::candidate_test::character(11, 0, far),
        super::candidate_test::character(22, 2, far),
    ];
    let members = [Some(11), None, Some(22), None];
    // 让基类先指向第二名角色。空席的环绕起点必须来自刚写入的脚本目标。
    m.assign_ai_target(Some(scene[1].key), 1, false);
    let base = (m.control.target, m.control.target_time);
    m.set_party_target([0, 0], &members, &scene);
    assert_eq!(m.action_target(), Some(scene[0].key));
    m.set_party_target([1, 1], &members, &scene);
    assert_eq!(m.action_target(), Some(scene[1].key));
    assert_eq!((m.control.target, m.control.target_time), base);
    assert!(m.sync.targets.is_empty());
    // AF12C2 以命令指定的第一名角色为起点，写入的第二名角色在撤销命令后重新生效。
    let owner = m.identity();
    let order = |focus| dnf_protocol::peer::SummonCommand::Etc { command: 1, duration: 0, focus };
    b.publish_ai_command(None, owner, order(scene[0].network), 2);
    b.monsters[0].set_party_target([1, 1], &members, &scene);
    assert_eq!(b.monsters[0].action_target(), Some(scene[0].key));
    b.publish_ai_command(None, owner, order(None), 3);
    assert_eq!(b.monsters[0].action_target(), Some(scene[1].key));
    assert_eq!((b.monsters[0].control.target, b.monsters[0].control.target_time), base);
    assert!(b.monsters[0].sync.targets.is_empty());
    Ok(())
}

/// AEB760 运行时调用 AE34A0，区别于 AF4189 包含两端的静态枚举。
#[test]
fn monster_act_index_range() -> Result<()> {
    let pvf = crate::test_archive()?;
    for dir in [
        "cartel/westcoast/junk_thrower",
        "goblinkingdom/bomb_thrower",
    ] {
        let doc = crate::action::playback_document(
            &pvf.read(&format!("monster/newmonsters/{dir}/action/shoot.act"))?,
        )?;
        let program = crate::action::Program::compile_for_playback(&doc)?;
        assert!(program.declarations().any(
            |cmd| matches!(cmd,Command::Create(c) if c.choices==[8000,8001,8002,8003,8004])
        ));
    }
    Ok(())
}

/// 受击事件选择实际攻击者，不能拿当前 AI 目标替代。无主体时后续时间条件不自行执行。
#[test]
fn monster_act_last_attacker() -> Result<()> {
    let (pvf, _, mut b, party) = placement_fixture(9304, 2, 57)?;
    let mut p = actor(&pvf, 11, b.monsters[0].position())?;
    b.install_control(11, Some(party), 0);
    let m = &mut b.monsters[0];
    m.set_master(Some(11), 0);
    m.switch(State::Waiting, 0)?;
    for (now, z, count) in [(1, 129, 0), (2, 130, 1), (2000, 130, 2)] {
        if now == 2000 {
            // AE7864 的空动画不会自行推进 IF。下一次真实受击经 AE5320 重查，发出 33h 和 15h。
            b.advance_proc_actions(&mut p, &[], now)?;
            assert!(b.summons.created.is_empty());
        }
        let m = &mut b.monsters[0];
        let c = super::candidate_test::character(22, 1, [400, 260, z]);
        p.objects.install_scene([0x111, 11], false, Arc::from([c]));
        m.record_active_attacker(c.network);
        m.action_trigger(Event::Damage, now);
        b.advance_proc_actions(&mut p, &[], now)?;
        let messages=std::mem::take(&mut b.summons.created);
        assert_eq!(messages.len(), count, "{now}");
        if now==2000 {
            assert_eq!(BehaviorPacket::decode_body(&messages[0].body)?.behavior,1);
            assert_eq!(StationaryObjectPacket::<0>::decode_body(&messages[1].body)?.index,8617);
        }
    }
    Ok(())
}

/// 唯一的诅咒示例未被 MOB 直接引用。按原脚本第 2 帧派发，不为测试怪物补写槽号。
#[test]
fn monster_act_curse() -> Result<()> {
    use crate::action::{Program, State as ActionState, Subject};
    use crate::dungeon::battle::act_effects::Resources;
    let (pvf, _, mut b, party) = placement_fixture(9106, 2, 50)?;
    b.install_control(11, Some(party), 0);
    let m = &mut b.monsters[0];
    m.set_master(Some(22), 0);
    let mut p = actor(&pvf, 11, m.position())?;
    let doc = crate::action::playback_document(
        &pvf.read("monster/goblin/action_goblin/curseappendage.act")?,
    )?;
    let program = Program::compile_for_playback(&doc)?;
    let mut resources = Resources::default();
    resources.load(&pvf, &program)?;
    let subject = Subject {
        frame: 2,
        me: m.instance_candidate(),
        objects: &[],
        master: None,
        hit: None,
        attacker: None,
        removed: None,
    };
    let mut rng = crate::random::SeededRandom { seed: 1 };
    let mut commands = ActionState::new(&program, 0).dispatch(
        &program,
        Event::Frame(2),
        0,
        &mut BTreeMap::new(),
        &mut rng,
        &subject,
    );
    assert!(
        matches!(
            commands.as_slice(),
            [
                Command::Notify(0, 0, _),
                Command::CurseAura([100, 300, 10000, 50000])
            ]
        ),
        "{commands:?}"
    );
    p.runtime.resources.motions.advance(0)?;
    m.act_effects.apply(commands.remove(1), &resources, 0)?;
    for now in [
        0, 125, 10000, 49999, 50000, 51499, 51500, 51501, 51502, 101502, 103002, 103003,
    ] {
        p.runtime.resources.now_ms = now;
        p.runtime.hit_enabled = now != 103003;
        b.advance_monster_auras(&mut p, &[], now)?;
        if now == 125 {
            assert!(!p.particles.particles.is_empty());
        }
        if now == 50000 {
            p.particles.advance(&pvf, &mut p.objects, now)?;
            assert!(p.particles.particles.iter().any(|v| {
                v.document
                    .objects
                    .iter()
                    .any(|(path, _)| path.to_lowercase().ends_with("ghoulcurse.ani"))
            }));
        }
        let contacts = b.take_native_contacts();
        assert_eq!(contacts.len(), usize::from(now == 51501), "{now}");
        if let Some((packet, _)) = contacts.first() {
            assert_eq!(
                (packet.index, packet.parameter, packet.target),
                (42005, 100, [0x111, 11])
            );
            assert!(b.native_contact_source(11, packet).is_some());
            assert!(b.native_contact_source(22, packet).is_none());
            let mut forged = packet.clone();
            forged.parameter += 1;
            assert!(b.native_contact_source(11, &forged).is_none());
            let mut request = packet.clone();
            let obj = crate::character::active_status::StatusAttack::create(
                &pvf,
                &mut p.objects,
                &mut request,
                None,
                now,
            )?;
            assert_eq!(obj.attack.as_ref().unwrap().damage, 100.);
        }
    }
    b.monsters[0].hp = 0;
    b.advance_monster_auras(&mut p, &[], 103004)?;
    assert!(b.monsters[0].act_effects.curse.is_none());
    Ok(())
}

/// 同队受体只在进入光环时恢复一次，离开、重入和施术者死亡均独立处理。
#[test]
fn monster_act_curse_ally() -> Result<()> {
    let (pvf, _, mut b, _) = placement_fixture(4235, 5, 43)?;
    b.install_control(11, None, 0);
    let m = &mut b.monsters[0];
    m.set_master(Some(11), 0);
    m.switch(State::Waiting, 0)?;
    let [x, y, z] = m.position();
    let mut p = actor(&pvf, 11, [x + 500, y, z])?;
    let (_, _, mut others, _) = placement_fixture(4235, 0, 41)?;
    let mut ally = others.monsters.remove(0);
    ally.info.monster_unique_id = 10001;
    ally.position = [x as f32, y as f32, z as f32];
    let hp = ally.max_hp() / 2;
    let delta = ally.max_hp() / 100;
    ally.hp = hp;
    b.monsters.push(ally);
    for (now, dx, count, active) in [
        (1, 0, 1, true),
        (101, 0, 1, true),
        (201, 401, 1, false),
        (301, 0, 2, true),
        (401, 0, 2, false),
    ] {
        if now == 401 {
            b.monsters[0].hp = 0;
        }
        b.monsters[1].position[0] = (x + dx) as f32;
        b.advance_monster_auras(&mut p, &[], now)?;
        let m = &b.monsters[1];
        assert_eq!(m.hp, hp + count * delta);
        assert_eq!(
            m.equipment_value(10, 1000),
            if active { 4000 } else { 1000 }
        );
    }
    Ok(())
}

/// 比特·伯斯提的原行为以 ME 为受体，禁止在整个敌队里另抽一次。
#[test]
fn monster_act_random_target() -> Result<()> {
    use crate::action::{Program, State as ActionState, Subject};
    let (pvf, room, mut b, _) = placement_fixture(16301, 0, 60)?;
    b.install_control(11, None, 0);
    let doc = crate::action::playback_document(
        &pvf.read("monster/newmonsters/ranjerus/bitbusty/action/changetarget.act")?,
    )?;
    let program = Program::compile_for_playback(&doc)?;
    let me = b.monsters[0].instance_candidate();
    assert_eq!(me.kind, Kind::Monster(56506));
    let other = super::candidate_test::character(22, 1, me.position);
    let subject = Subject {
        frame: 0,
        me,
        objects: &[other],
        master: None,
        hit: None,
        attacker: None,
        removed: None,
    };
    let commands = ActionState::new(&program, 0).dispatch(
        &program,
        Event::Enter,
        0,
        &mut BTreeMap::new(),
        &mut crate::random::SeededRandom { seed: 1 },
        &subject,
    );
    let targets = commands
        .iter()
        .filter_map(|cmd| {
            if let Command::SelectedTarget(k) = cmd {
                Some(*k)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(targets, [me.key]);
    // 真实第 4 槽的 ON SET ACTION 写入 +2D0。锁定期间重复指定队员不能覆盖仍存活的自身。
    let mut player = actor(&pvf, 11, me.position)?;
    execute(&mut b, &room, &mut player, 4, 0, 0)?;
    let m = &mut b.monsters[0];
    assert_eq!(m.action_target(), Some(me.key));
    m.set_party_target([1, 0], &[None, Some(22), None, None], &[other]);
    assert_eq!(m.action_target(), Some(me.key));
    assert_eq!(m.control.target, None);
    assert!(m.sync.targets.is_empty());
    Ok(())
}
