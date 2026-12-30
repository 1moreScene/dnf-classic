//! 男女神枪手互相支援。双方同一批状态到达后立即读取受援者的实际附加，不推进第二帧光环。
use super::*;
use crate::{canvas::Canvas, touch_pad::Support, window::TouchPhase};
use dnf_game::character::movement::MovementDirection;
use dnf_protocol::peer::{SET_STATE, SetStatePacket};

/// 两端各自从正式外观、职业战斗属性和技能列表创建角色。
fn gunner<const MALE: bool>(a: &Assets, actor: u16) -> Result<(Character, CharacterDetails)> {
    let (mut ch, mut d) = loadout(a, actor)?;
    let job = if (actor == 9) == MALE { 2 } else { 5 };
    ch.job = job;
    ch.growth = 0x14;
    ch.appearance = dnf_protocol::default_appearance(job)?;
    let slot = ch
        .appearance
        .iter_mut()
        .find(|entry| entry.slot == 9)
        .unwrap();
    slot.item = 31709;
    slot.look = 31709;
    let (_, doc) = dnf_pvf::character::Document::for_job(&a.pvf, job)?;
    d.stats = CharacterStats::new(AttributeRecord::for_level(&doc, 60, 4)?.wire(100))?;
    d.equipment.truncate(1);
    d.equipment[0].id = 31709;
    d.equipment[0].look = 31709;
    if actor == 9 {
        d.skills = vec![[38, 2], [82, 1]];
    }
    Ok((ch, d))
}

/// 使用个人施法的正式图标、头像与方向图。保留画面与整帧像素一致，结束时无残留。
fn picture(
    room: &DungeonScene,
    actor: &ActiveCharacter,
    assets: &mut Assets,
    font: &mut Font,
    retained: &mut Canvas,
    visible: bool,
) -> Result<()> {
    let mut scene = Scene::from_document(
        "at-spitfire-support",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        assets,
    )?;
    scene.enable_wide_preview();
    room.draw_personal_cast(&mut scene, assets, actor)?;
    for id in [
        "personal-cast-icon",
        "personal-cast-key-1",
        "personal-cast-key-2",
    ] {
        assert_eq!(scene.find(id).is_ok(), visible, "{id}");
    }
    let mut full = Canvas::desktop()?;
    assert_eq!((full.width, full.height), (854, 480));
    scene.render(assets, font, &mut full)?;
    retained.begin_frame();
    scene.render_frame(assets, font, retained)?;
    retained.finish_frame();
    assert!(full.pixels == retained.pixels);
    if visible {
        assert!(full.pixels.iter().any(|v| *v != full.pixels[0]));
        let [x, y] = room.world.screen_position(actor.player.runtime.position(), Layer::Normal);
        let left = (x - 90).clamp(-full.ime_origin_x(), full.width as i32 - full.ime_origin_x() - 180);
        crate::dungeon::wide_effects_test::check_region(
            &mut scene, assets, font, &full, [left, (y - 160).clamp(0, 300), 180, 180],
        )?;
        if let Some(dir) = std::env::var_os("DNF_AT_SPITFIRE_FRAMES") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir)?;
            let right = u8::from(actor.player.runtime.resources.facing == MovementDirection::Right);
            let job = actor.player.skill_environment.job;
            full.save(&dir.join(format!("82-854-{right}-job{job}-selection.png")))?;
        }
    }
    Ok(())
}

/// 一次性送达准备、选人、出手三个 05h。NUDP 数据报重复投递，受援者只收到一次附加。
#[test]
fn at_spitfire_support_party() -> Result<()> {
    support_pair::<false>()
}

/// 男枪的 82 只参与选人。女枪未学习 82 也可接受男枪的 38。
#[test]
fn gunner_spitfire_support_party() -> Result<()> {
    support_pair::<true>()
}

