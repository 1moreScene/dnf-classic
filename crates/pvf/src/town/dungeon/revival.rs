//! DungeonAdmissionAndMonsters 和 DungeonSessionState.RevivalAllowed 的复活币额度。
use super::{DungeonScript, Parameter};

impl DungeonScript {
    /// 同名标签取最后一条。-1 和缺省均表示不限，零表示不能使用。
    fn revival_limit(&self, tag: &str) -> Option<u32> {
        let (_, Parameter::Integer(value)) =
            self.parameters.iter().rev().find(|(k, _)| k == tag)?
        else {
            return None;
        };
        (*value).try_into().ok()
    }

    /// 深渊开启至最后一波清空前，两种全队上限同时生效，共用已成功复活的总次数。
    pub fn coin_limit(&self, hell_pending: bool) -> Option<u32> {
        let regular = self.revival_limit("[coin limit]");
        if hell_pending && let Some(hell) = self.revival_limit("[hell coin limit]") {
            return Some(regular.map_or(hell, |n| n.min(hell)));
        }
        regular
    }

    /// 个人额度由付款者使用，为队友付款也消耗本人的额度。
    pub fn character_coin_limit(&self) -> Option<u32> {
        self.revival_limit("[character coin limit]")
    }

    /// 计算本局还可付款的次数，独立于背包余额。没有次数限制时返回空值。
    pub fn remaining_coins(&self, hell_pending: bool, revivals: u32, paid: u32) -> Option<u32> {
        // 429ED4、955305、A9FF27 和 A47485。塔内模块 10 跳过本人和队友的复活币入口。
        if !self.tower_maps.is_empty() {
            return Some(0);
        }
        let team = self
            .coin_limit(hell_pending)
            .map(|v| v.saturating_sub(revivals));
        let personal = self.character_coin_limit().map(|v| v.saturating_sub(paid));
        team.into_iter().chain(personal).min()
    }

    /// RevivalHandler 在最后一个在场成员阵亡时开始倒计时，楼层地图使用较短期限。
    pub fn revival_timeout_ms(&self) -> u64 {
        if self.tower_maps.is_empty() {
            10_000
        } else {
            5_000
        }
    }
}

#[cfg(test)]
#[path = "revival_test.rs"]
mod tests;
