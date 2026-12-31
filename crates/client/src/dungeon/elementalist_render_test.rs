//! 正式投射物、武器装备层、蓄力和光标的桌面宽屏验证。
use super::*;
use dnf_game::jobs::player::PlayerCharacter;

/// 真实 EQU 的 LAY 进入准备、满蓄、释放和销毁阶段，双向比较整帧绘制及局部更新。
#[test]
fn elementalist_weapons_and_fire_frames() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        let mut poses = Vec::new();
        for (kind, item, skill) in [
            (0, 33023, 26),
            (1, 33324, 26),
            (2, 33622, 26),
            (3, 33925, 26),
            (4, 34236, 26),
            (2, 33622, 27),
            (3, 33925, 57),
        ] {
            let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
            let mut pos = active.player.runtime.position();
            pos[0] = room.world.collision_map().columns() as i32 * 8;
            room.world.follow_world([pos[0], pos[1]]);
            let mut p =
                PlayerCharacter::load_job(&assets.pvf, 3, pos.map(|v| v as f32), kind, 0, 60, 1)?;
            p.runtime.network_identity = Some([0x111, active.actor_id]);
            p.runtime.resources.facing = facing;
            p.install_skills(&assets.pvf, &[[skill as u8, 1]])?;
            let mut ch = room.view.character.clone();
            ch.job = 3;
            ch.level = 60;
            ch.growth = 1;
            ch.appearance = vec![dnf_protocol::Appearance {
                slot: 9,
                item,
                look: 0,
                attribute: 0,
                enchant: 0,
            }];
            room.view = ActorView::prepare(&mut assets, &mut p, ch)?;
            let cast = |p: &mut PlayerCharacter, arguments| {
                p.receive_state(&StateRequest {
                    state: CharacterState::Casting,
                    arguments,
                    priority: 1,
                    sent: true,
                })
            };
            let (args, release, index) = match skill {
                26 => (
                    vec![0, 0, 26, 800, 700, 1, 4, 4, 1000, 1000, -1, 1000],
                    2000,
                    23012,
                ),
                27 => (
                    vec![0, 0, 27, 1000, 800, 1, 4, 4, 1000, 1000, -1, 1000],
                    2200,
                    23013,
                ),
                _ => (vec![0, 0, 57, 700, 600, 1, 4, 4], 700, 23023),
            };
            p.runtime.controlling = skill == 57;
            cast(&mut p, args)?;
            active.player = p;
            let mut retained = Canvas::desktop()?;
            let mut visible = false;
            // 26 满蓄的存续时长为 L3，预留消失动作和末批粒子寿命。
            let until = if skill == 26 {
                active.player.runtime.skills.skills[&26].level_data(3, 1, None) + 1000
            } else {
                6000
            };
            for now in (0..=release + until).step_by(20) {
                let p = &mut active.player;
                p.update(now, &Default::default(), None)?;
                if now == release && skill != 57 {
                    p.runtime.controlling = true;
                    cast(p, vec![1, 1200])?;
                }
                if p.runtime.controlling {
                    p.apply_local_notifications()?;
                }
                p.advance_particles(&assets.pvf)?;
                if now % 100 != 0 {
                    continue;
                }
                if now == 200 && skill == 57 {
                    assert!(p.runtime.cursor_effects().next().is_some());
                }
                if now == release - 100 && skill != 57 {
                    assert!(p.effects.animations.iter().any(|e| e.attached));
                }
                let target = p
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == index)
                    .map(|o| o.position());
                if let Some(point) = target {
                    room.world.follow_world([point[0], point[1]]);
                }
                let mut full = Canvas::desktop()?;
                {
                    let mut scene = room.scene(&mut assets, &mut font, &active)?;
                    retained.begin_frame();
                    scene.render_frame(&mut assets, &mut font, &mut retained)?;
                    retained.finish_frame();
                    scene.render(&mut assets, &mut font, &mut full)?;
                }
                assert!(
                    retained.pixels == full.pixels,
                    "skill {skill} item {item} {facing:?} {now}"
                );
                if !visible && target.is_some() && now > release {
                    let saved = std::mem::take(&mut active.player.objects.instances);
                    let mut other = Canvas::desktop()?;
                    room.scene(&mut assets, &mut font, &active)?.render(
                        &mut assets,
                        &mut font,
                        &mut other,
                    )?;
                    active.player.objects.instances = saved;
                    visible = other.pixels != full.pixels;
                }
                if now == 200 && skill == 26 {
                    assert!(
                        !poses.contains(&full.pixels),
                        "duplicate weapon {item} {facing:?}"
                    );
                    poses.push(full.pixels);
                }
            }
            assert!(visible, "missing body {index} {facing:?}");
            let p = &active.player;
            assert!(p.runtime.cursor_effects().next().is_none());
            assert!(
                p.objects.instances.is_empty() && p.objects.effects.is_empty(),
                "objects {index}"
            );
            assert!(!p.effects.animations.iter().any(|e| e.attached));
            assert!(p.particles.particles.is_empty(), "particles {index}");
        }
    }
    Ok(())
}
