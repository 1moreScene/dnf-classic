//! 驱魔物理技能的触点、连续转向、武器层与受击帧。同一控制席和收到消息的另一席使用洛兰场景。
use super::*;
use dnf_game::character::state::CharacterState;

/// 实际上划、连按、松开和摇杆转向不能互相吞掉，收招只由控制端确认。
#[test]
fn exorcist_physical_touch_and_peer() -> Result<()> {
    let mut a = exorcist_assets()?;
    let mut font = Font::new(a.font()?)?;
    a.touch_controls = true;
    crate::town::mobile::configure(2400, 1080);
    for (id, item) in [
        (1, 35001),
        (5, 35300),
        (41, 35600),
        (49, 35900),
        (85, 36200),
        (88, 0),
    ] {
        let load = |a: &Assets, seat| -> Result<(Character, CharacterDetails)> {
            let (c, mut d) = exorcist(a, seat, item)?;
            if seat == 9 {
                d.skills = vec![[id as u8, 2], [66, 1]];
            }
            Ok((c, d))
        };
        let mut canvas = Canvas::mobile()?;
        let (mut room, mut owner) = party_with_loadout(&mut a, 9, 1, load)?;
        let (mut peer, mut other) = party_with_loadout(&mut a, 10, 1, load)?;
        let role = load(&a, 9)?.0;
        room.view = ActorView::prepare(&mut a, &mut owner.player, role)?;
        for (scene, local) in [(&mut room, &mut owner), (&mut peer, &mut other)] {
            let [x, y] = scene.world.ground_position([420, 340]);
            scene.world.follow_world([x, y]);
            for c in [&mut *local, &mut scene.others[0].active] {
                assert!(c.player.runtime.teleport(
                    scene.world.collision_map(),
                    [x + if c.actor_id == 9 { 0 } else { 64 }, y, 0]
                ));
                c.player.runtime.resources.facing = MovementDirection::Right;
            }
            scene.update_auras(local, &a.pvf, 100)?;
        }
        let mut touch = Fingers::for_job(id == 85, 4);
        let p = &mut owner.player;
        p.skill_environment.inventory.observe(&Item {
            slot: 73,
            id: 3037,
            additional: 99,
            ..Default::default()
        });
        p.update(110, &Default::default(), None)?;
        p.apply_local_notifications()?;
        if !p.runtime.skill_input.entries.contains(&Some(id)) {
            p.runtime.skill_input.entries[0] = Some(id);
        }
        touch.sync(p, id);
        touch.skill(true, false);
        let mut repeats = 0;
        let mut entered = false;
        let mut pictured = false;
        let mut released = false;
        let mut observed_objects = std::collections::BTreeSet::new();
        let mut turned = false;
        for now in (120..12000).step_by(10) {
            let t = now - 110;
            let p = &mut owner.player;
            if !released && t >= if id == 1 { 1200 } else { 50 } {
                touch.skill(false, false);
                released = true;
            }
            touch.sync(p, id);
            let attack = match (id, t % 160) {
                (5 | 49 | 85, 80) => Some(true),
                (5 | 49 | 85, 120) => Some(false),
                _ => None,
            };
            let stick = match (id, t) {
                (5 | 49, 60) => Some(-60),
                (5 | 49, 1700) => Some(0),
                _ => None,
            };
            let keys = touch.sample(p, stick, attack);
            let held = p
                .skill_environment
                .bindings
                .sample(keys, &mut p.runtime, true);
            p.runtime
                .set_stick(touch.stick.filter(|_| !held.is_empty()));
            p.update(now, &held, None)?;
            let mut out = vec![];
            p.apply_notifications(Some(&mut out))?;
            p.objects.advance(now, p.runtime.position(), true)?;
            p.objects.publish_creations(0, &mut out)?;
            let remote = &mut peer.others[0].active.player;
            remote.update(now, &Default::default(), None)?;
            remote.apply_local_notifications()?;
            remote
                .objects
                .advance(now, remote.runtime.position(), true)?;
            let mut event = false;
            for msg in if out.is_empty() {
                out
            } else {
                priest_common::udp(out)?
            } {
                let opcode = msg.opcode;
                if opcode == 0x1a {
                    repeats += 1;
                }
                event |= opcode == 0x1a || opcode == CREATE_PASSIVE_OBJECT;
                assert!(
                    peer.receive(9, msg, &mut other, &a.pvf)?,
                    "skill {id} t {t} opcode {opcode:x}"
                );
            }
            let q = &peer.others[0].active.player;
            if p.runtime.action.state != CharacterState::Standing {
                entered = true;
            }
            if p.runtime.resources.facing == MovementDirection::Left
                && q.runtime.resources.facing == MovementDirection::Left
            {
                turned = true;
            }
            observed_objects.extend(q.objects.instances.iter().map(|o| o.definition.index));
            let done = entered && p.runtime.action.state == CharacterState::Standing;
            if t == 10 || (!pictured && (event || t >= 200)) || done {
                let label = if t == 10 {
                    "start"
                } else if done {
                    "end"
                } else {
                    pictured = true;
                    "active"
                };
                render(
                    &room,
                    &owner,
                    &mut a,
                    &mut font,
                    &mut canvas,
                    &format!("physical-{id}-{label}"),
                )?;
            }
            if done {
                break;
            }
        }
        assert!(entered, "{id}");
        assert_eq!(
            owner.player.runtime.action.state,
            CharacterState::Standing,
            "{id}"
        );
        assert_eq!(
            peer.others[0].active.player.runtime.action.state,
            CharacterState::Standing,
            "peer {id}"
        );
        if matches!(id, 1 | 5 | 49) {
            assert!(repeats > 0, "missing 1A {id}");
        }
        if id == 49 {
            assert!(turned && observed_objects.contains(&24015));
        }
        if id == 1 {
            assert!(observed_objects.contains(&24017) && observed_objects.contains(&24018));
        }
    }
    Ok(())
}
