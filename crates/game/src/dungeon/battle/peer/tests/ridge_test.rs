//! 山脊领主房同时驱动两席的状态、预警、下落和多段创建。
use super::*;
#[path = "ridge_test/ridge_slots_test.rs"]
mod ridge_slots;
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, StationaryObjectPacket, WarningChild, WarningData,
};

/// 861F50 的随机边界、状态 21、两个独立气泡及受击中断。
#[test]
fn ridge_shout() -> Result<()> {
    let (pvf, _, mut b, _) = placement_fixture(5610, 1, 43)?;
    b.install_control(11, None, 0);
    let m = &mut b.monsters[0];
    assert_eq!(m.info.monster_index, 50079);
    m.switch(State::Waiting, 0)?;
    m.control.target = Some(crate::action::Key::Character([0x111, 11]));
    m.native_ai_mode.mode = 4;
    m.ridge_mode(0, || 10)?;
    assert!(!m.shouting());
    m.ridge_mode(1, || 9)?;
    assert!(m.shouting() && m.super_armor());
    assert_eq!(m.state_packet().state, 21);
    assert_eq!(m.objects.effects.len(), 2);
    assert!(m.native.sounds.contains(&"R_SNOW_SLIDE_VOICE"));
    m.advance_avalanche(true, 801)?;
    assert!(m.shouting());
    m.advance_avalanche(false, 802)?;
    assert!(m.shouting());
    let player = actor(&pvf, 11, [300, 280, 0])?;
    m.vapor.scene = Arc::from([super::candidate_test::character(11, 0, player.runtime.position())]);
    m.switch(State::Knockback(0), 802)?;
    m.resolve_avalanche(true, 1, &player);
    assert!(!m.shouting() && m.native.lotus.is_empty());
    Ok(())
}

/// 共享席位分配器产生的 15 依次回放。每个预警只允许一次落雪，每一层雪只允许一个递减后继。
#[test]
fn ridge_avalanche_peers() -> Result<()> {
    let (pvf, r, mut host, group) = placement_fixture(5610, 1, 43)?;
    let mut peer = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &r, false, 0)?;
    let [x, y, _] = host.monsters[0].position();
    let mut local = actor(&pvf, 11, [x - 90, y, 0])?;
    let mut other = actor(&pvf, 22, [x + 190, y, 0])?;
    let scene: Arc<[_]> = Arc::from([
        super::candidate_test::character(11, 0, local.runtime.position()),
        super::candidate_test::character(22, 1, other.runtime.position()),
    ]);
    for (id, p, b) in [(11, &mut local, &mut host), (22, &mut other, &mut peer)] {
        b.install_control(id, Some(group), 0);
        p.runtime.hit_enabled = false;
        p.runtime.attack_enabled = false;
        p.objects.install_scene([0x111, id], false, scene.clone());
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 0);
        m.control.target = Some(scene[0].key);
        m.switch(State::Waiting, 0)?;
        m.native_ai_mode.mode = 4;
        for timer in &mut m.attack_timers {
            timer.set_enabled(false);
        }
    }
    let m = &mut host.monsters[0];
    m.ridge_mode(0, || 9)?;
    assert!(peer.monsters[0].receive(&r.collision, ObjectMessage::State(m.state_packet()))?);
    assert!(peer.monsters[0].shouting());
    let mut levels = [0; 6];
    let mut warnings = vec![];
    for now in (0..=2500).step_by(10) {
        local.runtime.resources.now_ms = now;
        other.runtime.resources.now_ms = now;
        host.update(&mut local, &r.collision, now, &[&other])?;
        host.resolve_zealots(&pvf, &r.collision, &mut local, now)?;
        peer.update(&mut other, &r.collision, now, &[&local])?;
        if now == 800 {
            assert!(host.monsters[0].shouting());
        }
        if now == 810 {
            assert!(!host.monsters[0].shouting());
        }
        let mut messages = std::mem::take(&mut host.summons.created);
        messages.extend(host.monsters[0].objects.take_messages());
        for msg in messages {
            if msg.opcode != CREATE_PASSIVE_OBJECT {
                continue;
            }
            if let Ok(mut p) = StationaryObjectPacket::<24>::decode_body(&msg.body) {
                assert_eq!(now, 810);
                let [x, y, z] = p.position;
                assert_eq!((p.index, p.parameter, z), (48012, 2, 0));
                assert_eq!(
                    WarningData::header(&p.data)?,
                    WarningData {
                        index: 48049,
                        level: 5,
                        position: [x, y, 400],
                        direction: 4,
                        speed: 120
                    }
                );
                warnings.push([x, y]);
                p.parameter = 1;
                assert!(!peer.receive_monster_warning(&pvf, 11, &p, &r.collision, now)?);
                p.parameter = 2;
                assert!(peer.receive_monster_warning(&pvf, 11, &p, &r.collision, now)?);
                assert!(!peer.receive_monster_warning(&pvf, 11, &p, &r.collision, now)?);
            } else if let Ok(mut p) = StationaryObjectPacket::<0>::decode_body(&msg.body)
                && p.owner != Some(host.monsters[0].identity())
            {
                assert_eq!(p.index, 48049);
                levels[p.parameter as usize] += 1;
                p.parameter += 1;
                assert!(!peer.receive_native_child(&pvf, 11, &p, now)?);
                p.parameter -= 1;
                assert!(
                    peer.receive_native_child(&pvf, 11, &p, now)?,
                    "{p:?} now={now}"
                );
                assert!(!peer.receive_native_child(&pvf, 11, &p, now)?);
                let o = peer.monsters[0].objects.instances.last().unwrap();
                assert!(o.inherited_attack.is_some() && o.attack.is_some());
                assert_eq!(o.team, Some(i32::from(host.monsters[0].team())));
            } else {
                let child = WarningChild::decode(&msg.body)?;
                assert!(peer.receive_monster_warning_child(11, &child, now)?);
                assert!(!peer.receive_monster_warning_child(11, &child, now)?);
                let o = peer.monsters[0].objects.instances.last().unwrap();
                assert_eq!(o.definition.index, 48049);
                assert_eq!(o.position()[2], 400);
                levels[5] += 1;
            }
        }
        if now == 810 {
            assert!(peer.monsters[0].receive(
                &r.collision,
                ObjectMessage::State(host.monsters[0].state_packet())
            )?);
            assert!(!peer.monsters[0].shouting());
            host.monsters[0].native_ai_mode.mode = 5;
        }
        if levels == [2; 6] {
            break;
        }
    }
    warnings.sort();
    assert_eq!(
        warnings,
        [[(x - 90) as i16, y as i16], [(x + 190) as i16, y as i16]]
    );
    assert_eq!(levels, [2; 6]);
    Ok(())
}

