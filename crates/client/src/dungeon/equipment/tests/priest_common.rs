//! 洛兰两个实际战斗副本交换技能使用、施法和受体状态。桌面与触屏共享席位顺序。
use super::*;
use crate::{canvas::Canvas, touch_pad::Support, window::TouchPhase};
use dnf_game::character::state::CastingPhase;
use dnf_protocol::peer::{SET_STATE, SetStatePacket, USE_SKILL, UseSkillPacket};

/// 施术者使用五类学徒武器或空装备，队员保留鬼剑士的职业和技能。
pub(super) fn priest(
    a: &Assets,
    actor: u16,
    item: u32,
    skill: u8,
) -> Result<(Character, CharacterDetails)> {
    let (mut c, mut d) = loadout(a, actor)?;
    if actor != 9 {
        return Ok((c, d));
    }
    c.job = 4;
    c.growth = 0x11;
    c.slot = 1;
    c.appearance = dnf_protocol::default_appearance(c.job)?;
    d.equipment.truncate(1);
    if item == 0 {
        d.equipment.clear();
    } else {
        let w = c.appearance.iter_mut().find(|e| e.slot == 9).unwrap();
        w.item = item;
        w.look = item;
        d.equipment[0].id = item;
        d.equipment[0].look = item;
    }
    let (_, doc) = dnf_pvf::character::Document::for_job(&a.pvf, 4)?;
    d.stats = CharacterStats::new(AttributeRecord::for_level(&doc, 60, 1)?.wire(100))?;
    d.skills = vec![[skill, 1]];
    Ok((c, d))
}

/// 真实角色、武器、队员和选择面板一起绘制。比较同一阶段整帧、保留绘制及角色所在区域。
pub(super) fn picture(
    room: &DungeonScene,
    owner: &mut ActiveCharacter,
    touch: &mut Support,
    a: &mut Assets,
    font: &mut Font,
    retained: &mut Canvas,
    phase: &str,
    group: &str,
) -> Result<()> {
    let mut scene = room.scene(a, font, owner)?;
    let select = phase == "select";
    if a.touch_controls {
        touch.show(&mut scene, &mut owner.player)?;
    }
    for id in [
        "personal-cast-icon",
        "personal-cast-key-1",
        "personal-cast-key-2",
    ] {
        assert_eq!(scene.find(id).is_ok(), select, "{phase} {id}");
    }
    let mut full = if a.touch_controls {
        Canvas::mobile()?
    } else {
        Canvas::desktop()?
    };
    assert_eq!(
        (full.width, full.height),
        (if a.touch_controls { 1067 } else { 854 }, 480)
    );
    scene.render(a, font, &mut full)?;
    retained.begin_frame();
    scene.render_frame(a, font, retained)?;
    retained.finish_frame();
    assert!(full.pixels == retained.pixels, "局部重绘 {phase}");
    let [x, y] = room
        .world
        .screen_position(owner.player.runtime.position(), Layer::Normal);
    let left = (x - 110).clamp(
        -full.ime_origin_x(),
        full.width as i32 - full.ime_origin_x() - 220,
    );
    crate::dungeon::wide_effects_test::check_region(
        &mut scene,
        a,
        font,
        &full,
        [left, (y - 200).clamp(0, 240), 220, 240],
    )?;
    if let Some(dir) = std::env::var_os("DNF_PRIEST_COMMON_FRAMES") {
        // 同一技能和武器可同时出现在普通施放、即时受击和灼伤回放，仍保留画布的禁止覆盖检查。
        let dir = std::path::PathBuf::from(dir).join(group);
        std::fs::create_dir_all(&dir)?;
        let c = owner.player.runtime.casting.unwrap();
        full.save(&dir.join(format!(
            "{}-{}-{}-{phase}.png",
            c.skill,
            full.width,
            owner.player.weapon_sub_type()
        )))?;
    }
    Ok(())
}

