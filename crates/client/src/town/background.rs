//! MAP 中逐块摆放的滚动动画仍是独立对象，不能按背景平铺额外创建图块。
use crate::assets::Assets;
use anyhow::Result;
use dnf_pvf::town::{Layer, Map, MapAnimation, resolve};
use std::collections::BTreeMap;

/// 按原声明顺序保留绘制实例，只在装图时将同层同路径的远景和中景锚点分组检查。
pub(super) fn resolve_animations(
    assets: &mut Assets,
    owner: &str,
    map: &Map,
) -> Result<Vec<MapAnimation>> {
    let mut visuals = Vec::with_capacity(map.animations.len());
    for a in &map.animations {
        visuals.push(MapAnimation {
            path: resolve(owner, &a.path)?,
            layer: a.layer,
            position: a.position,
        });
    }
    let mut rows = BTreeMap::new();
    for a in &mut visuals {
        if matches!(a.layer, Layer::Distantback | Layer::Middleback) {
            rows.entry((a.layer.draw_order(), a.path.as_str()))
                .or_insert_with(Vec::new)
                .push(&mut a.position);
        }
    }
    for ((order, path), mut row) in rows {
        // 只排序锚点的借用，不改变原声明的绘制顺序。
        if row.len() < 3 {
            continue;
        }
        row.sort_unstable_by_key(|p| p[0]);
        let clip = assets.animation(path)?;
        if let [frame] = clip.frames.as_slice()
            && order == Layer::Distantback.draw_order()
            && row[0][0] > 0
        {
            align_continuation(assets, owner, map, frame, &mut row)?;
        }
        let [first, end] = clip.frames.as_slice() else {
            continue;
        };
        let Some((image, number)) = &first.image else {
            continue;
        };
        if !clip.looping
            || !first.interpolate
            || first.delay == 0
            || end.delay != 0
            || first.image != end.image
            || first.position[1] != end.position[1]
            || first.scale != [1.; 2]
            || end.scale != first.scale
            || first.rotation != 0.
            || end.rotation != 0.
            || first.flip != 0
            || first.clip.is_some()
        {
            continue;
        }
        // 此类 ANI 平移的是裁剪后的像素宽度，例如 631，而 IMG 画布宽为 640。
        let step = first.position[0].abs_diff(end.position[0]);
        if step != 0
            && let Some((i, target)) = strip_correction(&row, i64::from(step))
            && step as usize == assets.sprite(image, *number)?.width
        {
            *row[i] = target;
        }
    }
    Ok(visuals)
}

/// 仅修正整排中唯一偏离周期的内部锚点。首尾不符、多个偏差或不同 Z 时保留声明。
fn strip_correction(row: &[&mut [i32; 3]], step: i64) -> Option<(usize, [i32; 3])> {
    let [x, y, z] = *row[0];
    let mut correction = None;
    for (i, point) in row.iter().enumerate() {
        let expected = i32::try_from(i64::from(x) + i as i64 * step).ok()?;
        if point[2] != z || (i > 0 && row[i - 1][0] == point[0]) {
            return None;
        }
        if point[0] != expected || point[1] != y {
            if correction.is_some() || i + 1 == row.len() {
                return None;
            }
            correction = Some((i, [expected, y, z]));
        }
    }
    correction
}

/// 扩展地图的远景可由上方平铺背景和下方一排独立 ANI 拼成。要求中间至少一对完整
/// 图块与上方画布的下边界、列宽、原点全部吻合，才能据此还原缺口处的首尾坐标。
fn align_continuation(
    assets: &mut Assets,
    owner: &str,
    map: &Map,
    lower: &crate::animation::Frame,
    row: &mut [&mut [i32; 3]],
) -> Result<()> {
    let plain = |f: &crate::animation::Frame| {
        f.scale == [1.; 2] && f.rotation == 0. && f.flip == 0 && f.clip.is_none()
    };
    let mut backgrounds = map
        .background_animations
        .iter()
        .filter(|bg| bg.below && bg.layer == Layer::Distantback);
    let Some(bg) = backgrounds.next() else {
        return Ok(());
    };
    if row.len() < 4
        || map.extended_tiles.is_empty()
        || !plain(lower)
        || row.iter().any(|p| p[2] != 0)
        || backgrounds.next().is_some()
        || row[1][0].checked_mul(2) != Some(row[2][0])
        || row[0][0] >= row[1][0]
    {
        return Ok(());
    }
    let Some((image, number)) = &lower.image else {
        return Ok(());
    };
    let base = assets.sprite(image, *number)?;
    let width = base.canvas[0];
    if base.width != width as usize || base.trim != [0, 0] || lower.position != [0, 0] {
        return Ok(());
    }
    let clip = assets.animation(&resolve(owner, &bg.path)?)?;
    let [upper] = clip.frames.as_slice() else {
        return Ok(());
    };
    let Some((image, number)) = &upper.image else {
        return Ok(());
    };
    let top = assets.sprite(image, *number)?;
    if !plain(upper)
        || upper.position[0] != 0
        || top.canvas[0] != width
        || top.trim[1] + top.height as i32 != top.canvas[1]
    {
        return Ok(());
    }
    let y = i32::try_from(
        i64::from(upper.position[1]) + i64::from(top.canvas[1]) - i64::from(super::WORLD_Y_OFFSET),
    )?;
    let last = row.len() - 1;
    if let Some(right) = width.checked_mul(last.try_into()?)
        && (1..last).all(|i| *row[i] == [i as i32 * width, y, 0])
    {
        *row[0] = [0, y, 0];
        *row[last] = [right, y, 0];
    }
    Ok(())
}
