//! 直接投递 USERINFO0 和通知 9，检查称号所用的公开身份及队伍同步。
use super::*;

/// 构造多行公开资料，按实际名称长度跳过空外观和空公会字段，写入 424BF5 的 BLACKLIST。
fn users(rows: &[(u16, u32)]) -> Result<Vec<u8>> {
    let mut body = vec![0];
    body.extend(u16::try_from(rows.len())?.to_le_bytes());
    for &(id, points) in rows {
        let character = Character {
            slot: id,
            name: format!("角色{id}"),
            job: 0,
            growth: 0,
            level: 60,
            pvp_grade: 0,
            appearance: Vec::new(),
        };
        let mut row = CurrentCharacterInfo::body(id, &character, &[], 100, 0)?;
        let at = 3 + 2 + 4 + dnf_protocol::name_bytes(&character.name)?.len() + 6 + 1 + 10 + 4 + 6;
        row[at..at + 4].copy_from_slice(&points.to_le_bytes());
        body.extend_from_slice(&row[3..]);
    }
    Ok(body)
}

/// 队伍 5 模式仅改变状态字节。异队、改席、跨区和解散都不能留下旧角色的动画。
#[test]
fn equipment_title_public_updates() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    let mut party = PartyUi::default();
    let mut ui = crate::game_ui::GameUi::default();
    let mut audio = crate::audio::SceneAudio::default();
    let lobby = pvp::Lobby::default();
    let send = |party: &mut PartyUi,
                assets: &mut Assets,
                ui: &mut crate::game_ui::GameUi,
                audio: &mut crate::audio::SceneAudio,
                opcode,
                body| {
        let frame = Frame {
            kind: 0,
            opcode,
            body,
        };
        assert!(PartyUi::title_notification(&frame));
        party.receive(assets, &lobby, 1, &frame, audio, ui, &mut None, None)
    };
    macro_rules! notify {
        ($op:expr, $body:expr) => {
            send(&mut party, &mut assets, &mut ui, &mut audio, $op, $body)
        };
    }
    let selected = |assets: &Assets, actor| {
        assets
            .title_overrides
            .selected(actor)
            .map(|path| path.rsplit('/').next().unwrap())
    };
    let mut record = Party {
        id: 9,
        title: 0,
        capacity: 4,
        members: [Some(2), None, Some(51), None],
        leader: 0,
    };
    let bonus = |n| vec![1, 0, 9, 0, 5, n];
    notify!(PARTY_INFO, bonus(1))?;
    notify!(PARTY_INFO, record.body(0))?;
    assert_eq!(selected(&assets, 2), None);
    assert!(notify!(PARTY_INFO, bonus(2))?);
    assert_eq!(selected(&assets, 2), Some("powerupparty.ani"));
    assert_eq!(selected(&assets, 51), Some("powerupparty.ani"));
    assert!(notify!(
        dnf_protocol::USERINFO,
        users(&[(1, 100), (2, 200), (51, 99), (3, 300)])?
    )?);
    assert_eq!(selected(&assets, 1), Some("gradeb.ani"));
    assert_eq!(selected(&assets, 2), Some("gradec.ani"));
    assert_eq!(selected(&assets, 3), Some("graded.ani"));
    assert_eq!(selected(&assets, 51), Some("powerupparty.ani"));
    let mut malformed = users(&[(2, 0), (3, 0)])?;
    malformed.pop();
    assert!(notify!(dnf_protocol::USERINFO, malformed).is_err());
    assert_eq!(selected(&assets, 2), Some("gradec.ani"));
    assert!(notify!(dnf_protocol::USERINFO, users(&[(2, 0)])?)?);
    assert_eq!(selected(&assets, 2), Some("powerupparty.ani"));
    assert!(notify!(PARTY_INFO, bonus(0))?);
    assert_eq!(selected(&assets, 2), None);
    assert!(notify!(PARTY_INFO, bonus(1))?);
    record.members[2] = Some(12);
    assert!(notify!(PARTY_INFO, record.body(2))?);
    assert_eq!(selected(&assets, 51), None);
    assert_eq!(selected(&assets, 12), Some("powerupparty.ani"));
    party.change_title_area(&mut assets, 1, ui.personal.profile.clone());
    assert_eq!(selected(&assets, 1), Some("gradeb.ani"));
    assert_eq!(selected(&assets, 2), None);
    assert_eq!(selected(&assets, 3), None);
    notify!(dnf_protocol::USERINFO, users(&[(2, 0), (3, 300)])?)?;
    assert_eq!(selected(&assets, 2), Some("powerupparty.ani"));
    assert!(notify!(PARTY_INFO, record.body(3))?);
    assert_eq!(selected(&assets, 2), None);
    notify!(town::CITRIS_NOTIFICATION_6, 3u16.to_le_bytes().to_vec())?;
    assert_eq!(selected(&assets, 3), None);
    record.members[0] = Some(1);
    notify!(PARTY_INFO, record.body(0))?;
    notify!(PARTY_INFO, bonus(1))?;
    party.change_title_area(&mut assets, 1, ui.personal.profile.clone());
    assert_eq!(selected(&assets, 1), Some("gradeb.ani"));
    assert_eq!(selected(&assets, 12), Some("powerupparty.ani"));
    // equipment/creature/faras.equ 的 [creature species] 为 1。只有公开宠物号改变。
    let mut pet = users(&[(12, 0)])?;
    let item = 3 + 2 + 4 + dnf_protocol::name_bytes("角色12")?.len() + 6 + 1 + 6;
    pet[item..item + 4].copy_from_slice(&63000u32.to_le_bytes());
    notify!(dnf_protocol::USERINFO, pet.clone())?;
    assert!(crate::appearance::title::has_town_pet(&mut assets, 12)?);
    assert_eq!(assets.title_overrides.visible_pet(12), 0);
    // 装备号和空宠物名各占四字节。仅切换存活位也要刷新出战对象。
    pet[item + 8] = 1;
    notify!(dnf_protocol::USERINFO, pet)?;
    assert_eq!(assets.title_overrides.visible_pet(12), 63000);
    party.change_title_area(&mut assets, 1, ui.personal.profile.clone());
    assert!(crate::appearance::title::has_town_pet(&mut assets, 12)?);
    assert_eq!(assets.title_overrides.visible_pet(12), 63000);
    notify!(dnf_protocol::USERINFO, users(&[(12, 0)])?)?;
    assert!(!crate::appearance::title::has_town_pet(&mut assets, 12)?);
    assert_eq!(assets.title_overrides.visible_pet(12), 0);
    Ok(())
}