/// 利库的事件树选择 8，进入原召唤阵后，三组冰波各自命中才赋予冰精灵五秒定向命令。
#[test]
fn ridge_ricu_order() -> Result<()> {
    let (pvf, r, mut b, _) = placement_fixture(9004, 1, 48)?;
    b.install_control(11, None, 0);
    let [x, y, _] = b.monsters[0].position();
    let pos = [x - 90, y, 0];
    let mut p = actor(&pvf, 11, pos)?;
    p.runtime.hit_enabled = false;
    p.runtime.attack_enabled = false;
    let target = super::candidate_test::character(11, 0, pos);
    p.objects
        .install_scene([0x111, 11], false, Arc::from([target]));
    let m = &mut b.monsters[0];
    assert_eq!(m.info.monster_index, 61705);
    m.control.target = Some(target.key);
    m.switch(State::Waiting, 0)?;
    assert!(m.hit_event(pos, 0, ai::Event::Hit(false), 6000, || 0, |_| false)?);
    assert_eq!(m.state, State::Attack(m.data.attack_slot(8).unwrap()));
    let mut circle = false;
    for now in (6000..=11000).step_by(10) {
        p.runtime.resources.now_ms = now;
        b.update(&mut p, &r.collision, now, &[])?;
        b.resolve_act_summons(&pvf, &r.collision, &mut p, now)?;
        circle |= !b.monster_circles().is_empty();
        if b.monsters.len() > 1 {
            break;
        }
    }
    assert!(circle);
    assert_eq!(b.monsters.len(), 2);
    assert_eq!(b.monsters[1].info.monster_index, 56711);
    for slot in 2..=4 {
        let start = 12000 + ((slot - 2) * 6000) as i32;
        let m = &mut b.monsters[0];
        m.control.target = Some(target.key);
        m.probe_attack(slot, start)?;
        assert_eq!(m.attached.len(), 8);
        m.action_trigger(crate::action::Event::AttackSuccess, start);
        let mut commanded = false;
        let mut order = false;
        for now in (start..=start + 4000).step_by(10) {
            p.runtime.resources.now_ms = now;
            b.update(&mut p, &r.collision, now, &[])?;
            let m = &b.monsters[0];
            commanded |= matches!(m.state,State::Attack(i) if m.data.skills[i].index==slot+3);
            let child = &mut b.monsters[1];
            if child.command_focus(now).is_some() {
                assert_eq!(child.order.as_ref().unwrap().command, 1);
                assert_eq!(child.command_focus(now + 4999), Some([0x111, 11]));
                assert_eq!(child.command_focus(now + 5000), None);
                order = true;
                break;
            }
        }
        assert!(
            commanded && order,
            "slot {slot} command={commanded} order={order}"
        );
    }
    let now = 30000;
    b.monsters[0].probe_attack(8, now)?;
    for tick in (now..=now + 2000).step_by(10) {
        p.runtime.resources.now_ms = tick;
        b.update(&mut p, &r.collision, tick, &[])?;
        b.resolve_act_summons(&pvf, &r.collision, &mut p, tick)?;
        assert!(b.monster_circles().is_empty());
        assert_eq!(b.monsters.len(), 2);
    }
    Ok(())
}

