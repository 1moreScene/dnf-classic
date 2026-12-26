//! 横屏触控编辑。所有位置、尺寸、透明度及扇区均由同一份角色配置投影到当前画幅。
use super::{Pad, SIZE, Scene, TouchPhase, hit};
use crate::input::contains;
use serde::{Deserialize, Serialize};

pub(super) const NAMES: [&str; 7] = [
    "摇杆",
    "普攻",
    "跳跃",
    "技能指令",
    "技能环 1",
    "技能环 2",
    "技能环 3",
];
pub(super) const DIR: [&str; 4] = ["上", "右", "下", "左"];
// 按 960 × 540 设计稿折算到 480 行。后两组沿右手拇指上方的弧线排列。
const DEFAULT: [[i32; 3]; 7] = [
    [112, 348, SIZE],
    [76, 385, 108],
    [60, 274, 80],
    [187, 424, 76],
    [214, 308, 124],
    [155, 199, 86],
    [279, 188, 86],
];
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Settings {
    // 离默认位置的偏移、缩放百分比、不透明度百分比。
    pub(super) controls: [[i32; 4]; 7],
    pub(super) order: [u8; 12],
    pub(super) buzz: bool,
}
impl Default for Settings {
    /// 位置与尺寸独立，默认按普通和扩展栏的槽序逐环排列。
    fn default() -> Self {
        let mut controls = [[0, 0, 100, 100]; 7];
        controls[0][3] = 89;
        controls[2][3] = 98;
        controls[3][3] = 98;
        Self {
            controls,
            order: std::array::from_fn(|i| i as u8),
            buzz: true,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Geometry {
    pub circles: [[i32; 3]; 7],
    pub alpha: [u8; 7],
    pub left: i32,
    pub right: i32,
}
impl Default for Geometry {
    /// 未绑定窗口前使用 16∶9 参考宽度。
    fn default() -> Self {
        Settings::default().positions(-107, 747)
    }
}

impl Settings {
    /// 仅接受完整的槽位排列，拒绝重复槽、越界和不可见的按钮。
    pub(crate) fn valid(&self) -> bool {
        let mut order = self.order;
        order.sort_unstable();
        order == Self::default().order
            && self.controls.iter().all(|[x, y, s, a]| {
                (-1067..=1067).contains(x)
                    && (-480..=480).contains(y)
                    && (70..=135).contains(s)
                    && (20..=100).contains(a)
            })
    }
    /// 左手以左边缘为锚，右手以右边缘为锚。窄屏为中央物品栏保留操作范围。
    fn positions(&self, left: i32, right: i32) -> Geometry {
        let width = right - left;
        let factor = ((width - 296) as f32 / (854. - 296.)).clamp(0.6, 1.);
        let circles = std::array::from_fn(|i| {
            let [x, y, d] = DEFAULT[i];
            let [dx, dy, s, _] = self.controls[i];
            let size = ((d * s) as f32 / 100. * factor).round() as i32;
            let edge = (x as f32 * factor).round() as i32;
            let (l, r) = (left + size / 2 + 4, right - size / 2 - 4);
            let cx = if i == 0 {
                left + edge + dx
            } else {
                right - edge + dx
            };
            [
                cx.clamp(l, r.max(l)),
                (y + dy).clamp(134 + size / 2, 469 - size / 2),
                size,
            ]
        });
        Geometry {
            circles,
            alpha: self.controls.map(|p| ((p[3] * 255 + 50) / 100) as u8),
            left,
            right,
        }
    }
    /// 使用可见视口，决斗房间列表的保留区不参与控件摆放。
    pub(super) fn project(&self, scene: &Scene) -> Geometry {
        let v = scene.screen_view();
        self.positions(v.left, v.left + v.width - scene.hud_right_reserve)
    }
}
impl Geometry {
    /// 控件圆心。
    pub fn at(&self, i: usize) -> [i32; 2] {
        let [x, y, _] = self.circles[i];
        [x, y]
    }
    /// 控件显示与判定直径。
    pub fn size(&self, i: usize) -> i32 {
        self.circles[i][2]
    }
    /// 每组按钮均预留编辑空间，尚未学到的技能不会在后续升级时盖住其他控件。
    pub fn invalid(&self, i: usize) -> bool {
        let [x, y, d] = self.circles[i];
        let near = |u: i32, v: i32, r: i32| (x - u).pow(2) + (y - v).pow(2) < r * r;
        near(x.clamp(172, 468), y.clamp(403, 469), d / 2 + 1)
            || self
                .circles
                .iter()
                .enumerate()
                .any(|(j, &[u, v, w])| j != i && near(u, v, (w + d) / 2 + 3))
    }
    /// 角色更换设备导致原布局冲突时，暂时使用默认布局，保留磁盘原配置。
    pub fn conflicts(&self) -> bool {
        (0..7).any(|i| self.invalid(i))
    }
}
#[derive(Clone, Copy)]
pub(super) struct Editor {
    pub draft: Settings,
    pub selected: usize,
    pub assigning: bool,
    pub from: Option<usize>,
    grab: Option<Grab>,
}
#[derive(Clone, Copy)]
struct Grab {
    owner: u64,
    start: [i32; 2],
    target: Target,
    prior: Settings,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    Tab(usize),
    Drag(usize),
    Alpha,
    Size,
    Nudge(i32, i32),
    Buzz,
    Reset,
    ResetAll,
    Cancel,
    Save,
    Bind,
    Back,
    Slot(usize),
    ResetOrder,
}
/// 与渲染共用的按钮区域，处于原有居中 640 列范围内。
pub(super) const BAR: [i32; 4] = [6, 5, 628, 123];
pub(super) const PICKER: [i32; 4] = [47, 45, 546, 382];
pub(super) const TOOLS: [(Target, [i32; 4], &str); 13] = [
    (Target::ResetAll, [467, 12, 60, 31], "重置全部"),
    (Target::Cancel, [531, 12, 45, 31], "取消"),
    (Target::Save, [580, 12, 46, 31], "保存"),
    (Target::Alpha, [15, 47, 294, 34], "透明度"),
    (Target::Size, [320, 47, 305, 34], "大小"),
    (Target::Nudge(-2, 0), [110, 86, 37, 34], "←"),
    (Target::Nudge(0, -2), [151, 86, 37, 34], "↑"),
    (Target::Nudge(0, 2), [192, 86, 37, 34], "↓"),
    (Target::Nudge(2, 0), [233, 86, 37, 34], "→"),
    (Target::Buzz, [276, 86, 82, 34], "振动"),
    (Target::Reset, [363, 86, 76, 34], "还原单项"),
    (Target::Bind, [444, 86, 88, 34], "编排技能"),
    (Target::Back, [462, 373, 107, 38], "完成"),
];
/// 当前环的四个方向与全部快捷栏槽位同屏可见。
pub(super) fn slot_rect(i: usize) -> [i32; 4] {
    [67 + (i % 4) as i32 * 127, 88 + (i / 4) as i32 * 88, 119, 79]
}
/// 顶部第一行有七个可直接选择的控件。
pub(super) fn tab_rect(i: usize) -> [i32; 4] {
    [14 + 64 * i as i32, 12, 61, 31]
}
pub(super) const RESET_ORDER: [i32; 4] = [67, 373, 106, 38];

impl Editor {
    /// 范围滑块按轨道实际内宽取值。
    pub(super) fn range(&self, which: Target) -> (i32, i32, i32) {
        if which == Target::Size {
            (70, 135, self.draft.controls[self.selected][2])
        } else {
            (20, 100, self.draft.controls[self.selected][3])
        }
    }
    /// 同一次触点最多只获得一个控件。窗口内空白也由编辑器截获。
    fn target(&self, p: [i32; 2], g: Geometry) -> Option<Target> {
        if self.assigning {
            if contains(RESET_ORDER, p) {
                return Some(Target::ResetOrder);
            }
            if let Some(i) = (0..12).find(|&i| contains(slot_rect(i), p)) {
                return Some(Target::Slot(i));
            }
        } else {
            if let Some(i) = (0..7).find(|&i| contains(tab_rect(i), p)) {
                return Some(Target::Tab(i));
            }
            if !contains(BAR, p)
                && let Some(i) = (0..7).find(|&i| hit(p, g.at(i), g.size(i)))
            {
                return Some(Target::Drag(i));
            }
        }
        TOOLS.iter().find_map(|&(t, r, _)| {
            ((t == Target::Back) == self.assigning && contains(r, p)).then_some(t)
        })
    }
    /// 根据约束后的落点回写位移，避免拖到屏外后必须往回多拖一段才能恢复。
    fn move_by(&mut self, g: Geometry, dx: i32, dy: i32) {
        let i = self.selected;
        let [x, y] = g.at(i);
        let mut changed = self.draft;
        changed.controls[i][0] += dx;
        changed.controls[i][1] += dy;
        let [u, v] = changed.positions(g.left, g.right).at(i);
        self.draft.controls[i][0] += u - x;
        self.draft.controls[i][1] += v - y;
    }
    /// 拖动按下时保留抓取点相对圆心的偏移，手指离开控件后仍可连续操作。
    fn drag(&mut self, grab: Grab, p: [i32; 2], g: Geometry) {
        match grab.target {
            Target::Drag(_) => {
                self.draft = grab.prior;
                self.move_by(
                    grab.prior.positions(g.left, g.right),
                    p[0] - grab.start[0],
                    p[1] - grab.start[1],
                );
            }
            t @ (Target::Alpha | Target::Size) => {
                let [x, _, w, _] = TOOLS.iter().find(|v| v.0 == t).unwrap().1;
                let (lo, hi, _) = self.range(t);
                let width = w - 109;
                let pos = (p[0] - x - 58).clamp(0, width);
                self.draft.controls[self.selected][if t == Target::Alpha { 3 } else { 2 }] =
                    lo + (pos * (hi - lo) + width / 2) / width;
            }
            _ => {}
        }
    }
}

/// 触感交给系统设置。桌面回放保留同一事件计数，不调用设备接口。
pub(super) fn vibrate(full: bool) {
    #[cfg(target_os = "android")]
    crate::window::android::touch_feedback(full);
    #[cfg(target_os = "ios")]
    ios_feedback(full);
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let _ = full;
}

/// iOS 的窗口事件位于主线程。反馈生成器使用完即释放。
#[cfg(target_os = "ios")]
fn ios_feedback(full: bool) {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    unsafe {
        if full {
            let h: Retained<AnyObject> = msg_send![class!(UIImpactFeedbackGenerator), new];
            let _: () = msg_send![&*h, impactOccurred];
        } else {
            let h: Retained<AnyObject> = msg_send![class!(UISelectionFeedbackGenerator), new];
            let _: () = msg_send![&*h, selectionChanged];
        }
    }
}

impl Pad {
    /// 所有窗口和战斗动作只读当前生效的配置。
    pub(super) fn profile(&self) -> Settings {
        self.editor.map_or(self.settings, |e| e.draft)
    }
    /// 编辑面板独占整幅画面。
    pub(crate) fn editing(&self) -> bool {
        self.editor.is_some()
    }
    /// 启动预览时撤销已有战斗触点，保留原布局到保存成功为止。
    pub(crate) fn open_editor(&mut self) {
        self.restrict(true, |_| true);
        self.editor = Some(Editor {
            draft: self.settings,
            selected: 4,
            assigning: false,
            from: None,
            grab: None,
        })
    }
    /// 返回键先退出槽位选择，再放弃布局草稿。
    pub(crate) fn back(&mut self) {
        if let Some(e) = self.editor.as_mut()
            && e.assigning
        {
            e.assigning = false;
            e.from = None
        } else {
            self.editor = None
        }
    }
    /// 只有明确确认的角色配置才写入本地配置文件。
    pub(crate) fn take_save(&mut self) -> bool {
        std::mem::take(&mut self.save)
    }
    /// 失焦、页面切换和断开连接均丢弃未提交的草稿。
    pub(crate) fn discard(&mut self) {
        self.editor = None
    }
    /// 离屏测试读取选择和冲突状态，不暴露触点编号。
    pub(super) fn edit_report(&self) -> Option<serde_json::Value> {
        let e = self.editor?;
        Some(
            serde_json::json!({"selected":e.selected,"assigning":e.assigning,"from":e.from,"conflict":self.geo.conflicts()}),
        )
    }
    /// 编辑器独占手势。操作键在同一控件内抬手才提交，取消事件恢复本次拖动前的值。
    pub(super) fn edit_touch(&mut self, id: u64, phase: TouchPhase, p: Option<[i32; 2]>) {
        let g = self.geo;
        let Some(e) = self.editor.as_mut() else {
            return;
        };
        if phase == TouchPhase::Started
            && e.grab.is_none()
            && let Some(start) = p
            && let Some(target) = e.target(start, g)
        {
            if let Target::Drag(i) = target {
                e.selected = i
            }
            e.grab = Some(Grab {
                owner: id,
                start,
                target,
                prior: e.draft,
            });
        }
        let Some(grab) = e.grab.filter(|a| a.owner == id) else {
            return;
        };
        if let Some(p) = p {
            e.drag(grab, p, g)
        }
        if matches!(phase, TouchPhase::Moved | TouchPhase::Started) {
            return;
        }
        e.grab = None;
        if phase == TouchPhase::Cancelled || p.is_none() {
            e.draft = grab.prior;
            return;
        }
        if e.target(p.unwrap(), g) != Some(grab.target) {
            return;
        }
        match grab.target {
            Target::Tab(i) => e.selected = i,
            Target::Nudge(x, y) => e.move_by(g, x, y),
            Target::Buzz => {
                e.draft.buzz = !e.draft.buzz;
                // 触感是独立的即时偏好。取消当前布局时，保留刚才选择的开关。
                self.settings.buzz = e.draft.buzz;
                self.save = true;
                if e.draft.buzz {
                    vibrate(false)
                }
            }
            Target::Reset => {
                e.draft.controls[e.selected] = Settings::default().controls[e.selected]
            }
            Target::ResetAll => e.draft = Settings::default(),
            Target::Bind => {
                e.assigning = true;
                e.from = None
            }
            Target::Back => {
                e.assigning = false;
                e.from = None
            }
            Target::Slot(i) => {
                if let Some(j) = e.from.take() {
                    e.draft.order.swap(i, j)
                } else {
                    e.from = Some(i)
                }
            }
            Target::ResetOrder => {
                e.draft.order = Settings::default().order;
                e.from = None
            }
            Target::Save if !g.conflicts() => {
                self.settings = e.draft;
                self.save = true;
                self.editor = None
            }
            Target::Cancel => self.editor = None,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 常用宽度的各个控制圆均能在屏内操作，且不触及物品栏和相邻按键。
    #[test]
    fn safe_defaults() {
        for w in 640..=1067 {
            let left = -(w - 640) / 2;
            let g = Settings::default().positions(left, left + w);
            for i in 0..7 {
                assert!(!g.invalid(i), "{w} {i} {:?}", g.circles)
            }
        }
    }
    /// 配置缺省时允许恢复，损坏的槽位和非预期控制范围不能进入手势处理。
    #[test]
    fn validate() {
        let mut s = Settings::default();
        assert!(s.valid());
        s.order[0] = 11;
        assert!(!s.valid());
        s = Settings::default();
        s.controls[0][2] = 999;
        assert!(!s.valid());
    }
    /// 触感即时落盘只包含已确认的布局，未保存的位移与技能换位均不能一起提交。
    #[test]
    fn feedback_without_layout_changes() {
        let mut pad = Pad::default();
        pad.open_editor();
        let draft = &mut pad.editor.as_mut().unwrap().draft;
        draft.controls[0][0] = 20;
        draft.order.swap(0, 1);
        for phase in [TouchPhase::Started, TouchPhase::Ended] {
            pad.edit_touch(1, phase, Some([318, 104]));
        }
        assert!(pad.take_save());
        pad.back();
        assert_eq!(
            pad.settings,
            Settings {
                buzz: false,
                ..Settings::default()
            }
        );
    }
}
