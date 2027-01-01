use super::*;
use dnf_pvf::ui::Document;
use serde_json::{Value, json};
use std::path::Path;

/// 使用真实 MainHUD 和公共渲染器，比较原 EXE 的坐标、帧、裁剪与 ARGB。
#[test]
fn native_gauge_frames() -> Result<()> {
    let frames: Vec<((i32, i32, i32, bool), Value)> = serde_json::from_str(include_str!(
        "../../../../docs/resources/evidence/hud-gauges.json"
    ))?;
    compare_gauges(frames.into_iter().map(|(row, calls)| (row, None, calls)))
}

/// 势力战记录从 A4EF38 执行到 A4F2B1，核对参战、活动号、百分比与角色资源的切换。
#[test]
fn assault_hp_gauge() -> Result<()> {
    let frames: Vec<((i32, bool, u8, u32, i32, i32, bool), Value)> =
        serde_json::from_str(include_str!("../../../../docs/pvf-script/evidence/power-hp-ui.json"))?;
    compare_gauges(frames.into_iter().map(|((now, joined, activity, pct, hp, mp, poison), calls)| {
        ((now, hp, mp, poison), Some((joined, activity, pct)), calls)
    }))
}

/// 普通与参战共用原球体、损失队列、悬停说明和桌面画布，不缩放逻辑裁剪坐标。
fn compare_gauges(
    frames: impl Iterator<Item = ((i32, i32, i32, bool), Option<(bool, u8, u32)>, Value)>,
) -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("game-ui-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = crate::canvas::Canvas::desktop()?;
    assert_eq!((canvas.width, canvas.height), (854, 480));
    let mut hud = CNRDBaseInterface::default();
    let mut war = dnf_protocol::guild::power::PowerWar::default();
    let mut scene = None;
    let mut last_poison = false;
    for ((now, hp, mp, poisoned), battle, expected) in frames {
        let values = [hp, mp].map(|current| GaugeValue {
            current,
            maximum: 100,
        });
        let mut changed = false;
        if let Some((joined, activity, percent)) = battle {
            war.joined = joined;
            war.set_hp_percent(5, 17);
            war.set_hp_percent(9, percent);
            changed = hud.set_assault_hp(&war, 9, matches!(activity, 0 | 7));
        }
        changed |= hud.update_gauges(now, values, scene.as_mut())?;
        if changed || poisoned != last_poison || scene.is_none() {
            let mut next = Scene::from_document(
                "hud",
                Document {
                    encoding: "utf-8-bom",
                    controls: vec![],
                },
                &mut assets,
            )?;
            next.enable_wide_preview();
            hud.build_gauges(&mut next, &mut assets, values, poisoned)?;
            scene = Some(next);
            last_poison = poisoned;
        }
        let scene = scene.as_mut().unwrap();
        canvas.begin_frame();
        canvas.clear(0x455469);
        scene.render(&mut assets, &mut font, &mut canvas)?;
        if battle.is_some() {
            let index = scene.find("hud:hp")?.index();
            scene.pointer = Some(scene.hud_point(index, [32, 427]));
            let help = scene.render_help(&mut assets, &mut font, &mut canvas, true, None)?;
            assert_eq!(help.unwrap().text, format!("HP:{hp}/100"));
            scene.pointer = None;
        }
        canvas.finish_frame();
        if battle.is_some() && let Some(folder) = std::env::var_os("DNF_GUILD_FRAMES") {
            canvas.save(&Path::new(&folder).join(format!("power-hp-{now}.png")))?;
        }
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

/// 从真实 EQU 生成低耐久穿戴，验证本人筛选、降至零、修理与原地闪烁的宽屏重绘。
#[test]
fn durability_hud() -> Result<()> {
    use crate::canvas::Canvas;
    use dnf_protocol::{
        inventory::{RepairChange, RepairTarget},
        player::{CharacterDetails, CharacterStats, EquippedItem},
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("game-ui-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let catalog = assets.equipment()?;
    let mut hud = CNRDBaseInterface::default();
    let mut data = PlayerData::default();
    data.inventory
        .spaces
        .entry(0)
        .or_default()
        .insert(0, Default::default());
    let mut equipment = vec![];
    for slot in [9, 11, 12, 13, 14, 15] {
        let (&id, _) = catalog
            .0
            .iter()
            .find(|(_, equ)| equ.slot == slot && equ.max_durability.is_some_and(|n| n >= 10))
            .unwrap();
        equipment.push(EquippedItem {
            slot,
            id,
            additional: 0,
            attribute: 0,
            durability: 1,
            look: id,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        });
    }
    data.details.push(CharacterDetails {
        actor_id: 2,
        experience: 0,
        stats: CharacterStats::new(vec![0; 83])?,
        equipment,
        skills: vec![],
        creature_level: 0,
        extensions: [0; 3],
    });
    let build =
        |assets: &mut Assets, hud: &CNRDBaseInterface, data: &PlayerData| -> Result<Scene> {
            let mut scene = Scene::from_document(
                "durability",
                Document {
                    encoding: "UTF-8",
                    controls: vec![],
                },
                assets,
            )?;
            scene.mobile_wide = true;
            hud.draw_durability(&mut scene, assets, data)?;
            Ok(scene)
        };
    data.actor_id = Some(1);
    assert!(build(&mut assets, &hud, &data)?.states.is_empty());
    data.actor_id = Some(2);
    let preview = std::env::var_os("DNF_DURABILITY_PREVIEW").map(std::path::PathBuf::from);
    if let Some(dir) = &preview {
        std::fs::create_dir_all(dir)?;
        hud.status_now = 250;
        let mut low = build(&mut assets, &hud, &data)?;
        let mut canvas = Canvas::desktop()?;
        low.render(&mut assets, &mut font, &mut canvas)?;
        canvas.save(&dir.join("low.png"))?;
    }
    assert_eq!(data.decrease_durability(9), Some(true));
    let mut scene = build(&mut assets, &hud, &data)?;
    assert_eq!(scene.states.len(), 7);
    assert_eq!(scene.low_durability.len(), 5);
    for (index, frame) in [56, 62, 58, 59, 60, 61, 57].into_iter().enumerate() {
        let Parameters::Image(image) = &scene.specs[index] else {
            panic!("缺少耐久图层")
        };
        assert_eq!(image.sprite.frame, frame);
        assert_eq!(image.effect, if index == 0 { 0 } else { 2 });
        assert_eq!(scene.states[index].position, [704, 124]);
    }
    let mut retained = Canvas::desktop()?;
    assert_eq!((retained.width, retained.height), (854, 480));
    let mut first = None;
    let gauges = [GaugeValue {
        current: 0,
        maximum: 1,
    }; 2];
    for (now, alpha) in [(0, 0), (125, 76), (250, 153), (375, 76), (500, 0)] {
        hud.update_gauges(now, gauges, Some(&mut scene))?;
        assert_eq!(scene.states[0].alpha, 255);
        assert_eq!(scene.states[6].alpha, 128);
        assert!(scene.states[1..6].iter().all(|s| s.alpha == alpha));
        retained.begin_frame();
        scene.render_frame(&mut assets, &mut font, &mut retained)?;
        retained.finish_frame();
        let mut full = Canvas::desktop()?;
        scene.render(&mut assets, &mut font, &mut full)?;
        assert!(retained.pixels == full.pixels);
        if now == 0
            && let Some(dir) = &preview
        {
            full.save(&dir.join("weapon-broken.png"))?;
        }
        if let Some(ref original) = first {
            assert_eq!(original == &full.pixels, alpha == 0);
        } else {
            first = Some(full.pixels);
        }
    }
    let changes: Vec<_> = data
        .local_details()
        .unwrap()
        .equipment
        .iter()
        .map(|item| RepairChange {
            target: RepairTarget {
                space: 3,
                slot: item.slot.into(),
            },
            id: item.id,
            before: item.durability,
            maximum: catalog.0[&item.id].max_durability.unwrap() as u16,
            attribute: item.attribute,
        })
        .collect();
    data.apply_repair(&changes, 0)?;
    let repaired = build(&mut assets, &hud, &data)?;
    assert!(repaired.states.is_empty() && repaired.low_durability.is_empty());
    Ok(())
}
