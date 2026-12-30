//! 10607 和 10613 使用原版快捷栏和装备，控制席和观察席分别建立 APC 与其召唤物。
use super::*;
use crate::{
    ai_character::{Controller, Scripts},
    character::{StateRequest, casting::Casting, equipment::EquipmentRules, state::CharacterState},
};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, PassiveObjectHeader, SUMMON_MONSTER, SummonPacket,
};

/// 7233FC 和 726548 的两段状态由两席共同执行。试验只固定本次出手，不修改 AI 技能或装备。
fn cast(p: &mut PlayerCharacter, skill: i32) -> Result<()> {
    let s = &p.runtime.skills.skills[&skill];
    let env = &mut p.skill_environment;
    let (col, motion) = if skill == 59 { (10, 1) } else { (0, 3) };
    let args = Casting::arguments(
        skill,
        s.casting_time(env),
        s.static_data(col, Some(env)),
        motion,
    );
    for arguments in [args.to_vec(), vec![1]] {
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(())
}

/// APC 只接收来自实际控制席的完整 15h、16h。篡改等级不得占用槽位，控制席的玩家没有学习这两项技能。
#[test]
fn gunner_mechanic_air_apc_peer() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(pvf)?;
    let rules = EquipmentRules::load(pvf)?;
    let values = dnf_pvf::monster::ai::OperatingValues::load(pvf)?;
    for (index, path, skill, level) in [
        (
            10607,
            "aicharacter/gunner/tmh_signalman/tmhsignalman.aic",
            59,
            58,
        ),
        (
            10613,
            "aicharacter/_weresist/gunner/4gen1ghost_meca/meca.aic",
            83,
            60,
        ),
    ] {
        let scripts = Arc::new(Scripts::load(pvf, &values, path, 0)?);
        let (room, mut host, party) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
        let (_, mut peer, _) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
        let [x, y, _] = host.monsters[0].position();
        for b in [&mut host, &mut peer] {
            b.monsters.clear();
            b.apcs.clear();
            b.apcs.push(Apc::from_scripts(
                pvf,
                &catalog,
                &rules,
                scripts.clone(),
                MapMonster {
                    prefix: 0,
                    list_index: 0,
                    monster_unique_id: 10000,
                    monster_index: index,
                    monster_level: level,
                    monster_type: 5,
                    is_box_monster: 0,
                    box_index: 0,
                },
                [x, y, 0],
                100,
                0,
            )?);
            b.apcs[0].ai = Controller::new(scripts.clone(), 0);
            assert_eq!(b.apcs[0].player.runtime.skill_input.entries[0], Some(skill));
        }
        host.install_control(11, Some(party), 0);
        peer.install_control(22, Some(party), 0);
        let mut player = actor(pvf, 11, [x + 100, y, 0])?;
        let mut other = actor(pvf, 22, [x + 120, y, 0])?;
        host.install_native_targets(&mut player, &[&other])?;
        peer.install_native_targets(&mut other, &[&player])?;
        let source = host.apcs[0].identity();
        for b in [&mut host, &mut peer] {
            cast(&mut b.apcs[0].player, skill)?;
        }
        let (mut field, mut child) = (None, None);
        for t in (1..5001).step_by(20) {
            for b in [&mut host, &mut peer] {
                let p = &mut b.apcs[0].player;
                p.objects.advance(t, p.runtime.position(), true)?;
            }
            host.create_apc_objects(pvf, &room.collision, &mut player, &[&other], t)?;
            let mut messages = vec![];
            host.collect_peer([0x111, 11], [0; 2], t, &mut messages)?;
            for msg in transfer(0, messages)? {
                match msg.opcode {
                    CREATE_PASSIVE_OBJECT => {
                        let h = PassiveObjectHeader::decode(&msg.body)?;
                        if !matches!(h.index, 22223 | 22255) {
                            continue;
                        }
                        assert_eq!(h.owner, Some(source));
                        assert_eq!(h.index, if skill == 59 { 22223 } else { 22255 });
                        assert!(field.replace(h.identity).is_none());
                        assert!(!peer.receive_apc_air(22, &msg.body, t)?);
                        assert!(peer.receive_apc_air(11, &msg.body, t)?);
                        assert!(!peer.receive_apc_air(11, &msg.body, t)?);
                    }
                    SUMMON_MONSTER => {
                        let p = SummonPacket::decode_body(&msg.body)?;
                        let row = &p.monsters[0];
                        assert!(field.is_some());
                        assert_eq!((p.source, p.team), (source, 100));
                        assert!(if skill == 59 {
                            (60013..=60017).contains(&row.index)
                        } else {
                            row.index == 60025
                        });
                        let mut bad = p.clone();
                        bad.monsters[0].level += 1;
                        for (packet, ok) in [(&bad, false), (&p, true), (&p, false)] {
                            assert_eq!(
                                peer.receive_apc_summon(pvf, &room.collision, &player, packet, t)?,
                                Some(ok)
                            );
                        }
                        child = Some(row.identity);
                    }
                    _ => {}
                }
            }
            if child.is_some() {
                break;
            }
        }
        let id = child.context("no APC air delivery")?;
        for b in [&host, &peer] {
            let m = b
                .monsters
                .iter()
                .find(|m| m.identity() == id)
                .context("missing APC air unit")?;
            assert_eq!((m.team(), m.source()), (100, Some(source)));
            assert!(m.air_machine.is_some());
        }
    }
    Ok(())
}

