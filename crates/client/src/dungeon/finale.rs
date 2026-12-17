//! 4C3F1A、54AAC0 和 549430 以系统时间控制战斗时钟。频道和结算窗口仍用真实时钟。
use super::*;
use dnf_game::combat::hit_effect::HitEffect;

const STRIKE: &str = "common/commoneffect/animation/laststrikeforkillboss.ani";

#[derive(Default)]
pub(super) struct Finale {
    start: Option<i32>,
    pub(super) elapsed: i32,
    pub(super) sound: bool,
}

/// 在各速度区间按毫秒积分，避免每帧单独取整使高刷新率下的 5% 速度变成静止。
fn battle_time(ms: i32) -> i32 {
    let first = ms.min(2100);
    let second = ms.clamp(2100, 3850) - 2100;
    let mut scaled = first * 5 + second * 30;
    // 5494C1 把自开始起的整个差值传入 43F720，而非进入最后阶段后的差值。
    for t in 3850..ms.min(3920) {
        scaled += 30 + (100 - 30) * t / 3920;
    }
    scaled / 100 + (ms - 3920).max(0)
}

impl Finale {
    /// 返回当前世界时刻和从场景计时中扣去的慢动作时长。
    pub(super) fn update(&mut self, wall: i32) -> (i32, u64) {
        let Some(start) = self.start else {
            return (wall, 0);
        };
        self.elapsed = wall.wrapping_sub(start).max(0);
        let game = battle_time(self.elapsed);
        (start.wrapping_add(game), (self.elapsed - game) as u64)
    }
}

impl combat::RoomCombat {
    /// 4C3940 将最后一击放到前景层，复用命中特效的世界投影、ANI 插值和结束回收。
    pub(super) fn advance_finale(&mut self, now: i32) {
        if self.finale.start.is_none()
            && let Some(position) = self.battle.final_strike(now)
        {
            self.finale.start = Some(now);
            self.finale.sound = true;
            self.battle.effects.push(HitEffect {
                position,
                mirrored: false,
                element_mask: 0,
                paths: [Some(STRIKE), None],
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 跨有符号时钟边界后仍按 549451、54945C、5494BA 切速，恢复时不追赶旧帧。
    #[test]
    fn final_clock() {
        let start = i32::MAX - 10;
        let mut clock = Finale {
            start: Some(start),
            ..Default::default()
        };
        for (ms, expected) in [
            (0, 0),
            (19, 0),
            (20, 1),
            (2100, 105),
            (3850, 630),
            (3920, 699),
            (6000, 2779),
        ] {
            let (now, lost) = clock.update(start.wrapping_add(ms));
            assert_eq!(now.wrapping_sub(start), expected);
            assert_eq!(lost, (ms - expected) as u64);
        }
    }
}
