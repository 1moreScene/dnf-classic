#[cfg(all(test, not(mobile_platform)))]
use anyhow::Context;

impl TouchStatus {
    /// 离屏测试读取实际交给触屏状态栏的原图集帧号，与桌面的前景层对照。
    pub(crate) fn icon_frame(&self) -> i32 {
        self.frame
    }
}

/// 对照 Python 执行原 A42BD0、A42AF0 得到的完整分派，包括越界和无图标分支。
#[test]
fn breakable_fairy_icon_table() {
    let Ok(rows) = std::env::var("DNF_FAIRY_FRAMES") else {
        return;
    };
    assert_eq!(rows.lines().count(), 52 * 3 + 19);
    for line in rows.lines() {
        let row = line
            .split_whitespace()
            .map(|x| x.parse::<i32>().unwrap())
            .collect::<Vec<_>>();
        match row.as_slice() {
            &[kind, amount, expected] => assert_eq!(
                change::frame(kind, amount).unwrap_or(0x74),
                expected,
                "{line}"
            ),
            &[kind, expected] => assert_eq!(
                ActiveStatus::ALL
                    .get(kind as usize)
                    .copied()
                    .and_then(icon)
                    .unwrap_or(0x74),
                expected,
                "{line}"
            ),
            _ => panic!("{line}"),
        }
    }
}

