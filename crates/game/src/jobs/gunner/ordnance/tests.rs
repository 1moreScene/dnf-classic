//! 真 CHR、SKL、PTL、OBJ 和原协议回放。
use super::*;
mod spitfire;
use crate::{character::StateRequest, input::BindingInputContext};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, SET_PARTICLE, SET_STATE,
    SetParticlePacket, SetStatePacket,
};

/// 与游戏相同的枪手初始技能安装，副本只有观察权。
fn player(a: &Archive, job: u8, peer: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, [300., 300., 0.], 0, 0, 60, 0)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.install_skills(a, &[[27, 1], [56, 1]])?;
    p.objects.install_scene([0x111, 11], peer, [].into());
    p.runtime.controlling = !peer;
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 快捷栏实按，包含允许表和 19、05 的本地消费。
fn frame(p: &mut PlayerCharacter, t: i32, down: bool) -> Result<()> {
    let mut keys = BindingInputContext::default();
    keys.primary
        .set_key(p.skill_environment.bindings.shortcuts[0], down);
    let held = p
        .skill_environment
        .bindings
        .sample(&mut keys, &mut p.runtime, true);
    p.update(t, &held, None)?;
    p.apply_local_notifications()?;
    p.objects.advance(t, p.runtime.position(), true)
}

/// 换房先撤销未完成的装填。退回站立既不补满也不在新地图补发掉落弹。
#[test]
fn gunner_ordnance_reload_room_exit() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (job, peer) in [(2, false), (2, true), (5, false), (5, true)] {
        let mut p = player(&a, job, peer)?;
        enter(
            &mut p,
            CharacterState::for_job(GunnerState::ReloadGrenade),
            vec![56],
        )?;
        p.leave_room_objects(0)?;
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        let o = p.gunner_actions.ordnance.as_ref().unwrap();
        assert_eq!(p.runtime.skill_effects.grenades[0].getRemainLoadNumber(), 0);
        assert!(o.loading.is_none() && o.expected.is_none() && p.runtime.skill_effects.grenades[0].getEndCoolTime() == p.runtime.elapsed_ms() - 1000);
        assert!(
            !p.effects
                .animations
                .iter()
                .any(|e| e.attached && e.path == o.reload[0].path)
        );
        assert!(p.objects.instances.is_empty());
    }
    Ok(())
}

/// 5632C6 和 563509 取魔法武器倍率，56 未声明此项。换枪不能改写已经离手的 PTL 和 ATK。
#[test]
fn gunner_ordnance_weapons() -> Result<()> {
    for job in [2, 5] {
        weapons(job)?;
    }
    Ok(())
}

