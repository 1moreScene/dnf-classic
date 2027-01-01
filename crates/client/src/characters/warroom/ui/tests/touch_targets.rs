//! 在实际宽屏控件树中检查指尖热区、弹窗归属和按下期间收到房间状态变化。
use super::*;
use crate::{touch_pad::pointer, window::TouchPhase};

/// 直接查渲染器登记的命中结果，检查上下边缘没有被相邻行或下层控件抢走。
fn edges(scene: &Scene, name: &str) -> Result<[i32; 4]> {
    let id = scene.find(name)?.index();
    let [x, y, w, h] = scene.activation_rects[&id];
    for row in [y, y + h - 1] {
        let hit = scene.hit_record_at([x + w / 2, row]);
        assert_eq!(hit.map(|h| h.control), Some(id), "{name} y={row}");
    }
    Ok([x, y, w, h])
}

/// 在原图片上方按下，换成下一帧窗口再抬起。禁用和切换弹窗时不允许点击残留。
fn tap_across_frames(
    before: &mut Scene,
    after: &mut Scene,
    font: &mut Font,
    name: &str,
    expected: bool,
) -> Result<()> {
    let [x, y, w, _] = edges(before, name)?;
    assert!(y < before.state(before.find(name)?)?.position[1]);
    let point = Some([x + w / 2, y]);
    let mut finger = None;
    assert!(pointer(
        &mut finger,
        before,
        font,
        1,
        TouchPhase::Started,
        point
    )?);
    assert_eq!(before.pressed, Some((before.find(name)?.index(), 0)));
    after.inherit_window_input(before);
    assert_eq!(
        after.pressed,
        expected.then_some((after.find(name)?.index(), 0))
    );
    assert!(pointer(
        &mut finger,
        after,
        font,
        1,
        TouchPhase::Ended,
        point
    )?);
    let clicks: Vec<_> = after
        .drain_events()
        .into_iter()
        .filter(|event| matches!(event.kind, crate::scene::EventKind::Clicked))
        .map(|event| event.name)
        .collect();
    assert_eq!(
        clicks,
        expected.then_some(name).into_iter().collect::<Vec<_>>()
    );
    Ok(())
}

/// 从选档到锁房，检查列表边界、邀请滚动、固定面板重建和禁用门。
#[test]
fn warroom_touch_targets() -> Result<()> {
    let mut assets = town_assets()?;
    assets.touch_controls = true;
    let mut font = Font::new(assets.font()?)?;
    let mut ui = Windows::default();
    ui.open();
    let rooms: Vec<_> = (1..=7).map(entry).collect();
    let mut actors = BTreeMap::new();
    for id in 1..=11 {
        actors.insert(
            id,
            Character {
                slot: 0,
                name: format!("战场{id}"),
                job: 0,
                growth: 0,
                level: 20,
                pvp_grade: 0,
                appearance: dnf_protocol::default_appearance(0)?,
            },
        );
    }
    let free = BTreeSet::new();
    let mut view = View {
        rooms: &rooms,
        characters: &actors,
        busy: &free,
        local: 1,
        level: 20,
        gold: 2500,
        current: None,
        minimum: Some(2),
        result: None,
        kc: [0; 8],
        kp: [0; 8],
        elapsed_ms: 0,
        phase_ms: 0,
        progress: Some((1, 10)),
        kills: None,
        fp: &[],
    };
    let level = frame(&mut ui, &mut assets, &mut font, &view, "touch-level")?;
    let [_, top, w, h] = edges(&level, "war:level:close")?;
    assert_eq!([w, h], [36, 36]);
    assert!(top + h <= level.state(level.find("war:level:0")?)?.position[1]);
    assert!(level.state(level.find("war:level:1")?)?.disabled);
    ui.click("level:0", &view);
    let area = frame(&mut ui, &mut assets, &mut font, &view, "touch-area")?;
    assert!(edges(&area, "war:area")?[3] >= 36);
    edges(&area, "war:area:close")?;
    ui.click("area", &view);
    let list = frame(&mut ui, &mut assets, &mut font, &view, "touch-list")?;
    edges(&list, "war:list:close")?;
    for i in 1..=6 {
        assert_eq!(edges(&list, &format!("war:room:{i}"))?[3], 24);
    }
    let [_, top, w, h] = edges(&list, "war:next")?;
    assert_eq!(w, 36);
    assert_eq!(top + h, edges(&list, "war:quick")?[1]);
    assert!(list.state(list.find("war:prev")?)?.disabled);
    ui.click("room:1", &view);
    let detail = frame(&mut ui, &mut assets, &mut font, &view, "touch-detail")?;
    edges(&detail, "war:info:close")?;
    edges(&detail, "war:enter")?;
    assert!(detail.find("war:quick")?.index() < detail.modal_start);
    assert_eq!(ui.click("enter", &view), Some(Action::Enter(1)));

    let mut room = rooms[0].clone();
    room.seats[0] = Seat {
        state: 1,
        actor: view.local,
    };
    view.current = Some(&room);
    let mut wait = frame(&mut ui, &mut assets, &mut font, &view, "touch-wait")?;
    let mut next = frame(&mut ui, &mut assets, &mut font, &view, "touch-redraw")?;
    tap_across_frames(&mut wait, &mut next, &mut font, "war:leave", true)?;
    let mut redraw = frame(
        &mut ui,
        &mut assets,
        &mut font,
        &view,
        "touch-invite-button",
    )?;
    tap_across_frames(&mut next, &mut redraw, &mut font, "war:invite", true)?;
    ui.click("invite", &view);
    let mut invite = frame(&mut ui, &mut assets, &mut font, &view, "touch-invites")?;
    invite.find("war:invite-scroll")?;
    assert!(edges(&invite, "war:close")?[1] >= 298);
    assert!(invite.find("war:leave")?.index() < invite.modal_start);
    tap_across_frames(&mut redraw, &mut invite, &mut font, "war:leave", false)?;
    ui.click("close", &view);
    let mut before_lock = frame(&mut ui, &mut assets, &mut font, &view, "touch-before-lock")?;
    let mut before_full = frame(&mut ui, &mut assets, &mut font, &view, "touch-before-full")?;
    let mut locked = room.clone();
    locked.state = wire::READY_LOCK;
    view.current = Some(&locked);
    let mut lock = frame(&mut ui, &mut assets, &mut font, &view, "touch-lock")?;
    tap_across_frames(&mut before_lock, &mut lock, &mut font, "war:leave", false)?;
    let mut full = room.clone();
    for (i, seat) in full.seats.iter_mut().enumerate() {
        *seat = Seat {
            state: 1 + (i % 2) as u8,
            actor: i as u16 + 1,
        };
    }
    view.current = Some(&full);
    let mut filled = frame(&mut ui, &mut assets, &mut font, &view, "touch-full")?;
    tap_across_frames(
        &mut before_full,
        &mut filled,
        &mut font,
        "war:invite",
        false,
    )?;
    // 满房不禁用回城。按钮同名同图，但用途（STR 词条）改变也不能把按压转给新按钮。
    let mut changed = frame(&mut ui, &mut assets, &mut font, &view, "touch-new-caption")?;
    let leave = changed.find("war:leave")?;
    let Parameters::TextButton { string_id, .. } = &mut changed.specs[leave.index()] else {
        anyhow::bail!("缺少回城文字按钮");
    };
    *string_id = 21293;
    tap_across_frames(&mut filled, &mut changed, &mut font, "war:leave", false)?;
    Ok(())
}

