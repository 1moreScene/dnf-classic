//! 冰心少年的两种领主图与独立控制席。
use super::*;
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, SUMMON_MONSTER,
    StationaryObjectPacket, SummonPacket, WarningChild, WarningData,
};

/// 第一次检查在时间严格超过 3000 毫秒时发动，三个普通模板只通过 48024 交付。
#[test]
fn waves() -> Result<()> {
    let (pvf, room, mut b, group) = placement_fixture(5802, 2, 43)?;
    b.install_control(11, Some(group), 0);
    let map = &room.collision;
    let mut local = actor(&pvf, 11, [500, 460, 0])?;
    let mut scene = Default::default();
    b.monsters[0].set_master(Some(11), 0);
    let at = b.monsters[0].position();
    assert!(b.monsters[0].cold_protected());
    assert!(
        b.monsters[0]
            .attack_body()
            .body
            .ends_with("staynodamage.ani")
    );
    for now in (0..=3000).step_by(30) {
        b.update(&mut local, map, now, &[])?;
        b.resolve_monster_summons(&pvf, map, &mut local, &mut scene, now)?;
        assert_eq!(b.monsters[0].position(), at);
        assert_eq!(b.monsters.len(), 1);
        assert!(b.monster_circles().is_empty());
    }
    b.update(&mut local, map, 3001, &[])?;
    b.resolve_monster_summons(&pvf, map, &mut local, &mut scene, 3001)?;
    assert_eq!(b.monster_circles().len(), 10);
    for now in (3010..=4900).step_by(10) {
        b.update(&mut local, map, now, &[])?;
        b.resolve_monster_summons(&pvf, map, &mut local, &mut scene, now)?;
    }
    assert_eq!(b.monsters.len(), 11);
    assert!(
        b.monsters[1..]
            .iter()
            .all(|m| matches!(m.info.monster_index, 1031..=1033)
                && m.info.monster_level == 43
                && m.source() == Some(b.monsters[0].identity()))
    );
    b.update(&mut local, map, 6002, &[])?;
    assert_eq!(b.monsters[0].cold.as_ref().unwrap().waves, 1);
    let mut kind = None;
    for wave in 2..=6 {
        // 第一次被阻的检查也要复位。撤去上一轮的对象后，恰好到 3000 时没有新召唤。
        for m in &mut b.monsters[1..] {
            m.confirm_death()?;
        }
        b.monsters.truncate(1);
        let now = 6002 + (wave - 1) * 3001;
        b.update(&mut local, map, now - 1, &[])?;
        assert_eq!(b.monsters[0].cold.as_ref().unwrap().waves, wave - 1);
        b.update(&mut local, map, now, &[])?;
        b.resolve_monster_summons(&pvf, map, &mut local, &mut scene, now)?;
        assert_eq!(b.monsters[0].cold.as_ref().unwrap().waves, wave);
        assert_eq!(b.monster_circles().len(), 10);
        assert!(b.monsters[0].cold_protected());
        let hidden = &b.monsters[1..];
        if wave < 4 {
            assert!(hidden.is_empty());
        } else {
            let id = hidden[0].info.monster_index;
            assert!((50080..=50083).contains(&id));
            assert_eq!(*kind.get_or_insert(id), id);
            assert_eq!(hidden.len(), if id == 50083 { 3 } else { 2 });
            assert!(hidden.iter().all(|m| m.info.monster_index == id
                && m.cold.as_ref().unwrap().trait_index.is_some_and(|n| n < 6)));
        }
        b.update(&mut local, map, now + 1, &[])?;
        assert_eq!(b.monsters[0].cold_protected(), wave < 6);
        assert_eq!(b.monsters[0].display().categories.contains(&24), wave < 6);
        b.resolve_monster_summons(&pvf, map, &mut local, &mut scene, now + 2000)?;
        assert!(b.monster_circles().is_empty());
        assert_eq!(
            b.monsters
                .iter()
                .filter(|m| matches!(m.info.monster_index, 1031..=1033))
                .count(),
            10
        );
    }
    Ok(())
}

