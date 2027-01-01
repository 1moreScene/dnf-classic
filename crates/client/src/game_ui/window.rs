//! IRDWindow / IRDPopupWindow 的共享实例所有权、活动顺序和延迟关闭池。
use crate::global::window::IsIgnoreWindowFocusOnOpen;
use super::{POPUP_TYPES, catalog::RESIDENT_SIDES};
use crate::{
    assets::Assets,
    font::Font,
    layout,
    scene::{ControlId, Scene},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::ui::{Control, Parameters, TextStyle, parameters::Button};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum WindowKind {
    Resident(u8),
    Popup(u16),
    /// 项目自助领取窗独立管理，不占用原客户端弹窗编号。
    ItemClaim,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct WindowHandle {
    pub slot: usize,
    pub generation: u64,
}
#[derive(Clone, Debug, Serialize)]
pub struct IRDWindow {
    pub handle: WindowHandle,
    pub kind: WindowKind,
    pub position: [i32; 2],
    pub visible: bool,
}
#[derive(Clone, Debug, Serialize)]
pub struct IRDPopupWindow {
    pub window: IRDWindow,
    pub type_id: u16,
}

pub struct WindowFrame {
    pub(super) first: ControlId,
    position: [i32; 2],
    pub(super) size: [i32; 2],
}

/// 原通用窗口构造所需的样式输入，实例位置与焦点仍由 IRDWindow 管理。
pub struct FrameStyle<'a> {
    pub name: &'a str,
    pub cells: [i32; 2],
    pub accessory: i32,
    pub title: &'a str,
}
impl WindowFrame {
    /// 业务子控件构造完毕后归入同一 CNWindow，标题拖动区域沿用原三十六像素画布。
    pub fn finish(self, scene: &mut Scene, generation: u64, focused: bool) -> Result<()> {
        let [x, y] = self.position;
        let [width, height] = self.size;
        scene.register_window(
            self.first,
            generation,
            [x, y, width, height],
            [x - 14, y - 21, width, 36],
            focused,
        )
    }
}

/// 98EC70/98FEC0 类型五共用的主体、标题条和标题附件；尺寸按原十二乘十三单元计算。
pub fn frame(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    window: &IRDWindow,
    style: FrameStyle<'_>,
    focused: bool,
) -> Result<WindowFrame> {
    frame_with_decoration(scene, assets, font, window, style, focused, None)
}

/// A26C90 在标题文字下叠加按档位选择的标题条。
pub(super) fn frame_with_decoration(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    window: &IRDWindow,
    style: FrameStyle<'_>,
    focused: bool,
    decoration: Option<(&str, i32)>,
) -> Result<WindowFrame> {
    frame_at(
        scene,
        assets,
        font,
        window.position,
        matches!(window.kind, WindowKind::Resident(_)),
        style,
        focused,
        decoration,
    )
}

/// 绑定到 NPC 的成对窗口沿用常驻窗标题、焦点和关闭按钮。
pub(super) fn frame_at(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    position: [i32; 2],
    resident: bool,
    style: FrameStyle<'_>,
    focused: bool,
    decoration: Option<(&str, i32)>,
) -> Result<WindowFrame> {
    let FrameStyle {
        name,
        cells,
        accessory,
        title,
    } = style;

    let first = ControlId(scene.document().controls.len());
    let [x, y] = position;
    let [columns, rows] = cells;
    ensure!(columns >= 12 && rows > 0, "invalid native window cells");
    let width = columns * 12;
    let height = rows * 13;
    layout::panel(
        scene,
        assets,
        &format!("{name}:body"),
        [x - 11, y - 11, width + 22, height + 22],
        layout::COMMON,
        0,
    )?;
    for (suffix, base, effect) in [("title", 9, false), ("focus", 109, true)] {
        if effect && (!focused || decoration.is_some()) {
            continue;
        }
        let add = if effect {
            layout::additive_image
        } else {
            layout::image
        };
        add(
            scene,
            assets,
            &format!("{name}:{suffix}:left"),
            layout::COMMON,
            base,
            [x - 14, y - 21],
        )?;
        let mut pen = x - 14 + assets.sprite(layout::COMMON, 9)?.canvas[0];
        for column in 0..columns - 12 {
            add(
                scene,
                assets,
                &format!("{name}:{suffix}:middle:{column}"),
                layout::COMMON,
                if effect { 114 } else { 10 },
                [pen, y - 21],
            )?;
            pen += 12;
        }
        add(
            scene,
            assets,
            &format!("{name}:{suffix}:right"),
            layout::COMMON,
            if effect { 115 } else { 11 },
            [pen, y - 21],
        )?;
    }
    layout::image(
        scene,
        assets,
        &format!("{name}:accessory:back"),
        layout::COMMON,
        48,
        [x - 19, y - 23],
    )?;
    layout::image(
        scene,
        assets,
        &format!("{name}:accessory:icon"),
        "interface/newwindowui/titleaccessory.img",
        accessory,
        [x - 19, y - 23],
    )?;
    if let Some((path, index)) = decoration {
        layout::image(
            scene,
            assets,
            &format!("{name}:decoration"),
            path,
            index,
            [x - 19, y - 23],
        )?;
    }
    layout::styled_text(
        scene,
        assets,
        font,
        &format!("{name}:title"),
        title,
        [x, y - 7],
        TextStyle {
            string_id: 0,
            width: u16::try_from(width)?,
            alignment: 1,
            bold: false,
            outline: false,
            line_limit: 1,
            rgba: [255; 4],
        },
    )?;
    let close = if resident {
        [x + width - 12, y - 5]
    } else {
        [x + width - 10, y - 6]
    };
    scene.add_control(
        Control::new(
            format!("{name}:close"),
            close,
            Parameters::Button(Button {
                path: layout::COMMON.into(),
                frames: [42, 43, 44, 45],
            }),
        )?,
        assets,
    )?;
    Ok(WindowFrame {
        first,
        position,
        size: [width, height],
    })
}

/// 透明命中面只负责鼠标状态，保留底图并在文字下方相加绘制悬停光。
pub(super) fn hover_hit(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    key: &str,
    rect: [i32; 4],
    path: &str,
    frame: i32,
) -> Result<ControlId> {
    use dnf_pvf::ui::parameters::{Image, SpriteRef};
    let id = layout::text(scene, assets, font, key, "", rect, [255; 4])?;
    scene.activation_rects.insert(id.index(), rect);
    scene.activation_hover.insert(
        id.index(),
        Image {
            sprite: SpriteRef {
                path: path.into(),
                frame,
            },
            effect: 2,
        },
    );
    Ok(id)
}

/// AD3530、AD3550 共用 216×21 的行，三像素间隙不参与点击。
pub(super) fn list_row(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    key: &str,
    [x, y]: [i32; 2],
    i: usize,
) -> Result<[i32; 2]> {
    let top = y + 24 * i32::try_from(i)?;
    layout::image(
        scene,
        assets,
        &format!("{key}:base"),
        layout::COMMON,
        46,
        [x, top],
    )?;
    hover_hit(
        scene,
        assets,
        font,
        key,
        [x, top, 216, 21],
        layout::COMMON,
        47,
    )?;
    Ok([x, top])
}

/// 98B2C3..98B326 两个短按钮在底边分列中线两侧，相隔一个像素。
pub(super) fn bottom_pair(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    [x, y, width, height]: [i32; 4],
    buttons: [(&str, i32); 2],
) -> Result<()> {
    let [bw, bh] = assets.sprite(layout::COMMON, 12)?.canvas;
    let middle = x + width / 2;
    let top = y + height - bh;
    for ((key, label), left) in buttons.into_iter().zip([middle - bw - 1, middle]) {
        layout::numbered_button(scene, assets, font, key, label, [left, top], 12)?;
    }
    Ok(())
}

/// 990FC0 按可见按钮数计算首个按钮的位置，后续控件以 56 像素为步长。
pub(super) fn popup_buttons(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    [x, y, w, h]: [i32; 4],
    buttons: &[(&str, i32)],
) -> Result<()> {
    let left = x + (w - 57 * i32::try_from(buttons.len())? + 1) / 2;
    for (index, &(key, label)) in buttons.iter().enumerate() {
        layout::numbered_button(
            scene,
            assets,
            font,
            key,
            label,
            [left + 56 * index as i32, y + h - 23],
            12,
        )?;
    }
    Ok(())
}

/// 与公共询问框共用换行、标题和坐标，保留各业务自己的确认键。
pub(super) fn question(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    message: &str,
    prefix: &str,
    buttons: &[(&str, i32)],
) -> Result<()> {
    let rect = question_frame(scene, assets, font, message, prefix, 4)?;
    popup_buttons(scene, assets, font, rect, buttons)?;
    scene.register_window(scene.id(scene.modal_start)?, 0, rect, [0; 4], true)
}

/// 购买确认 9AFF47 额外保留一行，沿用相同的标题栏、文字换行和居中方式。
pub(super) fn question_frame(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    message: &str,
    prefix: &str,
    rows: i32,
) -> Result<[i32; 4]> {
    scene.begin_modal();
    let title = assets.strings.getStr(21080)?.to_owned();
    let lines = layout::lines(font, message, 144)?;
    let rect = crate::dialog::frame(
        scene,
        assets,
        font,
        &title,
        [14, i32::try_from(lines.len())? + rows],
        &format!("{prefix}:close"),
    )?;
    let [x, y, _, _] = rect;
    for (i, line) in lines.iter().enumerate() {
        layout::text(
            scene,
            assets,
            font,
            &format!("{prefix}:line:{i}"),
            line,
            [x + 10, y + 18 + i as i32 * 13, 144, 13],
            [255; 4],
        )?;
    }
    Ok(rect)
}

/// 只替换来源标题模板中的一个字符串参数；未知格式明确失败，不改写官方词条。
pub fn title(assets: &Assets, id: i32, key: &str) -> Result<String> {
    let source = assets
        .strings
        .get(&id)
        .context("window title string missing")?;
    ensure!(
        source.matches("%s").count() == 1,
        "unsupported window title format"
    );
    Ok(source.replacen("%s", key, 1))
}

/// 原父容器顺序：+F8 位于常驻容器 +6C 之前，+FC、+100 分别在其后。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum WindowLayer {
    Popup0,
    Resident,
    Popup1,
    Popup2,
}
impl WindowKind {
    /// 95127B 的两个边界属于工厂分组，不把焦点优先级当作全局绘制层级。
    pub fn layer(self) -> WindowLayer {
        match self {
            Self::Resident(_) => WindowLayer::Resident,
            Self::Popup(0..=16) => WindowLayer::Popup0,
            Self::Popup(17..=27) => WindowLayer::Popup1,
            Self::Popup(_) | Self::ItemClaim => WindowLayer::Popup2,
        }
    }
    /// 9512A6 排除三种说明弹窗的自动焦点；显示说明不能取消正在编辑的业务窗口焦点。
    pub fn takes_focus_on_open(self) -> bool {
        !matches!(self, Self::Popup(33 | 42 | 119))
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct CNRDInterfaceManager {
    instances: Vec<IRDWindow>,
    layers: BTreeMap<WindowLayer, Vec<WindowHandle>>,
    resident_sides: [Option<WindowHandle>; 2],
    #[serde(serialize_with = "serialize_pool")]
    pool: BTreeMap<WindowKind, Vec<usize>>,
    pending_close: Vec<WindowHandle>,
    focus: Option<WindowHandle>,
    waiting: bool,
    gameplay_focus_kept: bool,
}
/// JSON 使用原窗口类型与槽数组的成对记录，不把带编号的枚举强制改写成字符串键。
fn serialize_pool<S: serde::Serializer>(
    pool: &BTreeMap<WindowKind, Vec<usize>>,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    pool.iter().collect::<Vec<_>>().serialize(serializer)
}
#[allow(non_snake_case)]
impl CNRDInterfaceManager {
    /// 访问稳定代际句柄；回收到池并重新打开之后，旧句柄不能作用于新窗口。
    pub fn window(&self, handle: WindowHandle) -> Result<&IRDWindow> {
        self.instances
            .get(handle.slot)
            .filter(|window| window.handle == handle && window.visible)
            .context("window handle is closed or stale")
    }
    /// 按 951100 的同类容量复用池；常驻窗口按原构造参数占据两个互斥侧槽。
    pub fn open(&mut self, kind: WindowKind, position: [i32; 2]) -> Result<WindowHandle> {
        let side = if let WindowKind::Resident(id) = kind {
            RESIDENT_SIDES.get(id as usize).copied().flatten()
                .context("resident side not established for this version")?
        } else {
            0
        };
        self.open_on_side(kind, position, side)
    }

    /// 98EA70 在调用 953440 前设置常驻侧。任务详情可从两侧的目录打开。
    pub(super) fn open_on_side(&mut self, kind: WindowKind, position: [i32; 2], side: usize) -> Result<WindowHandle> {
        ensure!(side < self.resident_sides.len(), "invalid resident side");
        let capacity = match kind {
            WindowKind::ItemClaim => 1,
            WindowKind::Resident(id) => {
                // 95345F..953470 的打开请求不切换同一常驻窗，保留坐标、代际和焦点。
                if let Some(handle) = self.resident_sides[side]
                    && self.window(handle)?.kind == kind
                {
                    return Ok(handle);
                }
                // 95348B 先执行新窗 +38h。98ADDD、97A77E 嵌套开右栏，主窗最后挂接并取得焦点。
                match id {
                    4 => {
                        self.open(WindowKind::Resident(5), super::GameUi::SKILL_POSITION)?;
                    }
                    7 => {
                        self.open(WindowKind::Resident(0), [334, 40])?;
                    }
                    _ => {}
                }
                if let Some(handle) = self.resident_sides[side] {
                    self.close_resident(handle, Some(id))?;
                }
                // 9534A6..9534B8 仅在实际换窗后将这三类加入原延迟关闭队列。
                for popup in [100, 101, 114] {
                    self.close_popup_type(popup)?;
                }
                1
            }
            WindowKind::Popup(id) => {
                let info = POPUP_TYPES
                    .get(id as usize)
                    .context("popup type outside fixed version")?;
                ensure!(info.class_name.is_some(), "empty popup factory branch");
                info.capacity
            }
        };
        let active: Vec<_> = self
            .visible()
            .filter(|window| window.kind == kind)
            .map(|window| window.handle)
            .collect();
        if active.len() >= capacity {
            self.close_now(active[0]);
        }
        let slot = if let Some(slot) = self.pool.get_mut(&kind).and_then(|slots| slots.pop()) {
            slot
        } else {
            let slot = self.instances.len();
            self.instances.push(IRDWindow {
                handle: WindowHandle {
                    slot,
                    generation: 0,
                },
                kind,
                position,
                visible: false,
            });
            slot
        };
        let window = &mut self.instances[slot];
        window.handle.generation = window
            .handle
            .generation
            .checked_add(1)
            .context("window generation overflow")?;
        window.position = position;
        window.visible = true;
        let handle = window.handle;
        self.layers.entry(kind.layer()).or_default().push(handle);
        if matches!(kind, WindowKind::Resident(_)) {
            self.resident_sides[side] = Some(handle);
        }
        if !IsIgnoreWindowFocusOnOpen(kind) {
            self.focus(handle)?;
        }
        Ok(handle)
    }
    /// 94DE10/94DE50 只改变业务焦点字段；不能因此把窗口移到另一个父容器。
    pub fn focus(&mut self, handle: WindowHandle) -> Result<()> {
        self.window(handle)?;
        self.focus = Some(handle);
        Ok(())
    }
    /// BC9AA1 在 CNWindow 本体命中时移到当前父容器末尾，层间次序保持不变。
    pub fn raise(&mut self, handle: WindowHandle) -> Result<()> {
        let layer = self.window(handle)?.kind.layer();
        let order = self
            .layers
            .get_mut(&layer)
            .context("active window has no parent container")?;
        order.retain(|other| *other != handle);
        order.push(handle);
        Ok(())
    }
    /// 查询公共标题焦点；高层说明框显示时，下层业务窗口仍可保持标题激活状态。
    pub fn focused(&self, handle: WindowHandle) -> bool {
        self.focus == Some(handle)
    }
    /// 常驻窗口依 94DEE0 立即卸载；弹窗依 951000 延迟至 proc 回收。
    pub fn close(&mut self, handle: WindowHandle) -> Result<()> {
        match self.window(handle)?.kind {
            WindowKind::Resident(_) => self.close_resident(handle, None)?,
            WindowKind::Popup(_) | WindowKind::ItemClaim => {
                if !self.pending_close.contains(&handle) {
                    self.pending_close.push(handle);
                }
            }
        }
        Ok(())
    }

    /// 94DF11 在旧窗 +3Ch 回调前写入新侧槽。物品栏、装扮栏和宠物栏互换时商店继续显示。
    fn close_resident(&mut self, handle: WindowHandle, next: Option<u8>) -> Result<()> {
        use WindowKind::Resident;
        let kind = self.window(handle)?.kind;
        self.close_now(handle);
        match kind {
            // 98BBB0 关闭技能栏时收回学习栏，单独关闭学习栏仍保留技能栏。
            Resident(5) => {
                if let Some(learning) = self.find(Resident(4)) {
                    self.close(learning)?;
                }
            }
            // 974A00、9683C0、970040 的右侧物品栏卸载回调。
            Resident(0..=2) if !matches!(next, Some(0..=2)) => {
                if let Some(shop) = self.find(Resident(7)) {
                    self.close(shop)?;
                }
            }
            Resident(4) => self.close_popup_type(32)?, // 989F0F
            Resident(7) => {
                // 97AB4C..97AB65 购买、出售和修理确认继续走延迟关闭。
                for popup in [34, 35, 37] {
                    self.close_popup_type(popup)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    /// 对应 951000 的 BF 全类型分支；HUD 不属于此弹窗集合。
    pub fn close_popup_type(&mut self, type_id: u16) -> Result<()> {
        ensure!(type_id <= 191, "popup type outside fixed version");
        let handles: Vec<_> = self
            .visible()
            .filter(
                |window| matches!(window.kind,WindowKind::Popup(id) if type_id==191||id==type_id),
            )
            .map(|window| window.handle)
            .collect();
        for handle in handles {
            self.close(handle)?;
        }
        Ok(())
    }
    /// 统一关闭当前业务窗口，保留常驻 HUD，并复用各类别原有的卸载时机。
    pub fn close_all(&mut self) -> Result<()> {
        let handles: Vec<_> = self.visible().map(|window| window.handle).collect();
        for handle in handles {
            // 前一个常驻窗的关闭回调可能已经卸载同组窗口。
            if self.instances[handle.slot].visible {
                self.close(handle)?;
            }
        }
        Ok(())
    }
    /// 所有卸载路径共同清理容器、侧槽、排队记录和焦点，完成后才能进入同类池。
    fn close_now(&mut self, handle: WindowHandle) {
        let Some(window) = self
            .instances
            .get_mut(handle.slot)
            .filter(|window| window.handle == handle && window.visible)
        else {
            return;
        };
        let kind = window.kind;
        window.visible = false;
        self.layers
            .entry(kind.layer())
            .or_default()
            .retain(|other| *other != handle);
        self.pending_close.retain(|other| *other != handle);
        self.pool.entry(kind).or_default().push(handle.slot);
        for slot in &mut self.resident_sides {
            if *slot == Some(handle) { *slot = None; }
        }
        if self.focus == Some(handle)
            || (matches!(kind, WindowKind::Resident(_))
                && self.focus.is_some_and(|focused| {
                    matches!(self.instances[focused.slot].kind, WindowKind::Resident(_))
                }))
        {
            self.focus = None;
        }
    }
    /// 对应管理器延迟回收阶段；不在控件遍历期间释放弹窗业务所有者。
    pub fn proc(&mut self) {
        for handle in std::mem::take(&mut self.pending_close) {
            self.close_now(handle);
        }
    }
    /// 按类型查找活动实例；同类多实例仍保持其原父容器中的顺序。
    pub fn find(&self, kind: WindowKind) -> Option<WindowHandle> {
        self.layers
            .get(&kind.layer())?
            .iter()
            .rev()
            .copied()
            .find(|handle| self.instances[handle.slot].kind == kind)
    }
    /// 固定父容器顺序内按子链绘制，与反向鼠标命中共用此顺序。
    pub fn visible(&self) -> impl DoubleEndedIterator<Item = &IRDWindow> {
        self.layers
            .values()
            .flat_map(|order| order.iter())
            .map(|handle| &self.instances[handle.slot])
    }
    /// 按 A6A21F 的 2、1、0 容器顺序反向分发弹窗虚表 +18；处理后停止传播。
    pub fn dispatch_escape(&self, mut handler: impl FnMut(&IRDWindow) -> bool) -> bool {
        crate::global::window::GetPopupWindows(self)
            .rev()
            .any(&mut handler)
    }
    /// 当前绘制顺序的末端仅用于查询，不作为 Esc 的统一关闭策略。
    pub fn top(&self) -> Option<WindowHandle> {
        self.visible().next_back().map(|window| window.handle)
    }
    /// 保存公共移动结果，所有后续子控件使用相同窗口原点。
    pub fn move_window(&mut self, handle: WindowHandle, position: [i32; 2]) -> Result<()> {
        self.window(handle)?;
        self.instances[handle.slot].position = position;
        Ok(())
    }
    /// 原日志名 setWaiting；等待与业务窗口焦点、绘制次序独立。
    pub fn setWaiting(&mut self) {
        self.waiting = true;
    }
    /// 原日志名 releaseWaiting；等待结束不改变窗口所属容器。
    pub fn releaseWaiting(&mut self) {
        self.waiting = false;
    }
    /// 94E600 禁用角色输入和聊天输入入口，不能据此禁用正在操作的业务窗口。
    pub fn keepFocus(&mut self) {
        self.gameplay_focus_kept = true;
    }
    /// 94E660 恢复角色及聊天入口；不关闭当前业务窗口。
    pub fn releaseFocus(&mut self) {
        self.gameplay_focus_kept = false;
    }
    /// 角色控制端使用独立输入门，界面控件仍由各自可见性、可用性和模态策略管理。
    pub fn accepts_gameplay_input(&self) -> bool {
        !self.waiting && !self.gameplay_focus_kept
    }
}

#[cfg(test)]
include!("window_test.rs");
