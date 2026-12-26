//! 移动端双圈摇杆与动作键。窗口和离屏回放都把触点投影到 480 行画布后再分派。
mod art;
#[cfg(test)]
mod tests;
use crate::{canvas::Canvas, font::Font, scene::Scene};
use anyhow::Result;
use dnf_game::{
    character::{
        input::{CharacterInputBindings, LogicalKey},
        movement::{MovementDirection, StickDirection},
    },
    input::BindingInputContext,
};
use std::{f32::consts::TAU, rc::Rc};
use winit::event::TouchPhase;

// 来自本次确认的 512 像素双圈设计及同一套预览的判定半径。
const SIZE: i32 = 176;
const DEAD: f32 = 32.;
const WALK: f32 = 148.;
const RIM: f32 = 236.;
const TRAVEL: f32 = 165.;
const BUTTON_SIZES: [i32; 3] = [92, 72, 72];
const ACTIONS: [LogicalKey; 3] = [LogicalKey::Attack, LogicalKey::Jump, LogicalKey::Skill];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Town,
    Waiting,
    Battle(u8),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Layout {
    mode: Mode,
    center: [i32; 2],
    buttons: [[i32; 2]; 3],
}

impl Layout {
    /// 位置跟随可用画幅及底栏上边缘，窄图不把按钮留在两边的黑条内。
    pub(crate) fn new(scene: &Scene, mode: Mode) -> Self {
        let view = scene.screen_view();
        let right = view.left + view.width - scene.hud_right_reserve;
        let bottom = scene.hud_control_rect()[1];
        Self {
            mode,
            center: [view.left + 100, bottom - 98],
            buttons: [
                [right - 88, bottom - 65],
                [right - 60, bottom - 156],
                [right - 180, bottom - 93],
            ],
        }
    }

    /// 城镇不接受战斗动作，决斗等待室只允许跳跃。
    fn icon(self, i: usize) -> Option<u8> {
        match self.mode {
            Mode::Battle(job) => Some([job, 6, 7][i]),
            Mode::Waiting if i == 1 => Some(6),
            _ => None,
        }
    }
}

/// 触点用原图半径判定走跑。滚出底盘时只限制摇球的显示距离。
fn motion([x, y]: [i32; 2], [cx, cy]: [i32; 2]) -> Option<(u8, bool, f32)> {
    let (x, y) = (x as f32 - cx as f32, y as f32 - cy as f32);
    let r = x.hypot(y) * 512. / SIZE as f32;
    let i = ((y.atan2(x) * 32. / TAU).round() as i32).rem_euclid(32) as u8;
    (r > DEAD).then_some((i, r > WALK, r.min(RIM) * TRAVEL / RIM))
}

/// 仅圆内允许初次捕获。已抓住的摇杆可以拖出圆周。
fn hit([x, y]: [i32; 2], [cx, cy]: [i32; 2], diameter: i32) -> bool {
    (x as f32 - cx as f32).hypot(y as f32 - cy as f32) <= diameter as f32 * 0.5
}

#[derive(Default)]
pub(crate) struct Pad {
    pub enabled: bool,
    layout: Option<Layout>,
    path: String,
    blocked: bool,
    stick: Option<u64>,
    stick_start: [i32; 2],
    town_tap: Option<([i32; 2], crate::town::TownTarget)>,
    motion: Option<(u8, bool, f32)>,
    buttons: [Option<u64>; 3],
    button_starts: [[i32; 2]; 3],
    taps: [bool; 3],
    art: Option<Rc<art::Art>>,
}

impl Pad {
    /// 布局或操控权限变化时撤销捕获，不把旧场景的手势续到新场景。
    pub fn layout(&mut self, next: Option<Layout>) {
        if self.layout != next {
            self.layout = next;
            self.blocked = false;
            self.stick = None;
            self.town_tap = None;
            self.motion = None;
            self.buttons = [None; 3];
            self.taps = [false; 3];
        }
    }

    /// 同一地图重建控件时保留手势。换图即使布局完全相同，也不能沿用前一张地图的按压。
    pub fn sync(&mut self, scene: &Scene, next: Option<Layout>, blocked: bool) {
        if self.path != scene.path {
            self.layout(None);
            self.path.clone_from(&scene.path);
        }
        self.layout(next);
        self.restrict(blocked, |p| scene.covers_touch_pad(p));
    }

