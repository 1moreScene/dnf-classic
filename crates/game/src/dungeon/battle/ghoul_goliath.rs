//! 7E5440、7DD600 在 50B180 后选择同一套 +22DC AI 模式。
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Class {
    CNGhoul,
    CNIncompleteGoliath,
}

impl Class {
    /// 7E5440 及调用它的子类共用站立后的模式，起身由构造参数单独决定。
    pub(super) fn load(index: u16) -> Option<Self> {
        match index {
            _ if native_rtti::ghoul(index) => Some(Self::CNGhoul),
            _ if native_rtti::abom(index) => Some(Self::CNIncompleteGoliath),
            _ => None,
        }
    }
}

/// 原派生分支在读取公共基础转移后的模式上继续判断，只有食尸鬼的 4/5 切换消耗随机数。
pub(super) fn transition(
    class: Class,
    mode: i32,
    target: bool,
    controlled: bool,
    mut draw: impl FnMut() -> u32,
) -> Option<i32> {
    match (class, mode, target) {
        (_, 4 | 5, false) => Some(13),
        (Class::CNGhoul, 4 | 5, true) if controlled => {
            ((draw() as i32).wrapping_rem(100) < 10).then_some(if mode == 4 { 5 } else { 4 })
        }
        (Class::CNGhoul, 13..=15, true) => Some(4),
        (Class::CNIncompleteGoliath, 4 | 13..=15, true) => Some(5),
        _ => None,
    }
}

impl Monster {
    /// 先运行公共 +60C 基础状态，再按原派生策略提交 +618；移动仍由公共模式消费者执行。
    pub(super) fn advance_ghoul_goliath_ai(
        &mut self,
        target: bool,
        now: i32,
        draw: impl FnMut() -> u32,
    ) -> Result<()> {
        let Some(class) = Class::load(self.info.monster_index) else {
            return Ok(());
        };
        self.advance_native_ai_mode_base(target, now)?;
        // 7E5EB0 先经 7E5440，再做 2% 与 501530 两次独立抽取。
        if self.info.monster_index == 50034 {
            self.request_etc_choice(0, 1, Some(2), true); // 7E5ED5
        }
        if self.native_ai_mode.mode == 0 {
            return self.initialize_native_ai_mode(now);
        }
        if let Some(mode) = transition(class, self.native_ai_mode.mode, target, true, draw) {
            self.change_native_ai_mode(mode, now)?;
        }
        Ok(())
    }

    /// 7DC400 在公共状态切换后播放受击反馈；同状态重入也保留该原回调。
    pub(super) fn enter_incomplete_goliath(&mut self) {
        if self.info.monster_index==413
            && self.state == State::Damage
        {
            self.native.sounds.push("HAMMER_KING_CRASH");
        }
    }
}
