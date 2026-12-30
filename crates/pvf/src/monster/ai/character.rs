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
mod tests {
    use super::*;

    /// 8A0088、8A00E5 接受未在原档出现的可选字段，89FC81 允许胜点区间的两端相等。
    #[test]
    fn ai_character_optional_fields() -> Result<()> {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &crate::KeyMaterial::default(),
        )?;
        let owner = "aicharacter/magician/happy_very/happy_very.aic";
        let mut raw = pvf.read(owner)?;
        let original = Character::parse(owner, &raw)?.profile;
        assert_eq!(original.default_equipment, Some(0));
        assert_eq!(original.armor_subtype, 2);
        assert_eq!(original.attack_stuck_rate, None);
        raw.extend_from_slice(b"\n[armor subtype] 4\n[attack stuck rate] 0.25\n[pvp win point] 3 3\n");
        let p = Character::parse(owner, &raw)?.profile;
        assert_eq!(p.armor_subtype, 4);
        assert_eq!(p.attack_stuck_rate, Some(0.25));
        assert_eq!(p.pvp_win_point, Some([3, 3]));
        raw.extend_from_slice(b"[pvp win point] 5 4\n[pvp win point] 4 5\n");
        assert!(Character::parse(owner, &raw).is_err());
        Ok(())
    }

    /// 从同版本归档装入四个入口。路径错误和不支持的条件分开统计。
    #[test]
    fn ai_character_archive() -> Result<()> {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &crate::KeyMaterial::default(),
        )?;
        let values = OperatingValues::load(&pvf)?;
        let mut counts = [[[0; 3]; 4]; 4];
        let mut owners = 0;
        let mut reactions = 0;
        let mut limited = 0;
        let mut bad = Vec::new();
        for entry in pvf.entries().iter().filter(|e| e.path.ends_with(".aic")) {
            let owner = &entry.path;
            let c =
                Character::parse(owner, &pvf.read_entry(entry)?).with_context(|| owner.clone())?;
            owners += 1;
            reactions += usize::from(c.profile.far_reaction_rate != 0);
            limited += usize::from(!c.profile.limited_objects.is_empty());
            assert_eq!(c.pattern.intelligence[0], c.profile.warlike, "{owner}");
            if owner.ends_with("/bloody.aic") || owner.ends_with("/rusti.aic") {
                assert_eq!(c.pattern.intelligence, [-20, 50, 500]);
            }
            if owner.ends_with("/tombstone/body.aic") {
                assert_eq!(c.profile.far_reaction_rate, 5000);
            }
            for &index in &c.profile.limited_objects {
                assert!(!c.profile.permits_object(index as u32));
            }
            assert!(c.profile.permits_object(1));
            for (difficulty, row) in counts.iter_mut().enumerate() {
                let scripts = c.pattern.scripts(difficulty as u8)?;
                let slots = c.compile(&pvf, &values, owner, difficulty as u8)?;
                for (i, (file, slot)) in scripts.iter().zip(slots).take(4).enumerate() {
                    let Some(file) = file else { continue };
                    row[i][0] += 1;
                    if pvf.find(file).is_err() {
                        row[i][1] += 1;
                    } else if slot.is_some() {
                        row[i][2] += 1;
                    } else {
                        bad.push(file.clone());
                    }
                }
            }
        }
        println!("AI character {owners} slots {counts:?}, unresolved {bad:?}");
        assert_eq!((owners, reactions, limited), (214, 82, 7));
        assert_eq!(counts, [[[214, 2, 212]; 4]; 4]);
        assert!(bad.is_empty());
        Ok(())
    }

    /// 逐个装载所有 AI 文件，包括未被任何模板引用的文件。
    #[test]
    fn ai_all_files() -> Result<()> {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &crate::KeyMaterial::default(),
        )?;
        let values = OperatingValues::load(&pvf)?;
        let mut failures = Vec::new();
        let mut count = 0;
        for e in pvf.entries().iter().filter(|e| e.path.ends_with(".ai")) {
            let owner = e
                .path
                .rsplit_once("/ai/")
                .map_or_else(|| e.path.clone(), |(dir, _)| format!("{dir}/"));
            let mut compiler = Compiler {
                keys: Some(&[]),
                failure: None,
                archive: Some((&pvf, &owner)),
                values: &values,
                imports: Default::default(),
            };
            if compiler.file(&e.path, 0).is_none() {
                failures.push(e.path.clone());
            }
            count += 1;
        }
        println!("AI {count}, {} failures {failures:?}", failures.len());
        assert_eq!(count, 2569);
        assert!(failures.is_empty());
        Ok(())
    }

    /// 53C306 再读 HP 后，比较以当前比例为准，百分号和绝对值不能混用。
    #[test]
    fn ai_stat_change() -> Result<()> {
        let tree = Decision::parse(
            b"[think] [stat change] [hp] `%<` 70 [true] [return] 2 [false] [return] -1 [/think]",
        )?
        .context("missing comparison")?;
        for (hp, expected) in [(139, 2), (140, -1)] {
            let env = super::super::Context {
                from: [0; 3],
                to: [0; 3],
                right: true,
                hp: [hp, 200],
                state: 0,
                target_state: 0,
                level: 1,
                random: 0,
                command: -1,
            };
            assert_eq!(
                tree.run(env, || panic!(), |_| panic!(), |_| panic!()),
                expected
            );
        }
        Ok(())
    }
}
