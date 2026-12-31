//! 原 CNCommandChecker（虚表 0xD0A68C）的历史、指令匹配与优先级。
use crate::global::input::GetKeyxEnable;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct STKeyHistoryUnit {
    pub key: i32,
    pub pressed_at_ms: i32,
    pub duration_ms: i32,
    pub down: bool,
    pub changed: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct STKeyCommandUnit {
    pub keys: Vec<i32>,
    pub hold_ms: i32,
    pub interval_ms: i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[repr(u8)]
pub enum KeyTrigger {
    Down = 0,
    DownOnce = 1,
    Up = 2,
    UpOnce = 3,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyCommand {
    pub units: Vec<STKeyCommandUnit>,
    pub required_held_keys: Vec<i32>,
    pub trigger: KeyTrigger,
    pub state: u8,
    pub enabled: bool,
}
impl KeyCommand {
    // 0xB46990 的按键状态仍按原字节供探针读写，禁用时的锁存不占用指令优先级。
    const IDLE: u8 = 0;
    const MATCHED: u8 = 1;
    const LATCHED: u8 = 2;
    const DISABLED_LATCH: u8 = 3;

    /// 失学、变身或更高优先级指令占用时，只清除本条指令的匹配状态。
    pub(crate) fn reset_match(&mut self) {
        self.state = Self::IDLE;
    }

    /// 原 0x566910：清空指令，缺省为 DOWN_ONCE、状态零且允许匹配。
    pub fn new() -> Self {
        Self {
            units: Vec::new(),
            required_held_keys: Vec::new(),
            trigger: KeyTrigger::DownOnce,
            state: Self::IDLE,
            enabled: true,
        }
    }
    /// 原 0x91E4C7 指令分支；& 将此前按键保存为按住前置条件，逗号/!/\u007e 分别设置 300/150/1000 毫秒。
    pub fn parse(tokens: &[String], key_indexes: &BTreeMap<String, i32>) -> Result<Self> {
        let text = tokens.join(" ");
        let bytes = text.as_bytes();
        let mut at = 0;
        let mut result = Self::new();
        let mut unit = STKeyCommandUnit {
            keys: Vec::new(),
            hold_ms: 0,
            interval_ms: 300,
        };
        while at < bytes.len() {
            match bytes[at] {
                b' ' | b'\t' | b'\r' | b'\n' => at += 1,
                b'(' => {
                    let end = text[at + 1..].find(')').context("unclosed command key")? + at + 1;
                    let key = key_indexes
                        .get(&text[at + 1..end])
                        .context("unknown command key")?;
                    unit.keys.push(*key);
                    at = end + 1;
                }
                b'`' => {
                    let end = text[at + 1..]
                        .find('`')
                        .context("unclosed command trigger")?
                        + at
                        + 1;
                    result.trigger = match &text[at + 1..end] {
                        "DOWN" => KeyTrigger::Down,
                        "DOWN_ONCE" => KeyTrigger::DownOnce,
                        "UP" => KeyTrigger::Up,
                        "UP_ONCE" => KeyTrigger::UpOnce,
                        _ => bail!("unknown command trigger"),
                    };
                    at = end + 1;
                }
                b'&' | b',' | b'!' | b'~' => {
                    if bytes[at] == b'&' {
                        result.required_held_keys.clone_from(&unit.keys);
                    } else {
                        unit.interval_ms = match bytes[at] {
                            b'!' => 150,
                            b'~' => 1000,
                            _ => 300,
                        };
                        if !unit.keys.is_empty() {
                            result.units.push(unit.clone());
                        }
                    }
                    unit = STKeyCommandUnit {
                        keys: Vec::new(),
                        hold_ms: 0,
                        interval_ms: 300,
                    };
                    at += 1;
                }
                b'0'..=b'9' | b'-' | b'+' => {
                    let start = at;
                    at += 1;
                    while at < bytes.len() && bytes[at].is_ascii_digit() {
                        at += 1;
                    }
                    unit.hold_ms = text[start..at].parse()?;
                }
                _ => bail!("unknown command token at byte {at}"),
            }
        }
        if !unit.keys.is_empty() {
            result.units.push(unit);
        }
        Ok(result)
    }
    /// 原 0xB472E0 查询只接受状态 1；状态 2 是按住后的锁存，不能作为第二次触发。
    pub fn matched(&self) -> bool {
        GetKeyxEnable(self) && self.state == Self::MATCHED
    }
    /// 原 0xB46990：使用公共历史匹配整条指令，包含按住、松开、一次触发与锁存生命周期。
    pub fn evaluate(&mut self, history: &[STKeyHistoryUnit], now_ms: i32) {
        if !GetKeyxEnable(self) && self.state == Self::IDLE {
            return;
        }
        let Some(last_unit) = self.units.last() else {
            self.reset_match();
            return;
        };
        let Some(last_history) = history.last() else {
            self.reset_match();
            return;
        };
        let down = |key| {
            history
                .iter()
                .rev()
                .find(|v| v.key == key)
                .is_some_and(|v| v.down)
        };
        let last_keys_held = || last_unit.keys.iter().all(|key| down(*key));
        if self.state == Self::MATCHED {
            match self.trigger {
                KeyTrigger::Down => {
                    if !last_keys_held() {
                        self.reset_match();
                    }
                    return;
                }
                KeyTrigger::DownOnce => {
                    self.state = if last_keys_held() {
                        if GetKeyxEnable(self) { Self::LATCHED } else { Self::DISABLED_LATCH }
                    } else {
                        Self::IDLE
                    };
                    return;
                }
                KeyTrigger::Up => {
                    if last_history.down {
                        self.reset_match();
                    }
                    return;
                }
                KeyTrigger::UpOnce => {
                    self.reset_match();
                    return;
                }
            }
        }
        if matches!(self.state, Self::LATCHED | Self::DISABLED_LATCH) {
            if !GetKeyxEnable(self) {
                self.state = Self::DISABLED_LATCH;
            }
            if self.trigger == KeyTrigger::DownOnce && !last_keys_held() {
                self.reset_match();
            }
            return;
        }
        if !self.required_held_keys.iter().all(|key| down(*key)) {
            return;
        }
        let can_trigger = match self.trigger {
            KeyTrigger::Down => last_history.down,
            KeyTrigger::DownOnce => {
                last_history.down && (last_unit.hold_ms != 0 || last_history.changed)
            }
            KeyTrigger::Up => !last_history.down,
            KeyTrigger::UpOnce => !last_history.down && last_history.changed,
        };
        if !can_trigger {
            return;
        }
        let mut end = history.len();
        let mut next_pressed_at = 0_i32;
        for unit in self.units.iter().rev() {
            let count = unit.keys.len();
            if count == 0 || end < count {
                return;
            }
            let group = &history[end - count..end];
            if !unit
                .keys
                .iter()
                .all(|key| group.iter().any(|v| v.key == *key))
            {
                return;
            }
            let last_pressed_at = group[count - 1].pressed_at_ms;
            if unit.hold_ms == 0 && last_pressed_at.wrapping_sub(group[0].pressed_at_ms) > 100 {
                return;
            }
            let released_at = group.iter().fold(now_ms, |earliest, v| {
                earliest.min(v.pressed_at_ms.wrapping_add(v.duration_ms))
            });
            let interval_start = if unit.hold_ms < 1 {
                last_pressed_at
            } else {
                released_at
            };
            if interval_start.wrapping_add(unit.interval_ms) < next_pressed_at
                || released_at.wrapping_sub(last_pressed_at) < unit.hold_ms
            {
                return;
            }
            end -= count;
            next_pressed_at = last_pressed_at;
        }
        self.state = Self::MATCHED;
    }
    /// 原 0xB46D90：较长序列优先；同一序列再比较按住时长、间隔和额外按住条件。
    fn precedes(&self, other: &Self) -> bool {
        if self.units.len() != other.units.len() {
            return self.units.len() > other.units.len();
        }
        let mut hold_priority = None;
        let mut interval_priority = None;
        for (a, b) in self.units.iter().zip(&other.units).rev() {
            if a.keys.len() != b.keys.len() || !a.keys.iter().all(|key| b.keys.contains(key)) {
                return false;
            }
            if hold_priority.is_none() && a.hold_ms != b.hold_ms {
                hold_priority = Some(a.hold_ms > b.hold_ms);
            }
            if interval_priority.is_none() && a.interval_ms != b.interval_ms {
                interval_priority = Some(a.interval_ms < b.interval_ms);
            }
        }
        if self.required_held_keys.len() != other.required_held_keys.len() {
            return self.required_held_keys.len() > other.required_held_keys.len();
        }
        hold_priority.or(interval_priority).unwrap_or(false)
    }
}
impl Default for KeyCommand {
    /// 与原初始化函数一致，不为未声明技能填充按键。
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct CNCommandChecker {
    pub history: Vec<STKeyHistoryUnit>,
    pub commands: Vec<KeyCommand>,
    order: Vec<usize>,
    keys: BTreeSet<i32>,
    maximum_history_ms: i32,
    last_update_ms: Option<i32>,
    #[serde(skip)]
    attack_presses: i32,
}
impl CNCommandChecker {
    /// 直接消费完整 PVF 内的 RDARKeyIndex.dat，不在公共输入层硬编码职业键编号。
    pub fn from_key_index(raw: &[u8]) -> Result<Self> {
        Ok(Self::new(
            dnf_pvf::skill::command_key_indexes(raw)?.into_values(),
        ))
    }
    /// 原 0x407740/0xB471E0：历史初始保留 10000 毫秒；逻辑键从同版本索引表提供。
    pub fn new(keys: impl IntoIterator<Item = i32>) -> Self {
        Self {
            history: Vec::new(),
            commands: Vec::new(),
            order: Vec::new(),
            keys: keys.into_iter().collect(),
            maximum_history_ms: 10000,
            last_update_ms: None,
            attack_presses: 0,
        }
    }
    /// 原 0xB476C0：将指令按复杂度插入，并扩大历史保留时间；返回稳定句柄而非排序下标。
    pub fn register(&mut self, command: KeyCommand) -> usize {
        let duration = command.units.iter().fold(0_i32, |total, u| {
            total
                .wrapping_add(u.interval_ms)
                .wrapping_add(u.hold_ms.wrapping_mul(2))
        });
        self.maximum_history_ms = self.maximum_history_ms.max(duration);
        let before = self
            .order
            .iter()
            .position(|index| command.precedes(&self.commands[*index]))
            .unwrap_or(self.order.len());
        let handle = self.commands.len();
        self.commands.push(command);
        self.order.insert(before, handle);
        handle
    }
    /// 原 0xB47350/0xB47290：每帧先更新所有键的按住历史，再按优先级只允许首个匹配或锁存的指令。
    pub fn update(&mut self, now_ms: i32, pressed: &BTreeSet<i32>) -> Result<()> {
        ensure!(
            self.last_update_ms
                .is_none_or(|last| now_ms.wrapping_sub(last) >= 0),
            "command clock moved backwards"
        );
        self.last_update_ms = Some(now_ms);
        let expired = self
            .history
            .iter()
            .take_while(|v| {
                !v.down && v.pressed_at_ms.wrapping_add(self.maximum_history_ms) < now_ms
            })
            .count();
        self.history.drain(..expired);
        for record in &mut self.history {
            record.changed = false;
            if record.down {
                record.duration_ms = now_ms.wrapping_sub(record.pressed_at_ms);
            }
        }
        for key in &self.keys {
            let previous = self
                .history
                .iter_mut()
                .rev()
                .find(|v| v.key == *key && v.down);
            match (pressed.contains(key), previous) {
                (false, Some(record)) => {
                    record.down = false;
                    record.changed = true;
                }
                (true, None) => {
                    // B47535 在插入新的攻击按键历史后加一。长按与指令匹配次数不影响该值。
                    if *key == crate::character::input::LogicalKey::Attack as i32 {
                        self.attack_presses = self.attack_presses.wrapping_add(1);
                    }
                    self.history.push(STKeyHistoryUnit {
                        key: *key,
                        pressed_at_ms: now_ms,
                        duration_ms: 0,
                        down: true,
                        changed: true,
                    });
                }
                _ => {}
            }
        }
        let mut claimed = false;
        for handle in &self.order {
            let command = &mut self.commands[*handle];
            if claimed {
                command.reset_match();
            } else {
                command.evaluate(&self.history, now_ms);
                claimed = matches!(command.state, KeyCommand::MATCHED | KeyCommand::LATCHED);
            }
        }
        Ok(())
    }
    /// 原 0xB46720：once 查询最新同键记录的本帧变化位，系统重复按键不会生成新记录。
    pub fn key_down(&self, key: i32, once: bool) -> bool {
        self.history
            .iter()
            .rev()
            .find(|v| v.key == key)
            .is_some_and(|v| v.down && (!once || v.changed))
    }
    /// 原 B465F0：从最新历史逆序找仍按住的候选键，松开新方向后可恢复旧的相反方向。
    pub fn newest_held_key(&self, keys: &[i32]) -> Option<i32> {
        self.history
            .iter()
            .rev()
            .find(|record| record.down && keys.contains(&record.key))
            .map(|record| record.key)
    }
    /// 原 0xB46850：没有该键历史时，持续松开查询为真，一次松开查询为假。
    pub fn key_up(&self, key: i32, once: bool) -> bool {
        self.history
            .iter()
            .rev()
            .find(|v| v.key == key)
            .map_or(!once, |v| !v.down && (!once || v.changed))
    }
    /// 52D3F0 取本机角色自上次提交以来的攻击按下次数，52DC50 归零。
    pub fn take_attack_presses(&mut self) -> i32 {
        std::mem::take(&mut self.attack_presses)
    }

    /// 入图、离图和失焦交接时清理公共历史与指令锁存，避免旧场景输入进入新对象。
    pub fn clear(&mut self) {
        self.history.clear();
        self.attack_presses = 0;
        self.last_update_ms = None;
        for command in &mut self.commands {
            command.reset_match();
        }
    }
}
