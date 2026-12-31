//! 3003 实际放置的章鱼和 260 牺牲产生的 252。固定随机边界，动画及网络均走实际消费者。
use super::*;
use crate::character::{active_status::ActiveStatus, state::CharacterState};

/// 用 3003 的基准等级和碰撞建立一只测试对象，保留对应工厂脚本及其空槽。
fn actor_fixture(
    id: u16,
    level: u8,
) -> Result<(Archive, Room, Battle, dnf_protocol::party::Party)> {
    let (pvf, room, mut battle, party) = placement_fixture(3003, 0, level)?;
    assert_eq!(battle.monsters[0].info.monster_index, 250);
    if id != 250 {
        let mut info = battle.monsters[0].info.clone();
        info.monster_index = id;
        let data = Template::load(
            &pvf,
            &Doc::paths(&pvf)?,
            &info,
            &battle.tables,
            &battle.monster_resources,
            Origin::Map(room.monster_difficulty, room.start.map_random_seed),
        )?;
        battle.monsters[0] =
            Monster::spawn(Arc::new(data), info, battle.monsters[0].position(), true, 0)?;
    }
    Ok((pvf, room, battle, party))
}

/// 82DE69 上升段切换攻击资料并开放物理 PTL 反射，下降段保留攻击资料但立即关闭反射。
#[test]
fn temple_starfish_rolling() -> Result<()> {
    use dnf_protocol::peer::passive_network;
    for id in [250, 252] {
        let (pvf, room, mut host, group) = actor_fixture(id, 29)?;
        let mut local = actor(&pvf, 11, [180, 60, 0])?;
        host.install_control(11, Some(group), 0);
        let m = &mut host.monsters[0];
        m.set_master(Some(11), 0);
        let mut attack = AttackInfo::default();
        attack.blood = false;
        assert_eq!(m.monster_damage_percent(&attack, false), 69);
        attack.blood = true;
        assert_eq!(m.monster_damage_percent(&attack, false), 100);
        assert_eq!(m.data.attack_slot(0).is_some(), id == 250);
        m.probe_attack(1, 0)?;
        let slot = m.data.attack_slot(1).unwrap();
        assert_eq!(
            m.data.skills[slot]
                .active_attack(m.attack_body(), None, 0)
                .unwrap()
                .damage_bonus,
            0
        );
        assert!(!m.can_reflect_projectile());
        let mut rolling = false;
        let mut end = false;
        for now in (0..2000).step_by(10) {
            host.update(&mut local, &room.collision, now, &[])?;
            let m = &mut host.monsters[0];
            let Some(body) = m.attack_motion.extra else {
                continue;
            };
            let a = m.data.skills[slot]
                .active_attack(m.attack_body(), None, 0)
                .unwrap();
            assert_eq!((a.damage_bonus, a.push_aside, a.lift_up), (10, 200, 200));
            if body == 3 {
                assert!(m.position()[2] < 15 && !m.can_reflect_projectile());
                end = true;
                break;
            }
            assert_eq!(body, 2);
            if rolling {
                continue;
            }
            assert!(m.position()[2] > 130 && m.can_reflect_projectile());
            let shot = Projectile::load(&pvf, 30075, "monster/goblin/particle/fastthrowstone.ptl")?;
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
            o.attack.as_mut().unwrap().attack_type = 1;
            assert!(!m.reflect_contact(Some(o), true, 40, || panic!("魔法攻击"))?);
            o.attack.as_mut().unwrap().attack_type = 0;
            assert!(!m.reflect_contact(Some(o), true, 40, || 30)? && !o.dead);
            assert!(m.reflect_contact(Some(o), true, 40, || 29)? && o.dead);
            m.create_reflections(&mut local, 0, 40, true, &mut host.summons)?;
            assert_eq!(
                m.sync
                    .reflected
                    .iter()
                    .map(|p| p.opcode)
                    .collect::<Vec<_>>(),
                [0x17, 0x15]
            );
            rolling = true;
        }
        assert!(rolling && end, "{id}");
    }
    Ok(())
}

