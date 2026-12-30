//! 7079C0 的双目标顺序必须由真实地下城战斗更新保留，观察席不能从同一个 PTL 再次查找目标。
use super::{
    at_ranger_dance::{check_hp, rooms},
    *,
};
use crate::{action::Key, character::movement::MovementDirection, input::BindingInputContext};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, HIT, HitPacket, SET_STATE, passive_network,
};

/// 只改本轮多重爆头的 L1，保留 PTL、技能动作、普通子弹 ATK 和原有受体高度。
fn ranger(
    pvf: &Archive,
    owner: [u16; 2],
    job: u8,
    point: [i32; 3],
    right: bool,
    remote: bool,
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(pvf, job, point.map(|v| v as f32), 0, 0, 60, 1)?;
    p.runtime.network_identity = Some(owner);
    p.skill_environment.network_identity = Some(owner);
    p.runtime.controlling = !remote;
    p.skill_environment.controlling = !remote;
    p.objects.install_scene(owner, remote, [].into());
    p.install_skills(pvf, &[[72, 2]])?;
    p.runtime
        .skills
        .skills
        .get_mut(&72)
        .unwrap()
        .data
        .level_info[1][1] = 100;
    let slots = &mut p.runtime.skill_input.entries;
    let at = slots
        .iter()
        .position(|s| *s == Some(72))
        .context("missing multi head shot")?;
    slots.swap(0, at);
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 1,
            ..Default::default()
        });
    p.runtime.damage.clock = || 0;
    p.update(0, &Default::default(), None)?;
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    Ok(p)
}

/// 两只同血量怪物按后登记者优先。交换发射席和怪物控制席，核验 15、13、13、17 及唯一伤害回报。
#[test]
fn gunner_ranger_rapid_multi_party() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    for (job, seat, source, other) in [(2, 0, 11, 22), (2, 1, 22, 11), (5, 1, 22, 11)] {
        let (room, mut from, mut to, [x, y, _]) = rooms(pvf, maps, source, other)?;
        let owner = [0x111, source];
        let right = seat == 0;
        let pos = [x + if right { -40 } else { 40 }, y, 0];
        let mut actor = ranger(pvf, owner, job, pos, right, false)?;
        let mut replica = ranger(pvf, owner, job, pos, right, true)?;
        let mut observer =
            PlayerCharacter::load_job(pvf, 2, [(x - 150) as f32, y as f32, 0.], 0, 0, 60, 0)?;
        observer.runtime.network_identity = Some([0x111, other]);
        observer.update(0, &Default::default(), None)?;
        let mut input = BindingInputContext::default();
        let mut trace = Vec::new();
        for now in (1..3001).step_by(10) {
            from.install_player_native_targets(&mut [&mut actor])?;
            to.install_player_native_targets(&mut [&mut observer, &mut replica])?;
            let b = &mut actor.skill_environment.bindings;
            input.primary.set_key(b.shortcuts[0], now == 1);
            let keys = b.sample(&mut input, &mut actor.runtime, true);
            actor.update(now, &keys, Some(&room.collision))?;
            replica.update(now, &Default::default(), Some(&room.collision))?;
            let mut wire = Vec::new();
            actor.apply_notifications(Some(&mut wire))?;
            actor.objects.publish_creations(seat, &mut wire)?;
            for msg in wire.drain(..) {
                if !matches!(msg.opcode, SET_STATE | CREATE_PASSIVE_OBJECT) {
                    continue;
                }
                let packet = ObjectMessage::decode(&msg, [0; 2], owner, |_| None)?.unwrap();
                assert!(replica.receive_object(packet, seat, &room.collision, &mut None)?);
                if msg.opcode == CREATE_PASSIVE_OBJECT {
                    trace.push(msg.opcode);
                }
            }
            if trace.is_empty() {
                continue;
            }
            assert_eq!(actor.objects.instances.len(), 1);
            assert_eq!(replica.objects.instances.len(), 1);
            let shot = &actor.objects.instances[0];
            let bullet = shot.network_identity().unwrap();
            assert_eq!(bullet[0], passive_network(seat));
            let queue = shot.native_contact_targets().collect::<Vec<_>>();
            let expected = [1usize, 0].map(|i| Key::Monster(from.monsters[i].identity()));
            assert_eq!(queue, expected, "7079C0 job={job} seat={seat}");
            let remote = &replica.objects.instances[0];
            assert_eq!(remote.network_identity(), Some(bullet));
            assert!(remote.native_contact_targets().next().is_none());
            assert!(remote.native_contact_only() && shot.native_contact_only());

            // 客户端先处理队员接触，再推进怪物战斗。移动碰撞收尾不得提前注销指定目标的子弹。
            actor.objects.instances[0].finish_move_collision()?;
            replica.objects.instances[0].finish_move_collision()?;

            // 保留实际命中处理，只排除随机 STUCK。战斗更新负责分派原生接触，测试不手动取走候选。
            actor.runtime.attributes.stuck_on_attack = -1000.;
            // update 已经推进发射帧的物件时钟。观察席在收到 15、尚未收到 13 时走一次正常战斗更新。
            observer.update(now, &Default::default(), Some(&room.collision))?;
            to.update(&mut observer, &room.collision, now, &[&replica])?;
            to.collect_peer([0x111, other], [0; 2], now, &mut wire)?;
            assert!(
                !wire
                    .iter()
                    .any(|m| matches!(m.opcode, HIT | DESTROY_OBJECT))
            );
            wire.clear();
            from.update(&mut actor, &room.collision, now, &[&observer])?;
            from.collect_peer(owner, [0; 2], now, &mut wire)?;
            actor.objects.publish_removals(&mut wire)?;
            let mut sent = Vec::new();
            for msg in wire.drain(..) {
                match msg.opcode {
                    HIT => {
                        let hit = HitPacket::decode_body(&msg.body)?;
                        assert_eq!(hit.attacker, bullet);
                        assert!(!hit.stuck);
                        sent.push(Key::Monster(hit.target));
                        assert!(to.receive_hit(&mut replica, hit.clone())?);
                        assert!(!to.receive_hit(&mut replica, hit)?);
                    }
                    DESTROY_OBJECT => {
                        let packet = ObjectMessage::decode(&msg, [0; 2], owner, |_| None)?.unwrap();
                        assert_eq!(packet.identity(), bullet);
                        assert!(replica.receive_object(
                            packet,
                            seat,
                            &room.collision,
                            &mut None
                        )?);
                    }
                    _ => continue,
                }
                trace.push(msg.opcode);
            }
            assert_eq!(sent, queue, "13h job={job} seat={seat}");
            check_hp(&mut from, &mut to, source, &[1, 1]);

            // 下一帧两席分别推进场景和物件表，普通 ANI 碰撞不能补发同一弹的 13 或再次注销。
            let later = now + 10;
            for p in [&mut actor, &mut replica] {
                p.update(later, &Default::default(), Some(&room.collision))?;
                p.objects.publish_removals(&mut wire)?;
                assert!(p.objects.instances.is_empty());
            }
            from.update(&mut actor, &room.collision, later, &[&observer])?;
            from.collect_peer(owner, [0; 2], later, &mut wire)?;
            to.update(&mut observer, &room.collision, later, &[&replica])?;
            to.collect_peer([0x111, other], [0; 2], later, &mut wire)?;
            assert!(
                !wire
                    .iter()
                    .any(|m| matches!(m.opcode, HIT | DESTROY_OBJECT))
            );
            break;
        }
        assert_eq!(trace, [CREATE_PASSIVE_OBJECT, HIT, HIT, DESTROY_OBJECT]);
    }
    Ok(())
}