/// 7CC590 的头撞与状态使用受技能修正的实例。50 普通指令对五种空投各生成一个正确的自爆物件。
#[test]
fn gunner_mechanic_air_special_drop() -> Result<()> {
    use crate::{character::active_status::ActiveStatus, passive_object::mechanic_air::Flight};
    let (pvf, maps) = antberr_archive();
    let (room, mut b, _) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
    let [x, y, _] = b.monsters[0].position();
    b.monsters.clear();
    b.install_control(11, None, 0);
    let actor = [0x111, 11];
    let mut p = PlayerCharacter::load_job(pvf, 2, [x as f32, y as f32, 0.], 0, 0, 60, 3)?;
    p.runtime.network_identity = Some(actor);
    p.runtime.controlling = true;
    p.objects.install_scene(actor, false, [].into());
    p.install_skills(pvf, &[[59, 3], [27, 5]])?;
    p.update(0, &Default::default(), None)?;
    let s = p.runtime.skills.skills.get_mut(&59).unwrap();
    for (col, value) in [
        (9, 341),
        (10, 310),
        (11, 62),
        (12, 2330),
        (13, 123),
        (14, 321),
    ] {
        s.data.level_info[col][2] = value;
    }
    let team = b.roster.group(11).context("missing local team")?;
    for index in 60013..=60017 {
        let f = Flight {
            index,
            position: [x, y, 400],
            level: 51,
            parent: 123,
            right: true,
            range: [0; 2],
        };
        let id = b.summon(
            pvf,
            &room.collision,
            &mut p,
            f.packet(actor, team, [u16::MAX; 2]),
            1,
        )?[0];
        b.install_air_unit(pvf, &p, id, &f, 1)?;
        let m = b.monsters.last_mut().unwrap();
        m.set_master(Some(11), 1);
        assert_eq!(m.air_healer(), matches!(index, 60016 | 60017));
        if index == 60015 {
            m.probe_attack(0, 2)?;
            let a = m.air_heading().context("heading ATK not installed")?;
            assert_eq!(a.damage_bonus, 241);
            let slot = &a.active_status[0];
            assert_eq!(
                (slot.status, slot.probability, slot.level, slot.duration),
                (ActiveStatus::Stun as i32, 31., 62, 2330)
            );
        }
        m.command_drop([65535; 2], 100, 3, true)?;
    }
    b.update(&mut p, &room.collision, 4, &[])?;
    assert_eq!(b.monsters.len(), 5);
    for m in &b.monsters {
        assert!(m.air_detonated(), "{}", m.info.monster_index);
        assert_eq!(m.objects.instances.len(), 1);
        assert_eq!(
            m.objects.instances[0].definition.index,
            if m.info.monster_index == 60014 {
                22222
            } else {
                22227
            }
        );
    }
    Ok(())
}

