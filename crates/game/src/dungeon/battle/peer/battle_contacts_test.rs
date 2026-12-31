/// 495569 的原队伍号保留到姓名比较。南部溪谷的中立行不能套用同队等级姓名。
#[test]
fn monster_overhead_team() -> Result<()> {
    let (_, _, battle, _) = map_fixture(12013, 60)?;
    let monster = &battle.monsters[0];
    assert_eq!(monster.info.monster_index, 61429);
    assert!(!monster.hostile);
    assert_eq!(monster.team(), 200);
    Ok(())
}

/// 51CF90 实际筛选、编码、控制端校验和半血边界。只有站立时才能重新采样。
#[test]
fn breakable_monster_ai_condition() -> Result<()> {
    let (_, _, mut host, party) = fixture()?;
    let (_, _, mut guest, _) = fixture()?;
    host.install_control(11, Some(party.clone()), 0);
    guest.install_control(22, Some(party), 0);
    let id = host.monsters[0].identity();
    let mut out = Vec::new();
    host.update_conditions(999);
    host.publish_conditions(&mut out);
    assert!(out.is_empty());
    host.update_conditions(1000);
    host.publish_conditions(&mut out);
    let packet = PeerMessage::decode(&out.pop().unwrap().encode())?;
    assert_eq!((packet.kind, packet.opcode), (2, MONSTER_AI_CONDITION));
    assert_eq!(packet.body, [0x11, 2, 0x10, 0x27, 2, 0, 255, 255]);
    let rows = MonsterAICondition::decode_body(&packet.body)?;
    assert!(!guest.receive_monster_ai_condition(22, &rows));
    assert!(!guest.receive_monster_ai_condition(33, &rows));
    assert!(guest.receive_monster_ai_condition(11, &rows));
    assert!(!guest.receive_monster_ai_condition(11, &rows));
    assert_eq!(guest.monsters[0].ai_condition(), Some([2, 0]));
    host.update_conditions(2000);
    host.monsters[0].hp = host.monsters[0].max_hp() / 2;
    host.monsters[0].state = State::Damage;
    host.update_conditions(3000);
    host.publish_conditions(&mut out);
    assert!(out.is_empty());
    host.monsters[0].state = State::Moving;
    host.update_conditions(4000);
    host.publish_conditions(&mut out);
    let mut rows = MonsterAICondition::decode_body(&out.pop().unwrap().body)?;
    assert_eq!(rows[0].hp, 0);
    rows.insert(
        0,
        MonsterAICondition {
            object: [0x111, id[1]],
            hp: 2,
            allies: 2,
        },
    );
    assert!(guest.receive_monster_ai_condition(11, &rows));
    assert_eq!(guest.monsters[0].ai_condition(), Some([0, 0]));
    assert!(guest.receive_master(11, id, 22));
    assert!(
        !guest
            .receive_monster_ai_condition(11, &MonsterAICondition::decode_body(&packet.body)?)
    );
    assert_eq!(guest.monsters[0].ai_condition(), Some([0, 0]));
    Ok(())
}

/// 50325 的五份声明全部经 7C8952 分派，前两份的第二个参数和第一个不同。
#[test]
fn breakable_drop_origin() -> Result<()> {
    let pvf = crate::test_archive()?;
    let paths = Doc::paths(&pvf)?;
    for (id, expected) in [(61704, 300), (61456, 200), (61811, 0), (61812, 0), (61813, 0)] {
        let (_, doc) = Doc::load(&pvf, &paths, id)?;
        assert_eq!(Template::drop_offset(&doc, id)?, expected);
    }
    Ok(())
}

