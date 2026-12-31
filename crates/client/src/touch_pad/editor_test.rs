use super::*;
/// 常用宽度的各个控制圆均能在屏内操作，且不触及物品栏和相邻按键。
#[test]
fn safe_defaults() {
    for w in 844..=1067 {
        let left = -(w - 640) / 2;
        let g = Settings::default().positions(left, left + w);
        for i in (0..BASE).chain([BUFF]) {
            assert!(g.size(i) > 0);
            assert!(!g.invalid(i), "{w} {i} {:?}", g.circles)
        }
    }
}
/// 个人生存战血条下方右缘的 Info 页签不能与任意战斗键共用触摸区。
#[test]
fn survival_tab_clearance() {
    let [w, h] = crate::dungeon::pvp::SURVIVAL_TAB;
    for width in 640..=1067 {
        let left = -(width - 640) / 2;
        let right = left + width;
        let tab = [right - w, 149, w, h];
        let mut g = Settings::default().place(left, right, tab[1], Some(tab));
        g.fit();
        assert!(!g.conflicts() && g.size(BUFF) > 0, "{width} {:?}", g.circles);
        for [x, y, d] in g.circles {
            let dx = (tab[0] - x).max(0);
            let dy = (y - tab[1] - h).max(0);
            assert!(4 * (dx * dx + dy * dy) >= d * d, "{width} {x} {y} {d}");
        }
    }
}
/// 配置缺省时允许恢复，损坏的槽位和非预期控制范围不能进入手势处理。
#[test]
fn validate() {
    let mut s = Settings::default();
    assert!(s.valid());
    s.order[0] = 11;
    assert!(!s.valid());
    s = Settings::default();
    s.controls[0][2] = 999;
    assert!(!s.valid());
    s = Settings::default();
    s.buff[3] = 0;
    assert!(!s.valid());
}
/// 旧角色已把独立技能放在新键的默认位置，运行时与编辑草稿都只移动新键。
#[test]
fn legacy_buff_position() {
    let mut original = Settings::default();
    original.detached[11] = Some([-60, 187, 100, 100]);
    let mut legacy = serde_json::to_value(original).unwrap();
    let fields = legacy.as_object_mut().unwrap();
    fields.remove("buff");
    fields.remove("buff_hidden");
    let loaded = serde_json::from_value::<Settings>(legacy).unwrap();
    assert_eq!(loaded, original);
    let before = loaded.positions(-107, 747);
    assert_eq!(before.circles[BUFF], [687, 187, 76]);
    assert!(before.invalid(BUFF));
    let mut fitted = before;
    fitted.fit();
    assert!(!fitted.conflicts());
    assert_eq!(fitted.circles[..BUFF], before.circles[..BUFF]);
    assert_eq!(fitted.size(BUFF), before.size(BUFF));
    let mut pad = Pad::default();
    pad.settings = loaded;
    pad.geo = fitted;
    pad.open_editor();
    assert_eq!(pad.profile().positions(-107, 747).circles, fitted.circles);
    pad.back();
    assert_eq!(pad.settings, original);
}
/// 第二技能键独立拖放、缩放、调透明度与隐藏，隐藏后可再次选中，单项还原不改快捷槽。
#[test]
fn edit_buff() {
    let mut pad = Pad::default();
    pad.open_editor();
    let tap = |pad: &mut Pad, point| {
        for phase in [TouchPhase::Started, TouchPhase::Ended] {
            pad.edit_touch(1, phase, Some(point));
            pad.geo = pad.geo.project(&pad.profile());
        }
    };
    pad.edit_touch(1, TouchPhase::Started, Some([687, 187]));
    pad.edit_touch(1, TouchPhase::Ended, Some([697, 183]));
    assert_eq!(pad.editor.unwrap().selected, BUFF);
    tap(&mut pad, [165, 65]);
    tap(&mut pad, [455, 65]);
    assert_eq!(pad.profile().buff, [10, -4, 96, 60]);
    assert_eq!(pad.geo.at(BUFF), [697, 183]);
    tap(&mut pad, [582, 103]);
    assert_eq!(pad.geo.size(BUFF), 0);
    tap(&mut pad, [603, 28]);
    assert!(pad.settings.buff_hidden);
    assert_eq!(pad.settings.controls, Settings::default().controls);
    pad.open_editor();
    tap(&mut pad, [447, 27]);
    tap(&mut pad, [582, 103]);
    assert_eq!(pad.profile().buff, [10, -4, 96, 60]);
    assert_eq!(pad.geo.at(BUFF), [697, 183]);
    tap(&mut pad, [400, 103]);
    assert_eq!(pad.profile(), Settings::default());
}
/// 触感即时落盘只包含已确认的布局，未保存的位移与技能换位均不能一起提交。
#[test]
fn feedback_without_layout_changes() {
    let mut pad = Pad::default();
    pad.open_editor();
    let draft = &mut pad.editor.as_mut().unwrap().draft;
    draft.controls[0][0] = 20;
    draft.order.swap(0, 1);
    for phase in [TouchPhase::Started, TouchPhase::Ended] {
        pad.edit_touch(1, phase, Some([318, 104]));
    }
    assert!(pad.take_save());
    pad.back();
    assert_eq!(
        pad.settings,
        Settings {
            buzz: false,
            ..Settings::default()
        }
    );
}
/// 默认和手动拆出技能的布局都应能加两个临时键，避开技能环、药品与决斗场时钟。
#[test]
fn battle_mage_teana_layout() {
    let mut pad = Pad::default();
    pad.open_editor();
    let e = pad.editor.as_mut().unwrap();
    for count in 0..=12 {
        for width in [854, 936, 1043] {
            let left = -(width - 640) / 2;
            let mut g = e.draft.place(left, left + width, 149, Some([209, 149, 222, 37]));
            g.fit();
            let [a, b] = g.command_circles()
                .unwrap_or_else(|| panic!("缺少派生键 {count} {width} {:?}", g.circles));
            for [x, y, d] in [a, b] {
                assert!(x - d / 2 >= 320 && x + d / 2 <= g.right);
                assert!(y - d / 2 >= g.label_top() && y + d / 2 <= BOTTOM);
                assert!(!g.overlaps([x, y, d], None));
            }
            assert!(!hit([a[0], a[1]], [b[0], b[1]], a[2] + b[2]));
            if count == 0 {
                assert!(a[0] < b[0] && a[1] == b[1]);
            }
        }
        if count < 12 {
            e.toggle(count, e.draft.positions(-107, 747));
        }
    }
}

