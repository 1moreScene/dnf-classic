//! CNSwordman 已接入分派的专属状态和子状态；其它职业必须在自身模块声明枚举。

use crate::character::state::{JobState, numeric_substate};
use crate::jobs::constants::swordman as skill_id;

// 邪光斩在准备结束后可能跳过蓄力，直接出手。
numeric_substate!(GrandWavePhase, Preparing, {
    Preparing = 0,
    Charging = 1,
    Release = 2,
});

// 792D20、782170 的显式编号同时用于状态转换和报文。
crate::jobs::basic::job_state! {
    pub enum SwordmanState {
        Guard = 19,
        HardAttack = 20,
        HitBack = 21,
        TripleSlash = 22,
        DashAttackMultiHit = 29,
        UpperSlashAfter = 30,
        MomentarySlash = 23,
        Wave = 24,
        BloodLust = 26,
        GrandWave = 27,
        ReflectGuard = 38,
        ShockWaveArea = 31,
        WaveSpinAreaBomb = 41,
        AshenFork = 25,
        RapidMoveSlash = 39,
        NormalAttackSkill = 28,
        StandAloneWave = 34,
        VaneSlash = 32,
        GhostStepSlash = 33,
        Kalla = 44,
        Blache = 50,
        GoreCross = 35,
        HopSmash = 36,
        ChargeCrash = 37,
        IllusionSlash = 40,
        MoonlightSlash = 42,
        BloodyRave = 43,
        OutRageBreak = 45,
        HellbenterFinish = 46,
        HundredSwordReady = 47,
        HundredSwordMove = 48,
        HundredSwordFinish = 49,
        WaveEye = 51,
        WaveEyeClaw = 52,
        WaveEyeWing = 53,
        WaveEyeSpear = 54,
    }
}

#[cfg(test)]
#[path = "state_test.rs"]
mod tests;

numeric_substate!(MomentarySlashPhase, InputWindow, { InputWindow = 0, FollowUp = 1 });
numeric_substate!(StandAloneWavePhase, InputWindow, { InputWindow = 0, Slash = 1 });
numeric_substate!(IllusionSlashPhase, InputWindow, { InputWindow = 0, Finish = 1 });
numeric_substate!(MoonlightSlashPhase,FirstInputWindow,{FirstInputWindow=0,SecondInputWindow=1,FullMoon=2});

// 原保护字段 +333C；与公共角色 +22B4 的当前攻击技能记录是两个独立字段。
numeric_substate!(SwordmanAttackState, Normal, {
    Normal = -1,
    UpperSlash = skill_id::UPPER_SLASH,
    WeaponCombo = skill_id::WEAPON_COMBO,
});
impl SwordmanAttackState {
    /// 原状态二十八的参数边界；第一项是主体攻击下标，第二项写入职业攻击子状态。
    pub fn arguments(self, attack_index: i32) -> Vec<i32> {
        vec![attack_index, self.native_code()]
    }
}