/// 用原 MOB 和 PTL 推进载具、飞刀、施法与维修，确保 05 回放和 16 使用同一标识。
#[test]
fn breakable_vehicle_zealot() -> Result<()> {
    use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket, StationaryObjectPacket};
    let (pvf, room, mut battle, group) = fixture()?;
    let other = actor(&pvf, 22, [800, 180, 0])?;
    let (_, _, mut peer, _) = fixture()?;
    let mut info = battle.monsters[0].info.clone();
    let mut player = actor(&pvf, 11, [600, 180, 0])?;
    for index in [
        263, 270, 271, 272, 273, 260, 261, 262, 264, 265, 266, 55008, 55024, 60102, 61433,
        61434, 50009, 50010, 50011, 50012, 56414, 56415, 56416, 56417,
    ] {
        info.monster_index = index;
        info.monster_level = 29;
        info.is_box_monster = 1;
        info.monster_unique_id += 1;
        battle
            .release_box_monster(&pvf, &room, info.clone(), [300, 180, 0], 0)
            .with_context(|| format!("monster {index}"))?;
    }
    battle.install_control(11, None, 0);
    // 半血、同队数量与席位比较，槽 4 的概率和槽 0 分属不同派生类。
    for (i, slot) in [(2, 0), (5, 4)] {
        let m = &mut battle.monsters[i];
        let chance = m.data.attack_kinds[slot].parameters[0];
        assert!(m.apply_condition([2, 1]));
        assert_eq!(m.condition_chance(slot, chance), chance);
        // 只改变同伴数量，生命列为 -2，不满足 831B70 的 (2,0)。
        assert!(m.apply_condition([2, 0]));
        assert_eq!(m.condition_chance(slot, chance), chance);
        assert!(m.apply_condition([2, 1]));
        assert!(m.apply_condition([0, 2]));
        assert!(!m.apply_condition([0, 2]));
        assert_eq!(m.condition_chance(slot, chance), chance * 3.);
        assert_eq!(m.condition_chance(1, 0.), m.data.attack_kinds[1].parameters[0]);
        assert!(m.apply_condition([2, 1]));
        assert_eq!(m.condition_chance(slot, chance), chance);
    }
    let id = battle.monsters[2].identity();
    let max = battle.monsters[2].max_hp();
    battle.monsters[2].hp = max / 10;
    let m = &mut battle.monsters[1];
    let repair = Ritual::Repair(id);
    m.switch(State::Ritual(repair), 7000)?;
    let p = m.state_packet();
    assert_eq!(m.ritual(p.state, &p.arguments), Some(repair));
    assert!(m.ritual(p.state, &[-1, 1]).is_none());
    // 05 已到但尚未推进下一帧时交接，恢复时间应从入态时算，接管后只交付剩余部分。
    peer.monsters = battle.monsters[1..=2]
        .iter()
        .map(|source| {
            Monster::spawn(
                source.data.clone(),
                source.info.clone(),
                [300, 180, 0],
                true,
                7000,
            )
        })
        .collect::<Result<_>>()?;
    peer.install_control(22, Some(group.clone()), 7000);
    for v in &mut peer.monsters {
        v.set_master(Some(11), 7000);
    }
    assert!(peer.receive_object(11, ObjectMessage::State(p), &room.collision)?);
    assert_eq!(peer.monsters[1].sync.delayed.len(), 1);
    peer.monsters[1].advance_resources(9500, false)?;
    let partial = max / 10 + (max as f32 * 0.3) as i32 / 2;
    assert!(peer.receive_object(
        11,
        ObjectMessage::Hp(HpPacket {
            identity: id,
            requested: partial,
            decrease: max - partial
        }),
        &room.collision
    )?);
    assert!(peer.receive_object(
        11,
        ObjectMessage::SetMaster {
            object: id,
            actor: 22
        },
        &room.collision
    )?);
    peer.monsters[1].advance_resources(12000, true)?;
    assert_eq!(peer.monsters[1].hp, max / 10 + (max as f32 * 0.3) as i32);
    battle.resolve_zealots(&pvf, &room.collision, &mut player, 7000)?;
    let m = &mut battle.monsters[2];
    m.advance_resources(9500, true)?;
    assert!(m.hp > max / 10 && m.hp < max * 4 / 10);
    m.advance_resources(12000, true)?;
    assert_eq!(m.hp, max / 10 + (max as f32 * 0.3) as i32);
    for r in [
        Ritual::Barrier(battle.monsters[1].identity()),
        Ritual::Berserk(battle.monsters[6].identity()),
        Ritual::Summon,
    ] {
        let m = &mut battle.monsters[if matches!(r, Ritual::Berserk(_)) {
            8
        } else {
            7
        }];
        m.switch(State::Ritual(r), 12000)?;
        let msg = m.state_packet();
        assert_eq!(m.ritual(msg.state, &msg.arguments), Some(r));
        m.switch(State::Waiting, 13000)?;
        battle.resolve_zealots(&pvf, &room.collision, &mut player, 13000)?;
    }
    assert_eq!(battle.monsters[1].native.barrier, 5);
    assert!(battle.monsters[6].native.berserk);
    battle.resolve_act_summons(&pvf,&room.collision,&mut player,13000)?;
    let end=13000+battle.monster_circles()[0].layers[0].1.clip.duration_ms();
    battle.resolve_act_summons(&pvf,&room.collision,&mut player,end)?;
    assert_eq!(battle.monsters.last().unwrap().info.monster_index, 602);
    // 本档 272 的 Fire.ani 只有九帧，不能伪造第十一帧。单独检验其 PTL 的真实落地消费者。
    let fire = &battle.monsters[4].data.skills[0];
    assert_eq!(fire.motion.clip.frames.len(), 9);
    let t = &fire.throws[0];
    let mut world = ObjectWorld::default();
    t.object
        .fire(&mut world, 0, [300, 180, 50], true, t.life, [0; 2])?;
    world.advance_on_map(700, [0; 3], true, Some(&room.collision))?;
    assert!(
        world
            .instances
            .iter()
            .any(|o| o.definition.index == 30046 && o.level == 5)
    );
    // 831650、8320B0、832A19 由真实 ANI 越过发声帧。维修以外的各类载具也走过帧。
    for (n, slot) in [(3, 0), (4, 2)] {
        let mut m = Monster::spawn(
            battle.monsters[n].data.clone(),
            battle.monsters[n].info.clone(),
            [300, 180, 0],
            true,
            0,
        )?;
        let attack = m
            .data
            .attack_slot(slot)
            .context("missing ram or flame slot")?;
        m.switch(State::Attack(attack), 0)?;
        let old = std::mem::replace(&mut battle.monsters, vec![m]);
        battle.install_control(11, None, 0);
        let deadline = battle.monsters[0].animation.clip.duration_ms() * 4;
        for now in (0..=deadline).step_by(16) {
            battle.update(&mut player, &room.collision, now, &[])?;
            if battle.monsters[0].native.fired {
                break;
            }
        }
        let m = &mut battle.monsters[0];
        ensure!(
            m.native.fired,
            "missing firing frame {slot} on {}",
            m.info.monster_index
        );
        assert_eq!(m.native.flame.is_some(), n == 4);
        m.switch(State::Waiting, deadline)?;
        assert!(m.native.flame.is_none());
        battle.monsters = old;
    }
    for index in [15, 16, 40] {
        assert!(vehicle::Effects::load(&pvf, 270, Some(index))?.is_some());
    }
    for (n, slot, index) in [
        (1, 1, 30014),
        (17, 1, 30041),
        (20, 2, 30042),
        (2, 0, 30034),
        (2, 1, 30034),
        (5, 3, 30036),
        (5, 4, 30036),
    ] {
        let mut m = Monster::spawn(
            battle.monsters[n].data.clone(),
            battle.monsters[n].info.clone(),
            [300, 180, 0],
            true,
            0,
        )?;
        let attack = m
            .data
            .attack_slot(slot)
            .with_context(|| format!("missing {n} {slot}"))?;
        m.switch(State::Attack(attack), 0)?;
        peer.monsters = vec![Monster::spawn(
            m.data.clone(),
            m.info.clone(),
            [300, 180, 0],
            true,
            0,
        )?];
        peer.install_control(22, Some(group.clone()), 0);
        peer.monsters[0].set_master(Some(11), 0);
        peer.monsters[0].receive(&room.collision, ObjectMessage::State(m.state_packet()))?;
        let old = std::mem::replace(&mut battle.monsters, vec![m]);
        battle.install_control(11, Some(group.clone()), 0);
        battle.monsters[0].set_master(Some(11), 0);
        battle.summons.created.clear();
        let deadline = battle.monsters[0].animation.clip.duration_ms() * 4;
        for t in (0..=deadline).step_by(16) {
            battle.update(&mut player, &room.collision, t, &[&other])?;
            let m = &mut battle.monsters[0];
            if let Some(o) = m
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == index)
            {
                if n == 5 {
                    assert_eq!(o.laser_segments().count(), o.level as usize);
                    assert_eq!(battle.summons.created.len(), 2);
                    for msg in &battle.summons.created {
                        let mut p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                        p.parameter += 1;
                        assert!(!peer.receive_laser(11, &p, &room.collision, t)?);
                        p.parameter -= 1;
                        assert!(peer.receive_laser(11, &p, &room.collision, t)?);
                        assert!(!peer.receive_laser(11, &p, &room.collision, t)?);
                    }
                } else {
                    let msg = battle
                        .summons
                        .created
                        .first()
                        .context("missing native throw")?;
                    let mut p =
                        PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                    assert!(!peer.receive_native_throw(22, &p, &room.collision, t)?);
                    p.motion.right = !p.motion.right;
                    assert!(!peer.receive_native_throw(11, &p, &room.collision, t)?);
                    p.motion.right = !p.motion.right;
                    assert!(peer.receive_native_throw(11, &p, &room.collision, t)?);
                    assert!(!peer.receive_native_throw(11, &p, &room.collision, t)?);
                }
                if index == 30034 && slot == 0 {
                    battle.update(&mut player, &room.collision, t + 700, &[&other])?;
                    let msg = battle.summons.created.last().context("missing impact")?;
                    let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                    assert_eq!(peer.receive_impact(22, &p, t + 700)?, Some(false));
                    assert_eq!(peer.receive_impact(11, &p, t + 700)?, Some(true));
                    assert_eq!(peer.receive_impact(11, &p, t + 700)?, None);
                    assert!(
                        battle.monsters[0]
                            .objects
                            .instances
                            .iter()
                            .any(|v| v.definition.index == 30035)
                    );
                }
                break;
            }
            ensure!(
                t + 16 <= deadline,
                "missing projectile {index} slot {slot} deadline {deadline} state {:?} frame {:?}",
                m.state,
                m.animation.frame
            );
        }
        battle.monsters = old;
    }
    // CNPope 使用真实预警 ANI，标记和雷分别以普通和带比例的 15 传送。
    let source = &battle.monsters[8];
    let mut m = Monster::spawn(
        source.data.clone(),
        source.info.clone(),
        [300, 180, 0],
        true,
        0,
    )?;
    peer.monsters = vec![Monster::spawn(
        source.data.clone(),
        source.info.clone(),
        [300, 180, 0],
        true,
        0,
    )?];
    peer.monsters[0].set_master(Some(11), 0);
    m.switch(
        State::Attack(m.data.attack_slot(0).context("pope attack")?),
        0,
    )?;
    peer.monsters[0].receive(&room.collision, ObjectMessage::State(m.state_packet()))?;
    m.native.thunder = Some([320, 180]);
    let old = std::mem::replace(&mut battle.monsters, vec![m]);
    battle.monsters[0].set_master(Some(11), 0);
    battle.summons.created.clear();
    battle.resolve_zealots(&pvf, &room.collision, &mut player, 0)?;
    let p = StationaryObjectPacket::<24>::decode_body(&battle.summons.created[0].body)?;
    assert!(peer.receive_monster_warning(&pvf, 11, &p, &room.collision, 0)?);
    assert!(!peer.receive_monster_warning(&pvf, 11, &p, &room.collision, 0)?);
    let end = battle.monsters[0].objects.instances[0]
        .animation
        .as_ref()
        .unwrap()
        .clip
        .duration_ms()
        + 1;
    battle.update(&mut player, &room.collision, end, &[&other])?;
    let packet =
        dnf_protocol::peer::WarningChild::decode(&battle.summons.created.last().unwrap().body)?;
    assert!(peer.receive_monster_warning_child(11, &packet, end)?);
    assert!(!peer.receive_monster_warning_child(11, &packet, end)?);
    assert!(
        peer.monsters[0]
            .objects
            .instances
            .iter()
            .any(|o| o.definition.index == 30073 && o.level == 3)
    );
    battle.monsters = old;
    // 835830 低血开放原槽 3。两个实例使用同一份 05 和实际 15，远端不重新抽取落点。
    let dark = battle
        .monsters
        .iter()
        .find(|m| m.info.monster_index == 50012)
        .unwrap();
    let spawn = || Monster::spawn(dark.data.clone(), dark.info.clone(), [300, 180, 0], true, 0);
    let mut caster = spawn()?;
    peer.monsters = vec![spawn()?];
    peer.install_control(22, Some(group), 0);
    let attack = caster.data.attack_slot(3).context("dark attack")?;
    assert!(matches!(
        caster.attack_timers[attack],
        AttackTimer::Disabled
    ));
    caster.hp = caster.max_hp() / 2;
    let old = std::mem::replace(&mut battle.monsters, vec![caster]);
    battle.install_control(11, None, 0);
    battle.condition_clock = 0;
    battle.update_conditions(1000);
    let caster = &mut battle.monsters[0];
    assert!(matches!(caster.attack_timers[attack], AttackTimer::Ready));
    caster.switch(State::Ritual(Ritual::TombStoneRain), 1000)?;
    let cast = caster.state_packet();
    assert_eq!((cast.state, cast.arguments.as_slice()), (10, &[3][..]));
    assert!(peer.receive_object(11, ObjectMessage::State(cast), &room.collision)?);
    let end = 1001 + caster.animation.clip.duration_ms();
    battle.summons.created.clear();
    battle.update(&mut player, &room.collision, end, &[&other])?;
    let rain = StationaryObjectPacket::<0>::decode_body(&battle.summons.created[0].body)?;
    assert_eq!(rain.index, 20014);
    assert!(!peer.receive_tombstone(22, &rain, end)?);
    assert!(peer.receive_tombstone(11, &rain, end)?);
    assert!(!peer.receive_tombstone(11, &rain, end)?);
    let mut count = 0;
    for t in (0..=3000).step_by(125) {
        battle.summons.created.clear();
        battle.update(&mut player, &room.collision, end + t, &[&other])?;
        for raw in &battle.summons.created {
            // 雨区持续时传教士能再次投出飞刀。按 15h 公共包头分流后再检查墓碑。
            let header = dnf_protocol::peer::PassiveObjectHeader::decode(&raw.body)?;
            if header.index != 20015 {
                continue;
            }
            let mut p = StationaryObjectPacket::<0>::decode_body(&raw.body)?;
            let position = p.position;
            p.position[0] = i16::MAX;
            assert!(!peer.receive_tombstone(11, &p, end + t)?);
            p.position = position;
            assert!(peer.receive_tombstone(11, &p, end + t)?);
            assert!(!peer.receive_tombstone(11, &p, end + t)?);
            let o = peer.monsters[0].objects.instances.last().unwrap();
            let a = o.attack.as_ref().unwrap();
            assert_eq!(a.damage, 1375.);
            let curse = &a.active_status[0];
            assert_eq!(
                (curse.level, curse.duration, curse.parameters.as_slice()),
                (54, 10000, &[55; 4][..])
            );
            assert_eq!(curse.probability, 193. * 0.1_f32);
            count += 1;
        }
    }
    assert!((1..=25).contains(&count));
    assert!(battle.monsters[0].native.shower.is_none());
    battle.monsters = old;
    battle.install_control(11, None, 14000);
    let before = battle.monsters.len();
    let m = &mut battle.monsters[6];
    m.switch(State::Ritual(Ritual::Sacrifice), 14000)?;
    m.native.sacrifice = true;
    battle.resolve_zealots(&pvf, &room.collision, &mut player, 15000)?;
    assert_eq!(battle.monsters[6].hp, 0);
    assert_eq!(battle.monsters[6].state_packet().arguments, [5]);
    assert_eq!(battle.monsters.len(), before);
    battle.monsters[6].advance_death(15250,&mut Vec::new());
    battle.resolve_zealots(&pvf, &room.collision, &mut player, 15250)?;
    assert!((2..=3).contains(&(battle.monsters.len() - before)));
    assert!(
        battle.monsters[before..]
            .iter()
            .all(|m| matches!(m.info.monster_index, 250 | 252))
    );
    Ok(())
}