/// 共用同一条街道、已入场的角色与桌面宽屏画布。
#[cfg(not(mobile_platform))]
fn title_street() -> Result<(Assets, Canvas, Font, crate::town::TownScene, Character)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for pack in [
        "character",
        "appearance",
        "job",
        "town",
        "town-player",
        "town-object",
        "town-area",
        "option",
        "ui",
    ] {
        assets.mount(&format!("{pack}-resources.json"))?;
    }
    crate::town::mobile::configure_desktop();
    let canvas = Canvas::desktop()?;
    assert_eq!((canvas.width, canvas.height), (854, 480));
    let font = Font::new(assets.font()?)?;
    let entry = town::AreaState {
        actor_id: 1,
        town: 1,
        area: 0,
        position: [785, 158],
        direction: 5,
    };
    let world = crate::town::TownScene::enter(&mut assets, entry)?;
    let local = Character {
        slot: 0,
        name: "剑士".into(),
        job: 0,
        growth: 0,
        level: 60,
        pvp_grade: 0,
        appearance: dnf_protocol::default_appearance(0)?,
    };
    Ok((assets, canvas, font, world, local))
}

/// 摊位仅在同街道隐藏店主的姓名与称号，装备气球和聊天气泡仍绘制并保持原有留高。
#[cfg(not(mobile_platform))]
#[test]
fn equipment_title_disjoint_store() -> Result<()> {
    use dnf_protocol::disjoint::{DISJOINT_STORE_CLOSED, DISJOINT_STORE_INFO, StoreInfo};

    let (mut assets, mut canvas, mut font, mut world, mut local) = title_street()?;
    assets.load_chinese_numbered_strings()?;
    assets.mount("disjoint-shop-resources.json")?;
    assets.show_rank = false;
    local.appearance.push(dnf_protocol::Appearance {
        slot: 10,
        item: 26029,
        attribute: 0,
        look: 0,
        enchant: 0,
    });
    world.prepare_player(&mut assets, &local)?;
    world.balloon.show("你好");
    let mut ui = crate::game_ui::GameUi::default();
    let mut info = StoreInfo {
        owner: world.entry.actor_id,
        title: assets.strings.getStr(44049)?.into(),
        town: world.entry.town,
        area: world.entry.area,
        position: world.entry.position,
    };
    let mut chat_y = None;
    let mut previous = None;
    for (area, visible) in [(Some(1), true), (Some(0), false), (None, true)] {
        if let Some(area) = area {
            info.area = area;
            assert!(ui.store_notice(DISJOINT_STORE_INFO, &info.body()?)?);
        } else {
            assert!(ui.store_notice(DISJOINT_STORE_CLOSED, &info.owner.to_le_bytes())?);
        }
        let mut scene =
            world.scene_with_inventory(&mut assets, &mut font, &local, None, |actor| {
                ui.disjoint.open_in(actor, &world.entry)
            })?;
        ui.draw_shops(&mut scene, &mut assets, &mut font, &world)?;
        if let Some(prev) = &previous {
            scene.inherit_animations(prev)?;
        }
        assert_eq!(scene.find("disjoint:machine:1").is_ok(), !visible);
        for name in [
            "town-player-title-26029",
            "town-player-level",
            "town-player-name",
        ] {
            assert_eq!(scene.states[scene.find(name)?.index()].visible, visible);
        }
        for name in ["town-player-title-balloon-0", "balloon:1:text:0"] {
            assert!(scene.states[scene.find(name)?.index()].visible);
        }
        let y = scene.states[scene.find("balloon:1:text:0")?.index()].position[1];
        assert_eq!(*chat_y.get_or_insert(y), y);
        scene.render_frame(&mut assets, &mut font, &mut canvas)?;
        scene.advance(137);
        previous = Some(scene);
    }
    Ok(())
}

