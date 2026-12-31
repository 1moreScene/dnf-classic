//! 原 4E8140 建立的公共角色指令，独立于职业技能和平台键盘接口。
use crate::global::status::IsValidActiveStatus;
use crate::command::{CNCommandChecker, KeyCommand, STKeyCommandUnit};
use crate::input::{BindingInputContext, KeyBinding};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

impl super::runtime::CharacterRuntime {
    /// 挣脱期间只接收公共指令，睡眠中快捷栏也不应提示可以施放。
    pub fn accepts_shortcuts(&self) -> bool {
        !self.resources.statuses.accepts_shake()
            && !IsValidActiveStatus(self, super::active_status::ActiveStatus::Sleep)
    }
}

#[derive(Clone, Debug)]
pub struct CharacterInputBindings {
    pub keys: BTreeMap<i32, KeyBinding>,
    previous: BTreeSet<i32>,
    pub shortcuts: [i32; 12],
    context: ContextInput,
}

/// 和公共设备快照同帧有效。匹配时只消费按下沿，保留持有状态供发动键组查询。
#[derive(Clone, Debug, Default)]
struct ContextInput {
    enabled: bool,
    held: Option<i32>,
    pressed: bool,
    command: Option<usize>,
}

impl CharacterInputBindings {
    /// 没有独立 SKL 的临时按键只提交已登记的指令句柄，不向摇杆和按键历史写入虚拟方向。
    pub(crate) fn press_context_command(&mut self, handle: usize) {
        if self.context.enabled && self.context.held.is_none() {
            self.context.command.get_or_insert(handle);
        }
    }

    /// 仅在本次设备采样内消费一次。未命中的按下沿随下一帧快照一起清除。
    pub(crate) fn take_context_command(&mut self) -> Option<usize> {
        self.context.command.take()
    }

    /// 由本帧设备采样结果统一处理窗口失焦、禁止输入、睡眠与挣脱。
    pub(crate) fn set_context_input(&mut self, held: Option<i32>, pressed: bool) {
        if self.context.enabled {
            self.context.held = held;
            self.context.pressed = held.is_some() && pressed;
        }
    }

    /// 只让与当前按钮对应的技能消费一次按下沿，松键仍查询原发动技能。
    pub(crate) fn take_context_binding(&mut self, id: i32) -> Option<KeyBinding> {
        if self.context.held != Some(id) || !self.context.pressed {
            return None;
        }
        self.context.pressed = false;
        Some(KeyBinding::context(id))
    }

    /// D0A68C +38 → B47150。查询发动动作时记录的全部绑定，空组不算按住。
    pub(crate) fn all_down(&self, bindings:&[KeyBinding], held:&BTreeSet<i32>, shortcuts:&[bool;12])->bool {
        !bindings.is_empty() && bindings.iter().all(|binding| {
            if let Some(id) = binding.context_skill {
                return self.context.held == Some(id);
            }
            self.keys.iter().any(|(id,key)| held.contains(id) && !key.suppressed_until_release
                && (key.kind,key.group,key.key)==(binding.kind,binding.group,binding.key))
            || (binding.kind==0 && binding.group==0 && self.shortcuts.iter().zip(shortcuts)
                .any(|(&key,&down)|down && key==binding.key))
        })
    }
    /// 同一帧先取快捷键按下沿和指令逻辑键，再提交设备快照。中断输入时丢弃未完成的指令。
    pub fn sample(
        &mut self,
        devices: &mut BindingInputContext,
        actor: &mut super::runtime::CharacterRuntime,
        enabled: bool,
    ) -> BTreeSet<i32> {
        let mut enabled = enabled && devices.primary.window_active;
        // 4EDBB4 只查询九个公共指令。同一帧多个按下沿最多记一次。
        let keys = self.pressed_keys(devices);
        if enabled && !actor.accepts_shortcuts() {
            if actor.resources.statuses.accepts_shake() && !keys.is_subset(&self.previous) {
                actor.input_shake();
            }
            enabled = false;
        }
        self.previous.clone_from(&keys);
        self.context = ContextInput { enabled, ..Default::default() };
        actor.resources.shortcut_down = actor.skill_input.sample_devices(
            &devices.primary, devices.secondary.as_ref(), enabled, &self.shortcuts,
        );
        let held = if enabled {
            keys
        } else {
            actor.checker.clear();
            BTreeSet::new()
        };
        devices.primary.finish_frame();
        if let Some(secondary) = &mut devices.secondary {
            secondary.finish_frame();
        }
        held
    }