/// 直接从驯兽师槽四进入，核对双骨的各自计数、控制端抽取的全部落点及动画回收。
#[test]
fn ridge_looger_bones() -> Result<()> {
    use dnf_protocol::peer::{DESTROY_OBJECT, DestroyObjectPacket};
    let (pvf, r, mut host, group) = placement_fixture(5611, 1, 46)?;
    let mut peer = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &r, false, 0)?;
    let mut a = actor(&pvf, 11, [410, 283, 0])?;
    let mut b = actor(&pvf, 22, [501, 281, 0])?;
    for (battle, actor, id) in [(&mut host, &mut a, 11), (&mut peer, &mut b, 22)] {
        battle.install_control(id, Some(group), 0);
        actor.runtime.attack_enabled = false;
        actor.runtime.hit_enabled = false;
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_index, 1014);
        m.set_master(Some(11), 0);
        m.right = false;
        m.probe_attack(4, 0)?;
        assert_eq!(m.objects.effects.len(), 3);
        for timer in &mut m.attack_timers {
            timer.set_enabled(false);
        }
    }
    let mut seen = [0; 4];
    let mut rises = vec![];
    for now in (0..=5500).step_by(10) {
        a.runtime.resources.now_ms = now;
        b.runtime.resources.now_ms = now;
        host.update(&mut a, &r.collision, now, &[&b])?;
        peer.update(&mut b, &r.collision, now, &[&a])?;
        let mut messages = std::mem::take(&mut host.summons.created);
        let mut markers = vec![];
        for msg in host.monsters[0].objects.take_messages() {
            if msg.opcode == DESTROY_OBJECT {
                markers.push(msg);
            } else {
                messages.push(msg);
            }
        }
        for msg in messages {
            if msg.opcode != CREATE_PASSIVE_OBJECT {
                continue;
            }
            if let Ok(p) = StationaryObjectPacket::<24>::decode_body(&msg.body) {
                assert!(rises.contains(&p.owner.unwrap()));
                let data = WarningData::header(&p.data)?;
                assert_eq!(
                    (p.index, p.parameter, data.index, data.level, data.speed),
                    (48012, 1, 30418, 0, 80)
                );
                assert!((500..1500).contains(&data.position[2]));
                assert!(peer.receive_monster_warning(&pvf, 11, &p, &r.collision, now)?);
                assert!(!peer.receive_monster_warning(&pvf, 11, &p, &r.collision, now)?);
                seen[1] += 1;
            } else if let Ok(c) = WarningChild::decode(&msg.body) {
                assert!(peer.receive_monster_warning_child(11, &c, now)?);
                assert!(!peer.receive_monster_warning_child(11, &c, now)?);
                let child = peer.monsters[0].objects.instances.last().unwrap();
                assert_eq!(child.definition.index, 30418);
                assert_eq!(child.motion.velocity[2], -2000.);
                assert!(child.inherited_attack.is_some());
                seen[2] += 1;
            } else {
                let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                match p.index {
                    30417 => {
                        assert_eq!(p.parameter, 10);
                        assert!(now > 350);
                        assert!(peer.receive_native_child(&pvf, 11, &p, now)?);
                        assert!(!peer.receive_native_child(&pvf, 11, &p, now)?);
                        rises.push(p.identity);
                        seen[0] += 1;
                    }
                    30535 => {
                        let i = markers
                            .iter()
                            .position(|msg| {
                                DestroyObjectPacket::decode_body(&msg.body)
                                    .is_ok_and(|d| Some(d.0) == p.owner)
                            })
                            .context("地面骨缺原下落骨注销")?;
                        let id = DestroyObjectPacket::decode_body(&markers.remove(i).body)?.0;
                        assert!(peer.receive_object(
                            11,
                            ObjectMessage::Destroy(id),
                            &r.collision
                        )?);
                        assert!(peer.receive_native_child(&pvf, 11, &p, now)?);
                        assert!(!peer.receive_native_child(&pvf, 11, &p, now)?);
                        assert_eq!(p.position[2], 0);
                        seen[3] += 1;
                    }
                    _ => anyhow::bail!("非骨头投掷 {p:?}"),
                }
            }
        }
        for msg in markers {
            let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
            let _ = peer.receive_object(11, ObjectMessage::Destroy(id), &r.collision)?;
        }
        if seen == [2, 20, 20, 20] && host.monsters[0].objects.instances.is_empty() {
            break;
        }
    }
    assert_eq!(seen, [2, 20, 20, 20]);
    assert!(host.monsters[0].objects.instances.is_empty());
    Ok(())
}

