/// 实际称号和武器层离屏绘制，比较第一帧、同帧拖影与到期帧的像素。
#[test]
fn equipment_title_spectrum() -> Result<()> {
    use crate::{actor_view::Spectrum, canvas::Canvas, font::Font};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for name in [
        "character-resources.json",
        "appearance-resources.json",
        "job-resources.json",
    ] {
        assets.mount(name)?;
    }
    let mut font = Font::new(assets.font()?)?;
    let mut checked = 0;
    let mut unavailable = Vec::new();
    let mut loaded = std::collections::BTreeSet::new();
    let mut skipped = Vec::new();
    for (&id, item) in &assets.equipment()?.0 {
        if item.slot != 10
            || item
                .parameters
                .as_ref()
                .is_none_or(|p| p.custom_animation.is_empty())
        {
            continue;
        }
        checked += 1;
        let source = dnf_pvf::passive_object::relative(
            &item.path,
            &item.parameters.as_ref().unwrap().custom_animation[0],
        )?;
        let original = assets.animation(&source).ok();
        if let Some((path, _)) = title::title_clip(&mut assets, item)? {
            if loaded.insert(path.clone()) {
                assets.game_animation(&path)?;
                let original = original.unwrap();
                let visual = assets.animation(&path)?;
                assert_eq!(original.frames.len(), visual.frames.len());
                for (before, frame) in original.frames.iter().zip(&visual.frames) {
                    assert_eq!(before.delay, frame.delay);
                    if let Some((image, index)) = &frame.image {
                        assets
                            .sprite(image, *index)
                            .with_context(|| format!("title {id} {path}"))?;
                    }
                    if before.image != frame.image {
                        assert_eq!(frame.image.as_ref().unwrap(), &("Interface/Base.img".to_owned(), 91));
                        skipped.push((id, before.image.as_ref().unwrap().1));
                    }
                }
            }
        } else {
            unavailable.push(id);
        }
    }
    assert_eq!(checked, 193);
    assert_eq!(unavailable, [26495]);
    assert_eq!(
        skipped,
        [
            (26067, 15),
            (26067, 16),
            (26067, 17),
            (26067, 18),
            (26067, 19),
            (26119, 75),
            (26149, 20)
        ]
    );
    let row = |slot, item| dnf_protocol::Appearance {
        slot,
        item,
        look: 0,
        attribute: 0,
        enchant: 0,
    };
    let actor = Character {
        slot: 0,
        name: String::new(),
        job: 0,
        growth: 0,
        level: 60,
        pvp_grade: 0,
        appearance: vec![row(9, 27082), row(10, 26001)],
    };
    let a = AppearanceMotion::load(&mut assets, &actor, "[waiting motion]")?;
    assert_eq!(title::equipped(&actor), Some(26001));
    assert_eq!(a.spectra[0].color, [50, 20, 200, 200]);
    assert_eq!(a.spectra[0].life, 500);
    assert!(!a.weapon_layers.is_empty());
    let mut scene = Scene::from_document(
        "equipment",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    let point = [320, 320];
    a.add(&mut scene, &mut assets, &actor, point, false, false)?;
    title::draw(&mut scene, &mut assets, Some(1), &actor, "test", [point[0], point[1] - a.caption_height])?;
    scene.advance(100);
    let mut canvas = Canvas::desktop()?;
    scene.render(&mut assets, &mut font, &mut canvas)?;
    scene.spectra.insert(
        a.layers.len() - 1,
        Spectrum::new(&a, 0, [320, 320, 0], Some(1)).unwrap(),
    );
    let mut sample = |at| -> Result<_> {
        let mut canvas = Canvas::desktop()?;
        scene.elapsed_ms = at;
        scene
            .spectra
            .values()
            .next()
            .unwrap()
            .draw(&scene, &mut assets, &mut canvas)?;
        Ok(canvas.pixels)
    };
    let initial = sample(0)?;
    let echo = sample(1)?;
    assert!(initial != echo);
    assert!(sample(1)? == echo);
    assert!(sample(501)? == initial);
    Ok(())
}

/// 用真实待机层检查 AD95AE 原帧与 AD95E5 火属性叠加的像素，撤销后应恢复原始颜色。
#[test]
fn enchant_weapon_layers() -> Result<()> {
    use crate::{canvas::Canvas, font::Font};
    use dnf_pvf::ui::Document;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("character-resources.json")?;
    assets.mount("appearance-resources.json")?;
    assets.mount("job-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let actor = Character {
        slot: 0,
        name: String::new(),
        job: 0,
        growth: 0,
        level: 1,
        pvp_grade: 0,
        appearance: Vec::new(),
    };
    let appearance = AppearanceMotion::load(&mut assets, &actor, "[waiting motion]")?;
    assert!(!appearance.weapon_layers.is_empty());
    assert!(!appearance.weapon_layers.contains(&appearance.body_layer));
    let mut scene = Scene::from_document(
        "equipment",
        Document {
            encoding: "utf-8-bom",
            controls: Vec::new(),
        },
        &mut assets,
    )?;
    appearance.add(&mut scene, &mut assets, &actor, [320, 240], false, false)?;
    let mut render = |overlay| -> Result<_> {
        for &index in &appearance.weapon_layers {
            scene.states[index].animation_overlay = overlay;
        }
        let mut canvas = Canvas::desktop()?;
        scene.render(&mut assets, &mut font, &mut canvas)?;
        Ok(canvas.pixels)
    };
    let original = render(None)?;
    let tinted = render(Some((2, [255, 0, 0, 220])))?;
    assert!(original != tinted);
    assert!(
        original
            .iter()
            .zip(tinted)
            .all(|(&a, b)| a & 0xffff == b & 0xffff)
    );
    assert!(original == render(None)?);
    Ok(())
}

/// 对照战斗同步和公共游戏时钟，核验低档关闭、镜像、元素共存及局部重绘。
#[test]
fn upgrade_weapon_layers() -> Result<()> {
    use dnf_game::global::animation::CreateAnimation;
    use crate::{canvas::Canvas, font::Font};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for manifest in ["character", "appearance", "job"] {
        assets.mount(&format!("{manifest}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    let actor = Character {
        slot: 0, name: String::new(), job: 0, growth: 0, level: 60, pvp_grade: 0,
        appearance: vec![dnf_protocol::Appearance {
            slot: 9, item: 27000, look: 0, attribute: 25, enchant: 0,
        }],
    };
    let motion = AppearanceMotion::load(&mut assets, &actor, "[waiting motion]")?;
    assert!(!motion.weapon_layers.is_empty());
    let mut retained = Canvas::desktop()?;
    for left in [false, true] {
        let mut scene = Scene::from_document(
            "equipment",
            dnf_pvf::ui::Document { encoding: "utf-8-bom", controls: vec![] },
            &mut assets,
        )?;
        motion.add(&mut scene, &mut assets, &actor, [320, 240], true, left)?;
        scene.advance(217);
        let mut clock = CreateAnimation(assets.game_animation(&motion.timing_path)?, 0)?;
        clock.advance(217)?;
        let mut draw = |scene: &mut Scene, grade| -> Result<_> {
            assets.options.game.0[3] = grade;
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            let mut direct = Canvas::desktop()?;
            scene.render_frame(&mut assets, &mut font, &mut direct)?;
            assert!(direct.pixels == retained.pixels);
            Ok(direct.pixels)
        };
        let plain = draw(&mut scene, 0)?;
        let aura = draw(&mut scene, 1)?;
        assert!(plain != aura);
        for &layer in &motion.weapon_layers {
            scene.sync_game_animation(scene.id(layer)?, &clock, left, 1.)?;
            assert_eq!(scene.states[layer].animation.as_ref().unwrap().elapsed_ms, 217);
        }
        assert!(draw(&mut scene, 2)? == aura);
        for &layer in &motion.weapon_layers {
            scene.states[layer].animation_overlay = Some((2, [255, 0, 0, 220]));
        }
        let both = draw(&mut scene, 1)?;
        assert!(both != aura && both != draw(&mut scene, 0)?);
        for &layer in &motion.weapon_layers {
            scene.states[layer].animation_overlay = None;
            scene.states[layer].weapon_attribute = None;
        }
        assert!(draw(&mut scene, 2)? == plain);
    }
    Ok(())
}

/// 4BBA60 的头顶单槽只用 0/1 帧，空血、半血、满血和两侧出界都要逐像素对照。
#[test]
fn monster_overhead_gauge_canvas() -> Result<()> {
    use crate::{canvas::Canvas, font::Font, game_ui::GaugeValue};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("apc-gauge-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let base = assets.sprite(HEAD_GAUGE, 0)?;
    let fill = assets.sprite(HEAD_GAUGE, 1)?;
    for (x, hp, width) in [(100, 0, 1), (100, 50, 35), (100, 100, 70), (-107, 80, 56), (746, 20, 14)] {
        let mut scene = Scene::from_document("monster", dnf_pvf::ui::Document {
            encoding: "utf-8-bom", controls: vec![],
        }, &mut assets)?;
        scene.mobile_wide = true;
        let mut expected = Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut expected)?;
        draw_monster_gauge(&mut scene, &mut assets, "mob", [x, 100],
            GaugeValue { current: hp, maximum: 100 })?;
        assert!(scene.find_all("mob-gauge-2").is_empty());
        let left = expected.ime_origin_x() + x - base.width as i32 / 2;
        expected.sprite(&base, left, 87);
        expected.clip(Some([left, 0, width, 480]));
        expected.sprite(&fill, left, 87);
        let mut actual = Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut actual)?;
        assert!(actual.pixels == expected.pixels, "x={x} hp={hp}");
    }
    Ok(())
}

impl AppearanceMotion {
    /// 4C7E30 的活动角色按全局隐藏层 ID 过滤；预览仍使用 4B43B0 的部位交集。
    pub(crate) fn load_runtime_at(assets:&mut Assets,character:&Character,motion_tag:&str,index:Option<usize>)->Result<Self> {
        AppearanceScripts::load(assets, character)?.motion(assets, character, motion_tag, index)
    }
}
