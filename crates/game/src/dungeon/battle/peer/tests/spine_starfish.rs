//! 两张实际地图中章鱼王与吞噬者的原攻击槽、对象回调和 05/16h 校验。
use super::*;
use crate::character::active_status::ActiveStatus;

/// 按原图摆放行生成测试房间，保留领主种类与同族、教徒两种真实受体。
fn pair(king: bool) -> Result<(&'static Archive, Room, Battle, Battle)> {
    starfish_room(king, false)
}

/// 4011 第 2 行可以在第 0 行和吞噬者之间拦截，按原摆放行附加真实教徒。
fn starfish_room(
    king: bool,
    interceptor: bool,
) -> Result<(&'static Archive, Room, Battle, Battle)> {
    let (map, first, second, index, other) = if king {
        (3818, 4, 5, 251, 250)
    } else {
        (4011, 1, 0, 253, 260)
    };
    let (pvf, maps) = spine::catalog();
    let (mut room, _, group) = placement_with_maps(pvf, maps, map, first, 37)?;
    room.monster_difficulty.dungeon_index = Some(if king { 25 } else { 26 });
    let MapInfo::Create(info) = &mut room.start.info else {
        unreachable!()
    };
    assert_eq!(info.monsters[0].monster_index, index);
    if king {
        info.monsters[0].monster_type = 3;
    }
    let mut row = info.monsters[0].clone();
    row.list_index = second;
    row.monster_unique_id += 1;
    row.monster_type = 0;
    row.monster_index = other;
    if king {
        row.monster_level = 35;
    }
    info.monsters.push(row);
    if interceptor {
        let mut extra = info.monsters[1].clone();
        extra.list_index = 2;
        extra.monster_unique_id += 1;
        assert_eq!(
            maps.maps[&map]
                .map
                .dungeon
                .placement(extra.list_index)
                .unwrap()
                .index,
            260
        );
        info.monsters.push(extra);
    }
    let mut host = Battle::load(pvf, maps, &room, false, 0)?;
    let mut peer = Battle::load(pvf, maps, &room, false, 0)?;
    for (b, id) in [(&mut host, 11), (&mut peer, 22)] {
        b.install_control(id, Some(group.clone()), 0);
        assert!(b.monsters.iter().all(|m| m.master() == Some(11)));
    }
    Ok((pvf, room, host, peer))
}

