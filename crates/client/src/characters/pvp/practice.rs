//! A99AD0 的练习面板。对手、AI 行为和战场在本机切换；频道只登记练习者。
use super::*;
use dnf_protocol::town::AreaState;

const PANEL: &str = "interface/pvp/newpvp_practice.img";
const OPPONENTS: &str = "interface/pvp/pvp_practice_apc.img";
// A9B53E、A9B5C1 两个方向使用相同的端点与持续时间。
pub(super) const LEFT: i32 = 340;
const FOLDED: i32 = 612;
// A9B009 收起后可点击的训练菜单宽度。
pub(super) const TAB_WIDTH: i32 = 25;
const SLIDE_MS: u64 = 300;
// 第 0 帧纸页止于 396 行；以下是原快捷栏和 MP 球遮罩。
const PAPER: i32 = 396;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Choice {
    map: usize,
    slot: u8,
    active: bool,
}

pub(super) struct Panel {
    choice: Choice,
    applied: Option<Choice>,
    expanded: bool,
    x: i32,
    start: Option<(u64, i32)>,
}

impl Panel {
    /// A99CB0 默认地图索引 4。A9B3C3…A9B3E5 选首个对手，A99F4D 清零 AI 行为。
    pub(super) fn new(rules: &Rules) -> Result<Self> {
        let (&slot, _) = rules
            .practice
            .first_key_value()
            .context("missing practice opponents")?;
        let map = 4;
        ensure!(rules.order.get(map).is_some(), "missing practice map");
        Ok(Self {
            choice: Choice {
                map,
                slot,
                active: false,
            },
            applied: None,
            expanded: true,
            x: LEFT,
            start: None,
        })
    }

    /// A99523 的选择结果暂存在本机，点开始时才切换战场。
    pub(super) fn select_map(&mut self, index: usize) {
        self.choice.map = index;
    }

    /// 训练菜单在战斗中左右滑动，跨地图时重新采样该地图的 UI 时钟。
    fn slide(&mut self, expanded: bool) {
        self.expanded = expanded;
        self.start = None;
    }

    /// A9B54D、A9B5D0 用同一段时间插值，静止后停止要求重建场景。
    pub(super) fn advance(&mut self, now: u64) -> bool {
        let to = if self.expanded { LEFT } else { FOLDED };
        if self.x == to {
            return false;
        }
        let (start, from) = self.start.get_or_insert((now, self.x));
        *start = (*start).min(now);
        let elapsed = now.saturating_sub(*start).min(SLIDE_MS);
        self.x = *from + (to - *from) * elapsed as i32 / SLIDE_MS as i32;
        true
    }
}

impl Lobby {
    /// 等待室和战场均以已入座的练习房为准，避免把其他玩家的练习状态用于本机。
    pub(in crate::characters) fn practicing(&self) -> bool {
        self.practice.is_some()
    }

    /// 同房再次开始练习时沿用首场保存的城镇与区域。
    pub(in crate::characters) fn practice_entry(&self) -> Option<&AreaState> {
        self.entry.as_ref()
    }

    /// 战斗时展开训练菜单才暂停输入，进入等待室仍保留角色移动和聊天。
    pub(in crate::characters) fn practice_expanded(&self) -> bool {
        self.in_battle() && self.practice.as_ref().is_some_and(|p| p.expanded)
    }

    /// A9B699…A9B6B6 放弃未开始的新选择。选图窗捕获第一次返回。
    pub(in crate::characters) fn collapse_practice(&mut self) {
        if self.picker.take().is_some() {
            return;
        }
        if let Some(panel) = &mut self.practice
            && let Some(applied) = panel.applied
        {
            panel.choice = applied;
            panel.slide(false);
        }
    }

    /// 切换地图或对手仍在同一次练习内，不覆盖进房时的回程坐标。
    pub(in crate::characters) fn begin_practice(&mut self, entry: AreaState) {
        self.entry.get_or_insert(entry);
        self.picker = None;
        if let Some(panel) = &mut self.practice {
            panel.applied = Some(panel.choice);
            panel.slide(false);
        }
    }

    /// 战斗结束后仍保留本房设置，直到玩家提交 55 退房。
    pub(in crate::characters) fn end_practice(&mut self) -> Option<AreaState> {
        let panel = self.practice.as_mut()?;
        if let Some(applied) = panel.applied.take() {
            panel.choice = applied;
        }
        self.picker = None;
        panel.slide(true);
        panel.x = LEFT;
        self.entry.take()
    }
}

