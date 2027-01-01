//! 移动 HUD 的底板、横向计量槽和入口。控件仍共用原来的层次、命中、状态和事件。
use crate::{
    appearance::AppearanceMotion,
    assets::{Assets, Sprite},
    canvas::Canvas,
    font::Font,
    layout,
    scene::{ControlId, Scene},
};
use anyhow::{Result, ensure};
use dnf_pvf::ui::{Control, Parameters, TextStyle, parameters::Button};
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{Arc, Weak},
};

pub(super) const GOLD: [u8; 4] = [255, 218, 145, 255];
pub(super) const BAR_WIDTH: i32 = 160;
pub(super) const BAR_HEIGHT: i32 = 14;
pub(super) const ITEM_STRIP: [i32; 4] = [180, 409, 280, 52];
/// 血蓝槽下方，SP 提示止于横坐标 121，等级与段位共用下一格，右侧留给疲劳值。
pub(super) const LEVEL_CELL: [i32; 3] = [122, 55, 39];
/// 触屏导航三个图章的中心间隔，设置和背包从菜单向左排列。
pub(super) const EMBLEM_STEP: i32 = 46;
/// 常规导航以菜单中心距右缘 132 为基准，与左侧通知对称。
pub(super) const MENU_INSET: i32 = 132;

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub(super) enum Skin {
    Panel,
    Slot,
    Selected,
    Ailment,
    Health,
    Poison,
    Mana,
    Flash,
    Experience,
    Duel,
    Ticks,
    Diamond,
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub(super) enum Emblem {
    Medal,
    Gear,
    Bag,
    Menu,
    Mail,
    Shield,
    Quest,
}

thread_local! {
    /// 重建场景只复制 Arc，避免物品格、图标和血条每次重新光栅化。
    static SKINS: RefCell<HashMap<(Skin, i32, i32), Sprite>> = RefCell::new(HashMap::new());
    static EMBLEMS: RefCell<HashMap<Emblem, Sprite>> = RefCell::new(HashMap::new());
    // 只缓存本机当前穿戴的合成头像，沿用 Assets 的职业、转职和穿戴判定。
    static PORTRAIT: RefCell<Option<(Weak<AppearanceMotion>, Sprite)>> = const { RefCell::new(None) };
}

impl Emblem {
    /// 入口和级别图章取自触屏设计稿，PNG 在主机离屏导出，移动端无需系统字体或 SVG 加载器。
    fn sprite(self) -> Result<Sprite> {
        macro_rules! image {
            ($name:literal) => {
                include_bytes!(concat!(
                    "../../../../dnf-client/native/touch-pad/hud-",
                    $name,
                    ".png"
                ))
            };
        }
        EMBLEMS.with(|images| {
            let mut images = images.borrow_mut();
            if let Some(sprite) = images.get(&self) {
                return Ok(sprite.clone());
            }
            let bytes: &[u8] = match self {
                Self::Medal => image!("medal"),
                Self::Gear => image!("gear"),
                Self::Bag => image!("bag"),
                Self::Menu => image!("menu"),
                Self::Mail => image!("mail"),
                Self::Shield => image!("shield"),
                Self::Quest => image!("quest"),
            };
            let sprite = crate::touch_pad::decode(bytes)?;
            images.insert(self, sprite.clone());
            Ok(sprite)
        })
    }
}

/// 按两端颜色逐通道插值，统一处理高光、阴影和透明度。
fn mix(a: [u8; 4], b: [u8; 4], ratio: f32) -> [u8; 4] {
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * ratio) as u8)
}

impl Skin {
    /// 以控件的逻辑尺寸一次性生成像素，细线始终为一像素，不会因拉伸引入模糊。
    pub(super) fn sprite(self, width: i32, height: i32) -> Result<Sprite> {
        ensure!(width > 0 && height > 0, "触屏图层尺寸错误");
        SKINS.with(|cache| {
            let mut cache = cache.borrow_mut();
            // 旋转屏幕、连续调整窗口宽度时也限制旧尺寸的保留数量。
            if cache.len() > 128 {
                cache.clear();
            }
            let entry = cache.entry((self, width, height)).or_insert_with(|| {
                let mut pixels = Vec::with_capacity((width * height) as usize);
                for y in 0..height {
                    for x in 0..width {
                        pixels.push(self.pixel(x, y, width, height));
                    }
                }
                Sprite {
                    width: width as usize,
                    height: height as usize,
                    trim: [0; 2],
                    canvas: [width, height],
                    pixels: pixels.into(),
                    additive: Default::default(),
                    raster: Default::default(),
                }
            });
            Ok(entry.clone())
        })
    }

