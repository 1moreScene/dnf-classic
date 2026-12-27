use super::*;
use crate::{canvas::Canvas, game_ui::CNRDBaseInterface, town::mobile};
use std::path::Path;

/// 通过实际底栏、聊天控件和渲染命中表复查宽屏。仅显式指定目录时保存离屏证据。
fn frame(
    assets: &mut Assets,
    font: &mut Font,
    chat: &CNRDChatting,
    percent: u8,
    reserved: i32,
    name: &str,
) -> Result<Scene> {
    let mut scene = Scene::from_document(
        "chat",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        assets,
    )?;
    let width = mobile::width();
    scene.mobile_wide = width > crate::town::VIEW_WIDTH;
    scene.hud_layout.percent = percent;
    scene.hud_right_reserve = reserved;
    CNRDBaseInterface::default().build(&mut scene, assets, font, &Default::default(), None, false)?;
    scene.hud_layout.end = scene.states.len();
    chat.build(&mut scene, assets, font)?;
    let mut canvas = Canvas::new(width as usize, mobile::HEIGHT as usize)?;
    canvas.mobile_surface = scene.mobile_wide;
    let mut paint = |canvas: &mut Canvas| -> Result<()> {
        canvas.begin_frame();
        canvas.clear(0x455469);
        scene.render(assets, font, canvas)?;
        canvas.finish_frame();
        Ok(())
    };
    paint(&mut canvas)?;
    let pixels = canvas.pixels.clone();
    paint(&mut canvas)?;
    assert!(pixels == canvas.pixels, "缓存重画 {width}-{name}");
    if let Some(dir) = std::env::var_os("DNF_CHAT_AUDIT_DIR") {
        std::fs::create_dir_all(&dir)?;
        canvas.save(&Path::new(&dir).join(format!("{width}-{name}.png")))?;
    }
    Ok(scene)
}

