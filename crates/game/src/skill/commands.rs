//! 原技能指令安装、状态允许标记与匹配叶函数；技能和公共动作共享同一个 CNCommandChecker。
use crate::character::movement::MovementDirection;
use crate::{
    command::{CNCommandChecker, KeyCommand},
    skill::CNRDSkill,
};
use anyhow::Result;
use dnf_pvf::skill::{SkillDocument, SkillValue};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct SkillCommandBindings {
    /// 保存公共检查器中实际拥有状态的记录索引，不能在技能内再复制一份匹配状态。
    pub commands: Vec<usize>,
    pub directional: bool,
}
/// 原 563D60 先复制声明，再从首次遇到单一水平方向的组开始反转，最后把原声明插到表首。
pub fn initial_skill_commands(command: &KeyCommand) -> Vec<KeyCommand> {
    if command.units.is_empty() {
        return Vec::new();
    }
    let mut mirrored = command.clone();
    let mut directional = false;
    for unit in &mut mirrored.units {
        if !directional {
            directional = unit.keys.contains(&2) ^ unit.keys.contains(&3);
        }
        if directional {
            for key in &mut unit.keys {
                if *key == 2 {
                    *key = 3;
                } else if *key == 3 {
                    *key = 2;
                }
            }
        }
    }
    if !directional {
        directional =
            mirrored.required_held_keys.contains(&2) ^ mirrored.required_held_keys.contains(&3);
    }
    if directional {
        for key in &mut mirrored.required_held_keys {
            if *key == 2 {
                *key = 3;
            } else if *key == 3 {
                *key = 2;
            }
        }
        vec![command.clone(), mirrored]
    } else {
        vec![command.clone()]
    }
}
impl SkillCommandBindings {
    /// 原初次装入技能的安装结果注册到公共检查器，模式数值重载不应再次调用此方法。
    pub fn register(command: &KeyCommand, checker: &mut CNCommandChecker) -> Self {
        let commands = initial_skill_commands(command);
        let directional = commands.len() > 1;
        Self {
            commands: commands
                .into_iter()
                .map(|command| checker.register(command))
                .collect(),
            directional,
        }
    }
    /// 按原声明顺序选择最后一个有效模式内指令，再由原安装规则生成一份或两份记录。
    pub fn from_document(
        document: &SkillDocument,
        mode: usize,
        key_indexes: &BTreeMap<String, i32>,
        checker: &mut CNCommandChecker,
    ) -> Result<Self> {
        let mut command = None;
        for declaration in document.declarations_for_mode(mode)? {
            if let SkillValue::Command(tokens) = &declaration.value {
                command = Some(KeyCommand::parse(tokens, key_indexes)?);
            }
        }
        Ok(command.map_or_else(Self::default, |command| Self::register(&command, checker)))
    }
}
impl crate::character::runtime::CharacterRuntime {
    /// A46A20、98CA1F 先切换指令封印再切换功能封印，两个入口分别校验是否支持。
    pub fn toggle_skill_command(&mut self, slot: u8, index: i32) -> Result<Option<bool>> {
        if self.skill_input.entries.get(usize::from(slot)) != Some(&Some(index)) {
            return Ok(None);
        }
        let skill = self
            .skills
            .skills
            .get_mut(&index)
            .ok_or_else(|| anyhow::anyhow!("skill slot without skill {index}"))?;
        let blocked = !skill.command_blocked;
        let command=skill.set_command_blocked(blocked, &mut self.checker)?;
        let function=skill.set_function_sealed(!skill.sealed);
        Ok(if function{Some(skill.sealed)}else{command.then_some(blocked)})
    }
}

impl CNRDSkill {
    /// 561320 只接受原 SKL 的 [seal enable]，与指令是否存在无关。
    pub fn set_function_sealed(&mut self,sealed:bool)->bool{
        if self.data.seal_enable!=Some(true)||self.sealed==sealed{return false;}
        self.sealed=sealed;
        true
    }
    /// 原 561DE0 关闭界面反馈时的完整分支；空指令表和相同值均不写入，返回实际是否改变。
    pub fn set_command_blocked(
        &mut self,
        blocked: bool,
        checker: &mut CNCommandChecker,
    ) -> Result<bool> {
        if self.command_bindings.commands.is_empty() || self.command_blocked == blocked {
            return Ok(false);
        }
        self.command_blocked = blocked;
        self.sync_command_state(checker)?;
        Ok(true)
    }
    /// 原 5619D0 仅在状态允许标记改变时更新所有实际指令的 enabled 字节，不清理其锁存状态。
    pub fn set_enabled_for_state(
        &mut self,
        enabled: bool,
        checker: &mut CNCommandChecker,
    ) -> Result<()> {
        if self.enabled_for_state == enabled {
            return Ok(());
        }
        self.enabled_for_state = enabled;
        self.sync_command_state(checker)
    }
    /// 更换绑定或允许标记后，按当前状态和指令封印共同计算新记录的启用位。
    pub(crate) fn sync_command_state(&self, checker: &mut CNCommandChecker) -> Result<()> {
        for index in &self.command_bindings.commands {
            let command = checker
                .commands
                .get_mut(*index)
                .ok_or_else(|| anyhow::anyhow!("skill command binding outside checker"))?;
            command.enabled = self.enabled_for_state && !self.command_blocked;
        }
        Ok(())
    }
    /// 原完整 561800：禁止标记立即返回；每次失败清优惠，首个命中设优惠并返回原方向编号。
    pub fn match_commands(
        &mut self,
        checker: &CNCommandChecker,
    ) -> Result<Option<MovementDirection>> {
        if self.command_blocked {
            return Ok(None);
        }
        for (position, index) in self.command_bindings.commands.iter().enumerate() {
            let command = checker
                .commands
                .get(*index)
                .ok_or_else(|| anyhow::anyhow!("skill command binding outside checker"))?;
            self.command_advantage = command.matched();
            if self.command_advantage {
                return Ok(Some(if self.command_bindings.commands.len() == 1 {
                    MovementDirection::Stopped
                } else if position == 0 {
                    MovementDirection::Right
                } else {
                    MovementDirection::Left
                }));
            }
        }
        Ok(None)
    }
}
