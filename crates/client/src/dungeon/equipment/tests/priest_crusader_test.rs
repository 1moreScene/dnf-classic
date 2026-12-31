//! 双席洛兰实景经手机技能环、技能通知、NUDP 和施法名单交付到实际队员。
#[path = "priest_protection_test.rs"]
mod protection;
use super::priest_common::{picture, priest, udp};
use super::*;
use crate::{canvas::Canvas, touch_pad::Support, window::TouchPhase};
use dnf_game::character::state::CastingPhase;
use dnf_protocol::peer::{CHANGE_SKILL_EFFECT, SET_STATE, SetStatePacket, SkillTargetPacket};

/// 五种真实穿戴和无武器共用原装备安装，组队重传不产生第二份受体能力行。
#[test]
fn priest_crusader_party_touch() -> Result<()> {
    party_replay(false)
}

/// CNChangeHp 逐次扣到致死。五武器和空手都进真实双席，桌面补投旧工程 14h，手机重施只走 05h 和 0Ch。
#[test]
fn edge_burn_party() -> Result<()> {
    party_replay(true)
}

/// 以同一副本及组队输入比较即时与延时受击。
fn party_replay(burn: bool) -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut a = Assets::open(&root)?;
    a.touch_controls = true;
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
        "elementalist",
        "crusader-blessings",
        "priest-protection",
        "recovery",
    ] {
        a.mount(&format!("{pack}-resources.json"))?;
    }
    a.load_chinese_numbered_strings()?;
    GameUi::mount(&mut a)?;
    let mut font = Font::new(a.font()?)?;
    let cases: &[(u32, u8, bool)] = if burn {
        &[
            (35001, 21, false),
            (35300, 21, true),
            (35600, 21, false),
            (35900, 21, true),
            (36200, 21, true),
            (0, 21, true),
        ]
    } else {
        &[
            (35001, 19, false),
            (35300, 20, true),
            (35600, 21, false),
            (0, 21, true),
            (35900, 22, true),
            (36200, 23, false),
            (0, 19, true),
            (35300, 45, true),
            (36200, 24, false),
            (35001, 25, false),
            (35600, 26, true),
        ]
    };
    let self_casts = [(35300, 19, false), (35600, 19, true)];
    for ((item, id, mobile), personal) in cases
        .iter()
        .copied()
        .map(|c| (c, false))
        .chain(self_casts.into_iter().filter(|_| !burn).map(|c| (c, true)))
    {
        a.touch_controls = mobile;
        let mut retained = if mobile {
            crate::town::mobile::configure(2400, 1080);
            Canvas::mobile()?
        } else {
            Canvas::desktop()?
        };
        let key = if id == 24 { 19 } else { id };
        let group = matches!(id, 24 | 45);
        let load = |a: &Assets, seat| {
            let (c, mut details) = priest(a, seat, item, key)?;
            if id == 24 && seat == 9 {
                details.skills = vec![[19, 5], [24, 1]];
            }
            Ok((c, details))
        };
        let (mut source, mut owner) = party_with_loadout(&mut a, 9, 1, load)?;
        let (mut peer, mut recipient) = party_with_loadout(&mut a, 10, 1, load)?;
        let c = load(&a, 9)?.0;
        source.view = ActorView::prepare(&mut a, &mut owner.player, c)?;
        for caster in [&mut owner, &mut peer.others[0].active] {
            caster.player.runtime.resources.facing = if mobile {
                MovementDirection::Left
            } else {
                MovementDirection::Right
            };
        }
        for (room, local) in [(&mut source, &mut owner), (&mut peer, &mut recipient)] {
            let [x, y] = room.world.ground_position([420, 340]);
            room.world.follow_world([x, y]);
            for p in [&mut *local, &mut room.others[0].active] {
                let dx = if p.actor_id == 9 { 0 } else { 64 };
                assert!(
                    p.player
                        .runtime
                        .teleport(room.world.collision_map(), [x + dx, y, 0])
                );
            }
            room.update_auras(local, &a.pvf, 100)?;
        }
        let base = protection::party_stats(&source, &owner, &peer, &recipient)?;
        let mut now = 110;
        let mut out = vec![];
        let mut touch = Support::default();
        touch.frame(&mut owner.player, now, &mut out)?;
        out.clear();
        let mut stock = Item::default();
        if let Some(entry) = owner.player.runtime.skills.skills[&i32::from(id)]
            .data
            .consume_items
            .first()
        {
            stock = Item {
                slot: 73,
                id: entry.item.try_into()?,
                additional: (2 * entry.first_level_amount.max(entry.maximum_level_amount))
                    .try_into()?,
                ..Default::default()
            };
            owner.player.skill_environment.inventory.observe(&stock);
        }
        if matches!(id, 25 | 26) {
            recovery(
                id,
                &mut source,
                &mut owner,
                &mut peer,
                &mut recipient,
                &mut touch,
                &mut a,
                &mut font,
                &mut retained,
            )?;
            continue;
        }
        // 画面分组只影响文件路径，原阶段名称还用于检查选人图标。
        let group_name = if burn { "burn" } else { "crusader" };
        let frames = format!("{group_name}-{id}-{item}");
        touch.start(&mut owner.player, key.into());
        loop {
            now += 10;
            touch.frame(&mut owner.player, now, &mut out)?;
            if now == 120 {
                picture(
                    &source,
                    &mut owner,
                    &mut touch,
                    &mut a,
                    &mut font,
                    &mut retained,
                    "begin",
                    &frames,
                )?;
            }
            if owner.player.runtime.personal_cast().is_some() {
                assert!(!group, "{id}");
                picture(
                    &source,
                    &mut owner,
                    &mut touch,
                    &mut a,
                    &mut font,
                    &mut retained,
                    "select",
                    &frames,
                )?;
                if mobile {
                    let mut layers = source.scene(&mut a, &mut font, &owner)?;
                    assert!(layers.touch_pad.is_none());
                    let mut hud = Canvas::mobile()?;
                    layers.render(&mut a, &mut font, &mut hud)?;
                    assert!(retained.pixels != hud.pixels);
                    // 原选择面板中心在角色上方。触控操作区必须避让四个固定方向与角色头像。
                    let [x, y] = source.world.screen_position(
                        owner.player.runtime.position(),
                        dnf_pvf::town::Layer::Normal,
                    );
                    let center = (x + hud.ime_origin_x()) as usize;
                    for row in (y - 160)..(y - 10) {
                        let at = row as usize * hud.width + center;
                        assert!(
                            retained.pixels[at - 75..at + 75] == hud.pixels[at - 75..at + 75],
                            "选人遮挡 {id} {row}"
                        );
                    }
                    if let Some(dir) = std::env::var_os("DNF_PRIEST_COMMON_FRAMES") {
                        let name = if burn || personal {
                            format!("{id}-{}-{item}-touch.png", hud.width)
                        } else {
                            format!("{id}-{}-touch.png", hud.width)
                        };
                        retained.save(&std::path::PathBuf::from(dir).join(name))?;
                    }
                }
                touch.direction(TouchPhase::Moved, if personal { [0, -60] } else { [60, 0] });
                now += 10;
                touch.frame(&mut owner.player, now, &mut out)?;
                touch.direction(TouchPhase::Ended, [0, 0]);
                break;
            }
            if owner
                .player
                .runtime
                .casting
                .is_some_and(|c| c.phase == CastingPhase::Casting)
            {
                break;
            }
            assert!(now < 3000, "{id} did not release");
        }
        source.deliver_party_effects(&mut owner, 9)?;
        picture(
            &source,
            &mut owner,
            &mut touch,
            &mut a,
            &mut font,
            &mut retained,
            "release",
            &frames,
        )?;
        recipient.player.runtime.resources.now_ms = now;
        // 先按扣蓝后的实值画一帧。下一帧沿用两个受体各自的历史和画布。
        let before = [owner.status().gauges()?, recipient.status().gauges()?];
        let mut bars = [None, None];
        if matches!(id, 19 | 24) {
            for (i, (room, actor, affected)) in [
                (&source, &owner, group || personal),
                (&peer, &recipient, !personal),
            ]
            .into_iter()
            .enumerate()
            {
                if affected {
                    melody_hud(
                        room,
                        actor,
                        &mut a,
                        &mut font,
                        &mut bars[i],
                        now - 1,
                        &frames,
                    )?;
                }
            }
        }
        out.extend(owner.drain_notifications());
        source.submit_frame(&mut owner, &mut out)?;
        let messages = if mobile {
            at_spitfire_support::lost_support_packet(out)?
        } else {
            udp(out)?
        };
        let mut states = vec![];
        let mut received = 0;
        for msg in messages {
            if msg.opcode == SET_STATE {
                states.push(SetStatePacket::decode_body(&msg.body)?.arguments);
            }
            if msg.opcode == CHANGE_SKILL_EFFECT && msg.body.get(4) == Some(&id) {
                received += 1;
                let list = SkillTargetPacket::decode_body(&msg.body)?;
                assert!(
                    list.targets
                        .contains(&recipient.player.runtime.network_identity.unwrap())
                );
            }
            let op = msg.opcode;
            assert!(peer.receive(9, msg, &mut recipient, &a.pvf)?, "{id} {op}");
        }
        assert_eq!(states[0][2], i32::from(id));
        assert_eq!(received, usize::from(group));
        if !group {
            assert_eq!(states[2], [1, if personal { 9 } else { 10 }]);
        }
        for (target, expected) in [
            (&owner, group || personal),
            (&peer.others[0].active, group || personal),
            (&recipient, !personal),
            (&source.others[0].active, !personal),
        ] {
            let c = &target.player.runtime.common_skills;
            assert_eq!(
                c.timed_statuses(now)
                    .filter(|v| v.0 == i32::from(id))
                    .count(),
                usize::from(expected),
                "{id} {}",
                target.actor_id
            );
            if expected && id == 21 {
                assert!(target.player.runtime.fountain_aura().is_some());
            }
        }
        if matches!(id, 19 | 24) {
            let replies = recipient.drain_notifications();
            assert_eq!(replies.len(), if personal { 0 } else { 2 });
            for msg in udp(replies)? {
                assert!(source.receive(10, msg, &mut owner, &a.pvf)?);
            }
            assert!(peer.others[0].active.drain_notifications().is_empty());
            assert!(source.others[0].active.drain_notifications().is_empty());
            // 只给队友施放时，本人的自然回蓝仍是普通延迟同步。单独推进发送时钟，不再推进技能。
            let pending = owner.player.usage.mp.synchronization_started_ms;
            if pending != -1 {
                assert!(!group && !personal);
                let env = &mut owner.player.skill_environment;
                let clock = std::mem::replace(&mut env.actor_elapsed_ms, pending + 1001);
                assert!(owner.player.usage.mp.flush(env)?);
                env.actor_elapsed_ms = clock;
                for msg in udp(owner.drain_notifications())? {
                    assert!(peer.receive(9, msg, &mut recipient, &a.pvf)?);
                }
            }
            for (i, (room, actor, copy, affected)) in [
                (&source, &owner, &peer.others[0].active, group || personal),
                (&peer, &recipient, &source.others[0].active, !personal),
            ]
            .into_iter()
            .enumerate()
            {
                let gauges = actor.status().gauges()?;
                for ((old, new), remote) in before[i]
                    .into_iter()
                    .zip(gauges)
                    .zip(copy.status().gauges()?)
                {
                    assert_eq!(new.maximum > old.maximum, affected);
                    assert_eq!(
                        new.current,
                        (old.current as f32 / old.maximum as f32 * new.maximum as f32).round()
                            as i32
                    );
                    assert_eq!(new.maximum, remote.maximum);
                    assert_eq!(new.current, remote.current, "{frames} seat={i} {old:?}");
                }
                if affected {
                    melody_hud(room, actor, &mut a, &mut font, &mut bars[i], now, &frames)?;
                }
            }
        }
        if id == 21 && mobile {
            now = protection::recast(
                now,
                &mut source,
                &mut owner,
                &mut peer,
                &mut recipient,
                &mut touch,
                &a,
                &mut stock,
            )?;
        }
        protection::replay(
            id,
            now,
            &mut source,
            &mut owner,
            &mut peer,
            &mut recipient,
            &a,
            burn,
            base,
        )?;
    }
    Ok(())
}

