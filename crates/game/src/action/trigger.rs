//! AF6032 和 AFBAA0 的触发器地址。额外动作和当前 ACT 可指向同一份开关。
use super::*;
use std::{collections::HashMap, sync::Arc};

/// 顺序沿用 43EED0 的额外 ACT 表，空槽与无触发器的动作不同。
pub(crate) type CustomActions = Arc<[Option<Vec<bool>>]>;
#[derive(Default, Clone)]
pub struct TriggerScene {
    pub(crate) custom: HashMap<Key, CustomActions>,
    pub(crate) saved: HashMap<Key, BTreeMap<i32, Key>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TriggerAction {
    Current,
    Custom(usize),
    Attack(usize),
    Damage(usize),
    Move,
    Stay,
    Sit,
    Down,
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
    ) -> Result<Command> {
        let slot = Self::parse(d, fields, i)?;
        let op = next(fields, i)?;
        let enabled = if op.tag == "[RESET]" {
            None
        } else {
            Some(switch(op)?)
        };
        Ok(Command::Trigger(slot, enabled))
    }
    /// 额外动作只有建立实例后才可访问，不能用当前动作的触发器数验证其下标。
    pub(super) fn check(self, count: usize) -> Result<()> {
        ensure!(
            self.action != TriggerAction::Current || self.index < count,
            "invalid trigger index"
        );
        Ok(())
    }
    /// B0034C 直接查询本 ACT。B005ED、B00611 对空动作和越界一律移除候选，OFF 也不能通过。
    pub(super) fn filter(
        self,
        enabled: bool,
        flags: &TriggerFlags,
        timers: &[(bool, usize, i32)],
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
