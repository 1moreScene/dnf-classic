//! 满蓄后的颜色变化和终结爆炸通过实际角色外观与场景绘制检查。
use super::*;
use dnf_game::{input::BindingInputContext, jobs::player::PlayerCharacter};

/// 检查左右两侧的起手、独立对象、裁剪及消失。另去除一次满蓄变色，确认通道覆盖确实改变了像素。
#[test]
fn ghost_revision_render() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        let (mut room, mut active) = meteor_test::setup(&mut assets, 0)?;
        let [x, y] = room.world.ground_position([420, 340]);
        let mut p =
            PlayerCharacter::load_job(&assets.pvf, 0, [x as f32, y as f32, 0.], 0, 0, 60, 2)?;
        p.runtime.network_identity = Some([0x111, 22]);
        p.install_skills(&assets.pvf, &[[5, 8], [6, 6], [82, 1]])?;
        p.runtime.resources.facing = facing;
        for (i, skill) in [5, 82].into_iter().enumerate() {
            let slots = &mut p.runtime.skill_input.entries;
            let entry = slots
                .iter()
                .position(|s| *s == Some(skill))
                .context("快捷键")?;
            slots.swap(i, entry);
        }
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 73,
                id: 3037,
                additional: 9998,
                ..Default::default()
            });
        let mut ch = room.view.character.clone();
        ch.growth = 18;
        ch.level = 60;
        room.view = ActorView::prepare(&mut assets, &mut p, ch)?;
        active.player = p;
        let mut device = BindingInputContext::default();
        let mut canvas = Canvas::new(640, 480)?;
        let mut stages = [false; 4];
        for now in (20..=8400).step_by(20) {
            let p = &mut active.player;
            let b = &mut p.skill_environment.bindings;
            device.primary.set_key(b.shortcuts[0], now < 1200);
            device
                .primary
                .set_key(b.shortcuts[1], matches!(now, 2600 | 4400));
            let held = b.sample(&mut device, &mut p.runtime, true);
            p.update(now, &held, Some(room.world.collision_map()))?;
            p.apply_local_notifications()?;
            p.skill_environment.inventory.take_request();
            room.view.advance_career(p, now)?;
            let full = p
                .objects
                .effects
                .iter()
                .any(|e| e.path.contains("hardattackfullcharge"));
            let red = p.effects.motion_color.is_some_and(|color| color[1] < 230);
            let explosion = p
                .objects
                .effects
                .iter()
                .any(|e| e.path.contains("kalla/exp"));
            let gone = stages[2] && !explosion;
            let flags = [full, red, explosion, gone];
            if !flags.iter().zip(stages).any(|(value, was)| *value && !was)
                && !matches!(now, 20 | 1200 | 4400 | 8400)
            {
                continue;
            }
            for (stage, value) in stages.iter_mut().zip(flags) {
                *stage |= value;
            }
            let offset = if facing == MovementDirection::Left {
                120
            } else {
                -120
            };
            room.world
                .follow_world([p.runtime.position()[0] + offset, y]);
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            let mut full_frame = Canvas::new(640, 480)?;
            scene.render(&mut assets, &mut font, &mut full_frame)?;
            canvas.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut canvas)?;
            canvas.finish_frame();
            assert!(full_frame.pixels == canvas.pixels, "{facing:?} {now}");
            if red {
                let color = active.player.effects.motion_color.take();
                let mut normal = room.scene(&mut assets, &mut font, &active)?;
                let mut normal_frame = Canvas::new(640, 480)?;
                normal.render(&mut assets, &mut font, &mut normal_frame)?;
                assert!(normal_frame.pixels != full_frame.pixels, "{facing:?} {now}");
                active.player.effects.motion_color = color;
            }
        }
        assert!(stages.into_iter().all(|v| v), "{stages:?}");
    }
    Ok(())
}
