//! 使用原版窗口、控件与中文字库回放公会名册、公告和确认框。
use super::*;
use dnf_protocol::guild::{
    CALL_GUILD_ALL_MEMBERS, CALL_GUILD_ALL_MEMBERS_NEXT, CALL_GUILD_MEMBERS,
    CALL_GUILD_MEMBERS_NEXT, GuildInfo,
};
use std::path::Path;

/// syncGuildMembers 首包带公会名、积分与总数，续包只带 ID 和本页行。
fn page(id: u32, header: Option<(&str, u16)>, count: u8, first: usize) -> Result<Vec<u8>> {
    let mut b = vec![1];
    b.extend(id.to_le_bytes());
    if let Some((name, total)) = header {
        dnf_protocol::put_string(&mut b, &dnf_protocol::name_bytes(name)?);
        b.extend(567u32.to_le_bytes());
        b.extend(total.to_le_bytes());
    }
    b.push(count);
    for n in first..first + usize::from(count) {
        dnf_protocol::put_string(&mut b, &dnf_protocol::name_bytes(&format!("角色{n}"))?);
        dnf_protocol::put_string(&mut b, b"");
        b.extend(60u16.to_le_bytes());
        b.extend([
            0,
            0,
            if n == 96 { 255 } else { 2 },
            0,
            0,
            if n == 0 { 2 } else { 3 },
        ]);
        b.extend(0u32.to_le_bytes());
    }
    Ok(b)
}

/// 已关闭的窗口也刷新总人数。旧模式或其他公会的回包不能污染下一次展开的列表。
#[test]
fn guild_ui_roster_pages() -> Result<()> {
    let mut ui = GameUi::default();
    ui.data.guild = Some(GuildInfo {
        name: "公会".into(),
        ..Default::default()
    });
    ui.guild_page(CALL_GUILD_MEMBERS, &[0])?;
    let header = Some(("公会", 97));
    let first = page(41, header, 96, 0)?;
    let last = page(41, None, 1, 96)?;
    ui.guild_page(CALL_GUILD_MEMBERS, &first)?;
    let g = ui.data.guild.as_ref().unwrap();
    assert_eq!((g.members, g.points), (97, 567));
    assert!(ui.guild_window.members.is_empty());
    ui.open_guild()?;
    ui.guild_page(CALL_GUILD_MEMBERS, &first)?;
    ui.guild_page(CALL_GUILD_MEMBERS, &page(42, Some(("别会", 1)), 1, 0)?)?;
    ui.guild_page(CALL_GUILD_MEMBERS_NEXT, &page(42, None, 1, 96)?)?;
    ui.guild_page(CALL_GUILD_ALL_MEMBERS_NEXT, &last)?;
    assert_eq!(ui.guild_window.members.len(), 96);
    assert_eq!(ui.data.guild.as_ref().unwrap().members, 97);
    ui.guild_window.update_presence("角色1", std::iter::empty());
    assert_eq!(ui.guild_window.rows()[0].1.name, "角色1");
    assert_eq!(ui.guild_window.rows()[1].1.channel, 2);
    ui.guild_window.offline = true;
    ui.guild_page(CALL_GUILD_ALL_MEMBERS, &first)?;
    ui.guild_page(CALL_GUILD_ALL_MEMBERS_NEXT, &last)?;
    ui.guild_page(CALL_GUILD_ALL_MEMBERS_NEXT, &last)?;
    assert_eq!(ui.guild_window.rows().len(), 97);
    assert_eq!(ui.guild_window.rows()[96].1.channel, 255);
    ui.guild_page(CALL_GUILD_MEMBERS, &first)?;
    assert_eq!(ui.guild_window.members.len(), 97);
    Ok(())
}

