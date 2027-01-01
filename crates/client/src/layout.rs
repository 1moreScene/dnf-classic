//! 程序化页面的公共素材组合；普通图片、文字、按钮和编辑框仍由 Scene 统一管理。
use crate::{
    assets::Assets,
    font::Font,
    scene::{ControlId, Scene},
};
use anyhow::{Result, ensure};
use dnf_pvf::ui::{
    Control, Parameters as P, TextStyle,
    parameters::{Button, Image, SpriteRef},
};

pub const COMMON: &str = "interface/windowcommon.img";

/// A7433C..A74391 以 92 像素限制横坐标，命中宽度保留原图的 100 像素；首行为标题。
pub(crate) fn command_rect([x,y]:[i32;2], rows:usize)->[i32;4] {
    let height=21*(1+rows as i32);
    [x.clamp(0,640-92),y.clamp(0,(480-height).max(0)),100,height]
}

/// 入口页面只扩展底图，前景角色、按钮、输入框沿用原始坐标和命中。
pub(crate) fn page_background(
    scene: &mut Scene, assets: &mut Assets, name: &str, path: &str, frame: i32, position: [i32; 2],
) -> Result<ControlId> {
    let id = image(scene, assets, name, path, frame, position)?;
    {
        scene.mobile_wide = crate::town::mobile::width() > crate::town::VIEW_WIDTH;
        scene.mobile_backgrounds.insert(id.index());
    }
    Ok(id)
}

/// 城镇、教学和正常入本共用同一个底画控件。标题和版本标识仍按原屏幕原点绘制。
pub(crate) fn area_cutscene(
    scene: &mut Scene, assets: &mut Assets, name: &str, path: &str, frame: i32,
) -> Result<ControlId> {
    let id = image(scene, assets, name, path, frame, [0, 0])?;
    scene.area_cutscene = Some(id);
    Ok(id)
}

/// 注册一张原始 IMG 图像，保留逻辑画布和裁剪偏移。
pub fn image(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    path: &str,
    frame: i32,
    position: [i32; 2],
) -> Result<ControlId> {
    scene.add_control(
        Control::new(
            name,
            position,
            P::Image(Image {
                sprite: SpriteRef {
                    path: path.into(),
                    frame,
                },
                effect: 0,
            }),
        )?,
        assets,
    )
}

/// CNUser 缺少完整装扮数据时，在指定范围居中裁切职业默认头像。
pub(crate) fn default_face(
    scene: &mut Scene,
    assets: &mut Assets,
    job: u8,
    key: &str,
    [x, y, w, h]: [i32; 4],
) -> Result<()> {
    let path = "character/defaultfaces.img";
    let [width, height] = assets.sprite(path, job.into())?.canvas;
    let (dx, dy) = ((width - w) / 2, (height - h) / 2);
    let image = image(scene, assets, key, path, job.into(), [x - dx, y - dy])?;
    scene.set_clip(image, Some([dx, dy, w, h]))
}

/// 注册采用来源绘制状态的加法图片，使黑色背景保持原场景像素。
pub fn additive_image(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    path: &str,
    frame: i32,
    position: [i32; 2],
) -> Result<ControlId> {
    scene.add_control(
        Control::new(
            name,
            position,
            P::Image(Image {
                sprite: SpriteRef {
                    path: path.into(),
                    frame,
                },
                effect: 2,
            }),
        )?,
        assets,
    )
}

/// 按行优先的九个原始部件组合可调整尺寸面板，不向 PVF 添加新的标签。
pub fn panel(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    rect: [i32; 4],
    path: &str,
    first: i32,
) -> Result<()> {
    let [x, y, w, h] = rect;
    let a = assets.sprite(path, first)?;
    let c = assets.sprite(path, first + 2)?;
    let left = a.canvas[0];
    let right = c.canvas[0];
    let top = a.canvas[1];
    let bottom = assets.sprite(path, first + 6)?.canvas[1];
    ensure!(
        w >= left + right && h >= top + bottom,
        "panel smaller than corners"
    );
    let xs = [x, x + left, x + w - right];
    let ys = [y, y + top, y + h - bottom];
    let widths = [left, w - left - right, right];
    let heights = [top, h - top - bottom, bottom];
    for row in 0..3 {
        for column in 0..3 {
            let id = image(
                scene,
                assets,
                &format!("{name}-{row}-{column}"),
                path,
                first + (row * 3 + column) as i32,
                [xs[column], ys[row]],
            )?;
            scene.set_image_tiling(id, [widths[column], heights[row]])?;
        }
    }
    Ok(())
}