/// 82FF50 由第一席控制的飞扑只能咬住第二席。双方只用 05 和 13 通知，受体提交角色状态九。
#[test]
fn temple_starfish_pounce() -> Result<()> {
    for shake in [false, true] {
        let (pvf, room, mut host, group) = actor_fixture(250, 29)?;
        let (_, _, mut peer, _) = actor_fixture(250, 29)?;
        let map = &room.collision;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let [x, y, _] = host.monsters[0].position();
        let mut local = actor(&pvf, 11, [x - 250, y, 0])?;
        let mut victim = actor(&pvf, 22, [x + 70, y, 0])?;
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
            m.probe_attack(0, 0)?;
        }
        let mut packets = vec![];
        let mut states = vec![];
        for now in (0..10000).step_by(10) {
            victim.update(now, &Default::default(), Some(map))?;
            let before = victim.runtime.hp.value;
            host.update(&mut local, map, now, &[&victim])?;
            assert_eq!(victim.runtime.hp.value, before);
            for p in std::mem::take(&mut host.hits) {
                assert_eq!(p.target, [0x111, 22]);
                assert!(!p.stuck);
                assert_eq!(
                    peer.receive_native_contact(22, &p, &mut victim, map, now)?,
                    Some(false)
                );
                assert_eq!(
                    peer.receive_native_contact(11, &p, &mut victim, map, now)?,
                    Some(true),
                    "{now} {p:?}"
                );
                assert_eq!(
                    peer.receive_native_contact(11, &p, &mut victim, map, now)?,
                    Some(false)
                );
                // TryBite.atk 没有武器伤害，仅 Bite.atk 才由 [weapon damage apply] 写入伤害。
                assert_eq!(
                    victim.runtime.hp.value < before,
                    !packets.is_empty(),
                    "{now} {p:?}"
                );
                packets.push(p);
            }
            let state = host.monsters[0].state_packet();
            if matches!(state.state, 17 | 18) && states.last() != Some(&state.state) {
                states.push(state.state);
                assert!(peer.receive_object(11, ObjectMessage::State(state.clone()), map)?);
                assert!(!peer.receive_object(11, ObjectMessage::State(state), map)?);
            }
            peer.update(&mut victim, map, now, &[&local])?;
            let hold = peer.monster_hold([0x111, 22]);
            if victim
                .runtime
                .update_body_hold(hold, map, hold.is_some(), false, None)
            {
                victim.apply_notifications(None)?;
            }
            if hold.is_some() {
                let m = &peer.monsters[0];
                assert_eq!(victim.runtime.action.state, CharacterState::Down);
                assert!(victim.runtime.has_active_status(ActiveStatus::Blind));
                assert!(m.blocks_status_install());
                let i = m.data.attack_slot(0).unwrap();
                let a = m.data.skills[i]
                    .active_attack(m.attack_body(), None, 0)
                    .unwrap();
                assert!(a.blood && a.attack_type == 2 && a.damage_bonus == -75);
                if shake {
                    victim.runtime.resources.statuses.shake();
                }
            } else if states.last() == Some(&18) {
                assert_eq!(victim.runtime.action.state, CharacterState::Damage);
                assert_eq!(
                    victim.runtime.has_active_status(ActiveStatus::Blind),
                    !shake
                );
                assert!(!peer.monsters[0].blocks_status_install());
                break;
            }
        }
        assert_eq!(states, [17, 18]);
        assert_eq!(packets.len(), if shake { 2 } else { 7 });
    }
    Ok(())
}

