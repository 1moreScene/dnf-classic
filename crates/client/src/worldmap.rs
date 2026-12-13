//! 地下城选择。底图、地下城图像、可点击区域均来自当前 TWN 所指的 WDM 和 DGN。
use crate::{
    assets::Assets,
    font::Font,
    layout,
    scene::{ControlId, Scene},
};
use anyhow::{Context, Result};
use dnf_pvf::{
    town::{Dungeon, WorldMap},
    ui::{Control, Parameters, parameters::Button},
};
use serde::Serialize;

/// 9F5DD0、9F5E90、9F5C30 与 9F5CC0 共用的地下城说明窗口。只有当前悬停项可见。
fn dungeon_info(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    index: usize,
    d: &Dungeon,
    [dx, dy, dw, dh]: [i32; 4],
) -> Result<()> {
    const IMAGE: &str = "Interface/DungeonInfo/DungeonInfo.img";
    let name = format!("worldmap-info-{index}");
    let mut lines = Vec::new();
    if let Some([item, count, consume]) = d.required_item
        && item != -1
    {
        let key = Dungeon::entry_item_name(&assets.pvf, item)?;
        let material = assets.script_text(&key)?;
        let text = assets
            .strings
            .getStr(if consume != 0 { 0x835 } else { 0x836 })?
            .replace("%s", &material)
            .replace("%d", &count.to_string());
        for line in layout::lines(font, &text, 245)? {
            lines.push((line, [0, 255, 255, 255]));
        }
        lines.push((String::new(), [255; 4]));
    }
    for line in layout::lines(font, &assets.script_text(&d.explain)?, 245)? {
        lines.push((line, [255; 4]));
    }
    // 99FA70/99FF30 负责摆放时的宽高，98FDE0/98FE10 负责类型二的九块面板尺寸。
    let columns = 20;
    let rows = i32::try_from(lines.len())? + 2;
    let width = (columns + 1) * 12;
    let height = rows * 13 + 12;
    let x = (dx - (width - dw) / 2).clamp(0, 640 - width);
    let y = if dy >= height {
        dy - height
    } else if dy + dh + height <= 480 {
        dy + dh
    } else {
        0
    };
    layout::panel(
        scene,
        assets,
        &name,
        [x, y, columns * 12 + 18, rows * 13 + 18],
        "Interface/Community.img",
        26,
    )?;
    layout::image(
        scene,
        assets,
        &format!("{name}-header"),
        IMAGE,
        0,
        [x, y - 14],
    )?;
    let mut pen = x + 150;
    for (part, value) in d.recommended().into_iter().enumerate() {
        if part > 0 {
            layout::image(
                scene,
                assets,
                &format!("{name}-range"),
                IMAGE,
                11,
                [pen, y + 14],
            )?;
            pen += assets.sprite(IMAGE, 11)?.canvas[0];
        }
        scene.add_control(
            Control::new(
                format!("{name}-number-{part}"),
                [pen, y + 10],
                Parameters::NumberSet(dnf_pvf::ui::parameters::NumberSet {
                    path: IMAGE.into(),
                    first_frame: 0,
                    digits: 2,
                    spacing: 0,
                    alignment: 0,
                    value,
                    zero_pad: false,
                }),
            )?,
            assets,
        )?;
        for digit in value.to_string().bytes() {
            pen += assets.sprite(IMAGE, i32::from(digit - b'0') + 1)?.canvas[0];
        }
    }
    for (i, (line, color)) in lines.into_iter().enumerate() {
        if !line.is_empty() {
            layout::styled_text(
                scene,
                assets,
                font,
                &format!("{name}-text-{i}"),
                &line,
                [x + 6, y + 32 + i32::try_from(i)? * 13],
                dnf_pvf::ui::TextStyle {
                    string_id: 0,
                    width: 245,
                    alignment: 0,
                    bold: false,
                    outline: true,
                    line_limit: 1,
                    rgba: color,
                },
            )?;
        }
    }
    Ok(())
}

const SELECT: &str = "Interface/SelectDungeon.img";
const WARNING: &str = "Interface/SelectDungeonWarning.img";
// B26150 在经过 1099 毫秒后才轮询选图输入，淡入和交互共用此时钟。
const OPENING_MS: u64 = 1100;

/// 只在当次 Scene 里有效。重建地图或切换选中项时重新登记各层控件。
struct Layers {
    background: ControlId,
    opening: ControlId,
    content: std::ops::Range<usize>,
    locked: Vec<ControlId>,
    hover: Vec<(usize, ControlId)>,
    info: Vec<std::ops::Range<usize>>,
}

