//! 51C590 在普通层的主体之前绘制阴影。复用已选中的外观帧，不创建第二套动画。
#[cfg(test)]
#[path = "shadow/shadow_test.rs"]
mod tests;

use crate::{
    animation::Frame,
    assets::Assets,
    canvas::{Canvas, SpriteStyle},
    scene::Scene,
};
use anyhow::{Context, Result};
use dnf_game::character::character_entry::ShadowType;
use std::{collections::BTreeMap, ops::Range};

#[derive(Default)]
pub(crate) struct GroundShadows {
    kind: ShadowType,
    // 按脚底 Y 排列的地面附层和阵营光圈之后，下一次提交控件的位置。
    ground: Vec<(i32, usize)>,
    batches: BTreeMap<usize, Vec<Shadow>>,
}

struct Shadow {
    layers: Range<usize>,
    body: usize,
    anchor: [i32; 2],
    z: i32,
}

impl GroundShadows {
    /// 普通层入口。没有地面图像时也要在第一个主体之前绘制。
    pub(crate) fn begin(&mut self, kind: ShadowType, before: usize) {
        self.kind = kind;
        self.after_ground(i32::MIN, before);
    }

    /// 4A7513 先提交当前地面图像，再投影同一落点的主体。
    pub(crate) fn after_ground(&mut self, depth: i32, before: usize) {
        self.ground.push((depth, before));
    }

    /// 51BE50 的高度系数为零，脚底坐标不带浮空位移，也不叠加受击时的主体抖动。
    pub(crate) fn register(
        &mut self,
        layers: Range<usize>,
        body_layer: usize,
        screen: [i32; 2],
        position: [i32; 3],
    ) {
        let [_, y, z] = position;
        let index = self.ground.partition_point(|&(depth, _)| depth <= y);
        if index == 0 {
            return;
        }
        let before = self.ground[index - 1].1;
        self.batches.entry(before).or_default().push(Shadow {
            body: layers.start + body_layer,
            layers,
            anchor: [screen[0], screen[1].saturating_add(z)],
            z,
        });
    }

    /// B2D816 的显示开关与 AD5F35 的当前特效等级分开读取，自动档可在场景内变化。
    pub(crate) fn draw(
        &self,
        before: usize,
        scene: &Scene,
        assets: &mut Assets,
        canvas: &mut Canvas,
    ) -> Result<()> {
        let Some(batch) = self.batches.get(&before) else {
            return Ok(());
        };
        let options = &assets.options.game.0;
        if options[0] == 0 {
            return Ok(());
        }
        let kind = self
            .kind
            .activate(assets.effect_monitor.frame(options[3]).grade);
        for shadow in batch {
            shadow.draw(kind, scene, assets, canvas)?;
        }
        Ok(())
    }
}

impl Shadow {
    /// AD7030 的父动画关闭时整棵树跳过。仅高档倒影递归负层和非负层。
    fn draw(
        &self,
        kind: ShadowType,
        scene: &Scene,
        assets: &mut Assets,
        canvas: &mut Canvas,
    ) -> Result<()> {
        let enabled = |i: usize| {
            let state = &scene.states[i];
            let Some(player) = &scene.players[i] else {
                return false;
            };
            // 城镇各层独立推进。战斗附层只借主体的时刻，保留自身 ANI 的阴影声明。
            let frame = &player.clip.frames[player.state.frame];
            let shadow = if i == self.body || scene.has_game_clock(i) {
                crate::global::draw::GetShadowTypeByAnimation(player.shadow_override, frame.shadow)
            } else {
                frame.shadow
            };
            state.alive && state.visible && state.alpha != 0 && shadow
        };
        if !enabled(self.body) {
            return Ok(());
        }
        let layers = if kind == ShadowType::Mirror {
            self.layers.clone()
        } else {
            self.body..self.body + 1
        };
        for i in layers {
            if i != self.body && !enabled(i) {
                continue;
            }
            let player = scene.players[i]
                .as_ref()
                .context("missing shadow animation")?;
            let frame = player.visual();
            let Some((path, number)) = &frame.image else {
                continue;
            };
            let state = &scene.states[i];
            // AD7F30 写入 +12C 的单色附加绘制，AD5F12 只读帧自身的 Alpha。
            let alpha = state.animation_alpha.unwrap_or(frame.rgba[3]);
            let alpha = ((u32::from(alpha) * u32::from(state.alpha) + 127) / 255) as u8;
            let left = scene.mirrored_animations.contains(&i);
            let Some(style) = projection(kind, &frame, left, player.visual_scale, alpha) else {
                continue;
            };
            let sprite = assets.sprite(path, *number)?;
            let (anchor, offset) = self.transform(kind, &frame, &sprite);
            canvas.sprite_anchored(&sprite, anchor, offset, style);
        }
        Ok(())
    }

    /// AD5F45..AD5F8F 的 COORD=1 使用裁剪矩形中心，改变枢轴而不改变原始帧坐标。
    fn transform(
        &self,
        kind: ShadowType,
        frame: &Frame,
        sprite: &crate::assets::Sprite,
    ) -> ([i32; 2], [i32; 2]) {
        let mut anchor = self.anchor;
        let dz = (f64::from(self.z) * f64::from(0.1_f32)) as i32;
        anchor[1] = anchor[1].saturating_add(if kind == ShadowType::Mirror { dz } else { -dz });
        if !frame.centered {
            return (anchor, frame.position);
        }
        let center = [
            sprite.trim[0] + (sprite.width / 2) as i32,
            sprite.trim[1] + (sprite.height / 2) as i32,
        ];
        for k in 0..2 {
            anchor[k] = anchor[k]
                .saturating_add(frame.position[k])
                .saturating_add(center[k]);
        }
        (anchor, center.map(|v| -v))
    }
}

/// 4A7608 的参数和 AD5EE0 的三条绘制路径。朝向只改变附加角度的符号。
fn projection(
    kind: ShadowType,
    frame: &Frame,
    left: bool,
    scale: f32,
    alpha: u8,
) -> Option<SpriteStyle> {
    let facing = if left { -1.0 } else { 1.0 };
    let [x, y] = frame.scale.map(|axis| axis * scale);
    let opacity = (u16::from(alpha) * 100 / 255) as u8;
    let mut style = SpriteStyle {
        flip: frame.flip,
        ..Default::default()
    };
    if kind == ShadowType::Mirror {
        if frame.effect == 2 {
            return None;
        }
        style.rgba[3] = opacity.saturating_sub(50);
        style.scale = [-facing * x, y];
        // D2BD70 存储的双精度常量是 3.14，不能替换为 π。
        #[allow(clippy::approx_constant)]
        const ANGLE: f64 = 3.14;
        style.rotation = (f64::from(frame.rotation) + f64::from(facing) * ANGLE) as f32;
    } else {
        style.rgba = [
            0,
            0,
            0,
            if kind == ShadowType::MoreDarker {
                255
            } else {
                opacity
            },
        ];
        style.scale = [facing * x, y * 0.3];
        style.rotation = frame.rotation + facing * 0.4;
    }
    (style.rgba[3] != 0).then_some(style)
}