/// 实际城镇场景先入场再换装。本人接收详情，队友接收公开外观，两者共用通知 9。
#[cfg(not(mobile_platform))]
#[test]
fn equipment_title_town_presence() -> Result<()> {
    use dnf_protocol::player::{CharacterDetails, CharacterStats, EquippedItem};

    let (mut assets, mut canvas, mut font, mut world, mut local) = title_street()?;
    assets.load_chinese_numbered_strings()?;
    let mut party = PartyUi::default();
    let mut ui = crate::game_ui::GameUi::default();
    let mut audio = crate::audio::SceneAudio::default();
    let lobby = pvp::Lobby::default();
    let other = town::AreaState {
        actor_id: 2,
        position: [645, 158],
        ..world.entry.clone()
    };
    let mut details = CharacterDetails {
        actor_id: 1,
        experience: 0,
        stats: CharacterStats::new(vec![0; 83])?,
        equipment: vec![EquippedItem {
            slot: 10,
            id: 26070,
            additional: 0,
            attribute: 0,
            durability: 0,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: Vec::new(),
        }],
        skills: vec![],
        creature_level: 0,
        extensions: [0; 3],
    };
    assert!(apply_equipment(
        &mut local,
        &CharacterDetails::parse(&details.body()?)?[0]
    )?);
    world.prepare_player(&mut assets, &local)?;
    let mut remote = Character {
        slot: 2,
        name: "队友".into(),
        ..local.clone()
    };
    remote
        .appearance
        .iter_mut()
        .find(|a| a.slot == 10)
        .unwrap()
        .item = 26029;
    let identity = |who: &Character| CurrentCharacterInfo::body(2, who, &who.appearance, 100, 0);
    macro_rules! receive {
        ($op:expr, $body:expr) => {{
            let frame = Frame {
                kind: 0,
                opcode: $op,
                body: $body,
            };
            let changed = party.receive(
                &mut assets,
                &lobby,
                1,
                &frame,
                &mut audio,
                &mut ui,
                &mut None,
                Some(PartyTarget::Town(&mut world, 0)),
            )?;
            world.party = party.own;
            world.receive(&mut assets, &frame, 0)? || changed
        }};
    }
    let _ = receive!(dnf_protocol::USERINFO, identity(&remote)?);
    assert!(receive!(town::USER_AREA, other.body()));
    world.players.get_mut(&2).unwrap().balloon.show("你好");
    assets.show_rank = false;
    let mut initial = world.scene_with_character(&mut assets, &mut font, &local)?;
    let title = initial.find("town-player-2-title-26029")?.index();
    let balloon = initial.find("town-player-2-title-balloon-0")?.index();
    let body = initial
        .town_bodies
        .iter()
        .find(|body| body.actor == 2)
        .unwrap();
    assert!(balloon < body.first && title >= body.end);
    assert!(initial.states[title].visible && initial.states[balloon].visible);
    let chat_y = |s: &Scene| -> Result<i32> {
        Ok(s.states[s.find("balloon:2:text:0")?.index()].position[1])
    };
    let with_title = chat_y(&initial)?;
    assert!(initial.find("town-player-title-26070").is_ok());
    initial.render_frame(&mut assets, &mut font, &mut canvas)?;
    let visible = canvas.pixels.clone();
    initial.set_visible(initial.id(title)?, false)?;
    initial.render_frame(&mut assets, &mut font, &mut canvas)?;
    assert!(visible != canvas.pixels);

    let group = Party {
        id: 9,
        title: 0,
        capacity: 4,
        members: [Some(1), None, Some(2), None],
        leader: 0,
    };
    let _ = receive!(PARTY_INFO, group.body(0));
    assert!(receive!(PARTY_INFO, vec![1, 0, 9, 0, 5, 1]));
    let mut bonus = world.scene_with_character(&mut assets, &mut font, &local)?;
    for key in ["town-player-title-0", "town-player-2-title-0"] {
        let i = bonus.find(key)?.index();
        assert!(
            matches!(&bonus.specs[i], P::Animation { path } if path.ends_with("powerupparty.ani"))
        );
    }
    assert_eq!(chat_y(&bonus)?, with_title);
    assert!(bonus.find("town-player-2-title-balloon-0").is_ok());
    bonus.render_frame(&mut assets, &mut font, &mut canvas)?;
    assert!(receive!(PARTY_INFO, vec![1, 0, 9, 0, 5, 0]));
    assets.show_rank = true;
    let mut rank = world.scene_with_character(&mut assets, &mut font, &local)?;
    assert!(!rank.states[rank.find("town-player-2-title-26029")?.index()].visible);
    assert!(rank.states[rank.find("town-player-2-title-balloon-0")?.index()].visible);
    assert_eq!(chat_y(&rank)?, with_title);
    rank.render_frame(&mut assets, &mut font, &mut canvas)?;

    assets.show_rank = false;
    remote.appearance.retain(|row| row.slot != 10);
    assert!(receive!(dnf_protocol::USERINFO, identity(&remote)?));
    details.equipment.clear();
    assert!(apply_equipment(
        &mut local,
        &CharacterDetails::parse(&details.body()?)?[0]
    )?);
    world.prepare_player(&mut assets, &local)?;
    let mut removed = world.scene_with_character(&mut assets, &mut font, &local)?;
    assert_eq!(chat_y(&removed)?, with_title + 16);
    assert!(removed.find("town-player-title-26070").is_err());
    assert!(removed.find("town-player-2-title-26029").is_err());
    assert!(removed.find("town-player-2-title-balloon-0").is_err());
    removed.render_frame(&mut assets, &mut font, &mut canvas)?;
    assert!(receive!(
        town::CITRIS_NOTIFICATION_6,
        2u16.to_le_bytes().to_vec()
    ));
    assert!(!world.players.contains_key(&2));
    Ok(())
}

