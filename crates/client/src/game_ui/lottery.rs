//! 9F98E0 的 CNRDLotteryItemWindow 与 A04740 的 CNRDNewLotteryItemWindow。
//! 开罐期间只预览模板，结果完全取自命令 29 和库存通知 14。
use super::{item_info, item_inventory::item_icon};
use crate::{
    assets::Assets,
    canvas::SpriteStyle,
    characters::Modal,
    dialog,
    font::Font,
    global::window::{SetEnableControl, SetVisibleControl},
    layout,
    scene::{ControlId, Scene},
};
use anyhow::{Result, ensure};
use dnf_game::random::{interpolate_range, next_15_bits};
use dnf_pvf::{
    equipment::LotteryRule,
    ui::{Parameters, TextStyle, parameters::SpriteRef},
};
use std::{cell::RefCell, rc::Rc};

#[cfg(test)]
#[path = "lottery_test.rs"]
mod tests;

const DANJIN: &str = "interface/danjin_gambling_window.img";
const POPUP: &str = "interface/popup.img";
const PREVIEW_MS: u64 = 100;
const REVEAL_MS: u64 = 2000;

/// 9F9D4B、A05762 的提交时限与进度条终点共用同一时钟。
pub(crate) fn duration(window: u16) -> u64 {
    if window == 51 { 4000 } else { 5000 }
}

/// A05360 以 [int data] 的整数下标截取大表，保持登记次序和重复项，不按中奖概率抽预览。
fn candidates(rule: &LotteryRule, random: impl FnOnce() -> usize) -> Vec<u32> {
    let length = 2 + 3 * rule.choices.len();
    let range = if length < 200 {
        0..length
    } else {
        let start = random() % (length / 2);
        start..start + 100
    };
    let mut items = Vec::new();
    if range.start == 0 {
        items.push(rule.default.item);
    }
    for (index, (_, choice)) in rule.choices.iter().enumerate() {
        if range.contains(&(2 + 3 * index)) {
            items.push(choice.item);
        }
    }
    items
}

/// A04670 的候选名和图标共用一个索引。角度及纵向缩放按绘制次数往返，独立于 100 ms 时钟。
#[derive(Debug, Default)]
struct Roll {
    items: Vec<u32>,
    index: usize,
    last: u64,
    angle: f32,
    reverse: bool,
    scale: f32,
    shrinking: bool,
    burst_started: Option<u64>,
    flash_started: Option<u64>,
}

impl Roll {
    /// A04175..A04274 碎片和白光从实际绘制的首帧起算，跳帧时不能按主时钟取余。
    fn burst_elapsed(&mut self, ms: u64, stage: i32) -> u64 {
        if !(1..=3).contains(&stage) {
            return 0;
        }
        let start = self.burst_started.get_or_insert(ms);
        if stage >= 2 && ms.saturating_sub(*start) >= 1000 {
            *start = ms;
        }
        ms.saturating_sub(*start)
    }

    /// A04832..A04A64 每次到期只前进一项并重新计时。首次到期前没有候选图像。
    fn advance(&mut self, ms: u64) -> Option<u32> {
        if ms.saturating_sub(self.last) >= PREVIEW_MS {
            self.index = (self.index + 1) % self.items.len();
            self.last = ms;
        }
        if self.last == 0 {
            return None;
        }
        self.angle += if self.reverse { -0.05 } else { 0.05 };
        if self.angle >= 0.15 {
            self.reverse = true;
        } else if self.angle <= -0.15 {
            self.reverse = false;
        }
        self.scale += if self.shrinking { -0.25 } else { 0.25 };
        if self.scale >= 1. {
            self.shrinking = true;
        } else if self.scale <= 0. {
            self.shrinking = false;
        }
        Some(self.items[self.index])
    }
}

/// 模态窗口保留一次开罐的轮播状态，重建场景只换控件句柄，不重新随机选表或重置动画。
#[derive(Clone, Debug)]
pub struct LotteryPreview(Rc<RefCell<Roll>>);

impl LotteryPreview {
    /// A05494 只在大表调用 BD3C60，A05616 使用 92B830(0) 选择初始下标。
    pub(crate) fn new(assets: &mut Assets, rule: LotteryRule) -> Result<Option<Self>> {
        if !rule.upgrade {
            return Ok(None);
        }
        let mut items = candidates(&rule, || next_15_bits(&mut rand::random()) as usize);
        let catalog = assets.equipped_catalog()?;
        items.retain(|id| catalog.icon(*id).is_ok() && !assets.missing_item_icons.contains(id));
        ensure!(!items.is_empty(), "empty lottery preview");
        let index = assets.particle_random.next_value() as usize % items.len();
        Ok(Some(Self(Rc::new(RefCell::new(Roll { items, index, ..Default::default() })))))
    }
}

