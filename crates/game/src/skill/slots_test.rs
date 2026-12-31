use super::*;

/// 真实键盘与触控同帧按下只取原本排在前面的槽，同键换设备按住不补发边沿。
#[test]
fn combined_shortcut_priority() {
    let mut primary = KeyboardState::default();
    let mut secondary = KeyboardState::default();
    let mut slots = CNRDSkillManager::default();
    let mut keys = SHORTCUT_KEYS;
    keys.swap(1, 7);
    primary.set_key(keys[8], true);
    secondary.set_key(keys[1], true);
    let down = slots.sample_devices(&primary, Some(&secondary), true, &keys);
    assert!(down[1] && down[8] && slots.shortcuts_pressed[1]);
    assert_eq!(slots.extended_shortcuts_pressed, [false; 6]);
    primary.finish_frame();
    secondary.finish_frame();
    primary.set_key(keys[8], false);
    secondary.set_key(keys[8], true);
    slots.sample_devices(&primary, Some(&secondary), true, &keys);
    assert_eq!(slots.shortcuts_pressed, [false; 6]);
    assert_eq!(slots.extended_shortcuts_pressed, [false; 6]);
    secondary.finish_frame();
    secondary.set_key(keys[9], true);
    slots.sample_devices(&primary, Some(&secondary), true, &keys);
    assert!(slots.extended_shortcuts_pressed[3]);
    assert_eq!(
        slots.sample_devices(&primary, Some(&secondary), false, &keys),
        [false; 12]
    );
    assert_eq!(slots.extended_shortcuts_pressed, [false; 6]);
}
