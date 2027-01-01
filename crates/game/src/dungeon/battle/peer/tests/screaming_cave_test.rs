//! 悲鸣洞穴普通路线，按地图实际行号建立怪物和被动对象。
use super::*;
use crate::passive_object::ObjectDefinition;

/// 按实际摆放装入整房怪物。
fn cave(index: u16, count: u8) -> Result<(Archive, Room, Battle, PlayerCharacter)> {
    let (pvf, mut room, _, _) = map_fixture(index, 56)?;
    let maps = MapCatalog::load(&pvf)?;
    let MapInfo::Create(create) = &mut room.start.info else {
        unreachable!()
    };
    if maps.maps[&index]
        .map
        .dungeon
        .placement(0)
        .unwrap()
        .monster_type
        .kind
        == "[boss]"
    {
        create.monsters[0].monster_type = 3;
    }
    for i in 1..count {
        let mut m = create.monsters[0].clone();
        m.list_index = i;
        m.monster_index = maps.maps[&index]
            .map
            .dungeon
            .placement(i)
            .unwrap()
            .index
            .try_into()?;
        m.monster_unique_id += u16::from(i);
        create.monsters.push(m);
    }
    let mut battle = Battle::load(&pvf, &maps, &room, false, 0)?;
    battle.install_control(11, None, 0);
    let local = actor(&pvf, 11, [1000, 270, 0])?;
    Ok((pvf, room, battle, local))
}

/// 从地图待机对象推进到魔剑选招。
#[test]
fn screaming_cave_second() -> Result<()> {
    let (pvf, room, mut battle, mut local) = cave(6802, 1)?;
    let mut w = ObjectWorld::default();
    let pos = local.runtime.position();
    w.install_map_scene(vec![super::candidate_test::character(11, 0, pos)].into());
    for (i, (index, x, y)) in [
        (8649, 689, 212),
        (8647, 546, 216),
        (8648, 536, 265),
        (8650, 702, 275),
    ]
    .into_iter()
    .enumerate()
    {
        let def = Arc::new(ObjectDefinition::load(&pvf, index)?);
        w.create_stationary(
            def,
            [x, y, 0],
            true,
            0,
            0,
            (MAP_OBJECT_NETWORK, Some(i as u16 + 1)),
        )?;
    }
    let mut scene = death::DeathScene::load(&pvf)?;

    for now in (0..=26000).step_by(20) {
        let mut actors = vec![super::candidate_test::character(11, 0, pos)];
        actors.extend(battle.monsters.iter().filter_map(Monster::object_candidate));
        w.install_map_scene(actors.clone().into());
        actors.extend(
            w.instances
                .iter()
                .filter(|o| !o.dead)
                .map(|o| o.candidate()),
        );
        local
            .objects
            .install_scene([0x111, 11], false, actors.into());
        w.advance(now, [0; 3], true)?;
        battle.resolve_map_last_actions(&pvf, &room.collision, &mut w, &mut local, now)?;
        battle.update(&mut local, &room.collision, now, &[])?;
        battle.resolve_monster_summons(&pvf, &room.collision, &mut local, &mut scene.scene, now)?;
        let count = |index| {
            battle
                .monsters
                .iter()
                .filter(|m| m.info.monster_index == index && m.hp > 0)
                .count()
        };
        match now {
            4980 => assert!(
                w.instances
                    .iter()
                    .all(|o| o.action_pair().ok() == Some([0, 0]))
            ),
            6880 => assert!(
                w.instances
                    .iter()
                    .all(|o| o.action_pair().ok() == Some([10, 3]))
            ),
            17960 => {
                assert!(w.instances.is_empty());
                assert_eq!(count(61144), 4);
                kill_peer(&battle.monsters[1..])?;
            }
            18020 => assert_eq!(battle.monsters[0].state, State::Attack(7)),
            19420 => {
                assert_eq!(count(61144), 0);
                assert_eq!(
                    battle.monsters[0]
                        .objects
                        .instances
                        .iter()
                        .filter(|o| o.definition.index == 8651)
                        .count(),
                    4
                );
            }
            20220 => assert_eq!(count(61145), 4),
            _ => {}
        }
    }
    let m = battle
        .monsters
        .iter_mut()
        .find(|m| m.info.monster_index == 61145)
        .unwrap();
    m.hp = m.max_hp() / 10;
    m.action_trigger(crate::action::Event::Damage, 26020);
    battle.advance_proc_actions(&mut local, &[], 26020)?;
    battle.resolve_act_targets(&mut local, &room.collision, 26020)?;
    let m = battle
        .monsters
        .iter_mut()
        .find(|m| m.info.monster_index == 61145)
        .unwrap();
    assert_eq!(m.hp, m.max_hp());
    m.hp = 1;
    m.action_trigger(crate::action::Event::Damage, 26040);
    battle.advance_proc_actions(&mut local, &[], 26040)?;
    battle.resolve_act_targets(&mut local, &room.collision, 26040)?;
    assert_eq!(
        battle
            .monsters
            .iter()
            .find(|m| m.info.monster_index == 61145)
            .unwrap()
            .hp,
        1
    );
    // 魔剑的 38 不能提前放行。最后一只敌方召唤死亡后才可过门。
    for now in (26060..=30000).step_by(20) {
        if now == 26060 || now == 29000 {
            for m in battle
                .monsters
                .iter_mut()
                .filter(|m| m.hp > 0 && (now == 29000 || m.info.monster_index == 56113))
            {
                m.apply_damage(
                    m.hp,
                    Some(11),
                    &AttackInfo::default(),
                    MovementDirection::Right,
                    0,
                    now,
                )?;
            }
        }
        for (row, _) in battle.update(&mut local, &room.collision, now, &[])? {
            assert_eq!(row.monster_index, 56113);
            battle.monsters[0].confirm_death()?;
        }
        battle.resolve_monster_summons(&pvf, &room.collision, &mut local, &mut scene.scene, now)?;
        if now == 28980 {
            assert!(battle.monsters[0].acknowledged);
            assert!(!battle.open());
        }
    }
    assert!(battle.open());
    Ok(())
}

