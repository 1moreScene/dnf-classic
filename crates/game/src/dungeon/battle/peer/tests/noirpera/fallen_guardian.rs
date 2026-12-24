//! 诺伊佩拉封印房1006普通构造、Magic4、原魔杖投掷及公共耐久回放。
use super::*;

/// 只用原Noire登记的1006模板，位置和实例号属于两端测试房间。
fn guardian_fixture() -> Result<(
    Archive,
    Room,
    Battle,
    Battle,
    PlayerCharacter,
    PlayerCharacter,
)> {
    let (pvf, room, mut host, party) = placement_fixture(60036, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    let mut peer = Battle::load(&pvf, &maps, &room, false, 0)?;
    let info = MapMonster {
        monster_index: 1006,
        monster_unique_id: 10000,
        monster_level: 58,
        monster_type: 0,
        prefix: 0,
        list_index: 0,
        is_box_monster: 0,
        box_index: 0,
    };
    let data = Arc::new(Template::load(
        &pvf,
        &Doc::paths(&pvf)?,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(room.monster_difficulty, 0),
    )?);
    for b in [&mut host, &mut peer] {
        b.monsters = vec![Monster::spawn(
            data.clone(),
            info.clone(),
            [500, 300, 0],
            true,
            0,
        )?];
        b.apcs.clear();
    }
    host.install_control(11, Some(party), 0);
    peer.install_control(22, Some(party), 0);
    host.monsters[0].set_master(Some(11), 0);
    peer.monsters[0].set_master(Some(11), 0);
    let mut local = actor(&pvf, 11, [580, 300, 0])?;
    local.update(0, &Default::default(), None)?;
    let mut remote = actor(&pvf, 22, [900, 300, 0])?;
    remote.update(0, &Default::default(), None)?;
    Ok((pvf, room, host, peer, local, remote))
}

/// 原Magic4主体完成才为范围内非睡眠目标产生30505，15错误席位/重复不可回放。
#[test]
fn noirpera_fallen_magic_sleep_peer() -> Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, StationaryObjectPacket};
    for right in [false, true] {
        let (_pvf, room, mut host, mut peer, mut local, remote) = guardian_fixture()?;
        for b in [&mut host, &mut peer] {
            let m = &mut b.monsters[0];
            m.right = right;
            m.switch(State::Attack(m.data.attack_slot(4).unwrap()), 0)?;
        }
        let ani = &host.monsters[0].animation;
        let end = (f64::from(ani.clip.frames.iter().map(|f| f.delay_ms).sum::<i32>()) * 100.
            / f64::from(ani.speed_percent))
        .ceil() as i32;
        let mut created = None;
        for now in (0..end + 21).step_by(10) {
            local.update(now, &Default::default(), None)?;
            host.update(&mut local, &room.collision, now, &[&remote])?;
            for msg in std::mem::take(&mut host.summons.created)
                .into_iter()
                .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
            {
                assert!(
                    now >= end,
                    "Magic4 emitted before the original body finished"
                );
                let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                assert_eq!(
                    (p.index, p.parameter, p.position, p.direction),
                    (30505, 0, [580, 300, 0], right.into())
                );
                assert_eq!(peer.receive_fallen_sleep(22, &p, now)?, Some(false));
                assert_eq!(peer.receive_fallen_sleep(11, &p, now)?, Some(true));
                assert_eq!(peer.receive_fallen_sleep(11, &p, now)?, Some(false));
                created = Some((p.identity, now));
            }
            if created.is_some() {
                break;
            }
        }
        let (id, now) = created.context("Magic4 never created sleep effect")?;
        for b in [&mut host, &mut peer] {
            let o = b.monsters[0]
                .objects
                .instances
                .iter()
                .find(|o| o.peer_id == Some(id))
                .unwrap();
            assert_eq!(o.level, 0);
            assert!(!o.attack_boxes().is_empty());
        }
        for t in (now + 10..now + 501).step_by(10) {
            host.monsters[0].objects.advance(t, [500, 300, 0], true)?;
            peer.monsters[0].objects.advance(t, [500, 300, 0], true)?;
        }
        assert!(
            !host.monsters[0]
                .objects
                .instances
                .iter()
                .any(|o| !o.dead && o.peer_id == Some(id))
        );
    }
    Ok(())
}