/// 分别安装 Gunner、ATGunner 的 CHR 和装备修正，比较 27 的 S1、56 的 S0 与 L0。
fn weapons(job: u8) -> Result<()> {
    use crate::character::{equipment::EquipmentRules, weapon::GunnerWeapon};
    use dnf_protocol::player::EquippedItem;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&a, job)?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let removed = rules.collect(&a, &catalog, job, &[])?;
    let (cool, scale, stock, base, extra) = if job == 5 {
        (2800, 110, 6, 430., 495.)
    } else {
        (2500, 105, 5, 516., 594.)
    };
    assert_eq!(removed.weapon_id, 31300);
    for (id, durability, kind, mp) in [
        (31000, 1, GunnerWeapon::Revolver, 12),
        (31301, 1, GunnerWeapon::AutomaticPistol, 15),
        (31900, 1, GunnerWeapon::Rifle, 13),
        (32200, 1, GunnerWeapon::HandCannon, 10),
        (31600, 1, GunnerWeapon::Bowgun, 14),
        (32200, 0, GunnerWeapon::HandCannon, 10),
        (31382, 1, GunnerWeapon::AutomaticPistol, 15),
    ] {
        let worn = EquippedItem {
            slot: 9,
            id,
            durability,
            look: id,
            additional: 0,
            attribute: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        };
        let mut gear = rules.collect(&a, &catalog, job, &[worn])?;
        assert_eq!(
            gear.weapon_id,
            if durability == 0 {
                removed.weapon_id
            } else {
                id
            }
        );
        assert_eq!(gear.weapon_index()?, kind.index());
        let mut p = player(&a, job, false)?;
        gear.install_modifiers(&mut p.skill_environment.modifier);
        p.install_skills_with_equipment(&a, &[[27, 1], [56, 1]], &gear.common.skills)?;
        gear.refresh_mastery(&mut p)?;
        gear.apply(&mut p.runtime.attributes)?;
        p.change_weapon(&a, &doc, gear.weapon_index()?)?;
        gear.install_attacks(&mut p.runtime.resources);
        p.refresh_attributes()?;
        let boosted = id == 31382;
        for skill in [ROBOT, GRENADE] {
            assert_eq!(
                p.runtime.skills.skills[&skill].level,
                if boosted { 2 } else { 1 }
            );
        }
        p.runtime.skill_input.entries[0] = Some(ROBOT);
        let before = p.usage.mp.value;
        frame(&mut p, 1, true)?;
        assert_eq!(before - p.usage.mp.value, mp, "{kind:?}");
        assert_eq!(
            sound_count(
                &p,
                if job == 5 {
                    "R_FG_LRUNNER"
                } else {
                    "GN_LADNRUNNER"
                }
            ),
            1
        );
        assert_eq!(p.runtime.skills.skills[&ROBOT].remaining_cool_time(1), cool);
        for t in (11..=601).step_by(10) {
            frame(&mut p, t, false)?;
        }
        let robot = p.gunner_actions.ordnance.as_ref().unwrap().pending.take().unwrap();
        assert_eq!(
            (robot.level, robot.lifetime, robot.fixed, robot.data),
            if boosted {
                (7, 7000, 15, [scale, 0, 163, 0])
            } else {
                (5, 7000, 14, [scale, 0, 150, 0])
            }
        );
        p.runtime.skill_input.entries[0] = Some(GRENADE);
        let before = p.usage.mp.value;
        frame(&mut p, 611, true)?;
        assert_eq!(
            before - p.usage.mp.value,
            if boosted { 52 } else { 50 },
            "{kind:?}"
        );
        let mut flight = None;
        let mut exploded = false;
        for t in (621..=3301).step_by(10) {
            frame(&mut p, t, t == 1601)?;
            if t == 1501 {
                assert_eq!(p.runtime.skill_effects.grenades[0].getRemainLoadNumber(), stock);
            }
            let Some(o) = p.objects.instances.first() else {
                continue;
            };
            assert_eq!(o.definition.index, 22219);
            let atk = o.attack.as_ref().unwrap();
            assert!(!atk.weapon_damage_apply);
            if let Some(id) = flight {
                assert_eq!(o.id, id);
                if o.received_state == Some(4) {
                    exploded = true;
                    assert_eq!(atk.damage, if boosted { extra } else { base });
                    assert!(o.particle.is_none());
                }
            } else {
                flight = Some(o.id);
                assert!(o.particle.is_some());
                removed.install_modifiers(&mut p.skill_environment.modifier);
                p.install_skills_with_equipment(&a, &[[27, 1], [56, 1]], &removed.common.skills)?;
                p.change_weapon(&a, &doc, removed.weapon_index()?)?;
                assert_eq!(
                    p.getWeaponSubType(),
                    i32::from(GunnerWeapon::AutomaticPistol)
                );
                assert_eq!(p.runtime.skills.skills[&GRENADE].level, 1);
            }
        }
        assert!(exploded && p.objects.instances.is_empty());
        assert_eq!(p.runtime.skill_effects.grenades[0].getRemainLoadNumber(), stock - 1);
        assert!(!p.runtime.skills.skills[&GRENADE].isInCoolTime(3301));
        p.runtime.skill_input.entries[0] = Some(ROBOT);
        let before = p.usage.mp.value;
        frame(&mut p, 3311, true)?;
        assert_eq!(before - p.usage.mp.value, 15, "after removing {kind:?}");
    }
    Ok(())
}