/// 第三房按原始出场时钟推进。依次击杀三个本体，哈迪直接致死也应回收魔剑。
#[test]
fn screaming_cave_third() -> Result<()> {
    let (pvf, room, mut battle, mut local) = cave(6803, 4)?;
    let mut scene = death::DeathScene::load(&pvf)?;
    let rows = battle
        .monsters
        .iter()
        .map(|m| m.info.clone())
        .collect::<Vec<_>>();
    assert!(declared_destruction(&pvf, &rows, &rows[2])?);
    assert!(declared_removal_destruction(&pvf, &rows[..1], &rows[2])?);
    assert!(!declared_removal_destruction(&pvf, &rows[..1], &rows[1])?);
    battle.include_static_objects(std::iter::once((8666, [712, 224, 0], 100)));
    let mut reports = vec![];
    let mut moved = false;
    let mut effects = std::collections::BTreeSet::new();
    let mut storms = 0;
    let mut blocked = false;
    // 7AC930 先按旧目标算落点。哈迪出场后的第一帧才选定目标和模式，
    // 56112 的 [destination change term] 为 1000，下一次算落点才能进入 move.act。
    const HARDY_READY: i32 = 34240;
    const FIRST_TURN: i32 = HARDY_READY + 20;
    const FIRST_CHASE: i32 = FIRST_TURN + 1000;
    // 方向提交在本帧 ACT 更新之后，下一帧才派发 move.act 的 [ON SET ACTION]。
    const FIRST_STORMS: i32 = FIRST_CHASE + 20;
    for now in (0..=47000).step_by(20) {
        for (i, time) in [(1, 4000), (3, 18000), (0, FIRST_STORMS + 20)] {
            if now == time {
                let m = &mut battle.monsters[i];
                m.apply_damage(
                    m.hp,
                    Some(11),
                    &AttackInfo::default(),
                    MovementDirection::Right,
                    0,
                    now,
                )?;
            }
        }
        let deaths = battle.update(&mut local, &room.collision, now, &[])?;
        for m in &battle.monsters {
            for o in &m.objects.instances {
                if o.fairy().is_some() {
                    assert!(o.isMyControlObject() && o.attack_enabled && o.attack.is_some());
                }
                effects.insert((m.info.monster_index, o.definition.index));
            }
        }
        moved |= battle.monsters[2].destination_mode == Some(3);
        for (row, killer) in deaths {
            assert!(!battle.open());
            reports.push((row.monster_index, killer));
            battle
                .monsters
                .iter_mut()
                .find(|m| m.info.monster_unique_id == row.monster_unique_id)
                .unwrap()
                .confirm_death()?;
        }
        for (i, time) in [(1, 3100), (3, 17100), (0, HARDY_READY)] {
            if now == time - 20 {
                assert_eq!(battle.monsters[i].state, State::ComeIn);
            }
            if now == time {
                assert_ne!(battle.monsters[i].state, State::ComeIn);
            }
        }
        battle.resolve_monster_summons(&pvf, &room.collision, &mut local, &mut scene.scene, now)?;
        let live = battle
            .monsters
            .iter()
            .filter(|m| m.hp > 0 && m.info.monster_index == 61148)
            .count();
        if now == FIRST_TURN {
            assert_eq!(battle.monsters[0].next_destination, FIRST_CHASE);
            assert_eq!(battle.monsters[0].destination_mode, Some(0));
        }
        if now == FIRST_CHASE {
            assert_eq!(battle.monsters[0].state, State::Moving);
        }
        if now < FIRST_STORMS {
            assert_eq!(live, 0, "{now}");
        } else if now == FIRST_STORMS {
            assert_eq!(live, 9, "{now}");
        }
        storms = storms.max(live);
        blocked |= reports.len() == 4 && live > 0 && !battle.open();
    }
    for effect in [(56115, 2311), (56116, 8645), (56116, 2410), (56112, 2011)] {
        assert!(effects.contains(&effect), "{effect:?} {effects:?}");
    }
    assert_eq!(storms, 9);
    assert!(blocked);
    assert_eq!(
        reports,
        vec![(56115, 11), (56116, 11), (56112, 11), (56114, u16::MAX)]
    );
    assert!(battle.open());
    assert!(moved);
    Ok(())
}
/// 6 号行队长救起两名假死者，队长倒地后假死者死亡，其余队员逃跑。
#[test]
fn screaming_cave_first() -> Result<()> {
    let (pvf, room, mut battle, mut local) = cave(6801, 11)?;
    let mut w = ObjectWorld::default();
    let def = Arc::new(ObjectDefinition::load(&pvf, 1064)?);
    w.create_stationary(
        def,
        [609, 184, 0],
        true,
        0,
        0,
        (MAP_OBJECT_NETWORK, Some(1)),
    )?;
    battle.install_attack_targets(Some(&w));
    assert!(battle.monsters[0].damage_protected());
    assert!(!battle.monsters[2].damage_protected());
    w.instances[0].damage(20000, true, 0)?;
    w.advance(0, [0; 3], true)?;
    assert_eq!(w.map_animations.len(), 2);
    assert!(
        w.map_animations
            .iter()
            .all(|(pos, _, _)| *pos == [609, 184, 0])
    );
    battle.install_attack_targets(Some(&w));
    assert!(!battle.monsters[0].damage_protected());
    battle.update(&mut local, &room.collision, 0, &[])?;
    let damage = |m: &mut Monster, remain: i32, now| {
        m.apply_damage(
            m.hp - remain,
            Some(11),
            &AttackInfo::default(),
            MovementDirection::Right,
            0,
            now,
        )
    };
    damage(&mut battle.monsters[0], -100, 20)?;
    damage(&mut battle.monsters[1], 1, 20)?;
    for now in (20..3000).step_by(20) {
        battle.update(&mut local, &room.collision, now, &[])?;
    }
    assert_eq!(battle.monsters[0].hp, battle.monsters[0].max_hp() / 10);
    for m in &battle.monsters[..2] {
        assert_eq!(m.state, State::Custom(0));
    }
    battle.update(&mut local, &room.collision, 3000, &[])?;
    for m in &battle.monsters[..2] {
        assert_eq!(m.state, State::Custom(1));
        assert_eq!(m.hp, m.max_hp());
    }
    damage(&mut battle.monsters[2], 0, 3020)?;
    battle.update(&mut local, &room.collision, 3020, &[])?;
    let rows = battle
        .monsters
        .iter()
        .map(|m| m.info.clone())
        .collect::<Vec<_>>();
    assert!(!captain_defeated(&rows[0], &rows, rows.iter()));
    assert!(captain_defeated(
        &rows[0],
        &rows,
        rows.iter().filter(|m| m.monster_index != 1087)
    ));
    damage(&mut battle.monsters[6], 0, 3040)?;
    let pos = battle.monsters[3].position();
    let mut reports = vec![];
    for now in (3040..=26000).step_by(20) {
        for (row, killer) in battle.update(&mut local, &room.collision, now, &[])? {
            if killer == u16::MAX {
                assert!(battle.monsters[6].acknowledged);
            }
            reports.push(row.monster_unique_id);
            battle
                .monsters
                .iter_mut()
                .find(|m| m.info.monster_unique_id == row.monster_unique_id)
                .unwrap()
                .confirm_death()?;
        }
        match now {
            3040 => {
                assert_eq!(battle.monsters[2].hp, 0);
                assert_eq!(battle.monsters[3].state, State::Custom(2));
            }
            23020 => {
                assert_ne!(pos, battle.monsters[3].position());
                assert!(battle.monsters[3].hp > 0);
                assert!(!battle.open());
            }
            23040 => assert!(battle.monsters.iter().all(|m| m.hp == 0)),
            _ => {}
        }
    }
    assert_eq!(reports.len(), 11);
    assert!(battle.open());
    Ok(())
}

