//! 画面反馈使用所属房间、角色和原有施法时钟。
use crate::{
    character::{action_effects::FlashScreen, runtime::CharacterRuntime},
    jobs::player::PlayerEffects,
    passive_object::ObjectWorld,
};

/// A1202 4BACF0 登记职业施法条，保留调用者选择的速度换算方式。
pub(crate) fn StartDrawCastGauge(
    actor: &mut CharacterRuntime,
    duration: i32,
    by_animation_rate: bool,
) {
    actor.set_skill_gauge(Some(duration), by_animation_rate);
}
/// A1203 7A6B10 清除登记及上次速率标志。
pub(crate) fn EndDrawCastGauge(actor: &mut CharacterRuntime) {
    actor.set_skill_gauge(None, false);
}

/// A1130 600F60 由动作决定是否检查投影，闪屏寿命随效果实例。
pub fn flashScreen(effects: &mut PlayerEffects, check_view: bool, flash: FlashScreen) {
    effects.flash_screen(check_view, flash);
}

/// A1124 受视口约束的震动保留世界坐标，投影检查由本端相机执行。
pub fn SetShake(world: &mut ObjectWorld, position: [i32; 3], shake: [i32; 2]) {
    world.shake_in_view(position, shake);
}

/// A1131 601090 把本次三段时长、混色和图层一起登记，保留同一帧的其他来源。
pub fn addFlashScreen(queue: &mut Vec<FlashScreen>, flash: FlashScreen) {
    queue.push(flash);
}

/// A1125 548E20 覆盖本机镜头计时。受视口约束的请求先由房间筛选。
pub fn SetMyShake(camera: &mut crate::passive_object::CameraShake, now: i32, shake: [i32; 2]) {
    camera.request(now, shake);
}

/// A1306 4DB8E0、705060 构造仅显示次数的绘制记录，桌面和触屏共用同一份数据。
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

/// A1292 6D9FF0 由本机散打角色提供柔化肌肉剩余次数和高亮时钟。
pub fn GetStrikerSkillUi(
    player: &crate::jobs::player::PlayerCharacter,
) -> Option<crate::jobs::common::CountedGauge> {
    player.muscle_shift_gauge()
}