    /// 面板的拐角与插槽都用同一圈金属描边，异常图标和选中页用各自的颜色。
    fn pixel(self, x: i32, y: i32, w: i32, h: i32) -> [u8; 4] {
        use Skin::*;
        let nx = x.min(w - x - 1);
        let ny = y.min(h - y - 1);
        let t = y as f32 / (h - 1).max(1) as f32;
        let shadow = [16, 9, 5, 246];
        match self {
            Panel | Slot | Ailment | Selected => {
                let radius = if self == Panel { 5 } else { 3 };
                let edge = nx.min(ny).min(nx + ny - radius + 1);
                let light = if self == Ailment {
                    [255, 110, 75, 255]
                } else {
                    GOLD
                };
                let dark = if self == Ailment {
                    [144, 37, 21, 255]
                } else {
                    [130, 83, 42, 255]
                };
                return match edge {
                    ..0 => [0; 4],
                    0 => shadow,
                    1 => mix(light, dark, 1. - (t * 2. - 1.).abs() * 0.8),
                    2 => shadow,
                    _ if self == Panel => mix([67, 44, 28, 248], [25, 16, 12, 247], t),
                    _ if self == Selected => mix([149, 94, 40, 255], [57, 33, 13, 255], t),
                    _ => {
                        let distance = (nx * ny) as f32 * 4. / (w * h) as f32;
                        mix(shadow, [97, 62, 36, 250], distance.sqrt())
                    }
                };
            }
            Ticks => {
                return if ny == 0 || (x * 10) % w < 10 {
                    shadow
                } else {
                    [0; 4]
                };
            }
            Diamond => {
                return match nx + ny - w / 2 {
                    ..0 => [0; 4],
                    0 => shadow,
                    _ => mix([255, 227, 142, 255], [163, 99, 41, 255], t),
                };
            }
            _ => {}
        }
        let (light, body, dark) = match self {
            Health => ([255, 155, 116, 255], [227, 46, 22, 255], [113, 12, 5, 255]),
            Poison => (
                [245, 160, 255, 255],
                [179, 53, 213, 255],
                [75, 16, 106, 255],
            ),
            Mana | Duel => (
                [167, 232, 255, 255],
                [55, 137, 248, 255],
                [12, 51, 133, 255],
            ),
            Flash => return [255; 4],
            _ => (
                [255, 240, 164, 255],
                [232, 181, 84, 255],
                [133, 76, 30, 255],
            ),
        };
        if t < 0.3 {
            mix(light, body, t / 0.3)
        } else if t < 0.8 {
            mix(body, dark, (t - 0.3) / 0.5)
        } else {
            mix(dark, body, (t - 0.8) / 0.2)
        }
    }
}