/// 866A50 使用受体状态分流两种抓取。领主的攻击二直接引用砸地 ATK，普通战士取附加零。
#[test]
fn ridge_bantu_grab() -> Result<()> {
    use crate::character::state::CharacterState;
    let (pvf, _, _, _) = placement_fixture(5601, 0, 43)?;
    let maps = MapCatalog::load(&pvf)?;
    for (room, row, slot, limit) in [
        (5601, 0, 1, 5),
        (5610, 1, 1, 8),
        (5609, 0, 1, 1),
        (5601, 0, 2, 1),
    ] {
        let (r, mut b, group) = placement_with_maps(&pvf, &maps, room, row, 43)?;
        let map = &r.collision;
        b.install_control(11, Some(group), 0);
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 0);
        m.right = slot == 1;
        let [x, y, _] = m.position();
        let mut p = actor(&pvf, 11, [x + if m.right { 48 } else { -48 }, y, 0])?;
        p.runtime.attributes.set_base("[hp max]", 1000000)?;
        p.runtime.assign_hp(1000000, true);
        let other = actor(&pvf, 22, [x, y, 0])?;
        if slot == 2 {
            m.probe_attack(2, 0)?;
            assert!(m.hold_contact(&p, true, 0)?);
            assert!(!m.bantu_bound());
            p.runtime.action.state = CharacterState::Damage;
        }
        m.probe_attack(slot, 0)?;
        assert!(m.hold_contact(&p, true, 0)?);
        let start = if slot == 1 { 17 } else { 19 };
        assert_eq!(m.bite_packet(), Some((start, vec![0x111, 11])));
        assert!(!m.receive_bite(start, &[0x111, 11], 1)?);
        let mut hits = 0;
        let mut released = false;
        let mut high = false;
        for now in (0..4000).step_by(20) {
            let hold = b.monster_hold([0x111, 11]);
            if p.runtime
                .update_body_hold(hold, map, hold.is_some(), false, None)
            {
                p.apply_notifications(None)?;
            }
            if slot == 1
                && let Some(v) = hold
            {
                assert_eq!(v.position[1], y - 1);
                high |= v.position[2] == 10;
            }
            p.update(now, &Default::default(), Some(map))?;
            b.update(&mut p, map, now, &[&other])?;
            for hit in std::mem::take(&mut b.hits) {
                assert_eq!(hit.target, [0x111, 11]);
                assert_eq!(hit.contact_remaining[2..], [0; 3]);
                hits += 1;
            }
            if b.monsters[0].state_packet().state == start + 1 {
                released = true;
                assert!(b.monster_hold([0x111, 11]).is_none());
                break;
            }
        }
        assert_eq!(
            (released, hits, high),
            (true, limit, slot == 1),
            "room={room} slot={slot}"
        );
    }
    Ok(())
}

/// 三位在场角色令 864090 只申请一次状态 21[0]，结束后 16h 发一只同队寒冰虎。
#[test]
fn ridge_looger_summon() -> Result<()> {
    use dnf_protocol::peer::{SUMMON_MONSTER, SummonPacket};
    let (pvf, r, mut host, mut group) = placement_fixture(5611, 1, 46)?;
    let mut peer = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &r, false, 0)?;
    group.members[2] = Some(33);
    let mut a = actor(&pvf, 11, [410, 283, 0])?;
    let b = actor(&pvf, 22, [501, 281, 0])?;
    let c = actor(&pvf, 33, [460, 291, 0])?;
    for (battle, id) in [(&mut host, 11), (&mut peer, 22)] {
        battle.install_control(id, Some(group), 0);
        let m = &mut battle.monsters[0];
        m.set_master(Some(11), 0);
        m.right = false;
        m.switch(State::Waiting, 0)?;
        for timer in &mut m.attack_timers {
            timer.set_enabled(false);
        }
    }
    let mut count = 0;
    for now in [0, 1, 800, 801] {
        a.runtime.resources.now_ms = now;
        host.update(&mut a, &r.collision, now, &[&b, &c])?;
        let m = &host.monsters[0];
        if now == 0 {
            let packet = m.state_packet();
            assert_eq!((packet.state, packet.arguments.as_slice()), (21, &[0][..]));
            assert!(peer.monsters[0].receive(&r.collision, ObjectMessage::State(packet))?);
        }
        assert_eq!(m.shouting(), now <= 800);
        host.resolve_act_summons(&pvf, &r.collision, &mut a, now)?;
        for msg in std::mem::take(&mut host.summons.created) {
            if msg.opcode != SUMMON_MONSTER {
                continue;
            }
            let mut p = SummonPacket::decode_body(&msg.body)?;
            let row = &mut p.monsters[0];
            assert_eq!((row.index, row.level, now), (1016, 46, 801));
            row.index += 1;
            assert!(!peer.receive_summon(&pvf, &r.collision, &a, p.clone(), now)?);
            p.monsters[0].index -= 1;
            assert!(peer.receive_summon(&pvf, &r.collision, &a, p.clone(), now)?);
            assert!(!peer.receive_summon(&pvf, &r.collision, &a, p, now)?);
            count += 1;
        }
    }
    assert_eq!((count, host.monsters.len(), peer.monsters.len()), (1, 2, 2));
    assert_eq!(host.monsters[1].position(), peer.monsters[1].position());
    // 已召唤的虎和驯兽师位于同队，只有前者声明兽类，先验收 21 的参数，再核对属性消费者。
    let m = &mut host.monsters[0];
    m.switch(State::Waiting, 5000)?;
    m.control.target = Some(crate::action::Key::Character([0x111, 11]));
    m.native_ai_mode.mode = 4;
    m.ridge_mode(5000, || 0)?;
    assert!(!m.beast_cast());
    m.ridge_mode(5001, || 1)?;
    assert!(m.beast_cast());
    let packet = m.state_packet();
    assert_eq!((packet.state, packet.arguments.as_slice()), (21, &[1][..]));
    assert!(peer.monsters[0].receive(&r.collision, ObjectMessage::State(packet))?);
    assert!(peer.monsters[0].beast_cast());
    for now in [5001, 5751, 5752] {
        a.runtime.resources.now_ms = now;
        host.update(&mut a, &r.collision, now, &[&b, &c])?;
        assert_eq!(host.monsters[0].has_beast_aura(), now > 5751);
    }
    let fields = host.object_aura_changes(5752, &[], std::iter::empty());
    assert_eq!(
        fields.iter().map(|(_, c)| c.kind).collect::<Vec<_>>(),
        [0, 3, 10, 11, 30]
    );
    assert!(
        fields
            .iter()
            .all(|(target, _)| *target == host.monsters[1].identity())
    );
    host.sync_equipment_auras(std::iter::empty(), &fields)?;
    assert_eq!(host.monsters[1].equipment_value(0, 100), 200);
    assert_eq!(host.monsters[1].equipment_value(3, 100), 200);
    // 5B0A9E 先存单精度 1.3，4C94B0 按 1.29999995… 与整数基值相乘后向零取整。
    assert_eq!(host.monsters[1].equipment_value(10, 1000), 1299);
    assert_eq!(host.monsters[1].equipment_value(11, 1000), 1700);
    Ok(())
}

