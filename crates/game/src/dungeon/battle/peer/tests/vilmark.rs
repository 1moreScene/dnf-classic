//! 比尔马克帝国试验场的真实摆放行、生成器和两席收包。
use super::*;
use crate::passive_object::ObjectDefinition;
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, MAP_OBJECT_NETWORK, SET_STATE,
    SUMMON_MONSTER, SetStatePacket, StationaryObjectPacket,
};

/// 三种猫妖都要验证地面冲击和两类飞扑，跨过落地帧也不能在空中原地挥爪。
#[test]
fn vilmark_lugaru() -> Result<()> {
    for (map, row, id) in [
        (5201, 0, 5005),
        (5204, 0, 5007),
        (5204, 3, 50072),
        (5205, 0, 5005),
    ] {
        let (_, room, mut battle, _) = placement_fixture(map, row, 52)?;
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_index, id);
        let origin = m.position()[0];
        for sign in [-1, 1] {
            for slot in 0..=4 {
                let i = m
                    .data
                    .attack_slot(slot)
                    .with_context(|| format!("MOB {id} slot {slot}"))?;
                m.right = sign > 0;
                m.position = [origin as f32, 235., 0.];
                m.switch(State::Attack(i), 0)?;
                let mut rng = crate::random::SeededRandom { seed: 123 };
                let mut peak = 0;
                let mut land = None;
                for now in (16..=3000).step_by(16) {
                    let mut entered = m.advance_body(now)?;
                    m.advance_attack_motion(
                        &room.collision,
                        now,
                        16,
                        &mut entered,
                        true,
                        [origin + sign * 100, 255, 0],
                        [30, 20],
                        &mut rng,
                    )?;
                    let z = m.position()[2];
                    peak = peak.max(z);
                    if peak > 0 && m.position[2] <= 0. {
                        land = m.animation.frame;
                        break;
                    }
                    if m.animation.finished {
                        break;
                    }
                }
                let [x, y, z] = m.position();
                eprintln!("MAP {map} MOB {id} slot {slot} → {x} {y} {z} peak {peak} land {land:?}");
                assert!((x - origin) * sign > 0);
                assert_eq!(z, 0);
                if slot == 0 {
                    assert_eq!((peak, y), (0, 235));
                } else {
                    assert!(peak > 0 && y > 235);
                    assert_eq!(land, Some(if slot <= 2 { 6 } else { 2 }));
                }
            }
        }
    }
    Ok(())
}

/// 真实 05、15、16、17 顺序。接收席不能提前出怪，也不能复用一个阵生成两只。
#[test]
fn vilmark_generator() -> Result<()> {
    for (map_id, id, index, delay) in [(5202, 837, 5006, 2000), (5203, 838, 16, 6000)] {
        let (pvf, room, mut host, party) = map_fixture(map_id, 52)?;
        let mut guest = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
        host.install_control(11, Some(party), 0);
        guest.install_control(22, Some(party), 0);
        let mut local = actor(&pvf, 11, [500, 180, 0])?;
        let remote = actor(&pvf, 11, [500, 180, 0])?;
        let mut world = ObjectWorld::default();
        let mut replica = ObjectWorld::default();
        for (w, r) in [(&mut world, false), (&mut replica, true)] {
            w.install_map_control(Arc::from([]), r);
            w.create_stationary(
                ObjectDefinition::load(&pvf, id)?.into(),
                [500, 180, 0],
                true,
                1,
                0,
                (MAP_OBJECT_NETWORK, Some(2)),
            )?;
        }
        let map = &room.collision;
        let mut seen = vec![];
        for now in [0, delay]
            .into_iter()
            .chain((delay + 1..delay + 2000).step_by(16))
        {
            world.update_devices(&pvf, 0, &mut local.objects, now)?;
            host.update_map_summons(&pvf, map, &mut local, &mut world, now)?;
            host.resolve_act_summons(&pvf, map, &mut local, now)?;
            let mut out = world.take_messages();
            host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
            for msg in transfer(0, out)? {
                match msg.opcode {
                    SET_STATE => {
                        let p = SetStatePacket::decode_body(&msg.body)?;
                        if p.network_id != MAP_OBJECT_NETWORK {
                            continue;
                        }
                        guest.receive_map_state(&mut replica, &p, now)?;
                    }
                    CREATE_PASSIVE_OBJECT => {
                        let p = StationaryObjectPacket::<10>::decode_body(&msg.body)?;
                        assert_eq!(now, delay + 1);
                        assert_eq!(p.position, [430, 179, 0]);
                        assert_eq!(host.monsters.len(), 1);
                        let mut bad = p.clone();
                        bad.data[0] ^= 1;
                        assert!(!guest.receive_generator_circle(&pvf, &replica, 11, &bad, now)?);
                        assert!(guest.receive_generator_circle(&pvf, &replica, 11, &p, now)?);
                        assert!(!guest.receive_generator_circle(&pvf, &replica, 11, &p, now)?);
                    }
                    SUMMON_MONSTER => {
                        let p = SummonPacket::decode_body(&msg.body)?;
                        let c = &host.monster_circles()[0];
                        assert!(c.layers[1].1.frame.unwrap() >= 9);
                        assert_ne!(p.monsters[0].identity, c.id);
                        assert_eq!((p.monsters[0].index, p.monsters[0].level), (index, 52));
                        let mut bad = p.clone();
                        bad.monsters[0].position[1] += 1;
                        assert!(!guest.receive_map_summon(
                            &pvf,
                            map,
                            &remote,
                            &mut replica,
                            bad,
                            now
                        )?);
                        assert!(guest.receive_map_summon(
                            &pvf,
                            map,
                            &remote,
                            &mut replica,
                            p.clone(),
                            now
                        )?);
                        assert!(!guest.receive_map_summon(
                            &pvf,
                            map,
                            &remote,
                            &mut replica,
                            p,
                            now
                        )?);
                    }
                    DESTROY_OBJECT => {
                        assert!(guest.remove_monster_circle(
                            11,
                            DestroyObjectPacket::decode_body(&msg.body)?.0
                        ))
                    }
                    _ => continue,
                }
                seen.push(msg.opcode);
            }
            if seen.last() == Some(&DESTROY_OBJECT) {
                break;
            }
        }
        assert_eq!(
            seen,
            [
                SET_STATE,
                CREATE_PASSIVE_OBJECT,
                SUMMON_MONSTER,
                DESTROY_OBJECT
            ]
        );
        for b in [&host, &guest] {
            assert!(b.monster_circles().is_empty());
            assert_eq!(b.monsters.len(), 2);
            let expected = if index == 16 { 0.4 } else { 1. };
            assert!((b.monsters[1].motion_scale() - expected).abs() < 1e-6);
        }
        if index == 5006 {
            // 837 实际交付的伊凡先走 5086C0 巡游分支。覆盖抽中反向与原地等待两种结果。
            for (battle, roll, retreat) in [(&mut host, 0, true), (&mut guest, 99, false)] {
                let m = &mut battle.monsters[1];
                let x = m.position()[0];
                let now = m.created + 50;
                assert_eq!(m.native_ai_mode.mode, 13);
                assert_eq!(m.movement_rate(), 582);
                let walk = m.native_mode_walk(map, Some([500, 180, 0]), now, || roll)?;
                m.move_to(map, walk, 50, now)?;
                if retreat {
                    assert!(m.position()[0] < x);
                } else {
                    assert_eq!(m.position()[0], x);
                }
                for (age, alpha) in [(0, 60), (125, 84), (375, 35)] {
                    m.last = Some(m.created + age);
                    assert_eq!(m.ivan_overlay(true), Some(([0; 2], [255, 0, 0, alpha])));
                    assert_eq!(m.ivan_overlay(false), None);
                }
                let x = m.position()[0];
                let owner = [0x111, 11];
                m.hp = m.max_hp() / 2;
                for (distance, job, object) in
                    [(220, 0, None), (219, 0, Some(21002)), (220, 1, Some(40008))]
                {
                    m.ivan_hit(x + distance, owner, job, object, now)?;
                    assert_ne!(m.native_ai_mode.mode, 20);
                }
                m.ivan_hit(
                    x - 220,
                    owner,
                    if retreat { 1 } else { 0 },
                    Some(21002),
                    now,
                )?;
                assert_eq!(m.native_ai_mode.mode, 20);
                assert_eq!(m.control.target, Some(crate::action::Key::Character(owner)));
                m.advance_native_notifications(now + 999)?;
                assert_eq!(m.native_ai_mode.mode, 20);
                m.advance_native_notifications(now + 1000)?;
                assert_eq!(m.native_ai_mode.mode, 7);
                assert_eq!((m.movement_rate(), m.attack_rate()), (1500, 500));
                for (age, alpha) in [(0, 100), (350, 160), (700, 220), (701, 220)] {
                    m.last = Some(now + 1000 + age);
                    assert_eq!(m.frenzy_color(), Some([255, 0, 0, alpha]));
                }
            }
        }
    }
    Ok(())
}

