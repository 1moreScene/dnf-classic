//! 双枪极舞刃的定点弹与双刃共用枪舞的两席地图。过协议再算接触，受体控制席处理生命。
use super::{
    at_ranger_dance::{check_hp, rooms, transfer_hits},
    *,
};
use crate::{
    character::{input::LogicalKey, movement::MovementDirection},
    input::BindingInputContext,
    jobs::gunner::GunnerState,
};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, SET_STATE, StationaryObjectPacket, passive_network,
};
use std::collections::BTreeMap;

/// 使用真实转职、技能栏和材料。追击次数以两席相同的技能静态列为准。
fn actor(
    a: &Archive,
    owner: [u16; 2],
    point: [i32; 3],
    remote: bool,
    right: bool,
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 5, point.map(|n| n as f32), 0, 0, 60, 1)?;
    p.runtime.network_identity = Some(owner);
    p.skill_environment.network_identity = Some(owner);
    p.runtime.controlling = !remote;
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.objects.install_scene(owner, remote, Arc::from([]));
    p.install_skills(a, &[[100, 1], [7, 5], [32, 1], [35, 5]])?;
    p.runtime.skill_input.entries[0] = Some(100);
    p.runtime.skill_input.entries[1] = Some(7);
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 100,
            ..Default::default()
        });
    p.runtime.damage.clock = || 0;
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 22273、22274 分别带六、七个字节。枪弹没有附加区，三者均保留发送身份。
fn receive<const N: usize>(
    replica: &mut PlayerCharacter,
    body: &[u8],
    seat: u8,
    now: i32,
    ids: &mut BTreeMap<[u16; 2], u16>,
) -> Result<()> {
    let p = StationaryObjectPacket::<N>::decode_body(body)?;
    assert_eq!(p.identity[0], passive_network(seat));
    assert!(ids.insert(p.identity, p.index).is_none());
    assert!(!replica.receive_skill_object(p.clone(), 1 - seat, now)?);
    assert!(replica.receive_skill_object(p.clone(), seat, now)?);
    assert!(!replica.receive_skill_object(p, seat, now)?);
    Ok(())
}

/// 完整跑过一次 100 起手，按 X 或 7 产生实际对象。另一席只接收 05、15、13。
#[test]
fn at_ranger_twin_party_hits() -> Result<()> {
    let (a, maps) = antberr_archive();
    for (seat, source, other) in [(0, 11, 22), (1, 22, 11)] {
        for hawk in [false, true] {
            let (room, mut from, mut to, [x, y, _]) = rooms(a, maps, source, other)?;
            let owner = [0x111, source];
            let right = seat == 0;
            let at = [x + if right { -60 } else { 60 }, y, 0];
            let mut caster = actor(a, owner, at, false, right)?;
            let mut replica = actor(a, owner, at, true, right)?;
            // 只改成员席这轮测试的两份 SKL，观察 22274 初击后的真实追击次数是否随 S10 减少。
            if hawk && seat == 1 {
                for player in [&mut caster, &mut replica] {
                    player
                        .runtime
                        .skills
                        .skills
                        .get_mut(&100)
                        .unwrap()
                        .data
                        .static_data[10] = 3;
                }
            }
            let mut observer =
                PlayerCharacter::load_job(a, 2, [(x - 180) as f32, y as f32, 0.], 0, 0, 60, 0)?;
            observer.runtime.network_identity = Some([0x111, other]);
            let count = caster.runtime.skills.skills[&100]
                .static_data(10, Some(&mut caster.skill_environment.modifier))
                as usize;
            let mut launched = false;
            let mut ids = BTreeMap::new();
            let mut hits = BTreeMap::<([u16; 2], u16), usize>::new();
            let mut trace = false;
            for now in (1..4500).step_by(10) {
                let trigger = !launched
                    && caster.runtime.action.state == CharacterState::Standing
                    && caster.runtime.common_skills.active(100);
                let mut input = BindingInputContext::default();
                let b = &mut caster.skill_environment.bindings;
                input.primary.set_key(b.shortcuts[0], now == 1);
                input.primary.set_key(b.shortcuts[1], trigger && hawk);
                input
                    .primary
                    .set_key(b.keys[&(LogicalKey::Attack as i32)].key, trigger && !hawk);
                let held = b.sample(&mut input, &mut caster.runtime, true);
                caster.update(now, &held, Some(&room.collision))?;
                replica.update(now, &Default::default(), Some(&room.collision))?;
                let mut wire = Vec::new();
                caster.apply_notifications(Some(&mut wire))?;
                if trigger {
                    launched = true;
                    assert_eq!(
                        caster.runtime.action.state.job::<GunnerState>(),
                        Some(if hawk {
                            GunnerState::TwinHawk
                        } else {
                            GunnerState::TwinGun
                        })
                    );
                }
                caster.objects.publish_creations(seat, &mut wire)?;
                wire.append(&mut caster.objects.take_messages());
                for msg in wire.drain(..) {
                    if msg.opcode == CREATE_PASSIVE_OBJECT {
                        if !hawk {
                            receive::<0>(&mut replica, &msg.body, seat, now, &mut ids)?
                        } else if ids.is_empty() {
                            receive::<6>(&mut replica, &msg.body, seat, now, &mut ids)?
                        } else {
                            receive::<7>(&mut replica, &msg.body, seat, now, &mut ids)?
                        }
                    } else if let Some(packet) =
                        ObjectMessage::decode(&msg, [0; 2], owner, |_| None)?
                    {
                        if msg.opcode == SET_STATE && ids.get(&packet.identity()) == Some(&22274) {
                            trace = true;
                        }
                        assert!(replica.receive_object(
                            packet,
                            seat,
                            &room.collision,
                            &mut None
                        )?);
                    }
                }
                if ids.is_empty() {
                    continue;
                }
                // 两个受体都在前方浮空。每次只固定测试受体的坐标，不写入接触框、命中表或反应动作。
                for battle in [&mut from, &mut to] {
                    for (i, m) in battle.monsters.iter_mut().enumerate() {
                        m.position = [
                            (x + if right { 1 } else { -1 } * i as i32 * 12) as f32,
                            y as f32,
                            72.,
                        ];
                    }
                }
                caster.runtime.attributes.stuck_on_attack = -1000.;
                from.update(&mut caster, &room.collision, now, &[&observer])?;
                from.collect_peer(owner, [0; 2], now, &mut wire)?;
                for p in transfer_hits(&mut to, &mut replica, &mut wire)? {
                    let index = ids[&p.attacker];
                    *hits.entry((p.target, index)).or_default() += 1;
                }
                if caster.objects.instances.is_empty() {
                    break;
                }
            }
            assert!(launched);
            assert_eq!(ids.len(), if hawk { 2 } else { 1 });
            assert_eq!(trace, hawk);
            let mut expected = Vec::new();
            for m in &from.monsters {
                let target = m.identity();
                if hawk {
                    assert_eq!(
                        hits.get(&(target, 22273)),
                        Some(&1),
                        "seat {seat}: {hits:?}"
                    );
                    assert_eq!(
                        hits.get(&(target, 22274)),
                        Some(&(count - 1)),
                        "seat {seat}: {hits:?}"
                    );
                    expected.push(count);
                } else {
                    assert_eq!(
                        hits.get(&(target, 22275)),
                        Some(&1),
                        "seat {seat}: {hits:?}"
                    );
                    expected.push(1);
                }
            }
            check_hp(&mut from, &mut to, source, &expected);
        }
    }
    Ok(())
}
