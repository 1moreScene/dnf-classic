//! 逐组复核严格或播放编译结果。保留触发器和行为槽总数，避免隔离检查时虚报越界。
use anyhow::Result;
use dnf_game::action::Program;
use dnf_pvf::{Archive, KeyMaterial, action::ActionDocument};
use serde_json::json;

/// 用正式读取器检查完整动作，再在原有下标上分别检查演出、触发器和行为。
fn main() -> Result<()> {
    let pvf = Archive::open(std::env::args().nth(1).unwrap(), &KeyMaterial::default())?;
    let strict = std::env::args().any(|v| v == "--strict");
    let (parse, compile) = if strict {
        (
            ActionDocument::parse as fn(&[u8]) -> Result<ActionDocument>,
            Program::compile as fn(&ActionDocument) -> Result<Program>,
        )
    } else {
        (
            dnf_game::action::playback_document as fn(&[u8]) -> Result<ActionDocument>,
            Program::compile_for_playback as fn(&ActionDocument) -> Result<Program>,
        )
    };
    let mut total = 0;
    let mut errors = std::collections::BTreeMap::new();
    for entry in pvf.entries().iter().filter(|e| e.path.ends_with(".act")) {
        total += 1;
        let doc = match parse(&pvf.read_entry(entry)?) {
            Ok(doc) => doc,
            Err(error) => {
                errors.insert(
                    &entry.path,
                    json!({"first":error.to_string(),"groups":[["document",0,error.to_string()]]}),
                );
                continue;
            }
        };
        if let Err(error) = compile(&doc) {
            let mut groups = vec![];
            let mut single = doc.clone();
            single.triggers.iter_mut().for_each(Vec::clear);
            single.behaviors.iter_mut().for_each(Vec::clear);
            let outer = std::mem::take(&mut single.other);
            if let Err(e) = compile(&single) {
                groups.push(json!(["motion", 0, e.to_string()]));
            }
            single.motion.clear();
            single.other = outer;
            if let Err(e) = compile(&single) {
                groups.push(json!(["outer", 0, e.to_string()]));
            }
            single.other.clear();
            for (kind, rows) in [("trigger", &doc.triggers), ("behavior", &doc.behaviors)] {
                for (i, row) in rows.iter().enumerate() {
                    if kind == "trigger" {
                        single.triggers[i].clone_from(row);
                    } else {
                        single.behaviors[i].clone_from(row);
                    }
                    if let Err(e) = compile(&single) {
                        groups.push(json!([kind, i, e.to_string()]));
                    }
                    if kind == "trigger" {
                        single.triggers[i].clear();
                    } else {
                        single.behaviors[i].clear();
                    }
                }
            }
            errors.insert(
                &entry.path,
                json!({"first":error.to_string(),"groups":groups}),
            );
        }
    }
    println!("{}", json!({"total":total,"errors":errors}));
    Ok(())
}