/// 5803 把心脏排在首行。五段替换不改变台座，死亡后各席只结算自己控制的同队对象。
#[test]
fn heart() -> Result<()> {
    let (pvf, room, mut b, group) = placement_fixture(5803, 0, 20)?;
    b.install_control(11, Some(group), 0);
    let map = &room.collision;
    let mut local = actor(&pvf, 11, [1080, 460, 0])?;
    let mut scene = Default::default();
    let pos = b.monsters[0].position();
    assert_eq!(b.monsters[0].team(), 0);
    for (stage, percent) in [100, 78, 58, 38, 18].into_iter().enumerate() {
        let now = stage as i32 * 400;
        b.monsters[0].hp = b.monsters[0].max_hp() * percent / 100;
        b.update(&mut local, map, now, &[])?;
        let m = &b.monsters[0];
        assert_eq!(m.position(), pos);
        assert!(m.active() && !m.hostile);
        assert_eq!(m.heart_light().is_some(), stage != 0);
        if stage == 4 {
            assert_eq!(m.heart_light().unwrap().2, 60);
        }
        assert_eq!(m.cold.as_ref().unwrap().stage, Some(stage));
        assert_eq!(
            m.attached.iter().filter(|(a, _)| a.layer == 1050).count(),
            1
        );
        assert!(
            m.attached[0]
                .0
                .path
                .ends_with(&format!("heart0{}.ani", stage + 1))
        );
    }
    let (_, mut toys, _) = placement_with_maps(&pvf, &MapCatalog::load(&pvf)?, 5803, 1, 43)?;
    // 单行夹具复用起始编号。两行属于同一房间时编号须相异。
    toys.monsters[0].info.monster_unique_id += 1;
    assert!(toys.monsters[0].opposes(&b.monsters[0]));
    b.monsters[0].confirm_death()?;
    assert!(!local.runtime.hp.dead);
    for now in (1650..5000).step_by(50) {
        b.update(&mut local, map, now, &[])?;
        b.resolve_monster_summons(&pvf, map, &mut local, &mut scene, now)?;
        if local.runtime.hp.dead {
            break;
        }
    }
    assert!(local.runtime.hp.dead);
    Ok(())
}