/// 通知 9 的模式 5 只对本人队伍播放两层动画，队伍列表的图标也要区分本队和其它队。
#[cfg(not(mobile_platform))]
#[test]
fn guild_ui_party_power() -> Result<()> {
    let (mut assets, mut canvas, mut font, mut world, local) = title_street()?;
    assets.load_chinese_numbered_strings()?;
    crate::game_ui::GameUi::mount(&mut assets)?;
    world.prepare_player(&mut assets, &local)?;
    let mut party = PartyUi::default();
    let mut ui = crate::game_ui::GameUi::default();
    let mut audio = crate::audio::SceneAudio::default();
    let lobby = pvp::Lobby::default();
    let folder = std::env::var_os("DNF_GUILD_FRAMES");
    macro_rules! notify {
        ($body:expr) => {{
            let f = Frame { kind: 0, opcode: PARTY_INFO, body: $body };
            party.receive(&mut assets, &lobby, 1, &f, &mut audio, &mut ui, &mut None,
                Some(PartyTarget::Town(&mut world, 0)))?;
            world.party = party.own;
        }};
    }
    macro_rules! save {
        ($scene:expr, $name:expr) => {{
            $scene.render_frame(&mut assets, &mut font, &mut canvas)?;
            if let Some(path) = &folder {
                canvas.save(&std::path::Path::new(path).join(format!("{}.png", $name)))?;
            }
        }};
    }
    let mut p = Party { id: 9, title: 0, capacity: 4, members: [Some(2), None, None, None], leader: 0 };
    notify!(p.body(0));
    notify!(vec![1, 0, 9, 0, 5, 1]);
    let mut other = world.scene_with_character(&mut assets, &mut font, &local)?;
    assert!(other.find("town-player-effect-0").is_err());
    party.list(&mut other, &mut assets, &mut font, 1, false)?;
    other.find("party-power-9")?;
    save!(other, "party-list");
    let mut wartime = world.scene_with_character(&mut assets, &mut font, &local)?;
    party.list(&mut wartime, &mut assets, &mut font, 1, true)?;
    assert!(wartime.find("party-power-9").is_err());
    p.id = 10;
    p.members[0] = Some(1);
    notify!(p.body(0));
    notify!(vec![1, 0, 10, 0, 5, 1]);
    let mut own = world.scene_with_character(&mut assets, &mut font, &local)?;
    party.list(&mut own, &mut assets, &mut font, 1, true)?;
    own.find("party-power-10")?;
    save!(own, "party-own");
    let mut burst = world.scene_with_character(&mut assets, &mut font, &local)?;
    for (i, name) in ["PowerUpPartyEffectDodge.ani", "PowerUpPartyEffectNormal.ani"].iter().enumerate() {
        let id = burst.find(&format!("town-player-effect-{i}"))?;
        assert!(matches!(&burst.specs[id.index()], P::Animation {path} if path.ends_with(*name)));
    }
    save!(burst, "party-start");
    burst.advance(360);
    world.advance_players(&mut burst)?;
    save!(burst, "party-mid");
    burst.advance(500);
    assert!(world.advance_players(&mut burst)?);
    let mut done = world.scene_with_character(&mut assets, &mut font, &local)?;
    assert!(done.find("town-player-effect-0").is_err());
    done.find("town-player-title-0")?;
    save!(done, "party-end");
    // 使用正式头像、层叠与时间推进，确认本机强化时不污染另一个队伍的头像。
    let mut bars = world.scene_with_character(&mut assets, &mut font, &local)?;
    let gauge = [GaugeValue { current: 100, maximum: 100 }; 2];
    PartyUi::player_bar(&mut bars, &mut assets, &mut font, &local, 1, [10, 20], gauge,
                        0, false, true, false)?;
    PartyUi::player_bar(&mut bars, &mut assets, &mut font, &local, 3, [10, 60], gauge,
                        1, false, false, false)?;
    let mark = bars.find("party-bar-0-power")?;
    let glow = bars.find("party-bar-0-power-glow")?;
    assert_eq!(bars.state(mark)?.position, [14, 39]);
    assert!(bars.find("party-bar-1-power").is_err());
    save!(bars, "party-bars");
    assert_eq!(bars.state(glow)?.alpha, 0);
    bars.advance(600);
    save!(bars, "party-glow");
    assert_eq!(bars.state(glow)?.alpha, 255);
    bars.advance(600);
    bars.render_frame(&mut assets, &mut font, &mut canvas)?;
    assert_eq!(bars.state(glow)?.alpha, 0);
    // 426393 通知在战斗中到达时交给战斗对象，清零标志也播放，同样独立结束。
    let details = crate::dungeon::benchmark_room::swordman_details(&assets, 1, 60)?;
    let mut active = crate::active_character::ActiveCharacter::from_assets(
        &mut assets, &local, &details, false, 0,
    )?;
    let frame = Frame { kind: 0, opcode: PARTY_INFO, body: vec![1, 0, 10, 0, 5, 0] };
    party.receive(&mut assets, &lobby, 1, &frame, &mut audio, &mut ui, &mut None,
        Some(PartyTarget::Battle(&mut active.player)))?;
    assert!(!party.has_party_title(1));
    assert_eq!(active.player.effects.following.len(), 2);
    active.player.update(360, &Default::default(), None)?;
    assert_eq!(active.player.effects.following.len(), 2);
    active.player.update(860, &Default::default(), None)?;
    assert!(active.player.effects.following.is_empty());
    Ok(())
}