/// 主控破桶，副本只按状态一登记待创建项，随后由角色域 15 创建且不能重放。
#[test]
fn breakable_trap_peer() -> Result<()> {
    use crate::{particle_scene::ParticleScene, passive_object::ObjectDefinition};
    use dnf_protocol::peer::{
        MAP_OBJECT_NETWORK, SET_STATE, SetStatePacket, StationaryObjectPacket,
    };
    let (pvf, room, mut battle, party) = fixture()?;
    battle.install_control(11, Some(party), 0);
    let mut host = ObjectWorld::default();
    let mut peer = ObjectWorld::default();
    let mut actor = ObjectWorld::default();
    let mut remote = ObjectWorld::default();
    actor.install_scene([0x111, 11], false, Arc::from([]));
    remote.install_scene([0x111, 11], true, Arc::from([]));
    let point = [180, 60, 0];
    for (world, other) in [(&mut host, false), (&mut peer, true)] {
        world.install_map_control(Arc::from([]), other);
        world.create_stationary(
            ObjectDefinition::load(&pvf, 221)?.into(),
            point,
            true,
            0,
            0,
            (MAP_OBJECT_NETWORK, Some(9)),
        )?;
        world.instances[0].bind_trap(&pvf, 2000, 1)?;
    }
    host.instances[0].damage(1, true, 1)?;
    let msg = host
        .take_messages()
        .into_iter()
        .find(|p| p.opcode == SET_STATE)
        .unwrap();
    peer.receive_object_state(&SetStatePacket::decode_body(&msg.body)?, 1)?;
    assert_eq!(host.take_map_releases(), peer.take_map_releases());
    host.route_map_children(0, &mut actor);
    peer.route_map_children(0, &mut remote);
    ParticleScene::default().advance(&pvf, &mut actor, 1)?;
    let messages = actor.take_messages();
    assert_eq!(messages.len(), 1);
    let p = StationaryObjectPacket::<0>::decode_body(&messages[0].body)?;
    assert_eq!(p.owner, Some([MAP_OBJECT_NETWORK, 9]));
    assert!(remote.awaits_child(&p));
    assert!(remote.receive_child(&pvf, &p, 1)?);
    assert!(!remote.receive_child(&pvf, &p, 1)?);
    assert_eq!(remote.instances[0].definition.index, 2000);
    let mut hidden = battle.monsters[0].info.clone();
    hidden.monster_unique_id += 1;
    hidden.monster_index = 10;
    hidden.monster_level = 2;
    hidden.is_box_monster = 1;
    hidden.box_index = 2;
    let count = battle.monsters.len();
    battle.release_box_monster(&pvf, &room, hidden.clone(), point, 1)?;
    assert_eq!(battle.monsters.len(), count + 1);
    assert!(
        battle
            .release_box_monster(&pvf, &room, hidden, point, 1)
            .is_err()
    );
    Ok(())
}

