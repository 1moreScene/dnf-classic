//! 对当前归档逐文件调用运行时声明解析器，单独列出未识别原文和异常结构。
use anyhow::Result;
use dnf_pvf::{
    Archive, KeyMaterial, action::ActionDocument, particle::ParticleDocument,
    passive_object::PassiveObjectDocument,
};
use std::collections::BTreeMap;

/// 全量读取 OBJ、PTL 和 ACT，以文件和行号区分解析诊断。
fn main() -> Result<()> {
    let archive = Archive::open("dnf-client/Script.pvf", &KeyMaterial::default())?;
    let mut files = BTreeMap::new();
    let mut tags = BTreeMap::new();
    let mut diagnostics = BTreeMap::new();
    let mut empty = Vec::new();
    for entry in archive.entries() {
        let Some((_, ext)) = entry.path.rsplit_once('.') else {
            continue;
        };
        if !matches!(ext, "obj" | "act" | "ptl") {
            continue;
        }
        let body = archive.read_entry(entry)?;
        *files.entry(ext).or_insert(0) += 1;
        let (fields, errors) = match ext {
            "obj" => {
                let doc = PassiveObjectDocument::parse(&body)?;
                (doc.declarations, doc.diagnostics)
            }
            "ptl" => {
                let doc = ParticleDocument::parse(&body)?;
                (doc.declarations, doc.diagnostics)
            }
            _ => {
                let doc = ActionDocument::parse(&body)?;
                (doc.declarations, Vec::new())
            }
        };
        if fields.is_empty() {
            empty.push(&entry.path);
        }
        if !errors.is_empty() {
            diagnostics.insert(&entry.path, errors);
        }
        for field in fields {
            *tags
                .entry(ext)
                .or_insert_with(BTreeMap::new)
                .entry(field.tag)
                .or_insert(0) += 1;
        }
    }
    println!(
        "{}",
        serde_json::json!({"files":files,"tags":tags,"diagnostics":diagnostics,"empty":empty})
    );
    Ok(())
}
