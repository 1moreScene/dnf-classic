//! A543B3 调用 A43A30，与下方快捷栏独立，按屏幕右边缘定位本人装备耐久提示。
use super::{CNRDBaseInterface, IMAGE, interpolate};
use crate::{assets::Assets, layout, scene::Scene};
use anyhow::Result;
use dnf_game::animation::triangle_phase;
use dnf_protocol::player::PlayerData;
use dnf_pvf::equipment::TYPES;

const OUTLINE: i32 = 56;

/// A43BD0 的部位表。其余有耐久声明的部位按原默认分支叠加轮廓。
fn part_frame(slot: u8) -> i32 {
    match slot {
        9 => 57,
        11 => 61,
        12 => 60,
        13 => 59,
        14 => 58,
        15 => 62,
        _ => OUTLINE,
    }
}

impl CNRDBaseInterface {
    /// A43A58 从最后一个穿戴槽向前读取，首次命中阈值时才绘制一次公共底图。
    pub(in crate::game_ui) fn draw_durability(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        data: &PlayerData,
    ) -> Result<()> {
        let Some(details) = data.local_details() else {
            return Ok(());
        };
        let catalog = assets.equipment()?;
        let mut worn = [None; TYPES.len()];
        for item in &details.equipment {
            if let Some(slot) = worn.get_mut(usize::from(item.slot)) {
                *slot = Some(item);
            }
        }
        let at = [597 + scene.right_offset(), 124];
        let mut outline = false;
        for item in worn.into_iter().rev().flatten() {
            let Some(equ) = catalog.0.get(&item.id) else {
                continue;
            };
            let maximum = equ.max_durability.unwrap_or_default();
            if maximum == 0 || i32::from(item.durability) > maximum / 10 {
                continue;
            }
            if !outline {
                layout::image(scene, assets, "hud:durability", IMAGE, OUTLINE, at)?;
                outline = true;
            }
            let name = format!("hud:durability:{}", item.slot);
            let layer =
                layout::additive_image(scene, assets, &name, IMAGE, part_frame(item.slot), at)?;
            if equ.usable(item.durability) {
                scene.low_durability.push(layer);
            } else {
                scene.set_alpha(layer, 128)?;
            }
        }
        self.update_durability(scene)
    }

    /// A43B43 经 4A2510 以 250 毫秒为半周期往返；保留场景时只更新闪烁层。
    pub(super) fn update_durability(&self, scene: &mut Scene) -> Result<()> {
        if !scene.low_durability.is_empty() {
            let phase = triangle_phase(u64::from(self.status_now as u32), 250)?;
            let alpha = interpolate(153, phase as i32, 250) as u8;
            for index in 0..scene.low_durability.len() {
                scene.set_alpha(scene.low_durability[index], alpha)?;
            }
        }
        Ok(())
    }
}
