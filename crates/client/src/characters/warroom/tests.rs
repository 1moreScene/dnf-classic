//! 单独覆盖频道通知交给 CharacterFlow 后的模块进入和释放。
use super::*;
use crate::{game_ui::GameUi, town::TownScene};
use dnf_protocol::{
    player::PlayerData,
    town::AreaState,
    warroom::{Seat, Spawn},
};

/// 从城镇进入战场的两种输入共用相同的初始角色、房间和街道。
fn town_session(touch: bool) -> Result<(CharacterFlow, Assets, Font, Scene, AreaState)> {
    crate::town::mobile::configure_desktop();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.touch_controls = touch;
    let mut font = Font::new(assets.font()?)?;
    let mut flow = CharacterFlow::new(&mut assets, &mut font, None)?;
    flow.pad.enabled = touch;
    crate::dungeon::benchmark_room::mount_battle_assets(&mut assets)?;
    GameUi::mount(&mut assets)?;
    let entry = AreaState {
        actor_id: 18,
        town: 2,
        area: 6,
        position: [337, 239],
        direction: 5,
    };
    let mut data = PlayerData {
        actor_id: Some(18),
        skill_info: Some(Default::default()),
        ..Default::default()
    };
    for id in [18, 11] {
        let ch = Character {
            slot: id,
            name: format!("角色{id}"),
            job: 0,
            growth: 0,
            level: 20,
            pvp_grade: 0,
            appearance: dnf_protocol::default_appearance(0)?,
        };
        data.details
            .push(crate::dungeon::benchmark_room::swordman_details(
                &assets, id, 20,
            )?);
        if id == 18 {
            flow.state.characters.push(ch.clone());
        }
        flow.party.characters.insert(id, ch);
    }
    flow.state.selected = Some(0);
    flow.game_ui.bind(data);
    flow.town = Some(TownScene::enter(&mut assets, entry.clone())?);
    flow.install_town_player(&mut assets, true)?;
    let mut scene = flow.town.as_ref().unwrap().scene(&mut assets)?;
    scene.elapsed_ms = 1400;
    let empty = Seat {
        state: wire::OPEN,
        actor: u16::MAX,
    };
    let mut seats = [empty; 8];
    seats[1] = Seat {
        state: 1,
        actor: 11,
    };
    let info = WarRoomInfo {
        room: 1,
        map: 45000,
        level_separation: 0,
        dungeon_kind: 0,
        list_index: 1,
        state: wire::WAIT,
        seats,
    };
    flow.channel_frames(
        &mut assets,
        &mut scene,
        vec![Notification::Rooms(vec![info]).frame()?],
    )?;
    Ok((flow, assets, font, scene, entry))
}

/// 在选房窗口断线后，登录页的回车和按钮不能再被旧频道的窗口截获。
#[test]
fn warroom_disconnect_unblocks_login() -> Result<()> {
    let (mut flow, mut assets, mut font, _, _) = town_session(false)?;
    flow.open_war();
    assert!(flow.war.blocked());
    flow.pvp_origin = Some(1);
    flow.pvp_channel = Some(10);
    flow.logout();
    assert!(flow.state.page == Page::Login);
    assert!(flow.pvp_origin.is_none() && flow.pvp_channel.is_none());
    assert!(!flow.war.blocked() && !flow.war.joined() && flow.war.directory.rooms.is_empty());
    let mut scene = flow.rebuild(&mut assets, &mut font)?;
    assert!(!flow.war_events(&assets, &[])?);
    scene.focus(Some(scene.find("account")?))?;
    assert!(flow.key("Enter", &mut scene, &mut font, &mut assets)?);
    assert_eq!(scene.focus, Some(scene.find("password")?));
    Ok(())
}

/// 战场选房、已有模态和在途命令依次释放输入后，排队的公会邀请只能消费一次。
#[test]
fn warroom_defers_social_dialogs() -> Result<()> {
    let (mut flow, _, _, mut scene, _) = town_session(false)?;
    let invite = ("公会".to_string(), "会长".to_string());
    flow.game_ui.data.guild_invitation = Some(invite.clone());
    assert!(flow.social_dialog_available(&scene));
    flow.open_war();
    assert!(!flow.social_dialog_available(&scene));
    assert!(flow.war_key("Escape")?);
    assert!(!flow.war.blocked());
    scene.modal_start = 1;
    assert!(!flow.social_dialog_available(&scene));
    scene.modal_start = 0;
    flow.state.pending = true;
    assert!(!flow.social_dialog_available(&scene));
    flow.state.pending = false;
    assert!(flow.social_dialog_available(&scene));
    assert!(flow.game_ui.show_guild_notice(&mut flow.state.modal)?);
    assert_eq!(flow.game_ui.guild_window.invite, Some(invite));
    assert!(flow.game_ui.data.guild_invitation.is_none());
    assert!(!flow.social_dialog_available(&scene));
    assert!(!flow.game_ui.show_guild_notice(&mut flow.state.modal)?);
    Ok(())
}

