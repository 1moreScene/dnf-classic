//! 社区与邀请复用桌面实际渲染器，回放真实控件点击及网络状态变化。
use super::*;
use crate::{canvas::Canvas, game_ui::WindowKind};
use dnf_protocol::player::CurrentCharacterInfo;
use std::path::Path;

const PAGE: WindowKind = WindowKind::Popup(16);

/// 准备本地原版词条和身份，未初始化的名单不得显示假关系。
fn setup() -> Result<(GameUi, Assets, Font)> {
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let font = Font::new(assets.font()?)?;
    let mut ui = GameUi::default();
    ui.data.current = Some(CurrentCharacterInfo {
        actor_id: 1,
        job: 0,
        growth: 0,
        level: 19,
        expert_job: 0,
        expert_experience: 0,
    });
    ui.dialog_player = "师徒甲".into();
    ui.guild_window.update_presence(
        "师徒甲",
        [("师徒甲", false, false), ("附近乙", false, true)].into_iter(),
    );
    ui.open_navigation_window("community:mentor", &assets)?;
    Ok((ui, assets, font))
}

/// 录入名字以外的数据均经过 82 的序列化与解析，保证界面按实际协议解释进度。
fn member(name: &str, level: u8, channel: u8, experience: u32) -> Member {
    Member {
        name: name.into(),
        channel,
        level,
        intimacy: 10,
        experience,
        required: 100,
        blocks_owner: false,
    }
}

/// 用异步队列相同的入口交付命令应答与独立通知。
fn deliver(ui: &mut GameUi, assets: &Assets, n: Notice, now: u64) -> Result<()> {
    let frame = n.frame()?;
    ui.mentor_notice(
        assets,
        dnf_protocol::mentor::parse_notice(&frame)?.unwrap(),
        now,
        &mut None,
    )
}

/// 每次状态变化后重建场景，保留项目 854×480 桌面画布的坐标和控件层级。
fn frame(ui: &mut GameUi, assets: &mut Assets, font: &mut Font, name: &str) -> Result<Scene> {
    let mut s = Scene::from_document(
        "town",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        assets,
    )?;
    s.enable_wide_preview();
    ui.chatting.update(font, 10000, false, false)?;
    ui.chatting.build(&mut s, assets, font)?;
    if let Some(win) = ui.manager.find(PAGE) {
        ui.draw_navigation_window(&mut s, assets, font, ui.manager.window(win)?)?;
    }
    ui.draw_friends(&mut s, assets, font)?;
    ui.mentor.draw(&mut s, assets, font)?;
    s.drain_events();
    let mut canvas = Canvas::desktop()?;
    assert_eq!((canvas.width, canvas.height), (854, 480));
    s.render(assets, font, &mut canvas)?;
    if let Some(dest) = std::env::var_os("DNF_MENTOR_FRAMES") {
        // Canvas::save 保护已存在文件，独立测试进程的输出也应彼此隔离。
        let frames = Path::new(&dest).join(format!("mentor-ui-{}", std::process::id()));
        std::fs::create_dir_all(&frames)?;
        canvas.save(&frames.join(format!("mentor-{name}.png")))?;
    }
    Ok(s)
}

/// 按下和释放都通过鼠标命中层，避免直接伪造高层动作掩盖点击穿透。
fn click(
    ui: &mut GameUi,
    s: &mut Scene,
    assets: &Assets,
    font: &mut Font,
    key: &str,
) -> Result<()> {
    let id = s.find(key)?;
    let [x, y] = s.states[id.index()].position;
    s.pointer_move(Some([x + 4, y + 4]), font)?;
    assert_eq!(s.hit().map(|v| v.0), Some(id.index()), "{key}");
    s.mouse(true, font)?;
    s.mouse(false, font)?;
    let events = s.drain_events();
    assert!(
        events
            .iter()
            .any(|e| e.name == key && matches!(e.kind, EventKind::Clicked)),
        "{key} {events:?}"
    );
    if ui.mentor.modal() {
        ui.mentor.events(&events);
    } else if ui.friends.modal() {
        assert!(ui.friends_input(s, &events));
    } else {
        assert!(ui.events(&events, s, assets)?);
    }
    Ok(())
}

