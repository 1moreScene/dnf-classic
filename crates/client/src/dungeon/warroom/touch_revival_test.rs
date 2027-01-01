//! 在三档战场回放里的第八席上检查复活触区，房间本身没有普通队伍条。
use super::*;
use crate::{scene::Scene, town::mobile};
use dnf_protocol::dungeon::USE_COIN;

/// 使用当前宽屏安全区，逐个检查控件实际位置，并在 854×480 上点击对应席位。
fn panel(
    room: &DungeonScene,
    assets: &mut Assets,
    font: &mut Font,
    hud: revival_hud::RevivalHud,
    seats: &[u8],
) -> Result<Scene> {
    let mut scene = Scene::from_document(
        "warroom-revival",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        assets,
    )?;
    scene.enable_wide_preview();
    scene.touch_controls = true;
    let [left, right] = scene.touch_header_space();
    let top = scene.touch_status_top;
    let bottom = room.draw_revival_hud(&mut scene, assets, font, hud)?;
    let view = scene.screen_view();
    let mut rects: Vec<[i32; 4]> = Vec::new();
    for seat in 0..8 {
        let button = scene.find(&format!("revive:{seat}"));
        assert_eq!(button.is_ok(), seats.contains(&seat), "席位 {seat}");
        if !seats.contains(&seat) {
            continue;
        }
        let state = scene.state(button?)?;
        let [x, y] = state.position;
        let [w, h] = state.size.unwrap();
        assert!(x >= view.left && x + w <= view.left + view.width);
        for &[l, t, a, b] in &rects {
            assert!(x >= l + a || x + w <= l || y >= t + b || y + h <= t);
        }
        rects.push([x, y, w, h]);
        if seat == room.revival_seat() {
            assert!(y >= bottom);
            continue;
        }
        assert!(y + h <= bottom && y + h <= 116);
        if y < top {
            assert!(x >= left && x + w <= right && y + h <= top);
        } else {
            assert!(bottom < scene.touch_status_top);
            assert!(x + w <= 220 || x >= 421);
            assert!(x + w <= view.left + view.width - 44);
        }
        let key = scene.state(scene.find(&format!("revival-key-{seat}"))?)?;
        assert_eq!(key.text.as_deref(), Some("复活"));
        let member = room.others.iter().find(|m| m.seat == seat).unwrap();
        let label = scene.state(scene.find(&format!("revival-member-{seat}"))?)?;
        assert_eq!(label.text.as_deref(), Some(member.name.as_str()));
    }
    Ok(scene)
}

/// 本人提示只允许改动首行的原 X 键字框，保留叹号、余额和购买说明。按实际命中中心验证触点。
fn check_prompt(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    name: &str,
    frame: i32,
    columns: std::ops::Range<usize>,
) -> Result<()> {
    let body = scene.find(&format!("revival-{name}"))?;
    let original = assets.sprite("interface/countdown.img", frame)?;
    let image = &scene.caption_sprites[&(body.index(), 0)].sprite;
    assert_eq!(image.canvas, original.canvas);
    assert_eq!(image.pixels.len(), original.pixels.len());
    let mut changed = false;
    for (i, (a, b)) in image.pixels.iter().zip(original.pixels.iter()).enumerate() {
        if a != b {
            assert!(columns.contains(&(i % image.width)) && (12..25).contains(&(i / image.width)));
            changed = true;
        }
    }
    assert!(changed);
    assert_eq!(scene.touch_pvp_revival, Some(scene.state(body)?.position));
    let mut canvas = Canvas::desktop()?;
    scene.render(assets, font, &mut canvas)?;
    if let Some(folder) = std::env::var_os("DNF_WARROOM_FRAMES") {
        canvas
            .save(&std::path::Path::new(&folder).join(format!("war-touch-revival-{name}.png")))?;
    }
    click(scene, font, 7)
}

/// 只允许点击位置下面的席位收到一次点击。
fn click(scene: &mut Scene, font: &mut Font, seat: u8) -> Result<()> {
    let id = scene.find(&format!("revive:{seat}"))?;
    let [x, y, w, h] = scene
        .hits
        .iter()
        .find(|hit| hit.control == id.index())
        .unwrap()
        .rect;
    scene.pointer_move(Some([x + w / 2, y + h / 2]), font)?;
    scene.mouse(true, font)?;
    scene.mouse(false, font)?;
    let clicks = scene
        .drain_events()
        .into_iter()
        .filter(|e| matches!(e.kind, crate::scene::EventKind::Clicked))
        .map(|e| e.control)
        .collect::<Vec<_>>();
    assert_eq!(clicks, [id]);
    Ok(())
}

