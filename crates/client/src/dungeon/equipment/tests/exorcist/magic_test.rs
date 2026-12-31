//! 两份洛兰战斗现场，发送者持有触点，接收者只应用技能和对象通知。
use super::*;
use dnf_game::character::state::CharacterState;

/// 定点物件两端共享所属角色和原脚本，但角色控制席和怪物控制席不同。93 在同一房间先施放脉轮。
#[test]
fn exorcist_magic_party_touch() -> Result<()> {
    magic_touch_cases(
        [
            (38, 24009, 35001, false),
            (93, 24030, 35300, true),
            (100, 24033, 35900, false),
            (101, 24034, 0, true),
        ],
        false,
    )
}

/// 同一设备和装备通过技能环长按，两个席位都应只看到一个剑气物件。
#[test]
fn exorcist_cutting_ring() -> Result<()> {
    for direct in [false, true] {
        magic_touch_cases([(100, 24033, 35900, true)], direct)?;
    }
    Ok(())
}

/// 用实际触点和两套网络角色走完技能启动、物件创建及状态变化。
fn magic_touch_cases<const N: usize>(
    cases: [(i32, u32, u32, bool); N],
    mobile_button: bool,
) -> Result<()> {
    let mut a = exorcist_assets()?;
    let mut font = Font::new(a.font()?)?;
    for (id, index, item, mobile) in cases {
        a.touch_controls = mobile;
        let mut canvas = if mobile {
            crate::town::mobile::configure(2400, 1080);
            Canvas::mobile()?
        } else {
            Canvas::desktop()?
        };
        let load = |a: &Assets, seat| -> Result<(Character, CharacterDetails)> {
            let (c, mut d) = exorcist(a, seat, item)?;
            if seat == 9 {
                d.skills = vec![[id as u8, 1]];
                if id == 93 {
                    d.skills.push([48, 3]);
                }
            }
            Ok((c, d))
        };
        let (mut room, mut owner) = party_with_loadout(&mut a, 9, 1, load)?;
        let (mut peer, mut other) = party_with_loadout(&mut a, 10, 1, load)?;
        let role = load(&a, 9)?.0;
        room.view = ActorView::prepare(&mut a, &mut owner.player, role)?;
        for (scene, local) in [(&mut room, &mut owner), (&mut peer, &mut other)] {
            let [x, y] = scene.world.ground_position([420, 340]);
            scene.world.follow_world([x, y]);
            for c in [&mut *local, &mut scene.others[0].active] {
                // BlueDragonTotemStone.ptl 的零档发射率为零。独立回放明确启用效果档 2。
                c.player.particles.set_effect_rate(2);
                let dx = if c.actor_id == 9 { 0 } else { 64 };
                assert!(
                    c.player
                        .runtime
                        .teleport(scene.world.collision_map(), [x + dx, y, 0])
                );
                if c.actor_id == 9 {
                    c.player.runtime.resources.facing = if mobile {
                        MovementDirection::Left
                    } else {
                        MovementDirection::Right
                    };
                }
            }
            scene.update_auras(local, &a.pvf, 100)?;
        }
        owner.player.skill_environment.inventory.observe(&Item {
            slot: 73,
            id: 3037,
            additional: 99,
            ..Default::default()
        });
        let mut now = 110;
        owner.player.update(now, &Default::default(), None)?;
        owner.player.apply_local_notifications()?;
        let mut seen = std::collections::BTreeSet::new();
        let mut created = 0;
        let mut phase_start = 0;
        let mut sampled_dragon = false;
        let mut particles = 0;
        for key in if id == 93 { vec![48, id] } else { vec![id] } {
            let label = if mobile_button {
                format!("{key}-button")
            } else {
                key.to_string()
            };
            let mut touch = Fingers::for_job(!mobile || mobile_button, 4);
            let mut paused = None;
            if !owner
                .player
                .runtime
                .skill_input
                .entries
                .contains(&Some(key))
            {
                owner.player.runtime.skill_input.entries[0] = Some(key);
            }
            touch.sync(&mut owner.player, key);
            touch.skill(true, false);
            let start = now;
            let mut released = false;
            while now - start < 12000 {
                now += 10;
                let t = now - start;
                let p = &mut owner.player;
                if !released
                    && t >= match key {
                        100 => 1600,
                        38 => 700,
                        _ => 40,
                    }
                {
                    touch.skill(false, false);
                    released = true;
                }
                touch.sync(p, key);
                let stick = if key == 93 && t == 200 {
                    Some(-60)
                } else {
                    None
                };
                let repeat = match (key, t % 200) {
                    (101, 80) => Some(true),
                    (101, 120) => Some(false),
                    _ => None,
                };
                let devices = touch.sample(p, stick, repeat);
                let held = p
                    .skill_environment
                    .bindings
                    .sample(devices, &mut p.runtime, true);
                p.runtime
                    .set_stick(touch.stick.filter(|_| !held.is_empty()));
                let mut out = vec![];
                if key == 100 && t == 10 {
                    let hold = p.skill_hold(key).context("待机应已标记为长按")?;
                    assert!(!hold.active && hold.progress == 0.);
                }
                if key == 100
                    && mobile
                    && let Some(h) = p.skill_hold(key)
                {
                    if let Some((start, progress)) = paused {
                        if t <= start + 100 {
                            assert_eq!(h.progress, progress);
                        }
                    } else if h.active && h.progress > 0. && h.progress < 1. {
                        paused = Some((t, h.progress));
                        p.runtime.pause_for_hit(100)?;
                    }
                }
                if key == 100 && t == 1590 {
                    assert!(!mobile || paused.is_some());
                    let hold = p.skill_hold(key).context("满蓄需等待松键")?;
                    assert!(hold.active && hold.progress == 1.);
                    assert!(p.objects.instances.is_empty());
                }
                p.update(now, &held, None)?;
                p.apply_notifications(Some(&mut out))?;
                p.advance_particles(&a.pvf)?;
                particles = particles.max(p.particles.particles.len());
                p.objects.publish_creations(0, &mut out)?;
                out.extend(p.objects.take_messages());
                p.objects.publish_removals(&mut out)?;
                let remote = &mut peer.others[0].active.player;
                remote.update(now, &Default::default(), None)?;
                remote.apply_local_notifications()?;
                remote.advance_particles(&a.pvf)?;
                other.player.runtime.resources.now_ms = now;
                for msg in if out.is_empty() {
                    out
                } else {
                    priest_common::udp(out)?
                } {
                    let op = msg.opcode;
                    created += usize::from(op == CREATE_PASSIVE_OBJECT);
                    assert!(
                        peer.receive(9, msg, &mut other, &a.pvf)?,
                        "skill {key} t={t} op={op}"
                    );
                }
                if t == 10 {
                    render(
                        &room,
                        &owner,
                        &mut a,
                        &mut font,
                        &mut canvas,
                        &format!("magic-{label}-start"),
                    )?;
                }
                if key == 93
                    && !sampled_dragon
                    && owner
                        .player
                        .objects
                        .effects
                        .iter()
                        .any(|f| f.path.contains("dragonhead"))
                {
                    sampled_dragon = true;
                    render(
                        &room,
                        &owner,
                        &mut a,
                        &mut font,
                        &mut canvas,
                        "magic-93-dragon",
                    )?;
                }
                if key == 48
                    && released
                    && owner.player.runtime.action.state == CharacterState::Standing
                {
                    break;
                }
                if let Some(o) = owner
                    .player
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == index)
                {
                    if key == 100 {
                        for actor in [&owner.player, &peer.others[0].active.player] {
                            assert_eq!(
                                actor
                                    .objects
                                    .instances
                                    .iter()
                                    .filter(|o| o.definition.index == index)
                                    .count(),
                                1
                            );
                        }
                    }
                    let remote = peer.others[0]
                        .active
                        .player
                        .objects
                        .instances
                        .iter()
                        .find(|v| v.network_identity() == o.network_identity())
                        .context("missing peer magic object")?;
                    assert_eq!(
                        (remote.received_state, remote.position()),
                        (o.received_state, o.position()),
                        "skill {key}, t={t}"
                    );
                    let stage = o.received_state.context("missing magic phase")?;
                    if seen.insert(stage) {
                        phase_start = now;
                        render(
                            &room,
                            &owner,
                            &mut a,
                            &mut font,
                            &mut canvas,
                            &format!("magic-{label}-{stage}"),
                        )?;
                    }
                    let sample = match (key, stage) {
                        (101, 3) => Some(950),
                        (101, 5) => Some(300),
                        (93, 3) => Some(300),
                        (38, 3) => Some(120),
                        (100, 2) => Some(50),
                        _ => None,
                    };
                    if sample == Some(now - phase_start) {
                        render(
                            &room,
                            &owner,
                            &mut a,
                            &mut font,
                            &mut canvas,
                            &format!("magic-{label}-{stage}-mid"),
                        )?;
                    }
                } else if !seen.is_empty() {
                    render(
                        &room,
                        &owner,
                        &mut a,
                        &mut font,
                        &mut canvas,
                        &format!("magic-{label}-gone"),
                    )?;
                    break;
                }
            }
        }
        if id == 93 {
            assert!(sampled_dragon);
        }
        if matches!(id, 93 | 101) {
            assert!(particles > 0, "PTL {id}");
        }
        assert_eq!(created, 1, "skill {id}, phases {seen:?}");
        assert_eq!(
            seen.last().copied(),
            Some(match id {
                100 => 2,
                101 => 5,
                _ => 3,
            })
        );
    }
    Ok(())
}