/// 原Throw5的第七帧产生30504，接收端使用同份PTL；0速度和重力停止不被替换成直线飞弹。
#[test]
fn noirpera_fallen_stick_throw_peer() -> Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, ParticleMovement, PassiveObjectPacket};
    for right in [false, true] {
        let (_, room, mut host, mut peer, mut local, remote) = guardian_fixture()?;
        for b in [&mut host, &mut peer] {
            let m = &mut b.monsters[0];
            m.right = right;
            m.switch(State::Attack(m.data.attack_slot(5).unwrap()), 0)?;
        }
        let mut created = None;
        for now in (0..2001).step_by(10) {
            local.update(now, &Default::default(), None)?;
            host.update(&mut local, &room.collision, now, &[&remote])?;
            for msg in std::mem::take(&mut host.summons.created)
                .into_iter()
                .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
            {
                let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                assert_eq!((p.index, p.parameter), (30504, 0));
                assert_eq!(
                    p.motion.position,
                    [500 + if right { 150 } else { -150 }, 300, 10]
                );
                assert!(!peer.receive_native_throw(22, &p, &room.collision, now)?);
                assert!(peer.receive_native_throw(11, &p, &room.collision, now)?);
                assert!(!peer.receive_native_throw(11, &p, &room.collision, now)?);
                created = Some((p.identity, now));
            }
            if created.is_some() {
                break;
            }
        }
        let (id, now) = created.context("Throw5 never created magic stick")?;
        for b in [&mut host, &mut peer] {
            let o = b.monsters[0]
                .objects
                .instances
                .iter()
                .find(|o| o.peer_id == Some(id))
                .unwrap();
            assert_eq!(o.hp, Some(10000));
            assert_eq!(o.received_state, Some(3));
            assert_eq!(o.attached.len(), 1);
            assert_eq!(o.attached[0].layer, 100);
            assert!(!o.attack_boxes().is_empty());
            b.monsters[0]
                .objects
                .advance(now + 501, [500, 300, 0], true)?;
            let o = b.monsters[0]
                .objects
                .instances
                .iter()
                .find(|o| o.peer_id == Some(id))
                .unwrap();
            assert_eq!(o.position()[2], 0);
            assert!(!o.dead);
        }
    }
    Ok(())
}

/// 原三组参数和十二组+274输出核对公共分段耐久与仅跳过目标回调的魔法门。
#[test]
fn noirpera_fallen_stick_original_parameters() -> Result<()> {
    let (pvf, _, _, _, _, _) = guardian_fixture()?;
    let evidence: serde_json::Value = serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/noirpera-fallen-guardian.json"
    ))?)?;
    let mut world = crate::passive_object::ObjectWorld::default();
    world.create(
        crate::passive_object::ObjectDefinition::load(&pvf, 30504)?.into(),
        [500., 300., 0.],
        true,
        0,
    )?;
    let o = &world.instances[0];
    assert_eq!(o.hp, Some(10000));
    assert_eq!(o.object_flags(), 0x421);
    assert_eq!(o.received_state, Some(3));
    for row in evidence["stick_damage_callback"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["present"] == true)
    {
        let attack = AttackInfo {
            attack_type: row["kind"].as_i64().unwrap() as i32,
            ..Default::default()
        };
        assert_eq!(
            o.accepts_object_damage_callback(&attack),
            row["base_called"].as_bool().unwrap()
        );
    }
    Ok(())
}