/// “十一”和“一一”的 GBK 字节也能解出 UTF-8。成员定位、备注、通知与公告必须保留原文。
#[test]
fn guild_notice_gbk_names() -> Result<()> {
    use dnf_protocol::{Frame, guild::*, name_bytes, put_string};
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    let mut ui = GameUi::default();
    let mut font = Font::new(assets.font()?)?;
    let name = name_bytes("十一")?;
    let memo = memo_bytes("一一")?;
    assert_ne!(std::str::from_utf8(&name)?, "十一");
    assert_ne!(std::str::from_utf8(&memo)?, "一一");
    ui.data.guild = Some(GuildInfo { name: "一一".into(), ..Default::default() });
    ui.open_guild()?;
    ui.guild_page(CALL_GUILD_MEMBERS, &page(41, Some(("一一", 1)), 1, 0)?)?;
    ui.guild_window.members[0].name = "十一".into();
    let mut body = vec![];
    put_string(&mut body, &name);
    put_string(&mut body, &memo);
    let frame = Frame { kind: 0, opcode: GUILD_MEMBER_MEMO, body };
    assert!(ui.guild_notice(&assets, &frame, "", true)?);
    assert_eq!(ui.guild_window.members[0].memo, "一一");
    let mut body = vec![];
    put_string(&mut body, &message_bytes("十一")?);
    assert!(ui.data.receive(GUILD_MESSAGE, &body)?);
    let frame = Frame { kind: 0, opcode: GUILD_MESSAGE, body };
    assert!(ui.guild_notice(&assets, &frame, "", true)?);
    assert_eq!(ui.data.guild.as_ref().unwrap().message, "十一");
    let mut body = vec![1, 2];
    put_string(&mut body, &name);
    let frame = Frame { kind: 0, opcode: GUILD_PRESENCE, body };
    assert!(ui.guild_notice(&assets, &frame, "", true)?);
    ui.chatting.update(&mut font, 1, false, false)?;
    assert!(ui.chatting.last_line().is_some_and(|line| line.contains("十一")));
    Ok(())
}

/// 普通成员使用公会名单打开社交菜单，换目标后不能重放上一名单的按下和释放。
#[test]
fn guild_social_menu() -> Result<()> {
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut ui = GameUi::default();
    let mut modal = None;
    ui.data.guild = Some(GuildInfo {
        name: "公会".into(),
        ..Default::default()
    });
    ui.data.guild_grade = Some(3);
    ui.open_guild()?;
    ui.guild_window.update_presence("自己", std::iter::empty());
    ui.guild_page(CALL_GUILD_MEMBERS, &page(41, Some(("公会", 2)), 2, 0)?)?;
    let mut roster = frame(&ui, &mut assets, &mut font, "social-roster")?;
    let events = click(&mut roster, &mut font, "guild:select:0")?;
    ui.guild_input(&mut roster, &events, &mut modal, &assets)?;
    let mut first = frame(&ui, &mut assets, &mut font, "social-first")?;
    assert!(first.find("guild:kick").is_err());
    let old = click(&mut first, &mut font, "guild:party-friend-add")?;
    ui.escape_guild();
    let events = click(&mut roster, &mut font, "guild:select:1")?;
    ui.guild_input(&mut roster, &events, &mut modal, &assets)?;
    let mut menu = frame(&ui, &mut assets, &mut font, "social-menu")?;
    assert!(menu.popup_menu_command(ui.friends.menu_target(), &old).is_none());
    let events = click(&mut menu, &mut font, "guild:party-whisper")?;
    ui.guild_input(&mut menu, &events, &mut modal, &assets)?;
    assert!(ui.chatting.editing() && !ui.guild_window.open);
    Ok(())
}