/// 861CE0 的投射物反击在 20 处失败。两处 MAP 的原动作均在十八帧进入攻击一。
#[test]
fn ridge_elite_counter() -> Result<()> {
    use crate::action::Key;
    let (pvf, _, _, _) = placement_fixture(5604, 0, 42)?;
    let maps = MapCatalog::load(&pvf)?;
    for (room, sign) in [(5604, -1), (9000, 1)] {
        let (r, mut b, _) = placement_with_maps(&pvf, &maps, room, 0, 42)?;
        let m = &mut b.monsters[0];
        m.switch(State::Waiting, 0)?;
        m.right = sign > 0;
        let [x, y, _] = m.position();
        let key = Key::Passive(Some([0x111, 11]), 7);
        m.elite_contact(key, true, 0, || 20)?;
        assert_eq!(m.state, State::Waiting);
        m.elite_contact(key, true, 1, || 19)?;
        assert_eq!(m.state_packet().arguments, [3]);
        assert_eq!(m.control.target, Some(key));
        assert_eq!(
            m.attack_body().resets.iter().copied().collect::<Vec<_>>(),
            [6, 10, 15]
        );
        m.elite_contact(key, true, 2, || panic!("反击过程中重复抽选"))?;
        let mut rng = crate::random::SeededRandom { seed: 10 };
        let mut frames = std::collections::BTreeSet::new();
        for now in (11..5000).step_by(10) {
            let mut entered = m.advance_body(now)?;
            frames.extend(entered.iter().copied());
            if m.advance_attack_motion(
                &r.collision,
                now,
                10,
                &mut entered,
                true,
                [x + 100 * sign, y, 0],
                [30, 20],
                &mut rng,
            )? {
                break;
            }
        }
        assert!(frames.contains(&18), "{room} {frames:?}");
        assert_eq!(m.state_packet().arguments, [1]);
        m.elite_contact(key, true, 5001, || panic!("直续扼喉不解除反击锁"))?;
        m.switch(State::Waiting, 5002)?;
        m.control.target = None;
        m.elite_contact(key, false, 5003, || 19)?;
        assert_eq!(m.control.target, Some(key));
        assert_eq!(m.state, State::Waiting);
        m.elite_contact(key, false, 5004, || panic!("观察席也要登记反击锁"))?;
    }
    Ok(())
}