impl CharacterFlow {
    /// A9B4F0、A9B940、A9BBC6 和 A9C031 分别分派面板、对手、开始和 AI 行为。
    pub(super) fn practice_action(
        &mut self,
        name: &str,
        assets: &mut Assets,
        scene: &Scene,
    ) -> Result<()> {
        self.dirty = true;
        if self.pvp.picker.is_some() {
            return self.pvp_action(name);
        }
        let battling = self.pvp.in_battle();
        let panel = self
            .pvp
            .practice
            .as_mut()
            .context("missing practice panel")?;
        if !panel.expanded {
            match name {
                "practice-menu" => panel.slide(true),
                "practice-reset" => self.reset_practice_positions(assets, scene)?,
                _ => {}
            }
            return Ok(());
        }
        let rules = &assets.pvp_rules;
        match name {
            "map" => self.pvp.picker = Some(MapPicker::new(panel.choice.map)),
            "practice-menu" if battling => self.pvp.collapse_practice(),
            "close" if battling => self.end_pvp_practice(assets, scene)?,
            "close" => self.pvp_action(name)?,
            "practice-ai:0" => panel.choice.active = false,
            "practice-ai:1" => panel.choice.active = true,
            "ready" if panel.applied == Some(panel.choice) => self.pvp.collapse_practice(),
            "ready" => {
                let Choice { map, slot, active } = panel.choice;
                let ai = *rules
                    .practice
                    .get(&slot)
                    .context("unknown practice opponent")?;
                // B1D53E → A97FF0 仅随机项需要抽签，范围排除第零个占位符。
                let index = if map == 0 {
                    rand::random_range(1..rules.order.len())
                } else {
                    map
                };
                let mut info = self.pvp.current().context("practice without room")?.clone();
                info.state.map = index.try_into()?;
                let map = *rules.order.get(index).context("invalid practice map")?;
                self.start_pvp_practice(assets, scene, info, map, ai, active)?;
            }
            _ => {
                if let Some(value) = name.strip_prefix("practice-apc:") {
                    let slot = value.parse()?;
                    if rules.practice.contains_key(&slot) {
                        panel.choice.slot = slot;
                    }
                }
            }
        }
        Ok(())
    }

