//! 魔法师持续附加、PTL 与独立施放图层的离屏回归。
use super::*;
use dnf_game::character::skill_use::SkillUseNotification;
use dnf_game::jobs::player::PlayerCharacter;

/// 正式地下城绘制器用双朝向比较起手、持续、收招及增益结束后的局部重绘。
#[test]
fn mage_buff_frames() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
        let position = active.player.runtime.position();
        let mut p =
            PlayerCharacter::load_job(&assets.pvf, 3, position.map(|v| v as f32), 4, 0, 60, 0)?;
        p.runtime.network_identity = Some([0x111, active.actor_id]);
        p.runtime.resources.facing = facing;
        p.install_skills(
            &assets.pvf,
            &[[2, 1], [29, 1], [37, 1], [15, 1], [16, 1], [18, 1], [28, 1]],
        )?;
        let mut ch = room.view.character.clone();
        ch.job = 3;
        ch.level = 60;
        ch.growth = 0;
        ch.appearance.clear();
        room.view = ActorView::prepare(&mut assets, &mut p, ch)?;
        let enter = |p: &mut PlayerCharacter, state, arguments| {
            p.receive_state(&StateRequest {
                state,
                arguments,
                priority: 1,
                sent: true,
            })
        };
        for skill in [2, 29, 37] {
            enter(&mut p, CharacterState::Buff, vec![skill])?;
            enter(&mut p, CharacterState::Standing, vec![])?;
        }
        for skill in [15, 16, 18] {
            p.receive_skill_use(&SkillUseNotification {
                skill,
                level: 1,
                remaining_mp: p.usage.mp.value,
                run_skill_hooks: true,
            })?;
        }
        active.player = p;
        let mut retained = Canvas::mobile()?;
        for now in [
            0, 100, 300, 400, 500, 780, 1200, 2300, 9100, 20000, 23000, 60020,
        ] {
            let p = &mut active.player;
            if now == 100 {
                enter(
                    p,
                    CharacterState::Casting,
                    vec![0, 0, 28, 300, 500, 2, 4, 4],
                )?;
            }
            if now == 400 {
                enter(p, CharacterState::Casting, vec![1])?;
            }
            if now == 2300 {
                enter(p, CharacterState::Standing, vec![])?;
            }
            if now == 23000 {
                p.receive_skill_use(&SkillUseNotification {
                    skill: 37,
                    level: 1,
                    remaining_mp: p.usage.mp.value,
                    run_skill_hooks: true,
                })?;
            }
            p.update(now, &Default::default(), None)?;
            p.advance_particles(&assets.pvf)?;
            if now == 500 {
                assert!(!p.objects.effects.is_empty());
            }
            if now == 60020 {
                assert!(p.objects.effects.is_empty());
                assert!(p.particles.particles.is_empty());
                assert!(!p.effects.animations.iter().any(|v| v.attached));
            }
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            let mut full = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut full)?;
            assert!(retained.pixels == full.pixels, "{facing:?} {now}");
        }
    }
    Ok(())
}

/// 每件 EQU 的外观通过正式 LAY 和动作表装载，龙牙从武器层取攻击框，两种朝向均核对局部绘制。
#[test]
fn mage_buff_frames_weapons() -> Result<()> {
    use dnf_game::jobs::mage::MageState;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
        let position = active.player.runtime.position();
        let mut retained = Canvas::mobile()?;
        let mut poses = Vec::new();
        for (kind, item) in [33023, 33324, 33622, 33925, 34236].into_iter().enumerate() {
            let mut p = PlayerCharacter::load_job(
                &assets.pvf,
                3,
                position.map(|v| v as f32),
                kind,
                0,
                60,
                4,
            )?;
            p.runtime.network_identity = Some([0x111, active.actor_id]);
            p.runtime.resources.facing = facing;
            p.install_skills(&assets.pvf, &[[4, 1], [12, 1]])?;
            let mut ch = room.view.character.clone();
            ch.job = 3;
            ch.level = 60;
            ch.growth = 4;
            ch.appearance = vec![dnf_protocol::Appearance {
                slot: 9,
                item,
                look: 0,
                attribute: 0,
                enchant: 0,
            }];
            room.view = ActorView::prepare(&mut assets, &mut p, ch)?;
            p.receive_state(&StateRequest {
                state: CharacterState::for_job(MageState::Thrust),
                arguments: vec![4],
                priority: 1,
                sent: true,
            })?;
            active.player = p;
            for now in [0, 70, 140, 210, 360, 620] {
                active.player.update(now, &Default::default(), None)?;
                active.player.apply_local_notifications()?;
                let mut scene = room.scene(&mut assets, &mut font, &active)?;
                retained.begin_frame();
                scene.render_frame(&mut assets, &mut font, &mut retained)?;
                retained.finish_frame();
                let mut full = Canvas::mobile()?;
                scene.render(&mut assets, &mut font, &mut full)?;
                assert!(retained.pixels == full.pixels, "{item} {facing:?} {now}");
                if now == 140 {
                    assert!(
                        !poses.contains(&full.pixels),
                        "重复的武器帧 {item} {facing:?}"
                    );
                    poses.push(full.pixels);
                }
            }
        }
    }
    Ok(())
}

