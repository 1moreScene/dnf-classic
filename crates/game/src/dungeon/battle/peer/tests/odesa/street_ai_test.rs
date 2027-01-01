//! 八番街常规怪物的受击事件、号令、受损换动作及投梯分支。
use super::super::fortress_ai::room as street_room;
use super::*;

/// 将角色放在指定位置附近的通行点。用真实房间时钟更新目标、AI、动作及其子对象。
fn street_tick(
    pvf: &Archive,
    room: &Room,
    b: &mut Battle,
    p: &mut PlayerCharacter,
    particles: &mut crate::particle_scene::ParticleScene,
    now: i32,
    point: [i32; 3],
) -> Result<()> {
    let point = super::super::fortress_ai::place_player(room, p, [point[0], point[1]])?;
    p.runtime.hit_enabled = false;
    p.runtime.resources.now_ms = now;
    p.objects.install_scene(
        [0x111, 11],
        false,
        Arc::from([super::super::candidate_test::character(11, 0, point)]),
    );
    b.update(p, &room.collision, now, &[])?;
    b.resolve_monster_summons(pvf, &room.collision, p, particles, now)?;
    b.finish_solo_frame()
}

/// 王者首房按原摆放同时更新六名护卫。玩家先在出生区等待，再向右靠近，期间不攻击或指定目标。
#[test]
fn odesa_guard_vision_and_pursuit() -> Result<()> {
    let (pvf, room, mut b) = street_room(60, 11100, &[], 3)?;
    b.install_control(11, None, 0);
    let mut p = actor(pvf, 11, [130, 315, 0])?;
    p.runtime.damage.random.borrow_mut().seed = 79;
    let mut particles = crate::particle_scene::ParticleScene::default();
    assert_eq!(b.monsters.len(), 6);
    let mut initial = [[0; 3]; 6];
    for m in &b.monsters {
        assert_eq!(m.info.monster_index, 61300);
        let [x, y, _] = m.position();
        initial[usize::from(m.info.list_index)] = m.position();
        assert!(m.sees([x - 559, y, 0]));
        assert!(!m.sees([x - 560, y, 0]));
    }
    let mut first_target = [None; 6];
    let mut first_pursuit = [None; 6];
    for now in (0..=12000).step_by(20) {
        let x = if now <= 6000 { 130 } else { 220 };
        street_tick(pvf, &room, &mut b, &mut p, &mut particles, now, [x, 315, 0])?;
        assert_eq!(p.runtime.position(), [x, 315, 0]);
        for m in &b.monsters {
            let row = usize::from(m.info.list_index);
            if now < 1000 {
                assert_eq!(
                    m.position(),
                    initial[row],
                    "首次落点前移动，行 {row}，{now} ms"
                );
                assert_eq!(
                    m.control.target, None,
                    "脚本搜索覆盖基类，行 {row}，{now} ms"
                );
            }
            if m.script_target() == Some(crate::action::Key::Character([0x111, 11])) {
                first_target[row].get_or_insert((now, m.destination_mode));
                if m.position()[0] < initial[row][0] {
                    first_pursuit[row].get_or_insert(now);
                }
            }
            // 547560 → 7AB290 在第一个站位只有行 1、3、4 的护卫能选中角色。
            if now <= 6000 && matches!(row, 0 | 2 | 5) {
                assert_eq!(m.script_target(), None, "行 {row}，{now} ms");
                assert_eq!(m.position(), initial[row], "行 {row}，{now} ms");
            }
        }
    }
    eprintln!(
        "11100 初始位置 {initial:?}，首次选敌时刻及目的地模式 {first_target:?}，首次向左移动 {first_pursuit:?}"
    );
    for row in 0..6 {
        let window = if matches!(row, 0 | 2 | 5) {
            6500..=12000
        } else {
            1000..=6000
        };
        assert_eq!(
            first_target[row].map(|v| v.0),
            Some(if matches!(row, 0 | 2 | 5) { 6020 } else { 0 }),
            "行 {row}"
        );
        assert!(
            first_pursuit[row].is_some_and(|t| window.contains(&t)),
            "行 {row}"
        );
    }
    Ok(())
}