/// 同一套触控、接收和重绘检查按双方职业互换发起人。
fn support_pair<const MALE: bool>() -> Result<()> {
    let gunner = gunner::<MALE>;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut a = Assets::open(&root)?;
    for pack in [
        "gunner-skill-resources.json",
        "gunner-spitfire-resources.json",
        "at_spitfire-resources.json",
        "common-skill-resources.json",
        "character-action-resources.json",
        "skill-quickslot-resources.json",
        "personalcast-resources.json",
    ] {
        a.mount(pack)?;
    }
    let mut font = Font::new(a.font()?)?;
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        let (mut source, mut owner) = party_with_loadout(&mut a, 9, 1, gunner)?;
        let (mut peer, mut recipient) = party_with_loadout(&mut a, 10, 1, gunner)?;
        let ch = gunner(&a, 9)?.0;
        source.view = ActorView::prepare(&mut a, &mut owner.player, ch)?;
        for p in [&mut owner.player, &mut peer.others[0].active.player] {
            let s = p.runtime.skills.skills.get_mut(&38).unwrap();
            s.data.level_info[1][1] = 3175;
            p.runtime.resources.facing = facing;
        }
        for (room, active) in [(&mut source, &mut owner), (&mut peer, &mut recipient)] {
            let [x, y] = room.world.ground_position([420, 340]);
            for p in [&mut active.player, &mut room.others[0].active.player] {
                assert!(p.runtime.teleport(room.world.collision_map(), [x, y, 0]));
            }
            room.update_auras(active, &a.pvf, 100)?;
        }
        let mut retained = Canvas::desktop()?;
        let mut touch = Support::default();
        let mut out = vec![];
        touch.frame(&mut owner.player, 110, &mut out)?;
        out.clear();
        touch.start(&mut owner.player, 38);
        let mut now = 110;
        while owner.player.runtime.personal_cast().is_none() && now < 3000 {
            now += 10;
            touch.frame(&mut owner.player, now, &mut out)?;
            if now == 120 {
                picture(&source, &owner, &mut a, &mut font, &mut retained, false)?;
            }
        }
        picture(&source, &owner, &mut a, &mut font, &mut retained, true)?;
        touch.direction(TouchPhase::Moved, [60, 0]);
        now += 10;
        touch.frame(&mut owner.player, now, &mut out)?;
        source.deliver_party_effects(&mut owner, 9)?;
        picture(&source, &owner, &mut a, &mut font, &mut retained, false)?;
        recipient.player.runtime.resources.now_ms = now;
        let mut states = vec![];
        let delivered = if facing == MovementDirection::Left {
            lost_support_packet(out)?
        } else {
            transfer(0, out)?
        };
        for message in delivered {
            if message.opcode == SET_STATE {
                states.push(SetStatePacket::decode_body(&message.body)?.arguments);
            }
            assert!(peer.receive(9, message, &mut recipient, &a.pvf)?);
        }
        assert_eq!(states.len(), 3);
        assert_eq!(states[0].len(), 11);
        assert_eq!(states[1], [2]);
        assert_eq!(states[2], [1, 10]);
        for target in [&recipient, &source.others[0].active] {
            let durations = target
                .player
                .runtime
                .common_skills
                .timed_statuses(now)
                .filter_map(|(skill, ms, _)| (skill == 38).then_some(ms))
                .collect::<Vec<_>>();
            assert_eq!(durations, [3175]);
        }
        for caster in [&mut owner, &mut peer.others[0].active] {
            assert!(caster.player.runtime.take_party_effect().is_none());
            assert!(
                !caster
                    .player
                    .runtime
                    .common_skills
                    .timed_statuses(now)
                    .any(|(id, _, _)| id == 38)
            );
        }
    }
    Ok(())
}

/// 第一份 05h 聚合包在途中滞留，重发先到且 ACK 丢失。旧包后到只确认，不再给角色第二份状态。
pub(super) fn lost_support_packet(messages: Vec<PeerMessage>) -> Result<Vec<PeerMessage>> {
    use dnf_protocol::nudp::RESEND_MS;
    let mut source = NUDPCore::new(0)?;
    let mut peer = NUDPCore::new(1)?;
    source.register(1)?;
    peer.register(0)?;
    for m in &messages {
        assert!(source.send(1, &m.encode(), true, 0)?.is_empty());
    }
    let at = FLUSH_MS + 1;
    let initial = source.update(at)?;
    assert_eq!(initial.len(), 1);
    assert!(source.update(at + RESEND_MS)?.is_empty());
    assert_eq!(peer.drain().count(), 0);
    let resent = source.update(at + RESEND_MS + 1)?;
    assert_eq!(resent.len(), 1);
    assert!(!peer.receive(0, &resent[0].1)?.is_empty());
    let result = peer
        .drain()
        .map(|(_, m)| PeerMessage::decode(&m))
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(result, messages);
    let ack = peer.receive(0, &initial[0].1)?;
    assert_eq!(peer.drain().count(), 0);
    source.receive(1, &ack)?;
    assert!(source.update(at + 2 * RESEND_MS + 2)?.is_empty());
    Ok(result)
}