/// 真实主界面在槽长不变时也应重建数字和提示。检查两端裁剪和受击闪光，并比较部分重绘。
fn melody_hud(
    room: &DungeonScene,
    actor: &ActiveCharacter,
    assets: &mut Assets,
    font: &mut Font,
    state: &mut Option<(crate::game_ui::CNRDBaseInterface, Canvas)>,
    now: i32,
    frames: &str,
) -> Result<()> {
    let canvas = || {
        if assets.touch_controls {
            Canvas::mobile()
        } else {
            Canvas::desktop()
        }
    };
    let mut full = canvas()?;
    let phase = if state.is_none() {
        *state = Some((Default::default(), canvas()?));
        "before"
    } else {
        "after"
    };
    let (hud, retained) = state.as_mut().unwrap();
    let mut scene = room.scene(assets, font, actor)?;
    let status = actor.status();
    let gauges = status.gauges()?;
    assert!(hud.update_gauges(now, gauges, Some(&mut scene))?);
    hud.build(
        &mut scene,
        assets,
        font,
        &Default::default(),
        Some(&status),
        false,
    )?;
    scene.render(assets, font, &mut full)?;
    retained.begin_frame();
    scene.render_frame(assets, font, retained)?;
    retained.finish_frame();
    assert!(full.pixels == retained.pixels);
    for (name, value) in ["hp", "mp"].into_iter().zip(gauges) {
        let index = scene.find(&format!("hud:{name}"))?.index();
        assert!(scene.find(&format!("hud:{name}:loss:0")).is_err());
        let clip = scene.visual_clips[&index];
        if assets.touch_controls {
            let label = scene.find(&format!("hud:{name}:value"))?;
            assert_eq!(
                scene.states[label.index()].text,
                Some(format!("{} / {}", value.current, value.maximum))
            );
            assert_eq!(clip[2], value.extent(160));
        } else {
            assert_eq!(clip[3], value.extent(56));
            let [x, y] = scene.states[index].position;
            scene.pointer = Some(scene.hud_point(index, [x + 20, y + 20]));
            let help = scene
                .render_help(assets, font, &mut full, true, None)?
                .context("missing gauge help")?;
            assert_eq!(
                help.text,
                format!(
                    "{}:{}/{}",
                    name.to_uppercase(),
                    value.current,
                    value.maximum
                )
            );
        }
    }
    if let Some(dir) = std::env::var_os("DNF_MELODY_FRAMES") {
        full.save(
            &std::path::PathBuf::from(dir).join(format!("{frames}-{}-{phase}.png", actor.actor_id)),
        )?;
    }
    Ok(())
}

