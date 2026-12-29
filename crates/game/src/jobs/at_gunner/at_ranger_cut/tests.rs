//! 六个实际动作入口、等级数据、控制权与额外攻击回收。
use super::*;
use crate::{
    character::{StateRequest, active_status::ActiveStatus},
    collision::CollisionBox,
    combat::character_hit::HitCharacter,
    input::BindingInputContext,
    jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::CREATE_PASSIVE_OBJECT;

const OWNER: [u16; 2] = [0x111, 10000];
const TARGET: [u16; 2] = [0x211, 7];

/// 各案例共用同版原始脚本，未在用例里重新列出攻击力或异常表。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 接收者只应用状态与创建通知，角色属性、技能和动作与控制席相同。
fn actor(a: &Archive, right: bool, peer: bool, level: u8) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 5, [300., 300., 0.], 0, 0, 60, 1)?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !peer;
    p.objects.install_scene(OWNER, peer, [].into());
    let mut skills = vec![
        [3, 5],
        [4, 5],
        [6, 5],
        [7, 5],
        [14, 5],
        [35, 1],
        [32, 1],
        [86, 1],
        [84, 1],
        [19, 1],
        [18, 1],
        [25, 1],
    ];
    if level > 0 {
        skills.push([94, level]);
    }
    p.install_skills(a, &skills)?;
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.update(0, &Default::default(), None)?;
    p.apply_local_notifications()?;
    Ok(p)
}

/// 按真实键组模拟 X、松键和技能快捷键，实际取消由职业技能允许表决定。
fn cancel(p: &mut PlayerCharacter, id: i32) -> Result<()> {
    p.runtime.skill_input.entries[0] = Some(id);
    let mut keys = BindingInputContext::default();
    for now in [1, 11, 21] {
        let bindings = &mut p.skill_environment.bindings;
        keys.primary.set_key(bindings.keys[&5].key, now == 1);
        keys.primary.set_key(bindings.shortcuts[0], now == 21);
        let held = bindings.sample(&mut keys, &mut p.runtime, true);
        p.update(now, &held, None)?;
        p.apply_local_notifications()?;
        if now == 11 {
            assert_eq!(p.runtime.action.state, CharacterState::NormalAttack);
        }
    }
    Ok(())
}

