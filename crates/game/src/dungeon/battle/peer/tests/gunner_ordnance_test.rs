//! 实图上的抓取、子弹、手雷和召唤物，使用实际伤害与回收入口。
use super::*;
use crate::character::{StateRequest, state::CharacterState};
use crate::input::BindingInputContext;
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, SUMMON_MONSTER,
    StationaryObjectPacket,
};

/// 以学习记录安装技能，并经首帧计算快捷栏可用状态。
fn gunner_with_skills(
    a: &Archive,
    pos: [i32; 3],
    skills: &[[u8; 2]],
    shortcut: i32,
) -> Result<PlayerCharacter> {
    gunner_job(a, 2, pos, skills, shortcut)
}

/// 按角色编号加载各自真实的 CHR 和 SKL，其余房间、身份和本地时钟保持一致。
fn gunner_job(
    a: &Archive,
    job: u8,
    pos: [i32; 3],
    skills: &[[u8; 2]],
    shortcut: i32,
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, pos.map(|v| v as f32), 0, 0, 60, 0)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.install_skills(a, skills)?;
    p.runtime.skill_input.entries[0] = Some(shortcut);
    p.update(0, &Default::default(), None)?;
    p.runtime.damage.clock = || 0;
    Ok(p)
}

/// 踏射在洛兰的受击框上确认目标，五发射击结束后解除踩踏。
#[test]
fn gunner_ordnance_grab_punisher() -> Result<()> {
    grab_attack(6, 21, 22, 5)
}

/// BBQ 从膝撞命中进入空中扫射，追踪每颗 22217 的实际结算。
#[test]
fn gunner_ordnance_grab_bbq() -> Result<()> {
    grab_attack(14, 20, 26, 10)
}

/// 70A4F8 和 70A713 对同一 +1F58 传不同的第二参数，男女角色使用同一组受体。
#[test]
fn gunner_ordnance_grab_flag() -> Result<()> {
    let (a, maps) = antberr_archive();
    for job in [2, 5] {
        for skill in [6, 14] {
            let (room, mut b, _) = placement_with_maps(a, maps, 3, 0, 60)?;
            b.install_control(11, None, 0);
            let m = &mut b.monsters[0];
            m.animation.advance(0)?;
            crate::global::state::SetGrabable(&mut m.grab_disabled, false);
            let eligibility = m.hold_target().context("missing monster")?;
            assert!(
                eligibility.hittable
                    && !eligibility.grabbable
                    && eligibility.grabbable_without_flag
            );
            let [x, y, z] = m.position();
            let mut p = gunner_job(
                a,
                job,
                [x - 40, y, 0],
                &[[4, 5], [6, 5], [12, 5], [14, 1]],
                skill,
            )?;
            p.receive_state(&StateRequest {
                state: CharacterState::from_native(if skill == 6 { 21 } else { 20 }),
                arguments: if skill == 6 { vec![] } else { vec![14] },
                priority: 1,
                sent: true,
            })?;
            let packet = crate::global::network::SendHitObjectPacket(
                &mut p,
                [0x111, 11],
                m.identity(),
                CollisionBox::from_bounds([x, y, z, 1, 1, 1]),
                false,
            );
            assert!(m.receive_attack(&mut p, &packet, true, &b.rules, &mut b.effects, None)?);
            p.apply_local_notifications()?;
            assert_eq!(p.grab_target().is_some(), skill == 6);
            assert_eq!(
                m.sync_grab(std::iter::once(&p), &room.collision, 1, true)?,
                skill == 6
            );
            m.sync_hold(1, true)?;
            assert_eq!(m.state == State::Held, skill == 6);
            if skill == 6 {
                assert!(m.state_packet().arguments.is_empty());
            }
        }
    }
    Ok(())
}