/// 创建公共四态文字按钮，中文不写入或覆盖原 IMG。
pub fn button(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    name: &str,
    label: &str,
    position: [i32; 2],
    first: i32,
) -> Result<ControlId> {
    let id = scene.add_control(
        Control::new(
            name,
            position,
            P::TextButton {
                button: Button {
                    path: COMMON.into(),
                    frames: [first, first + 1, first + 2, first + 3],
                },
                string_id: 0,
            },
        )?,
        assets,
    )?;
    scene.set_text(id, label, font)?;
    Ok(id)
}

/// 按原编号词条创建文字按钮，避免页面自行改写来源文案。
pub fn numbered_button(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    name: &str,
    string_id: i32,
    position: [i32; 2],
    first: i32,
) -> Result<ControlId> {
    let label = assets
        .strings
        .get(&string_id)
        .ok_or_else(|| anyhow::anyhow!("button string {string_id} missing"))?
        .clone();
    button(scene, assets, font, name, &label, position, first)
}

/// 创建采用公共原生字体样式的标签。
pub fn text(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    name: &str,
    value: &str,
    rect: [i32; 4],
    rgba: [u8; 4],
) -> Result<ControlId> {
    let [x, y, width, _] = rect;
    let id = scene.add_control(
        Control::new(
            name,
            [x, y],
            P::Text(TextStyle {
                string_id: 0,
                width: u16::try_from(width)?,
                alignment: 0,
                bold: false,
                outline: false,
                line_limit: 1,
                rgba,
            }),
        )?,
        assets,
    )?;
    scene.set_text(id, value, font)?;
    Ok(id)
}

/// 单行词条保留原锚点与对齐，超出相邻图标时优先平移，仍放不下才均摊字距差。
/// 和复活提示的原做法一样，保留字体、词条、数字和末尾的按键名，不用省略号替代。
pub(crate) fn fitted_text(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    name: &str,
    value: &str,
    [x, y]: [i32; 2],
    style: TextStyle,
    [left, right]: [i32; 2],
) -> Result<()> {
    let width = font.width(value)?;
    let available = right - left;
    ensure!(available > 0 && style.line_limit == 1, "invalid single-line bounds");
    let delta = i32::from(style.width) - width;
    let offset = match style.alignment {
        1 => delta.div_euclid(2),
        2 => delta,
        _ => 0,
    };
    let excess = width - available;
    let line = TextStyle { width: u16::MAX, alignment: 0, ..style };
    if excess <= 0 {
        let start = (x + offset).clamp(left, right - width);
        styled_text(scene, assets, font, name, value, [start, y], line)?;
    } else {
        let gaps = (value.chars().count() as i32 - 1).max(1);
        let mut pen = left;
        for (i, ch) in value.chars().enumerate() {
            let mut bytes = [0; 4];
            let glyph = ch.encode_utf8(&mut bytes);
            let offset = i as i32 * excess / gaps;
            styled_text(scene, assets, font, &format!("{name}-{i}"), glyph, [pen - offset, y], line)?;
            pen += font.width(glyph)?;
        }
    }
    Ok(())
}

/// 注册带完整公共文字参数的标签，保留调用方已核实的对齐、描边及颜色。
pub fn styled_text(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    name: &str,
    value: &str,
    position: [i32; 2],
    style: TextStyle,
) -> Result<ControlId> {
    let id = scene.add_control(Control::new(name, position, P::Text(style))?, assets)?;
    scene.set_text(id, value, font)?;
    Ok(id)
}

