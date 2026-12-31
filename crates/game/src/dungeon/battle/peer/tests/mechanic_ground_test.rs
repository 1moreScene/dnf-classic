//! 以真实召唤工厂、控制权、15h 和范围状态验证地面机器人，测试用的等级改动不写入 PVF。
use super::*;
use crate::{
    character::{StateRequest, equipment_effects::AuraActor, state::CharacterState},
    input::BindingInputContext,
};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, ParticleMovement, PassiveObjectPacket, SUMMON_MONSTER,
};

/// 同一位 11 号男机械师在控制席和观察席采用一致的等级与装备。
fn source(a: &Archive, pos: [i32; 3], remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 2, pos.map(|n| n as f32), 0, 0, 60, 3)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.runtime.controlling = !remote;
    p.objects.install_scene([0x111, 11], remote, [].into());
    p.install_skills(a, &[[27, 5], [28, 2], [29, 2], [46, 1], [50, 1]])?;
    p.runtime.skill_input.entries[0] = Some(29);
    p.runtime.skill_input.entries[1] = Some(46);
    let v = p.runtime.skills.skills.get_mut(&29).unwrap();
    v.data.level_info[1][1] = 213;
    v.data.static_data[..3].copy_from_slice(&[120, 3, 710]);
    if !remote {
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 9,
                ..Default::default()
            });
    }
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 7CA621 无敌人也能平射。确认 16h、连发节拍、直接所有者、重复拒收和 46 退场。
#[test]
fn mechanic_ground_peer() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (room, mut b, party) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
    let (_, mut guest, _) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
    b.install_control(11, Some(party), 0);
    guest.install_control(22, Some(party), 0);
    let [x, y, _] = b.monsters[0].position();
    let pos = [x + 120, y, 0];
    let mut p = source(pvf, pos, false)?;
    // 05 自带布置点，观察席脚底坐标与控制席相差数像素。
    let mut mirror = source(pvf, [pos[0] - 2, pos[1] + 1, 0], true)?;
    let other = actor(pvf, 22, [x + 160, y, 0])?;
    let mut fx = crate::particle_scene::ParticleScene::default();
    let mut keys = BindingInputContext::default();
    for t in (1..=1001).step_by(10) {
        let binding = &mut p.skill_environment.bindings;
        keys.primary.set_key(binding.shortcuts[0], t == 1);
        let held = binding.sample(&mut keys, &mut p.runtime, true);
        p.update(t, &held, None)?;
        p.apply_local_notifications()?;
        if t == 1 {
            assert_eq!(p.runtime.action.state, CharacterState::from_native(29));
            mirror.receive_state(&StateRequest {
                state: p.runtime.action.state,
                arguments: vec![29, x + 150, y, -1],
                priority: 1,
                sent: true,
            })?;
        }
        b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut fx, t)?;
    }
    let mut out = vec![];
    b.collect_peer([0x111, 11], [0; 2], 1001, &mut out)?;
    for msg in transfer(0, out)?
        .into_iter()
        .filter(|v| v.opcode == SUMMON_MONSTER)
    {
        let packet = SummonPacket::decode_body(&msg.body)?;
        assert_eq!(packet.monsters[0].index, 60004);
        assert!(guest.receive_summon(pvf, &room.collision, &mirror, packet.clone(), 1001)?);
        assert!(!guest.receive_summon(pvf, &room.collision, &mirror, packet, 1001)?);
    }
    for battle in [&mut b, &mut guest] {
        assert_eq!(battle.monsters.len(), 2);
        battle.monsters[1].set_master(Some(11), 1001);
    }
    let parent = b.monsters[1].identity();
    let mut times = vec![];
    for now in (1021..=2101).step_by(20) {
        let binding = &mut p.skill_environment.bindings;
        keys.primary.set_key(binding.shortcuts[1], now == 1021);
        let held = binding.sample(&mut keys, &mut p.runtime, true);
        p.update(now, &held, None)?;
        p.apply_local_notifications()?;
        b.update(&mut p, &room.collision, now, &[&other])?;
        let mut out = vec![];
        b.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            if msg.opcode != CREATE_PASSIVE_OBJECT {
                continue;
            }
            let Ok(shot) = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)
            else {
                continue;
            };
            if shot.index != 22016 {
                continue;
            }
            times.push(now);
            assert_eq!(shot.owner, parent);
            assert_eq!(shot.parameter, 113);
            assert!(!guest.receive_viper(22, &shot, now)?);
            assert!(guest.receive_viper(11, &shot, now)?);
            assert!(!guest.receive_viper(11, &shot, now)?);
            let o = guest.monsters[1].objects.instances.last().unwrap();
            assert_eq!(o.attack.as_ref().unwrap().damage_bonus, 113);
        }
    }
    assert!(times.len() >= 4, "{times:?}");
    assert_eq!([times[1] - times[0], times[2] - times[1]], [120, 120]);
    assert!(times[3] - times[2] >= 710);
    let before = b.monsters[1].max_hp();
    let team = b.monsters[1].team();
    let actor = AuraActor {
        identity: [0x111, 11],
        position: p.runtime.position(),
        team,
        excluded: false,
    };
    let mut partner = source(pvf, pos, false)?;
    let id = [0x111, 22];
    partner.runtime.network_identity = Some(id);
    partner.objects.install_scene(id, false, [].into());
    let skill = partner.runtime.skills.skills.get_mut(&46).unwrap();
    skill.data.level_info[0][0] = 3000;
    skill.data.level_info[1][0] = 50;
    for t in (1..=2101).step_by(20) {
        let bindings = &mut partner.skill_environment.bindings;
        keys.primary.set_key(bindings.shortcuts[1], t == 1);
        let held = bindings.sample(&mut keys, &mut partner.runtime, true);
        partner.update(t, &held, None)?;
        partner.apply_local_notifications()?;
    }
    let mut weak_cap = 0;
    // 先装本人，再由更强的队友接管。强者到期时机器人只剩一点血，旧上限不得作为新应用的基准。
    for t in [2101, 2121, 2141, 5000, 5010, 30000] {
        let mut players = vec![&mut p];
        if t >= 2141 {
            players.push(&mut partner);
        }
        let fields = b.object_aura_changes(
            t,
            &[actor, AuraActor { identity: id, ..actor }],
            players.into_iter(),
        );
        b.sync_equipment_auras(std::iter::empty(), &fields)?;
        let robot = &mut b.monsters[1];
        match t {
            2101 | 2121 => {
                weak_cap = robot.max_hp();
                assert!(weak_cap > before);
                assert_eq!(robot.hp, weak_cap);
            }
            2141 => {
                assert!(robot.max_hp() > weak_cap);
                assert_eq!(robot.hp, robot.max_hp());
                robot.hp = 1;
            }
            5000 | 5010 => {
                assert_eq!(robot.max_hp(), weak_cap);
                assert_eq!(robot.hp, 1 + weak_cap - before);
            }
            _ => {
                assert_eq!(robot.max_hp(), before);
                assert_eq!(robot.hp, (1 + weak_cap - before).min(before));
            }
        }
    }
    Ok(())
}

