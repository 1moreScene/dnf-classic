//! 原版词条和实际控件命中的好友回放。
use super::*;
use crate::{canvas::Canvas, game_ui::WindowKind};
use std::path::Path;

const PAGE: WindowKind = WindowKind::Popup(16);

/// 生成固定角色号，名册按服务器发送次序存放。
fn member(n: u32, channel: u8) -> Entry {
    Entry {
        character_id: n,
        name: format!("角色{n}"),
        level: 60,
        job: 0,
        grow: 0,
        channel,
        online: channel != OFFLINE,
        blocks_owner: false,
    }
}

/// 运行好友页和各层弹窗，通过实际画布校验重绘及文字、焦点与命中层。
fn frame(ui: &GameUi, assets: &mut Assets, font: &mut Font, name: &str) -> Result<Scene> {
    let mut scene = Scene::from_document(
        "town",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        assets,
    )?;
    scene.enable_wide_preview();
    if let Some(win) = ui.manager.find(PAGE) {
        ui.draw_navigation_window(&mut scene, assets, font, ui.manager.window(win)?)?;
    }
    ui.blacklist.draw(&mut scene, assets, font)?;
    ui.draw_friends(&mut scene, assets, font)?;
    scene.drain_events();
    let mut canvas = Canvas::desktop()?;
    assert_eq!((canvas.width, canvas.height), (854, 480));
    scene.render(assets, font, &mut canvas)?;
    if let Some(dest) = std::env::var_os("DNF_SOCIAL_FRAMES") {
        canvas.save(&Path::new(&dest).join(format!("friends-{name}.png")))?;
    }
    Ok(scene)
}

/// 真实按下并释放，检查编辑或菜单不会把同批事件交给背景。
fn click(
    ui: &mut GameUi,
    scene: &mut Scene,
    assets: &Assets,
    font: &mut Font,
    key: &str,
) -> Result<()> {
    let id = scene.find(key)?;
    let [x, y] = scene.states[id.index()].position;
    scene.pointer_move(Some([x + 4, y + 4]), font)?;
    assert_eq!(scene.hit().map(|v| v.0), Some(id.index()), "{key}");
    scene.mouse(true, font)?;
    scene.mouse(false, font)?;
    let events = scene.drain_events();
    assert!(
        events
            .iter()
            .any(|e| e.name == key && matches!(e.kind, EventKind::Clicked)),
        "{key} {events:?}"
    );
    if ui.friends.modal() {
        assert!(ui.friends_input(scene, &events));
    } else if ui.blacklist.modal() {
        ui.blacklist.events(&events);
    } else {
        assert!(ui.events(&events, scene, assets)?);
    }
    Ok(())
}

/// 573B00 在最后一次接受之后两秒开放重复方向，反向状态立即通知。屏蔽隐藏频道。
#[test]
fn friends_presence() {
    let mut list = Friends::default();
    list.rows.push(member(1, OFFLINE));
    assert!(!list.status("不存在", 1, true, false, 0));
    assert!(list.status("角色1", 1, true, false, 0));
    assert!(!list.status("角色1", 2, true, false, 1999));
    assert_eq!(list.rows[0].channel, 2);
    assert!(list.status("角色1", 2, true, false, 2000));
    assert!(list.status("角色1", OFFLINE, false, false, 2001));
    assert!(!list.status("角色1", 1, true, true, 2002));
    assert_eq!(list.online("角色1"), Some(false));
    list.forget("角色1");
    assert!(list.rows.is_empty() && list.recent.is_empty());
    assert_eq!(list.online("角色1"), None);
}

