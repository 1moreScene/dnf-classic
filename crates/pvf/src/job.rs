//! skill/skilllist.lst 与 CHR 共用的职业编号。

/// 鬼剑士
pub const SWORDMAN: i32 = 0;

/// 格斗家
pub const FIGHTER: i32 = 1;

/// 男神枪手
pub const GUNNER: i32 = 2;

/// 魔法师
pub const MAGE: i32 = 3;

/// 圣职者
pub const PRIEST: i32 = 4;

/// 女神枪手
pub const AT_GUNNER: i32 = 5;

/// 4E2FA0 和 89C230 的公共职业号，不随可选职业数量改变。
pub const COMMON: i32 = 6;

/// CHR 与 EQU 的职业标签。以原号写入各槽，不能依赖声明顺序。
pub const JOBS: [&str; 6] = {
    let mut names = [""; 6];
    names[SWORDMAN as usize] = "[swordman]";
    names[FIGHTER as usize] = "[fighter]";
    names[GUNNER as usize] = "[gunner]";
    names[MAGE as usize] = "[mage]";
    names[PRIEST as usize] = "[priest]";
    names[AT_GUNNER as usize] = "[at gunner]";
    names
};

/// 按角色的实际职业表校验，排除技能修正使用的公共职业。
pub const fn playable(id: u8) -> bool {
    (id as usize) < JOBS.len()
}

/// 男女神枪手在部分资料表共用同一族，职业本身的技能和动作仍分别读取。
pub const fn is_gunner(id: i32) -> bool {
    matches!(id, GUNNER | AT_GUNNER)
}

// getGrowType 返回职业内的转职号。两个枪手职业共用这组转职编号。
pub mod swordman {
    /// 剑魂
    pub const WEAPON_MASTER: u8 = 1;
    /// 鬼泣
    pub const SOUL_BENDER: u8 = 2;
    /// 狂战士
    pub const BERSERKER: u8 = 3;
    /// 阿修罗
    pub const ASURA: u8 = 4;
}
pub mod fighter {
    /// 气功师
    pub const NEN_MASTER: u8 = 1;
    /// 散打
    pub const STRIKER: u8 = 2;
    /// 街霸
    pub const BRAWLER: u8 = 3;
    /// 柔道家
    pub const GRAPPLER: u8 = 4;
}
pub mod gunner {
    /// 漫游枪手
    pub const RANGER: u8 = 1;
    /// 枪炮师
    pub const LAUNCHER: u8 = 2;
    /// 机械师
    pub const MECHANIC: u8 = 3;
    /// 弹药专家
    pub const SPITFIRE: u8 = 4;
}
pub mod mage {
    /// 元素师
    pub const ELEMENTAL_MASTER: u8 = 1;
    /// 召唤师
    pub const SUMMONER: u8 = 2;
    /// 战斗法师
    pub const BATTLE_MAGE: u8 = 3;
    /// 魔道学者
    pub const WITCH: u8 = 4;
}
pub mod priest {
    /// 圣骑士
    pub const CRUSADER: u8 = 1;
    /// 蓝拳圣使
    pub const MONK: u8 = 2;
    /// 驱魔师
    pub const EXORCIST: u8 = 3;
}
