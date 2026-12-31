//! 男枪炮发射与退场经过 DungeonScene 的正式分派，真实受体及 13 在 game 的双席场景另验。
use super::*;
use dnf_protocol::peer::StationaryObjectPacket;

/// 两个方向各交换发送席。被动对象原样重放一次，不能创建第二个观察端物件或回送通知。
#[test]
fn gunner_launcher_heavy_party() -> Result<()> {
    let (mut assets, _) = sources()?;
    for seat in 0..=1 {
        for (skill, expected) in [
            (36, &[22204u16][..]),
            (40, &[22203][..]),
            (73, &[22238, 22239][..]),
        ] {
            let (mut room, mut local, mut actor, sender, id) =
                setup_job(&mut assets, seat, skill, 2)?;
            let p = &mut actor.player;
            let mut keys = BindingInputContext::default();
            let mut wire = vec![];
            let mut indices = vec![];
            let mut notices = 0;
            let mut retired = 0;
            for t in (0..=6000).step_by(20) {
                let map = room.world.collision_map();
                local.player.update(t, &Default::default(), Some(map))?;
                room.others[0]
                    .active
                    .player
                    .update(t, &Default::default(), Some(map))?;
                let b = &mut p.skill_environment.bindings;
                keys.primary.set_key(
                    b.shortcuts[0],
                    t >= 20
                        && t < match skill {
                            36 => 1020,
                            73 => 2020,
                            _ => 40,
                        },
                );
                let held = b.sample(&mut keys, &mut p.runtime, true);
                p.update(t, &held, Some(map))?;
                p.apply_notifications(Some(&mut wire))?;
                p.objects.publish_creations(seat, &mut wire)?;
                wire.extend(p.objects.take_messages());
                p.objects.publish_removals(&mut wire)?;
                for msg in wire.drain(..) {
                    let op = msg.opcode;
                    if op == CREATE_PASSIVE_OBJECT {
                        let h = PassiveObjectHeader::decode(&msg.body)?;
                        assert_eq!(h.owner, Some(id));
                        assert_eq!(h.identity[0], passive_network(seat));
                        if skill == 36 {
                            assert_eq!(h.secondary, id);
                            let p = StationaryObjectPacket::<0>::decode_with_secondary(&msg.body, id)?;
                            // 去掉跟随标识的包不能核销本次发射，随后原包仍应只创建一次。
                            assert!(!room.receive(sender, p.message(), &mut local, &assets.pvf)?);
                        }
                        indices.push(h.index);
                    }
                    let ok = room.receive(sender, msg.clone(), &mut local, &assets.pvf)?;
                    if matches!(
                        op,
                        SET_STATE | CREATE_PASSIVE_OBJECT | DESTROY_OBJECT | CHANGE_SKILL_EFFECT
                    ) {
                        assert!(ok, "seat={seat} skill={skill} t={t} op={op:X} {indices:?}");
                    }
                    if op == CREATE_PASSIVE_OBJECT || op == CHANGE_SKILL_EFFECT && skill == 73 {
                        assert!(!room.receive(sender, msg, &mut local, &assets.pvf)?);
                    }
                    notices += usize::from(op == CHANGE_SKILL_EFFECT);
                    retired += usize::from(op == DESTROY_OBJECT);
                }
                let remote = &mut room.others[0].active.player;
                remote.objects.publish_creations(1 - seat, &mut wire)?;
                wire.extend(remote.objects.take_messages());
                remote.objects.publish_removals(&mut wire)?;
                assert!(wire.is_empty(), "观察端回送 {wire:?}");
                for o in p.objects.instances.iter().filter(|o| !o.dead) {
                    let object = o.network_identity().context("未发布的重火器物件")?;
                    let other = remote
                        .objects
                        .instances
                        .iter()
                        .find(|v| v.network_identity() == Some(object))
                        .context("观察端缺少重火器物件")?;
                    assert_eq!(
                        (o.definition.index, o.motion.right),
                        (other.definition.index, other.motion.right)
                    );
                }
                if retired == expected.len()
                    && p.objects.instances.is_empty()
                    && remote.objects.instances.is_empty()
                {
                    break;
                }
            }
            assert_eq!(indices, expected, "seat={seat} skill={skill}");
            if skill == 73 {
                assert_eq!(notices, 1);
            }
            assert_eq!(retired, indices.len());
            assert!(
                p.objects.instances.is_empty()
                    && room.others[0].active.player.objects.instances.is_empty()
            );
        }
    }
    Ok(())
}