/// 从 13h 的碰撞结果发动本体受击通知。模拟两次独立攻击，每次由角色历史表登记受体。
fn street_contact(
    b: &mut Battle,
    p: &mut PlayerCharacter,
    row: usize,
    now: i32,
    stuck: bool,
    damage: i32,
) -> Result<()> {
    let m = &mut b.monsters[row];
    let [x, y, z] = m.position();
    p.runtime.resources.now_ms = now;
    p.runtime.resources.motions.hit_history.reset_for_attack();
    p.runtime.resources.motions.attack = AttackInfo {
        absolute_damage: damage,
        ignore_defense: true,
        damage_reaction: 0,
        hit_integer: 0,
        ..Default::default()
    };
    let packet = crate::global::network::SendHitObjectPacket(
        p,
        [0x111, 11],
        m.identity(),
        CollisionBox::from_bounds([x, y, z + 30, 1, 1, 1]),
        stuck,
    );
    assert_eq!(m.master(), Some(11));
    assert!(m.receive_attack(p, &packet, true, &b.rules, &mut b.effects, None)?);
    assert!(!m.receive_attack(p, &packet, true, &b.rules, &mut b.effects, None)?);
    Ok(())
}

/// 61303 的前两档纵向范围只有 15 和 30，纵向差 60 时应投梯。还要走到第 4 帧创建 8002。
#[test]
fn odesa_street_ai_ladder() -> Result<()> {
    let (pvf, room, mut b) = street_room(60, 11107, &[0], 0)?;
    assert_eq!(b.monsters[0].info.monster_index, 61303);
    b.install_control(11, None, 0);
    let mut p = actor(pvf, 11, b.monsters[0].position())?;
    p.runtime.damage.random.borrow_mut().seed = 79;
    let mut particles = crate::particle_scene::ParticleScene::default();
    let mut entered = false;
    for now in (0..=30000).step_by(20) {
        let [x, y, _] = b.monsters[0].position();
        // 原行靠近背景边缘。先检查四个斜向的真实站位，不能用越界坐标满足投梯范围。
        let foot = p.runtime.collision_footprint();
        let pos = [
            [x - 60, y + 60, 0],
            [x + 60, y + 60, 0],
            [x - 60, y - 60, 0],
            [x + 60, y - 60, 0],
        ]
        .into_iter()
        .find(|&position| {
            room.collision.can_place_character(
                &crate::world::CollisionFootprint { position, ..foot },
                p.runtime.floating_height,
                &[],
            )
        })
        .unwrap_or([x - 60, y + 60, 0]);
        street_tick(pvf, &room, &mut b, &mut p, &mut particles, now, pos)?;
        let m = &b.monsters[0];
        if !entered && matches!(m.state,State::Attack(slot) if m.data.skills[slot].index == 2) {
            let [px, py, _] = p.runtime.position();
            eprintln!("61303 {now} ms 位置 {x},{y} 目标 {px},{py}");
            assert!((px - x).abs() <= 100 && (31..=90).contains(&(py - y).abs()));
            entered = true;
        }
        if m.objects
            .instances
            .iter()
            .any(|o| o.definition.index == 8002)
        {
            assert!(entered);
            eprintln!("61303 纵距 60 → 2 → 8002，{now} ms");
            return Ok(());
        }
    }
    anyhow::bail!("61303 投梯未创建 8002, entered={entered}")
}

/// 西切夫第一次受击先扣血，第二次受击从 7ACCE0 读取此前的 HP。护卫按原 AI 消费号令。
#[test]
fn odesa_street_ai_order() -> Result<()> {
    let (pvf, room, mut b) = street_room(60, 11103, &[0, 5], 0)?;
    assert_eq!(b.monsters[0].info.monster_index, 61300);
    assert_eq!(b.monsters[1].info.monster_index, 56303);
    b.install_control(11, None, 0);
    let point = b.monsters[1].position();
    let mut p = actor(pvf, 11, point)?;
    p.runtime.damage.random.borrow_mut().seed = 135;
    let max = b.monsters[1].max_hp();
    street_contact(&mut b, &mut p, 1, 2000, false, max / 10)?;
    let injured = b.monsters[1].hp;
    assert!(injured > 0 && injured <= max * 99 / 100, "{injured}/{max}");
    assert!(!matches!(b.monsters[1].state, State::Attack(_)));
    street_contact(&mut b, &mut p, 1, 2020, false, max / 10)?;
    let m = &b.monsters[1];
    assert!(
        matches!(m.state, State::Attack(slot) if m.data.skills[slot].index == 2),
        "{:?} hp={}/{}",
        m.state,
        m.hp,
        max
    );
    assert_eq!(m.hp, injured);
    let mut particles = crate::particle_scene::ParticleScene::default();
    let mut ordered = false;
    let mut entered = false;
    for now in (2020..=9000).step_by(20) {
        let at = b.monsters[0].position();
        street_tick(pvf, &room, &mut b, &mut p, &mut particles, now, at)?;
        let m = &b.monsters[0];
        ordered |= m.order.as_ref().is_some_and(|cmd| cmd.command == 1);
        if matches!(m.state,State::Attack(slot) if m.data.skills[slot].index==1) {
            assert!(ordered);
            entered = true;
        }
        if m.statuses
            .as_ref()
            .is_some_and(|s| s.has(crate::character::active_status::ActiveStatus::Haste))
        {
            assert!(entered);
            eprintln!("56303 受击 → 2 → 命令 1 → 61300 选 1 → 加速，{now} ms");
            return Ok(());
        }
    }
    anyhow::bail!("西切夫号令后未进入护卫加速，ordered={ordered}, entered={entered}")
}

