//! 复活币界面在原宽屏画布中的图集、触点和余额。
use super::*;
use crate::canvas::Canvas;

/// AA0406 按剩余整秒取整，进入最后一秒时就显示 0。
#[test]
fn revival_hud_digits() {
    for (age, digit) in [
        (0, 9),
        (999, 9),
        (1000, 8),
        (8999, 1),
        (9000, 0),
        (9999, 0),
        (10000, 0),
    ] {
        assert_eq!(countdown_digit(age), digit);
    }
}

/// 构建各席底图、姓名与原菜单命中，检查复活头像能否独立消费按下和松开。
fn frame(
    room: &DungeonScene,
    assets: &mut Assets,
    font: &mut Font,
    hud: RevivalHud,
    name: &str,
    touch_controls: bool,
) -> Result<Scene> {
    let mut scene = Scene::from_document(
        "revival",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        assets,
    )?;
    scene.enable_wide_preview();
    scene.touch_controls = touch_controls;
    // characters/party/bar_layout.rs 在 854 宽的触屏上使用两列，桌面为一行。
    let [left, right] = scene.touch_header_space();
    for seat in 0..4 {
        let [x, y] = if scene.touch_controls {
            [
                left + (right - left - 190) / 2 + 95 * (seat % 2),
                4 + 35 * (seat / 2),
            ]
        } else {
            [4 + 95 * seat, 4]
        };
        let bg = layout::image(
            &mut scene,
            assets,
            &format!("party-bar-{seat}-background"),
            BASE,
            173,
            [x, y],
        )?;
        scene.set_image_clip(bg, Some([0, 0, 88, 29]))?;
        if let Some(member) = room.others.iter().find(|m| i32::from(m.seat) == seat) {
            let id = member.active.actor_id;
            let label = layout::text(
                &mut scene,
                assets,
                font,
                &format!("party-bar-{seat}-name-{id}"),
                &member.name,
                [x + 31, y, 56, 0],
                [255; 4],
            )?;
            scene.activation_rects.insert(label.index(), [x, y, 92, 29]);
        }
    }
    let bottom = room.draw_revival_hud(&mut scene, assets, font, hud)?;
    let mut expected_bottom = 0;
    for seat in 0..4 {
        if let Ok(id) = scene.find(&format!("revival-party-{seat}")) {
            let top = scene.state(id)?.position[1];
            expected_bottom = expected_bottom.max(top + assets.sprite(COUNTDOWN, 12)?.canvas[1]);
        }
    }
    assert_eq!(bottom, expected_bottom, "{name}");
    let mut canvas = Canvas::desktop()?;
    scene.render(assets, font, &mut canvas)?;
    let buttons: Vec<_> = scene
        .hits
        .iter()
        .filter(|hit| {
            scene.document().controls[hit.control]
                .name
                .starts_with("revive")
        })
        .collect();
    if !touch_controls {
        assert!(buttons.is_empty());
    }
    for (index, hit) in buttons.iter().enumerate() {
        let [x, y, w, h] = hit.rect;
        for other in &buttons[..index] {
            let [l, t, a, b] = other.rect;
            assert!(
                x + w <= l || l + a <= x || y + h <= t || t + b <= y,
                "{name} {:?} {:?}",
                hit.rect,
                other.rect
            );
        }
    }
    if let Some(dir) = std::env::var_os("DNF_REVIVAL_HUD_PREVIEW") {
        canvas.save(&std::path::PathBuf::from(dir).join(format!("{name}.png")))?;
    }
    Ok(scene)
}

/// 按实际命中矩形中心发一次按下和松开，避免只检查控件名称。
fn click(scene: &mut Scene, font: &mut Font, name: &str) -> Result<()> {
    let id = scene.find(name)?;
    let [x, y, w, h] = scene
        .hits
        .iter()
        .find(|hit| hit.control == id.index())
        .unwrap()
        .rect;
    scene.pointer_move(Some([x + w / 2, y + h / 2]), font)?;
    scene.mouse(true, font)?;
    scene.mouse(false, font)?;
    let clicks: Vec<_> = scene
        .drain_events()
        .into_iter()
        .filter(|event| matches!(event.kind, crate::scene::EventKind::Clicked))
        .map(|event| event.control)
        .collect();
    assert_eq!(clicks, [id], "{name}");
    Ok(())
}