/// 8305E0 蓄力只挂 ETC 四，进入 ETC 五后才反射、滚动、清命中和播放声组。
#[test]
fn spine_starfish_roll() -> Result<()> {
    let (pvf, room, mut host, mut peer) = pair(true)?;
    let mut actor = actor(pvf, 11, [50, 50, 0])?;
    let m = &mut host.monsters[0];
    let map = &room.collision;
    m.probe_attack(5, 0)?;
    let mut packets = vec![];
    m.collect([0x111, 11], [0; 2], 0, &mut packets)?;
    assert_eq!(packets[0].opcode, SET_STATE);
    let mut motion = false;
    for msg in &packets {
        let Some(event) = ObjectMessage::decode(msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
        else {
            continue;
        };
        if matches!(event, ObjectMessage::State(_) | ObjectMessage::Motion(_)) {
            motion |= matches!(event, ObjectMessage::Motion(_));
            assert!(peer.receive_object(11, event, map)?);
        }
    }
    assert!(motion);
    let mut random = crate::random::SeededRandom { seed: 42 };
    for (b, controller) in [(&mut host, true), (&mut peer, false)] {
        let m = &mut b.monsters[0];
        assert_eq!(m.position()[2], 30);
        assert!(!m.attached.is_empty());
        let mut advance = |m: &mut Monster, now| {
            m.advance_land_roll(map, now, 10, &mut vec![], controller, &mut random)
        };
        assert!(!advance(m, 1999)?);
        assert!(!m.can_reflect_projectile());
        assert!(!advance(m, 2000)?);
        assert_eq!(m.attack_motion.extra, Some(5));
        assert!(m.can_reflect_projectile() && m.attached.is_empty());
        assert!(
            m.native
                .sound_groups
                .contains(&(0x10, Some("MOVING_ATTACK_LOOP")))
        );
        m.consumed = true;
        advance(m, 3427)?;
        assert!(m.consumed);
        advance(m, 3428)?;
        assert!(!m.consumed);
        if controller {
            let axes = m.attack_motion.axes.unwrap();
            assert_eq!(axes[0].velocity.abs(), m.movement_rate() as f32);
            assert_eq!(m.right, axes[0].velocity > 0.);
            assert_eq!(
                axes[1].velocity.abs(),
                (f64::from(m.movement_rate()) * f64::from(0.35_f32)).trunc() as f32
            );
        }
        assert!(!advance(m, 11999)?);
        assert_eq!(advance(m, 12000)?, controller);
        if !controller {
            m.switch(State::Waiting, 12000)?;
        }
        assert!(m.native.sound_groups.contains(&(0x10, None)));
    }
    let m = &mut host.monsters[0];
    m.probe_attack(6, 13000)?;
    m.start_bite([0x111, 11], 13000)?;
    assert_eq!(m.attack_motion.extra, Some(6));
    assert!(m.attack_body().frame_attacks.contains_key(&0));
    m.starfish_blind(&mut actor)?;
    assert!(!actor.runtime.has_active_status(ActiveStatus::Blind));
    m.probe_attack(0, 14000)?;
    m.start_bite([0x111, 11], 14000)?;
    m.starfish_blind(&mut actor)?;
    assert!(actor.runtime.has_active_status(ActiveStatus::Blind));
    Ok(())
}

/// 82F810 跨状态保留严格的检查间隔；强化给非王同族整组覆盖，两席退出槽八均执行。
#[test]
fn spine_starfish_ink_channel() -> Result<()> {
    let (pvf, room, mut host, mut peer) = pair(true)?;
    let [x, y, _] = host.monsters[0].position();
    let mut local = actor(pvf, 11, [x + 10, y, 0])?;
    let mut remote = actor(pvf, 22, [x + 10, y, 0])?;
    let m = &mut host.monsters[0];
    peer.monsters[0].king_contact(false, false, 1, || 6);
    assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), &room.collision)?);
    assert!(!peer.monsters[0].king_next_attack(1)?);
    m.king_contact(false, true, 1, || 7);
    assert!(!m.king_next_attack(1)?);
    m.king_contact(false, true, 1, || 6);
    assert!(m.king_next_attack(10)? && m.starfish_slot(7));
    assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), &room.collision)?);
    let status_count = |p: &PlayerCharacter| p.runtime.resources.statuses.active().count();
    peer.resolve_starfish(0, &mut remote, 10, false)?;
    assert_eq!(status_count(&remote), 0);
    host.resolve_starfish(0, &mut local, 10, true)?;
    assert_eq!(status_count(&local), 1);
    host.resolve_starfish(0, &mut local, 2010, true)?;
    assert_eq!(status_count(&local), 1);
    host.resolve_starfish(0, &mut local, 2011, true)?;
    assert_eq!(status_count(&local), 2);
    assert!(!local.particles.particles.is_empty());
    let map = &room.collision;
    let m = &mut host.monsters[0];
    m.switch(State::Waiting, 2100)?;
    m.hp -= 1;
    for t in [2200, 3200, 4200] {
        let m = &mut host.monsters[0];
        assert!(m.king_next_attack(t)? && m.starfish_slot(8));
        assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
        m.switch(State::Waiting, t + 10)?;
        assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
        host.resolve_starfish(0, &mut local, t + 10, true)?;
        peer.resolve_starfish(0, &mut remote, t + 10, false)?;
        for b in [&host, &peer] {
            assert!(b.monsters[0].changes.is_empty());
            assert_eq!(b.monsters[1].changes.len(), 1);
        }
    }
    assert!(!host.monsters[0].king_next_attack(5200)?);
    Ok(())
}