/// 8627D0 每次主体结束后取奇偶换原拳或上勾拳，两侧都只追加整数槽十二的三次。
#[test]
fn ridge_labina_combo() -> Result<()> {
    let (_, r, mut b, _) = placement_fixture(5610, 1, 43)?;
    let m = &mut b.monsters[0];
    let mut rng = crate::random::SeededRandom { seed: 123 };
    let mut bodies = std::collections::BTreeSet::new();
    for right in [true, false] {
        m.right = right;
        m.probe_attack(3, 0)?;
        let mut count = 0;
        for now in (10..5000).step_by(10) {
            let mut entered = m.advance_body(now)?;
            m.advance_attack_motion(
                &r.collision,
                now,
                10,
                &mut entered,
                true,
                [415, 360, 0],
                [30, 20],
                &mut rng,
            )?;
            if m.attack_motion.emitted > count {
                count += 1;
                bodies.insert(m.attack_motion.extra);
                assert!(m.attack_motion.axes.is_some());
            }
            if m.animation.finished {
                break;
            }
        }
        assert_eq!(count, 3);
        assert!(m.animation.finished);
        m.switch(State::Waiting, 5000)?;
    }
    assert_eq!(bodies.into_iter().collect::<Vec<_>>(), [None, Some(1)]);
    Ok(())
}

/// 8631D0 传直接来源给同队沙凡特。相同的五项只挂一次，863727 再检查投射物反击的 10% 边界。
#[test]
fn ridge_looger_order() -> Result<()> {
    use crate::action::Key;
    let (pvf, mut r, _, group) = placement_fixture(5611, 0, 46)?;
    let MapInfo::Create(ref mut map) = r.start.info else {
        unreachable!()
    };
    let mut info = map.monsters[0].clone();
    info.monster_unique_id += 1;
    info.list_index = 1;
    info.monster_index = 1014;
    map.monsters.push(info);
    let mut b = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &r, false, 0)?;
    b.install_control(11, Some(group), 0);
    for m in &mut b.monsters {
        m.set_master(Some(11), 0);
        m.switch(State::Waiting, 0)?;
    }
    assert_eq!(b.monsters[0].info.monster_index, 1017);
    let who = Key::Character([0x111, 11]);
    b.monsters[1].looger_contact(who, [120, 356, 0], false, 1, || panic!("本体攻击不抽反击"));
    b.order_shavante(1, true, 1)?;
    let t = &b.monsters[0];
    assert_eq!(t.control.target, Some(who));
    assert_eq!(t.changes.len(), 1);
    assert_eq!(t.equipment_value(0, 100), 200);
    let shot = Key::Passive(Some([0x111, 11]), 42);
    b.monsters[1].looger_contact(shot, [120, 356, 0], true, 2, || 10);
    b.order_shavante(1, true, 2)?;
    assert_eq!(b.monsters[0].changes.len(), 1);
    assert_eq!(b.monsters[1].state, State::Waiting);
    b.monsters[1].looger_contact(shot, [120, 356, 0], true, 3, || 9);
    b.order_shavante(1, true, 3)?;
    assert_eq!(b.monsters[1].state_packet().arguments, [5]);
    assert_eq!(b.monsters[0].state_packet().arguments, [8]);
    assert_eq!(b.monsters[0].changes.len(), 1);
    b.monsters[0].advance_equipment(20001, true)?;
    assert_eq!(b.monsters[0].equipment_value(0, 100), 100);
    let m = &mut b.monsters[1];
    m.looger_hit(true, false, 4)?;
    assert!(m.native.sounds.contains(&"R_C_UPPER_HIT"));
    m.switch(State::Sitting, 5)?;
    m.bantu_get_up(6, || panic!("起身必发，不抽签"))?;
    assert_eq!(m.state_packet().arguments, [3]);
    let n = m.objects.effects.len();
    m.looger_hit(false, false, 7)?;
    m.looger_hit(true, true, 8)?;
    assert_eq!(m.objects.effects.len(), n);
    m.looger_hit(true, false, 9)?;
    assert_eq!(m.objects.effects.len(), n + 1);
    Ok(())
}

/// 863906 的取模边界及 864CFA 的两个独立气泡。
#[test]
fn ridge_emre() -> Result<()> {
    let (_, _, mut b, _) = placement_fixture(5609, 1, 42)?;
    let m = &mut b.monsters[0];
    m.switch(State::Sitting, 0)?;
    m.bantu_get_up(0, || 50)?;
    assert_eq!(m.state, State::Sitting);
    m.bantu_get_up(1, || 49)?;
    assert_eq!(m.state_packet().arguments, [5]);
    assert_eq!(m.objects.effects.len(), 2);
    assert!(m.native.sounds.contains(&"R_EMRE_MOVINGATK"));
    Ok(())
}