/// 首席创建 48024、交付 16h 和释放 17h，接收席核对原标识，随后校验同一来源的暴风雪创建。
#[test]
fn peer_and_blizzard() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(5802, 2, 43)?;
    let map = &room.collision;
    let maps = MapCatalog::load(&pvf)?;
    let mut guest = Battle::load(&pvf, &maps, &room, false, 0)?;
    host.install_control(11, Some(group), 0);
    guest.install_control(22, Some(group), 0);
    let mut local = actor(&pvf, 11, [580, 450, 0])?;
    let other = actor(&pvf, 22, [880, 470, 0])?;
    let mut scene = Default::default();
    for b in [&mut host, &mut guest] {
        b.monsters[0].set_master(Some(11), 0);
    }
    host.update(&mut local, map, 3001, &[&other])?;
    let mut counts = [0; 3];
    for now in [3001, 5001] {
        host.resolve_monster_summons(&pvf, map, &mut local, &mut scene, now)?;
        for msg in std::mem::take(&mut host.summons.created) {
            match msg.opcode {
                CREATE_PASSIVE_OBJECT => {
                    let p = StationaryObjectPacket::<10>::decode_body(&msg.body)?;
                    assert_eq!(p.index, 48024);
                    assert!(guest.receive_native_monster_circle(&pvf, 11, &p, now)?);
                    assert!(!guest.receive_native_monster_circle(&pvf, 11, &p, now)?);
                    counts[0] += 1;
                }
                SUMMON_MONSTER => {
                    let p = SummonPacket::decode_body(&msg.body)?;
                    assert!(guest.receive_summon(&pvf, map, &local, p.clone(), now)?);
                    assert!(!guest.receive_summon(&pvf, map, &local, p, now)?);
                    counts[1] += 1;
                }
                DESTROY_OBJECT => {
                    let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                    assert!(guest.remove_monster_circle(11, id));
                    counts[2] += 1;
                }
                _ => {}
            }
        }
    }
    assert_eq!(counts, [10; 3]);
    for b in [&mut host, &mut guest] {
        b.monsters.truncate(1);
        let m = &mut b.monsters[0];
        m.cold.as_mut().unwrap().waves = 6;
        m.switch(State::Attack(m.data.attack_slot(5).unwrap()), 5100)?;
    }
    let (mut warnings, mut impacts, mut wind) = (0, 0, 0);
    for now in (5100..=6900).step_by(30) {
        host.update(&mut local, map, now, &[&other])?;
        host.resolve_zealots(&pvf, map, &mut local, now)?;
        for msg in std::mem::take(&mut host.summons.created) {
            if msg.opcode != CREATE_PASSIVE_OBJECT {
                continue;
            }
            if let Ok(p) = StationaryObjectPacket::<24>::decode_body(&msg.body)
                && p.index == 48012
            {
                let data = WarningData::header(&p.data)?;
                if data.index == 48053 {
                    assert!(matches!(data.speed, 500 | 700));
                    assert_eq!(
                        (p.parameter, data.direction, data.level, data.position[2]),
                        (2, 4, 5, 400)
                    );
                    assert!(guest.receive_monster_warning(&pvf, 11, &p, map, now)?);
                    wind += 1;
                    continue;
                }
                assert_eq!((data.index, data.speed, data.level), (30510, 80, 0));
                assert!((100..=299).contains(&data.position[2]));
                assert!(guest.receive_monster_warning(&pvf, 11, &p, map, now)?);
                assert!(!guest.receive_monster_warning(&pvf, 11, &p, map, now)?);
                warnings += 1;
            } else if let Ok(child) = WarningChild::decode(&msg.body)
                && matches!(&child,WarningChild::Stationary(p) if p.index==30510)
            {
                assert!(guest.receive_monster_warning_child(11, &child, now)?);
                let o = guest.monsters[0].objects.instances.last().unwrap();
                assert!(o.animation.is_some());
                assert_eq!(o.attached[0].layer, 100);
                assert_eq!(o.attack.as_ref().unwrap().damage, 200.);
                impacts += 1;
            }
        }
    }
    assert!((1..=14).contains(&warnings));
    assert_eq!(warnings, impacts);
    assert_eq!(wind, 2);
    Ok(())
}