/// 第一次咬击和物理 STUCK 独立抽取。普通子代采用 16h，不得复制章鱼王生命。
#[test]
fn spine_starfish_spawn() -> Result<()> {
    let (pvf, room, mut host, mut peer) = pair(true)?;
    let mut local = actor(pvf, 11, [10, 10, 0])?;
    let m = &mut host.monsters[0];
    m.king_contact(true, true, 0, || 14);
    m.king_contact(true, true, 0, || 15);
    m.king_contact(true, false, 0, || panic!("观察席抽取"));
    m.king_first_bite(|| 19);
    m.king_first_bite(|| 20);
    let map = &room.collision;
    let mut scene = death::DeathScene::load(pvf)?;
    host.resolve_monster_summons(pvf, map, &mut local, &mut scene.scene, 10)?;
    assert_eq!(host.monsters.len(), 4);
    let mut count = 0;
    for msg in &host.summons.created {
        assert_eq!(msg.opcode, SUMMON_MONSTER);
        let p = SummonPacket::decode_body(&msg.body)?;
        let mut bad = p.clone();
        bad.monsters[0].index = 251;
        assert!(!peer.receive_summon(pvf, map, &local, bad, 10)?);
        assert!(peer.receive_summon(pvf, map, &local, p.clone(), 10)?);
        assert!(!peer.receive_summon(pvf, map, &local, p, 10)?);
        count += 1;
    }
    assert_eq!(count, 2);
    host.monsters[0].die()?;
    host.resolve_monster_summons(pvf, map, &mut local, &mut scene.scene, 20)?;
    assert_eq!(host.monsters.len(), 4);
    Ok(())
}

/// 4011 同队教徒在低血时被选定。接收者拒绝错误身份和重复 17，受体控制端置零后恢复本体。
#[test]
fn spine_starfish_devourer() -> Result<()> {
    check_devourer(false)
}

/// 受体和吞噬者由不同席控制，初次松口和换主基准不能重复置零或重启恢复。
#[test]
fn spine_starfish_devourer_transfer() -> Result<()> {
    check_devourer(true)
}

/// 对同一组实际攻击动作分别运行同席与分席结算。
fn check_devourer(transfer: bool) -> Result<()> {
    let (pvf, room, mut host, mut peer) = pair(false)?;
    let map = &room.collision;
    let [x, y, _] = host.monsters[0].position();
    let mut local = actor(pvf, 11, [x + 250, y, 0])?;
    for b in [&mut host, &mut peer] {
        let m = &mut b.monsters[0];
        m.hp = m.max_hp() / 4;
        b.monsters[1].set_attack_position([x + 20, y, 0]);
    }
    let mut state = None;
    for now in (0..=2000).step_by(20) {
        host.update(&mut local, map, now, &[])?;
        if let Some(p) = host.monsters[0].take_prey_state(false) {
            state = Some(p);
            break;
        }
    }
    let state = state.context("未选择教徒")?;
    assert_eq!(state.state, 19);
    let mut bad = state.clone();
    bad.arguments[1] += 1;
    assert!(!peer.receive_object(11, ObjectMessage::State(bad), map)?);
    assert!(!peer.receive_object(22, ObjectMessage::State(state.clone()), map)?);
    assert!(peer.receive_object(11, ObjectMessage::State(state.clone()), map)?);
    assert!(!peer.receive_object(11, ObjectMessage::State(state), map)?);
    let [m, prey] = host.monsters.as_mut_slice() else {
        unreachable!()
    };
    m.probe_attack(2, 2100)?;
    assert!(m.devourer_contact(prey, true, 2100)?);
    assert_eq!(prey.state, State::Held);
    let p = m.state_packet();
    assert_eq!(p.state, 17);
    assert!(peer.receive_object(11, ObjectMessage::State(p.clone()), map)?);
    assert!(!peer.receive_object(11, ObjectMessage::State(p.clone()), map)?);
    let replica = &mut peer.monsters[0];
    replica.last = Some(2110);
    replica.set_master(None, 2110);
    replica.set_master(Some(11), 2111);
    let started = replica.attack_motion.started;
    assert!(peer.receive_object(11, ObjectMessage::State(p), map)?);
    assert_eq!(peer.monsters[0].attack_motion.started, started);
    if transfer {
        host.monsters[1].set_master(Some(22), 2100);
        peer.monsters[1].set_master(Some(22), 2100);
    }
    for now in (2100..=6000).step_by(20) {
        host.update(&mut local, map, now, &[])?;
        if host.monsters[0].state_packet().state == 18 {
            break;
        }
    }
    if transfer {
        let prey = &mut host.monsters[1];
        assert!(prey.hp > 0 && prey.starfish.devoured);
        prey.set_master(Some(11), 6010);
        prey.take_control(6010)?;
    } else {
        let change = host.monsters[1].hp_change().unwrap();
        assert!(peer.receive_object(11, ObjectMessage::Hp(change), map)?);
    }
    assert_eq!(host.monsters[1].hp, 0);
    // BD3C60 从种子 1 依次返回 41、18467、6334。吞噬的特殊统计在接管后仍生效。
    let prey = &host.monsters[1];
    let cmd = host.death_command(&prey.info, u16::MAX, 1)?;
    let base = prey.max_hp() as u32 + 41;
    assert_eq!(cmd.values, [0, 0, base + 67, (base / 300).max(1)]);
    assert_eq!(cmd.random, 6334);
    assert_eq!(dnf_protocol::dungeon::DieMonster::parse(&cmd.body()?)?, cmd);
    let m = &mut host.monsters[0];
    let release = m.state_packet();
    assert_eq!(release.state, 18);
    assert!(peer.receive_object(11, ObjectMessage::State(release.clone()), map)?);
    assert_eq!(peer.monsters[1].hp, 0);
    assert!(!peer.receive_object(11, ObjectMessage::State(release.clone()), map)?);
    peer.reset_peer();
    assert!(peer.receive_object(11, ObjectMessage::State(release), map)?);
    assert_eq!(peer.monsters[0].native_multipliers.get(&11), Some(&1.5));
    assert_eq!(m.native_multipliers.get(&11), Some(&1.5));
    assert!(!m.recovery.is_empty());
    m.probe_attack(3, 6100)?;
    assert!(m.can_reflect_projectile());
    assert_eq!(m.attack_motion.axes.unwrap()[0].velocity.abs(), 400.);
    Ok(())
}

