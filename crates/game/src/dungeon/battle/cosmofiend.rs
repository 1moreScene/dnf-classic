//! 7C4733…7C47F3 的四种宇宙恶魔。公共状态回调与 CNSuperArmor 共用现有受击、描边和音频消费者。
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    CNBraze,
    CNVapor,
    CNOvergrowth,
    CNDarkSteel,
}

impl Kind {
    /// 原工厂的两个编号共用同一派生构造器；声明域来自 noirpera-native.json 的实参记录。
    pub(super) fn from_index(index: u16) -> Option<Self> {
        match index {
            1050 | 61425 => Some(Self::CNBraze),
            1051 | 61426 => Some(Self::CNVapor),
            1052 | 61427 => Some(Self::CNOvergrowth),
            1053 | 61428 => Some(Self::CNDarkSteel),
            _ => None,
        }
    }
}

/// 86F1C0 固定使用 D2AE78/D2AE74；基值先存 f32，最大 HP 保持整数到 x87 乘法。
pub(super) fn target_regeneration(base: i32, maximum: i32) -> [i32; 2] {
    [0.15_f32, 0.60_f32].map(|rate|crate::numeric::truncate_i32(
        f64::from(base as f32) + f64::from(maximum) * f64::from(rate)))
}

impl Monster {
    /// 86EEB0 经 +17C 初始化时播放 HM_LAUGH，不由首帧 Tick 重复触发。
    pub(super) fn init_cosmofiend_feedback(&mut self) {
        if Kind::from_index(self.info.monster_index).is_some() {
            self.native.sounds.push("HM_LAUGH");
            // 8717FD、8718CD、871F14 只处理自身登记。独立于视野首次发现时的 15%。
            self.request_speech(25, None, false);
        }
    }

    /// 86EF70 先调用 50EF20，再比较前后状态。E7DA1C 的原文本确为 HM_ATK。
    pub(super) fn enter_cosmofiend_feedback(&mut self, previous: State) {
        if Kind::from_index(self.info.monster_index).is_none() { return; }
        if self.state == State::Damage && previous != State::Damage {
            self.native.sounds.push("HM_ATK");
        } else if self.state == State::Down {
            self.native.sounds.push("HM_DIE");
        }
    }

    /// 870CF0 在状态八安装 CNSuperArmor，退出状态八撤销。+38 为零，不画或生成角色技能霸体附件。
    pub(super) fn cosmofiend_armor(&self) -> bool {
        Kind::from_index(self.info.monster_index) == Some(Kind::CNVapor)
            && matches!(self.state, State::Attack(_))
    }
}