/// 网络可以把 15 和 13 合并到同一次更新。受体控制席不能再等待一次 50ms 的飞行延迟。
#[test]
fn gunner_ordnance_bbq_same_frame_peer() -> Result<()> {
    use dnf_protocol::peer::{HitPacket, PassiveObjectPacket, passive_network};
    let (pvf, maps) = antberr_archive();
    let (_, mut guest, party) = placement_with_maps(pvf, maps, 3, 0, 60)?;
    guest.install_control(22, Some(party), 0);
    let m = &mut guest.monsters[0];
    m.set_master(Some(22), 0);
    let hp = m.hp;
    let target = m.identity();
    let [x, y, _] = m.position();
    let actor = || gunner_with_skills(pvf, [x - 40, y, 0], &[[4, 5], [12, 5], [14, 1]], 14);
    let mut source = actor()?;
    let mut mirror = actor()?;
    mirror.runtime.controlling = false;
    let phase = |state, arguments| StateRequest {
        state: CharacterState::from_native(state),
        arguments,
        priority: 1,
        sent: true,
    };
    for p in [&mut source, &mut mirror] {
        p.objects
            .install_scene([0x111, 11], !p.runtime.controlling, Arc::from([]));
        p.receive_state(&phase(20, vec![14]))?;
        if p.runtime.controlling {
            p.grab_contact(target, crate::collision::CollisionBox::from_bounds([1; 6]));
            p.apply_local_notifications()?;
        } else {
            assert!(p.bind_peer_grab(target, 20));
            p.receive_state(&phase(20, vec![14, target[0].into(), target[1].into()]))?;
        }
        p.receive_state(&phase(26, vec![14, 0]))?;
        p.receive_state(&phase(26, vec![14, 1]))?;
    }
    // 只推进发射席，取首发实际 15。保持接收席时钟为零。
    for now in (1..=301).step_by(10) {
        source.update(now, &Default::default(), None)?;
        source.apply_local_notifications()?;
        if !source.objects.instances.is_empty() {
            break;
        }
    }
    let o = source
        .objects
        .instances
        .first_mut()
        .context("missing BBQ shot")?;
    assert!(!o.attack_enabled && !o.pending_single_contact(target));
    let packet = o
        .take_creation(passive_network(0))
        .context("missing BBQ 15")?;
    assert_eq!(packet.index, 22217);
    let now = source.runtime.resources.now_ms;
    source
        .objects
        .advance(now + 50, source.runtime.position(), true)?;
    let (bounds, _) = source.objects.instances[0]
        .take_native_contact_for(crate::action::Key::Monster(target))
        .context("missing BBQ 13")?;
    let (contact_x_bits, contact_remaining) =
        crate::combat::hit_dispatch::quantize_hit_contact(bounds);
    let hit = HitPacket {
        attacker: packet.identity,
        target,
        contact_x_bits,
        contact_remaining,
        stuck: false,
        random_seed: 0,
    };
    mirror.receive_passive(PassiveObjectPacket::decode_body(&packet.encode_body()?)?)?;
    assert!(!mirror.objects.instances[0].pending_single_contact(target));
    assert!(guest.receive_hit(&mut mirror, hit.clone())?);
    let after = guest.monsters[0].hp;
    assert!(after < hp);
    assert!(!guest.receive_hit(&mut mirror, hit)?);
    assert_eq!(guest.monsters[0].hp, after);
    mirror.objects.receive_destroy(packet.identity)?;
    mirror.objects.advance(1, mirror.runtime.position(), true)?;
    assert!(mirror.objects.instances.is_empty());
    Ok(())
}

