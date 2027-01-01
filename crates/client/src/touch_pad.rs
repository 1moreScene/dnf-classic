//! 移动端双圈摇杆与动作键。窗口和离屏回放都把触点投影到 480 行画布后再分派。
mod art;
mod context;
mod creature;
mod creature_ring;
pub(crate) use creature::CreatureKey;
mod hints;
pub(crate) use art::decode;
mod editor;
mod paint;
pub(crate) mod ring;
pub(crate) use editor::Settings;
use editor::{Editor, Geometry};
#[cfg(test)]
#[path = "touch_pad/touch_pad_test.rs"]
mod tests;
use crate::{font::Font, scene::Scene};
use anyhow::Result;
use dnf_game::{
    character::{
        input::{CharacterInputBindings, LogicalKey},
        movement::{MovementDirection, StickDirection},
    },
    input::BindingInputContext,
};
use std::{f32::consts::TAU, rc::Rc};
use crate::window::TouchPhase;

// 来自本次确认的 512 像素双圈设计及同一套预览的判定半径。
const SIZE: i32 = 176;
const DEAD: f32 = 32.;
const WALK: f32 = 148.;
const RIM: f32 = 236.;
const TRAVEL: f32 = 165.;

const ACTIONS: [LogicalKey; 4] = [
    LogicalKey::Attack, LogicalKey::Jump, LogicalKey::Skill, LogicalKey::Buff,
];