/// 同屏手机对比技能环和独立键。未锁定前取消不发招，锁定后取消与提前松手均只能近身斩击。
#[test]
fn exorcist_cutting_touch_release() -> Result<()> {
    let mut a = exorcist_assets()?;
    a.touch_controls = true;
    crate::town::mobile::configure(2400, 1080);
    let canvas = Canvas::mobile()?;
    assert_eq!((canvas.width, canvas.height), (1067, 480));
    for (direct, stop, cancel) in [
        (false, 40, true),
        (false, 40, false),
        (false, 300, false),
        (false, 300, true),
        (true, 300, false),
        (true, 300, true),
    ] {
        let load = |a: &Assets, seat| -> Result<(Character, CharacterDetails)> {
            let (c, mut d) = exorcist(a, seat, 35900)?;
            if seat == 9 {
                d.skills = vec![[100, 1]];
            }
            Ok((c, d))
        };
        let (_room, mut owner) = party_with_loadout(&mut a, 9, 1, load)?;
        let (mut peer, mut other) = party_with_loadout(&mut a, 10, 1, load)?;
        assert!(other.player.skill_hold(100).is_none());
        let mut touch = Fingers::for_job(direct, 4);
        let p = &mut owner.player;
        if !p.runtime.skill_input.entries.contains(&Some(100)) {
            p.runtime.skill_input.entries[0] = Some(100);
        }
        p.update(110, &Default::default(), None)?;
        p.apply_local_notifications()?;
        touch.sync(p, 100);
        touch.skill(true, false);
        let mut phases = vec![];
        for t in (10..=2200).step_by(10) {
            let now = 110 + t;
            if t == stop {
                touch.skill(false, cancel);
            }
            touch.sync(p, 100);
            let devices = touch.sample(p, None, None);
            let held = p
                .skill_environment
                .bindings
                .sample(devices, &mut p.runtime, true);
            let mut out = vec![];
            p.update(now, &held, None)?;
            p.apply_notifications(Some(&mut out))?;
            p.objects.publish_creations(0, &mut out)?;
            let q = &mut peer.others[0].active.player;
            q.update(now, &Default::default(), None)?;
            q.apply_local_notifications()?;
            other.player.runtime.resources.now_ms = now;
            if !out.is_empty() {
                for msg in priest_common::udp(out)? {
                    assert_ne!(msg.opcode, CREATE_PASSIVE_OBJECT);
                    if msg.opcode == SET_STATE {
                        let args = SetStatePacket::decode_body(&msg.body)?.arguments;
                        if !args.is_empty() {
                            phases.push(args);
                        }
                    }
                    assert!(peer.receive(9, msg, &mut other, &a.pvf)?);
                }
            }
        }
        if !direct && stop == 40 && cancel {
            assert!(phases.is_empty());
        } else {
            let limit = p.runtime.skills.skills[&100]
                .static_data(0, Some(&mut p.skill_environment.modifier));
            assert_eq!(phases.len(), 2, "{direct} {stop} {cancel} {phases:?}");
            assert_eq!(phases[0], [0]);
            assert!(matches!(phases[1].as_slice(),[1,ms] if (0..limit).contains(ms)));
        }
        for actor in [&mut *p, &mut peer.others[0].active.player] {
            assert!(actor.objects.instances.is_empty());
            assert_eq!(actor.runtime.action.state, CharacterState::Standing);
            assert!(!actor.skill_hold(100).unwrap().active);
        }
    }
    Ok(())
}
