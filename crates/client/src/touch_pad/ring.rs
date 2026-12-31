//! 四向技能环和独立技能键只持有触点和快捷槽编号。角色端负责按键仲裁、施放、消耗、蓄力和中断。
use dnf_game::global::skill::GetSkill;
use dnf_game::{
    character::input::CharacterInputBindings,
    input::{KEYBOARD_SCAN_CODES, KeyboardState},
    jobs::player::PlayerCharacter,
};
use dnf_protocol::skill::QUICK_SLOTS;
use dnf_pvf::character::TextValue;
use std::rc::Rc;
use crate::window::TouchPhase;

// 移动端触控与布局.md 中确认的选择距离、回中距离、换向夹角和可换向时间。
pub(super) const WHEELS: usize = 3;
pub(super) const GROUPS: usize = WHEELS + QUICK_SLOTS.len();

const ENTER: f32 = 0.155;
const LEAVE: f32 = 0.115;
const HALF_ANGLE: f32 = 52.;
pub(super) const HOLD_MS: i32 = 145;

#[derive(Clone)]
pub(crate) struct Slot {
    /// 账号键位表内普通六键、扩展六键的顺序，独立于环上的摆放位置。
    pub index: u8,
    pub id: i32,
    pub name: Option<Rc<TextValue>>,
    pub icons: Rc<[(String, i32); 2]>,
    pub mp: i32,
    pub duration_ms: i32,
    pub remaining_ms: i32,
    pub reason: Option<&'static str>,
    pub charge: bool,
    active: bool,
    progress: f32,
}

#[derive(Clone, Default)]
pub(crate) struct Group {
    /// 从上方开始按顺时针顺序排列。
    pub slots: [Option<Slot>; 4],
    pub geometry: [i32; 3],
    pub pressed: bool,
    pub selected: Option<usize>,
    pub locked: bool,
    pub progress: f32,
    pub full: bool,
}

#[derive(Clone, Copy)]
struct Capture {
    id: u64,
    start: [i32; 2],
    selected_at: i32,
    eligible: bool,
    sent: bool,
    active: bool,
}

#[derive(Clone, Default)]
pub(crate) struct Rings {
    groups: [Group; GROUPS],
    owners: [Option<Capture>; GROUPS],
    /// 松手后仍保留一帧轻点，窗口遮挡和技能换位时可以按组撤回。
    taps: [Option<(usize, [i32; 2])>; GROUPS],
    count: usize,
    now: i32,
    feedback: Option<bool>,
}

/// 两次采样间松开又重按时，只清除触屏这一键的旧按住记录，保留真实键盘的同键抑制。
pub(super) fn bind(
    bits: u16,
    pressed: u16,
    device: &mut KeyboardState,
    bindings: &CharacterInputBindings,
) {
    for (i, key) in bindings.shortcuts.iter().enumerate() {
        if bits & (1 << i) != 0 {
            if pressed & (1 << i) != 0
                && let Some(scan) = KEYBOARD_SCAN_CODES.get(*key as usize)
            {
                device.previous_scan_codes.remove(scan);
            }
            device.set_key(*key, true);
        }
    }
}

/// 初次按下位置是原点。已选方向有额外容差，手指越过原圆周后仍允许换向。
pub(super) fn sector(
    start: [i32; 2],
    point: [i32; 2],
    size: i32,
    old: Option<usize>,
) -> Option<usize> {
    let dx = point[0] as f32 - start[0] as f32;
    let dy = point[1] as f32 - start[1] as f32;
    let radius = dx.hypot(dy);
    let threshold = if old.is_some() { LEAVE } else { ENTER };
    if radius < size as f32 * threshold {
        return None;
    }
    let dots = [-dy, dx, dy, -dx];
    if let Some(i) = old
        && dots[i] >= radius * dnf_game::global::math::Cos(dnf_game::global::math::ToRadian(HALF_ANGLE))
    {
        return old;
    }
    let angle = dnf_game::global::math::Atan2(dx, -dy) / std::f32::consts::FRAC_PI_2;
    Some((angle.round() as i32).rem_euclid(4) as usize)
}

/// 只有快捷栏记录能成为环内入口。关闭扩展栏时仍按排布寻找普通栏技能，不压缩空位。
fn skill_id(player: &PlayerCharacter, extended: bool, index: u8) -> Option<i32> {
    if !extended && index >= 6 {
        return None;
    }
    let slot = *QUICK_SLOTS.get(usize::from(index))?;
    player
        .runtime
        .skill_input
        .entries
        .get(usize::from(slot))
        .copied()
        .flatten()
}

