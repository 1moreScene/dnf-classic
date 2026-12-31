use super::*;

/// 检查所有 KEY 的结构，复杂动作保留独立诊断，不能只读头几个输入就标为可播放。
#[test]
fn ai_key_archive() -> Result<()> {
    let pvf = crate::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &crate::KeyMaterial::default(),
    )?;
    let mut counts = [0; 2];
    let mut errors = Vec::new();
    let mut combos = 0;
    for entry in pvf.entries().iter().filter(|e| e.path.ends_with(".key")) {
        counts[0] += 1;
        let raw = pvf.read_entry(entry)?;
        counts[1] += usize::from(Input::sequence(&raw)?.is_some());
        for op in Program::playback(&raw)
            .with_context(|| entry.path.clone())?
            .0
        {
            if let Instruction::Input(input) = op {
                if input.code == -4 {
                    combos += 1;
                    assert_eq!(input.combo_buffer(4), Some(input.hold - 1));
                    assert_eq!(Input { hold: 0, ..input }.combo_buffer(4), Some(4));
                } else {
                    assert!(input.combo_buffer(4).is_none());
                }
            }
        }
        if let Err(e) = Program::parse(&raw) {
            let playback = Program::playback(&raw)?;
            let inputs: Vec<_> = playback
                .0
                .iter()
                .filter_map(|item| match item {
                    Instruction::Input(input) => Some(input),
                    _ => None,
                })
                .collect();
            if entry.path.ends_with("grenadier/key/combo.key") {
                assert_eq!(inputs.len(), 7);
                assert_eq!(inputs[2].hold, 100);
                assert_eq!(inputs[2].wait, Wait::Invalid);
            } else if entry.path.ends_with("blueface2/key/h.key") {
                assert_eq!(inputs[1].check, 0);
                assert!(
                    playback
                        .0
                        .iter()
                        .any(|op| matches!(op, Instruction::Create(_)))
                );
            } else {
                assert!(inputs.iter().any(|input| input.code == -1));
            }
            errors.push(format!("{}: {e:#}", entry.path));
        }
    }
    println!("KEY total and input-only {counts:?}");
    println!("KEY errors {errors:?}");
    assert_eq!(combos, 205);
    assert_eq!(counts, [2732, 2591]);
    let mut paths: Vec<_> = errors
        .iter()
        .map(|s| s.split(':').next().unwrap())
        .collect();
    paths.sort();
    assert_eq!(
        paths,
        [
            "aicharacter/_weresist/swordman/blueface2/key/h.key",
            "aicharacter/gunner/grenadier/key/combo.key",
            "aicharacter/gunner/samorana/key/sliding2.key",
            "aicharacter/magician/marome/key/jump_dash.key"
        ]
    );
    Ok(())
}