/// 106 号窗口的图层按 A048D5..A04D8C 的提交顺序创建，破碎后罐底与结果罐底位置不同。
struct Jar {
    preview: LotteryPreview,
    origin: [i32; 2],
    name: ControlId,
    back: ControlId,
    icon: ControlId,
    shell: ControlId,
    fragments: [ControlId; 2],
    floor: [ControlId; 2],
    flash: ControlId,
    current: Option<u32>,
    icon_size: [i32; 2],
}

enum Animation {
    Legacy,
    Opening(Jar),
    Result { flash: ControlId, name: ControlId, color: [u8; 4] },
}

pub(crate) struct LotteryWindow {
    start: u64,
    progress: ControlId,
    animation: Animation,
}

/// 483960 和 460B61 使用同一物品实例的品级与强化等级，预览只读取未强化的模板。
fn description(assets: &Assets, id: u32, attribute: u8) -> Result<(String, [u8; 4])> {
    let catalog = assets.equipped_catalog()?;
    let fields = catalog.item_info(&assets.pvf, id)?;
    let part = catalog.0.get(&id).map(|e| e.slot);
    Ok((
        item_info::instance_name(assets, &fields, part, attribute)?,
        item_info::name_color(&fields, part).to_le_bytes(),
    ))
}

/// B97D60 使用 228 像素宽的居中列，名称按品级着色。
fn label(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    pos: [i32; 2],
    text: &str,
    rgba: [u8; 4],
) -> Result<ControlId> {
    layout::styled_text(
        scene,
        assets,
        font,
        "lottery:name",
        text,
        pos,
        TextStyle {
            string_id: 0,
            width: 228,
            alignment: 1,
            bold: false,
            outline: false,
            line_limit: 1,
            rgba,
        },
    )
}

/// 只改变已注册文字的颜色，保留原有字体、对齐方式和命中范围。
fn text_color(scene: &mut Scene, id: ControlId, color: [u8; 4]) {
    if let Parameters::Text(style) = &mut scene.specs[id.index()] {
        style.rgba = color;
    }
}

impl Jar {
    /// A0480E 先提交底板，再登记候选名称和其上逐层绘制的图像。
    fn build(
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        [x, y]: [i32; 2],
        preview: LotteryPreview,
    ) -> Result<Self> {
        let name = label(scene, assets, font, [x + 6, y + 167], "", [255; 4])?;
        let back = layout::image(scene, assets, "lottery:back", DANJIN, 4, [x, y])?;
        let catalog = assets.equipment()?;
        let icon = catalog.icon(preview.0.borrow().items[0])?;
        let icon = layout::image(scene, assets, "lottery:icon", &icon.path, icon.frame, [x, y])?;
        let shell = layout::image(scene, assets, "lottery:shell", DANJIN, 0, [x, y])?;
        let fragments = [
            layout::image(scene, assets, "lottery:burst", DANJIN, 7, [x + 40, y + 51])?,
            layout::image(scene, assets, "lottery:scatter", DANJIN, 8, [x + 24, y + 43])?,
        ];
        let floor = [
            layout::image(scene, assets, "lottery:pieces", DANJIN, 5, [x + 40, y + 126])?,
            layout::image(scene, assets, "lottery:shards", DANJIN, 6, [x + 37, y + 125])?,
        ];
        let flash = layout::image(scene, assets, "lottery:flash", DANJIN, 10, [x + 19, y + 42])?;
        Ok(Self {
            preview,
            origin: [x, y],
            name,
            back,
            icon,
            shell,
            fragments,
            floor,
            flash,
            current: None,
            icon_size: [0; 2],
        })
    }

