//! 原 B46FB0 的设备绑定与输入门；位于公共输入层，不绑定职业或动作状态。
use crate::global::input::{IsKey, IsKeyDown};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// 原 nengine::CNInputDirectInputKeyboard 的 BCE900 初始化表，内部编号与扫描码不可混用。
pub const KEYBOARD_SCAN_CODES: [u32; 109] = [
    203, 205, 200, 208, 29, 29, 157, 42, 42, 54, 56, 184, 56, 57, 13, 14, 28, 210, 211, 201, 209,
    199, 207, 78, 12, 55, 1, 39, 52, 51, 181, 15, 58, 74, 53, 82, 79, 80, 81, 75, 76, 77, 71, 72,
    73, 11, 2, 3, 4, 5, 6, 7, 8, 9, 10, 30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24,
    25, 16, 19, 31, 20, 22, 47, 17, 45, 21, 44, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 87, 88,
    183, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 26, 27, 40, 197, 70,
];

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct KeyboardState {
    pub enabled: bool,
    pub window_active: bool,
    pub current_scan_codes: BTreeSet<u32>,
    pub previous_scan_codes: BTreeSet<u32>,
    /// 原第二输入设备 +20 可读取大于等于 109 的扩展按键。
    pub extended_keys: BTreeSet<i32>,
}
impl Default for KeyboardState {
    /// 原 BCE730 将设备允许标记设一并清空当前与上一帧，平台激活状态由窗口显式更新。
    fn default() -> Self {
        Self {
            enabled: true,
            window_active: true,
            current_scan_codes: BTreeSet::new(),
            previous_scan_codes: BTreeSet::new(),
            extended_keys: BTreeSet::new(),
        }
    }
}
impl KeyboardState {
    /// 平台按键经原编号表换成扫描码，失焦期间忽略按下，松开始终有效。
    pub fn set_key(&mut self, index: i32, down: bool) {
        let Some(&scan) = KEYBOARD_SCAN_CODES.get(index as usize) else {
            return;
        };
        if down && self.window_active {
            self.current_scan_codes.insert(scan);
        } else {
            self.current_scan_codes.remove(&scan);
        }
    }
    /// 窗口失焦同时清理按住与上帧状态，重新聚焦不补发丢失的按键。
    pub fn focus(&mut self, focused: bool) {
        self.window_active = focused;
        if !focused {
            self.current_scan_codes.clear();
            self.previous_scan_codes.clear();
        }
    }
    /// 原 BCE810 按当前扫描码状态求按住结果；Rust 边界对负内部编号返回无输入。
    pub fn down(&self, index: i32) -> bool {
        self.enabled
            && self.window_active
            && usize::try_from(index)
                .ok()
                .and_then(|index| KEYBOARD_SCAN_CODES.get(index))
                .is_some_and(|code| self.current_scan_codes.contains(code))
    }
    /// 原 BCE7B0 同时要求当前按住而上一帧未按住，不以系统自动重复事件判定单次按下。
    pub fn down_once(&self, index: i32) -> bool {
        IsKey(self, index) && !self.was_down(index)
    }
    /// 上一帧扫描码供多设备合并边沿使用；负编号和关闭的扩展槽没有对应扫描码。
    pub(crate) fn was_down(&self, index: i32) -> bool {
        KEYBOARD_SCAN_CODES.get(index as usize)
            .is_some_and(|scan| self.previous_scan_codes.contains(scan))
    }
    /// 原 BCEE80 的扩展设备键不受窗口激活检查，只受设备允许标记和编号下界限制。
    pub fn extended_down(&self, index: i32) -> bool {
        self.enabled && index >= 109 && self.extended_keys.contains(&index)
    }
    /// 每次公共帧处理完毕后保存设备快照；历史更新必须先读取本帧的单次按下。
    pub fn finish_frame(&mut self) {
        self.previous_scan_codes
            .clone_from(&self.current_scan_codes);
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct KeyBinding {
    pub kind: i32,
    pub group: i32,
    pub key: i32,
    pub suppressed_until_release: bool,
    /// 仅用于本地触摸发动键的持续查询，不混入键位设置或网络记录。
    #[serde(skip)]
    pub(crate) context_skill: Option<i32>,
}
impl KeyBinding {
    /// 原 B465C0 的普通绑定记录，原 +14 构造以 kind=0、未抑制写入。
    pub fn keyboard(key: i32) -> Self {
        Self {
            kind: 0,
            group: 0,
            key,
            suppressed_until_release: false,
            context_skill: None,
        }
    }

    /// 上下文按钮直接绑定角色的技能实例，不占用键盘或第二设备的编号。
    pub(crate) fn context(skill: i32) -> Self {
        Self { context_skill: Some(skill), ..Self::keyboard(-1) }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct BindingInputContext {
    pub primary: KeyboardState,
    pub secondary: Option<KeyboardState>,
    pub disabled_groups: [u32; 4],
    pub virtual_input: bool,
    pub virtual_source_present: bool,
    pub virtual_keys: BTreeSet<i32>,
    pub mouse_buttons: [bool; 2],
}
impl BindingInputContext {
    /// 原完整 B46FB0；组禁用、组合修饰、第二设备、虚拟输入与松键抑制顺序保持一致。
    pub fn pressed(&self, binding: &mut KeyBinding) -> bool {
        if binding.context_skill.is_some() {
            return false;
        }
        let Ok(group) = usize::try_from(binding.group) else {
            return false;
        };
        let Some(disabled) = self.disabled_groups.get(group) else {
            return false;
        };
        if !self.virtual_input && *disabled != 0 {
            binding.suppressed_until_release = true;
            return false;
        }
        let mut pressed = false;
        if group == 0 {
            if self.virtual_input {
                pressed = self.virtual_source_present && self.virtual_keys.contains(&binding.key);
            } else {
                pressed = match binding.kind {
                    0 => IsKey(&self.primary, binding.key),
                    1 => IsKey(&self.primary, binding.key) && IsKey(&self.primary, 7),
                    2 => IsKey(&self.primary, binding.key) && IsKeyDown(&self.primary, 10),
                    3 => IsKey(&self.primary, binding.key) && IsKeyDown(&self.primary, 4),
                    _ => false,
                };
                if !pressed && let Some(secondary) = &self.secondary {
                    pressed = IsKey(secondary, binding.key);
                    if !(0..=3).contains(&binding.key) {
                        pressed |= secondary.extended_down(binding.key);
                    }
                }
            }
        } else if group == 1 && !self.virtual_input {
            pressed = self.mouse_buttons[usize::from(binding.key != 0)];
        }
        if !self.virtual_input {
            if !pressed {
                binding.suppressed_until_release = false;
            } else if binding.suppressed_until_release {
                return false;
            }
        }
        pressed
    }
}

/// 将平台标准物理键名适配到原键盘内部编号；编号来自 BCE900 的完整扫描码表。
pub fn keyboard_index(name: &str) -> Option<i32> {
    let fixed = match name {
        "ArrowLeft" => 0,
        "ArrowRight" => 1,
        "ArrowUp" => 2,
        "ArrowDown" => 3,
        "ControlLeft" => 5,
        "ControlRight" => 6,
        "ShiftLeft" => 8,
        "ShiftRight" => 9,
        "AltLeft" => 12,
        "AltRight" => 11,
        "Space" => 13,
        "Equal" => 14,
        "Backspace" => 15,
        "Enter" => 16,
        "Insert" => 17,
        "Delete" => 18,
        "PageUp" => 19,
        "PageDown" => 20,
        "Home" => 21,
        "End" => 22,
        "NumpadAdd" => 23,
        "Minus" => 24,
        "NumpadMultiply" => 25,
        "Escape" => 26,
        "Semicolon" => 27,
        "Period" | "." | "．" | "。" => 28,
        "Comma" => 29,
        "NumpadDivide" => 30,
        "Tab" => 31,
        "CapsLock" => 32,
        "NumpadSubtract" => 33,
        "Slash" => 34,
        "PrintScreen" => 93,
        "BracketLeft" => 104,
        "BracketRight" => 105,
        "Quote" => 106,
        "Pause" => 107,
        "ScrollLock" => 108,
        _ => -1,
    };
    if fixed >= 0 {
        return Some(fixed);
    }
    if let Some(value) = name.strip_prefix("Key")
        && value.len() == 1
        && value.as_bytes()[0].is_ascii_uppercase()
    {
        return Some(i32::from(value.as_bytes()[0] - b'A') + 55);
    }
    if let Some(value) = name.strip_prefix("Digit")
        && value.len() == 1
        && value.as_bytes()[0].is_ascii_digit()
    {
        return Some(i32::from(value.as_bytes()[0] - b'0') + 45);
    }
    if let Some(value) = name.strip_prefix("Numpad")
        && value.len() == 1
        && value.as_bytes()[0].is_ascii_digit()
    {
        return Some(i32::from(value.as_bytes()[0] - b'0') + 35);
    }
    if let Some(value) = name
        .strip_prefix('F')
        .and_then(|value| value.parse::<i32>().ok())
        && (1..=12).contains(&value)
    {
        return Some(value + 80);
    }
    None
}

/// 将命名键和离屏回放中的单个字符送入同一份 BCE900 键表。
pub fn keyboard_setting(name: &str) -> Option<u16> {
    let code = match name.as_bytes() {
        b"]" => 105,
        b"[" => 104,
        b";" => 27,
        b"," => 29,
        b"'" => 106,
        b"/" => 34,
        b"-" => 24,
        b"=" => 14,
        [ch] if ch.is_ascii_alphabetic() => i32::from(ch.to_ascii_uppercase() - b'A') + 55,
        [ch] if ch.is_ascii_digit() => i32::from(ch - b'0') + 45,
        _ => keyboard_index(name)?,
    };
    Some(match code {
        5 => 4,
        8 => 7,
        12 => 10,
        _ => code as u16,
    })
}