/// 一次更新跨过召唤阵末帧时，先跑怪物更新也不会提前收走阵或漏发下一波。
#[test]
fn vilmark_generator_long_frame() -> Result<()> {
    let (pvf, room, mut battle, _) = map_fixture(5203, 52)?;
    battle.install_control(11, None, 0);
    let mut player = actor(&pvf, 11, [500, 180, 0])?;
    let mut world = ObjectWorld::default();
    world.install_map_control(Arc::from([]), false);
    world.create_stationary(
        ObjectDefinition::load(&pvf, 838)?.into(),
        [500, 180, 0],
        true,
        1,
        0,
        (MAP_OBJECT_NETWORK, Some(2)),
    )?;
    let map = &room.collision;
    for (wave, start) in [6001, 12002].into_iter().enumerate() {
        world.update_devices(&pvf, 0, &mut player.objects, start)?;
        assert!(!battle.update_map_summons(&pvf, map, &mut player, &mut world, start)?);
        assert_eq!(battle.monster_circles().len(), 1);
        let now = start + battle.monster_circles()[0].layers[1].1.clip.duration_ms() + 1;
        battle.resolve_act_summons(&pvf, map, &mut player, now)?;
        assert!(battle.update_map_summons(&pvf, map, &mut player, &mut world, now)?);
        battle.resolve_act_summons(&pvf, map, &mut player, now)?;
        assert!(battle.monster_circles().is_empty());
        assert_eq!(battle.monsters.len(), wave + 2);
    }
    Ok(())
}

/// 血牙改变实例而不改变模板，松口不解除，再咬不重复叠乘。
#[test]
fn vilmark_blood_teeth() -> Result<()> {
    let (_, _, mut b, _) = map_fixture(5201, 52)?;
    let m = &mut b.monsters[0];
    assert!(!m.super_armor());
    for t in [0, 100] {
        assert!(m.receive_bite(17, &[0x111, 11], t)?);
        assert!(m.super_armor());
        assert!(m.receive_bite(18, &[], t + 1)?);
        m.switch(State::Waiting, t + 2)?;
        assert!(m.super_armor());
        assert_eq!(m.native_multipliers[&11], 1.2);
        assert!(
            m.layers()
                .iter()
                .any(|p| p.ends_with("/teethanimation/stay_100.ani")),
            "{:?}",
            m.layers()
        );
    }
    Ok(())
}