/// 将实际命中区域、窗口分层与最终 854×480 像素放在同一次回放里。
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
    if let Some(window) = ui.manager.find(crate::game_ui::WindowKind::Popup(16)) {
        ui.draw_navigation_window(&mut scene, assets, font, ui.manager.window(window)?)?;
    }
    for win in ui.manager.visible() {
        match win.kind {
            crate::game_ui::WindowKind::Popup(24) => ui.storage_window(&mut scene, assets, font, win)?,
            crate::game_ui::WindowKind::Popup(164 | 168 | 170) => ui.power_dialog(&mut scene, assets, font, win)?,
            _ => {}
        }
    }
    if let Some(amount) = &ui.inventory.stack_number {
        amount.build(&mut scene, assets, font)?;
    }
    ui.draw_guild(&mut scene, assets, font)?;
    // 与角色场景重建相同，初始化编辑框的赋值不作为下一次用户的键盘事件。
    scene.drain_events();
    let mut canvas = crate::canvas::Canvas::desktop()?;
    scene.render(assets, font, &mut canvas)?;
    assert_eq!((canvas.width, canvas.height), (854, 480));
    if let Some(dest) = std::env::var_os("DNF_GUILD_FRAMES") {
        canvas.save(&Path::new(&dest).join(format!("{name}.png")))?;
    }
    Ok(scene)
}

/// 鼠标按下与抬起均走实际窗口命中，避免仅凭控件名验证输入。
fn click(scene: &mut Scene, font: &mut Font, key: &str) -> Result<Vec<UiEvent>> {
    let id = scene.find(key)?;
    let [x, y] = scene.states[id.index()].position;
    scene.pointer_move(Some([x + 5, y + 5]), font)?;
    assert_eq!(scene.hit().map(|v| v.0), Some(id.index()), "{key}");
    scene.mouse(true, font)?;
    scene.mouse(false, font)?;
    let events = scene.drain_events();
    assert!(
        events.iter().any(|e| e.name == key && matches!(e.kind, EventKind::Clicked)),
        "{key} {events:?}"
    );
    Ok(events)
}

/// 确认命令的提示按命令号检查，包含通知在应答前清掉公会数据的退会路径。
fn notice(modal: &mut Option<Modal>, expected: &str) {
    let Some(Modal::Notice { message }) = modal.take() else {
        panic!("missing guild notice")
    };
    assert_eq!(message, expected);
}