/// 25 从死亡通知起步，26 经真实触控输入。名单由施放者发出，恢复值由当地受体结算。
fn recovery(
    id: u8,
    source: &mut DungeonScene,
    owner: &mut ActiveCharacter,
    peer: &mut DungeonScene,
    recipient: &mut ActiveCharacter,
    touch: &mut Support,
    a: &mut Assets,
    font: &mut Font,
    retained: &mut Canvas,
) -> Result<()> {
    let mut out = vec![];
    if id == 25 {
        assert!(
            owner
                .player
                .runtime
                .queue
                .addSetStatePacket(CharacterState::Dead, vec![0], 3, true, false)
        );
        owner.player.apply_state_notification(Some(&mut out))?;
    } else {
        touch.start(&mut owner.player, 26);
    }
    let mut phases = vec![];
    let mut end = false;
    for member in [&mut *recipient, &mut source.others[0].active] {
        member.player.runtime.hp.value = 1;
        member.player.usage.mp.value = 1;
    }
    use dnf_protocol::peer::{HpPacket, MpPacket, SET_HP, SET_MP};
    let mut latest = [None, None];
    let mut frames = 0;
    let mut shield_start = None;
    let mut shield_frames = std::collections::BTreeSet::new();
    let mut finished = None;
    for now in (120..15000).step_by(40) {
        if id != 25 || now > 120 {
            touch.frame(&mut owner.player, now, &mut out)?;
        }
        let mut back = vec![];
        recipient.player.update(now, &Default::default(), None)?;
        recipient.player.apply_notifications(Some(&mut back))?;
        back.extend(recipient.drain_notifications());
        for member in [&mut peer.others[0].active, &mut source.others[0].active] {
            member.player.update(now, &Default::default(), None)?;
            member.player.apply_local_notifications()?;
        }
        source.deliver_party_effects(owner, 9)?;
        owner.player.advance_particles(&a.pvf)?;
        source.others[0].active.player.advance_particles(&a.pvf)?;
        out.extend(owner.drain_notifications());
        let mut draw = false;
        if !out.is_empty() {
            for msg in udp(std::mem::take(&mut out))? {
                let op = msg.opcode;
                if op == CHANGE_SKILL_EFFECT && msg.body.get(4) == Some(&id) {
                    let (list, phase) = if id == 26 {
                        SkillTargetPacket::decode_heal_wind(&msg.body)?
                    } else {
                        (SkillTargetPacket::decode_body(&msg.body)?, 0)
                    };
                    assert_eq!(
                        list.targets
                            .contains(&recipient.player.runtime.network_identity.unwrap()),
                        phase != 2
                    );
                    assert_eq!(
                        list.targets.contains(&list.identity),
                        id == 26 && phase != 2
                    );
                    phases.push(phase);
                    draw = true;
                    if id == 26 && phase == 1 {
                        shield_start = Some(now);
                    }
                    if phase == 2 {
                        finished = Some(now);
                    }
                }
                if op == SET_STATE && id == 26 && SetStatePacket::decode_body(&msg.body)?.state == 0
                {
                    assert_eq!(phases, [0, 1, 2]);
                    end = true;
                }
                assert!(peer.receive(9, msg, recipient, &a.pvf)?, "{id} {now} {op}");
            }
        }
        // 4BE060、4BEC30 的 0C 由资源队列合并，0D 在 4BED1B 已进入动作通知。
        // 每帧回传前，施法端的受体副本必须保持上一份控制端通知中的值。
        let copy = &source.others[0].active.player;
        assert_eq!(
            [copy.runtime.hp.value, copy.usage.mp.value],
            latest.map(|v| v.unwrap_or(1)),
            "{id} {now}"
        );
        if !back.is_empty() {
            for msg in udp(back)? {
                match msg.opcode {
                    SET_HP => latest[0] = Some(HpPacket::decode_body(&msg.body)?.requested),
                    SET_MP => latest[1] = Some(MpPacket::decode_body(&msg.body)?.value),
                    _ => continue,
                }
                assert!(source.receive(10, msg, owner, &a.pvf)?);
            }
        }
        if id == 25 && now == 120 {
            finished = Some(now);
        }
        if draw
            || shield_start.is_some_and(|t| matches!(now - t, 80 | 160 | 240))
            || matches!(now, 120 | 320 | 600 | 840 | 1200 | 1600 | 2600 | 5600)
            || finished.is_some_and(|stop| now == stop + 240)
        {
            let mut scene = source.scene(a, font, owner)?;
            if id == 26 {
                crate::dungeon::wide_effects_test::check_flip_frames(
                    &scene,
                    a,
                    "healwind/buffappear.ani",
                    0..3,
                    &mut shield_frames,
                )?;
            }
            if a.touch_controls {
                touch.show(&mut scene, &mut owner.player)?;
            }
            let mut full = if a.touch_controls {
                Canvas::mobile()?
            } else {
                Canvas::desktop()?
            };
            scene.render(a, font, &mut full)?;
            retained.begin_frame();
            scene.render_frame(a, font, retained)?;
            retained.finish_frame();
            assert!(full.pixels == retained.pixels, "{id} {now}");
            frames += 1;
            if let Some(dir) = std::env::var_os("DNF_PRIEST_COMMON_FRAMES") {
                let dir = std::path::PathBuf::from(dir);
                std::fs::create_dir_all(&dir)?;
                full.save(&dir.join(format!("{id}-{}-{now}.png", full.width)))?;
            }
        }
        if finished.is_some_and(|stop| now - stop > 2000) {
            break;
        }
    }
    assert!(frames >= 6);
    if id == 26 {
        assert!(
            (0..=3).all(|n| shield_frames.contains(&n)),
            "{shield_frames:?}"
        );
        assert!(end);
        assert_eq!(phases, [0, 1, 2]);
    } else {
        assert_eq!(phases, [0]);
    }
    assert!(recipient.player.runtime.hp.value > 1 && recipient.player.usage.mp.value > 1);
    let copy = &source.others[0].active.player;
    assert!(
        latest.iter().all(|v| v.is_some_and(|n| n > 1)),
        "{id} {latest:?}"
    );
    assert_eq!(
        latest,
        [Some(copy.runtime.hp.value), Some(copy.usage.mp.value)]
    );
    Ok(())
}
