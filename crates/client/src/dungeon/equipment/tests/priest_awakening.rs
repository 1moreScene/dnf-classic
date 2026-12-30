//! 84 和 86 用两个洛兰实例和本机回环 UDP 收发，真实角色资料经通用装备、队友、光环和状态路径生效。
use super::priest_common::{priest, udp};
use super::*;
use crate::touch_pad::Support;
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, SET_STATE, SetStatePacket};

/// 组队中物件只创建一次，观察端收状态更新作用范围，不会向施放者回发本地物件。
#[test]
fn priest_awakening_party_udp() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut a = Assets::open(&root)?;
    for package in [
        "equipment-apc",
        "career",
        "character-effects",
        "common-skill",
        "priest_common",
        "priest_awakening",
        "crusader-attacks",
        "crusader-blessings",
        "gunner-launcher",
        "nen-skill",
        "elementalist",
        "dungeon-monster-objects",
        "job",
        "throw",
        "grappler",
        "character-action",
        "skill-quickslot",
        "personalcast",
    ] {
        a.mount(&format!("{package}-resources.json"))?;
    }
    a.touch_controls = true;
    crate::town::mobile::configure(20, 9);
    let load = |a: &Assets, seat| {
        let (c, mut details) = priest(a, seat, 35300, 84)?;
        if seat == 9 {
            details.skills.push([86, 1]);
        }
        Ok((c, details))
    };
    let (mut source, mut owner) = party_with_loadout(&mut a, 9, 1, load)?;
    let (mut peer, mut other) = party_with_loadout(&mut a, 10, 1, load)?;
    for (room, actor) in [(&mut source, &mut owner), (&mut peer, &mut other)] {
        let [x, y] = room.world.ground_position([420, 340]);
        room.world.follow_world([x, y]);
        for member in [&mut *actor, &mut room.others[0].active] {
            let px = if member.actor_id == 9 { x } else { x - 64 };
            assert!(
                member
                    .player
                    .runtime
                    .teleport(room.world.collision_map(), [px, y, 0])
            );
            member.player.runtime.resources.facing = MovementDirection::Left;
        }
        room.update_auras(actor, &a.pvf, 100)?;
    }
    let mut pad = Support::default();
    pad.frame(&mut owner.player, 110, &mut vec![])?;
    let data: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/priest-awakening.json"
    )))?;
    owner.player.skill_environment.inventory.observe(&Item {
        slot: 73,
        id: data["items"][0].as_i64().unwrap() as _,
        additional: data["items"][1].as_i64().unwrap() as _,
        ..Default::default()
    });
    pad.start(&mut owner.player, 84);
    let (mut created, mut removed) = (0, 0);
    let mut phases = vec![];
    let mut aura_seen = false;
    let mut affected = false;
    for now in (120..24000).step_by(40) {
        let mut out = Vec::new();
        pad.frame(&mut owner.player, now, &mut out)?;
        for member in [
            &mut other,
            &mut peer.others[0].active,
            &mut source.others[0].active,
        ] {
            member.player.update(now, &Default::default(), None)?;
            member.player.apply_local_notifications()?;
        }
        owner.player.objects.publish_creations(0, &mut out)?;
        out.extend(owner.player.objects.take_messages());
        owner.player.objects.publish_removals(&mut out)?;
        if !out.is_empty() {
            for msg in udp(out)? {
                let op = msg.opcode;
                match op {
                    CREATE_PASSIVE_OBJECT => created += 1,
                    DESTROY_OBJECT => removed += 1,
                    SET_STATE => {
                        let p = SetStatePacket::decode_body(&msg.body)?;
                        if p.network_id != 0x111 {
                            phases.push(p.state);
                        }
                    }
                    _ => {}
                }
                assert!(peer.receive(9, msg, &mut other, &a.pvf)?, "{now} {op}");
            }
        }
        source.update_auras(&mut owner, &a.pvf, now)?;
        peer.update_auras(&mut other, &a.pvf, now)?;
        let id = other.player.runtime.network_identity;
        let rows = |room: &DungeonScene| {
            room.combat
                .battle
                .aura_status_changes(id, now)
                .map(|(c, _)| (c.kind, c.percent, c.value))
                .collect::<Vec<_>>()
        };
        let actual = rows(&peer);
        assert_eq!(rows(&source), actual, "{now}");
        if actual.len() == 4 {
            aura_seen = true;
        }
        if actual.len() == 10 && other.player.awakening_visuals(false).count() == 5 {
            assert_eq!(other.player.awakening_visuals(true).count(), 2);
            assert_eq!(
                other.player.runtime.attributes.primary_stats()?,
                source.others[0]
                    .active
                    .player
                    .runtime
                    .attributes
                    .primary_stats()?
            );
            affected = true;
        }
        if removed == 1 {
            assert_eq!(actual.len(), 4);
            break;
        }
    }
    assert!(aura_seen && affected);
    assert_eq!((created, removed), (1, 1));
    assert_eq!(phases, [3, 4, 5, 6]);
    Ok(())
}