/// 从实际通知 7 进入公共问答窗，带上底层按钮以区分模态起点。
fn invitation_frame(assets: &mut Assets, font: &mut Font, source: u16, war: bool) -> Result<Scene> {
    use dnf_protocol::{Frame, party};
    let mut scene = Scene::from_document(
        "town",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        assets,
    )?;
    scene.enable_wide_preview();
    button(
        &mut scene,
        assets,
        "under",
        layout::COMMON,
        [34, 35, 36, 37],
        [320, 240],
    )?;
    let mut party = PartyUi::default();
    party.characters.insert(
        source,
        Character {
            slot: 0,
            name: format!("角色{source}"),
            job: 0,
            growth: 0,
            level: 20,
            pvp_grade: 0,
            appearance: dnf_protocol::default_appearance(0)?,
        },
    );
    party.sync_war_invites(BTreeMap::from([(
        source,
        assets.strings.getStr(1900)?.to_owned(),
    )]));
    let mut ui = crate::game_ui::GameUi::default();
    let lobby = crate::characters::pvp::Lobby::default();
    let request = Frame {
        kind: 0,
        opcode: party::REQUEST,
        body: party::Invitation {
            source,
            war,
            pvp: false,
            coins: 0,
            fatigue: 0,
            stamina: 0,
        }
        .body(),
    };
    party.receive(
        assets,
        &lobby,
        1,
        &request,
        &mut scene.audio,
        &mut ui,
        &mut None,
        None,
    )?;
    party.build(&mut scene, assets, font, 1, false, false, &lobby, &ui)?;
    scene.render(assets, font, &mut Canvas::desktop()?)?;
    Ok(scene)
}

/// 接受、拒绝与关闭都可触摸；问题换人时不续接。普通组队和桌面仍按原图命中。
#[test]
fn warroom_touch_invitation() -> Result<()> {
    let mut assets = town_assets()?;
    let mut font = Font::new(assets.font()?)?;
    assets.options.game.0[6] = 0;
    assets.options.game.0[8] = 0;
    let buttons = ["party-yes", "party-no", "dialog-close"];
    for (touch, war) in [(false, true), (true, false)] {
        assets.touch_controls = touch;
        let scene = invitation_frame(&mut assets, &mut font, 2, war)?;
        for name in buttons {
            assert!(
                !scene
                    .activation_rects
                    .contains_key(&scene.find(name)?.index())
            );
        }
    }
    assets.touch_controls = true;
    let mut scene = invitation_frame(&mut assets, &mut font, 2, true)?;
    assert!(scene.find("war:under")?.index() < scene.modal_start);
    let [left, top, w, h] = edges(&scene, "party-yes")?;
    let [right, row, _, height] = edges(&scene, "party-no")?;
    let [_, close_y, _, close_h] = edges(&scene, "dialog-close")?;
    assert_eq!([h, height, close_h], [36; 3]);
    assert!(left + w <= right && close_y + close_h <= top.min(row));
    for name in buttons {
        let mut next = invitation_frame(&mut assets, &mut font, 2, true)?;
        tap_across_frames(&mut scene, &mut next, &mut font, name, true)?;
        scene = next;
    }
    let mut changed = invitation_frame(&mut assets, &mut font, 3, true)?;
    tap_across_frames(&mut scene, &mut changed, &mut font, "party-yes", false)?;
    Ok(())
}
