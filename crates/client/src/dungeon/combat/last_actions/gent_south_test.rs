//! 用南门原地图的怪物物件绘制路径复核地裂的两种装配。
use super::*;
use dnf_game::passive_object::ObjectDefinition;

/// 64E050 的主层翻转和两条 ETC 动画各自保留原锚点。局部重绘须与完整输出逐像素相同。
#[test]
fn antberr_gent_south_earth_break_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let (mut d, mut actor) = room_fixture(&mut assets, 10073, 60)?;
    for right in [false, true] {
        for (index, end, layers) in [(21031, 800, 2), (21032, 260, 0)] {
            let m = &mut d.combat.battle.monsters[3];
            let [owner, uid] = m.identity();
            let pos = m.position();
            d.world.follow_world([pos[0], pos[1]]);
            let id = m.objects.create(
                ObjectDefinition::load(&assets.pvf, index)?.into(),
                pos.map(|v| v as f32),
                right,
                0,
            )?;
            let name = format!("mob-{owner}-{uid}-object-{id}");
            let mut cached = Canvas::mobile()?;
            let mut visible = vec![false; layers + 1];
            let mut flipped = false;
            for now in [0, 80, 160, end - 1, end] {
                let objects = &mut d.combat.battle.monsters[3].objects;
                objects.advance(now, pos, true)?;
                let clocks = objects
                    .instances
                    .iter()
                    .find(|o| o.id == id && !o.dead)
                    .map(|o| {
                        std::iter::once(o.animation.as_ref().unwrap().clone())
                            .chain(o.object_layers().iter().map(|layer| layer.clock.clone()))
                            .collect::<Vec<_>>()
                    });
                assert_eq!(clocks.is_some(), now < end, "{index} {now}");
                let mut scene = d.scene(&mut assets, &mut font, &mut actor)?;
                for state in &mut scene.states {
                    state.visible = false;
                }
                let mut controls = vec![];
                if let Some(clocks) = clocks {
                    assert_eq!(clocks.len(), layers + 1);
                    assert_eq!(clocks[0].flip_type, (index == 21032).then_some(3));
                    for (i, clock) in clocks.into_iter().enumerate() {
                        let key = if i == 0 {
                            name.clone()
                        } else {
                            format!("{name}-layer-{}", i - 1)
                        };
                        let node = scene.find(&key)?;
                        scene.states[node.index()].visible = true;
                        if now == 160 {
                            let view = scene.screen_view();
                            let edge = if right { view.left + view.width - 12 } else { view.left + 12 };
                            scene.set_position(node, [edge, 240])?;
                            scene.sync_game_animation(node, &clock, !right, 1.25)?;
                        }
                        controls.push((node, clock));
                    }
                }
                let mut full = Canvas::mobile()?;
                scene.render_frame(&mut assets, &mut font, &mut full)?;
                cached.begin_frame();
                scene.render_frame(&mut assets, &mut font, &mut cached)?;
                cached.finish_frame();
                assert!(cached.pixels == full.pixels, "{index} {right} {now}");
                for (i, (node, mut clock)) in controls.into_iter().enumerate() {
                    let mut without = Canvas::mobile()?;
                    scene.states[node.index()].visible = false;
                    scene.render_frame(&mut assets, &mut font, &mut without)?;
                    visible[i] |= without.pixels != full.pixels;
                    scene.states[node.index()].visible = true;
                    if index == 21032 && now <= 80 {
                        clock.flip_type = None;
                        scene.sync_game_animation(node, &clock, !right, 1.)?;
                        let mut original = Canvas::mobile()?;
                        scene.render_frame(&mut assets, &mut font, &mut original)?;
                        flipped |= original.pixels != full.pixels;
                    }
                }
            }
            assert!(visible.iter().all(|&v| v), "{index} {right} {visible:?}");
            assert!(index != 21032 || flipped);
        }
    }
    Ok(())
}