/// 验证名册绘制和各入口。已选定的名字在通知重排时不能随行号变化。
#[test]
fn roster_and_actions() -> Result<()> {
    let (mut ui, mut assets, mut font) = setup()?;
    let mut modal = None;
    assert_eq!(
        ui.mentor_request(&assets, &mut modal, 0)?,
        Some(Request::List)
    );
    let mut empty = frame(&mut ui, &mut assets, &mut font, "empty")?;
    assert_eq!(assets.key_name(54)?, "'");
    assert_eq!(
        empty.states[empty.find("game-window:community:title")?.index()]
            .text
            .as_deref(),
        Some("师徒(')")
    );
    click(
        &mut ui,
        &mut empty,
        &assets,
        &mut font,
        "game-window:community:action:0",
    )?;
    let mut edit = frame(&mut ui, &mut assets, &mut font, "edit")?;
    assert_eq!(
        edit.states[edit.find("mentor:label")?.index()]
            .text
            .as_deref(),
        Some("名称:")
    );
    assert!(edit.find("game-window:community:action:0")?.index() < edit.modal_start);
    ui.mentor.key("Enter");
    assert_eq!(ui.mentor_request(&assets, &mut modal, 0)?, None);
    assert!(
        matches!(modal.take(), Some(Modal::Notice{message}) if message==assets.strings.getStr(1120)?)
    );
    edit.text_input("师父甲", &mut font)?;
    ui.mentor.events(&edit.drain_events());
    let mut typed = frame(&mut ui, &mut assets, &mut font, "typed")?;
    click(&mut ui, &mut typed, &assets, &mut font, "mentor:accept")?;
    assert_eq!(
        ui.mentor_request(&assets, &mut modal, 200)?,
        Some(Request::Enter("师父甲".into()))
    );
    assert_eq!(ui.mentor_request(&assets, &mut modal, 201)?, None);
    assert!(ui.mentor.pending());
    deliver(
        &mut ui,
        &assets,
        Notice::Requested {
            name: "师父甲".into(),
            error: 0,
        },
        250,
    )?;
    assert!(!ui.mentor.pending() && ui.mentor.master.is_none());
    deliver(
        &mut ui,
        &assets,
        Notice::Decision {
            decision: 1,
            role: 1,
            level: 60,
            name: "师父甲".into(),
        },
        300,
    )?;
    assert_eq!(
        ui.mentor_request(&assets, &mut modal, 300)?,
        Some(Request::List)
    );
    deliver(
        &mut ui,
        &assets,
        Notice::List {
            master: Some(member("师父甲", 60, 6, 50)),
            students: vec![
                member("离线丙", 12, OFFLINE, 0),
                member("远方丁", 9, 10, 99),
                member("附近乙", 2, 1, 100),
            ],
        },
        400,
    )?;
    let mut list = frame(&mut ui, &mut assets, &mut font, "roster")?;
    assert_eq!(
        list.states[list.find("game-window:community:column:210")?.index()]
            .text
            .as_deref(),
        Some("亲密度")
    );
    let pos = |n: &str| -> Result<i32> {
        Ok(list.states[list
            .find(&format!("game-window:community:member:{n}"))?
            .index()]
        .position[1])
    };
    assert_eq!(pos("离线丙")? - pos("附近乙")?, 38);
    assert_eq!(pos("远方丁")? - pos("附近乙")?, 19);
    assert_eq!(pos("附近乙")? - pos("师父甲")?, 38);
    for (name, width) in [
        ("师父甲", 14),
        ("离线丙", 0),
        ("附近乙", 29),
        ("远方丁", 28),
    ] {
        let key = format!("game-window:community:member:{name}");
        let id = list.find(&format!("{key}:progress"))?;
        assert_eq!(list.visual_clips[&id.index()], [0, 0, width, 5]);
        assert_eq!(
            list.find(&format!("{key}:channel")).is_ok(),
            matches!(name, "师父甲" | "远方丁")
        );
    }
    click(
        &mut ui,
        &mut list,
        &assets,
        &mut font,
        "game-window:community:member:离线丙",
    )?;
    let mut popup = frame(&mut ui, &mut assets, &mut font, "offline")?;
    assert!(popup.find("friends:party-whisper").is_err());
    assert!(popup.find("friends:party-mentor-add").is_err());
    click(
        &mut ui,
        &mut popup,
        &assets,
        &mut font,
        "friends:party-mentor-remove",
    )?;
    let mut confirm = frame(&mut ui, &mut assets, &mut font, "confirm")?;
    click(&mut ui, &mut confirm, &assets, &mut font, "mentor:cancel")?;
    assert_eq!(ui.mentor_request(&assets, &mut modal, 500)?, None);
    let mut page = frame(&mut ui, &mut assets, &mut font, "back")?;
    click(
        &mut ui,
        &mut page,
        &assets,
        &mut font,
        "game-window:community:action:1",
    )?;
    let mut remove = frame(&mut ui, &mut assets, &mut font, "remove")?;
    remove.text_input("离线丙", &mut font)?;
    ui.mentor.events(&remove.drain_events());
    ui.mentor.key("Enter");
    assert!(ui.mentor.confirm.is_some() && ui.mentor.send.is_none());
    let mut confirm = frame(&mut ui, &mut assets, &mut font, "remove-confirm")?;
    click(&mut ui, &mut confirm, &assets, &mut font, "mentor:confirm")?;
    assert_eq!(
        ui.mentor_request(&assets, &mut modal, 550)?,
        Some(Request::Secede("离线丙".into()))
    );
    deliver(
        &mut ui,
        &assets,
        Notice::Seceded(Some("离线丙".into())),
        600,
    )?;
    assert!(ui.mentor.member("离线丙").is_none());
    let mut page = frame(&mut ui, &mut assets, &mut font, "removed")?;
    click(
        &mut ui,
        &mut page,
        &assets,
        &mut font,
        "game-window:community:help",
    )?;
    let guide = assets.strings.getStr(1525)?.to_owned();
    assert!(!guide.to_ascii_uppercase().contains("COF"));
    assets.strings.insert(1525, format!("COF\ncOf\n{guide}"));
    let mut help = frame(&mut ui, &mut assets, &mut font, "help")?;
    assert!(help.find("game-window:community:action:0").is_ok());
    assert!(help.find("game-window:community:member:附近乙").is_err());
    assert_eq!(
        help.states[help.find("game-window:community:line:0")?.index()]
            .text
            .as_deref(),
        guide.lines().next()
    );
    // 滚到末页，排除说明不能流入后续行。滚轮命中应覆盖正文，而不限于右侧滑块。
    let [x, y] = help.states[help.find("game-window:community:line:0")?.index()].position;
    help.pointer_move(Some([x + 4, y + 4]), &mut font)?;
    help.wheel(-100)?;
    let events = help.drain_events();
    assert!(ui.events(&events, &mut help, &assets)?);
    let mut help = frame(&mut ui, &mut assets, &mut font, "help-end")?;
    let lines = crate::layout::lines(&mut font, &guide, 220)?;
    for (i, expected) in lines[lines.len() - 19..].iter().enumerate() {
        let id = help.find(&format!("game-window:community:line:{i}"))?;
        assert_eq!(
            help.states[id.index()].text.as_deref(),
            Some(expected.as_str())
        );
    }
    click(
        &mut ui,
        &mut help,
        &assets,
        &mut font,
        "game-window:community:back",
    )?;
    assert!(ui.mentor_open());
    Ok(())
}