/// 对照桶、宝箱、树和长椅的真实耐久，检查一次性释放和末帧动画。
#[test]
fn breakable_durability() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    use dnf_protocol::peer::MAP_OBJECT_NETWORK;
    let (pvf, _, _, _) = fixture()?;
    for (index, max) in [(221, 1), (222, 1), (223, 1), (770, 500)] {
        let mut map = ObjectWorld::default();
        map.create_stationary(
            ObjectDefinition::load(&pvf, index)?.into(),
            [180, 60, 0],
            true,
            0,
            0,
            (MAP_OBJECT_NETWORK, Some(9)),
        )?;
        assert_eq!(map.instances[0].hp, Some(max));
        if max > 1 {
            map.instances[0].damage(max - 1, true, 0)?;
            assert_eq!(map.instances[0].hp, Some(1));
            assert!(map.take_map_releases().is_empty());
        }
        map.instances[0].damage(10, true, 1)?;
        assert_eq!(map.take_map_releases(), vec![[MAP_OBJECT_NETWORK, 9]]);
        assert_eq!(map.instances[0].dead, index != 223);
        map.instances[0].damage(10, true, 2)?;
        assert!(map.take_map_releases().is_empty());
        assert_eq!(map.map_animations.len(), usize::from(index == 222));
    }
    Ok(())
}

