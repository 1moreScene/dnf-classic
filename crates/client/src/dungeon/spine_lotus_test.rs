//! 4037 真实地图上的罗特斯附层。用远端状态包把主体定在指定动作，绘制器仍逐帧推进。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_protocol::peer::{ObjectMessage, SetStatePacket};

/// 只发送 05，不写本地动画缓存。站立用于核对打断后原待机层恢复。
fn change(room: &mut DungeonScene, attack: Option<i32>) -> Result<()> {
    let [network_id, object_id] = room.combat.battle.monsters[0].identity();
    let msg = ObjectMessage::State(SetStatePacket {
        network_id,
        object_id,
        state: if attack.is_some() { 8 } else { 0 },
        arguments: attack.into_iter().collect(),
    });
    assert!(
        room.combat
            .battle
            .receive_object(11, msg, room.world.collision_map())?
    );
    Ok(())
}

/// 实际场景与复用画布比较。可见性和缩放在附层控件上改变，不动主体与地图。
fn compare(
    room: &DungeonScene,
    active: &ActiveCharacter,
    assets: &mut Assets,
    font: &mut Font,
    canvas: &mut Canvas,
) -> Result<()> {
    let m = &room.combat.battle.monsters[0];
    let [net, id] = m.identity();
    let mut scene = room.scene(assets, font, active)?;
    let [x, y] = room.world.screen_position(m.position(), Layer::Normal);
    // 4037 的 X 为 1127，在五块地砖的右侧。右向镜像沿可见画幅中线翻到左侧。
    let view = room.world.screen_view();
    let anchor = if m.right { 2 * view.left + view.width - x } else { x };
    let mut controls = vec![];
    for (n, (sub, _)) in m.attached.iter().enumerate() {
        let i = scene.find(&format!("mob-sub-{net}-{id}-{n}"))?.index();
        assert_eq!(scene.states[i].position, [x, y]);
        scene.states[i].position[0] = anchor;
        assert_eq!(scene.mirrored_animations.contains(&i), !m.right);
        let clock = scene.players[i].as_ref().unwrap();
        assert_eq!(clock.state.frame, sub.clock.frame.unwrap());
        controls.push(i);
    }
    for n in 0..m.layers().len() {
        let i = scene.find(&format!("mob-{net}-{id}-{n}"))?.index();
        assert_eq!(scene.states[i].position, [x, y]);
        scene.states[i].position[0] = anchor;
    }
    let mut full = Canvas::mobile()?;
    scene.render(assets, font, &mut full)?;
    canvas.begin_frame();
    scene.render_frame(assets, font, canvas)?;
    canvas.finish_frame();
    assert!(full.pixels == canvas.pixels);
    wide_effects_test::check_region(
        &mut scene, assets, font, &full, [view.left, 0, (full.width / 2) as i32, full.height as i32],
    )?;
    for &i in &controls {
        scene.states[i].visible = false;
    }
    let mut hidden = Canvas::mobile()?;
    scene.render(assets, font, &mut hidden)?;
    assert!(
        hidden.pixels != full.pixels,
        "anchor={anchor},{y} right={} frame={:?}",
        m.right,
        m.animation.frame
    );
    for i in controls {
        scene.states[i].visible = true;
        scene.players[i].as_mut().unwrap().visual_scale *= 0.75;
    }
    let mut scaled = Canvas::mobile()?;
    scene.render(assets, font, &mut scaled)?;
    assert!(
        scaled.pixels != full.pixels && scaled.pixels != hidden.pixels,
        "scaled anchor={anchor},{y} right={} frame={:?}",
        m.right,
        m.animation.frame
    );
    Ok(())
}

/// 还原实际左向，加测绘制器镜像。待机、单臂起手、攻击帧与中断分别比较。
#[test]
fn spine_lotus_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    let (mut room, mut active) = expeller_test::setup(&mut assets, &maps, 4037, 0, 3002)?;
    let mut canvas = Canvas::mobile()?;
    let mut hit = false;
    for now in (0..=8000).step_by(10) {
        if now == 10 {
            change(&mut room, Some(0))?;
        }
        if hit {
            change(&mut room, None)?;
        }
        expeller_test::step(&mut room, &mut active, &assets, now)?;
        let m = &room.combat.battle.monsters[0];
        if !hit && now > 10 && m.animation.frame.is_none_or(|f| f < 3) {
            continue;
        }
        // Leg1AttackLongEffect 在 1500 毫秒后只剩两个零延迟帧，命中帧仅保留 View。
        assert_eq!(m.attached.len(), if now == 10 { 10 } else { 9 });
        for right in [false, true] {
            room.combat.battle.monsters[0].right = right;
            compare(&room, &active, &mut assets, &mut font, &mut canvas)?;
        }
        room.combat.battle.monsters[0].right = false;
        if hit {
            return Ok(());
        }
        hit = now > 10;
    }
    anyhow::bail!("missing CNLotus hit frame")
}
