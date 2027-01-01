//! 斯卡萨原房间的受击分支和思考、冷却同帧到期的顺序。
use super::*;

/// 545770 初值后，两个 get random() 分别卡在 10/11 和 20/21。第一次命中冷却时不再掷第二次。
#[test]
fn charnak_scasa_ai_event_storm() -> Result<()> {
    for (seed, cooling, expected) in [
        (4654, None, Some(0)),
        (4654, Some(0), None),
        (8907, None, Some(8)),
        (8907, Some(0), Some(8)),
        (8907, Some(8), None),
        (619, None, None),
    ] {
        let (pvf, room, mut host, mut peer) = boss_room()?;
        let point = [1100, 285, 0];
        let mut p = actor(pvf, 11, point)?;
        for now in (0..=2200).step_by(20) {
            p.runtime.resources.now_ms = now;
            host.update(&mut p, &room.collision, now, &[])?;
        }
        let m = &mut host.monsters[0];
        assert_eq!(m.state, State::Waiting);
        m.hp = m.max_hp() / 2;
        if let Some(slot) = cooling {
            let i = m.data.attack_slot(slot).unwrap();
            m.attack_timers[i].start(m.data.skills[i].cooltime, 2000);
        }
        let before = m.hp;
        p.runtime.resources.motions.attack = AttackInfo {
            absolute_damage: 10,
            ..Default::default()
        };
        let hit = crate::global::network::SendHitObjectPacket(
            &mut p,
            [0x111, 11],
            m.identity(),
            CollisionBox::from_bounds([290, 285, 20, 10, 10, 10]),
            false,
        );
        p.runtime.damage.random.borrow_mut().seed = seed;
        assert!(m.receive_attack(&mut p, &hit, true, &host.rules, &mut host.effects, None)?);
        assert_eq!(before == m.hp, expected.is_some(), "{seed} {cooling:?}");
        let mut slots = vec![];
        relay_state(
            &mut host,
            &mut peer,
            &room,
            2200,
            &mut slots,
            &p,
            &mut Replay::default(),
        )?;
        assert_eq!(slots, expected.as_slice(), "{seed} {cooling:?}");
    }
    Ok(())
}

/// 7ADA1E 先看上次完成更新时的攻击开关，7ADB0E 才重开过期冷却。首个超时帧不能提前重用抓挠。
#[test]
fn charnak_scasa_ai_cooldown() -> Result<()> {
    for (previous_frame, expected) in [(7000, 5), (7001, 4)] {
        let (pvf, room, mut host, mut peer) = boss_room()?;
        let point = [245, 285, 0];
        let mut local = actor(pvf, 11, point)?;
        let mut remote = actor(pvf, 22, point)?;
        local.runtime.hit_enabled = false;
        remote.runtime.hit_enabled = false;
        let mut slots = vec![];
        let mut replay = Replay::default();
        // 将 6500 时的思考推迟 20 毫秒，使下一次思考落在 7020。
        for now in (0..6500)
            .step_by(20)
            .chain((6520..7000).step_by(20))
            .chain([previous_frame, 7020])
        {
            if now == 7020 {
                for b in [&mut host, &mut peer] {
                    b.monsters[0].hp = b.monsters[0].max_hp() / 2;
                }
            }
            local.runtime.resources.now_ms = now;
            remote.runtime.resources.now_ms = now;
            host.update(&mut local, &room.collision, now, &[&remote])?;
            peer.update(&mut remote, &room.collision, now, &[&local])?;
            relay_state(
                &mut host,
                &mut peer,
                &room,
                now,
                &mut slots,
                &remote,
                &mut replay,
            )?;
            if now == 2000 {
                assert_eq!(slots, [4]);
            }
        }
        assert_eq!(slots, [4, expected], "上一帧 {previous_frame}");
    }
    Ok(())
}

/// 吼叫循环长于槽 6 的冷却，50D820 恢复后的状态 8 在原 50E58F 中再次启动该槽。
#[test]
fn charnak_scasa_ai_loop_timer() -> Result<()> {
    let (pvf, room, mut host, _) = boss_room()?;
    let mut p = actor(pvf, 11, [470, 285, 0])?;
    p.runtime.hit_enabled = false;
    host.monsters[0].hp = host.monsters[0].max_hp() / 2;
    let mut first = None;
    for now in (0..=15000).step_by(20) {
        p.runtime.resources.now_ms = now;
        host.update(&mut p, &room.collision, now, &[])?;
        let m = &host.monsters[0];
        if let State::Attack(i) = m.state
            && m.data.skills[i].index == 6
        {
            let start = *first.get_or_insert(now);
            let AttackTimer::Running(t) = m.attack_timers[i] else {
                anyhow::bail!("吼叫尚未结束，原槽 6 的计时标志已清除");
            };
            if now - start > m.data.skills[i].cooltime {
                assert_eq!(t, now);
                return Ok(());
            }
            assert_eq!(t, start);
        }
    }
    anyhow::bail!("未进入持续超过本槽冷却的吼叫动作")
}