impl Scene {
    /// 使用队伍头像相同的 Waiting 首帧和职业偏移，只在圆框内部合成当前穿戴。
    pub(super) fn touch_portrait(
        &mut self,
        assets: &mut Assets,
        font: &mut Font,
        character: &dnf_protocol::Character,
    ) -> Result<()> {
        let mut who = character.clone();
        crate::town::presence::town_appearance(&mut who)?;
        let motion = assets.portrait_motion(&who)?;
        let key = Arc::downgrade(&motion);
        let sprite = PORTRAIT.with(|cache| -> Result<Sprite> {
            if let Some((previous, image)) = &*cache.borrow()
                && previous.ptr_eq(&key)
            {
                return Ok(image.clone());
            }
            let mut badge = Emblem::Medal.sprite()?;
            let mut tile = Canvas::new(badge.width, badge.height)?;
            let mut preview = Scene::from_document(
                "hud:portrait",
                dnf_pvf::ui::Document {
                    encoding: "utf-8-bom",
                    controls: vec![],
                },
                assets,
            )?;
            preview.touch_controls = true;
            let [w, h] = badge.canvas;
            preview.touch_emblem(assets, "frame", [w / 2, h / 2], Emblem::Medal)?;
            // hud-medal.png 的内圈横向占第 10 至 57 列，圆心在 (34,36)，上方保留菱形饰件。
            let [cx, cy, radius] = [34, 36, 24];
            // A41F20 队伍头像取 24×24。按整数倍铺入 48×48 内圈，保持发丝与脸部的像素边界。
            let side = 24;
            let rect = [cx - side / 2, cy - side / 2, side, side];
            AppearanceMotion::add_preview_rect(&mut preview, assets, &who, "face", rect)?;
            preview.draw_controls(assets, font, &mut tile, false)?;
            let pixels = Arc::make_mut(&mut badge.pixels);
            for y in cy - radius..cy + radius {
                for x in cx - radius..cx + radius {
                    let dx = 2 * (x - cx) + 1;
                    let dy = 2 * (y - cy) + 1;
                    if dx * dx + dy * dy >= 4 * radius * radius || y <= 16 - (x - cx).abs() {
                        continue;
                    }
                    let sx = rect[0] + (x - cx + radius) * side / (2 * radius);
                    let sy = rect[1] + (y - cy + radius) * side / (2 * radius);
                    let [b, g, r, _] =
                        tile.pixels[sy as usize * tile.width + sx as usize].to_le_bytes();
                    pixels[y as usize * badge.width + x as usize] = [r, g, b, 255];
                }
            }
            badge.raster = Default::default();
            badge.additive = Default::default();
            *cache.borrow_mut() = Some((key, badge.clone()));
            Ok(badge)
        })?;
        let [w, h] = sprite.canvas;
        let left = self.screen_view().left + 44 - w / 2;
        let id = self.touch_button(assets, "hud:level-toggle", [left, 39 - h / 2, w, h])?;
        self.touch_sprite(id, sprite);
        Ok(())
    }

    /// 从疲劳恢复剂的 STK 读取物品图标，按状态行高度缩放，瓶身与数字垂直居中。
    pub(super) fn touch_fatigue(
        &mut self,
        assets: &mut Assets,
        font: &mut Font,
        text: &str,
        help: String,
    ) -> Result<()> {
        let [x, y, width] = LEVEL_CELL;
        let left = self.screen_view().left + x + width;
        let room = 232 - x - width;
        let catalog = assets.equipment()?;
        let icon = catalog.icon(7518)?;
        let [w, h] = assets.sprite(&icon.path, icon.frame)?.canvas;
        // 说明区高 18 像素，图标上下各留一个像素，避免碰到蓝条和面板边缘。
        let row_height = 18;
        let height = row_height - 2;
        let [digit_top, digit_height] = font.outlined_glyph_span('0')?;
        let top = digit_top + (digit_height - height) / 2;
        let scale = height as f32 / h as f32;
        let size = (w as f32 * scale).round() as i32;
        let digits = font.width(text)?;
        let gap = font.width(" ")?.min((room - digits - size).max(0));
        let start = (room - size - gap - digits).max(0) / 2;
        let id = layout::image(
            self,
            assets,
            "hud:fatigue",
            &icon.path,
            icon.frame,
            [left + start, y + top],
        )?;
        self.set_image_scale(id, [0; 2], [scale; 2])?;
        self.set_size(id, [size, height])?;
        self.touch_label(
            assets,
            font,
            "hud:fatigue-value",
            text,
            [left + start + size + gap, y, digits],
            GOLD,
        )?;
        self.register_help_text(
            id,
            [-start, -1, room, row_height],
            [room / 2 - start, 63 - top],
            help,
        )
    }

    /// 对矩形上离圆心最近的一点做检测。图标、说明与余次框均避让按键的完整触控区。
    pub(crate) fn touch_circle_clear([u, v, size]: [i32; 3], [x, y, w, h]: [i32; 4]) -> bool {
        let dx = u - u.clamp(x, x + w);
        let dy = v - v.clamp(y, y + h);
        4 * (dx * dx + dy * dy) > size * size
    }

    /// 按当帧投影逐个避让，包含角色保存的自定义按键和临时指令。
    pub(crate) fn touch_clear_of_controls(&self, rect: [i32; 4]) -> bool {
        self.touch_status_controls.iter().all(|&c| Self::touch_circle_clear(c, rect))
    }

    /// 职业物件先于按键和 HUD 创建。仅登记显示层的范围，保留原版计时和碰撞坐标。
    pub(crate) fn register_touch_skill_group(&mut self, first: usize, bounds: [i32; 4]) {
        if self.touch_controls && first < self.states.len() {
            self.touch_skill_groups.push((first..self.states.len(), bounds));
        }
    }