/// 真实 CNZealot 从原 MOB 装载，钟声不能使洛兰的非信徒移动或刷新五秒锁定。
#[test]
fn breakable_zealot() -> Result<()> {
    let (pvf, room, mut battle, _) = fixture()?;
    let mut info = battle.monsters[0].info.clone();
    info.monster_index = 260;
    info.monster_level = 29;
    info.monster_unique_id += 1;
    info.is_box_monster = 1;
    battle.release_box_monster(&pvf, &room, info, [300, 180, 0], 0)?;
    let i = battle.monsters.len() - 1;
    battle.ring_bell(0, [400, 185, 0], 0);
    assert!(battle.monsters[i].bell.is_none());
    battle.ring_bell(100, [400, 185, 0], 1);
    assert!(battle.monsters[0].bell.is_none());
    assert_eq!(battle.monsters[i].bell_destination(1), Some([400, 180, 0]));
    battle.ring_bell(100, [500, 200, 0], 2000);
    assert_eq!(
        battle.monsters[i].bell_destination(5000),
        Some([500, 200, 0])
    );
    assert_eq!(battle.monsters[i].bell_destination(5001), None);
    let (_, _, mut peer, party) = fixture()?;
    battle.install_control(11, Some(party), 0);
    peer.install_control(22, Some(party), 0);
    peer.release_box_monster(
        &pvf,
        &room,
        battle.monsters[i].info.clone(),
        [300, 180, 0],
        0,
    )?;
    let mut local = actor(&pvf, 11, [180, 60, 0])?;
    let mut remote = actor(&pvf, 22, [170, 60, 0])?;
    let map = &room.collision;
    battle.ring_bell(100, [400, 185, 0], 5002);
    for now in (5002..5300).step_by(16) {
        battle.update(&mut local, map, now, &[&remote])?;
        peer.update(&mut remote, map, now, &[&local])?;
        let mut out = vec![];
        battle.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            if matches!(msg.opcode, MOTION | SET_STATE | SET_HP) {
                let packet =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                        .unwrap();
                assert!(peer.receive_object(11, packet, map)?);
            }
        }
    }
    for m in [&battle.monsters[i], &peer.monsters[i]] {
        assert!(m.position()[0] > 300, "{:?}", m.position());
        assert_eq!(m.position()[1], 180);
    }
    Ok(())
}

/// 真实 MAP 模板配以固定大小的当前帧框，比较友军门、贯穿、目标控制权与七项状态。
#[test]
fn map_passive_hit() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    use dnf_protocol::peer::{MAP_OBJECT_NETWORK, SET_STATE, SetStatePacket};
    let (pvf, _, mut battle, party) = fixture()?;
    battle.install_control(11, Some(party), 0);
    let point = [180, 60, 0];
    let mut player = actor(&pvf, 11, point)?;
    player.runtime.controlling = true;
    player.runtime.attack_enabled = false;
    let mut map = ObjectWorld::default();
    let mut target = ObjectDefinition::load(&pvf, 5000)?;
    target.document.hp_max = Some(10000);
    target.document.hp_destroy = false;
    target.document.allow_friend_hit = false;
    target.document.piercing_tolerance = Some(100);
    map.create_stationary(target.into(), point, true, 0, 0, (MAP_OBJECT_NETWORK, Some(9)))?;
    let victim = &mut map.instances[0];
    victim.team = Some(0);
    let frame = victim.animation.as_mut().unwrap();
    Arc::make_mut(&mut frame.clip).frames[frame.frame.unwrap()].damage_boxes = vec![[0,0,0,20,20,20]];
    player.objects.install_scene([0x111,11],false,Arc::from([]));
    player.objects.create_stationary(ObjectDefinition::load(&pvf, 5000)?.into(),point,true,0,0,(0xf000, Some(17)))?;
    let shot = &mut player.objects.instances[0];
    shot.team = Some(0);
    shot.piercing_power = Some(100);
    let mut atk = AttackInfo::from_script(b"[damage] 50")?;
    atk.attack_friend = false;
    atk.attack_enemy = true;
    shot.attack = Some(atk);
    let frame = shot.animation.as_mut().unwrap();
    Arc::make_mut(&mut frame.clip).frames[frame.frame.unwrap()].attack_boxes = vec![[0,0,0,20,20,20]];
    let mut hits=vec![];
    battle.attack_map_objects(&mut player,&mut map,&mut hits)?;
    assert!(hits.is_empty());
    Arc::get_mut(&mut map.instances[0].definition).unwrap().document.allow_friend_hit=true;
    battle.attack_map_objects(&mut player,&mut map,&mut hits)?;
    assert_eq!(hits.len(),1);
    assert_eq!(hits[0].target,[MAP_OBJECT_NETWORK,9]);
    assert!(player.objects.instances[0].dead);
    let hp=map.instances[0].hp.unwrap();
    assert!(hp<10000);
    let msg=map.take_messages().into_iter().find(|p|p.opcode==SET_STATE).unwrap();
    let state=SetStatePacket::decode_body(&msg.body)?;
    assert_eq!((state.state,state.arguments.len(),state.arguments[1]),(1,7,hp));
    assert_eq!(&state.arguments[5..],&[0x111,11]);
    Ok(())
}

