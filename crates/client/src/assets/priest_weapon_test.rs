/// 使用全部武器类型和四层镰刀，以桌面和移动画布核对两种朝向的八个锚点帧。
#[test]
fn priest_throw_weapon() -> Result<()> {
    use crate::canvas::Canvas;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for group in [
        "job",
        "appearance",
        "default-weapon",
        "character",
        "exorcist",
    ] {
        assets.mount(&format!("{group}-resources.json"))?;
    }
    let timing = "passiveobject/character/priest/animation/throwweapon/weapon.ani";
    let body = assets.animation(timing)?;
    let rate = dnf_pvf::sd::Document::parse(&assets.pvf.read("data/skill/priest.sd")?)?.floats["tw default size rate"];
    for mobile in [false, true] {
        let mut canvas = if mobile {
            crate::town::mobile::configure(2400, 1080);
            Canvas::mobile()?
        } else {
            Canvas::desktop()?
        };
        assert_eq!(
            [canvas.width, canvas.height],
            [if mobile { 1067 } else { 854 }, 480]
        );
        for (item, kind) in [
            (35001, 0),
            (35300, 1),
            (35600, 2),
            (35900, 3),
            (36200, 4),
            (35964, 3),
        ] {
            let layers = assets.priest_weapon_layers(item, kind, timing)?;
            assert!(Arc::ptr_eq(
                &layers,
                &assets.priest_weapon_layers(item, kind, timing)?
            ));
            assert_eq!(layers.len(), if item == 35964 { 4 } else { 2 });
            let mut visuals = vec![];
            for (priority, key) in layers.iter() {
                assert!(*priority < 0);
                let clip = assets.animation(key)?;
                assert!(clip.looping && clip.frames.len() == body.frames.len());
                let (path, frame) = clip.frames[0]
                    .image
                    .as_ref()
                    .context("missing weapon image")?;
                let sprite = assets.sprite(path, *frame)?;
                for (n, f) in clip.frames.iter().enumerate() {
                    assert_eq!(f.image, clip.frames[0].image);
                    assert_eq!(f.delay, body.frames[0].delay);
                    assert_eq!(f.scale, [rate, rate * 0.4]);
                    assert_eq!(f.rotation, ((18 + 45 * n) as f64).to_radians() as f32);
                }
                visuals.push((*priority, clip, sprite));
            }
            visuals.sort_by_key(|(order, ..)| *order);
            for n in 0..body.frames.len() {
                for sign in [-1., 1.] {
                    canvas.clear(0x213241);
                    for (_, clip, sprite) in &visuals {
                        let f = &clip.frames[n];
                        let mut style = f.sprite_style(255, 0);
                        style.scale[0] *= sign;
                        canvas.sprite_anchored(sprite, [320, 240], f.position, style);
                    }
                    assert!(
                        canvas.pixels.iter().any(|&p| p != 0x213241),
                        "未绘制 {item} {n} {sign}"
                    );
                }
            }
        }
    }
    #[cfg(not(mobile_platform))]
    crate::town::mobile::configure_desktop();
    Ok(())
}