/// 252 的有血攻击抽中 2% 才投出一只同族。控制端和接收席均由 16 登记，随后 05 状态二十复制受击后 HP。
#[test]
fn temple_starfish_rukuku() -> Result<()> {
    let (pvf, room, mut host, group) = actor_fixture(252, 29)?;
    let (_, _, mut peer, _) = actor_fixture(252, 29)?;
    let map = &room.collision;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut local = actor(&pvf, 11, [180, 60, 0])?;
    let other = actor(&pvf, 22, [220, 60, 0])?;
    peer.monsters[0].set_master(Some(11), 0);
    let m = &mut host.monsters[0];
    m.set_master(Some(11), 0);
    m.hp /= 2;
    let hp = m.hp;
    let [x, y, z] = m.position();
    m.starfish_hit(false, false, true, || panic!("无血"));
    m.starfish_hit(true, false, false, || panic!("观察者"));
    m.starfish_hit(true, false, true, || 2);
    assert!(m.take_rukuku(map, 29, |_| 0)?.is_none());
    // 通过真实 13 和 +274 消费 [blood]。82E404 不以 STUCK 截断，使用确定性时钟以免伤害干扰抽样。
    local.runtime.attack_enabled = true;
    local.runtime.resources.motions.attack.blood = true;
    for tick in 0..1000 {
        local.runtime.resources.now_ms = tick;
        local
            .runtime
            .resources
            .motions
            .hit_history
            .reset_for_attack();
        let p = crate::global::network::SendHitObjectPacket(
            &mut local,
            [0x111, 11],
            m.identity(),
            CollisionBox {
                origin: [x as f32, y as f32, 10.],
                size: [1.; 3],
            },
            true,
        );
        assert!(m.receive_attack(&mut local, &p, true, &host.rules, &mut host.effects, None)?);
        if m.take_rukuku(map, 29, |_| 0)?.is_some() {
            break;
        }
    }
    let packet = m.take_rukuku(map, 29, |n| n as i32 - 1)?.unwrap();
    assert_eq!(
        packet.monsters[0].position,
        [x + 19, y + 9, z + 10].map(|v| v as i16)
    );
    assert_eq!(packet.monsters[0].data, [43, 1, 149, 0, 99, 0, 0, 2]);
    let mut scene = death::DeathScene::load(&pvf)?;
    host.resolve_monster_summons(&pvf, map, &mut local, &mut scene.scene, 0)?;
    let msgs = &host.summons.created;
    assert_eq!(
        msgs.iter().map(|p| p.opcode).collect::<Vec<_>>(),
        [SUMMON_MONSTER, SET_HP, SET_STATE]
    );
    let packet = SummonPacket::decode_body(&msgs[0].body)?;
    let mut bad = packet.clone();
    bad.monsters[0].data[1] = 255;
    assert!(!peer.receive_summon(&pvf, map, &local, bad, 0)?);
    assert!(!peer.receive_summon(&pvf, map, &other, packet.clone(), 0)?);
    assert!(peer.receive_summon(&pvf, map, &local, packet.clone(), 0)?);
    assert!(!peer.receive_summon(&pvf, map, &local, packet, 0)?);
    for msg in &msgs[1..] {
        let event = ObjectMessage::decode(msg, [0; 2], [0x111, 11], |id| peer.motion(id))?.unwrap();
        if let ObjectMessage::State(p) = &event {
            let mut p = p.clone();
            assert_eq!(p.state, 20);
            p.arguments[0] += 1;
            assert!(!peer.receive_object(11, ObjectMessage::State(p), map)?);
        }
        assert!(peer.receive_object(11, event, map)?);
    }
    for battle in [&mut host, &mut peer] {
        assert_eq!(battle.monsters.len(), 2);
        for m in &mut battle.monsters {
            assert_eq!(m.hp, hp);
            m.starfish_hit(true, false, true, || panic!("再次分裂"));
            assert!(m.take_rukuku(map, 29, |_| 0)?.is_none());
        }
    }
    Ok(())
}

