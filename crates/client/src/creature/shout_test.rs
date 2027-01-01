//! 波比从真实 CRE 读取计时，测量一次提交、取消、气泡和原版频道正文。
use super::*;
use dnf_protocol::chat::{Chat, ChatCommand};

/// 长短两档分别检查时间边界，跨帧不补旧消息。失效或同种换 UID 时销毁调度。
#[test]
fn creature_bobo_shout() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    crate::game_ui::GameUi::mount(&mut assets)?;
    let mut audio = SceneAudio::default();
    let mut pets = BTreeMap::new();
    let mut chat = crate::game_ui::CNRDChatting::default();
    Pet::sync(
        &mut pets,
        &mut assets,
        &mut audio,
        0,
        11,
        Some([63023, 1]),
        [100, 100, 0],
        true,
    )?;
    let p = pets.get_mut(&11).context("missing Bobo")?;
    assert_eq!(p.species, 20);
    let mut font = crate::font::Font::new(assets.font()?)?;
    let mut scene = Scene::from_document(
        "chat",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    // 真实编辑控件提交后，普通命令 17 应为空，随后生成决斗场房间的 124。
    chat.input_key("Enter", &mut scene, &mut font, 11, true, None, &assets.strings, &Default::default())?;
    chat.build(&mut scene, &mut assets, &mut font)?;
    scene.set_text(scene.find("chat:input:edit")?, "波比:房间消息", &mut font)?;
    assert!(
        chat.input_key("Enter", &mut scene, &mut font, 11, true, Some((p, 19)), &assets.strings, &Default::default())?
            .is_none()
    );
    assert!(!chat.editing());
    let body = p
        .advance_shout(&assets, &mut chat, 11, 1)?
        .context("missing shout")?;
    let command = ChatCommand::parse_creature(&body, 11)?;
    assert_eq!(command.channel, Channel::PvpRoom);
    assert_eq!(command.text, "房间消息");
    assert!(!p.submit_shout(Channel::Nearby, "测试:你好", 1, 0));
    assert!(!p.submit_shout(Channel::Nearby, "波比：你好", 1, 0));
    assert!(!p.submit_shout(Channel::Nearby, "波比  :你好", 1, 0));
    assert!(p.submit_shout(Channel::Nearby, "波比 :你好", 1, 0));
    for (level, duration, channel) in [
        (19, 60_000, Channel::Nearby),
        (20, 120_000, Channel::PvpRoom),
    ] {
        assert!(p.submit_shout(channel, "波比:你好\n伙伴", level, 0));
        for (now, expected) in [
            (0, false),
            (1, true),
            (5001, false),
            (5002, true),
            (duration, true),
            (duration + 5001, false),
        ] {
            let body = p.advance_shout(&assets, &mut chat, 11, now)?;
            assert_eq!(body.is_some(), expected, "{level} {now}");
            if let Some(bytes) = body {
                assert_eq!(bytes[..7], [channel as u8, 0, 0, 11, 0, 0, 0]);
                assert!(ChatCommand::parse_creature(&bytes, 21).is_err());
                let cmd = ChatCommand::parse_creature(&bytes, 11)?;
                assert_eq!(cmd.channel, channel);
                let event = Chat::parse(&cmd.notification(11))?;
                assert_eq!(event.actor_id, 11);
                assert_eq!(event.text, "你好 伙伴");
            }
        }
    }
    assert!(p.submit_shout(Channel::Party, "波比:不会发出", 1, 0));
    assert!(p.submit_shout(Channel::Party, "波比:", 1, 2));
    assert!(p.advance_shout(&assets, &mut chat, 11, 3)?.is_none());
    let long = format!("波比:{}", "中".repeat(71));
    assert!(p.submit_shout(Channel::Party, &long, 1, 4));
    assert!(p.advance_shout(&assets, &mut chat, 11, 5)?.is_none());
    assert!(p.balloon.update(5));
    assert!(!p.balloon.update(4504));
    assert!(p.balloon.update(4505));
    assert!(p.submit_shout(Channel::Nearby, "波比:Ase xZ", 1, 6));
    assert!(p.advance_shout(&assets, &mut chat, 11, 7)?.is_none());
    assert!(p.submit_shout(Channel::Nearby, "波比:换宠", 1, 8));
    Pet::sync(
        &mut pets,
        &mut assets,
        &mut audio,
        9,
        11,
        Some([63023, 2]),
        [100, 100, 0],
        true,
    )?;
    assert!(
        pets.get_mut(&11)
            .unwrap()
            .advance_shout(&assets, &mut chat, 11, 10)?
            .is_none()
    );
    Ok(())
}