    /// 模态层撤销全部捕获，普通窗口只撤销被覆盖的起点，拖出摇杆圆周仍按原规则移动。
    fn restrict(&mut self, blocked: bool, covered: impl Fn([i32; 2]) -> bool) {
        self.blocked = blocked;
        if self.stick.is_some() && (blocked || covered(self.stick_start)) {
            self.stick = None;
            self.town_tap = None;
            self.motion = None;
        }
        for i in 0..self.buttons.len() {
            if (self.buttons[i].is_some() || self.taps[i])
                && (blocked || covered(self.button_starts[i]))
            {
                self.buttons[i] = None;
                self.taps[i] = false;
            }
        }
    }

    /// 城镇目标可能被摇杆覆盖。起点有目标时，拖出死区即专属移动，原地抬起才走公共点击。
    pub fn dispatch(
        &mut self,
        scene: &mut Scene,
        font: &mut Font,
        mouse_free: bool,
        id: u64,
        phase: TouchPhase,
        point: Option<[i32; 2]>,
    ) -> Result<bool> {
        if phase == TouchPhase::Started && point.is_some_and(|p| scene.covers_touch_pad(p)) {
            return Ok(false);
        }
        if self.stick == Some(id)
            && let Some((start, target)) = self.town_tap
        {
            let near = point.is_some_and(|p| motion(p, start).is_none());
            if near && phase == TouchPhase::Moved {
                return Ok(true);
            }
            self.town_tap = None;
            if phase == TouchPhase::Ended
                && near
                && mouse_free
                && scene.town_target_at(start) == Some(target)
            {
                self.event(id, phase, point);
                scene.pointer_move(Some(start), font)?;
                scene.mouse(true, font)?;
                scene.mouse(false, font)?;
                return Ok(true);
            }
        }
        let captured = self.event(id, phase, point);
        if captured
            && phase == TouchPhase::Started
            && self.stick == Some(id)
            && mouse_free
            && self.layout.is_some_and(|l| l.mode == Mode::Town)
            && let Some(p) = point
            && let Some(target) = scene.town_target_at(p)
        {
            self.town_tap = Some((p, target));
            self.motion = None;
        }
        Ok(captured)
    }

    /// 捕获以触点编号为单位。其他手指既不接管摇杆，也不释放已有按钮。
    pub fn event(&mut self, id: u64, phase: TouchPhase, point: Option<[i32; 2]>) -> bool {
        if self.blocked {
            return false;
        }
        let Some(layout) = self.layout else {
            return false;
        };
        if self.stick == Some(id) {
            match phase {
                TouchPhase::Ended | TouchPhase::Cancelled => {
                    self.stick = None;
                    self.motion = None;
                }
                _ => {
                    if let Some(p) = point {
                        self.motion = motion(p, layout.center);
                    }
                }
            }
            return true;
        }
        if let Some(i) = self.buttons.iter().position(|owner| *owner == Some(id)) {
            if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                self.buttons[i] = None;
                if phase == TouchPhase::Cancelled {
                    self.taps[i] = false;
                }
            }
            return true;
        }
        let (TouchPhase::Started, Some(p)) = (phase, point) else {
            return false;
        };
        if hit(p, layout.center, SIZE) {
            if self.stick.is_none() {
                self.stick = Some(id);
                self.stick_start = p;
                self.motion = motion(p, layout.center);
            }
            return true;
        }
        for (i, size) in BUTTON_SIZES.into_iter().enumerate() {
            if layout.icon(i).is_some() && hit(p, layout.buttons[i], size) {
                if self.buttons[i].is_none() {
                    self.buttons[i] = Some(id);
                    self.button_starts[i] = p;
                    // Android 可以在两次逻辑采样之间交付一次完整的轻点。
                    self.taps[i] = true;
                }
                return true;
            }
        }
        false
    }

    /// 同时保留长按和一帧内的短按；取消事件不产生按下沿。
    pub fn sample(&mut self) -> Input {
        let pending = std::mem::take(&mut self.taps);
        Input {
            stick: self
                .motion
                .map(|(index, run, _)| StickDirection::new(index, run)),
            buttons: std::array::from_fn(|i| self.buttons[i].is_some() || pending[i]),
        }
    }

    /// 页面每帧只复制按键快照，图像只在首次显示时解码。
    pub fn overlay(&mut self) -> Result<Option<Overlay>> {
        let Some(layout) = self.layout else {
            return Ok(None);
        };
        if self.art.is_none() {
            self.art = Some(Rc::new(art::Art::load()?));
        }
        Ok(Some(Overlay {
            layout,
            art: self.art.as_ref().unwrap().clone(),
            motion: self.motion,
            pressed: self.buttons.map(|o| o.is_some()),
        }))
    }

    /// 自动化只记录控件逻辑状态，不保留设备触点编号。
    pub fn inspect(&self) -> Option<serde_json::Value> {
        let l = self.layout?;
        let button = |i| l.icon(i).map(|_| l.buttons[i]);
        Some(serde_json::json!({
            "center":l.center,"attack":button(0),"jump":button(1),"skill":button(2),
            "blocked":self.blocked,
            "pressed":self.buttons.map(|o|o.is_some()),"job":l.icon(0),
            "index":self.motion.map(|m|m.0),
            "mode":match self.motion {None=>"idle",Some((_,true,_))=>"run",_=>"walk"},
        }))
    }
}

