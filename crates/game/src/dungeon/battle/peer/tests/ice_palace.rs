//! 白色废墟、冰雪宫殿的真实 ACT、OBJ 与派生对象。
use super::*;
use crate::action::Key;

/// 多个回放共享只读归档与地图，以免每次切换攻击重复读取全部 MAP。
fn catalog() -> Result<(Archive, MapCatalog)> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let maps = MapCatalog::load(&pvf)?;
    Ok((pvf, maps))
}

/// 由房间角色和怪物表重建本帧可选对象，派生物和脚本属性仍交给战斗循环更新。
fn advance(
    battle: &mut Battle,
    room: &crate::dungeon::Room,
    local: &mut PlayerCharacter,
    now: i32,
) -> Result<()> {
    let mut scene: Vec<_> = battle
        .monsters
        .iter()
        .filter_map(Monster::object_candidate)
        .collect();
    scene.push(super::scasa::character(11, 0, local.runtime.position()));
    local
        .objects
        .install_scene([0x111, 11], false, scene.into());
    local.runtime.resources.now_ms = now;
    battle.update(local, &room.collision, now, &[])?;
    Ok(())
}

/// 图腾术士第五帧创建图腾。第一种派生 8446 并提高双攻，第二种到时换动作发出三发投射物。
#[test]
fn white_land_totems() -> Result<()> {
    let (pvf, maps) = catalog()?;
    for (slot, index, child, count, delay) in [(1, 8407, 8446, 1, 1500), (2, 8408, 30416, 3, 5000)]
    {
        let (room, mut battle, _) = placement_with_maps(&pvf, &maps, 9201, 0, 47)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        let [x, y, _] = m.position();
        let mut local = actor(&pvf, 11, [x - 230, y, 0])?;
        local.runtime.hit_enabled = false;
        m.control.target = Some(Key::Character([0x111, 11]));
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
        let mut particles = crate::particle_scene::ParticleScene::default();
        let mut created = None;
        let mut first = None;
        let mut children = 0;
        for now in (0..=7500).step_by(20) {
            advance(&mut battle, &room, &mut local, now)?;
            battle.resolve_monster_summons(
                &pvf,
                &room.collision,
                &mut local,
                &mut particles,
                now,
            )?;
            let m = &mut battle.monsters[0];
            m.position[0] = x as f32;
            m.position[1] = y as f32;
            let objects = &m.objects.instances;
            if objects.iter().any(|o| o.definition.index == index) {
                created.get_or_insert(now);
            }
            let n = objects
                .iter()
                .filter(|o| o.definition.index == child)
                .count();
            children = children.max(n);
            if (slot == 1
                && m.modified("[physical attack]", 100) == 120
                && m.modified("[magical attack]", 100) == 120)
                || (slot == 2 && n == 3)
            {
                first.get_or_insert(now);
            }
        }
        assert_eq!(
            children, count,
            "{index} created={created:?}, first={first:?}"
        );
        assert!(
            first.is_some_and(|now| now >= created.unwrap() + delay),
            "{index} created={created:?} first={first:?}"
        );
    }
    Ok(())
}

