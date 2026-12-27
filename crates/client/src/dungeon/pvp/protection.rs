//! 头顶保护条只消费当前帧的受击进度。所有决斗模式使用 90cn 的蓝色浮空槽、黄色倒地槽和橙色站立槽。
use super::{Overhead, REVISION};
use crate::{
    assets::{Assets, Sprite},
    layout,
    scene::Scene,
};
use anyhow::Result;

// 90cn 原图 0..2 的非透明范围最大为 39 × 21。底槽左端空出 16 像素，填充上下各留 2 像素黑边。
const LABEL_WIDTH: i32 = 39;
const ROW_HEIGHT: i32 = 21;
const FILL_LEFT: i32 = 16;
const BORDER: i32 = 2;

/// 字图盖住原图左端的空槽，右缘到彩条保留一道黑边。整组宽度也用于角色间避让。
pub(super) fn width(base: &Sprite) -> i32 {
    LABEL_WIDTH + BORDER + base.width as i32 - FILL_LEFT
}

/// 进度是已经消耗的比例。由战斗逻辑判定何时扣掉最后一像素，零余额保留空槽到脱离该阶段。
fn remaining(used: f64, width: i32) -> i32 {
    width - (used * f64::from(width)) as i32
}

/// 底槽和填充共用 IMG 的逻辑原点，裁剪仅作用在填充像素上。整组随姓名一起参与地图震屏。
pub(super) fn draw_revision(
    scene: &mut Scene,
    assets: &mut Assets,
    base: &Sprite,
    row: &mut Overhead<'_>,
) -> Result<()> {
    row.head[1] -= row.progress.iter().filter(|&&used| used > 0.).count() as i32 * ROW_HEIGHT;
    let [x, y] = row.head;
    let right = x - width(base) / 2 + LABEL_WIDTH;
    // 4B4B70 的姓名从锚点上方 24 像素开始，留满一行 16 像素后排字图。
    let mut row_top = y - 24 + 16;
    // 原图 6、5、4 是填充，2、1、0 是对应的中文。无累计的阶段不占行。
    for ((name, frame, label_frame), used) in [("air", 6, 2), ("down", 5, 1), ("standing", 4, 0)]
        .into_iter()
        .zip(row.progress)
    {
        if used <= 0. {
            continue;
        }
        let key = format!("actor-{}-protection-{name}", row.owner.actor_id);
        let fill = assets.sprite(REVISION, frame)?;
        let [left, top] = fill.trim;
        let position = [
            right + BORDER - left,
            row_top + (ROW_HEIGHT - base.height as i32) / 2,
        ];
        layout::image(scene, assets, &format!("{key}-base"), REVISION, 3, position)?;
        let id = layout::image(scene, assets, &key, REVISION, frame, position)?;
        let width = remaining(used, fill.width as i32);
        scene.set_image_clip(id, Some([left, top, width, fill.height as i32]))?;
        // 保留原始描边和字形，按实际可见范围右对齐，不把 65 × 32 的透明画布算进占位。
        let label = assets.sprite(REVISION, label_frame)?;
        let origin = [
            right - label.width as i32 - label.trim[0],
            row_top + (ROW_HEIGHT - label.height as i32) / 2 - label.trim[1],
        ];
        layout::image(
            scene,
            assets,
            &format!("{key}-label"),
            REVISION,
            label_frame,
            origin,
        )?;
        row_top += ROW_HEIGHT;
    }
    Ok(())
}