/// 按实际字距换行并保留硬换行，供正文滚动消费者复用。
pub fn lines(font: &mut Font, text: &str, width: i32) -> Result<Vec<String>> {
    lines_with_prefix(font, text, width, "", "")
}

/// BC3060 的关键词颜色范围在换行后继续保留；同一关键词跨行时也不丢失颜色。
pub(crate) fn highlighted_lines(
    font: &mut Font,
    text: &str,
    width: i32,
    highlight: &str,
) -> Result<Vec<Vec<(String, bool)>>> {
    ensure!(!highlight.is_empty(), "empty text highlight");
    let text = text.replace('\r', "");
    let ranges: Vec<_> = text
        .match_indices(highlight)
        .map(|(at, word)| at..at + word.len())
        .collect();
    let mut offset = 0;
    let mut result = Vec::new();
    for line in lines(font, &text, width)? {
        let mut runs: Vec<(String, bool)> = Vec::new();
        for (at, ch) in line.char_indices() {
            let marked = ranges.iter().any(|range| range.contains(&(offset + at)));
            if let Some((value, _)) = runs.last_mut().filter(|(_, previous)| *previous == marked) {
                value.push(ch);
            } else {
                runs.push((ch.to_string(), marked));
            }
        }
        offset += line.len();
        if text[offset..].starts_with('\n') {
            offset += 1;
        }
        result.push(runs);
    }
    Ok(result)
}

/// 用同一套字距和硬换行处理首行前缀及续行缩进，前缀本身不参与断行。
pub(crate) fn lines_with_prefix(
    font: &mut Font,
    text: &str,
    width: i32,
    first: &str,
    indent: &str,
) -> Result<Vec<String>> {
    let mut result = Vec::new();
    let mut line = first.to_owned();
    let mut used = font.width(first)?;
    let mut has_text = false;
    for ch in text.chars().filter(|&ch| ch != '\r') {
        let advance = font.width(ch.encode_utf8(&mut [0; 4]))?;
        if ch == '\n' || (has_text && used + advance > width) {
            result.push(line);
            line = indent.to_owned();
            used = font.width(indent)?;
            has_text = false;
        }
        if ch != '\n' {
            line.push(ch);
            used += advance;
            has_text = true;
        }
    }
    result.push(line);
    Ok(result)
}

/// 装扮栏和长列表共用原箭头、轨道和滑块，整块内容区接收滚轮。
pub(crate) fn vertical_scroll(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    [x, y, width, height]: [i32; 4],
    range_max: u32,
    row: usize,
) -> Result<()> {
    let scroll = scene.add_control(
        Control::new(
            name,
            [x + width - 9, y],
            P::VScroll(dnf_pvf::ui::parameters::Scroll {
                up: Button {
                    path: COMMON.into(),
                    frames: [16, 17, 18, 19],
                },
                down: Button {
                    path: COMMON.into(),
                    frames: [22, 23, 24, 25],
                },
                track: SpriteRef {
                    path: COMMON.into(),
                    frame: 28,
                },
                thumb_frame: 20,
                range_max,
            }),
        )?,
        assets,
    )?;
    scene.set_size(scroll, [9, height])?;
    scene.set_value(scroll, row.try_into()?)?;
    scene.set_scroll_thumb_hover(scroll, 21, assets)?;
    scene.register_scroll_region(scroll, [9 - width, 0, width, height])
}

/// ADE096 查找父 ANI 的同名 ALS。每个子动画使用单独的时钟，随控件一同销毁。
pub(crate) fn layered_animation(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    path: &str,
    position: [i32; 2],
) -> Result<()> {
    let script = dnf_pvf::als::AnimationLayerScript::parse(&assets.pvf.read(&format!("{path}.als"))?)?;
    let mut layers = vec![(0, name.to_owned(), path.to_owned())];
    for (layer, label, relative) in script.initial_layers()? {
        layers.push((layer, format!("{name}:{label}"), dnf_pvf::town::resolve(path, relative)?));
    }
    layers.sort_by_key(|row| row.0);
    for (_, id, path) in layers {
        scene.add_control(Control::new(id, position, P::Animation { path })?, assets)?;
    }
    Ok(())
}