/// 在原画幅、桌面与手机上用同一组屏幕点击复查悬停、展开、筛选、滚动及居中输入。
#[test]
fn wide_chat_layout() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("game-ui-resources.json")?;
    assets.mount("skill-quickslot-resources.json")?;
    assets.equipment()?;
    let mut font = Font::new(assets.font()?)?;
    let previous = mobile::width();
    for (width, percent, dungeon) in [(640, 100, false), (854, 125, false), (1067, 100, true)] {
        mobile::configure(width, mobile::HEIGHT as u32);
        let left = -mobile::inset();
        let top = if dungeon { 85 } else { 53 };
        let mut chat = CNRDChatting::default();
        for _ in 0..24 {
            chat.system_notice(31, "道具或技能的冷却时间未结束".into());
        }
        chat.update(&mut font, 0, dungeon, true)?;
        let mut scene = frame(&mut assets, &mut font, &chat, percent, 0, "closed")?;
        assert_eq!(
            scene.state(scene.find("chat:line:0")?)?.position,
            [left + 21, top + 8]
        );
        scene.pointer = Some([left + 30, top + 12]);
        assert!(chat.pointer(&scene, true));
        let mut scene = frame(&mut assets, &mut font, &chat, percent, 0, "open")?;
        for (name, pos) in [
            ("chat:line:0", [left + 21, top + 8]),
            ("chat:background", [left, top]),
            ("chat:scroll", [left + 3, top + 3]),
            ("chat:tab:0", [left + 18, top - 18]),
        ] {
            assert_eq!(scene.state(scene.find(name)?)?.position, pos);
        }
        scene.pointer = Some([left + 30, top + 12]);
        scene.wheel(1)?;
        assert_eq!(scene.state(scene.find("chat:scroll")?)?.value, 15);
        scene.pointer = Some([left + 31, top - 8]);
        assert_eq!(scene.hit().unwrap().0, scene.find("chat:tab:0")?.index());
        scene.right_mouse(true);
        scene.right_mouse(false);
        for e in scene.drain_events() {
            chat.event(&e)?;
        }
        assert_eq!(chat.filter_tab, Some(0));
        scene.pointer = Some([left + 38, top + 8]);
        assert!(chat.pointer(&scene, true));
        assert_eq!(chat.hover_row, Some(0));
        let mut scene = frame(&mut assets, &mut font, &chat, percent, 0, "filter")?;
        scene.pointer = Some([0, top + 80]);
        chat.pointer(&scene, width != 640);
        assert!(!chat.visible);
        if width == 854 {
            chat.place_below_bars(35);
            scene.pointer = Some([left + 30, top + 12 + 35]);
            assert!(chat.pointer(&scene, true));
            let battle = frame(&mut assets, &mut font, &chat, percent, 0, "two-rows")?;
            assert_eq!(battle.state(battle.find("chat:tab:0")?)?.position[1], 70);
            chat.place_below_bars(0);
            chat.pointer(&scene, false);
        }
        chat.input_key("Enter", &mut scene, &mut font, 1, false)?;
        let mut scene = frame(&mut assets, &mut font, &chat, percent, 0, "input")?;
        let [x, y] = scene.state(scene.find("chat:input:bar")?)?.position;
        assert_eq!(x, 59);
        if width == 640 {
            assert_eq!(y, 396);
        } else {
            let hud = scene
                .hud_layout
                .rect([0, CNRDBaseInterface::BACKGROUND_TOP, 0, 0]);
            assert_eq!(y + assets.sprite(IMAGE, 54)?.canvas[1], hud[1]);
        }
        assert_eq!(scene.ime_rect(), Some([101, y + 6, 475, 14]));
        scene.pointer = Some([70, y + 9]);
        scene.mouse(true, &mut font)?;
        scene.mouse(false, &mut font)?;
        for e in scene.drain_events() {
            chat.event(&e)?;
        }
        let reserved = if width == 854 { 640 - 366 } else { 0 };
        let mut scene = frame(&mut assets, &mut font, &chat, percent, reserved, "channels")?;
        if reserved > 0 {
            let [x, _] = scene.state(scene.find("chat:input:bar")?)?.position;
            let free = width as i32 - reserved - assets.sprite(IMAGE, 54)?.canvas[0];
            assert_eq!(x, left + free / 2);
        }
        let [x, y] = scene.state(scene.find("chat:input:party")?)?.position;
        scene.pointer = Some([x + 8, y + 8]);
        assert!(chat.sync_input(&mut scene, &mut font, true)?);
        let scene = frame(
            &mut assets,
            &mut font,
            &chat,
            percent,
            reserved,
            "highlight",
        )?;
        assert_eq!(
            scene.state(scene.find("chat:input:highlight")?)?.position,
            [x, y + 2]
        );
    }
    mobile::configure(previous as u32, mobile::HEIGHT as u32);
    Ok(())
}

/// A5D3F0 的最后一条覆盖限时正文，两条正文均写入系统消息。核对原图与重绘。
#[test]
fn cold_boy_system_announcement() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("game-ui-resources.json")?;
    assets.mount("skill-quickslot-resources.json")?;
    assets.load_chinese_numbered_strings()?;
    assets.equipment()?;
    let mut font = Font::new(assets.font()?)?;
    let mut chat = CNRDChatting::default();
    chat.update(&mut font, 0, true, false)?;
    for id in [0x1055, 0x128e] {
        chat.announce(assets.strings.getStr(id)?.to_owned(), 0xff00fafa_u32.to_le_bytes());
    }
    assert_eq!(chat.pending.len(), 2);
    for (age, alpha) in [(0, Some(255)), (3000, Some(255)), (3500, Some(127)), (4000, None)] {
        chat.update(&mut font, age, true, false)?;
        assert_eq!(chat.announcement_alpha(), alpha);
        frame(&mut assets, &mut font, &chat, 100, 0, &format!("cold-heart-{age}"))?;
    }
    Ok(())
}
