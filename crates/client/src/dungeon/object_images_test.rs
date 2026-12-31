//! 从空资源缓存开始核对 MAP 物件、派生物、临时装备和引用帧。
use super::*;
use crate::{canvas::Canvas, font::Font, map_objects::MapObject};
use std::collections::BTreeSet;

/// 地图场景和决斗共用挂载组。只读取本组清单跟踪的真实 ANI，不借用测试专用图包。
#[test]
fn object_layer_images() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for name in SHARED_MAP_RESOURCES {
        assets.mount(name)?;
    }
    let manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(
        root.join("dungeon-object-layers-resources.json"),
    )?)?;
    let expected = manifest["image_candidates"].as_object().unwrap();
    let mut decoded = BTreeSet::new();
    for path in manifest["scripts"].as_object().unwrap().keys() {
        if !path.ends_with(".ani") {
            continue;
        }
        for frame in &assets.animation(path)?.frames {
            let Some((image, index)) = &frame.image else {
                continue;
            };
            let key = crate::assets::normalize(image);
            let key = format!("sprite/{}", key.strip_prefix("sprite/").unwrap_or(&key));
            if expected.contains_key(&key) {
                assets
                    .sprite(image, *index)
                    .with_context(|| format!("{path} {key} {index}"))?;
                decoded.insert(key);
            }
        }
    }
    assert!(!decoded.is_empty());
    assert_eq!(decoded, expected.keys().cloned().collect());
    // 1 装入粒子，21 使用主体动画。对后者不能仅凭 OBJ 的字符串表附加幽灵图。
    let objects = MapObject::load_area(
        &mut assets,
        &[[1, 0, 0, 0], [21, 0, 0, 0], [847, 0, 0, 0], [1065, 0, 0, 0]],
    )?;
    assert_eq!(objects.len(), 4);
    assert!(!objects[0].particles.is_empty());
    assert!(objects[1].particles.is_empty());
    assert!(
        objects[1..]
            .iter()
            .all(|object| !object.animations.is_empty())
    );
    for id in [
        30017, 30101, 51324, 51325, 51326, 60004, 60005, 60006, 60007,
    ] {
        dnf_game::passive_object::ObjectDefinition::load(&assets.pvf, id)
            .with_context(|| format!("OBJ {id}"))?;
    }
    Ok(())
}

/// 直接用 map.lst 的原始 MAP 检查背景与静态物件，不修改迷宫选图、事件或服务器准入。
#[test]
fn object_layer_registered_maps() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    // 角色进入城镇时安装的地图共用资源。独立装入房间也需要草丛等可破坏物。
    for name in [
        "town-resources.json",
        "town-area-resources.json",
        "town-object-resources.json",
    ] {
        assets.mount(name)?;
    }
    MapScene::mount_dungeon(&mut assets)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    for id in [232, 12013, 12009, 12001] {
        let map = maps.maps.get(&id).with_context(|| format!("MAP {id}"))?;
        let world = MapScene::load(&mut assets, map.path.clone(), map.map.clone(), vec![], None)
            .with_context(|| format!("MAP {id}"))?;
        let mut scene = world
            .scene(&mut assets)
            .with_context(|| format!("MAP {id}"))?;
        canvas.begin_frame();
        scene
            .render_frame(&mut assets, &mut font, &mut canvas)
            .with_context(|| format!("MAP {id}"))?;
        canvas.finish_frame();
    }
    Ok(())
}