/// 两个生命门分开验证，检查实际穿戴的层及附魔后复制的攻击数据。
#[test]
fn vilmark_heart_ciel() -> Result<()> {
    let (pvf, room, mut b, _) = placement_fixture(5204, 3, 52)?;
    b.install_control(11, None, 0);
    let mut player = actor(&pvf, 11, [500, 180, 0])?;
    let m = &mut b.monsters[0];
    assert!(
        m.layers().iter().any(|p| p.contains("heart_50up")),
        "{:?}",
        m.layers()
    );
    m.hp = m.max_hp() / 2 - 1;
    m.switch(State::Knockback(0), 0)?;
    m.switch(State::Waiting, 1)?;
    b.update(&mut player, &room.collision, 2, &[])?;
    let m = &b.monsters[0];
    assert!(m.super_armor());
    let layers = m
        .layers()
        .iter()
        .enumerate()
        .filter_map(|(i, p)| m.layer_enabled(i).then_some(p))
        .collect::<Vec<_>>();
    assert!(
        !layers.iter().any(|p| p.contains("heart_50up")),
        "{layers:?}"
    );
    for part in ["heart_50down", "heart_glow_eyes"] {
        assert!(layers.iter().any(|p| p.contains(part)), "{layers:?}");
    }
    let (_, room, mut b, _) = map_fixture(5204, 52)?;
    b.install_control(11, None, 0);
    let m = &mut b.monsters[0];
    assert_eq!(
        m.receive_vilmark_state(&room.collision, 19, &[4], 0)?,
        Some(false)
    );
    assert_eq!(
        m.receive_vilmark_state(&room.collision, 19, &[2], 0)?,
        Some(true)
    );
    assert_eq!(
        m.receive_vilmark_state(&room.collision, 19, &[1], 0)?,
        Some(false)
    );
    let attack = m.data.skills[0].attack.as_ref().unwrap();
    assert_eq!(
        m.enchanted_attack(attack)
            .unwrap()
            .elemental_properties
            .into_iter()
            .collect::<Vec<_>>(),
        vec![2]
    );
    for now in [1, 500, 1200] {
        b.update(&mut player, &room.collision, now, &[])?;
        assert_eq!(b.monsters[0].vilmark_layers().count(), 3);
    }
    Ok(())
}

/// 统帅反击的两个下限均取等号，准备期不移动，切换动作后向攻击者加速。
#[test]
fn vilmark_captain() -> Result<()> {
    let (_, room, mut b, _) = map_fixture(5203, 52)?;
    let m = &mut b.monsters[0];
    assert_eq!(m.info.monster_index, 50071);
    m.position = [500., 235., 0.];
    for (x, d) in [(719, 1000), (720, 999)] {
        m.vilmark_hit(x, [0x111, 11], d, 0)?;
        assert!(!matches!(m.state, State::Attack(_)));
    }
    m.vilmark_hit(720, [0x111, 11], 1000, 0)?;
    assert!(matches!(m.state, State::Attack(_)));
    let mut rng = crate::random::SeededRandom { seed: 123 };
    for now in (0..=900).step_by(20) {
        let mut frames = m.advance_body(now)?;
        m.advance_attack_motion(
            &room.collision,
            now,
            20,
            &mut frames,
            true,
            [720, 235, 0],
            [30, 20],
            &mut rng,
        )?;
        if now <= 700 {
            assert_eq!(m.position()[0], 500);
        }
    }
    assert!(m.position()[0] > 550, "{:?} {:?}", m.position(), m.state);
    Ok(())
}

/// 使用实际 13 回调和 14 正文，核对 +32C 防御响应与主体霸体、抓取开关相互独立。
#[test]
fn vilmark_ivan_defense() -> Result<()> {
    let (pvf, room, mut host, party) = map_fixture(5202, 52)?;
    let mut peer = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    host.install_control(11, Some(party), 0);
    peer.install_control(22, Some(party), 0);
    let m = &mut host.monsters[0];
    let [x, y, _] = m.position();
    let mut player = actor(&pvf, 11, [x - 20, y, 0])?;
    let mut remote = actor(&pvf, 11, [x - 20, y, 0])?;
    remote.runtime.controlling = false;
    m.advance_body(0)?;
    peer.monsters[0].advance_body(0)?;
    for (now, reaction, ignore, expected) in
        [(0, 1, 0, 0), (20, 2, 0, 0), (21, 1, 1, 3), (22, 2, 1, 4)]
    {
        let before = m.hp;
        let packet = crate::global::network::SendHitObjectPacket(
            &mut player,
            [0x111, 11],
            m.identity(),
            CollisionBox::from_bounds([x, y, 0, 10, 10, 10]),
            false,
        );
        for (target, actor, rules, effects, control) in [
            (&mut *m, &mut player, &host.rules, &mut host.effects, true),
            (
                &mut peer.monsters[0],
                &mut remote,
                &peer.rules,
                &mut peer.effects,
                false,
            ),
        ] {
            actor.runtime.resources.now_ms = now;
            actor
                .runtime
                .resources
                .motions
                .hit_history
                .reset_for_attack();
            actor.runtime.resources.motions.attack = AttackInfo {
                absolute_damage: 10,
                damage_reaction: reaction,
                lift_up: 400,
                ignore_super_armor: ignore,
                hit_integer: if now == 0 { 20 } else { 0 },
                ..Default::default()
            };
            assert!(target.receive_attack(actor, &packet, control, rules, effects, None)?);
            if now == 0 {
                assert_eq!(target.object_elapsed(10, 10)?, (0, true));
                assert_eq!(target.object_elapsed(20, 10)?, (0, false));
                assert!(!target.animation.IsPause());
            }
        }
        assert_eq!(m.state_packet().state, expected);
        if ignore == 0 {
            assert!(m.eligible_for_grab());
        }
        m.update_armor(now);
        assert!(m.armor.is_none());
        assert!(!m.damage_protected());
        assert_eq!(peer.monsters[0].hp, before);
        assert!(peer.monsters[0].take_damage_reports().is_empty());
        let reports = m.take_damage_reports();
        assert_eq!(reports.len(), 1);
        let report = HpDamagePacket::decode_body(&reports[0].message().body)?;
        assert_eq!(report.response, 1);
        assert!(report.damage > 0 && report.applied == before - m.hp);
        assert!(peer.receive_damage(11, report, &room.collision)?);
        assert_eq!(peer.monsters[0].hp, m.hp);
    }
    assert!(!host.effects.is_empty());
    m.apply_damage(m.hp, Some(11), &AttackInfo::default(), facing(true), 0, 23)?;
    assert_eq!((m.hp, m.state), (0, State::Down));
    Ok(())
}

