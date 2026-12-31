//! MAP 机关召唤走同一房间的 16、怪物工厂和通行消费者。
use super::*;
use crate::passive_object::ObjectDefinition;
use dnf_protocol::peer::{MAP_OBJECT_NETWORK, SUMMON_MONSTER};

/// 龙人之塔首领房：飞龙站在喷泉左上沿时，原寻路无首步，但实际足迹可以向上走。
#[test]
fn fountain_pursuit() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(1615, 17, 19)?;
    let map = &room.collision;
    let goal = [1376, 321, 0];
    let start = [1180, 292, 0];
    let fountain = map
        .passive_objects
        .iter()
        .find(|o| o.footprint.position == [1216, 314, 0])
        .context("缺少龙人之塔喷泉")?;
    assert_eq!(fountain.footprint.bounds(), [1168, 296, 1264, 332]);
    battle.install_control(11, None, 0);
    let mut player = actor(&pvf, 11, goal)?;
    player.runtime.hit_enabled = false;
    let m = &mut battle.monsters[0];
    assert_eq!(m.info.monster_index, 50);
    assert_eq!(m.position(), [1075, 325, 0]);
    let height = m.data.floating_height;
    m.position = start.map(|v| v as f32);
    let mut foot = m.footprint();
    assert!(map.can_place_instance(&foot, height, &[], &m.passage));
    let target = [goal[0], goal[1]];
    assert_eq!(
        m.control
            .path
            .direction(map, [start[0], start[1]], target, true),
        [0; 2]
    );
    assert_eq!(m.approach_direction(map, goal), [0, -1]);
    // 同一寻路格内向下一个像素已碰到喷泉，不能沿用合法位置的脱困方向。
    foot.position[1] += 1;
    assert!(!map.can_place_instance(&foot, height, &[], &m.passage));
    assert_eq!(
        m.control
            .path
            .monster_direction(map, foot, target, height, &m.passage),
        [0; 2]
    );
    m.set_master(Some(11), 0);
    for now in (0..=12000).step_by(20) {
        player.runtime.resources.now_ms = now;
        battle.update(&mut player, map, now, &[])?;
        let m = &battle.monsters[0];
        let foot = m.footprint();
        assert!(
            map.can_place_instance(&foot, height, &[], &m.passage),
            "{now} {foot:?}"
        );
        if foot.bounds()[0] > fountain.footprint.bounds()[2] {
            return Ok(());
        }
    }
    anyhow::bail!("飞龙未绕过喷泉 {:?}", battle.monsters[0].position())
}

