//! 触屏栏只对当前 HUD 队列分页，受体、计时与图像索引均与桌面共用。
use crate::global::window::SetEnableControl;
use super::{Assets, Result, Scene, TouchStatus, layout};
use crate::{
    font::Font,
    game_ui::{
        CNRDBaseInterface, GameUi,
        mobile_hud::{GOLD, Skin},
    },
    town::mobile::HEIGHT,
};
use std::collections::BTreeMap;

const COLUMNS: usize = 6;
const STEP: i32 = 32;
const TILE: i32 = STEP - 2;
const CHAT_INSET: i32 = 19;

/// 从血蓝槽的左缘开始，展开只占上半屏，避开使用者已移动的摇杆和独立键。
fn slots(scene: &Scene, left: i32) -> Vec<[i32; 2]> {
    let mut slots = Vec::new();
    for y in (scene.touch_status_top..=HEIGHT / 2 - TILE).step_by(STEP as usize) {
        for col in 0..COLUMNS {
            let x = left + col as i32 * STEP;
            if scene.touch_clear_of_controls([x, y, STEP, TILE]) {
                slots.push([x, y]);
            }
        }
    }
    slots
}

impl TouchStatus {
    /// 持久经验药只按已同步的物品和会话时钟列明来源，换图不重置期限。
    fn detail(
        &self,
        assets: &mut Assets,
        effects: &BTreeMap<u32, i32>,
        now: i32,
    ) -> Result<String> {
        let mut message = self.message.clone();
        if self.frame == 0x5d {
            for (&item, &end) in effects {
                let remaining = end.wrapping_sub(now);
                if remaining <= 0
                    || assets
                        .equipment()?
                        .1
                        .stackables
                        .get(&item)
                        .and_then(|s| s.consumable.as_ref())
                        .and_then(|e| e.experience)
                        .is_none()
                {
                    continue;
                }
                let name = GameUi::item_definition_name(assets, item)?;
                message.push_str(&format!("\n{name}  {}s", (remaining - 1) / 1000 + 1));
            }
        }
        Ok(message)
    }
}

