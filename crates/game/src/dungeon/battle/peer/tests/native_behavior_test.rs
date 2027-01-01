//! 由原工厂分派的同类怪物必须分别加载自己的 MOB，不能复用另一编号的技能数据。
use super::*;

/// 只替换 MAP 登记编号，仍经正式模板、装备、原槽与出生流程。
pub(super) fn native_monster(
    pvf: &Archive,
    maps: &MapCatalog,
    room: &Room,
    source: &MapMonster,
    id: u16,
) -> Result<Monster> {
    let mut info = source.clone();
    info.monster_index = id;
    let data = Template::load(
        pvf,
        &Doc::paths(pvf)?,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(room.monster_difficulty, room.start.map_random_seed),
    )?;
    Monster::spawn(Arc::new(data), info, [250, 180, 0], true, 0)
}

/// 501FA0 和 502010 的开关与点数独立，重播同一状态不应叠加。
#[test]
fn native_behavior_attack_armor() -> Result<()> {
    let (pvf, room, battle, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    for id in [14, 15, 16, 17, 202, 273, 50071, 3000, 3002, 61730, 61154] {
        let mut m = native_monster(&pvf, &maps, &room, &battle.monsters[0].info, id)?;
        let mut other = Monster::spawn(m.data.clone(), m.info.clone(), [250, 180, 0], true, 0)?;
        assert_eq!(m.attack_armor(), None);
        for now in [1, 2] {
            m.switch(State::Attack(0), now)?;
            assert_eq!(
                m.attack_armor(),
                Some(if id == 3002 { 0 } else { 50 }),
                "{id}"
            );
            assert!(m.super_armor());
            assert!(
                other.receive(&room.collision, ObjectMessage::State(m.state_packet()))?,
                "{id}"
            );
            assert_eq!(other.attack_armor(), m.attack_armor());
        }
        m.switch(State::Waiting, 3)?;
        assert!(other.receive(&room.collision, ObjectMessage::State(m.state_packet()))?);
        assert_eq!(other.attack_armor(), None);
        assert_eq!(m.attack_armor(), None);
    }
    Ok(())
}

/// 同虚表的派生技能连同替换模板一起检查，仍保留各自的原槽及 int data。
#[test]
fn native_behavior_variants() -> Result<()> {
    let (pvf, room, battle, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let spawn = |id| {
        native_monster(&pvf, &maps, &room, &battle.monsters[0].info, id)
            .with_context(|| format!("MOB {id}"))
    };
    for id in [61202, 61323] {
        let m = spawn(id)?;
        assert!(m.data.floating_height > 0);
        assert!(!m.shows_flying_monster_mark());
    }
    assert!(spawn(50507)?.shows_flying_monster_mark());
    assert!(spawn(61004)?.grab_disabled);
    assert!(!spawn(61001)?.grab_disabled);
    for id in [403, 404, 406, 408, 409, 50034] {
        assert!(!spawn(id)?.rising(), "{id}");
    }
    for id in [400, 401, 405, 407] {
        assert!(spawn(id)?.rising(), "{id}");
    }
    for id in [3016, 3017] {
        assert!(native_rtti::ghoul_rise(id));
    }
    for id in [50010, 56416, 50011, 56415] {
        assert_eq!(
            spawn(id)?.thunder(),
            matches!(id, 50010 | 56416).then_some((30074, 10, 30)),
            "{id}"
        );
    }
    for (id, percent) in [(50090, 300), (55026, 10)] {
        let mut m = spawn(id)?;
        assert_eq!(m.data.entrance_pair.as_ref().unwrap()[2], percent);
        assert_eq!(m.native_circle_child(35), Some((1095, 35)));
        m.switch(State::Custom(0), 1)?;
        assert!(m.dingo_guarding());
        assert!(m.guard_regeneration().is_some());
        m.switch(State::Waiting, 2)?;
        assert!(m.guard_regeneration().is_none());
    }
    for id in [50066, 60109] {
        let mut m = spawn(id)?;
        for code in [27, 28] {
            assert!(m.receive_knight_state(code, &[0], 1)?);
        }
    }
    for (id, expected) in [(1011, 1500), (60116, 3000)] {
        let m = spawn(id)?;
        assert!(
            matches!(m.data.native.as_ref().unwrap().drake.as_deref(),Some(crate::dungeon::battle::drake::Parameters::Offering{delay,..}) if *delay==expected)
        );
    }
    for id in [253, 60100] {
        assert!(spawn(id)?.data.attack_motion.can_bite());
    }
    for id in [9, 55022] {
        let mut m = spawn(id)?;
        assert_eq!(m.data.attack_motion.kinol.unwrap().1, 50);
        m.switch(State::Attack(m.data.attack_slot(1).unwrap()), 1)?;
        m.attack_motion.line = Some(170);
        assert_eq!(m.state_packet().arguments, [1, 170, 80]);
    }
    for id in [50069, 50507] {
        let mut m = spawn(id)?;
        assert_eq!(m.attack_armor(), None);
        for slot in [2, 3] {
            m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 1)?;
            assert_eq!(m.super_armor(), slot == 3);
            m.switch(State::Waiting, 2)?;
            assert!(!m.super_armor());
        }
    }
    for (id, slot, count) in [
        (422, 0, 3),
        (422, 1, 2),
        (55027, 0, 3),
        (55027, 1, 2),
        (750, 2, 5),
        (751, 2, 5),
        (752, 2, 5),
        (55021, 2, 5),
        (6, 0, 1),
        (211, 2, 1),
        (60114, 2, 1),
        (60107, 2, 1),
    ] {
        let m = spawn(id)?;
        assert_eq!(
            m.data.skills[m.data.attack_slot(slot).unwrap()]
                .throws
                .len(),
            count,
            "{id}"
        );
    }
    for id in [210, 212, 50001, 50033, 50501, 55003, 55011, 60114] {
        assert!(spawn(id)?.data.attack_motion.can_bite(), "{id}");
    }
    for (id, slot, value) in [
        (60105, 0, 40),
        (60106, 6, 10),
        (60107, 1, 1),
        (760, 1, 7),
        (50501, 5, 3000),
    ] {
        let m = spawn(id)?;
        assert_eq!(m.data.magma.as_ref().unwrap().ints[slot], value);
    }
    // 战场模板使用 2000 起的特殊能力表，不虚构普通 MAP 等级。
    for id in [40003, 41003] {
        let mut throws = vec![];
        attack_motion::projectiles(&pvf, id, 0, &mut throws)?;
        assert_eq!(throws.len(), 1);
    }
    for id in [3015, 10004, 42003, 43003, 43001, 3014, 60104] {
        let (path, mob) = Doc::load(&pvf, &Doc::paths(&pvf)?, id)?;
        let mut info = battle.monsters[0].info.clone();
        info.monster_index = id;
        let motion = attack_motion::Parameters::load(&info, &mob, &pvf, &path, |_, _| Ok(None))?;
        if id == 43001 {
            assert_eq!(motion.kinol.unwrap().1, 50);
        }
        if matches!(id, 3014 | 60104) {
            assert!(native_rtti::keraha(id));
        }
    }
    Ok(())
}

/// 独立准备层按原槽选择，重入不累加，退出后移除。
#[test]
fn native_behavior_ready_layers() -> Result<()> {
    let (pvf, room, battle, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut m = native_monster(&pvf, &maps, &room, &battle.monsters[0].info, 1081)?;
    for (now, slot) in [(1, 2), (2, 2), (3, 6)] {
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), now)?;
        assert_eq!(
            m.attached.iter().map(|(a, _)| a.layer).collect::<Vec<_>>(),
            [-100, -100, 100, 100]
        );
        assert!(m.attached.iter().all(|(a, _)| a.clock.frame == Some(0)));
    }
    m.switch(State::Waiting, 4)?;
    assert!(m.attached.is_empty());
    Ok(())
}