/// 塞斯奇抓取条件查的是上一次攻击者，位移、轮砸和最终击倒针对最近的命中对象。
#[test]
fn white_land_grab() -> Result<()> {
    let (pvf, maps) = catalog()?;
    for eligible in [false, true] {
        let (room, mut battle, _) = placement_with_maps(&pvf, &maps, 9210, 2, 47)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        let [x, y, _] = m.position();
        let mut local = actor(&pvf, 11, [x - 140, y, 0])?;
        local.update(0, &Default::default(), Some(&room.collision))?;
        local.runtime.skill_effects.ungrabbable = !eligible;
        m.control.target = Some(Key::Character([0x111, 11]));
        m.control.recent_attacker = m.control.target;
        let slot = m.data.attack_slot(1).unwrap();
        m.switch(State::Attack(slot), 0)?;
        let mut contact = false;
        let mut held = false;
        let mut heights = Vec::new();
        let mut release = None;
        for now in (0..=7000).step_by(10) {
            advance(&mut battle, &room, &mut local, now)?;
            let m = &mut battle.monsters[0];
            if m.state != State::Attack(slot) {
                break;
            }
            if !contact
                && m.animation
                    .current_frame()
                    .is_some_and(|f| !f.attack_boxes.is_empty())
            {
                m.actor_event(&local, ai::Event::Attack(false), now)?;
                contact = true;
            }
            let control = battle.monster_control([0x111, 11]);
            held |= control.held;
            if let Some([_, _, z]) = control.position
                && heights.last() != Some(&z)
            {
                heights.push(z);
            }
            release = release.or(control.down);
        }
        assert!(contact);
        assert_eq!(held, eligible);
        if eligible {
            assert!(
                heights.windows(4).any(|z| z == [225, 175, 225, 175]),
                "{heights:?}"
            );
            assert_eq!(release, Some([4, 0, 1, 1000, 0]));
        } else {
            assert!(heights.is_empty() && release.is_none());
        }
    }
    Ok(())
}

/// 同一批次只计算怪物这次攻击创建的实例。核验洛丝两种预警和落点、壁钟球、雪球和塞斯奇雪墙。
#[test]
fn white_land_and_palace_attacks() -> Result<()> {
    let (pvf, maps) = catalog()?;
    for (map, row, index, slot, expected) in [
        (9101, 0, 61327, 0, &[8017][..]),
        (9108, 0, 61704, 0, &[48012, 30059]),
        (9108, 0, 61704, 1, &[48012, 30059]),
        (9204, 1, 56450, 1, &[8409]),
        (9204, 1, 56450, 2, &[8409]),
        (9204, 1, 56450, 3, &[8409]),
        (9210, 2, 61707, 2, &[8413]),
        (9211, 0, 61707, 5, &[8410, 8411, 8412]),
    ] {
        let (room, mut battle, _) = placement_with_maps(&pvf, &maps, map, row, 50)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_index, index);
        let [x, y, _] = m.position();
        let pos = if map == 9108 {
            [472, 378, 0]
        } else {
            [x - 135, y, 0]
        };
        let mut local = actor(&pvf, 11, pos)?;
        local.runtime.hit_enabled = false;
        m.control.target = Some(Key::Character([0x111, 11]));
        let attack = m.data.attack_slot(slot).unwrap();
        m.switch(State::Attack(attack), 0)?;
        let mut particles = crate::particle_scene::ParticleScene::default();
        let mut seen = std::collections::BTreeMap::new();
        let mut boxes = false;
        for now in (0..=7000).step_by(20) {
            advance(&mut battle, &room, &mut local, now)?;
            battle.resolve_monster_summons(
                &pvf,
                &room.collision,
                &mut local,
                &mut particles,
                now,
            )?;
            let m = &battle.monsters[0];
            for o in &m.objects.instances {
                if expected.contains(&o.definition.index) {
                    seen.entry(o.local_identity())
                        .or_insert((o.definition.index, o.position()));
                    boxes |= !o.attack_boxes().is_empty();
                }
            }
            if m.state != State::Attack(attack)
                && !m
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 48012)
                && boxes
            {
                break;
            }
        }
        for obj in expected {
            let mut points = seen
                .values()
                .filter(|(id, _)| id == obj)
                .map(|(_, p)| *p)
                .collect::<Vec<_>>();
            if map == 9108 {
                points.sort();
                if slot == 0 {
                    assert_eq!(points, vec![pos; 5], "{obj} {seen:?}");
                } else {
                    assert_eq!(
                        points,
                        vec![[422, 378, 0], [472, 348, 0], [472, 408, 0], [522, 378, 0]],
                        "{obj} {seen:?}"
                    );
                }
            } else {
                assert!(!points.is_empty(), "{map} {slot} missing {obj} {seen:?}");
            }
        }
        assert!(boxes, "{map} {slot} {seen:?}");
    }
    Ok(())
}

