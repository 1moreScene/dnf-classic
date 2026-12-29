//! 女枪炮师转职后的重火器拔击、喷火器、反坦克炮和手炮射击离屏验证。
use super::*;

/// 706D40 在女枪第三、四号帧展开两层武器。仅在角色实际存在判定时捕获该帧。
pub(super) fn draw_frame(p: &PlayerCharacter) -> bool {
    p.effects
        .animations
        .iter()
        .any(|v| v.attached && v.path.ends_with("/hitonsubweaponat.ani"))
        && !p
            .runtime
            .resources
            .motions
            .current_attack_boxes()
            .is_empty()
}

/// 手炮、技能学习表和装备重算走与正式地图相同的入口。两向都保留拔击与退场画面。
#[test]
fn at_launcher_roster_render() -> Result<()> {
    replay_profile(
        5,
        &[(12, false), (13, false), (36, false), (40, false)],
        None,
        true,
    )?;
    replay_profile(5, &[(12, false)], Some(LogicalKey::Up), true)
}

/// 73 使用状态 28 的普通手炮入口，蓄力和发射独立于重火器拔击。
#[test]
fn at_launcher_roster_cannon_render() -> Result<()> {
    replay_profile(5, &[(73, false)], None, true)
}
