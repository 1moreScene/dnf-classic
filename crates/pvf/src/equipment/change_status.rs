//! CNChangeStatus 的能力编号，按 8D01B0、8D718A、92B1A0 的读取及 5B0470、5B1740、A42BD0 的消费者核对。
//! 同名标签可能因入口不同而落在不同项，按原入口选择。未列出的编号不推断其含义。

/// 力量（physical attack）
pub const STRENGTH: i32 = 0;

/// 智力（magical attack）
pub const INTELLIGENCE: i32 = 1;

/// 精神（magical defense）
pub const SPIRIT: i32 = 2;

/// 体力（physical defense）
pub const VITALITY: i32 = 3;

/// 物理攻击力（equipment physical attack）
pub const PHYSICAL_ATTACK: i32 = 4;

/// 物理防御力（equipment physical defense）
pub const PHYSICAL_DEFENSE: i32 = 5;

/// 物理攻击加成百分数
pub const PHYSICAL_ATTACK_BONUS: i32 = 6;

/// 魔法攻击加成百分数
pub const MAGICAL_ATTACK_BONUS: i32 = 7;

/// 跳跃力
pub const JUMP_POWER: i32 = 8;

/// 与跳跃力共用图标的另一项，仅核实选帧
pub const JUMP_POWER_ICON: i32 = 9;

/// 攻击速度
pub const ATTACK_SPEED: i32 = 10;

/// 移动速度
pub const MOVE_SPEED: i32 = 11;

/// 施放速度
pub const CAST_SPEED: i32 = 12;

/// HP 最大值
pub const HP_MAX: i32 = 13;

/// HP 恢复率
pub const HP_REGEN: i32 = 14;

/// 物理暴击率
pub const PHYSICAL_CRITICAL: i32 = 15;

/// 魔法暴击率
pub const MAGICAL_CRITICAL: i32 = 16;

/// 物理背击暴击率
pub const PHYSICAL_BACK_CRITICAL: i32 = 17;

/// 魔法背击暴击率
pub const MAGICAL_BACK_CRITICAL: i32 = 18;

/// 火属性抗性
pub const FIRE_RESISTANCE: i32 = 20;

/// 冰属性抗性
pub const WATER_RESISTANCE: i32 = 21;

/// 暗属性抗性
pub const DARK_RESISTANCE: i32 = 22;

/// 光属性抗性
pub const LIGHT_RESISTANCE: i32 = 23;

/// 所有属性抗性
pub const ALL_ELEMENT_RESISTANCE: i32 = 24;

/// 5B0610 抵消角色的四项元素抗性基值和倍率。
pub const CANCEL_ELEMENT_RESISTANCE: i32 = 25;

/// 所有异常状态抗性
pub const ALL_ACTIVE_STATUS_RESISTANCE: i32 = 26;

/// 回避率
pub const STUCK_RESISTANCE: i32 = 27;

/// 背击回避
pub const BACK_STUCK: i32 = 28;

/// MP 恢复率
pub const MP_REGEN: i32 = 29;

/// 5B10C2 的 +358 额外速度倍率，独立于攻速和硬直
pub const EXTRA_SPEED_RATE: i32 = 30;

/// 魔法攻击力（equipment magical attack）
pub const MAGICAL_ATTACK: i32 = 31;

/// 魔法防御力（equipment magical defense）
pub const MAGICAL_DEFENSE: i32 = 32;

/// 攻击时的未命中值，显示命中率时取反
pub const STUCK: i32 = 33;

/// 硬直
pub const HIT_RECOVERY: i32 = 34;

/// 5B1740 安装攻击资料时的攻击方命中停顿倍率
pub const HIT_DELAY_RATE_DAMAGER: i32 = 35;

/// 地下城通关经验
pub const DUNGEON_CLEAR_EXP: i32 = 38;

/// 抗魔值增益图标
pub const EXORCISM_BONUS: i32 = 39;

/// 抗魔值减益图标
pub const EXORCISM_PENALTY: i32 = 40;

/// 僵直度
pub const RIGIDITY: i32 = 41;

/// 火属性强化
pub const FIRE_ATTACK: i32 = 42;

/// 冰属性强化
pub const WATER_ATTACK: i32 = 43;

/// 暗属性强化
pub const DARK_ATTACK: i32 = 44;

/// 光属性强化
pub const LIGHT_ATTACK: i32 = 45;

/// 所有属性强化
pub const ALL_ELEMENT_ATTACK: i32 = 46;

/// MP 最大值
pub const MP_MAX: i32 = 48;

/// 冷却时间
pub const COOL_TIME: i32 = 49;

/// 8D01B0、8D718A 未命中的原返回值
pub const INVALID: i32 = 50;