/// 御蛇巫士与塞斯奇直接召唤，艾米迪先开魔法阵，再给同队战士送出带五秒目标的命令。
#[test]
fn white_land_and_palace_summons() -> Result<()> {
    let (pvf, maps) = catalog()?;
    for (map, row, slot, index, circle) in [
        (9104, 2, 1, 61452, false),
        (9210, 2, 4, 61453, false),
        (9104, 3, 2, 61701, true),
    ] {
        let (room, mut battle, _) = placement_with_maps(&pvf, &maps, map, row, 50)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        let [x, y, _] = m.position();
        let mut local = actor(&pvf, 11, [x - 150, y, 0])?;
        local.runtime.hit_enabled = false;
        m.control.target = Some(Key::Character([0x111, 11]));
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
        let mut particles = crate::particle_scene::ParticleScene::default();
        let mut saw_circle = false;
        let mut summoned = None;
        for now in (0..=9000).step_by(20) {
            advance(&mut battle, &room, &mut local, now)?;
            battle.resolve_monster_summons(
                &pvf,
                &room.collision,
                &mut local,
                &mut particles,
                now,
            )?;
            saw_circle |= !battle.monster_circles().is_empty();
            if battle.monsters.len() > 1 {
                summoned = Some(now);
                break;
            }
        }
        assert_eq!(saw_circle, circle, "{map} {slot}");
        let now = summoned.context("missing summoned monster")?;
        let child = &battle.monsters[1];
        assert_eq!(
            (
                child.info.monster_index,
                child.info.monster_level,
                child.team()
            ),
            (index, 50, 100)
        );
        assert_eq!(child.source(), Some(battle.monsters[0].identity()));
        if circle {
            advance(&mut battle, &room, &mut local, now + 20)?;
            let m = &mut battle.monsters[0];
            m.control.target = Some(Key::Character([0x111, 11]));
            m.switch(State::Attack(m.data.attack_slot(3).unwrap()), now + 40)?;
            advance(&mut battle, &room, &mut local, now + 40)?;
            let receiver = &mut battle.monsters[1];
            assert_eq!(receiver.command_focus(now + 40 + 4999), Some([0x111, 11]));
            assert_eq!(receiver.command_focus(now + 40 + 5000), None);
        }
    }
    Ok(())
}

/// CNIceTiger 和 CNShavante 用不同的主动画框和咬持距离。只有咬住后才产生无框的指定命中。
#[test]
fn white_land_tiger_bite() -> Result<()> {
    let (pvf, maps) = catalog()?;
    for (map, id, right, offset) in [(9200, 1016, true, -10), (5611, 1017, false, 40)] {
        let (room, mut battle, party) = placement_with_maps(&pvf, &maps, map, 0, 47)?;
        battle.install_control(11, Some(party), 0);
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_index, id);
        m.set_master(Some(11), 0);
        m.right = right;
        let [x, y, _] = m.position();
        let mut local = actor(&pvf, 11, [x + if right { 40 } else { -20 }, y, 0])?;
        local
            .runtime
            .attributes
            .set_base("[stuck resistance]", -100000)?;
        local.runtime.attributes.set_base("[hp max]", 1000000)?;
        local.runtime.assign_hp(1000000, true);
        let other = actor(&pvf, 22, [x + 200, y, 0])?;
        let slot = m.data.attack_slot(1).unwrap();
        m.switch(State::Attack(slot), 0)?;
        assert_eq!(m.ice_tiger_slot(), Some(slot));
        let limit = m.tiger_limit();
        assert!((5..=10).contains(&limit));
        let mut hits = 0;
        let mut held = false;
        let mut released = false;
        let mut layer = false;
        let mut repeat = 0;
        for now in (0..12000).step_by(10) {
            local.update(now, &Default::default(), Some(&room.collision))?;
            battle.update(&mut local, &room.collision, now, &[&other])?;
            let hold = battle.monster_hold([0x111, 11]);
            if local
                .runtime
                .update_body_hold(hold, &room.collision, hold.is_some(), false, None)
            {
                local.apply_notifications(None)?;
            }
            let m = &mut battle.monsters[0];
            for hit in std::mem::take(&mut battle.hits) {
                assert_eq!(hit.target, [0x111, 11]);
                assert!(!hit.stuck);
                hits += 1;
            }
            if let Some(h) = hold {
                assert_eq!(m.state_packet().arguments, vec![0x111, 11]);
                assert_eq!(&h.position[..2], &[x + offset, y - 1]);
                assert_eq!(h.impulse, Some([200, 200]));
                if !held {
                    assert!(!m.receive_bite(17, &[0x111, 11], now)?);
                    held = true;
                }
            }
            layer |= !m.objects.effects.is_empty();
            repeat += std::mem::take(&mut local.runtime.resources.outputs)
                .into_iter()
                .filter(|s| matches!(s, crate::character::runtime_resources::ActionOutput::SoundResource(tag) if tag=="R_ICETIGER_BITE"))
                .count();
            if m.state_packet().state == 18 {
                assert!(hold.is_none());
                released = true;
                break;
            }
        }
        assert!(
            held && released && layer,
            "id={id}, held={held}, released={released}, layer={layer}, hits={hits}"
        );
        assert_eq!(hits, limit + 1);
        // Bite.atk 的 hit wav 每次命中播放，86BA0D 或 86BC6A 只在继续啃咬时追加一次同名声音。
        assert_eq!(repeat as i32, limit + (limit - 1));
    }
    Ok(())
}

