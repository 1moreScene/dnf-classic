/// 实际 DGN 的正负、相等和略高于要求的四种情况。提示按 x87 单精度回读，不能四舍五入。
#[test]
fn status_icon_exorcism_popup() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let assets = Assets::open(&root)?;
    let mut player =
        dnf_game::jobs::player::PlayerCharacter::load_job(&assets.pvf, 0, [0.; 3], 0, 0, 60, 0)?;
    let rule = dnf_pvf::town::dungeon::DungeonScript::load(&assets.pvf, 62)?
        .exorcism()
        .unwrap();
    for (total, expected) in [
        (40, Some((0x5c, -50))),
        (80, None),
        (81, None),
        (120, Some((0x5b, 9))),
        (160, Some((0x5b, 19))),
    ] {
        let r = &mut player.runtime;
        r.attributes.exorcism_multiplier = Some(rule.multiplier(0, total));
        let entries = Changes::collect(r, std::iter::empty(), true, true)?;
        if let Some((frame, percent)) = expected {
            assert_eq!(entries.frames, [frame]);
            assert_eq!(
                entries.help(frame, &assets)?,
                format!("{} : {percent:+}%", assets.strings.getStr(0x9c64)?)
            );
        } else {
            assert!(entries.frames.is_empty());
        }
    }
    Ok(())
}
