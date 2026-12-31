use super::*;
use dnf_pvf::ui::Document;
use serde_json::{Value, json};
use std::path::Path;

/// 使用真实 MainHUD 和公共渲染器，比较原 EXE 的坐标、帧、裁剪与 ARGB。
#[test]
fn native_gauge_frames() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("game-ui-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = crate::canvas::Canvas::mobile()?;
    let mut hud = CNRDBaseInterface::default();
    let mut scene = None;
    let mut last_poison = false;
    let frames: Vec<((i32, i32, i32, bool), Value)> = serde_json::from_str(include_str!(
        "../../../../docs/resources/evidence/hud-gauges.json"
    ))?;
    for ((now, hp, mp, poisoned), expected) in frames {
        let values = [hp, mp].map(|current| GaugeValue {
            current,
            maximum: 100,
        });
        let changed = hud.update_gauges(now, values, scene.as_mut())?;
        if changed || poisoned != last_poison || scene.is_none() {
            let mut next = Scene::from_document(
                "hud",
                Document {
                    encoding: "utf-8-bom",
                    controls: vec![],
                },
                &mut assets,
            )?;
            hud.build_gauges(&mut next, &mut assets, values, poisoned)?;
            scene = Some(next);
            last_poison = poisoned;
        }
        let scene = scene.as_mut().unwrap();
        scene.render(&mut assets, &mut font, &mut canvas)?;
        let mut calls = Vec::new();
        for (i, state) in scene.states.iter().enumerate() {
            let Parameters::Image(image) = &scene.specs[i] else {
                continue;
            };
            if state.alpha == 0 {
                continue;
            }
            let [x, y] = state.position;
            let [left, top, width, height] = scene.visual_clips[&i];
            assert_eq!([left, width], [0, 56]);
            let [r, g, b] = state.image_rgb;
            let color = u32::from_be_bytes([state.alpha, r, g, b]);
            calls.push(json!([
                x,
                y,
                image.sprite.frame,
                y + top,
                y + top + height,
                format!("{color:08x}")
            ]));
        }
        assert_eq!(json!(calls), expected, "time={now}");
    }
    Ok(())
}