/// 麦吉的 [hit] 只在未 STUCK 时为 1，随机值通过后由事件树进入反击，第 1 帧创建子弹。
#[test]
fn odesa_street_ai_revenge() -> Result<()> {
    let (pvf, room, mut b) = street_room(60, 11118, &[4], 0)?;
    assert_eq!(b.monsters[0].info.monster_index, 56301);
    b.install_control(11, None, 0);
    let m = &mut b.monsters[0];
    let [x, y, _] = m.position();
    let pt = [x + 60, y, 0];
    let mut p = actor(pvf, 11, pt)?;
    p.runtime.damage.random.borrow_mut().seed = 135;
    let before = m.hp;
    street_contact(&mut b, &mut p, 0, 2000, true, 10)?;
    assert!(!matches!(b.monsters[0].state, State::Attack(_)));
    assert_eq!(b.monsters[0].hp, before);
    street_contact(&mut b, &mut p, 0, 2020, false, 10)?;
    let m = &b.monsters[0];
    assert!(
        matches!(m.state,State::Attack(slot) if m.data.skills[slot].index==1),
        "{:?}",
        m.state
    );
    assert_eq!(m.hp, before);
    let mut particles = crate::particle_scene::ParticleScene::default();
    for now in (2020..=4020).step_by(20) {
        street_tick(pvf, &room, &mut b, &mut p, &mut particles, now, pt)?;
        let m = &b.monsters[0];
        if m.objects
            .instances
            .iter()
            .any(|o| o.definition.index == 8005)
        {
            assert!(matches!(m.state,State::Attack(slot) if m.data.skills[slot].index==1));
            eprintln!("56301 受击 → 1 → 8005，{now} ms");
            return Ok(());
        }
    }
    anyhow::bail!("麦吉反击未发射 8005")
}

/// 从实际扣血和受击反应到破损动作。碉堡的 Damage2 无触发器，连击时由原受击逻辑交替使用两份 ACT。
#[test]
fn odesa_street_ai_broken() -> Result<()> {
    for (map, row, threshold) in [(11113, 0, 33), (11122, 3, 50)] {
        let (pvf, room, mut b) = street_room(60, map, &[row], 0)?;
        assert_eq!(
            b.monsters[0].info.monster_index,
            if map == 11113 { 61306 } else { 61305 }
        );
        b.install_control(11, None, 0);
        let m = &mut b.monsters[0];
        let pt = m.position();
        let mut p = actor(pvf, 11, pt)?;
        let attack = AttackInfo {
            damage_reaction: 1,
            hit_integer: 0,
            ..Default::default()
        };
        m.apply_damage(
            m.hp - m.max_hp() * threshold / 100,
            Some(11),
            &attack,
            MovementDirection::Right,
            500,
            100,
        )?;
        if map == 11122 && matches!(m.state, State::Knockback(1)) {
            m.apply_damage(1, Some(11), &attack, MovementDirection::Right, 500, 101)?;
        }
        assert!(
            matches!(m.state, State::Knockback(_)),
            "{map} {:?}",
            m.state
        );
        let mut particles = crate::particle_scene::ParticleScene::default();
        let mut entered = false;
        for now in (120..=1400).step_by(20) {
            street_tick(pvf, &room, &mut b, &mut p, &mut particles, now, pt)?;
            let m = &b.monsters[0];
            entered |= matches!(m.state,State::Attack(slot) if m.data.skills[slot].index==1);
            if m.action_files.len() == 4 {
                break;
            }
        }
        assert!(entered, "{map} 未进入破损槽");
        assert_eq!(b.monsters[0].action_files.len(), 4, "{map}");
        eprintln!(
            "{} 受击至 {threshold}% → 1 → 四份动作切换",
            b.monsters[0].info.monster_index
        );
    }
    Ok(())
}