/// 正式施法时钟、独立 OBJ、换段附层与空放消失特效的双朝向离屏验证。
#[test]
fn mage_buff_frames_projectiles() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        for (skill, prepare, motion) in [(16, 500, 3), (18, 600, 0)] {
            let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
            let mut position = active.player.runtime.position();
            position[0] = room.world.collision_map().columns() as i32 * 8;
            room.world.follow_world([position[0], position[1]]);
            let mut p =
                PlayerCharacter::load_job(&assets.pvf, 3, position.map(|v| v as f32), 4, 0, 60, 0)?;
            p.runtime.network_identity = Some([0x111, active.actor_id]);
            p.runtime.resources.facing = facing;
            p.install_skills(&assets.pvf, &[[skill as u8, 1]])?;
            let mut ch = room.view.character.clone();
            ch.job = 3;
            ch.level = 60;
            ch.growth = 0;
            ch.appearance.clear();
            room.view = ActorView::prepare(&mut assets, &mut p, ch)?;
            let cast = |p: &mut PlayerCharacter, arguments| {
                p.receive_state(&StateRequest {
                    state: CharacterState::Casting,
                    arguments,
                    priority: 1,
                    sent: true,
                })
            };
            // 准备阶段按观察席的状态推进，避免无键盘输入触发提前松键。出手后由控制席运行 PTL。
            p.runtime.controlling = false;
            cast(
                &mut p,
                vec![0, 0, skill, prepare, 600, motion, 4, 4, 1000, 1000, -1, 800],
            )?;
            active.player = p;
            let release = prepare + 800;
            let mut retained = Canvas::mobile()?;
            let (mut flight, mut disappear) = (false, false);
            for now in (0..=5400).step_by(20) {
                let p = &mut active.player;
                p.update(now, &Default::default(), None)?;
                if now == release {
                    p.runtime.controlling = true;
                    cast(p, vec![1, 800])?;
                }
                if now > release {
                    p.apply_local_notifications()?;
                }
                p.advance_particles(&assets.pvf)?;
                let fade = p
                    .objects
                    .effects
                    .iter()
                    .any(|fx| fx.path.ends_with("launchfrostheaddisappear.ani"));
                if now % 100 != 0 && !(fade && !disappear) {
                    continue;
                }
                let has_body = !p.objects.instances.is_empty();
                if let Some(x) = p.objects.instances.first().map(|o| o.position()[0]) {
                    room.world.follow_world([x, position[1]]);
                }
                let mut full = Canvas::mobile()?;
                {
                    let mut scene = room.scene(&mut assets, &mut font, &active)?;
                    retained.begin_frame();
                    scene.render_frame(&mut assets, &mut font, &mut retained)?;
                    retained.finish_frame();
                    scene.render(&mut assets, &mut font, &mut full)?;
                }
                assert!(
                    retained.pixels == full.pixels,
                    "skill={skill} {facing:?} t={now}"
                );
                if has_body && !flight && now > release || fade && !disappear {
                    // 仅移除当前要验证的世界实体，保留同帧角色与地图，确认该实体产生了可见像素。
                    let mut objects = Vec::new();
                    let mut effects = Vec::new();
                    if fade {
                        std::mem::swap(&mut effects, &mut active.player.objects.effects);
                    } else {
                        std::mem::swap(&mut objects, &mut active.player.objects.instances);
                    }
                    let mut other = Canvas::mobile()?;
                    room.scene(&mut assets, &mut font, &active)?.render(
                        &mut assets,
                        &mut font,
                        &mut other,
                    )?;
                    if fade {
                        std::mem::swap(&mut effects, &mut active.player.objects.effects);
                        disappear |= full.pixels != other.pixels;
                    } else {
                        std::mem::swap(&mut objects, &mut active.player.objects.instances);
                        flight |= full.pixels != other.pixels;
                    }
                }
            }
            assert!(
                flight && (skill == 18 || disappear),
                "skill={skill} {facing:?} flight={flight} disappear={disappear}"
            );
            assert!(active.player.objects.instances.is_empty());
            assert!(active.player.objects.effects.is_empty());
            assert!(active.player.particles.particles.is_empty());
            assert!(
                !active
                    .player
                    .effects
                    .animations
                    .iter()
                    .any(|fx| fx.attached)
            );
        }
    }
    Ok(())
}
