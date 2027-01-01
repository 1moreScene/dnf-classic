//! 公共 CNWindow 容器：子控件所有权、窗口本体命中、标题拖动和输入捕获生命周期。
use crate::{
    input::contains,
    scene::{Action, ControlId, EventKind, Scene, UiEvent},
};
use anyhow::{Result, ensure};
use serde::Serialize;

/// 管理器 +68h 的 CNRDPopupMenu 单独持有命令目标，不占用常驻侧槽或弹窗池。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CNRDPopupMenu {
    Npc(u32),
    Player(u16),
    /// 社区每次选中角色时登记新一代菜单，黑名单记录不含角色号。
    Community(u64),
    Auction(u64),
}

#[derive(Clone, Debug, Serialize)]
pub struct ControlWindow {
    pub first: usize,
    pub end: usize,
    pub generation: u64,
    /// 固定面板不向窗口管理器申请键盘焦点，按钮仍可跨帧保持按下。
    #[serde(skip)]
    fixed_panel: bool,
    #[serde(skip)]
    popup_menu: Option<CNRDPopupMenu>,
    pub rect: [i32; 4],
    pub title_rect: [i32; 4],
    /// 只随悬停显示的边框和标题，后续任务行保持可见。
    #[serde(skip)]
    pub(crate) hover_frame_end: Option<usize>,
}

impl Scene {
    /// 常驻面板可以与状态提示共存，弹出窗口存在时不自动打开新的提示。
    pub(crate) fn has_floating_window(&self) -> bool {
        self.control_windows.iter().any(|window| !window.fixed_panel)
    }


    /// 将连续注册的控件收归同一窗口；本体范围和标题拖动范围来自调用方原窗口几何。
    pub fn register_window(
        &mut self,
        first: ControlId,
        generation: u64,
        rect: [i32; 4],
        title_rect: [i32; 4],
        focused: bool,
    ) -> Result<()> {
        self.state(first)?;
        ensure!(
            rect[2] >= 0 && rect[3] >= 0 && title_rect[2] >= 0 && title_rect[3] >= 0,
            "negative window extent"
        );
        ensure!(
            self.control_windows
                .last()
                .is_none_or(|window| window.end <= first.0),
            "overlapping window control ownership"
        );
        let index = self.control_windows.len();
        self.control_windows.push(ControlWindow {
            first: first.0,
            end: self.states.len(),
            generation,
            fixed_panel: false,
            popup_menu: None,
            rect,
            title_rect,
            hover_frame_end: None,
        });
        if focused {
            self.control_window_focus = Some(index);
        }
        Ok(())
    }

    /// A70DC1 将命令按钮挂到同一父控件。重建时仅同一类目标可续接按下状态。
    pub(crate) fn register_popup_menu(
        &mut self,
        target: CNRDPopupMenu,
        rect: [i32; 4],
    ) -> Result<()> {
        let generation = match target {
            CNRDPopupMenu::Npc(id) => u64::from(id),
            CNRDPopupMenu::Player(id) => u64::from(id),
            CNRDPopupMenu::Community(generation) => generation,
            CNRDPopupMenu::Auction(id) => id,
        };
        let index = self.control_windows.len();
        self.register_window(self.id(self.modal_start)?, generation, rect, [0; 4], true)?;
        self.control_windows[index].popup_menu = Some(target);
        Ok(())
    }