/// 经原始传输栈重放本行 04/05 与资源变化，返回控制席本帧实际公布的怪物攻击。
fn relay_action(
    m: &mut Monster,
    peer: &mut Battle,
    map: &CNRDMap,
    now: i32,
) -> Result<Option<i32>> {
    let mut packets = vec![];
    m.collect([0x111, 11], [0; 2], now, &mut packets)?;
    let mut attack = None;
    if !packets.is_empty() {
        for message in transfer(0, packets)? {
            let Some(p) =
                ObjectMessage::decode(&message, [0; 2], [0x111, 11], |id| peer.motion(id))?
            else {
                continue;
            };
            if let ObjectMessage::State(state) = &p
                && state.state == 8
            {
                attack = Some(state.arguments[0]);
            }
            assert!(
                peer.receive_object(11, p, map)?,
                "{} 时间 {now} 控制席 {:?} 观察席 {:?} 消息 {message:?}",
                m.info.monster_index,
                m.state,
                peer.monsters[0].state
            );
        }
    }
    Ok(attack)
}

/// 3818、4011 保留原表开放位。实际进入地滚、跳滚或飞扑后，在观察席核对攻击和移动状态。
#[test]
fn spine_starfish_natural_common() -> Result<()> {
    let (pvf, maps) = spine::catalog();
    for (dungeon, map, row, level, id) in [
        (25, 3818, 5, 35, 250),
        (25, 3818, 3, 35, 252),
        (26, 4011, 1, 37, 253),
    ] {
        let (mut room, _, group) = placement_with_maps(pvf, maps, map, row, level)?;
        room.monster_difficulty.dungeon_index = Some(dungeon);
        let mut host = Battle::load(pvf, maps, &room, false, 0)?;
        let mut peer = Battle::load(pvf, maps, &room, false, 0)?;
        host.install_control(11, Some(group.clone()), 0);
        peer.install_control(22, Some(group), 0);
        assert_eq!(host.monsters[0].info.monster_index, id);
        let [x, y, _] = host.monsters[0].position();
        let mut local = actor(pvf, 11, [x + 50, y, 0])?;
        let mut other = actor(pvf, 22, [x - 400, y, 0])?;
        let mut slot = None;
        let mut moved = false;
        let mut start = None;
        for now in (0..=60000).step_by(20) {
            let m = &host.monsters[0];
            local.runtime.physics.axes[0].position =
                m.position[0] + if m.right { 50. } else { -50. };
            local.runtime.physics.axes[1].position = m.position[1];
            local.runtime.resources.now_ms = now;
            other.runtime.resources.now_ms = now;
            host.update(&mut local, &room.collision, now, &[])?;
            let m = &mut host.monsters[0];
            if let Some(index) = relay_action(m, &mut peer, &room.collision, now)? {
                slot = Some(index);
                start = Some(m.position());
            }
            peer.update(&mut other, &room.collision, now, &[&local])?;
            let copy = &peer.monsters[0];
            if let Some(i) = slot {
                assert_eq!(copy.state_packet().arguments, [i]);
                moved |= Some(copy.position()) != start;
                if moved {
                    break;
                }
            }
        }
        assert!(
            moved
                && matches!(
                    (id, slot),
                    (250, Some(0 | 1)) | (252, Some(1)) | (253, Some(3))
                ),
            "{id} 动作 {slot:?} 移动 {moved}"
        );
    }
    Ok(())
}

