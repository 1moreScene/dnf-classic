//! 783362、5C6703 对同一目标按相同优先级分类，职业技能各自选择对应参数列。
use crate::{action::Key, character::runtime::CharacterRuntime};

/// A92、A96 共用对象 +B4 的类型标志。只读调用者传入的本体或属性来源快照。
#[derive(Clone, Copy)]
pub(crate) struct ObjectFlags(pub(crate) u32);

impl ObjectFlags {
    pub(crate) const ACTIVE: Self = Self(0x11);
    pub(crate) const CHARACTER: Self = Self(0x111);
    pub(crate) const MONSTER: Self = Self(0x211);

    /// A132 43E3D0 检查实际攻击来源自身是否为活动对象。所属角色的标志不能替代物件标志。
    #[allow(non_snake_case)]
    pub(crate) const fn isMeleeAttack(self) -> bool {
        self.isObjectType(Self::ACTIVE)
    }

    /// 4A5CA0 要求掩码的每一位都存在，角色和怪物都满足活动对象掩码。
    #[allow(non_snake_case)]
    pub(crate) const fn isObjectType(self, mask: Self) -> bool {
        self.0 & mask.0 == mask.0
    }
}

// 70A898 读取原生 12h 分类，和精英、领主分档独立。精英同样可能带此标记。
const HUMAN_ARMOR: usize = 0x12;

/// 被动对象攻击的实际受体。怪物查询完整类别表，角色读取碰撞对象类型位。
#[derive(Clone, Copy)]
pub(crate) enum HitTarget<'a> {
    Character(ObjectFlags),
    Monster(&'a [usize]),
}

/// 身体攻击同步回调的受体快照，不持有房间或角色引用。
pub(crate) struct BodyTarget {
    pub key: Key,
    pub at: [i32; 3],
    pub height: i32,
    pub kind: TargetKind,
    pub armor: bool,
}

impl CharacterRuntime {
    /// 角色和 APC 取当前双标识。死亡后不再产生可绑定的受体。
    pub(crate) fn body_target(&self) -> Option<BodyTarget> {
        if self.hp.dead {
            return None;
        }
        Some(BodyTarget {
            key: Key::Character(self.network_identity?),
            at: self.position(),
            height: self.height,
            kind: TargetKind::HumanArmor,
            armor: true,
        })
    }
}

/// 根据实际分类表查询，不能以优先级更高的目标类型反推标签不存在。
pub(crate) fn has_human_armor(categories: &[usize]) -> bool {
    categories.contains(&HUMAN_ARMOR)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TargetKind {
    Normal,
    Champion,
    Special,
    Boss,
    Hell,
    HumanArmor,
}

/// 6A83B0、470BD0 按 FECC90 检查实际目标。拥有多种标签仍只应用一次。
pub(crate) fn is_undead_devil_or_spirit(categories: &[usize]) -> bool {
    categories.iter().any(|c| matches!(*c, 7 | 8 | 9))
}

/// 501350 的 +630 只看模板编号。技能、绿名显示和服务端精英筛选共用。
pub fn named_monster(index: impl Into<u32>) -> bool {
    matches!(index.into(), 50000..=51000 | 56000..=60000)
}

/// 422DC0 读活动对象 +2268，怪物和 APC 的领主都返回真。
pub const fn is_boss(kind: u8) -> bool {
    matches!(kind, 3 | 8)
}

/// 503FF4 区分普通精英，包含 APC 对应类型。
pub const fn is_common_champion(kind: u8) -> bool {
    matches!(kind, 1 | 6)
}

/// 50402D、51052B 区分超级精英，包含 APC 对应类型。
pub const fn is_super_champion(kind: u8) -> bool {
    matches!(kind, 2 | 7)
}

/// 4A9920 读活动对象 +2268，两档精英均命中，独立于模板绿名和领主判断。
pub const fn is_champion(kind: u8) -> bool {
    is_common_champion(kind) || is_super_champion(kind)
}

/// 49565B 和 A4F5F9 只处理怪物本体的精英类型，APC 不装配怪物属性或精英血条。
pub const fn is_mob_champion(kind: u8) -> bool {
    matches!(kind, 1 | 2)
}

impl TargetKind {
    /// 63B805、5C9A4E 共用地狱怪物、+630、3/8、12h 标签的倍率优先级。
    pub(crate) fn slow_rate(self, armor: bool, rates: [f32; 3]) -> f32 {
        self.slow_rate_with(armor, |i| rates[i])
    }

    /// 70A898…70A932 在命中时只向技能实例请求实际命中的一列。
    pub(crate) fn slow_rate_with(self, armor: bool, mut get: impl FnMut(usize) -> f32) -> f32 {
        match self {
            Self::Hell | Self::Boss => get(1),
            Self::Special => get(0),
            _ if armor => get(2),
            _ => 1.,
        }
    }

    /// 501350 为 CNMonster 虚表 +630，比较的是怪物脚本编号而非房间分配的唯一编号。
    pub(crate) fn monster(index: u32, kind: u8, hell: bool, categories: &[usize]) -> Self {
        if hell {
            Self::Hell
        } else if named_monster(index) {
            Self::Special
        } else if is_boss(kind) {
            Self::Boss
        } else if is_champion(kind) {
            Self::Champion
        } else if has_human_armor(categories) {
            Self::HumanArmor
        } else {
            Self::Normal
        }
    }
}

#[cfg(test)]
#[path = "target_kind_test.rs"]
mod tests;
