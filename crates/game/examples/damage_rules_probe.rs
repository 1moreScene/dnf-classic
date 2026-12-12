//! 原公共规则文件的有序声明与运行时安装结果，无窗口自动化入口。
use anyhow::Result;
use dnf_game::combat::damage::DamageRules;
use dnf_pvf::{
    Archive, KeyMaterial,
    parameter::{CreatureCommonDocument, EtcParameterDocument},
};
use serde::Deserialize;
use std::{
    io::{self, Read},
    path::PathBuf,
};

#[derive(Deserialize)]
#[serde(untagged)]
enum Case {
    Archive {
        archive: PathBuf,
    },
    Documents {
        parameters: Vec<u8>,
        creature: Vec<u8>,
    },
}
/// 保留所有声明用于独立清点，并输出真正由公共数值消费者使用的规则。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let output: Result<Vec<_>> = cases
        .into_iter()
        .map(|case| {
            let (parameters, creature) = match case {
                Case::Archive { archive } => {
                    let archive = Archive::open(archive, &KeyMaterial::default())?;
                    (
                        archive.read("etc/etcparameter.etc")?,
                        archive.read("creature/common/creaturecommon.cre")?,
                    )
                }
                Case::Documents {
                    parameters,
                    creature,
                } => (parameters, creature),
            };
            let parameters = EtcParameterDocument::parse(&parameters)?;
            let creature = CreatureCommonDocument::parse(&creature)?;
            let rules = DamageRules::from_documents(&parameters, &creature)?;
            Ok(serde_json::json!({"rules":rules,"parameters":parameters,"creature":creature}))
        })
        .collect();
    println!("{}", serde_json::to_string(&output?)?);
    Ok(())
}
