/// 原指令对照同时覆盖 4/12、恢复子阶段、禁止恢复、已有允许位和两侧等号。
#[test]
fn noirpera_apc_windmill_windows_native()->Result<()> {
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let evidence:serde_json::Value=serde_json::from_slice(&std::fs::read(root.join("docs/pvf-script/evidence/gunner-melee.json"))?)?;
    for row in evidence["windmill_windows"].as_array().unwrap() {
        let deadline=row["deadline"].as_i64().unwrap() as i32;
        let mut windows=Windows {dash:(deadline!=-1).then_some(deadline),recovery:(deadline!=-1).then_some(deadline)};
        let change=windows.update(CharacterState::from_native(row["state"].as_i64().unwrap() as i32),
            DamagePhase::from_native(row["phase"].as_i64().unwrap() as i32),row["can_recover"].as_bool().unwrap(),
            row["enabled"].as_bool().unwrap(),row["now"].as_i64().unwrap() as i32);
        assert_eq!(change.into_iter().collect::<Vec<_>>(),row["changes"].as_array().unwrap().iter().map(|v|v.as_bool().unwrap()).collect::<Vec<_>>(),"{row:?}");
        assert_eq!(windows.dash.unwrap_or(-1),row["dash_deadline"].as_i64().unwrap() as i32,"{row:?}");
        assert_eq!(windows.recovery.unwrap_or(-1),row["recovery_deadline"].as_i64().unwrap() as i32,"{row:?}");
    }
    Ok(())
}
