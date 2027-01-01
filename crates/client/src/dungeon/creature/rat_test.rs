//! 使用真实 CRE 动作、点心 STK 和宽屏画布验证 CNRatCreature 的末帧结算。
use super::*;
use crate::{audio::SceneAudio, canvas::Canvas, font::Font};
use std::path::Path;

/// 选择可复核的全局种子，使本次实际的 92B830 落在给定区间。
fn draw_in(assets: &mut Assets, range: std::ops::RangeInclusive<u32>) -> Result<()> {
    let seed = (0..)
        .find(|&seed| {
            let value = dnf_game::random::SeededRandom { seed }.next_value() % 100_000;
            range.contains(&value)
        })
        .context("missing draw")?;
    assets.particle_random.clock = || 0;
    assets.particle_random.state.borrow_mut().seed = seed;
    Ok(())
}

/// 两种宠物都抽中超级点心，核对属性变化、附加动作和图标。
#[test]
fn creature_snack_motion() -> Result<()> {
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    let mut font = Font::new(assets.font()?)?;
    let mut audio = SceneAudio::default();
    let mut canvas = Canvas::desktop()?;
    for (item, stat) in [(63050, "[physical attack]"), (63052, "[magical attack]")] {
        let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
        let owner = active.actor_id;
        let mut ui = tests::equipped(&assets, owner, item)?;
        room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, 0)?;
        let pet = &room.creatures[&owner];
        let t = pet.info.recovery[0];
        let ani = assets.game_animation(&pet.info.motions[3])?;
        let release =
            t + ani.duration_ms() - ani.frames.last().context("missing rat motion")?.delay_ms;
        draw_in(&mut assets, 80_001..=85_000)?;
        let before = active.player.runtime.attributes.integer(stat)?;
        for now in [
            t,
            release - 1,
            release,
            release + 1,
            release + 301,
            release + 950,
            release + 3000,
        ] {
            let keys = if now == t {
                [LogicalKey::Creature as i32].into()
            } else {
                Default::default()
            };
            active.player.runtime.resources.now_ms = now;
            active.player.runtime.checker.update(now, &keys)?;
            room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, now)?;
            assert_eq!(
                active.player.runtime.attributes.integer(stat)?,
                before + if now < release { 0 } else { 30 }
            );
            if now == release {
                assert_eq!(room.creatures[&owner].extra, Some((5, None)));
                let mut scene = room.scene(&mut assets, &mut font, &active)?;
                scene.find(&format!("creature-snack-{owner}"))?;
                scene.find(&format!("creature-snack-super-{owner}"))?;
                scene.render(&mut assets, &mut font, &mut canvas)?;
            }
        }
        assert!(room.creatures[&owner].extra.is_none());
        assert!(
            room.creatures
                .get_mut(&owner)
                .unwrap()
                .take_snack()
                .is_none()
        );
        assert!(room.commands.is_empty());
        // 05h 只允许该物种的点心。18h 可以先于对端动画到达，另一张表及重复包都不得取得许可。
        let pet = room.creatures.get_mut(&owner).unwrap();
        let (valid, other) = if item == 63050 {
            (7313, 7318)
        } else {
            (7318, 7313)
        };
        assert!(!pet.accept_snack(&active.catalog, &assets.pvf, valid)?);
        pet.expect_snack(0);
        assert!(!pet.accept_snack(&active.catalog, &assets.pvf, other)?);
        assert!(pet.accept_snack(&active.catalog, &assets.pvf, valid)?);
        assert!(!pet.accept_snack(&active.catalog, &assets.pvf, valid)?);
    }
    Ok(())
}

/// 两席刻意抽到不同点心。重投 05h 和 18h 后，只认主人发出的效果，旁观者不代发物品。
#[test]
fn creature_snack_party() -> Result<()> {
    use crate::dungeon::equipment::tests::{loadout, party_with_loadout, transfer};
    use dnf_protocol::{
        peer::{SET_STATE, USE_ITEM, UseItemPacket},
        player::PublicProfile,
    };
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.title_overrides.set_profile(
        9,
        PublicProfile {
            creature_item: 63050,
            creature_alive: true,
            ..Default::default()
        },
    );
    let party = |assets: &Assets, id: u16| {
        let (actor, mut details) = loadout(assets, id)?;
        if id == 9 {
            let mut item = details.equipment[0].clone();
            item.slot = 19;
            item.id = 63050;
            item.additional = 1;
            details.equipment.push(item);
            details.creature_level = 50;
        }
        Ok((actor, details))
    };
    let (mut source, mut owner) = party_with_loadout(&mut assets, 9, 0, party)?;
    let (mut peer, mut other) = party_with_loadout(&mut assets, 10, 0, party)?;
    let mut ui = tests::equipped(&assets, 9, 63050)?;
    let mut observer = crate::game_ui::GameUi::default();
    let mut audio = SceneAudio::default();
    source.advance_creatures(&mut assets, &mut owner, &mut ui, &mut audio, 0)?;
    peer.advance_creatures(&mut assets, &mut other, &mut observer, &mut audio, 0)?;
    let pet = &source.creatures[&9];
    let t = pet.info.recovery[0];
    let ani = assets.game_animation(&pet.info.motions[3])?;
    let release = t + ani.duration_ms() - ani.frames.last().context("missing rat motion")?.delay_ms;
    let stat = "[physical attack]";
    let before = peer.others[0]
        .active
        .player
        .runtime
        .attributes
        .integer(stat)?;
    let mut packets = Vec::new();
    for now in [t, release, release + 1] {
        let keys = if now == t {
            [LogicalKey::Creature as i32].into()
        } else {
            Default::default()
        };
        owner.player.runtime.resources.now_ms = now;
        other.player.runtime.resources.now_ms = now;
        peer.others[0].active.player.runtime.resources.now_ms = now;
        owner.player.runtime.checker.update(now, &keys)?;
        if now == t {
            draw_in(&mut assets, 80_001..=85_000)?;
        }
        source.advance_creatures(&mut assets, &mut owner, &mut ui, &mut audio, now)?;
        let messages = std::mem::take(&mut source.outgoing)
            .into_iter()
            .filter(|m| m.kind == 2 && matches!(m.opcode, SET_STATE | USE_ITEM))
            .collect();
        for message in transfer(0, messages)? {
            packets.push(message.opcode);
            if message.opcode == USE_ITEM {
                let packet = UseItemPacket::decode_body(&message.body)?;
                assert_eq!((packet.item, packet.time), (7317, release as u32));
                assert!(peer.receive(9, message.clone(), &mut other, &assets.pvf)?);
                assert!(!peer.receive(9, message, &mut other, &assets.pvf)?);
            } else {
                assert!(peer.receive(9, message, &mut other, &assets.pvf)?);
            }
        }
        if now == t {
            draw_in(&mut assets, 0..=20_000)?;
        }
        peer.advance_creatures(&mut assets, &mut other, &mut observer, &mut audio, now)?;
        assert!(peer.outgoing.iter().all(|m| m.opcode != USE_ITEM));
        assert_eq!(
            peer.others[0]
                .active
                .player
                .runtime
                .attributes
                .integer(stat)?,
            before + if now < release { 0 } else { 30 }
        );
    }
    assert_eq!(packets, [SET_STATE, USE_ITEM]);
    assert_eq!(source.creatures[&9].extra, Some((5, None)));
    assert_eq!(peer.creatures[&9].extra, Some((1, None)));
    Ok(())
}
