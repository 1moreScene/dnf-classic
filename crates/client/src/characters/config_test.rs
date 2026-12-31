/// B2C680 独立还原被动封印，不借指令键假装被动拥有指令。
#[test]
fn battle_mage_chaser_seal_config() -> Result<()> {
    let archive = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut p = dnf_game::jobs::player::PlayerCharacter::load_job(
        &archive, 3, [350., 230., 0.], 0, 0, 60, 3,
    )?;
    p.install_skills(&archive, &[[5, 1], [6, 1]])?;
    let root = std::env::temp_dir().join(format!("battle-mage-chaser-seal-{}", std::process::id()));
    fs::create_dir_all(&root)?;
    let cfg = CNRDConfigFile { path: root.join("DNF.cfg"), section: "[battle_mage]".into() };
    let s = &mut p.runtime.skills.skills;
    assert!(s.get_mut(&5).unwrap().setSealActiveFunction(true));
    cfg.save(&p.runtime)?;
    assert_eq!(cfg.load_flags::<COUNT>(FUNCTION_SEAL)?.unwrap()[5], 1);
    assert_eq!(cfg.load_flags::<COUNT>(KEY)?.unwrap()[5], 0);
    p.runtime.skills.skills.get_mut(&5).unwrap().setSealActiveFunction(false);
    cfg.restore(&mut p.runtime)?;
    assert!(p.runtime.skills.skills[&5].sealed);
    assert!(!p.runtime.skills.skills[&6].sealed);
    fs::remove_file(&cfg.path)?;
    fs::remove_file(cfg.path.with_extension("cfg.lock"))?;
    fs::remove_dir(root)?;
    Ok(())
}
