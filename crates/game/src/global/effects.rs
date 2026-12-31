//! 画面反馈使用所属房间、角色和原有施法时钟。
use crate::{
    character::{action_effects::FlashScreen, runtime::CharacterRuntime},
    jobs::player::PlayerEffects,
    passive_object::ObjectWorld,
};

/// A1202 显示职业技能的施法进度条。时长以毫秒为单位，`by_animation_rate` 为真时进度随动作速度变化。
pub(crate) fn StartDrawCastGauge(
    actor: &mut CharacterRuntime,
    duration: i32,
    by_animation_rate: bool,
) {
    actor.set_skill_gauge(Some(duration), by_animation_rate);
}
/// A1203 关闭角色当前的职业技能施法进度条。
pub(crate) fn EndDrawCastGauge(actor: &mut CharacterRuntime) {
    actor.set_skill_gauge(None, false);
}

/// A1130 为角色添加闪屏效果。`check_view` 为真时，仅当效果来源位于视口内才显示。
pub fn flashScreen(effects: &mut PlayerEffects, check_view: bool, flash: FlashScreen) {
    effects.flash_screen(check_view, flash);
}

/// A1124 请求在指定世界位置触发镜头震动。只有本机能看到该位置时才生效。
pub fn SetShake(world: &mut ObjectWorld, position: [i32; 3], shake: [i32; 2]) {
    world.shake_in_view(position, shake);
}

/// A1131 将一次闪屏效果追加到指定队列，允许同一帧叠加多次闪屏。
pub fn addFlashScreen(queue: &mut Vec<FlashScreen>, flash: FlashScreen) {
    queue.push(flash);
}

/// A1125 从指定时刻开始震动本机镜头，覆盖上一次的幅度和时长。幅度为 0 时清除已产生的偏移。
pub fn SetMyShake(camera: &mut crate::passive_object::CameraShake, now: i32, shake: [i32; 2]) {
    camera.request(now, shake);
}

/// A1306 生成只显示技能剩余次数的图标信息，包含槽位、图标和高亮时长。
pub fn DrawSkillCustomUIOnlyRemainCount(
    slot: i32,
    icon: i32,
    stock: i32,
    highlight_ms: i32,
) -> crate::jobs::common::CountedGauge {
    crate::jobs::common::CountedGauge {
        slot,
        icon,
        stock,
        highlight_ms,
        elapsed: 0,
        duration: 0,
        fade: true,
        red: false,
    }
}

/// A1292 返回散打技能柔化肌肉的剩余次数和高亮信息。无需显示时返回 `None`。
pub fn GetStrikerSkillUi(
    player: &crate::jobs::player::PlayerCharacter,
) -> Option<crate::jobs::common::CountedGauge> {
    player.muscle_shift_gauge()
}
