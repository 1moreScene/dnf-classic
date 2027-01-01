//! 通过根特外围实际房间、普通物件绘制与地面队列检查本汀克的油迹和炸弹。
use super::*;
use dnf_game::passive_object::ObjectDefinition;

/// 6B82A0 显示独立的 RedOil。6CB8E0 前两层在地面队列，闪光在普通队列。碰撞主体无图像。
#[test]
fn antberr_gent_outer_pixels() -> Result<()> {
    crate::town::mobile::configure_desktop();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let (mut dungeon, mut actor) = room_fixture(&mut assets, 10065, 61)?;
    let m = &dungeon.combat.battle.monsters[2];
    let [owner, uid] = m.identity();
    let point = m.position();
    dungeon.world.follow_world([point[0], point[1]]);
    for index in [50755, 50756, 30322, 30008] {
        let definition = std::sync::Arc::new(ObjectDefinition::load(&assets.pvf, index)?);
        for right in [true, false] {
            let objects = &mut dungeon.combat.battle.monsters[2].objects;
            let id = objects.create(definition.clone(), point.map(|v| v as f32), right, 0)?;
            let o = objects.instances.iter().find(|o| o.id == id).unwrap();
            let layer_count = if index == 30008 { 3 } else { 1 };
            assert_eq!(o.object_layers().len(), layer_count);
            let submissions = if index == 30008 { 3 } else { 2 };
            let end = if index == 30008 {
                o.animation.as_ref().unwrap().clip.duration_ms()
            } else {
                o.object_layers()[0].clock.clip.duration_ms()
            };
            let mut visible = vec![false; submissions];
            let mut cached = Canvas::desktop()?;
            let mut times = [0, 40, 80, end / 2, end - 1, end + 1];
            times.sort();
            let mut earlier = 0;
            for now in times {
                let objects = &mut dungeon.combat.battle.monsters[2].objects;
                objects.advance(now, point, true)?;
                let o = objects.instances.iter().find(|o| o.id == id && !o.dead);
                assert_eq!(o.is_some(), now < end, "{index} {now}");
                let layers = o
                    .into_iter()
                    .flat_map(|o| o.object_layers().iter().chain(o.ground_overlay()))
                    .map(|a| (a.path.clone(), a.clock.clone()))
                    .collect::<Vec<_>>();
                // 爆弹的三层各自按 ANI 提前退场，只有油迹的两次绘制共用结束时刻。
                if index != 30008 {
                    assert_eq!(layers.len(), if now < end { submissions } else { 0 });
                }
                let mut scene = dungeon.scene(&mut assets, &mut font, &mut actor)?;
                for state in &mut scene.states {
                    state.visible = false;
                }
                let mut nodes = vec![];
                for (i, (path, clock)) in layers.iter().enumerate() {
                    let key = format!("mob-{owner}-{uid}-object-{id}-layer-{i}");
                    let node = scene.find(&key)?;
                    scene.states[node.index()].visible = true;
                    if now == 80 {
                        let view = scene.screen_view();
                        let edge = if right { view.left + view.width - 12 } else { view.left + 12 };
                        scene.set_position(node, [edge, 240])?;
                        scene.sync_game_animation(node, clock, !right, 1.25)?;
                    }
                    nodes.push((node, path));
                }
                let mut full = Canvas::desktop()?;
                scene.render_frame(&mut assets, &mut font, &mut full)?;
                cached.begin_frame();
                scene.render_frame(&mut assets, &mut font, &mut cached)?;
                cached.finish_frame();
                assert!(
                    full.pixels == cached.pixels,
                    "{index} {right} {earlier}→{now}"
                );
                earlier = now;
                if now == 0 || now == 40 || now == end - 1 {
                    for (i, (node, path)) in nodes.into_iter().enumerate() {
                        let mut without = Canvas::desktop()?;
                        scene.states[node.index()].visible = false;
                        scene.render_frame(&mut assets, &mut font, &mut without)?;
                        scene.states[node.index()].visible = true;
                        if index != 30008 {
                            assert!(path.to_ascii_lowercase().ends_with("redoil.ani"));
                        }
                        visible[i] |= without.pixels != full.pixels;
                    }
                }
            }
            assert!(visible.iter().all(|v| *v), "{index} {right} {visible:?}");
        }
    }
    Ok(())
}