/// 让 S6、S7 与地图边界同时参与实际运动。将 04 校正后的剩余时间拆为不等长两帧，落点必须一致。
#[test]
fn gunner_mechanic_air_drop_edge() -> Result<()> {
    use crate::passive_object::mechanic_air::Flight;
    use dnf_protocol::peer::MOTION;
    let (pvf, maps) = antberr_archive();
    let (room, mut b, _) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
    let [x, y, _] = b.monsters[0].position();
    b.monsters.clear();
    b.install_control(11, None, 0);
    let map = &room.collision;
    let source = [0x111, 11];
    let mut p = PlayerCharacter::load_job(pvf, 2, [x as f32, y as f32, 0.], 0, 0, 60, 3)?;
    p.runtime.network_identity = Some(source);
    p.runtime.controlling = true;
    p.objects.install_scene(source, false, [].into());
    p.install_skills(pvf, &[[59, 3]])?;
    p.update(0, &Default::default(), None)?;
    p.runtime
        .skills
        .skills
        .get_mut(&59)
        .unwrap()
        .data
        .static_data[6..8]
        .copy_from_slice(&[320, -400]);
    let team = b.roster.group(11).context("missing team")?;
    for right in [false, true] {
        let f = Flight {
            index: 60013,
            level: 45,
            position: [x, y, 400],
            right,
            parent: 123,
            range: [0; 2],
        };
        let id = b.summon(pvf, map, &mut p, f.packet(source, team, [u16::MAX; 2]), 1)?[0];
        b.install_air_unit(pvf, &p, id, &f, 1)?;
        let m = b.monsters.last_mut().unwrap();
        let mut foot = m.footprint();
        let edge = {
            let mut valid = (0..map.columns() as i32 * 16).filter(|&u| {
                foot.position[0] = u;
                map.can_place_instance(&foot, m.data.floating_height, &[], &m.passage)
            });
            if right {
                valid.next_back()
            } else {
                valid.next()
            }
        }
        .context("missing drop boundary")?;
        m.set_attack_position([edge, y, 400]);
        assert_eq!(
            m.attack_motion.axes.unwrap().map(|a| a.velocity),
            [if right { 320. } else { -320. }, 0., -400.]
        );
        assert!(!m.advance_air_drop_motion(map, 250)?);
        assert_eq!(m.position(), [edge, y, 300]);
        let mut sent = vec![];
        m.collect(source, [0; 2], 251, &mut sent)?;
        let msg = sent
            .iter()
            .find(|p| p.opcode == MOTION)
            .context("missing 04")?;
        let packet =
            ObjectMessage::decode(msg, [0; 2], source, |_| None)?.context("missing motion")?;
        let ObjectMessage::Motion(fall) = &packet else {
            anyhow::bail!("expected 04")
        };
        assert_eq!(fall.velocity, [0., 0., -400.]);
        assert!(!m.advance_air_drop_motion(map, 400)?);
        let expected = m.position();
        assert_eq!(expected, [edge, y, 140]);
        assert!(m.receive(map, packet)?);
        assert!(m.air_drop_falling());
        assert_eq!(m.position(), [edge, y, 300]);
        for dt in [90, 310] {
            assert!(!m.advance_air_drop_motion(map, dt)?);
        }
        assert_eq!(m.position(), expected);
        assert!(m.advance_air_drop_motion(map, 350)?);
        assert_eq!(m.position(), [edge, y, 0]);
        assert!(m.attack_motion.axes.is_none());
    }
    Ok(())
}