/// 博肯入口按职级、门槛和末级变化。公告草稿与服务端提交值分开，模态编辑器阻断下面的名册。
#[test]
fn guild_ui_dialogs() -> Result<()> {
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut ui = GameUi::default();
    let mut modal = None;
    // 9E12D0 和 9E131E 的相等分支继续比较一年，保留原程序在正好一天时的特殊显示。
    for (seconds, id, value) in [
        (0, 25001, 0),
        (1, 25001, 1),
        (3600, 25001, 2),
        (86_400, 25003, 0),
        (86_401, 25002, 2),
        (31_536_000, 25003, 0),
    ] {
        let member = Member {
            channel: u8::MAX,
            offline_seconds: seconds,
            ..Default::default()
        };
        assert_eq!(
            GuildWindow::presence(&assets, &member)?,
            assets.strings.getStr(id)?.replace("%d", &value.to_string())
        );
    }
    assert_eq!(ui.guild_npc_action(&assets)?, Some(false));
    ui.open_guild()?;
    let mut intro = frame(&ui, &mut assets, &mut font, "intro")?;
    let events = click(&mut intro, &mut font, "guild:yes")?;
    let cmd = ui
        .guild_input(&mut intro, &events, &mut modal, &assets)?
        .unwrap();
    assert!(matches!(cmd, Command::OpenRegistration));
    ui.guild_result(&assets, &cmd, None, &mut modal)?;
    let mut registration = frame(&ui, &mut assets, &mut font, "registration")?;
    for key in [
        "guild:domain",
        "guild:address",
        "guild:check-address",
        "guild:field:233",
    ] {
        assert!(registration.find(key).is_err());
    }
    assert_eq!(registration.focus, Some(registration.find("guild:name")?));
    registration.find("guild:check-name")?;
    registration.find("guild:create")?;
    let prompt = assets.strings.getStr(6706)?;
    for part in 0..2 {
        let id = registration.find(&format!("guild:prompt:{part}"))?;
        let line = registration.state(id)?.text.as_deref().unwrap();
        assert!(!line.is_empty() && prompt.contains(line) && !line.contains("域名"));
        assert!(font.width(line)? <= 17 * 12);
    }
    registration.text_input("ABCDEFGHIJKLMNO", &mut font)?;
    let events = registration.drain_events();
    ui.guild_input(&mut registration, &events, &mut modal, &assets)?;
    assert_eq!(ui.guild_window.name, "ABCDEFGHIJKLMN");
    let events = click(&mut registration, &mut font, "guild:check-name")?;
    let check = ui
        .guild_input(&mut registration, &events, &mut modal, &assets)?
        .unwrap();
    assert!(matches!(&check, Command::CheckName(value) if value == "ABCDEFGHIJKLMN"));
    ui.guild_result(&assets, &check, None, &mut modal)?;
    notice(&mut modal, assets.strings.getStr(6715)?);
    let mut checked = frame(&ui, &mut assets, &mut font, "name-checked")?;
    assert!(ui.guild_window.name_checked);
    let events = click(&mut checked, &mut font, "guild:create")?;
    let submit = ui
        .guild_input(&mut checked, &events, &mut modal, &assets)?
        .unwrap_or_else(|| panic!("{events:?} {:?}", ui.guild_window));
    assert!(matches!(submit, Command::SubmitRegistration));
    assert!(!ui.guild_window.open);
    ui.guild_result(&assets, &submit, None, &mut modal)?;
    notice(&mut modal, assets.strings.getStr(6714)?);
    let rules = dnf_pvf::guild::GuildRules::load(&assets.pvf)?;
    ui.data.guild = Some(GuildInfo {
        name: "公会".into(),
        experience: rules.levels[0][1] - 1,
        ..Default::default()
    });
    ui.data.guild_grade = Some(2);
    assert_eq!(ui.guild_npc_action(&assets)?, None);
    ui.data.guild.as_mut().unwrap().experience += 1;
    assert_eq!(ui.guild_npc_action(&assets)?, Some(true));
    ui.open_guild()?;
    ui.guild_window.confirm_upgrade();
    frame(&ui, &mut assets, &mut font, "upgrade")?;
    ui.data.guild_grade = Some(3);
    ui.refresh_guild_window();
    assert!(!ui.guild_window.open && ui.guild_inviter() && !ui.guild_manager());
    assert_eq!(ui.guild_npc_action(&assets)?, None);
    ui.data.guild.as_mut().unwrap().level = (rules.levels.len() - 1).try_into()?;
    ui.data.guild.as_mut().unwrap().master = true;
    assert_eq!(ui.guild_npc_action(&assets)?, None);
    ui.open_guild()?;
    ui.guild_window.update_presence("自己", std::iter::empty());
    ui.guild_page(CALL_GUILD_MEMBERS, &page(41, Some(("公会", 8)), 8, 0)?)?;
    let mut roster = frame(&ui, &mut assets, &mut font, "members")?;
    roster.find("guild:progress")?;
    assert!(roster.find("guild:home").is_err());
    assert!(roster.find("guild:ready").is_err());
    ui.guild_window.page = 2;
    ui.guild_window.update_presence(
        "角色0",
        [("角色1", true, false), ("角色2", false, true)].into_iter(),
    );
    ui.data.guild.as_mut().unwrap().level = 0;
    let info = frame(&ui, &mut assets, &mut font, "member-info")?;
    info.find("guild:ready")?;
    info.find("guild:select:0:badge")?;
    for index in 0..=3 {
        info.find(&format!("guild:select:{index}:status"))?;
        assert_eq!(
            info.find(&format!("guild:select:{index}:channel")).is_ok(),
            index == 3
        );
    }
    // 9E0B5A 与 9B77BF 共用同一用户头像，按原装扮重建 Waiting 层，离开街道恢复职业图。
    assets.mount("character-resources.json")?;
    assets.mount("job-resources.json")?;
    let mut visible = dnf_protocol::Character {
        slot: 9,
        name: "角色0".into(),
        job: 0,
        growth: 0,
        level: 60,
        pvp_grade: 0,
        appearance: dnf_protocol::default_appearance(0)?,
    };
    ui.guild_window.visible_characters([&visible].into_iter());
    let plain = frame(&ui, &mut assets, &mut font, "portrait")?;
    plain.find("guild:select:0:face:9-0")?;
    plain.find("guild:select:1:face")?;
    visible.appearance.push(dnf_protocol::Appearance {
        slot: 0, item: 39002, attribute: 0, look: 0, enchant: 0,
    });
    ui.guild_window.visible_characters([&visible].into_iter());
    let dressed = frame(&ui, &mut assets, &mut font, "portrait-hat")?;
    assert!(dressed.document().controls.iter().enumerate().any(|(i, c)| {
        c.name.starts_with("guild:select:0:face:9-")
            && matches!(&dressed.specs[i], Parameters::Animation { path } if path.to_ascii_lowercase().contains("/cap/"))
    }));
    dressed.find("guild:select:0:badge")?;
    ui.guild_window.visible_characters(std::iter::empty());
    let gone = frame(&ui, &mut assets, &mut font, "portrait-away")?;
    gone.find("guild:select:0:face")?;
    assert!(gone.find("guild:select:0:face:9-0").is_err());
    ui.guild_window.page = 1;
    ui.guild_window.update_presence("自己", std::iter::empty());
    let events = click(&mut roster, &mut font, "guild:message-edit")?;
    ui.guild_input(&mut roster, &events, &mut modal, &assets)?;
    let mut editor = frame(&ui, &mut assets, &mut font, "editor")?;
    assert!(editor.find("guild:select:0")?.index() < editor.modal_start);
    let full = "会".repeat(50);
    editor.text_input(&full, &mut font)?;
    editor.text_input("a", &mut font)?;
    let events = editor.drain_events();
    ui.guild_input(&mut editor, &events, &mut modal, &assets)?;
    assert_eq!(ui.guild_window.draft.as_ref(), Some(&full));
    ui.data.guild.as_mut().unwrap().message = "新公告".into();
    ui.refresh_guild_window();
    let mut editor = frame(&ui, &mut assets, &mut font, "draft")?;
    let events = click(&mut editor, &mut font, "guild:message-save")?;
    let cmd = ui
        .guild_input(&mut editor, &events, &mut modal, &assets)?
        .unwrap();
    assert!(matches!(&cmd,Command::Message(s) if s==&full));
    ui.guild_result(&assets, &cmd, None, &mut modal)?;
    notice(&mut modal, assets.strings.getStr(6589)?);
    let mut roster = frame(&ui, &mut assets, &mut font, "notice")?;
    let events = click(&mut roster, &mut font, "guild:message-edit")?;
    ui.guild_input(&mut roster, &events, &mut modal, &assets)?;
    assert_eq!(ui.guild_window.draft.as_deref(), Some("新公告"));
    ui.escape_guild();
    assert!(ui.guild_window.open && ui.guild_window.draft.is_none());
    ui.guild_result(
        &assets,
        &Command::ChangeGrade("角色0".into(), 4),
        None,
        &mut modal,
    )?;
    assert_eq!(ui.guild_window.members[0].grade, 4);
    ui.guild_result(
        &assets,
        &Command::Delegate("角色1".into()),
        None,
        &mut modal,
    )?;
    notice(&mut modal, assets.strings.getStr(6702)?);
    ui.guild_window.page = 3;
    ui.guild_window.update_presence("角色2", std::iter::empty());
    let mut roster = frame(&ui, &mut assets, &mut font, "memo-page")?;
    let events = click(&mut roster, &mut font, "guild:memo-edit")?;
    ui.guild_input(&mut roster, &events, &mut modal, &assets)?;
    let mut memo = frame(&ui, &mut assets, &mut font, "memo")?;
    let events = click(&mut memo, &mut font, "guild:memo-save")?;
    ui.guild_input(&mut memo, &events, &mut modal, &assets)?;
    notice(&mut modal, assets.strings.getStr(42148)?);
    let mut memo = frame(&ui, &mut assets, &mut font, "memo-retry")?;
    memo.text_input("甲乙丙丁戊己庚辛壬癸甲", &mut font)?;
    let events = memo.drain_events();
    ui.guild_input(&mut memo, &events, &mut modal, &assets)?;
    let mut memo = frame(&ui, &mut assets, &mut font, "memo-full")?;
    let events = click(&mut memo, &mut font, "guild:memo-save")?;
    let cmd = ui
        .guild_input(&mut memo, &events, &mut modal, &assets)?
        .unwrap();
    assert!(matches!(&cmd,Command::Memo(s) if s == "甲乙丙丁戊己庚辛壬癸"));
    ui.guild_result(&assets, &cmd, None, &mut modal)?;
    ui.guild_window.update_memo("角色2", "留言");
    assert_eq!(ui.guild_window.members[2].memo, "留言");
    ui.guild_window.update_presence("自己", std::iter::empty());
    ui.data.guild = None;
    ui.guild_result(&assets, &Command::Remove(String::new()), None, &mut modal)?;
    notice(
        &mut modal,
        &assets
            .strings
            .getStr(6700)?
            .replacen("%s", "自己", 1)
            .replace("%s", "公会"),
    );
    assert!(!ui.guild_window.open);
    ui.open_guild()?;
    ui.guild_window.invite = Some(("公会".into(), "会长".into()));
    let mut invite = frame(&ui, &mut assets, &mut font, "invite")?;
    let events = click(&mut invite, &mut font, "guild:no")?;
    let cmd = ui
        .guild_input(&mut invite, &events, &mut modal, &assets)?
        .unwrap();
    assert!(matches!(cmd, Command::Reply(false)));
    assert!(!ui.guild_window.open);
    // 未入会的社区公会页使用普通的 16 号弹窗，这条路径也不应出现网页按钮。
    ui.open_navigation_window("community:guild", &assets)?;
    let empty = frame(&ui, &mut assets, &mut font, "empty-guild")?;
    empty.find("game-window:community:tab:1")?;
    assert!(empty.find("game-window:community:action:0").is_err());
    Ok(())
}

