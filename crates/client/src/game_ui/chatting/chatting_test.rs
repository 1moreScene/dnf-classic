use super::*;
use crate::{canvas::Canvas, game_ui::CNRDBaseInterface, town::mobile};
use std::path::Path;

/// 通过实际底栏、聊天控件和渲染命中表复查宽屏。仅显式指定目录时保存离屏证据。
fn frame(
    assets: &mut Assets,
    font: &mut Font,
    chat: &CNRDChatting,
    percent: u8,
    reserved: i32,
    name: &str,
) -> Result<Scene> {
    let mut scene = Scene::from_document(
        "chat",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        assets,
    )?;
    let width = mobile::width();
    scene.mobile_wide = width > crate::town::VIEW_WIDTH;
    scene.hud_layout.percent = percent;
    scene.hud_right_reserve = reserved;
    CNRDBaseInterface::default().build(&mut scene, assets, font, &Default::default(), None, false)?;
    scene.hud_layout.end = scene.states.len();
    chat.build(&mut scene, assets, font)?;
    let mut canvas = Canvas::mobile()?;
    let mut paint = |canvas: &mut Canvas| -> Result<()> {
        canvas.begin_frame();
        canvas.clear(0x455469);
        scene.render(assets, font, canvas)?;
        canvas.finish_frame();
        Ok(())
    };
    paint(&mut canvas)?;
    let pixels = canvas.pixels.clone();
    paint(&mut canvas)?;
    assert!(pixels == canvas.pixels, "缓存重画 {width}-{name}");
    if let Some(dir) = std::env::var_os("DNF_CHAT_AUDIT_DIR") {
        std::fs::create_dir_all(&dir)?;
        canvas.save(&Path::new(&dir).join(format!("{width}-{name}.png")))?;
    }
    Ok(scene)
}

/// 在不同宽屏尺寸的桌面与手机上用同一组屏幕点击复查悬停、展开、筛选、滚动及居中输入。
#[test]
fn wide_chat_layout() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("game-ui-resources.json")?;
    assets.mount("skill-quickslot-resources.json")?;
    assets.equipment()?;
    let mut font = Font::new(assets.font()?)?;
    let previous = mobile::width();
    for (width, percent, dungeon) in [(844, 100, false), (854, 125, false), (1067, 100, true)] {
        mobile::configure(width, mobile::HEIGHT as u32);
        let left = -mobile::inset();
        let top = if dungeon { 85 } else { 53 };
        let mut chat = CNRDChatting::default();
        for _ in 0..24 {
            chat.system_notice(31, "道具或技能的冷却时间未结束".into());
        }
        chat.update(&mut font, 0, dungeon, true)?;
        let mut scene = frame(&mut assets, &mut font, &chat, percent, 0, "closed")?;
        assert_eq!(
            scene.state(scene.find("chat:line:0")?)?.position,
            [left + 21, top + 8]
        );
        scene.pointer = Some([left + 30, top + 12]);
        assert!(chat.pointer(&scene, true));
        let mut scene = frame(&mut assets, &mut font, &chat, percent, 0, "open")?;
        for (name, pos) in [
            ("chat:line:0", [left + 21, top + 8]),
            ("chat:background", [left, top]),
            ("chat:scroll", [left + 3, top + 3]),
            ("chat:tab:0", [left + 18, top - 18]),
        ] {
            assert_eq!(scene.state(scene.find(name)?)?.position, pos);
        }
        scene.pointer = Some([left + 30, top + 12]);
        scene.wheel(1)?;
        assert_eq!(scene.state(scene.find("chat:scroll")?)?.value, 15);
        scene.pointer = Some([left + 31, top - 8]);
        assert_eq!(scene.hit().unwrap().0, scene.find("chat:tab:0")?.index());
        scene.right_mouse(true);
        scene.right_mouse(false);
        for e in scene.drain_events() {
            chat.event(&e)?;
        }
        assert_eq!(chat.filter_tab, Some(0));
        scene.pointer = Some([left + 38, top + 8]);
        assert!(chat.pointer(&scene, true));
        assert_eq!(chat.hover_row, Some(0));
        let mut scene = frame(&mut assets, &mut font, &chat, percent, 0, "filter")?;
        scene.pointer = Some([0, top + 80]);
        chat.pointer(&scene, true);
        assert!(!chat.visible);
        if width == 854 {
            chat.place_below_bars(35);
            scene.pointer = Some([left + 30, top + 12 + 35]);
            assert!(chat.pointer(&scene, true));
            let battle = frame(&mut assets, &mut font, &chat, percent, 0, "two-rows")?;
            assert_eq!(battle.state(battle.find("chat:tab:0")?)?.position[1], 70);
            chat.place_below_bars(0);
            chat.pointer(&scene, false);
        }
        chat.input_key("Enter", &mut scene, &mut font, 1, false, None, &assets.strings, &Default::default())?;
        let mut scene = frame(&mut assets, &mut font, &chat, percent, 0, "input")?;
        let [x, y] = scene.state(scene.find("chat:input:bar")?)?.position;
        assert_eq!(x, 59);
        let hud = scene.hud_layout.rect([0, CNRDBaseInterface::BACKGROUND_TOP, 0, 0]);
        assert_eq!(y + assets.sprite(IMAGE, 54)?.canvas[1], hud[1]);
        assert_eq!(scene.ime_rect(), Some([101, y + 6, 475, 14]));
        scene.pointer = Some([70, y + 9]);
        scene.mouse(true, &mut font)?;
        scene.mouse(false, &mut font)?;
        for e in scene.drain_events() {
            chat.event(&e)?;
        }
        let reserved = if width == 854 { 640 - 366 } else { 0 };
        let mut scene = frame(&mut assets, &mut font, &chat, percent, reserved, "channels")?;
        if reserved > 0 {
            let [x, _] = scene.state(scene.find("chat:input:bar")?)?.position;
            let free = width as i32 - reserved - assets.sprite(IMAGE, 54)?.canvas[0];
            assert_eq!(x, left + free / 2);
        }
        let [x, y] = scene.state(scene.find("chat:input:party")?)?.position;
        scene.pointer = Some([x + 8, y + 8]);
        assert!(chat.sync_input(&mut scene, &mut font, true, &assets.strings)?);
        let scene = frame(
            &mut assets,
            &mut font,
            &chat,
            percent,
            reserved,
            "highlight",
        )?;
        assert_eq!(
            scene.state(scene.find("chat:input:highlight")?)?.position,
            [x, y + 2]
        );
    }
    mobile::configure(previous as u32, mobile::HEIGHT as u32);
    Ok(())
}

