//! 四向技能环和独立技能键只持有触点和快捷槽编号。角色端负责按键仲裁、施放、消耗、蓄力和中断。
use dnf_game::{
    character::{
        input::CharacterInputBindings,
        player_skill_environment::PlayerSkillEnvironment,
        skill_use::{SkillShortcut, SkillUseEnvironment, SkillUseState},
    },
    input::{KEYBOARD_SCAN_CODES, KeyboardState},
    jobs::player::PlayerCharacter,
    skill::CNRDSkill,
};
use dnf_protocol::skill::QUICK_SLOTS;
use dnf_pvf::character::TextValue;
use std::rc::Rc;
use winit::event::TouchPhase;

// 移动端触控与布局.md 中确认的选择距离、回中距离、换向夹角和可换向时间。
pub(super) const WHEELS: usize = 3;
pub(super) const GROUPS: usize = WHEELS + QUICK_SLOTS.len();

const ENTER: f32 = 0.155;
const LEAVE: f32 = 0.115;
const HALF_ANGLE: f32 = 52.;
const HOLD_MS: i32 = 145;

#[derive(Clone)]
pub(crate) struct Slot {
    /// 账号键位表内普通六键、扩展六键的顺序，独立于环上的摆放位置。
    pub index: u8,
    pub id: i32,
    pub name: Option<Rc<TextValue>>,
    pub icon: Rc<(String, i32)>,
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
        && dots[i] >= radius * HALF_ANGLE.to_radians().cos()
    {
        return old;
    }
    let angle = dx.atan2(-dy) / std::f32::consts::FRAC_PI_2;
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

/// 预览只读取实际库存的首个匹配堆、需求和物品间隔，不提交扣料或触发失败提示。
fn materials(
    env: &mut PlayerSkillEnvironment,
    usage: &SkillUseState,
    skill: &CNRDSkill,
) -> anyhow::Result<bool> {
    if skill.data.consume_items.is_empty() || !env.is_local_player() {
        return Ok(true);
    }
    if env.item_timer_started() && env.item_timer_elapsed_ms() < usage.item_decrease_block_limit_ms
    {
        return Ok(false);
    }
    if usage.has_inventory {
        for (item, count) in env.item_requirements(skill)? {
            if count == 0 {
                continue;
            }
            let item = env.resolve_item(item)?;
            if env
                .find_item(item)
                .is_none_or(|stack| stack.quantity < count as u32)
            {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// 复用技能栏的图标、名称、冷却和角色修正后的 MP。只刷新可变值，静态图标路径不逐帧分配。
fn refresh(
    slot: &mut Option<Slot>,
    player: &mut PlayerCharacter,
    index: u8,
    id: Option<i32>,
) -> bool {
    let Some(id) = id else { return slot.take().is_some() };
    let (action, hold) = player.skill_shortcut(id);
    let Some(skill) = player.runtime.skills.skills.get(&id) else {
        return slot.take().is_some();
    };
    let Some([icon, _]) = &skill.data.icons else {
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
        icon: Rc::new(icon.clone()),
        mp: 0,
        duration_ms: 0,
        remaining_ms: 0,
        reason: None,
        charge: false,
        active: false,
        progress: 0.,
    });
    let env = &mut player.skill_environment;
    let r = &player.runtime;
    let now = r.resources.now_ms;
    let key = env.bindings.shortcuts[index as usize];
    value.duration_ms = skill.cool_time_duration_ms;
    value.remaining_ms = skill.remaining_cool_time(now).max(0);
    // 续按只走原来的按键查询，冷却计时仍按首次发动推进。重用技能才看本段实际消耗。
    let uses_mp = matches!(action, SkillShortcut::Use(options) if options.consume_mp);
    let uses_items = matches!(action, SkillShortcut::Use(options) if options.consume_items);
    let cost = if uses_mp { env.mp_cost(skill) } else { Ok(0) };
    value.mp = cost.as_ref().copied().unwrap_or_default();
    value.reason = if KEYBOARD_SCAN_CODES.get(key as usize).is_none() {
        Some("unbound")
    } else if matches!(action, SkillShortcut::InputOnly) {
        None
    } else if skill.is_in_cool_time(now) {
        Some("cooldown")
    } else if matches!(action, SkillShortcut::Disabled) || cost.is_err() {
        Some("state")
    } else if player.usage.mp.value < value.mp {
        Some("mp")
    } else if skill.limit_count(-1).is_ok_and(|limit| {
        limit > 0
            && player
                .usage
                .use_counts
                .get(&id)
                .copied()
                .unwrap_or_default()
                >= limit
    }) {
        Some("limit")
    } else if uses_items && !materials(env, &player.usage, skill).unwrap_or(false) {
        Some("materials")
    } else {
        None
    };
    value.charge = hold.is_some();
    value.active = hold.is_some_and(|h| h.active);
    value.progress = hold.map_or(0., |h| h.progress);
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
mod tests {
    use super::*;
    use winit::event::TouchPhase::{Cancelled, Ended, Moved, Started};

    /// 仅用触点坐标和槽状态校验手势，不依赖窗口缩放或默认按键。
    fn setup() -> Rings {
        let mut rings = Rings {
            count: 3,
            ..Default::default()
        };
        for (i, g) in rings.groups.iter_mut().enumerate() {
            g.geometry = [100 + i as i32 * 200, 100, 100];
            g.slots = std::array::from_fn(|d| {
                (d != 3).then_some(Slot {
                    index: (4 * i + d) as u8,
                    id: (4 * i + d) as i32,
                    name: None,
                    icon: Default::default(),
                    mp: 0,
                    duration_ms: 0,
                    remaining_ms: 0,
                    reason: (d == 2).then_some("cooldown"),
                    charge: d == 0,
                    active: false,
                    progress: 0.,
                })
            });
        }
        rings
    }

    /// 从偏心处开始，验证选中和撤销距离、对角容差、重复触感及跨槽撤销。
    #[test]
    fn directions() {
        let mut rings = setup();
        assert!(rings.event(1, Started, Some([115, 100])));
        for (p, d, feedback) in [
            ([115, 85], None, None),
            ([115, 84], Some(0), Some(false)),
            ([115, 88], Some(0), None),
            ([115, 89], None, None),
            ([115, 65], Some(0), Some(false)),
            ([138, 80], Some(0), None),
            ([142, 80], Some(1), Some(false)),
            ([135, 76], Some(1), None),
            ([115, 130], Some(2), None),
            ([88, 100], Some(3), None),
        ] {
            assert!(rings.event(1, Moved, Some(p)));
            assert_eq!(rings.groups[0].selected, d);
            assert_eq!(rings.feedback(), feedback);
        }
        assert!(rings.event(1, Ended, Some([88, 100])));
        assert_eq!(rings.sample(), (0, 0));
    }

    /// 约定等待时间前后立即松手都保留按下沿，空槽、冷却和系统取消均无按下沿。
    #[test]
    fn release_or_cancel() {
        for (point, phase, age, expected) in [
            ([100, 100], Ended, 200, 0),
            ([100, 60], Ended, 144, 1),
            ([100, 60], Ended, 145, 1),
            ([100, 60], Cancelled, 155, 0),
            ([150, 100], Ended, 800, 2),
            ([100, 140], Ended, 800, 0),
            ([60, 100], Ended, 800, 0),
        ] {
            let mut r = setup();
            assert!(r.event(10, Started, Some([100, 100])));
            assert!(r.event(10, Moved, Some(point)));
            r.advance(age);
            assert!(r.event(10, phase, Some(point)));
            assert_eq!(r.sample(), (expected, expected));
            assert_eq!(r.sample(), (0, 0));
        }
    }

    /// 三环各自捕获；模态遮挡、蓄力中断和已提交技能进入冷却不会触发第二次按下。
    #[test]
    fn independent_holds() {
        let mut r = setup();
        for (id, x) in [(1, 100), (2, 300), (3, 500)] {
            assert!(r.event(id, Started, Some([x, 100])));
            assert!(r.event(id, Moved, Some([x, 60])));
            assert_eq!(r.feedback(), Some(false));
        }
        r.advance(144);
        assert_eq!(r.sample(), (0, 0));
        r.advance(145);
        assert_eq!(r.sample(), (0x111, 0x111));
        r.restrict(false, &|p| p[0] == 100);
        assert!(r.event(2, Ended, Some([300, 100])));
        assert!(r.event(3, Moved, Some([50, 120])));
        assert_eq!(r.groups[2].selected, Some(0));
        let slot = r.groups[2].slots[0].as_mut().unwrap();
        slot.active = true;
        slot.reason = Some("cooldown");
        slot.progress = 1.;
        r.advance(175);
        assert_eq!(r.feedback(), Some(true));
        assert_eq!(r.sample(), (0x100, 0));
        r.advance(190);
        assert_eq!(r.feedback(), None);
        assert_eq!(r.sample(), (0x100, 0));
        r.groups[2].slots[0].as_mut().unwrap().active = false;
        r.advance(205);
        assert_eq!(r.sample(), (0, 0));
        assert!(!r.event(3, Moved, Some([500, 65])));
        assert!(r.event(4, Started, Some([100, 100])));
        assert!(r.event(4, Ended, Some([132, 100])));
        r.restrict(true, &|_| false);
        assert_eq!(r.sample(), (0, 0));
    }

    /// 保留第三环的原键组，中间空环让出命中区。
    #[test]
    fn sparse_groups() {
        let mut r = setup();
        r.groups[1].slots = Default::default();
        assert!(!r.event(1, Started, Some([300, 100])));
        assert!(r.event(2, Started, Some([500, 100])));
        assert!(r.event(2, Ended, Some([500, 60])));
        assert_eq!(r.sample(), (1 << 8, 1 << 8));
    }

    /// 相邻两帧都有按下时，沿用真实双设备和角色快捷栏仲裁，分别验证松手重按与持续按住。
    #[test]
    fn consecutive_shortcut_presses() -> anyhow::Result<()> {
        use crate::touch_pad::{Input, Pad};
        use dnf_game::input::BindingInputContext;

        let archive = dnf_pvf::Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let mut actor = PlayerCharacter::load_job(&archive, 0, [0.; 3], 0, 0, 60, 0)?;
        let mut keys = CharacterInputBindings::fixed();
        keys.shortcuts.swap(1, 9);
        let mut devices = BindingInputContext::default();
        let mut check = |input: &mut Input, keyboard: bool, expected: &[usize]| {
            devices.primary.set_key(keys.shortcuts[1], keyboard);
            input.bind(&mut devices, &keys);
            keys.sample(&mut devices, &mut actor.runtime, true);
            let slots = &actor.runtime.skill_input;
            let actual: Vec<_> = slots
                .shortcuts_pressed
                .iter()
                .chain(&slots.extended_shortcuts_pressed)
                .enumerate()
                .filter_map(|(i, &pressed)| pressed.then_some(i))
                .collect();
            assert_eq!(actual, expected);
        };
        let mut pad = Pad {
            rings: setup(),
            ..Default::default()
        };
        pad.rings.count = WHEELS + 1;
        pad.rings.groups[WHEELS].geometry = [100, 300, 76];
        pad.rings.groups[WHEELS].slots[0] = pad.rings.groups[0].slots[1].take();
        let point = Some([100, 300]);
        assert!(pad.rings.event(1, Started, point));
        let mut first = pad.sample();
        check(&mut first, false, &[1]);
        check(&mut first, false, &[]);
        check(&mut pad.sample(), false, &[]);
        // 抬手与下一次落指之间没有空帧，触点编号也可能立即复用。
        assert!(pad.rings.event(1, Ended, point));
        assert!(pad.rings.event(1, Started, point));
        check(&mut pad.sample(), false, &[1]);
        assert!(pad.rings.event(1, Ended, point));
        assert!(pad.rings.event(1, Started, point));
        assert!(pad.rings.event(1, Cancelled, point));
        check(&mut pad.sample(), false, &[]);
        // 连续两次轻点、连续两次滑动及同帧多键分别验证两排优先级。
        for _ in 0..2 {
            assert!(pad.rings.event(1, Started, point));
            assert!(pad.rings.event(1, Ended, point));
            check(&mut pad.sample(), false, &[1]);
        }
        for n in 0..3 {
            assert!(pad.rings.event(2, Started, Some([500, 100])));
            assert!(pad.rings.event(2, Ended, Some([540, 100])));
            if n == 2 {
                assert!(pad.rings.event(1, Started, point));
                check(&mut pad.sample(), false, &[1]);
            } else {
                check(&mut pad.sample(), false, &[9]);
            }
        }
        // 真实键盘接手同一键后，触屏再次按下也不能重复产生按下沿。
        check(&mut pad.sample(), true, &[]);
        assert!(pad.rings.event(1, Ended, point));
        assert!(pad.rings.event(1, Started, point));
        check(&mut pad.sample(), true, &[]);
        check(&mut pad.sample(), false, &[]);
        Ok(())
    }

    /// 独立按键与环可以同时捕获，采样前的轻点、取消、冷却和中途遮挡不得重复出招。
    #[test]
    fn direct_and_wheel() {
        let mut r = setup();
        r.count = WHEELS + 1;
        r.groups[WHEELS].geometry = [100, 300, 76];
        r.groups[WHEELS].slots[0] = r.groups[0].slots[1].take();
        let point = Some([100, 300]);
        assert!(r.event(1, Started, point));
        assert!(r.event(1, Ended, point));
        assert_eq!(r.sample(), (2, 2));
        assert_eq!(r.sample(), (0, 0));
        assert!(r.event(1, Started, point));
        assert!(r.event(1, Cancelled, point));
        assert_eq!(r.sample(), (0, 0));
        assert!(r.event(1, Started, point));
        assert!(r.event(2, Started, Some([100, 100])));
        assert!(r.event(2, Moved, Some([100, 60])));
        r.advance(145);
        assert_eq!(r.sample(), (3, 3));
        r.restrict(false, &|p| p[1] == 300);
        assert_eq!(r.sample(), (1, 0));
        r.restrict(true, &|_| false);
        assert_eq!(r.sample(), (0, 0));
        r.groups[WHEELS].slots[0].as_mut().unwrap().reason = Some("cooldown");
        assert!(r.event(1, Started, point));
        r.groups[WHEELS].slots[0].as_mut().unwrap().reason = None;
        r.advance(400);
        assert_eq!(r.sample(), (0, 0));
        assert!(r.event(1, Ended, point));
        assert_eq!(r.sample(), (0, 0));
    }
}