/// 5202 受击进入预警，跨过一秒后必须在远处起跑，04 给观察者实速，靠近才自爆。
#[test]
fn vilmark_ivan_pursuit() -> Result<()> {
    let (pvf, room, mut host, party) = map_fixture(5202, 52)?;
    let mut peer = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    host.install_control(11, Some(party), 0);
    peer.install_control(22, Some(party), 0);
    let m = &mut host.monsters[0];
    let [x, y, _] = m.position();
    let mut player = actor(&pvf, 11, [x - 190, y, 0])?;
    let mut remote = actor(&pvf, 11, [x - 190, y, 0])?;
    remote.runtime.controlling = false;
    let packet = crate::global::network::SendHitObjectPacket(
        &mut player,
        [0x111, 11],
        m.identity(),
        CollisionBox::from_bounds([x, y, 0, 10, 10, 10]),
        false,
    );
    for (battle, actor, controller) in [
        (&mut host, &mut player, true),
        (&mut peer, &mut remote, false),
    ] {
        let m = &mut battle.monsters[0];
        m.advance_body(0)?;
        m.hp = m.max_hp() / 2;
        actor.runtime.resources.motions.attack = AttackInfo {
            absolute_damage: 10,
            damage_reaction: 2,
            lift_up: 400,
            ..Default::default()
        };
        assert!(m.receive_attack(
            actor,
            &packet,
            controller,
            &battle.rules,
            &mut battle.effects,
            None
        )?);
        assert_eq!(m.state_packet().state, 0);
        assert_eq!(m.native_ai_mode.mode, 20);
        assert_eq!(m.movement_rate(), 800);
    }
    let mut chased = false;
    for now in (0..=6000).step_by(20) {
        peer.monsters[0].advance_native_notifications(now)?;
        host.update(&mut player, &room.collision, now, &[])?;
        let mut out = Vec::new();
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            if matches!(msg.opcode, MOTION | SET_STATE | SET_HP) {
                let p = ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                    .unwrap();
                assert!(peer.receive_object(11, p, &room.collision)?);
            }
        }
        let m = &host.monsters[0];
        if now < 1000 {
            assert_eq!(m.native_ai_mode.mode, 20);
            assert_eq!(m.position(), [x, y, 0]);
            assert_eq!(m.walking_velocity, [0.; 2]);
        } else if m.state == State::Moving && !chased {
            assert_eq!(m.native_ai_mode.mode, 7);
            assert_eq!(m.movement_rate(), 2240);
            assert_eq!(m.attack_rate(), 600);
            assert_eq!(m.animation.speed_percent, 224.);
            let horizontal = crate::character::movement::walking_parameters([1.; 2])?[0];
            let chase = horizontal.resolve(MovementDirection::Left, false, 2240);
            assert_eq!(m.walking_velocity, [chase.velocity, 0.]);
            assert_eq!(peer.monsters[0].walking_velocity, m.walking_velocity);
            assert_eq!(
                peer.monsters[0].animation.speed_percent,
                m.animation.speed_percent
            );
            chased = true;
        }
        if m.act_destroyed {
            break;
        }
    }
    let m = &host.monsters[0];
    assert!(
        chased && m.act_destroyed && m.position()[0] < x,
        "chased={chased} retired={} mode={} state={:?} pos={:?} target={:?} awake={} speed={}",
        m.act_destroyed,
        m.native_ai_mode.mode,
        m.state,
        m.position(),
        m.control.target,
        m.awake,
        m.movement_rate()
    );
    assert_eq!(m.objects.instances.len(), 1);
    Ok(())
}

/// 对照 5BB320 和 4C94B0。移动中切换模式不重启动画，重复进入不叠加，退出保留其他来源的倍率。
#[test]
fn vilmark_ivan_mode_speed() -> Result<()> {
    let (_, _, mut battle, _) = map_fixture(5202, 52)?;
    let m = &mut battle.monsters[0];
    m.switch(State::Moving, 0)?;
    for (now, mode, expected) in [
        (0, 13, 776),
        (20, 4, 880),
        (40, 5, 1080),
        (60, 6, 1200),
        (80, 20, 800),
        (100, 7, 2240),
        (120, 7, 2240),
        (140, 4, 880),
    ] {
        m.change_native_ai_mode(mode, now)?;
        m.advance_body(now)?;
        assert_eq!((m.movement_rate(), m.attack_rate()), (expected, 600));
        assert_eq!(
            m.animation.speed_percent,
            crate::character::movement_control::animation_speed_percent(expected)
        );
    }
    m.native_multipliers.insert(11, 1.25);
    m.change_native_ai_mode(7, 160)?;
    assert_eq!(m.movement_rate(), 2440);
    m.change_native_ai_mode(20, 180)?;
    assert_eq!(m.movement_rate(), 1000);
    Ok(())
}

