//! 原 56B360 技能管理器查询；保留槽位顺序、快捷键、指令优惠与待触发技能消费。
use crate::{
    character::movement::MovementDirection, command::CNCommandChecker, input::KeyBinding,
    skill::SkillCollection,
};
use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct CNRDSkillManager {
    /// 原管理器记录顺序，编号不等于槽位下标；重复引用也按首个匹配项处理。
    pub entries: Vec<Option<i32>>,
    /// 原 +27 的六个快捷键按下标记。
    pub shortcuts_pressed: [bool; 6],
    /// 原 +33 的六个扩展快捷键按下标记，对应记录下标 216..221。
    pub extended_shortcuts_pressed: [bool; 6],
    /// 原 +3C=-1 表示无请求；只有找到允许的技能记录才消费。
    pub pending_skill: Option<i32>,
    /// 离开学习表的句柄只供同一角色重学，不能送到其它检查器或随输入快照传输。
    #[serde(skip)]
    pub(super) inactive_commands: std::collections::BTreeMap<i32, super::SkillCommandBindings>,
}

/// 现有输入环境使用的类型名，始终指向同一个管理器。
pub type SkillInputCollection = CNRDSkillManager;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillShortcutBank {
    Player,
    Ai,
    Extended,
}
pub trait SkillInputEnvironment {
    /// 所有者存在时用所有者，否则用全局本地角色；两者都不存在时不能执行朝向查询。
    fn owner_present(&self) -> bool;
    /// 原 +668 只在中性方向转换时查询水平输入。
    fn owner_input_direction(&mut self) -> MovementDirection;
    /// 原 +CC；待触发技能消费不额外查询水平输入。
    fn owner_facing(&mut self) -> Result<MovementDirection>;
    /// 仅查询实际管理器所有者，不使用本地角色回退来选择快捷键表。
    fn owner_is_ai(&mut self) -> bool;
    /// 原检查器虚接口 +C 返回当前逻辑键的实际设备绑定。
    fn binding(&mut self, logical_key: i32) -> Result<KeyBinding>;
    /// 原三组快捷键设置 FB5A90/FB5B50/FB5AF0，由共同设置装载器提供。
    fn shortcut_binding(&mut self, bank: SkillShortcutBank, index: usize) -> Result<KeyBinding>;
    /// 触屏上下文按钮按实例匹配，在普通指令和两个快捷栏之后参与同一轮仲裁。
    fn context_binding(&mut self, _index: i32) -> Option<KeyBinding> {
        None
    }
}
impl CNRDSkillManager {
    /// 原完整查询；可选输出向量仅在命中时更新，普通指令输出最后一组绑定，不清历史。
    pub fn match_skill(
        &mut self,
        index: i32,
        skills: &mut SkillCollection,
        checker: &CNCommandChecker,
        mut matched_bindings: Option<&mut Vec<KeyBinding>>,
        environment: &mut impl SkillInputEnvironment,
    ) -> Result<Option<MovementDirection>> {
        let Some(position) = self.getSlotNumber(index) else {
            return Ok(None);
        };
        let skill = skills
            .skills
            .get_mut(&index)
            .ok_or_else(|| anyhow!("skill input entry references absent skill {index}"))?;
        if !skill.IsCommandEnable() {
            return Ok(None);
        }
        let mut direction = skill.match_commands(checker)?;
        if let Some(matched) = direction {
            if let Some(bindings) = &mut matched_bindings {
                **bindings = Vec::new();
                // 原用方向零选第二份，其它方向均选第一份；不能改为实际命中的任意记录。
                let position = usize::from(matched == MovementDirection::Left);
                let command = skill
                    .command_bindings
                    .commands
                    .get(position)
                    .and_then(|index| checker.commands.get(*index))
                    .ok_or_else(|| anyhow!("native selected skill command outside checker"))?;
                let unit = command
                    .units
                    .last()
                    .ok_or_else(|| anyhow!("native skill command has no final key unit"))?;
                for key in &unit.keys {
                    bindings.push(environment.binding(*key)?);
                }
            }
            skill.command_advantage =
                skill.data.command_cool_time_reduction > 0 || skill.data.command_mp_reduction > 0;
        } else {
            let shortcut = self
                .getQuickSlotNumber(index)
                .filter(|&key| usize::from(dnf_protocol::skill::QUICK_SLOTS[key]) == position)
                .and_then(|key| {
                    if let Some(&pressed) = self.shortcuts_pressed.get(key) {
                        if !pressed {
                            return None;
                        }
                        let bank = if matched_bindings.is_some() && environment.owner_is_ai() {
                            SkillShortcutBank::Ai
                        } else {
                            SkillShortcutBank::Player
                        };
                        Some((bank, key))
                    } else {
                        let key = key - self.shortcuts_pressed.len();
                        self.extended_shortcuts_pressed[key]
                            .then_some((SkillShortcutBank::Extended, key))
                    }
                });
            if let Some((bank, position)) = shortcut {
                direction = Some(MovementDirection::Stopped);
                if let Some(bindings) = &mut matched_bindings {
                    **bindings = Vec::new();
                    bindings.push(environment.shortcut_binding(bank, position)?);
                }
            } else if let Some(binding) = environment.context_binding(index) {
                direction = Some(MovementDirection::Stopped);
                if let Some(bindings) = &mut matched_bindings {
                    bindings.clear();
                    bindings.push(binding);
                }
            }
        }
        if direction == Some(MovementDirection::Stopped) && environment.owner_present() {
            let input = environment.owner_input_direction();
            direction = Some(if input == MovementDirection::Stopped {
                environment.owner_facing()?
            } else {
                input
            });
        }
        if self.pending_skill == Some(index) {
            self.pending_skill = None;
            direction = Some(environment.owner_facing()?);
        }
        Ok(direction)
    }
}