/// 在两端重放 Kill 的第 5 帧，使用已出场盗墓者的原模板和坐标逐个核对 33h、15h。
fn kill_peer(robbers: &[Monster]) -> Result<()> {
    use dnf_protocol::peer::StationaryObjectPacket;
    let (pvf, room, mut host, group) = map_fixture(6802, 56)?;
    let (_, _, mut remote, _) = map_fixture(6802, 56)?;
    let mut player = actor(&pvf, 11, [1000, 270, 0])?;
    host.install_control(11, Some(group), 0);
    remote.install_control(22, Some(group), 0);
    for b in [&mut host, &mut remote] {
        for (i, m) in robbers.iter().enumerate() {
            let mut info = m.info.clone();
            info.monster_unique_id = 10001 + i as u16;
            b.monsters
                .push(Monster::spawn(m.data.clone(), info, m.position(), true, 0)?);
        }
        for m in &mut b.monsters {
            m.set_master(Some(11), 0);
        }
        b.monsters[0].switch(State::Attack(7), 0)?;
    }
    let scene = host
        .monsters
        .iter()
        .filter_map(Monster::object_candidate)
        .collect::<Vec<_>>();
    let m = &mut host.monsters[0];
    m.advance_act_movement(
        &room.collision,
        1,
        0,
        &mut vec![5],
        true,
        &scene,
        &mut crate::random::SeededRandom { seed: 0 },
    )?;
    let exec = m.act_movement.as_mut().unwrap();
    let creates = std::mem::take(&mut exec.creations);
    assert_eq!(creates.len(), 12);
    for p in exec.targets.packets.drain(..) {
        assert!(!remote.receive_monster_behavior(22, &p, 1)?);
        assert!(remote.receive_monster_behavior(11, &p, 1)?);
        assert!(!remote.receive_monster_behavior(11, &p, 1)?);
    }
    let attack = m.attack_values();
    for (i, origin, target) in creates {
        let c = &m.data.skills[7].motion.creations[i];
        c.publish(
            &mut m.objects,
            origin,
            target,
            &mut player,
            0,
            &mut host.summons,
            true,
            &attack,
            1,
        )?;
        let msg = host.summons.created.pop().unwrap();
        let obj = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
        assert!(remote.receive_summon_creation(11, m.identity(), obj.identity, &msg, 1)?);
        assert!(!remote.receive_summon_creation(11, m.identity(), obj.identity, &msg, 1)?);
    }
    assert_eq!(remote.summons.last_sources.len(), 4);
    Ok(())
}

/// 队长的救援已经冷却时，同一更新发出两条状态。先挂 FXDown，再播放 Laugh，最终恢复行动。
#[test]
fn screaming_cave_rescue_peer() -> Result<()> {
    let (_, room, mut battle, mut local) = cave(6801, 11)?;
    let m = &mut battle.monsters[0];
    let mut remote = Monster::spawn(m.data.clone(), m.info.clone(), m.position(), true, 0)?;
    remote.hp = 1;
    assert_eq!(m.requested_hp(0, 2999)?, m.max_hp() / 10);
    m.hp = m.max_hp();
    battle.advance_buffalo(3000)?;
    let mut out = vec![];
    let m = &mut battle.monsters[0];
    m.collect([0x111, 11], [0; 2], 3000, &mut out)?;
    let mut states = vec![];
    for msg in out {
        if let Some(ObjectMessage::State(p)) =
            ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |_| None)?
        {
            states.push(p.state);
            assert!(remote.receive(&room.collision, ObjectMessage::State(p))?);
        }
    }
    assert_eq!(states, [17, 18]);
    assert_eq!(remote.hp, remote.max_hp());
    assert_eq!(remote.state, State::Custom(1));
    assert!(!remote.attached.is_empty());
    let mut laugh = false;
    for now in (3000..8000).step_by(20) {
        battle.update(&mut local, &room.collision, now, &[])?;
        let m = &battle.monsters[0];
        if m.state != State::Custom(1) {
            assert!(laugh);
            return Ok(());
        }
        laugh |= m.attack_motion.extra == Some(0);
    }
    anyhow::bail!("rescue did not finish")
}

