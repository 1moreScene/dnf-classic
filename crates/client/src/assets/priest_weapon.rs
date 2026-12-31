//! 6B2B5A…6B2EB9 巨旋风从发射时的 EQU 构造纯视觉武器层，所有席位共用原 OBJ 的动画时钟。
use super::*;
use dnf_pvf::appearance::{EquipmentAppearance, LayerDocument};

impl Assets {
    /// 8DD688 把攻击动作数组写入层的 +60h。6B2C3E 读取第二个条目，AD8030 取帧四。
    pub(crate) fn priest_weapon_layers(
        &mut self,
        item: u32,
        kind: usize,
        timing_path: &str,
    ) -> Result<Arc<[(i32, String)]>> {
        if let Some(layers) = self.priest_weapon_layers.get(&item) {
            return Ok(layers.clone());
        }
        let catalog = self.equipment()?;
        let gear = catalog.get(item)?;
        ensure!(
            gear.slot == 9
                && gear.parameters.as_ref().and_then(|p| p.sub_type) == Some(i32::try_from(kind)?),
            "invalid CNThrowWeapon equipment {item}"
        );
        let appearance = EquipmentAppearance::for_job(&self.pvf.read(&gear.path)?, 4)?;
        // 6B2D4C、6B2D56 分别索引 DC990C 和 DC9920。原锚点相对未裁剪的 IMG 画布。
        let position = *[
            [-227, -257],
            [-234, -254],
            [-229, -261],
            [-235, -258],
            [-233, -248],
        ]
        .get(kind)
        .context("invalid CNThrowWeapon subtype")?;
        let sd = dnf_pvf::sd::Document::parse(&self.pvf.read("data/skill/priest.sd")?)?;
        let rate = *sd
            .floats
            .get("tw default size rate")
            .context("missing tw default size rate")?;
        let body = self.animation(timing_path)?;
        ensure!(
            body.frames.len() == 8 && body.frames.iter().all(|f| f.delay == body.frames[0].delay),
            "invalid CNThrowWeapon clock"
        );
        let mut layers = vec![];
        for layer in appearance.layers {
            let declaration = LayerDocument::parse(&self.pvf.read(&layer.include)?)?;
            let motion = declaration.motion_at("[attack motion]", &layer.folder, Some(1))?;
            let path = dnf_pvf::character::resolve_path(&gear.path, &motion)?
                .context("missing CNThrowWeapon attack motion")?;
            let variation = appearance
                .variation
                .context("missing CNThrowWeapon variation")?;
            let instance = self.varied_animation(&path, variation, &path)?;
            let key = format!("instance/throwweapon/{kind}/{instance}");
            if !self.animations.contains_key(&key) {
                let source = self.animation(&instance)?;
                let frame = source
                    .frames
                    .get(4)
                    .context("missing CNThrowWeapon frame")?;
                // 6B2CA3、6B2D14…6B2E63 只保留装备帧的显示数据，碰撞仍由唯一的物件主体承担。
                let mut frames = vec![frame.clone(); 8];
                for (i, f) in frames.iter_mut().enumerate() {
                    f.position = position;
                    f.scale = [rate, rate * 0.4];
                    f.rotation = dnf_game::global::math::ToRadian((18 + 45 * i) as f64) as f32;
                    f.delay = body.frames[0].delay;
                }
                self.animations.insert(
                    key.clone(),
                    Arc::new(crate::animation::Clip {
                        frames,
                        global_shadow: source.global_shadow,
                        looping: true,
                    }),
                );
            }
            let priority = if layer.priority == 0 {
                declaration.layer
            } else {
                layer.priority
            };
            layers.push((priority - 10000, key));
        }
        let layers = Arc::from(layers.into_boxed_slice());
        self.priest_weapon_layers.insert(item, Arc::clone(&layers));
        Ok(layers)
    }
}

/// 使用全部武器类型和四层镰刀，以桌面和移动画布核对两种朝向的八个锚点帧。
#[cfg(test)]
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
