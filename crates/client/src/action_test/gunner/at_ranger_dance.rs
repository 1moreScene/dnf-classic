//! 状态 24 的宽屏检查与通用射击回放使用同一批 EQU 和原图裁剪区。
use super::*;

/// 两个职业均回放五类枪械、两侧朝向、原起手姿势、第一次双枪口和退场后的画面。
#[test]
fn at_ranger_dance_render() -> Result<()> {
    for job in [5, 2] {
        replay(job, &[(9, false)], None)?;
    }
    Ok(())
}

/// 两支枪口均为 51F090 的独立注册，禁止借用附层重画枪口或攻击。
pub(super) fn shooting(player: &PlayerCharacter) -> bool {
    player
        .objects
        .effects
        .iter()
        .filter(|g| g.path.ends_with("randomshootfire.ani"))
        .count()
        >= 2
}