/// 从本体碰撞开始验证友方攻击与进食。
#[test]
fn screaming_cave_late_hit() -> Result<()> {
    for index in [6805, 6806] {
        let (pvf, room, mut battle, mut p) = cave(index, if index == 6805 { 5 } else { 1 })?;
        let mut scene = death::DeathScene::load(&pvf)?;
        p.runtime.hit_enabled = false;
        p.runtime.damage.random.borrow_mut().seed = 123;
        let boss = index == 6806;
        if boss {
            let m = &mut battle.monsters[0];
            m.action_trigger(crate::action::Event::Damage, 0);
            battle.advance_proc_actions(&mut p, &[], 0)?;
            battle.resolve_monster_summons(&pvf, &room.collision, &mut p, &mut scene.scene, 0)?;
            assert_eq!(battle.monsters.len(), 5);
        }
        for (i, m) in battle.monsters.iter_mut().enumerate() {
            m.set_master(Some(11), 0);
            m.set_attack_position([630 + if i == 0 { 0 } else { 35 }, 245, 0]);
            m.right = true;
            if i == 0 {
                m.hp = m.max_hp() / 2;
                m.switch(
                    State::Attack(m.data.attack_slot(if boss { 12 } else { 0 }).unwrap()),
                    0,
                )?;
            }
        }
        if !boss {
            let rows = battle
                .monsters
                .iter()
                .map(|m| m.info.clone())
                .collect::<Vec<_>>();
            assert!(destroy::declared_destruction(&pvf, &rows, &rows[1])?);
        }
        let maximum = battle.monsters[0].max_hp();
        let mut reports = vec![];
        let mut transformed = false;
        let mut first_growth = false;
        let end = if boss { 500 } else { 3400 };
        for now in (0..=end).step_by(20) {
            if !boss && now == 1200 {
                for (i, m) in battle.monsters.iter_mut().enumerate() {
                    m.set_attack_position([if i == 0 { 630 } else { 665 }, 245, 0]);
                    m.right = true;
                    if i == 0 {
                        m.switch(State::Attack(0), now)?;
                    }
                }
            }
            p.runtime.resources.now_ms = now;
            for (row, killer) in battle.update(&mut p, &room.collision, now, &[])? {
                reports.push((row.monster_index, killer));
            }
            battle.resolve_monster_summons(&pvf, &room.collision, &mut p, &mut scene.scene, now)?;
            let m = &battle.monsters[0];
            first_growth |= m.hp == maximum
                && !m.action_files.is_empty()
                && m.objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 8642);
            transformed |= m.state == State::Attack(3);
            if boss && now == 100 {
                assert_eq!(m.hp, maximum / 2 + 4 * (maximum / 10));
                assert!(battle.monsters[1..].iter().all(|m| m.hp == 0));
            }
        }
        if boss {
            assert!(reports.is_empty());
            assert_eq!(battle.monsters.len(), 1);
        } else {
            assert!(first_growth && transformed);
            assert_eq!(reports, [(61147, u16::MAX); 3]);
            assert_eq!(
                battle
                    .monsters
                    .iter()
                    .filter(|m| m.info.monster_index == 61146 && m.hp > 0)
                    .count(),
                1
            );
            assert!(!battle.open());
        }
    }
    Ok(())
}

/// 在地图实例中核对凯恩濒死时的物件销毁。
#[test]
fn screaming_cave_late_fourth() -> Result<()> {
    let (pvf, room, mut battle, mut local) = cave(6804, 1)?;
    let mut w = ObjectWorld::default();
    let actor = super::candidate_test::character(11, 0, local.runtime.position());
    w.install_map_scene(vec![actor].into());
    w.create_stationary(
        Arc::new(ObjectDefinition::load(&pvf, 8671)?),
        [599, 247, 0],
        true,
        0,
        0,
        (MAP_OBJECT_NETWORK, Some(1)),
    )?;
    for now in (0..=7500).step_by(20) {
        let mut actors = vec![actor];
        actors.extend(
            w.instances
                .iter()
                .filter(|o| !o.dead)
                .map(|o| o.candidate()),
        );
        local
            .objects
            .install_scene([0x111, 11], false, actors.into());
        if now == 4300 {
            let m = &mut battle.monsters[0];
            m.apply_damage(
                m.hp,
                Some(11),
                &AttackInfo::default(),
                MovementDirection::Right,
                0,
                now,
            )?;
        }
        battle.update(&mut local, &room.collision, now, &[])?;
        battle.resolve_map_last_actions(&pvf, &room.collision, &mut w, &mut local, now)?;
        if battle.monsters[0].hp == 0 && battle.monsters[0].death_ready() {
            assert!(w.instances[0].dead);
            let objects = &battle.monsters[0].objects.instances;
            for index in [2512, 2612] {
                assert_eq!(
                    objects
                        .iter()
                        .filter(|o| o.definition.index == index)
                        .count(),
                    1
                );
            }
            battle.monsters[0].confirm_death()?;
            assert!(battle.open());
            return Ok(());
        }
    }
    anyhow::bail!("骷髅凯恩未到达注销时刻")
}

/// 目标在远处时，Move1 的首帧已经在地下发射碎石和烟尘，不能靠出土或旋转补齐。
#[test]
fn screaming_cave_burrow_particles() -> Result<()> {
    let (pvf, room, mut battle, mut local) = cave(6806, 1)?;
    local.runtime.physics.axes[0].position = 180.;
    let m = &mut battle.monsters[0];
    m.set_master(Some(11), 0);
    m.control.target = Some(crate::action::Key::Character([0x111, 11]));
    m.switch(State::Attack(2), 0)?;
    for now in (0..=400).step_by(20) {
        local.runtime.resources.now_ms = now;
        battle.update(&mut local, &room.collision, now, &[])?;
        let m = &mut battle.monsters[0];
        assert_eq!(m.state, State::Attack(2));
        local.particles.advance_monster_particles(
            &pvf,
            &mut m.objects,
            &mut m.object_particles,
            now,
        )?;
        let emitted = |name: &str| {
            local.particles.particles.iter().any(|p| {
            matches!(&p.visual,crate::particle_scene::Visual::Animation(path,_) if path.contains(name))
        })
        };
        if emitted("bug-move-stone1") && emitted("bug-move-stone2") && emitted("bug-twist-kemuri") {
            return Ok(());
        }
    }
    anyhow::bail!("Move1 缺少碎石或烟尘")
}

/// 从攻击入口跟踪钻地、喷射、召唤及其后续选招。
#[test]
fn screaming_cave_late_boss() -> Result<()> {
    for slot in [0, 6, 10, 11] {
        let (pvf, room, mut battle, mut local) = cave(6806, 1)?;
        let mut scene = death::DeathScene::load(&pvf)?;
        local.runtime.hit_enabled = false;
        let m = &mut battle.monsters[0];
        m.set_master(Some(11), 0);
        m.control.target = Some(crate::action::Key::Character([0x111, 11]));
        m.switch(State::Attack(slot), 0)?;
        let mut states = vec![];
        let mut summoned = false;
        let mut interrupted = false;
        let mut idx = std::collections::BTreeSet::new();
        for now in (0..=9000).step_by(20) {
            let m = &mut battle.monsters[0];
            if !interrupted && m.state == State::Attack(13) && now >= 6000 {
                interrupted = true;
                m.apply_damage(
                    1,
                    Some(11),
                    &AttackInfo::default(),
                    MovementDirection::Right,
                    30,
                    now,
                )?;
            }
            local.runtime.resources.now_ms = now;
            battle.update(&mut local, &room.collision, now, &[])?;
            battle.resolve_monster_summons(
                &pvf,
                &room.collision,
                &mut local,
                &mut scene.scene,
                now,
            )?;
            let m = &battle.monsters[0];
            if matches!(m.state, State::Attack(0 | 6)) {
                assert!(
                    m.attached
                        .iter()
                        .any(|(l, _)| l.path.contains("appearstones"))
                );
            }
            idx.extend(m.objects.instances.iter().map(|o| o.definition.index));
            if states.last() != Some(&m.state) {
                states.push(m.state);
            }
            summoned |= battle
                .monsters
                .iter()
                .filter(|m| m.info.monster_index == 61149)
                .count()
                >= 2;
        }
        use State::{Attack, Waiting};
        match slot {
            0 => {
                assert!(states.starts_with(&[
                    Attack(0),
                    Attack(2),
                    Attack(3),
                    Attack(4),
                    Attack(5),
                    Waiting
                ]));
                assert!((8655..=8662).all(|i| idx.contains(&i)));
            }
            6 => {
                assert!(states.starts_with(&[
                    Attack(6),
                    Attack(8),
                    Attack(7),
                    Attack(9),
                    Attack(1)
                ]));
                assert!(idx.contains(&8643) && idx.contains(&8644));
            }
            10 => assert!(idx.contains(&30544)),
            11 => assert!(
                summoned
                    && interrupted
                    && states.windows(2).any(|pair| pair == [Attack(13), Waiting])
            ),
            _ => unreachable!(),
        }
    }
    Ok(())
}

