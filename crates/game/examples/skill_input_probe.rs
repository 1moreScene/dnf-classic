//! 原技能管理器查询的真实技能与公共检查器探针。
use anyhow::{Result, anyhow};
use dnf_game::{
    character::movement::MovementDirection,
    command::{CNCommandChecker, KeyCommand},
    input::KeyBinding,
    skill::{
        CNRDSkill, SkillCollection, SkillDataTables,
        commands::SkillCommandBindings,
        input::{SkillInputCollection, SkillInputEnvironment, SkillShortcutBank},
    },
};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::BTreeMap,
    io::{self, Read},
};
#[derive(Deserialize)]
struct Environment {
    owner: bool,
    local: bool,
    input: MovementDirection,
    facing: MovementDirection,
    ai: bool,
    bindings: BTreeMap<i32, KeyBinding>,
    shortcuts: [Vec<KeyBinding>; 3],
}
impl SkillInputEnvironment for Environment {
    /// 测试只提供所有者或本地角色存在性。
    fn owner_present(&self) -> bool {
        self.owner || self.local
    }
    /// 返回原接口提供的水平方向上下文。
    fn owner_input_direction(&mut self) -> MovementDirection {
        self.input
    }
    /// 原空所有者指针无法查询朝向，探针把这种输入报告为错误。
    fn owner_facing(&mut self) -> Result<MovementDirection> {
        if self.owner_present() {
            Ok(self.facing)
        } else {
            Err(anyhow!("no direction owner"))
        }
    }
    /// 只使用管理器实际所有者的 AI 属性。
    fn owner_is_ai(&mut self) -> bool {
        self.owner && self.ai
    }
    /// 返回按逻辑键索引的真实设备绑定。
    fn binding(&mut self, key: i32) -> Result<KeyBinding> {
        self.bindings
            .get(&key)
            .cloned()
            .ok_or_else(|| anyhow!("absent key"))
    }
    /// 三组原设置表以独立数据提供，探针不从技能编号推断快捷键。
    fn shortcut_binding(&mut self, bank: SkillShortcutBank, index: usize) -> Result<KeyBinding> {
        Ok(self.shortcuts[match bank {
            SkillShortcutBank::Player => 0,
            SkillShortcutBank::Ai => 1,
            SkillShortcutBank::Extended => 2,
        }][index]
            .clone())
    }
}
#[derive(Deserialize)]
struct Case {
    enabled: bool,
    blocked: bool,
    advantage: bool,
    commands: Vec<KeyCommand>,
    collection: SkillInputCollection,
    environment: Environment,
    output: Option<Vec<KeyBinding>>,
    queries: Vec<i32>,
    cool_reduction: i32,
    mp_reduction: i32,
}
/// 原有输出向量在未命中时保持；匹配结果和待触发字段从实际对象读取。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let (data, cases): (SkillDataTables, Vec<Case>) = serde_json::from_str(&raw)?;
    let mut out = Vec::new();
    for mut case in cases {
        let mut checker = CNCommandChecker::new([]);
        let mut skill = CNRDSkill::new(46, data.clone());
        skill.enabled_for_state = case.enabled;
        skill.command_blocked = case.blocked;
        skill.command_advantage = case.advantage;
        skill.data.command_cool_time_reduction = case.cool_reduction;
        skill.data.command_mp_reduction = case.mp_reduction;
        skill.command_bindings = SkillCommandBindings {
            commands: case
                .commands
                .into_iter()
                .map(|command| checker.register(command))
                .collect(),
            directional: false,
        };
        let mut skills = SkillCollection::default();
        skills.skills.insert(46, skill);
        let mut trace = Vec::new();
        for query in case.queries {
            let direction = case.collection.match_skill(
                query,
                &mut skills,
                &checker,
                case.output.as_mut(),
                &mut case.environment,
            )?;
            trace.push(json!({"direction":direction,"advantage":skills.skills[&46].command_advantage,"pending":case.collection.pending_skill,"output":case.output}));
        }
        out.push(trace);
    }
    println!("{}", serde_json::to_string(&out)?);
    Ok(())
}