/// 3818 仅使用移动站位进入王的第 5 槽，实际攻击检查、蓄力、滚动与退出都由房间推进。
#[test]
fn spine_starfish_natural_land_roll() -> Result<()> {
    let (pvf, room, mut host, mut peer) = pair(true)?;
    let [x, y, _] = host.monsters[0].position();
    let mut local = actor(pvf, 11, [x + 160, y, 0])?;
    local.runtime.damage.random.borrow_mut().seed = 219;
    let mut remote = actor(pvf, 22, [x - 400, y, 0])?;
    let mut start = None;
    let mut rolling = None;
    let mut moved = false;
    let mut slots = Vec::new();
    for now in (0..=150000).step_by(20) {
        let m = &host.monsters[0];
        local.runtime.physics.axes[0].position = m.position[0] + if m.right { 165. } else { -165. };
        local.runtime.physics.axes[1].position = m.position[1] + 55.;
        local.runtime.resources.now_ms = now;
        host.update(&mut local, &room.collision, now, &[])?;
        remote.runtime.resources.now_ms = now;
        relay_action(&mut host.monsters[0], &mut peer, &room.collision, now)?;
        peer.update(&mut remote, &room.collision, now, &[&local])?;
        let m = &host.monsters[0];
        if let State::Attack(i) = m.state
            && slots.last() != Some(&m.data.skills[i].index)
        {
            slots.push(m.data.skills[i].index);
        }
        if m.starfish_slot(5) {
            let start = *start.get_or_insert(now);
            assert_eq!(m.position()[2], 30);
            assert!(peer.monsters[0].starfish_slot(5));
            if now - start > 2020 {
                assert_eq!(peer.monsters[0].attack_motion.extra, Some(5));
            }
            if m.attack_motion.extra == Some(5) {
                let (t, pos) = *rolling.get_or_insert((now, m.position()));
                assert!(t - start >= 2000);
                moved |= m.position() != pos;
            } else {
                assert!(!m.can_reflect_projectile());
            }
        } else if let Some((t, _)) = rolling {
            assert!(
                moved && now - t >= 10000,
                "滚动时间 {} 位移 {}",
                now - t,
                moved
            );
            return Ok(());
        }
    }
    anyhow::bail!(
        "王没完成地滚 {start:?} {rolling:?} {slots:?} {:?}",
        host.monsters[0].state
    )
}

/// 4011 实际同队 ATK 走 13 友方命中，禁止直接绑定或主动请求攻击槽。
#[test]
fn spine_starfish_natural_devourer() -> Result<()> {
    natural_prey(false)?;
    natural_prey(true)
}

