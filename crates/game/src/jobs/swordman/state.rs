//! CNSwordman 已接入分派的专属状态和子状态；其它职业必须在自身模块声明枚举。
use crate::character::state::{JobState, numeric_substate};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum SwordmanState {
    Guard = 19,
    HardAttack = 20,
    TripleSlash = 22,
    DashAttackMultiHit = 29,
    UpperSlashAfter = 30,
    MomentarySlash = 23,
    AshenFork = 25,
    RapidMoveSlash = 39,
    NormalAttackSkill = 28,
    StandAloneWave = 34,
    ChargeCrash = 37,
    IllusionSlash = 40,
    MoonlightSlash = 42,
}
impl JobState for SwordmanState {
    /// 原 792D20 状态入口与 782170 技能允许分派的对应关系，仅在职业边界解码。
    fn from_native(value: i32) -> Option<Self> {
        [
            Self::Guard,
            Self::HardAttack,
            Self::TripleSlash,
            Self::DashAttackMultiHit,
            Self::UpperSlashAfter,
            Self::MomentarySlash,
            Self::AshenFork,
            Self::RapidMoveSlash,
            Self::NormalAttackSkill,
            Self::StandAloneWave,
            Self::ChargeCrash,
            Self::IllusionSlash,
            Self::MoonlightSlash,
        ]
        .into_iter()
        .find(|state| state.native_code() == value)
    }
    /// 原数字仅在报文和状态转换边界使用。
    fn native_code(self) -> i32 {
        self as i32
    }
}

numeric_substate!(MomentarySlashPhase, InputWindow, { InputWindow = 0 });
numeric_substate!(StandAloneWavePhase, InputWindow, { InputWindow = 0 });
numeric_substate!(IllusionSlashPhase, InputWindow, { InputWindow = 0 });
numeric_substate!(MoonlightSlashPhase,FirstInputWindow,{FirstInputWindow=0,SecondInputWindow=1});

// 原保护字段 +333C；与公共角色 +22B4 的当前攻击技能记录是两个独立字段。
numeric_substate!(SwordmanAttackState,Normal,{Normal=-1,UpperSlash=46,WeaponCombo=67});
impl SwordmanAttackState {
    /// 原状态二十八的参数边界；第一项是主体攻击下标，第二项写入职业攻击子状态。
    pub fn arguments(self, attack_index: i32) -> Vec<i32> {
        vec![attack_index, self.native_code()]
    }
}
