//! 移动 HUD 的底板、横向计量槽和入口。控件仍共用原来的层次、命中、状态和事件。
use crate::{
    assets::{Assets, Sprite},
    font::Font,
    layout,
    scene::{ControlId, Scene},
};
use anyhow::{Result, ensure};
use dnf_pvf::ui::{Control, Parameters, TextStyle, parameters::Button};
use std::{cell::RefCell, collections::HashMap};

pub(super) const GOLD: [u8; 4] = [255, 218, 145, 255];
pub(super) const BAR_WIDTH: i32 = 160;
pub(super) const BAR_HEIGHT: i32 = 14;
pub(super) const ITEM_STRIP: [i32; 4] = [180, 409, 280, 52];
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
    Fatigue,
    Exhausted,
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
            Health | Exhausted => ([255, 155, 116, 255], [227, 46, 22, 255], [113, 12, 5, 255]),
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

/// 同一组满员小血条在不同画幅下，右上角要么容纳完整三键，要么整组退到下一行。
#[cfg(test)]
#[test]
fn duel_toolbar_widths() -> Result<()> {
    use crate::town::mobile;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut scene = Scene::from_document("pvp", dnf_pvf::ui::Document {
        encoding: "utf-8-bom",
        controls: Vec::new(),
    }, &mut assets)?;
    scene.mobile_wide = true;
    let old = mobile::width();
    for width in 640..=mobile::WIDTH {
        mobile::configure(width as u32, mobile::HEIGHT as u32);
        let view = scene.screen_view();
        let right = view.left + width;
        let bars = view.left + 640;
        scene.place_classic_duel_toolbar(bars, 74, Some([222, 37]))?;
        assert_eq!(scene.touch_pvp_menu.is_some(), width >= 640 + 4 + 40 + 2 * 46);
        let [x, y, w, h] = scene.touch_pvp_counter.unwrap();
        assert!(y >= 74 && scene.touch_status_top >= y + h);
        if let Some([menu, center]) = scene.touch_pvp_menu {
            assert!(menu - 2 * 46 - 20 >= bars && menu + 20 <= right);
            assert_eq!(center, 40);
        } else {
            let center = scene.touch_pvp_toolbar_y.unwrap();
            assert!(center - 20 >= 74);
            assert!(x + w <= right - 224 - 20 || y >= center + 20);
        }
    }
    mobile::configure(old as u32, mobile::HEIGHT as u32);
    Ok(())
}
