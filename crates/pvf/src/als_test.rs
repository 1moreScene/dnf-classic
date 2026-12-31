use super::*;
/// 对照当前版本所有 ALS，包括样例的移除命令和被动对象的纯绘制命令。
#[test]
fn archive_scripts() -> Result<()> {
    let pvf = crate::Archive::open(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut counts = [0; 4];
    for entry in pvf.entries().iter().filter(|e| e.path.ends_with(".als")) {
        let script = AnimationLayerScript::parse(&pvf.read_entry(entry)?)?;
        counts[0] += script.animations.len();
        for command in &script.commands {
            counts[match command.operation {
                Operation::Add(_) => 1,
                Operation::Remove(_) => 2,
                Operation::CreateDrawOnlyObject(_) => 3,
                _ => bail!("unexpected command in {}", entry.path),
            }] += 1;
        }
    }
    assert_eq!(counts, [28, 24, 1, 4]);
    Ok(())
}