/// 沿用控制与回放共用的 05 入口。
fn state(p: &mut PlayerCharacter, state: CharacterState, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 逐项核对实际伤害字段、出血槽、攻击框、失败的附层和贯穿。
fn check(p: &PlayerCharacter, index: u32, column: i32) -> Result<()> {
    let s = &p.runtime.skills.skills[&SKILL];
    let o = p
        .objects
        .instances
        .iter()
        .find(|o| o.definition.index == index)
        .context("missing VeiledCut object")?;
    let attack = o.attack.as_ref().context("missing ATK")?;
    assert_eq!(attack.damage_bonus, s.attack_percent(column, None) - 100);
    assert!(attack.weapon_damage_apply);
    assert_eq!(attack.hit_wav, "SCYTHE_MASTER");
    assert_eq!(o.piercing_power, Some(1000));
    assert!(!o.attack_boxes().is_empty());
    assert!(o.attached.is_empty());
    assert!(
        o.definition
            .resource_issues
            .iter()
            .any(|v| v.contains("GRAPHIC EFFECT 6"))
    );
    let b = &attack.active_status[0];
    assert_eq!(b.status, ActiveStatus::Bleeding as i32);
    assert_eq!(b.probability, s.level_data(0, s.level, None) as f32 * 0.1);
    assert_eq!(b.level, s.level_data(1, s.level, None));
    assert_eq!(b.duration, s.level_data(2, s.level, None));
    assert_eq!(b.parameters, [s.level_data(3, s.level, None)]);
    Ok(())
}

/// 后撩踢、上旋踢、刺踢和 BBQ 都须真实取消，确认抓取时不再产生第二个切割。
#[test]
fn at_ranger_cut_shortcuts_and_exit() -> Result<()> {
    let a = archive()?;
    for (skill, index, column) in [(3, 22264, 5), (4, 22263, 4), (7, 22265, 6), (14, 22268, 9)] {
        for right in [true, false] {
            let mut p = actor(&a, right, false, if right { 1 } else { 6 })?;
            cancel(&mut p, skill)?;
            check(&p, index, column)?;
            assert_eq!(p.objects.instances.len(), 1);
            if skill == 14 {
                p.grab_contact(TARGET, CollisionBox::from_bounds([1; 6]));
                p.apply_local_notifications()?;
                assert_eq!(p.objects.instances.len(), 1);
                assert!(p.grab_target().is_some());
            }
            let duration = p.objects.instances[0]
                .animation
                .as_ref()
                .unwrap()
                .clip
                .duration_ms();
            let position = p.runtime.position();
            p.objects.advance(21 + duration + 1, position, true)?;
            assert!(p.objects.instances.is_empty());
        }
    }
    let mut p = actor(&a, true, false, 0)?;
    cancel(&mut p, 7)?;
    assert!(p.objects.instances.is_empty());
    Ok(())
}

/// 三重控制和音速劫击从 19 衔接时符合旧状态条件。站立直接起手不触发。
#[test]
fn at_ranger_cut_followups() -> Result<()> {
    let a = archive()?;
    for (next, index, column) in [
        (GunnerState::FastKnee, 22265, 6),
        (GunnerState::AirRaid, 22267, 8),
    ] {
        let mut p = actor(&a, true, false, 3)?;
        state(&mut p, CharacterState::for_job(GunnerState::Windmill), &[3])?;
        assert!(p.objects.instances.is_empty());
        if next == GunnerState::AirRaid {
            p.hit_notification(crate::combat::hit_receive::HitCallback::Attacker, false)?;
            let mut keys = BindingInputContext::default();
            let bindings = &mut p.skill_environment.bindings;
            keys.primary.set_key(bindings.keys[&4].key, true);
            let held = bindings.sample(&mut keys, &mut p.runtime, true);
            p.update(1, &held, None)?;
            p.apply_local_notifications()?;
            assert_eq!(p.runtime.action.state.job::<GunnerState>(), Some(next));
        } else {
            state(&mut p, CharacterState::for_job(next), &[])?;
        }
        check(&p, index, column)?;
    }
    Ok(())
}

/// 试探失败、抓到后被打断或离开房间都不能将本次钉刺射的后跳许可带入下一次起手。
#[test]
fn at_ranger_cut_interrupted() -> Result<()> {
    let a = archive()?;
    for room in [false, true] {
        let mut p = actor(&a, true, false, 2)?;
        cancel(&mut p, 6)?;
        p.grab_contact(TARGET, CollisionBox::from_bounds([1; 6]));
        p.apply_local_notifications()?;
        assert!(p.grab_target().is_some());
        if room {
            p.leave_room_objects(22)?;
        } else {
            state(&mut p, CharacterState::Standing, &[])?;
        }
        assert!(p.grab_target().is_none());
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        state(&mut p, CharacterState::for_job(GunnerState::TryTread), &[])?;
        p.grab_contact(TARGET, CollisionBox::from_bounds([1; 6]));
        p.apply_local_notifications()?;
        let mut shock = false;
        for now in (31..801).step_by(10) {
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
            for o in &p.objects.instances {
                assert_ne!(o.definition.index, 22266);
                shock |= o.definition.index == 22207;
            }
        }
        assert!(shock);
    }
    Ok(())
}

/// 21 仅保存标志。成功抓取后换武器并改写测试等级输入，22 后跳才读取新的资料。
#[test]
fn at_ranger_cut_spriggan_jump() -> Result<()> {
    let a = archive()?;
    let (_, chr) = dnf_pvf::character::Document::for_job(&a, 5)?;
    for hit in [false, true] {
        let mut p = actor(&a, false, false, 1)?;
        cancel(&mut p, 6)?;
        assert!(p.objects.instances.is_empty());
        if hit {
            p.grab_contact(TARGET, CollisionBox::from_bounds([1; 6]));
            p.apply_local_notifications()?;
            assert!(p.objects.instances.is_empty());
        }
        p.change_weapon(&a, &chr, 2)?;
        let table = &mut p
            .runtime
            .skills
            .skills
            .get_mut(&SKILL)
            .unwrap()
            .data
            .level_info;
        for (i, delta) in [(0, 17), (1, 2), (2, 237), (3, 23), (7, 53)] {
            table[i][0] += delta;
        }
        let mut created = false;
        for now in (31..801).step_by(10) {
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
            if p.objects
                .instances
                .iter()
                .any(|o| o.definition.index == 22266)
            {
                check(&p, 22266, 7)?;
                assert_eq!(p.objects.instances[0].definition.index, 22266);
                assert_eq!(p.objects.instances[1].definition.index, 22207);
                created = true;
                break;
            }
        }
        assert_eq!(created, hit);
    }
    Ok(())
}

/// 两端都装入对应模式的真实 SKL。拒绝错席、错误伤害、改写载荷和重复身份及同动作重放。
#[test]
fn at_ranger_cut_peer() -> Result<()> {
    let a = archive()?;
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    for pvp in [false, true] {
        let mut local = actor(&a, true, false, 4)?;
        let mut peer = actor(&a, true, true, 4)?;
        for p in [&mut local, &mut peer] {
            if pvp {
                p.install_pvp_skills(&a, &table, &[])?;
                p.enter_pvp(&a)?;
            }
            state(p, CharacterState::NormalAttack, &[0])?;
            state(p, CharacterState::for_job(GunnerState::FastKnee), &[])?;
        }
        check(&local, 22265, 6)?;
        assert!(peer.objects.instances.is_empty());
        let mut queue = Vec::new();
        local.objects.publish_creations(1, &mut queue)?;
        local.objects.publish_creations(1, &mut queue)?;
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].opcode, CREATE_PASSIVE_OBJECT);
        let body = &queue[0].body;
        assert!(StationaryObjectPacket::<14>::decode_body(body).is_err());
        let packet = StationaryObjectPacket::<14>::decode_with_secondary(body, OWNER)?;
        assert!(!peer.receive_skill_object(packet.clone(), 2, 0)?);
        let mut bad = packet.clone();
        bad.parameter += 1;
        assert!(!peer.receive_skill_object(bad, 1, 0)?);
        let mut bad = packet.clone();
        bad.data[1] ^= 1;
        assert!(!peer.receive_skill_object(bad, 1, 0)?);
        assert!(peer.receive_skill_object(packet.clone(), 1, 0)?);
        assert!(!peer.receive_skill_object(packet.clone(), 1, 0)?);
        let mut other = packet.clone();
        other.identity[1] += 1;
        assert!(!peer.receive_skill_object(other, 1, 0)?);
        assert_eq!(peer.objects.instances.len(), 1);
        check(&peer, 22265, 6)?;
        let mut echo = Vec::new();
        peer.objects.publish_creations(1, &mut echo)?;
        assert!(echo.is_empty());
        let o = &mut peer.objects.instances[0];
        let first = o.attack.as_ref().unwrap().active_status[0].clone();
        let mut bytes = packet.data;
        bytes[4..6].copy_from_slice(&u16::MAX.to_le_bytes());
        o.apply_creation_data(&bytes)?;
        assert_eq!(
            o.attack.as_ref().unwrap().active_status[1].parameters,
            first.parameters
        );
        assert_eq!(
            o.attack.as_ref().unwrap().active_status[1].level,
            i32::from(u16::MAX)
        );
        bytes[4..6].copy_from_slice(&30u16.to_le_bytes());
        o.apply_creation_data(&bytes)?;
        let full = o
            .attack
            .as_ref()
            .unwrap()
            .active_status
            .each_ref()
            .map(|s| s.level);
        bytes[4..6].copy_from_slice(&27u16.to_le_bytes());
        o.apply_creation_data(&bytes)?;
        assert_eq!(
            o.attack
                .as_ref()
                .unwrap()
                .active_status
                .each_ref()
                .map(|s| s.level),
            full
        );
        assert!(o.apply_creation_data(&packet.data[..13]).is_err());
    }
    Ok(())
}