/// 只按一次快捷键。保留真实怪物的血量、受击动画和碰撞框，禁止手动登记抓取和命中。
fn grab_attack(skill: i32, start: i32, attack: i32, shots: usize) -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (room, mut b, _) = placement_with_maps(pvf, maps, 3, 0, 60)?;
    b.install_control(11, None, 0);
    let m = &mut b.monsters[0];
    let [x, y, _] = m.position();
    let hp = m.hp;
    let target = m.identity();
    let key = u32::from(target[0]) << 16 | u32::from(target[1]);
    m.next_think = 10000;
    let mut p = gunner_with_skills(
        pvf,
        [x - 40, y, 0],
        &[[4, 5], [6, 5], [12, 5], [14, 1]],
        skill,
    )?;
    let mut bound = false;
    let mut down_frames = [false; 2];
    let mut ground_contact = false;
    let mut bullets = std::collections::BTreeSet::new();
    let mut damage = 0;
    for t in (1..=4501).step_by(10) {
        let mut input = BindingInputContext::default();
        input
            .primary
            .set_key(p.skill_environment.bindings.shortcuts[0], t == 1);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut input, &mut p.runtime, true);
        p.update(t, &held, Some(&room.collision))?;
        p.apply_local_notifications()?;
        if t == 1 {
            assert_eq!(p.runtime.action.state, CharacterState::from_native(start));
            assert!(p.grab_target().is_none());
        }
        let hero = super::candidate_test::character(11, 0, p.runtime.position());
        let candidates = std::iter::once(hero)
            .chain(b.monsters.iter().filter_map(Monster::object_candidate))
            .collect::<Vec<_>>();
        p.objects
            .install_scene([0x111, 11], false, Arc::from(candidates));
        p.objects
            .advance_on_map(t, p.runtime.position(), true, Some(&room.collision))?;
        p.advance_particles(pvf)?;
        let pending = p
            .objects
            .instances
            .iter()
            .filter(|o| o.pending_single_contact(target))
            .map(|o| o.id)
            .collect::<Vec<_>>();
        // 与客户端一致，先结束角色间的移动碰撞，再让踏射或 BBQ 的指定目标结算。
        for object in &mut p.objects.instances {
            object.finish_move_collision()?;
        }
        let before = b.monsters[0].hp;
        b.update(&mut p, &room.collision, t, &[])?;
        let m = &mut b.monsters[0];
        // 重现两席错开一帧时收到的 04。校验不放宽普通站立高度或更低的坐标。
        if t == 1 || (!ground_contact && m.position[2] == -1.) {
            let mut motion = dnf_protocol::peer::MotionPacket {
                object: target,
                owner: [0x111, 11],
                room: [0; 2],
                position: m.position,
                velocity: [0.; 3],
                acceleration: [0; 3],
                remaining: [0; 3],
                direction: m.right as u8,
            };
            if t == 1 {
                motion.position[2] = -1.;
                assert!(
                    m.receive(&room.collision, ObjectMessage::Motion(motion))
                        .is_err()
                );
            } else {
                m.position[2] = 0.;
                motion.position[2] = -2.;
                assert!(
                    m.receive(&room.collision, ObjectMessage::Motion(motion))
                        .is_err()
                );
                motion.position[2] = -1.;
                assert!(m.receive(&room.collision, ObjectMessage::Motion(motion))?);
                assert_eq!(m.position[2], -1.);
                ground_contact = true;
            }
        }
        if p.grab_target() == Some(key)
            && m.held.is_some_and(|h| h.owner == [0x111, 11])
            && p.runtime.action.state == CharacterState::from_native(attack)
        {
            bound = true;
            assert_eq!(m.state, State::Held);
            let frame = p.runtime.resources.motions.motion_snapshot().unwrap().frame;
            if skill == 6 && frame > 2 {
                let clip = &m.data.motion(State::Damage).clip;
                assert!(std::sync::Arc::ptr_eq(&m.animation.clip, clip));
                let at = if frame == 10 {
                    m.reaction.runtime.frames.landing_start as usize
                } else {
                    clip.frames.len() - 1
                };
                assert_eq!(m.animation.frame, Some(at), "t={t} owner={frame}");
                down_frames[usize::from(frame == 10)] = true;
            }
        }
        if !pending.is_empty() {
            assert!(bound && before > 0, "t={t} bound={bound} HP={before}");
            for id in pending {
                assert!(bullets.insert(id));
                let o = p.objects.instances.iter().find(|o| o.id == id).unwrap();
                assert!(o.dead && !o.pending_single_contact(target), "t={t} id={id}");
                if skill == 14 {
                    assert_eq!(o.definition.index, 22217);
                }
            }
            damage += before - m.hp;
        }
        b.finish_solo_frame()?;
    }
    let m = &b.monsters[0];
    assert!(
        bound && bullets.len() == shots && damage > 0,
        "bound={bound} shots={bullets:?} damage={damage} hp={hp}->{}",
        m.hp
    );
    if skill == 6 {
        assert!(ground_contact);
        assert_eq!(down_frames, [true; 2]);
    }
    assert!(p.grab_target().is_none() && m.held.is_none());
    assert_eq!(p.runtime.action.state, CharacterState::Standing);
    assert!(
        p.objects.instances.is_empty()
            && p.objects.effects.is_empty()
            && p.particles.particles.is_empty()
    );
    Ok(())
}