/// 861100 按两个严格距离门及倒地主体的末帧检查，861840 只在控制席起身时进入槽三。
#[test]
fn white_land_amazones_follow_up() -> Result<()> {
    use crate::character::{action_entry::ActionMotion, state::CharacterState};
    let (pvf, maps) = catalog()?;
    let (room, mut battle, group) = placement_with_maps(&pvf, &maps, 9100, 0, 50)?;
    battle.install_control(11, Some(group), 0);
    let m = &mut battle.monsters[0];
    assert_eq!(m.info.monster_index, 1013);
    let [x, y, _] = m.position();
    m.set_master(Some(11), 0);
    let mut local = actor(&pvf, 11, [x + 59, y + 9, 0])?;
    let mut party = PartyFrame {
        map_targets: &[],
        controller: true,
        others: &[],
        before: &[],
        after: &[],
        seat: 0,
        winds: &mut battle.winds,
        summons: &mut battle.summons,
        monster_hit: None,
        player_object_count: 0,
        projectile_count: 0,
        target_hit: &mut battle.target_hit,
        equipment_hits: &mut battle.equipment_hits,
        hits: &mut battle.hits,
        score: &mut battle.score,
    };
    let motions = &mut local.runtime.resources.motions;
    motions.setCurrentAnimation(motions.body_motion(ActionMotion::DamageDown, 0))?;
    let last = motions.getCurrentAnimation().unwrap().1.clip.frames.len() as i32 - 1;
    local.runtime.action.state = CharacterState::Damage;
    m.control.target = Some(Key::Character([0x111, 11]));
    for (n, (dx, dy, frame, draw, ok)) in [
        (60, 9, last, 0, false),
        (59, 10, last, 0, false),
        (59, 9, last - 1, 0, false),
        (59, 9, last, 30, false),
        (59, 9, last, 29, true),
    ]
    .into_iter()
    .enumerate()
    {
        local.runtime.physics.axes[0].position = (x + dx) as f32;
        local.runtime.physics.axes[1].position = (y + dy) as f32;
        local
            .runtime
            .resources
            .motions
            .seek_frame(frame, n as i32)?;
        // ADB2A0 只设时钟，按原流程继续执行 ADABE0 才能查询当前帧。
        local.runtime.resources.motions.advance(n as i32)?;
        local.runtime.damage.random.borrow_mut().seed = (0..1000000)
            .find(|&seed| (crate::random::SeededRandom { seed }).next_value() % 100 == draw)
            .unwrap();
        m.advance_downed_attack(&mut local, &party, &[], n as i32)?;
        assert_eq!(
            matches!(m.state,State::Attack(i) if m.data.skills[i].index==0),
            ok,
            "{n}"
        );
    }
    m.switch(State::Damage, 6)?;
    m.switch(State::Sitting, 7)?;
    m.flush_get_up(&mut local, &mut party, 7)?;
    assert_eq!(m.state_packet().arguments, vec![3]);
    drop(party);
    let mut particles = crate::particle_scene::ParticleScene::default();
    for now in (8..2500).step_by(20) {
        advance(&mut battle, &room, &mut local, now)?;
        battle.resolve_monster_summons(&pvf, &room.collision, &mut local, &mut particles, now)?;
        if battle.monsters[0]
            .objects
            .instances
            .iter()
            .any(|o| o.definition.index == 30413)
        {
            return Ok(());
        }
    }
    anyhow::bail!("起身冰息缺少 30413")
}

