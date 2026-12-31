//! 反重力的装置、落地和独立图形在两个决斗场席位分别运行，消息走实际房间入口。
use super::*;
use dnf_game::{
    character::{StateRequest, state::CharacterState},
    jobs::mage::MageState,
};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, HIT, HP_DAMAGE, HitPacket, PassiveObjectHeader,
    SET_STATE,
};

/// 由 11 发装置及身体物件，21 确认受击、申请状态四并发落地冲击波。
#[test]
fn witch_gravity_rooms() -> Result<()> {
    rooms(false)
}

/// 1Ah 由 11 选定目标。收到绑定后仅 21 能发起 13，前后三张挂图和伤害在两边同时存在。
#[test]
fn witch_fluore_rooms() -> Result<()> {
    rooms(true)
}

/// 使用相同的 11 和 21 分别扮演装置控制者与受体控制者，对照两种相反的 13 发起方向。
fn rooms(circle: bool) -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    let mut roster = [(EMPTY, OPEN); 8];
    roster[0] = (21, 2);
    roster[1] = (11, 1);
    for right in [false, true] {
        let mage = Some((
            11,
            3,
            if circle { 0x14 } else { 4 },
            vec![[if circle { 109 } else { 103 }, 1]],
        ));
        let (mut host, mut actor, _) =
            setup_players(&mut assets, roster, &maps, 50025, 11, mage.clone())?;
        let (mut peer, mut target, _) = setup_players(&mut assets, roster, &maps, 50025, 21, mage)?;
        let mut retained = Canvas::desktop()?;
        for (room, local) in [(&mut host, &mut actor), (&mut peer, &mut target)] {
            room.world.follow_world([427, 300]);
            room.pvp.as_mut().unwrap().opening.age = START_MS;
            let remote = &mut room.others[0].active;
            for person in [&mut *local, &mut *remote] {
                let p = &mut person.player;
                // 正式房间在安装选敌快照前写入当帧可受击席的队伍，角色详情本身不含该字段。
                p.runtime.pvp_group = Some(room.pvp.as_ref().unwrap().team(person.actor_id)?);
                p.runtime.set_pvp_standing_protection(false);
                p.runtime.damage.clock = || 0;
                let x = if person.actor_id == 11 {
                    427.
                } else if right {
                    497.
                } else {
                    357.
                };
                for (axis, v) in p.runtime.physics.axes.iter_mut().zip([x, 300., 0.]) {
                    axis.position = v;
                    axis.velocity = 0.;
                }
                p.update(91000, &Default::default(), None)?;
                p.runtime.resources.facing = if (person.actor_id == 11) == right {
                    MovementDirection::Right
                } else {
                    MovementDirection::Left
                };
                if person.actor_id == 11 {
                    p.receive_state(&StateRequest {
                        state: CharacterState::for_job(if circle {
                            MageState::FusionCraft
                        } else {
                            MageState::AntiGravityStarter
                        }),
                        arguments: if circle { vec![0] } else { vec![0, 2] },
                        priority: 1,
                        sent: true,
                    })?;
                }
            }
            room.combat
                .battle
                .install_player_native_targets(&mut [&mut local.player, &mut remote.player])?;
            room.outgoing.clear();
        }
        let mut created = vec![];
        let mut final_notice = false;
        let mut hits = 0;
        let mut airborne = false;
        let hp = target.player.runtime.hp.value;
        let mut binding = None;
        let mut circle_hits = 0;
        let mut rates = std::collections::BTreeSet::new();
        let mut runners = 0;
        let mut particles = dnf_game::particle_scene::ParticleScene::default();
        for now in (91010..=if circle { 98500 } else { 96500 }).step_by(10) {
            for p in [
                &mut actor.player,
                &mut target.player,
                &mut host.others[0].active.player,
                &mut peer.others[0].active.player,
            ] {
                p.update(now, &Default::default(), None)?;
                p.runtime.attributes.stuck_on_attack = -1000.;
            }
            let before = created.len();
            let earlier_hits = circle_hits;
            for caster in [true, false] {
                let (from, local, to, other) = if caster {
                    (&mut host, &mut actor, &mut peer, &mut target)
                } else {
                    (&mut peer, &mut target, &mut host, &mut actor)
                };
                local
                    .player
                    .apply_before_collisions(Some(&mut from.outgoing))?;
                from.collect_objects(local)?;
                if circle && caster {
                    let battle = &mut from.combat.battle;
                    battle.resolve_monster_summons(
                        &assets.pvf,
                        from.world.collision_map(),
                        &mut local.player,
                        &mut particles,
                        now,
                    )?;
                    battle.collect_peer(
                        local.player.runtime.network_identity.unwrap(),
                        from.combat.position,
                        now,
                        &mut from.outgoing,
                    )?;
                }
                from.pvp_collisions(local, &assets.pvf)?;
                local
                    .player
                    .apply_state_notification(Some(&mut from.outgoing))?;
                from.collect_objects(local)?;
                local.player.objects.publish_removals(&mut from.outgoing)?;
                for msg in std::mem::take(&mut from.outgoing) {
                    let opcode = msg.opcode;
                    match opcode {
                        dnf_protocol::peer::SUMMON_MONSTER if circle => {
                            let summoned =
                                dnf_protocol::peer::SummonPacket::decode_body(&msg.body)?;
                            assert_eq!(
                                (summoned.source, summoned.monsters[0].index),
                                ([0x111, 11], 60042)
                            );
                            runners += 1;
                        }
                        CREATE_PASSIVE_OBJECT => {
                            let obj = PassiveObjectHeader::decode(&msg.body)?;
                            assert_eq!(obj.owner, Some([0x111, 11]));
                            if obj.index == 23050 {
                                assert!(final_notice, "反重力必须先发出 1Ah");
                            }
                            created.push((local.actor_id, obj.index));
                        }
                        HIT => {
                            let h = HitPacket::decode_body(&msg.body)?;
                            assert_eq!(h.target, [0x111, 21]);
                            assert!(!h.stuck);
                            if circle && binding == Some(h.attacker) {
                                assert_eq!(local.actor_id, 21);
                                circle_hits += 1;
                            }
                            hits += 1;
                        }
                        dnf_protocol::peer::CHANGE_SKILL_EFFECT
                            if circle && msg.body.len() == 10 =>
                        {
                            let rate =
                                dnf_protocol::peer::SkillEffectPacket::<1>::decode_body(&msg.body)?;
                            assert_eq!((rate.skill, local.actor_id), (0, 11));
                            let source = local
                                .player
                                .objects
                                .instances
                                .iter()
                                .find(|o| o.network_identity() == Some(rate.identity))
                                .unwrap();
                            match source.definition.index {
                                23063 => assert!(runners > 0),
                                23065 => assert!(created.contains(&(11, 23066))),
                                _ => unreachable!(),
                            }
                            rates.insert(source.definition.index);
                        }
                        dnf_protocol::peer::CHANGE_SKILL_EFFECT if circle => {
                            let change =
                                dnf_protocol::peer::SkillTargetPacket::decode_body(&msg.body)?;
                            assert_eq!(change.targets, [[0x111, 21]]);
                            assert_eq!((change.skill, local.actor_id), (0, 11));
                            assert!(binding.replace(change.identity).is_none());
                        }
                        dnf_protocol::peer::CHANGE_SKILL_EFFECT => {
                            let n =
                                dnf_protocol::peer::SkillEffectPacket::<0>::decode_body(&msg.body)?;
                            assert_eq!((n.skill, local.actor_id, final_notice), (0, 11, false));
                            final_notice = true;
                        }
                        SET_STATE | HP_DAMAGE => {}
                        DESTROY_OBJECT => {
                            let id =
                                dnf_protocol::peer::DestroyObjectPacket::decode_body(&msg.body)?.0;
                            let alive =
                                [&other.player, &to.others[0].active.player]
                                    .iter()
                                    .any(|p| {
                                        p.objects
                                            .instances
                                            .iter()
                                            .any(|o| !o.dead && o.network_identity() == Some(id))
                                    });
                            let accepted = to.receive(local.actor_id, msg, other, &assets.pvf)?;
                            assert!(accepted || !alive, "{now} {id:?} {created:?}");
                            continue;
                        }
                        _ => continue,
                    }
                    assert!(
                        to.receive(local.actor_id, msg, other, &assets.pvf)?,
                        "{now} {opcode:x} {created:?}"
                    );
                }
            }
            airborne |= target.player.runtime.position()[2] > 0;
            let second = circle_hits == 2 && earlier_hits == 1;
            if before != created.len() || now % 300 == 0 || second {
                host.impacts.advance(&mut assets, now)?;
                let mut scene = host.scene(&mut assets, &mut font, &actor)?;
                let mut full = Canvas::desktop()?;
                retained.begin_frame();
                scene.render_frame(&mut assets, &mut font, &mut retained)?;
                retained.finish_frame();
                scene.render(&mut assets, &mut font, &mut full)?;
                assert!(full.pixels == retained.pixels, "{now} {right}");
                if (before != created.len() || second)
                    && let Some(dir) = std::env::var_os("DNF_WITCH_RENDER_DIR")
                {
                    let id = if circle { 109 } else { 103 };
                    let side = if right { "Right" } else { "Left" };
                    full.save(
                        &std::path::PathBuf::from(dir)
                            .join(format!("duel-{id}-{side}-{}.png", now - 91000)),
                    )?;
                }
            }
            if circle_hits >= 2 && rates.len() == 2 && created.contains(&(11, 23066)) {
                break;
            }
        }
        assert!(
            (airborne || circle) && target.player.runtime.hp.value < hp,
            "{created:?} {hits}"
        );
        assert!(hits >= 1);
        assert_eq!(
            host.others[0].active.player.runtime.hp.value,
            target.player.runtime.hp.value
        );
        if circle {
            assert!(circle_hits >= 2, "{created:?} {binding:?}");
            assert_eq!(rates, std::collections::BTreeSet::from([23063, 23065]));
            assert!(created.contains(&(11, 23066)));
            for p in [&actor.player, &peer.others[0].active.player] {
                let o = p
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.fluore_circle())
                    .unwrap();
                assert_eq!(o.scene_effects.len(), 2);
                assert!(o.scene_effects.iter().all(|e| e.attached.len() == 2));
            }
            continue;
        }
        for pair in [(11, 23047), (11, 23048), (21, 23049), (11, 23050)] {
            assert_eq!(
                created.iter().filter(|&&entry| entry == pair).count(),
                1,
                "{pair:?} {created:?}"
            );
        }
    }
    Ok(())
}