/// 下投实图接触，飞行 ATK 与空地爆炸的命中表不能互相占用。
#[test]
fn gunner_ordnance_grenade_attack() -> Result<()> {
    for job in [2, 5] {
        for skill in [56, 57, 58] {
            grenade_attack(job, skill, if job == 2 { 55 } else { 44 })?;
        }
    }
    Ok(())
}

/// 两套身体使用同一弹道起点与目标，按各自的前伸距离安置人物。
fn grenade_attack(job: u8, skill: i32, dx: i32) -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (room, mut b, _) = placement_with_maps(pvf, maps, 3, 0, 1)?;
    b.install_control(11, None, 0);
    let [x, y, _] = b.monsters[0].position();
    let hp = b.monsters[0].hp;
    b.monsters[0].next_think = 10000;
    let mut p = gunner_job(pvf, job, [x - 40 - dx, y, 0], &[[skill as u8, 1]], skill)?;
    let data = &p.runtime.skills.skills[&skill];
    let prepare = data.static_data(1, None);
    let release = data.static_data(2, None);
    for (state, arguments) in [
        (32, vec![skill]),
        (0, vec![]),
        (10, vec![0, 0, skill, prepare, release, 2, 4, 4]),
        (10, vec![1]),
    ] {
        p.runtime.resources.input_directions[1] =
            crate::character::movement::MovementDirection::Down;
        p.receive_state(&StateRequest {
            state: CharacterState::from_native(state),
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    let mut hit = false;
    let mut direct = false;
    for t in (1..=1601).step_by(10) {
        p.runtime.resources.now_ms = t;
        p.objects
            .advance_on_map(t, p.runtime.position(), true, Some(&room.collision))?;
        b.update(&mut p, &room.collision, t, &[])?;
        for o in &p.objects.instances {
            if o.received_state == Some(4) {
                direct |= t < 500;
                hit |= !o.history.objects.is_empty();
            }
        }
        b.finish_solo_frame()?;
    }
    assert!(
        direct && hit && b.monsters[0].hp < hp && p.objects.instances.is_empty(),
        "direct={direct} hit={hit} hp={hp}->{} objects={}",
        b.monsters[0].hp,
        p.objects.instances.len()
    );
    Ok(())
}

/// 洛兰实图保留一个目标，机器人自行取得控制、寻敌、起跳，自爆物件独立交付伤害。
#[test]
fn gunner_ordnance_rx78_attack() -> Result<()> {
    rx78_attack(2)?;
    rx78_attack(5)
}

/// 按不同职业的技能参数，分别核对命中和退场。
fn rx78_attack(job: u8) -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (room, mut b, _) = placement_with_maps(pvf, maps, 3, 0, 1)?;
    b.install_control(11, None, 0);
    let [x, y, _] = b.monsters[0].position();
    let hp = b.monsters[0].hp;
    // 隔离敌人下一次抽签，不替机器人装目标、改动作或手动登记控制权。
    b.monsters[0].next_think = 10000;
    let mut p = gunner_job(pvf, job, [x - 95, y, 0], &[[27, 1]], 27)?;
    let mut scene = crate::particle_scene::ParticleScene::default();
    let mut attack = false;
    let mut explosion = false;
    let mut hit = false;
    let mut released = false;
    for t in (1..=8501).step_by(20) {
        let mut input = BindingInputContext::default();
        input
            .primary
            .set_key(p.skill_environment.bindings.shortcuts[0], t == 1);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut input, &mut p.runtime, true);
        p.update(t, &held, None)?;
        p.apply_local_notifications()?;
        let hero = super::candidate_test::character(11, 0, p.runtime.position());
        let candidates = std::iter::once(hero)
            .chain(b.monsters.iter().filter_map(Monster::object_candidate))
            .collect::<Vec<_>>();
        p.objects
            .install_scene([0x111, 11], false, Arc::from(candidates));
        b.update(&mut p, &room.collision, t, &[])?;
        b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, t)?;
        if let Some(robot) = b.monsters.get_mut(1) {
            attack |= matches!(robot.state, State::Attack(_)) && robot.position()[2] > 0;
            p.particles.advance_monster_particles(
                pvf,
                &mut robot.objects,
                &mut robot.object_particles,
                t,
            )?;
            for o in &robot.objects.instances {
                if o.definition.index == 22214 {
                    explosion = true;
                    hit |= !o.history.objects.is_empty();
                }
            }
        } else if explosion {
            released = true;
            break;
        }
        b.finish_solo_frame()?;
    }
    assert!(
        attack && explosion && hit && released && b.monsters[0].hp < hp,
        "attack={attack} explosion={explosion} hit={hit} released={released} hp={hp}->{}",
        b.monsters[0].hp
    );
    Ok(())
}