#[derive(Serialize)]
pub struct Selection {
    pub id: i32,
    pub map: WorldMap,
    pub dungeons: Vec<Dungeon>,
    pub selected: Option<usize>,
    pub level: u8,
    pub opened_ms: u64,
    #[serde(skip)]
    last_hover: Option<usize>,
    #[serde(skip)]
    layers: Option<Layers>,
}

/// B23190 的控件尺寸与裁剪后的像素大小分离，四态均由 Scene 分派。
fn button(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    position: [i32; 2],
    frames: [i32; 4],
    disabled: bool,
) -> Result<()> {
    let id = scene.add_control(
        Control::new(
            name,
            position,
            Parameters::Button(Button {
                path: SELECT.into(),
                frames,
            }),
        )?,
        assets,
    )?;
    // B2637D 的返回调用 B22660，声音在选图关闭时由 B2261C 统一触发。
    scene.set_button_audio(id, "", None)?;
    scene.set_disabled(id, disabled)
}
impl Selection {
    /// B23F40 先按任务条件建立列表，再选中第一个满足等级的项目。
    pub fn load(assets: &Assets, id: i32, level: u8, opened_ms: u64) -> Result<Self> {
        let map = WorldMap::load(&assets.pvf, id)?;
        let dungeons = map.visible_dungeons(&assets.pvf, |_| false)?;
        let selected = dungeons
            .iter()
            .position(|d| d.minimum_required_level <= i32::from(level));
        Ok(Self {
            id,
            map,
            dungeons,
            selected,
            level,
            opened_ms,
            last_hover: None,
            layers: None,
        })
    }
    /// B22DF0 的两组坐标对应两种点击矩形，与 640×480 图像裁剪区无关。
    fn rect(&self, index: usize) -> [i32; 4] {
        let active = self.selected == Some(index);
        let [x, y] = self.dungeons[index].worldmap_info[usize::from(active)];
        if active {
            [x, y, 168, 63]
        } else {
            [x, y, 118, 53]
        }
    }
    /// B23520 拒绝等级不足的记录，索引来自本次过滤后的列表。
    pub fn select(&mut self, index: usize) -> bool {
        if self.selected != Some(index)
            && self
                .dungeons
                .get(index)
                .is_some_and(|d| d.minimum_required_level <= i32::from(self.level))
        {
            self.selected = Some(index);
            return true;
        }
        false
    }
    /// B24750 按普通、悬停、不可选和选中分别取地下城图集的帧。
    pub fn build(&mut self, scene: &mut Scene, assets: &mut Assets, font: &mut Font) -> Result<()> {
        scene.begin_modal();
        let (path, frame) = &self.map.map_image;
        let background = layout::image(scene, assets, "worldmap-background", path, *frame, [0, 0])?;
        let opening = layout::image(scene, assets, "worldmap-opening", SELECT, 16, [0, 0])?;
        let start = scene.document().controls.len();
        let mut hover = Vec::new();
        let mut dim = Vec::new();
        // 当前没有副本运行会话，禁止开始按钮发出无法结算的 SELECT_DUNGEON。
        button(
            scene,
            assets,
            "worldmap-start",
            [417, 371],
            [17, 18, 18, 17],
            true,
        )?;
        button(
            scene,
            assets,
            "worldmap-back",
            [417, 404],
            [20, 21, 21, 20],
            false,
        )?;
        if self.map.hell_dungeon == Some(1) {
            button(
                scene,
                assets,
                "worldmap-hell",
                [474, 335],
                [25, 26, 26, 29],
                true,
            )?;
        }
        for (i, d) in self.dungeons.iter().enumerate() {
            if self.selected == Some(i) {
                continue;
            }
            let [x, y] = d.worldmap_info[0];
            let locked = d.minimum_required_level > i32::from(self.level);
            if !locked {
                hover.push((
                    i,
                    layout::additive_image(
                        scene,
                        assets,
                        &format!("worldmap-hover-{i}"),
                        &d.image,
                        3,
                        [0, 0],
                    )?,
                ));
            }
            let icon = layout::image(
                scene,
                assets,
                &format!("worldmap-map-{i}"),
                &d.image,
                if locked { 4 } else { 2 },
                [0, 0],
            )?;
            let warning = layout::image(
                scene,
                assets,
                &format!("worldmap-warning-{i}"),
                WARNING,
                if locked { 7 } else { 6 },
                [x, y - 9],
            )?;
            if locked {
                dim.extend([icon, warning]);
            }
        }
        if let Some(i) = self.selected {
            let d = &self.dungeons[i];
            let [x, y] = d.worldmap_info[1];
            layout::additive_image(
                scene,
                assets,
                "worldmap-selected-light",
                &d.image,
                1,
                [0, 0],
            )?;
            layout::image(scene, assets, "worldmap-selected", &d.image, 0, [0, 0])?;
            layout::image(scene, assets, "worldmap-heading", WARNING, 0, [x, y - 12])?;
            // B07940 排除塔。当前无通关记录，B23060 的难度上下限相等。
            if !(11000..=11999).contains(&d.id) {
                button(
                    scene,
                    assets,
                    "worldmap-prev",
                    [x + 61, y + 65],
                    [10, 11, 12, 23],
                    true,
                )?;
                button(
                    scene,
                    assets,
                    "worldmap-next",
                    [x + 84, y + 65],
                    [13, 14, 15, 24],
                    true,
                )?;
            }
        }
        let content = start..scene.document().controls.len();
        let mut info = Vec::new();
        for (i, d) in self.dungeons.iter().enumerate() {
            let first = scene.document().controls.len();
            dungeon_info(scene, assets, font, i, d, self.rect(i))?;
            info.push(first..scene.document().controls.len());
        }
        self.layers = Some(Layers {
            background,
            opening,
            content,
            info,
            locked: dim,
            hover,
        });
        // 反向注册使前面的 WDM 记录在重叠区域优先，视觉仍按原顺序绘制。
        for i in (0..self.dungeons.len()).rev() {
            let [x, y, w, h] = self.rect(i);
            let name = format!("worldmap-dungeon-{i}");
            let d = &self.dungeons[i];
            let id = scene.add_control(
                Control::new(
                    &name,
                    [x, y],
                    Parameters::Button(Button {
                        path: d.image.clone(),
                        frames: [-1; 4],
                    }),
                )?,
                assets,
            )?;
            scene.set_size(id, [w, h])?;
            // B262EE 在 B23520 返回后播放，等级限制由 select 判定，不能提前吞掉命中。
            scene.set_button_audio(id, "", None)?;
        }
        Ok(())
    }
    /// B26150 逐帧查询原选图矩形，鼠标停在地图上等候开场结束时也能产生一次移入。
    fn hovered(&self, scene: &Scene) -> Option<usize> {
        let point = scene.pointer?;
        if !self.accepts_input(scene) {
            return None;
        }
        (0..self.dungeons.len()).find(|&i| crate::input::contains(self.rect(i), point))
    }
    /// 选图业务的按钮、键盘和移入声音统一在开场结束后生效。
    pub(crate) fn accepts_input(&self, scene: &Scene) -> bool {
        scene.window_focused && scene.elapsed_ms.saturating_sub(self.opened_ms) >= OPENING_MS
    }
    /// 按地下城序号记录移入，页面重建时控件序号改变不会重新播放。
    pub(crate) fn update_hover(&mut self, scene: &mut Scene) {
        let hovered = self.hovered(scene);
        if hovered != self.last_hover && hovered.is_some() && hovered != self.selected {
            scene.audio.play("MOUSE_OVER");
        }
        self.last_hover = hovered;
    }
    /// B24750 的底图与选项分阶段淡入。控件重建不重置选图开始时钟。
    pub fn update(&self, scene: &mut Scene) -> Result<()> {
        let time = scene.elapsed_ms.saturating_sub(self.opened_ms);
        let fade = |ms: u64| (ms.min(300) * 255 / 300) as u8;
        let alpha = fade(time.saturating_sub(OPENING_MS));
        let hovered = self.hovered(scene);
        let layers = self.layers.as_ref().context("worldmap not built")?;
        scene.set_alpha(layers.background, fade(time))?;
        scene.set_alpha(
            layers.opening,
            if time < OPENING_MS {
                fade(time)
            } else {
                255 - alpha
            },
        )?;
        for i in layers.content.clone() {
            scene.set_alpha(scene.id(i)?, alpha)?;
        }
        for &id in &layers.locked {
            scene.set_alpha(id, (u16::from(alpha) * 2 / 3) as u8)?;
        }
        for (i, controls) in layers.info.iter().enumerate() {
            let visible = hovered == Some(i) && alpha > 0;
            for index in controls.clone() {
                scene.set_visible(scene.id(index)?, visible)?;
            }
        }
        for &(i, id) in &layers.hover {
            scene.set_alpha(id, if hovered == Some(i) { alpha } else { 0 })?;
        }
        Ok(())
    }
}