/// 核验离线、跨区和附近头像，点中后发生重排仍只删除原角色。确认操作可退回、不重复发包。
#[test]
fn friends_dialogs() -> Result<()> {
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut ui = GameUi::default();
    let mut modal = None;
    ui.open_navigation_window("community:friends", &assets)?;
    let mut empty = frame(&ui, &mut assets, &mut font, "empty")?;
    click(
        &mut ui,
        &mut empty,
        &assets,
        &mut font,
        "game-window:community:action:0",
    )?;
    let mut edit = frame(&ui, &mut assets, &mut font, "add")?;
    assert!(edit.find("game-window:community:action:0")?.index() < edit.modal_start);
    ui.friends.key("Enter");
    assert!(ui.friends_request(&assets, &mut modal)?.is_none());
    assert!(
        matches!(modal.take(),Some(Modal::Notice{message}) if message==assets.strings.getStr(936)?)
    );
    edit.text_input("角色1", &mut font)?;
    let events = edit.drain_events();
    ui.friends_input(&mut edit, &events);
    let mut typed = frame(&ui, &mut assets, &mut font, "typed")?;
    click(&mut ui, &mut typed, &assets, &mut font, "friends:accept")?;
    let cmd = ui.friends_request(&assets, &mut modal)?.unwrap();
    assert_eq!(cmd, Request::Add("角色1".into()));
    assert!(ui.friends_request(&assets, &mut modal)?.is_none());
    assert!(!ui.friends.contains("角色1"));
    ui.friends_result(
        &assets,
        &cmd,
        Ok(Change::Added(member(1, OFFLINE))),
        &mut modal,
    )?;
    assert!(ui.friends.contains("角色1"));
    let mut rows = (1..=10).map(|n| member(n, OFFLINE)).collect::<Vec<_>>();
    rows[0].blocks_owner = true;
    rows[1] = member(2, 10);
    rows[2] = member(3, 1);
    rows[3] = member(4, 10);
    rows[3].blocks_owner = true;
    rows[5].name = "六字角色名字".into();
    ui.guild_window
        .update_presence("自己", [("角色3", false, true)].into_iter());
    ui.friends_notice(&assets, Notice::List(rows), 0)?;
    assert!(!ui.friends.rows[0].blocks_owner && ui.friends.rows[3].blocks_owner);
    let ids = ui
        .friends
        .sorted(&ui.guild_window)
        .into_iter()
        .map(|row| row.character_id)
        .collect::<Vec<_>>();
    assert_eq!(ids, [3, 2, 4, 1, 5, 6, 7, 8, 9, 10]);
    let mut roster = frame(&ui, &mut assets, &mut font, "roster")?;
    let first = roster.find("game-window:community:row:3")?;
    let other = roster.find("game-window:community:row:2")?;
    assert_eq!(
        roster.states[other.index()].position[1] - roster.states[first.index()].position[1],
        19
    );
    roster.find("game-window:community:scroll")?;
    let name = roster.find("game-window:community:row:6:name")?;
    let job = roster.find("game-window:community:row:6:job")?;
    assert!(
        roster.states[name.index()].position[0] + font.width("六字角色名字")?
            < roster.states[job.index()].position[0]
    );
    roster.find("game-window:community:row:2:channel")?;
    for i in [1, 3, 4] {
        assert!(
            roster
                .find(&format!("game-window:community:row:{i}:channel"))
                .is_err()
        );
    }
    click(
        &mut ui,
        &mut roster,
        &assets,
        &mut font,
        "game-window:community:row:2",
    )?;
    let mut menu = frame(&ui, &mut assets, &mut font, "online-menu")?;
    menu.find("friends:party-whisper")?;
    menu.pointer_move(Some([1, 1]), &mut font)?;
    menu.mouse(true, &mut font)?;
    assert!(ui.friends_input(&mut menu, &[]));
    assert!(!ui.friends.modal() && ui.friends_open());
    click(
        &mut ui,
        &mut roster,
        &assets,
        &mut font,
        "game-window:community:row:1",
    )?;
    let offline = frame(&ui, &mut assets, &mut font, "offline-menu")?;
    assert!(offline.find("friends:party-whisper").is_err());
    ui.friends_notice(
        &assets,
        Notice::Status {
            name: "角色1".into(),
            channel: 2,
            online: true,
            blocks_owner: false,
        },
        10,
    )?;
    let mut menu = frame(&ui, &mut assets, &mut font, "reordered")?;
    click(
        &mut ui,
        &mut menu,
        &assets,
        &mut font,
        "friends:party-friend-remove",
    )?;
    let mut confirm = frame(&ui, &mut assets, &mut font, "confirm")?;
    assert_eq!(ui.friends.confirm.as_deref(), Some("角色1"));
    click(&mut ui, &mut confirm, &assets, &mut font, "friends:cancel")?;
    assert!(ui.friends_request(&assets, &mut modal)?.is_none());
    ui.friends.begin(true);
    let mut edit = frame(&ui, &mut assets, &mut font, "remove")?;
    edit.text_input("角色1", &mut font)?;
    let events = edit.drain_events();
    ui.friends_input(&mut edit, &events);
    ui.friends.key("Enter");
    assert!(ui.friends_request(&assets, &mut modal)?.is_none());
    ui.friends.key("Enter");
    assert_eq!(
        ui.friends_request(&assets, &mut modal)?,
        Some(Request::Remove("角色1".into()))
    );
    ui.friends_notice(&assets, Notice::Removed("角色1".into()), 11)?;
    assert!(!ui.friends.contains("角色1"));
    // 失败词条按命令解释，不能把查询失败转为无关的操作提示。
    ui.friends_result(&assets, &cmd, Err(18), &mut modal)?;
    assert!(matches!(modal.take(), Some(Modal::Notice { message })
        if message == assets.strings.getStr(808)?));
    use dnf_protocol::blacklist::Request as Block;
    ui.blacklist_result(&assets, &Block::List, Err(19), &mut modal)?;
    assert!(modal.is_none());
    ui.blacklist_result(&assets, &Block::Remove("角色1".into()), Err(75), &mut modal)?;
    assert!(matches!(modal.take(), Some(Modal::Notice { message })
        if message == assets.strings.getStr(4761)?));
    Ok(())
}
