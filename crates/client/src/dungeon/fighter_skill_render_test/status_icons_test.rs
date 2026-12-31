//! 通过快捷键和真实物品走地下城绘制，检查来源、明细及撤销边界。
use super::*;
use dnf_game::character::item_cool_time::StackableCoolTimes;
use dnf_pvf::ui::Parameters;

/// 读取最终提交给底栏的图集和帧号，排除头顶 BuffIcon 和 CustomUI。
fn foreground(scene: &Scene, index: usize) -> Result<i32> {
    let id = scene.find(&format!("hud:status:{index}:1"))?;
    let Parameters::Image(image) = scene.parameters(id)? else {
        panic!()
    };
    assert_eq!(image.sprite.path, "interface/status_icon.img");
    Ok(image.sprite.frame)
}

/// 强拳的攻速与力量独立显示，药剂与技能共用一格。首帧、过渡、提示及到期使用原时钟。
#[test]
fn status_icon_strong_fist() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets = fighter_resources(&root)?;
    assets.load_chinese_numbered_strings()?;
    crate::game_ui::GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let (mut room, mut actor) = setup_job(&mut assets, 37, true, 2)?;
    let mut input = BindingInputContext::default();
    let mut canvas = Canvas::desktop()?;
    let mut first = None;
    for now in (0..=2000).step_by(20) {
        let p = &mut actor.player;
        let keys = &mut p.skill_environment.bindings;
        input.primary.set_key(keys.shortcuts[0], now == 20);
        let held = keys.sample(&mut input, &mut p.runtime, true);
        p.update(now, &held, Some(room.world.collision_map()))?;
        p.apply_local_notifications()?;
        let registered = p.runtime.common_skills.status_changes(now).count();
        if now == 20 {
            assert_eq!(registered, 0);
            let scene = room.scene(&mut assets, &mut font, &actor)?;
            assert!(scene.find("hud:status:0:moving").is_err());
        }
        if registered != 0 && first.is_none() {
            first = Some(now);
            let scene = room.scene(&mut assets, &mut font, &actor)?;
            scene.find("hud:status:0:moving")?;
            scene.find("hud:status:1:moving")?;
            assert!(scene.find("hud:status:2:moving").is_err());
        }
        if first == Some(now - 260) {
            let mut scene = room.scene(&mut assets, &mut font, &actor)?;
            assert_eq!([foreground(&scene, 0)?, foreground(&scene, 1)?], [0x3c, 1]);
            scene.pointer = None;
            let report = scene.render(&mut assets, &mut font, &mut canvas)?;
            let hint = report.help.context("强拳第一行未自动提示")?;
            assert!(hint.text.starts_with(assets.strings.getStr(0x174)?));
            assert!(hint.text.contains(" : -"));
            scene.modal_start = scene.states.len();
            assert!(
                scene
                    .render_help(&mut assets, &mut font, &mut canvas, true, None)?
                    .is_none()
            );
        }
    }
    let finish = first.unwrap() + 1500;
    // 5B619C 的两枚图标分别显示至登记时刻后 500 和 1500 毫秒。
    actor.player.runtime.resources.now_ms = finish - 1;
    let mut scene = room.scene(&mut assets, &mut font, &actor)?;
    scene.pointer = None;
    let hint = scene
        .render(&mut assets, &mut font, &mut canvas)?
        .help
        .unwrap();
    assert!(hint.text.starts_with(assets.strings.getStr(0x151)?));
    actor.player.runtime.resources.now_ms = finish;
    let mut scene = room.scene(&mut assets, &mut font, &actor)?;
    scene.pointer = None;
    assert!(
        scene
            .render(&mut assets, &mut font, &mut canvas)?
            .help
            .is_none()
    );
    let mut times = StackableCoolTimes::default();
    room.used_stackable(&mut actor, &assets.pvf, 7099, finish, &mut times)?;
    let mut scene = room.scene(&mut assets, &mut font, &actor)?;
    assert!(scene.find("hud:status:2:moving").is_err());
    let ui = crate::game_ui::GameUi::default();
    ui.build_with_dungeon(
        &mut scene,
        &mut assets,
        &mut font,
        &room.view.character,
        Some(&actor.status()),
        Some(&room),
        |_, _, _| Ok(()),
    )?;
    let id = scene.find("hud:status:1:1")?;
    let [x, y] = scene.state(id)?.position;
    scene.pointer = Some(scene.hud_point(id.index(), [x + 20, y + 20]));
    let report = scene.render(&mut assets, &mut font, &mut canvas)?;
    let hint = report.help.context("强拳和药剂未合并")?;
    let p = &actor.player.runtime;
    let power = p
        .common_skills
        .status_changes(finish)
        .find(|(change, _, _)| change.kind == 0)
        .unwrap();
    assert_eq!(
        hint.text,
        format!(
            "{} : +{}",
            assets.strings.getStr(0x151)?,
            power.0.value as i32 + 50
        )
    );
    let end = finish + power.1.unwrap();
    let out = root.join("artifacts/status-icons");
    std::fs::create_dir_all(&out)?;
    let temp = out.join(format!("strong-fist-{}.png", std::process::id()));
    canvas.save(&temp)?;
    std::fs::rename(temp, out.join("strong-fist.png"))?;
    room.status_hud.hidden = true;
    let hidden = room.scene(&mut assets, &mut font, &actor)?;
    assert!(hidden.find("hud:status:0:1").is_err());
    room.status_hud.hidden = false;
    for now in [end - 1, end, end + 250] {
        actor.player.runtime.resources.now_ms = now;
        let scene = room.scene(&mut assets, &mut font, &actor)?;
        if now == end - 1 {
            assert_eq!(foreground(&scene, 0)?, 0x3c);
        } else if now == end {
            scene.find("hud:status:0:moving")?;
        } else {
            assert_eq!(foreground(&scene, 0)?, 1);
            assert!(scene.find("hud:status:1:1").is_err());
        }
    }
    Ok(())
}

