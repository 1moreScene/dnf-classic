use super::*;

/// 使用 option_extend.sd 的端点，静止按下不能使原百分比跳动。
#[test]
fn hud_scale_roundtrip() {
    let width = i32::from(MAX - MIN);
    for value in MIN..=MAX {
        let scale = HudScale::restored(Some(i32::from(value)));
        assert_eq!(HudScale::percent(scale.offset(width), width), value);
    }
    assert_eq!(HudScale::percent(-1, width), MIN);
    assert_eq!(HudScale::percent(width + 1, width), MAX);
}

/// 草稿可撤销，应用后只写一次，且账号设置不变。
#[test]
fn hud_scale_preview_and_commit() {
    let mut options = CNRDOptionWindow::default();
    let initial = options.current;
    assert_eq!(options.hud_percent(), DEFAULT);
    options.page = Some(Page::Game);
    options.hud_scale.draft = MIN;
    assert!(options.game_changed());
    assert_eq!(options.hud_percent(), MIN);
    options.reset_draft();
    assert_eq!(options.hud_percent(), DEFAULT);
    assert_eq!(options.hud_scale.take_change(), None);
    options.hud_scale.draft = MAX;
    options.apply_game();
    options.reset_draft();
    options.page = None;
    assert!(!options.game_changed());
    assert_eq!(options.hud_percent(), MAX);
    assert_eq!(options.current, initial);
    assert_eq!(options.hud_scale.take_change(), Some(MAX));
    assert_eq!(options.hud_scale.take_change(), None);
}
