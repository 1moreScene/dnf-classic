//! AI 角色的动作返回值与按键表。脚本编译结果按同一个所有者共享，实例冷却另存。
use super::{Compiler, Decision, MonsterDocument, OperatingValues, Pattern};
use crate::Archive;
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeMap, sync::Arc};
mod profile;
pub use profile::*;

#[derive(Debug)]
pub struct KeyStream {
    pub name: String,
    pub file: String,
    pub cooltime: i32,
}

#[derive(Debug)]
pub struct Character {
    pub profile: Profile,
    pub keys: Vec<KeyStream>,
    pub pattern: Pattern,
}

impl Character {
    /// 89F18E…89F330 登记文件和冷却。89E950 允许只写文件，89E990 去掉目录和最后的扩展名。
    pub fn parse(owner: &str, raw: &[u8]) -> Result<Self> {
        let doc = MonsterDocument::parse(raw)?;
        let mut keys = Vec::new();
        for d in &doc.0 {
            if d.tag != "[key stream]" {
                continue;
            }
            let mut values = d.values.iter();
            while let Some(first) = values.next() {
                let (name, path) = if first.to_ascii_lowercase().ends_with(".key") {
                    ("", first)
                } else {
                    (
                        first.as_str(),
                        values.next().context("missing key filename")?,
                    )
                };
                let name = if name.is_empty() {
                    let filename = path.rsplit(['/', '\\']).next().unwrap();
                    filename.rsplit_once('.').map_or(filename, |(stem, _)| stem)
                } else {
                    name
                };
                keys.push(KeyStream {
                    name: name.to_owned(),
                    file: super::script_path(owner, "key", path)?,
                    cooltime: 0,
                });
            }
        }
        for d in doc.0.iter().filter(|d| d.tag == "[key cooltime]") {
            let (rows, tail) = d.values.as_chunks::<2>();
            ensure!(tail.is_empty(), "incomplete key cooltime at {}", d.line);
            for [name, value] in rows {
                if let Some(key) = keys.iter_mut().find(|k| k.name == *name) {
                    key.cooltime = crate::script::integer_value(value)?;
                }
            }
        }
        Ok(Self {
            profile: Profile::parse(raw, &doc)?,
            keys,
            pattern: doc.read_pattern(owner, true)?,
        })
    }

    /// 以本角色的名称表编译所选难度，包括所有导入。空槽保留原编号和文件路径供诊断。
    pub fn compile(
        &self,
        pvf: &Archive,
        values: &OperatingValues,
        owner: &str,
        difficulty: u8,
    ) -> Result<Vec<Option<Arc<Decision>>>> {
        let mut compiler = Compiler {
            keys: Some(&self.keys),
            failure: None,
            archive: Some((pvf, owner)),
            values,
            imports: BTreeMap::new(),
        };
        let mut slots = Vec::new();
        for file in self.pattern.scripts(difficulty)? {
            slots.push(file.as_ref().and_then(|file| compiler.file(file, 0)));
            if let Some(err) = compiler.failure.take() {
                return Err(err);
            }
        }
        Ok(slots)
    }
}

#[cfg(test)]
#[path = "character_test.rs"]
mod tests;