/// 6C24A0 一击越过全部阈值，守护者仍逐个登记。未清场时封印不能提前进入第二次受击。
#[test]
fn breakable_seal_guardians() -> Result<()> {
    let (pvf, room, mut battle, party) = map_fixture(60037, 56)?;
    battle.install_control(11, Some(party), 0);
    let mut player = actor(&pvf, 11, [500, 180, 0])?;
    let mut world = ObjectWorld::default();
    world.install_map_control(Arc::from([]), false);
    world.create_stationary(
        ObjectDefinition::load(&pvf, 30507)?.into(),
        [500, 180, 0],
        true,
        18,
        0,
        (MAP_OBJECT_NETWORK, Some(2)),
    )?;
    let o = &mut world.instances[0];
    o.bind_seal(battle.gauge_reference_hp)?;
    // 6C507A 在初次更新关闭伤害框，6C39D7 在普通敌人退出后打开。
    assert!(!battle.update_map_summons(&pvf, &room.collision, &mut player, &mut world, 0)?);
    assert!(!world.instances[0].map_target());
    battle.monsters[0].acknowledged = true;
    assert!(!battle.update_map_summons(&pvf, &room.collision, &mut player, &mut world, 1)?);
    let o = &mut world.instances[0];
    assert!(!o.damage_boxes().is_empty());
    o.damage(o.hp.unwrap(), true, 1)?;
    assert!(!o.map_target());
    assert!(battle.update_map_summons(&pvf, &room.collision, &mut player, &mut world, 2)?);
    let o = &mut world.instances[0];
    assert_eq!(
        battle
            .monsters
            .iter()
            .filter(|m| m.info.monster_index == 1006)
            .count(),
        4
    );
    assert!(!o.seal_update(1, 3)?);
    assert!(!o.map_target());
    assert!(!o.seal_update(0, 4)?);
    assert!(o.map_target());
    assert_eq!(o.hp, Some(0));
    // 第二击走真实普攻、ANI 判交、13 回调与状态一，避免直接写耐久绕过攻击入口。
    use crate::character::{
        action_entry::{ActionEntryEnvironment, ActionMotion},
        motion_player::AttackSelection,
        weapon::SwordmanWeapon,
    };
    let (_, doc) = dnf_pvf::character::Document::for_job(&pvf, 0)?;
    player.change_weapon(&pvf, &doc, SwordmanWeapon::Katana.index())?;
    let [x, y, _] = o.position();
    let r = &mut player.runtime;
    r.controlling = true;
    r.attack_enabled = true;
    r.resources.facing = MovementDirection::Right;
    let handle = r.resources.load_attack(&pvf, AttackSelection::Normal(0))?;
    r.resources.install_attack_info(handle)?;
    let motions = &mut r.resources.motions;
    let body = motions.body_motion(ActionMotion::NormalAttack, 0).context("normal motion")?;
    motions.setCurrentAnimation(Some(body))?;
    // 4DBD90 由武器 C 层提供攻击框，帧时长来自主体。
    let blade = dnf_pvf::ani::Animation::parse_for_playback(&pvf.read(
        "equipment/character/swordman/weapon/katana/katanac/attack1.ani",
    )?)?;
    let mut clip = crate::animation::AnimationClip::from_animation(&blade)?;
    for (frame, timing) in clip.frames.iter_mut().zip(&motions.getCurrentAnimation().unwrap().1.clip.frames) {
        frame.delay_ms = timing.delay_ms;
    }
    motions.install_additional_bodies(body, vec![clip.into()])?;
    for i in 0..motions.getCurrentAnimation().unwrap().1.clip.frames.len() {
        motions.seek_frame(i.try_into()?, 0)?;
        motions.advance(0)?;
        if let Some([dx, dy, _, w, d, _]) = motions.current_attack_boxes().first().copied() {
            r.physics.axes[0].position = (x - dx - w / 2) as f32;
            r.physics.axes[1].position = (y - dy - d / 2) as f32;
            break;
        }
    }
    r.resources.now_ms = 5;
    let mut hits = vec![];
    battle.attack_map_objects(&mut player, &mut world, &mut hits)?;
    let o = &mut world.instances[0];
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].target, o.local_identity());
    assert!(o.seal_update(0, 6)?);
    assert!(!o.map_target());
    Ok(())
}

/// 幼虫攻击同类后只更新本实例的下一次攻击文件，原动作继续到切换点。
#[test]
fn breakable_change_action_file() -> Result<()> {
    let (_, room, mut battle, party) = map_fixture(60037, 56)?;
    battle.install_control(11, Some(party), 0);
    let m = &mut battle.monsters[0];
    let mut twin = Monster::spawn(m.data.clone(), m.info.clone(), m.position(), m.hostile, 0)?;
    let slot = m.data.attack_slot(0).unwrap();
    let mut target = m.object_candidate().unwrap();
    target.key = crate::action::Key::Monster([0x211, 10001]);
    target.network = Some([0x211, 10001]);
    for (time, id) in [(1, 61149), (3, 61147)] {
        m.switch(State::Attack(slot), time)?;
        target.kind = crate::action::Kind::Monster(id);
        m.act_movement.as_mut().unwrap().hit = Some(target.key);
        m.action_trigger(crate::action::Event::AttackSuccess, time);
        m.advance_act_movement(
            &room.collision,
            time,
            0,
            &mut vec![],
            true,
            &[target],
            &mut crate::random::SeededRandom { seed: 1 },
        )?;
        assert_eq!(m.action_files.len(), usize::from(id == 61147));
        assert!(m.changed_motion.is_none());
    }
    m.switch(State::Attack(slot), 5)?;
    assert!(m.changed_motion.is_some());
    assert!(!std::ptr::eq(m.attack_body(), &m.data.skills[slot].motion));
    twin.switch(State::Attack(slot), 5)?;
    assert!(twin.action_files.is_empty() && twin.changed_motion.is_none());
    assert!(std::ptr::eq(
        twin.attack_body(),
        &twin.data.skills[slot].motion
    ));
    Ok(())
}