/// 男女枪手各自装满一轮。投掷有自己的间隔，最后一发才起技能冷却，跨房保留库存。
#[test]
fn gunner_ordnance_reload_and_throw() -> Result<()> {
    reload_and_throw(2, RELOAD, 5)?;
    reload_and_throw(5, RELOAD_AT, 6)
}

/// 快捷键从装弹到耗尽，插入一次尚未达到间隔的请求。
fn reload_and_throw(job: u8, reload: &str, stock: i32) -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut p = player(&a, job, false)?;
    p.runtime.skill_input.entries[0] = Some(GRENADE);
    let mp = p.usage.mp.value;
    assert!(p.counted_gauges().next().is_none());
    frame(&mut p, 1, true)?;
    assert_eq!(
        p.runtime.action.state.job::<GunnerState>(),
        Some(GunnerState::ReloadGrenade)
    );
    assert!(p.usage.mp.value < mp);
    let paid = p.usage.mp.value;
    assert!(
        p.effects
            .animations
            .iter()
            .any(|e| e.attached && e.path == reload)
    );
    let mut seen = std::collections::BTreeSet::new();
    let end = 801 + 2100 * stock;
    for now in (11..=end).step_by(10) {
        frame(
            &mut p,
            now,
            now == 1601 || (now >= 801 && now < end && (now - 801) % 2100 == 0),
        )?;
        if now == 751 {
            assert_eq!(p.runtime.action.state, CharacterState::Standing);
            assert!(
                !p.effects
                    .animations
                    .iter()
                    .any(|e| e.attached && e.path == reload)
            );
            p.leave_room_objects(now)?;
            let gauge = p.counted_gauges().next().unwrap();
            assert_eq!((gauge.slot, gauge.icon, gauge.stock), (0, 0, stock));
            assert_eq!((gauge.duration, gauge.elapsed, gauge.highlight_ms), (0, 0, 1000));
            p.runtime.controlling = false;
            assert!(p.counted_gauges().next().is_none());
            p.runtime.controlling = true;
            assert_eq!(p.runtime.skill_effects.grenades[0].getRemainLoadNumber(), stock);
        }
        if now == 1601 {
            let gauge = p.counted_gauges().next().unwrap();
            assert_eq!(gauge.stock, stock - 1);
            assert!(gauge.highlight_ms < 0);
            assert_eq!(p.runtime.skill_effects.grenades[0].getRemainLoadNumber(), stock - 1);
            // 角色本身仍在按期恢复 MP，扣第二次技能消耗才会低于已付款余额。
            assert!(p.usage.mp.value >= paid);
            assert!(!p.runtime.skills.skills[&GRENADE].isInCoolTime(now));
        }
        for o in &p.objects.instances {
            if o.definition.index == 22219 {
                seen.insert(o.id);
            }
        }
    }
    assert!(p.counted_gauges().next().is_none());
    assert_eq!(seen.len(), stock as usize);
    assert_eq!(p.runtime.skill_effects.grenades[0].getRemainLoadNumber(), 0);
    assert!(p.runtime.skills.skills[&GRENADE].isInCoolTime(end));
    assert!(p.objects.instances.is_empty());
    Ok(())
}

/// 使用实际状态入口，允许逐帧控制方向、打断和接触时刻。
fn enter(p: &mut PlayerCharacter, state: CharacterState, arguments: Vec<i32>) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments,
        priority: 1,
        sent: true,
    })
}