/// 86CAB0 三秒边界、86CD90 的远程反击与 86C3C0 驯兽师指令后的冲锋都用原状态八。
#[test]
fn white_land_shavante_counter() -> Result<()> {
    let (pvf, maps) = catalog()?;
    let (room, mut battle, _) = placement_with_maps(&pvf, &maps, 5611, 0, 43)?;
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    let [x, y, _] = m.position();
    let mut local = actor(&pvf, 11, [x - 180, y, 0])?;
    m.control.target = Some(Key::Character([0x111, 11]));
    m.shavante_contact(true, 0, || 10)?;
    assert_eq!(m.state, State::Waiting);
    m.shavante_contact(true, 1, || 9)?;
    assert_eq!(m.state_packet().arguments, vec![6]);
    m.switch(State::Waiting, 2)?;
    let threshold = m.max_hp() * 15 / 100;
    m.shavante_damage(threshold, 3);
    m.advance_shavante(&mut local, true, &room.collision, 3003, 20, &mut vec![])?;
    assert_eq!(m.state, State::Waiting);
    m.advance_shavante(&mut local, true, &room.collision, 3004, 1, &mut vec![])?;
    m.shavante_damage(1, 3005);
    m.advance_shavante(&mut local, true, &room.collision, 3005, 1, &mut vec![])?;
    assert_eq!(m.state, State::Waiting);
    m.shavante_damage(threshold, 3006);
    m.advance_shavante(&mut local, true, &room.collision, 6006, 20, &mut vec![])?;
    assert_eq!(m.state_packet().arguments, vec![6]);
    m.probe_attack(8, 6007)?;
    let mut high = 0;
    for now in (6007..10000).step_by(10) {
        advance(&mut battle, &room, &mut local, now)?;
        let m = &battle.monsters[0];
        high = high.max(m.position()[2]);
        if m.state_packet().arguments == [6] {
            break;
        }
    }
    assert!((115..=125).contains(&high), "{high}");
    assert_eq!(battle.monsters[0].state_packet().arguments, vec![6]);
    Ok(())
}

