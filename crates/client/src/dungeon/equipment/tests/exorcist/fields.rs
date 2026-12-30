//! 洛兰本地双席的符咒和式神回放。接收端只消费经本机 UDP、NUDP 可靠队列和重复投递去重后的角色与物件消息。
use super::*;

/// 测试触控直接键和技能环共用的绑定、原物件出场、循环和退场时的宽屏裁剪及增量绘制。
#[test]
fn exorcist_fields_party_touch() -> Result<()> {
    replay(false)
}

/// 以同一洛兰场景验证落雷符的原预警、子件和两只白虎间首次发射的 PTL。
#[test]
fn exorcist_fields_party_children() -> Result<()> {
    replay(true)
}

/// 移动触点的按下和松开经真实采样交给角色，第二次施放等待原技能进入可用状态。
fn replay(children: bool) -> Result<()> {
    let mut a = exorcist_assets()?;
    let mut font = Font::new(a.font()?)?;
    for (id, index, active, exit, item, mobile) in [
        (39, 24010, 2, 3, 35001, false),
        (39, 24010, 2, 3, 35300, true),
        (40, 24011, 2, 3, 35600, false),
        (40, 24011, 2, 3, 35900, true),
        (70, 24020, 4, 8, 36200, false),
        (70, 24020, 4, 8, 0, true),
        (69, 24019, 3, 7, 0, false),
        (69, 24019, 3, 7, 35001, true),
    ] {
        if children && !(mobile && matches!(id, 40 | 70)) {
            continue;
        }
        a.touch_controls = mobile;
        let mut canvas = if mobile {
            crate::town::mobile::configure(2400, 1080);
            Canvas::mobile()?
        } else {
            Canvas::desktop()?
        };
        let load = |a: &Assets, seat| -> Result<(Character, CharacterDetails)> {
            let (role, mut details) = exorcist(a, seat, item)?;
            if seat == 9 {
                details.skills = vec![[id as u8, 1]];
            }
            Ok((role, details))
        };
        let (mut room, mut owner) = party_with_loadout(&mut a, 9, 1, load)?;
        let (mut peer, mut other) = party_with_loadout(&mut a, 10, 1, load)?;
        let role = load(&a, 9)?.0;
        room.view = ActorView::prepare(&mut a, &mut owner.player, role)?;
        for (scene, local) in [(&mut room, &mut owner), (&mut peer, &mut other)] {
            let [x, y] = scene.world.ground_position([420, 340]);
            scene.world.follow_world([x, y]);
            for c in [&mut *local, &mut scene.others[0].active] {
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
        let p = &mut owner.player;
        p.skill_environment.inventory.observe(&Item {
            slot: 73,
            id: 3037,
            additional: 99,
            ..Default::default()
        });
        p.update(110, &Default::default(), None)?;
        p.apply_local_notifications()?;
        if id == 69 {
            // 只提供可扑咬的候选快照，不提交命中，让物件自己走完抛物线、落地和再次追踪。
            use dnf_game::action::{Candidate, Key, Kind};
            let who = p.runtime.network_identity.unwrap();
            let monster = &room.combat.battle.monsters[0];
            let [x, y, _] = p.runtime.position();
            let target = Candidate {
                position: [x + if mobile { -200 } else { 200 }, y, 0],
                team: Some(1),
                ..monster.object_candidate().context("缺少洛兰怪物")?
            };
            let caster = Candidate {
                key: Key::Character(who),
                network: Some(who),
                kind: Kind::Character(4),
                position: p.runtime.position(),
                team: Some(0),
                right: !mobile,
                ..target
            };
            p.objects.install_scene(who, false, [caster, target].into());
            let mut hold = monster.hold_target().context("缺少洛兰怪物的受击资料")?;
            hold.hittable = true;
            p.objects.hold_targets = [hold].into();
        }
        if !p.runtime.skill_input.entries.contains(&Some(id)) {
            p.runtime.skill_input.entries[0] = Some(id);
        }
        let mut touch = Fingers::for_job(!mobile, 4);
        touch.sync(p, id);
        touch.skill(true, false);
        let mut began = None;
        let mut phases = std::collections::BTreeSet::new();
        let mut created = 0;
        let mut second = None;
        let mut child_stages = std::collections::BTreeSet::new();
        for now in (120..=90000).step_by(20) {
            if children {
                if id == 70
                    && created == 1
                    && second.is_none()
                    && began.is_some()
                    && !owner.player.runtime.skills.skills[&id]
                        .is_in_cool_time(owner.player.runtime.resources.now_ms)
                {
                    let [x, y, z] = owner.player.runtime.position();
                    let dest = [x - 240, y, z];
                    assert!(
                        owner
                            .player
                            .runtime
                            .teleport(room.world.collision_map(), dest)
                    );
                    assert!(
                        peer.others[0]
                            .active
                            .player
                            .runtime
                            .teleport(peer.world.collision_map(), dest)
                    );
                    // 原触控在选择时保存技能可用状态，不能在冷却帧按住等下一帧转好。
                    touch.sync(&mut owner.player, id);
                    touch.skill(true, false);
                    second = Some(now);
                }
                room.update_auras(&mut owner, &a.pvf, now)?;
                peer.update_auras(&mut other, &a.pvf, now)?;
            }
            let p = &mut owner.player;
            if now == 160 || second == Some(now - 40) {
                touch.skill(false, false);
            }
            touch.sync(p, id);
            let devices = touch.sample(p, None, None);
            let held = p
                .skill_environment
                .bindings
                .sample(devices, &mut p.runtime, true);
            let mut out = vec![];
            p.update(now, &held, None)?;
            p.apply_notifications(Some(&mut out))?;
            p.objects.advance(now, p.runtime.position(), true)?;
            p.objects.publish_creations(0, &mut out)?;
            out.extend(p.objects.take_messages());
            p.objects.publish_removals(&mut out)?;
            let remote = &mut peer.others[0].active.player;
            remote.runtime.resources.now_ms = now;
            remote
                .objects
                .advance(now, remote.runtime.position(), true)?;
            other.player.runtime.resources.now_ms = now;
            if !out.is_empty() {
                for msg in priest_common::udp(out)? {
                    let op = msg.opcode;
                    if op == CREATE_PASSIVE_OBJECT {
                        let h = dnf_protocol::peer::PassiveObjectHeader::decode(&msg.body)?;
                        created += usize::from(u32::from(h.index) == index);
                    }
                    assert!(
                        peer.receive(9, msg, &mut other, &a.pvf)?,
                        "skill {id} t={now} op={op}"
                    );
                }
            }
            if children {
                for o in owner
                    .player
                    .objects
                    .instances
                    .iter()
                    .filter(|o| matches!(o.definition.index, 48012 | 24013 | 24021) && !o.dead)
                {
                    let kind = o.definition.index;
                    if !child_stages.insert(kind) {
                        continue;
                    }
                    let remote = peer.others[0]
                        .active
                        .player
                        .objects
                        .instances
                        .iter()
                        .find(|v| v.network_identity() == o.network_identity())
                        .context("missing field child on peer")?;
                    assert_eq!(remote.definition.index, kind);
                    assert_eq!(remote.position(), o.position());
                    assert_eq!(
                        remote.attack.as_ref().map(|a| a.damage_bonus),
                        o.attack.as_ref().map(|a| a.damage_bonus)
                    );
                    render(
                        &room,
                        &owner,
                        &mut a,
                        &mut font,
                        &mut canvas,
                        &format!("field-{id}-child-{kind}"),
                    )?;
                }
                if child_stages.contains(&24013) || child_stages.contains(&24021) {
                    break;
                }
            }
            let stage = if now == 120 {
                "start"
            } else if let Some(o) = owner
                .player
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == index)
            {
                let remote = peer.others[0]
                    .active
                    .player
                    .objects
                    .instances
                    .iter()
                    .find(|v| v.network_identity() == o.network_identity())
                    .context("missing field object on peer")?;
                assert_eq!(
                    remote.received_state, o.received_state,
                    "skill {id} t={now}"
                );
                if id != 69 || o.received_state == Some(2) {
                    assert_eq!(remote.position(), o.position());
                }
                match o.received_state {
                    Some(s) if s == exit => "exit",
                    Some(4) if id == 69 && o.position()[2] > 0 => "jump",
                    Some(3) if id == 69 && phases.contains("jump") && !phases.contains("land") => {
                        assert_eq!(o.position()[2], 0);
                        "land"
                    }
                    Some(s) if s == active && now - *began.get_or_insert(now) >= 600 => "active",
                    _ => "entry",
                }
            } else {
                continue;
            };
            if !children && phases.insert(stage) {
                render(
                    &room,
                    &owner,
                    &mut a,
                    &mut font,
                    &mut canvas,
                    &format!("field-{id}-{stage}"),
                )?;
            }
            if stage == "exit" {
                break;
            }
        }
        if children {
            assert_eq!(
                created,
                if id == 40 { 1 } else { 2 },
                "skill {id} objects after {second:?}"
            );
            if id == 40 {
                assert_eq!(child_stages, [48012, 24013].into());
            } else {
                assert_eq!(child_stages, [24021].into());
            }
            continue;
        }
        assert_eq!(created, 1, "skill {id} phases {phases:?}");
        assert_eq!(
            phases.len(),
            if id == 69 { 6 } else { 4 },
            "skill {id} phases {phases:?}"
        );
    }
    Ok(())
}

/// 两个独立的洛兰场景分别本机优先，两名驱魔师在第一只之后同帧施放，双向经 NUDP 交付实际状态及球体。
#[test]
fn exorcist_baekho_udp() -> Result<()> {
    let mut a = exorcist_assets()?;
    replay_baekho_udp(&mut a, 35300, true, true)
}

/// 两席间距 240，覆盖全部武器和默认空手。跟到本体退场，确认每发只有一次接球，且首次注销有效。
#[test]
fn exorcist_baekho_udp_retirement() -> Result<()> {
    let mut a = exorcist_assets()?;
    for (slot, item) in [35001, 35300, 35600, 35900, 36200, 0]
        .into_iter()
        .enumerate()
    {
        replay_baekho_udp(&mut a, item, slot % 2 == 1, false)?;
    }
    Ok(())
}

/// 第一个角色冷却完成时，可同时补一只或仅让队友释放。两个场景各自先推进本机，再按实际席位投递。
fn replay_baekho_udp(a: &mut Assets, item: u32, mobile: bool, simultaneous: bool) -> Result<()> {
    a.touch_controls = mobile;
    let canvas = if mobile {
        crate::town::mobile::configure(2400, 1080);
        Canvas::mobile()?
    } else {
        Canvas::desktop()?
    };
    assert_eq!(
        (canvas.width, canvas.height),
        (if mobile { 1067 } else { 854 }, 480)
    );
    let load = |a: &Assets, seat| -> Result<(Character, CharacterDetails)> {
        // 测试载入器以 9 号角色构造驱魔师，先取同职业模板再绑定实际角色号。
        let (c, mut d) = exorcist(a, 9, item)?;
        d.actor_id = seat;
        d.skills = vec![[70, 1]];
        Ok((c, d))
    };
    let mut clients = [
        party_with_loadout(a, 9, 1, load)?,
        party_with_loadout(a, 10, 1, load)?,
    ];
    let mut fingers = [Fingers::for_job(!mobile, 4), Fingers::for_job(!mobile, 4)];
    for (side, (scene, local)) in clients.iter_mut().enumerate() {
        let [x, y] = scene.world.ground_position([420, 340]);
        for c in [&mut *local, &mut scene.others[0].active] {
            let x = if c.actor_id == 9 { x } else { x + 240 };
            assert!(
                c.player
                    .runtime
                    .teleport(scene.world.collision_map(), [x, y, 0])
            );
            c.player.runtime.resources.facing = MovementDirection::Right;
        }
        scene.update_auras(local, &a.pvf, 100)?;
        let p = &mut local.player;
        p.update(110, &Default::default(), None)?;
        p.apply_local_notifications()?;
        if !p.runtime.skill_input.entries.contains(&Some(70)) {
            p.runtime.skill_input.entries[0] = Some(70);
        }
        fingers[side].sync(p, 70);
    }
    fingers[0].skill(true, false);
    let mut second = None;
    let mut created = [vec![], vec![]];
    let mut fired = 0;
    let mut orbs = 0;
    let mut catches = 0;
    let mut bodies = std::collections::BTreeSet::new();
    let mut retired = std::collections::BTreeSet::new();
    for now in (120..=42000).step_by(20) {
        let p = &clients[0].1.player;
        if created[0].len() == 1
            && second.is_none()
            && !p.runtime.skills.skills[&70].is_in_cool_time(p.runtime.resources.now_ms)
        {
            for (i, (scene, local)) in clients.iter_mut().enumerate() {
                if !simultaneous {
                    if i == 1 {
                        fingers[i].sync(&mut local.player, 70);
                        fingers[i].skill(true, false);
                    }
                    continue;
                }
                let caster = if i == 0 {
                    &mut *local
                } else {
                    &mut scene.others[0].active
                };
                let [x, y, z] = caster.player.runtime.position();
                assert!(
                    caster
                        .player
                        .runtime
                        .teleport(scene.world.collision_map(), [x - 240, y, z])
                );
                fingers[i].sync(&mut local.player, 70);
                fingers[i].skill(true, false);
            }
            second = Some(now);
        }
        let mut wire = [vec![], vec![]];
        for (side, (scene, local)) in clients.iter_mut().enumerate() {
            scene.update_auras(local, &a.pvf, now)?;
            let touch = &mut fingers[side];
            let p = &mut local.player;
            if (side == 0 && now == 160)
                || ((simultaneous || side == 1) && second == Some(now - 40))
            {
                touch.skill(false, false);
            }
            touch.sync(p, 70);
            let devices = touch.sample(p, None, None);
            let held = p
                .skill_environment
                .bindings
                .sample(devices, &mut p.runtime, true);
            p.update(now, &held, None)?;
            let out = &mut wire[side];
            p.apply_notifications(Some(out))?;
            p.objects.advance(now, p.runtime.position(), true)?;
            p.objects.publish_creations(side as u8, out)?;
            out.extend(p.objects.take_messages());
            p.objects.publish_removals(out)?;
            let q = &mut scene.others[0].active.player;
            q.runtime.resources.now_ms = now;
            q.objects.advance(now, q.runtime.position(), true)?;
        }
        for (side, out) in wire
            .into_iter()
            .enumerate()
            .filter(|(_, out)| !out.is_empty())
        {
            let sender = clients[side].1.actor_id;
            let (scene, local) = &mut clients[1 - side];
            for msg in priest_common::udp(out)? {
                let op = msg.opcode;
                if op == CREATE_PASSIVE_OBJECT {
                    let h = dnf_protocol::peer::PassiveObjectHeader::decode(&msg.body)?;
                    match h.index {
                        24020 => {
                            created[side].push(now);
                            assert!(bodies.insert(h.identity));
                        }
                        24021 => orbs += 1,
                        _ => unreachable!(),
                    }
                } else if op == SET_STATE {
                    let s = SetStatePacket::decode_body(&msg.body)?;
                    if s.network_id == dnf_protocol::peer::passive_network(side as u8) {
                        if std::env::var_os("DNF_TEST_BAEKHO_TRACE").is_some() {
                            eprintln!("t={now} sender={sender} {s:?}");
                        }
                        fired += usize::from(s.state == 6);
                        catches += usize::from(s.state == 7);
                    }
                } else if op == dnf_protocol::peer::DESTROY_OBJECT {
                    let id = dnf_protocol::peer::DestroyObjectPacket::decode_body(&msg.body)?.0;
                    if bodies.contains(&id) {
                        assert!(retired.insert(id));
                        assert!(scene.character_uses_identity(local, id));
                        assert!(
                            scene.receive(sender, msg.clone(), local, &a.pvf)?,
                            "17h {id:?} t={now}"
                        );
                        assert!(!scene.receive(sender, msg, local, &a.pvf)?);
                        continue;
                    }
                }
                assert!(
                    scene.receive(sender, msg.clone(), local, &a.pvf)?,
                    "item={item} sender={sender} op={op} t={now} body={:?}",
                    msg.body
                );
            }
        }
    }
    assert_eq!(
        [created[0].len(), created[1].len()],
        [1 + usize::from(simultaneous), 1],
        "{created:?}"
    );
    if simultaneous {
        assert_eq!(created[0][1], created[1][0]);
    }
    assert!(
        orbs >= 4 && orbs == fired && catches == fired,
        "item={item} orbs={orbs} fired={fired} catches={catches}"
    );
    assert_eq!(retired, bodies);
    for (scene, local) in &clients {
        for id in &bodies {
            assert!(!scene.character_uses_identity(local, *id));
        }
    }
    Ok(())
}