/// 两个本地 UDP 端点交换 NUDP 正文和应答。确认后重复投递，检查接收队列只保留一次。
pub(super) fn udp(messages: Vec<PeerMessage>) -> Result<Vec<PeerMessage>> {
    use std::{net::UdpSocket, time::Duration};
    let tx = UdpSocket::bind(("127.0.0.1", 0))?;
    let rx = UdpSocket::bind(("127.0.0.1", 0))?;
    tx.connect(rx.local_addr()?)?;
    rx.connect(tx.local_addr()?)?;
    for endpoint in [&rx, &tx] {
        endpoint.set_read_timeout(Some(Duration::from_secs(3)))?;
    }
    let mut from = NUDPCore::new(0)?;
    let mut to = NUDPCore::new(1)?;
    from.register(1)?;
    to.register(0)?;
    let mut packets = vec![];
    for message in &messages {
        packets.extend(from.send(1, &message.encode(), true, 0)?);
    }
    packets.extend(from.update(FLUSH_MS + 1)?.into_iter().map(|(_, p)| p));
    let mut buffer = vec![0u8; u16::MAX.into()];
    for packet in packets {
        for _ in 0..2 {
            tx.send(&packet)?;
            let n = rx.recv(&mut buffer)?;
            let ack = to.receive(0, &buffer[..n])?;
            rx.send(&ack)?;
            let n = tx.recv(&mut buffer)?;
            from.receive(1, &buffer[..n])?;
        }
    }
    let received = to
        .drain()
        .map(|(_, body)| PeerMessage::decode(&body))
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(received, messages);
    Ok(received)
}

/// 05h 聚合重传、迟到旧包以及重复数据报都只能交付一次。恢复动画也必须由受体持有。
#[test]
fn priest_common_party_touch() -> Result<()> {
    replay_personal(&[
        (35001, 0, 7, false),
        (35300, 1, 53, true),
        (35600, 2, 51, false),
        (35900, 3, 55, true),
        (36200, 4, 52, false),
        (0, 0, 7, true),
        (35900, 3, 10, true),
    ])
}

/// 21 由施法者记录次数、控制端启动冷却，收包时由 05 的原队员编号确认受体。
#[test]
fn priest_common_fountain_party_touch() -> Result<()> {
    replay_personal(&[
        (35001, 0, 21, false),
        (35300, 1, 21, true),
        (35600, 2, 21, true),
        (35900, 3, 21, false),
        (36200, 4, 21, false),
        (0, 0, 21, true),
    ])
}

