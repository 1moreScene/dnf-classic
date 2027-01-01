//! 从 MAP 出生开始，经 05 接收路径核对多尼尔两种机体的离屏位置和地面投影。
use super::*;
use dnf_protocol::peer::{ObjectMessage, SetStatePacket};

/// 仅隐藏当前主体或它的阴影，以真实行距找出发生变化的像素范围。
fn changed_rows(before: &Canvas, after: &Canvas) -> Option<(usize, usize)> {
    let mut changed = before
        .pixels
        .chunks_exact(before.width)
        .zip(after.pixels.chunks_exact(after.width))
        .enumerate()
        .filter_map(|(i, (a, b))| (a != b).then_some(i));
    let first = changed.next()?;
    Some((first, changed.next_back().unwrap_or(first)))
}

/// 用死亡之塔换层通知创建第十五层的完整队伍，检查多尼尔与地面神官、APC 共存时的实际画面。
fn tower_floor(
    assets: &mut Assets,
    font: &mut Font,
    output: Option<&std::path::Path>,
) -> Result<()> {
    let (mut d, mut a) = crate::dungeon::tower_actor_test::tower_room(assets, 15)?;
    let b = &mut d.combat.battle;
    b.install_control(a.actor_id, None, 0);
    assert_eq!(b.apcs.len(), 1);
    assert_eq!(b.apcs[0].info.monster_index, 10201);
    assert_eq!(b.monsters.len(), 6);
    let m = &b.monsters[0];
    assert_eq!(m.info.monster_index, 55007);
    assert_eq!(m.position(), [557, 173, 170]);
    assert!(
        b.monsters[1..]
            .iter()
            .all(|m| m.info.monster_index == 55008 && m.position()[2] == 0)
    );
    let [owner, uid] = m.identity();
    let layer = m.body_layer();
    a.player.runtime.damage.random.borrow_mut().seed = 17;
    let map = d.world.collision_map();
    a.player.update(0, &Default::default(), Some(map))?;
    b.update(&mut a.player, map, 0, &[])?;
    b.create_apc_objects(&assets.pvf, map, &mut a.player, &[], 0)?;
    let m = &b.monsters[0];
    let [x, y, z] = m.position();
    assert_eq!(z, 170);
    d.world.follow_world([x, y]);
    let ground = d.world.screen_position([x, y, 0], Layer::Normal);
    let mut scene = d.scene(assets, font, &a)?;
    let node = scene.find(&format!("mob-{owner}-{uid}-{layer}"))?;
    assert_eq!(
        scene.states[node.index()].position,
        [ground[0], ground[1] - z]
    );
    let mut canvas = Canvas::desktop()?;
    scene.render(assets, font, &mut canvas)?;
    if let Some(dir) = output {
        canvas.save(&dir.join("tower-15.png"))?;
    }
    Ok(())
}