/// 原版百分比步长、半霸体、破甲以及 30h 的控制者和重复包边界。
#[test]
fn native_behavior_script_armor() -> Result<()> {
    use dnf_protocol::peer::{MONSTER_ARMOR, MonsterArmorPacket};
    let (pvf, room, mut host, group) = fixture()?;
    let (_, _, mut peer, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let source = host.monsters[0].info.clone();
    let spawn =
        |id| native_monster(&pvf, &maps, &room, &source, id).with_context(|| format!("MOB {id}"));
    let mut m = spawn(33)?;
    let step = (m.max_hp().wrapping_mul(70) as f64 * f64::from(0.01_f32)) as i32;
    m.hp = m.max_hp() - step;
    m.advance_script_armor(1, true)?;
    assert!(!m.script_protects(true));
    m.hp -= 1;
    m.advance_script_armor(2, true)?;
    assert!(m.script_protects(true));
    m.armor_contact(true, 300, 2)?;
    assert_eq!(m.script_armor_layers().count(), 0);
    let mut m = spawn(77)?;
    m.switch(State::Attack(m.data.attack_slot(1).unwrap()), 1)?;
    assert!(!m.script_protects(true));
    assert!(m.script_protects(false));
    m.armor_contact(true, 300, 1)?;
    assert_eq!(m.script_armor_layers().count(), 2);
    m.switch(State::Waiting, 2)?;
    assert!(!m.script_protects(false));
    for (b, actor) in [(&mut host, 11), (&mut peer, 22)] {
        b.monsters = vec![spawn(3001)?];
        b.install_control(actor, Some(group.clone()), 0);
        b.monsters[0].set_master(Some(11), 0);
        b.monsters[0].advance_script_armor(10000, actor == 11)?;
        assert!(!b.monsters[0].script_protects(true));
        b.monsters[0].advance_script_armor(10001, actor == 11)?;
        assert_eq!(b.monsters[0].script_protects(true), actor == 11);
    }
    let m = &mut host.monsters[0];
    let msg = m.sync.armor.remove(0).message();
    assert_eq!(
        (msg.kind, msg.opcode, msg.body.len()),
        (2, MONSTER_ARMOR, 19)
    );
    let packet = MonsterArmorPacket::decode_body(&msg.body)?;
    assert!(MonsterArmorPacket::decode_body(&msg.body[..18]).is_err());
    assert!(!peer.receive_monster_armor(22, packet, 10001));
    assert!(!peer.receive_monster_armor(11, MonsterArmorPacket { index: 9, ..packet }, 10001));
    assert!(peer.receive_monster_armor(11, packet, 10001));
    assert!(!peer.receive_monster_armor(11, packet, 10002));
    assert!(peer.monsters[0].script_protects(true));
    m.armor_contact(true, 400, 10001)?;
    assert!(
        m.script_armor_layers()
            .next()
            .unwrap()
            .0
            .path
            .ends_with("newsuperarmorlarge.ani")
    );
    m.damage_script_armor(m.max_hp());
    m.advance_script_armor(10002, true)?;
    assert!(!m.script_protects(false));
    let broken = m.sync.armor.remove(0);
    assert!(!broken.active);
    assert!(peer.receive_monster_armor(11, broken, 10002));
    assert!(!peer.monsters[0].script_protects(false));
    assert!(peer.monsters[0].sync.armor.is_empty());
    m.advance_script_armor(20002, true)?;
    assert!(!m.script_protects(true));
    m.advance_script_armor(20003, true)?;
    assert!(m.script_protects(true));
    let mut m = spawn(40)?;
    m.switch(State::Attack(m.data.attack_slot(2).unwrap()), 0)?;
    assert!(m.script_protects(true));
    m.damage_script_armor(m.max_hp());
    m.advance_script_armor(1, true)?;
    assert!(!m.script_protects(true));
    m.switch(State::Attack(m.data.attack_slot(2).unwrap()), 2)?;
    assert!(m.script_protects(true));
    Ok(())
}

/// 反击门只在控制端命中后抽取，回血不取消已开启的反击。
#[test]
fn native_behavior_counter_and_jump() -> Result<()> {
    let (pvf, room, battle, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let spawn = |id| {
        native_monster(&pvf, &maps, &room, &battle.monsters[0].info, id)
            .with_context(|| format!("MOB {id}"))
    };
    let attack = AttackInfo {
        damage_reaction: 1,
        ..Default::default()
    };
    for (id, slot, limit, chance) in [
        (1013, 0, 0, 5),
        (55010, 0, 0, 5),
        (50084, 3, 0, 30),
        (50505, 3, 0, 20),
        (1071, 2, 100, 25),
        (50087, 2, 50, 25),
    ] {
        let mut m = spawn(id)?;
        if limit > 0 {
            // 87B083 的首行初值为关闭。先经 87ABD0 打开无色门，再独立检查生命与抽签边界。
            assert!(!m.thief_counter_open());
            m.thief_cube();
            assert!(m.thief_counter_open());
            m.hp = m.max_hp() / (100 / limit);
            m.advance_counter();
            assert!(!m.counter_on_hit(&attack, false, 1, || panic!("counter at threshold"))?);
            m.hp -= 1;
        }
        m.advance_counter();
        m.hp = m.max_hp();
        m.advance_counter();
        if slot == 0 {
            assert!(!m.counter_on_hit(&attack, true, 1, || panic!("ranged"))?);
        }
        // 只更换状态码，独立于 ANI 的受击类型验证 50A2D1 的拒绝条件。
        let original = m.state;
        m.state = State::Damage;
        assert!(!m.counter_on_hit(&attack, false, 1, || panic!("grounded state 4"))?);
        m.state = State::Knockback(0);
        let mut drawn = false;
        assert!(!m.counter_on_hit(&attack, false, 1, || {
            drawn = true;
            chance
        })?);
        assert!(drawn);
        m.state = original;
        assert!(!m.counter_on_hit(&attack, false, 1, || chance)?);
        assert!(m.counter_on_hit(&attack, false, 1, || chance - 1)?, "{id}");
        assert_eq!(m.state_packet().arguments, vec![slot]);
    }
    for (id, slot, extra) in [(1016, 2, None), (1017, 5, Some(2)), (50086, 3, Some(2))] {
        let mut m = spawn(id)?;
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 1)?;
        m.jump_contact(2)?;
        assert_eq!(m.attack_motion.extra, extra);
        assert_eq!(m.state_packet().arguments, vec![slot as i32]);
    }
    Ok(())
}

/// 三种抓取共享状态十四和十五，附着者只减速，不锁死角色，重复包不得延长关系。
#[test]
fn native_behavior_hold() -> Result<()> {
    let (pvf, room, battle, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut player = actor(&pvf, 11, [300, 180, 0])?;
    for (id, slot, extra, rat) in [
        (1069, 2, 0, false),
        (1070, 2, 0, false),
        (1072, 2, 0, false),
        (1079, 1, 0, true),
        (1083, 0, 1, false),
        (1097, 1, 0, true),
        (1101, 1, 0, true),
        (50084, 2, 0, false),
        (50092, 2, 0, false),
        (50093, 2, 0, false),
        (50505, 2, 0, false),
        (55012, 2, 0, false),
    ] {
        let mut m = native_monster(&pvf, &maps, &room, &battle.monsters[0].info, id)
            .with_context(|| format!("MOB {id}"))?;
        let mut peer = Monster::spawn(m.data.clone(), m.info.clone(), [250, 180, 0], true, 0)?;
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 1)?;
        peer.receive(&room.collision, ObjectMessage::State(m.state_packet()))?;
        assert!(m.hold_contact(&player, true, 2)?);
        let pkt = m.state_packet();
        assert_eq!(
            (pkt.state, pkt.arguments.as_slice()),
            (14, &[0x111, 11][..]),
            "{id}"
        );
        assert!(peer.receive(&room.collision, ObjectMessage::State(pkt.clone()))?);
        assert!(!peer.receive(&room.collision, ObjectMessage::State(pkt))?);
        assert_eq!(peer.attack_motion.extra, Some(extra));
        assert_eq!(m.script_hold([0x111, 11]).is_some(), !rat);
        m.hold_modifier(&mut player);
        if rat {
            assert_eq!(
                player
                    .runtime
                    .appendages
                    .changes()
                    .map(|c| c.kind)
                    .collect::<Vec<_>>(),
                [10, 11]
            );
            m.interrupt_hold(Some([0x111, 11]));
            assert_eq!(m.state_packet().state, 14);
            m.interrupt_hold(Some([0x111, 22]));
            assert_eq!(m.state_packet().state, 15);
            assert!(peer.receive(&room.collision, ObjectMessage::State(m.state_packet()))?);
        }
        m.switch(State::Waiting, 3)?;
        m.hold_modifier(&mut player);
        assert_eq!(player.runtime.appendages.changes().count(), 0);
        assert!(m.script_hold([0x111, 11]).is_none());
    }
    Ok(())
}

/// 4EA05B 的无色事件只选施放者，普通瞬移选最远者，出现延迟和槽冷却均严格超过才触发。
#[test]
fn native_behavior_warp() -> Result<()> {
    let (pvf, room, battle, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let player = actor(&pvf, 11, [350, 180, 0])?;
    let far = actor(&pvf, 22, [550, 180, 0])?;
    for id in [1072, 55012] {
        for (slot, v) in [(4, &far), (7, &player)] {
            let mut m = native_monster(&pvf, &maps, &room, &battle.monsters[0].info, id)?;
            let i = m.data.attack_slot(slot).unwrap();
            if slot == 4 {
                m.switch(State::Attack(i), 1)?;
            } else {
                m.warp_cube(player.runtime.network_identity, 1)?;
            }
            assert_eq!(m.state, State::Attack(i));
            let right = v.runtime.resources.facing == MovementDirection::Right;
            let x = v.runtime.position()[0] + if right { -50 } else { 50 };
            let mut caster = actor(&pvf, 11, player.runtime.position())?;
            assert!(!m.advance_warp(&mut caster, &[&far], &room.collision, true, 2)?);
            m.animation.finished = true;
            assert!(m.advance_warp(&mut caster, &[&far], &room.collision, true, 3)?);
            assert_eq!(m.position(), [x, 180, 0]);
            assert_eq!(m.right, right);
            assert!(m.advance_warp(&mut caster, &[&far], &room.collision, true, 803)?);
            assert_eq!(m.state, State::Attack(i));
            m.advance_warp(&mut caster, &[&far], &room.collision, true, 804)?;
            assert_eq!(m.state_packet().arguments, [0]);
            m.warp_timers(10003);
            assert!(matches!(m.attack_timers[i], AttackTimer::Disabled));
            m.warp_timers(10004);
            assert!(matches!(m.attack_timers[i], AttackTimer::Ready));
        }
    }
    Ok(())
}

/// 反射同一份物件后，旧身份注销，控制端和观察端都沿新的方向继续相同年龄的 PTL。
#[test]
fn native_behavior_reflection() -> Result<()> {
    use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket, passive_network};
    let (pvf, room, mut host, group) = fixture()?;
    let (_, _, mut peer, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let source = host.monsters[0].info.clone();
    let shot = Projectile::load(&pvf, 30075, "monster/goblin/particle/fastthrowstone.ptl")?;
    for (id, slot) in [(56117, 4), (61143, 5), (61146, 5)] {
        let mut player = actor(&pvf, 11, [300, 180, 0])?;
        for (b, local) in [(&mut host, 11), (&mut peer, 22)] {
            b.monsters = vec![
                native_monster(&pvf, &maps, &room, &source, id)
                    .with_context(|| format!("MOB {id}"))?,
            ];
            b.install_control(local, Some(group.clone()), 0);
            let m = &mut b.monsters[0];
            m.set_master(Some(11), 0);
            let mut world = ObjectWorld::default();
            let o = shot.fire(
                &mut world,
                0,
                [180, 180, 70],
                true,
                shot.lifetime().unwrap(),
                [0, 0],
            )?;
            o.peer_id = Some([passive_network(1), 12]);
            assert!(!m.reflect_contact(Some(o), local == 11, 40, || panic!("idle"))?);
            m.switch(
                State::Attack(
                    m.data
                        .attack_slot(slot)
                        .with_context(|| format!("slot {id}"))?,
                ),
                1,
            )?;
            assert!(m.reflect_contact(Some(o), local == 11, 40, || 99)?);
            assert_eq!(o.dead, local == 11);
            if local == 22 {
                m.objects = world;
            }
        }
        let m = &mut host.monsters[0];
        m.create_reflections(&mut player, 0, 40, true, &mut host.summons)?;
        let messages = &m.sync.reflected;
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].opcode, 0x17);
        let body = &messages[1].body;
        let (mut pkt, age) = PassiveObjectPacket::<ParticleMovement>::decode_particle_at(body)?;
        assert_eq!(age, 40);
        assert!(!pkt.motion.right);
        assert!(PassiveObjectPacket::<ParticleMovement>::decode_particle(body).is_err());
        // 原物件仍存在时不得接受创建，17 的身份必须命中且只能注销一次。
        assert!(!peer.receive_reflection(11, body, 40)?);
        let old = dnf_protocol::peer::DestroyObjectPacket::decode_body(&messages[0].body)?.0;
        let target = peer.monsters[0].identity();
        assert!(!peer.receive_native_interception(old, [0, 0])?);
        assert!(peer.receive_native_interception(old, target)?);
        assert!(!peer.receive_native_interception(old, target)?);
        assert!(peer.expects_reflection(target));
        assert!(!peer.receive_reflection(22, body, 40)?);
        pkt.motion.position[0] += 1;
        assert!(!peer.receive_reflection(11, &pkt.encode_particle_at(age)?, 40)?);
        assert!(peer.receive_reflection(11, body, 40)?);
        assert!(!peer.receive_reflection(11, body, 40)?);
        let a = m.objects.instances.last().unwrap();
        let b = peer.monsters[0].objects.instances.last().unwrap();
        assert_eq!(a.position(), b.position());
        assert_eq!(a.team, Some(m.team().into()));
        assert_eq!(a.motion.elapsed_ms(55), 55);
        assert!(player.objects.summon_ids.contains(&pkt.identity[1]));
        m.objects.instances.last_mut().unwrap().destroy()?;
        host.retire_summons(&mut player, &[]);
        assert!(!player.objects.summon_ids.contains(&pkt.identity[1]));
    }
    Ok(())
}