/// 原目标进入射程后让另一名同队教徒穿过扑击路径，角色、技能、命中与后续状态均由战斗更新。
fn natural_prey(interceptor: bool) -> Result<()> {
    let (pvf, room, mut host, _) = starfish_room(false, interceptor)?;
    let actual = if interceptor { 2 } else { 1 };
    let mut crossed = false;
    let [x, y, _] = host.monsters[0].position();
    let mut local = actor(pvf, 11, [x - 150, y, 0])?;
    let mut other = actor(pvf, 22, [x - 430, y - 50, 0])?;
    let id = host.monsters[0].identity();
    let target = host.monsters[actual].identity();
    let m = &mut host.monsters[0];
    m.apply_damage(
        m.max_hp() * 3 / 4,
        Some(11),
        &AttackInfo::default(),
        facing(true),
        0,
        0,
    )?;
    host.monsters[1].set_attack_position([x + 28, y, 0]);
    let mut slots = vec![];
    let mut contacts = vec![];
    let mut held = false;
    for now in (0..=45000).step_by(10) {
        local.runtime.resources.now_ms = now;
        other.runtime.resources.now_ms = now;
        host.update(&mut local, &room.collision, now, &[&other])?;
        for p in std::mem::take(&mut host.hits) {
            if p.attacker == id && p.target == target {
                contacts.push(p.stuck);
            }
        }
        let m = &host.monsters[0];
        if let State::Attack(i) = m.state
            && slots.last() != Some(&m.data.skills[i].index)
        {
            slots.push(m.data.skills[i].index);
        }
        if m.bite_target() == Some(target) {
            held = true;
            assert_eq!(host.monsters[actual].state, State::Held);
        }
        if interceptor && !crossed && m.starfish_slot(2) {
            assert_eq!(
                m.control.target,
                Some(crate::action::Key::Monster(host.monsters[1].identity()))
            );
            let [tx, ty, _] = host.monsters[1].position();
            host.monsters[1].set_attack_position([tx, ty + 80, 0]);
            host.monsters[2].set_attack_position([tx, ty, 0]);
            crossed = true;
        }
        if host.monsters[actual].hp == 0 {
            break;
        }
    }
    let m = &host.monsters[0];
    assert!(
        slots.contains(&2)
            && contacts.contains(&false)
            && held
            && host.monsters[actual].starfish.devoured,
        "吞噬失败 {slots:?} {contacts:?} 抓住={held} 目标={:?} 位置={:?} 教徒={:?} 模式={} 生命={}/{}",
        m.control.target,
        m.position(),
        host.monsters[actual].position(),
        m.native_ai_mode.mode,
        m.hp,
        m.max_hp()
    );
    if interceptor {
        assert!(crossed && host.monsters[1].hp > 0);
    }
    assert_eq!(host.monsters[actual].hp, 0);
    assert_eq!(m.native_multipliers.get(&11), Some(&1.5));
    Ok(())
}

/// 以原角色普通攻击触发 82E4C0，不预置反击标志。跟踪完整 05 时序，连续的 8 也要接收。
#[test]
fn spine_starfish_natural_counter() -> Result<()> {
    use crate::character::input::LogicalKey;
    let (pvf, room, mut host, mut peer) = pair(true)?;
    let map = &room.collision;
    let [x, y, _] = host.monsters[0].position();
    let mut local =
        PlayerCharacter::load_job(pvf, 0, [(x - 46) as f32, y as f32, 0.], 0, 0, 37, 0)?;
    local.runtime.network_identity = Some([0x111, 11]);
    local.runtime.damage.clock = || 0;
    local.runtime.damage.random.borrow_mut().seed = 3;
    let mut remote = actor(pvf, 22, [x - 480, y - 50, 0])?;
    let max = host.monsters[0].max_hp();
    let mut slots = vec![];
    let mut particles = false;
    let mut reinforced = false;
    let mut disabled = false;
    let mut turns = 0;
    for now in (0..=18000).step_by(20) {
        let m = &host.monsters[0];
        if m.hp < max && turns < 3 {
            disabled = true;
        }

        if m.hp <= 0 || local.runtime.hp.dead {
            break;
        }
        local.runtime.physics.axes[0].position = m.position[0] - 46.;
        local.runtime.physics.axes[1].position = m.position[1];
        local.runtime.resources.facing = facing(true);
        let mut keys = std::collections::BTreeSet::new();
        if !disabled && now % 240 < 120 {
            keys.insert(LogicalKey::Attack as i32);
        }
        local.update(now, &keys, Some(map))?;
        local.apply_local_notifications()?;
        host.update(&mut local, map, now, &[&remote])?;
        let m = &mut host.monsters[0];
        if let Some(slot) = relay_action(m, &mut peer, map, now)? {
            slots.push(slot);
            turns += i32::from(slot == 8);
        }
        peer.update(&mut remote, map, now, &[&local])?;
        reinforced |= host.monsters[1].changes.len() == 1 && peer.monsters[1].changes.len() == 1;
        if host.monsters[0].starfish_slot(7) {
            disabled = true;
            particles |=
                !local.particles.particles.is_empty() && !remote.particles.particles.is_empty();
        }
        if turns == 3
            && particles
            && !host.monsters[0].starfish_slot(8)
            && !host.monsters[0].starfish_slot(7)
        {
            break;
        }
    }
    assert!(host.monsters[0].hp < max);
    assert!(
        slots.starts_with(&[7, 8, 8, 8]),
        "普通攻击后应先反击再强化 {slots:?}"
    );
    assert!(particles && reinforced);
    Ok(())
}

