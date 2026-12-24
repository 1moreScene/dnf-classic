//! AF6032 和 AFBAA0 的触发器地址。额外动作和当前 ACT 可指向同一份开关。
use super::*;
use std::{collections::HashMap, sync::Arc};

/// 顺序沿用 43EED0 的额外 ACT 表，空槽与无触发器的动作不同。
pub(crate) type CustomActions = Arc<[Option<Vec<bool>>]>;
#[derive(Default, Clone)]
pub struct TriggerScene {
    /// 同一帧不同来源的附身对象必须互斥占用目标上的位置，仅在实际存在罗刹时分配。
    pub(crate) rasa:std::sync::OnceLock<Arc<std::sync::Mutex<HashMap<[u16;2],[bool;3]>>>>,
    /// 646CEA 同一场景按创建时间统计冥炎；不按命中目标分组。
    pub(crate) kalla: Vec<(Key, i32)>,
    pub(crate) custom: HashMap<Key, CustomActions>,
    pub(crate) saved: HashMap<Key, BTreeMap<i32, Key>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum TriggerAction {
    Current,
    Custom(usize),
    Attack(usize),
    Damage(usize),
    Move,
    Stay,
    Sit,
    Down,
    Overturn,
    Jump,
    JumpAttack,
}
#[derive(Clone, Copy, Debug)]
pub struct TriggerSlot {
    action: TriggerAction,
    index: usize,
}
impl TriggerSlot {
    /// AF61CC 与 AFBC10 对带下标的动作多读一个整数。无动作名时，首个数值直接指定触发器。
    pub(super) fn parse(d: &Declaration, fields: &[Declaration], i: &mut usize) -> Result<Self> {
        let (action, index) = if d.values.is_empty() {
            let a = next(fields, i)?;
            let n = a.integer(0)?.try_into()?;
            let kind = match a.tag.as_str() {
                "[CUSTOM]" => TriggerAction::Custom(n),
                "[ATTACK]" => TriggerAction::Attack(n),
                "[DAMAGE]" => TriggerAction::Damage(n),
                "[MOVE]" => TriggerAction::Move,
                "[STAY]" => TriggerAction::Stay,
                "[SIT]" => TriggerAction::Sit,
                "[DOWN]" => TriggerAction::Down,
                _ => bail!("unsupported trigger action {}", a.tag),
            };
            let sub = matches!(
                kind,
                TriggerAction::Custom(_) | TriggerAction::Damage(_) | TriggerAction::Attack(_)
            );
            ensure!(
                a.values.len() == 1 + usize::from(sub),
                "invalid trigger arguments"
            );
            (kind, if sub { a.integer(1)?.try_into()? } else { n })
        } else {
            ensure!(d.values.len() == 1, "invalid trigger index");
            (TriggerAction::Current, d.integer(0)?.try_into()?)
        };
        Ok(Self { action, index })
    }
    /// AF620B 的 RESET 是写操作，TRIGGER CHECK 只能查询 ON 或 OFF。
    pub(super) fn command(
        d: &Declaration,
        fields: &[Declaration],
        i: &mut usize,
        reader: Reader,
    ) -> Result<Option<Command>> {
        let slot = Self::parse(d, fields, i)?;
        let op = next(fields, i)?;
        // AF620B 区分大小写，未知开关在 AFA500 结束当前行为组。
        if reader == Reader::Playback && !matches!(op.tag.as_str(), "[ON]" | "[OFF]" | "[RESET]") {
            return Ok(None);
        }
        let enabled = if op.tag == "[RESET]" {
            None
        } else {
            Some(switch(op)?)
        };
        Ok(Some(Command::Trigger(slot, enabled)))
    }
    /// 额外动作只有建立实例后才可访问，不能用当前动作的触发器数验证其下标。
    pub(super) fn check(self, count: usize) -> Result<()> {
        ensure!(
            self.action != TriggerAction::Current || self.index < count,
            "invalid trigger index {} (count {count})", self.index
        );
        Ok(())
    }
    /// B0034C 直接查询本 ACT。B005ED、B00611 对空动作和越界一律移除候选，OFF 也不能通过。
    pub(super) fn filter(
        self,
        enabled: bool,
        flags: &TriggerFlags,
        timers: &[(bool, usize)],
        me: Key,
        group: &mut Vec<&Candidate>,
    ) -> bool {
        match self.action {
            TriggerAction::Current => timers.get(self.index).is_some_and(|t| t.0) == enabled,
            TriggerAction::Custom(n) => {
                group.retain(|o| {
                    let table = if o.key == me {
                        Some(&flags.custom)
                    } else {
                        flags.room.custom.get(&o.key)
                    };
                    table
                        .and_then(|rows| rows.get(n))
                        .and_then(Option::as_ref)
                        .and_then(|row| row.get(self.index))
                        == Some(&enabled)
                });
                true
            }
            // B003E5..B00535 只查 IRDActiveObject 的动作表。现有召唤物只有待机 ANI，没有这些 ACT。
            _ => {
                group.clear();
                true
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct TriggerFlags {
    pub custom: CustomActions,
    current: Option<usize>,
    pub room: Arc<TriggerScene>,
}
impl State {
    /// 7A6B90 和 AE3620 按原动作下标读实例开关。重入只继承开关，次数由新动作初始化。
    pub(crate) fn restore_monster_triggers(&mut self, action: TriggerAction, changes: &TriggerOverrides) {
        if changes.switches.is_empty() {
            return;
        }
        for (index, timer) in self.timers.iter_mut().enumerate() {
            if let Some(value) = changes.switches.get(&(action, index)) {
                timer.0 = *value;
            }
        }
    }

    /// AECB20 的开关属于行为来源。实际选中受体后才写回，不能从帧号推断条件已通过。
    pub(super) fn apply_trigger(
        &mut self,
        slot: TriggerSlot,
        enabled: Option<bool>,
        monster: &mut Option<(TriggerAction, &mut TriggerOverrides)>,
    ) {
        let Some((current, changes)) = monster else {
            self.change_trigger(slot, enabled);
            return;
        };
        let action = if slot.action == TriggerAction::Current { *current } else { slot.action };
        if let Some(value) = enabled {
            changes.switches.insert((action, slot.index), value);
        }
        if action == *current {
            self.change_trigger(TriggerSlot { action: TriggerAction::Current, ..slot }, enabled);
        }
    }

    /// 4ACAE9 逐槽装入额外 ACT。开关属于对象实例，不能改动共享的编译结果。
    pub(crate) fn install_actions<'a>(
        &mut self,
        programs: impl Iterator<Item = Option<&'a Program>>,
    ) {
        self.flags.custom = programs
            .map(|p| p.map(|v| v.triggers.iter().map(|t| !t.disabled).collect()))
            .collect();
    }
    /// 4AAAFE 取已有动作。进入新动作时更新执行次数与时间，保留之前由别的 ACT 写入的开关。
    pub(crate) fn switch_action(
        &mut self,
        target: ActionTarget,
        program: Option<&Program>,
        now: i32,
    ) {
        self.timers = program
            .map(|p| Self::new(p, now).timers)
            .unwrap_or_default();
        self.flags.current = match target {
            ActionTarget::Stand => None,
            ActionTarget::Custom(n) => Some(n),
        };
        if let Some(i) = self.flags.current
            && let Some(Some(row)) = self.flags.custom.get(i)
        {
            for (timer, &enabled) in self.timers.iter_mut().zip(row) {
                timer.0 = enabled;
            }
        }
    }
    /// AE3670 只写 +18。AE36C0 清次数和执行标志，不改变开关及上次计时点。
    pub(crate) fn change_trigger(&mut self, slot: TriggerSlot, enabled: Option<bool>) {
        let custom = match slot.action {
            TriggerAction::Current => self.flags.current,
            TriggerAction::Custom(n) => Some(n),
            _ => return,
        };
        if let (Some(n), Some(value)) = (custom, enabled)
            && let Some(Some(row)) = Arc::make_mut(&mut self.flags.custom).get_mut(n)
            && let Some(flag) = row.get_mut(slot.index)
        {
            *flag = value;
        }
        if custom == self.flags.current
            && let Some(t) = self.timers.get_mut(slot.index)
        {
            match enabled {
                Some(value) => t.0 = value,
                None => t.1 = 0,
            }
        }
    }
}

/// AE3620 读取动作的触发器初值，AE3670 仅修改当前怪物的实例表。
#[derive(Default)]
pub(crate) struct FrameTriggers {
    initial: Vec<bool>,
    rules: Vec<(usize, Trigger, Vec<FrameWrite>)>,
}

enum FrameWrite {
    Trigger(TriggerSlot, Option<bool>),
    ByTarget(bool),
    DirectionToMove(bool),
    DamageCheck(i32),
    Assign(String, Expression),
}

/// 动作间保留开关与变量。进入新动作只清空执行次数。
#[derive(Default)]
pub(crate) struct TriggerOverrides {
    switches: BTreeMap<(TriggerAction, usize), bool>,
    vars: BTreeMap<String, i32>,
    counters: BTreeMap<usize, usize>,
}

impl FrameTriggers {
    /// 复用公共触发器和表达式读取器。只投影自身命令，不能忽略不认识的前置条件。
    pub(crate) fn read(doc: &ActionDocument) -> Result<Self> {
        use selection::Check;
        let mut out = Self::default();
        for (index, fields) in doc.triggers.iter().enumerate() {
            let mut enabled = true;
            for (i, d) in fields.iter().enumerate() {
                if d.tag == "[ENABLE]" {
                    enabled = switch(fields.get(i + 1).context("missing trigger switch")?)?;
                }
            }
            out.initial.push(enabled);
            let Ok(t) = Trigger::parse(fields, Reader::Strict) else {
                continue;
            };
            let mut writes = Vec::new();
            let mut selected = false;
            for step in &t.steps {
                match step {
                    Step::Filter(Check::Z(..) | Check::Speed(2, ..)) if !selected => continue,
                    Step::Behavior(Selector::Me, slots) if slots.len() == 1 => {
                        selected = true;
                        if let Some(body) = doc.behaviors.get(slots[0]) {
                            Self::commands(body, &mut writes)?;
                        }
                    }
                    _ => break,
                }
            }
            if !writes.is_empty() {
                out.rules.push((index, t, writes));
            }
        }
        Ok(out)
    }

    /// AF8831、AF8894 读取方向整数，AF106A 和 AF107D 分别启停累计窗口。
    fn commands(body: &[Declaration], out: &mut Vec<FrameWrite>) -> Result<()> {
        // 与完整执行器共用同一个行为读取器，不能跨过原版已经终止的组继续写开关。
        for command in behavior(body, Reader::Playback)? {
            out.push(match command {
                Command::DamageCheck(ms) => FrameWrite::DamageCheck(ms),
                Command::FaceTarget(v) => FrameWrite::ByTarget(v),
                Command::FaceMovement(v) => FrameWrite::DirectionToMove(v),
                Command::Trigger(dst, value) => FrameWrite::Trigger(dst, value),
                Command::Assign(name, value) => FrameWrite::Assign(name, value),
                _ => continue,
            });
        }
        Ok(())
    }

    /// 7A6B90 按原始动作下标寻址，AE3660 对越界触发器返回假。
    pub(crate) fn enabled(
        &self,
        changes: &TriggerOverrides,
        current: TriggerAction,
        index: usize,
    ) -> bool {
        self.initial
            .get(index)
            .is_some_and(|v| *changes.switches.get(&(current, index)).unwrap_or(v))
    }

    /// 同帧前一个行为能改变下一触发器的开关，帧范围、次数和条件与 State::dispatch 共用语义。
    pub(crate) fn dispatch(
        &self,
        changes: &mut TriggerOverrides,
        facing: &mut dnf_pvf::monster::additional::Facing,
        current: TriggerAction,
        event: Event,
        frame: i32,
        now: i32,
        z: i32,
        vz: f32,
    ) -> Option<i32> {
        use selection::Check;
        if event == Event::Enter {
            changes.counters.clear();
        }
        let mut damage_check = None;
        for (index, t, commands) in &self.rules {
            let count = changes.counters.get(index).copied().unwrap_or_default();
            if !t.matches(event, frame)
                || !self.enabled(changes, current, *index)
                || t.limit.is_some_and(|n| n > 0 && n <= count)
                || !t.tests.iter().all(|v| v.matches(&changes.vars, now))
                || !t
                    .steps
                    .iter()
                    .take_while(|s| matches!(s, Step::Filter(_)))
                    .all(|s| match s {
                        Step::Filter(Check::Z(op, n)) => compare(z, op, *n),
                        Step::Filter(Check::Speed(2, op, n)) => compare(vz, op, *n as f32),
                        _ => false,
                    })
            {
                continue;
            }
            changes.counters.insert(*index, count + 1);
            for command in commands {
                match command {
                    FrameWrite::Assign(name, expr) => {
                        if let Some(v) = expr.value(&changes.vars, now) {
                            changes.vars.insert(name.clone(), v);
                        }
                    }
                    FrameWrite::DamageCheck(ms) => damage_check = Some(*ms),
                    FrameWrite::ByTarget(v) => facing.by_target = *v,
                    FrameWrite::DirectionToMove(v) => facing.movement = i32::from(*v),
                    FrameWrite::Trigger(slot, value) => {
                        let action = if slot.action == TriggerAction::Current {
                            current
                        } else {
                            slot.action
                        };
                        if let Some(value) = value {
                            changes.switches.insert((action, slot.index), *value);
                        } else if action == current {
                            changes.counters.remove(&slot.index);
                        }
                    }
                }
            }
        }
        damage_check
    }

    /// 仅在测试中以单帧驱动不含时钟和高度条件的动作。
    #[cfg(test)]
    pub(crate) fn enter(
        &self,
        changes: &mut TriggerOverrides,
        facing: &mut dnf_pvf::monster::additional::Facing,
        current: TriggerAction,
        frame: usize,
    ) {
        self.dispatch(
            changes,
            facing,
            current,
            Event::Frame(frame),
            frame as i32,
            0,
            0,
            0.,
        );
    }
}