/// 第二技能键追加在旧布局末尾，避免改变三组技能环和已拆出快捷键的位置编号。
fn button_index(i: usize) -> usize {
    if ACTIONS[i] == LogicalKey::Buff { editor::BUFF } else { i + 1 }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Town,
    Waiting,
    Reserve(u8),
    Battle(u8),
    /// 战场待机时只保留编辑布局的入口，不画、不捕获任何游戏按键。
    Idle,
    /// 休战只接受方向和拾取，不能把技能环的触点带到下一波。
    Pickup(u8),
    /// 付币自救必须从阵亡确认后的新触点开始，抬手才确认。
    Revive(u8),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Layout {
    mode: Mode,
    center: [i32; 2],
    buttons: [[i32; 2]; ACTIONS.len()],
    buff_visible: bool,
}

impl Layout {
    /// 屏幕安全区、可编辑布局与触点判定共用同一套坐标。
    fn placed(mode: Mode, geometry: &Geometry) -> Self {
        Self {
            mode,
            center: geometry.at(0),
            buttons: std::array::from_fn(|i| geometry.at(button_index(i))),
            buff_visible: geometry.size(editor::BUFF) > 0,
        }
    }

    /// 非战斗阶段只显示当前能用的键。拾取、预约和自救沿用职业普攻图标。
    fn icon(self, i: usize) -> Option<u8> {
        match self.mode {
            Mode::Battle(_) if !self.buff_visible && ACTIONS[i] == LogicalKey::Buff => None,
            Mode::Battle(job) => Some([job, 6, 7, 8][i]),
            Mode::Reserve(job) | Mode::Pickup(job) | Mode::Revive(job) if i == 0 => Some(job),
            Mode::Waiting if i == 1 => Some(6),
            _ => None,
        }
    }
}

/// 触点用原图半径判定走跑。滚出底盘时只限制摇球的显示距离。
fn motion([x, y]: [i32; 2], [cx, cy]: [i32; 2], diameter: i32) -> Option<(u8, bool, f32)> {
    let (x, y) = (x as f32 - cx as f32, y as f32 - cy as f32);
    let r = x.hypot(y) * 512. / diameter as f32;
    let i = ((dnf_game::global::math::Atan2(y, x) * 32. / TAU).round() as i32).rem_euclid(32) as u8;
    (r > DEAD).then_some((i, r > WALK, r.min(RIM) * TRAVEL / RIM))
}

/// 仅圆内允许初次捕获。已抓住的摇杆可以拖出圆周。
fn hit([x, y]: [i32; 2], [cx, cy]: [i32; 2], diameter: i32) -> bool {
    (x as f32 - cx as f32).hypot(y as f32 - cy as f32) <= diameter as f32 * 0.5
}

#[derive(Default)]
pub(crate) struct Pad {
    pub enabled: bool,
    pub(crate) settings: Settings,
    pub(crate) rings: ring::Rings,
    context: context::Context,
    creature: Option<creature::Button>,
    editor: Option<Editor>,
    geo: Geometry,
    // 跨画幅自动避让只在布局变化时求解，战斗采样和叠层绘制复用结果。
    fitted: Option<(Geometry, Geometry)>,
    save: bool,
    pulses: [u32; 2],
    layout: Option<Layout>,
    path: String,
    blocked: bool,
    stick: Option<u64>,
    stick_start: [i32; 2],
    town_tap: Option<([i32; 2], crate::town::TownTarget)>,
    motion: Option<(u8, bool, f32)>,
    buttons: [Option<u64>; ACTIONS.len()],
    button_starts: [[i32; 2]; ACTIONS.len()],
    taps: [bool; ACTIONS.len()],
    art: Option<Rc<art::Art>>,
}

impl Pad {
    /// 布局或操控权限变化时撤销捕获，不把旧场景的手势续到新场景。
    pub fn layout(&mut self, next: Option<Layout>) {
        if self.layout != next {
            self.rings.clear();
            self.context = Default::default();
            self.creature = None;
            self.layout = next;
            self.blocked = false;
            self.stick = None;
            self.town_tap = None;
            self.motion = None;
            self.buttons.fill(None);
            self.taps.fill(false);
        }
    }

    /// 同步设置草稿和画面位置，编辑时也预览角色的全部战斗键。
    pub(crate) fn prepare(&mut self, scene: &Scene, mode: Option<Mode>, blocked: bool, job: u8) {
        if mode.is_none() || blocked || self.path != scene.path {
            self.editor = None;
        }
        self.project_controls(scene);
        let next = mode.map(|m| {
            let mode = if self.editing() {
                Mode::Battle(job)
            } else if matches!(m, Mode::Revive(_)) && !scene.touch_war.as_ref()
                .and_then(|war| war.revival)
                .is_some_and(|r| Scene::touch_circle_clear(self.geo.circles[1], r))
            {
                // 自定义普攻键挡住本人报价时只保留直接点框，不能用没有报价的空白区发起购买。
                Mode::Idle
            } else {
                m
            };
            Layout::placed(mode, &self.geo)
        });
        self.sync(scene, next, blocked || self.editing());
    }

    /// HUD 早于触点捕获构建。两处共用当帧画幅和编辑布局，不移动正在使用的摇杆。
    fn project_controls(&mut self, scene: &Scene) {
        self.geo = self.profile().project(scene);
        if !self.editing() {
            if let Some((_, after)) = self.fitted.as_ref().filter(|(before, _)| *before == self.geo) {
                self.geo = *after;
            } else {
                let before = self.geo;
                self.geo.fit();
                self.creature = None;
                self.context.reset_commands();
                self.fitted = Some((before, self.geo));
            }
        }
    }

    /// 记录状态图标和说明需要避开的按键圆，含自定义位置和临时挪动的独立键。
    pub(crate) fn reserve_status_space(&mut self, scene: &mut Scene) {
        if scene.touch_controls
            && (!scene.touch_statuses.is_empty() || !scene.touch_counted_gauges.is_empty()
                || !scene.touch_skill_groups.is_empty() || scene.touch_war.is_some())
        {
            self.project_controls(scene);
            scene.touch_status_controls.extend(
                self.geo.circles.into_iter().filter(|c| c[2] > 0),
            );
            if self.path == scene.path && !self.editing() {
                // 变身时显示的两个指令键和受身提示也能捕获触点。
                scene.touch_status_controls.extend(
                    self.context.commands.iter().flatten().map(|(_, circle)| *circle),
                );
                if let Some(prompt) = &self.context.recovery {
                    scene.touch_status_controls.push(prompt.circle);
                }
                if let Some(button) = self.creature {
                    scene.touch_status_controls.push(button.circle);
                }
            }
        }
    }

    /// 角色技能数据与绘制共享的位置和槽位映射。
    pub(crate) fn ring_layout(&self) -> ([u8; 12], [[i32; 3]; ring::GROUPS]) {
        (
            self.profile().order,
            std::array::from_fn(|i| self.geo.circles[4 + i]),
        )
    }

    /// 仅消费有效换向和满蓄的单次触感事件，不随画面帧数重复。
    pub(crate) fn feedback(&mut self) {
        if let Some(full) = self.rings.feedback()
            && self.settings.buzz
            && !self.blocked
        {
            self.pulses[full as usize] = self.pulses[full as usize].saturating_add(1);
            editor::vibrate(full);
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
        self.rings.restrict(blocked, &covered);
        self.context.restrict(blocked, &covered);
        if let Some(button) = &mut self.creature {
            button.restrict(blocked, &covered);
        }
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
                if i == 0 { self.context.clear_attack(); }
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
        if self.editing() {
            self.edit_touch(id, phase, point);
            return Ok(true);
        }
        if phase == TouchPhase::Started && point.is_some_and(|p| scene.covers_touch_pad(p)) {
            return Ok(false);
        }
        if self.stick == Some(id)
            && let Some((start, target)) = self.town_tap
        {
            let near = point.is_some_and(|p| motion(p, start, self.geo.size(0)).is_none());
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
                let mut finger = None;
                pointer(&mut finger, scene, font, id, TouchPhase::Started, Some(start))?;
                pointer(&mut finger, scene, font, id, TouchPhase::Ended, Some(start))?;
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
        if layout.mode == Mode::Idle {
            return false;
        }
        if matches!(layout.mode, Mode::Reserve(_) | Mode::Revive(_)) {
            // 预约和付币由松开触发。拖出、系统取消及换人均作废，不进入连按或后跳手势。
            let inside = point.is_some_and(|p| hit(p, layout.buttons[0], self.geo.size(1)));
            if self.buttons[0] == Some(id) {
                if !inside || matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                    self.buttons[0] = None;
                    self.taps[0] = inside && phase == TouchPhase::Ended;
                }
                return true;
            }
            if phase == TouchPhase::Started && inside {
                if self.buttons[0].is_none() {
                    self.buttons[0] = Some(id);
                    self.button_starts[0] = point.unwrap();
                }
                return true;
            }
            return false;
        }
        if matches!(layout.mode, Mode::Battle(_))
            && (self.creature.as_mut().is_some_and(|button| button.event(id, phase, point))
                || self.context.event(id, phase, point) || self.rings.event(id, phase, point)) {
            return true;
        }
        if self.stick == Some(id) {
            match phase {
                TouchPhase::Ended | TouchPhase::Cancelled => {
                    self.stick = None;
                    self.motion = None;
                }
                _ => {
                    if let Some(p) = point {
                        self.motion = motion(p, layout.center, self.geo.size(0));
                    }
                }
            }
            return true;
        }
        if let Some(i) = self.buttons.iter().position(|owner| *owner == Some(id)) {
            if i == 0 && self.context.attack_event(
                id, phase, self.button_starts[0], point, self.geo.size(1),
            ) {
                self.taps[0] = true;
            }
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
        if hit(p, layout.center, self.geo.size(0)) {
            if self.stick.is_none() {
                self.stick = Some(id);
                self.stick_start = p;
                self.motion = motion(p, layout.center, self.geo.size(0));
            }
            return true;
        }
        for i in 0..ACTIONS.len() {
            let size = self.geo.size(button_index(i));
            if layout.icon(i).is_some() && hit(p, layout.buttons[i], size) {
                if self.buttons[i].is_none() {
                    self.buttons[i] = Some(id);
                    self.button_starts[i] = p;
                    // Android 可以在两次逻辑采样之间交付一次完整的轻点。
                    self.taps[i] = i != 0 || self.context.start_attack();
                }
                return true;
            }
        }
        false
    }

    /// 地下城死亡时只消费新按下的普攻触点，长按穿过死亡通知不能替玩家扣币。
    pub(crate) fn take_revival_attack(&mut self) -> bool {
        self.layout.is_some_and(|l| matches!(l.mode, Mode::Battle(_) | Mode::Revive(_)))
            && std::mem::take(&mut self.taps[0])
    }

    /// 预约走独立的单次命令，采样设备不能把待战触点当成按住普攻。
    pub(crate) fn take_request_fight(&mut self) -> bool {
        self.layout.is_some_and(|l| matches!(l.mode, Mode::Reserve(_)))
            && std::mem::take(&mut self.taps[0])
    }

    /// 同时保留长按和一帧内的短按；取消事件不产生按下沿。
    pub fn sample(&mut self) -> Input {
        if self.layout.is_some_and(|l| matches!(l.mode, Mode::Reserve(_) | Mode::Revive(_))) {
            return Input::default();
        }
        let pending = std::mem::take(&mut self.taps);
        let (shortcuts, pressed_shortcuts) = self.rings.sample();
        let mut input = Input {
            creature: self.creature.as_mut().is_some_and(creature::Button::sample),
            shortcuts,
            pressed_shortcuts,
            stick: self
                .motion
                .map(|(index, run, _)| StickDirection::new(index, run)),
            buttons: std::array::from_fn(|i| self.buttons[i].is_some() || pending[i]),
            ..Default::default()
        };
        self.context.sample(&mut input);
        input
    }

    /// 页面每帧只复制按键快照，图像只在首次显示时解码。
    pub fn overlay(&mut self) -> Result<Option<Overlay>> {
        let Some(layout) = self.layout.filter(|l| l.mode != Mode::Idle) else {
            return Ok(None);
        };
        if self.art.is_none() {
            self.art = Some(Rc::new(art::Art::load()?));
        }
        Ok(Some(Overlay {
            layout,
            creature: self.creature,
            context: self.context.clone(),
            art: self.art.as_ref().unwrap().clone(),
            geo: self.geo,
            editor: self.editor,
            groups: if matches!(layout.mode, Mode::Battle(_)) {
                if self.editing() {
                    self.rings.all_groups().to_vec()
                } else {
                    self.rings.groups().to_vec()
                }
            } else {
                Vec::new()
            },
            motion: self.motion,
            pressed: self.buttons.map(|o| o.is_some()),
        }))
    }

    /// 自动化只记录控件逻辑状态，不保留设备触点编号。
    pub fn inspect(&self) -> Option<serde_json::Value> {
        let l = self.layout.filter(|l| l.mode != Mode::Idle)?;
        let button = |i| l.icon(i).map(|_| l.buttons[i]);
        Some(serde_json::json!({
            "center":l.center,"attack":button(0),"jump":button(1),"skill":button(2),
            "buff":button(3),"buff_pressed":self.buttons[3].is_some(),"blocked":self.blocked,
            "context":self.context.inspect(),
            "creature":self.creature.map(|button|button.circle),
            "rings":self.rings.inspect(false),"singles":self.rings.inspect(true),"haptic":self.pulses,
            "settings":self.profile(),"editing":self.edit_report(),"circles":self.geo.circles,
            "pressed":&self.buttons.map(|o|o.is_some())[..3],"job":l.icon(0),
            "index":self.motion.map(|m|m.0),
            "mode":match self.motion {None=>"idle",Some((_,true,_))=>"run",_=>"walk"},
        }))
    }
}

pub(crate) struct Overlay {
    layout: Layout,
    creature: Option<creature::Button>,
    context: context::Context,
    art: Rc<art::Art>,
    geo: Geometry,
    editor: Option<Editor>,
    groups: Vec<ring::Group>,
    motion: Option<(u8, bool, f32)>,
    pressed: [bool; ACTIONS.len()],
}

#[derive(Default)]
pub(crate) struct Input {
    creature: bool,
    context: (Option<i32>, bool),
    command: Option<dnf_game::jobs::player::ContextCommand>,
    pub stick: Option<StickDirection>,
    pub(crate) shortcuts: u16,
    // 同一份快照可以持续提供按住状态，首次绑定才交付新触点的按下沿。
    pressed_shortcuts: u16,
    buttons: [bool; ACTIONS.len()],
}
impl Input {
    /// 借用既有第二输入设备及玩家当前键位，触屏松开不改动真实键盘的扫描码。
    pub fn bind(&mut self, ctx: &mut BindingInputContext, bindings: &CharacterInputBindings) {
        let pressed = std::mem::take(&mut self.pressed_shortcuts);
        if (self.stick.is_none() && !self.buttons.contains(&true) && self.shortcuts == 0 && !self.creature)
            || !ctx.primary.window_active
        {
            ctx.secondary = None;
            return;
        }
        let device = ctx.secondary.get_or_insert_with(Default::default);
        device.current_scan_codes.clear();
        ring::bind(self.shortcuts, pressed, device, bindings);
        let mut press = |logical: LogicalKey| {
            if let Some(binding) = bindings.keys.get(&(logical as i32)) {
                device.set_key(binding.key, true);
            }
        };
        if self.creature {
            press(LogicalKey::Creature);
        }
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

mod gesture;
pub(crate) use gesture::Gesture;

/// 轻点沿用城镇目标的抖动范围，开始拖动后不再吸回起点。
#[derive(Clone, Copy)]
pub(crate) enum Contact {
    Tap([i32; 2]),
    Drag,
    Released,
}

impl Contact {
    /// 普通控件共用默认摇杆死区。列表、物品和技能说明由各自的手势判定移动。
    fn point(&mut self, point: [i32; 2]) -> [i32; 2] {
        if let Self::Tap(start) = *self && motion(point, start, SIZE).is_none() {
            return start;
        }
        *self = Self::Drag;
        point
    }
}

/// 窗口系统与回放共用主触点。普通控件的释放坐标保留到本帧业务事件处理完。
pub(crate) fn pointer(
    finger: &mut Option<u64>,
    scene: &mut Scene,
    font: &mut Font,
    id: u64,
    phase: TouchPhase,
    pos: Option<[i32; 2]>,
) -> Result<bool> {
    // 等待期间不把轻点排入桌面鼠标队列，否则回执后会用另一根手指的位置重放。
    if phase == TouchPhase::Started {
        if finger.is_some() || pos.is_none() || !scene.window_focused
            || scene.cursor_action == crate::cursor::CursorAction::Waiting
        {
            return Ok(false);
        }
        scene.contact = None;
    }
    if scene.touch_controls {
        return gesture::pointer(finger, scene, font, id, phase, pos);
    }
    match phase {
        TouchPhase::Started => {
            scene.contact = pos.map(Contact::Tap);
            scene.pointer_move(pos, font)?;
            scene.mouse(true, font)?;
            *finger = Some(id);
        }
        TouchPhase::Moved | TouchPhase::Ended | TouchPhase::Cancelled if *finger == Some(id) => {
            let point = pos.filter(|_| phase != TouchPhase::Cancelled)
                .and_then(|p| scene.contact.as_mut().map(|contact| contact.point(p)));
            scene.pointer_move(point, font)?;
            if phase == TouchPhase::Moved {
                return Ok(true);
            }
            *finger = None;
            scene.mouse(false, font)?;
            scene.contact = Some(Contact::Released);
        }
        _ => return Ok(false),
    }
    Ok(true)
}

#[cfg(test)]
include!("touch_pad_test.rs");
