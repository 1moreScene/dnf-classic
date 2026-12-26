//! 桌面快捷栏比例。只在本机保存，不改变原有账号设置或键位表。
use super::*;

pub(super) const SLIDER: &str = "option:hud-scale";
const MIN: u8 = 50;
const MAX: u8 = 125;
const DEFAULT: u8 = 100;

#[derive(Clone, Debug, Serialize)]
pub(crate) struct HudScale {
    pub(super) current: u8,
    pub(super) draft: u8,
    #[serde(skip)]
    pending: Option<u8>,
}

impl Default for HudScale {
    /// 新安装和旧配置都保持原始大小。
    fn default() -> Self {
        Self {
            current: DEFAULT,
            draft: DEFAULT,
            pending: None,
        }
    }
}

impl CNRDOptionWindow {
    /// 仅游戏设置页实时预览，确认对话框沿用正在预览的比例。
    pub(crate) fn hud_percent(&self) -> u8 {
        if self.page == Some(Page::Game) {
            self.hud_scale.draft
        } else {
            self.hud_scale.current
        }
    }
}

/// 沿用原音量轨道的起点，每一像素对应一个百分比，和保存按钮共用原窗口底行。
pub(super) fn track(assets: &Assets) -> Result<(i32, i32)> {
    Ok((assets.option_sd.int("volume l edge")?, i32::from(MAX - MIN)))
}

impl HudScale {
    /// 损坏的数值回到默认比例，不截断为 u8 或顺带改写原配置。
    pub(crate) fn restored(raw: Option<i32>) -> Self {
        let current = raw
            .and_then(|v| u8::try_from(v).ok())
            .filter(|v| (MIN..=MAX).contains(v))
            .unwrap_or(DEFAULT);
        Self {
            current,
            draft: current,
            pending: None,
        }
    }

    /// 确认修改时才提交，拖动过程中不写盘。
    pub(super) fn apply(&mut self) {
        if self.current != self.draft {
            self.current = self.draft;
            self.pending = Some(self.current);
        }
    }

    /// 每次提交只交给角色会话一次，与账号设置同步互相独立。
    pub(crate) fn take_change(&mut self) -> Option<u8> {
        self.pending.take()
    }

    /// 将鼠标按滑块中心对齐，取最近的整数百分比。
    fn percent(center: i32, width: i32) -> u8 {
        MIN + ((center.clamp(0, width) * i32::from(MAX - MIN) + width / 2) / width) as u8
    }

    /// 将整数百分比映射回可往返采样的像素位置。
    fn offset(&self, width: i32) -> i32 {
        let span = i32::from(MAX - MIN);
        (i32::from(self.draft - MIN) * width + span / 2) / span
    }

    /// 点击与持续拖动共用滑块的命中区域和原始图像宽度。
    pub(super) fn sample(&mut self, dx: i32, assets: &Assets) -> Result<bool> {
        let (_, width) = track(assets)?;
        let next = Self::percent(dx - THUMB_WIDTH / 2, width);
        Ok(std::mem::replace(&mut self.draft, next) != next)
    }

    /// 截取第 36 帧音效轨道，填充和滑块分别复用第 10、11 帧。
    pub(super) fn build(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        x: i32,
        y: i32,
    ) -> Result<()> {
        let (left, width) = track(assets)?;
        let offset = self.offset(width);
        let label_x = 0;
        // 使用指定的桌面设置名称，比例数值向右对齐，拖动时名称和滑杆不移动。
        let value = format!("{}%", self.draft);
        let value_width = font.width(&value)?;
        let value_x = left - font.width(" ")? / 2 - value_width;
        layout::text(
            scene,
            assets,
            font,
            "option:hud-scale-label",
            "hud UI",
            [x + label_x, y, value_x - label_x, THUMB_HEIGHT],
            [204, 204, 170, 255],
        )?;
        layout::text(
            scene,
            assets,
            font,
            "option:hud-scale-value",
            &value,
            [x + value_x, y, value_width, THUMB_HEIGHT],
            [255, 204, 0, 255],
        )?;
        let top = y + 6;
        // 原背景位于 (-1,19)，取轨道及上下各一像素描边，避开左侧原音效字形。
        let sx = assets.option_sd.int("volume l edge")? + 1;
        let sy = assets.option_sd.int("sound volume y")? - 19;
        let rail = layout::image(
            scene,
            assets,
            "option:hud-scale-rail",
            IMAGE,
            36,
            [x + left - sx, top - sy],
        )?;
        scene.set_image_clip(rail, Some([sx, sy, width + THUMB_WIDTH, 5]))?;
        let fill = layout::image(
            scene,
            assets,
            "option:hud-scale-bar",
            IMAGE,
            10,
            [x + left, top],
        )?;
        scene.set_image_clip(fill, Some([0, 0, offset, 3]))?;
        layout::image(
            scene,
            assets,
            "option:hud-scale-thumb",
            IMAGE,
            11,
            [x + left + offset, y],
        )?;
        let slider = scene.add_control(
            Control::new(
                SLIDER,
                [x + left, y],
                P::Button(Button {
                    path: IMAGE.into(),
                    frames: [-1; 4],
                }),
            )?,
            assets,
        )?;
        scene.set_size(slider, [width + THUMB_WIDTH, THUMB_HEIGHT])
    }
}

// newoptionwindow.img 的 11 号帧画布与实际像素均为 10×15。
pub(super) const THUMB_WIDTH: i32 = 10;
pub(super) const THUMB_HEIGHT: i32 = 15;

#[cfg(test)]
mod tests {
    use super::*;

    /// 使用 option_extend.sd 的端点，静止按下不能使原百分比跳动。
    #[test]
    fn hud_scale_roundtrip() {
        let width = i32::from(MAX - MIN);
        for value in MIN..=MAX {
            let scale = HudScale::restored(Some(i32::from(value)));
            assert_eq!(HudScale::percent(scale.offset(width), width), value);
        }
        assert_eq!(HudScale::percent(-1, width), MIN);
        assert_eq!(HudScale::percent(width + 1, width), MAX);
    }

    /// 草稿可撤销，应用后只写一次，且账号设置不变。
    #[test]
    fn hud_scale_preview_and_commit() {
        let mut options = CNRDOptionWindow::default();
        let initial = options.current;
        assert_eq!(options.hud_percent(), DEFAULT);
        options.page = Some(Page::Game);
        options.hud_scale.draft = MIN;
        assert!(options.game_changed());
        assert_eq!(options.hud_percent(), MIN);
        options.reset_draft();
        assert_eq!(options.hud_percent(), DEFAULT);
        assert_eq!(options.hud_scale.take_change(), None);
        options.hud_scale.draft = MAX;
        options.apply_game();
        options.reset_draft();
        options.page = None;
        assert!(!options.game_changed());
        assert_eq!(options.hud_percent(), MAX);
        assert_eq!(options.current, initial);
        assert_eq!(options.hud_scale.take_change(), Some(MAX));
        assert_eq!(options.hud_scale.take_change(), None);
    }
}