/// 原十秒到期和地图墙面碰撞经同一个公开ObjectWorld更新注销，耐久耗尽另走原状态一。
#[test]
fn noirpera_fallen_stick_collision_lifecycle() -> Result<()> {
    use crate::passive_object::{ObjectDefinition, ObjectSpawn, ObjectWorld, moving};
    use dnf_protocol::peer::DESTROY_OBJECT;
    let (pvf, room, _, _, _, _) = guardian_fixture()?;
    let definition: Arc<ObjectDefinition> = ObjectDefinition::load(&pvf, 30504)?.into();
    let particle = moving::load_motion(&pvf, "monster/skeleton/particle/magicstick.ptl")?;
    let mut world = ObjectWorld::default();
    world.create_moving(
        ObjectSpawn {
            definition: definition.clone(),
            level: 0,
            master: None,
        },
        particle,
        [500, 300, 10],
        true,
        0,
        None,
    )?;
    world.advance(9999, [500, 300, 0], true)?;
    assert_eq!(world.instances.len(), 1);
    assert_eq!(world.instances[0].position()[2], 0);
    world.advance(10000, [500, 300, 0], true)?;
    assert!(world.instances.is_empty());
    world.create_at_level(definition.clone(), [500., 300., 0.], true, 10001, 0)?;
    let o = &mut world.instances[0];
    o.peer_id = Some([0xF000, 33]);
    o.damage_contact(None, 10001, true, [500, 300, 0], false, 10002)?;
    assert!(o.dead);
    assert!(
        o.hp.is_some_and(|hp| hp > 0),
        "61EB00 restores segment HP before final removal"
    );
    world.collect_outputs();
    assert!(
        world.outputs.iter().any(
            |(_, _, _, c)| matches!(c,crate::action::Command::Sound(tag) if tag=="WOOD_CRASH")
        )
    );
    // 真正地图碰撞使用原PTL位置；墙面不会复制一份攻击或重建另一颗物件。
    let mut blocked = ObjectWorld::default();
    blocked.create_moving(
        ObjectSpawn {
            definition,
            level: 0,
            master: None,
        },
        moving::load_motion(&pvf, "monster/skeleton/particle/magicstick.ptl")?,
        [-100, 300, 10],
        true,
        0,
        None,
    )?;
    blocked.instances[0].peer_id = Some([0xF000, 34]);
    blocked.advance_on_map(1, [-100, 300, 0], true, Some(&room.collision))?;
    assert!(blocked.instances.is_empty() || blocked.instances[0].dead);
    let messages = blocked.take_messages();
    assert!(messages.iter().any(|m| m.opcode == DESTROY_OBJECT));
    Ok(())
}

/// 普通1006同样经17/18钻地、原角色目标和48012定点消息回放，再由槽2现身。
#[test]
fn noirpera_fallen_burrow_peer() -> Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, ObjectMessage, StationaryObjectPacket};
    let (_, room, mut host, mut peer, mut local, remote) = guardian_fixture()?;
    for b in [&mut host, &mut peer] {
        let m = &mut b.monsters[0];
        m.hp = m.max_hp() / 2;
        m.switch(State::Attack(m.data.attack_slot(3).unwrap()), 0)?;
    }
    let ani = &host.monsters[0].animation;
    let down = (f64::from(
        ani.clip
            .frames
            .iter()
            .take(10)
            .map(|f| f.delay_ms)
            .sum::<i32>(),
    ) * 100.
        / f64::from(ani.speed_percent))
    .ceil() as i32;
    let hp = host.monsters[0].hp;
    let mut underground = false;
    let mut warning = None;
    let mut emerged = false;
    for now in (0..down + 4031).step_by(10) {
        local.update(now, &Default::default(), None)?;
        host.update(&mut local, &room.collision, now, &[&remote])?;
        let m = &host.monsters[0];
        if !underground && m.attack_motion.underground.is_some() {
            underground = true;
            let packet = m.state_packet();
            assert_eq!(packet.state, 18);
            assert!(peer.receive_object(11, ObjectMessage::State(packet), &room.collision)?);
        }
        for message in std::mem::take(&mut host.summons.created)
            .into_iter()
            .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        {
            let p = StationaryObjectPacket::<0>::decode_body(&message.body)?;
            assert_eq!(
                (p.index, p.parameter, p.position),
                (48012, 1, [580, 300, 0])
            );
            assert!(!peer.receive_laser(22, &p, &room.collision, now)?);
            assert!(peer.receive_laser(11, &p, &room.collision, now)?);
            assert!(!peer.receive_laser(11, &p, &room.collision, now)?);
            warning = Some(p.identity);
        }
        if warning.is_some()
            && matches!(host.monsters[0].state,State::Attack(i) if host.monsters[0].data.skills[i].index==2)
        {
            emerged = true;
            break;
        }
    }
    assert!(underground && warning.is_some() && emerged);
    assert!(host.monsters[0].hp > hp);
    assert!(
        peer.monsters[0]
            .objects
            .instances
            .iter()
            .any(|o| o.peer_id == warning && o.definition.index == 48012)
    );
    Ok(())
}