    /// A04909 两次随机偏移由罐身、底图和图标共享。BCBBE0 默认用各帧宽高的一半作为旋转中心。
    fn animate(
        &mut self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        ms: u64,
    ) -> Result<()> {
        let mut roll = self.preview.0.borrow_mut();
        let item = roll.advance(ms);
        let stage = (ms / 1000).saturating_sub(1).min(4) as i32;
        let burst = roll.burst_elapsed(ms, stage);
        SetVisibleControl(scene, self.fragments[0], (1..150).contains(&burst))?;
        SetVisibleControl(scene, self.fragments[1], (150..300).contains(&burst))?;
        SetVisibleControl(scene, self.floor[0], matches!(stage, 1 | 2))?;
        SetVisibleControl(scene, self.floor[1], stage == 2)?;
        SetVisibleControl(scene, self.flash, stage >= 3)?;
        SetVisibleControl(scene, self.back, item.is_some() && stage < 3)?;
        SetVisibleControl(scene, self.shell, item.is_some() && stage < 4)?;
        SetVisibleControl(scene, self.icon, item.is_some() && roll.scale != 0.)?;
        let Some(id) = item else { return Ok(()) };
        if self.current != Some(id) {
            let (text, color) = description(assets, id, 0)?;
            scene.set_text(self.name, &text, font)?;
            text_color(scene, self.name, color);
            let catalog = assets.equipment()?;
            let icon = catalog.icon(id)?;
            let sprite = assets.sprite(&icon.path, icon.frame)?;
            self.icon_size = [sprite.width as i32, sprite.height as i32];
            scene.set_image(self.icon, SpriteRef { path: icon.path.clone(), frame: icon.frame })?;
            self.current = Some(id);
        }
        let [x, y] = self.origin;
        let mut jitter = || (assets.particle_random.next_value() % 6) as i32 - 5;
        let left = x + 70 + jitter();
        let top = y + 47 + jitter();
        if stage < 3 {
            for (layer, frame) in [(self.back, 4), (self.shell, stage)] {
                let sprite = assets.sprite(DANJIN, frame)?;
                let size = [sprite.width as i32, sprite.height as i32];
                transform(scene, layer, [left, top], size, roll.angle, 1.)?;
            }
        } else {
            scene.set_position(self.shell, [x + 34, y + 122])?;
            scene.sprite_styles.remove(&self.shell.index());
            scene.set_image_scale(self.shell, [0; 2], [1.; 2])?;
            // A04CB0 的白光渐入只用副时钟前半段，发包后才进入 A04D20 的等待态。
            let alpha = if stage == 3 {
                let elapsed = ms.saturating_sub(*roll.flash_started.get_or_insert(ms));
                interpolate_range(0., 255., elapsed as i32, 1000) as u8
            } else {
                128
            };
            scene.set_alpha(self.flash, alpha)?;
        }
        if stage < 4 && scene.state(self.shell)?.image.as_ref().map(|s| s.frame) != Some(stage) {
            scene.set_image(self.shell, SpriteRef { path: DANJIN.into(), frame: stage })?;
        }
        let dy = ((1. - roll.scale) * self.icon_size[1] as f32 * 0.5) as i32;
        transform(
            scene,
            self.icon,
            [left + 37, top + 43 + dy],
            self.icon_size,
            roll.angle,
            roll.scale,
        )
    }
}

/// BCBBE0 以图像中点旋转，复用静态图控件的锚点和公共 SpriteStyle 绘制器。
fn transform(
    scene: &mut Scene,
    id: ControlId,
    pos: [i32; 2],
    size: [i32; 2],
    rotation: f32,
    sy: f32,
) -> Result<()> {
    let scale = [1., sy];
    scene.set_position(id, pos)?;
    scene.set_image_scale(id, size.map(|v| v / 2), scale)?;
    scene.sprite_styles.insert(
        id.index(),
        SpriteStyle { rotation, scale, screen_scale: true, ..Default::default() },
    );
    Ok(())
}

impl LotteryWindow {
    /// 动画按本场景的累计时钟取样，控制显示的末帧不触发发奖或重复发送。
    pub(crate) fn animate(
        &mut self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        let ms = scene.elapsed_ms.saturating_sub(self.start);
        let window = match &mut self.animation {
            Animation::Legacy => 51,
            Animation::Opening(jar) => {
                jar.animate(scene, assets, font, ms)?;
                106
            }
            Animation::Result { flash, name, color } => {
                // A04F49、A04FC6 分别调制闪光与灰度，超过半程即恢复实得物品的品级色。
                let gray =
                    interpolate_range(255., 0., ms.min(REVEAL_MS) as i32, REVEAL_MS as i32) as u8;
                scene.set_alpha(*flash, gray)?;
                text_color(
                    scene,
                    *name,
                    if ms > REVEAL_MS / 2 { *color } else { [gray, gray, gray, 255] },
                );
                scene.sprite_styles.insert(
                    self.progress.index(),
                    SpriteStyle { effect: 5, effect_rgb: Some([gray; 3]), ..Default::default() },
                );
                return Ok(());
            }
        };
        let width = super::GaugeValue {
            current: ms.min(duration(window)) as i32,
            maximum: duration(window) as i32,
        }
        .extent(161);
        scene.set_image_clip(self.progress, Some([0, 0, width, 8]))
    }
}

