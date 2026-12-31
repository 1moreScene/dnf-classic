//! 逻辑画布沿用当前投影、裁剪和局部重绘记录。
use crate::canvas::Canvas;

/// A1322 在画布指定位置用给定的 RGBA 颜色填充矩形，超出当前裁剪范围的部分不绘制。
pub fn DrawBox(canvas: &mut Canvas, x: i32, y: i32, width: i32, height: i32, rgba: [u8; 4]) {
    canvas.rect(x, y, width, height, rgba);
}
/// A1156 将绘制范围限制在指定矩形与当前裁剪区的交集，返回原裁剪区供 `releaseClip` 恢复。
pub fn setClip(canvas: &mut Canvas, rect: [i32; 4]) -> Option<[i32; 4]> {
    canvas.intersect_clip(rect)
}
/// A1157 恢复先前保存的裁剪区，返回被替换的裁剪区。传入 `None` 取消裁剪限制。
pub fn releaseClip(canvas: &mut Canvas, previous: Option<[i32; 4]>) -> Option<[i32; 4]> {
    canvas.clip(previous)
}

/// A1259 在快捷栏指定位置绘制技能图标、等级、封印标记和冷却遮罩。
pub(crate) use crate::game_ui::quickslot::DrawSkillIcon;

/// A1184 判断本次动画绘制是否显示阴影。实例没有指定时沿用图层的设置。
pub fn GetShadowTypeByAnimation(instance: Option<bool>, declared: bool) -> bool {
    instance.unwrap_or(declared)
}

/// A989 将红、绿、蓝和透明度合成一个颜色值。每个分量取低 8 位，红色在最低字节，透明度在最高字节。
pub const fn RGBA(r: i32, g: i32, b: i32, a: i32) -> u32 {
    u32::from_le_bytes([r as u8, g as u8, b as u8, a as u8])
}
/// A988 用红、绿、蓝三个分量生成完全不透明的颜色值。
pub const fn RGB(r: i32, g: i32, b: i32) -> u32 {
    RGBA(r, g, b, 255)
}
/// A990 生成指定透明度的白色，0 表示全透明，255 表示完全不透明。
pub const fn ALPHA(a: i32) -> u32 {
    RGBA(255, 255, 255, a)
}

/// A1177 将世界横坐标投影为屏幕横坐标，考虑相机位置和当前图层的水平滚动百分比。
pub fn GetScreenXPos(x: i32, camera: i32, rate: i32) -> i32 {
    x - camera * rate / 100
}
/// A1178 将世界纵深和离地高度投影为屏幕纵坐标，考虑相机位置和地图的纵向偏移。
pub fn GetScreenYPos(y: i32, z: i32, camera: i32, offset: i32) -> i32 {
    y - z + offset - camera
}
/// A1324 将指定 RGBA 颜色混合到画布上的一个像素，遵守当前裁剪范围。
pub fn PutPixel(canvas: &mut Canvas, x: i32, y: i32, rgba: [u8; 4]) {
    canvas.blend(x, y, rgba)
}

use crate::{assets::Sprite, canvas::SpriteStyle};

/// A1318 返回当前主体帧裁剪后的图像宽度（像素）。没有图像时返回 -1。
pub fn GetWidthObject(image: Option<&Sprite>) -> i32 {
    image.map_or(-1, |s| s.width as i32)
}
/// A1319 返回当前主体帧裁剪后的图像高度（像素）。没有图像时返回 -1。
pub fn GetHeightObject(image: Option<&Sprite>) -> i32 {
    image.map_or(-1, |s| s.height as i32)
}

/// A1152 按指定锚点、帧偏移和绘制样式在画布上绘制动画当前帧。
pub fn drawCurrentFrame(
    canvas: &mut Canvas,
    sprite: &Sprite,
    at: [i32; 2],
    offset: [i32; 2],
    style: SpriteStyle,
) {
    canvas.sprite_anchored(sprite, at, offset, style);
}
/// A1153 使用样式中已有的特效和混色绘制当前帧，不修改动画本身。
pub fn drawCurrentFrameEffect_SIMPLE(
    canvas: &mut Canvas,
    sprite: &Sprite,
    at: [i32; 2],
    offset: [i32; 2],
    style: SpriteStyle,
) {
    drawCurrentFrame(canvas, sprite, at, offset, style);
}
/// A1258 为当前帧额外绘制一次指定效果，支持单色着色，效果透明度与实例透明度叠乘。
pub fn DrawCurrentFrameEffect_SIMPLE(
    canvas: &mut Canvas,
    sprite: &Sprite,
    at: [i32; 2],
    offset: [i32; 2],
    mut style: SpriteStyle,
    mode: i16,
    rgba: [u8; 4],
    monochrome: bool,
    alpha: u8,
) {
    let [r, g, b, a] = rgba;
    style.effect = mode;
    style.effect_rgb = monochrome.then_some([r, g, b]);
    let opacity = ((u32::from(a) * u32::from(alpha) + 127) / 255) as i32;
    style.rgba = if monochrome {
        ALPHA(opacity)
    } else {
        RGBA(r.into(), g.into(), b.into(), opacity)
    }
    .to_le_bytes();
    drawCurrentFrameEffect_SIMPLE(canvas, sprite, at, offset, style);
}
/// A1256 在指定锚点绘制选定帧的图像，不改变动画的播放进度。
pub fn DrawSpecificFrame(
    canvas: &mut Canvas,
    sprite: &Sprite,
    at: [i32; 2],
    offset: [i32; 2],
    style: SpriteStyle,
) {
    canvas.sprite_anchored(sprite, at, offset, style);
}
/// A1257 使用本次指定的缩放、混色和特效绘制选定帧，保留原帧锚点。
pub fn DrawSpecificFrameEffect_SIMPLE(
    canvas: &mut Canvas,
    sprite: &Sprite,
    at: [i32; 2],
    offset: [i32; 2],
    scale: [f32; 2],
    rgba: [u8; 4],
    effect: i16,
) {
    DrawSpecificFrame(
        canvas,
        sprite,
        at,
        offset,
        SpriteStyle {
            scale,
            rgba,
            effect,
            ..Default::default()
        },
    );
}

/// A1321 返回两个矩形重叠的区域。没有重叠或仅边缘相接时返回 `None`。
pub fn IsIntersectRect(a: [i32; 4], b: [i32; 4]) -> Option<[i32; 4]> {
    let r = crate::canvas::intersection(a, b);
    (r[2] > 0 && r[3] > 0).then_some(r)
}

pub(crate) use crate::town::draw_order::ChangeDrawLayer;

/// A1339 判断指定世界坐标投影到普通图层后是否落在当前视口内。
pub(crate) fn IsInScreenCollisionObject(world: &crate::town::MapScene, origin: [i32; 3]) -> bool {
    world.in_view(origin)
}
