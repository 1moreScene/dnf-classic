//! 八番街常规怪物的受击事件、号令、受损换动作及投梯分支。
use super::super::fortress_ai::room as street_room;
use super::*;

/// 保留角色在怪物当前攻击区域内。用真实房间时钟更新目标、AI、动作及其子对象。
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
