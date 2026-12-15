//! 用本机 Script.pvf 和按需重打包的图像验证被动对象最终绘制颜色。
use super::*;
use crate::{map_objects::MapObject, town::MapScene};
use dnf_pvf::{passive_object::PassiveObjectDocument, town::Map};

/// 读取和正式客户端相同的角色及地图资源，使用独立的临时角色。
fn setup() -> Result<(Assets, ActionTest, &'static str)> {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
    let mut assets = Assets::open(root)?;
    let test = ActionTest::load(&mut assets, 0)?;
    assets.mount("town-area-resources.json")?;
    assets.mount("dungeon-resources.json")?;
    let path = "map/lorien/s3.map";
    Ok((assets, test, path))
}

/// 固定使用含两个同编号物件的 MAP，重建画面后比较真实角色、物件颜色及合成结果。
#[test]
fn lorien_object_alpha() -> Result<()> {
    let (mut assets, mut test, path) = setup()?;
    let map = Map::parse(&assets.pvf.read(path)?)?;
    let first = map.animations.len();
    let mut world = MapScene::load(&mut assets, path.into(), map, vec![], None)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::new(640, 480)?;
    let output = std::env::var_os("DNF_MEET_PLAYER_DIR").map(PathBuf::from);
    let mut opaque = vec![];
    for (now, x, expected) in [
        (0, 669, 255),
        (100, 669, 170),
        (200, 669, 85),
        (300, 810, 100),
        (400, 810, 177),
        (500, 810, 255),
    ] {
        let pos = [x, 260, 0];
        for (axis, value) in test.actor.runtime.physics.axes.iter_mut().zip(pos) {
            axis.position = value as f32;
        }
        world.follow_world([x, 260]);
        let mut scene = world.scene_with_object(&mut assets, pos[1], |s, a| {
            test.appearance.draw(s, a, &world, &test.actor, true)
        })?;
        scene.advance(now);
        world.update_object_alpha(&mut scene, &mut assets)?;
        let left = scene.find(&format!("map-animation-{first}"))?;
        let right = scene.find(&format!("map-animation-{}", first + 1))?;
        assert_eq!(scene.state(left)?.animation_alpha, Some(255));
        assert_eq!(
            scene.state(right)?.animation_alpha,
            Some(expected),
            "time {now}"
        );
        scene.render(&mut assets, &mut font, &mut canvas)?;
        if let Some(dir) = &output {
            canvas.save(&dir.join(format!("tree-{now}.png")))?;
        }
        if now == 0 {
            opaque = canvas.pixels.clone();
        } else if now == 200 {
            let actual = canvas.pixels.clone();
            scene.set_visible(right, false)?;
            scene.render(&mut assets, &mut font, &mut canvas)?;
            check_pixels(&opaque, &canvas.pixels, &actual, 85, "tree");
        }
    }
    Ok(())
}

/// 用相同原图验证 OBJ 缺省、关闭和开启；另测经 ACT 选取主体的真实声明。
#[test]
fn declared_object_alpha() -> Result<()> {
    let (mut assets, mut test, path) = setup()?;
    let mut map = Map::parse(&assets.pvf.read(path)?)?;
    map.passive_objects.clear();
    let first = map.animations.len();
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::new(640, 480)?;
    let (barrel, _) = PassiveObjectDocument::load(&assets.pvf, 5000)?;
    let source = String::from_utf8(assets.pvf.read(&barrel)?)?.replace('\r', "");
    let pos = [669, 260, 0];
    for (axis, value) in test.actor.runtime.physics.axes.iter_mut().zip(pos) {
        axis.position = value as f32;
    }
    for (index, name, tag) in [
        (5000, "missing", None),
        (5000, "off", Some(false)),
        (5000, "barrels", Some(true)),
        (8814, "totem", Some(true)),
    ] {
        let row = [index, 669, 289, 0];
        let object = if tag == Some(true) {
            MapObject::load_area(&mut assets, &[row])?.pop().unwrap()
        } else {
            // 仅替换内存副本中的一项声明，其余 OBJ、编号、当前帧和相机保持相同。
            let replacement = if tag.is_some() {
                "[transparent on meet player]\n0\n"
            } else {
                ""
            };
            let script = source.replace("[transparent on meet player]\n1\n", replacement);
            let doc = PassiveObjectDocument::parse(script.as_bytes())?;
            assert!(doc.diagnostics.is_empty());
            assert_eq!(doc.transparent, tag);
            MapObject::create(&assets, 5000, barrel.clone(), doc, row)?
        };
        let mut world = MapScene::load(&mut assets, path.into(), map.clone(), vec![object], None)?;
        world.follow_world([pos[0], pos[1]]);
        let mut scene = world.scene_with_object(&mut assets, pos[1], |s, a| {
            test.appearance.draw(s, a, &world, &test.actor, true)
        })?;
        let id = scene.find(&format!("map-animation-{first}"))?;
        world.update_object_alpha(&mut scene, &mut assets)?;
        scene.advance(200);
        world.update_object_alpha(&mut scene, &mut assets)?;
        let enabled = tag == Some(true);
        assert_eq!(
            scene.state(id)?.animation_alpha,
            enabled.then_some(85),
            "{name}"
        );
        scene.render(&mut assets, &mut font, &mut canvas)?;
        if let Some(dir) = std::env::var_os("DNF_MEET_PLAYER_DIR") {
            canvas.save(&PathBuf::from(dir).join(format!("{name}.png")))?;
        }
        let actual = canvas.pixels.clone();
        scene.states[id.index()].animation_alpha = Some(255);
        scene.render(&mut assets, &mut font, &mut canvas)?;
        let opaque = canvas.pixels.clone();
        scene.set_visible(id, false)?;
        scene.render(&mut assets, &mut font, &mut canvas)?;
        check_pixels(
            &opaque,
            &canvas.pixels,
            &actual,
            if enabled { 85 } else { 255 },
            name,
        );
    }
    Ok(())
}