/// 复用技能栏的图标、名称、冷却和角色修正后的 MP。只刷新可变值，静态图标路径不逐帧分配。
fn refresh(
    slot: &mut Option<Slot>,
    player: &mut PlayerCharacter,
    index: u8,
    id: Option<i32>,
) -> bool {
    let Some(id) = id else { return slot.take().is_some() };
    let status = player.shortcut_status(id, usize::from(index));
    let Some(skill) = GetSkill(&player.runtime.skills, id) else {
        return slot.take().is_some();
    };
    let Some(icons) = &skill.data.icons else {
        return slot.take().is_some();
    };
    let id = skill.index;
    let changed = slot.as_ref().is_none_or(|s| (s.index, s.id) != (index, id));
    if changed {
        *slot = None;
    }
    let value = slot.get_or_insert_with(|| Slot {
        index,
        id,
        name: skill.data.description.name.clone().map(Rc::new),
        icons: Rc::new(icons.clone()),
        mp: 0,
        duration_ms: 0,
        remaining_ms: 0,
        reason: None,
        charge: false,
        active: false,
        progress: 0.,
    });
    value.duration_ms = skill.cool_time_duration_ms;
    value.remaining_ms = skill.remaining_cool_time(player.runtime.resources.now_ms).max(0);
    value.mp = status.mp;
    value.reason = status.reason;
    value.charge = status.hold.is_some();
    value.active = status.hold.is_some_and(|h| h.active);
    value.progress = status.hold.map_or(0., |h| h.progress);
    changed
}

impl Group {
    /// 根据本次选中方向读取真实槽，不在技能之间共享冻结的消耗数值。
    fn choice(&self) -> Option<&Slot> {
        self.slots[self.selected?].as_ref()
    }

    /// 释放仅更改本地输入，不撤销已进入的角色状态。
    fn release(&mut self) {
        self.pressed = false;
        self.selected = None;
        self.locked = false;
        self.progress = 0.;
        self.full = false;
    }
}

impl Rings {
    /// 战斗界面只遍历到最后一项已启用的环或独立键。
    pub(crate) fn groups(&self) -> &[Group] {
        &self.groups[..self.count]
    }

    /// 编排面板需要访问所有位置，包括空槽。
    pub(crate) fn all_groups(&self) -> &[Group; GROUPS] {
        &self.groups
    }

    /// 布局或角色切换时销毁上个角色的触点、静态技能资料和未提交按键。
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// 窗口只抢占自身覆盖的触点起点。被盖住的短按也不得在关闭窗口后重新发出。
    pub(crate) fn restrict(&mut self, blocked: bool, covered: &impl Fn([i32; 2]) -> bool) {
        for i in 0..GROUPS {
            if self.owners[i].is_some_and(|o| blocked || covered(o.start)) {
                self.owners[i] = None;
                self.groups[i].release();
                self.feedback = None;
            }
            if self.taps[i].is_some_and(|(_, start)| blocked || covered(start)) {
                self.taps[i] = None;
            }
        }
        if blocked {
            self.feedback = None;
        }
    }

    /// 同一个角色实例提供快捷槽、状态计时、技能修正和材料，查询不会调用 use_skill。
    pub(crate) fn sync(
        &mut self,
        player: &mut PlayerCharacter,
        extended: bool,
        order: [u8; 12],
        geometry: [[i32; 3]; GROUPS],
    ) {
        self.count = 1;
        for (i, group) in self.groups.iter_mut().enumerate() {
            let mut changed = group.geometry != geometry[i];
            group.geometry = geometry[i];
            for (d, slot) in group.slots.iter_mut().enumerate() {
                // 同一个快捷槽只归一处所有。独立键沿用第一个方向的按压、冷却和蓄力状态。
                let pos = if i < WHEELS {
                    let pos = i * 4 + d;
                    if geometry[WHEELS + pos][2] > 0 {
                        changed |= slot.take().is_some();
                        continue;
                    }
                    pos
                } else if d == 0 && group.geometry[2] > 0 {
                    i - WHEELS
                } else {
                    changed |= slot.take().is_some();
                    continue;
                };
                let index = order[pos];
                let id = skill_id(player, extended, index);
                changed |= refresh(slot, player, index, id);
                if slot.is_some() {
                    self.count = i + 1;
                }
            }
            if changed {
                self.owners[i] = None;
                self.taps[i] = None;
                group.release();
            }
        }
        self.advance(player.runtime.resources.now_ms);
    }

    /// 只在可蓄力的有效槽停留足够长时提交持续按键。进度和中断来自对应职业的真实状态。
    fn advance(&mut self, now: i32) {
        self.now = now;
        for i in 0..self.count {
            let Some(owner) = &mut self.owners[i] else {
                continue;
            };
            let group = &mut self.groups[i];
            let Some(slot) = group.selected.and_then(|d| group.slots[d].as_ref()) else { continue };
            if !group.locked {
                if owner.eligible
                    && slot.charge
                    && slot.reason.is_none()
                    // 已进入可蓄力动作时，重新选中原键立即恢复按住，避免等待期间跨过判定帧。
                    && (slot.active || now.wrapping_sub(owner.selected_at) >= HOLD_MS)
                {
                    group.locked = true;
                } else {
                    continue;
                }
            }
            if !slot.active && owner.active {
                group.release();
                self.owners[i] = None;
                continue;
            }
            owner.active |= slot.active;
            group.progress = slot.progress;
            if group.progress >= 1. && !group.full {
                group.full = true;
                self.feedback = Some(true);
            }
        }
    }