/// 幼虫由不同席位控制，13h 确认目标后才能处理该次攻击的 33h 销毁。
#[test]
fn screaming_cave_late_peer() -> Result<()> {
    use dnf_protocol::peer::{BehaviorPacket, DO_BEHAVIOR};
    let (pvf, room, mut host, mut local) = cave(6805, 2)?;
    let (_, _, _, group) = map_fixture(6805, 56)?;
    let mut peer = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    let mut guest = actor(&pvf, 22, [1100, 270, 0])?;
    local.runtime.damage.random.borrow_mut().seed = 123;
    local.runtime.damage.clock = || 0;
    for (b, id) in [(&mut host, 11), (&mut peer, 22)] {
        b.install_control(id, Some(group), 0);
        for (i, m) in b.monsters.iter_mut().enumerate() {
            m.set_master(Some(if i == 0 { 11 } else { 22 }), 0);
            m.set_attack_position([if i == 0 { 630 } else { 665 }, 245, 0]);
            m.right = true;
        }
        b.monsters[0].switch(State::Attack(0), 0)?;
    }
    let mut hits = vec![];
    for now in (0..=800).step_by(20) {
        local.runtime.resources.now_ms = now;
        host.update(&mut local, &room.collision, now, &[&guest])?;
        hits.append(&mut host.hits);
    }
    let packet = host
        .summons
        .created
        .iter()
        .filter(|m| m.opcode == DO_BEHAVIOR)
        .filter_map(|m| BehaviorPacket::decode_body(&m.body).ok())
        .find(|p| p.targets == [peer.monsters[1].identity()])
        .context("缺少幼虫吞噬行为")?;
    assert_eq!(hits.len(), 1);
    assert!(!peer.receive_monster_behavior(11, &packet, 800)?);
    assert!(peer.monster_hit(&mut guest, 11, &hits[0], 800)?);
    assert!(!peer.monster_hit(&mut guest, 11, &hits[0], 800)?);
    assert!(peer.receive_monster_behavior(11, &packet, 800)?);
    assert!(!peer.receive_monster_behavior(11, &packet, 800)?);
    peer.resolve_act_targets(&mut guest, &room.collision, 800)?;
    assert_eq!(
        (peer.monsters[1].hp, peer.monsters[1].killer),
        (0, Some(u16::MAX))
    );
    for now in (800..=1800).step_by(20) {
        guest.runtime.resources.now_ms = now;
        peer.update(&mut guest, &room.collision, now, &[&local])?;
    }
    assert_eq!(peer.monsters[0].animation.image_rate, Some([1.1; 2]));
    Ok(())
}

/// 反复执行真实吐虫帧，验证同一轮吞噬达到阈值时才更换激光与进食动作，并核对领主清场。
#[test]
fn screaming_cave_late_growth() -> Result<()> {
    let (pvf, room, mut battle, mut player) = cave(6806, 1)?;
    let mut scene = death::DeathScene::load(&pvf)?;
    player.runtime.hit_enabled = false;
    player.runtime.damage.random.borrow_mut().seed = 123;
    battle.boss_room = true;
    battle.monsters[0].set_master(Some(11), 0);
    for _ in 0..8 {
        let m = &mut battle.monsters[0];
        m.switch(State::Attack(11), 0)?;
        let me = m.object_candidate().unwrap();
        m.advance_act_movement(
            &room.collision,
            0,
            0,
            &mut vec![8],
            true,
            &[me],
            &mut player.runtime.damage.random.borrow_mut(),
        )?;
        battle.resolve_monster_summons(&pvf, &room.collision, &mut player, &mut scene.scene, 0)?;
    }
    assert_eq!(battle.monsters.len(), 17);
    for (i, m) in battle.monsters.iter_mut().enumerate() {
        m.set_master(Some(11), 0);
        // 固定落地后的相交位置，单独保留一只在攻击框外，验证最后的清场请求。
        if let Some(summon) = &mut m.summon {
            summon.launch = None;
            m.switch(State::Waiting, 0)?;
        }
        m.set_attack_position([
            match i {
                0 => 630,
                16 => 1100,
                _ => 665,
            },
            245,
            0,
        ]);
        m.right = true;
    }
    let m = &mut battle.monsters[0];
    let uid = m.info.monster_unique_id;
    let maximum = m.max_hp();
    m.switch(State::Attack(12), 0)?;
    for now in (0..=160).step_by(20) {
        player.runtime.resources.now_ms = now;
        battle.update(&mut player, &room.collision, now, &[])?;
    }
    assert_eq!(
        battle.monsters.iter().skip(1).filter(|m| m.hp > 0).count(),
        1
    );
    assert_eq!(battle.monsters[0].action_files.len(), 2);
    assert_eq!(battle.monsters[0].max_hp(), maximum * 2);
    battle.monsters[0].confirm_death()?;
    assert!(!battle.open());
    battle.boss_checked(uid, true)?;
    assert!(battle.open());
    Ok(())
}