/// 蜘蛛卵两条路径与狗桩共用 16h 接收验证。重复销毁只能提交一次任务进度。
#[test]
fn breakable_map_creatures() -> Result<()> {
    use dnf_protocol::peer::{SET_STATE, SetStatePacket};
    let (pvf, room, _, party) = map_fixture(3, 30)?;
    let catalog = MapCatalog::load(&pvf)?;
    for (id, near, total, index) in [
        (819, true, 3, 430),
        (819, false, 2, 430),
        (858, false, 1, 1075),
    ] {
        let mut host = Battle::load(&pvf, &catalog, &room, false, 0)?;
        let mut guest = Battle::load(&pvf, &catalog, &room, false, 0)?;
        host.install_control(11, Some(party), 0);
        guest.install_control(22, Some(party), 0);
        let map = &room.collision;
        let mut local = actor(&pvf, 11, [500, 180, 0])?;
        let remote = actor(&pvf, 11, [500, 180, 0])?;
        let mut world = ObjectWorld::default();
        let mut replica = ObjectWorld::default();
        let key = [MAP_OBJECT_NETWORK, 2];
        for (w, r) in [(&mut world, false), (&mut replica, true)] {
            w.install_map_control(Arc::from([]), r);
            w.create_stationary(
                ObjectDefinition::load(&pvf, id)?.into(),
                [500, 180, 0],
                true,
                1,
                0,
                (key[0], Some(key[1])),
            )?;
            let mut c = w.instances[0].candidate();
            c.kind = crate::action::Kind::Character(0);
            c.key = crate::action::Key::Character([0x111, 11]);
            c.team = Some(0);
            c.position = [if near != r { 800 } else { 801 }, 180, 0];
            c.right = !r;
            w.install_map_control(Arc::from([c]), r);
            w.update_devices(&pvf, 0, &mut local.objects, 1)?;
            let o = &mut w.instances[0];
            assert!(!o.damage_boxes().is_empty());
            o.map_contact(false, true, 400, 2)?;
            o.damage(o.hp.unwrap(), true, 2)?;
        }
        for p in world
            .take_messages()
            .into_iter()
            .filter(|m| m.opcode == SET_STATE)
        {
            replica.receive_state_with_source(&SetStatePacket::decode_body(&p.body)?, 2, None)?;
        }
        assert!(host.update_map_summons(&pvf, map, &mut local, &mut world, 3)?);
        assert!(!host.update_map_summons(&pvf, map, &mut local, &mut world, 4)?);
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], 4, &mut out)?;
        let mut count = 0;
        for m in transfer(0, out)?
            .iter()
            .filter(|m| m.opcode == SUMMON_MONSTER)
        {
            let p = SummonPacket::decode_body(&m.body)?;
            assert_eq!(p.monsters[0].index, index);
            let mut bad = p.clone();
            bad.monsters[0].position[1] += 1;
            assert!(!guest.receive_map_summon(&pvf, map, &remote, &mut replica, bad, 4)?);
            assert!(guest.receive_map_summon(&pvf, map, &remote, &mut replica, p.clone(), 4)?);
            assert!(!guest.receive_map_summon(&pvf, map, &remote, &mut replica, p, 4)?);
            count += 1;
        }
        assert_eq!(count, total);
        world.update_devices(&pvf, 0, &mut local.objects, 5)?;
        replica.receive_destroy(key)?;
        replica.receive_destroy(key)?;
        for w in [&mut world, &mut replica] {
            w.advance_on_map(6, [0; 3], true, Some(map))?;
            assert_eq!(w.destroyed_map_objects, [id]);
        }
    }
    Ok(())
}