/// 不启动网络线程，依次交付服务端的名册、同房通知、个人奖励及退席。
#[test]
fn warroom_town_round_trip() -> Result<()> {
    let (mut flow, mut assets, mut font, mut scene, entry) = town_session(false)?;
    let empty = Seat {
        state: wire::OPEN,
        actor: u16::MAX,
    };
    // 同街道开店时显示编号 1901，撤摊后允许加入。快捷键重绑后必须能关闭窗口 86。
    flow.game_ui.private_store_notice(
        &Frame {
            kind: 0,
            opcode: dnf_protocol::private_store::CREATED,
            body: vec![18, 0, entry.town, entry.area, 0, 0, 0, 0],
        },
        entry.actor_id,
        &assets,
        &mut flow.state.modal,
    )?;
    flow.navigation_command("contents:war", &mut scene, &mut assets)?;
    assert!(!flow.war.blocked());
    let Some(Modal::Notice { message }) = flow.state.modal.take() else {
        anyhow::bail!("store notice missing");
    };
    assert_eq!(message, assets.strings.getStr(1901)?);
    flow.game_ui.private_store_notice(
        &Frame {
            kind: 0,
            opcode: dnf_protocol::private_store::REMOVED,
            body: entry.actor_id.to_le_bytes().to_vec(),
        },
        entry.actor_id,
        &assets,
        &mut flow.state.modal,
    )?;
    flow.navigation_command("contents:war", &mut scene, &mut assets)?;
    assert!(flow.war.blocked());
    flow.game_ui
        .options
        .current
        .keys
        .bind(57, crate::game_ui::options::index("KeyB").unwrap());
    assert!(flow.war_key_state("KeyB"));
    assert!(!flow.war.blocked());
    flow.open_war();
    assert!(flow.war.blocked());
    let messages = [
        Notification::Seats(
            1,
            vec![(
                7,
                Seat {
                    state: 2,
                    actor: 18,
                },
            )],
        ),
        Notification::States(vec![(1, wire::READY)]),
        Notification::States(vec![(1, wire::READY_LOCK)]),
        Notification::States(vec![(1, wire::BATTLE_SPAWN)]),
        Notification::Start,
        Notification::Monsters(
            1,
            vec![Spawn {
                uid: 100,
                kind: 0,
                sequence: 0,
                position: 0,
                level: 30,
                interval: 16,
            }],
        ),
        Notification::Kc(7, 3),
        Notification::Kc(2, 40),
        Notification::Death {
            seat: 2,
            live: 0,
            coin: 0,
            kp: 20,
            attacker: 18,
        },
        Notification::Death {
            seat: 1,
            live: 0,
            coin: 0,
            kp: 20,
            attacker: 18,
        },
    ];
    flow.channel_frames(
        &mut assets,
        &mut scene,
        messages
            .iter()
            .map(Notification::frame)
            .collect::<Result<_>>()?,
    )?;
    assert!(flow.state.page == Page::Dungeon && flow.war.joined());
    assert_eq!(flow.war.since, 1400);
    assert_eq!(flow.dungeon.as_ref().unwrap().war_points().unwrap().0[2], 0);
    assert_eq!(
        flow.dungeon.as_ref().unwrap().war_points().unwrap().1[7],
        23
    );
    let mut scene = flow.dungeon.as_ref().unwrap().scene(
        &mut assets,
        &mut font,
        flow.active.as_ref().unwrap(),
    )?;
    let result = WarRoomResult {
        finish_point: 23,
        sp: 0,
        original: 99,
        avatar: 0,
        premium: 0,
        channel: 0,
        member: 0,
    };
    let frame = Notification::Result(result).frame()?;
    let before = flow.game_ui.data.local_details().unwrap().experience;
    flow.channel_frames(
        &mut assets,
        &mut scene,
        vec![
            Notification::States(vec![(1, wire::RESULT)]).frame()?,
            Notification::Fp(vec![(7, 23), (1, 0)]).frame()?,
        ],
    )?;
    scene.elapsed_ms = 750;
    flow.war_clock(&mut scene);
    assert!(flow.war.blocked());
    flow.channel_frames(&mut assets, &mut scene, vec![frame.clone()])?;
    scene.elapsed_ms += 18200;
    flow.war_clock(&mut scene);
    flow.channel_frames(&mut assets, &mut scene, vec![frame])?;
    assert_eq!(flow.war.elapsed, 18200);
    assert_eq!(flow.war.phase_elapsed, 18950);
    assert_eq!(flow.war.result, Some(result));
    assert_eq!(
        flow.game_ui.data.local_details().unwrap().experience,
        before
    );
    flow.draw_war(&mut scene, &mut assets, &mut font)?;
    flow.channel_frames(
        &mut assets,
        &mut scene,
        vec![Notification::Seats(1, vec![(1, empty), (7, empty)]).frame()?],
    )?;
    assert!(flow.state.page == Page::Town && !flow.war.joined() && !flow.war.blocked());
    assert_eq!(flow.town.as_ref().unwrap().entry, entry);
    assert!(flow.dungeon.is_none());
    assert_eq!(flow.active.as_ref().unwrap().player.runtime.pvp_group, None);
    Ok(())
}

mod eight;
mod mobile_invite;