    /// 按下只记录原点，抬手前允许撤选。已发动的蓄力技能一直持有原快捷键到抬手或中断。
    pub(crate) fn event(&mut self, id: u64, phase: TouchPhase, point: Option<[i32; 2]>) -> bool {
        if let Some(i) = self
            .owners
            .iter()
            .position(|o| o.is_some_and(|c| c.id == id))
        {
            let group = &mut self.groups[i];
            let owner = self.owners[i].as_mut().unwrap();
            if i < WHEELS
                && !group.locked
                && phase != TouchPhase::Cancelled
                && let Some(p) = point
            {
                let direction = sector(owner.start, p, group.geometry[2], group.selected);
                if direction != group.selected {
                    group.selected = direction;
                    owner.selected_at = self.now;
                    owner.eligible = group.choice().is_some_and(|s| s.reason.is_none());
                    if owner.eligible {
                        self.feedback.get_or_insert(false);
                    }
                }
            }
            if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                if phase == TouchPhase::Ended
                    && point.is_some()
                    // 跨过锁定阈值与下次采样之间抬手，仍要交付一次短按。
                    && owner.eligible && !owner.sent
                    && group.choice().is_some_and(|s| s.reason.is_none())
                    && let Some(d) = group.selected
                {
                    self.taps[i] = Some((d, owner.start));
                }
                group.release();
                self.owners[i] = None;
            }
            return true;
        }
        let (TouchPhase::Started, Some(p)) = (phase, point) else {
            return false;
        };
        for i in 0..self.count {
            let group = &mut self.groups[i];
            // 保留稀疏槽的编排编号，未绘制的整组空环不捕获战斗触点。
            if group.slots.iter().all(Option::is_none) {
                continue;
            }
            let [x, y, size] = group.geometry;
            if size > 0 && super::hit(p, [x, y], size) {
                if self.owners[i].is_none() {
                    // 独立键按下即提交，冷却中的按压不能在转好时自动发动。
                    let direct = i >= WHEELS;
                    let eligible =
                        direct && group.slots[0].as_ref().is_some_and(|s| s.reason.is_none());
                    group.selected = direct.then_some(0);
                    group.locked = eligible;
                    if eligible {
                        self.feedback.get_or_insert(false);
                    }
                    self.owners[i] = Some(Capture {
                        id,
                        start: p,
                        selected_at: self.now,
                        eligible,
                        sent: false,
                        active: false,
                    });
                    group.pressed = true;
                }
                return true;
            }
        }
        false
    }

    /// 分别返回本帧按住和新按下的快捷槽。两排按键仍交给角色按原顺序仲裁。
    pub(super) fn sample(&mut self) -> (u16, u16) {
        let mut bits = 0;
        let mut pressed = 0;
        for i in 0..self.count {
            let group = &self.groups[i];
            if group.locked
                && let Some(owner) = self.owners[i].as_mut()
                && let Some(slot) = group.choice()
                && (owner.sent || slot.reason.is_none())
            {
                if !owner.sent {
                    pressed |= 1 << slot.index;
                    owner.sent = true;
                }
                bits |= 1 << slot.index;
            }
            if let Some((d, _)) = self.taps[i].take()
                && let Some(slot) = &group.slots[d]
                && slot.reason.is_none()
            {
                bits |= 1 << slot.index;
                pressed |= 1 << slot.index;
            }
        }
        (bits, pressed)
    }

    /// 选择与满蓄各有一次触感，同帧同时发生时优先满蓄。
    pub(crate) fn feedback(&mut self) -> Option<bool> {
        self.feedback.take()
    }

    /// 离屏回放以逻辑坐标和实际快捷槽为准，不暴露平台触点编号。
    pub(crate) fn inspect(&self, direct: bool) -> serde_json::Value {
        use serde_json::json;
        json!(
            self.groups()
                .iter()
                .enumerate()
                .filter(|(i, g)| if direct {
                    *i >= WHEELS && g.slots[0].is_some()
                } else {
                    *i < WHEELS
                })
                .map(|(_, g)| json!({
                    "geometry":g.geometry,"pressed":g.pressed,"selected":g.selected,
                    "locked":g.locked,"progress":g.progress,"full":g.full,
                    "slots":g.slots.each_ref().map(|s|s.as_ref().map(|s|json!({
                        "index":s.index,"id":s.id,"mp":s.mp,"charge":s.charge,
                        "reason":s.reason,"duration_ms":s.duration_ms,"remaining_ms":s.remaining_ms,
                    }))),
                }))
                .collect::<Vec<_>>()
        )
    }
}

#[cfg(test)]
#[path = "ring/at_launcher_grenade_test.rs"]
mod at_launcher_grenade;
#[cfg(test)]
#[path = "ring_test.rs"]
mod tests;
