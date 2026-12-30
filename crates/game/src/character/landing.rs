//! 77D4A0、756E50 使用相同受击阶段判据及同一命中名单的首次有效着地。
use std::collections::BTreeMap;

/// 只保留这次攻击命中的对象，禁止按范围搜索附近的其他倒地目标。
#[derive(Default)]
pub(crate) struct Landing<T: Default> {
    pub(crate) power: Option<T>,
    started: Option<i32>,
    targets: BTreeMap<[u16; 2], bool>,
}

impl<T: Default> Landing<T> {
    /// 7855BF、75EA69 真实命中才开始计时。已经在空中的目标必须先离开原有着地阶段。
    pub(crate) fn contact(&mut self, target: [u16; 2], landed: bool, height: i32, now: i32) {
        if self.power.is_some() {
            self.targets.insert(target, !landed || height <= 0);
            self.started.get_or_insert(now);
        }
    }
    /// 首次命中后的独立等待时间，避免下一房间或本次攻击结束后的旧物件再次出现。
    pub(crate) fn pending(&self, now: i32) -> bool {
        self.power.is_some() && self.started.is_some_and(|t| now.wrapping_sub(t) < 2000)
    }
    /// 781C40、75BAD0 的超时和就绪位由目标的状态驱动。整次攻击最多生成一枚。
    pub(crate) fn check(&mut self, target: [u16; 2], landed: bool, now: i32) -> Option<T> {
        if now.wrapping_sub(self.started?) >= 2000 {
            *self = Self::default();
            return None;
        }
        let ready = self.targets.get_mut(&target)?;
        if !landed {
            *ready = true;
            return None;
        }
        if !*ready {
            return None;
        }
        std::mem::take(self).power
    }
}