/// 验证 260 先从 17 切到 5 [5]，淡出时没有 16，结束时只交一次地图击杀和 2~3 个单行召唤。
#[test]
fn temple_starfish_sacrifice() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(3001, 0, 30)?;
    let (_, _, mut peer, _) = placement_fixture(3001, 0, 30)?;
    let map = &room.collision;
    let mut local = actor(&pvf, 11, [180, 60, 0])?;
    let mut other = actor(&pvf, 22, [220, 60, 0])?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let parent = host.monsters[0].identity();
    for b in [&mut host, &mut peer] {
        let m = &mut b.monsters[0];
        assert_eq!(m.info.monster_index, 260);
        m.set_master(Some(11), 0);
    }
    host.monsters[0].switch(State::Ritual(Ritual::Sacrifice), 0)?;
    let mut spawned = Vec::new();
    let mut death = None;
    let mut reports = Vec::new();
    let mut states = Vec::new();
    let mut max_height = 0;
    for now in (0..10000).step_by(10) {
        reports.extend(host.update(&mut local, map, now, &[&other])?);
        host.resolve_zealots(&pvf, map, &mut local, now)?;
        let mut messages = Vec::new();
        host.collect_peer([0x111, 11], [0; 2], now, &mut messages)?;
        for msg in transfer(0, messages)? {
            if msg.opcode == SUMMON_MONSTER {
                assert!(death.is_some_and(|at| now > at));
                assert!(host.monsters[0].death_ready());
                let packet = SummonPacket::decode_body(&msg.body)?;
                assert_eq!(packet.source, parent);
                assert_eq!(packet.inherited, host.monsters[0].inheritance());
                let [row] = &packet.monsters[..] else {
                    panic!("非单行 16")
                };
                assert!(matches!(row.index, 250 | 252) && summon::valid_starfish_launch(row));
                assert_eq!(row.position[2], 20);
                assert_eq!(row.level, 30);
                let mut forged = packet.clone();
                forged.monsters[0].data[7] = 1;
                assert!(!peer.receive_summon(&pvf, map, &local, forged, now)?);
                assert!(peer.receive_summon(&pvf, map, &local, packet.clone(), now)?);
                assert!(!peer.receive_summon(&pvf, map, &local, packet.clone(), now)?);
                spawned.push(packet);
            } else if matches!(msg.opcode, MOTION | SET_HP | SET_STATE | SET_MASTER) {
                let packet =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                        .unwrap();
                if packet.identity() == parent
                    && let ObjectMessage::State(p) = &packet
                {
                    states.push(p.state);
                    if p.state == 5 {
                        assert_eq!(p.arguments, [5]);
                        death = Some(now);
                    }
                }
                assert!(peer.receive_object(11, packet, map)?);
            }
        }
        assert!(peer.update(&mut other, map, now, &[&local])?.is_empty());
        peer.resolve_zealots(&pvf, map, &mut other, now)?;
        assert!(peer.summons.created.is_empty());
        let mut back = Vec::new();
        peer.collect_peer([0x111, 22], [0; 2], now, &mut back)?;
        for msg in back {
            if matches!(msg.opcode, MOTION | SET_HP | SET_STATE) {
                let packet =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 22], |id| host.motion(id))?
                        .unwrap();
                assert!(host.receive_object(22, packet, map)?);
            }
        }
        assert_eq!(host.monsters[0].hp, peer.monsters[0].hp);
        if let Some(at) = death {
            assert_eq!(peer.monsters[0].hp, 0);
            assert_eq!(peer.monsters[0].state_packet().arguments, [5]);
            if now == at {
                assert!(spawned.is_empty() && reports.is_empty());
            }
            if !spawned.is_empty() {
                for (a, b) in host.monsters[1..].iter().zip(&peer.monsters[1..]) {
                    assert_eq!(a.master(), b.master());
                    max_height = max_height.max(a.position()[2]).max(b.position()[2]);
                }
                if now > at + 1600 {
                    break;
                }
            }
        }
    }
    assert_eq!(states, [17, 5]);
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].0.monster_index, 260);
    assert_eq!(reports[0].1, u16::MAX);
    assert!((2..=3).contains(&spawned.len()));
    assert!(max_height > 20);
    for b in [&mut host, &mut peer] {
        assert_eq!(b.monsters.len(), 1 + spawned.len());
        for (m, p) in b.monsters[1..].iter().zip(&spawned) {
            assert_eq!(m.identity(), p.monsters[0].identity);
            assert_eq!(m.source(), Some(parent));
            assert_eq!(m.position()[2], 0);
        }
        b.monsters[0].confirm_death()?;
        assert!(!b.open());
    }
    Ok(())
}

