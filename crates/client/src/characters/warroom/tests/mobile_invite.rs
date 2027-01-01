//! 选房期间的战场邀请必须在原页面之上接管一次操作，不能替另一名邀请者答复。
use super::*;
use crate::{canvas::Canvas, characters::touch, scene::UiEvent};
use dnf_protocol::{inventory::Item, party};

/// 经频道请求的类型 3 路径接收真实格式的战场邀请。
fn invite(source: u16) -> Frame {
    Frame {
        kind: 0,
        opcode: party::REQUEST,
        body: party::Invitation {
            source,
            pvp: false,
            war: true,
            coins: 0,
            fatigue: 0,
            stamina: 0,
        }
        .body(),
    }
}

/// 重绘完整城镇，使窗口归属、热区和上层提示都来自实际绘制顺序。
fn screen(flow: &mut CharacterFlow, assets: &mut Assets, font: &mut Font) -> Result<Scene> {
    let mut scene = flow.rebuild(assets, font)?;
    scene.render(assets, font, &mut Canvas::desktop()?)?;
    Ok(scene)
}

/// 走主触点和公共点击队列，允许在释放和业务消费之间插入频道更新。
fn tap(
    flow: &mut CharacterFlow,
    scene: &mut Scene,
    font: &mut Font,
    name: &str,
) -> Result<Vec<UiEvent>> {
    let id = scene.find(name)?.index();
    let [x, y, w, h] = scene
        .hits
        .iter()
        .find(|hit| hit.control == id)
        .context("战场操作没有命中区")?
        .rect;
    let mut finger = None;
    for phase in ["start", "end"] {
        touch::replay(
            flow,
            &mut finger,
            scene,
            font,
            &serde_json::json!({
                "id":1, "phase":phase, "x":x+w/2, "y":y+h/2
            }),
        )?;
    }
    let events = scene.drain_events();
    assert!(
        events
            .iter()
            .any(|e| e.name == name && matches!(e.kind, EventKind::Clicked)),
        "{name}"
    );
    Ok(events)
}

/// 同一批次到达的两笔邀请，共用房间状态变更和真实触点回放。
fn check_invitation(selecting: bool) -> Result<()> {
    let (mut flow, mut assets, mut font, mut scene, _) = town_session(true)?;
    assets.mount("ui-resources.json")?;
    assets.mount("party-resources.json")?;
    assets.options.game.0[8] = 0;
    flow.game_ui
        .data
        .inventory
        .spaces
        .entry(0)
        .or_default()
        .insert(
            0,
            Item {
                slot: 0,
                additional: 5000,
                ..Default::default()
            },
        );
    let mut other = flow.party.characters[&11].clone();
    other.slot = 12;
    other.name = "角色12".into();
    flow.party.characters.insert(12, other);
    let mut rooms = flow.war.directory.rooms.clone();
    let mut second = rooms[0].clone();
    second.room = 2;
    second.list_index = 2;
    second.seats[1].actor = 12;
    rooms.push(second);
    flow.channel_frames(
        &mut assets,
        &mut scene,
        vec![Notification::Rooms(rooms).frame()?],
    )?;
    let (requests, sent) = mpsc::channel();
    flow.network = Some(Network {
        ping: None,
        requests,
        responses: mpsc::channel().1,
        worker: std::thread::spawn(|| {}),
    });
    if selecting {
        flow.open_war();
        for (page, reply) in [
            ("war:level:0", "party-no"),
            ("war:area", "dialog-close"),
            ("war:room:1", "Escape"),
        ] {
            flow.channel_frames(&mut assets, &mut scene, vec![invite(11)])?;
            assert_eq!(flow.party.war_inviter(), Some(11));
            scene = screen(&mut flow, &mut assets, &mut font)?;
            assert!(scene.find(page)?.index() < scene.modal_start, "{page}");
            assert!(scene.find("party-yes")?.index() >= scene.modal_start);
            if reply == "Escape" {
                assert!(!flow.key_state("Escape", true));
                assert!(flow.key("Escape", &mut scene, &mut font, &mut assets)?);
            } else {
                let events = tap(&mut flow, &mut scene, &mut font, reply)?;
                flow.events(&mut scene, &mut assets, events)?;
            }
            assert!(flow.party.invitation().is_none() && flow.war.blocked());
            scene = screen(&mut flow, &mut assets, &mut font)?;
            assert!(scene.find("party-yes").is_err());
            let events = tap(&mut flow, &mut scene, &mut font, page)?;
            flow.events(&mut scene, &mut assets, events)?;
        }
    }
    flow.channel_frames(&mut assets, &mut scene, vec![invite(11), invite(12)])?;
    scene = screen(&mut flow, &mut assets, &mut font)?;
    if selecting {
        assert!(scene.find("war:enter")?.index() < scene.modal_start);
    }
    let events = tap(&mut flow, &mut scene, &mut font, "party-yes")?;
    // 首个房间在释放时锁定，下一人接管队首但尚未画出。旧触点与返回键均不可替他答复。
    flow.channel_frames(
        &mut assets,
        &mut scene,
        vec![Notification::States(vec![(1, wire::READY_LOCK)]).frame()?],
    )?;
    flow.events(&mut scene, &mut assets, events)?;
    assert!(flow.key("Escape", &mut scene, &mut font, &mut assets)?);
    assert!(flow.key("Enter", &mut scene, &mut font, &mut assets)?);
    assert_eq!(flow.party.war_inviter(), Some(12));
    assert!(sent.try_recv().is_err());
    scene = screen(&mut flow, &mut assets, &mut font)?;
    let events = tap(&mut flow, &mut scene, &mut font, "party-yes")?;
    flow.events(&mut scene, &mut assets, events)?;
    assert!(matches!(
        sent.try_recv(),
        Ok(Request::Party(party::Command::AcceptWar(12)))
    ));
    assert!(sent.try_recv().is_err());
    Ok(())
}

/// 从窗口 86 到房间详情逐层接邀请，拒绝和关闭恢复原页面，换人后旧答复不能发包。
#[test]
fn warroom_touch_selection_invitation() -> Result<()> {
    check_invitation(true)
}

/// 普通城镇与选房界面共用来源核对，旧触点或按键不得越过重绘答复下一人。
#[test]
fn warroom_touch_town_invitation() -> Result<()> {
    check_invitation(false)
}
