/// 相同身份、装备和坐标只切换成长字节，远端角色不经过离场即可替换转职外观。
#[test]
fn career_remote() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for name in [
        "character-resources.json",
        "appearance-resources.json",
        "job-resources.json",
        "town-resources.json",
        "town-player-resources.json",
        "town-object-resources.json",
    ] {
        assets.mount(name)?;
    }
    let entry = AreaState {
        actor_id: 1,
        town: 1,
        area: 0,
        position: [785, 158],
        direction: 5,
    };
    let mut scene = TownScene::enter(&mut assets, entry.clone())?;
    let other = AreaState {
        actor_id: 2,
        ..entry
    };
    let mut display = crate::scene::Scene::from_document(
        "town",
        dnf_pvf::ui::Document { encoding: "utf-8-bom", controls: vec![] },
        &mut assets,
    )?;
    for (growth, plays) in [(0,false),(1,true),(1,false),(17,true),(17,false),(3,true),(19,true),(0,false)] {
        let c = Character {
            slot: 2,
            name: "队友".into(),
            job: 0,
            growth,
            level: 48,
            pvp_grade: 0,
            appearance: vec![],
        };
        let body = CurrentCharacterInfo::body(2, &c, &[], 100, 0)?;
        scene.receive(
            &mut assets,
            &Frame {
                kind: 0,
                opcode: USERINFO,
                body: body.clone(),
            },
            display.elapsed_ms,
        )?;
        if scene.players.is_empty() {
            scene.receive(
                &mut assets,
                &Frame {
                    kind: 0,
                    opcode: town::USER_AREA,
                    body: other.body(),
                },
                0,
            )?;
        }
        // 重播同一身份帧不能重置发射器或重复播放。队友的时钟不能提交本人的弹窗。
        scene.advance_players(&mut display)?;
        scene.receive(&mut assets, &Frame { kind: 0, opcode: USERINFO, body }, display.elapsed_ms)?;
        display.elapsed_ms += 1300;
        scene.advance_players(&mut display)?;
        assert_eq!(display.audio.drain().iter().filter(|command| matches!(command,
            crate::audio::Command::Play { tag, .. } if tag == "JOB_CONVERTER")).count(), usize::from(plays));
        assert!(scene.take_class_change(display.elapsed_ms).is_none());
        let player = &scene.players[&2];
        assert_eq!(player.character.growth, growth);
        for motion in &player.appearances {
            let layers = motion
                .layers
                .iter()
                .filter(|p| p.contains("/growtype/"))
                .count();
            assert_eq!(
                layers,
                match c.grow_type() {
                    1 => 1,
                    3 => 2,
                    _ => 0,
                }
            );
        }
    }
    Ok(())
}

/// 经实际换图入口验证酒馆左右尽头与中间机位，角色脚底和鼠标反算共用同一原点。
#[cfg(all(test, not(mobile_platform)))]
#[test]
fn waiting_pub_projection() -> Result<()> {
    use super::{TILE_WIDTH, VIEW_WIDTH, mobile};
    use crate::{canvas::Canvas, font::Font};
    use dnf_pvf::town::Layer;
    use std::path::Path;

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for bundle in ["town", "town-object", "town-area"] {
        assets.mount(&format!("{bundle}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    mobile::configure_desktop();
    let mut town = TownScene::load(&mut assets, 2, 1)?;
    town.load_waiting_map(&mut assets, true)?;
    // A98156 的房间面板从原画布的第 369 列开始。
    let panel = VIEW_WIDTH - 369;
    town.reserve_waiting_panel(&mut assets, panel)?;
    let world = &mut town.world;
    assert!(world.mobile_wide);
    let span = world.tiles.len() as i32 * TILE_WIDTH;
    let last = span - VIEW_WIDTH;
    let mut reference = Vec::new();
    for width in [844, 854, mobile::WIDTH] {
        mobile::configure(width as u32, mobile::HEIGHT as u32);
        let visible = width - panel;
        for camera in [0, last / 2, last] {
            world.camera = [camera, 0];
            let left = (camera * (span - visible) + last / 2) / last;
            for x in [left, left + visible / 2, left + visible - 1] {
                let point = world.screen_position([x, 0, 0], Layer::Normal);
                assert_eq!(point[0] + mobile::inset(), x - left);
                assert_eq!(world.ground_position(point), [x, 0]);
            }
            let mut canvas = Canvas::mobile()?;
            world.scene(&mut assets)?.render(&mut assets, &mut font, &mut canvas)?;
            assert_eq!(world.camera, [camera, 0]);
            for x in [0, canvas.width - 1] {
                assert!(canvas.pixels.chunks_exact(canvas.width).any(|row| row[x] != canvas.pixels[x]));
            }
            // 左尽头各层相机均为零，各档宽屏共同覆盖的列必须逐像素一致。
            if camera == 0 {
                if reference.is_empty() {
                    reference = canvas.pixels.clone();
                } else {
                    for (row, old) in canvas.pixels.chunks_exact(canvas.width)
                        .zip(reference.chunks_exact(reference.len() / canvas.height))
                    {
                        assert_eq!(&row[..old.len()], old);
                    }
                }
            }
            if let Some(dir) = std::env::var_os("DNF_WIDE_CASES") {
                canvas.save(&Path::new(&dir).join(format!("waiting-pub-{width}-{camera}.png")))?;
            }
        }
    }
    Ok(())
}
