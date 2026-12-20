//! 公共技能数值及冷却消费者的无窗口对照入口。
use anyhow::Result;
use dnf_game::skill::{
    CNRDSkill, CoolTimeRequest, SkillCollection, SkillDataSource, SkillDataTables,
    SkillModifierChain, SkillOwner, SkillValueModifier, integer_level_table,
};
use serde::Deserialize;
use serde_json::json;
use std::io::{self, Read};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Case {
    PvpAttributes {
        raw: Vec<u8>,
        levels: Vec<i8>,
    },
    Pvp {
        raw: Vec<u8>,
        job: usize,
        reads: Vec<[i32; 3]>,
    },
    Reset {
        data: SkillDataTables,
        existing: Vec<i32>,
        clocks: Vec<i32>,
    },
    Limit {
        data: SkillDataTables,
        level: i32,
        reads: Vec<i32>,
    },
    Start {
        request: CoolTimeRequest,
        data: SkillDataTables,
        level: i32,
        existing: Vec<i32>,
    },
    Document {
        raw: Vec<u8>,
        job: usize,
        mode: usize,
    },
    Installed {
        raw: Vec<u8>,
        job: usize,
        mode: usize,
        level: i32,
        owner: Option<Box<Owner>>,
    },
    Table {
        range: [f32; 2],
        maximum: i32,
    },
    Modify {
        chain: Box<SkillModifierChain>,
        value: i32,
        index: i32,
        source: SkillDataSource,
        skill: i32,
    },
    Skill {
        index: i32,
        level: i32,
        data: SkillDataTables,
        command_advantage: bool,
        owner: Option<Box<Owner>>,
        reads: Vec<[i32; 2]>,
        now_ms: i32,
        duration_ms: i32,
        clocks: Vec<i32>,
        consume_maximum: i32,
    },
}
#[derive(Deserialize)]
struct Owner {
    skill_mp_multiplier: f32,
    weapon_multipliers: [f32; 4],
    cool_time_multiplier: f32,
    chain: SkillModifierChain,
}
/// 批量计算公共技能参数，错误显式输出，不把非法的原除法补成任意消耗量。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let mut output = Vec::new();
    for case in cases {
        output.push(match case {
            Case::PvpAttributes { raw, levels } => {
                use dnf_game::character::attributes::CharacterAttributes;
                let archive = dnf_pvf::Archive::open("dnf-client/Script.pvf", &Default::default())?;
                let etc = dnf_pvf::parameter::EtcParameterDocument::parse(&archive.read("etc/etcparameter.etc")?)?;
                let table = etc.pvp_equalization()?;
                let (_, doc) = dnf_pvf::character::Document::for_job(&archive, 0)?;
                let mut rows = Vec::new();
                for level in levels {
                    let a = CharacterAttributes::from_pvp(&doc, level, 0, Some(&raw), &table)?;
                    rows.push(dnf_pvf::character::ATTRIBUTE_TAGS[..6].iter()
                        .map(|tag| a.integer(tag)).collect::<Result<Vec<_>>>()?);
                }
                json!(rows)
            }
            Case::Pvp {raw, job, reads} => {
                let archive = dnf_pvf::Archive::open("dnf-client/Script.pvf", &Default::default())?;
                let etc = dnf_pvf::parameter::EtcParameterDocument::parse(&archive.read("etc/etcparameter.etc")?)?;
                let table = std::sync::Arc::new(etc.pvp_equalization()?);
                let doc = dnf_pvf::skill::SkillDocument::parse(&raw)?;
                let mut skill = CNRDSkill::new(46, SkillDataTables::from_document(&doc, job, 4)?);
                let values = reads.into_iter().map(|[level, rank, column]| {
                    skill.register_pvp(level, &table);
                    skill.level = rank;
                    [skill.level_data(column, rank, None), skill.attack_percent(column, None),
                     skill.fixed_damage(column, None), skill.start_cool_time_ms(-1)]
                }).collect::<Vec<_>>();
                json!({"reference": table.reference_level, "values": values})
            }
            Case::Reset {data,existing,clocks}=>{
                let mut skills=SkillCollection::default();
                for index in existing {let mut skill=CNRDSkill::new(index,data.clone());skill.set_cool_time(123,456);skills.skills.insert(index,skill);}
                let mut calls=0;let mut clock=||{let value=clocks[calls];calls+=1;value};
                skills.reset_cool_time(46,&mut clock)?;
                json!({"calls":calls,"skills":skills.skills.iter().map(|(index,skill)|(*index,skill.cool_time_duration_ms,skill.cool_time_end_ms)).collect::<Vec<_>>()})
            },
            Case::Limit { data, level, reads } => {
                let mut skill = CNRDSkill::new(46, data);
                skill.level = level;
                json!(reads.into_iter().map(|level| skill.limit_count(level).ok()).collect::<Vec<_>>())
            },
            Case::Start { request, data, level, existing } => {
                let mut skills = SkillCollection::default();
                for index in existing {
                    let mut skill = CNRDSkill::new(index, data.clone());
                    skill.level = level;
                    skills.skills.insert(index, skill);
                }
                let duration = skills.start_cool_time(46, request, None)?;
                json!({"duration": duration, "skills": skills.skills.iter().map(|(index, skill)| (*index, skill.cool_time_duration_ms, skill.cool_time_end_ms)).collect::<Vec<_>>()})
            },
            Case::Document { raw, job, mode } => json!(SkillDataTables::from_document(
                &dnf_pvf::skill::SkillDocument::parse(&raw)?, job, mode,
            )?),
            Case::Installed { raw, job, mode, level, mut owner } => {
                let doc = dnf_pvf::skill::SkillDocument::parse(&raw)?;
                let data = SkillDataTables::from_document(&doc, job, mode)?;
                let mut skill = CNRDSkill::new(46, data);
                skill.level = level;
                skill.command_advantage = true;
                let mut context = owner.as_mut().map(|owner| SkillOwner {
                    skill_mp_multiplier: owner.skill_mp_multiplier,
                    weapon_multipliers: owner.weapon_multipliers,
                    cool_time_multiplier: owner.cool_time_multiplier,
                    modifier: &mut owner.chain,
                });
                json!({"data": skill.data, "learning": skill.data.learning,
                    "description": skill.data.description, "images": skill.data.preloading_images,
                    "basic": skill.data.description.property(level, true),
                    "property": skill.data.description.property(level, false),
                    "start": skill.start_cool_time_ms(-1),
                    "maintain": skill.maintain_mp(-1, context.as_mut())?})
            }
            Case::Table { range, maximum } => json!(integer_level_table(range, maximum)?),
            Case::Modify { mut chain, value, index, source, skill } => json!(chain.modify(value, index, source, skill)),
            Case::Skill { index, level, data, command_advantage, mut owner, reads,
                now_ms, duration_ms, clocks, consume_maximum } => {
                let mut skill = CNRDSkill::new(index, data);
                skill.level = level;
                skill.command_advantage = command_advantage;
                let data: Vec<_> = reads.iter().map(|[column, level]| {
                    let modifier = owner.as_mut().map(|owner| &mut owner.chain as &mut dyn SkillValueModifier);
                    json!({"static": skill.static_data(*column, modifier),
                        "level": skill.level_data(*column, *level, owner.as_mut().map(|owner| &mut owner.chain as &mut dyn SkillValueModifier))})
                }).collect();
                let mut context = owner.as_mut().map(|owner| SkillOwner {
                    skill_mp_multiplier: owner.skill_mp_multiplier, weapon_multipliers: owner.weapon_multipliers,
                    cool_time_multiplier: owner.cool_time_multiplier, modifier: &mut owner.chain,
                });
                let mp = skill.mp_cost(-1, context.as_mut())?;
                let cool_time = skill.cool_time(-1, context.as_mut())?;
                let items = skill.consume_items(level, consume_maximum, context.map(|owner| owner.modifier));
                skill.set_cool_time(duration_ms, now_ms);
                json!({"data": data, "mp": mp, "cool_time": cool_time,
                    "items": items.as_ref().ok(), "items_error": items.err().map(|error| error.to_string()),
                    "duration": skill.cool_time_duration_ms, "end": skill.cool_time_end_ms,
                    "cooling": clocks.into_iter().map(|now| skill.is_in_cool_time(now)).collect::<Vec<_>>()})
            },
        });
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
