//! 宠物场地的施放、图层、命中与回收走实际副本时钟和角色按键。
use super::*;
use dnf_game::character::equipment_effects::AuraActor;

/// 一次普通蓄力或完整两段蓄力后施放，检查运行时替换的 ANI 能在宽屏渲染。
#[test]
fn creature_field_and_impact() -> Result<()> {
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    let mut font = Font::new(assets.font()?)?;
    let mut audio = SceneAudio::default();
    let mut canvas = Canvas::desktop()?;
    let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
    let owner = active.actor_id;
    // 出生点贴近右下边界，将测试角色移到场地中间，左右朝向均须看到场地的中心。
    active.player.runtime.physics.axes[0].position -= 250.;
    active.player.runtime.physics.axes[1].position -= 90.;
    let mut start = 0;
    for (id, tier, expected) in [
        (63062, 1, stat::PHYSICAL_CRITICAL),
        (63064, 1, stat::MAGICAL_CRITICAL),
        (63066, 0, stat::STRENGTH),
        (63068, 0, stat::INTELLIGENCE),
        (63070, 1, stat::HP_MAX),
    ] {
        active.player.runtime.resources.facing = if matches!(id, 63064 | 63068) {
            MovementDirection::Left
        } else {
            MovementDirection::Right
        };
        let mut ui = equipped(&assets, owner, id)?;
        room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, start)?;
        let info = &room.creatures[&owner].info;
        let at = start + info.recovery[..=tier].iter().sum::<i32>();
        let mut observed = false;
        let mut active_since = None;
        let mut sustained = false;
        let mut done = false;
        for now in (at..=at + 31_000).step_by(40) {
            let held = if now == at {
                [LogicalKey::Creature as i32].into()
            } else {
                Default::default()
            };
            active.player.runtime.checker.update(now, &held)?;
            room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, now)
                .with_context(|| format!("creature {id} tick {now}"))?;
            let pet = room.creatures.get_mut(&owner).unwrap();
            if now == at {
                assert!(pet.casting(), "{id}");
                assert_eq!(pet.attack.tier, tier);
            }
            if !pet.casting() {
                done = true;
                start = now + 1;
                break;
            }
            let mut capture = false;
            if !observed && let Some(field) = pet.aura.as_mut().filter(|a| a.launched) {
                let me = AuraActor {
                    identity: [0x111, owner],
                    position: pet.follow.position(),
                    team: 0,
                    excluded: false,
                };
                let point = AuraActor {
                    identity: [CREATURE_NETWORK, owner],
                    ..me
                };
                let far = AuraActor {
                    position: [me.position[0] + field.diameter + 1, me.position[1], 0],
                    ..me
                };
                let mut out = vec![];
                for (delta, target, inside) in [
                    (0, me, true),
                    (249, far, true),
                    (250, far, false),
                    (500, me, true),
                ] {
                    out.clear();
                    field.project(
                        &mut room.combat.battle,
                        now + delta,
                        point,
                        &[target],
                        &mut out,
                    )?;
                    assert_eq!(
                        out.iter()
                            .any(|(identity, c)| *identity == me.identity && c.kind == expected),
                        inside,
                        "{id} {delta}"
                    );
                }
                capture = true;
            }
            if id == 63070 && pet.attack.landed {
                assert_eq!(
                    active
                        .player
                        .objects
                        .instances
                        .iter()
                        .filter(|o| o.definition.index == 60032)
                        .count(),
                    1
                );
                capture = !observed;
            }
            if capture {
                active_since = Some(now);
            }
            let middle = !sustained && id != 63070 && active_since.is_some_and(|t| now - t >= 640);
            if capture || middle {
                let mut scene = room.scene(&mut assets, &mut font, &active)?;
                scene.render(&mut assets, &mut font, &mut canvas)?;
                if let Some(dir) = std::env::var_os("DNF_CREATURE_UI_SCREEN_DIR") {
                    let phase = if middle { "-active" } else { "" };
                    canvas.save(&Path::new(&dir).join(format!("field-{id}{phase}.png")))?;
                }
                observed = true;
                sustained |= middle;
            }
        }
        assert!(id == 63070 || sustained, "{id}");
        assert!(done && observed, "{id} done={done} observed={observed}");
        assert!(room.creatures[&owner].aura.is_none());
    }
    Ok(())
}