/// 受邀、超时与重复回包只提交一次；另一弹窗遮挡时不得触发未看见的接受。
#[test]
fn invitation_and_conflict() -> Result<()> {
    let (mut ui, mut assets, mut font) = setup()?;
    let invite = Notice::Invited {
        name: "角色乙".into(),
        level: 31,
    };
    ui.mentor.tick(0, true, true);
    assert_eq!(ui.mentor.take_request(0), Some(Request::List));
    deliver(&mut ui, &assets, invite.clone(), 1)?;
    assert!(ui.mentor.tick(1, true, true));
    let mut question = frame(&mut ui, &mut assets, &mut font, "invitation")?;
    assert!(question.find("game-window:community:help")?.index() < question.modal_start);
    assert!(!ui.mentor.tick(5000, true, true));
    click(&mut ui, &mut question, &assets, &mut font, "mentor:yes")?;
    assert_eq!(ui.mentor.take_request(5000), Some(Request::Reply(1)));
    assert!(!ui.mentor.tick(5001, true, true));
    assert_eq!(ui.mentor.take_request(5001), None);
    deliver(&mut ui, &assets, invite.clone(), 6000)?;
    ui.mentor.tick(6000, true, true);
    assert!(ui.mentor.tick(11000, true, true));
    assert_eq!(ui.mentor.take_request(11000), Some(Request::Reply(2)));
    deliver(&mut ui, &assets, invite.clone(), 12000)?;
    assert!(!ui.mentor.tick(12000, true, false));
    assert!(!ui.mentor.modal());
    assert!(ui.mentor.tick(17000, true, false));
    assert_eq!(ui.mentor.take_request(17000), Some(Request::Reply(2)));
    deliver(&mut ui, &assets, invite, 20000)?;
    ui.mentor.tick(20000, true, true);
    let mut stale = frame(&mut ui, &mut assets, &mut font, "previous")?;
    deliver(
        &mut ui,
        &assets,
        Notice::Invited {
            name: "另一位".into(),
            level: 42,
        },
        20000,
    )?;
    ui.mentor.tick(20000, true, true);
    click(&mut ui, &mut stale, &assets, &mut font, "mentor:yes")?;
    assert_eq!(ui.mentor.take_request(20000), None);
    let mut decline = frame(&mut ui, &mut assets, &mut font, "decline")?;
    click(&mut ui, &mut decline, &assets, &mut font, "mentor:no")?;
    assert_eq!(ui.mentor.take_request(20001), Some(Request::Reply(2)));
    deliver(
        &mut ui,
        &assets,
        Notice::Reply(Some(dnf_protocol::mentor::MemberInfo {
            role: 0,
            level: 31,
            name: "角色乙".into(),
        })),
        20002,
    )?;
    assert_eq!(ui.mentor.take_request(20002), None);
    let notice = frame(&mut ui, &mut assets, &mut font, "rejected")?;
    let text = notice
        .states
        .iter()
        .filter_map(|v| v.text.as_deref())
        .collect::<String>();
    assert!(text.contains(assets.strings.getStr(1524)?), "{text}");
    assert!(ui.social_action("party-mentor-add", "新朋友"));
    assert_eq!(
        ui.mentor_request(&assets, &mut None, 21000)?,
        Some(Request::Enter("新朋友".into()))
    );
    let mut modal = None;
    ui.mentor_notice(
        &assets,
        Notice::Requested {
            name: "新朋友".into(),
            error: 42,
        },
        21001,
        &mut modal,
    )?;
    assert!(
        matches!(modal.take(),Some(Modal::Notice {message}) if message==assets.strings.getStr(1529)?.replace("%s","新朋友"))
    );
    assert!(!ui.mentor.pending());
    Ok(())
}

