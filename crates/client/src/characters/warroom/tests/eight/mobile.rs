//! 通过移动平台使用的主触点与摇杆分派，从城镇菜单到成绩栏逐项检查。
use super::*;
use crate::{characters::touch, window::TouchPhase};
use dnf_protocol::{dungeon::USE_COIN, inventory::Item};

/// 选角之前的货币不在十波收包记录中，与八人联机用例的初始余额一致。
pub(super) fn initial_inventory(flow: &mut CharacterFlow) {
    let items = flow.game_ui.data.inventory.spaces.entry(0).or_default();
    for (slot, additional) in [(0, 5000), (1, 1)] {
        items.insert(
            slot,
            Item {
                slot,
                additional,
                ..Default::default()
            },
        );
    }
}

/// 按实际命中矩形取中心，不能被后建的窗口或下层快捷栏截走。
fn rect(scene: &Scene, name: &str) -> Result<[i32; 4]> {
    let id = scene.find(name)?;
    let [x, y, w, h] = scene
        .hits
        .iter()
        .find(|hit| hit.control == id.index())
        .with_context(|| format!("没有可用触区 {name}"))?
        .rect;
    let point = [x + w / 2, y + h / 2];
    let actual = scene.hit_record_at(point).context("触点被模态截断")?;
    assert_eq!(
        scene.document().controls[actual.control].name,
        name,
        "{point:?}"
    );
    let v = scene.screen_view();
    assert!(
        x >= v.left && y >= 0 && x + w <= v.left + v.width && y + h <= 480,
        "{name} {:?}",
        [x, y, w, h]
    );
    Ok([x, y, w, h])
}

/// 从触点开始到抬手或系统取消，沿用正式事件消费，禁止直接调用窗口点击函数。
fn tap(
    flow: &mut CharacterFlow,
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    name: &str,
    cancel: bool,
) -> Result<()> {
    let [x, y, w, h] = rect(scene, name)?;
    let mut mouse = None;
    for phase in ["start", if cancel { "cancel" } else { "end" }] {
        touch::replay(
            flow,
            &mut mouse,
            scene,
            font,
            &serde_json::json!({
                "id":41,"phase":phase,"x":x+w/2,"y":y+h/2
            }),
        )?;
        if phase == "start" && (name == "war:score-toggle" || name.starts_with("revive:")) {
            // 真实触摸会跨过多个重绘帧，不能只验证同一帧按下并抬起的情形。
            let mut next = flow.rebuild(assets, font)?;
            next.inherit_window_input(scene);
            next.elapsed_ms = scene.elapsed_ms;
            flow.sync_touch_layout(&next);
            next.touch_pad = flow.pad.overlay()?;
            next.render(assets, font, &mut Canvas::mobile()?)?;
            *scene = next;
        }
    }
    let events = scene.drain_events();
    let clicks = events
        .iter()
        .filter(|e| e.name == name && matches!(e.kind, EventKind::Clicked))
        .count();
    assert_eq!(clicks, usize::from(!cancel), "{name}");
    flow.events(scene, assets, events)?;
    Ok(())
}

/// 在普通城镇打开内容菜单，按触屏战场行进档，再点关闭返回城镇。
pub(super) fn menu(
    flow: &mut CharacterFlow,
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    canvas: &mut Canvas,
) -> Result<()> {
    for (page, control) in [
        ("town-menu", "hud:menu"),
        ("navigation", "hud:navigation:2"),
        ("contents", "contents:war"),
        ("levels", "war:level:close"),
    ] {
        capture(flow, scene, assets, font, canvas, 7, page)?;
        if page == "levels" {
            assert!(flow.war.blocked() && scene.touch_pad.is_none());
        }
        tap(flow, scene, assets, font, control, false)?;
    }
    assert!(!flow.war.blocked());
    Ok(())
}