    /// A6F28B 按本菜单的实际按钮编号消费释放。更上层的确认框或同代的其他窗口都不能代发。
    pub(crate) fn popup_menu_command<'a>(
        &self,
        target: CNRDPopupMenu,
        events: &'a [UiEvent],
    ) -> Option<&'a str> {
        let menu = self.control_windows.iter().rev().find(|w| {
            w.first == self.modal_start && w.popup_menu == Some(target)
        })?;
        events.iter().find_map(|event| {
            let index = event.control.index();
            if !matches!(event.kind, EventKind::Clicked)
                || event.window_generation != Some(menu.generation)
                || !(menu.first..menu.end).contains(&index)
                || self.document.controls[index].name != event.name
            {
                return None;
            }
            let state = &self.states[index];
            (state.alive && state.IsVisible() && state.IsEnable()).then_some(event.name.as_str())
        })
    }
    /// 由地图绘制的常驻面板保留本体命中与子按钮，不参与弹窗焦点和标题拖动。
    pub(crate) fn register_fixed_panel(
        &mut self,
        first: ControlId,
        generation: u64,
        rect: [i32; 4],
    ) -> Result<()> {
        let index = self.control_windows.len();
        self.register_window(first, generation, rect, [0; 4], false)?;
        self.control_windows[index].fixed_panel = true;
        Ok(())
    }

    /// A21350、A214B0 在样式 0 和 6 间切换。窗口拖动期间即使指针短暂离开仍显示标题。
    pub(crate) fn update_hover_frames(&mut self) {
        for (index, window) in self.control_windows.iter().enumerate() {
            let Some(end) = window.hover_frame_end else { continue };
            let visible = self.window_focused && window.first >= self.modal_start
                && (self.control_window_drag.is_some_and(|(w, _)| w == index)
                    || self.pressed.is_some_and(|(control, _)| (window.first..window.end).contains(&control))
                    || self.pointer.is_some_and(|p| {
                        (contains(window.rect, p) || contains(window.title_rect, p))
                            && self.window_allows_hover(window.first, p)
                    }));
            for state in &mut self.states[window.first..end] {
                state.visible = visible;
            }
        }
    }

    /// 按子控件所有权查找窗口，不依赖业务控件命名或坐标重叠推断。
    pub(crate) fn control_window(&self, control: usize) -> Option<usize> {
        self.control_windows
            .iter()
            .position(|window| (window.first..window.end).contains(&control))
    }
    /// 窗口本体先登记，后绘制的标题和子控件拥有更高命中优先级。
    pub(crate) fn add_window_hits(&mut self, index: usize) {
        if !self.states[index].alive || !self.states[index].IsVisible() {
            return;
        }
        if let Some(window) = self
            .control_windows
            .iter()
            .find(|window| window.first == index)
            .cloned()
        {
            self.add_hit(index, usize::MAX, window.rect, Action::WindowBody);
            if crate::global::window::IsDraggablePopupWindow(&window) {
                self.add_hit(
                    index,
                    usize::MAX - 1,
                    window.title_rect,
                    Action::WindowTitle,
                );
            }
        }
    }
    /// 同一个父容器的本体或子控件被按下时，清理旧窗口编辑状态并通知业务焦点管理器。
    pub(crate) fn activate_control_window(&mut self, control: usize, action: Action) {
        let target = self.control_window(control);
        if self.control_window_focus != target {
            self.control_window_drag = None;
            self.set_focus(None);
            self.pressed = None;
            self.drag = None;
            self.edit_drag = false;
            self.open_combo = None;
            self.control_window_focus = target;
        }
        if let Some(index) = target {
            let window = &self.control_windows[index];
            let first = window.first;
            if matches!(action, Action::WindowTitle)
                && let Some(pointer) = self.pointer
            {
                self.control_window_drag = Some((
                    index,
                    [crate::global::window::GetMouseXPos(pointer) - window.rect[0], crate::global::window::GetMouseYPos(pointer) - window.rect[1]],
                ));
            }
            self.emit(
                first,
                EventKind::WindowActivated {
                    raise: matches!(action, Action::WindowBody),
                },
            );
        }
    }
    /// 标题捕获移动公共父窗口及全部子控件，鼠标离开标题后仍持续更新。
    pub(crate) fn move_control_window(&mut self, pointer: [i32; 2]) -> Result<()> {
        let Some((index, offset)) = self.control_window_drag else {
            return Ok(());
        };
        let window = &mut self.control_windows[index];
        let next = [crate::global::window::GetMouseXPos(pointer) - offset[0], crate::global::window::GetMouseYPos(pointer) - offset[1]];
        let delta = [next[0] - window.rect[0], next[1] - window.rect[1]];
        for state in &mut self.states[window.first..window.end] {
            state.position[0] += delta[0];
            state.position[1] += delta[1];
        }
        for (_, rect) in self.activation_rects.range_mut(window.first..window.end) {
            rect[0] += delta[0];
            rect[1] += delta[1];
        }
        window.rect[0] = next[0];
        window.rect[1] = next[1];
        window.title_rect[0] += delta[0];
        window.title_rect[1] += delta[1];
        for hit in &mut self.hits {
            if (window.first..window.end).contains(&hit.control) {
                hit.rect[0] += delta[0];
                hit.rect[1] += delta[1];
            }
        }
        let first = window.first;
        self.emit(first, EventKind::WindowMoved(next));
        Ok(())
    }
    /// 返回窗口本体是否遮挡当前鼠标；调用方用此门阻止城镇或下层内容接受同一次按键。
    pub fn pointer_over_window(&self) -> bool {
        self.pointer.is_some_and(|pointer| {
            self.control_windows.iter().any(|window| {
                contains(window.rect, pointer) || contains(window.title_rect, pointer)
            })
        })
    }
    /// 上层窗口本体遮挡下层按钮的悬停态；视觉状态与实际命中使用同一窗口所有权。
    pub(crate) fn window_allows_hover(&self, control: usize, pointer: [i32; 2]) -> bool {
        self.control_windows
            .iter()
            .rposition(|window| {
                window.end > self.modal_start
                    && (contains(window.rect, pointer) || contains(window.title_rect, pointer))
            })
            .is_none_or(|top| self.control_window(control) == Some(top))
    }
    /// 只续接同地图同代固定面板的同一按钮。弹窗、禁用、身份或按钮用途变动时取消旧按压。
    fn fixed_panel_button(&self, previous: &Self, id: usize) -> Option<usize> {
        use dnf_pvf::ui::Parameters::{Button, TextButton};
        let old = &previous.control_windows[previous.control_window(id)?];
        if !old.fixed_panel
            || previous.path != self.path
            || !previous.window_focused
            || !self.window_focused
            || previous.modal_start != 0
            || self.modal_start != 0
        {
            return None;
        }
        let panel = self.control_windows.iter().find(|w| {
            w.fixed_panel
                && w.generation == old.generation
                && self.document.controls[w.first].name == previous.document.controls[old.first].name
        })?;
        (panel.first..panel.end).find(|&i| {
            let state = &self.states[i];
            // 文本按钮与普通按钮共用四态帧，切换词条或运行时文字时必须取消旧按压。
            let (before, now) = match (&previous.specs[id], &self.specs[i]) {
                (Button(before), Button(now)) => (before, now),
                (
                    TextButton {
                        button: before,
                        string_id: old_id,
                    },
                    TextButton {
                        button: now,
                        string_id: new_id,
                    },
                ) if old_id == new_id && previous.states[id].text == state.text => (before, now),
                _ => return false,
            };
            state.alive
                && state.IsVisible()
                && state.IsEnable()
                && self.document.controls[i].name == previous.document.controls[id].name
                && now.path == before.path
                && now.frames == before.frames
        })
    }

    /// 地图重建后按窗口代际和控件名称续接输入；已关闭或重新打开的窗口不继承旧捕获。
    pub fn inherit_window_input(&mut self, previous: &Self) {
        self.inherit_pointer_input(previous);
        // 重建期间可能由快捷键把焦点交给别的窗口。仅同一代且持续持有焦点的窗口可以接续捕获。
        let owner = previous
            .control_window_focus
            .zip(self.control_window_focus)
            .filter(|&(from, to)| {
                let old = &previous.control_windows[from];
                let new = &self.control_windows[to];
                new.first >= self.modal_start
                    && old.first >= previous.modal_start
                    && new.generation == old.generation
                    && new.popup_menu == old.popup_menu
                    && self.document.controls[new.first].name
                        == previous.document.controls[old.first].name
            });
        // 只查找实际被按住、拖动或编辑的控件，避免每次属性刷新都双重遍历所有窗口控件。
        let hud = |id: usize| {
            // 地图 HUD 的文字、按钮与滚动条没有父窗口。仅同地图、同名同类且未被模态遮挡时续接。
            if previous.control_window(id).is_none()
                && previous.path == self.path
                && id >= previous.modal_start
                && (previous.activation_rects.contains_key(&id)
                    || previous.scroll_regions.contains_key(&id)
                    || matches!(
                        previous.specs[id],
                        dnf_pvf::ui::Parameters::Button(_)
                            | dnf_pvf::ui::Parameters::TextButton { .. }
                            | dnf_pvf::ui::Parameters::BasicButton { .. }
                            | dnf_pvf::ui::Parameters::BasicComboBox(_)
                            | dnf_pvf::ui::Parameters::EditBox(_)
                    ))
            {
                return (self.modal_start..self.states.len()).find(|&index| {
                    self.document.controls[index].name == previous.document.controls[id].name
                        && self.control_window(index).is_none()
                        && self.activation_rects.contains_key(&index)
                            == previous.activation_rects.contains_key(&id)
                        && self.scroll_regions.contains_key(&index)
                            == previous.scroll_regions.contains_key(&id)
                        && std::mem::discriminant(&self.specs[index])
                            == std::mem::discriminant(&previous.specs[id])
                        && self.states[index].alive
                        && self.states[index].IsVisible()
                        && self.states[index].IsEnable()
                });
            }
            None
        };
        let remap = |id: usize| {
            let (from, to) = owner?;
            let old = &previous.control_windows[from];
            let new = &self.control_windows[to];
            if !(old.first..old.end).contains(&id) {
                return None;
            }
            (new.first..new.end).find(|&index| {
                self.document.controls[index].name == previous.document.controls[id].name
                    && self.states[index].alive
                    && self.states[index].IsVisible()
                    && self.states[index].IsEnable()
            })
        };
        let capture = |id| {
            remap(id)
                .or_else(|| hud(id))
                .or_else(|| self.item_drag_owner(previous, id))
        };
        let pressed = previous.pressed.and_then(|(id, part)| {
            let button = capture(id).or_else(|| self.fixed_panel_button(previous, id))?;
            Some((button, part))
        });
        // 独立 HUD 编辑框在同一张地图重建时也要保留输入法候选、选区和光标。
        let inherited_focus = previous
            .focus
            .and_then(|id| {
                remap(id.0).or_else(|| {
                    previous.states[id.0]
                        .editor
                        .as_ref()
                        .and_then(|_| hud(id.0))
                })
            })
            .map(ControlId);
        let open_combo = previous
            .open_combo
            .and_then(|id| remap(id).or_else(|| hud(id)));
        self.drag = previous
            .drag
            .and_then(|(id, rect, offset)| Some((capture(id)?, rect, offset)));
        self.pressed = pressed;
        self.open_combo = open_combo;
        // 同代窗口在按下时会重建。下拉框必须连同首个可见项一起恢复，释放时才会命中同一行。
        if let (Some(old), Some(new)) = (previous.open_combo, open_combo)
            && self.list_config(new).is_some()
            && self.states[new].items.iter().map(|item| item.value)
                .eq(previous.states[old].items.iter().map(|item| item.value))
        {
            self.states[new].scroll = previous.states[old].scroll.min(
                self.states[new].items.len().saturating_sub(self.visible_rows(new)),
            );
        }
        self.control_window_drag = previous.control_window_drag.and_then(|(group, offset)| {
            let (from, to) = owner?;
            (group == from).then_some((to, offset))
        });
        self.inherit_skill_drag(previous);
        self.inherit_item_drag(previous);
        if self.focus.is_none() {
            self.focus = inherited_focus;
        }
        if let Some(id) = inherited_focus
            && let Some(old) = previous.focus
            && self.focus == inherited_focus
        {
            self.states[id.0].editor = previous.states[old.0].editor.clone();
        }
        self.edit_drag =
            previous.edit_drag && inherited_focus.is_some() && self.focus == inherited_focus;
    }
}
