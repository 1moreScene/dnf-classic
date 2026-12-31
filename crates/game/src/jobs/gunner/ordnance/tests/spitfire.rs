//! 手雷实装路径与原报文回放。数值来自当前 SKL 的模式表，另改动单列核对读取时刻。
use super::*;
use crate::character::{active_status::ActiveStatusSource, skill_use::SkillShortcut};
use dnf_protocol::peer::ActiveStatusPacket;

/// 从转职资料建立一名控制端或观察端，保留各自的 CHR 和决斗场参数。
fn expert(
    a: &Archive,
    job: u8,
    rank: u8,
    arena: bool,
    peer: bool,
    cancel: bool,
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, [300., 300., 0.], 0, 0, 60, 4)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.install_skills(
        a,
        &[
            [56, 5],
            [57, rank],
            [58, rank],
            [87, u8::from(cancel)],
            [82, 1],
        ],
    )?;
    if arena {
        let table = Arc::new(
            dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
                .pvp_equalization()?,
        );
        p.install_pvp_skills(a, &table, &[])?;
    }
    p.objects.install_scene([0x111, 11], peer, [].into());
    p.runtime.controlling = !peer;
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 男女分别用三项快捷栏装填并连续投掷。间隔只约束同一槽，换房重新开放但保留余量。
#[test]
fn gunner_ordnance_spitfire_grenade_stock() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for job in [2, 5] {
        let mut p = expert(&a, job, 1, false, false, true)?;
        let mut now = 1;
        let mut counts = [0; 3];
        for (i, id) in GRENADE_SKILLS.into_iter().enumerate() {
            p.runtime.skill_input.entries[0] = Some(id);
            let s = &p.runtime.skills.skills[&id];
            counts[i] = s.static_data(0, None);
            let cost = s.mp_cost(-1, Some(&mut p.skill_environment.owner()))?;
            let before = p.usage.mp.value;
            frame(&mut p, now, true)?;
            assert_eq!(
                p.runtime.action.state.job::<GunnerState>(),
                Some(GunnerState::ReloadGrenade)
            );
            assert_eq!(before - p.usage.mp.value, cost);
            let clip = p.gunner_actions.ordnance.as_ref().unwrap().reload[i].path;
            assert!(
                p.effects
                    .animations
                    .iter()
                    .any(|v| v.attached && v.path == clip)
            );
            for _ in 0..90 {
                now += 10;
                frame(&mut p, now, false)?;
            }
            assert_eq!(p.runtime.action.state, CharacterState::Standing);
            assert!(
                !p.effects
                    .animations
                    .iter()
                    .any(|v| v.attached && v.path == clip)
            );
            assert_eq!(p.runtime.skill_effects.grenades.map(|load| load.getRemainLoadNumber()), counts);
            now += 10;
        }
        assert_eq!(
            p.counted_gauges()
                .map(|g| (g.slot, g.icon, g.stock))
                .collect::<Vec<_>>(),
            [(0, 0, counts[0]), (1, 4, counts[1]), (2, 2, counts[2])]
        );
        for (i, id) in GRENADE_SKILLS.into_iter().enumerate() {
            p.runtime.skill_input.entries[0] = Some(id);
            let interval = p.runtime.skills.skills[&id].static_data(5, None);
            assert!(matches!(p.skill_shortcut(id).0, SkillShortcut::InputOnly));
            frame(&mut p, now, true)?;
            assert!(matches!(p.skill_shortcut(id).0, SkillShortcut::Disabled));
            counts[i] -= 1;
            assert_eq!(p.runtime.action.state, CharacterState::Casting, "job {job} id {id} t {now} enabled {} ready {} deadlines {:?}", p.runtime.skills.skills[&id].IsCommandEnable(),p.runtime.skill_effects.grenade_ready(id,now), p.runtime.skill_effects.grenades);
            assert_eq!(p.runtime.skill_effects.grenades.map(|load| load.getRemainLoadNumber()), counts);
            assert_eq!(p.runtime.skill_effects.grenades[i].getEndCoolTime(), now + interval);
            assert!(
                !p.runtime
                    .skill_effects
                    .grenade_ready(id, now + interval - 1)
            );
            assert!(p.runtime.skill_effects.grenade_ready(id, now + interval));
            assert!(!p.runtime.skills.skills[&id].isInCoolTime(now));
            for _ in 0..150 {
                now += 10;
                frame(&mut p, now, false)?;
            }
            if interval > 1500 {
                assert!(matches!(p.skill_shortcut(id).0, SkillShortcut::Disabled));
            }
            now += 10;
        }
        p.leave_room_objects(now)?;
        assert_eq!(p.runtime.skill_effects.grenades.map(|load| load.getRemainLoadNumber()), counts);
        assert!(p.counted_gauges().all(|g| g.highlight_ms == 1000));
        p.clear_object_effects()?;
        assert!(p.counted_gauges().next().is_none());
    }
    Ok(())
}