/// 从真实动作输出提取本次需核对的原声音标签。
fn sound_count(p: &PlayerCharacter, tag: &str) -> usize {
    use crate::character::runtime_resources::ActionOutput;
    p.runtime
        .resources
        .outputs
        .iter()
        .filter(|v| matches!(v, ActionOutput::SoundResource(s) if s == tag))
        .count()
}

/// 观察席按 42 的 L1 判别双召可能性。女枪即使学会该被动也只有受击触发列。
#[test]
fn gunner_ordnance_rx78_double_permission() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for job in [2, 5] {
        let mut p = PlayerCharacter::load_job(&a, job, [300., 300., 0.], 0, 0, 60, 3)?;
        p.runtime.controlling = false;
        p.install_skills(&a, &[[27, 5], [42, 1]])?;
        assert_eq!(p.runtime.skills.skills[&42].level, 1);
        enter(
            &mut p,
            CharacterState::for_job(GunnerState::Robot),
            vec![27, 330, 300, -1],
        )?;
        let pending = p.gunner_actions.ordnance.as_ref().unwrap().pending.get().unwrap();
        assert_eq!(pending.double, job == 2);
    }
    Ok(())
}

/// 预先装好女枪手雷，分别按转职前和已学 82 的弹药专家生成两端角色。
fn female_loaded(a: &Archive, supply: bool, peer: bool, arena: bool) -> Result<PlayerCharacter> {
    let mut p =
        PlayerCharacter::load_job(a, 5, [300., 300., 0.], 0, 0, 60, if supply { 4 } else { 0 })?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.objects.install_scene([0x111, 11], peer, [].into());
    p.runtime.controlling = !peer;
    p.install_skills(
        a,
        if supply {
            &[[56, 1], [82, 1]]
        } else {
            &[[56, 1]]
        },
    )?;
    if arena {
        let table = Arc::new(
            dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
                .pvp_equalization()?,
        );
        p.install_pvp_skills(a, &table, &[])?;
    }
    p.runtime.skill_input.entries[0] = Some(GRENADE);
    p.update(0, &Default::default(), None)?;
    enter(
        &mut p,
        CharacterState::for_job(GunnerState::ReloadGrenade),
        vec![GRENADE],
    )?;
    assert_eq!(sound_count(&p, "FG_BURSTER_READY"), 1);
    assert!(
        p.effects
            .animations
            .iter()
            .any(|e| e.attached && e.path == RELOAD_AT)
    );
    enter(&mut p, CharacterState::Standing, vec![])?;
    assert_eq!(
        p.runtime.skill_effects.grenades[0].getRemainLoadNumber(),
        if arena { 4 } else { 6 }
    );
    assert!(
        !p.effects
            .animations
            .iter()
            .any(|e| e.attached && e.path == RELOAD_AT)
    );
    Ok(p)
}

/// 转职前即使已装六枚也不能空投，空中既不扣库存也不能绕过 82 直接收 42。
#[test]
fn gunner_ordnance_female_before_transfer() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for peer in [false, true] {
        let mut p = female_loaded(&a, false, peer, false)?;
        p.runtime.physics.axes[2].position = 160.;
        enter(
            &mut p,
            CharacterState::Jump,
            JumpPhase::Airborne.arguments(JumpMode::Normal, 200),
        )?;
        if !peer {
            frame(&mut p, 1, true)?;
            assert_eq!(p.runtime.action.state, CharacterState::Jump);
        }
        assert!(
            enter(
                &mut p,
                CharacterState::for_job(GunnerState::GrenadeAir),
                vec![GRENADE]
            )
            .is_err()
        );
        assert_eq!(p.runtime.skill_effects.grenades[0].getRemainLoadNumber(), 6);
        assert!(p.objects.instances.is_empty());
        assert_eq!(sound_count(&p, "FG_GRENADE"), 0);
    }
    Ok(())
}