/// 特殊物品使用原说明词条。全部 116 张 IMG 帧经实际资源加载器解码，失效后不保留悬停区域。
#[test]
fn status_icon_items() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    let mut font = Font::new(assets.font()?)?;
    let (mut room, mut actor) = room_fixture_test::setup(&mut assets, 0)?;
    let mut canvas = Canvas::desktop()?;
    for frame in 0..0x74 {
        let image = assets.sprite("interface/status_icon.img", frame)?;
        assert_eq!(image.canvas, [23, 23], "{frame}");
        assert!(!image.pixels.is_empty(), "{frame}");
    }
    let mut times = StackableCoolTimes::default();
    for item in [2600020, 2600021, 2600027] {
        room.used_stackable(&mut actor, &assets.pvf, item, 0, &mut times)?;
    }
    let start = actor.player.runtime.resources.now_ms;
    room.scene(&mut assets, &mut font, &actor)?;
    actor.player.runtime.resources.now_ms = start + 250;
    let mut scene = room.scene(&mut assets, &mut font, &actor)?;
    let mut frames = Vec::new();
    for i in 0..3 {
        let frame = foreground(&scene, i)?;
        frames.push(frame);
        let id = scene.find(&format!("hud:status:{i}:1"))?;
        scene.pointer = Some(scene.state(id)?.position);
        let hint = scene
            .render_help(&mut assets, &mut font, &mut canvas, true, None)?
            .unwrap();
        let expected = match frame {
            0x5f => assets.strings.getStr(0xac74)?.to_owned(),
            0x60 => assets.strings.getStr(0xac75)?.to_owned(),
            0x61 => format!("{} : -30", assets.strings.getStr(0xac73)?),
            _ => panic!("意外物品帧 {frame}"),
        };
        assert_eq!(hint.text, expected);
    }
    frames.sort_unstable();
    assert_eq!(frames, [0x5f, 0x60, 0x61]);
    actor.player.runtime.resources.now_ms = start + 1_200_000;
    let mut scene = room.scene(&mut assets, &mut font, &actor)?;
    scene.find("hud:status:0:moving")?;
    assert!(
        scene
            .render_help(&mut assets, &mut font, &mut canvas, true, None)?
            .is_none()
    );
    actor.player.runtime.resources.now_ms += 250;
    let scene = room.scene(&mut assets, &mut font, &actor)?;
    assert!(scene.find("hud:status:0:moving").is_err());
    assert!(scene.find("hud:status:0:1").is_err());
    Ok(())
}