/// 在同一房间加载全部普通与隐藏玩具。原动作槽、速度、同队施法覆盖和实例参数都经过实装入口。
#[test]
fn toys() -> Result<()> {
    let (pvf, room, mut b, group) = placement_fixture(5802, 1, 43)?;
    b.install_control(11, Some(group), 0);
    let maps = MapCatalog::load(&pvf)?;
    for (slot, index) in [1031, 1032, 1033, 50081, 50082, 50083]
        .into_iter()
        .enumerate()
    {
        let info = MapMonster {
            monster_index: index,
            monster_unique_id: 10001 + slot as u16,
            ..b.monsters[0].info.clone()
        };
        let data = Template::load(
            &pvf,
            &maps.monster_resources.paths,
            &info,
            &maps.monster_tables,
            &maps.monster_resources,
            Origin::Map(room.monster_difficulty, 0),
        )?;
        let mut actor = Monster::spawn(
            Arc::new(data),
            info,
            [451 + slot as i32 * 50, 440, 0],
            true,
            0,
        )?;
        actor.set_master(Some(11), 0);
        b.monsters.push(actor);
    }
    let original = b.monsters[0].data.defender.clone();
    for index in 0..6 {
        let m = &mut b.monsters[0];
        assert!(m.install_native_factory_argument(index, 0));
        let d = m.defense_values();
        match index {
            4 => assert_eq!(d.defense[0], original.defense[0] + original.vitality as i32),
            5 => assert_eq!(d.defense[1], original.defense[1] + original.spirit as i32),
            i => assert_eq!(
                d.elemental_resistance[i as usize],
                original.elemental_resistance[i as usize] * 2
            ),
        }
    }
    let caster = &mut b.monsters[3];
    caster.switch(State::Custom(0), 10)?;
    assert_eq!(caster.state_packet().state, 17);
    assert!(caster.attack_body().body.ends_with("casting.ani"));
    caster.switch(State::Waiting, 20)?;
    b.expensive_toy_buff(3);
    for m in &b.monsters[1..3] {
        let rows = m
            .act_attributes
            .as_ref()
            .unwrap()
            .changes()
            .map(|c| (c.kind, c.percent, c.value as i32))
            .collect::<Vec<_>>();
        assert_eq!(
            rows,
            [(0, true, 15), (3, true, 15), (10, true, 15), (11, true, 15)]
        );
    }
    let cheap = &mut b.monsters[1];
    cheap.right = true;
    cheap.switch(State::Attack(cheap.data.attack_slot(0).unwrap()), 25)?;
    cheap.start_toy_slide()?;
    let axis = cheap.attack_motion.axes.unwrap()[0];
    assert_eq!(
        (
            axis.velocity,
            axis.acceleration,
            axis.acceleration_remaining_ms
        ),
        (1000., -4000, 250)
    );
    let mut local = actor(&pvf, 11, [580, 450, 0])?;
    let mut remote = actor(&pvf, 11, [580, 450, 0])?;
    remote.runtime.controlling = false;
    let mut guest = Battle::load(&pvf, &maps, &room, false, 0)?;
    guest.install_control(22, Some(group), 0);
    guest.monsters.push(Monster::spawn(
        cheap.data.clone(),
        cheap.info.clone(),
        cheap.position(),
        true,
        0,
    )?);
    let copy = &mut guest.monsters[1];
    copy.switch(State::Attack(copy.data.attack_slot(0).unwrap()), 25)?;
    cheap.remember_body_source(Some([0x111, 11]), [0x111, 11]);
    copy.remember_body_source(Some([0x111, 11]), [0x111, 11]);
    cheap.enter_reaction(State::Knockback(0), vec![4, 0, 0, 0, 0], 30)?;
    assert!(copy.receive(&room.collision, ObjectMessage::State(cheap.state_packet()))?);
    assert_eq!(copy.state, State::Damage);
    b.sync_body_hits(&mut local, true, 30)?;
    let msg = b.summons.created.last().context("missing BodyHit packet")?;
    let p = dnf_protocol::peer::StationaryObjectPacket::<23>::decode_body(&msg.body)?;
    assert_eq!(p.index, 48028);
    assert_eq!(&p.data[..10], &[100, 0, 0, 0, 100, 0, 144, 1, 255, 255]);
    let o = local
        .objects
        .instances
        .last()
        .context("missing thrown instance")?;
    assert!(o.history.objects.contains(&b.monsters[1].hit_key()));
    assert_eq!(o.attack.as_ref().unwrap().damage, 100.);
    assert_eq!(
        o.body_boxes,
        b.monsters[1]
            .animation
            .current_frame()
            .unwrap()
            .damage_boxes
    );
    let mut modified = p.clone();
    modified.data[0] += 1;
    assert!(!guest.receive_body_hit(&mut remote, 0, &modified, &room.collision, 30)?);
    assert!(guest.receive_body_hit(&mut remote, 0, &p, &room.collision, 30)?);
    assert!(!guest.receive_body_hit(&mut remote, 0, &p, &room.collision, 30)?);
    // 保留真实 13 接触和命中历史。把另一只玩具移至被抛物的当前受击框。
    let other = b.monsters[2].hit_key();
    b.monsters[2].position = b.monsters[1].position;
    b.update(&mut local, &room.collision, 31, &[])?;
    let body = local
        .objects
        .instances
        .iter()
        .find(|o| o.definition.index == 48028)
        .unwrap();
    assert!(
        body.history.objects.contains(&other),
        "attack enabled {}, boxes {:?}",
        body.attack_enabled,
        body.body_boxes
    );
    // 按 TIL 找最左边的可达坐标，随后走原受击积分触墙，不直接调换动作。
    let t = &mut b.monsters[1];
    let mut footprint = t.footprint();
    let x = (0..=t.position()[0])
        .find(|v| {
            footprint.position[0] = *v;
            room.collision
                .can_place_instance(&footprint, t.data.floating_height, &[], &t.passage)
        })
        .context("missing wall")?;
    t.position[0] = x as f32;
    t.reaction.axes.as_mut().unwrap()[0].position = x as f32;
    t.advance_reaction(&room.collision, 61, 30, true)?;
    assert_eq!(t.state_packet().arguments, [0, 0, 1, 400, 100]);
    assert!(guest.monsters[1].receive(&room.collision, ObjectMessage::State(t.state_packet()))?);
    for (battle, owner) in [(&mut b, &mut local), (&mut guest, &mut remote)] {
        let old = owner.particles.particles.len();
        assert!(battle.monsters[1].body_rebound(0.).is_none());
        battle.sync_body_hits(owner, true, 61)?;
        battle.sync_body_hits(owner, true, 62)?;
        assert_eq!(owner.particles.particles.len(), old + 3);
        battle.monsters[1].switch(State::Waiting, 70)?;
        battle.sync_body_hits(owner, true, 70)?;
        assert!(
            owner
                .objects
                .instances
                .iter()
                .filter(|o| o.definition.index == 48028)
                .all(|o| o.dead)
        );
    }
    for (m, slot, indices) in [
        (2, 1, vec![30419]),
        (2, 2, vec![30420, 30421, 30422]),
        (4, 2, vec![30070]),
        (5, 2, vec![30509]),
    ] {
        let template = &b.monsters[m].data;
        let skill = &template.skills[template.attack_slot(slot).unwrap()];
        assert_eq!(
            skill
                .throws
                .iter()
                .map(|t| t.object.definition.index)
                .collect::<Vec<_>>(),
            indices
        );
    }
    // 6D1550 的范围按地面距离判断。同队和正好在半径上的被动对象必须保留。
    let toy = &mut b.monsters[2];
    let eraser = toy.data.skills[toy.data.attack_slot(1).unwrap()].throws[0]
        .object
        .definition
        .clone();
    let part = toy.data.skills[toy.data.attack_slot(2).unwrap()].throws[0]
        .object
        .definition
        .clone();
    let start = local.objects.instances.len();
    for (dx, team) in [(99, 0), (100, 0), (2, 100)] {
        local.objects.create_stationary(
            part.clone(),
            [600 + dx, 450, 0],
            true,
            1,
            80,
            (0xf000, None),
        )?;
        local.objects.instances.last_mut().unwrap().team = Some(team);
    }
    let count = toy.objects.effects.len();
    toy.objects
        .create_stationary(eraser, [600, 450, 0], true, 1, 80, (0xf001, None))?;
    let o = toy.objects.instances.last_mut().unwrap();
    o.team = Some(100);
    o.destroy()?;
    toy.objects.collect_outputs();
    assert_eq!(toy.objects.effects.len(), count + 1);
    b.resolve_erasers(2, &mut local, &[], None, 80)?;
    assert_eq!(
        local.objects.instances[start..]
            .iter()
            .map(|o| o.dead)
            .collect::<Vec<_>>(),
        [true, false, false]
    );
    assert_eq!(b.monsters[2].objects.effects.len(), count + 3);
    b.monsters[2].objects.collect_outputs();
    assert!(b.monsters[2].objects.erasers.is_empty());
    Ok(())
}