impl CNRDBaseInterface {
    /// 仅处理状态栏自身的轻点，窗口和模态层继续走公共分派。
    pub(in crate::game_ui) fn touch_status_click(&self, name: &str) -> Result<bool> {
        if let Some(id) = name.strip_prefix("hud:status-select:") {
            let frame = id.parse::<i32>()?;
            let selected = self.status_detail.get().is_some_and(|(id, _)| id == frame);
            self.status_detail.set((!selected).then_some((frame, 0)));
        } else if name == "hud:status-more" {
            self.status_detail.set(None);
            self.status_page.set(self.status_page.get() + 1);
        } else if name == "hud:status-lines" {
            self.status_detail
                .set(self.status_detail.get().map(|(id, page)| (id, page + 1)));
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    /// 首排第六格显示余量。超出上半屏时继续翻页，最后一页轻点同一位置收起。
    pub(in crate::game_ui) fn touch_statuses(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        effects: &BTreeMap<u32, i32>,
    ) -> Result<()> {
        let statuses = std::mem::take(&mut scene.touch_statuses);
        scene.touch_chat_top = scene
            .touch_chat_top
            .max(scene.touch_status_top + CHAT_INSET);
        if statuses.is_empty() {
            self.status_page.set(0);
            self.status_detail.set(None);
            return Ok(());
        }
        let view = scene.screen_view();
        let right = scene
            .touch_pvp_revival
            .or(scene.touch_pvp_info)
            .map_or(view.left + view.width - scene.hud_right_reserve, |[x, _]| x);
        let mut left = view.left + 20;
        let mut cells = slots(scene, left);
        // 决斗血条把首排下推到自定义摇杆时，在同一高度向右找一组完整空位。
        while cells.len() < COLUMNS && left + STEP * (COLUMNS as i32 + 1) <= right {
            left += STEP;
            cells = slots(scene, left);
        }
        if cells.len() < 2 {
            self.status_page.set(0);
            self.status_detail.set(None);
            return Ok(());
        }
        let first = cells.len().min(COLUMNS) - 1;
        let more = cells.remove(first);
        let capacity = cells.len();
        let mut page = self.status_page.get();
        let offset = (page.saturating_sub(1) + usize::from(capacity == first)) * capacity;
        if statuses.len() <= first || offset >= statuses.len() {
            page = 0;
        }
        self.status_page.set(page);
        let (start, count) = if page == 0 {
            (0, first)
        } else {
            (offset, capacity)
        };
        let end = (start + count).min(statuses.len());
        let selected = self.status_detail.take();
        let mut bottom = scene.touch_status_top;
        let mut detail = None;
        for (i, icon) in statuses[start..end].iter().enumerate() {
            let [x, y] = cells[i];
            let active = selected.filter(|&(frame, _)| frame == icon.frame);
            let id = scene.touch_button(
                assets,
                &format!("hud:status-select:{}", icon.frame),
                [x, y, TILE, TILE],
            )?;
            let skin = if active.is_some() {
                Skin::Selected
            } else if icon.abnormal {
                Skin::Ailment
            } else {
                Skin::Slot
            };
            scene.touch_sprite(id, skin.sprite(TILE, TILE)?);
            let path = "interface/status_icon.img";
            let [w, h] = assets.sprite(path, icon.frame)?.canvas;
            let image = layout::image(
                scene,
                assets,
                &format!("hud:status:{}:1", start + i),
                path,
                icon.frame,
                [x + (TILE - w) / 2, y + (TILE - h) / 2],
            )?;
            scene.set_alpha(id, icon.alpha)?;
            scene.set_alpha(image, icon.alpha)?;
            SetEnableControl(scene, id, !(icon.alpha == 0))?;
            bottom = bottom.max(y + STEP);
            if let Some((frame, line_page)) = active
                && !icon.message.is_empty()
            {
                let message = icon.detail(assets, effects, self.status_now)?;
                detail = Some((frame, line_page, message));
            }
        }
        if statuses.len() > first {
            let [x, y] = more;
            let id = scene.touch_button(assets, "hud:status-more", [x, y, STEP, TILE])?;
            scene.touch_sprite(id, Skin::Slot.sprite(STEP, TILE)?);
            let text = if end == statuses.len() {
                "-".to_owned()
            } else {
                format!("+{}", statuses.len() - end)
            };
            scene.touch_label(
                assets,
                font,
                "hud:status-count",
                &text,
                [x, y + 8, STEP],
                GOLD,
            )?;
            bottom = bottom.max(y + STEP);
        }
        // 不再有效或已离开本页的图标不会让下一次同帧状态自动打开说明。
        if let Some((frame, line_page, message)) = detail {
            let x = left + COLUMNS as i32 * STEP + 5;
            let top = (scene.touch_chat_top - CHAT_INSET).max(scene.touch_status_top);
            // 从怪物条下沿开始，长说明逐页查看。翻页按面板本身，点原图标总能关闭。
            let max_lines = ((HEIGHT / 2 - top) / 16 - 1).max(1) as usize;
            // 键位可能分割可用宽度，先找能放下一行的最宽空位，再按真实换行调整面板高度。
            for width in [196, 160, 128, 96] {
                let Some(x) = (x..=right - width)
                    .step_by(4)
                    .find(|&x| scene.touch_clear_of_controls([x, top, width, 32]))
                else {
                    continue;
                };
                let lines = layout::lines(font, &message, width - 16)?;
                let count = (1..=max_lines.min(lines.len()))
                    .rev()
                    .find(|&n| scene.touch_clear_of_controls([x, top, width, 16 * n as i32 + 16]))
                    .unwrap_or(1);
                let h = 16 * count as i32 + 16;
                let pages = lines.len().div_ceil(count);
                let page = line_page.min(pages - 1);
                self.status_detail.set(Some((frame, page)));
                let rect = [x, top, width, h];
                scene.touch_panel(assets, "hud:status-detail", rect)?;
                let action = if page + 1 < pages {
                    "hud:status-lines"
                } else {
                    "hud:status-dismiss"
                };
                scene.touch_button(assets, action, rect)?;
                for (i, line) in lines.iter().skip(page * count).take(count).enumerate() {
                    scene.touch_label(
                        assets,
                        font,
                        &format!("hud:status-detail:{i}"),
                        line,
                        [x + 8, top + 9 + i as i32 * 16, width - 16],
                        GOLD,
                    )?;
                }
                bottom = bottom.max(top + h + 2);
                break;
            }
        }
        scene.touch_chat_top = scene.touch_chat_top.max(bottom + CHAT_INSET);
        Ok(())
    }
}

/// 以实际帧表压力测试分页，与真实来源是否会同时生效无关。逐页验证命中、清除选择和聊天避让。
#[test]
fn touch_status_pages() -> Result<()> {
    use crate::{canvas::Canvas, touch_pad::Pad, town::mobile};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("game-ui-resources.json")?;
    assets.mount("active-status-hud-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    for (width, top) in [(854, 79), (mobile::WIDTH, 124)] {
        mobile::configure(width as u32, HEIGHT as u32);
        let mut canvas = Canvas::mobile()?;
        let hud = CNRDBaseInterface::default();
        let mut pad = Pad::default();
        let mut seen = std::collections::BTreeSet::new();
        for step in 0..=116 {
            let mut scene = Scene::from_document(
                "hud",
                dnf_pvf::ui::Document {
                    encoding: "utf-8-bom",
                    controls: vec![],
                },
                &mut assets,
            )?;
            scene.enable_wide_preview();
            scene.touch_controls = true;
            scene.touch_status_top = top;
            scene.touch_chat_top = top + 45 + CHAT_INSET;
            let first = if step == 2 { 2 } else { 1 };
            scene.touch_statuses = (first..0x74)
                .map(|frame| TouchStatus {
                    frame,
                    alpha: 255,
                    abnormal: false,
                    message: (1..=24)
                        .map(|n| n.to_string())
                        .collect::<Vec<_>>()
                        .join("\n"),
                })
                .collect();
            pad.reserve_status_space(&mut scene);
            let left = scene.screen_view().left;
            // 模拟左手摇杆上移并在说明侧拆出独立按键。
            scene
                .touch_status_controls
                .extend([[left + 80, top + 98, 120], [left + 320, top + 108, 80]]);
            if step == 0 {
                hud.touch_status_click("hud:status-select:1")?;
            } else if step == 1 {
                hud.touch_status_click("hud:status-lines")?;
            }
            hud.touch_statuses(&mut scene, &mut assets, &mut font, &BTreeMap::new())?;
            scene.render(&mut assets, &mut font, &mut canvas)?;
            let mut selected = Vec::new();
            for (i, c) in scene.document().controls.iter().enumerate() {
                let id = c.name.strip_prefix("hud:status-select:");
                if let Some(id) = id {
                    selected.push(id.parse::<i32>()?);
                } else if !matches!(c.name.as_str(), "hud:status-more" | "hud:status-lines") {
                    continue;
                }
                let [x, y] = scene.states[i].position;
                let [w, h] = scene.states[i].size.unwrap();
                assert!(x >= left && x + w <= left + width);
                assert!(y >= top && y + h <= HEIGHT / 2);
                assert!(y + h <= scene.touch_chat_top - CHAT_INSET);
                assert!(scene.touch_clear_of_controls([x, y, w, h]));
                assert_eq!(
                    scene.hit_record_at([x + w / 2, y + h / 2]).unwrap().control,
                    i
                );
            }
            if step < 2 {
                assert_eq!(hud.status_detail.get(), Some((1, step)));
                assert!(scene.find("hud:status-lines").is_ok());
                continue;
            }
            assert_eq!(hud.status_detail.get(), None);
            assert!(scene.find("hud:status-detail").is_err());
            if step > 3 && hud.status_page.get() == 0 {
                assert_eq!(selected, [1, 2, 3, 4, 5]);
                break;
            }
            if step > 2 {
                for frame in selected {
                    assert!(seen.insert(frame));
                }
            }
            hud.touch_status_click("hud:status-more")?;
        }
        assert_eq!(seen, (1..0x74).collect());
    }
    Ok(())
}