/// 分别以不透明画面和隐藏该物件的画面为基准，逐通道检验最终合成。
fn check_pixels(opaque: &[u32], background: &[u32], actual: &[u32], alpha: u32, name: &str) {
    assert!(opaque != background, "missing sprite {name}");
    assert_eq!(opaque.len(), actual.len());
    assert_eq!(background.len(), actual.len());
    for (i, ((a, b), out)) in opaque.iter().zip(background).zip(actual).enumerate() {
        for shift in [0, 8, 16] {
            let expected =
                (((a >> shift) & 255) * alpha + ((b >> shift) & 255) * (255 - alpha) + 127) / 255;
            assert_eq!(
                (out >> shift) & 255,
                expected,
                "{name} pixel {i} shift {shift}"
            );
        }
    }
}

/// 动作生成的实例与地图物件共享计数，附加层不重复计数，实例消亡后及时清理。
#[test]
fn actor_and_map_objects() -> Result<()> {
    use dnf_game::passive_object::ObjectDefinition;
    let (mut assets, mut test, path) = setup()?;
    let map = Map::parse(&assets.pvf.read(path)?)?;
    let tree = map.animations.len() + 1;
    let mut world = MapScene::load(&mut assets, path.into(), map, vec![], None)?;
    let (owner, mut doc) = PassiveObjectDocument::load(&assets.pvf, 5000)?;
    // 仅在测试定义上添加负层附件，确保主体不是排序后的第一项。
    doc.effects.push((doc.basic_motion.clone().unwrap(), -1));
    let obj = ObjectDefinition::from_document(&assets.pvf, 5000, owner, doc)?;
    let id = test
        .actor
        .objects
        .create(obj.into(), [669., 289., 0.], true, 0)?;
    let key = (test.appearance.character.slot, id);
    for (axis, value) in test
        .actor
        .runtime
        .physics
        .axes
        .iter_mut()
        .zip([669., 260., 0.])
    {
        axis.position = value;
    }
    world.follow_world([669, 260]);
    for (now, expected) in [(0, 255), (200, 70)] {
        let mut scene = world.scene_with_object(&mut assets, 260, |s, a| {
            test.appearance.draw(s, a, &world, &test.actor, true)
        })?;
        scene.advance(now);
        world.update_object_alpha(&mut scene, &mut assets)?;
        let view = &scene.actor_objects[&key];
        assert_eq!(view.layers.len(), 2);
        assert_eq!(view.primary.index(), view.layers.start + 1);
        for i in view.layers.clone() {
            assert_eq!(scene.states[i].animation_alpha, Some(expected));
        }
        let right = scene.find(&format!("map-animation-{tree}"))?;
        assert_eq!(scene.state(right)?.animation_alpha, Some(expected));
    }
    test.actor.objects.instances[0].destroy()?;
    let mut scene = world.scene_with_object(&mut assets, 260, |s, a| {
        test.appearance.draw(s, a, &world, &test.actor, true)
    })?;
    scene.advance(201);
    world.update_object_alpha(&mut scene, &mut assets)?;
    assert!(scene.actor_objects.is_empty() && world.actor_visibility.is_empty());
    Ok(())
}