/// 普通攻击强制装填与强制投掷共用 87，按禁用和启用两组真实输入核对。
#[test]
fn gunner_ordnance_spitfire_cancel() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for job in [2, 5] {
        for learned in [false, true] {
            let mut p = expert(&a, job, 1, false, false, learned)?;
            let mut now = 0;
            for id in GRENADE_SKILLS {
                p.runtime.skill_input.entries[0] = Some(id);
                for loaded in [false, true] {
                    enter(&mut p, CharacterState::NormalAttack, vec![0, 0])?;
                    now += 10;
                    frame(&mut p, now, true)?;
                    let state = if !learned {
                        CharacterState::NormalAttack
                    } else if loaded {
                        CharacterState::Casting
                    } else {
                        CharacterState::for_job(GunnerState::ReloadGrenade)
                    };
                    assert_eq!(
                        p.runtime.action.state, state,
                        "job {job} id {id} learned {learned} loaded {loaded}"
                    );
                    enter(&mut p, CharacterState::Standing, vec![])?;
                    now += 10;
                    frame(&mut p, now, false)?;
                    if !learned && !loaded {
                        enter(
                            &mut p,
                            CharacterState::for_job(GunnerState::ReloadGrenade),
                            vec![id],
                        )?;
                        enter(&mut p, CharacterState::Standing, vec![])?;
                    }
                }
            }
        }
    }
    Ok(())
}

/// 两种状态、两种身体、左右、打断、空地爆炸与两种模式。创建后改变技能列不得改写已发物件。
#[test]
fn gunner_ordnance_spitfire_grenade_peer() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for job in [2, 5] {
        for id in [57, 58] {
            for (rank, arena, drop, dir) in [
                (1, false, false, Direction::Right),
                (7, true, true, Direction::Left),
                (20, false, false, Direction::Left),
            ] {
                replay(&a, job, id, rank, arena, drop, dir)?;
            }
        }
    }
    Ok(())
}