/// 五组原7D85A0实际输出逐项核对，不把普通活动敌人过滤混入角色向量。
#[test]
fn noirpera_fallen_burrow_original_targets() -> Result<()> {
    let (_, _, mut battle, _, local, _) = guardian_fixture()?;
    let m = &mut battle.monsters[0];
    m.position = [300., 230., 0.];
    let evidence: serde_json::Value = serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/noirpera-fallen-guardian.json"
    ))?)?;
    for row in evidence["burrow_targets"].as_array().unwrap() {
        let scene = row["targets"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let mut c = native_scene::character(
                    &local,
                    crate::action::Kind::Character(i as u8),
                    t[2].as_u64().unwrap() as u16,
                )
                .unwrap()
                .candidate;
                c.position = [
                    t[0].as_i64().unwrap() as i32,
                    t[1].as_i64().unwrap() as i32,
                    0,
                ];
                let id = [0x111, 11 + i as u16];
                c.key = crate::action::Key::Character(id);
                c.network = Some(id);
                c
            })
            .collect::<Vec<_>>();
        let expected = row["selected"].as_u64().map(|i| scene[i as usize].position);
        assert_eq!(m.nearest_burrow_target(&scene), expected, "{row}");
    }
    Ok(())
}

/// 完整父回调和CNSkeleton策略的144组输出共用已实现模式引擎，原Noire普通工厂不自造追击模式。
#[test]
fn noirpera_fallen_original_ai_modes() -> Result<()> {
    let (_, _, mut battle, _, _, _) = guardian_fixture()?;
    let m = &mut battle.monsters[0];
    assert!(m.underfoot_mode());
    let evidence: serde_json::Value = serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/noirpera-fallen-guardian.json"
    ))?)?;
    for row in evidence["ai_modes"].as_array().unwrap() {
        m.switch(State::Waiting, 0)?;
        m.native_ai_mode = Default::default();
        m.native_ai_mode.mode = row["mode"].as_i64().unwrap() as i32;
        m.native_ai_mode.pattern = row["pattern"].as_i64().unwrap() as i32;
        m.info.monster_type = row["role"].as_u64().unwrap() as u8;
        m.advance_underfoot_ai(row["target"].as_bool().unwrap().then_some([580, 300, 0]), 0)?;
        assert_eq!(
            m.native_ai_mode.mode,
            row["result"].as_i64().unwrap() as i32,
            "{row}"
        );
    }
    Ok(())
}

/// 普通13和STUCK均在目标主回调播放受击声，两席按同一消息执行，不二次广播声音。
#[test]
fn noirpera_fallen_target_feedback() -> Result<()> {
    for stuck in [false, true] {
        let (pvf, _, mut host, mut peer, mut player, _) = guardian_fixture()?;
        let target = host.monsters[0].identity();
        let attack = &mut player.runtime.resources.motions.attack;
        attack.attack_enemy = true;
        attack.attack_type = 2;
        attack.damage = 123.;
        attack.weapon_damage_apply = false;
        let packet = crate::dungeon::battle::hit::contact_packet(
            &mut player,
            [0x111, 11],
            target,
            CollisionBox {
                origin: [500., 300., 20.],
                size: [2.; 3],
            },
            stuck,
        );
        // 两端各自保存该攻击者的命中历史。共用角色会被第二席的重复命中门拒绝。
        let mut replica = actor(&pvf, 11, player.runtime.position())?;
        replica.runtime.controlling = false;
        replica.runtime.resources.motions.attack = player.runtime.resources.motions.attack.clone();
        for (b, attacker) in [(&mut host, &mut player), (&mut peer, &mut replica)] {
            b.monsters[0].native.sounds.clear();
            assert!(b.receive_hit(attacker, packet.clone())?);
            assert!(!b.receive_hit(attacker, packet.clone())?);
            assert_eq!(b.monsters[0].native.sounds, ["R_SKELETON_DMG"]);
        }
    }
    Ok(())
}
