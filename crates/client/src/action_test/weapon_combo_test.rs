//! 里·鬼剑术的 19h 先于 05h 到达。逐段检查本机、观察席和离屏画布。
use super::*;
use dnf_game::character::{state::CharacterState, weapon::SwordmanWeapon::*};
use dnf_game::jobs::constants::swordman::WEAPON_COMBO;
use dnf_protocol::peer::{ObjectMessage, SET_STATE, USE_SKILL};

/// 78FD9F 每段使用技能，77DAE9 清除取消残影，原有武器附层和末段霸体仍可参与绘制。
#[test]
fn weapon_combo_cancel_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let mut game = ActionTest::load(&mut assets, 0)?;
    let position = game.actor.runtime.position().map(|v| v as f32);
    let mut character = game.appearance.character.clone();
    character.level = 60;
    character.growth = 1;
    let owner = [0x111, 23];
    // EQU 的 [sub type] 与 DEA0E8 的五种段数。钝器两次使用同一动作，仍分别接收通知。
    for (kind, item, count) in [
        (ShortSword, 27000, 3),
        (Katana, 27600, 4),
        (Blunt, 27900, 4),
        (GreatSword, 27300, 2),
        (LightSword, 28205, 3),
    ] {
        character
            .appearance
            .iter_mut()
            .find(|a| a.slot == 9)
            .unwrap()
            .item = item;
        for facing in [MovementDirection::Left, MovementDirection::Right] {
            let make = |remote: bool| -> Result<PlayerCharacter> {
                let mut p =
                    PlayerCharacter::load_level(&assets.pvf, position, kind.index(), 0, 60, 1)?;
                p.install_skills(&assets.pvf, &[[WEAPON_COMBO as u8, 1]])?;
                p.runtime.network_identity = Some(owner);
                p.runtime.controlling = !remote;
                p.runtime.physics.locally_controlled = !remote;
                p.runtime.resources.facing = facing;
                Ok(p)
            };
            game.actor = make(false)?;
            let mut peer = make(true)?;
            game.appearance =
                TestAppearance::prepare(&mut assets, &mut game.actor, character.clone())?;
            let entries = &mut game.actor.runtime.skill_input.entries;
            let slot = entries
                .iter()
                .position(|s| *s == Some(WEAPON_COMBO))
                .unwrap();
            entries.swap(0, slot);
            let mut keys = BindingInputContext::default();
            let mut retained = Canvas::desktop()?;
            assert_eq!([retained.width, retained.height], [854, 480]);
            let mut press = true;
            let mut stage = 0;
            let mut previous = None;
            for now in (10..=4000).step_by(10) {
                let p = &mut game.actor;
                let bindings = &mut p.skill_environment.bindings;
                keys.primary.set_key(bindings.shortcuts[0], press);
                let held = bindings.sample(&mut keys, &mut p.runtime, true);
                p.update(now, &held, None)?;
                peer.update(now, &Default::default(), None)?;
                let mut messages = Vec::new();
                p.apply_notifications(Some(&mut messages))?;
                if press {
                    assert_eq!(
                        messages.iter().map(|m| m.opcode).collect::<Vec<_>>(),
                        [USE_SKILL, SET_STATE]
                    );
                    stage += 1;
                }
                for msg in messages {
                    let packet = ObjectMessage::decode(&msg, [0; 2], owner, |_| None)?.unwrap();
                    assert!(peer.receive_object(
                        packet,
                        0,
                        game.world.collision_map(),
                        &mut None
                    )?);
                }
                let done = p.runtime.action.state == CharacterState::Standing;
                for actor in [&mut *p, &mut peer] {
                    actor.advance_particles(&assets.pvf)?;
                    assert!(
                        actor.effects.body.cancel_frame(now).is_none(),
                        "{kind:?} {facing:?} {now}"
                    );
                    if done {
                        assert_eq!(actor.runtime.action.state, CharacterState::Standing);
                    } else {
                        assert_eq!(actor.attack_state_code(), WEAPON_COMBO);
                        assert_eq!(actor.runtime.action.attack_index, stage - 1);
                    }
                    if press && (kind == LightSword || stage == count) {
                        assert!(actor.effects.animations.iter().any(|layer| layer.attached));
                    }
                }
                press = !press
                    && stage < count
                    && p.runtime.skills.skills[&WEAPON_COMBO].enabled_for_state;
                let frame = (stage, p.runtime.command_context(None).animation_frame);
                if !done && previous == Some(frame) {
                    continue;
                }
                previous = Some(frame);
                let mut scene = game.scene(&mut assets, &mut font)?;
                // 宽屏画布自动保留绘制指令。每张对照帧另建画布，只有实时回放沿用上一帧。
                let mut full = Canvas::desktop()?;
                scene.render(&mut assets, &mut font, &mut full)?;
                retained.begin_frame();
                scene.render_frame(&mut assets, &mut font, &mut retained)?;
                retained.finish_frame();
                assert!(full.pixels == retained.pixels, "{kind:?} {facing:?} {now}");
                if done {
                    break;
                }
            }
            assert_eq!(stage, count, "{kind:?} {facing:?}");
            assert_eq!(game.actor.runtime.action.state, CharacterState::Standing);
        }
    }
    Ok(())
}