/// 05 的抓取与松口由怪物控制席发送。受体席只接收每一轮的 13，不再选敌或重复结算。
#[test]
fn white_land_tiger_peer() -> Result<()> {
    let (pvf, maps) = catalog()?;
    let (room, mut host, group) = placement_with_maps(&pvf, &maps, 9200, 0, 47)?;
    let mut peer = Battle::load(&pvf, &maps, &room, false, 0)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let map = &room.collision;
    let [x, y, _] = host.monsters[0].position();
    let mut local = actor(&pvf, 11, [x - 180, y, 0])?;
    let mut victim = actor(&pvf, 22, [x + 40, y, 0])?;
    victim
        .runtime
        .attributes
        .set_base("[stuck resistance]", -100000)?;
    victim.runtime.attributes.set_base("[hp max]", 1000000)?;
    victim.runtime.assign_hp(1000000, true);
    for b in [&mut host, &mut peer] {
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 0);
        m.right = true;
        m.probe_attack(1, 0)?;
    }
    let limit = host.monsters[0].tiger_limit();
    let mut hits = 0;
    let mut states = vec![];
    for now in (0..10000).step_by(10) {
        victim.update(now, &Default::default(), Some(map))?;
        let before = victim.runtime.hp.value;
        host.update(&mut local, map, now, &[&victim])?;
        assert_eq!(before, victim.runtime.hp.value);
        for p in std::mem::take(&mut host.hits) {
            assert_eq!(p.target, [0x111, 22]);
            assert_eq!(
                peer.receive_native_contact(11, &p, &mut victim, map, now)?,
                Some(true),
                "{now} {p:?}"
            );
            assert_eq!(
                peer.receive_native_contact(11, &p, &mut victim, map, now)?,
                Some(false)
            );
            if hits > 0 {
                assert_eq!(p.contact_remaining[2..], [0; 3]);
            }
            hits += 1;
        }
        let s = host.monsters[0].state_packet();
        if matches!(s.state, 17 | 18) && states.last() != Some(&s.state) {
            states.push(s.state);
            assert!(peer.receive_object(11, ObjectMessage::State(s.clone()), map)?);
            assert!(!peer.receive_object(11, ObjectMessage::State(s), map)?);
        }
        peer.update(&mut victim, map, now, &[&local])?;
        let hold = peer.monster_hold([0x111, 22]);
        if victim
            .runtime
            .update_body_hold(hold, map, hold.is_some(), false, None)
        {
            victim.apply_notifications(None)?;
        }
        if states.last() == Some(&18) {
            assert!(hold.is_none());
            break;
        }
    }
    assert_eq!(states, [17, 18]);
    assert_eq!(hits, limit + 1);
    Ok(())
}

/// 同一份控制端 15h 分两段回放，检查额外数据被篡改、重复登记、冰块高度和两种落雷的首异常槽。
#[test]
fn ice_palace_higher_spirit_peers() -> Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, WarningChild};
    let (pvf, maps) = catalog()?;
    for (map, index, slot, expected, height, count) in [
        (9102, 60020, 0, 30561, 120, 1),
        (16018, 604, 0, 30561, 300, 1),
        (9103, 607, 0, 30560, 0, 1),
        (9103, 607, 1, 30562, 0, 5),
    ] {
        let (room, mut host, group) = placement_with_maps(&pvf, &maps, map, 0, 50)?;
        let mut peer = Battle::load(&pvf, &maps, &room, false, 0)?;
        let [_, y, _] = host.monsters[0].position();
        let mut local = actor(&pvf, 11, [300, y + 10, 0])?;
        let mut other = actor(&pvf, 22, [240, y + 10, 0])?;
        let scene: Arc<[_]> = Arc::from([
            super::scasa::character(11, 0, local.runtime.position()),
            super::scasa::character(22, 1, other.runtime.position()),
        ]);
        for (id, p, b) in [(11, &mut local, &mut host), (22, &mut other, &mut peer)] {
            b.install_control(id, Some(group), 0);
            p.runtime.hit_enabled = false;
            p.objects.install_scene([0x111, id], false, scene.clone());
            let m = &mut b.monsters[0];
            assert_eq!(m.info.monster_index, index);
            m.position[0] = 140.;
            m.right = true;
            m.set_master(Some(11), 0);
            m.vapor.scene = scene.clone();
            m.control.target = Some(scene[0].key);
            for timer in &mut m.attack_timers {
                timer.set_enabled(false);
            }
            m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
        }
        let mut markers = 0;
        let mut children = 0;
        let mut hit = false;
        let mut target = None;
        for now in (0..=4000).step_by(10) {
            local.runtime.resources.now_ms = now;
            other.runtime.resources.now_ms = now;
            host.update(&mut local, &room.collision, now, &[&other])?;
            host.resolve_zealots(&pvf, &room.collision, &mut local, now)?;
            peer.update(&mut other, &room.collision, now, &[&local])?;
            let mut messages = std::mem::take(&mut host.summons.created);
            messages.extend(host.monsters[0].objects.take_messages());
            for message in messages
                .into_iter()
                .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
            {
                let mut body = message.body;
                if let Ok(mut child) = WarningChild::decode(&body) {
                    let WarningChild::Additional(p, data) = &mut child else {
                        panic!("预警子包缺少附加区")
                    };
                    assert_eq!(p.index, expected);
                    assert_eq!(p.position[2], height);
                    if slot == 0 {
                        assert_eq!(Some([p.position[0], p.position[1]]), target);
                    } else {
                        assert_eq!(p.position[0], 265 + 100 * children);
                    }
                    data[0] ^= 1;
                    assert!(!peer.receive_monster_warning_child(11, &child, now)?);
                    let child = WarningChild::decode(&body)?;
                    assert!(peer.receive_monster_warning_child(11, &child, now)?);
                    assert!(!peer.receive_monster_warning_child(11, &child, now)?);
                    let child = peer.monsters[0].objects.instances.last().unwrap();
                    let attack = child.attack.as_ref().unwrap();
                    if expected != 30561 {
                        let status = &attack.active_status[0];
                        assert_eq!(
                            (
                                status.probability,
                                status.level,
                                status.duration,
                                &status.parameters[..]
                            ),
                            (if slot == 0 { 1. } else { 0. }, 2, 30, &[2000][..])
                        );
                    }
                    children += 1;
                } else {
                    // 公共选敌会在起手后重新选择较近的队员。记录实际提交预警时的攻击目标。
                    if slot == 0 {
                        let key = host.monsters[0].control.target.unwrap();
                        let [x, y, _] = scene.iter().find(|c| c.key == key).unwrap().position;
                        target = Some([x as i16, y as i16]);
                    }
                    let last = body.len() - 4;
                    body[last] ^= 1;
                    assert!(!peer.receive_spirit_warning(&pvf, 11, &body, &room.collision, now)?);
                    body[last] ^= 1;
                    assert!(
                        peer.receive_spirit_warning(&pvf, 11, &body, &room.collision, now)?,
                        "{map} {slot} {now}"
                    );
                    assert!(!peer.receive_spirit_warning(&pvf, 11, &body, &room.collision, now)?);
                    markers += 1;
                }
            }
            hit |=
                host.monsters[0].objects.instances.iter().any(|o| {
                    o.definition.index == u32::from(expected) && !o.attack_boxes().is_empty()
                });
            if children == count && hit {
                break;
            }
        }
        assert_eq!(
            (markers, children, hit),
            (count, count, true),
            "{map} {slot}"
        );
    }
    Ok(())
}

