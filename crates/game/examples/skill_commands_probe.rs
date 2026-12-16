//! 公共技能指令安装和状态允许标记的无窗口探针。
use anyhow::Result;
use dnf_game::{
    command::{CNCommandChecker, KeyCommand},
    skill::commands::{SkillCommandBindings, initial_skill_commands},
    skill::{CNRDSkill, SkillDataTables},
};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::BTreeMap,
    io::{self, Read},
};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Operation {
    Block { value: bool },
    Enable { value: bool },
    Match,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Case {
    Install {
        command: KeyCommand,
    },
    Document {
        raw: Vec<u8>,
        mode: usize,
        key_indexes: BTreeMap<String, i32>,
    },
    Skill {
        data: Box<SkillDataTables>,
        commands: Vec<KeyCommand>,
        enabled: bool,
        blocked: bool,
        advantage: bool,
        operations: Vec<Operation>,
    },
}
/// 将已解析指令、叶函数调用与来源 SKL 装载分别输出，状态只保存在公共检查器中。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let mut output = Vec::new();
    for case in cases {
        output.push(match case {
            Case::Install {command}=>json!(initial_skill_commands(&command)),
            Case::Document {raw,mode,key_indexes}=>{
                let mut checker=CNCommandChecker::new([]);let bindings=SkillCommandBindings::from_document(&dnf_pvf::skill::SkillDocument::parse(&raw)?,mode,&key_indexes,&mut checker)?;
                json!({"commands":checker.commands,"directional":bindings.directional})
            },
            Case::Skill {data,commands,enabled,blocked,advantage,operations}=>{
                let mut checker=CNCommandChecker::new([]);let bindings=SkillCommandBindings {commands:commands.into_iter().map(|command|checker.register(command)).collect(),directional:false};
                let mut skill=CNRDSkill::new(46,*data);skill.enabled_for_state=enabled;skill.command_blocked=blocked;skill.command_advantage=advantage;skill.command_bindings=bindings;
                let mut trace=Vec::new();
                for operation in operations {
                    let matched=match operation {Operation::Block {value}=>{skill.set_command_blocked(value,&mut checker)?;None},Operation::Enable {value}=>{skill.set_enabled_for_state(value,&mut checker)?;None},Operation::Match=>skill.match_commands(&checker)?};
                    trace.push(json!({"matched":matched,"enabled":skill.enabled_for_state,"blocked":skill.command_blocked,"advantage":skill.command_advantage,"commands":checker.commands}));
                }
                json!(trace)
            },
        });
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