/// 输出真实 16h，拒绝重复和参数替换。无目标时到期仍能引爆并按子物件、本体先后注销。
#[test]
fn gunner_ordnance_rx78_peer() -> Result<()> {
    rx78_peer(2, 105, None)?;
    rx78_peer(5, 110, None)
}

/// 接收席必须按技能所有者的 S1 校验 22214 的尺寸与真正的注册号。
fn rx78_peer(job: u8, scale: u8, gear: Option<(&crate::character::equipment::EquipmentBonuses, f32)>) -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (room, mut b, party) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
    let (_, mut guest, _) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
    b.install_control(11, Some(party), 0);
    guest.install_control(22, Some(party), 0);
    let [x, y, _] = b.monsters[0].position();
    let pos = [x + 120, y, 0];
    let mut p = gunner_job(pvf, job, pos, &[[27, 1]], 27)?;
    let mut remote = gunner_job(pvf, job, pos, &[[27, 1]], 27)?;
    if let Some((equipment, _)) = gear {
        for caster in [&mut p, &mut remote] {
            equipment.install_modifiers(&mut caster.skill_environment.modifier);
            equipment.install_attacks(&mut caster.runtime.resources);
        }
    }
    let mut other = actor(pvf, 22, [x + 200, y, 0])?;
    remote.runtime.controlling = false;
    let mut scene = crate::particle_scene::ParticleScene::default();
    for t in (1..=601).step_by(10) {
        let mut input = BindingInputContext::default();
        input
            .primary
            .set_key(p.skill_environment.bindings.shortcuts[0], t == 1);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut input, &mut p.runtime, true);
        p.update(t, &held, None)?;
        p.apply_local_notifications()?;
        if t == 1 {
            assert_eq!(p.runtime.action.state, CharacterState::from_native(29));
            remote.receive_state(&StateRequest {
                state: p.runtime.action.state,
                arguments: vec![27, x + 150, y, -1],
                priority: 1,
                sent: true,
            })?;
        }
        b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, t)?;
    }
    assert_eq!(b.monsters.len(), 2);
    assert_eq!(p.runtime.action.state, CharacterState::Standing);
    assert!(p.runtime.skills.skills[&27].isInCoolTime(601));
    let mut out = Vec::new();
    b.collect_peer([0x111, 11], [0; 2], 601, &mut out)?;
    for msg in transfer(0, out)?
        .into_iter()
        .filter(|m| m.opcode == SUMMON_MONSTER)
    {
        let packet = SummonPacket::decode_body(&msg.body)?;
        let row = &packet.monsters[0];
        assert_eq!(row.index, 60002);
        assert_eq!(row.level, 5);
        assert_eq!(row.position, [(x + 150) as i16, y as i16, 0]);
        let mut bad = packet.clone();
        bad.monsters[0].level += 1;
        assert!(!guest.receive_summon(pvf, &room.collision, &remote, bad, 601)?);
        assert!(guest.receive_summon(pvf, &room.collision, &remote, packet.clone(), 601)?);
        assert!(!guest.receive_summon(pvf, &room.collision, &remote, packet, 601)?);
    }
    let id = b.monsters[1].identity();
    for battle in [&mut b, &mut guest] {
        assert_eq!(battle.monsters.len(), 2);
        let robot = &mut battle.monsters[1];
        assert_eq!(robot.identity(), id);
        assert_eq!(robot.source(), Some([0x111, 11]));
        assert!(!robot.hostile);
        robot.set_master(Some(11), 601);
        // 46F2F0 先存单精度倍率，4C94B0 再截断。1.15f32 乘 1000 后为 1149。
        let rate = f64::from(gear.map_or(1., |(_, rate)| rate));
        assert_eq!(robot.equipment_value(11, 1000), (1000. * rate) as i32);
        assert_eq!(robot.movement_rate(), (f64::from(robot.data.movement_rate) * rate) as i32);
        assert!(robot.rx78_tint(robot.created + 5499).is_none());
        assert!(robot.rx78_tint(robot.created + 5501).is_some());
    }
    if gear.is_some() {
        return Ok(());
    }
    let mut emitted = None;
    let mut removed = vec![];
    let expiry = b.monsters[1].created + 7000;
    for now in (expiry..=expiry + 1400).step_by(20) {
        p.runtime.resources.now_ms = now;
        b.update(&mut p, &room.collision, now, &[&other])?;
        let mut out = Vec::new();
        b.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            if msg.opcode == CREATE_PASSIVE_OBJECT
                && let Ok(packet) = StationaryObjectPacket::<4>::decode_body(&msg.body)
                && packet.index == 22214
            {
                assert_eq!(packet.owner, Some(id));
                assert_eq!(packet.parameter, 14);
                assert_eq!(packet.data, [scale, 0, 150, 0]);
                assert!(emitted.replace(packet.identity).is_none());
                assert!(!guest.receive_rx78_explosion(22, &packet, &mut other.particles, now)?);
                let mut bad = packet.clone();
                bad.parameter = 0;
                assert!(!guest.receive_rx78_explosion(11, &bad, &mut other.particles, now)?);
                let mut bad = packet.clone();
                bad.data[0] = if scale == 110 { 105 } else { 110 };
                assert!(!guest.receive_rx78_explosion(11, &bad, &mut other.particles, now)?);
                assert!(
                    guest.receive_rx78_explosion(11, &packet, &mut other.particles, now)?,
                    "{packet:?}, {:?}, {:?}",
                    guest.monsters[1].state,
                    guest.monsters[1].position()
                );
                assert!(!guest.receive_rx78_explosion(11, &packet, &mut other.particles, now)?);
                for battle in [&b, &guest] {
                    let robot = &battle.monsters[1];
                    assert!(!robot.visible());
                    let o = &robot.objects.instances[0];
                    assert_eq!(o.attack.as_ref().unwrap().damage_bonus, 150);
                    assert!((o.body_scale() - f32::from(scale) / 100.).abs() < 1e-5);
                }
            } else if msg.opcode == DESTROY_OBJECT {
                let obj = DestroyObjectPacket::decode_body(&msg.body)?.0;
                if obj == id || Some(obj) == emitted {
                    assert!(guest.receive_object(
                        11,
                        ObjectMessage::Destroy(obj),
                        &room.collision
                    )?);
                    removed.push(obj);
                }
            } else if let Some(obj) =
                ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |i| guest.motion(i))?
            {
                let is_robot = match &obj {
                    ObjectMessage::State(s) => [s.network_id, s.object_id] == id,
                    ObjectMessage::Motion(m) => m.object == id,
                    _ => false,
                };
                if is_robot {
                    assert!(guest.receive_object(11, obj, &room.collision)?);
                }
            }
        }
        if removed.contains(&id) {
            break;
        }
    }
    assert_eq!(removed, [emitted.context("no RX78 explosion")?, id]);
    for player in [&mut p, &mut other] {
        player
            .particles
            .advance(pvf, &mut player.objects, expiry + 5000)?;
        assert!(player.particles.particles.is_empty());
    }
    Ok(())
}

/// 16h 配对创建后核对双方对象实际移速，包括空武器、整套、武器优先和非目标武器阻断。
#[test]
fn equipment_completion_rx78() -> Result<()> {
    let (a, _) = antberr_archive();
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(a)?;
    let rules = crate::character::equipment::EquipmentRules::load(a)?;
    let set = [10095, 12093, 14091, 18078, 16077];
    for (job, scale) in [(2, 105), (5, 110)] {
        for (armor, weapon, speed) in [
            (0, Some(32265), 1.2), (5, Some(32265), 1.2), (5, Some(31967), 1.),
            (5, None, 1.15), (4, None, 1.),
        ] {
            let mut ids = set[..armor].to_vec();
            ids.extend(weapon);
            let gear = rules.test_gear(a, &catalog, job, &ids)?;
            rx78_peer(job, scale, Some((&gear, speed)))?;
        }
    }
    Ok(())
}