/// 188 跨场景恢复只使用物品剩余时间。城镇的血量、力量分别到期，通关经验保持独立。
#[test]
fn status_icon_town_restoration() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    let (_, mut actor) = room_fixture_test::setup(&mut assets, 0)?;
    let active = [(2600002, 12000), (2600000, 10000)].into();
    actor.projection.restore_stats(
        &mut actor.player.runtime.attributes,
        &actor.catalog,
        &active,
        9000,
        0,
        false,
    )?;
    for (now, expected) in [
        (0, vec![1, 0x31, 0x5d]),
        (1000, vec![1, 0x5d]),
        (3000, vec![0x5d]),
    ] {
        actor.player.runtime.resources.now_ms = now;
        let mut scene = Scene::from_document(
            "hud",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        crate::game_ui::ActiveStatusHud::town(&mut scene, &mut assets, Some(&actor), Some(30))?;
        let mut frames = (0..expected.len())
            .map(|i| foreground(&scene, i))
            .collect::<Result<Vec<_>>>()?;
        frames.sort_unstable();
        assert_eq!(frames, expected);
        assert!(
            scene
                .find(&format!("hud:status:{}:1", expected.len()))
                .is_err()
        );
    }
    Ok(())
}

/// 物品确认挂 60h。持有经验效果时收到本人死亡、自动复活和重复通知，资格和图标只消费一次。
#[test]
fn status_icon_holy_death() -> Result<()> {
    use dnf_protocol::dungeon::{CHANGE_CHARAC_LIVE, Notification};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    crate::game_ui::GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let (mut room, mut actor) = room_fixture_test::setup(&mut assets, 0)?;
    room.await_finish()?;
    room.confirm(
        &assets,
        &MapCatalog::load(&assets.pvf)?,
        &Notification::FinishLoading.frame()?,
        0,
    )?;
    let now = actor.player.runtime.resources.now_ms;
    room.status_hud.experience = Some(30);
    room.scene(&mut assets, &mut font, &actor)?;
    let mut times = StackableCoolTimes::default();
    room.used_stackable(&mut actor, &assets.pvf, 2600020, now, &mut times)?;
    room.scene(&mut assets, &mut font, &actor)?;
    actor.player.runtime.resources.now_ms = now + 250;
    let mut scene = room.scene(&mut assets, &mut font, &actor)?;
    assert_eq!(foreground(&scene, 0)?, 0x5d);
    assert_eq!(foreground(&scene, 1)?, 0x60);
    crate::game_ui::GameUi::default().build_with_dungeon(
        &mut scene,
        &mut assets,
        &mut font,
        &room.view.character,
        Some(&actor.status()),
        Some(&room),
        |_, _, _| Ok(()),
    )?;
    let id = scene.find("hud:status:1:1")?;
    let [x, y] = scene.state(id)?.position;
    scene.pointer = Some(scene.hud_point(id.index(), [x + 20, y + 20]));
    let mut canvas = Canvas::desktop()?;
    let report = scene.render(&mut assets, &mut font, &mut canvas)?;
    assert_eq!(report.help.unwrap().text, assets.strings.getStr(0xac75)?);
    let out = root.join("artifacts/status-icons");
    std::fs::create_dir_all(&out)?;
    let temp = out.join(format!("holy-blessing-{}.png", std::process::id()));
    canvas.save(&temp)?;
    std::fs::rename(temp, out.join("holy-blessing.png"))?;
    let [lo, hi] = actor.actor_id.to_le_bytes();
    for state in [0, 2, 2] {
        let frame = Frame {
            kind: 0,
            opcode: CHANGE_CHARAC_LIVE,
            body: vec![lo, hi, state],
        };
        room.battle_frame(&mut assets, &frame, 0, &mut actor)?;
        assert_eq!(actor.player.runtime.hp.dead, state == 0);
        let scene = room.scene(&mut assets, &mut font, &actor)?;
        assert_eq!(foreground(&scene, 0)?, 0x5d);
        assert!(scene.find("hud:status:1:1").is_err());
        assert!(scene.find("hud:status:1:moving").is_err());
    }
    assert_eq!(room.revivals, 0);
    Ok(())
}