/// 同一对原档飞行物分别以两种顺序接触，角色物件受击和橡皮擦受击的 17h 来源不同。
#[test]
fn eraser() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    let (pvf, room, _, group) = placement_fixture(5802, 1, 43)?;
    let maps = MapCatalog::load(&pvf)?;
    let eraser = Projectile::linear(&pvf, 30419, 900)?;
    let blade = Arc::new(ObjectDefinition::load(&pvf, 50300)?);
    let id = [passive_network(0), 101];
    let src = [passive_network(1), 102];
    for active in [false, true] {
        let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
        let mut peer = Battle::load(&pvf, &maps, &room, false, 0)?;
        host.install_control(11, Some(group.clone()), 0);
        peer.install_control(22, Some(group.clone()), 0);
        let mut remote = actor(&pvf, 22, [320, 450, 0])?;
        remote.runtime.controlling = false;
        let mut local = actor(&pvf, 22, [320, 450, 0])?;
        for (b, player, replica) in [
            (&mut host, &mut remote, false),
            (&mut peer, &mut local, true),
        ] {
            let m = &mut b.monsters[0];
            let root = m.identity();
            m.objects
                .install_scene(root, replica, Arc::from([m.instance_candidate()]));
            let o = eraser.fire(&mut m.objects, 0, [500, 450, 87], true, -1, [0; 2])?;
            o.peer_id = Some(id);
            o.set_monster_creator(root);
            o.team = Some(100);
            assert!(o.trigger_contact(false, false, false, 0)?);
            assert!(!o.dead && !o.damage_boxes().is_empty() && !o.attack_boxes().is_empty());
            if !replica {
                m.objects.published.insert(id);
            }
            m.objects.advance(20, [0; 3], true)?;
            let pos = m.objects.instances[0].position();
            assert!(pos[0] > 500);
            player
                .objects
                .install_scene([0x111, 22], !replica, Arc::from([]));
            player.objects.create_stationary(
                blade.clone(),
                pos,
                true,
                7,
                20,
                (src[0], Some(src[1])),
            )?;
            player.objects.instances[0].team = Some(0);
            player.runtime.resources.now_ms = 20;
        }
        if active {
            peer.attack_eraser_targets(&mut local, true)?;
            assert!(local.objects.instances[0].dead);
        } else {
            peer.attack_grabbing_legs(&mut local, true)?;
        }
        let [hit] = peer.hits.as_slice() else {
            anyhow::bail!("橡皮擦未发生唯一接触 {active}");
        };
        assert_eq!(
            (hit.attacker, hit.target),
            if active { (id, src) } else { (src, id) }
        );
        assert!(host.receive_hit(&mut remote, hit.clone())?);
        assert!(!host.receive_hit(&mut remote, hit.clone())?);
        let world = &mut host.monsters[0].objects;
        let o = &world.instances[0];
        assert!(o.dead);
        if !active {
            assert!(!o.damage_box_enabled && !o.attack_enabled);
            assert!(peer.monsters[0].objects.instances[0].dead);
        } else {
            assert!(remote.objects.instances[0].dead);
            assert!(!peer.monsters[0].objects.instances[0].dead);
        }
        let mut packets = Vec::new();
        world.publish_removals(&mut packets)?;
        assert_eq!(
            packets
                .iter()
                .filter(|p| p.opcode == DESTROY_OBJECT)
                .count(),
            usize::from(active)
        );
        world.collect_outputs();
        world.collect_outputs();
        assert_eq!(world.erasers.len(), 1);
        assert_eq!(world.effects.len(), 1);
        world.advance(40, [0; 3], true)?;
        world.publish_removals(&mut packets)?;
        assert_eq!(
            packets
                .iter()
                .filter(|p| p.opcode == DESTROY_OBJECT)
                .count(),
            usize::from(active)
        );
    }
    Ok(())
}