/// 7AC7A0 按真实 MAP 坐标绑定，62408D 的第 20 次命中触发控制端 19 和双方落地。
#[test]
fn native_behavior_chandelier() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    for (map, row, id, lamp, point) in [
        (16103, 4, 61119, 8567, [476, 266, 160]),
        (16103, 6, 61121, 8566, [1014, 321, 160]),
        (16105, 0, 61122, 8566, [869, 172, 160]),
    ] {
        let (pvf, room, mut host, party) = placement_fixture(map, row, 45)?;
        let (_, _, mut peer, _) = placement_fixture(map, row, 45)?;
        let mut lamps = ObjectWorld::default();
        let mut remote = ObjectWorld::default();
        let [x, y, z] = point;
        for (b, world, local) in [(&mut host, &mut lamps, 11), (&mut peer, &mut remote, 22)] {
            b.install_control(local, Some(party.clone()), 0);
            b.monsters[0].set_master(Some(11), 0);
            assert_eq!(b.monsters[0].info.monster_index, id);
            assert_eq!(b.monsters[0].position(), [x, y, 0]);
            world.create_stationary(
                ObjectDefinition::load(&pvf, lamp)?.into(),
                point,
                true,
                1,
                0,
                (dnf_protocol::peer::MAP_OBJECT_NETWORK, Some(7)),
            )?;
            b.sync_chandeliers(world, 0)?;
            assert_eq!(b.monsters[0].position(), [x, y + 1, z + 10]);
            assert!(b.monsters[0].on_chandelier());
            for n in 1..20 {
                assert!(world.instances[0].trigger_contact(true, false, false, n)?);
                b.sync_chandeliers(world, n)?;
                assert!(b.monsters[0].on_chandelier());
            }
            assert!(world.instances[0].trigger_contact(true, false, false, 20)?);
            b.sync_chandeliers(world, 20)?;
        }
        let state = host.monsters[0].state_packet();
        assert_eq!(state.state, 19);
        let m = &mut peer.monsters[0];
        assert!(m.on_chandelier());
        assert!(m.receive(&room.collision, ObjectMessage::State(state.clone()))?);
        assert!(!m.receive(&room.collision, ObjectMessage::State(state))?);
        assert!(m.chandelier_falling());
        peer.sync_chandeliers(&mut remote, 20)?;
        let m = &mut host.monsters[0];
        m.advance_chandelier_fall(&room.collision, 100, 120, true)?;
        assert!((1..170).contains(&m.position()[2]));
        m.advance_chandelier_fall(&room.collision, 900, 1020, true)?;
        assert_eq!(m.position()[2], 0);
        assert_eq!(m.state, State::Waiting);
    }
    Ok(())
}