/// 吐虫后跨越多个思考周期，回放不引起受击反应的伤害、硬直和恢复后的第一次选招。
#[test]
fn screaming_cave_spit_exit() -> Result<()> {
    let (pvf, room, mut battle, mut local) = cave(6806, 1)?;
    let mut scene = death::DeathScene::load(&pvf)?;
    local.runtime.hit_enabled = false;
    let m = &mut battle.monsters[0];
    let mut remote = Monster::spawn(m.data.clone(), m.info.clone(), m.position(), true, 0)?;
    remote.set_master(Some(11), 0);
    m.set_master(Some(11), 0);
    m.control.target = Some(crate::action::Key::Character([0x111, 11]));
    m.switch(State::Attack(11), 0)?;
    let mut resumed = false;
    for now in (0..=9000).step_by(20) {
        let m = &mut battle.monsters[0];
        if now == 4100 || now == 6100 {
            let mut attack = AttackInfo::default();
            if now == 4100 {
                attack.damage_reaction = 0;
            }
            m.apply_damage(1, Some(11), &attack, MovementDirection::Right, 30, now)?;
            if now == 6100 {
                let packet = m.state_packet();
                assert_eq!(packet.state, 3);
                assert!(remote.receive(&room.collision, ObjectMessage::State(packet))?);
                assert_eq!(remote.state, m.state);
            }
        }
        local.runtime.resources.now_ms = now;
        battle.update(&mut local, &room.collision, now, &[])?;
        battle.resolve_monster_summons(&pvf, &room.collision, &mut local, &mut scene.scene, now)?;
        let m = &battle.monsters[0];
        if (800..6100).contains(&now) {
            assert_eq!(m.state, State::Attack(13), "{now}");
            assert!(m.animation.clip.looping);
            if now == 800 {
                let packet = m.state_packet();
                assert_eq!(packet.state, 8);
                assert_eq!(packet.arguments, [13]);
                assert!(remote.receive(&room.collision, ObjectMessage::State(packet))?);
                assert_eq!(remote.state, m.state);
            }
        }
        if (6000..6500).contains(&now) {
            assert_eq!(m.next_destination, 7000, "{now}");
            assert_eq!(m.next_think, 6500, "{now}");
        }
        if (6100..6500).contains(&now) {
            assert!(
                matches!(m.state, State::Waiting | State::Moving),
                "{now} {:?}",
                m.state
            );
            if now == 6100 {
                let packet = m.state_packet();
                assert_eq!(packet.state, 0);
                assert!(remote.receive(&room.collision, ObjectMessage::State(packet))?);
                assert_eq!(remote.state, State::Waiting);
            }
        }
        if now == 6500 {
            assert_eq!(m.next_think, 7000);
        }
        if now >= 6500 && matches!(m.state, State::Attack(_)) {
            assert_ne!(m.state, State::Attack(13));
            assert!(remote.receive(&room.collision, ObjectMessage::State(m.state_packet()))?);
            assert_eq!(remote.state, m.state);
            resumed = true;
            break;
        }
    }
    assert!(resumed);
    Ok(())
}

/// 从琳恩攻击槽三推进到实际命中，只在第一轮爆炸时开放受击框。
#[test]
fn screaming_cave_lene() -> Result<()> {
    use crate::action::Command;
    let (pvf, room, mut battle, _) = cave(6803, 4)?;
    let mut local = PlayerCharacter::load_job(&pvf, 0, [1000., 270., 0.], 0, 0, 60, 0)?;
    local.runtime.network_identity = Some([0x111, 11]);
    local.runtime.damage.clock = || 0;
    local.runtime.resources.motions.advance(0)?;
    let mut scene = death::DeathScene::load(&pvf)?;
    for m in &mut battle.monsters {
        m.set_master(Some(11), 0);
    }
    local.install_skills(&pvf, &[[7, 1]])?;
    local.runtime.controlling = true;
    battle.monsters[3].switch(State::Attack(3), 0)?;
    let mut seen = std::collections::BTreeSet::new();
    for now in (0..=3000).step_by(20) {
        let m = &battle.monsters[3];
        let explosion = m
            .objects
            .instances
            .iter()
            .find(|o| !o.dead && o.definition.index == 8633);
        local.runtime.hit_enabled = explosion.is_some();
        if let Some(o) = explosion {
            let [x, y, _] = o.position();
            for (a, v) in local.runtime.physics.axes.iter_mut().zip([x, y, 0]) {
                a.position = v as f32;
            }
        }
        let pos = local.runtime.position();
        let mut s = vec![super::candidate_test::character(11, 0, pos)];
        s.extend(battle.monsters.iter().filter_map(Monster::object_candidate));
        local.objects.install_scene([0x111, 11], false, s.into());
        local.runtime.resources.now_ms = now;
        battle.update(&mut local, &room.collision, now, &[])?;
        battle.resolve_monster_summons(&pvf, &room.collision, &mut local, &mut scene.scene, now)?;
        let m = &battle.monsters[3];
        seen.extend(m.objects.instances.iter().map(|o| o.definition.index));
        for (_, target, cmd) in &m.objects.directed {
            if let Command::LimitControl(ms) = cmd {
                assert_eq!(target.network, local.runtime.network_identity);
                assert!([8631, 8632, 8633].iter().all(|id| seen.contains(id)));
                assert_eq!(*ms, 10000);
                assert!(!local.runtime.hp.dead);
                local.limit_control(&pvf, *ms, now)?;
                assert!(
                    local
                        .effects
                        .following
                        .iter()
                        .any(|e| e.path.ends_with("/silence.ani"))
                );
                assert!(local.runtime.resources.outputs.iter().any(|v|matches!(v,crate::character::runtime_resources::ActionOutput::SoundResource(s) if s=="CHANGE_SILENCE")));
                assert_eq!(local.usage.item_decrease_block_limit_ms, 10000);
                local.update(now + 9999, &Default::default(), None)?;
                assert!(local.skill_environment.limit_control_start.is_some());
                let attempt = |p: &mut PlayerCharacter| {
                    p.usage.try_use_skill(
                        7,
                        p.runtime.skills.skills.get(&7),
                        crate::character::skill_use::SkillUseOptions {
                            show_alerts: false,
                            consume_mp: true,
                            consume_items: true,
                        },
                        &mut p.skill_environment,
                    )
                };
                assert!(!attempt(&mut local)?);
                local.update(now + 10000, &Default::default(), None)?;
                assert!(local.skill_environment.limit_control_start.is_none());
                assert!(attempt(&mut local)?);
                return Ok(());
            }
        }
    }
    anyhow::bail!("琳恩未发出禁技行为 {seen:?}")
}

