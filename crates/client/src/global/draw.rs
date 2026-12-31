//! 逻辑画布沿用当前投影、裁剪和局部重绘记录。
use crate::canvas::Canvas;

/// A1322 在现有画布绘制矩形，颜色仍按 RGBA 分量传入。
pub fn DrawBox(canvas: &mut Canvas, x: i32, y: i32, width: i32, height: i32, rgba: [u8; 4]) {
    canvas.rect(x, y, width, height, rgba);
}
/// A1156 局部裁剪与父容器相交，返回本次绘制前的边界。
pub fn setClip(canvas: &mut Canvas, rect: [i32; 4]) -> Option<[i32; 4]> {
    canvas.intersect_clip(rect)
}
/// A1157 恢复本次进入前的裁剪，避免清掉父窗口限制。
pub fn releaseClip(canvas: &mut Canvas, previous: Option<[i32; 4]>) -> Option<[i32; 4]> {
    canvas.clip(previous)
}

/// A1259 快捷栏使用同一图标、等级、指令封印与冷却遮罩绘制顺序。
pub(crate) use crate::game_ui::quickslot::DrawSkillIcon;

/// A1184 ADB674、ADA3AF 解析实际播放实例的阴影覆盖位，未覆盖时沿用该层原有声明。
pub fn GetShadowTypeByAnimation(instance: Option<bool>, declared: bool) -> bool {
    instance.unwrap_or(declared)
}

/// A989 5A37A0 取每个整数的低八位，按小端 RGBA 顺序打包。
pub const fn RGBA(r: i32, g: i32, b: i32, a: i32) -> u32 {
    u32::from_le_bytes([r as u8, g as u8, b as u8, a as u8])
}
/// A988 5A3760 最高字节为不透明。
pub const fn RGB(r: i32, g: i32, b: i32) -> u32 {
    RGBA(r, g, b, 255)
}
/// A990 5A3780 仅改变白色的透明度。
pub const fn ALPHA(a: i32) -> u32 {
    RGBA(255, 255, 255, a)
}

/// A1177 51BE10、48F660 根据当前层滚动率和相机横坐标投影，触控画布的留边仍由场景应用。
pub fn GetScreenXPos(x: i32, camera: i32, rate: i32) -> i32 {
    x - camera * rate / 100
}
/// A1178 51BE50、48F6C0 先扣除世界高度再应用地图的纵向原点。
pub fn GetScreenYPos(y: i32, z: i32, camera: i32, offset: i32) -> i32 {
    y - z + offset - camera
}
/// A1324 5A3090 使用当前画布的单像素提交，保留裁剪、透明混合与局部重绘。
pub fn PutPixel(canvas: &mut Canvas, x: i32, y: i32, rgba: [u8; 4]) {
    canvas.blend(x, y, rgba)
}

use crate::{assets::Sprite, canvas::SpriteStyle};

/// A1318 11A9380 当前主体帧 IMG 的裁剪宽度，无 IMG 时返回负一。
pub fn GetWidthObject(image: Option<&Sprite>) -> i32 {
    image.map_or(-1, |s| s.width as i32)
}
/// A1319 11A9390 当前主体帧 IMG 的裁剪高度，不代替碰撞高度或逻辑身高。
pub fn GetHeightObject(image: Option<&Sprite>) -> i32 {
    image.map_or(-1, |s| s.height as i32)
}

/// A1152 AD9230、54A6C0 提交已按当前实例采样的图像与锚点。附层顺序、裁剪与可见性由持有者协调。
pub fn drawCurrentFrame(
    canvas: &mut Canvas,
    sprite: &Sprite,
    at: [i32; 2],
    offset: [i32; 2],
    style: SpriteStyle,
) {
    canvas.sprite_anchored(sprite, at, offset, style);
}
/// A1153 AD8760 对当前帧应用已有的效果与混色参数，独立于动画原始帧表。
pub fn drawCurrentFrameEffect_SIMPLE(
    canvas: &mut Canvas,
    sprite: &Sprite,
    at: [i32; 2],
    offset: [i32; 2],
    style: SpriteStyle,
) {
    drawCurrentFrame(canvas, sprite, at, offset, style);
}
/// A1258 AD95AE、AD95E5 额外一遍使用实例调制后的透明度，单色效果由独立颜色通道承载。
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
/// A1256 AD8BD0 对队列中指定帧按已选择的 IMG、帧偏移和实例样式绘制。此处不推进播放器。
pub fn DrawSpecificFrame(
    canvas: &mut Canvas,
    sprite: &Sprite,
    at: [i32; 2],
    offset: [i32; 2],
    style: SpriteStyle,
) {
    canvas.sprite_anchored(sprite, at, offset, style);
}
/// A1257 AD5DA0 指定帧以独立混色、效果和缩放值绘制，保留原帧锚点。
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

/// A1321 只接受正面积交集。保留交集供同一绘制指令裁剪，边缘相接时返回空。
pub fn IsIntersectRect(a: [i32; 4], b: [i32; 4]) -> Option<[i32; 4]> {
    let r = crate::canvas::intersection(a, b);
    (r[2] > 0 && r[3] > 0).then_some(r)
}

pub(crate) use crate::town::draw_order::ChangeDrawLayer;

/// A1339 600FD0、601090 以本场景的普通层投影检测效果来源。保持当前宽屏的左闭右开范围。
pub(crate) fn IsInScreenCollisionObject(world: &crate::town::MapScene, origin: [i32; 3]) -> bool {
    world.in_view(origin)
}