/// 原控制者在 0C 后退出，接手者继续 +5F8。最后受击角色与接手角色独立，不能重复提交击杀。
#[test]
fn temple_starfish_sacrifice_transfer() -> Result<()> {
    let (pvf, room, mut peer, group) = placement_fixture(3001, 0, 30)?;
    let map = &room.collision;
    peer.install_control(22, Some(group), 0);
    let mut other = actor(&pvf, 22, [220, 60, 0])?;
    let local = actor(&pvf, 11, [180, 60, 0])?;
    let m = &mut peer.monsters[0];
    m.set_master(Some(11), 0);
    m.record_active_attacker(Some([0x111, 11]));
    let identity = m.identity();
    let hp = m.hp;
    for (state, arguments) in [(17, vec![]), (5, vec![5])] {
        let msg = ObjectMessage::State(SetStatePacket {
            network_id: identity[0],
            object_id: identity[1],
            state,
            arguments,
        });
        assert!(peer.receive_object(11, msg, map)?);
    }
    let msg = ObjectMessage::Hp(HpPacket {
        identity,
        requested: 0,
        decrease: hp,
    });
    assert!(peer.receive_object(11, msg, map)?);
    assert!(peer.receive_master(11, identity, 22));
    assert!(peer.update(&mut other, map, 1, &[&local])?.is_empty());
    assert_eq!(peer.monsters[0].hp, 0);
    let reports = peer.update(&mut other, map, 300, &[&local])?;
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].1, 11);
    peer.resolve_zealots(&pvf, map, &mut other, 300)?;
    assert!((3..=4).contains(&peer.monsters.len()));
    let spawned = peer.monsters.len();
    assert!(peer.update(&mut other, map, 301, &[&local])?.is_empty());
    peer.resolve_zealots(&pvf, map, &mut other, 301)?;
    assert_eq!(peer.monsters.len(), spawned);
    Ok(())
}

/// 只有站在地面的角色允许附着，抓住后被击飞立即撤销 5 号状态和约束。
#[test]
fn temple_starfish_interruption() -> Result<()> {
    let (pvf, room, mut battle, _) = actor_fixture(250, 35)?;
    let map = &room.collision;
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    let [x, y, _] = m.position();
    let mut local = actor(&pvf, 11, [x + 10, y, 0])?;
    local.update(0, &Default::default(), Some(map))?;
    m.probe_attack(0, 0)?;
    local.runtime.physics.axes[2].position = 1.;
    assert!(!m.try_bite(map, &mut local, 0)?);
    local.runtime.physics.axes[2].position = 0.;
    assert!(m.try_bite(map, &mut local, 0)?);
    battle.update(&mut local, map, 0, &[])?;
    let hold = battle.monster_hold([0x111, 11]);
    assert!(hold.is_some() && local.runtime.has_active_status(ActiveStatus::Blind));
    assert!(local.runtime.update_body_hold(hold, map, true, false, None));
    local.apply_notifications(None)?;
    let m = &mut battle.monsters[0];
    m.switch(State::Knockback(0), 10)?;
    battle.update(&mut local, map, 10, &[])?;
    assert!(!local.runtime.has_active_status(ActiveStatus::Blind));
    assert!(battle.monster_hold([0x111, 11]).is_none());
    assert!(!battle.monsters[0].blocks_status_install());
    Ok(())
}

/// 真实 AI 检查调度、找敌与攻击。252 的零号槽为空，紧凑数组中的首项仍发原下标一。
#[test]
fn temple_starfish_selection() -> Result<()> {
    for id in [250, 252] {
        let (pvf, room, mut battle, _) = actor_fixture(id, 35)?;
        battle.install_control(11, None, 0);
        let [x, y, _] = battle.monsters[0].position();
        let mut local = actor(&pvf, 11, [x + 50, y, 0])?;
        let mut attack = None;
        for now in (0..60000).step_by(20) {
            let m = &battle.monsters[0];
            local.runtime.physics.axes[0].position =
                m.position[0] + if m.right { 50. } else { -50. };
            local.runtime.physics.axes[1].position = m.position[1];
            local.update(now, &Default::default(), Some(&room.collision))?;
            battle.update(&mut local, &room.collision, now, &[])?;
            let m = &battle.monsters[0];
            if let State::Attack(i) = m.state {
                attack = Some(m.data.skills[i].index);
                break;
            }
        }
        let m = &battle.monsters[0];
        assert!(
            matches!(attack, Some(0 | 1)),
            "{id} {attack:?} mode={} state={:?} target={:?} from={:?} to={:?} next={} team={}",
            m.native_ai_mode.mode,
            m.state,
            m.control.target,
            m.position(),
            local.runtime.position(),
            m.next_attack,
            m.team()
        );
        if id == 252 {
            assert_eq!(attack, Some(1));
        }
    }
    Ok(())
}