/// 第八席为第六席付款，敌方、重复点击、零币、全灭到期和全房额度耗尽都不能提交。
pub(super) fn check(
    room: &mut DungeonScene,
    local: &mut ActiveCharacter,
    assets: &mut Assets,
    font: &mut Font,
    ui: &GameUi,
) -> Result<()> {
    let mut hud = room.revival_hud(ui).unwrap();
    hud.balance = 1;
    panel(room, assets, font, hud, &[3])?;
    // 第一和第五席均已阵亡，但不是第八席的队友。
    assert!(!room.request_coin(local, 4, 1));
    assert!(!room.commands.iter().any(|(op, _)| *op == USE_COIN));
    for actor in [12, 16, 18] {
        room.war_life(assets, local, actor, 0, 0, 224)?;
    }
    // 普通副本的气泡十秒后可以改点头像，战场没有队伍条，仍保留同队付币入口。
    room.revival_time(10_224);
    hud = room.revival_hud(ui).unwrap();
    hud.balance = 1;
    for width in [800, mobile::WIDTH] {
        mobile::configure(width as u32, mobile::HEIGHT as u32);
        panel(room, assets, font, hud, &[1, 3, 5, 7])?;
    }
    mobile::configure_desktop();
    let mut scene = panel(room, assets, font, hud, &[1, 3, 5, 7])?;
    check_prompt(&mut scene, assets, font, "use", 40, 60..174)?;
    for seat in [1, 3, 5] {
        click(&mut scene, font, seat)?;
    }
    assert!(!room.request_coin(local, 5, 0));
    assert!(!room.request_coin(local, 5, 1));
    assert!(!room.request_coin(local, 1, 1));
    assert_eq!(
        room.commands.pop(),
        Some((USE_COIN, 16u16.to_le_bytes().to_vec()))
    );
    assert!(!room.commands.iter().any(|(op, _)| *op == USE_COIN));
    panel(room, assets, font, hud, &[])?;
    room.battle_frame(
        assets,
        &Frame {
            kind: 1,
            opcode: USE_COIN,
            body: vec![0, 19],
        },
        7,
        local,
    )?;
    for actor in [13, 17] {
        room.war_life(assets, local, actor, 0, 0, 10_224)?;
    }
    hud = room.revival_hud(ui).unwrap();
    hud.purchase = Some((507, 150));
    hud.balance = 0;
    let mut buy = panel(room, assets, font, hud, &[7])?;
    assert!(buy.find("revival-buy").is_ok() && buy.find("revival-countdown").is_ok());
    check_prompt(&mut buy, assets, font, "buy", 35, 73..209)?;
    for (name, value) in [("revival-price", "150"), ("revival-cera", "507")] {
        let text = buy.state(buy.find(name)?)?.text.as_deref().unwrap();
        assert!(text.contains(value) && text.contains("点券"));
    }
    assert!(room.request_coin(local, 7, 0));
    hud.balance = 1;
    panel(room, assets, font, hud, &[1, 3, 5, 7])?;
    // 频道允许八人选同色。最大七个目标仍须避开本人、读秒、剩余怪物数及信息页签。
    let original = room.war.as_ref().unwrap().room.info.seats;
    for seat in &mut room.war.as_mut().unwrap().room.info.seats {
        seat.state = 2;
    }
    let everyone = &[0, 1, 2, 3, 4, 5, 6, 7];
    for width in [800, mobile::WIDTH] {
        mobile::configure(width as u32, mobile::HEIGHT as u32);
        panel(room, assets, font, hud, everyone)?;
    }
    mobile::configure_desktop();
    let mut all = panel(room, assets, font, hud, everyone)?;
    let mut canvas = Canvas::desktop()?;
    all.render(assets, font, &mut canvas)?;
    if let Some(folder) = std::env::var_os("DNF_WARROOM_FRAMES") {
        canvas.save(&std::path::Path::new(&folder).join("war-touch-revival-seven.png"))?;
    }
    for &seat in everyone {
        click(&mut all, font, seat)?;
    }
    room.war.as_mut().unwrap().room.info.seats = original;
    room.revival_time(10_224 + room.entry.script().revival_timeout_ms() as i32);
    let expired = panel(room, assets, font, hud, &[])?;
    assert!(expired.find("revival-countdown").is_ok());
    room.war_life(assets, local, 16, 1, 1, 224)?;
    hud = room.revival_hud(ui).unwrap();
    assert_eq!(hud.limit, Some((0, 3)));
    hud.balance = 1;
    panel(room, assets, font, hud, &[])?;
    Ok(())
}