/// 4011 双席按实包记录追击、转交、捕获和吞噬的发起人。
#[derive(Debug, Default)]
struct Capture {
    turns: Vec<(u16, u8)>,
    contacts: Vec<u16>,
    owners: Vec<u16>,
    killed: Vec<u16>,
}

impl Capture {
    /// 从本席控制者队列出包，经过 NUDP 的可靠包合并、重放去重和观察席的实际入口。
    fn relay(
        &mut self,
        source: &mut Battle,
        dest: &mut Battle,
        actor: &mut PlayerCharacter,
        other: &PlayerCharacter,
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        let owner = actor.runtime.network_identity.unwrap();
        let who = owner[1];
        let mut messages = vec![];
        source.collect_peer(owner, [0; 2], now, &mut messages)?;
        if messages.is_empty() {
            return Ok(());
        }
        let dev = source.monsters[0].identity();
        let prey = source.monsters[1].identity();
        for msg in transfer(u8::from(who == 22), messages)? {
            let ok = match msg.opcode {
                MONSTER_TARGET => dest.receive_monster_target(
                    who,
                    MonsterTargetPacket::decode_body(&msg.body)?,
                    &[actor, other],
                    now,
                ),
                MONSTER_AI_CONDITION => {
                    // 交接时重发同一条件，接收函数返回的是本次是否改变。
                    let rows = MonsterAICondition::decode_body(&msg.body)?;
                    dest.receive_monster_ai_condition(who, &rows);
                    rows.iter().all(|r| {
                        dest.monsters.iter().any(|m| {
                            m.identity() == r.object
                                && m.master() == Some(who)
                                && m.condition == Some([r.hp, r.allies])
                        })
                    })
                }
                MONSTER_ARMOR => dest.receive_monster_armor(
                    who,
                    MonsterArmorPacket::decode_body(&msg.body)?,
                    now,
                ),
                _ => {
                    let Some(p) =
                        ObjectMessage::decode(&msg, [0; 2], owner, |key| dest.motion(key))?
                    else {
                        continue;
                    };
                    match &p {
                        ObjectMessage::State(s) if p.identity() == dev => {
                            self.turns.push((who, s.state))
                        }
                        ObjectMessage::SetMaster { object, actor } if *object == dev => {
                            self.owners.push(*actor)
                        }
                        ObjectMessage::Hp(h) if h.identity == prey && h.requested == 0 => {
                            self.killed.push(who)
                        }
                        ObjectMessage::Hit(h) if h.attacker == dev && h.target == prey => {
                            if !h.stuck {
                                self.contacts.push(who);
                            }
                            assert!(
                                dest.receive_hit(actor, h.clone())?,
                                "命中未通过 t={now} {self:?} {h:?}"
                            );
                            assert!(!dest.receive_hit(actor, h.clone())?);
                            continue;
                        }
                        ObjectMessage::Hit(_) => continue,
                        _ => (),
                    }
                    dest.receive_object(who, p, map)?
                }
            };
            assert!(
                ok,
                "t={now} 席{who} op={:x} body={:?} {self:?}",
                msg.opcode, msg.body
            );
        }
        Ok(())
    }
}