/// 完整名单、导航和退房按钮可点，菜单接管期间按返回不会误发退房请求。
pub(super) fn waiting(
    flow: &mut CharacterFlow,
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    canvas: &mut Canvas,
    seat: usize,
) -> Result<()> {
    assert!(scene.touch_pad.is_none());
    rect(scene, "war:leave")?;
    for name in ["hud:touch-settings", "hud:inventory", "hud:menu"] {
        let [x, _, w, _] = rect(scene, name)?;
        assert!(x + w <= scene.state(scene.find("war-wait")?)?.position[0]);
    }
    if seat == 7 {
        tap(flow, scene, assets, font, "war:leave", true)?;
        tap(flow, scene, assets, font, "hud:menu", false)?;
        capture(flow, scene, assets, font, canvas, seat, "waiting-menu")?;
        assert!(flow.game_ui.options.menu.is_some());
        assert!(scene.find("war:leave").is_err());
        flow.key("Escape", scene, font, assets)?;
        assert!(flow.game_ui.options.menu.is_none() && flow.war.joined());
        // 较窄横屏同时保留三枚通知、右侧名单与三枚导航图章。
        crate::town::mobile::configure(16, 10);
        let mut narrow = Canvas::mobile()?;
        capture(flow, scene, assets, font, &mut narrow, seat, "narrow-ready")?;
        let bottom = scene.state(scene.find("hud:status-panel")?)?;
        let header = bottom.position[1] + bottom.size.unwrap()[1];
        let room = scene.state(scene.find("war-wait")?)?.position[0];
        let strip = scene.state(scene.find("hud:background")?)?;
        let tip = scene.state(scene.find("hud:tip:1")?)?;
        let slot = scene.state(scene.find("hud:item-slot:5")?)?;
        assert!(tip.position[0] + tip.size.unwrap()[0] <= room);
        assert!(
            slot.position[0] + slot.size.unwrap()[0] <= strip.position[0] + strip.size.unwrap()[0]
        );
        for name in ["hud:touch-settings", "hud:inventory", "hud:menu"] {
            let [x, y, w, _] = rect(scene, name)?;
            assert!(x + w <= room && y >= header);
        }
        tap(flow, scene, assets, font, "hud:menu", false)?;
        capture(flow, scene, assets, font, &mut narrow, seat, "narrow-menu")?;
        rect(scene, "hud:navigation:0")?;
        assert!(scene.find("war:leave").is_err());
        flow.key("Escape", scene, font, assets)?;
        assert!(flow.game_ui.options.menu.is_none() && flow.war.joined());
        crate::town::mobile::configure_desktop();
    }
    Ok(())
}

/// 取当前配置中的触点，避免按默认手柄坐标给测试发按键。
fn control(flow: &CharacterFlow, name: &str) -> Result<[i32; 2]> {
    let pad = flow.pad.inspect().context("缺少移动手柄")?;
    Ok(serde_json::from_value(pad[name].clone())?)
}

