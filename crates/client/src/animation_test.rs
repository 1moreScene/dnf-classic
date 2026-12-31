/// 同一份 PVF 主体绘制两个实例，AD79D0 只覆盖当前实例，重用绘制器时恢复脚本颜色。
#[test]
fn fighter_nen_flower_instance_alpha() -> Result<()> {
    use dnf_game::animation::AnimationClip;
    let pvf = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let data = pvf.read("passiveobject/character/fighter/animation/nenflower/blast.ani")?;
    let clip = Arc::new(Clip::parse(&data)?);
    let mut renderer = Player::new(clip.clone());
    let mut clock = dnf_game::global::animation::CreateAnimation(
        Arc::new(AnimationClip::from_animation(
            &Animation::parse_for_playback(&data)?,
        )?),
        0,
    )?;
    clock.advance(300)?;
    let other = clock.clone();
    clock.alpha_override = Some(152);
    renderer.apply_game_frame(&clock)?;
    assert_eq!(renderer.visual().rgba[3], 152);
    for mirrored in [false, true] {
        assert_eq!(renderer.drawing_frame(mirrored).0.rgba[3], 152);
    }
    assert_eq!(renderer.silhouette_frame(0.).rgba[3], 152);
    renderer.apply_game_frame(&other)?;
    assert_eq!(renderer.visual().rgba, clip.frames[0].rgba);
    assert_eq!(renderer.visual().rgba[3], 255);
    Ok(())
}

/// 654856、654888 复用 649900。雾层两种朝向和轮廓的消隐都要保留 ANI 自身插值。
#[test]
fn fighter_brawler_render_stages_venom_alpha() -> Result<()> {
    use dnf_game::animation::AnimationClip;
    let pvf = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let data = pvf.read("passiveobject/character/fighter/animation/poisonmist/bigsmokeair1.ani")?;
    let mut renderer = Player::new(Arc::new(Clip::parse(&data)?));
    let mut clock = dnf_game::global::animation::CreateAnimation(
        Arc::new(AnimationClip::from_animation(
            &Animation::parse_for_playback(&data)?,
        )?),
        0,
    )?;
    clock.advance(500)?;
    renderer.apply_game_frame(&clock)?;
    assert_eq!(renderer.visual().rgba[3], 127);
    assert_eq!(renderer.visual().effect, 2);
    clock.alpha_rate = Some(127);
    clock.graphic_effect = Some(0);
    renderer.apply_game_frame(&clock)?;
    for mirrored in [false, true] {
        assert_eq!(renderer.drawing_frame(mirrored).0.rgba[3], 63);
        assert_eq!(renderer.drawing_frame(mirrored).0.effect, 0);
    }
    assert_eq!(renderer.silhouette_frame(0.).rgba[3], 63);
    clock.graphic_effect = None;
    renderer.apply_game_frame(&clock)?;
    assert_eq!(renderer.visual().effect, 2);
    Ok(())
}