    /// 依实际安全区与当前触点圆选取最近的空位。每组使用相同位移，入场轨迹和局部裁剪不变。
    pub(super) fn place_touch_skill_groups(&mut self, bottom: i32) {
        let view = self.screen_view();
        let right = view.left + view.width - self.hud_right_reserve;
        for (range, [x, y, w, h]) in std::mem::take(&mut self.touch_skill_groups) {
            let clamp = |u: i32, v: i32| {
                [u.clamp(view.left, (right - w).max(view.left)), v.clamp(0, (bottom - h).max(0))]
            };
            let clear = |[u, v]: [i32; 2]| self.touch_clear_of_controls([u, v, w, h]);
            let origin = clamp(x, y);
            let [u, v] = if clear(origin) {
                origin
            } else {
                // 先尝试沿各按键的外缘平移，编辑布局改变后在本帧重新选位。
                self.touch_status_controls.iter().flat_map(|&[cx, cy, d]| {
                    let radius = d / 2 + 1;
                    [
                        clamp(cx - radius - w, y), clamp(cx + radius, y),
                        clamp(x, cy - radius - h), clamp(x, cy + radius),
                    ]
                }).filter(|p| clear(*p))
                    .min_by_key(|&[u, v]| (x - u).pow(2) + (y - v).pow(2))
                    .unwrap_or(origin)
            };
            for state in &mut self.states[range] {
                state.position[0] += u - x;
                state.position[1] += v - y;
            }
        }
    }

    /// 为已有按钮或图像登记随控件移动、裁剪和淡出的图层。
    pub(crate) fn touch_sprite(&mut self, id: ControlId, sprite: Sprite) {
        self.touch_sprites.insert(id.index(), sprite);
    }

    /// 装饰控件只负责绘制，物品、技能与面板的交互仍由所属窗口登记。
    pub(super) fn touch_image(
        &mut self,
        assets: &mut Assets,
        name: &str,
        [x, y, w, h]: [i32; 4],
        skin: Skin,
    ) -> Result<ControlId> {
        let sprite = skin.sprite(w, h)?;
        let id = layout::image(self, assets, name, layout::COMMON, 0, [x, y])?;
        self.touch_sprite(id, sprite);
        self.set_size(id, [w, h])?;
        Ok(id)
    }

    /// 暗棕色细金边面板，不遮挡所属窗口的点击。
    pub(crate) fn touch_panel(
        &mut self,
        assets: &mut Assets,
        name: &str,
        rect: [i32; 4],
    ) -> Result<ControlId> {
        self.touch_image(assets, name, rect, Skin::Panel)
    }

    /// 触屏物品格、技能格和选中标签共用底板。
    pub(crate) fn touch_tile(
        &mut self,
        assets: &mut Assets,
        name: &str,
        rect: [i32; 4],
        selected: bool,
    ) -> Result<ControlId> {
        self.touch_image(
            assets,
            name,
            rect,
            if selected { Skin::Selected } else { Skin::Slot },
        )
    }

    /// 独立登记触屏按钮，按下态与禁用态沿用公共按钮消费者。
    pub(crate) fn touch_button(
        &mut self,
        assets: &mut Assets,
        name: &str,
        [x, y, w, h]: [i32; 4],
    ) -> Result<ControlId> {
        let id = self.add_control(
            Control::new(
                name,
                [x, y],
                Parameters::Button(Button {
                    path: layout::COMMON.into(),
                    frames: [-1; 4],
                }),
            )?,
            assets,
        )?;
        self.set_size(id, [w, h])?;
        Ok(id)
    }

    /// 战场等待窗固定在右侧，物品栏最右侧菱形还会伸出底板八列。技能编辑与物品沿用同一排。
    pub(super) fn touch_item_strip(&self) -> [i32; 4] {
        let mut rect = ITEM_STRIP;
        if self.touch_war.is_some() && self.hud_right_reserve > 0 {
            let view = self.screen_view();
            let right = view.left + view.width - self.hud_right_reserve;
            rect[0] = rect[0].min(right - rect[2] - 8);
        }
        rect
    }

    /// 底板和快捷槽共用同一处位移，图标、冷却遮罩和触点不分离。
    pub(super) fn touch_slot_x(&self, column: usize) -> i32 {
        self.touch_item_strip()[0] + (196 - ITEM_STRIP[0]) + 42 * column as i32
    }

