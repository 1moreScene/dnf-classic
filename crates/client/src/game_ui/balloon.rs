//! 4A7760 由角色持有的普通发言气泡。历史、聊天页签和输入框均不持有显示计时器。
use crate::{assets::Assets, font::Font, layout, scene::Scene};
use anyhow::Result;
use dnf_pvf::ui::TextStyle;

#[derive(Default)]
pub(crate) struct MessageBalloon {
    text: String,
    started: Option<u64>,
    duration: u64,
}

impl MessageBalloon {
    /// 539ADB 清空原文本框，同一帧多次回送只保留最后一次。首帧使用所属场景的时钟。
    pub fn show(&mut self, text: &str) {
        self.show_for(text, 3000);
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
        if self.text.is_empty() {
            return false;
        }
        let fresh = self.started.is_none();
        let start = *self.started.get_or_insert(now);
        if now.saturating_sub(start) >= self.duration {
            self.text.clear();
            self.started = None;
            return true;
        }
        fresh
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
        Self::draw_text(
            scene,
            assets,
            font,
            &format!("balloon:{actor}"),
            &self.text,
            [cx, top],
        )
    }

    /// 怪物和召唤物允许在不同对象域内复用同一 UID，绘制键保留两个 WORD。
    pub(crate) fn draw_object(&self,scene:&mut Scene,assets:&mut Assets,font:&mut Font,
        [network,uid]:[u16;2],head:[i32;2])->Result<()> {
        Self::draw_text(scene,assets,font,&format!("balloon:{network}:{uid}"),&self.text,head)
    }

    /// 生命周期结束后移除临时气泡，不能遗留给下一次同号召唤。
    pub(crate) fn empty(&self)->bool {self.text.is_empty()}

    /// 539A70 对象和角色共用文字排版与底图。标识带上创建者，防止同号跨席位冲突。
    pub(crate) fn draw_text(
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        prefix: &str,
        text: &str,
        [cx, top]: [i32; 2],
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
        let tail = ((columns - 1) / 2).min(2);
        let x = cx - 14 - 10 - 12 * tail;
        let y = top - 3 - 15 - 13 * rows;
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
                    rgba: [255; 4],
                },
            )?;
        }
        Ok(())
    }
}

/// 用 50074 的原版中文词条和 Popup 图集验证真实怪物绘制路径、双标识与到期清除。
#[test]
fn monster_guard_balloon_canvas() -> Result<()> {
    use crate::canvas::Canvas;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let text = dnf_pvf::character::TextValue::reference("<7::speech_on_situation_1752>")?;
    let line = assets.optional_script_text(&text)?.expect("missing guard speech");
    assert_eq!(line, "嘿嘿，我不会傻愣着让你打！");
    for (id, expected) in [(610, "有人砸场子啦！！"), (615, "兄弟们抄家伙啊！")] {
        let text = dnf_pvf::character::TextValue::reference(&format!("<7::speech_on_situation_{id}>"))?;
        assert_eq!(assets.optional_script_text(&text)?.as_deref(), Some(expected));
    }
    let mut balloon = MessageBalloon::default();
    balloon.show(&line);
    assert!(balloon.update(100));
    let mut scene = Scene::from_document("monster", dnf_pvf::ui::Document {
        encoding: "utf-8-bom", controls: vec![],
    }, &mut assets)?;
    scene.enable_wide_preview();
    let mut blank = Canvas::mobile()?;
    scene.render(&mut assets, &mut font, &mut blank)?;
    balloon.draw_object(&mut scene, &mut assets, &mut font, [0x211, 7], [310, 230])?;
    assert!(!scene.find_all("balloon:529:7:text:0").is_empty());
    let mut shown = Canvas::mobile()?;
    scene.render(&mut assets, &mut font, &mut shown)?;
    assert!(blank.pixels != shown.pixels);
    balloon.update(3099);
    assert!(!balloon.empty());
    assert!(balloon.update(3100));
    assert!(balloon.empty());
    Ok(())
}