/// 普通食尸鬼退出第零帧后只挂载两层，结束时不得创建摩根的光环。
#[test]
fn native_behavior_ghoul_rise() -> Result<()> {
    let (pvf, room, mut b, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let base = b.monsters[0].info.clone();
    for id in [400, 401, 405, 407] {
        let m = native_monster(&pvf, &maps, &room, &base, id)?;
        let duration = m.animation.clip.duration_ms();
        b.monsters = vec![m];
        b.install_control(11, None, 0);
        let mut a = actor(&pvf, 11, [250, 180, 0])?;
        b.update(&mut a, &room.collision, 1, &[])?;
        assert_eq!(
            b.monsters[0]
                .attached
                .iter()
                .map(|(layer, _)| layer.layer)
                .collect::<Vec<_>>(),
            [-100, 100],
            "{id}"
        );
        b.update(&mut a, &room.collision, duration + 1, &[])?;
        assert!(!b.monsters[0].rising());
        assert!(b.monsters[0].act_effects.curse.is_none());
    }
    Ok(())
}

/// 7AF894 在首次碰壁时读取开关。副本也震屏，同一动作重复更新不重复触发。
#[test]
fn native_behavior_dash_shake() -> Result<()> {
    let (pvf, room, battle, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    for (id, slot, count) in [(1017, 6, 1), (50086, 6, 1), (1030, 3, 0)] {
        for local in [true, false] {
            let mut m = native_monster(&pvf, &maps, &room, &battle.monsters[0].info, id)?;
            m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
            m.right = false;
            m.set_attack_position([0, 180, 0]);
            let mut random = crate::random::SeededRandom { seed: 1 };
            for t in [1000, 1001] {
                m.advance_attack_motion(
                    &room.collision,
                    t,
                    1,
                    &mut vec![],
                    local,
                    [0; 3],
                    [0; 2],
                    &mut random,
                )?;
            }
            assert_eq!(
                m.objects
                    .outputs
                    .iter()
                    .filter(|o| matches!(o.3, crate::action::Command::Shake([10, 1000])))
                    .count(),
                count,
                "{id}"
            );
        }
    }
    Ok(())
}

/// +60C 相同才复用对齐和骷髅的移动策略，猎手的改队不传给护卫。
#[test]
fn native_behavior_dispatch_modes() -> Result<()> {
    let (pvf, room, battle, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let spawn = |id| native_monster(&pvf, &maps, &room, &battle.monsters[0].info, id)
        .with_context(|| format!("MOB {id}"));
    for id in [1095, 55013, 1098] {
        let mut m = spawn(id)?;
        assert!(m.underfoot_mode());
        m.change_native_ai_mode(13, 0)?;
        for (now, mode) in [(340, 1), (680, 2)] {
            m.advance_underfoot_ai(Some([300, 181, 0]), now)?;
            assert_eq!(m.native_ai_mode.mode, mode);
        }
        m.advance_underfoot_ai(None, 1020)?;
        assert_eq!(m.native_ai_mode.mode, 1);
        if id != 1098 {
            assert_eq!(m.data.skills[m.data.attack_slot(0).unwrap()].throws.len(), 1);
        }
    }
    for id in [1000, 1001, 1006, 1090, 10003, 50073, 50074, 50075, 50076, 55004,
               55017, 55019, 60008, 60009, 60020, 60021, 60022, 60023, 60113, 60115] {
        let mut m = spawn(id)?;
        assert!(m.underfoot_mode(), "{id}");
        m.change_native_ai_mode(13, 0)?;
        m.advance_underfoot_ai(Some([400, 180, 0]), 340)?;
        assert_eq!(m.native_ai_mode.mode, if id == 50074 {13} else {4}, "{id}");
        m.advance_underfoot_ai(None, 680)?;
        assert_eq!(m.native_ai_mode.mode, 13, "{id}");
    }
    for id in [61347, 61348, 61349, 61522] {
        assert!(spawn(id)?.shows_overhead_gauge(), "{id}");
    }
    assert!(!spawn(1095)?.shows_overhead_gauge());
    Ok(())
}

/// 85DCAF、85DCBB 两个扑击槽共用抓咬命中。普通白色猫妖的第四槽不进入抓咬。
#[test]
fn native_behavior_penril_contact() -> Result<()> {
    let (pvf, room, battle, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    for (id, slot, expected) in [(5004, 3, true), (5004, 4, true), (5003, 4, false)] {
        let mut m = native_monster(&pvf, &maps, &room, &battle.monsters[0].info, id)?;
        let mut other = Monster::spawn(m.data.clone(), m.info.clone(), [250, 180, 0], true, 0)?;
        let mut p = actor(&pvf, 11, [300, 180, 0])?;
        p.update(0, &Default::default(), Some(&room.collision))?;
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
        assert_eq!(m.try_bite(&room.collision, &mut p, 0)?, expected);
        if expected {
            let packet = m.state_packet();
            assert_eq!(packet.state, 17);
            assert!(other.receive(&room.collision, ObjectMessage::State(packet))?);
            assert!(other.biting([0x111, 11]));
        }
    }
    Ok(())
}

/// +6E0/+6E4 只修改实例，在控制端和接收端重放同一串差值后仍保持相同。
#[test]
fn native_behavior_condition_dispatch() -> Result<()> {
    use dnf_protocol::peer::MonsterAICondition;
    let (pvf, room, mut peer, group) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let source = peer.monsters[0].info.clone();
    let spawn = |id| native_monster(&pvf, &maps, &room, &source, id);
    for id in [413, 760, 761, 762, 50030, 50031, 50032, 60105, 60106, 60107] {
        let mut m = spawn(id)?;
        // 760、50030、60107 声明 [targeting downed]，普通实例仍保留 +258E 初值。
        assert!(!m.targeting.downed, "{id}");
        m.targeting.extrema[0] = 2;
        m.apply_condition([2, 1]);
        let changes = matches!(id, 413 | 761 | 50031 | 60106);
        assert_eq!(m.targeting.elements[0], changes, "{id}");
        assert_eq!(m.targeting.extrema[0], if changes { 0 } else { 2 });
    }
    for id in [210, 50033, 50501, 60114] {
        let mut m = spawn(id)?;
        assert!(m.apply_condition([0, 0]));
        assert!(m.targeting.statuses[11]);
        assert_eq!(m.targeting.extrema, [0, 2, 0]);
    }
    for id in [220, 221, 55028] {
        let mut m = spawn(id)?;
        m.apply_condition([2, 2]);
        assert!(m.targeting.appendage);
    }
    let mut lotus = spawn(3002)?;
    lotus.apply_condition([2, 0]);
    assert_eq!(lotus.lotus_chance, Some(20));
    lotus.apply_condition([2, 1]);
    assert_eq!(lotus.lotus_chance, Some(20));
    lotus.apply_condition([0, 0]);
    assert_eq!(lotus.lotus_chance, Some(20));
    let mut m = spawn(500)?;
    let mut enemy = m.instance_candidate();
    enemy.key = crate::action::Key::Character([0x111, 1]);
    enemy.team = Some(0);
    m.control.target = Some(enemy.key);
    m.vapor.scene = vec![enemy].into();
    m.condition_warlike = 50 - m.data.targeting.warlike;
    assert_eq!(m.approach_step(4, [1,-1], ||49), [1,-1]);
    assert_eq!(m.approach_step(4, [1,-1], ||50), [-1,1]);
    for mode in [5,6,7,9,10,11,12,24] {
        assert_eq!(m.approach_step(mode, [1,-1], ||panic!()), [1,-1]);
    }
    for (id, slot) in [(53, 2), (202, 3), (3002, 16), (50012, 3), (56417, 3)] {
        let mut m = spawn(id)?;
        let i = m.data.attack_slot(slot).unwrap();
        m.attack_timers[i] = AttackTimer::DisabledRunning(27);
        m.apply_condition([0, 0]);
        assert!(matches!(m.attack_timers[i], AttackTimer::Running(27)));
        m.apply_condition([0, 1]);
        assert!(matches!(m.attack_timers[i], AttackTimer::Running(27)));
        m.apply_condition([2, 1]);
        assert!(matches!(m.attack_timers[i], AttackTimer::DisabledRunning(27)));
    }
    for (id, slot, factor) in [(21, 1, 2.), (55022, 0, 1.), (5004, 4, 1.3), (270, 0, 3.)] {
        let mut m = spawn(id)?;
        let twin = Monster::spawn(m.data.clone(), m.info.clone(), [250, 180, 0], true, 0)?;
        let base = m.data.attack_kinds[slot].parameters[0];
        peer.monsters = vec![twin];
        peer.install_control(22, Some(group), 0);
        peer.monsters[0].set_master(Some(11), 0);
        for (hp, allies, expected) in [(2, 0, base * factor), (2, 0, base * factor), (0, 2, if id == 5004 { base } else { base * factor })] {
            let changed = m.apply_condition([hp, allies]);
            assert_eq!(peer.receive_monster_ai_condition(11, &[MonsterAICondition { object: m.identity(), hp, allies }]), changed);
            for monster in [&m, &peer.monsters[0]] {
                assert_eq!(monster.condition_chance(slot, base), expected, "{id}");
                assert_eq!(monster.data.attack_kinds[slot].parameters[0], base);
            }
        }
    }
    Ok(())
}

/// 7D7E50、7DB090、7D8390。触发距离和两项随机阈值均使用严格小于，05 重放不重复说话。
#[test]
fn native_behavior_szak_guard() -> Result<()> {
    use dnf_pvf::character::TextValue;
    let (pvf, room, battle, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut m = native_monster(&pvf, &maps, &room, &battle.monsters[0].info, 50074)?;
    let mut peer = Monster::spawn(m.data.clone(), m.info.clone(), [250, 180, 0], true, 0)?;
    m.switch(State::Waiting, 0)?;
    assert_eq!(m.data.szak_guard, Some([30, 60]));
    let close = Some(([349, 180, 0], 8, true));
    m.advance_szak(Some(([350, 180, 0], 8, true)), 1, || panic!())?;
    m.advance_szak(Some(([349, 180, 0], 12, false)), 2, || panic!())?;
    m.advance_szak(close, 3, || 30)?;
    assert!(!m.szak_guarding());
    m.advance_szak(close, 4, || 29)?;
    let packet = m.state_packet();
    assert_eq!(packet.state, 19);
    assert!(packet.arguments.is_empty());
    assert!(peer.receive(&room.collision, ObjectMessage::State(packet.clone()))?);
    assert!(!peer.receive(&room.collision, ObjectMessage::State(packet))?);
    for actor in [&mut m, &mut peer] {
        assert!(actor.szak_guarding());
        assert_eq!(actor.native_ai_mode.mode, 22);
        assert!(matches!(actor.take_speech(|| panic!()), Some(TextValue::Reference {table:7, key})
            if key=="speech_on_situation_1752"));
        assert!(actor.take_speech(|| panic!()).is_none());
        assert_eq!(actor.source_guard_damage(109, false), 10);
        assert_eq!(actor.source_guard_damage(109, true), 43);
        actor.switch(State::Damage, 7)?;
        actor.switch(State::Knockback(0), 8)?;
        assert!(actor.szak_guarding());
    }
    m.tick_native_ai_mode(333);
    m.advance_szak(close, 333, || panic!())?;
    m.tick_native_ai_mode(334);
    m.advance_szak(close, 334, || 60)?;
    assert!(m.szak_guarding());
    m.tick_native_ai_mode(668);
    m.advance_szak(close, 668, || 59)?;
    assert_eq!(m.native_ai_mode.mode, 4);
    assert!(peer.receive(&room.collision, ObjectMessage::State(m.state_packet()))?);
    assert!(!peer.szak_guarding());
    assert_eq!(peer.source_guard_damage(109, false), 109);
    m.advance_szak(Some(([349, 180, 0], 12, true)), 700, || 0)?;
    m.tick_native_ai_mode(1002);
    m.advance_szak(Some(([249, 180, 0], 7, false)), 1002, || panic!())?;
    assert_eq!(m.native_ai_mode.mode, 5);
    Ok(())
}

/// 50E03D、50E076 的出现事件仅按人数从零跨到非零触发，15% 的边界不包含 15。
#[test]
fn native_behavior_speech_visibility() -> Result<()> {
    let (pvf, room, battle, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut m = native_monster(&pvf, &maps, &room, &battle.monsters[0].info, 31)?;
    assert!(m.data.speech.tracks_visibility());
    m.observe_speech_visibility(true);
    assert!(m.take_speech(||15).is_none());
    m.observe_speech_visibility(true);
    assert!(m.take_speech(||panic!()).is_none());
    m.observe_speech_visibility(false);
    m.observe_speech_visibility(true);
    assert!(matches!(m.take_speech(||14),
        Some(dnf_pvf::character::TextValue::Reference {table: 7, key}) if key=="speech_on_situation_1864"));
    m.request_speech(24, Some(1), false);
    assert!(m.take_speech(||panic!()).is_none());
    Ok(())
}

/// 506B24 写受体的控制席。发令者、受令者与攻击者不必共用一个角色。
#[test]
fn native_behavior_revenge() -> Result<()> {
    use crate::action::Key;
    let (pvf, room, mut host, group) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut peer = Battle::load(&pvf, &maps, &room, false, 0)?;
    let mut local = actor(&pvf, 11, [300, 180, 0])?;
    let mut remote = actor(&pvf, 22, [310, 180, 0])?;
    let old = Key::Character([0x111, 22]);
    let next = Key::Character([0x111, 11]);
    for (b, seat) in [(&mut host, 11), (&mut peer, 22)] {
        let mut info = b.monsters[0].info.clone();
        b.monsters.clear();
        for (uid, id, kind, team) in [
            (101, 9, 3, 12),
            (102, 2, 0, 12),
            (103, 1, 3, 12),
            (104, 1, 0, 13),
        ] {
            info.monster_unique_id = uid;
            info.monster_type = kind;
            let mut m = native_monster(&pvf, &maps, &room, &info, id)?;
            m.set_initial_team(team);
            m.assign_ai_target(Some(old), 0, false);
            b.monsters.push(m);
        }
        b.install_control(seat, Some(group.clone()), 0);
        b.monsters[0].set_master(Some(11), 0);
        for m in &mut b.monsters[1..] {
            m.set_master(Some(22), 0);
        }
    }
    let boss = &mut host.monsters[0];
    // 8527F0 在 507A00 后独立判定 0Dh。这里固定在 30% 边界，仅测试 0Bh。
    let mut first = [0, 30].into_iter();
    boss.begin_alert(|| first.next().unwrap());
    assert!(first.next().is_none());
    boss.record_active_attacker(Some([0x111, 11]));
    boss.begin_alert(|| 50);
    assert!(boss.control.alerts.is_empty());
    boss.begin_alert(|| 49);
    boss.record_active_attacker(Some([0x111, 22]));
    host.dispatch_alerts(&mut local, &[&remote], 1000)?;
    assert!(
        host.monsters[0]
            .objects
            .effects
            .iter()
            .any(|o| o.path.ends_with("/exclamation.ani"))
    );
    let mut out = vec![];
    host.collect_peer([0x111, 11], [0, 0], 1000, &mut out)?;
    let rows = out
        .iter()
        .filter(|p| p.opcode == MONSTER_MESSAGE)
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].body,
        [0x11, 2, 102, 0, 22, 0, 11, 0, 0x11, 1, 11, 0]
    );
    let p = MonsterMessagePacket::decode_body(&rows[0].body)?;
    assert!(!peer.receive_monster_message_with_party(
        33,
        &p,
        &room.collision,
        &mut remote,
        &[&local],
        1000
    )?);
    let mut bad = p.clone();
    bad.controller = 11;
    assert!(!peer.receive_monster_message_with_party(
        11,
        &bad,
        &room.collision,
        &mut remote,
        &[&local],
        1000
    )?);
    assert!(peer.receive_monster_message_with_party(
        11,
        &p,
        &room.collision,
        &mut remote,
        &[&local],
        1000
    )?);
    for b in [&mut host, &mut peer] {
        let m = &mut b.monsters[1];
        assert_eq!(m.control.target, Some(next));
        assert_eq!(m.control.target_time, 1000);
        assert_eq!(m.native_ai_mode.mode, 10);
        assert!(m.sync.targets.is_empty());
        assert_eq!(
            m.objects
                .effects
                .iter()
                .filter(|o| o.path.ends_with("/commandreceive.ani"))
                .count(),
            1
        );
        assert!(matches!(m.take_speech(|| 14),
            Some(dnf_pvf::character::TextValue::Reference {table: 7, key})
            if matches!(key.as_str(),"speech_on_situation_610"|"speech_on_situation_615")));
        assert!(m.take_speech(|| 0).is_none());
        assert_eq!(b.monsters[2].control.target, Some(old));
        assert_eq!(b.monsters[3].control.target, Some(old));
    }
    // +61C 只拦截换目标，独立的 501B7F 仍可发言。
    let mut again = p.clone();
    again.arguments[1] = 22;
    assert!(peer.receive_monster_message_with_party(
        11,
        &again,
        &room.collision,
        &mut remote,
        &[&local],
        1001
    )?);
    assert_eq!(peer.monsters[1].control.target, Some(next));
    assert_eq!(peer.monsters[1].objects.effects.len(), 1);
    assert!(peer.monsters[1].take_speech(|| 14).is_some());
    assert!(peer.receive_monster_message_with_party(
        11,
        &again,
        &room.collision,
        &mut remote,
        &[&local],
        1002
    )?);
    assert!(peer.monsters[1].take_speech(|| 15).is_none());
    assert!(peer.summons.created.is_empty());
    Ok(())
}

/// 503D50 两个方向按半视野取整，50B317 越过边界才转入近战追击。
#[test]
fn native_behavior_revenge_modes() -> Result<()> {
    let (pvf, room, b, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let spawn = |id| native_monster(&pvf, &maps, &room, &b.monsters[0].info, id);
    let mut m = spawn(1)?;
    m.sight = Some(101);
    m.control.target = Some(crate::action::Key::Character([0x111, 11]));
    for (x, goal, sign) in [(300, 350, 1), (200, 149, -1)] {
        let rate = m.data.attack_kinds[0].parameters[0];
        m.set_attack_position([250, 180, 0]);
        m.choose_alert_mode(Some(x), 1, 49, false)?;
        assert_eq!(
            (m.native_ai_mode.mode, m.native_ai_mode.crossing_x),
            (11, goal)
        );
        m.walking_velocity[0] = sign as f32;
        m.set_attack_position([goal - sign, 180, 0]);
        m.native_ai_mode.due = Some(2);
        m.advance_alert_mode(2)?;
        assert_eq!(m.native_ai_mode.mode, 11);
        m.set_attack_position([goal, 180, 0]);
        m.advance_alert_mode(2)?;
        assert_eq!(m.native_ai_mode.mode, 9);
        assert_eq!(m.condition_warlike, 50);
        assert_eq!(m.condition_chance(0, rate), rate * 1.3);
        m.native_ai_mode.due = Some(10002);
        m.advance_alert_mode(10002)?;
        assert_eq!(m.native_ai_mode.mode, 9);
        m.native_ai_mode.due = Some(10003);
        m.advance_alert_mode(10003)?;
        assert_eq!(m.native_ai_mode.mode, 13);
        assert_eq!(m.condition_warlike, 0);
        assert_eq!(m.condition_chance(0, rate), rate * 1.3 / 1.3);
    }
    // 805310 半血和 7FD330 同伴清空都修改原槽 2，受令时仍按每次回调的次序乘除。
    for (id, changed) in [(35, [0, 1]), (70, [2, 0])] {
        let mut m = spawn(id)?;
        let rate = m.data.attack_kinds[2].parameters[0];
        m.apply_condition([2, 1]);
        m.change_native_ai_mode(9, 1)?;
        m.apply_condition(changed);
        assert_eq!(m.condition_chance(2, rate), rate * 1.3 * 1.3);
        m.change_native_ai_mode(13, 2)?;
        assert_eq!(m.condition_chance(2, rate), rate * 1.3 * 1.3 / 1.3);
        m.apply_condition([2, 1]);
        assert_eq!(m.condition_chance(2, rate), rate * 1.3 * 1.3 / 1.3 / 1.3);
    }
    for id in [37, 38, 39, 40, 50006, 50094, 56109] {
        let mut m = spawn(id)?;
        m.record_active_attacker(Some([0x111, 22]));
        m.apply_condition([0, 0]);
        m.finish_alert(1, || panic!())?;
        m.apply_condition([0, 1]);
        m.finish_alert(2, || 49)?;
        assert_eq!(m.control.alerts, [targeting::Alert::Revenge([0x111, 22])], "{id}");
    }
    Ok(())
}

/// 7D8A29 只在状态 8 的原槽 2 起跳。11 个模板都验证本地轨迹与接收方 05、04。
#[test]
fn native_behavior_skeleton_jump() -> Result<()> {
    let (pvf, room, b, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut rng = crate::random::SeededRandom { seed: 1 };
    for id in [
        1000, 1001, 1006, 1090, 1094, 10003, 50073, 50074, 50075, 50076, 55004,
    ] {
        let mut m = native_monster(&pvf, &maps, &room, &b.monsters[0].info, id)?;
        let mut peer = Monster::spawn(m.data.clone(), m.info.clone(), m.position(), true, 0)?;
        let i = m.data.attack_slot(2).context("missing jump slot")?;
        assert!(m.data.skills[i].attack.is_some(), "{id}");
        assert!(
            m.data.skills[i].motion.body.ends_with("/jumpattack.ani"),
            "{id}"
        );
        m.control.target = Some(crate::action::Key::Character([0x111, 11]));
        m.switch(State::Attack(i), 0)?;
        let packet = m.state_packet();
        assert_eq!((packet.state, packet.arguments.as_slice()), (8, &[2][..]));
        assert!(peer.receive(&room.collision, ObjectMessage::State(packet))?);
        assert!(peer.attack_can_fly()?);
        let mut peak = 0;
        let mut started = false;
        for t in (16..=3000).step_by(16) {
            let mut entered = m.advance_body(t)?;
            m.advance_attack_motion(
                &room.collision,
                t,
                16,
                &mut entered,
                true,
                [350, 280, 0],
                [30, 20],
                &mut rng,
            )?;
            m.update_burrow_attacks();
            let z = m.position()[2];
            if let Some(axes) = m.attack_motion.axes {
                if !started {
                    assert_eq!(m.animation.frame, Some(2), "{id}");
                    assert_eq!(
                        axes[0].velocity,
                        if matches!(id, 1000 | 1090 | 1094 | 10003 | 55004) {
                            180.
                        } else {
                            160.
                        },
                        "{id}"
                    );
                    assert_eq!(axes[1].velocity, 100.);
                    started = true;
                }
                if z > 0 {
                    assert!(matches!(
                        m.attack_timers[i],
                        AttackTimer::Disabled | AttackTimer::DisabledRunning(_)
                    ));
                    if peak == 0 {
                        let motion = MotionPacket {
                            object: m.identity(),
                            owner: [0x111, 11],
                            room: [0; 2],
                            position: m.position,
                            velocity: axes.map(|a| a.velocity),
                            acceleration: axes.map(|a| a.acceleration),
                            remaining: axes.map(|a| a.acceleration_remaining_ms),
                            direction: 1,
                        };
                        assert!(peer.receive(&room.collision, ObjectMessage::Motion(motion))?);
                        assert_eq!(peer.position(), m.position());
                        let mut frames = peer.advance_body(1)?;
                        peer.advance_attack_motion(
                            &room.collision,
                            1,
                            1,
                            &mut frames,
                            false,
                            [350, 280, 0],
                            [30, 20],
                            &mut rng,
                        )?;
                        assert_eq!(peer.animation.frame, Some(2), "{id}");
                    }
                    peak = peak.max(z);
                }
            }
            if peak > 0 && z == 0 {
                break;
            }
            if m.animation.finished {
                // 4CCFDE 先退出状态 8，未落地的轴由状态切换接管，不延长原动画。
                assert!(m.position()[2] > 0, "{id}");
                m.switch(State::Waiting, t)?;
                assert!(m.act_vertical.is_some());
                for _ in 0..100 {
                    m.advance_act_height(16, true)?;
                    if m.act_vertical.is_none() {
                        break;
                    }
                }
                m.update_burrow_attacks();
                break;
            }
        }
        assert!(
            peak > 0 && m.position()[2] == 0,
            "{id} {peak} {:?}",
            m.position()
        );
        if matches!(m.state, State::Attack(_)) {
            assert_eq!(m.animation.frame, Some(8), "{id}");
        } else {
            assert!(matches!(id, 1090 | 1094 | 50075), "{id}");
        }
        assert!(matches!(
            m.attack_timers[i],
            AttackTimer::Ready | AttackTimer::Running(_)
        ));
    }
    Ok(())
}

/// 让控制端自行选敌、检查冷却并发招，全程不手动提交状态或指定原槽。
#[test]
fn native_behavior_skeleton_natural() -> Result<()> {
    let (pvf, room, mut battle, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut m = native_monster(&pvf, &maps, &room, &battle.monsters[0].info, 1000)?;
    m.set_initial_team(12);
    battle.monsters = vec![m];
    battle.install_control(11, None, 0);
    let mut player = actor(&pvf, 11, [420, 180, 0])?;
    for t in (0..60000).step_by(20) {
        player.runtime.resources.now_ms = t;
        battle.update(&mut player, &room.collision, t, &[])?;
        let m = &battle.monsters[0];
        if matches!(m.state, State::Attack(i) if m.data.skills[i].index==2) && m.position()[2] > 0 {
            assert!(t >= 3000);
            return Ok(());
        }
    }
    anyhow::bail!("1000 未自行跳起")
}

/// 7B1380 同族通知只写一对参数。检查实际入队顺序、距离、数量、发言以及 7B1254 的提前返回。
#[test]
fn native_behavior_revenge_friendship() -> Result<()> {
    use crate::action::Key;
    let (pvf, room, mut b, group) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut info = b.monsters[0].info.clone();
    info.monster_type = 0;
    info.monster_level = 4;
    let mut local = actor(&pvf, 11, [300, 180, 0])?;
    let remote = actor(&pvf, 22, [310, 180, 0])?;
    b.monsters.clear();
    let old = Key::Character([0x111, 22]);
    let next = Key::Character([0x111, 11]);
    for uid in 100..=108 {
        info.monster_unique_id = uid;
        let mut m = native_monster(&pvf, &maps, &room, &info, if uid == 101 { 2 } else { 11 })?;
        m.set_initial_team(12);
        m.assign_ai_target(Some(old), 0, false);
        if uid == 102 {
            m.set_attack_position([1051, 180, 0]);
        }
        if uid == 103 {
            m.set_attack_position([1050, 180, 0]);
        }
        b.monsters.push(m);
    }
    b.install_control(11, Some(group), 0);
    b.monsters[0].set_master(Some(11), 0);
    for m in &mut b.monsters[1..] {
        m.set_master(Some(22), 0);
    }
    let m = &mut b.monsters[0];
    m.begin_alert(|| panic!());
    m.record_active_attacker(Some([0x111, 11]));
    m.finish_alert(1, || 10)?;
    assert!(m.control.alerts.is_empty());
    m.finish_alert(2, || 9)?;
    b.dispatch_alerts(&mut local, &[&remote], 2)?;
    let mut out = vec![];
    b.collect_peer([0x111, 11], [0, 0], 2, &mut out)?;
    let rows = out
        .iter()
        .filter(|p| p.opcode == MONSTER_MESSAGE)
        .map(|p| MonsterMessagePacket::decode_body(&p.body))
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(
        rows.iter().map(|p| p.object[1]).collect::<Vec<_>>(),
        [103, 104, 105, 106, 107]
    );
    assert!(
        rows.iter()
            .all(|p| p.command == 14 && p.controller == 22 && p.arguments == [0x111, 11])
    );
    assert!(b.monsters[0].objects.effects.is_empty());
    assert_eq!(b.monsters[4].control.target, Some(next));
    assert_eq!(b.monsters[8].control.target, Some(old));
    let mut p = rows[0].clone();
    p.object = b.monsters[1].identity();
    assert!(!b.receive_monster_message_with_party(
        22,
        &p,
        &room.collision,
        &mut local,
        &[&remote],
        3
    )?);
    p.object = b.monsters[8].identity();
    b.monsters[8].change_native_ai_mode(9, 4)?;
    assert!(b.receive_monster_message_with_party(
        22,
        &p,
        &room.collision,
        &mut local,
        &[&remote],
        4
    )?);
    assert!(b.monsters[8].take_speech(|| panic!()).is_none());
    b.monsters[8].change_native_ai_mode(4, 5)?;
    b.monsters[8].choose_alert_mode(Some(300), 5, 50, true)?;
    assert_eq!(b.monsters[8].native_ai_mode.mode, 4);
    assert!(b.receive_monster_message_with_party(
        22,
        &p,
        &room.collision,
        &mut local,
        &[&remote],
        5
    )?);
    assert_eq!(b.monsters[8].control.target, Some(next));
    assert!(b.monsters[8].take_speech(|| 14).is_some());
    // 海星读父受击前的归属，信徒在同伴条件为 2 时按各自的 +305C 取样。
    for (id, chance) in [(250, 10), (251, 10), (260, 10), (261, 20), (262, 30),
        (263, 10), (265, 20), (266, 30), (50009, 10)] {
        let mut m = native_monster(&pvf, &maps, &room, &info, id)?;
        m.record_active_attacker(Some([0x111, 11]));
        if id < 260 {
            m.begin_alert(|| chance);
            assert!(m.control.alerts.is_empty());
            m.begin_alert(|| chance - 1);
            m.record_active_attacker(Some([0x111, 22]));
            m.finish_alert(1, || panic!())?;
        } else {
            m.apply_condition([0, 1]);
            m.finish_alert(1, || panic!())?;
            m.apply_condition([0, 2]);
            m.finish_alert(2, || chance)?;
            assert!(m.control.alerts.is_empty());
            m.finish_alert(3, || chance - 1)?;
        }
        assert_eq!(
            m.control.alerts,
            [targeting::Alert::Friendship([0x111, 11])],
            "{id}"
        );
    }
    Ok(())
}

/// 6248E0、624840 和 6244E0。两端走 13 计次及 05 耐久，确认回避随房间生效且不重复累计。
#[test]
fn chandelier_switch_peer() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    let (pvf, _, mut host, _) = placement_fixture(2203, 0, 27)?;
    let (_, _, mut peer, _) = placement_fixture(2203, 0, 27)?;
    let (mut lights, mut replica) = (ObjectWorld::default(), ObjectWorld::default());
    let mut local = actor(&pvf, 11, [1092, 214, 0])?;
    let mut guest = actor(&pvf, 11, [1092, 214, 0])?;
    let chance = |m: &Monster| m.stuck_chance(
        &AttackInfo::default(), facing(true), 0, [0x111, 11], true, 0., 0);
    let base = chance(&host.monsters[0]);
    for (battle, world, remote) in [(&mut host, &mut lights, false), (&mut peer, &mut replica, true)] {
        world.install_map_control(Arc::from([]), remote);
        for (index, point) in [(889, [1092, 214, 0]), (890, [1050, 180, 450]), (268, [150, 180, 320])] {
            world.create_stationary(ObjectDefinition::load(&pvf, index)?.into(), point, true, 0, 0,
                (MAP_OBJECT_NETWORK, Some(index as u16)))?;
        }
        battle.sync_chandeliers(world, 0)?;
        battle.sync_chandeliers(world, 0)?;
        let m = &battle.monsters[0];
        assert_eq!(chance(m), base + 50.);
        let mut late = Monster::spawn(m.data.clone(), m.info.clone(), [300, 200, 0], true, 0)?;
        late.team = 11;
        battle.monsters.push(late);
        battle.sync_chandeliers(world, 0)?;
        assert_eq!(battle.monsters[1].chandelier_switches.resistance, 0);
        battle.monsters[1].team = 100;
        battle.sync_chandeliers(world, 0)?;
        assert_eq!(battle.monsters[1].chandelier_switches.resistance, 500);
        assert!(!world.instances[1].damage_box_enabled);
        assert!(world.instances[2].map_cover().is_none());
    }
    for n in 1..=3 {
        for (battle, world, player) in [(&host, &mut lights, &mut local), (&peer, &mut replica, &mut guest)] {
            player.runtime.attack_enabled = true;
            player.runtime.resources.now_ms = n;
            player
                .runtime
                .resources
                .motions
                .hit_history
                .reset_for_attack();
            let packet = crate::global::network::SendHitObjectPacket(
                player,
                [0x111, 11],
                world.instances[0].local_identity(),
                CollisionBox {
                    origin: [1092., 214., 0.],
                    size: [1.; 3],
                },
                false,
            );
            assert!(battle.receive_map_hit(player, world, &packet)?);
            assert!(!battle.receive_map_hit(player, world, &packet)?);
        }
        for msg in lights.take_messages() {
            replica.receive_object_state(&SetStatePacket::decode_body(&msg.body)?, n)?;
        }
        assert!(replica.take_messages().is_empty());
        assert_eq!(lights.instances[0].hp, replica.instances[0].hp);
    }
    for (battle, world) in [(&mut host, &mut lights), (&mut peer, &mut replica)] {
        battle.sync_chandeliers(world, 3)?;
        assert_eq!(chance(&battle.monsters[0]), base);
        world.advance(700, [0; 3], true)?;
        assert_eq!(world.instances[1].position()[2], 150);
        assert_eq!(world.instances[1].map_cover().unwrap().1, 0);
        assert_eq!(world.instances[2].position()[2], 320);
    }
    let hp = lights.instances[0].hp.unwrap();
    lights.instances[0].damage_contact(None, hp - 8000, true, [1092, 214, 0], false, 700)?;
    let messages = lights.take_messages();
    assert_eq!(messages.len(), 1);
    let state = SetStatePacket::decode_body(&messages[0].body)?;
    assert_eq!(state.arguments[1], 8000);
    replica.receive_object_state(&state, 700)?;
    for (battle, world) in [(&mut host, &mut lights), (&mut peer, &mut replica)] {
        battle.sync_chandeliers(world, 700)?;
        assert_eq!(chance(&battle.monsters[0]), base + 50.);
        assert_eq!(world.instances[0].hp, Some(16000));
        world.advance(1400, [0; 3], true)?;
        assert_eq!(world.instances[1].map_cover().unwrap().1, 170);
        battle.sync_chandeliers(&mut ObjectWorld::default(), 1400)?;
        assert_eq!(chance(&battle.monsters[0]), base);
    }
    Ok(())
}

/// 1100 的普攻命中原 MAP 开关。13 负责一次计数，房主的状态一承担耐久，接收端不重复结算。
#[test]
fn chandelier_monster_hit() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    let (pvf, _, mut host, party) = placement_fixture(2203, 5, 27)?;
    let (_, _, mut peer, _) = placement_fixture(2203, 5, 27)?;
    host.install_control(11, Some(party.clone()), 0);
    peer.install_control(22, Some(party), 0);
    let mut player = actor(&pvf, 11, [1092, 214, 0])?;
    let (mut lights, mut replica) = (ObjectWorld::default(), ObjectWorld::default());
    for (battle, world, remote) in [(&mut host, &mut lights, false), (&mut peer, &mut replica, true)] {
        world.install_map_control(Arc::from([]), remote);
        world.create_stationary(ObjectDefinition::load(&pvf, 889)?.into(), [1092, 214, 0],
            true, 0, 0, (MAP_OBJECT_NETWORK, Some(1)))?;
        battle.sync_chandeliers(world, 0)?;
        assert_eq!(battle.monsters[0].chandelier_switches.resistance, 0);
        let o = &mut world.instances[0];
        for _ in 0..3 { o.trigger_contact(true, false, false, 0)?; }
        assert_eq!(o.object_flags(), 0x221);
        let d = o.damage_boxes()[0];
        battle.sync_chandeliers(world, 0)?;
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_index, 1100);
        assert_eq!(m.lit_chandelier_switch(), Some([1092, 214, 0]));
        m.set_master(Some(11), 0);
        m.right = true;
        m.switch(State::Attack(m.data.attack_slot(0).unwrap()), 0)?;
        let (f, h) = m.animation.clip.frames.iter().enumerate()
            .find_map(|(f, a)| a.attack_boxes.first().map(|v| (f, *v)))
            .context("missing attack box")?;
        m.animation.sample_elapsed(m.animation.GetFrameStartTime(f as i32) + 1, 0)?;
        m.position = [(1092 + d[0] + d[3] / 2 - h[0] - h[3] / 2) as f32,
            (214 + d[1] + d[4] / 2 - h[1] - h[4] / 2) as f32, 0.];
    }
    let mut hits = vec![];
    for t in [1, 2] {
        host.attack_room_traps(&mut player, &mut lights, &mut hits, t)?;
    }
    assert_eq!(hits.len(), 1);
    let hit = HitPacket::decode_body(&hits[0].encode_body())?;
    assert!(!peer.receive_room_trap_hit(22, &mut replica, &hit, 2)?);
    assert!(peer.receive_room_trap_hit(11, &mut replica, &hit, 2)?);
    assert!(!peer.receive_room_trap_hit(11, &mut replica, &hit, 2)?);
    assert_eq!(replica.instances[0].hp, Some(16000));
    let messages = lights.take_messages();
    assert_eq!(messages.len(), 1);
    let state = SetStatePacket::decode_body(&messages[0].body)?;
    assert_eq!(&state.arguments[5..], &host.monsters[0].identity().map(i32::from));
    assert!(state.arguments[0] > 0);
    replica.receive_object_state(&state, 2)?;
    assert_eq!(replica.instances[0].hp, lights.instances[0].hp);
    assert!(replica.take_messages().is_empty());
    Ok(())
}

/// 83EB50 由原槽重置触发位。两种登记均检查动作被打断、重入、准备层时钟与咆哮。
#[test]
fn tau_beast_ready_and_roar() -> Result<()> {
    let (pvf, room, battle, _) = placement_fixture(1246, 7, 14)?;
    let maps = MapCatalog::load(&pvf)?;
    let mut player = actor(&pvf, 11, [400, 180, 0])?;
    for id in [12, 908] {
        let mut m = native_monster(&pvf, &maps, &room, &battle.monsters[0].info, id)?;
        assert_eq!(m.motion_scale(), f32::from_bits(0x3fc66666));
        let slam = State::Attack(m.data.attack_slot(0).unwrap());
        m.switch(slam, 0)?;
        assert_eq!(m.attached.len(), 4);
        assert!(m.attached.iter().all(|(a, offset)| a.layer == 100
            && *offset == [0; 2]
            && a.clock.speed_percent == m.animation.speed_percent));
        assert_eq!(m.attached[2].0.path, m.attached[3].0.path);
        let t = m.attached[0].0.clock.GetFrameStartTime(1);
        m.advance_layers(&[], t - 1)?;
        assert!(m.attached.iter().all(|(a, _)| a.clock.frame == Some(0)));
        m.advance_layers(&[], t)?;
        assert!(m.attached.iter().all(|(a, _)| a.clock.frame == Some(1)));
        m.switch(State::Waiting, t)?;
        assert!(m.attached.is_empty());
        m.switch(slam, t)?;
        m.switch(slam, t)?;
        assert_eq!(m.attached.len(), 4);
        for slot in [1, 2, 2] {
            m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), t)?;
            assert!(m.attached.is_empty());
            m.animation.setCurrentFrame(1)?;
            for _ in 0..2 {
                m.derived_effects(&mut player, t)?;
            }
            assert_eq!(m.objects.outputs.len(), usize::from(slot == 2));
            if slot == 2 {
                assert_eq!(m.native.sounds.pop(), Some("R_TAU_TALK"));
                let duration = (52000. / m.animation.speed_percent) as i32;
                assert!(matches!(m.objects.outputs.pop().unwrap().3,
                    crate::action::Command::Shake([5, ms]) if ms == duration));
            }
        }
    }
    Ok(())
}

/// 原图双席按 05 进入砸地，15h 早于观察端动作帧到达时只创建一份波，保留各端震屏。
#[test]
fn tau_beast_impact_peer() -> Result<()> {
    for right in [false, true] {
        let (pvf, room, mut host, group) = placement_fixture(1246, 7, 14)?;
        let (_, _, mut peer, _) = placement_fixture(1246, 7, 14)?;
        // 领主也有同号起身波，攻击中仍须交给原槽验收。
        if right {
            let maps = MapCatalog::load(&pvf)?;
            for b in [&mut host, &mut peer] {
                let mut info = b.monsters[0].info.clone();
                info.monster_type = 3;
                b.monsters[0] = native_monster(&pvf, &maps, &room, &info, 12)?;
                assert!(b.monsters[0].data.get_up.is_some());
            }
        }
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let [x, y, _] = host.monsters[0].position();
        let mut local = actor(&pvf, 11, [x, y + 60, 0])?;
        let mut remote = actor(&pvf, 22, [x, y + 80, 0])?;
        for m in [&mut host.monsters[0], &mut peer.monsters[0]] {
            assert_eq!(m.info.monster_index, 12);
            m.set_master(Some(11), 0);
            m.right = right;
        }
        let h = &mut host.monsters[0];
        h.switch(State::Attack(h.data.attack_slot(0).unwrap()), 0)?;
        assert!(peer.receive_object(
            11,
            ObjectMessage::State(h.state_packet()),
            &room.collision
        )?);
        let mut count = 0;
        for now in (0..=6000).step_by(20) {
            local.runtime.resources.now_ms = now;
            remote.runtime.resources.now_ms = now;
            host.update(&mut local, &room.collision, now, &[&remote])?;
            for msg in std::mem::take(&mut host.summons.created) {
                if msg.opcode != CREATE_PASSIVE_OBJECT {
                    continue;
                }
                let mut p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                assert_eq!(host.monsters[0].animation.frame, Some(4));
                assert_eq!((p.index, p.parameter), (30022, 0));
                assert_eq!(
                    p.position.map(i32::from),
                    [x + if right { 110 } else { -110 }, y, 0]
                );
                assert_eq!(peer.receive_get_up(11, &p, now)?, None);
                p.parameter += 1;
                assert!(!peer.receive_laser(11, &p, &room.collision, now)?);
                p.parameter -= 1;
                p.position[0] += 1;
                assert!(!peer.receive_laser(11, &p, &room.collision, now)?);
                p.position[0] -= 1;
                p.direction = (!right).into();
                assert!(!peer.receive_laser(11, &p, &room.collision, now)?);
                p.direction = right.into();
                assert!(peer.receive_laser(11, &p, &room.collision, now)?);
                p.identity[1] += 1;
                assert!(!peer.receive_laser(11, &p, &room.collision, now)?);
                count += 1;
            }
            peer.update(&mut remote, &room.collision, now, &[&local])?;
            assert!(peer.summons.created.is_empty());
            if host.monsters[0].animation.frame == Some(6) {
                break;
            }
        }
        assert_eq!(count, 1);
        for m in [&host.monsters[0], &peer.monsters[0]] {
            assert_eq!(
                m.objects
                    .outputs
                    .iter()
                    .filter(|o| matches!(o.3, crate::action::Command::Shake([2, 500])))
                    .count(),
                1
            );
            assert!(
                !m.objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 30022 && !o.dead)
            );
        }
    }
    Ok(())
}

/// 7B0C15 按原 MOB 攻击表挂接抓取，再重挂技巧精通。两次均检查真实动作速度消费者。
#[test]
fn technical_hold_order() -> Result<()> {
    use crate::character::equipment_effects::StatusProjection;
    use crate::jobs::player::PlayerCharacter;
    let (pvf, room, battle, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    for id in [1079, 1097, 1101] {
        let mut p = PlayerCharacter::load_job(&pvf, 4, [300., 180., 0.], 2, 0, 60, 2)?;
        p.runtime.network_identity = Some([0x111, 11]);
        p.objects.install_scene([0x111, 11], false, [].into());
        p.install_skills(&pvf, &[[14, 10]])?;
        let mut projection = StatusProjection::default();
        let base = p.runtime.attributes.get("[move speed]")?;
        let bonus = p.runtime.skills.skills[&14].level_data(0, 10, None) as f32;
        let mut m = native_monster(&pvf, &maps, &room, &battle.monsters[0].info, id)?;
        m.switch(State::Attack(m.data.attack_slot(1).unwrap()), 1)?;
        assert!(m.hold_contact(&p, true, 2)?);
        m.hold_modifier(&mut p);
        let slow = p
            .runtime
            .appendages
            .changes()
            .find(|v| v.kind == 11)
            .unwrap()
            .value;
        for order in [[bonus, slow], [slow, bonus]] {
            if order[0] == slow {
                p.install_skills(&pvf, &[[14, 10]])?;
            }
            let mut expected = base;
            for value in order {
                expected.multiplier += value * 0.001;
            }
            projection.sync_actor_sources(&mut p, None)?;
            p.on_attributes_changed(true, false)?;
            assert_eq!(
                p.runtime.resources.attributes.movement_speed,
                expected.integer(),
                "{id} {order:?}"
            );
            assert!(!projection.sync_actor_sources(&mut p, None)?);
        }
        m.hp = 0;
        m.hold_modifier(&mut p);
        projection.sync_actor_sources(&mut p, None)?;
        p.on_attributes_changed(true, false)?;
        let mut restored = base;
        restored.multiplier += bonus * 0.001;
        assert_eq!(
            p.runtime.resources.attributes.movement_speed,
            restored.integer()
        );
    }
    Ok(())
}