/// 两名勇士相互监听死亡，首次无色消耗只加强艾穆利的五号攻击一次。
#[test]
fn ridge_duo() -> Result<()> {
    use dnf_pvf::character::TextValue;
    let (pvf, mut room, _, group) = placement_fixture(5609, 0, 42)?;
    let MapInfo::Create(ref mut map) = room.start.info else {
        unreachable!()
    };
    let mut info = map.monsters[0].clone();
    info.monster_unique_id += 1;
    info.list_index = 1;
    info.monster_index = 50089;
    map.monsters.push(info);
    let catalog = MapCatalog::load(&pvf)?;
    for dead in [0, 1] {
        let mut b = Battle::load(&pvf, &catalog, &room, false, 0)?;
        b.install_control(11, Some(group), 0);
        for m in &mut b.monsters {
            m.set_master(Some(11), 0);
            m.switch(State::Waiting, 0)?;
            m.take_speech(|| 99);
            for timer in &mut m.attack_timers {
                timer.set_enabled(false);
            }
        }
        let m = &mut b.monsters[0];
        let [x, y, _] = m.position();
        assert_eq!(m.info.monster_index, 50088);
        let mut p = actor(&pvf, 11, [x + 120, y, 0])?;
        p.runtime.hit_enabled = false;
        p.runtime.attack_enabled = false;
        assert_eq!(m.elite_counter(), Some(0));
        m.elite_contact(
            crate::action::Key::Passive(Some([0x111, 11]), 7),
            true,
            1,
            || 0,
        )?;
        assert_eq!(m.state, State::Waiting);
        m.probe_attack(0, 2)?;
        assert!(
            matches!(m.take_speech(||29),Some(TextValue::Reference{table:7,key})if key=="speech_on_situation_1906")
        );
        m.switch(State::Waiting, 3)?;
        m.probe_attack(0, 4)?;
        assert!(m.take_speech(|| 30).is_none());
        m.switch(State::Waiting, 5)?;
        p.cube_events.set(vec![(1, true), (2, false)]);
        b.prepare_ai_events(&p, &[], 6)?;
        let e = &mut b.monsters[1];
        assert_eq!(e.condition_chance(5, 0.), 30.);
        assert!(
            matches!(e.take_speech(||99),Some(TextValue::Reference{table:7,key})if key=="speech_on_situation_1907")
        );
        p.cube_events.set(vec![(1, false)]);
        b.prepare_ai_events(&p, &[], 7)?;
        assert_eq!(b.monsters[1].condition_chance(5, 0.), 30.);
        assert!(b.monsters[1].take_speech(|| 99).is_none());
        b.monsters[dead].confirm_death()?;
        b.update(&mut p, &room.collision, 8, &[])?;
        let expected = if dead == 0 {
            "speech_on_situation_1904"
        } else {
            "speech_on_situation_1901"
        };
        let line = b.monsters[1 - dead].take_speech(|| 99);
        assert!(
            matches!(line,Some(TextValue::Reference{table:7,key})if key==expected),
            "{line:?} dead={dead}"
        );
        b.update(&mut p, &room.collision, 9, &[])?;
        assert!(b.monsters[1 - dead].take_speech(|| 99).is_none());
    }
    Ok(())
}

/// 跳跃两轴取起跳前方向，三段状态和期间的移速均需在观察席复现。
#[test]
fn ridge_warrior_jump() -> Result<()> {
    let (pvf, _, _, _) = placement_fixture(5610, 1, 43)?;
    let maps = MapCatalog::load(&pvf)?;
    for (room, rate) in [(5610, 3000), (5609, 4000)] {
        let (r, mut b, group) = placement_with_maps(&pvf, &maps, room, 1, 43)?;
        let mut peer = Battle::load(&pvf, &maps, &r, false, 0)?;
        for (id, b) in [(11, &mut b), (22, &mut peer)] {
            b.install_control(id, Some(group), 0);
            let m = &mut b.monsters[0];
            m.set_master(Some(11), 0);
            m.switch(State::Waiting, 0)?;
            for timer in &mut m.attack_timers {
                timer.set_enabled(false);
            }
        }
        let m = &mut b.monsters[0];
        let [x, y, _] = m.position();
        let mut p = actor(&pvf, 11, [x - 120, y, 0])?;
        p.runtime.hit_enabled = false;
        p.runtime.attack_enabled = false;
        if room == 5610 {
            // 86386E 仍须经过 504E30。槽三的 MOB 行为零，50A193 的动作框拓展出拳击距离。
            assert_eq!(
                m.data.attack_kinds[3].ranges,
                [[89, 0], [0, 0], [17, 0], [13, 0]]
            );
            m.control.target = Some(crate::action::Key::Character([0x111, 11]));
        }
        assert!(!m.try_warrior_jump(&r.collision, Walk::Direction([0, 0]), 1, || 0)?);
        let walk = Walk::Direction([1, 0]);
        assert!(!m.try_warrior_jump(&r.collision, walk, 1, || 40)?);
        assert!(m.try_warrior_jump(&r.collision, walk, 1, || 39)?);
        assert_eq!(m.state_packet().arguments, [0, 0, 0]);
        let mut height = 0;
        let mut phases = vec![];
        let other = &mut peer.monsters[0];
        for now in (1..4000).step_by(10) {
            let m = &b.monsters[0];
            let packet = m.state_packet();
            if packet.state != 6 {
                break;
            }
            if phases.last() != packet.arguments.first() {
                phases.push(packet.arguments[0]);
                assert!(other.receive(&r.collision, ObjectMessage::State(packet))?);
                assert_eq!(other.state, m.state);
                assert_eq!(m.equipment_value(11, 1000), rate);
                assert_eq!(other.equipment_value(11, 1000), rate);
            }
            if room == 5610 && phases.last() == Some(&2) {
                let [x, y, _] = m.position();
                p.runtime.physics.axes[0].position = (x + if m.right { 10 } else { -10 }) as f32;
                p.runtime.physics.axes[1].position = y as f32;
            }
            height = height.max(m.position()[2]);
            p.runtime.resources.now_ms = now;
            b.update(&mut p, &r.collision, now, &[])?;
        }
        let m = &b.monsters[0];
        assert_eq!(phases, [0, 1, 2], "room={room} state={:?}", m.state);
        assert_ne!(m.state_packet().state, 6);
        if room == 5610 {
            assert_eq!(
                m.state_packet().arguments,
                [3],
                "{:?} target={:?}",
                m.state,
                m.control.target
            );
        }
        assert!(
            height > 0 && m.position()[0] > x,
            "{room} h={height} x={x} {:?}",
            m.position()
        );
        assert!(!m.native.sounds.contains(&"HUNT_JUMP"));
        assert_eq!(m.equipment_value(11, 1000), 1000);
    }
    Ok(())
}