/// 过半血只切换一次攻击表，槽一在原被动对象发出后注销来源。
#[test]
fn vilmark_ivan() -> Result<()> {
    let (pvf, room, mut b, _) = map_fixture(5202, 52)?;
    b.install_control(11, None, 0);
    let m = &mut b.monsters[0];
    let [x, y, _] = m.position();
    let mut player = actor(&pvf, 11, [x + 20, y, 0])?;
    assert_eq!(m.ivan_overlay(true), None);
    let (offset, _) = m.ivan_overlay(false).unwrap();
    assert!(offset.iter().all(|n| (-4..=3).contains(n)));
    m.ivan_hit(x, [0x111, 11], 0, None, 0)?;
    assert_ne!(m.native_ai_mode.mode, 20);
    m.hp = m.max_hp() / 2;
    m.resurrection_protected = true;
    m.ivan_hit(x, [0x111, 11], 0, None, 0)?;
    assert_ne!(m.native_ai_mode.mode, 20);
    m.resurrection_protected = false;
    m.ivan_hit(x, [0x111, 11], 0, None, 0)?;
    assert_eq!(m.ivan_overlay(true), Some(([0; 2], [255, 0, 0, 150])));
    assert_eq!(m.frenzy_color(), None);
    assert_eq!(m.ivan_overlay(false).unwrap().1, [255, 0, 0, 200]);
    assert_eq!(m.native_ai_mode.mode, 20);
    for t in (0..=5000).step_by(20) {
        b.update(&mut player, &room.collision, t, &[])?;
        if b.monsters[0].act_destroyed {
            break;
        }
    }
    let m = &b.monsters[0];
    assert!(
        m.act_destroyed,
        "{:?} {} {:?} {:?}",
        m.state,
        m.native_ai_mode.mode,
        m.position(),
        m.control.target
    );
    assert_eq!(m.objects.instances.len(), 1);
    Ok(())
}

/// 第一阶段生成机器人，机器人在倒计时结束后爆炸并各自调用四次直接召唤。
#[test]
fn vilmark_robot() -> Result<()> {
    let (pvf, room, mut b, party) = map_fixture(5206, 55)?;
    b.install_control(11, Some(party), 0);
    let mut guest = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    guest.install_control(22, Some(party), 0);
    let other = actor(&pvf, 22, [100, 180, 0])?;
    let mut player = actor(&pvf, 11, [500, 180, 0])?;
    b.monsters[0].hp = b.monsters[0].max_hp() * 79 / 100;
    for now in (0..=3000).step_by(40) {
        b.update(&mut player, &room.collision, now, &[&other])?;
        b.resolve_act_summons(&pvf, &room.collision, &mut player, now)?;
        if b.monsters.len() > 1 {
            assert_eq!(b.monsters.len(), 5);
            b.update(&mut player, &room.collision, now + 1, &[&other])?;
            assert!(b.monsters[0].damage_protected());
            assert_eq!(b.monsters[0].vilmark_layers().count(), 1);
            let boss=&b.monsters[0];
            let (_,clock,position,scale)=boss.vilmark_layers().next().unwrap();
            let [x,y,z]=boss.position();
            assert_eq!((position,clock.image_rate,scale),([x,y-20,z],Some([boss.motion_scale();2]),1.));
            break;
        }
    }
    assert_eq!(b.monsters.len(), 5);
    let mut out = vec![];
    let end = b.monsters[1].created + 20000;
    b.collect_peer([0x111, 11], [0; 2], end - 20000, &mut out)?;
    for msg in out.drain(..).filter(|m| m.opcode == SUMMON_MONSTER) {
        let p = SummonPacket::decode_body(&msg.body)?;
        assert!(guest.receive_summon(&pvf, &room.collision, &player, p, end - 20000)?);
    }
    assert_eq!(guest.monsters.len(), 5);
    // 固定此次倒计时的控制席，排除两秒一次的自动重新分配。
    for battle in [&mut b, &mut guest] {
        for m in &mut battle.monsters {
            m.set_master(Some(11), end - 600);
        }
    }
    for t in [end - 600, end - 1, end] {
        b.update(&mut player, &room.collision, t, &[&other])?;
        b.resolve_act_summons(&pvf, &room.collision, &mut player, t)?;
        if t < end {
            assert_eq!(b.monsters.len(), 5);
        }
        assert_eq!(b.robot_alert().is_some(), t < end);
        let sounds = b.take_object_audio();
        let stops = sounds.iter().filter(|v| v.2 == 17 && v.3.is_none()).count();
        assert_eq!(stops, if t == end - 600 { 4 } else { 0 });
    }
    assert_eq!(b.monsters.len(), 21);
    for index in [50071, 5005, 5006, 5007] {
        assert_eq!(
            b.monsters
                .iter()
                .filter(|m| m.info.monster_index == index && m.info.monster_level == 52)
                .count(),
            4
        );
    }
    b.collect_peer([0x111, 11], [0; 2], end, &mut out)?;
    // 对另一批机器人反转 05 与 15 的交付次序，覆盖两条位置校验入口。
    out.sort_by_key(|msg| match msg.opcode {
        SET_STATE => SetStatePacket::decode_body(&msg.body)
            .map_or(1, |p| if p.object_id % 2 == 0 { 0 } else { 2 }),
        _ => 1,
    });
    for msg in out {
        match msg.opcode {
            SUMMON_MONSTER => {
                let p = SummonPacket::decode_body(&msg.body)?;
                assert!(guest.receive_summon(&pvf, &room.collision, &player, p.clone(), end)?);
                assert!(!guest.receive_summon(&pvf, &room.collision, &player, p, end)?);
            }
            CREATE_PASSIVE_OBJECT => {
                if let Ok(p) = StationaryObjectPacket::<0>::decode_body(&msg.body)
                    && p.index == 40002
                {
                    let mut bad = p.clone();
                    bad.position[0] = -1;
                    assert!(!guest.receive_laser(11, &bad, &room.collision, end)?);
                    if p.owner.unwrap()[1] % 2 == 0 {
                        bad.position = p.position;
                        bad.position[0] += 1;
                        assert!(!guest.receive_laser(11, &bad, &room.collision, end)?);
                    }
                    assert!(guest.receive_laser(11, &p, &room.collision, end)?);
                    assert!(!guest.receive_laser(11, &p, &room.collision, end)?);
                }
            }
            SET_STATE => {
                let p = SetStatePacket::decode_body(&msg.body)?;
                if p.state == 17 {
                    if p.object_id % 2 != 0 {
                        let mut bad = p.clone();
                        bad.arguments[1] += 1;
                        assert!(!guest.receive_object(
                            11,
                            ObjectMessage::State(bad),
                            &room.collision
                        )?);
                    }
                    assert!(guest.receive_object(11, ObjectMessage::State(p), &room.collision)?);
                }
            }
            _ => {}
        }
    }
    assert_eq!(guest.monsters.len(), 21);
    assert!(
        guest.monsters[1..5]
            .iter()
            .all(|m| !m.visible() && m.objects.instances.len() == 1)
    );
    for m in &b.monsters[1..5] {
        assert!(!m.visible());
        assert_eq!(m.objects.instances.len(), 1);
    }
    Ok(())
}