/// 真实 15h 编解码、05h 和 09h 驱动观察端，受体控制席只提交一次 0Eh。
fn replay(
    a: &Archive,
    job: u8,
    id: i32,
    rank: u8,
    arena: bool,
    drop: bool,
    dir: Direction,
) -> Result<()> {
    let mut host = expert(a, job, rank, arena, false, true)?;
    let mut peer = expert(a, job, rank, arena, true, true)?;
    // 分离 04h 与 15h，接收端的投掷起点不应取自自己的角色快照。
    peer.runtime.physics.axes[0].position += 8.;
    peer.runtime.physics.axes[1].position -= 3.;
    let mut expected = Vec::new();
    let mut stat = Vec::new();
    let slot = grenade_slot(id)?;
    let kind = if id == 57 {
        ActiveStatus::Lightning
    } else {
        ActiveStatus::Freeze
    };
    for p in [&mut host, &mut peer] {
        p.runtime.resources.facing = dir;
        enter(
            p,
            CharacterState::for_job(GunnerState::ReloadGrenade),
            vec![id],
        )?;
        let s = p.runtime.skills.skills.get_mut(&id).unwrap();
        if rank == 20 {
            // 只改本次运行的输入列。强制状态命中，并使伤害、直径、状态、库存与投掷计时和原表不同。
            for i in [0, 1, 2, 3, 5] {
                s.data.static_data[i] += 1;
            }
            let row = usize::from(rank) - 1;
            for values in &mut s.data.level_info {
                values[row] += 1;
            }
            s.data.level_info[2][row] = 10000;
        }
        stat = s.data.static_data.clone();
        expected = s
            .data
            .level_info
            .iter()
            .map(|v| v[usize::from(rank) - 1])
            .collect();
        assert_eq!(s.level, i32::from(rank));
        if drop {
            enter(p, CharacterState::Running, vec![])?;
            assert!(p.runtime.skills.skills[&id].isInCoolTime(0));
        } else {
            enter(p, CharacterState::Standing, vec![])?;
            assert_eq!(p.runtime.skill_effects.grenades[slot].getRemainLoadNumber(), stat[0]);
            enter(
                p,
                CharacterState::Casting,
                Casting::arguments(id, stat[1], stat[2], 2).into(),
            )?;
            let load = p.runtime.skill_effects.grenades[slot];
            assert_eq!(load.getRemainLoadNumber(), stat[0] - 1);
            assert_eq!(load.getEndCoolTime(), stat[5]);
            p.runtime.resources.input_directions[1] = Direction::Up;
            enter(p, CharacterState::Casting, vec![1])?;
        }
    }
    let mut out = vec![];
    host.objects.publish_creations(0, &mut out)?;
    assert_eq!(out.len(), 1);
    let packet = PassiveObjectPacket::<ParticleMovement>::decode_particle(&out[0].body)?;
    assert_eq!(i32::from(packet.index), stat[6]);
    assert_eq!(packet.parameter, expected[0]);
    assert_eq!(packet.motion.right, dir == Direction::Right);
    assert_eq!(packet.data.len(), if id == 57 { 21 } else { 17 });
    assert_eq!(
        &packet.data[..2],
        &(stat[3 + usize::from(drop)] as u16).to_le_bytes()
    );
    assert_eq!(packet.data[4], kind as u8);
    let mut bad = packet.clone();
    bad.data[5] ^= 1;
    assert!(!peer.receive_grenade_moving(bad, 0, 0)?);
    let mut bad = packet.clone();
    bad.motion.gravity ^= 1;
    assert!(!peer.receive_grenade_moving(bad, 0, 0)?);
    assert!(peer.receive_grenade_moving(packet.clone(), 0, 0)?);
    assert!(!peer.receive_grenade_moving(packet.clone(), 0, 0)?);
    for p in [&mut host, &mut peer] {
        assert_eq!(
            p.objects.instances[0]
                .attack
                .as_ref()
                .unwrap()
                .active_status[0]
                .status,
            18
        );
        p.runtime
            .skills
            .skills
            .get_mut(&id)
            .unwrap()
            .data
            .level_info[0]
            .fill(1);
    }
    let mut explosions = 0;
    let mut removals = 0;
    for now in (10..=4300).step_by(10) {
        for p in [&mut host, &mut peer] {
            p.objects.advance(now, [300, 300, 0], true)?;
        }
        let mut messages = Vec::new();
        host.objects.publish_removals(&mut messages)?;
        messages.extend(host.objects.take_messages());
        for msg in messages {
            match msg.opcode {
                SET_STATE => {
                    let s = SetStatePacket::decode_body(&msg.body)?;
                    peer.objects.receive_object_state(&s, now)?;
                    if s.state != 4 {
                        continue;
                    }
                    explosions += 1;
                    for p in [&host, &peer] {
                        let o = &p.objects.instances[0];
                        let atk = o.attack.as_ref().unwrap();
                        assert!(!o.attack_boxes().is_empty());
                        assert_eq!(atk.damage, expected[0] as f32);
                        assert!((o.body_scale() - expected[1] as f32 / 300.).abs() < 1e-5);
                        assert_eq!(o.attached.len(), if id == 57 { 1 } else { 3 });
                        assert!(o.attached.iter().all(|layer| layer.scale == o.body_scale()));
                        assert_eq!(o.position()[2] > 30, !drop);
                        let applied = &atk.active_status[0];
                        assert_eq!(applied.status, kind as i32);
                        assert_eq!(applied.probability, expected[2] as f32 * 0.1);
                        assert_eq!(
                            (applied.level, applied.duration),
                            (expected[3], expected[4])
                        );
                        assert_eq!(applied.parameters, expected[5..]);
                    }
                    if rank == 20 {
                        let attack = host.objects.instances[0].attack.clone().unwrap();
                        let source = ActiveStatusSource {
                            identity: Some(packet.identity),
                            parent: Some(packet.owner),
                            level: 60,
                            user: true,
                            ..Default::default()
                        };
                        for p in [&mut host, &mut peer] {
                            p.runtime.apply_attack_statuses(&attack, source)?;
                        }
                        assert!(host.runtime.has_active_status(kind));
                        assert!(!peer.runtime.has_active_status(kind));
                        let messages = &host.runtime.resources.statuses.outgoing;
                        assert_eq!(messages.len(), 1);
                        let status = ActiveStatusPacket::decode_body(&messages[0].message()?.body)?;
                        assert!(peer.runtime.receive_active_status(&status, source)?);
                        assert!(peer.runtime.has_active_status(kind));
                        assert!(peer.runtime.resources.statuses.outgoing.is_empty());
                    }
                }
                SET_PARTICLE => {
                    let p = SetParticlePacket::decode_body(&msg.body)?;
                    assert!(peer.objects.receive_particle_change(&p, now)?);
                }
                DESTROY_OBJECT => {
                    let obj = DestroyObjectPacket::decode_body(&msg.body)?.0;
                    assert_eq!(obj, packet.identity);
                    peer.objects.receive_destroy(obj)?;
                    removals += 1;
                }
                _ => {}
            }
        }
    }
    assert_eq!((explosions, removals), (1, 1));
    assert!(host.objects.instances.is_empty() && peer.objects.instances.is_empty());
    assert!(peer.objects.take_messages().is_empty());
    Ok(())
}
