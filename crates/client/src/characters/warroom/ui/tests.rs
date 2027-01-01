//! 使用实际 PVF、中文表和 IMG，在同一桌面宽屏配置下覆盖选择、入座及两段成绩。
mod touch_targets;

use super::*;
use crate::canvas::Canvas;
use dnf_protocol::{
    Character,
    warroom::{Seat, WarRoomResult},
};
use std::{collections::BTreeMap, path::Path};

/// 目录故意让房号、列表索引、客户端席号三者不同，防止回归成按数组下标发包。
fn entry(id: u16) -> WarRoomInfo {
    WarRoomInfo {
        room: id,
        dungeon_kind: 0,
        level_separation: 0,
        list_index: 0,
        state: wire::WAIT,
        map: 0,
        seats: [Seat {
            state: wire::OPEN,
            actor: u16::MAX,
        }; 8],
    }
}

/// 所有阶段都实际构建控件树并绘制。只在指定目录时保留检查帧。
fn frame(
    ui: &mut Windows,
    assets: &mut Assets,
    font: &mut Font,
    view: &View<'_>,
    name: &str,
) -> Result<Scene> {
    let mut scene = Scene::from_document(
        "warroom",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        assets,
    )?;
    scene.enable_wide_preview();
    if view.current.is_some_and(|r| r.state == wire::RESULT) && view.result.is_none() {
        // 模拟底层 HUD 的可点击按钮，避免空文档的模态起点总是 0。
        button(
            &mut scene,
            assets,
            "under",
            layout::COMMON,
            [34, 35, 36, 37],
            [10, 10],
        )?;
    }
    ui.build(&mut scene, assets, font, view)?;
    let mut canvas = Canvas::desktop()?;
    assert_eq!((canvas.width, canvas.height), (854, 480));
    scene.render(assets, font, &mut canvas)?;
    if let Some(folder) = std::env::var_os("DNF_WARROOM_FRAMES") {
        std::fs::create_dir_all(&folder)?;
        canvas.save(&Path::new(&folder).join(format!("{name}.png")))?;
    }
    Ok(scene)
}

/// 复用城镇的实际菜单、快捷键表与通用窗口资源。单独挂载 option 清单不会初始化按键名称。
fn town_assets() -> Result<Assets> {
    crate::town::mobile::configure_desktop();
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    for pack in [
        "character",
        "appearance",
        "job",
        "town",
        "town-player",
        "town-area",
        "ui",
        "party",
    ] {
        assets.mount(&format!("{pack}-resources.json"))?;
    }
    assets.load_chinese_numbered_strings()?;
    crate::game_ui::GameUi::mount(&mut assets)?;
    Ok(assets)
}

/// 重组共用字体的单行控件，确认长中文标题仍有房号和完整人数，且不压在相邻图标上。
fn check_title(
    scene: &Scene,
    font: &mut Font,
    prefix: &str,
    expected: &str,
    [left, right]: [i32; 2],
) -> Result<()> {
    let mut actual = String::new();
    for control in &scene.document().controls {
        if control.name == prefix || control.name.starts_with(&format!("{prefix}-")) {
            let state = scene.state(scene.find(&control.name)?)?;
            let text = state.text.as_deref().context("missing room title")?;
            actual.push_str(text);
            assert!(state.position[0] >= left);
            assert!(state.position[0] + font.width(text)? <= right);
        }
    }
    assert_eq!(actual, expected);
    Ok(())
}

