//! 两类事件段对照同版本EXE原vector追加、空表门和截断结果，不推导第二类运营触发。
use super::*;
use anyhow::Context;
use dnf_pvf::Archive;

/// 两类DGN段共用同一原格式，不将标签存在当作活动已经开启。
#[test]
fn noirpera_event2_original_reader()->Result<()> {
    let path=concat!(env!("CARGO_MANIFEST_DIR"),"/../../docs/pvf-script/evidence/noirpera-event2.json");
    let evidence:serde_json::Value=serde_json::from_slice(&std::fs::read(path)?)?;
    for case in evidence["original_readers"].as_array().context("missing original DGN readers")? {
        let tag=if case["kind"]==1 {"event monster"}else{"event monster2"};
        let mut source=String::from("[minimum required level]\n53\n[basis level]\n58\n[maze info]\n[size]\n1\n1\n[greed]\n`B`\n");
        for stage in case["stages"].as_array().unwrap() {
            source.push_str(&format!("[{tag}]\n"));
            for value in stage["input"].as_array().unwrap() {source.push_str(&format!("{}\n",value.as_i64().unwrap()));}
            source.push_str(&format!("[/{tag}]\n"));
            let result=DungeonScript::parse(source.as_bytes());
            assert_eq!(result.is_ok(),stage["accepted"].as_bool().unwrap(),"{case} {stage}: {result:?}");
            if !stage["accepted"].as_bool().unwrap(){break;}
            let parsed=result?;let event=if tag=="event monster" {parsed.event_monster}else{parsed.event_monster2}.unwrap();
            assert_eq!(serde_json::to_value(event.header)?,stage["header"]);
            assert_eq!(serde_json::to_value(&event.entries)?,stage["entries"]);
            let weight=event.entries.iter().fold(0i32,|sum,row|sum.wrapping_add(row[2]));
            assert_eq!(weight as i64,stage["total_weight"].as_i64().unwrap());
        }
    }
    Ok(())
}

/// 原1502同时声明两种事件，第一类61728和第二类61459各自保留原头、条目和掉落列。
#[test]
fn noirpera_event2_original_declaration()->Result<()> {
    let pvf=Archive::open(concat!(env!("CARGO_MANIFEST_DIR"),"/../../dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let script=DungeonScript::load(&pvf,1502)?;
    let first=script.event_monster.unwrap();let second=script.event_monster2.unwrap();
    assert_eq!(first.header,[1,6000]);assert_eq!(second.header,[1,6000]);
    assert_eq!(first.entries,[[61728,1,300,80,1]]);assert_eq!(second.entries,[[61459,1,300,1,1]]);
    Ok(())
}