/// A73A06..A73AC2 只有能邀请的角色点击未入会的其他角色时才追加公会邀请。
#[test]
fn guild_ui_town_inviter() -> Result<()> {
    use dnf_protocol::blacklist::{Entry, Request};
    use std::path::Path;
    let mut party = PartyUi::default();
    let mut ui = crate::game_ui::GameUi::default();
    party.profiles.insert(2, Default::default());
    party.characters.insert(2, Character {
        slot: 2,
        name: "成员".into(),
        job: 0,
        growth: 0,
        level: 60,
        pvp_grade: 0,
        appearance: Vec::new(),
    });
    assert!(!party.can_invite_guild(&ui, 1, 2));
    ui.data.guild = Some(Default::default());
    for grade in 0..=4 {
        ui.data.guild_grade = Some(grade);
        assert_eq!(party.can_invite_guild(&ui, 1, 2), matches!(grade, 1..=3));
    }
    ui.data.guild.as_mut().unwrap().master = true;
    assert!(!party.can_invite_guild(&ui, 1, 3));
    assert!(!party.can_invite_guild(&ui, 2, 2));
    assert!(party.can_invite_guild(&ui, 1, 2));
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    crate::game_ui::GameUi::mount(&mut assets)?;
    assets.mount("party-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let mut scene = Scene::from_document(
        "town",
        dnf_pvf::ui::Document { encoding: "utf-8-bom", controls: vec![] },
        &mut assets,
    )?;
    scene.enable_wide_preview();
    party.menu(&mut scene, &mut assets, &mut font, 1, 2, [320, 200], false, false, &ui)?;
    let button = scene.find("party-guild-invite")?;
    let [x, y] = scene.state(button)?.position;
    // 在真实绘制时登记按钮命中，再移动指针并验证悬停态。
    let mut canvas = crate::canvas::Canvas::desktop()?;
    scene.render(&mut assets, &mut font, &mut canvas)?;
    scene.pointer_move(Some([x + 10, y + 10]), &mut font)?;
    assert_eq!(scene.hit().map(|v| v.0), Some(button.index()));
    scene.render(&mut assets, &mut font, &mut canvas)?;
    if let Some(dest) = std::env::var_os("DNF_GUILD_FRAMES") {
        canvas.save(&Path::new(&dest).join("town-invite.png"))?;
    }
    let entry = Entry { name: "成员".into(), year: 2026, month: 1, day: 1 };
    ui.blacklist_result(&assets, &Request::List, Ok(vec![entry]), &mut None)?;
    assert!(!party.can_invite_guild(&ui, 1, 2));
    ui.blacklist_result(&assets, &Request::List, Ok(vec![]), &mut None)?;
    assert!(party.can_invite_guild(&ui, 1, 2));
    party.profiles.get_mut(&2).unwrap().guild.id = 7;
    assert!(!party.can_invite_guild(&ui, 1, 2));
    Ok(())
}