/// 反击激光只对累计伤害超过参数的来源生成一次，咆哮结束后仍能交付剩余落雷。
#[test]
fn vilmark_cow_attacks() -> Result<()> {
    for slot in [2, 3, 5] {
        let (pvf, room, mut b, party) = map_fixture(5206, 55)?;
        let mut guest = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
        b.install_control(11, Some(party), 0);
        guest.install_control(22, Some(party), 0);
        let mut player = actor(&pvf, 11, [500, 235, 0])?;
        let other = actor(&pvf, 22, [150, 235, 0])?;
        let m = &mut b.monsters[0];
        m.position = [800., 235., 0.];
        m.right = false;
        if slot == 2 {
            m.vilmark_hit(500, [0x111, 11], 500, 9999)?;
            assert!(!matches!(m.state, State::Attack(_)));
            m.vilmark_hit(500, [0x111, 11], 1, 10001)?;
        } else {
            m.start_native_slot(slot, 10001)?;
        }
        assert_eq!(m.state, State::Attack(m.data.attack_slot(slot).unwrap()));
        let mut warnings = 0;
        let mut flame = false;
        for now in (10001..=11601).step_by(25) {
            b.update(&mut player, &room.collision, now, &[&other])?;
            b.resolve_zealots(&pvf, &room.collision, &mut player, now)?;
            let m = &b.monsters[0];
            flame |= m.super_armor() && m.native.flame.is_some();
            let mut out = vec![];
            b.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
            for msg in out {
                if msg.opcode == CREATE_PASSIVE_OBJECT
                    && let Ok(p) = StationaryObjectPacket::<24>::decode_body(&msg.body)
                    && p.index == 48012
                {
                    let d = dnf_protocol::peer::WarningData::header(&p.data)?;
                    assert_eq!(d.index, if slot == 2 { 30303 } else { 30070 });
                    assert!(guest.receive_monster_warning(&pvf, 11, &p, &room.collision, now)?);
                    assert!(!guest.receive_monster_warning(&pvf, 11, &p, &room.collision, now)?);
                    warnings += 1;
                }
            }
        }
        match slot {
            2 => assert_eq!(warnings, 1),
            3 => assert!(flame),
            _ => assert!(warnings > 3 && warnings <= 36, "{warnings}"),
        }
    }
    Ok(())
}

/// 以同一房间生成器实际召唤的普通伊凡验证追击、自爆等级和创建次数。
#[test]
fn vilmark_spawned_ivan() -> Result<()> {
    let (pvf, room, mut b, party) = map_fixture(5202, 52)?;
    b.install_control(11, Some(party), 0);
    let mut player = actor(&pvf, 11, [500, 180, 0])?;
    let other = actor(&pvf, 22, [1400, 310, 0])?;
    let mut world = ObjectWorld::default();
    world.install_map_control(Arc::from([]), false);
    world.create_stationary(
        ObjectDefinition::load(&pvf, 837)?.into(),
        [500, 180, 0],
        true,
        1,
        0,
        (MAP_OBJECT_NETWORK, Some(2)),
    )?;
    let map = &room.collision;
    world.update_devices(&pvf, 0, &mut player.objects, 2001)?;
    b.update_map_summons(&pvf, map, &mut player, &mut world, 2001)?;
    let start = 2002 + b.monster_circles()[0].layers[1].1.clip.duration_ms();
    b.resolve_act_summons(&pvf, map, &mut player, start)?;
    b.update_map_summons(&pvf, map, &mut player, &mut world, start)?;
    b.resolve_act_summons(&pvf, map, &mut player, start)?;
    let id = b.monsters[1].identity();
    let mut out = vec![];
    let mut warning = false;
    let mut chase = false;
    // 先让角色与满血的普通伊凡在同一位置相遇，跨过多次 51CF90。
    for t in (start..start + 4000).step_by(20) {
        b.update(&mut player, map, t, &[&other])?;
        let m = &b.monsters[1];
        assert!(
            !matches!(m.native_ai_mode.mode, 20 | 7) && !m.act_destroyed,
            "满血误触发 t={} hp={}/{} 条件={:?} 模式={}",
            t - start,
            m.hp,
            m.max_hp(),
            m.ai_condition(),
            m.native_ai_mode.mode
        );
    }
    assert_eq!(b.monsters[1].ai_condition(), Some([2, 0]));
    b.monsters[1].hp = b.monsters[1].max_hp() / 2;
    for t in (start + 4000..start + 16000).step_by(20) {
        b.update(&mut player, map, t, &[&other])?;
        let m = &b.monsters[1];
        if !m.act_destroyed && m.hp > 0 {
            if m.native_ai_mode.mode == 20 {
                assert_eq!(m.ai_condition(), Some([0, 0]));
                assert_eq!(m.ivan_overlay(true), Some(([0; 2], [255, 0, 0, 150])));
                assert_eq!(m.frenzy_color(), None);
                warning = true;
            } else if m.native_ai_mode.mode == 7 {
                assert!(warning);
                assert!(m.frenzy_color().is_some());
                chase = true;
            }
        }
        b.collect_peer([0x111, 11], [0; 2], t, &mut out)?;
        if b.monsters[1].acknowledged {
            break;
        }
    }
    let m = &b.monsters[1];
    assert!(
        m.acknowledged,
        "{:?} {} {:?} {:?}",
        m.state,
        m.native_ai_mode.mode,
        m.position(),
        m.control.target
    );
    let blasts = out
        .iter()
        .filter(|msg| msg.opcode == CREATE_PASSIVE_OBJECT)
        .filter_map(|msg| StationaryObjectPacket::<0>::decode_body(&msg.body).ok())
        .filter(|p| p.owner == Some(id) && p.index == 40008)
        .collect::<Vec<_>>();
    assert_eq!(blasts.len(), 1);
    assert_eq!(blasts[0].parameter, 30);
    assert!(warning && chase);
    assert!(m.ivan_overlay(true).is_none());
    assert!(m.frenzy_color().is_none());
    Ok(())
}