/// 水精灵风层与火精灵两种刀光的首帧独立启动，退出攻击时同步摘除。
#[test]
fn ice_palace_higher_spirit_layers() -> Result<()> {
    let (pvf, maps) = catalog()?;
    for (map, slot, frame, path) in [
        (9102, 1, 0, "ice_wind.ani"),
        (9203, 0, 3, "element_fire_slash1_ldodge.ani"),
        (9203, 1, 6, "element_fire_slash2_ldodge.ani"),
    ] {
        let (_, mut b, _) = placement_with_maps(&pvf, &maps, map, 0, 50)?;
        let m = &mut b.monsters[0];
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
        let mut first = None;
        for now in (0..=2500).step_by(10) {
            let frames = m.advance_body(now)?;
            m.enter_triggers(&frames, now, false)?;
            if m.attached
                .iter()
                .any(|(layer, _)| layer.path.ends_with(path) && layer.layer == 1)
            {
                first = m.animation.frame;
                break;
            }
        }
        assert_eq!(first, Some(frame), "{map} {slot}");
        m.switch(State::Waiting, 2600)?;
        assert!(
            !m.attached
                .iter()
                .any(|(layer, _)| layer.path.ends_with(path))
        );
    }
    Ok(())
}

/// 青哥布林的 MOB 投掷和两种原生投掷都须由冰刺主框触碰角色并扣血。
#[test]
fn charnak_ice_missile_contact() -> Result<()> {
    let (pvf, maps) = catalog()?;
    for (map, row, level, index, missile) in [
        (9208, 1, 47, 3, 30057),
        (5605, 0, 43, 1021, 30058),
        (9001, 4, 45, 8, 30058),
    ] {
        let (room, mut battle, _) = placement_with_maps(&pvf, &maps, map, row, level)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_index, index);
        let [x, y, _] = m.position();
        let dx = if x > room.collision.columns() as i32 * 8 {
            -90
        } else {
            90
        };
        let mut victim = actor(&pvf, 11, [x + dx, y, 0])?;
        victim
            .runtime
            .attributes
            .set_base("[stuck resistance]", -100000)?;
        victim.runtime.attributes.set_base("[hp max]", 1000000)?;
        victim.runtime.assign_hp(1000000, true);
        m.control.target = Some(Key::Character([0x111, 11]));
        m.right = dx > 0;
        m.switch(State::Attack(m.data.attack_slot(0).unwrap()), 0)?;
        let mut launch = None;
        let hp = victim.runtime.hp.value;
        for now in (0..=2500).step_by(10) {
            victim.update(now, &Default::default(), Some(&room.collision))?;
            advance(&mut battle, &room, &mut victim, now)?;
            let m = &battle.monsters[0];
            if let Some(o) = m
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == missile)
            {
                let atk = o.attack.as_ref().unwrap();
                assert!(atk.weapon_damage_apply);
                assert_eq!(
                    atk.active_status[0].probability,
                    if missile == 30057 { 0. } else { 16. }
                );
                assert_eq!(o.motion_emitters.len(), 2);
                launch.get_or_insert((o.position(), now));
            }
            if victim.runtime.hp.value < hp {
                break;
            }
        }
        assert!(launch.is_some(), "MAP {map} 未创建 {missile}");
        assert!(
            victim.runtime.hp.value < hp,
            "MAP {map} {launch:?} {:?}",
            victim.runtime.position()
        );
    }
    Ok(())
}