/// 全部十二格可独立摆放，恢复原方向不会改变快捷栏，较窄决斗场仍保留完整十二键。
#[test]
fn twelve_buttons_and_legacy_settings() {
    let mut pad = Pad::default();
    pad.open_editor();
    let e = pad.editor.as_mut().unwrap();
    let mut old = serde_json::to_value(e.draft).unwrap();
    old.as_object_mut().unwrap().remove("detached");
    assert_eq!(serde_json::from_value::<Settings>(old).unwrap(), e.draft);
    for i in 0..12 {
        e.toggle(i, e.draft.positions(-107, 747));
        assert!(e.draft.detached[i].is_some(), "slot {i}");
        assert!(e.draft.valid());
    }
    assert!(!e.draft.positions(-107, 747).conflicts());
    for w in 844..=1067 {
        let left = -(w - 640) / 2;
        let counter = (w - 364 - 250 < 222).then_some([209, 149, 222, 37]);
        let mut g = e.draft.place(left, left + w, 149, counter);
        g.fit();
        assert!(!g.conflicts(), "{w} {:?}", g.circles);
        for (i, [x, y, d]) in g.circles.into_iter().enumerate() {
            if (4..BASE).contains(&i) && d == 0 {
                // 空环让位时，对应的四个独立键必须都能点击。
                let start = BASE + (i - 4) * 4;
                assert!(g.circles[start..start + 4].iter().all(|key| key[2] > 0));
                continue;
            }
            assert!(d > 0 && y - d / 2 >= 149, "{w} {:?}", g.circles);
            let distance = (x - x.clamp(209, 431)).pow(2) + (y - y.clamp(149, 186)).pow(2);
            assert!(
                counter.is_none() || distance >= (d / 2).pow(2),
                "{w} {x} {y}"
            );
        }
    }
    for i in 0..12 {
        e.toggle(i, e.draft.positions(-107, 747));
    }
    assert_eq!(e.draft, Settings::default());
}