/// 631301 边界进入后离开，仍按五秒和破裂动作的第六帧孵化。两端只认房主发出的 16。
#[test]
fn breakable_starfish_hatch() -> Result<()> {
    let (pvf, room, mut host, party) = map_fixture(3, 30)?;
    let mut guest = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    let map = &room.collision;
    host.install_control(11, Some(party), 0);
    guest.install_control(22, Some(party), 0);
    let mut local = actor(&pvf, 11, [500, 180, 0])?;
    let remote = actor(&pvf, 11, [500, 180, 0])?;
    let mut world = ObjectWorld::default();
    let mut replica = ObjectWorld::default();
    for (w, r) in [(&mut world, false), (&mut replica, true)] {
        w.install_map_control(Arc::from([]), r);
        w.create_stationary(
            ObjectDefinition::load(&pvf, 1024)?.into(),
            [500, 180, 0],
            true,
            0,
            0,
            (MAP_OBJECT_NETWORK, Some(2)),
        )?;
    }
    let mut target = world.instances[0].candidate();
    target.kind = crate::action::Kind::Character(0);
    target.key = crate::action::Key::Character([0x111, 11]);
    target.team = Some(0);
    for now in [6000, 6001, 11000, 11001, 11600, 11601, 11602] {
        target.position = [if now == 6001 { 600 } else { 601 }, 250, 0];
        world.install_map_control(Arc::from([target]), false);
        world.advance_on_map(now, [0; 3], true, Some(map))?;
        world.update_devices(&pvf, 0, &mut local.objects, now)?;
        assert_eq!(world.instances[0].damage_boxes().is_empty(), now >= 11001);
        assert_eq!(
            host.update_map_summons(&pvf, map, &mut local, &mut world, now)?,
            now == 11601
        );
    }
    let mut out = vec![];
    host.collect_peer([0x111, 11], [0; 2], 11602, &mut out)?;
    let out = transfer(0, out)?;
    let rows = out
        .iter()
        .filter(|p| p.opcode == SUMMON_MONSTER)
        .collect::<Vec<_>>();
    assert!((1..=2).contains(&rows.len()));
    for msg in rows {
        let p = SummonPacket::decode_body(&msg.body)?;
        let row = &p.monsters[0];
        assert!(matches!(row.index, 250 | 252 | 253));
        assert_eq!(
            (row.level, row.position[2], row.action, row.data.len()),
            (30, 10, 1, 8)
        );
        let mut bad = p.clone();
        bad.monsters[0].data[6] = 2;
        assert!(!guest.receive_map_summon(&pvf, map, &remote, &mut replica, bad, 11602)?);
        assert!(guest.receive_map_summon(&pvf, map, &remote, &mut replica, p.clone(), 11602)?);
        for battle in [&host, &guest] {
            let mob = battle
                .monsters
                .iter()
                .find(|m| m.identity() == row.identity)
                .unwrap();
            let axes = mob.summon.as_ref().unwrap().launch.as_ref().unwrap();
            assert!(axes[2].velocity > 0. && axes[0].velocity != 0. && axes[1].velocity != 0.);
        }
        assert!(!guest.receive_map_summon(&pvf, map, &remote, &mut replica, p, 11602)?);
    }
    assert_eq!(world.instances[0].hp, Some(0));
    assert_eq!(replica.instances[0].hp, Some(0));
    Ok(())
}

