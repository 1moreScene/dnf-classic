//! 洛兰两席使用触控技能环和原定点对象，比较桌面及手机宽屏的整帧、增量和局部裁剪。
use super::*;
use crate::{canvas::Canvas, touch_pad::Support};
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, SET_STATE, SetStatePacket};

/// 取真实 OBJ 所在屏幕区域，角色施放结束后仍按 OBJ 自身位置裁剪。
fn sample(
    room: &DungeonScene,
    owner: &ActiveCharacter,
    a: &mut Assets,
    font: &mut Font,
    retained: &mut Canvas,
    key: u8,
    phase: &str,
) -> Result<()> {
    let mut scene = room.scene(a, font, owner)?;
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
    assert!(full.pixels == retained.pixels, "{key} {phase}");
    let pos = owner
        .player
        .objects
        .instances
        .first()
        .map(|o| o.position())
        .unwrap_or_else(|| owner.player.runtime.position());
    let [x, y] = room.world.screen_position(pos, Layer::Normal);
    let left = (x - 135).clamp(
        -full.ime_origin_x(),
        full.width as i32 - full.ime_origin_x() - 270,
    );
    let top = (y - 196).clamp(0, 240);
    crate::dungeon::wide_effects_test::check_region(
        &mut scene,
        a,
        font,
        &full,
        [left, top, 270, 240],
    )?;
    if let Some(dir) = std::env::var_os("DNF_PRIEST_AREA_FRAMES") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir)?;
        full.save(&dir.join(format!("{key}-{}-{phase}.png", full.width)))?;
    }
    Ok(())
}

/// 触控首环上划释放，05h、15h 在真实可靠队列经过重传与去重，再进入另一间同图副本。
#[test]
fn priest_area_party_touch() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut a = Assets::open(&root)?;
    for pack in [
        "equipment-apc",
        "career",
        "character-effects",
        "priest_common",
        "priest_area",
        "common-skill",
        "character-action",
        "skill-quickslot",
        "personalcast",
    ] {
        a.mount(&format!("{pack}-resources.json"))?;
    }
    let mut font = Font::new(a.font()?)?;
    for (item, id, mobile) in [
        (35001, 64, false),
        (36200, 99, false),
        (0, 64, true),
        (35300, 99, true),
    ] {
        a.touch_controls = mobile;
        let mut retained = if mobile {
            crate::town::mobile::configure(2400, 1080);
            Canvas::mobile()?
        } else {
            Canvas::desktop()?
        };
        let load = |a: &Assets, seat| priest_common::priest(a, seat, item, id);
        let (mut source, mut owner) = party_with_loadout(&mut a, 9, 1, load)?;
        let (mut peer, mut other) = party_with_loadout(&mut a, 10, 1, load)?;
        let role = load(&a, 9)?.0;
        source.view = ActorView::prepare(&mut a, &mut owner.player, role)?;
        for caster in [&mut owner, &mut peer.others[0].active] {
            caster.player.runtime.resources.facing = if mobile {
                MovementDirection::Left
            } else {
                MovementDirection::Right
            };
        }
        for (room, local) in [(&mut source, &mut owner), (&mut peer, &mut other)] {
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
        let mut now = 110;
        let mut out = vec![];
        let mut touch = Support::default();
        touch.frame(&mut owner.player, now, &mut out)?;
        out.clear();
        touch.start(&mut owner.player, id.into());
        while owner.player.objects.instances.is_empty() {
            now += 10;
            touch.frame(&mut owner.player, now, &mut out)?;
            if now == 120 {
                sample(
                    &source,
                    &owner,
                    &mut a,
                    &mut font,
                    &mut retained,
                    id,
                    "prepare",
                )?;
            }
            assert!(now < 3000, "施放 {id} 超时");
        }
        owner.player.objects.publish_creations(0, &mut out)?;
        // 实际回环交换同一次施法的状态和对象，触控组另用丢首包的时序再对照一次。
        let messages = priest_common::udp(out)?;
        if mobile {
            assert_eq!(
                at_spitfire_support::lost_support_packet(messages.clone())?,
                messages
            );
        }
        other.player.runtime.resources.now_ms = now;
        let mut states = vec![];
        let mut created = 0;
        for msg in messages {
            if msg.opcode == SET_STATE {
                states.push(SetStatePacket::decode_body(&msg.body)?.arguments);
            }
            if msg.opcode == CREATE_PASSIVE_OBJECT {
                created += 1;
            }
            assert!(peer.receive(9, msg, &mut other, &a.pvf)?);
        }
        assert_eq!(created, 1);
        assert_eq!(states.len(), 2);
        assert_eq!(states[0][2], i32::from(id));
        assert_eq!(&states[0][5..8], &[2, 4, 4]);
        assert_eq!(states[1], [1]);
        let o = &owner.player.objects.instances[0];
        let mirror = &peer.others[0].active.player.objects.instances;
        assert_eq!(mirror.len(), 1);
        assert_eq!(o.position(), mirror[0].position());
        assert_eq!(o.network_identity(), mirror[0].network_identity());
        let duration = o
            .animation
            .as_ref()
            .unwrap()
            .clip
            .frames
            .iter()
            .map(|f| f.delay_ms)
            .sum::<i32>();
        let release = now;
        let mut middle = false;
        sample(
            &source,
            &owner,
            &mut a,
            &mut font,
            &mut retained,
            id,
            "release",
        )?;
        let mut expired = false;
        while now - release < 3000 {
            now += 10;
            touch.frame(&mut owner.player, now, &mut vec![])?;
            owner.player.objects.advance_on_map(
                now,
                owner.player.runtime.position(),
                true,
                Some(source.world.collision_map()),
            )?;
            if owner.player.objects.instances.is_empty() {
                sample(&source, &owner, &mut a, &mut font, &mut retained, id, "end")?;
                expired = true;
                break;
            }
            if !middle && now - release >= duration / 2 {
                sample(
                    &source,
                    &owner,
                    &mut a,
                    &mut font,
                    &mut retained,
                    id,
                    "contact",
                )?;
                middle = true;
            }
        }
        assert!(middle && expired);
    }
    Ok(())
}
