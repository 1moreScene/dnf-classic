//! 两个决斗场副本交换原 05、15、13、17，不能由目标席再执行多重爆头的目标搜索。
use super::*;
use dnf_game::{character::movement::MovementDirection, input::BindingInputContext};
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, HIT, HP_DAMAGE, HitPacket, HpDamagePacket, SET_STATE};

/// 多重爆头从本地技能键开始，在原始状态接收器与碰撞入口验证方向、受体、伤害回报和重复通知。
#[test]
fn gunner_ranger_multi_duel() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut roster = [(EMPTY, OPEN); 8];
    roster[0] = (21, 2);
    roster[1] = (11, 1);
    for dx in [100_i32, -100] {
        // 右向为单目标。左向同场两个敌人和一名更近的队友，改动 72 的 L1 强制抽中第二个敌人。
        let multi = dx < 0;
        if multi {
            roster[2] = (22, 2);
            roster[3] = (12, 1);
        }
        let ranger = Some((11, 2, 1, vec![[72, 2]]));
        let (mut host, mut actor, _) =
            setup_players(&mut assets, roster, &maps, 50025, 11, ranger.clone())?;
        let (mut peer, mut victim, _) =
            setup_players(&mut assets, roster, &maps, 50025, 21, ranger)?;
        for (room, local) in [(&mut host, &mut actor), (&mut peer, &mut victim)] {
            room.pvp.as_mut().unwrap().opening.age = START_MS;
            for person in std::iter::once(local).chain(room.others.iter_mut().map(|m| &mut m.active)) {
                let r = &mut person.player.runtime;
                if person.actor_id == 11 {
                    let s = r.skills.skills.get_mut(&72).context("missing PVP multi shot")?;
                    s.data.level_info[1][s.level as usize - 1] = if multi { 100 } else { 0 };
                }
                // 与 DungeonScene 每帧安装原生目标前相同。角色明细没有当局阵营，两边都缺时会被视为同队。
                let battle = room.pvp.as_ref().unwrap();
                r.pvp_group = battle.hittable(person.actor_id, 41000)
                    .then(|| battle.team(person.actor_id)).transpose()?;
                r.regeneration_scene.pvp_elapsed_ms = Some(41000);
                r.set_pvp_standing_protection(false);
                r.damage.clock = || 0;
                r.resources.facing = if (person.actor_id == 11) == (dx > 0) {
                    MovementDirection::Right
                } else {
                    MovementDirection::Left
                };
                let x = 427 + match person.actor_id {
                    11 => 0,
                    12 => dx / 2,
                    21 => dx,
                    22 => dx + dx.signum() * 30,
                    _ => unreachable!(),
                };
                for (axis, v) in r.physics.axes.iter_mut().zip([x as f32, 300., 0.]) {
                    axis.position = v;
                    axis.velocity = 0.;
                }
                person.player.update(41000, &Default::default(), None)?;
            }
            room.outgoing.clear();
        }
        let target = victim.player.runtime.network_identity.unwrap();
        let hp = victim.player.runtime.hp.value;
        let entries = &mut actor.player.runtime.skill_input.entries;
        let pos = entries.iter().position(|v| *v == Some(72)).context("missing 72 shortcut")?;
        entries.swap(0, pos);
        let mut hits = std::collections::BTreeSet::new();
        let mut late = Vec::new();
        actor
            .player
            .skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 1,
                ..Default::default()
            });
        let mut device = BindingInputContext::default();
        let mut observed = Vec::new();
        let mut order = std::collections::VecDeque::new();
        for now in (41010..44000).step_by(10) {
            for (room, local) in [(&mut host, &mut actor), (&mut peer, &mut victim)] {
                let mut players = std::iter::once(&mut local.player)
                    .chain(room.others.iter_mut().map(|m| &mut m.active.player))
                    .collect::<Vec<_>>();
                room.combat.battle.install_player_native_targets(&mut players)?;
            }
            let b = &mut actor.player.skill_environment.bindings;
            device.primary.set_key(b.shortcuts[0], now == 41010);
            let keys = b.sample(&mut device, &mut actor.player.runtime, true);
            actor.player.update(now, &keys, None)?;
            for player in std::iter::once(&mut victim.player)
                .chain(host.others.iter_mut().chain(&mut peer.others).map(|m| &mut m.active.player)) {
                player.update(now, &Default::default(), None)?;
            }
            let mut wire = vec![];
            actor.player.apply_notifications(Some(&mut wire))?;
            actor.player.objects.publish_creations(1, &mut wire)?;
            for o in &mut actor.player.objects.instances {
                if let Some(a) = &mut o.attack {
                    a.stuck = -1000.;
                }
            }
            if wire.iter().any(|m| m.opcode == CREATE_PASSIVE_OBJECT) {
                order.extend(actor.player.objects.instances.iter()
                    .flat_map(|o| o.native_contact_targets()));
                assert_eq!(order.len(), 1 + usize::from(multi), "7079C0 t={now} dx={dx}");
            }
            host.pvp_collisions(&mut actor, &assets.pvf)?;
            wire.append(&mut host.outgoing);
            actor.player.objects.publish_removals(&mut wire)?;
            for msg in wire {
                let opcode = msg.opcode;
                if !matches!(
                    opcode,
                    SET_STATE | CREATE_PASSIVE_OBJECT | HIT | DESTROY_OBJECT
                ) {
                    continue;
                }
                if opcode != SET_STATE {
                    observed.push(opcode);
                }
                if opcode == HIT {
                    late.push(msg.clone());
                    let packet = HitPacket::decode_body(&msg.body)?;
                    assert_eq!(order.pop_front(), Some(dnf_game::action::Key::Character(packet.target)));
                    let second = packet.target != target;
                    if second {
                        assert!(multi);
                        assert!(peer.others.iter().any(|m| m.active.actor_id == 22
                            && m.active.player.runtime.network_identity == Some(packet.target)));
                    }
                    assert!(hits.insert(packet.target));
                    assert!(!packet.stuck);
                    assert_eq!(
                        f32::from_bits(packet.contact_x_bits),
                        (427 + dx + dx.signum() * if second { 45 } else { 15 }) as f32
                    );
                    assert!(peer.receive(11, msg.clone(), &mut victim, &assets.pvf)?);
                    if !second {
                        assert!(victim.player.runtime.hp.value < hp);
                    }
                    let value = victim.player.runtime.hp.value;
                    assert!(!peer.receive(11, msg, &mut victim, &assets.pvf)?);
                    assert_eq!(victim.player.runtime.hp.value, value);
                } else {
                    assert!(
                        peer.receive(11, msg, &mut victim, &assets.pvf)?,
                        "{opcode:X} {now}"
                    );
                    if opcode == CREATE_PASSIVE_OBJECT || opcode == DESTROY_OBJECT {
                        // 实际执行目标席的普通碰撞。已知的 4FAF50 调用不能再被本机的 ANI 判交一次。
                        peer.pvp_collisions(&mut victim, &assets.pvf)?;
                        assert!(!peer.outgoing.iter().any(|msg| msg.opcode == HIT));
                    }
                }
            }
            if observed.contains(&HIT) {
                break;
            }
        }
        // 注销后再收到同一条 13，9446C7 应在查找来源时返回。旁观的 22 不能代替本机 21 发 14。
        let after = victim.player.runtime.hp.value;
        for msg in late {
            assert!(!peer.receive(11, msg, &mut victim, &assets.pvf)?);
        }
        assert_eq!(victim.player.runtime.hp.value, after);
        let reported = peer.outgoing.iter().filter(|msg| msg.opcode == HP_DAMAGE)
            .map(|msg| HpDamagePacket::decode_body(&msg.body)).collect::<Result<Vec<_>>>()?;
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0].target, target);
        assert_eq!(reported[0].hp, after);
        assert!(order.is_empty());
        assert_eq!(hits.len(), 1 + usize::from(multi));
        if multi {
            assert_eq!(observed, [CREATE_PASSIVE_OBJECT, HIT, HIT, DESTROY_OBJECT]);
        } else {
            assert_eq!(observed, [CREATE_PASSIVE_OBJECT, HIT, DESTROY_OBJECT]);
        }
        assert!(!peer.outgoing.iter().any(|msg| msg.opcode == HIT));
    }
    Ok(())
}
