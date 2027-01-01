//! 同房多轮练习之间保存选择，取消菜单时不把未开战的设置当作本场参数。
use super::*;

/// 覆盖 300 毫秒收放、选图取消、原地图重复开始，以及回程坐标。
#[test]
fn practice_reuses_the_room_and_entry() {
    let initial = Choice {
        map: 4,
        slot: 0,
        active: false,
    };
    let mut lobby = Lobby {
        practice: Some(Panel {
            choice: initial,
            applied: None,
            expanded: true,
            x: LEFT,
            start: None,
        }),
        ..Default::default()
    };
    let entry = AreaState {
        actor_id: 21,
        town: 1,
        area: 2,
        position: [456, 232],
        direction: 1,
    };
    lobby.begin_practice(entry.clone());
    assert!(!lobby.practice_expanded());
    let panel = lobby.practice.as_mut().unwrap();
    assert!(panel.advance(1_000));
    assert!(panel.advance(0));
    assert!(panel.advance(150));
    assert_eq!(panel.x, (LEFT + FOLDED) / 2);
    assert!(panel.advance(300));
    assert_eq!(panel.x, FOLDED);
    assert!(!panel.advance(301));
    panel.slide(true);
    panel.advance(301);
    panel.advance(601);
    assert_eq!(panel.x, LEFT);
    panel.select_map(2);
    lobby.picker = Some(MapPicker::new(3));
    lobby.collapse_practice();
    assert!(lobby.practice_expanded());
    assert!(lobby.picker.is_none());
    lobby.collapse_practice();
    assert!(!lobby.practice_expanded());
    assert_eq!(lobby.practice.as_ref().unwrap().choice.map, initial.map);
    lobby.practice.as_mut().unwrap().choice.slot = 6;
    lobby.begin_practice(AreaState {
        position: [0, 0],
        ..entry.clone()
    });
    assert_eq!(lobby.end_practice().unwrap().position, entry.position);
    assert_eq!(lobby.practice.as_ref().unwrap().choice.slot, 6);
    assert!(!lobby.in_battle());
    assert!(lobby.practicing());
}

/// 十张缩略图分三页，翻页不自动改变选择，末页空位不能选中。
#[test]
fn practice_map_pages_preserve_choice() -> Result<()> {
    let mut picker = MapPicker::new(4);
    assert_eq!(picker.page, 1);
    picker.navigate("map-next", 10)?;
    picker.navigate("map-next", 10)?;
    assert_eq!(picker.page, 2);
    picker.navigate("choice:10", 10)?;
    picker.navigate("choice:0", 10)?;
    assert_eq!(picker.choice, 4);
    picker.navigate("choice:9", 10)?;
    for _ in 0..3 {
        picker.navigate("map-prev", 10)?;
    }
    assert_eq!((picker.page, picker.choice), (0, 9));
    picker.navigate("choice:0", 10)?;
    assert_eq!(picker.choice, 0);
    Ok(())
}
