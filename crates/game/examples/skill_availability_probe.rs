//! 完整公共状态与职业允许规则探针；技能允许标记和命令标记写入真实公共对象。
use anyhow::Result;
use dnf_game::{
    character::{
        input::CharacterCommandBindings,
        skill_availability::{SkillAvailabilityContext, SkillAvailabilityState},
    },
    command::{CNCommandChecker, KeyCommand},
    jobs::{
        CharacterJob, JumpFrames,
        swordman::{CNSwordman, SwordmanInputState},
    },
    skill::{CNRDSkill, SkillCollection, SkillDataTables, commands::SkillCommandBindings},
};
use serde::Deserialize;
use serde_json::json;
use std::io::{self, Read};
#[derive(Deserialize)]
struct Skill {
    index: i32,
    enabled: bool,
    blocked: bool,
    command_enabled: bool,
    level: i32,
    static_data: Vec<i32>,
}
#[derive(Deserialize)]
struct Case {
    state: SkillAvailabilityState,
    job: Option<SwordmanInputState>,
    entries: Vec<Option<i32>>,
    skills: Vec<Skill>,
    basic: [bool; 7],
    cancel: Option<bool>,
}
struct CommonJob;
impl CharacterJob for CommonJob {
    type State = dnf_game::character::state::NoJobState;
    type AttackContext = ();
    /// 此探针不调用帧接口。
    fn jump_frames(&self) -> JumpFrames {
        JumpFrames {
            start: 0,
            fall: 0,
            landing: 0,
        }
    }
    /// 此探针不调用连段接口。
    fn combo_accept_frame(&self, _context: (), _index: i32) -> Result<Option<i32>> {
        Ok(None)
    }
}
/// 读取公共规则上下文，用真实技能允许消费者运行，再导出对象中实际状态。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let (data, cases): (SkillDataTables, Vec<Case>) = serde_json::from_str(&raw)?;
    let mut output = Vec::new();
    for mut case in cases {
        let mut skills = SkillCollection::default();
        let mut checker = CNCommandChecker::new([]);
        let mut bindings = CharacterCommandBindings::initCommandChecker(&mut checker);
        let basic = [
            bindings.attack,
            bindings.jump,
            bindings.dash[0],
            bindings.dash[1],
            bindings.buff,
            bindings.skill,
        ];
        for (index, enabled) in basic.into_iter().zip(case.basic) {
            checker.commands[index].enabled = enabled;
        }
        bindings.creature.enabled = case.basic[6];
        for source in case.skills {
            let mut skill = CNRDSkill::new(source.index, data.clone());
            skill.data.static_data = source.static_data;
            skill.level = source.level;
            skill.enabled_for_state = source.enabled;
            skill.command_blocked = source.blocked;
            let mut command = KeyCommand::new();
            command.enabled = source.command_enabled;
            skill.command_bindings = SkillCommandBindings {
                commands: vec![checker.register(command)],
                directional: false,
            };
            skills.skills.insert(source.index, skill);
        }
        let mut access = SkillAvailabilityContext {
            skills: &mut skills,
            entries: &case.entries,
            checker: &mut checker,
            bindings: &mut bindings,
            modifier: None,
        };
        if let Some(input_state) = case.job {
            let mut job = CNSwordman::new();
            job.input_state = input_state;
            if let Some(value) = case.cancel {
                job.set_cancel_availability(&mut case.state, value, &mut access)?;
            } else {
                case.state.refresh(&job, &mut access)?;
            }
        } else if let Some(value) = case.cancel {
            CommonJob.set_cancel_availability(&mut case.state, value, &mut access)?;
        } else {
            case.state.refresh(&CommonJob, &mut access)?;
        }
        let states: Vec<_> = skills
            .skills
            .values()
            .map(|skill| {
                json!([
                    skill.index,
                    skill.enabled_for_state,
                    checker.commands[skill.command_bindings.commands[0]].enabled
                ])
            })
            .collect();
        let mut flags: Vec<_> = basic
            .into_iter()
            .map(|index| checker.commands[index].enabled)
            .collect();
        flags.push(bindings.creature.enabled);
        output.push(
            json!({"basic":flags,"skills":states,"cancel_requested":case.state.cancel_requested}),
        );
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