/// ADDC40 改变真实攻击 ANI 的两种框，重复插值不得累计舍入或污染另一实例。
#[test]
fn screaming_cave_size_boxes() -> Result<()> {
    let (_, _, mut battle, _) = cave(6805, 2)?;
    let m = &mut battle.monsters[0];
    m.switch(State::Attack(0), 0)?;
    let original = m.animation.clip.clone();
    assert!(original.frames.iter().any(|f| !f.attack_boxes.is_empty()));
    assert!(original.frames.iter().any(|f| !f.damage_boxes.is_empty()));
    for size in [1., 1.01, 1.1, 1.2, 1.4] {
        m.animation.set_action_size(Some(size));
        assert_eq!(m.animation.image_rate, Some([size; 2]));
        for (frame, base) in m.animation.clip.frames.iter().zip(&original.frames) {
            assert_eq!(base.image_rate_x, Some(0.6));
            for (boxes, source) in [
                (&frame.damage_boxes, &base.damage_boxes),
                (&frame.attack_boxes, &base.attack_boxes),
            ] {
                assert_eq!(boxes.len(), source.len());
                for (bounds, raw) in boxes.iter().zip(source) {
                    assert_eq!(
                        *bounds,
                        raw.map(|v| crate::physics::round_coordinate(v as f32 * (size / 0.6)))
                    );
                }
            }
        }
    }
    m.animation.set_action_size(None);
    assert!(
        m.animation.image_rate.is_none() && std::sync::Arc::ptr_eq(&original, &m.animation.clip)
    );
    assert!(battle.monsters[1].animation.image_rate.is_none());
    Ok(())
}

/// 40 只幼虫相互吞食后，实际缩放必须改变且不能产生透明着色。
#[test]
fn screaming_cave_swarm() -> Result<()> {
    let (pvf, room, mut battle, mut local) = cave(6805, 40)?;
    let mut scene = death::DeathScene::load(&pvf)?;
    local.runtime.hit_enabled = false;
    let mut enlarged = false;
    for now in (0..=16000).step_by(20) {
        local.runtime.resources.now_ms = now;
        battle.update(&mut local, &room.collision, now, &[])?;
        battle.resolve_monster_summons(&pvf, &room.collision, &mut local, &mut scene.scene, now)?;
        for m in battle
            .monsters
            .iter()
            .filter(|m| m.hp > 0 && m.info.monster_index == 61147)
        {
            assert!(m.visible() && m.alpha() > 0 && m.animation.frame.is_some());
            if m.animation.image_rate.is_some_and(|[x, _]| x > 1.) {
                enlarged = true;
                assert!(m.action_color().is_none());
            }
        }
    }
    assert!(enlarged);
    Ok(())
}

/// 从原始飞行物和攻击框开始复核碰撞与返程。
#[test]
fn screaming_cave_spin_collision() -> Result<()> {
    let (pvf, room, mut battle, _) = cave(6806, 1)?;
    let m = &mut battle.monsters[0];
    m.set_master(Some(11), 0);
    let [x, y, _] = m.position();
    m.switch(State::Attack(m.data.attack_slot(5).unwrap()), 0)?;

    let shot = Projectile::load(&pvf, 20019, "character/swordman/particle/grandwave.ptl")?;
    // 在实际 ANI 判交前推进发射物，保留非零运动年龄，验证下一帧确实沿反方向移动。
    let mut contact = None;
    // 用 60 级角色承受旋转同时发出的尖刺，避免低级测试角色在返回物到达前死亡。
    let mut local =
        PlayerCharacter::load_job(&pvf, 0, [(x - 100) as f32, y as f32, 0.], 0, 0, 60, 0)?;
    local.runtime.network_identity = Some([0x111, 11]);
    local.runtime.damage.clock = || 0;
    local.runtime.resources.motions.advance(0)?;
    let o = shot.fire(&mut local.objects, 0, [x - 30, y, 0], true, 1000, [0, 0])?;
    o.grand_wave(100, 100, 0)?;
    for now in (20..800).step_by(20) {
        local.runtime.resources.now_ms = now;
        local
            .objects
            .advance_on_map(now, local.runtime.position(), true, Some(&room.collision))?;
        battle.update(&mut local, &room.collision, now, &[])?;
        let m = &battle.monsters[0];
        if let Some(wave) = m
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 20019)
        {
            assert!(!wave.motion.right);
            assert_eq!(wave.team, Some(m.team().into()));
            assert_eq!(wave.motion.elapsed_ms(now), now);
            if let Some(x) = contact {
                assert!(wave.position()[0] < x);
                if wave.history.objects.contains(&0x111) {
                    return Ok(());
                }
                continue;
            }
            assert!(!wave.dead);
            let source = &local.objects.instances[0];
            assert!(source.dead);
            assert_eq!(wave.position(), source.position());
            contact = Some(wave.position()[0]);
        }
    }
    anyhow::bail!("反射物未命中发射者，初次接触位置 {contact:?}")
}

/// 真实 PTL 落地后切换爆炸，并按新 ANI 结束回收。
#[test]
fn screaming_cave_red_ball() -> Result<()> {
    for (index, name) in [(8663, "nugol"), (30544, "kingnugol")] {
        let (pvf, room, _, _) = cave(6806, 1)?;
        let mut world = ObjectWorld::default();
        let shot = Projectile::load(
            &pvf,
            index,
            &format!("monster/newmonsters/screamingcave/{name}/particle/nugolball.ptl"),
        )?;
        let o = shot.fire(&mut world, 0, [600, 280, 100], true, -1, [0, 0])?;
        assert_eq!(o.received_state, Some(2));
        let id = [dnf_protocol::peer::passive_network(0), 12];
        o.peer_id = Some(id);
        let mut replica = ObjectWorld::default();
        replica.remote = true;
        shot.fire(&mut replica, 0, [600, 280, 100], true, -1, [0, 0])?
            .peer_id = Some(id);
        let mut transitions = 0;
        let mut hit = false;
        for now in (0..=6000).step_by(20) {
            world.advance_on_map(now, [600, 280, 0], false, Some(&room.collision))?;
            replica.advance_on_map(now, [600, 280, 0], false, Some(&room.collision))?;
            for msg in world.take_messages() {
                if msg.opcode == dnf_protocol::peer::SET_PARTICLE {
                    let p = dnf_protocol::peer::SetParticlePacket::decode_body(&msg.body)?;
                    assert!(replica.receive_monster_particle(&p, &room.collision, now)?);
                    assert!(!replica.receive_monster_particle(&p, &room.collision, now)?);
                }
                if msg.opcode == dnf_protocol::peer::SET_STATE {
                    let p = dnf_protocol::peer::SetStatePacket::decode_body(&msg.body)?;
                    assert_eq!(p.state, 3);
                    replica.receive_object_state(&p, now)?;
                    assert!(replica.receive_object_state(&p, now).is_err());
                    transitions += 1;
                }
            }
            if let Some(o) = world.instances.first() {
                hit |= o.received_state == Some(3)
                    && o.attack.is_some()
                    && !o.attack_boxes().is_empty();
            }
        }
        assert_eq!(transitions, 1);
        assert!(
            hit && world.instances.is_empty() && replica.instances.is_empty(),
            "ball {index} hit {hit}"
        );
    }
    Ok(())
}