/// 已学 82 时，普通跳、后跳和场景四各按本套 S9/S10 限制投掷次数，落地重设 S11。
#[test]
fn gunner_ordnance_female_air() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (arena, mode, quota) in [
        (false, JumpMode::Normal, 3),
        (false, JumpMode::Alternate, 1),
        (true, JumpMode::Normal, 2),
        (true, JumpMode::Alternate, 1),
    ] {
        let mut p = female_loaded(&a, true, false, arena)?;
        let mut peer = female_loaded(&a, true, true, arena)?;
        for actor in [&mut p, &mut peer] {
            actor.runtime.physics.axes[2].position = 160.;
            enter(
                actor,
                CharacterState::Jump,
                JumpPhase::Airborne.arguments(mode, 200),
            )?;
            assert_eq!(actor.runtime.skill_effects.grenade_air_remaining, quota);
            actor.runtime.resources.facing = Direction::Left;
        }
        let air = CharacterState::for_job(GunnerState::GrenadeAir);
        frame(&mut p, 1, true)?;
        assert_eq!(p.runtime.action.state, air);
        assert_eq!(p.runtime.resources.current_motion().unwrap().0.index, 61);
        assert_eq!(p.runtime.physics.axes[2].velocity, 0.);
        assert_eq!(sound_count(&p, "FG_GRENADE"), 1);
        assert_eq!(p.runtime.skill_effects.grenades[0].getEndCoolTime(), 501);
        assert_eq!(p.runtime.skill_effects.grenade_air_remaining, quota - 1);
        assert_eq!(
            p.runtime.skill_effects.grenades[0].getRemainLoadNumber(),
            if arena { 3 } else { 5 }
        );
        assert!(p.objects.instances.is_empty());
        let [x, y, z] = p.runtime.position();
        // 两端收同一停身坐标，晚到的动画更新不得晚于创建包才开放接收。
        for (axis, value) in peer.runtime.physics.axes.iter_mut().zip([x, y, z]) {
            axis.position = value as f32;
        }
        enter(&mut peer, air, vec![GRENADE])?;
        let mut received = None;
        let mut states = Vec::new();
        let mut jump = false;
        let mut landed = None;
        for now in (11..=3001).step_by(10) {
            frame(&mut p, now, false)?;
            let mut packets = vec![];
            p.objects.publish_creations(0, &mut packets)?;
            for msg in packets {
                // publish_creations 也会提交后续的 05h。滚动与爆炸沿用首次 15h 的物件编号。
                if msg.opcode == SET_STATE {
                    let state = SetStatePacket::decode_body(&msg.body)?;
                    assert_eq!(Some([state.network_id, state.object_id]), received);
                    states.push(state.state);
                    continue;
                }
                assert_eq!(msg.opcode, CREATE_PASSIVE_OBJECT);
                let packet = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                assert!(received.replace(packet.identity).is_none());
                assert_eq!(packet.index, 22219);
                assert_eq!(packet.motion.position, [x - 30, y, z + 75]);
                assert!(!packet.motion.right);
                assert_eq!(
                    (
                        packet.motion.first[0][0],
                        packet.motion.first[2][0],
                        packet.motion.gravity
                    ),
                    (450, -400, 1500)
                );
                assert_eq!(packet.parameter, if arena { 129 } else { 430 });
                assert_eq!(
                    packet.data,
                    [
                        500u16.to_le_bytes(),
                        (if arena { 180u16 } else { 200u16 }).to_le_bytes()
                    ]
                    .concat()
                );
                let mut bad = packet.clone();
                bad.motion.first[0] = [350; 2];
                assert!(!peer.receive_grenade_moving(bad, 0, now)?);
                assert!(peer.receive_grenade_moving(packet.clone(), 0, now)?);
                assert!(!peer.receive_grenade_moving(packet, 0, now)?);
            }
            let o = p.gunner_actions.ordnance.as_ref().unwrap();
            if !jump && p.runtime.action.state == CharacterState::Jump {
                assert_eq!(p.runtime.action.jump_mode, JumpMode::Normal);
                assert_eq!(p.runtime.action.jump_phase, JumpPhase::Airborne);
                assert!(p.runtime.physics.axes[2].velocity > 0.);
                assert_eq!(p.runtime.skill_effects.grenade_air_remaining, quota - 1);
                jump = true;
            }
            if landed.is_none() && o.air_throw.is_none() {
                assert_eq!(p.runtime.position()[2], 0);
                assert_eq!(p.runtime.skill_effects.grenades[0].getEndCoolTime(), now + if arena { 4000 } else { 1000 });
                landed = Some(now);
            }
        }
        assert!(received.is_some() && jump && landed.is_some());
        assert_eq!(states, [3, 4]);
        assert!(p.objects.instances.is_empty() && p.objects.effects.is_empty());
        // 客户端先通知角色离房，再在下一场景放置时统一撤销上一房间的物件与粒子。
        peer.leave_room_objects(3001)?;
        peer.place_in_scene(0, 3001, [300, 300])?;
        let o = peer.gunner_actions.ordnance.as_ref().unwrap();
        assert!(o.expected.is_none() && o.air_throw.is_none() && peer.runtime.skill_effects.grenades[0].getEndCoolTime() == peer.runtime.elapsed_ms()-1000);
        assert_eq!(peer.runtime.skill_effects.grenade_air_remaining, 0);
        assert!(peer.objects.instances.is_empty());
        assert!(peer.particles.particles.is_empty() && peer.particles.generator_count() == 0);
    }
    Ok(())
}

