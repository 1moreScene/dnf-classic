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

#[cfg(test)]
include!("priest_weapon_test.rs");