/// 洛兰双席用同一份触控布局、UDP 回环和丢首包重传检查个人技能。
fn replay_personal(cases: &[(u32, i32, u8, bool)]) -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut a = Assets::open(&root)?;
    a.touch_controls = true;
    GameUi::mount(&mut a)?;
    for pack in [
        "equipment-apc",
        "career",
        "character-effects",
        "priest_common",
        "crusader-blessings",
        "priest-protection",
        "elementalist",
        "job",
        "throw",
        "dungeon-monster-objects",
        "grappler",
        "common-skill",
        "character-action",
        "skill-quickslot",
        "personalcast",
    ] {
        a.mount(&format!("{pack}-resources.json"))?;
    }
    let mut font = Font::new(a.font()?)?;
    for &(item, kind, id, mobile) in cases {
        a.touch_controls = mobile;
        let mut retained = if mobile {
            crate::town::mobile::configure(2400, 1080);
            Canvas::mobile()?
        } else {
            Canvas::desktop()?
        };
        let load = |a: &Assets, seat| priest(a, seat, item, id);
        let (mut source, mut owner) = party_with_loadout(&mut a, 9, 1, load)?;
        let (mut peer, mut recipient) = party_with_loadout(&mut a, 10, 1, load)?;
        let c = load(&a, 9)?.0;
        source.view = ActorView::prepare(&mut a, &mut owner.player, c)?;
        for caster in [&mut owner, &mut peer.others[0].active] {
            assert_eq!(caster.player.weapon_sub_type(), kind, "装备 {item}");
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
        let initial_hp = owner.player.runtime.hp.value;
        let mut now = 110;
        let mut out = vec![];
        let mut touch = Support::default();
        touch.frame(&mut owner.player, now, &mut out)?;
        out.clear();
        if id == 21 {
            for (index, item) in owner.player.runtime.skills.skills[&21]
                .data
                .consume_items
                .iter()
                .enumerate()
            {
                owner.player.skill_environment.inventory.observe(&Item {
                    slot: (73 + index).try_into()?,
                    id: item.item.try_into()?,
                    additional: item
                        .first_level_amount
                        .max(item.maximum_level_amount)
                        .try_into()?,
                    ..Default::default()
                });
            }
        }
        touch.start(&mut owner.player, id.into());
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
                    "",
                )?;
            }
            if owner.player.runtime.personal_cast().is_some() {
                assert_ne!(id, 52);
                if id == 21 {
                    assert!(!owner.player.usage.use_counts.contains_key(&21));
                    assert!(!owner.player.runtime.skills.skills[&21].is_in_cool_time(now));
                    assert!(owner.player.shortcut_status(21, 0).reason.is_none());
                }
                picture(
                    &source,
                    &mut owner,
                    &mut touch,
                    &mut a,
                    &mut font,
                    &mut retained,
                    "select",
                    "",
                )?;
                touch.direction(TouchPhase::Moved, [60, 0]);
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
            assert!(now < 3000, "施放 {id} 超时");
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
            "",
        )?;
        recipient.player.runtime.resources.now_ms = now;
        out.extend(owner.drain_notifications());
        let messages = if mobile && id != 10 {
            at_spitfire_support::lost_support_packet(out)?
        } else {
            udp(out)?
        };
        let mut states = vec![];
        let mut used = false;
        for msg in messages {
            if msg.opcode == SET_STATE {
                states.push(SetStatePacket::decode_body(&msg.body)?.arguments);
            }
            if id == 21 && msg.opcode == USE_SKILL {
                let packet = UseSkillPacket::decode_body(&msg.body)?;
                assert!(!used);
                assert_eq!(packet.skill, id);
                assert_eq!(
                    i32::from(packet.level),
                    owner.player.runtime.skills.skills[&21].level
                );
                assert_eq!(
                    Some([packet.network_id, packet.object_id]),
                    owner.player.runtime.network_identity
                );
                used = true;
            }
            assert!(peer.receive(9, msg, &mut recipient, &a.pvf)?);
            if id == 21 && !states.last().is_some_and(|args| args.first() == Some(&1)) {
                // 19h、05h 准备和选人均不能提早提交次数或冷却。
                let copy = &peer.others[0].active.player;
                assert!(!copy.usage.use_counts.contains_key(&21));
                assert!(!copy.runtime.skills.skills[&21].is_in_cool_time(now));
            }
        }
        if id == 21 {
            assert!(used);
        }
        assert_eq!(states[0][2], i32::from(id));
        if id == 10 {
            assert_eq!(&states[0][5..8], &[3, 4, 4]);
            assert_eq!(states.len(), 2);
            assert_eq!(states[1], [1]);
            assert!(owner.player.runtime.hp.value < initial_hp);
            assert_eq!(
                owner.player.runtime.hp.value,
                peer.others[0].active.player.runtime.hp.value
            );
            assert!(peer.others[0].active.drain_notifications().is_empty());
            continue;
        }
        assert_eq!(&states[0][5..8], &[2, 4, 4]);
        if id == 52 {
            assert_eq!(states.len(), 2);
            assert_eq!(states[1], [1]);
        } else {
            assert_eq!(states[0].len(), 11);
            assert_eq!(states.len(), 3);
            assert_eq!(states[1], [2]);
            assert_eq!(states[2], [1, 10]);
        }
        if id == 21 {
            let caster = &mut owner.player;
            let skill = &caster.runtime.skills.skills[&21];
            let cd = skill.cool_time(-1, Some(&mut caster.skill_environment.owner()))?;
            assert_eq!(skill.remaining_cool_time(now), cd);
            assert_eq!(caster.shortcut_status(21, 0).reason, Some("cooldown"));
            let copy = &peer.others[0].active.player;
            assert!(!copy.runtime.skills.skills[&21].is_in_cool_time(now));
            for player in [&*caster, copy] {
                assert_eq!(player.usage.use_counts.get(&21), Some(&1));
                assert!(player.runtime.fountain_aura().is_none());
                assert!(!player.runtime.has_party_effect());
            }
            for member in [&recipient, &source.others[0].active] {
                assert!(member.player.runtime.fountain_aura().is_some());
                assert!(!member.player.usage.use_counts.contains_key(&21));
            }
            continue;
        }
        for actor in [&recipient, &source.others[0].active] {
            let r = &actor.player.runtime;
            let layers = |back| r.common_skills.blessing_visuals(back).count();
            let rows = r
                .status_changes(now)
                .filter_map(|(v, _, s)| s.is_none().then_some(v.kind))
                .collect::<Vec<_>>();
            match id {
                7 => assert_eq!(rows, [4]),
                53 => assert_eq!(rows, [31, 1, 3, 2]),
                51 => assert_eq!([layers(true), layers(false)], [1, 2]),
                55 => assert_eq!([layers(true), layers(false)], [0, 1]),
                52 => assert_eq!([layers(true), layers(false)], [1, 1]),
                _ => unreachable!(),
            }
        }
        for caster in [&mut owner, &mut peer.others[0].active] {
            let r = &mut caster.player.runtime;
            assert!(r.take_party_effect().is_none());
            assert!(
                !r.status_changes(now)
                    .any(|(_, _, s)| s == Some(i32::from(id)))
            );
            if matches!(id, 51 | 55) {
                assert_eq!(caster.player.usage.use_counts[&i32::from(id)], 1);
            }
        }
    }
    Ok(())
}