/// 两端校验 15h、05h、09h、17h；上投空爆、中投命中、下投与打断掉落多次反弹。
#[test]
fn gunner_ordnance_grenade_peer() -> Result<()> {
    grenade_peer(2, [50, 400], 516, [55, 74], 88)?;
    grenade_peer(5, [200, 500], 430, [44, 70], 72)
}

/// 两种身体的前伸和掉落高度不同，三向运动与落地状态统一由 22219 驱动。
fn grenade_peer(
    job: u8,
    times: [i32; 2],
    damage: i32,
    [dx, dz]: [i32; 2],
    drop_height: i32,
) -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (axis, xspeed, zspeed, drop) in [
        (Direction::Up, 400, 500, false),
        (Direction::Stopped, 350, 150, false),
        (Direction::Down, 200, -400, false),
        (Direction::Stopped, 100, -400, true),
    ] {
        let mut host = player(&a, job, false)?;
        let mut peer = player(&a, job, true)?;
        for p in [&mut host, &mut peer] {
            enter(
                p,
                CharacterState::for_job(GunnerState::ReloadGrenade),
                vec![56],
            )?;
            if drop {
                enter(p, CharacterState::Running, vec![])?;
                assert!(p.runtime.skills.skills[&GRENADE].isInCoolTime(0));
            } else {
                enter(p, CharacterState::Standing, vec![])?;
                enter(
                    p,
                    CharacterState::Casting,
                    Casting::arguments(56, times[0], times[1], 2).into(),
                )?;
                p.runtime.resources.input_directions[1] = axis;
                enter(p, CharacterState::Casting, vec![1])?;
            }
        }
        let mut out = vec![];
        host.objects.publish_creations(0, &mut out)?;
        assert_eq!(out.len(), 1);
        let packet = PassiveObjectPacket::<ParticleMovement>::decode_particle(&out[0].body)?;
        assert_eq!(packet.index, 22219);
        assert_eq!(packet.parameter, damage);
        let displacement = if packet.motion.right { dx } else { -dx };
        assert_eq!(
            packet.motion.position,
            if drop {
                [300, 300, drop_height]
            } else {
                [300 + displacement, 300, dz]
            }
        );
        assert_eq!(packet.motion.first[0][0], xspeed);
        assert_eq!(packet.motion.first[2][0], zspeed);
        assert_eq!(
            packet.data,
            [
                if drop { 3000u16 } else { 500u16 }.to_le_bytes(),
                200u16.to_le_bytes()
            ]
            .concat()
        );
        let mut bad = packet.clone();
        bad.data[3] ^= 1;
        assert!(!peer.receive_grenade_moving(bad, 0, 0)?);
        assert!(peer.receive_grenade_moving(packet.clone(), 0, 0)?);
        assert!(!peer.receive_grenade_moving(packet.clone(), 0, 0)?);
        let mut states = vec![];
        let mut bounces = Vec::new();
        let mut removed = 0;
        for now in (10..=4100).step_by(10) {
            for p in [&mut host, &mut peer] {
                p.objects.advance(now, [300, 300, 0], true)?;
            }
            if now == 100 && axis == Direction::Stopped {
                for p in [&mut host, &mut peer] {
                    p.objects.instances[0].hit_result(now, true)?;
                }
                // 67514E 提交请求，当前 13h 的飞行 ATK 保持到这一轮结束。
                assert_eq!(host.objects.instances[0].received_state, Some(2));
            }
            if now == 110 && axis == Direction::Stopped {
                assert_eq!(host.objects.instances[0].received_state, Some(if drop { 2 } else { 4 }));
            }
            out.clear();
            host.objects.publish_removals(&mut out)?;
            out.extend(host.objects.take_messages());
            for msg in out.drain(..) {
                match msg.opcode {
                    SET_STATE => {
                        let s = SetStatePacket::decode_body(&msg.body)?;
                        peer.objects.receive_object_state(&s, now)?;
                        states.push(s.state);
                        if s.state == 4 {
                            for p in [&host, &peer] {
                                let o = &p.objects.instances[0];
                                assert!(o.particle.is_none());
                                assert_eq!(o.attack.as_ref().unwrap().damage, damage as f32);
                                assert!((o.body_scale() - 200. / 300.).abs() < 1e-5);
                                assert_eq!(
                                    o.position()[2] > 30,
                                    axis == Direction::Up || axis == Direction::Stopped && !drop
                                );
                                assert_eq!(o.attached.len(), 1);
                            }
                        }
                    }
                    SET_PARTICLE => {
                        let m = SetParticlePacket::decode_body(&msg.body)?;
                        let mut bad = m.clone();
                        bad.motion.as_mut().unwrap().0[12] ^= 1;
                        assert!(!peer.objects.receive_particle_change(&bad, now)?);
                        assert!(peer.objects.receive_particle_change(&m, now)?);
                        assert!(!peer.objects.receive_particle_change(&m, now)?);
                        bounces.push(
                            host.objects.instances[0].particle.as_ref().unwrap().axes[0].first[0],
                        );
                    }
                    DESTROY_OBJECT => {
                        let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                        assert_eq!(id, packet.identity);
                        peer.objects.receive_destroy(id)?;
                        removed += 1;
                    }
                    _ => {}
                }
            }
            if removed != 0 {
                break;
            }
            assert_eq!(
                peer.objects.instances[0].position(),
                host.objects.instances[0].position(),
                "{axis:?} {drop} t={now} states={states:?} bounces={bounces:?} peer={:?} host={:?}",
                peer.objects.instances[0].motion,
                host.objects.instances[0].motion
            );
        }
        assert_eq!(removed, 1);
        if drop || axis == Direction::Down {
            assert_eq!(states, [3, 4]);
            assert!(!bounces.is_empty());
            if drop {
                assert_eq!(bounces, [25, 12, 6]);
            }
        } else {
            assert_eq!(states, [4]);
        }
        for p in [&mut host, &mut peer] {
            p.objects.advance(4200, [300, 300, 0], true)?;
            assert!(p.objects.instances.is_empty() && p.objects.effects.is_empty());
        }
        assert!(peer.objects.take_messages().is_empty());
    }
    Ok(())
}
