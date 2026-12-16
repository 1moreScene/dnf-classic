//! Python 原指令对照用的普通装备穿戴检查，复用客户端释放说明字段后的目录。
use anyhow::Result;
use dnf_game::inventory::{check_worn, is_unpurified, meets_required_skill};
use dnf_pvf::{
    Archive,
    equipment::{Catalog, Equipment},
};
use serde::Deserialize;
use std::{collections::BTreeMap, io::BufRead};

#[derive(Deserialize)]
struct Case {
    item: Option<u32>,
    script: Option<String>,
    job: u8,
    level: u8,
    slot: u16,
    #[serde(default)]
    enhance_type: u8,
    skills: BTreeMap<i32, i32>,
}

/// 每行输入一组真实编号或测试 EQU，技能值由调用方提供，记录实际查询编号和结果。
fn main() -> Result<()> {
    let archive =
        Archive::from_bytes(std::fs::read("dnf-client/Script.pvf")?, &Default::default())?;
    let catalog = Catalog::load_runtime(&archive)?;
    for line in std::io::stdin().lock().lines() {
        let case: Case = serde_json::from_str(&line?)?;
        let fixture;
        let equipment = match (case.item, case.script) {
            (Some(id), None) => catalog.get(id)?,
            (None, Some(source)) => {
                fixture = Equipment::parse("test.equ".into(), source.as_bytes())?;
                &fixture
            }
            _ => anyhow::bail!("expected one equipment source"),
        };
        let mut queried = None;
        let accepted = check_worn(equipment, case.slot, case.job, case.level).is_ok()
            && meets_required_skill(equipment, |id| {
                queried = Some(id);
                Ok(case.skills.get(&id).copied())
            })?
            && !is_unpurified(case.enhance_type);
        println!(
            "{}",
            serde_json::to_string(&(equipment.required_skill(), queried, accepted))?
        );
    }
    Ok(())
}