/// 默认只露页签，按住方向时可单独展开，技能不移位。关闭、取消和背包遮挡分别验收。
pub(super) fn battle(
    flow: &mut CharacterFlow,
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    canvas: &mut Canvas,
    seat: usize,
) -> Result<()> {
    let toggle = "war:score-toggle";
    assert!(scene.find("war-score-board").is_err());
    let [_, _, w, h] = rect(scene, toggle)?;
    assert!(w >= 40 && h >= 40);
    let attack = control(flow, "attack")?;
    let jump = control(flow, "jump")?;
    if seat != 7 {
        return Ok(());
    }
    tap(flow, scene, assets, font, toggle, true)?;
    let mut stick = control(flow, "center")?;
    stick[0] += 32;
    assert!(flow.game_touch(scene, font, true, 31, TouchPhase::Started, Some(stick))?);
    tap(flow, scene, assets, font, toggle, false)?;
    capture(flow, scene, assets, font, canvas, seat, "scores")?;
    let panel = rect(scene, toggle)?;
    assert!(scene.touch_clear_of_controls(panel), "{panel:?}");
    assert!(scene.find("war-score-board").is_ok());
    assert!(scene.find("war-progress-7-name").is_ok());
    assert!(panel[1] + panel[3] <= scene.state(scene.find("hud:background")?)?.position[1]);
    assert_eq!(control(flow, "attack")?, attack);
    assert_eq!(control(flow, "jump")?, jump);
    assert!(flow.pad.inspect().unwrap()["index"].is_number());
    assert!(flow.game_touch(scene, font, true, 31, TouchPhase::Ended, Some(stick))?);
    // 人为占满榜单区域，模拟玩家拆散技能环并将按键置于中间，仍可由面板退出。
    let projection = scene.touch_status_controls.len();
    scene
        .touch_status_controls
        .push([panel[0] + panel[2] / 2, panel[1] + panel[3] / 2, 72]);
    flow.sync_touch_layout(scene);
    assert!(flow.pad.overlay()?.is_none());
    scene.touch_status_controls.truncate(projection);
    tap(flow, scene, assets, font, toggle, false)?;
    capture(flow, scene, assets, font, canvas, seat, "folded")?;
    assert!(scene.find("war-score-board").is_err());
    tap(flow, scene, assets, font, "hud:inventory", false)?;
    capture(flow, scene, assets, font, canvas, seat, "inventory")?;
    assert!(flow.game_ui.inventory_visible() && scene.find(toggle).is_err());
    assert!(scene.touch_pad.is_none());
    assert!(!flow.war_key_state("End"));
    flow.key("Escape", scene, font, assets)?;
    assert!(!flow.game_ui.inventory_visible());
    // 另一宽屏比例复用同一份装备、技能和角色状态。
    crate::town::mobile::configure(20, 9);
    let mut wide = Canvas::mobile()?;
    capture(flow, scene, assets, font, &mut wide, seat, "wide")?;
    tap(flow, scene, assets, font, toggle, false)?;
    capture(flow, scene, assets, font, &mut wide, seat, "wide-scores")?;
    assert!(scene.touch_clear_of_controls(rect(scene, toggle)?));
    tap(flow, scene, assets, font, toggle, false)?;
    crate::town::mobile::configure_desktop();
    Ok(())
}

/// 休战保留移动和拾取，去掉技能、跳跃以及战斗临时指令。
pub(super) fn truce(
    flow: &mut CharacterFlow,
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    canvas: &mut Canvas,
    seat: usize,
) -> Result<()> {
    capture(flow, scene, assets, font, canvas, seat, "truce")?;
    let state = flow.pad.inspect().unwrap();
    for key in ["jump", "skill", "buff", "creature"] {
        assert!(state[key].is_null(), "{key}");
    }
    let at = control(flow, "attack")?;
    assert!(flow.game_touch(scene, font, true, 32, TouchPhase::Started, Some(at))?);
    assert!(!flow.pad.take_revival_attack() && !flow.pad.take_request_fight());
    assert!(flow.game_touch(scene, font, true, 32, TouchPhase::Cancelled, Some(at))?);
    assert_eq!(flow.pad.inspect().unwrap()["pressed"][0], false);
    let bindings = &mut flow
        .active
        .as_mut()
        .unwrap()
        .player
        .skill_environment
        .bindings;
    let mut keys = dnf_game::input::BindingInputContext::default();
    flow.pad.sample().bind(&mut keys, bindings);
    assert!(bindings.pressed_keys(&keys).is_empty());
    for phase in [TouchPhase::Started, TouchPhase::Ended] {
        assert!(flow.game_touch(scene, font, true, 32, phase, Some(at))?);
    }
    let bindings = &mut flow
        .active
        .as_mut()
        .unwrap()
        .player
        .skill_environment
        .bindings;
    flow.pad.sample().bind(&mut keys, bindings);
    assert_eq!(
        bindings.pressed_keys(&keys),
        [dnf_game::character::input::LogicalKey::Attack as i32].into()
    );
    flow.pad.sample().bind(&mut keys, bindings);
    assert!(bindings.pressed_keys(&keys).is_empty());
    rect(scene, "war:score-toggle")?;
    if seat == 7 {
        // 在首波结束的两行 TLK 出齐时核对立绘、文字、数字和物品快捷栏的相对位置。
        scene.elapsed_ms += 500;
        capture(flow, scene, assets, font, canvas, seat, "truce-talk")?;
        let bottom = scene.state(scene.find("hud:background")?)?.position[1];
        for i in 0..5 {
            let id = scene.find(&format!("war-talk-{i}"))?;
            let dnf_pvf::ui::Parameters::Image(image) = scene.parameters(id)? else {
                anyhow::bail!("TLK 图层缺失")
            };
            let sprite = assets.sprite(&image.sprite.path, image.sprite.frame)?;
            assert!(scene.state(id)?.position[1] + sprite.canvas[1] <= bottom);
            assert!(id.index() < scene.hud_layout.end);
        }
        scene.elapsed_ms -= 500;
    }
    Ok(())
}