/// 991360 的普通模态背景。51 保留默认标题，106 的 A057D1 把来源罐名写入标题栏。
pub(crate) fn build(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    modal: &Modal,
    epoch: u64,
) -> Result<()> {
    let (window, source, start, preview, reward, sent) = match modal {
        Modal::Lottery { window, item, deadline, preview, sent, .. } => {
            (*window, *item, deadline - duration(*window), preview.clone(), None, *sent)
        }
        Modal::LotteryResult { window, source, item, attribute, count, started } => {
            (*window, *source, *started, None, Some((*item, *attribute, *count)), false)
        }
        _ => anyhow::bail!("not a lottery window"),
    };
    let start = start.saturating_sub(epoch);
    let legacy = window == 51;
    let title = if legacy {
        assets.strings.getStr(21080)?.to_owned()
    } else {
        description(assets, source, 0)?.0
    };
    let cells = if legacy { [19, 9] } else { [20, 18] };
    let [x, y, w, h] = dialog::frame(scene, assets, font, &title, cells, "dialog-close")?;
    // 9F992F、A0479E 按来源编号切换整对原词条，回包后的编号是奖励，不能用来选择提示。
    let message = match source {
        1086 => 2010,
        7039 => 2013,
        _ => 1118,
    } + i32::from(reward.is_some());
    let text = assets.strings.getStr(message)?.to_owned();
    dialog::centered(scene, assets, font, "lottery:title", &text, [x + 6, y + 20, 228, 13])?;
    if legacy {
        let bg = layout::image(scene, assets, "lottery:shade", POPUP, 90, [x + 18, y + 49])?;
        scene.set_alpha(bg, 0x33)?;
    } else {
        layout::image(scene, assets, "lottery:background", DANJIN, 9, [x + 17, y + 40])?;
    }
    if let Some((id, attribute, count)) = reward {
        let (mut text, color) = description(assets, id, attribute)?;
        if legacy {
            item_icon(scene, assets, "lottery:icon", id, [x + 19, y + 50])?;
            label(scene, assets, font, [x + 6, y + 59], &text, color)?;
        } else {
            layout::image(scene, assets, "lottery:base", DANJIN, 3, [x + 40, y + 125])?;
            if !assets.missing_item_icons.contains(&id) {
                let catalog = assets.equipment()?;
                let icon = catalog.icon(id)?;
                layout::additive_image(
                    scene,
                    assets,
                    "lottery:icon",
                    &icon.path,
                    icon.frame,
                    [x + 107, y + 90],
                )?;
            }
            let flash =
                layout::image(scene, assets, "lottery:flash", DANJIN, 10, [x + 19, y + 42])?;
            if count > 1 {
                // A05040 引用 EAE5B8 的原始数量格式。
                text.push_str(&format!(" X {count}"));
            }
            let name = label(scene, assets, font, [x + 6, y + 167], &text, color)?;
            let progress =
                layout::image(scene, assets, "lottery:progress", POPUP, 105, [x + 38, y + 183])?;
            scene.lottery = Some(Box::new(LotteryWindow {
                start,
                progress,
                animation: Animation::Result { flash, name, color },
            }));
        }
    } else {
        let (animation, track, fill) = if let Some(preview) = preview {
            let jar = Jar::build(scene, assets, font, [x, y], preview)?;
            (Animation::Opening(jar), [x + 38, y + 182], [x + 38, y + 183])
        } else {
            // 9F9A33 的 -1/0 偏移与副职业制作共用绘制时的独立两轴抖动。
            item_icon(scene, assets, "lottery:icon", source, [x + 18, y + 49])?;
            if let Ok(icon) = scene.find("lottery:icon") {
                scene.jitter_images.insert(icon.index());
            }
            (Animation::Legacy, [x + 53, y + 59], [x + 54, y + 60])
        };
        layout::image(scene, assets, "lottery:track", POPUP, 104, track)?;
        let progress = layout::image(scene, assets, "lottery:progress", POPUP, 105, fill)?;
        scene.lottery = Some(Box::new(LotteryWindow { start, progress, animation }));
    }
    let (key, button) =
        if reward.is_some() { ("dialog-ok", 21400) } else { ("dialog-cancel", 21401) };
    let [bx, by] = if legacy { [86, 94] } else { [93, 210] };
    let action = layout::numbered_button(scene, assets, font, key, button, [x + bx, y + by], 12)?;
    if sent {
        SetEnableControl(scene, action, false)?;
        let close = scene.find("dialog-close")?;
        SetEnableControl(scene, close, false)?;
    }
    scene.register_window(
        scene.id(scene.modal_start)?,
        u64::from(window),
        [x, y, w, h],
        [0; 4],
        true,
    )
}