/// 保留原生动作、图层和怪物三轴；比较 17 准备、18 下压和触底、19 回升两方向的整帧和局部重绘。
#[test]
fn zepplin_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    assets.options.game.0[0] = 1;
    let mut font = Font::new(assets.font()?)?;
    let mut output = std::env::var_os("DNF_ZEPPLIN_FRAMES").map(std::path::PathBuf::from);
    if let Some(dir) = &mut output {
        assert!(dir.is_absolute());
        // Canvas::save 独占新建。复跑时保留原来的对照帧，不覆盖已存在的目录内容。
        if dir.is_dir() && dir.read_dir()?.next().is_some() {
            dir.push(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_millis()
                    .to_string(),
            );
        }
        std::fs::create_dir_all(&*dir)?;
    }
    tower_floor(&mut assets, &mut font, output.as_deref())?;
    for (map, row, id, level, bottom) in [
        (30015, 0, 55007, 50, 1),
        (3613, 1, 280, 33, 1),
        (3613, 5, 281, 33, 30),
    ] {
        let (mut d, mut a) = room_fixture(&mut assets, map, level)?;
        let b = &mut d.combat.battle;
        b.monsters.retain(|m| m.info.list_index == row);
        assert_eq!(b.monsters.len(), 1);
        let other = monster_scale::install_observer(b, a.actor_id);
        let m = &b.monsters[0];
        assert_eq!(m.info.monster_index, id);
        let [network_id, object_id] = m.identity();
        let [x, y, z] = m.position();
        assert_eq!(z, 170);
        a.player.runtime.physics.axes[0].position = (x - 240) as f32;
        a.player.runtime.physics.axes[1].position = y as f32;
        d.world.follow_world([x, y]);
        let mut retained = Canvas::desktop()?;
        assert_eq!((retained.width, retained.height), (854, 480));
        let mut now = 0;
        for (phase, state, dt, heights) in [
            ("spawn", None, 0, 170..=170),
            ("ready", Some(17), 480, 170..=170),
            ("press", Some(18), 100, bottom + 1..=169),
            ("impact", None, 240, bottom..=bottom),
            ("rise", Some(19), 200, bottom + 1..=169),
            ("hover", None, 400, 170..=170),
        ] {
            let b = &mut d.combat.battle;
            if let Some(state) = state {
                let packet = ObjectMessage::State(SetStatePacket {
                    network_id,
                    object_id,
                    state,
                    arguments: vec![],
                });
                assert!(
                    b.receive_object(other, packet, d.world.collision_map())?,
                    "{id} {phase}"
                );
            }
            now += dt;
            a.player.runtime.resources.now_ms = now;
            b.update(&mut a.player, d.world.collision_map(), now, &[])?;
            let m = &b.monsters[0];
            let [x, y, z] = m.position();
            assert!(heights.contains(&z), "{id} {phase} z={z}");
            let ground = d.world.screen_position([x, y, 0], Layer::Normal);
            let name = format!("mob-{network_id}-{object_id}-{}", m.body_layer());
            if phase == "impact" {
                for layer in [-500, 500] {
                    assert_eq!(
                        m.attached
                            .iter()
                            .filter(|(sub, _)| sub.layer == layer)
                            .count(),
                        1,
                        "{id} {layer}"
                    );
                }
            }
            for (right, side) in [(true, "right"), (false, "left")] {
                d.combat.battle.monsters[0].right = right;
                let mut scene = d.scene(&mut assets, &mut font, &mut a)?;
                let node = scene.find(&name)?;
                let anchor = scene.states[node.index()].position;
                assert_eq!(anchor, [ground[0], ground[1] - z], "{id} {phase} {side}");
                scene.render(&mut assets, &mut font, &mut retained)?;
                if !right {
                    assert!(
                        (1..retained.pixels.len()).contains(&retained.frame_damage[1]),
                        "{id} {phase}"
                    );
                }
                let mut fresh = Canvas::desktop()?;
                scene.render(&mut assets, &mut font, &mut fresh)?;
                assert!(fresh.pixels == retained.pixels, "{id} {phase} {side}");
                scene.players[node.index()]
                    .as_mut()
                    .unwrap()
                    .shadow_override = Some(false);
                let mut no_shadow = Canvas::desktop()?;
                scene.render(&mut assets, &mut font, &mut no_shadow)?;
                scene.set_alpha(node, 0)?;
                let mut hidden = Canvas::desktop()?;
                scene.render(&mut assets, &mut font, &mut hidden)?;
                let body = changed_rows(&no_shadow, &hidden).expect("多尼尔主体不可见");
                let shadow = changed_rows(&fresh, &no_shadow);
                // 原地悬浮时地面仍有独立投影。触底后允许机体遮住投影。
                if z == 170 {
                    assert!(
                        shadow.is_some_and(|(top, _)| top > body.1),
                        "{id} {phase} {side} {body:?} {shadow:?}"
                    );
                }
                if let Some(dir) = &output {
                    fresh.save(&dir.join(format!("{id}-{phase}-{side}.png")))?;
                    println!(
                        "ZEPPLIN_FRAME {id}-{phase}-{side} z={z} body={body:?} shadow={shadow:?}"
                    );
                }
            }
        }
    }
    Ok(())
}