/// 两把魔剑共用 MOB 受击声明。无反应不播，普通命中和致死命中不因换动作丢失或重复。
#[test]
fn screaming_cave_damage_sound() -> Result<()> {
    for (room, count, index) in [(6802, 1, 56113), (6803, 3, 56114)] {
        let (_, _, mut battle, _) = cave(room, count)?;
        let row = usize::from(count - 1);
        let m = &mut battle.monsters[row];
        assert_eq!(m.info.monster_index, index);
        m.switch(State::Waiting, 0)?;
        let id = m.identity();
        let mut hit = AttackInfo::default();
        hit.damage_reaction = 0;
        m.apply_damage(1, Some(11), &hit, MovementDirection::Right, 30, 1)?;
        assert!(battle.take_object_audio().is_empty());
        for now in [2, 3] {
            let m = &mut battle.monsters[row];
            let damage = if now == 2 { 1 } else { m.hp };
            m.apply_damage(damage, Some(11), &AttackInfo::default(), MovementDirection::Right, 30, now)?;
            let x = m.position()[0];
            assert_eq!(battle.take_object_audio(), [(id, x, -1, Some("SWD_GUARDED"))]);
            assert!(battle.take_object_audio().is_empty());
        }
    }
    Ok(())
}

/// 同一房间只保留一份活动表，实际进入各怪物 OBJ 的候选顺序与原逐个安装路径一致。
#[test]
fn screaming_cave_swarm_candidates() -> Result<()> {
    let (_, _, mut battle, mut player) = cave(6805, 40)?;
    battle.install_player_native_targets(&mut [&mut player])?;
    for m in &battle.monsters {
        let mut reference = crate::passive_object::ObjectWorld::default();
        reference.install_monster_source(m.instance_candidate(), player.objects.action_scene());
        let keys = |world: &crate::passive_object::ObjectWorld| {
            world.snapshot().iter().map(|v| v.key).collect::<Vec<_>>()
        };
        assert_eq!(keys(&m.objects), keys(&reference));
        assert!(std::ptr::eq(m.objects.action_scene(), battle.monsters[0].objects.action_scene()));
    }
    Ok(())
}

/// 13h 经过攻击登记与控制权检查，STUCK、非控制席和已消费的包均不能重复触发受击声。
#[test]
fn screaming_cave_damage_sound_peer() -> Result<()> {
    for (controller, stuck) in [(true, false), (true, true), (false, false)] {
        let (_, _, mut battle, mut source) = cave(6802, 1)?;
        let m = &mut battle.monsters[0];
        m.set_master(Some(if controller { 11 } else { 22 }), 0);
        m.switch(State::Waiting, 0)?;
        let target = m.identity();
        let [x, y, z] = m.position();
        source.runtime.resources.install_attack(Some(&AttackInfo {
            absolute_damage: 1,
            ..Default::default()
        }));
        let packet = crate::global::network::SendHitObjectPacket(
            &mut source, [0x111, 11], target,
            crate::collision::CollisionBox::from_bounds([x, y, z, 5, 3, 21]), stuck,
        );
        assert!(battle.receive_hit(&mut source, packet.clone())?);
        assert!(!battle.receive_hit(&mut source, packet)?);
        let events = battle.take_object_audio();
        assert_eq!(events.iter().filter(|v| v.3 == Some("SWD_GUARDED")).count(),
                   usize::from(controller && !stuck));
    }
    Ok(())
}

/// 只对齐原动作起点，检查四十个第六帧召唤同时完成。不同来源共用模板，状态和对象号独立。
#[test]
fn screaming_cave_simultaneous_metamorphosis() -> Result<()> {
    let (pvf, room, mut battle, mut player) = cave(6805, 40)?;
    let mut scene = death::DeathScene::load(&pvf)?;
    let count = battle.monsters.len();
    for m in &mut battle.monsters {
        assert_eq!(m.info.monster_index, 61147);
        m.probe_attack(3, 0)?;
    }
    let mut removed = Vec::new();
    for now in (0..=1600).step_by(10) {
        player.runtime.resources.now_ms = now;
        removed.extend(battle.update(&mut player, &room.collision, now, &[])?);
        battle.resolve_monster_summons(&pvf, &room.collision, &mut player, &mut scene.scene, now)?;
        if battle.monsters.len() != count {
            break;
        }
    }
    let (parents, adults) = battle.monsters.split_at_mut(count);
    assert_eq!(adults.len(), count);
    let mut ids = std::collections::BTreeSet::new();
    for (parent, adult) in parents.iter().zip(adults.iter()) {
        assert_eq!(parent.hp, 0);
        assert_eq!(adult.info.monster_index, 61146);
        assert_eq!(adult.source(), Some(parent.identity()));
        assert!(ids.insert(adult.identity()));
        assert_eq!(adult.hp, adult.max_hp());
        assert!(Arc::ptr_eq(&adult.data, &adults[0].data));
    }
    adults[0].hp -= 1;
    assert_eq!(adults[1].hp, adults[1].max_hp());
    assert_eq!(removed.len(), count);
    assert!(!battle.open());

    // 模拟频道逐一确认退场，晚到的物件仍看到自己的唯一直接来源，不能看到其他已注销来源。
    for parent in &mut battle.monsters[..count] {
        parent.confirm_death()?;
    }
    battle.install_player_native_targets(&mut [&mut player])?;
    for parent in &battle.monsters[..count] {
        let mut reference = crate::passive_object::ObjectWorld::default();
        reference.install_monster_source(parent.instance_candidate(), player.objects.action_scene());
        let actual = parent.objects.snapshot();
        assert_eq!(actual.last().unwrap().key, parent.instance_candidate().key);
        assert!(actual.iter().map(|c| c.key).eq(reference.snapshot().iter().map(|c| c.key)));
    }
    Ok(())
}
