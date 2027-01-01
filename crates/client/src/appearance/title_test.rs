use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_protocol::Appearance;
use dnf_pvf::ui::Document;

/// 每次重排创建同名地图，以实际的场景时钟和桌面宽屏验证。
fn scene(assets: &mut Assets) -> Result<Scene> {
    let mut s = Scene::from_document(
        "titles",
        Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        assets,
    )?;
    s.enable_wide_preview();
    Ok(s)
}

/// 从真实装备栏取得称号，不添加虚构图像。
fn actor(item: u32) -> Character {
    Character {
        slot: 44,
        name: "测试".into(),
        job: 0,
        growth: 0,
        pvp_grade: 0,
        level: 60,
        appearance: vec![Appearance {
            slot: 10,
            item,
            attribute: 0,
            enchant: 0,
            look: 0,
        }],
    }
}

/// 逐件启用两个气球动作及头顶 ANI，核对首图画布、镜像、时间轴和实际可解码贴图。
#[test]
fn equipment_title_catalog_render() -> Result<()> {
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    assert_eq!((canvas.width, canvas.height), (854, 480));
    let table = TitleBalloonInfo::load(&assets.pvf)?;
    let mut totals = [0; 3];
    let mut clips = BTreeSet::new();
    let mut balloons = BTreeSet::new();
    for (&item, equ) in &assets.equipment()?.0 {
        if equ.slot != 10 {
            continue;
        }
        totals[0] += 1;
        let who = actor(item);
        let row = table
            .entries
            .iter()
            .find(|v| v.equipment.contains(&(item as i32)));
        let mut s = scene(&mut assets)?;
        let reserve = draw(&mut s, &mut assets, Some(44), &who, "actor-44", [330, 196])?;
        if !s.states.is_empty() {
            totals[1] += 1;
            assert_eq!(reserve, 30);
            let Parameters::Animation { path } = &s.specs[0] else {
                panic!()
            };
            clips.insert(path.clone());
            let first = assets.animation(path)?;
            let (image, index) = first.frames[0].image.as_ref().unwrap();
            let [width, height] = assets.sprite(image, *index)?.canvas;
            assert_eq!(
                s.states[0].position,
                [330 - width / 2, 196 - 12 - height - 17],
                "{item}"
            );
            assert!(!s.mirrored_animations.contains(&0));
        } else {
            assert_eq!(reserve, if item == 26495 { 30 } else { 14 });
            assert!(item == 26495 || equ.parameters.as_ref().unwrap().custom_animation.is_empty());
        }
        for (left, speed, moving, mirror) in [
            (false, 0., false, false),
            (true, -5., false, true),
            (true, 6., true, false),
            (false, -6., true, true),
        ] {
            let id = draw_balloon(
                &mut s,
                &mut assets,
                &who,
                &format!("check-{}", speed as i32),
                [330, 296],
                100,
                left,
                speed,
                None,
            )?;
            assert_eq!(id.is_some(), row.is_some());
            if let Some(row) = row {
                let i = id.unwrap().index();
                let Parameters::Animation { path } = &s.specs[i] else {
                    panic!()
                };
                assert!(path.ends_with(&normalize(&row.animations[usize::from(moving)])));
                balloons.insert(path.clone());
                let [dx, dy] = row.offset;
                assert_eq!(
                    s.states[i].position,
                    [if left { 330 - dx } else { 330 + dx }, 196 - dy]
                );
                assert_eq!(s.mirrored_animations.contains(&i), mirror);
                for frame in &assets.animation(path)?.frames {
                    if let Some((img, n)) = &frame.image {
                        assets.sprite(img, *n)?;
                    }
                }
            }
        }
        totals[2] += i32::from(row.is_some());
        canvas.begin_frame();
        canvas.clear(0x334455);
        s.render(&mut assets, &mut font, &mut canvas)?;
        canvas.finish_frame();
    }
    assert_eq!(totals, [201, 192, 50]);
    assert_eq!((clips.len(), balloons.len()), (119, 73));
    Ok(())
}

