//! 诺伊佩拉真实 AIC 决策树与 KEY 终端：不把目的地、移动方式返回值误作动作键。
use crate::skill::slots::SHORTCUT_KEYS;
use anyhow::{Context,Result};
use dnf_pvf::{Archive,monster::ai::{Decision,OperatingValues,character::Character,key::{Instruction,Program}}};
use std::collections::BTreeSet;

/// 编译器已展开原 import ai；这里只收集动作/事件根的终端，不假设各条件一定成立。
fn returns(tree:&Decision,values:&mut BTreeSet<i32>) {
    match tree {
        Decision::Return(value)=>{values.insert(*value);}
        Decision::Import(tree)=>returns(tree,values),
        Decision::Think(_,yes,no)=>{returns(yes,values);returns(no,values);}
    }
}

/// 实际编译原四根，只对槽零、二映射 KEY。Quick 有寸拳不等于 AI 会选择 one。
#[test]
fn noirpera_fighter_ai_reachable_keys()->Result<()> {
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=Archive::open(root.join("dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let values=OperatingValues::load(&pvf)?;
    let mut rows=Vec::new();
    for (index,folder,expected_keys,expected_skills) in [
        (5606,"paul",vec!["bung","exp","kung","wind"],vec![58,80,86]),
        (5607,"nenbug",vec!["catch","nenbug","nentan","spiral"],vec![9,12,40,90]),
        (5609,"patlabor",vec!["power","rising","super","x"],vec![20,37,83]),
    ] {
        let path=format!("aicharacter/_weresist/fighter/{folder}/body.aic");
        let character=Character::parse(&path,&pvf.read(&path)?)?;
        assert!(character.profile.limited_objects.is_empty());
        let trees=character.compile(&pvf,&values,&path,0)?;
        let mut terminals=BTreeSet::new();
        for slot in [0,2] {if let Some(tree)=&trees[slot] {returns(tree,&mut terminals);}}
        let mut selected=BTreeSet::new();let mut skills=BTreeSet::new();let mut creates=BTreeSet::new();
        for index in terminals.into_iter().filter_map(|value|usize::try_from(value).ok()) {
            let declaration=character.keys.get(index).context("invalid original action KEY index")?;
            selected.insert(declaration.name.clone());
            let program=Program::parse(&pvf.read(&declaration.file)?)?;
            for op in program.0 {
                match op {
                    Instruction::Input(input)=>{
                        if let Some(slot)=SHORTCUT_KEYS.iter().position(|key|*key==input.code) {
                            if let Some(&[id,level])=character.profile.quick_skills.get(slot) {if level>0 {skills.insert(id);}}
                        }
                    }
                    Instruction::Create(spawn)=>{creates.insert(spawn.index);}
                    _=>{}
                }
            }
        }
        assert_eq!(selected.iter().map(String::as_str).collect::<Vec<_>>(),expected_keys);
        assert_eq!(skills.iter().copied().collect::<Vec<_>>(),expected_skills);
        if index==5606 {assert_eq!(creates,BTreeSet::from([8089]));} else {assert!(creates.is_empty());}
        if index==5609 {
            assert_eq!(character.profile.quick_skills[0],[19,11]);
            assert!(!selected.contains("one")&&!selected.contains("combo")&&!skills.contains(&19));
        }
        rows.push(serde_json::json!({"index":index,"path":path,"keys":selected,"quick_skill_inputs":skills,
            "key_creations":creates,"limited_objects":character.profile.limited_objects,
            "scope":"实际PVF编译器全导入终端；仅action/event根。条件成立与用技另行验证。"}));
    }
    std::fs::write(root.join("artifacts/noirpera/fighter-ai-reachable-keys.json"),serde_json::to_vec_pretty(&rows)?)?;
    Ok(())
}