/// 基地按目标阶段复核，公会仓库与个人金库分离。检查扩容、金币、拆堆、流水和过期版本。
#[test]
fn guild_ui_agit() -> Result<()> {
    use crate::game_ui::{InventoryCommand, item_info::ItemAddress};
    use dnf_protocol::{
        guild::storage::{Action, Entry, GUILD_STORAGE, Snapshot, Transfer},
        inventory::Item,
    };
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    assets.equipment()?;
    let mut font = Font::new(assets.font()?)?;
    let mut ui = GameUi::default();
    let mut modal = None;
    ui.data.guild_id = 1;
    ui.data.guild = Some(GuildInfo {
        name: "同盟".into(),
        level: 5,
        agit: true,
        ..Default::default()
    });
    ui.data.guild_agit_stage = Some(1);
    let point = [240, 300];
    for grade in 0..=4 {
        ui.data.guild_grade = Some(grade);
        assert_eq!(ui.can_use_guild_storage(), (1..=3).contains(&grade));
    }
    ui.open_service(&assets, &mut modal, "npc:upgrade-agit", point)?;
    assert!(!ui.service_open());
    ui.open_service(&assets, &mut modal, "npc:donate-power", point)?;
    assert!(!ui.service_open());
    ui.data.guild_grade = Some(1);
    ui.data.guild.as_mut().unwrap().master = true;
    ui.open_service(&assets, &mut modal, "npc:donate-power", point)?;
    notice(&mut modal, assets.strings.getStr(21476)?);
    let cap = assets.guild_rules()?.levels[5][1];
    ui.data.guild.as_mut().unwrap().points = cap;
    ui.open_service(&assets, &mut modal, "npc:donate-power", point)?;
    notice(&mut modal, assets.strings.getStr(44013)?);
    ui.data.guild.as_mut().unwrap().points = 123;
    ui.open_service(&assets, &mut modal, "npc:donate-power", point)?;
    let mut donation = frame(&ui, &mut assets, &mut font, "donation")?;
    let accept = click(&mut donation, &mut font, "service:accept")?;
    ui.data.guild.as_mut().unwrap().points = 1;
    assert!(ui.service_events(&assets, &accept, &mut modal)?.is_none());
    assert!(!ui.service_open());
    ui.open_service(&assets, &mut modal, "npc:donate-power", point)?;
    let mut donation = frame(&ui, &mut assets, &mut font, "donation-new")?;
    let accept = click(&mut donation, &mut font, "service:accept")?;
    assert!(matches!(ui.service_events(&assets, &accept, &mut modal)?, Some(Command::DonatePower(1))));
    ui.data.guild.as_mut().unwrap().points = 0;
    ui.open_service(&assets, &mut modal, "npc:upgrade-agit", point)?;
    let mut win = frame(&ui, &mut assets, &mut font, "agit")?;
    let submit = click(&mut win, &mut font, "service:accept")?;
    assert!(ui.service_events(&assets, &submit, &mut modal)?.is_none());
    notice(&mut modal, assets.strings.getStr(21493)?);
    let [target, gold, points, tickets] = assets.guild_rules()?.agit_upgrade(1).unwrap();
    ui.data.guild.as_mut().unwrap().points = points;
    assert!(ui.service_events(&assets, &submit, &mut modal)?.is_none());
    notice(&mut modal, assets.strings.getStr(21494)?);
    ui.data.inventory.spaces.entry(0).or_default().insert(
        73,
        Item {
            slot: 73,
            id: dnf_pvf::guild::GuildRules::POWER_TICKET,
            additional: tickets,
            ..Default::default()
        },
    );
    assert!(ui.service_events(&assets, &submit, &mut modal)?.is_none());
    notice(&mut modal, assets.strings.getStr(21495)?);
    ui.data.inventory.spaces.entry(0).or_default().insert(
        0,
        Item {
            additional: gold,
            ..Default::default()
        },
    );
    assert!(matches!(ui.service_events(&assets, &submit, &mut modal)?,
        Some(Command::UpgradeAgit(n)) if u32::from(n) == target));
    ui.open_service(&assets, &mut modal, "npc:upgrade-agit", point)?;
    assert!(ui.service_events(&assets, &submit, &mut modal)?.is_none());
    assert!(ui.service_open());
    ui.data.guild_agit_stage = Some(5);
    assert!(ui.refresh_guild_facilities(dnf_protocol::guild::GUILD_AGIT_INFO)?);
    assert!(!ui.service_open());
    ui.open_service(&assets, &mut modal, "npc:upgrade-agit", point)?;
    notice(&mut modal, assets.strings.getStr(21507)?);

    // 成功开仓只展示频道回送的快照。先购买第一行，检查确认框与下方金库命中隔离。
    let mut s = Snapshot {
        guild_id: 1,
        ..Default::default()
    };
    ui.data.receive(GUILD_STORAGE, &s.body()?)?;
    ui.guild_result(&assets, &Command::Storage(Action::Open), None, &mut modal)?;
    let mut storage = frame(&ui, &mut assets, &mut font, "storage-new")?;
    let upgrade = click(&mut storage, &mut font, "storage:upgrade")?;
    assert!(
        ui.guild_storage_events(&assets, &mut storage, &upgrade, &mut modal)?
            .0
    );
    let mut confirm = frame(&ui, &mut assets, &mut font, "storage-upgrade")?;
    assert!(confirm.find("storage:upgrade")?.index() < confirm.modal_start);
    let accept = click(&mut confirm, &mut font, "service:accept")?;
    assert!(matches!(
        ui.service_events(&assets, &accept, &mut modal)?,
        Some(Command::Storage(Action::Upgrade(1)))
    ));
    s.stage = 1;
    s.capacity = assets.guild_rules()?.storage_capacity(1).unwrap();
    s.revision = 1;
    s.gold = 500;
    ui.data.receive(GUILD_STORAGE, &s.body()?)?;
    ui.refresh_guild_facilities(GUILD_STORAGE)?;
    let mut storage = frame(&ui, &mut assets, &mut font, "storage-open")?;
    let money = click(&mut storage, &mut font, "storage:gold-withdraw")?;
    ui.guild_storage_events(&assets, &mut storage, &money, &mut modal)?;
    let mut amount = frame(&ui, &mut assets, &mut font, "storage-gold")?;
    let events = click(&mut amount, &mut font, "stack-number:ok")?;
    assert!(matches!(
        ui.stack_number_events(&assets, &mut amount, &events)?.1,
        Some(InventoryCommand::GuildStorage(Action::Gold {
            deposit: false,
            amount: 500,
            revision: 1
        }))
    ));
    let material = ItemAddress {
        space: 0,
        slot: 74,
        id: 3171,
    };
    ui.data.inventory.spaces.entry(0).or_default().insert(
        74,
        Item {
            slot: 74,
            id: 3171,
            additional: 20,
            ..Default::default()
        },
    );
    assert!(
        ui.guild_storage_move(&assets, material, None, point, None)?
            .is_none()
    );
    assert!(ui.setting_stack_number());
    s.revision = 2;
    s.items.insert(
        0,
        Item {
            slot: 0,
            id: 3171,
            additional: 12,
            ..Default::default()
        },
    );
    s.log = vec![
        Entry {
            timestamp: 1700000000,
            name: "角色甲".into(),
            deposit: true,
            item: 3171,
            amount: 12,
        },
        Entry {
            timestamp: 1699999999,
            name: "角色乙".into(),
            deposit: false,
            item: 0,
            amount: 500,
        },
    ];
    ui.data.receive(GUILD_STORAGE, &s.body()?)?;
    ui.refresh_guild_facilities(GUILD_STORAGE)?;
    assert!(!ui.setting_stack_number());
    assert!(
        ui.guild_storage_move(&assets, material, None, point, Some((1, 1)))?
            .is_none()
    );
    assert!(matches!(
        ui.guild_storage_move(&assets, material, None, point, Some((10, 2)))?,
        Some(Action::Item {
            kind: Transfer::Push,
            amount: 10,
            revision: 2,
            ..
        })
    ));
    let src = ItemAddress {
        space: 2,
        slot: 0,
        id: 3171,
    };
    let dst = ItemAddress {
        space: 2,
        slot: 15,
        id: 0,
    };
    assert!(matches!(
        ui.guild_storage_move(&assets, src, Some(dst), point, Some((4, 2)))?,
        Some(Action::Item {
            kind: Transfer::Move,
            amount: 4,
            ..
        })
    ));
    assert!(matches!(
        ui.guild_storage_move(&assets, src, None, point, Some((1, 2)))?,
        Some(Action::Item {
            kind: Transfer::Pop,
            amount: 1,
            ..
        })
    ));
    assert!(ui.data.inventory.item(2, 0).is_none());
    let mut items = frame(&ui, &mut assets, &mut font, "storage-items")?;
    let history = click(&mut items, &mut font, "storage:history")?;
    let cmd = ui
        .guild_storage_events(&assets, &mut items, &history, &mut modal)?
        .1
        .unwrap();
    assert!(matches!(cmd, Command::Storage(Action::History(0))));
    ui.guild_result(&assets, &cmd, None, &mut modal)?;
    let mut log = frame(&ui, &mut assets, &mut font, "storage-log")?;
    log.find("storage:log:1:0")?;
    let back = click(&mut log, &mut font, "storage:back")?;
    ui.guild_storage_events(&assets, &mut log, &back, &mut modal)?;
    ui.data.guild_storage = None;
    ui.refresh_guild_facilities(GUILD_STORAGE)?;
    assert!(!ui.storage_open());
    Ok(())
}