    /// 战场等待窗贴右，给通知、三个导航入口和性能读数分配互不相交的横向区域。
    pub(crate) fn reserve_war_waiting(&mut self, width: i32) {
        let view = self.screen_view();
        let right = view.left + view.width - width;
        self.hud_right_reserve = width;
        self.touch_war = Some(Default::default());
        let [start, _] = self.touch_header_space();
        let preferred = right - MENU_INSET;
        let first = start + 2 * EMBLEM_STEP + EMBLEM_STEP / 2;
        let last = right - EMBLEM_STEP / 2;
        // 16:10 等较窄画幅放不下通知和三个完整图章时，将整排导航移动到信息栏下方。
        let [x, y] = if first > last {
            let y = self.touch_status_top + EMBLEM_STEP / 2;
            self.touch_status_top += EMBLEM_STEP;
            [last, y]
        } else {
            [preferred.max(first), 40]
        };
        // 较窄画幅借用性能读数所在一列，读数随实际导航下沿下移。
        if x > preferred {
            self.hud_title_height = self.hud_title_height.max(y + EMBLEM_STEP / 2);
        }
        self.touch_pvp_menu = Some([x, y]);
    }

    /// 经典席位与右上角的三个入口共用顶部空间，时钟和团队余命始终在血条下方。
    pub(crate) fn place_classic_duel_toolbar(
        &mut self,
        right_edge: i32,
        bottom: i32,
        counter: Option<[i32; 2]>,
    ) -> Result<()> {
        let view = self.screen_view();
        let right = view.left + view.width - self.hud_right_reserve;
        let menu = right - 4 - Emblem::Menu.sprite()?.canvas[0] / 2;
        let start = menu - 2 * EMBLEM_STEP - Emblem::Gear.sprite()?.canvas[0] / 2;
        let fits = right_edge <= start;
        self.touch_pvp_menu = fits.then_some([menu, 40]);
        let [w, h] = counter.unwrap_or_default();
        let center_top = self.place_duel_toolbar(bottom, h)?;
        if counter.is_some() {
            let x = (crate::town::VIEW_WIDTH - w) / 2;
            // 窄屏下时钟或余命过宽时，整行移到通知和导航下，保留图章的完整点击范围。
            let gap = right - MENU_INSET - 2 * EMBLEM_STEP - Emblem::Gear.sprite()?.canvas[0] / 2;
            let y = if x + w > gap {
                self.touch_status_top
            } else if fits {
                bottom
            } else {
                center_top
            };
            self.touch_pvp_counter = Some([x, y, w, h]);
            self.touch_status_top = self.touch_status_top.max(y + h);
        }
        Ok(())
    }

    /// 计时器和右侧三个入口共用一行，按完整按钮画布预留高度，透明点击区也不能压住血条。
    pub(crate) fn place_duel_toolbar(&mut self, bottom: i32, clock_height: i32) -> Result<i32> {
        let mut height = clock_height;
        for button in [Emblem::Gear, Emblem::Bag, Emblem::Menu] {
            height = height.max(button.sprite()?.canvas[1]);
        }
        let center = bottom + height / 2;
        self.touch_pvp_toolbar_y = Some(center);
        self.touch_pvp_bottom = bottom;
        self.touch_status_top = bottom + height;
        Ok(center - clock_height / 2)
    }

    /// 以图章的画布中心定位圆按钮，金边之外的透明留白也属于触控区。
    pub(super) fn touch_emblem(
        &mut self,
        assets: &mut Assets,
        name: &str,
        [x, y]: [i32; 2],
        emblem: Emblem,
    ) -> Result<ControlId> {
        let sprite = emblem.sprite()?;
        let [w, h] = sprite.canvas;
        let id = self.touch_button(assets, name, [x - w / 2, y - h / 2, w, h])?;
        self.touch_sprite(id, sprite);
        Ok(id)
    }

    /// 在既定宽度中居中绘制一行数值或标签，描边保证浅色地图上仍能辨读。
    pub(super) fn touch_label(
        &mut self,
        assets: &mut Assets,
        font: &mut Font,
        name: &str,
        text: &str,
        [x, y, width]: [i32; 3],
        rgba: [u8; 4],
    ) -> Result<ControlId> {
        layout::styled_text(
            self,
            assets,
            font,
            name,
            text,
            [x, y],
            TextStyle {
                string_id: 0,
                width: width.try_into()?,
                alignment: 1,
                bold: false,
                outline: true,
                line_limit: 1,
                rgba,
            },
        )
    }
}

#[cfg(test)]
include!("mobile_hud_test.rs");