/// 从 ATK 正文经安装、普通目标和控制端资源请求，验证同帧与跨帧交付。
#[test]
fn atk_hit_consumption() -> Result<()> {
    let (pvf, _, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let mut player = actor(&pvf, 11, [180, 60, 0])?;
    player.runtime.controlling = true;
    player.skill_environment.controlling = true;
    player.skill_environment.network_identity = player.runtime.network_identity;
    let m = &mut battle.monsters[0];
    let burn = AttackInfo::from_script(b"[hit info] `[burn]` `[no blood]` 0 1 [damage reaction] `[none]`")?;
    let mana = AttackInfo::from_script(b"[hit info] `[mana burn]` `[blood]` 0 1")?;
    let except = AttackInfo::from_script(b"[damage reaction] `[damage except human]`")?;
    assert!(!except.reacts_to_hit(true) && except.reacts_to_hit(false));
    let r = &mut player.runtime;
    let before = (r.hp.value, player.usage.mp.value, m.hp);
    r.apply_hit_damage(&burn, 11)?;
    r.apply_hit_damage(&mana, 7)?;
    m.apply_damage(11, Some(11), &burn, facing(true), 0, 0)?;
    assert_eq!((r.hp.value, player.usage.mp.value, m.hp), before);
    for (now, hp, mp) in [(500, 5, 3), (500, 5, 3), (999, 10, 6), (1100, 11, 7), (2000, 11, 7)] {
        r.resources.now_ms = now;
        r.advance_hit_damage(&mut player.usage.mp, &mut player.skill_environment)?;
        m.advance_equipment(now, true)?;
        assert_eq!((r.hp.value, player.usage.mp.value, m.hp), (before.0 - hp, before.1 - mp, before.2 - hp));
    }
    assert!(r.damage.delayed.is_empty() && m.sync.delayed.is_empty());
    let attack = AttackInfo::from_script(b"[stuck] 100 [attack type] `[magic]` [stuck prob increase] 1 [damage] 50")?;
    let id = r.network_identity.unwrap();
    let rate = m.stuck_chance(&attack, facing(m.right), 1, id, true, 0., 2000);
    assert_eq!(rate, 105.);
    let stuck = StuckAttackValues::roll(rate, || 9999);
    let packet = crate::global::network::SendHitObjectPacket(
        &mut player,
        id,
        m.identity(),
        CollisionBox {
            origin: [0.; 3],
            size: [1.; 3],
        },
        stuck,
    );
    assert!(packet.stuck);
    let effects = battle.effects.len();
    player.runtime.resources.install_attack(Some(&attack));
    let hp = m.hp;
    assert!(m.receive_attack(&mut player, &packet, true, &battle.rules, &mut battle.effects, None)?);
    assert!(!m.receive_attack(&mut player, &packet, true, &battle.rules, &mut battle.effects, None)?);
    assert_eq!(battle.effects.len(), effects + 1);
    assert!(battle.effects[effects].is_stuck());
    // 反向由怪物攻击角色，走真实防御查询和落空回调。
    let player_hp = player.runtime.hp.value;
    let hit = Contact {
        bounds: CollisionBox::from_bounds([180, 60, 0, 5, 3, 21]),
        direction: facing(true),
        facing: facing(true),
        custom: None,
    };
    assert!(Monster::strike(
        (&m.data, MONSTER, m.attack_stuck_penalty()), &m.data.attacker, m.identity(), m.position(), &mut vec![],
        &mut player, &battle.rules, &attack, 1, hit, &mut battle.effects,
    )?.0);
    assert_eq!(player.runtime.hp.value, player_hp);
    assert_eq!(battle.effects.len(), effects + 2);
    assert!(battle.effects[effects + 1].is_stuck());
    assert_eq!(m.hit_labels().ages(2000), [None; 3]);
    assert_eq!(player.runtime.damage.labels.ages(2000), [None; 3]);
    assert_eq!(m.hp, hp);
    assert!(m.take_damage_reports().is_empty());
    Ok(())
}

/// 洛兰双方互击，从 13 与怪物本体结算取受击前快照，不能因受击转身、倒地或重放改变。
#[test]
fn hit_labels_both_sides() -> Result<()> {
    use crate::character::state::CharacterState;
    let (pvf, _, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let mut player = actor(&pvf, 11, [180, 60, 0])?;
    let owner = [0x111, 11];
    player.runtime.controlling = true;
    let m = &mut battle.monsters[0];
    let attack = AttackInfo {
        attack_enemy: true, absolute_damage: 1, stuck: -100., hit_direction: 2,
        ..Default::default()
    };
    let bounds = CollisionBox::from_bounds([180, 60, 0, 5, 3, 21]);
    player.runtime.resources.install_attack(Some(&attack));
    player.runtime.resources.facing = facing(true);
    m.right = false;
    m.switch(State::Attack(0), 0)?;
    let packet = crate::global::network::SendHitObjectPacketWithNoStuck(
        &mut player,
        owner,
        m.identity(),
        bounds,
    );
    assert!(m.receive_attack(
        &mut player,
        &packet,
        true,
        &battle.rules,
        &mut battle.effects,
        None
    )?);
    assert_eq!(m.hit_labels().ages(100), [Some(100), Some(100), None]);
    assert_eq!(player.runtime.damage.labels.ages(100), [None; 3]);
    player.runtime.resources.now_ms = 100;
    assert!(!m.receive_attack(&mut player, &packet, true, &battle.rules, &mut battle.effects, None)?);
    assert_eq!(m.hit_labels().ages(100), [Some(100), Some(100), None]);
    player.runtime.action.state = CharacterState::NormalAttack;
    let contact = Contact {
        bounds, direction: player.runtime.resources.facing.opposite(),
        facing: player.runtime.resources.facing, custom: None,
    };
    let (stuck, _) = Monster::strike(
        (&m.data, MONSTER, m.attack_stuck_penalty()), &m.data.attacker, m.identity(), m.position(), &mut vec![],
        &mut player, &battle.rules, &attack, 1, contact, &mut battle.effects,
    )?;
    assert!(!stuck);
    assert_eq!(player.runtime.damage.labels.ages(200), [Some(100), Some(100), None]);
    assert_eq!(m.hit_labels().ages(900), [None; 3]);
    assert_eq!(battle.score.combo_counts(), [0, 0]);
    let r = &mut player.runtime;
    r.apply_hit_damage(&attack, r.attributes.integer("[hp max]")? + 1)?;
    assert_eq!(r.damage.labels.ages(100)[2], Some(0));
    r.leave_room_objects(101)?;
    assert_eq!(r.damage.labels.ages(101), [None; 3]);
    Ok(())
}

/// 队员和 APC 的角色接收端即使没有扣血权，仍能区分正面、背后和动作反击。
#[test]
fn hit_labels_character() -> Result<()> {
    use crate::character::state::CharacterState;
    use crate::combat::character_hit::receive_party_hit;
    let (pvf, _, battle, _) = fixture()?;
    let mut source = actor(&pvf, 11, [180, 60, 0])?;
    let mut target = actor(&pvf, 22, [190, 60, 0])?;
    let hp = target.runtime.hp.value;
    target.runtime.controlling = false;
    source.runtime.resources.facing = facing(true);
    source.runtime.resources.install_attack(Some(&AttackInfo {
        absolute_damage: 1, hit_direction: 2, ..Default::default()
    }));
    for (now, back, counter, stuck, ages) in [
        (0, false, false, false, [None, None, None]),
        (10, true, false, false, [None, Some(0), None]),
        (20, false, true, false, [Some(0), Some(10), None]),
        (30, true, true, true, [Some(10), Some(20), None]),
        (40, true, true, false, [Some(0), Some(0), None]),
    ] {
        target.runtime.resources.now_ms = now;
        target.runtime.resources.facing = facing(!back);
        target.runtime.action.state = if counter {
            CharacterState::NormalAttack
        } else {
            CharacterState::Standing
        };
        let packet = crate::global::network::SendHitObjectPacket(
            &mut source, [0x111, 11], [0x111, 22],
            CollisionBox::from_bounds([190, 60, 0, 5, 3, 21]), stuck,
        );
        let result = receive_party_hit(&packet, &mut source, &mut target, &battle.rules, None)?;
        assert!(result.received && result.report.is_none());
        assert_eq!(target.runtime.damage.labels.ages(now), ages);
        assert_eq!(target.runtime.hp.value, hp);
    }
    Ok(())
}

/// 远端的 13 能产生两种方向和动作提示，14 只补过量击杀，不能续期或重复加分。
#[test]
fn hit_labels_remote() -> Result<()> {
    let (pvf, room, mut battle, group) = fixture()?;
    battle.install_control(22, Some(group), 0);
    let mut source = actor(&pvf, 11, [180, 60, 0])?;
    source.runtime.resources.facing = facing(true);
    source.runtime.resources.install_attack(Some(&AttackInfo {
        absolute_damage: 1, hit_direction: 2, ..Default::default()
    }));
    let m = &mut battle.monsters[0];
    m.right = false;
    m.switch(State::Attack(0), 0)?;
    let target = m.identity();
    let hp = m.hp;
    let p = crate::global::network::SendHitObjectPacket(
        &mut source,
        [0x111, 11],
        target,
        CollisionBox::from_bounds([180, 60, 0, 5, 3, 21]),
        false,
    );
    assert!(battle.receive_hit(&mut source, HitPacket::decode_body(&p.encode_body())?)?);
    assert_eq!(battle.monsters[0].hp, hp);
    assert_eq!(battle.monsters[0].hit_labels().ages(50), [Some(50), Some(50), None]);
    let mut report = HpDamagePacket {
        attacker: p.attacker, target, contact_x_bits: p.contact_x_bits, contact_remaining: p.contact_remaining,
        damage: hp + 1, applied: hp, hp: 0, critical: false, additional: 0, response: 0,
    };
    assert!(!battle.receive_monster_damage(22, report, &room.collision, std::iter::empty(), 50)?);
    assert_eq!(battle.monsters[0].hit_labels().ages(50)[2], None);
    assert!(battle.receive_monster_damage(11, report, &room.collision, std::iter::empty(), 50)?);
    assert_eq!(battle.monsters[0].hit_labels().ages(80), [Some(80), Some(80), Some(30)]);
    report.applied = 0;
    assert!(battle.receive_monster_damage(11, report, &room.collision, std::iter::empty(), 100)?);
    assert_eq!(battle.monsters[0].hit_labels().ages(900), [None, None, Some(850)]);
    assert_eq!(battle.monsters[0].hit_labels().ages(950), [None; 3]);
    assert!(battle.score.pending.is_empty());
    Ok(())
}

/// 主击已经致死，装备拥有者与目标控制者分居两端。追加段只回报一次显示值。
#[test]
fn damage_number_after_lethal_hit() -> Result<()> {
    use crate::character::active_status::StatusAttack;
    let (pvf, room, mut controller, group) = fixture()?;
    let (_, _, mut sender, other_group) = fixture()?;
    controller.install_control(11, Some(group), 0);
    sender.install_control(22, Some(other_group), 0);
    let mut local = actor(&pvf, 22, [180, 60, 0])?;
    let mut remote = actor(&pvf, 22, [180, 60, 0])?;
    local.runtime.controlling = true;
    let owner = local.runtime.network_identity;
    let target = &mut controller.monsters[0];
    target.apply_damage(target.hp, Some(22), &AttackInfo::default(), facing(true), 0, 0)?;
    assert_eq!(target.killer.take(), Some(22));
    let id = target.identity();
    let before = sender.monsters[0].hp;
    assert!(sender.receive_object(11, ObjectMessage::Hp(HpPacket {
        identity: id, requested: 0, decrease: before,
    }), &room.collision)?);
    let p = sender.monsters[0].immediate_packet(StatusAttack::ABSOLUTE, before, owner);
    let (wire, hit) = sender.immediate_hit(&pvf, &mut local, p.clone(), None, None)?.unwrap();
    assert!(!hit.stuck && sender.monsters[0].take_damage_reports().is_empty());
    assert_eq!(sender.score.combo_counts(), [1, 0]);
    let wire = StatusObjectPacket::decode_body(&wire.message().body)?;
    let hit = HitPacket::decode_body(&hit.encode_body())?;
    controller.immediate_hit(&pvf, &mut remote, wire, Some(hit), None)?.unwrap();
    assert_eq!(controller.score.combo_counts(), [0, 0]);
    let m = &mut controller.monsters[0];
    let reports = m.take_damage_reports();
    assert_eq!(reports.len(), 1);
    let report = HpDamagePacket::decode_body(&reports[0].message().body)?;
    assert!(report.damage > 0);
    assert_eq!((report.hp, report.applied, report.additional), (0, 0, 0));
    assert_eq!((m.hp, m.killer, m.overkill, m.state), (0, None, None, State::Down));
    // 可靠队列跨帧拆开时，远端应先取得动作再收到零 HP，追加段不能丢失或重复。
    let mut packets = Vec::new();
    let lethal = HpDamagePacket { applied: before, ..report };
    m.publish_damage_report(lethal, &mut packets);
    m.publish_damage_report(report, &mut packets);
    m.collect([0x111, 11], [0; 2], 0, &mut packets)?;
    assert_eq!(packets.iter().map(|p| p.opcode).collect::<Vec<_>>(),
        [MOTION, SET_STATE, HP_DAMAGE, HP_DAMAGE, SET_HP]);
    assert_eq!(HpDamagePacket::decode_body(&packets[2].body)?, lethal);
    assert_eq!(HpDamagePacket::decode_body(&packets[3].body)?, report);
    packets.clear();
    m.collect([0x111, 11], [0; 2], 1, &mut packets)?;
    assert!(packets.is_empty());
    assert!(controller.effects.is_empty() && controller.equipment_hits.is_empty());
    assert!(local.objects.instances.is_empty() && remote.objects.instances.is_empty());
    assert!(!sender.receive_damage(22, report, &room.collision)?);
    assert!(sender.receive_damage(11, report, &room.collision)?);
    assert_eq!(sender.monsters[0].sync.pending_death, Some(before));
    let mut other = p.clone();
    other.index = StatusAttack::LIGHTNING;
    assert!(sender.immediate_hit(&pvf, &mut local, other, None, None)?.is_none());
    sender.monsters[0].confirm_death()?;
    assert!(sender.immediate_hit(&pvf, &mut local, p, None, None)?.is_none());
    Ok(())
}

/// 逐一用实际 OBJ 和 ATK 验证来源。此处直接进入 13 接收层，创建包另有归属校验。
#[test]
fn score_immediate_sources() -> Result<()> {
    use crate::character::active_status::StatusAttack;
    let (pvf, _, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let mut local = actor(&pvf, 11, [180, 60, 0])?;
    local.runtime.controlling = true;
    let mut remote = actor(&pvf, 22, [180, 60, 0])?;
    let owner = local.runtime.network_identity;
    let mut expected = 0;
    for (i, (index, source)) in [
        (StatusAttack::BURN, None),
        (StatusAttack::STONE, None),
        (StatusAttack::LIGHTNING, remote.runtime.network_identity),
        (StatusAttack::LIGHTNING, owner),
        (StatusAttack::STONE, owner),
        (StatusAttack::ABSOLUTE, owner),
    ].into_iter().chain(StatusAttack::THORN.map(|id| (id, owner))).enumerate() {
        let m = &mut battle.monsters[0];
        m.hp = 100000;
        let mut p = m.immediate_packet(index, 5, source);
        p.identity = [dnf_protocol::peer::passive_network(1), i as u16 + 1];
        let [x, y, z, w, d, h] = p.contact.map(f32::from);
        let bounds = CollisionBox {
            origin: [x, y, z],
            size: [w, d, h],
        };
        let hit = crate::global::network::SendHitObjectPacketWithNoStuck(
            &mut remote,
            p.identity,
            p.target,
            bounds,
        );
        battle
            .immediate_hit(&pvf, &mut remote, p, Some(hit), Some(&local))?
            .context("missing immediate contact")?;
        expected += i32::from(source == owner);
        assert_eq!(battle.score.combo_counts()[0], expected, "index {index}");
    }
    Ok(())
}

/// 两个独立来源、跨端生命回写、即时攻击缓存与持续伤害。
#[test]
fn damage_number_battle() -> Result<()> {
    use crate::character::active_status::{ActiveStatus, ActiveStatusSource, StatusAttack};
    let (pvf, room, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let mut player = actor(&pvf, 11, [180, 60, 0])?;
    player.runtime.controlling = true;
    let mut second = actor(&pvf, 22, [180, 60, 0])?;
    let id = battle.monsters[0].identity();
    let before = battle.monsters[0].hp;
    let p = battle.monsters[0].immediate_packet(StatusAttack::ABSOLUTE, 12, Some([0x111, 11]));
    let (object, hit) = battle
        .immediate_hit(&pvf, &mut player, p.clone(), None, None)?
        .unwrap();
    assert!(player.objects.instances.is_empty());
    assert_eq!(battle.immediate_attacks.len(), 1);
    assert_eq!(object.identity, hit.attacker);
    let report = battle.monsters[0].take_damage_reports().pop().unwrap();
    assert_eq!(report.target, id);
    assert_eq!(report.hp, before - report.applied);
    assert!(report.damage > 0);
    let (_, _, mut replica, group) = fixture()?;
    replica.install_control(22, Some(group), 0);
    assert!(!replica.receive_damage(22, report, &room.collision)?);
    assert!(replica.receive_damage(11, report, &room.collision)?);
    assert_eq!(replica.monsters[0].hp, report.hp);
    let mut p = p;
    p.owner = Some([0x111, 22]);
    second.runtime.resources.now_ms = 49;
    battle.immediate_hit(&pvf, &mut second, p, None, None)?.unwrap();
    assert!(battle.monsters[0].take_damage_reports()[0].additional > 0);
    let m = &mut battle.monsters[0];
    let source = ActiveStatusSource::character(&player.runtime)?;
    let slot = crate::attack::AttackActiveStatus {
        status: ActiveStatus::Poison as i32,
        level: 1,
        duration: 2000,
        parameters: vec![16],
        ..Default::default()
    };
    m.equipment_status(&pvf, 11, slot, source, 0, 3)?.unwrap();
    m.advance_equipment(499, true)?;
    assert!(m.statuses.as_ref().unwrap().numbers.is_empty());
    m.advance_equipment(500, true)?;
    assert_eq!(m.statuses.as_ref().unwrap().numbers.len(), 1);
    // 远端追加段与中毒的直接扣血都不属于本人的第二次命中。
    assert_eq!(battle.score.combo_counts(), [1, 0]);
    Ok(())
}

/// 与客户端队伍分派一致，在普通 ObjectMessage 之前解出控制端的 20h，接收端不得回发。
fn relay_monster_target(
    source: &Battle, receiver: &mut Battle, sender: u16, message: &PeerMessage,
    actors: &[&PlayerCharacter], now: i32,
) -> Result<bool> {
    if (message.kind, message.opcode) != (2, MONSTER_TARGET) {
        return Ok(false);
    }
    let packet = MonsterTargetPacket::decode_body(&message.body)?;
    use crate::action::Key;
    // 500E20 只约束报文来源为怪物。目标的类型和双标识均应与发送席这帧的真实选敌一致。
    let owner = source.monsters.iter().find(|m| m.identity() == packet.identity)
        .context("missing source monster")?;
    assert_eq!(owner.master(), Some(sender));
    let selected = owner.control.target.context("missing source target")?;
    let (Key::Character(id) | Key::Monster(id)) = selected else {
        anyhow::bail!("unexpected 20h target {selected:?}");
    };
    assert_eq!(packet.target, id);
    assert!(receiver.receive_monster_target(sender, packet, actors, now));
    let m = receiver.monsters.iter().find(|m| m.identity() == packet.identity).unwrap();
    assert_eq!(m.control.target, Some(selected));
    assert!(m.sync.targets.is_empty());
    Ok(true)
}

/// 控制者可代报队友分数，空席、离队者和本机回送都不能再累计。
#[test]
fn review_score_seats() -> Result<()> {
    let (_, _, mut battle, mut group) = fixture()?;
    group.members[3] = Some(33);
    battle.install_control(22, Some(group), 0);
    let points = |actor| ScorePacket {
        actor,
        category: 3,
        amount: 1,
    };
    assert!(battle.receive_score(11, points(22)));
    assert!(battle.receive_score(11, points(33)));
    assert!(!battle.receive_score(11, points(44)));
    assert!(!battle.receive_score(33, points(22)));
    assert!(!battle.receive_score(22, points(22)));
    group.members[3] = None;
    battle.retain_control(Some(group));
    assert!(!battle.receive_score(11, points(33)));
    assert!(!battle.receive_score(33, points(33)));
    Ok(())
}