/// 同席发起 19 后由原两秒分配门切到邻席，13/17/18 和 0C 由各自对象的控制者发表。
#[test]
fn spine_starfish_natural_handoff() -> Result<()> {
    natural_handoff(false)?;
    natural_handoff(true)
}

/// 同一次分配分别走吞噬完成和受击致死，检查迟到的 18 不会恢复失效的绑定。
fn natural_handoff(interrupt: bool) -> Result<()> {
    let (pvf, room, mut host, mut peer) = pair(false)?;
    let map = &room.collision;
    let [x, y, _] = host.monsters[0].position();
    let mut a = actor(pvf, 11, [x - 150, y, 0])?;
    let mut b = actor(pvf, 22, [x - 160, y, 0])?;
    for side in [&mut host, &mut peer] {
        side.monsters[1].set_attack_position([x + 28, y, 0]);
    }
    let m = &mut host.monsters[0];
    m.apply_damage(
        m.max_hp() * 3 / 4,
        Some(11),
        &AttackInfo::default(),
        facing(true),
        0,
        0,
    )?;
    let mut wire = Capture::default();
    let mut bound = false;
    let mut released = None;
    for now in (0..=30000).step_by(10) {
        a.runtime.resources.now_ms = now;
        b.runtime.resources.now_ms = now;
        host.update(&mut a, map, now, &[&b])?;
        wire.relay(&mut host, &mut peer, &mut a, &b, map, now)?;
        peer.update(&mut b, map, now, &[&a])?;
        wire.relay(&mut peer, &mut host, &mut b, &a, map, now)?;
        if !bound && peer.monsters[0].bite_target().is_some() {
            for s in [&host, &peer] {
                assert_eq!(s.monsters[1].state, State::Held);
                assert_eq!(s.monsters[0].bite_target(), Some(s.monsters[1].identity()));
            }
            let id = peer.monsters[0].identity();
            let old = SetStatePacket {
                network_id: id[0],
                object_id: id[1],
                state: 18,
                arguments: vec![],
            };
            assert!(!peer.receive_object(11, ObjectMessage::State(old), map)?);
            bound = true;
            if interrupt {
                let m = &mut peer.monsters[0];
                m.apply_damage(
                    m.max_hp(),
                    Some(11),
                    &AttackInfo::default(),
                    facing(true),
                    0,
                    now,
                )?;
                wire.relay(&mut peer, &mut host, &mut b, &a, map, now)?;
                let late = SetStatePacket {
                    network_id: id[0],
                    object_id: id[1],
                    state: 18,
                    arguments: vec![],
                };
                assert!(!host.receive_object(22, ObjectMessage::State(late), map)?);
                continue;
            }
        }
        if interrupt && bound {
            for side in [&host, &peer] {
                let origin = &side.monsters[0];
                let target = &side.monsters[1];
                assert_eq!(origin.hp, 0);
                assert!(origin.native_multipliers.get(&11).is_none());
                assert!(target.hp > 0 && !target.starfish.devoured);
                assert_ne!(target.state, State::Held);
            }
            assert!(wire.killed.is_empty());
            return Ok(());
        }
        if !wire.killed.is_empty()
            && wire.turns.contains(&(22, 18))
            && now - *released.get_or_insert(now) >= 500
        {
            break;
        }
    }
    assert!(
        bound
            && wire.owners.contains(&22)
            && wire.turns.contains(&(11, 19))
            && wire.turns.contains(&(22, 19))
            && wire.turns.contains(&(22, 17))
            && wire.turns.contains(&(22, 18)),
        "{wire:?}"
    );
    assert_eq!(wire.contacts, [22]);
    assert_eq!(wire.killed, [11]);
    for s in [&host, &peer] {
        assert_eq!(
            s.monsters[0].native_multipliers.get(&11),
            Some(&1.5),
            "本席 {} {wire:?}",
            s.local_actor()
        );
        assert_eq!(s.monsters[1].hp, 0);
        assert_eq!(
            s.monsters[0].hp,
            s.monsters[0].max_hp(),
            "本席 {} {wire:?}",
            s.local_actor()
        );
    }
    Ok(())
}