/// 塞斯奇的原行动树在半血切换攻击范围。隔离随机数以便覆盖边界和远距离的三个分支。
#[test]
fn white_land_sasquatch_decisions() -> Result<()> {
    let (pvf, maps) = catalog()?;
    let (room, mut battle, _) = placement_with_maps(&pvf, &maps, 9210, 2, 47)?;
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    assert_eq!(m.info.monster_index, 61707);
    let [x, y, _] = m.position();
    m.right = true;
    let mut now = 0;
    let mut selected = None;
    for (hp, dx, roll, expected) in [
        (50, 60, 80, Some(1)),
        (50, 120, 65, Some(0)),
        (50, 120, 80, Some(2)),
        (50, 250, 10, None),
        (49, 60, 80, Some(1)),
        (49, 120, 60, Some(0)),
        (49, 120, 61, None),
        (49, 250, 11, Some(5)),
        (49, 450, 11, Some(4)),
        (49, 510, 11, None),
        (49, 250, 10, Some(3)),
    ] {
        m.hp = ((i64::from(m.max_hp()) * hp + 99) / 100) as i32;
        now += 5000;
        let mut random = [0, roll, 0].into_iter();
        selected = m.decide_attack(
            [x + dx, y, 0],
            0,
            now,
            || random.next().unwrap_or_default(),
            |_, _| 0,
        );
        assert_eq!(
            selected.map(|slot| m.data.skills[slot].index),
            expected,
            "HP {hp}, X {dx}, random {roll}"
        );
    }
    // 最后一轮由原树选出 Buff.act，实际推进到第 5 帧，检查三条独立能力。
    let mut local = actor(&pvf, 11, [x + 250, y, 0])?;
    local.runtime.hit_enabled = false;
    m.control.target = Some(Key::Character([0x111, 11]));
    m.switch(State::Attack(selected.unwrap()), now)?;
    for t in (now..=now + 3000).step_by(20) {
        advance(&mut battle, &room, &mut local, t)?;
        let m = &battle.monsters[0];
        if m.modified("[physical attack]", 100) == 120 {
            assert_eq!(m.modified("[move speed]", 100), 120);
            assert_eq!(m.modified("[physical defense]", 100), 70);
            return Ok(());
        }
    }
    anyhow::bail!("塞斯奇未在 Buff.act 第五帧应用物理攻击力附加")
}

#[path = "charnak_native_slots.rs"]
mod charnak_native_slots;