/// 人为让接收席不自行走时。验证 16h 在首份 04 前，冲刺 05 以及最后校正均在 15h 前，自爆只能安装一次。
#[test]
fn gunner_mechanic_air_impact_peer() -> Result<()> {
    use crate::{jobs::gunner::mechanic::air::tempester, passive_object::mechanic_air::Flight};
    use dnf_protocol::peer::{MOTION, SET_STATE, StationaryObjectPacket};
    let (pvf, maps) = antberr_archive();
    let (room, mut host, party) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
    let (_, mut peer, _) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
    let [x, y, _] = host.monsters[0].position();
    for (b, id) in [(&mut host, 11), (&mut peer, 22)] {
        b.monsters.clear();
        b.apcs.clear();
        b.install_control(id, Some(party), 0);
    }
    let source = [0x111, 11];
    let mut player = PlayerCharacter::load_job(pvf, 2, [x as f32, y as f32, 0.], 0, 0, 60, 3)?;
    player.runtime.network_identity = Some(source);
    player.runtime.controlling = true;
    player.objects.install_scene(source, false, [].into());
    player.install_skills(pvf, &[[59, 3], [63, 3], [83, 3]])?;
    player.update(0, &Default::default(), None)?;
    let mut other = actor(pvf, 22, [x, y, 0])?;
    let team = host.roster.group(11).context("missing team")?;
    let skill = tempester(&player.runtime, &mut player.skill_environment.modifier)?;
    for (index, z) in [(60013, 400), (60018, 0), (60025, 40)] {
        let f = Flight {
            index,
            position: [x, y, z],
            level: 51,
            parent: 123,
            right: x < room.collision.columns() as i32 * 8,
            range: [0; 2],
        };
        let id = host.summon(
            pvf,
            &room.collision,
            &mut player,
            f.packet(source, team, [u16::MAX; 2]),
            1,
        )?[0];
        if index == 60018 {
            host.install_tempester(pvf, id, skill)?;
        } else {
            host.install_air_unit(pvf, &player, id, &f, 1)?;
        }
        host.monsters.last_mut().unwrap().set_master(Some(11), 1);
    }
    let mut seen = vec![];
    let mut states = vec![];
    for t in std::iter::once(1).chain((2..2002).step_by(20)) {
        if t == 2 {
            let point = [if x > 210 { x - 120 } else { x + 120 }, y];
            for (b, controller, expected) in [(&mut host, true, 3), (&mut peer, false, 1)] {
                let (mut count, mut draws) = (1, 0);
                for m in b.monsters.iter_mut().skip(1) {
                    assert!(m.command_air_unit(
                        point,
                        &mut count,
                        t,
                        || {
                            draws += 1;
                            0
                        },
                        controller
                    )?);
                }
                assert_eq!((count, draws), (0, expected));
            }
        } else if t > 2 {
            host.update(&mut player, &room.collision, t, &[&other])?;
        }
        let mut packets = vec![];
        host.collect_peer(source, [0; 2], t, &mut packets)?;
        for msg in transfer(0, packets)? {
            match msg.opcode {
                SUMMON_MONSTER => {
                    let p = SummonPacket::decode_body(&msg.body)?;
                    let m = p.monsters[0].clone();
                    let f = Flight {
                        index: m.index,
                        position: m.position.map(i32::from),
                        level: m.level,
                        parent: 123,
                        right: m.direction != 0,
                        range: [0; 2],
                    };
                    assert!(peer.install_summon_batch(
                        pvf,
                        &room.collision,
                        0,
                        p,
                        t,
                        None,
                        None
                    )?);
                    if m.index == 60018 {
                        peer.install_tempester(pvf, m.identity, skill)?;
                    } else {
                        peer.install_air_unit(pvf, &player, m.identity, &f, t)?;
                    }
                    peer.monsters.last_mut().unwrap().set_master(Some(11), t);
                }
                MOTION | SET_STATE => {
                    let p = ObjectMessage::decode(&msg, [0; 2], source, |id| peer.motion(id))?
                        .context("missing motion baseline")?;
                    assert!(
                        peer.monsters.iter().any(|m| m.identity() == p.identity()),
                        "04 before 16h"
                    );
                    if let ObjectMessage::State(s) = &p {
                        if !matches!(s.state, 18 | 20) {
                            continue;
                        }
                        states.push(s.state);
                    }
                    assert!(peer.receive_object(11, p, &room.collision)?);
                }
                CREATE_PASSIVE_OBJECT => {
                    let id = PassiveObjectHeader::decode(&msg.body)?.index;
                    for (sender, expected) in [(22, false), (11, true), (11, false)] {
                        let accepted = if id == 22226 {
                            let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                            peer.receive_air_explosion(sender, &p, &mut other.particles, t)?
                        } else {
                            let p = StationaryObjectPacket::<4>::decode_body(&msg.body)?;
                            peer.receive_air_explosion(sender, &p, &mut other.particles, t)?
                        };
                        assert_eq!(expected, accepted, "{t}ms: {id}");
                    }
                    seen.push(id);
                }
                _ => {}
            }
        }
        if seen.len() == 3 {
            break;
        }
    }
    seen.sort_unstable();
    states.sort_unstable();
    assert_eq!(states, [18, 20]);
    assert_eq!(seen, [22226, 22227, 22257]);
    assert!(
        peer.monsters
            .iter()
            .all(|m| m.air_detonated() && !m.visible())
    );
    Ok(())
}