/// 目标权重不含出血，选定目标后只在变更身份时读取出血台词。
#[test]
fn vilmark_bleeding_target() -> Result<()> {
    use crate::character::active_status::ActiveStatus;
    let (pvf, room, mut b, _) = map_fixture(5201, 52)?;
    b.install_control(11, None, 0);
    let m = &mut b.monsters[0];
    let [x, y, _] = m.position();
    assert!(!m.data.targeting.score.statuses[ActiveStatus::Bleeding as usize]);
    let mut player = actor(&pvf, 11, [x - 100, y, 0])?;
    assert!(player.runtime.set_active_status(
        ActiveStatus::Bleeding,
        1,
        5000,
        &[1],
        Default::default()
    )?);
    m.control.target = Some(crate::action::Key::Character([0x111, 11]));
    m.take_speech(|| 99);
    b.update(&mut player, &room.collision, 1, &[])?;
    assert!(b.monsters[0].take_speech(|| 99).is_some());
    b.update(&mut player, &room.collision, 2, &[])?;
    assert!(b.monsters[0].take_speech(|| 99).is_none());
    Ok(())
}

/// 从状态十七推进到真实咬击，检查六十级受体的命中血花、异常动画和首轮持续伤害。
#[test]
fn vilmark_bite_bleeding() -> Result<()> {
    use crate::character::active_status::ActiveStatus::Bleeding;
    for (map, row, level, bleed) in [
        (5201, 0, 51, true),
        (5205, 0, 52, true),
        (5204, 0, 52, false),
        (5204, 3, 53, false),
    ] {
        let (pvf, room, mut b, _) = placement_fixture(map, row, level)?;
        b.install_control(11, None, 0);
        let mut player = PlayerCharacter::load_job(&pvf, 0, [500., 235., 0.], 0, 0, 60, 0)?;
        player.runtime.network_identity = Some([0x111, 11]);
        player.runtime.damage.clock = || 0;
        player.update(0, &Default::default(), Some(&room.collision))?;
        let m = &mut b.monsters[0];
        m.position = [470., 235., 40.];
        m.right = true;
        assert!(m.receive_bite(17, &[0x111, 11], 0)?);
        for slot in 0..=4 {
            let atk = m.data.skills[m.data.attack_slot(slot).unwrap()]
                .attack
                .as_ref()
                .unwrap();
            let status = &atk.active_status[0];
            if bleed {
                assert_eq!((status.status, status.level), (11, i32::from(level)));
            } else {
                assert_eq!(status.status, 18);
            }
        }
        let now = m.animation.clip.duration_ms();
        // 固定命中和万分位抽取，不绕过六十级角色的等级差与抗性。
        player.runtime.damage.random.borrow_mut().seed = 4022;
        player.runtime.resources.now_ms = now;
        b.update(&mut player, &room.collision, now, &[])?;
        player.advance_particles(&pvf)?;
        let r = &mut player.runtime;
        assert!(
            b.effects
                .iter()
                .flat_map(|e| e.layers())
                .any(|p| p.contains("splashblood"))
        );
        assert_eq!(r.has_active_status(Bleeding), bleed, "MAP {map}");
        if bleed {
            assert_eq!(
                r.resources.statuses.get(Bleeding).level(None),
                i32::from(level)
            );
            assert!(
                r.resources
                    .statuses
                    .layers()
                    .any(|l| l.owner == Some(Bleeding) && l.path.ends_with("/bleeding.ani"))
            );
            let packet = r
                .resources
                .statuses
                .outgoing
                .iter()
                .find(|p| p.status == 11)
                .unwrap();
            assert_eq!(
                (packet.target, packet.level, packet.source),
                (
                    [0x111, 11],
                    u16::from(level),
                    Some(b.monsters[0].identity())
                )
            );
            let hp = r.hp.value;
            r.resources.now_ms += 501;
            r.update_active_statuses()?;
            assert!(r.hp.value < hp);
        }
    }
    Ok(())
}

