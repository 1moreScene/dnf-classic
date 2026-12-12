//! 可选 Python 验证探针的数值适配；生产角色状态模块不依赖序列化或 JSON。
use crate::character::state::{
    CastingPhase, CastingStyle, CharacterState, DamagePhase, GravityMode, JumpMode, JumpPhase,
    PauseKind,
};
use crate::jobs::swordman::state::{
    IllusionSlashPhase, MomentarySlashPhase, MoonlightSlashPhase, StandAloneWavePhase,
    SwordmanAttackState,
};

/// 为探针的原整数输入/输出提供适配；不参与任何状态判定或运行时协议编码。
macro_rules! state_probe {
    ($($state:ty),+$(,)?)=>{$(
        impl serde::Serialize for $state {
            /// 测试报告保留原值，以便与独立执行的原机器码比较。
            fn serialize<S:serde::Serializer>(&self,serializer:S)->Result<S::Ok,S::Error> {serializer.serialize_i32(self.native_code())}
        }
        impl<'de> serde::Deserialize<'de> for $state {
            /// 只有探针构建可从外部用例转换，生产输入不经过此适配。
            fn deserialize<D:serde::Deserializer<'de>>(deserializer:D)->Result<Self,D::Error> {Ok(Self::from_native(<i32 as serde::Deserialize>::deserialize(deserializer)?))}
        }
    )+}
}
state_probe!(
    CharacterState,
    JumpPhase,
    JumpMode,
    DamagePhase,
    CastingPhase,
    CastingStyle,
    PauseKind,
    GravityMode,
    MomentarySlashPhase,
    StandAloneWavePhase,
    IllusionSlashPhase,
    MoonlightSlashPhase,
    SwordmanAttackState
);
