//! 横屏触控编辑。所有位置、尺寸、透明度及扇区均由同一份角色配置投影到当前画幅。
use super::{Pad, SIZE, Scene, TouchPhase, hit, ring};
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
pub(super) const BASE: usize = DEFAULT.len();
// 旧布局的七个控件和十二个独立键保持原编号，第二技能键单独排在末尾。
pub(super) const BUFF: usize = 4 + ring::GROUPS;
const COUNT: usize = BUFF + 1;
const BUFF_DEFAULT: [i32; 3] = [DEFAULT[2][0], 187, DEFAULT[3][2]];
const TOP: i32 = 134;
pub(super) const BOTTOM: i32 = 469;
/// 物品栏占用范围。编辑碰撞和临时文字共用左右上下界。
pub(super) const ITEM_BOUNDS: [i32; 4] = [172, 403, 468, BOTTOM];

/// 旧版角色配置未写入第二技能键时，使用与第一技能键相同的尺寸和透明度。
fn default_buff() -> [i32; 4] {
    [0, 0, 100, 98]
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Settings {
    // 离默认位置的偏移、缩放百分比、不透明度百分比。
    pub(super) controls: [[i32; 4]; 7],
    pub(super) order: [u8; 12],
    /// 每个方向可拆成独立按键，保存距右边缘的偏移、纵坐标、缩放和透明度。
    #[serde(default)]
    pub(super) detached: [Option<[i32; 4]>; 12],
    #[serde(default = "default_buff")]
    pub(super) buff: [i32; 4],
    #[serde(default)]
    pub(super) buff_hidden: bool,
    pub(super) buzz: bool,
}
impl Default for Settings {
    /// 位置与尺寸独立，默认按普通和扩展栏的槽序逐环排列。
    fn default() -> Self {
        let mut controls = [[0, 0, 100, 100]; 7];
        controls[0][3] = 89;
        controls[2][3] = 98;
        controls[3] = default_buff();
        Self {
            controls,
            order: std::array::from_fn(|i| i as u8),
            detached: [None; 12],
            buff: default_buff(),
            buff_hidden: false,
            buzz: true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Geometry {
    pub circles: [[i32; 3]; COUNT],
    pub alpha: [u8; COUNT],
    top: i32,
    counter: Option<[i32; 4]>,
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
            && self
                .controls
                .iter()
                .chain(std::iter::once(&self.buff))
                .chain(self.detached.iter().flatten())
                .all(|[x, y, s, a]| {
                    (-1067..=1067).contains(x)
                        && (-480..=480).contains(y)
                        && (70..=135).contains(s)
                        && (20..=100).contains(a)
                })
    }
    /// 基础按键及已拆出的快捷槽共用尺寸、透明度滑轨。
    fn control(&self, i: usize) -> Option<[i32; 4]> {
        if i < BASE {
            Some(self.controls[i])
        } else if i == BUFF {
            Some(self.buff)
        } else {
            self.detached[i - BASE]
        }
    }

    /// 仅命中可见按键后才允许修改布局。
    fn control_mut(&mut self, i: usize) -> &mut [i32; 4] {
        if i < BASE {
            &mut self.controls[i]
        } else if i == BUFF {
            &mut self.buff
        } else {
            self.detached[i - BASE].as_mut().unwrap()
        }
    }

    /// 左手以左边缘为锚，右手以右边缘为锚。独立技能与技能指令共用参考直径。
    pub(super) fn positions(&self, left: i32, right: i32) -> Geometry {
        self.place(left, right, TOP, None)
    }

    /// 预览和触摸共用同一可用区域，决斗场按当帧血条与计时器边界避让。
    fn place(&self, left: i32, right: i32, top: i32, counter: Option<[i32; 4]>) -> Geometry {
        let factor = (((right - left) - 296) as f32 / (854. - 296.)).clamp(0.6, 1.);
        let mut alpha = [0; COUNT];
        let circles = std::array::from_fn(|i| {
            if i == BUFF && self.buff_hidden {
                return [0; 3];
            }
            let Some([dx, dy, s, a]) = self.control(i) else {
                return [0; 3];
            };
            alpha[i] = ((a * 255 + 50) / 100) as u8;
            let [x, y, d] = if i == BUFF {
                BUFF_DEFAULT
            } else {
                DEFAULT.get(i).copied().unwrap_or([0, 0, DEFAULT[3][2]])
            };
            let size = ((d * s) as f32 / 100. * factor).round() as i32;
            let edge = (x as f32 * factor).round() as i32;
            let cx = if i == 0 {
                left + edge + dx
            } else {
                right - edge + dx
            };
            let (l, r) = (left + size / 2 + 4, right - size / 2 - 4);
            let mut cx = cx.clamp(l, r.max(l));
            let target_y = y + dy;
            let radius = (size + 1) / 2;
            let mut min_y = top + radius;
            // 右缘的 Info 页签优先向左避让，中央计时区只下移实际相交的圆弧。
            if let Some([x, y, w, h]) = counter {
                if x + w == right && target_y.max(min_y) - radius < y + h {
                    cx = cx.min(x - radius);
                }
                let dx = cx - cx.clamp(x, x + w);
                let square = radius * radius - dx * dx;
                if square > 0 {
                    min_y = min_y.max(y + h + (square as f32).sqrt().ceil() as i32);
                }
            }
            [cx, target_y.clamp(min_y, BOTTOM - size / 2), size]
        });
        Geometry {
            circles,
            alpha,
            left,
            right,
            top,
            counter,
        }
    }
    /// 使用可见视口，决斗房间列表的保留区不参与控件摆放。
    pub(super) fn project(&self, scene: &Scene) -> Geometry {
        let v = scene.screen_view();
        let right = v.left + v.width - scene.hud_right_reserve;
        // 生存战没有比赛时钟。展开和收回时始终预留原页签，按住的战斗键不会随面板滑动。
        let header = scene.touch_pvp_counter.or_else(|| {
            let [_, y] = scene.touch_pvp_info?;
            let [w, h] = crate::dungeon::pvp::SURVIVAL_TAB;
            Some([right - w, y, w, h])
        });
        self.place(v.left, right, TOP.max(scene.touch_pvp_bottom), header)
    }

    /// 打开旧布局或再次显示第二技能时，只在草稿中为新键找空位，不挪动已保存的控件。
    fn place_buff(&mut self, viewport: Geometry) {
        let g = viewport.project(self);
        if g.invalid(BUFF)
            && let Some([x, y]) = g.free_center(BUFF)
        {
            let origin = viewport.project(&Self::default()).at(BUFF);
            self.buff[0] = x - origin[0];
            self.buff[1] = y - BUFF_DEFAULT[1];
        }
    }
}
impl Geometry {
    /// 图标位置由底盘直径折算，绘制透明度、拖放指示和实际扇区共用同一圆心。
    pub(super) fn icon_circle(&self, pos: usize) -> [i32; 3] {
        let [x, y, d] = self.circles[4 + pos / 4];
        let [dx, dy] = [[0, -1], [1, 0], [0, 1], [-1, 0]][pos % 4];
        [x + dx * d * 26 / 100, y + dy * d * 26 / 100, d * 23 / 100]
    }

    /// 从当前按键附近选最近的完整空位，避开物品栏、其他键以及决斗场计时区域。
    fn free_center(&self, i: usize) -> Option<[i32; 2]> {
        self.nearest(self.circles[i], |circle| !self.overlaps(circle, Some(i)))
    }

    /// 宠物键沿摇杆右上方就近放置，尺寸跟随指令键。避开已保存的布局及当帧临时按键。
    pub(super) fn creature_circle(&self, free: impl Fn([i32; 3]) -> bool) -> Option<[i32; 3]> {
        let [sx, sy, size] = self.circles[0];
        let diameter = self.size(3).min(self.size(2)) * 4 / 5;
        for d in [diameter, diameter * 70 / 100] {
            let origin = [sx + size / 2, sy - size / 2, d];
            if let Some([x, y]) = self.nearest(origin, |c| !self.overlaps(c, None) && free(c)) {
                return Some([x, y, d]);
            }
        }
        None
    }

    /// 变身时从技能指令键的左上侧找一对空位。优先并排，空间狭窄时沿纵向排列。
    pub(super) fn command_circles(&self) -> Option<[[i32; 3]; 2]> {
        let [sx, sy, size] = self.circles[3];
        let diameter = size.min(self.size(2)) * 4 / 5;
        for d in [diameter, diameter * 70 / 100] {
            let r = d / 2 + 4;
            for [dx, dy] in [[2 * r, 0], [0, 2 * r]] {
                let first = |x, y| [x - dx, y - dy, d];
                let point = self.nearest([sx - 2 * r, sy - 2 * r, d], |[x, y, _]| {
                    x - dx >= (self.left + self.right) / 2 + r
                        && y - dy >= self.label_top() + r
                        && !self.overlaps([x, y, d], None)
                        && !self.overlaps(first(x, y), None)
                });
                if let Some([x, y]) = point {
                    return Some([first(x, y), [x, y, d]]);
                }
            }
        }
        None
    }

    /// 固定步长只在布局变化时搜索。单个独立键和成对指令键共用安全区及距离规则。
    fn nearest(&self, [ox, oy, d]: [i32; 3], accept: impl Fn([i32; 3]) -> bool) -> Option<[i32; 2]> {
        let r = d / 2 + 4;
        // 两个技能键和十二个独立技能同时摆放时，要能找到相邻控制圆之间的空隙。
        let step = (r / 3).max(1) as usize;
        let mut best = None;
        let mut distance = i32::MAX;
        for y in (self.top + r..=BOTTOM - r).step_by(step) {
            for x in (self.left + r..=self.right - r).step_by(step) {
                let delta = (x - ox).pow(2) + (y - oy).pow(2);
                if delta >= distance
                    || self
                        .counter
                        .is_some_and(|[u, v, w, h]| x + r > u && x - r < u + w && y - r < v + h)
                {
                    continue;
                }
                if accept([x, y, d]) {
                    best = Some([x, y]);
                    distance = delta;
                }
            }
        }
        best
    }

    /// 跨设备使用保存的布局时独立技能仍保留为按键，只临时避开占用区域，不改角色存档。
    pub(super) fn fit(&mut self) {
        if !self.conflicts() {
            return;
        }
        let buff = self.circles[BUFF];
        let alpha = self.alpha[BUFF];
        self.circles[BUFF] = [0; 3];
        if self.conflicts() {
            self.fit_controls();
        }
        self.circles[BUFF] = buff;
        self.alpha[BUFF] = alpha;
        if self.invalid(BUFF) {
            self.circles[BUFF] = self
                .free_center(BUFF)
                .map_or([0; 3], |[x, y]| [x, y, buff[2]]);
        }
    }

    /// 先按原有优先级安置摇杆、动作、技能环和独立键，最后再处理第二技能键。
    fn fit_controls(&mut self) {
        let mut base = *self;
        base.circles[BASE..BUFF].fill([0; 3]);
        if base.conflicts() {
            base = self.project(&Settings {
                buff_hidden: true,
                ..Settings::default()
            });
        }
        // 优先利用四个方向都已拆出的空环位置。若画幅仍无法容纳，则保留原环供对应方向回退。
        let mut compact = base;
        for (i, keys) in self.circles[BASE..BUFF].chunks_exact(4).enumerate() {
            if keys.iter().all(|key| key[2] > 0) {
                compact.circles[4 + i] = [0; 3];
            }
        }
        if compact != base && compact.arrange_buttons(self) {
            *self = compact;
        } else {
            base.arrange_buttons(self);
            *self = base;
        }
    }

    /// 保留无冲突的按键和各自透明度，放不下的按键交还原环，返回是否保住全部独立键。
    fn arrange_buttons(&mut self, source: &Self) -> bool {
        let mut complete = true;
        for i in BASE..BUFF {
            let [_, _, d] = source.circles[i];
            if d == 0 {
                continue;
            }
            self.circles[i] = source.circles[i];
            self.alpha[i] = source.alpha[i];
            if self.invalid(i) {
                if let Some([x, y]) = self.free_center(i) {
                    self.circles[i] = [x, y, d];
                } else {
                    self.circles[i] = [0; 3];
                    complete = false;
                }
            }
        }
        complete
    }

    /// 拖动全程沿用本次布局边界，避免重新从默认视口计算。
    fn project(&self, settings: &Settings) -> Self {
        settings.place(self.left, self.right, self.top, self.counter)
    }

    /// 环心拖动整个环，其他方向沿用战斗的四向扇区判定。
    pub(super) fn sector_at(&self, point: [i32; 2]) -> Option<usize> {
        (4..BASE).find_map(|i| {
            let center = self.at(i);
            if !hit(point, center, self.size(i)) {
                return None;
            }
            ring::sector(center, point, self.size(i), None).map(|d| (i - 4) * 4 + d)
        })
    }

    /// 临时的技能名和蓄力条也应避开决斗血条及计时器。
    pub(super) fn label_top(&self) -> i32 {
        self.counter
            .map_or(self.top, |[_, y, _, h]| self.top.max(y + h))
    }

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
        self.overlaps(self.circles[i], Some(i))
    }

    /// 临时按钮没有编辑器编号，必须避开所有已保存的触点和物品栏。
    fn overlaps(&self, [x, y, d]: [i32; 3], skip: Option<usize>) -> bool {
        if d == 0 {
            return false;
        }
        let near = |u: i32, v: i32, r: i32| (x - u).pow(2) + (y - v).pow(2) < r * r;
        let [left, top, right, bottom] = ITEM_BOUNDS;
        near(x.clamp(left, right), y.clamp(top, bottom), d / 2 + 1)
            || self
                .circles
                .iter()
                .enumerate()
                .any(|(j, &[u, v, w])| Some(j) != skip && w > 0 && near(u, v, (w + d) / 2 + 3))
    }
    /// 角色更换设备导致原布局冲突时，暂时使用默认布局，保留磁盘原配置。
    pub fn conflicts(&self) -> bool {
        (0..COUNT).any(|i| self.invalid(i))
    }
}
#[derive(Clone, Copy)]
pub(super) struct Editor {
    pub draft: Settings,
    pub selected: usize,
    pub assigning: bool,
    pub from: Option<usize>,
    pub preview: Option<(usize, [i32; 2])>,
    pub skill: Option<usize>,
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
    Skill(usize),
    Toggle,
    ToggleBuff,
    Alpha,
    Size,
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
pub(super) const TOOLS: [(Target, [i32; 4], &str); 9] = [
    (Target::ResetAll, [467, 12, 60, 31], "重置全部"),
    (Target::Cancel, [531, 12, 45, 31], "取消"),
    (Target::Save, [580, 12, 46, 31], "保存"),
    (Target::Alpha, [15, 47, 294, 34], "透明度"),
    (Target::Size, [320, 47, 305, 34], "大小"),
    (Target::Buzz, [276, 86, 82, 34], "振动"),
    (Target::Reset, [363, 86, 76, 34], "还原单项"),
    (Target::Bind, [444, 86, 88, 34], "编排技能"),
    (Target::Back, [462, 373, 107, 38], "完成"),
];
/// 当前环的四个方向与全部快捷栏槽位同屏可见。
pub(super) fn slot_rect(i: usize) -> [i32; 4] {
    [67 + (i % 4) as i32 * 127, 88 + (i / 4) as i32 * 88, 119, 79]
}
/// 缩短三枚技能环标签，末尾保留第二技能键图标，隐藏后仍能从这里重新选择。
pub(super) fn tab_rect(i: usize) -> [i32; 4] {
    match i {
        BUFF => [432, 12, 31, 31],
        4..BASE => [270 + 54 * (i - 4) as i32, 12, 51, 31],
        _ => [14 + 64 * i as i32, 12, 61, 31],
    }
}
pub(super) const TOGGLE: [i32; 4] = [250, 373, 140, 38];
pub(super) const RETURN: [i32; 4] = [538, 86, 88, 34];
pub(super) const RESET_ORDER: [i32; 4] = [67, 373, 106, 38];

impl Editor {
    /// 方向格与独立键始终引用同一项快捷槽编排。
    pub(super) fn control_index(&self, pos: usize) -> usize {
        if self.draft.detached[pos].is_some() {
            BASE + pos
        } else {
            4 + pos / 4
        }
    }

    /// 点选拆出时就近找一处完整空位。直接拖放则严格遵从松手位置。
    fn toggle(&mut self, pos: usize, g: Geometry) {
        if self.draft.detached[pos].is_some() {
            self.draft.detached[pos] = None;
        } else {
            let [x, y] = g.at(4 + pos / 4);
            let mut next = self.draft;
            next.detached[pos] = Some([x - g.right, y, 100, 100]);
            let Some([cx, cy]) = g.project(&next).free_center(BASE + pos) else {
                return;
            };
            self.draft.detached[pos] = Some([cx - g.right, cy, 100, 100]);
        }
        self.selected = self.control_index(pos);
        self.skill = Some(pos);
        self.assigning = false;
        self.from = None;
    }

    /// 松手前只预览。拖到空出的方向时保留另一枚独立键的坐标，拖到已有图标时交换快捷槽。
    fn placement(
        &self,
        pos: usize,
        point: [i32; 2],
        g: Geometry,
        start: [i32; 2],
    ) -> Option<Settings> {
        let mut next = self.draft;
        if self.assigning {
            let to = (0..12).find(|&i| contains(slot_rect(i), point))?;
            next.order.swap(pos, to);
        } else if let Some(to) = g.sector_at(point) {
            next.order.swap(pos, to);
            if let Some(button) = next.detached[to].take()
                && pos != to
            {
                next.detached[pos] = Some(button);
            }
        } else if let Some(to) = (0..12).find(|&i| {
            let key = BASE + i;
            i != pos && g.size(key) > 0 && hit(point, g.at(key), g.size(key))
        }) {
            next.order.swap(pos, to);
        } else {
            if point[1] < g.top || point[0] < g.left || point[0] >= g.right || point[1] >= BOTTOM {
                return None;
            }
            let key = BASE + pos;
            let [mut x, mut y] = point;
            if g.size(key) > 0 {
                let [ox, oy] = g.at(key);
                x += ox - start[0];
                y += oy - start[1];
            }
            let button = next.detached[pos].get_or_insert([0, 0, 100, 100]);
            button[0] = x - g.right;
            button[1] = y;
            let candidate = g.project(&next);
            if candidate.invalid(key) {
                return None;
            }
            let [cx, cy] = candidate.at(key);
            next.detached[pos].as_mut().unwrap()[..2].copy_from_slice(&[cx - g.right, cy]);
        }
        Some(next)
    }

    /// 直接拖放与编排页面使用同一套换位逻辑，单次操作只能提交一次。
    fn drop_skill(&mut self, pos: usize, point: [i32; 2], g: Geometry, start: [i32; 2]) {
        if let Some(next) = self.placement(pos, point, g, start) {
            self.draft = next;
            self.from = None;
            let to = g
                .sector_at(point)
                .filter(|_| !self.assigning)
                .unwrap_or(pos);
            self.selected = self.control_index(to);
            self.skill = Some(to);
        }
    }

    /// 取当前预览的有效落点和目标方向，空地上按独立按钮的直径绘制。
    pub(super) fn preview_circle(&self, g: Geometry) -> Option<([i32; 3], bool)> {
        let (pos, p) = self.preview?;
        let next = self.placement(pos, p, g, self.grab?.start);
        let circle = if let Some(to) = g.sector_at(p) {
            g.icon_circle(to)
        } else if let Some(i) =
            (BASE..BUFF).find(|&i| i != BASE + pos && g.size(i) > 0 && hit(p, g.at(i), g.size(i)))
        {
            g.circles[i]
        } else if let Some(next) = next {
            g.project(&next).circles[BASE + pos]
        } else {
            [p[0], p[1], g.size(3)]
        };
        Some((circle, next.is_some()))
    }

    /// 范围滑块按轨道实际内宽取值。
    pub(super) fn range(&self, which: Target) -> (i32, i32, i32) {
        if which == Target::Size {
            (70, 135, self.draft.control(self.selected).unwrap()[2])
        } else {
            (20, 100, self.draft.control(self.selected).unwrap()[3])
        }
    }
    /// 同一次触点最多只获得一个控件。窗口内空白也由编辑器截获。
    fn target(&self, p: [i32; 2], g: Geometry) -> Option<Target> {
        if self.assigning {
            if self.from.is_some() && contains(TOGGLE, p) {
                return Some(Target::Toggle);
            }
            if contains(RESET_ORDER, p) {
                return Some(Target::ResetOrder);
            }
            if let Some(i) = (0..12).find(|&i| contains(slot_rect(i), p)) {
                return Some(Target::Slot(i));
            }
        } else {
            if let Some(i) = (0..BASE).chain([BUFF]).find(|&i| contains(tab_rect(i), p)) {
                return Some(Target::Tab(i));
            }
            if self.selected == BUFF && contains(RETURN, p) {
                return Some(Target::ToggleBuff);
            }
            if self.skill.is_some() && contains(RETURN, p) {
                return Some(Target::Toggle);
            }
            if !contains(BAR, p) {
                if let Some(i) = (BASE..BUFF).find(|&i| g.size(i) > 0 && hit(p, g.at(i), g.size(i)))
                {
                    return Some(Target::Skill(i - BASE));
                }
                if let Some(pos) = g.sector_at(p)
                    && self.draft.detached[pos].is_none()
                {
                    return Some(Target::Skill(pos));
                }
                if let Some(i) = (0..BASE)
                    .chain([BUFF])
                    .find(|&i| g.size(i) > 0 && hit(p, g.at(i), g.size(i)))
                {
                    return Some(Target::Drag(i));
                }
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
        changed.control_mut(i)[0] += dx;
        changed.control_mut(i)[1] += dy;
        let [u, v] = g.project(&changed).at(i);
        self.draft.control_mut(i)[0] += u - x;
        self.draft.control_mut(i)[1] += v - y;
    }
    /// 拖动按下时保留抓取点相对圆心的偏移，手指离开控件后仍可连续操作。
    fn drag(&mut self, grab: Grab, p: [i32; 2], g: Geometry) {
        match grab.target {
            Target::Skill(i) | Target::Slot(i) => {
                // 与滚动手势相同的抖动余量，轻点仍可在编排页连续选两项。
                if self.preview.is_some() || !hit(p, grab.start, 14) {
                    self.preview = Some((i, p));
                }
            }
            Target::Drag(_) => {
                self.draft = grab.prior;
                self.move_by(
                    g.project(&grab.prior),
                    p[0] - grab.start[0],
                    p[1] - grab.start[1],
                );
            }
            t @ (Target::Alpha | Target::Size) => {
                let [x, _, w, _] = TOOLS.iter().find(|v| v.0 == t).unwrap().1;
                let (lo, hi, _) = self.range(t);
                let width = w - 109;
                let pos = (p[0] - x - 58).clamp(0, width);
                self.draft.control_mut(self.selected)[if t == Target::Alpha { 3 } else { 2 }] =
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
    #[cfg(target_env = "ohos")]
    crate::window::ohos::touch_feedback(full);
    #[cfg(not(mobile_platform))]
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
        let mut draft = self.settings;
        draft.place_buff(self.geo);
        self.editor = Some(Editor {
            draft,
            selected: 4,
            assigning: false,
            from: None,
            preview: None,
            skill: None,
            grab: None,
        })
    }
    /// 返回键先退出槽位选择，再放弃布局草稿。
    pub(crate) fn back(&mut self) {
        if let Some(e) = self.editor.as_mut()
            && e.assigning
        {
            e.assigning = false;
            e.grab = None;
            e.preview = None;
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
            match target {
                Target::Drag(i) => {
                    e.selected = i;
                    e.skill = None;
                }
                Target::Skill(i) => {
                    if e.draft.detached[i].is_none()
                        && self.rings.all_groups()[i / 4].slots[i % 4].is_none()
                    {
                        return;
                    }
                    e.selected = e.control_index(i);
                    e.skill = Some(i);
                }
                _ => {}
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
        let preview = e.preview.take();
        if phase == TouchPhase::Cancelled || p.is_none() {
            e.draft = grab.prior;
            return;
        }
        if let Some((i, point)) = preview {
            e.drop_skill(i, point, g, grab.start);
            return;
        }
        if e.target(p.unwrap(), g) != Some(grab.target) {
            return;
        }
        match grab.target {
            Target::Tab(i) => {
                e.selected = i;
                e.skill = None;
            }
            Target::Buzz => {
                e.draft.buzz = !e.draft.buzz;
                // 触感是独立的即时偏好。取消当前布局时，保留刚才选择的开关。
                self.settings.buzz = e.draft.buzz;
                self.save = true;
                if e.draft.buzz {
                    vibrate(false)
                }
            }
            Target::ToggleBuff => {
                e.draft.buff_hidden = !e.draft.buff_hidden;
                e.draft.place_buff(g);
            }
            Target::Reset if e.selected == BUFF => {
                e.draft.buff = default_buff();
                e.draft.buff_hidden = false;
                e.draft.place_buff(g);
            }
            Target::Reset if e.selected >= BASE => {
                let key = e.draft.control_mut(e.selected);
                key[2..].copy_from_slice(&Settings::default().controls[3][2..]);
            }
            Target::Reset => {
                e.draft.controls[e.selected] = Settings::default().controls[e.selected]
            }
            Target::ResetAll => {
                e.draft = Settings::default();
                e.selected = 4;
                e.skill = None;
            }
            Target::Toggle => {
                if let Some(pos) = if e.assigning { e.from } else { e.skill } {
                    e.toggle(pos, g);
                }
            }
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
                e.draft.detached.fill(None);
                e.selected = 4;
                e.skill = None;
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
#[path = "editor_test.rs"]
mod tests;