/// 16h 的地面原点经 500C19 立即设为模板高度。改变位置后回到状态零，检查续升和 04 中途校正。
#[test]
fn gunner_mechanic_air_hover() -> Result<()> {
    use crate::{jobs::gunner::mechanic::air::tempester, passive_object::mechanic_air::Flight};
    use dnf_protocol::peer::MOTION;
    let (pvf, maps) = antberr_archive();
    for (job, index) in [(2, 60018), (5, 60041)] {
        let (room, mut b, _) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
        let map = &room.collision;
        let [x, y, _] = b.monsters[0].position();
        b.monsters.clear();
        b.install_control(11, None, 0);
        let source = [0x111, 11];
        let mut p = PlayerCharacter::load_job(pvf, job, [x as f32, y as f32, 0.], 0, 0, 60, 3)?;
        p.runtime.network_identity = Some(source);
        p.runtime.controlling = true;
        p.objects.install_scene(source, false, [].into());
        p.install_skills(pvf, &[[63, 3]])?;
        p.update(0, &Default::default(), None)?;
        let team = b.roster.group(11).context("missing team")?;
        let skill = tempester(&p.runtime, &mut p.skill_environment.modifier)?;
        assert_eq!(skill.template, index);
        let f = Flight {
            index,
            level: 51,
            position: [x, y, 0],
            right: true,
            parent: 123,
            range: [0; 2],
        };
        let id = b.summon(pvf, map, &mut p, f.packet(source, team, [u16::MAX; 2]), 1)?[0];
        b.install_tempester(pvf, id, skill)?;
        let m = b.monsters.last_mut().unwrap();
        let height = m.data.floating_height;
        assert_eq!(m.summon.as_ref().unwrap().row.position[2], 0);
        assert!(height > 0);
        assert_eq!(m.position(), [x, y, height]);
        assert!(m.tempester_hover().is_none());
        m.switch(State::Attack(0), 1)?;
        m.set_attack_position([x, y, 0]);
        m.switch(State::Waiting, 1)?;
        let launch = m.tempester_hover().context("missing recovery hover axis")?;
        assert_eq!(launch.velocity, (2.0 * 1000.0 * height as f32).sqrt());
        m.advance_tempester_hover(200)?;
        let mid = m.position()[2];
        assert!(0 < mid && mid < height);
        let mut sent = vec![];
        m.collect(source, [0; 2], 201, &mut sent)?;
        let msg = sent
            .iter()
            .find(|p| p.opcode == MOTION)
            .context("missing 04")?;
        let packet =
            ObjectMessage::decode(msg, [0; 2], source, |_| None)?.context("missing motion")?;
        m.advance_tempester_hover(500)?;
        assert_eq!(m.position()[2], height);
        assert!(m.tempester_hover().is_none());
        assert!(!m.air_motion_height((height + 1) as f32));
        assert!(m.receive(map, packet)?);
        assert_eq!(m.position()[2], mid);
        let axis = m
            .tempester_hover()
            .context("missing corrected hover axis")?;
        assert_eq!(
            axis.acceleration_remaining_ms,
            launch.acceleration_remaining_ms - 200
        );
        m.switch(State::Moving, 201)?;
        m.advance_tempester_hover(axis.acceleration_remaining_ms)?;
        assert_eq!(m.position()[2], height);
        m.set_attack_position([x, y, mid]);
        m.switch(State::Attack(0), 601)?;
        assert!(m.tempester_hover().is_none());
        m.advance_tempester_hover(50)?;
        assert_eq!(m.position()[2], mid);
        m.switch(State::Waiting, 651)?;
        m.advance_tempester_hover(1000)?;
        assert_eq!(m.position()[2], height);
    }
    Ok(())
}