/// 四个真实方向均经技能环和摇杆选择。边界按下失败后取消触点，再向相同方向确认。
#[test]
fn priest_common_touch_directions() -> Result<()> {
    use dnf_game::jobs::player::PlayerCharacter;
    let archive = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (slot, delta) in [[0, -60], [60, 0], [0, 60], [-60, 0]]
        .into_iter()
        .enumerate()
    {
        let own = [0x111, 9];
        let peer = [0x111, 10];
        let mut actor = PlayerCharacter::load_job(&archive, 4, [300., 300., 0.], slot, 0, 60, 1)?;
        actor.runtime.network_identity = Some(own);
        actor.install_skills(&archive, &[[7, 1]])?;
        actor.update(0, &Default::default(), None)?;
        let pos = actor.runtime.position();
        let mut party = [
            (own, pos, 4),
            ([0x111, 11], pos, 2),
            ([0x111, 12], pos, 3),
            (peer, pos, 0),
        ];
        party.swap(slot, 3);
        actor.set_party_members(party);
        let mut touch = Support::default();
        touch.start(&mut actor, 7);
        let mut out = Vec::new();
        let mut now = 0;
        while actor.runtime.personal_cast().is_none() && now < 3000 {
            now += 10;
            touch.frame(&mut actor, now, &mut out)?;
        }
        let cast = actor.runtime.personal_cast().context("未打开方向选择")?;
        assert_eq!(cast.targets[[2, 1, 3, 0][slot]], Some((peer, 0)));
        party[slot].1[0] += cast.range;
        actor.set_party_members(party);
        touch.direction(TouchPhase::Moved, delta);
        touch.frame(&mut actor, now + 10, &mut out)?;
        assert!(!actor.runtime.has_party_effect());
        touch.direction(TouchPhase::Cancelled, [0, 0]);
        touch.frame(&mut actor, now + 20, &mut out)?;
        assert!(actor.runtime.personal_cast().is_some());
        party[slot].1[0] -= 1;
        actor.set_party_members(party);
        touch.direction(TouchPhase::Moved, delta);
        touch.frame(&mut actor, now + 30, &mut out)?;
        touch.direction(TouchPhase::Ended, [0, 0]);
        assert_eq!(
            actor
                .runtime
                .take_party_effect()
                .context("未确认方向")?
                .target,
            peer
        );
        assert!(!actor.runtime.has_party_effect());
    }
    Ok(())
}
