//! 实际武器和双席洛兰场景，触控命令经本机 UDP 传输后在对方的副本创建一次物件。
use super::priest_common::{priest, udp};
use super::*;
use crate::touch_pad::Support;
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, SET_STATE, SetStatePacket};

/// 本地输入、角色通知、创建、物件阶段、回收全程经过 DungeonScene 的正式收包入口。
#[test]
fn priest_crusader_attack_udp() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut a = Assets::open(&root)?;
    for pack in [
        "equipment-apc",
        "career",
        "character-effects",
        "priest_common",
        "job",
        "throw",
        "dungeon-monster-objects",
        "grappler",
        "common-skill",
        "character-action",
        "skill-quickslot",
        "personalcast",
        "crusader-attacks",
        "crusader-blessings",
        "priest-protection",
        "recovery",
    ] {
        a.mount(&format!("{pack}-resources.json"))?;
    }
    a.touch_controls = true;
    crate::town::mobile::configure(20, 9);
    for (id, item, index) in [
        (27, 35001, 24004),
        (28, 35300, 24005),
        (43, 0, 0),
        (73, 35600, 24022),
        (74, 35900, 24023),
        (81, 36200, 24026),
    ] {
        let load = |a: &Assets, seat| priest(a, seat, item, id);
        let (mut source, mut owner) = party_with_loadout(&mut a, 9, 1, load)?;
        let (mut peer, mut other) = party_with_loadout(&mut a, 10, 1, load)?;
        for (scene, local) in [(&mut source, &mut owner), (&mut peer, &mut other)] {
            let [x, y] = scene.world.ground_position([420, 340]);
            scene.world.follow_world([x, y]);
            for p in [&mut *local, &mut scene.others[0].active] {
                let dx = if p.actor_id == 9 { 0 } else { 64 };
                assert!(
                    p.player
                        .runtime
                        .teleport(scene.world.collision_map(), [x + dx, y, 0])
                );
                p.player.runtime.resources.facing = if id % 2 == 0 {
                    MovementDirection::Left
                } else {
                    MovementDirection::Right
                };
            }
            scene.update_auras(local, &a.pvf, 100)?;
        }
        let mut pad = Support::default();
        let p = &mut owner.player;
        pad.frame(p, 110, &mut vec![])?;
        let skill = &p.runtime.skills.skills[&i32::from(id)];
        for (item, amount) in skill.consume_items(-1, skill.data.maximum_level, None)? {
            p.skill_environment.inventory.observe(&Item {
                slot: 73,
                id: item as _,
                additional: amount as _,
                ..Default::default()
            });
        }
        pad.start(p, id.into());
        let mut created = 0;
        let mut states = vec![];
        for now in (120..16000).step_by(40) {
            let mut out = vec![];
            pad.frame(p, now, &mut out)?;
            for member in [
                &mut other,
                &mut peer.others[0].active,
                &mut source.others[0].active,
            ] {
                member.player.update(now, &Default::default(), None)?;
                member.player.apply_local_notifications()?;
            }
            p.objects.publish_creations(0, &mut out)?;
            out.extend(p.objects.take_messages());
            p.objects.publish_removals(&mut out)?;
            if !out.is_empty() {
                for msg in udp(out)? {
                    let op = msg.opcode;
                    if op == SET_STATE {
                        states.push(SetStatePacket::decode_body(&msg.body)?.state);
                    }
                    // 同一发射人的有效 15h 只允许自己的职业、原 PTL 和本次蓄力的附加区。
                    if op == CREATE_PASSIVE_OBJECT && id == 73 {
                        use dnf_protocol::peer::PassiveObjectPacket;
                        for mutation in 0..4 {
                            let mut bad = msg.clone();
                            let mut packet = PassiveObjectPacket::decode_particle(&msg.body)?;
                            match mutation {
                                0 => packet.motion.rotation[1] ^= 1,
                                1 => packet.owner = other.player.runtime.network_identity.unwrap(),
                                2 => packet.secondary = packet.owner,
                                _ => packet.data[0] ^= 1,
                            }
                            bad.body = packet.encode_particle()?;
                            assert!(
                                !peer.receive(9, bad, &mut other, &a.pvf)?,
                                "invalid 15 variant {mutation}"
                            );
                        }
                    }
                    assert!(
                        peer.receive(9, msg, &mut other, &a.pvf)?,
                        "skill {id} t={now} op={op:#x}, {states:?}"
                    );
                    if op == CREATE_PASSIVE_OBJECT {
                        created += 1;
                        let local = p
                            .objects
                            .instances
                            .iter()
                            .find(|o| o.definition.index == index)
                            .unwrap();
                        let remote = peer.others[0]
                            .active
                            .player
                            .objects
                            .instances
                            .iter()
                            .find(|o| o.definition.index == index)
                            .unwrap();
                        assert_eq!(local.network_identity(), remote.network_identity());
                        assert_eq!(
                            local.attack.as_ref().unwrap().damage,
                            remote.attack.as_ref().unwrap().damage
                        );
                    }
                }
            }
            if !states.is_empty()
                && p.objects.instances.is_empty()
                && p.runtime.action.state == dnf_game::character::state::CharacterState::Standing
                && peer.others[0].active.player.objects.instances.is_empty()
            {
                break;
            }
        }
        assert!(!states.is_empty(), "skill {id}");
        assert_eq!(created, usize::from(index != 0), "skill {id}");
        assert!(
            p.objects.instances.is_empty()
                && peer.others[0].active.player.objects.instances.is_empty(),
            "skill {id}, {states:?}"
        );
        assert!(
            peer.others[0]
                .active
                .player
                .objects
                .take_messages()
                .is_empty()
        );
    }
    Ok(())
}