/// 用同一批状态反复展开、点击和收起，检查控制类异常的优先级、实际贴图和隐藏图标的命中。
#[test]
fn touch_status_overflow() -> Result<()> {
    use crate::{canvas::Canvas, font::Font, game_ui::CNRDBaseInterface};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("game-ui-resources.json")?;
    assets.mount("active-status-hud-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    let hud = CNRDBaseInterface::default();
    let icons: Vec<_> = ActiveStatus::ALL
        .iter()
        .rev()
        .copied()
        .filter_map(|kind| {
            Some(ChangeStatusIconInfo {
                kind: Some(kind),
                frame: icon(kind)?,
                transition: None,
                notify_until: None,
            })
        })
        .collect();
    for open in [false, true, false] {
        let mut scene = Scene::from_document(
            "hud",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        scene.enable_wide_preview();
        scene.touch_controls = true;
        ActiveStatusHud::draw_icons(
            &mut scene,
            &mut assets,
            &icons,
            0,
            None,
            &Changes::default(),
            None,
        )?;
        hud.status_page.set(usize::from(open));
        hud.status_detail
            .set(open.then(|| (icon(ActiveStatus::Poison).unwrap(), 0)));
        hud.touch_statuses(&mut scene, &mut assets, &mut font, &Default::default())?;
        scene.render(&mut assets, &mut font, &mut canvas)?;
        let frame = icon(ActiveStatus::Freeze).unwrap();
        scene.find(&format!("hud:status-select:{frame}"))?;
        scene.find("hud:status-more")?;
        assert_eq!(scene.find("hud:status:5:1").is_ok(), open);
        assert_eq!(scene.find("hud:status-detail").is_ok(), open);
        let buttons = scene
            .document()
            .controls
            .iter()
            .filter(|control| control.name.starts_with("hud:status-select:"))
            .count();
        assert_eq!(buttons, if open { icons.len() } else { 5 });
    }
    Ok(())
}

/// 用真实 IMG 覆盖两排状态和三枚通知，并从实际渲染报告核对缩放后的悬停对象。
#[cfg(all(test, not(mobile_platform)))]
#[test]
fn scaled_status_and_notices() -> Result<()> {
    use crate::{canvas::Canvas, font::Font, game_ui::CNRDBaseInterface};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("game-ui-resources.json")?;
    assets.mount("active-status-hud-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    canvas.mobile_surface = true;
    let icons: Vec<_> = ActiveStatus::ALL
        .iter()
        .copied()
        .filter_map(|kind| {
            Some(ChangeStatusIconInfo {
                kind: Some(kind),
                frame: icon(kind)?,
                transition: None,
                notify_until: None,
            })
        })
        .collect();
    assert!(icons.len() > ChangeStatusIconInfo::COLUMNS as usize);
    let mut scene = Scene::from_document(
        "hud",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    scene.mobile_wide = true;
    ActiveStatusHud::draw_icons(
        &mut scene,
        &mut assets,
        &icons,
        0,
        None,
        &Changes::default(),
        None,
    )?;
    scene.hud_layout.first = scene.states.len();
    let hud = CNRDBaseInterface::default();
    hud.draw_notices(&mut scene, &mut assets, true, Some(19), true)?;
    scene.hud_layout.end = scene.states.len();
    for percent in [50, 100, 125] {
        scene.hud_layout.percent = percent;
        let mut right = 0;
        for (name, x, y, size) in [
            ("hud:status:0:1", 85, 410, 22),
            ("hud:status:10:1", 85, 388, 22),
            ("hud:status:9:1", 283, 410, 22),
            ("hud:mail", 311, 411, 20),
            ("hud:stamina", 331, 411, 20),
            ("hud:quest-complete", 351, 411, 20),
        ] {
            let id = scene.find(name)?;
            assert_eq!(scene.state(id)?.position, [x, y]);
            let [left, top, w, h] = scene.hud_rect(id.index(), [x, y, size, size]);
            if x > 85 {
                assert!(left >= right);
            }
            right = left + w;
            scene.pointer = Some([left + w / 2, top + h / 2]);
            let report = scene.render(&mut assets, &mut font, &mut canvas)?;
            let help = report.help.context("缺少状态或通知提示")?;
            assert_eq!(help.control, id, "{percent}% {name}");
            if size == 22 {
                assert_eq!(help.rect[..2], [left + 10, top - 10]);
            }
        }
    }
    Ok(())
}

/// 登记次序跨越 i32 时钟边界，临近结束的撤销可取消。两次生命通知各移除一个普通图标。
#[test]
fn status_icon_reentry_and_life() {
    let mut hud = ActiveStatusHud::default();
    let now = i32::MAX - 100;
    {
        let icons = hud.icons.get_mut();
        ActiveStatusHud::sync_icons(
            icons,
            [0x5d, 1, 1, 0x3c, 0x60].into_iter().map(|f| (f, None)),
            now,
        );
        assert_eq!(icons.len(), 4);
        assert_eq!(
            icons
                .iter()
                .map(|i| i.notify_until.unwrap().wrapping_sub(now))
                .collect::<Vec<_>>(),
            [500, 1000, 1500, 2500]
        );
        ActiveStatusHud::sync_icons(
            icons,
            [0x5d, 0x3c, 0x60].into_iter().map(|f| (f, None)),
            now.wrapping_add(250),
        );
        assert!(!icons[1].transition.as_ref().unwrap().entering);
        ActiveStatusHud::sync_icons(
            icons,
            [0x60, 0x3c, 1, 0x5d].into_iter().map(|f| (f, None)),
            now.wrapping_add(499),
        );
        assert!(icons[1].transition.is_none());
        assert_eq!(icons[1].frame, 1);
    }
    hud.reset_life();
    assert_eq!(
        hud.icons
            .get_mut()
            .iter()
            .map(|i| i.frame)
            .collect::<Vec<_>>(),
        [0x5d, 0x3c, 0x60]
    );
    hud.reset_life();
    assert_eq!(
        hud.icons
            .get_mut()
            .iter()
            .map(|i| i.frame)
            .collect::<Vec<_>>(),
        [0x5d, 0x60]
    );
    hud.icons.get_mut().clear();
    ActiveStatusHud::sync_icons(
        hud.icons.get_mut(),
        [1, 0x5d].into_iter().map(|f| (f, None)),
        now,
    );
    hud.reset_life();
    assert_eq!(hud.icons.get_mut().len(), 1);
    assert_eq!(hud.icons.get_mut()[0].frame, 0x5d);
}