    /// 原 4E8140 的固定分支；所有职业用同一组逻辑键，不把内部 80/78/57 当作扫描码。
    pub fn fixed() -> Self {
        Self {
            context: Default::default(),
            previous: Default::default(),
            shortcuts: crate::skill::slots::SHORTCUT_KEYS,
            keys: [2, 3, 0, 1, 80, 78, 57, 76, 13]
                .into_iter()
                .enumerate()
                .map(|(logical, physical)| (logical as i32, KeyBinding::keyboard(physical)))
                .collect(),
        }
    }
    /// 原可配置分支按 0/2/1/3/6/4/5/8/7 读取设置项；输入值由统一设置装载器提供。
    pub fn from_settings(settings: [i32; 9]) -> Self {
        Self {
            context: Default::default(),
            previous: Default::default(),
            shortcuts: crate::skill::slots::SHORTCUT_KEYS,
            keys: [0, 2, 1, 3, 6, 4, 5, 8, 7]
                .into_iter()
                .enumerate()
                .map(|(logical, index)| (logical as i32, KeyBinding::keyboard(settings[index])))
                .collect(),
        }
    }
    /// 449AC0 和 4E8140 共用账号映射。关闭扩展栏时不把上排按下沿交给技能仲裁。
    pub fn configured(map: &dnf_protocol::options::KeyMap, extended: bool) -> Self {
        let mut bindings = Self::from_settings(std::array::from_fn(|i| i32::from(map.0[i])));
        bindings.shortcuts = std::array::from_fn(|i| {
            if i >= 6 && !extended {
                -1
            } else {
                i32::from(map.0[20 + i])
            }
        });
        bindings
    }
    /// 原逻辑键映射按有序表访问设备绑定，在历史更新之前应用修饰键和组禁用/松键抑制。
    pub fn pressed_keys(&mut self, devices: &BindingInputContext) -> BTreeSet<i32> {
        self.keys
            .iter_mut()
            .filter_map(|(logical, binding)| devices.pressed(binding).then_some(*logical))
            .collect()
    }
}

/// 原 skill/rdarkeyindex.dat 与 4E8140 使用的逻辑键编号；不是系统扫描码。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum LogicalKey {
    Up = 0,
    Down = 1,
    Left = 2,
    Right = 3,
    Skill = 4,
    Attack = 5,
    Jump = 6,
    Creature = 7,
    Buff = 8,
}

#[derive(Clone, Debug, Serialize)]
pub struct CharacterCommandBindings {
    pub attack: usize,
    pub jump: usize,
    /// 声明顺序与原对象字段 +2334、+2360 相同，依次右、左。
    pub dash: [usize; 2],
    pub buff: usize,
    pub skill: usize,
    /// 原函数构造此指令，但没有通过本函数末尾注册进仲裁队列。
    pub creature: KeyCommand,
}

/// 按原 STKeyCommandUnit 生成单键组；零按住时长及间隔由原初始化调用提供。
fn single_key(key: LogicalKey, interval_ms: i32, repetitions: usize) -> KeyCommand {
    let mut command = KeyCommand::new();
    command.units = (0..repetitions)
        .map(|_| STKeyCommandUnit {
            keys: vec![key as i32],
            hold_ms: 0,
            interval_ms,
        })
        .collect();
    command
}

impl CharacterCommandBindings {
    /// 原 4E8140：按攻击、跳跃、右奔跑、左奔跑、BUFF、技能顺序注册，保留同复杂度优先顺序。
    #[allow(non_snake_case)]
    pub fn initCommandChecker(checker: &mut CNCommandChecker) -> Self {
        let attack = checker.register(single_key(LogicalKey::Attack, 300, 1));
        let jump = checker.register(single_key(LogicalKey::Jump, 300, 1));
        let dash = [
            checker.register(single_key(LogicalKey::Right, 500, 2)),
            checker.register(single_key(LogicalKey::Left, 500, 2)),
        ];
        let creature = single_key(LogicalKey::Creature, 500, 1);
        let buff = checker.register(single_key(LogicalKey::Buff, 300, 1));
        let skill = checker.register(single_key(LogicalKey::Skill, 300, 1));
        Self {
            attack,
            jump,
            dash,
            buff,
            skill,
            creature,
        }
    }
}
