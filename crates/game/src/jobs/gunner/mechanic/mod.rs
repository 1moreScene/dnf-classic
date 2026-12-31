//! 男神枪手的机械师与机械战神。
pub(crate) mod air;
pub(crate) mod awakening;
pub(super) mod gaebolg;
mod fighting_spirit;
pub(crate) mod commands;
pub(crate) mod gseries;
#[cfg(test)]
#[path = "mechanic_test.rs"]
pub(in crate::jobs) mod tests;

pub(crate) mod robots;
use crate::jobs::player::PlayerCharacter;

/// 6FD4A0 与 703920 共用 DD4D28 的十一项模板表；归属、队伍和存活由调用方分别检查。
pub(crate) fn is_robot(index: i32) -> bool {
    matches!(index,60002..=60004|60013..=60018|60025|60041)
}

pub(super) use crate::jobs::constants::gunner::ROBOTICS;

impl PlayerCharacter {
    /// 6736E0 只读取仍在持续的机械改良，返回力量、智力以便同队比较。
    pub(crate) fn robotics(&self, now: i32) -> Option<[i32; 4]> {
        let c = &self.runtime.common_skills;
        let values = c.robotics?;
        c.effect_clock(ROBOTICS, now)?;
        (!self.runtime.hp.dead).then_some(values)
    }
}