pub(crate) struct Overlay {
    layout: Layout,
    art: Rc<art::Art>,
    motion: Option<(u8, bool, f32)>,
    pressed: [bool; 3],
}

impl Overlay {
    /// 底盘和按键参与普通画布录制，沿用同一视口、裁剪与局部刷新。
    pub fn draw(&self, canvas: &mut Canvas) {
        self.art
            .stick(canvas, self.layout.center, SIZE, self.motion);
        for (i, d) in BUTTON_SIZES.into_iter().enumerate() {
            if let Some(icon) = self.layout.icon(i) {
                self.art
                    .button(canvas, self.layout.buttons[i], d, icon, self.pressed[i]);
            }
        }
    }
}

#[derive(Default, Clone, Copy)]
pub(crate) struct Input {
    pub stick: Option<StickDirection>,
    buttons: [bool; 3],
}
impl Input {
    /// 借用既有第二输入设备及玩家当前键位，触屏松开不改动真实键盘的扫描码。
    pub fn bind(self, ctx: &mut BindingInputContext, bindings: &CharacterInputBindings) {
        if self.stick.is_none() && !self.buttons.contains(&true) || !ctx.primary.window_active {
            ctx.secondary = None;
            return;
        }
        let device = ctx.secondary.get_or_insert_with(Default::default);
        device.current_scan_codes.clear();
        let mut press = |logical: LogicalKey| {
            if let Some(binding) = bindings.keys.get(&(logical as i32)) {
                device.set_key(binding.key, true);
            }
        };
        for (down, action) in self.buttons.into_iter().zip(ACTIONS) {
            if down {
                press(action);
            }
        }
        if let Some(stick) = self.stick {
            for direction in stick.directions() {
                press(match direction {
                    MovementDirection::Up => LogicalKey::Up,
                    MovementDirection::Down => LogicalKey::Down,
                    MovementDirection::Left => LogicalKey::Left,
                    MovementDirection::Right => LogicalKey::Right,
                    MovementDirection::Stopped => continue,
                });
            }
        }
    }
}

/// 非战斗控件维持一个主触点。拖出或取消时，仍让原窗口收到释放事件。
pub(crate) fn pointer(
    finger: &mut Option<u64>,
    scene: &mut Scene,
    font: &mut Font,
    id: u64,
    phase: TouchPhase,
    pos: Option<[i32; 2]>,
) -> Result<bool> {
    match phase {
        TouchPhase::Started if finger.is_none() && pos.is_some() => {
            scene.pointer_move(pos, font)?;
            scene.mouse(true, font)?;
            *finger = Some(id);
        }
        TouchPhase::Moved if *finger == Some(id) => scene.pointer_move(pos, font)?,
        TouchPhase::Ended | TouchPhase::Cancelled if *finger == Some(id) => {
            *finger = None;
            scene.pointer_move(
                if phase == TouchPhase::Cancelled {
                    None
                } else {
                    pos
                },
                font,
            )?;
            scene.mouse(false, font)?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}