/// 866080 与 867A08 的末帧、两轴、间隔及随机分界，抽取失败重置计时。
#[test]
fn ridge_slam_gate() -> Result<()> {
    use crate::character::{action_entry::ActionMotion, state::CharacterState};
    let (pvf, _, mut b, group) = placement_fixture(5604, 0, 42)?;
    b.install_control(11, Some(group), 0);
    let m = &mut b.monsters[0];
    m.set_master(Some(11), 0);
    m.switch(State::Waiting, 0)?;
    let [x, y, _] = m.position();
    let mut local = actor(&pvf, 11, [x + 59, y + 9, 0])?;
    let party = PartyFrame {
        map_targets: &[],
        controller: true,
        others: &[],
        before: &[],
        after: &[],
        seat: 0,
        winds: &mut b.winds,
        summons: &mut b.summons,
        monster_hit: None,
        player_object_count: 0,
        projectile_count: 0,
        target_hit: &mut b.target_hit,
        equipment_hits: &mut b.equipment_hits,
        hits: &mut b.hits,
        score: &mut b.score,
    };
    let motions = &mut local.runtime.resources.motions;
    motions.setCurrentAnimation(motions.body_motion(ActionMotion::DamageDown, 0))?;
    let last = motions.getCurrentAnimation().unwrap().1.clip.frames.len() as i32 - 1;
    local.runtime.action.state = CharacterState::Damage;
    m.control.target = Some(crate::action::Key::Character([0x111, 11]));
    for (dx, dy, frame, now, draw, eligible) in [
        (59, 9, last, 1999, 0, false),
        (60, 9, last, 2000, 0, false),
        (59, 10, last, 2000, 0, false),
        (59, 9, last - 1, 2000, 0, false),
        (59, 9, last, 2000, 40, true),
        (59, 9, last, 3999, 39, false),
        (59, 9, last, 4000, 39, true),
    ] {
        local.runtime.physics.axes[0].position = (x + dx) as f32;
        local.runtime.physics.axes[1].position = (y + dy) as f32;
        local.runtime.resources.motions.seek_frame(frame, now)?;
        local.runtime.resources.motions.advance(now)?;
        local.runtime.damage.random.borrow_mut().seed = (0..1000000)
            .find(|&seed| (crate::random::SeededRandom { seed }).next_value() % 100 == draw)
            .unwrap();
        assert_eq!(m.can_slam(&local, &party, &[], now), eligible);
        m.advance_warrior(&mut local, &party, &[], now)?;
        if now < 4000 {
            assert_eq!(m.state, State::Waiting);
        }
    }
    assert_eq!(m.state_packet().arguments, [2]);
    Ok(())
}

/// 86792F 与 86799C 均严格比较当前帧。观察席和已有抓取对象的状态都不在此处提前收招。
#[test]
fn ridge_bantu_miss() -> Result<()> {
    let (_, r, mut b, _) = placement_fixture(5601, 0, 43)?;
    let m = &mut b.monsters[0];
    let mut rng = crate::random::SeededRandom { seed: 0 };
    for (slot, last) in [(1, 1usize), (2, 0)] {
        let now = slot as i32 * 100;
        m.probe_attack(slot, now)?;
        for (step, (frame, controller, ended)) in [
            (last, true, false),
            (last + 1, false, false),
            (last + 1, true, true),
        ]
        .into_iter()
        .enumerate()
        {
            m.animation.frame = Some(frame);
            let target = m.position();
            assert_eq!(
                m.advance_attack_motion(
                    &r.collision,
                    now + step as i32,
                    0,
                    &mut Vec::new(),
                    controller,
                    target,
                    [30, 20],
                    &mut rng
                )?,
                ended
            );
            assert_eq!(m.state == State::Waiting, ended);
        }
    }
    Ok(())
}
