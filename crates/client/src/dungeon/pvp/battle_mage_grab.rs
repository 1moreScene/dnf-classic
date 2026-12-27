//! 双席分别控制攻击者和被攻击者，双方均走正式决斗场房间、武器层、抓取、物件和受击代码。
use super::*;
use dnf_game::character::{movement::MovementDirection, state::CharacterState};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, HIT, HitPacket, SET_STATE, SetStatePacket,
};

/// 初始姿势固定在地图上同一条轴，技能 69 等待开场冷却后才发起实际快捷键输入。
#[test]
fn battle_mage_duel_grab() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut roster = [(EMPTY, OPEN); 8];
    roster[0] = (21, 2);
    roster[1] = (11, 1);
    let mut font = Font::new(assets.font()?)?;
    for (skill, dir) in [(65, 1), (65, -1), (69, 1), (69, -1)] {
        let mut retained = Canvas::desktop()?;
        let mage = Some((11, 3, 3, vec![[skill, 1]]));
        let weapon = Some(dnf_protocol::player::EquippedItem {
            slot: 9,
            id: 33023,
            durability: 10,
            attribute: 0,
            look: 0,
            additional: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        });
        let (mut host, mut actor, _) = equipped_players(
            &mut assets,
            roster,
            &maps,
            50025,
            11,
            mage.clone(),
            weapon.clone(),
        )?;
        let (mut peer, mut victim, _) =
            equipped_players(&mut assets, roster, &maps, 50025, 21, mage, weapon)?;
        for (room, local) in [(&mut host, &mut actor), (&mut peer, &mut victim)] {
            room.pvp.as_mut().unwrap().opening.age = START_MS;
            room.world.follow_world([427, 300]);
            let remote = &mut room.others[0].active;
            for person in [&mut *local, &mut *remote] {
                let r = &mut person.player.runtime;
                r.set_pvp_standing_protection(false);
                r.damage.clock = || 0;
                r.resources.facing = if (person.actor_id == 11) == (dir == 1) {
                    MovementDirection::Right
                } else {
                    MovementDirection::Left
                };
                let x = (427 - dir * if person.actor_id == 11 { 148 } else { 48 }) as f32;
                for (axis, v) in r.physics.axes.iter_mut().zip([x, 300., 0.]) {
                    axis.position = v;
                    axis.velocity = 0.;
                }
                person.player.update(41000, &Default::default(), None)?;
            }
            room.combat
                .battle
                .install_player_native_targets(&mut [&mut local.player, &mut remote.player])?;
            room.outgoing.clear();
        }
        actor.player.runtime.skill_input.entries[0] = Some(i32::from(skill));
        actor
            .player
            .skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 40,
                ..Default::default()
            });
        let mut device = dnf_game::input::BindingInputContext::default();
        let original = victim.player.runtime.hp.value;
        let mut hits = vec![];
        let mut created = 0;
        let mut held = false;
        let mut states = vec![];
        for now in (41010..=46100).step_by(10) {
            // 与 equipment.rs 每轮相同，推进动作前刷新各自活动表。夹持中受体横坐标随动作改变。
            for (room, local) in [(&mut host, &mut actor), (&mut peer, &mut victim)] {
                room.combat.battle.install_player_native_targets(&mut [
                    &mut local.player,
                    &mut room.others[0].active.player,
                ])?;
            }
            let before = created;
            device.primary.set_key(
                actor.player.skill_environment.bindings.shortcuts[0],
                now == 41010,
            );
            let keys = actor.player.skill_environment.bindings.sample(
                &mut device,
                &mut actor.player.runtime,
                true,
            );
            actor.player.update(now, &keys, None)?;
            host.others[0]
                .active
                .player
                .update(now, &Default::default(), None)?;
            victim.player.update(now, &Default::default(), None)?;
            peer.others[0]
                .active
                .player
                .update(now, &Default::default(), None)?;
            {
                let (from, local, to, other, seat) =
                    (&mut host, &mut actor, &mut peer, &mut victim, 1u8);
                let mut wire = vec![];
                local.player.apply_notifications(Some(&mut wire))?;
                local.player.objects.publish_creations(seat, &mut wire)?;
                for p in [
                    &mut local.player,
                    &mut from.others[0].active.player,
                    &mut other.player,
                    &mut to.others[0].active.player,
                ] {
                    p.runtime.attributes.stuck_on_attack = -1000.;
                    p.objects.advance(now, p.runtime.position(), true)?;
                }
                from.pvp_collisions(local, &assets.pvf)?;
                wire.append(&mut from.outgoing);
                local.player.objects.publish_removals(&mut wire)?;
                for msg in wire {
                    match msg.opcode {
                        SET_STATE => {
                            let p = SetStatePacket::decode_body(&msg.body)?;
                            states.push((p.state, p.arguments));
                        }
                        HIT => {
                            hits.push((11, HitPacket::decode_body(&msg.body)?.attacker));
                        }
                        CREATE_PASSIVE_OBJECT => {
                            created += 1;
                            if skill == 69 {
                                let layers = &local.player.effects.animations;
                                for suffix in ["/spearchaser1.ani", "/spearchaser2.ani"] {
                                    let layer = layers
                                        .iter()
                                        .find(|e| e.path.ends_with(suffix))
                                        .context("缺少枪身")?;
                                    assert!(
                                        layer.attached && layer.animation.current_frame().is_some(),
                                        "{suffix} {now}"
                                    );
                                }
                                let packet =
                                    dnf_protocol::peer::StationaryObjectPacket::<2>::decode_body(
                                        &msg.body,
                                    )?;
                                let at = from.others[0].active.player.runtime.position();
                                let dx = i32::from(packet.position[0]) - at[0];
                                if packet.index == 23032 {
                                    assert_eq!(dx, 0, "终爆应在当前目标处 {at:?}");
                                } else {
                                    assert!((-30..30).contains(&dx), "{dx} {at:?}");
                                }
                            }
                        }
                        DESTROY_OBJECT => {
                            // 两席同刻的动画可以先于 17 自行结束，9459A1 只接受本次仍存活的同身份对象。
                            let uid =
                                dnf_protocol::peer::DestroyObjectPacket::decode_body(&msg.body)?.0;
                            let alive = to.others[0]
                                .active
                                .player
                                .objects
                                .instances
                                .iter()
                                .any(|o| !o.dead && o.network_identity() == Some(uid));
                            assert_eq!(to.receive(11, msg.clone(), other, &assets.pvf)?, alive);
                            assert!(!to.receive(11, msg, other, &assets.pvf)?);
                            continue;
                        }
                        _ => continue,
                    }
                    let op = msg.opcode;
                    assert!(
                        to.receive(11, msg, other, &assets.pvf)?,
                        "拒收施放端 {op:X} {skill} {now} {states:?}"
                    );
                }
            }
            let mut wire = vec![];
            victim.player.apply_notifications(Some(&mut wire))?;
            peer.pvp_collisions(&mut victim, &assets.pvf)?;
            held |= victim.player.runtime.action.state == CharacterState::Down;
            wire.append(&mut peer.outgoing);
            for msg in wire {
                match msg.opcode {
                    SET_STATE => {}
                    HIT => hits.push((21, HitPacket::decode_body(&msg.body)?.attacker)),
                    _ => continue,
                }
                let op = msg.opcode;
                assert!(
                    host.receive(21, msg, &mut actor, &assets.pvf)?,
                    "拒收受击端 {op:X} {skill} {now} {states:?} {hits:?}"
                );
            }
            if now == 41010 || now == 46100 || now <= 43400 && now % 200 == 0 || created != before {
                host.impacts.advance(&mut assets, now)?;
                crate::dungeon::skill_render_test::battle_mage::frame(
                    &host,
                    &actor,
                    &mut assets,
                    &mut font,
                    &mut retained,
                    &format!("{skill}-hit"),
                )?;
            }
        }
        assert!(held, "未抓取 {skill} {states:?} {hits:?}");
        assert_ne!(victim.player.runtime.action.state, CharacterState::Down);
        assert_eq!(actor.player.runtime.action.state, CharacterState::Standing);
        assert!(
            victim.player.runtime.hp.value < original,
            "{skill} {states:?} {hits:?}"
        );
        assert_eq!(created, if skill == 65 { 1 } else { 8 });
        assert!(actor.player.objects.instances.is_empty());
        assert!(peer.others[0].active.player.objects.instances.is_empty());
        assert_eq!(
            hits.first(),
            Some(&(21, actor.player.runtime.network_identity.unwrap()))
        );
        if skill == 65 {
            assert_eq!(hits.len(), 2);
            assert_eq!(
                hits[1],
                (11, actor.player.runtime.network_identity.unwrap())
            );
        } else {
            assert!(hits.len() > 1);
        }
    }
    Ok(())
}