/// 两个机关分别计数。只发起方取号，接收方复核来源、字段与身份。
#[test]
fn object_pass_list_summon() -> Result<()> {
    let (pvf, room, mut host, party) = map_fixture(3, 30)?;
    let mut guest = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    let map = &room.collision;
    host.install_control(11, Some(party), 0);
    guest.install_control(22, Some(party), 0);
    let mut local = actor(&pvf, 11, [500, 180, 0])?;
    let mut remote = actor(&pvf, 11, [500, 180, 0])?;
    let mut world = ObjectWorld::default();
    let mut replica = ObjectWorld::default();
    for (objects, controlled) in [(&mut world, false), (&mut replica, true)] {
        objects.install_map_control(Arc::from([]), controlled);
        for (row, index) in [(1, 817), (2, 1000)] {
            objects.create_stationary(
                ObjectDefinition::load(&pvf, index)?.into(),
                [500, 180, 0], true, 0, 0, (MAP_OBJECT_NETWORK, Some(row)),
            )?;
        }
    }
    for (now, expected) in [(6000, None), (6001, Some(1)), (12002, Some(1)), (15000, None),
        (15001, Some(2)), (20001, None), (22502, Some(2)), (32000, None)]
    {
        assert!(!guest.update_map_summons(&pvf, map, &mut remote, &mut replica, now)?);
        assert_eq!(host.update_map_summons(&pvf, map, &mut local, &mut world, now)?, expected.is_some());
        let Some(row) = expected else { continue; };
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        let packet = out.iter().find(|p| p.opcode == SUMMON_MONSTER).unwrap();
        let p = SummonPacket::decode_body(&packet.body)?;
        assert_eq!(p.source, [MAP_OBJECT_NETWORK, row]);
        assert_eq!(p.team, 100);
        let m = &p.monsters[0];
        assert_eq!(m.position, [500, 181, 0]);
        assert_eq!(m.level, 30);
        assert!(if row == 1 { m.index == 600 } else { matches!(m.index, 220 | 221) });
        let mut bad = p.clone();
        bad.monsters[0].position[1] -= 1;
        assert!(!guest.receive_map_summon(&pvf, map, &remote, &mut replica, bad, now)?);
        assert!(guest.receive_map_summon(&pvf, map, &remote, &mut replica, p.clone(), now)?);
        assert!(!guest.receive_map_summon(&pvf, map, &remote, &mut replica, p, now)?);
        let mob = host.monsters.last().unwrap();
        assert_eq!(mob.identity(), guest.monsters.last().unwrap().identity());
        assert_eq!(mob.source(), Some([MAP_OBJECT_NETWORK, row]));
        let mut obstacle = crate::world::PassiveObjectCollision::from_instance(
            &world.instances[usize::from(row - 1)]).unwrap();
        assert_eq!(obstacle.pass_type, crate::world::PassType::PassOnlyFloatType);
        assert_eq!(mob.data.floating_height, if row == 1 { 40 } else { 30 });
        assert!(obstacle.blocks(&mob.footprint(), 0, &mob.passage));
        assert!(!obstacle.blocks(&mob.footprint(), mob.data.floating_height, &mob.passage));
        obstacle.pass_type = crate::world::PassType::DoNotPass;
        assert!(!obstacle.blocks(&mob.footprint(), 0, &mob.passage));
        assert!(obstacle.blocks(&mob.footprint(), 0, &guest.monsters.last().unwrap().passage));
    }
    Ok(())
}

/// 使用洛兰地图与动态快照。释放方仅放行自己的实例，邻居仍阻挡，重新生成的同号物品没有权限。
#[test]
fn object_pass_list_scatter() -> Result<()> {
    use crate::dungeon::buildings::{Contents, DropMotion};
    use crate::world::PassiveObjectCollision;
    use dnf_protocol::dungeon::MapItem;
    let (pvf, room, _, _) = fixture()?;
    let mut map = room.collision;
    let mut world = ObjectWorld::default();
    let position = [500, 180, 0];
    let source = ObjectDefinition::load(&pvf, 1046)?;
    let contents = Contents {
        seed: 350,
        position,
        height: 101,
        items: vec![MapItem {
            script_line_num: 0, item_unique_id: 1, item_index: 1000, data: 1,
            durability: 0, amplify_type: 0, amplify_value: 0,
        }],
        ..Default::default()
    };
    let toss = || DropMotion::scatter(&contents, 9, 0).next().unwrap();
    let mut allowed = toss();
    let mut adjacent = toss();
    let mut stranger = toss();
    let original = map.passive_objects.len();
    let source = Arc::new(source);
    for i in [9, 10] {
        world.create_stationary(source.clone(), position, true, 1, 0, (MAP_OBJECT_NETWORK, Some(i)))?;
        if i == 9 {
            allowed.register_source(&mut world.instances[0]);
            adjacent.register_source(&mut world.instances[0]);
        }
        map.passive_objects.truncate(original);
        map.passive_objects.extend(world.instances.iter().filter_map(PassiveObjectCollision::from_instance));
        if i == 9 {
            let target = toss().advance(100)?.0;
            assert!(target[0] > position[0]);
            assert_eq!(allowed.advance_on_map(100, Some(&map))?.0, target);
            assert_eq!(stranger.advance_on_map(100, Some(&map))?.0[0], position[0]);
        } else {
            assert_eq!(adjacent.advance_on_map(100, Some(&map))?.0[0], position[0]);
            assert_eq!(adjacent.advance_on_map(1000, Some(&map))?.0, position);
        }
    }
    Ok(())
}