/// 本人和另一名队员轮流对同一台 Ez-8 下令。仅本人能指定跳跃，观察席只接受控制席的 05 和一份 15h。
#[test]
fn mechanic_detonation_owner() -> Result<()> {
    use crate::jobs::gunner::mechanic::commands::Detonation;
    use dnf_protocol::peer::{
        CHANGE_SKILL_EFFECT, ObjectMessage, SkillEffectPacket, SkillTargetPacket,
        StationaryObjectPacket,
    };
    let (a, maps) = antberr_archive();
    let (room, mut controller, party) = placement_with_maps(a, maps, 10002, 4, 62)?;
    let (_, mut guest, _) = placement_with_maps(a, maps, 10002, 4, 62)?;
    controller.install_control(11, Some(party), 0);
    guest.install_control(22, Some(party), 0);
    let map = &room.collision;
    let [x, y, _] = controller.monsters[0].position();
    let mut player = source(a, [x + 120, y, 0], false)?;
    let mut remote = source(a, [x + 118, y + 1, 0], true)?;
    let mut other = actor(a, 22, [x + 100, y, 0])?;
    player.runtime.skill_input.entries[0] = Some(28);
    let mut keys = BindingInputContext::default();
    let mut particles = crate::particle_scene::ParticleScene::default();
    for t in (1..=1001).step_by(10) {
        let bindings = &mut player.skill_environment.bindings;
        keys.primary.set_key(bindings.shortcuts[0], t == 1);
        let held = bindings.sample(&mut keys, &mut player.runtime, true);
        player.update(t, &held, None)?;
        if t == 1 {
            remote.receive_state(&StateRequest {
                state: CharacterState::from_native(29),
                arguments: vec![28, x + 150, y, -1],
                priority: 1,
                sent: true,
            })?;
        }
        let mut out = Vec::new();
        player.apply_notifications(Some(&mut out))?;
        for msg in out.into_iter().filter(|m| m.opcode == CHANGE_SKILL_EFFECT) {
            assert!(remote.receive_ez8_charge(SkillEffectPacket::decode_body(&msg.body)?)?);
        }
        controller.resolve_monster_summons(a, map, &mut player, &mut particles, t)?;
    }
    let mut out = Vec::new();
    controller.collect_peer([0x111, 11], [0; 2], 1001, &mut out)?;
    for msg in transfer(0, out)?
        .into_iter()
        .filter(|m| m.opcode == SUMMON_MONSTER)
    {
        assert!(guest.receive_summon(
            a,
            map,
            &remote,
            SummonPacket::decode_body(&msg.body)?,
            1001
        )?);
    }
    let id = controller.monsters[1].identity();
    for battle in [&mut controller, &mut guest] {
        assert_eq!(battle.monsters[1].identity(), id);
        // 06 将机体移交给 22。11 仍是角色控制席和 16h 的直接来源。
        battle.monsters[1].set_master(Some(22), 1001);
    }
    let point = [x + 50, y];
    let order = |uid| Detonation {
        list: SkillTargetPacket {
            identity: [0x111, uid],
            skill: 50,
            targets: vec![id],
        },
        point,
        speed: 0,
        sparrows: 0,
    };
    other.runtime.common_skills.detonation = Some(order(22));
    guest.deliver_area_changes(std::iter::once(&mut other))?;
    assert_ne!(guest.monsters[1].state_packet().state, 18);
    assert_ne!(controller.monsters[1].state_packet().state, 18);
    player.runtime.common_skills.detonation = Some(order(11));
    controller.deliver_area_changes(std::iter::once(&mut player))?;
    assert_ne!(controller.monsters[1].state_packet().state, 18);
    remote.runtime.resources.now_ms = 1001;
    remote.runtime.common_skills.detonation = Some(order(11));
    guest.deliver_area_changes(std::iter::once(&mut remote))?;
    let jump = guest.monsters[1].state_packet();
    assert_eq!(jump.state, 18);
    assert_eq!(jump.arguments, point);
    assert!(controller.receive_object(22, ObjectMessage::State(jump.clone()), map)?);
    assert!(!controller.receive_object(22, ObjectMessage::State(jump), map)?);
    let mut emitted = 0;
    for now in (1011..=2401).step_by(10) {
        other.runtime.resources.now_ms = now;
        guest.update(&mut other, map, now, &[&remote])?;
        let mut out = Vec::new();
        guest.collect_peer([0x111, 22], [0; 2], now, &mut out)?;
        for msg in transfer(1, out)? {
            if msg.opcode == dnf_protocol::peer::MOTION {
                if let Some(ObjectMessage::Motion(packet)) =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 22], |key| controller.motion(key))?
                    && packet.object == id
                {
                    assert!(controller.receive_object(22, ObjectMessage::Motion(packet), map)?);
                }
                continue;
            }
            if msg.opcode != CREATE_PASSIVE_OBJECT {
                continue;
            }
            let Ok(shot) = StationaryObjectPacket::<4>::decode_body(&msg.body) else {
                continue;
            };
            if shot.index != 22215 {
                continue;
            }
            assert_eq!(shot.owner, Some(id));
            assert_eq!(shot.position.map(i32::from), [point[0], point[1], 30]);
            assert!(controller.receive_rx78_explosion(22, &shot, &mut particles, now)?);
            assert!(!controller.receive_rx78_explosion(22, &shot, &mut particles, now)?);
            emitted += 1;
        }
    }
    assert_eq!(emitted, 1);
    Ok(())
}