/// 只让真实付款席点按。跨阵营、本人拖出、取消以及全房用尽次数不能产生额外扣币。
pub(super) fn rescue(
    flow: &mut CharacterFlow,
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    canvas: &mut Canvas,
    seat: usize,
    victim: u8,
    death: usize,
) -> Result<()> {
    let payer = match death {
        1 => Some(1),
        2 => Some(6),
        3 => Some(5),
        _ => None,
    };
    let target = usize::from(victim);
    capture(
        flow,
        scene,
        assets,
        font,
        canvas,
        seat,
        &format!("death-{death}"),
    )?;
    let button = format!("revive:{target}");
    if seat % 2 != target % 2 || payer.is_none() {
        assert!(scene.find(&button).is_err());
    }
    if Some(seat) != payer {
        return Ok(());
    }
    let uid = flow.war_view().unwrap().current.unwrap().seats[target].actor;
    let paid = |flow: &CharacterFlow| {
        flow.dungeon
            .as_ref()
            .unwrap()
            .commands
            .iter()
            .filter(|(op, _)| *op == USE_COIN)
            .count()
    };
    assert_eq!(paid(flow), 0);
    if target == seat {
        let at = control(flow, "attack")?;
        assert!(scene.find("war:score-toggle").is_err());
        rect(scene, &button)?;
        let saved = flow.pad.settings;
        let mut moved = serde_json::to_value(saved)?;
        let [x, y, w, h] = scene.touch_war.as_ref().unwrap().revival.unwrap();
        moved["controls"][1][0] = (x + w / 2 - at[0]).into();
        moved["controls"][1][1] = (y + h / 2 - at[1]).into();
        flow.pad.settings = serde_json::from_value(moved)?;
        capture(flow, scene, assets, font, canvas, seat, "custom-revive")?;
        assert!(scene.touch_pad.is_none());
        tap(flow, scene, assets, font, &button, true)?;
        assert_eq!(paid(flow), 0);
        flow.pad.settings = saved;
        flow.sync_touch_layout(scene);
        assert_eq!(control(flow, "attack")?, at);
        assert!(flow.game_touch(scene, font, true, 33, TouchPhase::Started, Some(at))?);
        assert!(flow.game_touch(scene, font, true, 33, TouchPhase::Moved, Some([x, y]))?);
        flow.game_touch(scene, font, true, 33, TouchPhase::Ended, Some(at))?;
        flow.sample_touch(scene);
        assert_eq!(paid(flow), 0);
        for phase in [TouchPhase::Cancelled, TouchPhase::Ended] {
            assert!(flow.game_touch(scene, font, true, 33, TouchPhase::Started, Some(at))?);
            flow.sample_touch(scene);
            assert_eq!(paid(flow), 0);
            assert!(flow.game_touch(scene, font, true, 33, phase, Some(at))?);
            flow.sample_touch(scene);
        }
    } else {
        tap(flow, scene, assets, font, &button, true)?;
        assert_eq!(paid(flow), 0);
        tap(flow, scene, assets, font, &button, false)?;
    }
    assert_eq!(paid(flow), 1);
    let commands = &mut flow.dungeon.as_mut().unwrap().commands;
    let index = commands.iter().position(|(op, _)| *op == USE_COIN).unwrap();
    assert_eq!(commands.remove(index).1, uid.to_le_bytes());
    Ok(())
}