/// 开页查询和关系变更走不同的刷新限制，师徒的在线记录无需先成为好友。
#[test]
fn refresh_and_presence() -> Result<()> {
    let (mut ui, mut assets, mut font) = setup()?;
    let mut modal = None;
    let mentor = &mut ui.mentor;
    assert_eq!(mentor.take_request(0), Some(Request::List));
    mentor.open();
    assert_eq!(mentor.take_request(2999), None);
    mentor.open();
    assert_eq!(mentor.take_request(3000), Some(Request::List));
    deliver(
        &mut ui,
        &assets,
        Notice::List {
            master: Some(member("师父乙", 53, OFFLINE, 23)),
            students: vec![],
        },
        3100,
    )?;
    ui.mentor.open();
    assert_eq!(ui.mentor.take_request(13099), None);
    ui.mentor.open();
    assert_eq!(ui.mentor.take_request(13100), Some(Request::List));
    assert!(!ui.friends.contains("师父乙"));
    ui.mentor.master.as_mut().unwrap().blocks_owner = true;
    for (online, expected) in [(true, 11), (false, OFFLINE)] {
        deliver(
            &mut ui,
            &assets,
            Notice::Presence {
                online,
                channel: 11,
                role: 1,
                name: "师父乙".into(),
            },
            13101,
        )?;
        assert_eq!(ui.mentor.member("师父乙").unwrap().channel, expected);
        assert!(!ui.mentor.member("师父乙").unwrap().blocks_owner);
    }
    ui.mentor.add("师父乙");
    assert_eq!(ui.mentor_request(&assets, &mut modal, 13102)?, None);
    assert!(
        matches!(modal.take(),Some(Modal::Notice {message}) if message==assets.strings.getStr(1522)?)
    );
    ui.mentor.remove("师父乙");
    deliver(&mut ui, &assets, Notice::Removed("师父乙".into()), 14000)?;
    ui.mentor.key("Enter");
    assert_eq!(ui.mentor_request(&assets, &mut modal, 14001)?, None);
    assert!(
        matches!(modal.take(),Some(Modal::Notice {message}) if message==assets.strings.getStr(1523)?)
    );
    assert_eq!(ui.mentor.take_request(14001), Some(Request::List));
    deliver(
        &mut ui,
        &assets,
        Notice::Reward {
            gold: 25,
            fatigue: 0,
            name: "学徒甲".into(),
        },
        15000,
    )?;
    deliver(
        &mut ui,
        &assets,
        Notice::Reward {
            gold: 0,
            fatigue: 3,
            name: "学徒乙".into(),
        },
        15100,
    )?;
    ui.close_navigation_window(PAGE)?;
    let s = frame(&mut ui, &mut assets, &mut font, "rewards")?;
    let text = s
        .states
        .iter()
        .filter_map(|state| state.text.as_deref())
        .collect::<String>();
    assert!(
        text.contains("学徒甲")
            && text.contains("学徒乙")
            && text.contains("25")
            && text.contains('3'),
        "{text}"
    );
    assert_eq!(text.matches("进入11频道").count(), 1);
    Ok(())
}