/// 原指令 7AC972 先算旧目标的落点，7AC995 和 7AC9DB 后搜索。用错开的帧排除基类每秒重选。
#[test]
fn odesa_script_search_destination_order() -> Result<()> {
    use crate::action::Key;
    let (pvf, room, mut b, _) = odesa(11100, 2, 55)?;
    b.install_control(11, None, 0);
    let [x, y, _] = b.monsters[0].position();
    let key = Key::Character([0x111, 11]);
    let mut p = actor(pvf, 11, [x - 559, y, 0])?;
    p.runtime.hit_enabled = false;
    let half = p.runtime.footprint[0] / 2;
    for now in [0, 499, 500, 700, 999, 1000, 1001] {
        p.effects.camouflaged = (700..=1000).contains(&now);
        p.runtime.resources.now_ms = now;
        b.update(&mut p, &room.collision, now, &[])?;
        let m = &b.monsters[0];
        assert_eq!(m.action_target(), (now != 1000).then_some(key), "{now}");
        assert_eq!(m.instance_candidate().ai_target, m.action_target());
        assert_eq!(m.control.target, None, "{now}");
        assert!(m.sync.targets.is_empty());
        assert_eq!(m.route.has_destination(), now >= 500);
        if now < 500 {
            assert_eq!(m.destination_mode, None);
        } else {
            assert_eq!(m.destination_mode, Some(0));
            let goal = if now == 500 || now == 700 || now == 999 {
                x
            } else {
                x - 559 + half
            };
            assert_eq!(m.route.destination(m.position())[..2], [goal, y], "{now}");
        }
    }
    Ok(())
}

/// 目标恰好在落点钟到期时入界，搜索不能把新坐标倒灌给已结束的本轮落点计算。
#[test]
fn odesa_script_search_at_deadline() -> Result<()> {
    let (pvf, room, mut b, _) = odesa(11100, 2, 55)?;
    b.install_control(11, None, 0);
    let [x, y, _] = b.monsters[0].position();
    let mut p = actor(pvf, 11, [x - 560, y, 0])?;
    p.runtime.hit_enabled = false;
    for now in [0, 500, 999, 1000, 1499, 1500] {
        if now == 1000 {
            p = actor(pvf, 11, [x - 559, y, 0])?;
            p.runtime.hit_enabled = false;
        }
        p.runtime.resources.now_ms = now;
        b.update(&mut p, &room.collision, now, &[])?;
        let m = &b.monsters[0];
        assert_eq!(m.script_target().is_some(), now >= 1000, "{now}");
        assert_eq!(m.route.has_destination(), now == 1500, "{now}");
        if now < 1500 {
            assert_eq!(m.position(), [x, y, 0]);
        } else {
            assert_eq!(
                m.route.destination(m.position())[..2],
                [x - 559 + p.runtime.footprint[0] / 2, y]
            );
        }
    }
    Ok(())
}

/// 同分按世界登记顺序选中 11。观察席本机角色是 22，收到基类 20h 也不改脚本目标。
#[test]
fn odesa_script_search_peer() -> Result<()> {
    use crate::action::Key;
    use dnf_protocol::peer::MonsterTargetPacket;
    for (local, remote) in [(11, 22), (22, 11)] {
        let (pvf, room, mut b, group) = odesa(11100, 2, 55)?;
        b.install_control(local, Some(group), 0);
        let [x, y, _] = b.monsters[0].position();
        let mut a = actor(pvf, local, [x - 250, y, 0])?;
        let other = actor(pvf, remote, [x - 250, y, 0])?;
        a.runtime.hit_enabled = false;
        b.update(&mut a, &room.collision, 0, &[&other])?;
        let m = &b.monsters[0];
        assert_eq!(m.script_target(), Some(Key::Character([0x111, 11])));
        assert_eq!(m.control.target, None);
        assert!(m.sync.targets.is_empty());
        if local == 22 {
            let packet = MonsterTargetPacket {
                identity: m.identity(),
                target: [0x111, 22],
            };
            assert!(b.receive_monster_target(11, packet, &[&a, &other], 1));
            let m = &b.monsters[0];
            assert_eq!(m.control.target, Some(Key::Character([0x111, 22])));
            assert_eq!(m.action_target(), Some(Key::Character([0x111, 11])));
            assert!(m.sync.targets.is_empty());
        }
    }
    Ok(())
}

