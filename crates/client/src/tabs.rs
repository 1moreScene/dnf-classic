//! 原生 CNTab / CNTabGroup 封装；不为它们伪造 PVF 工厂不存在的标签。
use crate::global::window::SetVisibleControl;
use crate::scene::{ControlId, EventKind, Scene};
use anyhow::{Result, ensure};
use dnf_pvf::ui::Parameters;
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct TabGroupId(pub(crate) usize);
impl TabGroupId {
    /// 返回本场景内不复用的分组序号。
    pub fn index(self) -> usize {
        self.0
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Tab {
    pub button: ControlId,
    pub controls: Vec<ControlId>,
}
#[derive(Clone, Debug, Serialize)]
pub struct TabGroup {
    pub alive: bool,
    pub visible: bool,
    pub selection: usize,
    pub tabs: Vec<Tab>,
    pub(crate) saved_visibility: Vec<Vec<bool>>,
}

impl Scene {
    /// 组合现有按钮和页面控件；首项选中，页面原本隐藏的控件在切回时仍隐藏。
    pub fn add_tab_group(&mut self, tabs: Vec<Tab>) -> Result<TabGroupId> {
        ensure!(
            !tabs.is_empty() && tabs.len() <= 256,
            "tab group requires 1..256 tabs"
        );
        let mut members = BTreeSet::new();
        let mut saved_visibility = Vec::new();
        for tab in &tabs {
            self.id(tab.button.index())?;
            ensure!(
                matches!(
                    self.parameters(tab.button)?,
                    Parameters::Button(_)
                        | Parameters::BasicButton { .. }
                        | Parameters::TextButton { .. }
                ),
                "tab header must be a button"
            );
            ensure!(members.insert(tab.button.index()), "duplicate tab member");
            let mut saved = Vec::new();
            for &control in &tab.controls {
                saved.push(self.state(control)?.visible);
                ensure!(members.insert(control.index()), "duplicate tab member");
            }
            saved_visibility.push(saved);
        }
        for group in self.tab_groups.iter().filter(|g| g.alive) {
            for tab in &group.tabs {
                ensure!(
                    !members.contains(&tab.button.index())
                        && !tab.controls.iter().any(|id| members.contains(&id.index())),
                    "control already belongs to a tab group"
                );
            }
        }
        let id = TabGroupId(self.tab_groups.len());
        self.tab_groups.push(TabGroup {
            alive: true,
            visible: true,
            selection: 0,
            tabs,
            saved_visibility,
        });
        self.apply_tab_group(id);
        Ok(id)
    }
    /// 验证分组句柄，销毁后不能再次用于切换或移动。
    pub fn tab_group_id(&self, index: usize) -> Result<TabGroupId> {
        ensure!(
            self.tab_groups.get(index).is_some_and(|g| g.alive),
            "tab group is destroyed or out of range"
        );
        Ok(TabGroupId(index))
    }
    /// 读取原生分组的页签、选择和可见状态。
    pub fn tab_group(&self, id: TabGroupId) -> Result<&TabGroup> {
        self.tab_group_id(id.0)?;
        Ok(&self.tab_groups[id.0])
    }
    /// 切换页面并恢复各控件隐藏前的可见标志；不把所有页面控件无条件显示。
    pub fn select_tab(&mut self, id: TabGroupId, selection: usize) -> Result<()> {
        self.tab_group_id(id.0)?;
        ensure!(
            selection < self.tab_groups[id.0].tabs.len(),
            "tab selection out of range"
        );
        let button = self.tab_groups[id.0].tabs[selection].button;
        self.id(button.index())?;
        if self.tab_groups[id.0].selection != selection {
            self.tab_groups[id.0].selection = selection;
            self.apply_tab_group(id);
            self.emit(button.index(), EventKind::Selection(selection as i32));
        }
        Ok(())
    }
    /// 控制整个分组，隐藏时立即取消页面及页签上的焦点和捕获。
    pub fn set_tab_group_visible(&mut self, id: TabGroupId, value: bool) -> Result<()> {
        self.tab_group_id(id.0)?;
        self.tab_groups[id.0].visible = value;
        self.apply_tab_group(id);
        Ok(())
    }
    /// 按首个页签的位置移动整个分组，所有页签和页面控件保持相对位置。
    pub fn move_tab_group(&mut self, id: TabGroupId, position: [i32; 2]) -> Result<()> {
        let group = self.tab_group(id)?.clone();
        let origin = self.state(group.tabs[0].button)?.position;
        for tab in group.tabs {
            for control in std::iter::once(tab.button).chain(tab.controls) {
                if self.id(control.index()).is_ok() {
                    let previous = self.states[control.index()].position;
                    self.set_position(
                        control,
                        [
                            (i64::from(previous[0]) + i64::from(position[0]) - i64::from(origin[0]))
                                .clamp(i64::from(i32::MIN), i64::from(i32::MAX))
                                as i32,
                            (i64::from(previous[1]) + i64::from(position[1]) - i64::from(origin[1]))
                                .clamp(i64::from(i32::MIN), i64::from(i32::MAX))
                                as i32,
                        ],
                    )?;
                }
            }
        }
        Ok(())
    }
    /// 释放分组及其页签按钮；页面控件由场景持有，恢复调用方设置的可见性。
    pub fn destroy_tab_group(&mut self, id: TabGroupId) -> Result<()> {
        let group = self.tab_group(id)?.clone();
        self.tab_groups[id.0].alive = false;
        for (page, tab) in group.tabs.iter().enumerate() {
            for (at, control) in tab.controls.iter().enumerate() {
                if self.id(control.index()).is_ok() {
                    SetVisibleControl(self, *control, group.saved_visibility[page][at])?;
                }
            }
            if self.id(tab.button.index()).is_ok() {
                self.destroy(tab.button)?;
            }
        }
        Ok(())
    }
    /// 把页签选择映射到公共按钮状态和页面可见性，销毁成员不会留下可点击区域。
    fn apply_tab_group(&mut self, id: TabGroupId) {
        let group = self.tab_groups[id.0].clone();
        for (page, tab) in group.tabs.iter().enumerate() {
            if self.states[tab.button.index()].alive {
                self.states[tab.button.index()].tab_selected = Some(page == group.selection);
                self.states[tab.button.index()].visible = group.visible;
                if !group.visible {
                    self.cancel_control_input(tab.button.index());
                }
            }
            for (at, control) in tab.controls.iter().enumerate() {
                let visible =
                    group.visible && page == group.selection && group.saved_visibility[page][at];
                self.states[control.index()].visible = visible;
                if !visible {
                    self.cancel_control_input(control.index());
                }
            }
        }
    }
    /// 对隐藏页面的显式可见设置只更新保存值，避免内容穿透到当前页面。
    pub(crate) fn set_tab_member_visible(&mut self, control: ControlId, value: bool) -> bool {
        for i in 0..self.tab_groups.len() {
            if !self.tab_groups[i].alive {
                continue;
            }
            for page in 0..self.tab_groups[i].tabs.len() {
                if let Some(at) = self.tab_groups[i].tabs[page]
                    .controls
                    .iter()
                    .position(|id| *id == control)
                {
                    self.tab_groups[i].saved_visibility[page][at] = value;
                    self.apply_tab_group(TabGroupId(i));
                    return true;
                }
            }
        }
        false
    }
    /// 鼠标释放和键盘确认共用页签切换，其他按钮继续发出原点击通知。
    pub(crate) fn activate(&mut self, control: ControlId) -> Result<()> {
        self.id(control.index())?;
        let found = self.tab_groups.iter().enumerate().find_map(|(i, group)| {
            group
                .alive
                .then(|| {
                    group
                        .tabs
                        .iter()
                        .position(|tab| tab.button == control)
                        .map(|page| (TabGroupId(i), page))
                })
                .flatten()
        });
        if let Some((group, page)) = found {
            let changed = self.tab_group(group)?.selection != page;
            self.select_tab(group, page)?;
            if changed {
                self.audio.play("TAB_SELECT");
            }
        } else {
            self.audio.activate(control);
        }
        self.emit(control.index(), EventKind::Clicked);
        Ok(())
    }
}