/// 横向移动换 ANI，另一位同表号角色中途出现，应保留共享气球相位和各自的称号时钟。
#[test]
fn equipment_title_clock_and_priority() -> Result<()> {
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    let mut who = actor(26070);
    let mut first = scene(&mut assets)?;
    draw_balloon(
        &mut first,
        &mut assets,
        &who,
        "actor-44",
        [320, 300],
        90,
        false,
        0.,
        None,
    )?;
    draw(
        &mut first,
        &mut assets,
        Some(44),
        &who,
        "actor-44",
        [320, 210],
    )?;
    first.render(&mut assets, &mut font, &mut canvas)?;
    first.advance(436);
    first.render(&mut assets, &mut font, &mut canvas)?;
    let mut next = scene(&mut assets)?;
    assets.show_rank = true;
    draw_balloon(
        &mut next,
        &mut assets,
        &who,
        "actor-44",
        [330, 300],
        90,
        false,
        100.,
        None,
    )?;
    draw(
        &mut next,
        &mut assets,
        Some(44),
        &who,
        "actor-44",
        [330, 210],
    )?;
    draw_balloon(
        &mut next,
        &mut assets,
        &actor(26080),
        "actor-55",
        [350, 300],
        90,
        true,
        -100.,
        None,
    )?;
    next.inherit_animations(&first)?;
    assert!(!next.states[1].visible);
    next.render(&mut assets, &mut font, &mut canvas)?;
    assert_eq!(next.states[0].animation.as_ref().unwrap().elapsed_ms, 0);
    assert_eq!(next.states[2].animation.as_ref().unwrap().elapsed_ms, 0);
    next.advance(99);
    next.render(&mut assets, &mut font, &mut canvas)?;
    assets.show_rank = false;
    let mut visible = scene(&mut assets)?;
    draw(
        &mut visible,
        &mut assets,
        Some(44),
        &who,
        "actor-44",
        [329, 210],
    )?;
    for (n, speed) in [(44, 0.), (66, -100.)] {
        draw_balloon(
            &mut visible,
            &mut assets,
            &actor(26080),
            &format!("actor-{n}"),
            [320, 300],
            90,
            false,
            speed,
            None,
        )?;
    }
    visible.inherit_animations(&next)?;
    visible.render(&mut assets, &mut font, &mut canvas)?;
    assert_eq!(
        visible.states[1].animation.as_ref().unwrap().elapsed_ms,
        535
    );
    assert_eq!(visible.states[2].animation.as_ref().unwrap().elapsed_ms, 99);
    assert!(visible.states[0].visible);
    assert_eq!(
        visible.states[0].animation.as_ref().unwrap().elapsed_ms,
        535
    );
    // 26080 和 26070 共用 SeaHero.ani，换装时个人称号从头开始。
    let mut swapped = scene(&mut assets)?;
    draw(
        &mut swapped,
        &mut assets,
        Some(44),
        &actor(26080),
        "actor-44",
        [329, 210],
    )?;
    swapped.inherit_animations(&visible)?;
    swapped.render(&mut assets, &mut font, &mut canvas)?;
    assert_eq!(swapped.states[0].animation.as_ref().unwrap().elapsed_ms, 0);
    let mut changed = scene(&mut assets)?;
    who.appearance[0].item = 26032;
    draw(
        &mut changed,
        &mut assets,
        Some(44),
        &who,
        "actor-44",
        [329, 210],
    )?;
    changed.inherit_animations(&swapped)?;
    assert_eq!(changed.states[0].animation.as_ref().unwrap().elapsed_ms, 0);
    changed.render(&mut assets, &mut font, &mut canvas)?;
    let original = canvas.pixels.clone();
    changed.advance(250);
    changed.render(&mut assets, &mut font, &mut canvas)?;
    assert_ne!(changed.states[0].animation.as_ref().unwrap().frame, 0);
    assert!(original != canvas.pixels);
    who.appearance.clear();
    let mut none = scene(&mut assets)?;
    draw(
        &mut none,
        &mut assets,
        Some(44),
        &who,
        "actor-44",
        [329, 210],
    )?;
    none.inherit_animations(&changed)?;
    assert!(none.states.is_empty());
    assets.title_overrides.set_bonus(44, true);
    for (score, expected) in [
        (0, PARTY),
        (100, GRADES[0]),
        (299, GRADES[1]),
        (300, GRADES[2]),
        (u32::MAX, PARTY),
    ] {
        assets.title_overrides.set_points(44, score);
        let mut override_scene = scene(&mut assets)?;
        draw(
            &mut override_scene,
            &mut assets,
            Some(44),
            &who,
            "actor-44",
            [280, 210],
        )?;
        let Parameters::Animation { path } = &override_scene.specs[0] else {
            panic!()
        };
        assert_eq!(path, expected);
        override_scene.render(&mut assets, &mut font, &mut canvas)?;
    }
    Ok(())
}

/// 首次显示时才启动。即使停留和移动同名，两个动画也要分别保留起点。
#[test]
fn equipment_title_first_display() -> Result<()> {
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    let who = actor(26212);
    let mut previous = None;
    for (delta, rank, speed, main, balloon) in [
        (10, true, 0., 0, 0),
        (100, true, 0., 0, 100),
        (45, true, 10., 0, 0),
        (5, false, 10., 0, 5),
        (40, true, 0., 40, 190),
        (5, false, 10., 45, 50),
    ] {
        assets.show_rank = rank;
        let mut current = scene(&mut assets)?;
        draw(
            &mut current,
            &mut assets,
            Some(44),
            &who,
            "actor-44",
            [310, 190],
        )?;
        draw_balloon(
            &mut current,
            &mut assets,
            &who,
            "actor-44",
            [310, 280],
            90,
            false,
            speed,
            None,
        )?;
        if let Some(old) = &previous {
            current.inherit_animations(old)?;
        }
        current.advance(delta);
        current.render(&mut assets, &mut font, &mut canvas)?;
        assert_eq!(
            current.states[0].animation.as_ref().unwrap().elapsed_ms,
            main
        );
        assert_eq!(
            current.states[1].animation.as_ref().unwrap().elapsed_ms,
            balloon
        );
        previous = Some(current);
    }
    Ok(())
}