/// 目标图像应为原 IMG 的指定帧，防止误把号码前缀或闪光帧当成数字。
fn index(scene: &Scene, name: &str) -> i32 {
    let Parameters::Image(image) = scene.parameters(scene.find(name).unwrap()).unwrap() else {
        panic!()
    };
    assert_eq!(image.sprite.path, COUNTDOWN);
    image.sprite.frame
}

/// 本人、队友、全灭、额满和有点券无复活币分别核对。非本人先死时不应出现全灭倒计时。
#[test]
fn revival_hud_panels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    let mut font = Font::new(assets.font()?)?;
    let (mut room, local) = crate::dungeon::room_fixture_test::setup(&mut assets, 0)?;
    let mut data = dnf_protocol::player::PlayerData::default();
    let mut members = std::collections::BTreeMap::new();
    for (id, name) in [
        (11, "洛兰"),
        (12, "组队复活长名字宽屏省略"),
        (13, "王的遗迹"),
    ] {
        let mut who = room.view.character.clone();
        who.name = name.to_owned();
        who.slot = id;
        data.details
            .push(crate::dungeon::room_fixture_test::swordman_details(
                &assets,
                id,
                who.level.try_into()?,
            )?);
        members.insert(id, who);
    }
    let party = dnf_protocol::party::Party {
        id: 1,
        title: 0,
        capacity: 4,
        members: [Some(local.actor_id), Some(11), Some(12), Some(13)],
        leader: 0,
    };
    room.install_party(&mut assets, Some(party), local.actor_id, &members, &data, 0)?;
    let mut hud = RevivalHud {
        elapsed: [None, Some(0), Some(250), Some(10000), None, None, None, None],
        balance: 23,
        ..Default::default()
    };
    let desktop = frame(&room, &mut assets, &mut font, hud, "desktop", false)?;
    for (seat, x) in [(1, 99), (2, 215)] {
        let id = desktop.find(&format!("revival-party-{seat}"))?;
        assert_eq!(desktop.state(id)?.position, [x, 28]);
        let prefix = format!("revival-title-{seat}");
        let mut line = String::new();
        for control in &desktop.document().controls {
            if control.name.starts_with(&prefix) {
                let state = desktop.state(desktop.find(&control.name)?)?;
                let text = state.text.as_deref().unwrap();
                if line.is_empty() {
                    assert_eq!(state.position, [x + 29, 49]);
                }
                line.push_str(text);
                assert!(state.position[0] + font.width(text)? <= x + 116 - HINT_EDGE);
            }
        }
        assert_eq!(line, assets.strings.getStr(240)?.lines().next().unwrap());
    }
    let mut team = frame(&room, &mut assets, &mut font, hud, "team", true)?;
    assert!(team.find("revival-countdown").is_err());
    assert!(team.find("revival-use").is_err());
    assert!(team.find("revival-party-3").is_err());
    assert!(team.find("revival-flash-2").is_err());
    assert!(team.find("revival-dead-2").is_err());
    assert_eq!(index(&team, "revival-flash-1"), 13);
    let key = desktop
        .state(desktop.find("revival-key-1")?)?
        .text
        .as_deref()
        .unwrap();
    assert!(key.contains("F10") && !key.contains('%'));
    assert_eq!(
        team.state(team.find("revival-key-1")?)?.text.as_deref(),
        Some("复活")
    );
    for seat in [1, 2] {
        let label = team.find(&format!("revival-member-{seat}"))?;
        let member = &members[&(seat + 10)];
        assert_eq!(
            team.state(label)?.text.as_deref(),
            Some(member.name.as_str())
        );
        let badge = team.find(&format!("revival-seat-{seat}"))?;
        let Parameters::Image(image) = team.parameters(badge)? else {
            panic!()
        };
        assert_eq!(image.sprite.path, TEAM);
        assert_eq!(image.sprite.frame, i32::from(seat));
        assert!(desktop.find(&format!("revival-seat-{seat}")).is_err());
    }
    assert_eq!(
        team.visual_clips[&team.find("revival-party-1")?.index()][1],
        HINT_BORDER
    );
    click(&mut team, &mut font, "revive:1")?;
    click(&mut team, &mut font, "revive-face:3")?;
    hud.elapsed[0] = Some(500);
    hud.wipe = Some(500);
    hud.elapsed[3] = Some(500);
    let mut own = frame(&room, &mut assets, &mut font, hud, "use", true)?;
    assert_eq!(index(&own, "revival-use"), 0);
    assert_eq!(index(&own, "revival-use-flash"), 1);
    assert_eq!(index(&own, "revival-countdown"), 11);
    let Parameters::NumberSet(spec) = own.parameters(own.find("revival-balance-0")?)? else {
        panic!()
    };
    let (digits, _) = Scene::number_sprites(&mut assets, spec, spec.value)?;
    assert_eq!(digits.len(), 2);
    for (i, frame) in [16, 17].into_iter().enumerate() {
        assert_eq!(digits[i].pixels, assets.sprite(COUNTDOWN, frame)?.pixels);
    }
    for seat in 0..4 {
        click(&mut own, &mut font, &format!("revive:{seat}"))?;
    }
    hud.balance = 0;
    let empty = frame(&room, &mut assets, &mut font, hud, "empty", true)?;
    assert!(empty.find("revival-buy").is_err());
    assert!(empty.find("revival-use").is_err());
    hud.purchase = Some((507, 150));
    let mut buy = frame(&room, &mut assets, &mut font, hud, "buy", true)?;
    for (name, value) in [("revival-price", "150"), ("revival-cera", "507")] {
        assert!(
            buy.state(buy.find(name)?)?
                .text
                .as_deref()
                .unwrap()
                .contains(value)
        );
    }
    click(&mut buy, &mut font, "revive:0")?;
    hud.limit = Some((0, 3));
    hud.wipe = Some(9000);
    let exhausted = frame(&room, &mut assets, &mut font, hud, "exhausted", true)?;
    assert!(exhausted.find("revival-buy").is_err() && exhausted.find("revive:0").is_err());
    assert_eq!(index(&exhausted, "revival-countdown"), 2);
    hud.balance = 9;
    let gate = dnf_pvf::town::WorldMap::load(&assets.pvf, 5)?;
    room.entry = dnf_game::dungeon::DungeonEntry::select(
        &assets.pvf,
        &gate,
        60,
        dnf_protocol::dungeon::SelectDungeon {
            dungeon_index: 1502,
            dungeon_difficulty: 0,
            mode: 0,
        },
    )?;
    hud.limit = Some((1, 3));
    let ancient = frame(&room, &mut assets, &mut font, hud, "ancient", true)?;
    assert_eq!(index(&ancient, "revival-use"), 38);
    assert_eq!(index(&ancient, "revival-left"), 26);
    assert_eq!(index(&ancient, "revival-total"), 28);
    assert_eq!(
        ancient.state(ancient.find("revival-countdown")?)?.position,
        [282, 116]
    );
    let gate = dnf_pvf::town::WorldMap::load(&assets.pvf, 100)?;
    room.entry = dnf_game::dungeon::DungeonEntry::select(
        &assets.pvf,
        &gate,
        60,
        dnf_protocol::dungeon::SelectDungeon {
            dungeon_index: 11000,
            dungeon_difficulty: 0,
            mode: 0,
        },
    )?;
    let tower = frame(&room, &mut assets, &mut font, hud, "tower", true)?;
    assert!(tower.find("revival-dead-1").is_ok());
    for name in [
        "revival-countdown",
        "revival-use",
        "revival-party-1",
        "revive:1",
        "revive-face:1",
    ] {
        assert!(tower.find(name).is_err());
    }
    Ok(())
}

/// COUNT_DOWN 在原 XML 上登记为独立 WAV，实装包应混出有效样本。
#[test]
fn revival_hud_audio() -> Result<()> {
    use crate::audio::{AudioProcessor, Group, RATE};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut processor = AudioProcessor::open(&root)?;
    processor.play("COUNT_DOWN", Group::Interface, None)?;
    let mut samples = vec![[0.; 2]; RATE as usize];
    processor.mix(&mut samples)?;
    assert!(samples.iter().flatten().any(|&v| v != 0.0));
    Ok(())
}