/// 实测难度禁用、二层房间目录、92 与 96 独立到达、帧跳过及 ESC 的操作归属。
#[test]
fn warroom_windows_offscreen() -> Result<()> {
    let mut assets = town_assets()?;
    let mut font = Font::new(assets.font()?)?;
    let mut ui = Windows::default();
    ui.open();
    let mut rooms: Vec<_> = [999, 16, 15, 14, 13, 12, 1]
        .into_iter()
        .map(entry)
        .collect();
    rooms[0].seats[3] = Seat {
        state: 2,
        actor: 80,
    };
    rooms[0].seats[5] = Seat {
        state: wire::CLOSED,
        actor: u16::MAX,
    };
    rooms[1].state = wire::BATTLE_SPAWN;
    let mut actors = BTreeMap::new();
    for (id, name, job) in [(23, "鬼剑士", 0), (80, "魔法师", 3), (120, "格斗家", 1)] {
        actors.insert(
            id,
            Character {
                slot: 0,
                name: name.into(),
                job,
                growth: 0,
                level: 30,
                pvp_grade: 0,
                appearance: dnf_protocol::default_appearance(job)?,
            },
        );
    }
    let free = BTreeSet::new();
    let mut view = View {
        rooms: &rooms,
        characters: &actors,
        busy: &free,
        local: 23,
        level: 19,
        gold: 2499,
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
    let scene = frame(&mut ui, &mut assets, &mut font, &view, "level-disabled")?;
    assert!(scene.state(scene.find("war:level:0")?)?.disabled);
    ui.click("level:0", &view);
    assert!(matches!(ui.page, Page::Difficulty));
    view.level = 30;
    ui.click("level:0", &view);
    assert!(matches!(ui.page, Page::Difficulty));
    view.gold = 2500;
    let mut scene = frame(&mut ui, &mut assets, &mut font, &view, "level")?;
    for i in 0..3 {
        let id = scene.find(&format!("war-level-name-{i}"))?;
        assert!(scene.caption_sprites.contains_key(&(id.index(), 0)));
    }
    mouse(&mut scene, &mut font, "war:level:0")?;
    assert!(!scene.state(scene.find("war:level:0")?)?.disabled);
    assert!(scene.state(scene.find("war:level:1")?)?.disabled);
    ui.click("level:0", &view);
    let mut area = frame(&mut ui, &mut assets, &mut font, &view, "area")?;
    for state in 0..4 {
        assert!(
            area.caption_sprites
                .contains_key(&(area.find("war:area")?.index(), state))
        );
    }
    assert!(matches!(
        area.parameters(area.find("war:area")?)?,
        Parameters::TextButton {
            string_id: 1900,
            ..
        }
    ));
    mouse(&mut area, &mut font, "war:area")?;
    ui.click("area", &view);
    let mut scene = frame(&mut ui, &mut assets, &mut font, &view, "list")?;
    let banner = scene.find("war-list-banner")?;
    let shared = scene.caption_sprites[&(banner.index(), 0)]
        .sprite
        .pixels
        .clone();
    mouse(&mut scene, &mut font, "war:room:1")?;
    assert!(scene.find("war:room:999").is_err());
    assert_eq!(ui.click("quick", &view), Some(Action::Quick));
    ui.click("room:16", &view);
    let busy = frame(&mut ui, &mut assets, &mut font, &view, "busy")?;
    assert!(busy.state(busy.find("war:enter")?)?.disabled);
    assert_eq!(ui.click("enter", &view), None);
    assert_eq!(ui.escape(&view), None);
    ui.click("next", &view);
    let next = frame(&mut ui, &mut assets, &mut font, &view, "list-next")?;
    next.find("war:room:999")?;
    let rules = ui.rules.as_ref().unwrap();
    let title = room_title(&assets, rules, &rooms[0])?;
    for (list, room) in [(&scene, &rooms[6]), (&next, &rooms[0])] {
        let number = list.find(&format!("war-list-id-{}", room.room))?;
        let Parameters::NumberSet(group) = list.parameters(number)? else {
            anyhow::bail!("missing room number");
        };
        assert!(group.zero_pad && group.digits == 3);
        let pixels = Scene::number_sprites(&mut assets, group, i32::from(room.room))?.1;
        let icon = list.find(&format!("war-list-state-{}", room.room))?;
        check_title(
            list,
            &mut font,
            &format!("war-list-title-{}", room.room),
            &format!(
                "{} {}/8",
                room_title(&assets, rules, room)?,
                occupancy(room).0
            ),
            [
                list.state(number)?.position[0] + pixels,
                list.state(icon)?.position[0],
            ],
        )?;
    }
    ui.click("room:999", &view);
    let mut scene = frame(&mut ui, &mut assets, &mut font, &view, "detail")?;
    mouse(&mut scene, &mut font, "war:enter")?;
    assert!(scene.find("war:room:999")?.index() < scene.modal_start);
    assert!(scene.find("war:enter")?.index() >= scene.modal_start);
    assert_eq!(ui.click("enter", &view), Some(Action::Enter(999)));
    let mut room = rooms[0].clone();
    room.seats[6] = Seat {
        state: 0,
        actor: view.local,
    };
    view.current = Some(&room);
    let mut waiting = frame(&mut ui, &mut assets, &mut font, &view, "wait")?;
    for name in ["war-wait-area", "war-wait-badge"] {
        assert!(
            waiting
                .caption_sprites
                .contains_key(&(waiting.find(name)?.index(), 0))
        );
    }
    assert!(waiting.find("war-wait-subtitle").is_err());
    let banner = waiting.find("war-wait-area")?;
    assert!(std::sync::Arc::ptr_eq(
        &shared,
        &waiting.caption_sprites[&(banner.index(), 0)].sprite.pixels
    ));
    // 用不同的地图下限复核缓存键。不能复用固定的四人图，也不能写死当前图的两人提示。
    let badge = waiting.find("war-wait-badge")?;
    let original = &waiting.caption_sprites[&(badge.index(), 0)].sprite.pixels;
    view.minimum = Some(3);
    let other = frame(&mut ui, &mut assets, &mut font, &view, "wait-other-limit")?;
    let badge = other.find("war-wait-badge")?;
    assert_ne!(
        original,
        &other.caption_sprites[&(badge.index(), 0)].sprite.pixels
    );
    view.minimum = Some(2);
    let panel_x = waiting.state(waiting.find("war-wait")?)?.position[0];
    check_title(
        &waiting,
        &mut font,
        "war-wait-title",
        &title,
        [panel_x + 42, panel_x + 232],
    )?;
    // 回城动作从同一编号表取字。三张按钮图和锁房禁用态须保留原命中及边框。
    let leave = waiting.find("war:leave")?;
    let invite = waiting.find("war:invite")?;
    for state in 0..4 {
        assert!(waiting.caption_sprites[&(leave.index(), state)].button_label);
        assert!(
            !waiting
                .caption_sprites
                .contains_key(&(invite.index(), state))
        );
    }
    assert!(
        matches!(waiting.parameters(invite)?, Parameters::Button(b) if b.path == PVP && b.frames == [46,47,48,46])
    );
    assert!(matches!(
        waiting.parameters(leave)?,
        Parameters::TextButton {
            string_id: 21153,
            ..
        }
    ));
    let [x, y, w, h] = waiting
        .hits
        .iter()
        .find(|hit| hit.control == leave.index())
        .context("missing leave button")?
        .rect;
    assert_eq!([w, h], [104, 26]);
    waiting.pointer_move(Some([x + w / 2, y + h / 2]), &mut font)?;
    assert_eq!(waiting.hit().map(|v| v.0), Some(leave.index()));
    let mut canvas = Canvas::desktop()?;
    for pressed in [false, true] {
        if pressed {
            waiting.mouse(true, &mut font)?;
        }
        waiting.render(&mut assets, &mut font, &mut canvas)?;
        if let Some(folder) = std::env::var_os("DNF_WARROOM_FRAMES") {
            let name = if pressed {
                "leave-pressed.png"
            } else {
                "leave-hover.png"
            };
            canvas.save(&Path::new(&folder).join(name))?;
        }
    }
    waiting.mouse(false, &mut font)?;
    assert!(
        waiting
            .drain_events()
            .iter()
            .any(|e| e.name == "war:leave" && matches!(e.kind, crate::scene::EventKind::Clicked))
    );
    let team = waiting.find("war:teams")?;
    assert!(!waiting.state(team)?.visible);
    assert!(!waiting.hits.iter().any(|hit| hit.control == team.index()));
    mouse(&mut waiting, &mut font, "war:invite")?;
    // A7F1D8…A7F26A 的控件分派独立于原始显示位，只验证已收到的回调会发正确组别。
    ui.click("teams", &view);
    assert_eq!(ui.click("team:1", &view), Some(Action::Team(1)));
    let busy = BTreeSet::from([120]);
    view.busy = &busy;
    assert_eq!(ui.click("invite", &view), Some(Action::NoInvite));
    view.busy = &free;
    ui.click("invite", &view);
    let mut scene = frame(&mut ui, &mut assets, &mut font, &view, "invite")?;
    mouse(&mut scene, &mut font, "war:invite-player:120")?;
    assert!(scene.find("war:invite-player:80").is_err());
    assert_eq!(
        ui.click("invite-player:120", &view),
        Some(Action::Invite(120))
    );
    assert_eq!(ui.click("invite-player:120", &view), None);
    assert_eq!(ui.escape(&view), None);
    assert_eq!(ui.escape(&view), Some(Action::Leave));
    let mut absent = actors.clone();
    absent.remove(&120);
    view.characters = &absent;
    assert_eq!(ui.click("invite", &view), Some(Action::NoInvite));
    view.characters = &actors;
    let ready = WarRoomInfo {
        state: wire::READY,
        ..room.clone()
    };
    view.current = Some(&ready);
    view.elapsed_ms = 86;
    view.phase_ms = 86;
    let scene = frame(&mut ui, &mut assets, &mut font, &view, "ready")?;
    for (x, expected) in [(504, 45), (558, 44)] {
        let id = scene.find(&format!("war-wait-clock-{x}"))?;
        assert!(
            matches!(scene.parameters(id)?,Parameters::Image(image) if image.sprite.frame==expected)
        );
    }
    view.elapsed_ms = 0;
    view.phase_ms = 0;
    let locked = WarRoomInfo {
        state: wire::READY_LOCK,
        ..room.clone()
    };
    view.current = Some(&locked);
    assert_eq!(ui.click("leave", &view), None);
    let scene = frame(&mut ui, &mut assets, &mut font, &view, "lock")?;
    assert!(scene.state(scene.find("war:leave")?)?.disabled);
    let fighting = WarRoomInfo {
        state: wire::BATTLE_SPAWN,
        ..room.clone()
    };
    view.current = Some(&fighting);
    view.kc[6] = 12;
    view.kp[6] = 34;
    view.kc[3] = 8;
    view.kills = Some((7, 15, Some(100)));
    let scene = frame(&mut ui, &mut assets, &mut font, &view, "scores")?;
    for name in ["war-kill-banner", "war-progress"] {
        assert!(
            scene
                .caption_sprites
                .contains_key(&(scene.find(name)?.index(), 0))
        );
    }
    let mini_x = scene.state(scene.find("war-score-title")?)?.position[0];
    check_title(
        &scene,
        &mut font,
        "war-score-room",
        &title,
        [mini_x + 12, mini_x + 177],
    )?;
    assert_eq!(scene.state(scene.find("war-score-kc")?)?.value, 12);
    assert_eq!(scene.state(scene.find("war-score-kp")?)?.value, 34);
    scene.find("war-progress-step")?;
    scene.find("war-progress-kills")?;
    assert_eq!(scene.state(scene.find("war-kill-remaining")?)?.value, 8);
    assert_eq!(scene.state(scene.find("war-kill-banner")?)?.alpha, 127);
    // 实测 251 只的第十波共 45 只。检查初始及双位数击杀时整句都保留在正文内。
    view.progress = Some((10, 10));
    for killed in [0, 45] {
        view.kills = Some((killed, 45, None));
        let scene = frame(
            &mut ui,
            &mut assets,
            &mut font,
            &view,
            &format!("progress-{killed}"),
        )?;
        let text = assets
            .strings
            .getStr(1902)?
            .replacen("%d", "10", 1)
            .replacen("%d", &killed.to_string(), 1)
            .replacen("%d", "45", 1);
        let right = scene.right_offset() + 640;
        check_title(
            &scene,
            &mut font,
            "war-progress-kills",
            &text,
            [right - (640 - 446) + 28, right - 1],
        )?;
    }
    view.progress = Some((1, 10));
    ui.toggle_ranking();
    view.kills = Some((7, 15, Some(300)));
    let standing = frame(&mut ui, &mut assets, &mut font, &view, "standing")?;
    assert_eq!(
        standing.state(standing.find("war-kill-banner")?)?.alpha,
        255
    );
    view.elapsed_ms = 120;
    view.kills = Some((7, 15, Some(2600)));
    let folded = frame(&mut ui, &mut assets, &mut font, &view, "folded")?;
    assert!(folded.find("war-kill-banner").is_err());
    view.kills = None;
    assert!(folded.find("war-progress-step").is_err());
    assert_eq!(
        folded.state(folded.find("war-progress")?)?.position[0],
        618 + folded.right_offset()
    );
    view.phase_ms = 500;
    let opening = frame(&mut ui, &mut assets, &mut font, &view, "battle-start")?;
    phases(&opening, &[1, 0, 12, 3])?;
    let truce = WarRoomInfo {
        state: wire::BATTLE_PAUSE,
        ..room.clone()
    };
    view.current = Some(&truce);
    let first = frame(&mut ui, &mut assets, &mut font, &view, "first-end")?;
    phases(&first, &[1, 0, 13, 14, 3])?;
    view.phase_ms = 2600;
    let pause = frame(&mut ui, &mut assets, &mut font, &view, "pause")?;
    phases(&pause, &[1, 0, 15])?;
    view.progress = Some((2, 10));
    let later = frame(&mut ui, &mut assets, &mut font, &view, "later-pause")?;
    phases(&later, &[])?;
    view.current = Some(&fighting);
    view.progress = Some((10, 10));
    view.phase_ms = 500;
    let last = frame(&mut ui, &mut assets, &mut font, &view, "last-start")?;
    phases(&last, &[1, 0, 12, 16, 2, 3])?;
    let finished = WarRoomInfo {
        state: wire::RESULT,
        ..room
    };
    view.current = Some(&finished);
    let mut pending = frame(&mut ui, &mut assets, &mut font, &view, "pending-result")?;
    phases(&pending, &[1, 0, 17])?;
    assert!(pending.modal_start > pending.find("war:under")?.index());
    pending.pointer_move(Some([12, 12]), &mut font)?;
    assert!(pending.hit().is_none());
    assert_eq!(ui.escape(&view), None);
    assert_eq!(ui.click("leave", &view), None);
    view.result = Some(WarRoomResult {
        finish_point: 6,
        sp: 567,
        original: 1000,
        avatar: 5,
        premium: 11,
        channel: 20,
        member: 27,
    });
    view.current = Some(&ready);
    assert_eq!(ui.escape(&view), None);
    assert_eq!(ui.click("leave", &view), None);
    view.current = Some(&finished);
    view.elapsed_ms = 3999;
    view.phase_ms = 4500;
    assert!(
        frame(&mut ui, &mut assets, &mut font, &view, "before")?
            .find("war-result-title")
            .is_err()
    );
    view.elapsed_ms = 6400;
    assert!(
        frame(&mut ui, &mut assets, &mut font, &view, "before-fp")?
            .find("war-rank-title")
            .is_err()
    );
    view.fp = &[(3, 300), (6, 100)];
    let scene = frame(&mut ui, &mut assets, &mut font, &view, "rank")?;
    assert_eq!(scene.state(scene.find("war-rank-0-fp")?)?.value, 300);
    assert_eq!(scene.state(scene.find("war-rank-0-kc")?)?.value, 8);
    for (t, sp, original, total) in [
        (11500, 567, 0, 0),
        (12600, 283, 500, 0),
        (13700, 0, 1000, 0),
        (18300, 0, 1000, 1063),
        (19500, 0, 1000, 1063),
    ] {
        view.elapsed_ms = t;
        let scene = frame(
            &mut ui,
            &mut assets,
            &mut font,
            &view,
            &format!("result-{t}"),
        )?;
        for (key, value) in [
            ("war-sp", sp),
            ("war-original", original),
            ("war-total", total),
        ] {
            assert_eq!(scene.state(scene.find(key)?)?.value, value);
        }
        for i in 0..4 {
            let id = scene.find(&format!("war-bonus-label-{i}"))?;
            assert!(scene.caption_sprites.contains_key(&(id.index(), 0)));
        }
        let total = scene.find("war-total-label")?;
        assert!(scene.caption_sprites.contains_key(&(total.index(), 0)));
    }
    view.elapsed_ms = 22760;
    assert!(
        frame(&mut ui, &mut assets, &mut font, &view, "after")?
            .find("war-result-title")
            .is_err()
    );
    ui.close();
    assert!(!ui.visible());
    Ok(())
}

/// 用最终控件顺序检查 TLK 的底图、头像、正文和独立阶段数字。
fn phases(scene: &Scene, expected: &[i32]) -> Result<()> {
    for (idx, frame) in expected.iter().enumerate() {
        let id = scene.find(&format!("war-talk-{idx}"))?;
        assert!(matches!(scene.parameters(id)?, Parameters::Image(i) if i.sprite.frame == *frame));
        assert_eq!(
            scene.caption_sprites.contains_key(&(id.index(), 0)),
            (12..=17).contains(frame)
        );
    }
    assert!(scene.find(&format!("war-talk-{}", expected.len())).is_err());
    Ok(())
}

/// 使用绘制器实际登记的按钮范围，经过按下和释放检查焦点、模态层和事件名称。
fn mouse(scene: &mut Scene, font: &mut Font, name: &str) -> Result<crate::scene::UiEvent> {
    let id = scene.find(name)?.index();
    let [x, y, w, h] = scene
        .hits
        .iter()
        .find(|h| h.control == id && matches!(h.action, crate::scene::Action::Activate))
        .with_context(|| format!("missing hit for {name}"))?
        .rect;
    scene.pointer_move(Some([x + w / 2, y + h / 2]), font)?;
    assert_eq!(scene.hit().map(|v| v.0), Some(id), "{name}");
    scene.mouse(true, font)?;
    scene.mouse(false, font)?;
    scene
        .drain_events()
        .into_iter()
        .find(|e| e.name == name && matches!(e.kind, crate::scene::EventKind::Clicked))
        .with_context(|| format!("missing click for {name}"))
}

/// 以游戏界面创建城镇的内容菜单，验证第二行在宽屏下的实际命中，和快捷键共用同一动作。
#[test]
fn warroom_contents_menu() -> Result<()> {
    use crate::game_ui::{GameUi, navigation::Menu};
    let mut assets = town_assets()?;
    // CNRDBaseInterface 的 HUD 道具快捷栏在绘制时读取已装载的装备目录。
    assets.equipment()?;
    let mut font = Font::new(assets.font()?)?;
    let mut ui = GameUi::default();
    let actor = Character {
        slot: 0,
        name: "鬼剑士".into(),
        job: 0,
        growth: 0,
        level: 30,
        pvp_grade: 0,
        appearance: dnf_protocol::default_appearance(0)?,
    };
    let mut canvas = Canvas::desktop()?;
    assert_eq!((canvas.width, canvas.height), (854, 480));
    let mut render = |ui: &GameUi, assets: &mut Assets, font: &mut Font| -> Result<Scene> {
        let mut scene = Scene::from_document(
            "warroom-menu",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            assets,
        )?;
        scene.enable_wide_preview();
        ui.build(&mut scene, assets, font, &actor, None)?;
        scene.render(assets, font, &mut canvas)?;
        Ok(scene)
    };
    let mut town = render(&ui, &mut assets, &mut font)?;
    let click = mouse(&mut town, &mut font, "hud:navigation:2")?;
    assert!(ui.events(&[click], &town, &assets)?);
    assert_eq!(ui.options.menu, Some(Menu::Contents));
    assert_eq!(Menu::shortcut(57), Some((Menu::Contents, "contents:war")));
    assert!(Menu::Contents.enabled("contents:war", &ui, false));
    assert!(!Menu::Contents.enabled("contents:war", &ui, true));
    let mut scene = render(&ui, &mut assets, &mut font)?;
    if let Some(folder) = std::env::var_os("DNF_WARROOM_FRAMES") {
        std::fs::create_dir_all(&folder)?;
        canvas.save(&Path::new(&folder).join("menu.png"))?;
    }
    mouse(&mut scene, &mut font, "contents:war")?;
    Ok(())
}