/// 机器人在控制席实际移动。逐个击杀需停止各自时钟，全部死亡后不得再生成任何怪物。
#[test]
fn vilmark_robot_retreat() -> Result<()> {
    let (pvf, room, mut b, _) = map_fixture(5206, 55)?;
    b.install_control(11, None, 0);
    let mut p = actor(&pvf, 11, [600, 235, 0])?;
    b.monsters[0].hp = b.monsters[0].max_hp() * 79 / 100;
    for now in (0..=3000).step_by(20) {
        b.update(&mut p, &room.collision, now, &[])?;
        b.resolve_act_summons(&pvf, &room.collision, &mut p, now)?;
        if b.monsters.len() == 5 {
            break;
        }
    }
    assert_eq!(b.robot_alert(), Some("ROBOT_ALERT_LOOP"));
    assert_eq!(
        b.take_object_audio()
            .iter()
            .filter(|v| v.3 == Some("ROBOT_CLICK_LOOP"))
            .count(),
        4
    );
    let start = b.monsters[1].created;
    b.monsters[1].position = [700., 235., 0.];
    let mut origin = None;
    for now in (start + 20..=start + 3000).step_by(20) {
        let x = b.monsters[1].position()[0];
        b.update(&mut p, &room.collision, now, &[])?;
        let robot = &b.monsters[1];
        if robot.native_ai_mode.mode == 25 {
            let (entered, from, target) = *origin.get_or_insert((now, x, p.runtime.position()[0]));
            if now - entered >= 200 {
                let after = robot.position()[0];
                eprintln!("robot t={entered} x={from} target={target} moved to {after}");
                assert!(if from < target {
                    after < from
                } else {
                    after > from
                });
                break;
            }
        }
    }
    assert!(origin.is_some_and(|(t, _, _)| t + 200 <= start + 3000));
    for i in 1..=4 {
        let id = b.monsters[i].identity();
        b.monsters[i].confirm_death()?;
        let sounds = b.take_object_audio();
        assert_eq!(
            sounds
                .iter()
                .filter(|v| v.0 == id && v.2 == 17 && v.3.is_none())
                .count(),
            1
        );
        assert!(b.take_object_audio().is_empty());
        assert_eq!(b.robot_alert().is_some(), i < 4);
    }
    for now in [start + 2000, start + 20001] {
        b.update(&mut p, &room.collision, now, &[])?;
        b.resolve_act_summons(&pvf, &room.collision, &mut p, now)?;
        assert!(!b.monsters[0].damage_protected());
        assert!(
            b.monsters
                .iter()
                .all(|m| matches!(m.info.monster_index, 17 | 60011))
        );
    }
    Ok(())
}

/// 从抓取准备动作的真实攻击框进入十七，不手动调用抓取。经过状态九后验证实际垂直轨迹。
#[test]
fn vilmark_cow_throw() -> Result<()> {
    let (pvf, room, mut b, _) = map_fixture(5206, 55)?;
    b.install_control(11, None, 0);
    let map = &room.collision;
    let mut p = PlayerCharacter::load_job(&pvf, 0, [740., 235., 0.], 0, 0, 60, 0)?;
    let id = [0x111, 11];
    p.runtime.network_identity = Some(id);
    p.runtime.damage.clock = || 0;
    p.runtime.damage.random.borrow_mut().seed = 4022;
    b.monsters[0].position = [800., 235., 0.];
    b.monsters[0].right = false;
    let i = b.monsters[0].data.attack_slot(4).unwrap();
    for now in [14999, 15000] {
        p.update(now, &Default::default(), Some(map))?;
        b.update(&mut p, map, now, &[])?;
        assert_eq!(b.monsters[0].attack_timers[i].ready(0, now), now == 15000);
    }
    let m = &mut b.monsters[0];
    m.position = [800., 235., 0.];
    m.right = false;
    assert!(
        m.data.skills[i]
            .attack
            .as_ref()
            .is_some_and(|a| a.attack_enemy && !a.weapon_damage_apply)
    );
    m.start_native_slot(4, 15001)?;
    let mut peak = 0;
    let mut held = false;
    let mut launches = 0;
    for t in (15001..19001).step_by(20) {
        p.update(t, &Default::default(), Some(map))?;
        p.apply_state_notification(None)?;
        b.update(&mut p, map, t, &[])?;
        let c = b.monster_control(id);
        held |= c.held;
        launches += usize::from(c.down.is_some());
        if p.runtime.update_object_hold(c.held, false, c.down) {
            p.apply_state_notification(None)?;
        }
        peak = peak.max(p.runtime.position()[2]);
        if p.runtime.throw_hidden {
            break;
        }
    }
    assert!(
        held && launches == 1 && peak > 480 && p.runtime.throw_hidden,
        "held={held} launches={launches} peak={peak}"
    );
    Ok(())
}

/// 每个血量阶段只直召报警机器人，已击杀的波次不得在同一血线反复出现。
#[test]
fn vilmark_cow_waves() -> Result<()> {
    let (pvf, room, mut b, _) = map_fixture(5206, 55)?;
    b.install_control(11, None, 0);
    let mut p = actor(&pvf, 11, [300, 235, 0])?;
    let mut now = 0;
    for (percent, count) in [(79, 4), (59, 7), (39, 10), (19, 14)] {
        b.monsters[0].switch(State::Waiting, now)?;
        b.monsters[0].hp = b.monsters[0].max_hp() * percent / 100;
        for _ in 0..100 {
            now += 40;
            b.update(&mut p, &room.collision, now, &[])?;
            b.resolve_act_summons(&pvf, &room.collision, &mut p, now)?;
            if b.monsters.iter().skip(1).any(|m| m.hp > 0) {
                break;
            }
        }
        let mut alive = 0;
        for m in b.monsters.iter_mut().skip(1).filter(|m| m.hp > 0) {
            assert_eq!((m.info.monster_index, m.info.monster_level), (60011, 52));
            alive += 1;
            m.confirm_death()?;
        }
        assert_eq!(alive, count);
        b.monsters[0].switch(State::Waiting, now)?;
        now += 1;
        b.update(&mut p, &room.collision, now, &[])?;
        assert!(
            !matches!(b.monsters[0].state,State::Attack(i) if b.monsters[0].data.skills[i].index==1)
        );
    }
    Ok(())
}
