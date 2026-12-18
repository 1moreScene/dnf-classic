//! 公共角色状态及子状态；数字只在原数据/报文边界转换，职业状态由各职业枚举解释。

/// 职业模块必须提供自己的状态枚举；公共角色层不能按某个职业的数值解释职业动作。
pub trait JobState: Copy {
    /// 在所属职业的数据边界解码；尚未实现或尚未证实的状态返回 None。
    fn from_native(value: i32) -> Option<Self>;
    /// 仅供状态报文和原参数边界编码。
    fn native_code(self) -> i32;
}
/// 无职业附加状态的公共机制测试使用空枚举，实际职业不能用数值别名代替自己的枚举。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoJobState {}
impl JobState for NoJobState {
    /// 公共层不解释任何职业专属状态。
    fn from_native(_: i32) -> Option<Self> {
        None
    }
    /// 空枚举没有可编码实例。
    fn native_code(self) -> i32 {
        match self {}
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharacterState {
    Standing,
    SittingMotion,
    SittingHold,
    Knockback,
    Damage,
    Dead,
    Jump,
    JumpAttack,
    NormalAttack,
    Down,
    Casting,
    Running,
    DashAttack,
    PickUp,
    Buff,
    QuickStanding,
    /// 不属于公共状态的原值仅作为职业转换边界保存，公共业务不得数值匹配此载荷。
    JobSpecific(i32),
}
impl CharacterState {
    /// 原 4CA0D0 的公共状态分派；状态一使用 sit motion，步行仍属于 Standing。
    pub const fn from_native(value: i32) -> Self {
        match value {
            0 => Self::Standing,
            1 => Self::SittingMotion,
            2 => Self::SittingHold,
            3 => Self::Knockback,
            4 => Self::Damage,
            5 => Self::Dead,
            6 => Self::Jump,
            7 => Self::JumpAttack,
            8 => Self::NormalAttack,
            9 => Self::Down,
            10 => Self::Casting,
            11 => Self::Running,
            12 => Self::DashAttack,
            13 => Self::PickUp,
            14 => Self::Buff,
            15 => Self::QuickStanding,
            value => Self::JobSpecific(value),
        }
    }
    /// 仅在原参数、存档及协议边界恢复原整数，不能在动作业务中用数值比较。
    pub const fn native_code(self) -> i32 {
        match self {
            Self::Standing => 0,
            Self::SittingMotion => 1,
            Self::SittingHold => 2,
            Self::Knockback => 3,
            Self::Damage => 4,
            Self::Dead => 5,
            Self::Jump => 6,
            Self::JumpAttack => 7,
            Self::NormalAttack => 8,
            Self::Down => 9,
            Self::Casting => 10,
            Self::Running => 11,
            Self::DashAttack => 12,
            Self::PickUp => 13,
            Self::Buff => 14,
            Self::QuickStanding => 15,
            Self::JobSpecific(value) => value,
        }
    }
    /// 职业入口显式选择所属枚举解码，公共状态不会错误转成另一职业的技能。
    pub fn job<J: JobState>(self) -> Option<J> {
        match self {
            Self::JobSpecific(value) => J::from_native(value),
            _ => None,
        }
    }
    /// 职业发起状态请求时传自己的枚举，禁止在调用点直接填写职业状态编号。
    pub fn for_job(state: impl JobState) -> Self {
        Self::JobSpecific(state.native_code())
    }
}
/// 为已经核对的子状态建立枚举和数值转换，未证实值只在边界保留，不编造语义。
macro_rules! numeric_substate {
    ($name:ident,$default:ident,{$($variant:ident=$value:literal),+$(,)?})=>{
        #[derive(Clone,Copy,Debug,PartialEq,Eq)]
        pub enum $name {$($variant,)+ Unrecognized(i32)}
        impl $name {
            /// 解码原数据；所有业务分支使用具名变体。
            pub const fn from_native(value:i32)->Self {match value {$($value=>Self::$variant,)+value=>Self::Unrecognized(value)}}
            /// 仅在原参数及协议边界编码。
            pub const fn native_code(self)->i32 {match self {$(Self::$variant=>$value,)+Self::Unrecognized(value)=>value}}
        }
        impl Default for $name {
            /// 构造调用方的初始可表达状态；实际角色初始化仍由所属构造器提供。
            fn default()->Self {Self::$default}
        }

    }
}
pub(crate) use numeric_substate;

numeric_substate!(JumpPhase,Preparing,{Preparing=0,Airborne=1,Landing=2});
numeric_substate!(JumpMode,Normal,{Normal=0,Alternate=1});
numeric_substate!(DamagePhase,Impact,{Impact=0,Motion=1,Recovery=2});
numeric_substate!(CastingPhase,Preparing,{Preparing=0,Casting=1,Recovery=2});
numeric_substate!(CastingStyle, Normal, { Normal = 0, Throw = 1, Set = 2 });
numeric_substate!(PauseKind,None,{None=0,Partial=1,Full=2});
numeric_substate!(GravityMode,Explicit,{Explicit=0,Fixed=1,WeightAdjusted=2});
impl JumpMode {
    /// 原 4CA0D0 将跳跃模式参数按非零归一化。
    pub const fn from_flag(alternate: bool) -> Self {
        if alternate {
            Self::Alternate
        } else {
            Self::Normal
        }
    }
}
impl JumpPhase {
    /// 在状态参数边界编码原三项跳跃参数，调用者不硬编码阶段编号。
    pub fn arguments(self, mode: JumpMode, power: i32) -> Vec<i32> {
        vec![self.native_code(), mode.native_code(), power]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct JumpArguments {
    pub phase: JumpPhase,
    pub mode: JumpMode,
    pub power: Option<i32>,
    pub starting_frame: Option<i32>,
}
impl JumpArguments {
    /// 原跳跃状态参数边界：先转成枚举再交给业务分派，缺失参数明确诊断。
    pub fn from_native(values: &[i32]) -> anyhow::Result<Self> {
        anyhow::ensure!(values.len() >= 2, "native jump arguments missing");
        let phase = JumpPhase::from_native(values[0]);
        let power = values.get(2).copied();
        anyhow::ensure!(
            phase != JumpPhase::Airborne || power.is_some(),
            "native jump power missing"
        );
        Ok(Self {
            phase,
            mode: JumpMode::from_flag(values[1] != 0),
            power,
            starting_frame: values.get(3).copied(),
        })
    }
}
