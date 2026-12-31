/// 地图与 HUD 重排时，同名同路径的多份动画按原次序分别继承，外部同步和已销毁实例不参与。
#[test]
fn inherit_reordered_animation_instances() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let path = crate::dungeon::pvp::COUNT_PATH;
    let build = |assets: &mut Assets, names: &[&str]| -> Result<Scene> {
        let controls = names
            .iter()
            .map(|&name| Control::new(name, [0, 0], Parameters::Animation { path: path.into() }))
            .collect::<Result<Vec<_>>>()?;
        Scene::from_document(
            "test",
            Document {
                encoding: "utf-8-bom",
                controls,
            },
            assets,
        )
    };
    let mut old = build(&mut assets, &["a", "a", "b", "a", "a", "a"])?;
    for i in 0..6 {
        old.seek_animation(ControlId(i), i + 1)?;
    }
    old.destroy(ControlId(0))?;
    old.use_game_animation(ControlId(1), &mut assets, false)?;
    let clock = CreateAnimation(assets.game_animation(path)?, 0)?;
    old.sync_game_animation(ControlId(4), &clock, false, 1.)?;
    let mut next = build(&mut assets, &["b", "a", "a", "a", "a"])?;
    next.sync_game_animation(ControlId(1), &clock, false, 1.)?;
    next.inherit_animations(&old)?;
    let frames: Vec<_> = next
        .players
        .iter()
        .flatten()
        .map(|p| p.state.frame)
        .collect();
    assert_eq!(frames, [3, 0, 4, 6, 0]);
    Ok(())
}

/// AD8BD0的显式附层帧越界只隐藏该层；真实主体时钟的越界仍报错，防止掩盖错误来源。
#[test]
fn noirpera_fighter_equipment_missing_layer_frame() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let path = crate::dungeon::pvp::COUNT_PATH;
    let mut scene = Scene::from_document(
        "native-equipment-frame",
        Document {
            encoding: "utf-8-bom",
            controls: vec![Control::new(
                "layer",
                [0, 0],
                Parameters::Animation { path: path.into() },
            )?],
        },
        &mut assets,
    )?;
    let player = scene.players[0].as_mut().unwrap();
    std::sync::Arc::make_mut(&mut player.clip)
        .frames
        .truncate(1);
    let mut clock = CreateAnimation(assets.game_animation(path)?, 0)?;
    clock.frame = Some(1);
    assert!(
        scene
            .sync_game_animation(ControlId(0), &clock, false, 1.)
            .is_err()
    );
    scene.sync_game_layer(ControlId(0), &clock, false, 1.)?;
    assert!(!scene.states[0].visible);
    let mut font=Font::new(assets.font()?)?;
    let mut canvas=Canvas::new(32,32)?;
    scene.render(&mut assets,&mut font,&mut canvas)?;
    let mut blank=Scene::from_document("native-equipment-empty",Document {encoding:"utf-8-bom",controls:vec![]},&mut assets)?;
    let mut baseline=Canvas::new(32,32)?;
    blank.render(&mut assets,&mut font,&mut baseline)?;
    assert_eq!(canvas.pixels,baseline.pixels);
    clock.frame=Some(0);
    scene.sync_game_layer(ControlId(0),&clock,false,1.)?;
    assert!(scene.states[0].visible);
    Ok(())
}

/// 屏幕大小的游戏场景必须使用宽屏，控件小图继续按自身尺寸检查。
fn assert_widescreen(canvas: &Canvas) {
    assert!(
        canvas.height < crate::town::mobile::HEIGHT as usize || canvas.width * 3 > canvas.height * 4,
        "场景测试必须使用宽屏，当前为 {}×{}", canvas.width, canvas.height
    );
}