/// 34h 指定目标到期前参与本轮目的地计算，周期搜索仍可改写其下的脚本目标。离队仅撤销引用。
#[test]
fn odesa_script_search_command_lifetime() -> Result<()> {
    use crate::action::Key;
    use dnf_protocol::peer::SummonCommand;
    let (pvf, room, mut b, group) = odesa(11100, 2, 55)?;
    b.install_control(11, Some(group), 0);
    let owner = b.monsters[0].identity();
    let [x, y, _] = b.monsters[0].position();
    let mut a = actor(pvf, 11, [x - 150, y, 0])?;
    let mut remote = actor(pvf, 22, [x - 350, y, 0])?;
    a.runtime.hit_enabled = false;
    remote.effects.camouflaged = true;
    let focus = Key::Character([0x111, 22]);
    let local = Key::Character([0x111, 11]);
    let cmd = |id| SummonCommand::Etc {
        command: 1,
        duration: 1000,
        focus: Some([0x111, id]),
    };
    b.publish_ai_command(None, owner, cmd(22), 0);
    for now in [0, 500, 999, 1000] {
        a.runtime.resources.now_ms = now;
        b.update(&mut a, &room.collision, now, &[&remote])?;
        let m = &b.monsters[0];
        assert_eq!(m.ai_events.target, (now >= 500).then_some(local), "{now}");
        assert_eq!(
            m.script_target(),
            Some(if now < 1000 { focus } else { local })
        );
        assert_eq!(m.order.is_some(), now < 1000);
    }
    let m = &b.monsters[0];
    assert_eq!(
        m.route.destination(m.position())[..2],
        [x - 350 + remote.runtime.footprint[0] / 2, y]
    );
    b.publish_ai_command(None, owner, cmd(22), 1001);
    assert_eq!(b.monsters[0].script_target(), Some(focus));
    b.retain_control(None);
    assert_eq!(b.monsters[0].script_target(), Some(local));
    assert_eq!(b.monsters[0].order.as_ref().unwrap().command, 1);
    b.publish_ai_command(None, owner, cmd(99), 1002);
    assert_eq!(b.monsters[0].script_target(), Some(local));
    assert_eq!(b.monsters[0].order.as_ref().unwrap().command, 1);
    Ok(())
}

/// 7AC995 在攻击中仍补空目标。用 61714 的原权重确认最近攻击者加分与默认距离偏好分开。
#[test]
fn monster_script_search_busy_and_bonus() -> Result<()> {
    use crate::action::Key;
    let (pvf, maps) = super::super::fortress_ai::archive();
    for id in [61300, 61714] {
        let (room, mut b, group) = placement_with_maps(pvf, maps, 11100, 2, 55)?;
        let info = MapMonster {
            monster_index: id,
            ..b.monsters[0].info.clone()
        };
        let template = Template::load(
            pvf,
            &maps.monster_resources.paths,
            &info,
            &maps.monster_tables,
            &maps.monster_resources,
            Origin::Map(room.monster_difficulty, 0),
        )?;
        let [x, y, z] = b.monsters[0].position();
        b.monsters[0] = Monster::spawn(Arc::new(template), info, [x, y, z], true, 0)?;
        b.install_control(11, Some(group), 0);
        let mut a = actor(pvf, 11, [x - 150, y, 0])?;
        let other = actor(pvf, 22, [x - 350, y, 0])?;
        a.runtime.hit_enabled = false;
        let m = &mut b.monsters[0];
        assert_ne!(m.team(), a.runtime.combat_team());
        m.probe_attack(m.data.skills[0].index, 0)?;
        m.record_active_attacker(Some([0x111, 22]));
        b.update(&mut a, &room.collision, 0, &[&other])?;
        let m = &b.monsters[0];
        assert_eq!(
            m.script_target(),
            Some(Key::Character([0x111, if id == 61300 { 11 } else { 22 }])),
            "{id}"
        );
        assert_eq!(m.control.target, None);
        assert!(m.sync.targets.is_empty());
        assert!(!m.route.has_destination());
    }
    Ok(())
}