/// 橡皮擦由首席发射，次席回旋镖只能由首席发起范围销毁。覆盖收包先于与晚于本机清扫。
#[test]
fn eraser_range() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    let (pvf, room, _, group) = placement_fixture(5802, 1, 43)?;
    let maps = MapCatalog::load(&pvf)?;
    let eraser = Arc::new(ObjectDefinition::load(&pvf, 30419)?);
    let blade = Arc::new(ObjectDefinition::load(&pvf, 50300)?);
    let crystal = Arc::new(ObjectDefinition::load(&pvf, 845)?);
    let net = passive_network(1);
    let id = [net, 102];
    for early in [false, true] {
        let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
        let mut peer = Battle::load(&pvf, &maps, &room, false, 0)?;
        host.install_control(11, Some(group.clone()), 0);
        peer.install_control(22, Some(group.clone()), 0);
        let mut master = actor(&pvf, 11, [300, 450, 0])?;
        let mut replica = actor(&pvf, 22, [320, 450, 0])?;
        replica.runtime.controlling = false;
        let mut local = actor(&pvf, 22, [320, 450, 0])?;
        for (b, owner, remote) in [
            (&mut host, &mut replica, false),
            (&mut peer, &mut local, true),
        ] {
            let m = &mut b.monsters[0];
            m.objects
                .install_scene(m.identity(), remote, Arc::from([m.instance_candidate()]));
            m.objects.create_stationary(
                eraser.clone(),
                [500, 450, 87],
                true,
                1,
                0,
                (passive_network(0), Some(101)),
            )?;
            let o = &mut m.objects.instances[0];
            o.team = Some(100);
            assert!(o.trigger_contact(true, false, false, 0)?);
            owner
                .objects
                .install_scene([0x111, 22], !remote, Arc::from([]));
            for (n, dx) in [(102, 99), (103, 100)] {
                owner.objects.create_stationary(
                    blade.clone(),
                    [500 + dx, 450, 0],
                    false,
                    2,
                    0,
                    (net, Some(n)),
                )?;
                owner.objects.instances.last_mut().unwrap().team = Some(0);
            }
        }
        let mut map = ObjectWorld::default();
        map.create_stationary(
            crystal.clone(),
            [485, 450, 0],
            true,
            1,
            0,
            (MAP_OBJECT_NETWORK, Some(7)),
        )?;
        host.monsters[0].objects.collect_outputs();
        host.resolve_erasers(0, &mut master, &[&replica], Some(&mut map), 1)?;
        assert!(map.instances[0].dead);
        host.apply_consumed_objects(std::iter::once(&mut replica))?;
        assert!(replica.objects.instances[0].dead && !replica.objects.instances[1].dead);
        let [packet] = host.summons.removed.as_slice() else {
            anyhow::bail!("强制注销次数错误");
        };
        assert_eq!(packet.opcode, DESTROY_OBJECT);
        assert_eq!(DestroyObjectPacket::decode_body(&packet.body)?.0, id);
        local.objects.published.insert(id);
        if !early {
            peer.monsters[0].objects.collect_outputs();
            peer.resolve_erasers(0, &mut local, &[], None, 1)?;
            assert!(!local.objects.instances[0].dead);
        }
        assert!(!peer.receive_eraser_removal(22, id, std::iter::once(&mut local), None)?);
        assert!(!peer.receive_eraser_removal(11, [net, 103], std::iter::once(&mut local), None)?);
        assert!(peer.receive_eraser_removal(11, id, std::iter::once(&mut local), None)?);
        assert!(!peer.receive_eraser_removal(11, id, std::iter::once(&mut local), None)?);
        if early {
            peer.resolve_erasers(0, &mut local, &[], None, 1)?;
        }
        assert!(local.objects.instances[0].dead && !local.objects.instances[1].dead);
        assert_eq!(peer.monsters[0].objects.effects.len(), 3);
        let mut out = local.objects.take_messages();
        local.objects.publish_removals(&mut out)?;
        assert!(!out.iter().any(|m| m.opcode == DESTROY_OBJECT));
    }
    Ok(())
}