/// A5D3F0 的最后一条覆盖限时正文，两条正文均写入系统消息。核对原图与重绘。
#[test]
fn cold_boy_system_announcement() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("game-ui-resources.json")?;
    assets.mount("skill-quickslot-resources.json")?;
    assets.load_chinese_numbered_strings()?;
    assets.equipment()?;
    let mut font = Font::new(assets.font()?)?;
    let mut chat = CNRDChatting::default();
    chat.update(&mut font, 0, true, false)?;
    for id in [0x1055, 0x128e] {
        chat.announce(assets.strings.getStr(id)?.to_owned(), 0xff00fafa_u32.to_le_bytes());
    }
    assert_eq!(chat.pending.len(), 2);
    for (age, alpha) in [(0, Some(255)), (3000, Some(255)), (3500, Some(127)), (4000, None)] {
        chat.update(&mut font, age, true, false)?;
        assert_eq!(chat.announcement_alpha(), alpha);
        frame(&mut assets, &mut font, &chat, 100, 0, &format!("cold-heart-{age}"))?;
    }
    Ok(())
}

/// 测试真实输入框、称呼宽度和原始发送报文。转场及退队不能将未发的悄悄话变成队伍或附近消息。
#[test]
fn whisper_edit_and_reply() -> Result<()> {
    use dnf_protocol::chat::{ChatCommand, SOCIAL_CHAT, Whisper};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    crate::game_ui::GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut chat = CNRDChatting::default();
    let actors = BTreeMap::new();
    // 每次重绘重新建立控件，保持与实际主界面一致。
    let next = |assets: &mut Assets| -> Result<Scene> {
        let mut scene = Scene::from_document(
            "town",
            dnf_pvf::ui::Document { encoding: "utf-8-bom", controls: vec![] },
            assets,
        )?;
        scene.enable_wide_preview();
        Ok(scene)
    };
    let mut scene = next(&mut assets)?;
    chat.input_key("Enter", &mut scene, &mut font, 1, false, None, &assets.strings, &actors)?;
    chat.build(&mut scene, &mut assets, &mut font)?;
    for text in ["/R ", "这", "条", "不能公开"] {
        scene.text_input(text, &mut font)?;
        chat.sync_input(&mut scene, &mut font, true, &assets.strings)?;
    }
    assert!(chat.input_key("Enter", &mut scene, &mut font, 1, false, None, &assets.strings, &actors)?.is_none());
    chat.update(&mut font, 1, false, false)?;
    assert_eq!(chat.last_line(), Some(assets.strings.getStr(323)?));
    let wire = Whisper::command(1, "本机", "收到吗")?;
    let incoming = Whisper::parse(&wire)?;
    let mut frame = Frame {
        kind: 0,
        opcode: SOCIAL_CHAT,
        body: incoming.notification(0, "发言甲")?,
    };
    assert!(chat.receive_whisper(&frame, &assets, &mut scene.audio)?);
    assert!(matches!(&scene.audio.drain()[..], [crate::audio::Command::Play { tag, .. }] if tag == "CHAT_MESSAGE"));
    frame.body = incoming.notification(77, "发言乙")?;
    assert!(chat.receive_whisper(&frame, &assets, &mut scene.audio)?);
    assert!(scene.audio.drain().is_empty());
    chat.update(&mut font, 2, true, true)?;
    let error = assets.strings.getStr(328)?.replacen("%s", "发言乙", 1);
    assert_eq!(chat.lines.iter().skip(2).map(|l| l.text.as_str()).collect::<String>(), error);
    assert!(chat.pages[4].iter().any(|l| l.text == "发言甲 : 收到吗"));
    let mut scene = next(&mut assets)?;
    chat.input_key("Enter", &mut scene, &mut font, 1, false, None, &assets.strings, &actors)?;
    chat.build(&mut scene, &mut assets, &mut font)?;
    // 整体粘贴正好放得下，但换成实际收件人的称呼后过宽。应保留原指令供修改。
    let edit = scene.find("chat:input:edit")?;
    let mut draft = String::from("/r ");
    while font.width(&draft)? + font.width("甲")? <= 475 {
        draft.push('甲');
    }
    scene.set_text(edit, &draft, &mut font)?;
    assert!(chat.input_key("Enter", &mut scene, &mut font, 1, false, None, &assets.strings, &actors)?.is_none());
    assert_eq!(scene.state(edit)?.editor.as_ref().unwrap().text, draft);
    scene.set_text(edit, "", &mut font)?;
    scene.text_input("/r 回复", &mut font)?;
    assert!(chat.sync_input(&mut scene, &mut font, true, &assets.strings)?);
    let mut scene = next(&mut assets)?;
    chat.build(&mut scene, &mut assets, &mut font)?;
    let prefix = assets.strings.getStr(276)?.replacen("%s", "发言甲", 1);
    let w = font.width(&prefix)?;
    let mut canvas = Canvas::desktop()?;
    assert_eq!((canvas.width, canvas.height), (854, 480));
    canvas.begin_frame();
    scene.render(&mut assets, &mut font, &mut canvas)?;
    canvas.finish_frame();
    let [x, _, width, _] = scene.ime_rect().unwrap();
    assert_eq!((x, width), (101 + w, 475 - w));
    chat.update(&mut font, 3, false, false)?;
    let body = chat.input_key("Enter", &mut scene, &mut font, 1, true, None, &assets.strings, &actors)?.unwrap();
    assert!(ChatCommand::parse(&body).is_err());
    let sent = Whisper::parse(&body)?;
    assert_eq!((sent.name.as_str(), sent.actor, sent.text.as_ref()), ("发言甲", u16::MAX, "回复"));
    chat.update(&mut font, 4, false, false)?;
    assert_eq!(chat.last_line(), Some("给[发言甲] : 回复"));
    assert_eq!(chat.input.last_sender.as_deref(), Some("发言甲"));
    chat.start_whisper("发言丙");
    let mut scene = next(&mut assets)?;
    chat.build(&mut scene, &mut assets, &mut font)?;
    assert!(chat.clear_whisper_on_backspace(&scene));
    chat.input_key("Backspace", &mut scene, &mut font, 1, false, None, &assets.strings, &actors)?;
    assert!(!chat.clear_whisper_on_backspace(&scene));
    // A63990 优先选择 +1DC 的收件人，切换至喇叭后仍不能把私聊当作公开喊话。
    let horn = dnf_protocol::chat::Megaphone::from_item(36, 12).unwrap();
    let mut chat = CNRDChatting::default();
    chat.start_whisper("发言乙");
    let mut scene = next(&mut assets)?;
    chat.build(&mut scene, &mut assets, &mut font)?;
    scene.text_input("放弃", &mut font)?;
    chat.input_key("Escape", &mut scene, &mut font, 1, false, None, &assets.strings, &actors)?;
    assert!(!chat.editing());
    chat.start_megaphone(horn);
    let mut scene = next(&mut assets)?;
    chat.build(&mut scene, &mut assets, &mut font)?;
    assert!(chat.clear_whisper_on_backspace(&scene));
    scene.text_input("悄悄话", &mut font)?;
    let mut public = chat.clone();
    let body = chat.input_key("Enter", &mut scene, &mut font, 1, false, None, &assets.strings, &actors)?.unwrap();
    assert_eq!(body, Whisper::command(u16::MAX, "发言乙", "悄悄话")?);
    public.input_key("Tab", &mut scene, &mut font, 1, false, None, &assets.strings, &actors)?;
    let mut scene = next(&mut assets)?;
    public.build(&mut scene, &mut assets, &mut font)?;
    assert!(scene.find("chat:input:recipient").is_err());
    scene.set_text(scene.find("chat:input:edit")?, "公开喊话", &mut font)?;
    let body = public.input_key("Enter", &mut scene, &mut font, 1, false, None, &assets.strings, &actors)?.unwrap();
    assert_eq!(body, horn.command("公开喊话")?);
    Ok(())
}