    /// 训练菜单沿屏幕右沿滑动，收起后只登记露出的标签和重置位置按钮。
    pub(super) fn draw_practice_panel(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        rules: &Rules,
    ) -> Result<()> {
        let panel = self
            .pvp
            .practice
            .as_ref()
            .context("missing practice panel")?;
        let room = self.pvp.current().context("practice without room")?;
        let x = panel.x + scene.right_offset();
        let battling = self.pvp.in_battle();
        if self.pvp.practice_expanded() {
            scene.begin_modal();
        }
        let bottom = panel_bottom(scene).min(PAPER);
        let row = |y: i32| (y * bottom + PAPER / 2) / PAPER;
        let scale = bottom as f32 / PAPER as f32;
        let first = layout::image(scene, assets, "pvp-practice", PANEL, 0, [x, 0])?;
        if bottom < PAPER {
            scene.set_image_scale(first, [0; 2], [1., scale])?;
        }
        scene.set_image_clip(first, Some([0, 0, 300, bottom]))?;
        let generation = u64::from(room.state.room) << 32 | u64::from(battling);
        let settled = panel.x == if panel.expanded { LEFT } else { FOLDED };
        if battling && settled {
            // A9B009 的标签在底图内。悬停时只叠加左栏描边，不覆盖训练菜单文字。
            let tab = scene.add_control(
                Control::new(
                    "pvp:practice-menu",
                    [x + 3, row(17)],
                    P::Button(Button {
                        path: PANEL.into(),
                        frames: [-1, 10, 10, -1],
                    }),
                )?,
                assets,
            )?;
            scene.set_size(tab, [TAB_WIDTH, row(85)])?;
        }
        if panel.x == FOLDED && !panel.expanded {
            scene.register_fixed_panel(first, generation, [x, row(14), 28, row(91)])?;
            // A9B09D…A9B0C5 重置键在纸页左侧，命中比 11 帧窄两像素。
            // A98D27…A98D94 先画 11，悬停再叠 12，不能用发光边缘替换按钮。
            let pos = [x - 51, row(359)];
            let reset = layout::image(scene, assets, "pvp-reset-icon", PANEL, 11, pos)?;
            let hit = scene.add_control(
                Control::new(
                    "pvp:practice-reset",
                    pos,
                    P::Button(Button {
                        path: PANEL.into(),
                        frames: [-1, 12, 12, -1],
                    }),
                )?,
                assets,
            )?;
            scene.set_size(hit, [65, 22])?;
            scene.register_fixed_panel(reset, generation, [pos[0], pos[1], 65, 22])?;
            return Ok(());
        }

        let Choice { slot, map, active } = panel.choice;
        let map_id = rules.order[map];
        let preview = layout::image(
            scene,
            assets,
            "pvp-choice",
            IMG,
            rules.maps[&map_id][0],
            [x + 45, row(57)],
        )?;
        if bottom < PAPER {
            scene.set_image_scale(preview, [0; 2], [1., scale])?;
        }
        // A989EB 第 71 帧是变更战场下的原装饰，A9AF78 绑定第 68…70 帧。
        layout::image(
            scene,
            assets,
            "pvp-practice-map-edge",
            IMG,
            71,
            [x + 112, row(108)],
        )?;
        let map_pos = [x + 118, row(114)];
        if settled {
            button(scene, assets, "map", IMG, 68, map_pos, true)?;
        } else {
            layout::image(scene, assets, "pvp-map", IMG, 68, map_pos)?;
        }

        // A9A734…A9A798 两行四列。表内首列是头像帧，第二列才是 APC 的创建编号。
        for (i, &n) in rules.practice.keys().take(8).enumerate() {
            let pos = [
                x + 46 + (i % 4) as i32 * 60,
                row(193 + (i / 4) as i32 * 60) - 27,
            ];
            layout::image(
                scene,
                assets,
                &format!("pvp-practice-face-{n}"),
                OPPONENTS,
                n.into(),
                pos,
            )?;
            if n == slot {
                layout::additive_image(scene, assets, "pvp-practice-selected", PANEL, 15, pos)?;
            }
            if !settled {
                continue;
            }
            let hover = if n == slot { -1 } else { 15 };
            let id = scene.add_control(
                Control::new(
                    format!("pvp:practice-apc:{n}"),
                    pos,
                    P::Button(Button {
                        path: PANEL.into(),
                        frames: [-1, hover, hover, -1],
                    }),
                )?,
                assets,
            )?;
            scene.set_size(id, [54, 54])?;
        }
        // A9A807、A98998。19 像素单选框在原纸页上，11 像素的标记居中。
        for i in 0..=1 {
            let left = x + 50 + 134 * i;
            let top = row(324) - 9;
            if settled {
                scene.touch_button(assets, &format!("pvp:practice-ai:{i}"), [left, top, 19, 19])?;
            }
            if i == i32::from(active) {
                layout::image(
                    scene,
                    assets,
                    "pvp-practice-checked",
                    PANEL,
                    1,
                    [left + 4, top],
                )?;
            }
        }
        let y = row(370) - 13;
        for (name, frames, dx) in [("ready", [2, 3, 4, 9], 76), ("close", [5, 6, 7, 8], 169)] {
            if settled {
                frame_button(scene, assets, name, PANEL, frames, [x + dx, y])?;
            } else {
                layout::image(
                    scene,
                    assets,
                    &format!("pvp-{name}"),
                    PANEL,
                    frames[0],
                    [x + dx, y],
                )?;
            }
        }
        let mut rect = [x, 0, crate::town::VIEW_WIDTH - panel.x, bottom];
        if !self.pvp.practice_expanded() {
            scene.register_fixed_panel(first, generation, rect)?;
        }
        if panel.expanded && settled {
            let index = scene.document().controls.len();
            let options = self.draw_practice_options(scene, assets, font, x)?;
            if battling {
                // 战斗暂停时两栏同属一个模态窗口，按下和释放跨帧也保留原始焦点。
                rect[2] += rect[0] - options[0];
                rect[0] = options[0];
            } else {
                // 待机时仅设置区捕获复选框和滑杆，保留两栏外的城镇输入。
                scene.register_window(scene.id(index)?, generation, options, [0; 4], true)?;
            }
        }
        if self.pvp.practice_expanded() {
            scene.register_window(first, generation, rect, [0; 4], true)?;
        }
        if panel.expanded && settled {
            // 选图独占输入，必须在两栏绘制和登记完毕后再建立模态层。
            self.draw_map_picker(scene, assets, font, rules)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod panel_test;
