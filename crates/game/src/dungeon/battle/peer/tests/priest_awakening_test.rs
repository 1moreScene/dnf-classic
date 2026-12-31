//! 24029 对实际地图怪物的两席测试，原物件创建、动作、命中、生命报告都通过可靠传输队列。
use super::*;
use crate::character::{StateRequest, equipment_effects::AuraActor, movement::MovementDirection};

/// 施放者控制物件，怪物由另一席控制。判交和受击分别只生成一份通知，八条光线无独立伤害。
#[test]
fn priest_awakening_battle() -> Result<()> {
    let (a, maps) = antberr_archive();
    let (room, mut local, party) = placement_with_maps(a, maps, 3, 0, 60)?;
    let mut other = Battle::load(a, maps, &room, false, 0)?;
    local.install_control(11, Some(party.clone()), 0);
    other.install_control(22, Some(party), 0);
    local.begin_application_dispatch();
    for b in [&mut local, &mut other] {
        let mob = &mut b.monsters[0];
        mob.set_master(Some(22), 0);
        mob.next_think = i32::MAX;
        mob.animation.advance(0)?;
    }
    let target = local.monsters[0].identity();
    let [x, y, _] = local.monsters[0].position();
    let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/priest.sd")?)?;
    let dx = sd.int("apcl x offset")?;
    let owner = [0x111, 11];
    let start = [x - dx, y, 0];
    let make = |control: bool| -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(a, 4, start.map(|v| v as f32), 0, 0, 60, 1)?;
        p.runtime.network_identity = Some(owner);
        p.objects.install_scene(owner, !control, [].into());
        p.runtime.controlling = control;
        p.runtime.physics.locally_controlled = control;
        p.install_skills(a, &[[84, 1], [86, 1]])?;
        p.runtime.resources.facing = MovementDirection::Right;
        p.runtime.damage.clock = || 0;
        p.runtime.attributes.stuck_on_attack = -1000.;
        p.update(0, &Default::default(), None)?;
        for phase in [0, 1] {
            p.receive_state(&StateRequest {
                state: CharacterState::for_job(crate::jobs::priest::PriestState::Apocalypse),
                arguments: vec![phase],
                priority: 1,
                sent: true,
            })?;
        }
        Ok(p)
    };
    let mut p = make(true)?;
    let mut q = make(false)?;
    let mut friend = actor(a, 22, [x, y, 0])?;
    let actors = [
        AuraActor {
            identity: owner,
            position: start,
            team: 0,
            excluded: false,
        },
        AuraActor {
            identity: [0x111, 22],
            position: [x, y, 0],
            team: 0,
            excluded: false,
        },
    ];
    let mut phases = Vec::new();
    let mut hits = Vec::new();
    for now in (0..23000).step_by(20) {
        if now != 0 {
            p.update(now, &Default::default(), None)?;
            q.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
        }
        let mut out = Vec::new();
        p.objects.publish_creations(0, &mut out)?;
        out.extend(p.objects.take_messages());
        p.objects.publish_removals(&mut out)?;
        if !out.is_empty() {
            for msg in transfer(0, out)? {
                match msg.opcode {
                    CREATE_PASSIVE_OBJECT => {
                        let packet = StationaryObjectPacket::<26>::decode_body(&msg.body)?;
                        assert_eq!(packet.position.map(i32::from), [x, y, 0]);
                        assert!(q.receive_skill_object(packet, 0, now)?);
                    }
                    SET_STATE => q
                        .objects
                        .receive_object_state(&SetStatePacket::decode_body(&msg.body)?, now)?,
                    DESTROY_OBJECT => {
                        q.objects
                            .receive_destroy(DestroyObjectPacket::decode_body(&msg.body)?.0)?;
                    }
                    id => anyhow::bail!("unexpected object message {id}"),
                }
            }
        }
        let Some(o) = p.objects.instances.first().filter(|o| !o.dead) else {
            break;
        };
        let phase = o.received_state.unwrap();
        if phases.last() == Some(&phase) {
            continue;
        }
        phases.push(phase);
        assert_eq!(q.objects.instances[0].received_state, Some(phase));
        if phase == 3 || phase == 4 {
            let rows = other.object_aura_changes(now, &actors, [&mut q, &mut friend].into_iter());
            let active = usize::from(phase == 3);
            let display = other
                .aura_status_changes(Some([0x111, 22]), now)
                .map(|(c, _)| (c.kind, c.percent, c.value))
                .collect::<Vec<_>>();
            let applied = rows
                .iter()
                .filter(|(id, _)| *id == [0x111, 22])
                .map(|(_, c)| (c.kind, c.percent, c.value))
                .collect::<Vec<_>>();
            assert_eq!(display, applied);
            assert_eq!(
                applied.iter().filter(|(kind, _, _)| *kind == 5).count(),
                active
            );
        }
        if phase < 5 {
            continue;
        }
        let before = local.monsters[0].hp;
        let id = p.objects.instances[0].peer_id.unwrap();
        let _ = local.update(&mut p, &room.collision, now, &[&friend])?;
        let contacts = local.take_submitted_contacts();
        assert_eq!(contacts.len(), 1, "phase={phase}");
        let hit = &contacts[0];
        assert_eq!((hit.packet.attacker, hit.packet.target), (id, target));
        let _ = local.receive_submitted_contact(&mut p, hit, &[&friend], now, &mut Vec::new())?;
        assert_eq!(local.monsters[0].hp, before);
        assert!(local.monsters[0].take_damage_reports().is_empty());
        let send = ObjectMessage::Hit(hit.packet.clone()).message()?;
        let packet = HitPacket::decode_body(&transfer(0, vec![send])?[0].body)?;
        assert!(other.receive_hit(&mut q, packet)?);
        let reports = other.monsters[0].take_damage_reports();
        assert_eq!(reports.len(), 1);
        let reply = transfer(1, vec![reports[0].message()])?;
        let report = HpDamagePacket::decode_body(&reply[0].body)?;
        assert!(report.applied > 0);
        assert!(local.receive_damage(22, report, &room.collision)?);
        assert_eq!(local.monsters[0].hp, other.monsters[0].hp);
        hits.push(phase);
        if phase == 6 {
            break;
        }
    }
    assert_eq!(phases, [2, 3, 4, 5, 6]);
    assert_eq!(hits, [5, 6]);
    Ok(())
}
