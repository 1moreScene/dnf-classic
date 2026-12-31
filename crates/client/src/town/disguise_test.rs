/// 逐个读取原版物品。覆盖初见其他玩家、同一身份重发、转向和跨区域后计时。
#[cfg(all(test, not(mobile_platform)))]
#[test]
fn town_disguise() -> Result<()> {
    use crate::{canvas::Canvas, font::Font};
    use dnf_game::character::movement::MovementDirection;
    use dnf_protocol::{
        Character, Frame, USERINFO,
        player::CurrentCharacterInfo,
        town::{AreaState, USER_AREA},
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for bundle in [
        "character",
        "appearance",
        "job",
        "town",
        "town-player",
        "town-object",
        "town-area",
    ] {
        assets.mount(&format!("{bundle}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    super::mobile::configure_desktop();
    let mut canvas = Canvas::desktop()?;
    let entry = AreaState {
        actor_id: 1,
        town: 1,
        area: 0,
        position: [785, 158],
        direction: 5,
    };
    let actor = Character {
        slot: 0,
        name: "剑士".into(),
        job: 0,
        growth: 0,
        level: 48,
        pvp_grade: 0,
        appearance: dnf_protocol::default_appearance(0)?,
    };
    let mut town = TownScene::enter(&mut assets, entry.clone())?;
    town.prepare_player(&mut assets, &actor)?;
    let catalog = assets.equipment()?;
    let mut counts = [0, 0];
    for item in catalog.1.stackables.values().filter_map(|stk| stk.disguise) {
        let target = dnf_game::inventory::disguise_target(item);
        let notify = |actor_id, appearance| -> Result<Frame> {
            Ok(Frame {
                kind: 0,
                opcode: USERINFO,
                body: CurrentCharacterInfo::town_body(
                    actor_id,
                    &actor,
                    &actor.appearance,
                    100,
                    0,
                    (0, 0),
                    appearance,
                )?,
            })
        };
        let frame = notify(1, target)?;
        town.start_disguise_timer(20, item.seconds);
        town.receive(&mut assets, &frame, 0)?;
        town.receive(&mut assets, &frame, 0)?;
        town.receive(&mut assets, &notify(2, target)?, 0)?;
        if town.players.is_empty() {
            let other = AreaState {
                actor_id: 2,
                position: [685, 158],
                ..entry.clone()
            };
            town.receive(
                &mut assets,
                &Frame {
                    kind: 0,
                    opcode: USER_AREA,
                    body: other.body(),
                },
                0,
            )?;
        }
        assert_eq!(town.disguise(), target);
        assert_eq!(
            town.players[&2].effects.costume.as_ref().unwrap().target,
            target
        );
        counts[usize::from(!item.npc)] += 1;
        let mut plays = 0;
        for moving in [false, true] {
            if item.npc && moving {
                continue;
            }
            town.motion.moving = moving;
            town.players.get_mut(&2).unwrap().motion.moving = moving;
            for facing in [MovementDirection::Left, MovementDirection::Right] {
                town.motion.facing = facing;
                let mut scene = town.scene_with_character(&mut assets, &mut font, &actor)?;
                assert_eq!(scene.town_bodies.len(), 2);
                assert!(scene.town_bodies.iter().all(|b| b.end == b.first + 1));
                town.advance_players(&mut scene)?;
                plays += scene
                    .audio
                    .drain()
                    .iter()
                    .filter(|cmd| {
                        matches!(cmd,
                    crate::audio::Command::Play { tag, .. } if tag == "HWANSU_OUT")
                    })
                    .count();
                scene.render_frame(&mut assets, &mut font, &mut canvas)?;
            }
        }
        assert_eq!(plays, 2);
        town.motion.moving = false;
        assert!(!town.cancel_disguise(&mut assets, 0, 300019)?);
        town.motion.moving = true;
        assert_eq!(town.cancel_disguise(&mut assets, 0, 300019)?, item.npc);
        if !item.npc {
            town.change_area(&mut assets, entry.clone())?;
            assert_eq!(town.disguise(), target);
            assert!(town.cancel_disguise(&mut assets, 0, 300020)?);
        }
        assert_eq!(town.disguise(), Disguise::None);
        assert!(!town.cancel_disguise(&mut assets, 0, 300021)?);
        town.motion.moving = false;
        if let Some(other) = town.players.get(&2) {
            assert_eq!(other.effects.costume.as_ref().unwrap().target, target);
            town.receive(&mut assets, &notify(2, Disguise::None)?, 0)?;
            assert!(town.players[&2].effects.costume.is_none());
        }
    }
    assert_eq!(counts, [5, 13]);
    Ok(())
}