/// 7CCBCE 的治疗机器人只查己方有缺口的角色。经真实 16h 和空投落地，不直接切换攻击状态。
#[test]
fn monster_slot_air_healers() -> Result<()> {
    use crate::passive_object::mechanic_air::Flight;
    let (pvf, maps) = antberr_archive();
    for index in [60016, 60017] {
        let (room, mut b, _) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
        let [x, y, _] = b.monsters[0].position();
        b.monsters.clear();
        b.install_control(11, None, 0);
        let actor = [0x111, 11];
        let mut p = PlayerCharacter::load_job(pvf, 2, [x as f32, y as f32, 0.], 0, 0, 60, 3)?;
        p.runtime.network_identity = Some(actor);
        p.runtime.controlling = true;
        p.objects.install_scene(actor, false, [].into());
        p.install_skills(pvf, &[[59, 3]])?;
        p.update(0, &Default::default(), None)?;
        let f = Flight {
            index,
            position: [x, y, 400],
            level: 51,
            parent: 123,
            right: true,
            range: [0; 2],
        };
        let id = b.summon(
            pvf,
            &room.collision,
            &mut p,
            f.packet(actor, 0, [u16::MAX; 2]),
            1,
        )?[0];
        b.install_air_unit(pvf, &p, id, &f, 1)?;
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 1);
        m.audit_attack_entries = Some(Default::default());
        let mut recovered = false;
        for now in (1..=12001).step_by(20) {
            let [x, y, _] = b.monsters[0].position();
            p.runtime.physics.axes[0].position = (x + 40) as f32;
            p.runtime.physics.axes[1].position = y as f32;
            p.runtime.resources.now_ms = now;
            p.runtime.hp.value = p.runtime.attributes.integer("[hp max]")?;
            p.usage.mp.value = p.skill_environment.maximum_mp;
            if now > 2001 {
                if index == 60016 {
                    p.runtime.hp.value /= 2;
                } else {
                    p.usage.mp.value /= 2;
                }
            }
            b.update(&mut p, &room.collision, now, &[])?;
            let m = &b.monsters[0];
            if now <= 2001 {
                assert!(m.audit_attack_entries.as_ref().unwrap().is_empty());
            }
            if !p.runtime.damage.delayed.is_empty() {
                assert_eq!(m.control.target, Some(crate::action::Key::Character(actor)));
                assert_eq!(p.runtime.damage.delayed.len(), 1);
                recovered = true;
                break;
            }
        }
        let m = &b.monsters[0];
        assert!(
            m.audit_attack_entries.as_ref().unwrap().contains_key(&0),
            "{index} {:?} {:?} {:?}",
            m.state,
            m.position(),
            m.control.target
        );
        assert!(recovered, "{index} 未交付恢复");
    }
    Ok(())
}