/// 501050 接令后进入模式 25。十像素范围不动 Y，左右位移均随修改后的 S0 改变。
#[test]
fn mechanic_runner_direction() -> Result<()> {
    let (a, maps) = antberr_archive();
    let mut speeds = vec![];
    for (sign, percent) in [(-1, 100), (1, 200)] {
        let (room, mut battle, _) = placement_with_maps(a, maps, 10002, 4, 62)?;
        battle.install_control(11, None, 0);
        let map = &room.collision;
        let [x, y, _] = battle.monsters[0].position();
        let mut p = source(a, [x + 120, y, 0], false)?;
        p.runtime.skill_input.entries[0] = Some(27);
        p.runtime
            .skills
            .skills
            .get_mut(&27)
            .unwrap()
            .data
            .static_data[0] = percent;
        let mut keys = BindingInputContext::default();
        let mut effects = crate::particle_scene::ParticleScene::default();
        for t in (1..=801).step_by(10) {
            let b = &mut p.skill_environment.bindings;
            keys.primary.set_key(b.shortcuts[0], t == 1);
            let held = b.sample(&mut keys, &mut p.runtime, true);
            p.update(t, &held, None)?;
            p.apply_local_notifications()?;
            battle.resolve_monster_summons(a, map, &mut p, &mut effects, t)?;
        }
        let actor = &mut battle.monsters[1];
        assert_eq!(actor.info.monster_index, 60002);
        let [u, v, _] = actor.position();
        let target = [u + sign * 110, v + 10];
        let rate =
            p.runtime.skills.skills[&27].static_data(0, Some(&mut p.skill_environment.modifier));
        actor.command_ground_robot(target, rate, 801, true)?;
        assert_eq!(actor.native_ai_mode.mode, 25);
        let order = actor.rx78.as_ref().unwrap().order.unwrap();
        assert!(!order.arrived(actor, map, 821, 20, true)?);
        assert_eq!(actor.position()[1], v);
        assert_eq!(actor.walking_velocity[0].signum(), sign as f32);
        speeds.push(actor.walking_velocity[0].abs());
        actor.set_attack_position([target[0] - sign * 31, target[1], 0]);
        assert!(!order.arrived(actor, map, 831, 10, false)?);
        actor.set_attack_position([target[0] - sign * 30, target[1], 0]);
        assert!(order.arrived(actor, map, 841, 10, false)?);
    }
    assert!(speeds[0] > 0.);
    assert!((speeds[1] - 2. * speeds[0]).abs() < 0.001);
    Ok(())
}
