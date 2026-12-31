//! A805。仅给定两只洛兰怪物和职业快捷键，复查冲刺、抓取排除与两席实际扣血。
use super::*;
use crate::{
    input::BindingInputContext,
    jobs::{BasicJob, priest::smasher},
};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, HIT, HP_DAMAGE, MOTION, SET_HP, SET_STATE, StationaryObjectPacket,
};

const SKILL: u8 = 8;
const MONSTER_CONTROLLER: u16 = 11;
const NEAR: i32 = 75;
const FAR: i32 = 220;

/// 与职业原有双席用例使用同一位 60 级圣职者及一级虎袭。随机时钟固定，仍走普通判交。
fn priest(a: &Archive, source: u16, pos: [i32; 3], local: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(
        a,
        BasicJob::Priest.native_code(),
        pos.map(|v| v as f32),
        0,
        0,
        60,
        0,
    )?;
    let owner = [0x111, source];
    p.runtime.network_identity = Some(owner);
    p.skill_environment.network_identity = Some(owner);
    p.runtime.controlling = local;
    p.runtime.physics.locally_controlled = local;
    p.runtime.resources.facing = MovementDirection::Right;
    p.objects.install_scene(owner, !local, Arc::from([]));
    p.install_skills(a, &[[SKILL, 1]])?;
    p.runtime.skill_input.entries[0] = Some(i32::from(SKILL));
    p.runtime.damage.clock = || 0;
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 只读当前主体和受击帧，用与 attacked_by_source 一致的判交入口记录几何相交。
fn overlap(actor: &PlayerCharacter, target: &Monster) -> bool {
    let r = &actor.runtime;
    target.animation.current_frame().is_some_and(|f| {
        intersect_animation_boxes(
            &r.resources.motions.current_attack_boxes(),
            r.position(),
            r.resources.facing == MovementDirection::Right,
            &f.damage_boxes,
            target.position(),
            target.right,
        )
        .is_some()
    })
}

/// 按客户端 ActiveCharacter::motion_packet 从本席真实运动轴采样，使用原 04h 增量与基准。
fn movement(p: &PlayerCharacter, room: [u8; 2]) -> MotionPacket {
    let axes = p.runtime.physics.axes;
    let owner = p.runtime.network_identity.unwrap();
    MotionPacket {
        object: owner,
        owner,
        room,
        position: axes.map(|a| a.position),
        velocity: axes.map(|a| a.velocity),
        acceleration: axes.map(|a| a.acceleration),
        remaining: axes.map(|a| a.acceleration_remaining_ms),
        direction: GetDirection(&p.runtime.resources) as u8,
    }
}

/// 一次双方更新实际送达的通知，不注入碰撞数据。
#[derive(Default)]
struct Delivery {
    hits: Vec<(u16, HitPacket)>,
    reports: Vec<HpDamagePacket>,
    bodies: usize,
}

/// 真实判交由 Battle::update 生成。按客户端帧末顺序交付每席的伤害报告和控制消息。
fn relay(
    from: &mut Battle,
    to: &mut Battle,
    receiver: &mut PlayerCharacter,
    map: &CNRDMap,
    now: i32,
    sender: u16,
    phase: i32,
    events: &mut Delivery,
) -> Result<()> {
    let seat = if sender == MONSTER_CONTROLLER { 0 } else { 1 };
    let mut wire = vec![];
    let mut reports = vec![];
    for m in &mut from.monsters {
        for report in m.take_damage_reports() {
            assert_eq!(m.master(), Some(sender));
            assert_eq!(m.identity(), report.target);
            m.publish_damage_report(report, &mut reports);
        }
    }
    let id = [0x111, sender];
    from.collect_peer(id, [0; 2], now, &mut wire)?;
    let index = wire
        .iter()
        .rposition(|m| m.opcode == HIT)
        .map_or(0, |i| i + 1);
    wire.splice(index..index, reports);
    if wire.is_empty() {
        return Ok(());
    }

    for msg in transfer(seat, wire)? {
        match msg.opcode {
            HIT => {
                let h = HitPacket::decode_body(&msg.body)?;
                events.hits.push((sender, h.clone()));
                if phase == 3 && h.contact_remaining[2..] == [0; 3] {
                    assert!(to.receive_smasher_hit(receiver, sender, &h)?);
                    assert!(!to.receive_smasher_hit(receiver, sender, &h)?);
                } else {
                    assert_eq!(sender, h.attacker[1]);

                    assert!(to.receive_hit(receiver, h.clone())?);
                    assert!(!to.receive_hit(receiver, h)?);
                }
            }
            HP_DAMAGE => {
                let h = HpDamagePacket::decode_body(&msg.body)?;
                events.reports.push(h);
                assert_eq!(sender, MONSTER_CONTROLLER);
                assert!(to.receive_damage(sender, h, map)?);
            }
            CREATE_PASSIVE_OBJECT => {
                let p = StationaryObjectPacket::<25>::decode_body(&msg.body)?;
                assert_eq!(p.index, 24031);
                events.bodies += 1;
                assert_eq!(sender, MONSTER_CONTROLLER);
                assert!(to.receive_smasher_body(receiver, seat, p, now)?);
            }
            MOTION | SET_STATE | SET_HP => {
                if let Some(obj) = ObjectMessage::decode(&msg, [0; 2], id, |obj| to.motion(obj))? {
                    assert!(to.receive_object(sender, obj, map)?);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// 双房间使用既有洛兰双怪夹具。怪物只在开局摆放，后续位置及受击反应全部交给真实更新。
fn play(a: &Archive, maps: &MapCatalog, seat: u8, gap: i32) -> Result<()> {
    let (source, other) = if seat == 1 { (22, 11) } else { (11, 22) };
    // 沿用 at_ranger_dance::rooms 的双怪登记，不覆盖怪物 HP，保证观察端可正常核验模板。
    let (mut room, _, party) = placement_with_maps(a, maps, 3, 0, 60)?;
    let MapInfo::Create(create) = &mut room.start.info else {
        unreachable!()
    };
    let mut second = create.monsters[0].clone();
    second.monster_unique_id += 1;
    create.monsters.push(second);
    let mut from = Battle::load(a, maps, &room, false, 0)?;
    let mut to = Battle::load(a, maps, &room, false, 0)?;
    from.install_control(source, Some(party), 0);
    to.install_control(other, Some(party), 0);
    let [x, y, _] = from.monsters[0].position();
    let map = &room.collision;
    let owner = [0x111, source];

    let mut local = priest(a, source, [x - 35, y, 0], true)?;
    let mut remote = priest(a, source, [x - 35, y, 0], false)?;
    let mut observer = actor(a, other, [x - 150, y, 0])?;
    let held = from.monsters[0].identity();
    let extra = from.monsters[1].identity();
    for battle in [&mut from, &mut to] {
        for (index, m) in battle.monsters.iter_mut().enumerate() {
            // 固定怪物受击随机时钟，保留抛出时的真实速度浮动算法，消除两次运行墙钟差。
            m.reaction.runtime.clock = || 0;
            m.next_think = 10000;
            m.position = [(if index == 0 { x } else { x + gap }) as f32, y as f32, 0.];
            m.set_master(Some(MONSTER_CONTROLLER), 0);
            m.animation.advance(0)?;
        }
    }
    // 1 毫秒采样和等待上限仅用于回放，轮次及期限从虎袭技能资源取得。
    let mut phase = -1;
    let mut send_motion = None;
    let mut received_motion = None;
    let mut stages = vec![];
    let initial = [from.monsters[0].hp, from.monsters[1].hp];
    let skill = &local.runtime.skills.skills[&i32::from(SKILL)];
    let duration = skill.static_data(2, None);
    let rounds = skill.static_data(3, None);
    let tick = duration / rounds;
    let (pct, fixed) = (skill.attack_percent(3, None), skill.fixed_damage(2, None));
    let mut hit_at = vec![None; rounds as usize];
    let mut damage = 0;
    let mut repeated_contact = false;
    let mut probe = None;
    for now in 1..=1700 {
        let mut input = BindingInputContext::default();
        let b = &mut local.skill_environment.bindings;
        input.primary.set_key(b.shortcuts[0], now == 1);
        let keys = b.sample(&mut input, &mut local.runtime, true);
        local.update(now, &keys, Some(map))?;
        remote.update(now, &Default::default(), Some(map))?;
        observer.update(now, &Default::default(), Some(map))?;
        let mut out = vec![];
        local.apply_notifications(Some(&mut out))?;
        movement(&local, room.start.position).collect(&mut send_motion, now, &mut out);
        if !out.is_empty() {
            for msg in transfer(seat, out)? {
                if msg.opcode == SET_STATE {
                    let p = SetStatePacket::decode_body(&msg.body)?;
                    if i32::from(p.state) == smasher::state().native_code() {
                        phase = p.arguments[0];
                        stages.push(phase);
                        if phase == 1 {
                            assert_eq!(probe, Some(held));
                            assert!(remote.bind_peer_grab(held, p.state));
                        }
                    }
                }
                if let Some(obj) =
                    ObjectMessage::decode(&msg, room.start.position, owner, |_| received_motion)?
                {
                    assert!(
                        remote.receive_object(obj, seat, map, &mut received_motion)?,
                        "rejected actor at {now} op {}",
                        msg.opcode
                    );
                }
            }
        }
        let elapsed = local.runtime.resources.GetStateTimer();
        // 按桌面场景的顺序在双方完成状态切换后准备动作框，观察端反转角色顺序。
        if local.needs_smasher_dash_boxes() || remote.needs_smasher_dash_boxes() {
            from.prepare_smasher_dashes([&mut local, &mut observer].into_iter())?;
            to.prepare_smasher_dashes([&mut observer, &mut remote].into_iter())?;
        }
        let extra_key = from.monsters[1].hit_key();
        let touches = phase == 2 && overlap(&local, &from.monsters[1]);
        let already_hit = local
            .runtime
            .resources
            .motions
            .hit_history
            .objects
            .contains(&extra_key);
        let mut events = Delivery::default();
        from.update(&mut local, map, now, &[&observer])?;
        relay(
            &mut from,
            &mut to,
            &mut remote,
            map,
            now,
            source,
            phase,
            &mut events,
        )?;
        to.update(&mut observer, map, now, &[&remote])?;
        to.resolve_smasher(&mut remote, Some(&mut observer.objects), true, now)?;
        relay(
            &mut to,
            &mut from,
            &mut local,
            map,
            now,
            other,
            phase,
            &mut events,
        )?;
        if phase == 0
            && let [(sender, h)] = events.hits.as_slice()
        {
            assert_eq!((*sender, h.attacker, h.stuck), (source, owner, false));
            probe = Some(h.target);
        }
        if phase == 2 {
            let round = (elapsed / tick) as usize;
            repeated_contact |= touches && already_hit;
            assert_eq!(events.hits.len(), usize::from(touches && !already_hit));
            assert_eq!(events.reports.len(), events.hits.len());
            assert_eq!(events.bodies, 0);
            if let [(sender, hit)] = events.hits.as_slice() {
                assert!(hit_at[round].replace(elapsed).is_none());
                assert_eq!(
                    (*sender, hit.attacker, hit.target, hit.stuck),
                    (source, owner, extra, false)
                );
                assert_ne!(hit.contact_remaining[2..], [0; 3]);
                let h = &events.reports[0];
                assert_eq!(
                    (h.attacker, h.target, h.contact_x_bits, h.contact_remaining),
                    (owner, extra, hit.contact_x_bits, hit.contact_remaining)
                );
                assert!(h.applied > 0);
                damage += h.applied;
                assert_eq!(h.hp, initial[1] - damage);
            }
            for (caster, world) in [(&local, &from), (&remote, &to)] {
                let m = &caster.runtime.resources.motions;
                assert!(caster.smasher_dashing());
                assert_eq!(m.attack.damage_bonus, pct - 100);
                assert_eq!(m.attack.damage, (fixed * 100 / pct) as f32);
                assert_eq!(m.current_attack_boxes(), [[34, -4, 20, 31, 10, 59]]);
                let target = &world.monsters[0];
                assert_eq!(target.state, State::Held);
                assert_eq!(target.hp, initial[0]);
                assert!(m.hit_history.objects.contains(&target.hit_key()));
                assert_eq!(
                    m.hit_history.objects.contains(&extra_key),
                    hit_at[round].is_some()
                );
                assert_eq!(world.monsters[1].hp, initial[1] - damage);
            }
        }
        if phase == 3 {
            // 释放、直击和 24031 均由受体控制者发出，不计入冲刺。
            assert_eq!(
                (events.hits.len(), events.reports.len(), events.bodies),
                (1, 1, 1)
            );
            let (sender, hit) = &events.hits[0];
            assert_eq!(
                (*sender, hit.attacker, hit.target),
                (MONSTER_CONTROLLER, owner, held)
            );
            assert_eq!(hit.contact_remaining[2..], [0; 3]);
            assert_eq!(events.reports[0].target, held);
            assert_eq!(from.monsters[0].hp, to.monsters[0].hp);
            assert_eq!(initial[0] - from.monsters[0].hp, events.reports[0].applied);
            assert!(events.reports[0].applied > 0);
            assert!(
                local
                    .runtime
                    .resources
                    .motions
                    .current_attack_boxes()
                    .is_empty()
            );
            assert!(
                remote
                    .runtime
                    .resources
                    .motions
                    .current_attack_boxes()
                    .is_empty()
            );
            break;
        }
    }
    assert_eq!(stages, [0, 1, 2, 3]);
    if gap == NEAR {
        assert!(repeated_contact);
        assert_eq!(hit_at, [Some(63), Some(tick)]);
        assert_eq!(damage, 2);
    } else {
        assert!(!repeated_contact);
        assert!(hit_at.iter().all(Option::is_none));
        assert_eq!(damage, 0);
    }
    Ok(())
}

/// 同一只额外受体在两轮均进入真实攻击框，怪物控制者固定，轮换施放席并保留远处负例。
#[test]
fn smasher_dash_contact() -> Result<()> {
    let (a, maps) = antberr_archive();
    for seat in [1, 0] {
        for gap in [NEAR, FAR] {
            play(a, maps, seat, gap)?;
        }
    }
    Ok(())
}