/// 角色菜单的所有聊天别名都只分派一次，已选收件人也不能把指令变成私信或普通发言。
#[test]
fn social_player_commands() -> Result<()> {
    use crate::game_ui::PlayerCommand::*;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    crate::game_ui::GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut chat = CNRDChatting::default();
    let mut scene = Scene::from_document(
        "town",
        dnf_pvf::ui::Document { encoding: "utf-8-bom", controls: vec![] },
        &mut assets,
    )?;
    scene.enable_wide_preview();
    chat.start_whisper("上次来信人");
    chat.build(&mut scene, &mut assets, &mut font)?;
    let edit = scene.find("chat:input:edit")?;
    for (body, expected) in [
        ("/J 目标", Some(Invite("目标".into()))),
        ("/参与 目标", Some(Invite("目标".into()))),
        ("/加入 目标", Some(Invite("目标".into()))),
        ("/邀请 目标", Some(Invite("目标".into()))),
        ("/out", Some(Leave)),
        ("/OUT", Some(Leave)),
        ("/退出", Some(Leave)),
        ("/tr 目标", Some(Trade("目标".into()))),
        ("/TR 目标", Some(Trade("目标".into()))),
        ("/交易 目标", Some(Trade("目标".into()))),
        ("/target 目标", Some(Target("目标".into()))),
        ("/目标 目标", Some(Target("目标".into()))),
        ("/info 目标", Some(Info("目标".into()))),
        ("/查看 目标", Some(Info("目标".into()))),
        ("/ignore 目标", Some(Ignore("目标".into()))),
        ("/禁止 目标", Some(Ignore("目标".into()))),
        ("/j", None),
        ("/Out", None),
        ("/Tr 目标", None),
        ("/Target 目标", None),
        ("/INFO 目标", None),
        ("/IGNORE 目标", None),
        ("/交易 角色甲 角色乙", None),
        ("/退出 目标", None),
    ] {
        chat.start_whisper("上次来信人");
        scene.set_text(edit, body, &mut font)?;
        let packet = chat.input_key(
            "Enter", &mut scene, &mut font, 1, false, None, &assets.strings, &BTreeMap::new(),
        )?;
        assert!(packet.is_none(), "{body}");
        assert_eq!(chat.editing(), expected.is_none(), "{body}");
        assert_eq!(chat.take_player_command(), expected, "{body}");
        assert!(chat.take_player_command().is_none());
        assert!(chat.pending.is_empty());
    }
    Ok(())
}
