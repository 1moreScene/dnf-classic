//! 天界原地图和破坏救援用 AIC 的全部按键流。
use super::*;
use serde_json::json;

/// 逐个编译各难度的 AI 并执行角色按键，保留实际消费到的职业技能，未实现的技能不计作已施放。
#[test]
fn antberr_apc_keys() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = Archive::open(
        root.join("dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let list = "aicharacter/aicharacter.lst";
    let names = dnf_pvf::appearance::numbered_paths(&pvf.read(list)?)?;
    let values = dnf_pvf::monster::ai::OperatingValues::load(&pvf)?;
    let mut results = Vec::new();
    for (level, ids) in [
        (
            None,
            &[5604, 10603, 10604, 10605, 10606, 10607, 10608, 10610][..],
        ),
        (Some(35), &[600, 5004]),
        (Some(60), &[10401]),
    ] {
        let mut spec = json!({"apcs":{}});
        let mut count = 0;
        for id in ids {
            let path = dnf_pvf::town::resolve(list, &names[id])?;
            for difficulty in 0..4 {
                let script = Scripts::load(&pvf, &values, &path, difficulty)?;
                assert!(
                    script.diagnostics.is_empty(),
                    "{id} {:?}",
                    script.diagnostics
                );
                if difficulty == 0 {
                    let keys = script
                        .character
                        .keys
                        .iter()
                        .map(|k| &k.name)
                        .collect::<Vec<_>>();
                    assert!(!keys.is_empty());
                    count += keys.len();
                    spec["apcs"][id.to_string()] = json!({"path":path,"selected_keys":keys});
                }
            }
        }
        let played = super::noirpera::replay_programs(&spec, level)?;
        assert_eq!(played.len(), count);
        for row in &played {
            assert!(row["ticks"].as_u64().unwrap() > 0, "{row}");
            assert_eq!(row["unfinished"], false, "{row}");
        }
        results.extend(played);
    }
    let dir = root.join("artifacts/antberr");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("apc-keys.json"),
        serde_json::to_vec_pretty(&results)?,
    )?;
    Ok(())
}
