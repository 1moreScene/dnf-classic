//! 4A7760 由角色持有的普通发言气泡。历史、聊天页签和输入框均不持有显示计时器。
use crate::{assets::Assets, font::Font, layout, scene::Scene};
use anyhow::Result;
use dnf_pvf::ui::TextStyle;

#[derive(Default)]
pub struct MessageBalloon {
    text: String,
    started: Option<u64>,
    duration: u64,
    emoticon: Option<super::emoticon::Emoticon>,
}

impl MessageBalloon {
    /// 539ADB 清空原文本框，同一帧多次回送只保留最后一次。首帧使用所属场景的时钟。
    pub fn show(&mut self, text: &str) {
        self.show_for(text, 3000);
    }

    /// A62850 先写普通气泡，再独立尝试装备表情。系统通知和脚本台词只走普通气泡。
    pub(crate) fn show_chat(&mut self, assets: &mut Assets, audio: &mut crate::audio::SceneAudio,
        character: &dnf_protocol::Character, text: &str) -> Result<()> {
        self.show(text);
        super::emoticon::Emoticon::receive(&mut self.emoticon, assets, audio, character, text)
    }

    /// 539A70 允许调用者覆盖默认寿命，下一条普通发言重新使用三秒。
    pub fn show_for(&mut self, text: &str, duration: u64) {
        self.duration = duration;
        self.text.clear();
        self.text.push_str(text);
        self.started = None;
    }

    /// 539D41、539980 默认显示三秒，过期帧即使角色静止也要重建画面。
    pub fn update(&mut self, now: u64) -> bool {
        let changed = super::emoticon::Emoticon::update(&mut self.emoticon, now);
        if self.text.is_empty() {
            return changed;
        }
        let fresh = self.started.is_none();
        let start = *self.started.get_or_insert(now);
        if now.saturating_sub(start) >= self.duration {
            self.text.clear();
            self.started = None;
            return true;
        }
        fresh || changed
    }

    /// 539A70、539860、539430：以角色投影和头顶为基准，逐块拼接普通底图，再绘制正文。
    pub fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        actor: u16,
        [cx, top]: [i32; 2],
    ) -> Result<()> {
        self.draw_with_reserve(scene, assets, font, actor, [cx, top], 0)
    }

    /// 539BFC 只给文字气泡附加称号高度，+164 的表情仍跟随角色本体。
    pub(crate) fn draw_with_reserve(
        &self, scene: &mut Scene, assets: &mut Assets, font: &mut Font,
        actor: u16, [cx, top]: [i32; 2], reserve: i32,
    ) -> Result<()> {
        Self::draw_text(
            scene,
            assets,
            font,
            &format!("balloon:{actor}"),
            &self.text,
            [cx, top - reserve],
        )?;
        if let Some(instance) = &self.emoticon {
            instance.draw(scene, assets, actor, [cx, top])?;
        }
        Ok(())
    }

    /// 怪物和召唤物允许在不同对象域内复用同一 UID，绘制键保留两个 WORD。
    pub fn draw_object(&self,scene:&mut Scene,assets:&mut Assets,font:&mut Font,
        [network,uid]:[u16;2],head:[i32;2])->Result<()> {
        Self::draw_text(scene,assets,font,&format!("balloon:{network}:{uid}"),&self.text,head)
    }

    /// 生命周期结束后移除临时气泡，不能遗留给下一次同号召唤。
    pub fn empty(&self)->bool {self.text.is_empty()}

    /// 539A70 对象和角色共用文字排版与底图。标识带上创建者，防止同号跨席位冲突。
    pub(crate) fn draw_text(
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        prefix: &str,
        text: &str,
        position: [i32; 2],
    ) -> Result<()> {
        Self::draw_label(scene, assets, font, prefix, text, position, None)
    }

    /// 539860 挂到窗口时没有角色投影，539BB2 的参数 4 取中央尾尖。皮肤 5 复用普通底框，用红字。
    pub(super) fn draw_label(
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        prefix: &str,
        text: &str,
        [cx, top]: [i32; 2],
        window_style: Option<u8>,
    ) -> Result<()> {
        const WIDTH: i32 = 120;
        if text.is_empty()
            || !text
                .chars()
                .all(|c| matches!(c, '\r' | '\n') || font.accepts_input(c))
        {
            return Ok(());
        }
        let lines = layout::lines(font, text, WIDTH)?;
        let rows = lines.len() as i32;
        let width = if rows == 1 {
            font.width(&lines[0])?
        } else {
            WIDTH
        };
        // 539B5C 先读取单精度倒数，在原 CRT 的 53 位有效精度下相乘再向上取整。
        let columns = (f64::from(width) * f64::from(1.0f32 / 12.0)).ceil() as i32;
        let center = (columns - 1) / 2;
        let (tail, dx, dy) = if window_style.is_some() { (center, 0, 0) } else { (center.min(2), 14, 3) };
        let x = cx - dx - 10 - 12 * tail;
        let y = top - dy - 15 - 13 * rows;
        // 539720 普通皮肤取预载第 16 项 Popup.img 的 63..72，尾尖占下边框的一格。
        for row in 0..=rows + 1 {
            let dy = if row == 0 { 0 } else { 5 + (row - 1) * 13 };
            for col in 0..=columns + 1 {
                let dx = if col == 0 { 0 } else { 5 + (col - 1) * 12 };
                // 5396AC 取 7 + 2 * (当前列 == 尾尖列)，第 71 帧是右下角。
                let frame = match (row, col) {
                    (0, 0) => 63,
                    (0, c) if c > columns => 65,
                    (0, _) => 64,
                    (r, 0) if r <= rows => 66,
                    (r, c) if r <= rows && c <= columns => 67,
                    (r, _) if r <= rows => 68,
                    (_, 0) => 69,
                    (_, c) if c > columns => 71,
                    (_, c) if c - 1 == tail => 72,
                    _ => 70,
                };
                layout::image(
                    scene,
                    assets,
                    &format!("{prefix}:{row}:{col}"),
                    "interface/popup.img",
                    frame,
                    [x + dx, y + dy],
                )?;
            }
        }
        let left = x + (12 * columns + 10 - width) / 2;
        let step = font.height + 1;
        let first = y + (13 * rows + 10 - (step * rows - 1)) / 2;
        for (i, line) in lines.iter().enumerate() {
            layout::styled_text(
                scene,
                assets,
                font,
                &format!("{prefix}:text:{i}"),
                line,
                [left, first + i as i32 * step],
                TextStyle {
                    string_id: 0,
                    width: WIDTH as u16,
                    alignment: 0,
                    bold: false,
                    outline: false,
                    line_limit: 1,
                    rgba: if window_style == Some(5) { 0xff3232ffu32.to_le_bytes() } else { [255; 4] },
                },
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
include!("balloon_test.rs");
