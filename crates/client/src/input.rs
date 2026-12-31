//! 公共焦点、捕获、键盘、滚轮及编辑输入；平台窗口和 Python 回放共用同一入口。
use crate::{
    edit::Key,
    font::Font,
    scene::{Action, ControlId, EventKind, Hit, Scene},
};
use anyhow::{Result, ensure};
use dnf_pvf::ui::Parameters;

/// 以半开矩形测试逻辑坐标，负值和边界加法均不会溢出。
pub fn contains([x, y, w, h]: [i32; 4], p: [i32; 2]) -> bool {
    p[0] >= x && p[1] >= y && p[0] < x.saturating_add(w) && p[1] < y.saturating_add(h)
}

impl Scene {
    /// 从后绘制的命中区域开始查找，隐藏、禁用及销毁控件不接收输入。
    fn hit_record(&self) -> Option<Hit> {
        self.hit_record_at(self.pointer?)
    }
    /// 触点预判与鼠标悬停使用相同的控件顺序，无须改变当前鼠标指针。
    pub(crate) fn hit_record_at(&self, p: [i32; 2]) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .find(|h| {
                h.control >= self.modal_start
                    && contains(h.rect, p)
                    && self.states[h.control].alive
                    && self.states[h.control].IsVisible()
                    && self.states[h.control].IsEnable()
                    // A69633 的 CNFrame 在本项目用按钮承载。只给实际标志画布让出背景命中，
                    // 标签、滚动条、菜单和模态窗口仍按原有层级捕获。
                    && !(self.document().controls[h.control].name == "chat:background"
                        && self.town_npcs.iter().any(|n| n.mark_rect.is_some_and(|r| contains(r,p))
                            && contains(n.rect,p) && n.overhead(p[1])))
            })
            .cloned()
    }
    /// 返回当前逻辑坐标下的控件和组成部分序号。
    pub fn hit(&self) -> Option<(usize, usize)> {
        self.hit_record().map(|h| (h.control, h.part))
    }
    /// 重建后首帧先检查窗口几何，绘制完成后也尊重伸出窗口的按钮。透明聊天背景不独占摇杆。
    pub(crate) fn covers_touch_pad(&self, p: [i32; 2]) -> bool {
        self.touch_skill_region(p).is_some() || self.control_windows.iter().any(|w| {
            let state = &self.states[w.first];
            w.end > self.modal_start && state.alive && state.IsVisible()
                && (contains(w.rect, p) || contains(w.title_rect, p))
        }) || self.hit_record_at(p).is_some_and(|hit| {
            hit.control >= self.hud_layout.end
                && self.document().controls[hit.control].name != "chat:background"
        })
    }
    /// 设置公共焦点，原焦点的预编辑立即取消并通知调用方。
    pub(crate) fn set_focus(&mut self, id: Option<ControlId>) {
        if self.focus == id {
            return;
        }
        if let Some(old) = self.focus {
            if let Some(e) = &mut self.states[old.0].editor {
                e.preedit.clear();
                e.preedit_cursor = None;
            }
            self.emit(old.0, EventKind::Focus(false));
        }
        self.focus = id;
        if let Some(id) = id {
            self.emit(id.0, EventKind::Focus(true));
        }
    }
    /// 显式聚焦可见且可用的交互控件，非交互控件不能抢占键盘。
    pub fn focus(&mut self, id: Option<ControlId>) -> Result<()> {
        if let Some(id) = id {
            ensure!(
                id.0 >= self.modal_start,
                "control is outside modal input scope"
            );
            let state = self.state(id)?;
            ensure!(
                state.IsVisible() && state.IsEnable(),
                "cannot focus hidden or disabled control"
            );
            ensure!(
                !matches!(
                    self.specs[id.0],
                    Parameters::Image(_)
                        | Parameters::Text(_)
                        | Parameters::Animation { .. }
                        | Parameters::NumberSet(_)
                        | Parameters::Time(_)
                ),
                "control has no focus"
            );
        }
        self.set_focus(id);
        Ok(())
    }
    /// 失去窗口焦点时释放输入捕获、弹出列表及尚未提交的预编辑。
    pub fn window_focus(&mut self, focused: bool) {
        self.window_focused = focused;
        if let Some(cursor) = &mut self.cursor {
            cursor.focus(focused, self.elapsed_ms);
        }
        if !focused {
            self.gesture = Default::default();
            if self.contact.take().is_some() || self.touch_controls {
                self.pointer = None;
            }
            self.cancel_item_drag();
            self.audio.hover(None);
            self.town_pressed = false;
            self.right_pressed = false;
            self.cancelled_action = None;
            self.store_position = None;
            self.town_click = None;
            self.town_destination = None;
            self.dismiss_popup = false;
            self.set_focus(None);
            self.pressed = None;
            self.drag = None;
            self.edit_drag = false;
            self.open_combo = None;
            self.control_window_drag = None;
        }
    }
    /// 返回焦点编辑框的位置，供平台输入法设置候选窗口区域。
    pub fn ime_rect(&self) -> Option<[i32; 4]> {
        let id = self.focus?;
        self.states[id.0].editor.as_ref()?;
        self.hits
            .iter()
            .find(|h| h.control == id.0 && matches!(h.action, Action::Edit))
            .map(|h| h.rect)
    }
    /// 将鼠标文字位置转换为公共字体度量下的字符光标，不按固定字号猜测。
    fn caret_at(&mut self, index: usize, x: i32, font: &mut Font, extend: bool) -> Result<()> {
        let rect = self
            .hits
            .iter()
            .find(|h| h.control == index && matches!(h.action, Action::Edit))
            .map(|h| h.rect)
            .unwrap_or([0; 4]);
        if let Some(editor) = &mut self.states[index].editor {
            editor.preedit.clear();
            editor.preedit_cursor = None;
            let text = editor.display();
            let (mut at, end) = if let Some((step, rows)) = editor.multiline {
                let chars: Vec<_> = text.chars().collect();
                let starts = crate::edit::EditBuffer::line_starts(&chars, font, rect[2])?;
                let first = starts.partition_point(|&v| v <= editor.scroll) - 1;
                let y = self.pointer.unwrap_or_default()[1];
                let row = first + (((y - rect[1]).max(0) / step) as usize).min(rows - 1);
                let start = starts.get(row).copied().unwrap_or(chars.len());
                let end = starts.get(row + 1).copied().unwrap_or(chars.len());
                (start, end)
            } else {
                (editor.scroll, text.chars().count())
            };
            let mut pen = rect[0];
            for ch in text.chars().skip(at).take(end - at).take_while(|&c| c != '\n') {
                let w = font.width(&ch.to_string())?;
                if x < pen.saturating_add(w / 2) {
                    break;
                }
                pen = pen.saturating_add(w);
                at += 1;
            }
            editor.cursor = at.min(text.chars().count());
            if !extend {
                editor.anchor = editor.cursor;
            }
        }
        Ok(())
    }
    /// 更新逻辑鼠标坐标，并持续更新滑块或文字拖动，即使指针离开控件。
    pub fn pointer_move(&mut self, position: Option<[i32; 2]>, font: &mut Font) -> Result<()> {
        self.pointer = position;
        if position.is_none() {
            self.cancel_item_drag();
        }
        if let Some(position) = position {
            self.move_control_window(position)?;
        }
        let hovered = self
            .hit_record()
            .filter(|hit| self.window_focused && matches!(hit.action, Action::Activate));
        self.audio.hover(hovered.map(|hit| hit.control));
        if let (Some(p), Some((index, track, offset))) = (position, self.drag) {
            let maximum = self.scroll_max(index);
            let travel = track[3].max(0);
            let value = if travel == 0 {
                0
            } else {
                ((i64::from(p[1]) - i64::from(track[1]) - i64::from(offset))
                    .clamp(0, i64::from(travel))
                    * i64::from(maximum)
                    / i64::from(travel)) as i32
            };
            self.scroll_to(index, value)?;
        }
        if self.edit_drag
            && let (Some(id), Some(p)) = (self.focus, position)
        {
            self.caret_at(id.0, p[0], font, true)?;
        }
        Ok(())
    }
    /// 调整比例后，底栏空隙不向角色或 NPC 传递按下、悬停和释放事件。
    fn scaled_hud_covers(&self, point: [i32; 2]) -> bool {
        self.hud_layout.percent != 100 && contains(self.hud_control_rect(), point)
    }
    /// 51C6E0 按渲染次序逆查，角色与 NPC 共用遮挡条件，点击、光标及描边使用同一目标。
    pub(crate) fn town_target(&self) -> Option<crate::town::TownTarget> {
        self.town_target_at(self.pointer?)
    }
    /// 摇杆下方的城镇目标也要遵守模态层、窗口遮挡和人物顺序。
    pub(crate) fn town_target_at(&self, point: [i32; 2]) -> Option<crate::town::TownTarget> {
        use crate::town::TownTarget;
        if self.cursor_action == crate::cursor::CursorAction::PlaceStore {
            return None;
        }
        if (self.town_bodies.is_empty() && self.town_npcs.is_empty())
            || !self.window_focused
            || self.modal_start != 0
            || self.hit_record_at(point).is_some()
            || self.pressed.is_some()
            || self.control_window_drag.is_some()
            || self.scaled_hud_covers(point)
        {
            return None;
        }
        let player = self.town_bodies.iter().rev().copied().find(|user| {
            let body = &self.states[user.body.index()];
            if self.local_body.is_some_and(|(local, _)| local == user.body)
                || !body.alive
                || !body.visible
            {
                return false;
            }
            // 4B1250 使用角色投影脚点，范围不随动作或装备变化。
            let [x, y] = body.position;
            contains([x - 30, y - 100, 60, 110], point)
        });
        for npc in self.town_npcs.iter().rev() {
            let id = npc.control;
            if player.is_some_and(|user| user.first > id.index()) {
                break;
            }
            if self.states[id.index()].alive
                && self.states[id.index()].IsVisible()
                && contains(npc.rect, point)
            {
                use crate::cursor::CursorHover;
                let action = if npc.quest_cursor && npc.overhead(point[1]) {
                    CursorHover::Quest
                } else if npc.teaches(self.npc_job, point[1]) {
                    CursorHover::Skill
                } else {
                    CursorHover::Npc
                };
                return Some(TownTarget::Npc(id, action));
            }
        }
        player.map(TownTarget::Player)
    }
    /// A6F00E 只检查操作行，左右键在菜单标题或菜单外按下都关闭弹窗。
    fn popup_press(&self, hit: Option<&Hit>) -> bool {
        self.window_focused
            && self.pointer.is_some()
            && hit.is_none_or(|h| !matches!(h.action, Action::Activate))
    }
    /// 等待时只入队，避免命中仍未收到回执的旧窗口。
    fn defer_button(&mut self, left: bool, down: bool) -> bool {
        if self.cursor_action == crate::cursor::CursorAction::Waiting
            && let Some(cursor) = &mut self.cursor
        {
            cursor.queue_button(left, down);
            return true;
        }
        false
    }

    /// 在新控件完成命中登记后，按 BCF950 用当前坐标重放左右键。
    pub(crate) fn resume_buttons(&mut self, font: &mut Font) -> Result<()> {
        if self.cursor_action != crate::cursor::CursorAction::Waiting
            && let Some(cursor) = &mut self.cursor
        {
            for (left, down) in cursor.take_buttons() {
                if left {
                    self.mouse(down, font)?;
                } else {
                    self.right_mouse(down);
                }
            }
        }
        Ok(())
    }

    /// 954D06、BC9C04 在右键释放沿取顶层控件，A46A20 在拖拽捕获期间不切换封印。
    pub fn right_mouse(&mut self, down: bool) {
        if self.defer_button(false, down) {
            return;
        }
        // A7BAE8 播放器在按下时消费右键，弹出对白或更高模态层后失去捕获。
        if let Some((id, _)) = &self.video_frame && id.index() >= self.modal_start {
            self.right_pressed = false;
            if down && self.window_focused {
                self.emit(id.index(), EventKind::RightClicked);
            }
            return;
        }
        if down {
            self.dismiss_popup = self.popup_press(self.hit_record().as_ref());
            self.right_pressed =
                self.window_focused && self.pointer.is_some() && self.modal_start == 0;
        } else if std::mem::take(&mut self.right_pressed)
            && self.pressed.is_none()
            && self.control_window_drag.is_none()
        {
            // 98C9D5、A46A2A、968876：非零操作不触发普通技能封印和物品使用。
            // 未消费的释放仍允许地图命中，拖拽由上面的捕获门保留。
            let hit = self.hit_record();
            if self.cursor_action != crate::cursor::CursorAction::Normal {
                self.cancelled_action = Some(self.cursor_action);
            } else if let Some(hit) = &hit {
                if matches!(hit.action, Action::SkillSlot)
                    && let Some((slot, skill)) = self.skill_source(hit.control)
                {
                    self.emit(hit.control, EventKind::SkillCommandToggled { slot, skill });
                } else if matches!(hit.action, Action::ItemSlot) {
                    if let Some(item) = self.hovered_item().filter(|item| item.address().id != 0) {
                        self.emit(hit.control, EventKind::ItemRightClicked(item.address()));
                    }
                } else if matches!(hit.action, Action::Activate) {
                    self.emit(hit.control, EventKind::RightClicked);
                }
            }
            if hit.is_none() && !self.town_bodies.is_empty()
                && !self.pointer_over_window()
                && let Some(point) = self.pointer
                && !contains(self.hud_control_rect(), point)
            {
                // 953E1B 只接受右键释放时命中地图控件的坐标，角色拾取由左键单独处理。
                self.town_destination = Some(point);
            }
        }
        if let Some(cursor) = &mut self.cursor {
            cursor.button(false, down, self.elapsed_ms);
        }
    }
    /// 处理鼠标按下、捕获与释放，只在同一按钮内释放时触发动作。
    pub fn mouse(&mut self, down: bool, font: &mut Font) -> Result<Option<ControlId>> {
        if self.defer_button(true, down) {
            return Ok(None);
        }
        if let Some(cursor) = &mut self.cursor {
            cursor.button(true, down, self.elapsed_ms);
        }
        if down {
            self.cancel_item_drag();
            let hit = self.hit_record();
            self.dismiss_popup = self.popup_press(hit.as_ref());
            self.town_pressed = hit.is_none()
                && self.window_focused
                && self.pointer.is_some_and(|p| !self.scaled_hud_covers(p))
                && self.modal_start == 0
                && (!self.town_bodies.is_empty() || !self.town_npcs.is_empty());
            if self
                .open_combo
                .is_some_and(|i| hit.as_ref().is_none_or(|h| h.control != i || matches!(h.action, Action::Edit)))
            {
                self.open_combo = None;
            }
            let Some(hit) = hit else {
                if self.modal_start == 0 {
                    self.set_focus(None);
                    self.control_window_focus = None;
                }
                self.pressed = None;
                return Ok(None);
            };
            let i = hit.control;
            self.activate_control_window(i, hit.action);
            if matches!(
                hit.action,
                Action::Activate | Action::WindowBody | Action::ItemSlot
            ) && self.pick_item(i)
            {
                self.set_focus(None);
                return Ok(None);
            }
            if matches!(hit.action, Action::SkillSlot) {
                self.set_focus(None);
                if self.cursor_action.command().is_some() {
                    self.pressed = Some((i, 0));
                    return Ok(None);
                }
                self.pressed = self
                    .skill_source(i)
                    .filter(|_| self.window_focused)
                    .map(|_| (i, 0));
                if self.pressed.is_some() {
                    self.audio.play("ICON_PICK");
                }
                return Ok(None);
            }
            if matches!(
                hit.action,
                Action::WindowBody | Action::WindowTitle | Action::ItemSlot
            ) {
                self.set_focus(None);
                self.pressed = None;
                return Ok(None);
            }
            if matches!(hit.action, Action::Disabled) {
                return Ok(None);
            }
            self.set_focus(Some(ControlId(i)));
            self.pressed = Some((i, hit.part));
            match hit.action {
                Action::Edit => {
                    if self.states[i].combo_skin.as_ref().is_some_and(|s| s.clear_on_click)
                        && let Some(editor) = &mut self.states[i].editor
                        && !editor.text.is_empty()
                    {
                        editor.replace("");
                        self.states[i].selection = -1;
                        self.emit(i, EventKind::TextChanged(String::new()));
                    }
                    if let Some(p) = self.pointer {
                        self.caret_at(i, p[0], font, false)?;
                    }
                    self.edit_drag = true;
                }
                Action::Thumb | Action::Track => {
                    let track = self
                        .hits
                        .iter()
                        .find(|h| h.control == i && matches!(h.action, Action::Track))
                        .map(|h| h.rect)
                        .unwrap_or(hit.rect);
                    let thumb = self
                        .hits
                        .iter()
                        .find(|h| h.control == i && matches!(h.action, Action::Thumb))
                        .map(|h| h.rect)
                        .unwrap_or([track[0], track[1], track[2], 0]);
                    let offset = if matches!(hit.action, Action::Thumb) {
                        self.pointer.map_or(0, |p| p[1] - thumb[1])
                    } else {
                        thumb[3] / 2
                    };
                    self.drag = Some((
                        i,
                        [
                            track[0],
                            track[1],
                            track[2],
                            track[3].saturating_sub(thumb[3]),
                        ],
                        offset,
                    ));
                    self.pointer_move(self.pointer, font)?;
                }
                _ => {}
            }
            return Ok(None);
        }
        self.drag = None;
        self.control_window_drag = None;
        self.edit_drag = false;
        // BC9B1C 在左键释放时提交点击编号。弹窗外的按下只关闭弹窗，不得穿透到角色。
        if std::mem::take(&mut self.town_pressed) {
            use crate::town::TownTarget;
            if self.cursor_action == crate::cursor::CursorAction::PlaceStore {
                if self.hit().is_none() && !self.pointer_over_window()
                    && let Some(p) = self.pointer
                    && !contains(self.hud_control_rect(), p) {
                    self.store_position = Some(p);
                }
                return Ok(None);
            }
            self.town_click = match self.town_target() {
                Some(TownTarget::Player(user)) => Some(user.actor).zip(self.pointer),
                Some(TownTarget::Npc(id, _)) => {
                    self.emit(id.index(), EventKind::Clicked);
                    None
                }
                None => None,
            };
        }
        if self.release_item() {
            return Ok(None);
        }
        let Some(pressed) = self.pressed.take() else {
            return Ok(None);
        };
        if let Some(mode) = self.cursor_action.command() && self.skill_slots.contains_key(&pressed.0) {
            if let Some(hit) = self.hit_record() && matches!(hit.action, Action::SkillSlot) {
                self.apply_command_mode(hit.control, mode);
            }
            return Ok(None);
        }
        if let Some((from, _)) = self.skill_source(pressed.0) {
            if let Some(event) = self.skill_drop(pressed.0, from) {
                self.emit(pressed.0, event);
                self.audio.play("ICON_DROP");
            }
            return Ok(None);
        }
        let Some(hit) = self.hit_record().filter(|h| (h.control, h.part) == pressed) else {
            return Ok(None);
        };
        let i = hit.control;
        match hit.action {
            Action::Activate if self.touch_controls && self.touch_bag_action(i) => {}
            Action::Activate => self.activate(ControlId(i))?,
            Action::Check => self.toggle_check(ControlId(i))?,
            Action::Radio(n) => self.choose_item(ControlId(i), n as i32)?,
            Action::ListRow(n) => {
                self.choose_item(ControlId(i), n as i32)?;
                self.open_combo = None;
            }
            Action::Combo => {
                self.audio.activate(ControlId(i));
                self.open_combo = if self.open_combo == Some(i) {
                    None
                } else {
                    Some(i)
                };
                self.ensure_selection_visible(i);
            }
            Action::ScrollUp => {
                self.scroll_arrow(i, -1)?;
            }
            Action::ScrollDown => {
                self.scroll_arrow(i, 1)?;
            }
            _ => {}
        }
        Ok(Some(ControlId(i)))
    }
    /// 仅用户交互改变勾选时发声，初始化和脚本赋值不触发。
    fn toggle_check(&mut self, id: ControlId) -> Result<()> {
        self.set_checked(id, !self.states[id.0].checked)?;
        self.audio.activate(id);
        Ok(())
    }
    /// 单选与列表共用实际选择变化，避免重复点击已选项时重复播放。
    fn choose_item(&mut self, id: ControlId, n: i32) -> Result<()> {
        let previous = self.states[id.0].selection;
        self.set_selection(id, n)?;
        if self.states[id.0].selection != previous {
            self.audio.activate(id);
        }
        Ok(())
    }
    /// 箭头实际推进时播放一次；拖动、滚轮及到达边界不生成箭头点击。
    fn scroll_arrow(&mut self, index: usize, delta: i32) -> Result<()> {
        let old = self.scroll_value(index);
        self.scroll_to(index, old.saturating_add(delta))?;
        if old != self.scroll_value(index) {
            self.audio.play("SCROLL_ARROW");
        }
        Ok(())
    }
    /// 读取滚动最大值，组合框和列表按内容数量减可见行数计算。
    fn scroll_max(&self, index: usize) -> u32 {
        if self.list_config(index).is_some() {
            self.states[index]
                .items
                .len()
                .saturating_sub(self.visible_rows(index)) as u32
        } else {
            self.states[index].range_max.min(i32::MAX as u32)
        }
    }
    /// 取得独立滚动值，不混同选中项序号。
    pub(crate) fn scroll_value(&self, index: usize) -> i32 {
        if self.list_config(index).is_some() {
            self.states[index].scroll as i32
        } else {
            self.states[index].value
        }
    }
    /// 限制并更新独立滚动值，所有输入方式使用同一入口。
    pub(crate) fn scroll_to(&mut self, index: usize, value: i32) -> Result<()> {
        let value = value.max(0).min(self.scroll_max(index) as i32);
        if self.list_config(index).is_some() {
            if self.states[index].scroll != value as usize {
                self.states[index].scroll = value as usize;
                self.emit(index, EventKind::ValueChanged(value));
            }
            Ok(())
        } else {
            self.set_value(ControlId(index), value)
        }
    }
    /// 查询窗口内最上层的可滚内容区。鼠标滚轮和触屏滑动共用模态及可见性条件。
    pub(crate) fn scroll_region_at(&self, pointer: [i32; 2]) -> Option<usize> {
        self.scroll_regions.iter().rev().find_map(|(&index, rect)| {
                let state = &self.states[index];
                (index >= self.modal_start
                    && state.alive
                    && state.IsVisible()
                    && state.IsEnable()
                    && self.window_allows_hover(index, pointer)
                    && contains(
                        [
                            state.GetXPos() + rect[0],
                            state.GetYPos() + rect[1],
                            rect[2],
                            rect[3],
                        ],
                        pointer,
                    ))
                .then_some(index)
            })
    }
    /// 分派鼠标滚轮，正数向上滚动，不改变列表选择。
    pub fn wheel(&mut self, lines: i32) -> Result<()> {
        if let Some(pointer) = self.pointer
            && let Some(index) = self.scroll_region_at(pointer)
        {
            return self.scroll_to(index, self.scroll_value(index).saturating_sub(lines));
        }
        if let Some(i) = self
            .hit_record()
            .map(|h| h.control)
            .or(self.focus.map(|id| id.0))
            && (self.list_config(i).is_some() || matches!(self.specs[i], Parameters::VScroll(_)))
        {
            self.scroll_to(i, self.scroll_value(i).saturating_sub(lines))?;
        }
        Ok(())
    }
    /// 切换 Tab 焦点顺序，自动跳过隐藏、禁用、销毁及非交互控件。
    pub fn tab(&mut self, reverse: bool) {
        let ids: Vec<_> = (0..self.states.len())
            .filter(|i| {
                let s = &self.states[*i];
                *i >= self.modal_start
                    && self
                        .control_window_focus
                        .is_none_or(|window| self.control_window(*i) == Some(window))
                    && s.alive
                    && s.visible
                    && !s.disabled
                    && !matches!(
                        self.specs[*i],
                        Parameters::Image(_)
                            | Parameters::Text(_)
                            | Parameters::Animation { .. }
                            | Parameters::NumberSet(_)
                            | Parameters::Time(_)
                    )
            })
            .collect();
        if ids.is_empty() {
            self.set_focus(None);
            return;
        }
        let current = self
            .focus
            .and_then(|id| ids.iter().position(|i| *i == id.0));
        let index = match current {
            Some(n) if reverse => (n + ids.len() - 1) % ids.len(),
            Some(n) => (n + 1) % ids.len(),
            None if reverse => ids.len() - 1,
            None => 0,
        };
        self.set_focus(Some(ControlId(ids[index])));
    }
    /// 对编辑候选进行像素宽度检查后提交，所有键盘和粘贴共用此路径。
    pub(crate) fn edit_insert(&mut self, index: usize, text: &str, font: &mut Font) -> Result<()> {
        // 密码绘制恒为掩码，不能因为字体缺字而默默丢弃口令中的字符。
        let editor = self.states[index].editor.as_mut().expect("editor exists");
        if !editor.check_input(text, |ch| font.accepts_input(ch)) {
            return Ok(());
        }
        let password = editor.password;
        let filtered: String = text
            .chars()
            .filter(|ch| {
                if password {
                    !ch.is_control()
                } else {
                    editor.newline(*ch) || font.accepts_input(*ch)
                }
            })
            .collect();
        if !text.is_empty() && filtered.is_empty() {
            // 全部无效的提交不能误删选区；结束预编辑后继续接受有效字符。
            let editor = self.states[index].editor.as_mut().expect("editor exists");
            editor.preedit.clear();
            editor.preedit_cursor = None;
            return Ok(());
        }
        let editor = self.states[index].editor.as_ref().expect("editor exists");
        let mut candidate = editor.clone();
        let changed = candidate.insert(&filtered);
        let text = candidate.display();
        if candidate.pixel_limit < 65536 && font.width(&text)? as u32 > candidate.pixel_limit {
            return Ok(());
        }
        self.states[index].editor = Some(candidate);
        if changed {
            self.emit(index, EventKind::TextChanged(text));
        }
        Ok(())
    }
    /// 接收平台或输入法提交的文字，预编辑期间不把中间字符串提交到正文。
    pub fn text_input(&mut self, text: &str, font: &mut Font) -> Result<()> {
        if !text.is_empty()
            && let Some(id) = self.focus
            && let Some(editor) = &self.states[id.0].editor
            && (editor.exact_utf8 || text.chars().any(|c| !c.is_control()))
        {
            self.edit_insert(id.0, text, font)?;
        }
        Ok(())
    }
    /// 过滤无效预编辑字符并映射 UTF-8 字节游标，缺字不进入绘制路径。
    pub fn ime_preedit(&mut self, text: String, cursor: Option<(usize, usize)>, font: &mut Font) {
        if let Some(id) = self.focus
            && let Some(editor) = &mut self.states[id.0].editor
        {
            let cursor =
                cursor.filter(|(a, b)| text.is_char_boundary(*a) && text.is_char_boundary(*b));
            let mut filtered = String::new();
            let mut mapped = cursor.map(|_| (0, 0));
            for (at, ch) in text.char_indices() {
                if font.accepts_input(ch) {
                    filtered.push(ch);
                }
                if let (Some((a, b)), Some((ma, mb))) = (cursor, mapped.as_mut()) {
                    if at + ch.len_utf8() <= a {
                        *ma = filtered.len();
                    }
                    if at + ch.len_utf8() <= b {
                        *mb = filtered.len();
                    }
                }
            }
            editor.preedit(filtered, mapped);
        }
    }
    /// 从选择区复制或剪切文字，调用方负责实际操作系统剪贴板。
    pub fn copy_selection(&mut self, cut: bool) -> Option<String> {
        let id = self.focus?;
        let editor = self.states[id.0].editor.as_mut()?;
        if editor.password {
            return None;
        }
        let selected = editor.selected();
        if cut && editor.insert("") {
            let text = editor.display();
            self.emit(id.0, EventKind::TextChanged(text));
        }
        Some(selected)
    }
    /// 分派编辑键、列表导航和按钮快捷键，保持输入事件与业务通知分离。
    pub fn key(&mut self, name: &str, shift: bool, control: bool) -> Result<()> {
        if name == "Tab" {
            self.tab(shift);
            return Ok(());
        }
        let Some(id) = self.focus else {
            return Ok(());
        };
        let i = id.0;
        if !self.states[i].IsVisible() || !self.states[i].IsEnable() || !self.states[i].alive {
            return Ok(());
        }
        if name == "Escape" {
            self.open_combo = None;
        }
        if matches!(name, "ArrowUp" | "ArrowDown" | "PageUp" | "PageDown")
            && self.list_config(i).is_some()
        {
            let direction = if matches!(name, "ArrowUp" | "PageUp") {
                -1
            } else {
                1
            };
            let step = if name.starts_with("Page") {
                self.visible_rows(i) as i32
            } else {
                1
            };
            let count = self.states[i].items.len() as i32;
            let mut next = self.states[i]
                .selection
                .saturating_add(direction * step)
                .clamp(0, count.saturating_sub(1));
            while next >= 0 && next < count {
                if self.states[i].items[next as usize].enabled {
                    self.choose_item(id, next)?;
                    break;
                }
                next += direction;
            }
            return Ok(());
        }
        if let Some(editor) = &mut self.states[i].editor {
            // 预编辑提交由平台 IME Commit 完成，确认候选字的 Enter 不触发表单提交。
            if name == "Enter" && !editor.preedit.is_empty() {
                return Ok(());
            }
            let key = match name {
                "ArrowLeft" => Key::Left,
                "ArrowRight" => Key::Right,
                "Home" => Key::Home,
                "End" => Key::End,
                "Backspace" => Key::Backspace,
                "Delete" => Key::Delete,
                "SelectAll" => Key::SelectAll,
                "Enter" => Key::Enter,
                "Escape" => Key::Escape,
                _ => return Ok(()),
            };
            let submit = name == "Enter" && editor.multiline.is_none();
            let changed = editor.key(key, shift, control);
            let text = editor.display();
            if changed {
                self.emit(i, EventKind::TextChanged(text.clone()));
            }
            if submit {
                self.open_combo = None;
                self.emit(i, EventKind::Submitted(text));
            }
            return Ok(());
        }
        match name {
            "Enter" | "Space" => match &self.specs[i] {
                Parameters::Button(_)
                | Parameters::BasicButton { .. }
                | Parameters::TextButton { .. } => self.activate(id)?,
                Parameters::CheckBox { .. } | Parameters::BasicCheckBox { .. } => {
                    self.toggle_check(id)?
                }
                Parameters::BasicComboBox(_) => {
                    self.audio.activate(id);
                    self.open_combo = if self.open_combo == Some(i) {
                        None
                    } else {
                        Some(i)
                    }
                }
                _ => {}
            },
            "ArrowUp" | "ArrowDown" if matches!(self.specs[i], Parameters::VScroll(_)) => {
                self.scroll_arrow(i, if name == "ArrowUp" { -1 } else { 1 })?;
            }
            "ArrowLeft" | "ArrowRight"
                if matches!(self.specs[i], Parameters::RadioButton { .. }) =>
            {
                if let Parameters::RadioButton { options, .. } = &self.specs[i]
                    && !options.is_empty()
                {
                    let n = (self.states[i].selection + if name == "ArrowLeft" { -1 } else { 1 })
                        .rem_euclid(options.len() as i32);
                    self.choose_item(id, n)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}
