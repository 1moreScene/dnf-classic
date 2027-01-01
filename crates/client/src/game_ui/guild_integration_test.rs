//! 公会与通用玩家姓名、聊天输入、社区和模态窗口的交叉验证。
use super::{GameUi, WindowKind};
use crate::{
    appearance::{PlayerLabel, draw_player_name},
    assets::Assets,
    canvas::Canvas,
    font::Font,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::Result;
use dnf_protocol::{
    Character, Frame,
    blacklist::{Entry, Request},
    chat::{Channel, ChatCommand, SOCIAL_CHAT},
    guild::{GUILD_INVITATION_RESULT, PublicGuild},
    player::PublicProfile,
};
use std::path::Path;

/// 与游戏内窗口相同的居中界面及宽屏绘制区。
fn empty(assets: &mut Assets) -> Result<Scene> {
    let mut scene = Scene::from_document(
        "town",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        assets,
    )?;
    scene.enable_wide_preview();
    Ok(scene)
}

/// 重绘一次，检测移动后的公会名和弹窗有无残留。
fn paint(scene: &mut Scene, assets: &mut Assets, font: &mut Font, name: &str) -> Result<()> {
    let mut canvas = Canvas::desktop()?;
    assert_eq!((canvas.width, canvas.height), (854, 480));
    let mut previous = None;
    for _ in 0..2 {
        canvas.begin_frame();
        canvas.clear(0x455469);
        scene.render(assets, font, &mut canvas)?;
        canvas.finish_frame();
        if let Some(pixels) = previous {
            assert!(canvas.pixels == pixels, "{name}");
        }
        previous = Some(canvas.pixels.clone());
    }
    if let Some(folder) = std::env::var_os("DNF_GUILD_FRAMES") {
        canvas.save(&Path::new(&folder).join(format!("{name}.png")))?;
    }
    Ok(())
}

/// 原 IMG 有六帧。两次全榜之间，进出区域、角色改会与离开频道分别检验名次归属。
#[test]
fn guild_ui_insignia() -> Result<()> {
    use dnf_protocol::guild::insignia::GuildRanks;
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let who = Character {
        slot: 7, name: "角色甲".into(), job: 0, growth: 0, level: 60, pvp_grade: 0, appearance: vec![],
    };
    let profile = |id| PublicProfile {
        guild: PublicGuild { id, level: 0, name: "冒险家".into(), power: 1 },
        ..Default::default()
    };
    // 同时覆盖同档上下界与不同公会号。排名可先于角色身份到达。
    let bounds: [(u8, i32); 11] = [(1, 0), (2, 1), (5, 1), (6, 2), (10, 2), (11, 3),
                  (20, 3), (21, 4), (50, 4), (51, 5), (100, 5)];
    let body = GuildRanks(bounds.map(|(place, _)| (u32::from(place) + 40, place)).into()).body()?;
    let ranks = GuildRanks::parse(&body)?.0;
    assert!(assets.title_overrides.replace_guild_ranks(ranks.clone()));
    assert!(!assets.title_overrides.replace_guild_ranks(ranks));
    assets.show_rank = true;
    let mut scene = empty(&mut assets)?;
    for (i, (place, frame)) in bounds.into_iter().enumerate() {
        let id = u32::from(place) + 40;
        let actor = i as u16 + 1;
        assets.title_overrides.set_profile(actor, profile(id));
        let key = format!("hero-{place}");
        let x = 145 + 175 * (i % 3) as i32;
        let y = 104 + 96 * (i / 3) as i32;
        draw_player_name(&mut scene, &mut assets, &mut font, &key, [x, y],
                         actor, &who, PlayerLabel::Level(60), false)?;
        let badge = scene.find(&format!("{key}-guild-rank"))?;
        let label = scene.find(&format!("{key}-guild"))?;
        let dnf_pvf::ui::Parameters::Image(image) = &scene.specs[badge.index()] else {
            anyhow::bail!("missing rank image")
        };
        assert_eq!(image.sprite.frame, frame);
        let advance = [11, 10, 8, 8, 8, 8][frame as usize] + 3;
        let left = x - (font.width("[冒险家]")? + advance) / 2;
        assert_eq!(scene.state(badge)?.position, [left, y - 42]);
        assert_eq!(scene.state(label)?.position, [left + advance, y - 41]);
    }
    paint(&mut scene, &mut assets, &mut font, "guild-ranks")?;
    assets.title_overrides.clear_area();
    assert!(assets.title_overrides.guild(1).is_none());
    assert_eq!(assets.title_overrides.guild_rank_frame(41), Some(0));
    let mut changes = empty(&mut assets)?;
    for (i, (key, id, rank, apc)) in [
        ("reenter", 41, true, false), ("transfer", 7, true, false),
        ("hidden", 41, false, false), ("apc", 41, true, true),
        ("air", 41, true, false), ("reset", 41, true, false),
    ].into_iter().enumerate() {
        if key == "reset" {
            assert!(assets.title_overrides.replace_guild_ranks(Default::default()));
        }
        assets.show_rank = rank;
        assets.title_overrides.on_air = key == "air";
        assets.title_overrides.set_profile(1, profile(id));
        let label = if apc { PlayerLabel::Apc(60) } else { PlayerLabel::Level(60) };
        draw_player_name(&mut changes, &mut assets, &mut font, key, [320, 84 + 70 * i as i32],
                         1, &who, label, false)?;
        assert_eq!(changes.find(&format!("{key}-guild-rank")).is_ok(), key == "reenter");
        assert_eq!(changes.find(&format!("{key}-guild")).is_ok(), rank && !apc && key != "air");
    }
    paint(&mut changes, &mut assets, &mut font, "guild-ranks-refresh")?;
    assets.title_overrides.replace_guild_ranks([(41, 1)].into());
    assets.title_overrides.clear();
    assert!(assets.title_overrides.guild_rank_frame(41).is_none());
    Ok(())
}

/// 登录、更新和移除共用公开资料，APC 与等级显示模式不借用玩家的公会。
#[test]
fn guild_profile_and_community() -> Result<()> {
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let actor = Character {
        slot: 7,
        name: "角色甲".into(),
        job: 0,
        growth: 0,
        level: 60,
        pvp_grade: 0,
        appearance: vec![],
    };
    let guild = PublicGuild {
        id: 4,
        level: 2,
        name: "冒险家".into(),
        power: 0,
    };
    assert!(assets.title_overrides.set_profile(
        7,
        PublicProfile {
            guild: guild.clone(),
            ..Default::default()
        }
    ));
    for (mode, power) in [
        ("rank", 0), ("alliance-1", 1), ("alliance-2", 2),
        ("alliance-3", 3), ("alliance-4", 4), ("level", 4), ("apc", 4), ("left", 0),
    ] {
        assets.show_rank = mode != "level";
        if mode == "left" {
            assert!(assets.title_overrides.set_profile(7, Default::default()));
        } else if mode.starts_with("alliance-") {
            assert!(assets.title_overrides.set_profile(7, PublicProfile {
                guild: PublicGuild { power, ..guild.clone() },
                ..Default::default()
            }));
        }
        let label = if mode == "apc" {
            PlayerLabel::Apc(60)
        } else {
            PlayerLabel::Level(60)
        };
        let mut scene = empty(&mut assets)?;
        draw_player_name(
            &mut scene,
            &mut assets,
            &mut font,
            "hero",
            [320, 200],
            7,
            &actor,
            label,
            false,
        )?;
        if mode == "rank" || mode.starts_with("alliance-") {
            assert_eq!(
                scene.state(scene.find("hero-guild")?)?.position,
                [320 - font.width("[冒险家]")? / 2, 159]
            );
            let color = |name: &str| -> Result<u32> {
                let dnf_pvf::ui::Parameters::Text(style) = &scene.specs[scene.find(name)?.index()] else {
                    anyhow::bail!("expected name label")
                };
                Ok(u32::from_le_bytes(style.rgba))
            };
            assert_eq!(color("hero-name")?, 0xffffffff);
            assert_eq!(color("hero-guild")?, match power {
                1 | 3 => 0xff3232ff, 2 | 4 => 0xffedd568, _ => 0xffffffff,
            });
        } else {
            assert!(scene.find("hero-guild").is_err());
        }
        paint(&mut scene, &mut assets, &mut font, mode)?;
    }
    let mut ui = GameUi::default();
    let mut modal = None;
    ui.open_navigation_window("community:block", &assets)?;
    assert_eq!(ui.blacklist.take_request(), Some(Request::List));
    assert_eq!(ui.blacklist.take_request(), None);
    let entry = Entry {
        name: "角色乙".into(),
        year: 2026,
        month: 12,
        day: 31,
    };
    ui.blacklist_result(&assets, &Request::List, Ok(vec![entry]), &mut modal)?;
    ui.blacklist.tick(9999, true);
    ui.blacklist.open();
    assert!(ui.blacklist.take_request().is_none());
    ui.blacklist.tick(10000, true);
    ui.blacklist.open();
    assert_eq!(ui.blacklist.take_request(), Some(Request::List));
    ui.blacklist.pending = false;
    let kind = WindowKind::Popup(16);
    let mut scene = empty(&mut assets)?;
    ui.draw_navigation_window(
        &mut scene,
        &mut assets,
        &mut font,
        ui.manager.window(ui.manager.find(kind).unwrap())?,
    )?;
    paint(&mut scene, &mut assets, &mut font, "blacklist")?;
    for action in ["row:0", "action:1"] {
        let name = format!("game-window:community:{action}");
        let event = UiEvent {
            control: scene.find(&name)?,
            name,
            kind: EventKind::Clicked,
            window_generation: None,
        };
        assert!(ui.navigation_window_event(kind, &event, &assets, 0)?);
        if action == "row:0" {
            scene.pointer_move(Some([220, 135]), &mut font)?;
            ui.friends.place_menu(&scene);
            assert!(ui.friends.modal());
            ui.draw_friends(&mut scene, &mut assets, &mut font)?;
            paint(&mut scene, &mut assets, &mut font, "blacklist-menu")?;
            scene.find("friends:party-unblock")?;
            assert!(scene.find("friends:party-whisper").is_err());
            ui.friends.key("Escape");
        }
    }
    assert!(ui.blacklist.modal());
    ui.blacklist.draw(&mut scene, &mut assets, &mut font)?;
    paint(&mut scene, &mut assets, &mut font, "blacklist-edit")?;
    ui.blacklist.key("Enter");
    assert!(ui.blacklist.modal());
    assert_eq!(ui.blacklist.take_request(), None);
    let mut scene = empty(&mut assets)?;
    ui.blacklist.draw(&mut scene, &mut assets, &mut font)?;
    paint(&mut scene, &mut assets, &mut font, "blacklist-confirm")?;
    ui.blacklist.key("Escape");
    assert!(!ui.blacklist.modal());
    assert_eq!(ui.blacklist.take_request(), None);
    ui.blacklist.begin(true);
    ui.blacklist.key("Enter");
    ui.blacklist.key("Enter");
    assert_eq!(
        ui.blacklist.take_request(),
        Some(Request::Remove("角色乙".into()))
    );
    ui.guild_notice(
        &assets,
        &Frame {
            kind: 0,
            opcode: GUILD_INVITATION_RESULT,
            body: vec![39],
        },
        "",
        true,
    )?;
    assert!(ui.show_guild_notice(&mut modal)?);
    assert!(!ui.show_guild_notice(&mut modal)?);
    Ok(())
}

/// 在无同屏角色的情况下收发公会聊天。离会要取消草稿，黑名单命令不作为聊天正文送出。
#[test]
fn guild_chat_edit() -> Result<()> {
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut ui = GameUi::default();
    let chat = &mut ui.chatting;
    let mut scene = empty(&mut assets)?;
    chat.input_key("Enter", &mut scene, &mut font, 1, false, None, &assets.strings, &Default::default())?;
    chat.build(&mut scene, &mut assets, &mut font)?;
    let id = scene.find("chat:input:edit")?;
    scene.set_text(id, "/G 出发", &mut font)?;
    assert!(
        chat.input_key("Enter", &mut scene, &mut font, 1, false, None, &assets.strings, &Default::default())?
            .is_none()
    );
    assert!(chat.editing());
    chat.set_guild(true);
    let bytes = chat
        .input_key("Enter", &mut scene, &mut font, 1, false, None, &assets.strings, &Default::default())?
        .unwrap();
    let command = ChatCommand::parse(&bytes)?;
    assert_eq!(command.channel, Channel::Guild);
    let frame = Frame {
        kind: 0,
        opcode: SOCIAL_CHAT,
        body: command.guild_body("异地成员")?,
    };
    assert_eq!(
        chat.receive(&frame, &Default::default(), 1, &mut scene.audio).unwrap().text,
        "出发"
    );
    chat.update(&mut font, 0, false, false)?;
    let line = chat.last_line().unwrap();
    assert!(line.contains("异地成员") && line.contains("出发"));
    chat.input_key("Enter", &mut scene, &mut font, 1, false, None, &assets.strings, &Default::default())?;
    let mut scene = empty(&mut assets)?;
    chat.build(&mut scene, &mut assets, &mut font)?;
    paint(&mut scene, &mut assets, &mut font, "guild-chat")?;
    chat.set_guild(false);
    assert!(!chat.editing());
    chat.input_key("Enter", &mut scene, &mut font, 1, false, None, &assets.strings, &Default::default())?;
    let mut scene = empty(&mut assets)?;
    chat.build(&mut scene, &mut assets, &mut font)?;
    scene.set_text(scene.find("chat:input:edit")?, "/ignore 角色乙", &mut font)?;
    assert!(
        chat.input_key("Enter", &mut scene, &mut font, 1, false, None, &assets.strings, &Default::default())?
            .is_none()
    );
    assert_eq!(chat.take_player_command(), Some(super::PlayerCommand::Ignore("角色乙".into())));
    Ok(())
}

/// 572230 在上次请求后三秒或收到名单后十秒开放下次查询。首帧查询不依赖打开窗口。
#[test]
fn guild_blacklist_cooldown() {
    let mut list = super::blacklist::Blacklist::default();
    list.tick(0, false);
    assert_eq!(list.take_request(), None);
    list.tick(10, true);
    assert_eq!(list.take_request(), Some(Request::List));
    list.pending = false;
    list.tick(3009, true);
    list.open();
    assert_eq!(list.take_request(), None);
    list.tick(3010, true);
    list.open();
    assert_eq!(list.take_request(), Some(Request::List));
}
