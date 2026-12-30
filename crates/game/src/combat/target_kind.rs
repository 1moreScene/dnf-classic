//! 783362、5C6703 对同一目标按相同优先级分类，职业技能各自选择对应参数列。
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
        } else if categories.contains(&18) {
            Self::HumanArmor
        } else {
            Self::Normal
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 对照原 422DC0、4A9920 的全部通知字节，另查精英分档和仅限 MOB 的入口。
    #[test]
    fn monster_type_predicates() {
        let data: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../docs/resources/evidence/monster-overhead.json"
        ))
        .unwrap();
        for kind in 0..=u8::MAX {
            let in_group = |key: &str| {
                data["types"][key]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v == &kind)
            };
            assert_eq!(is_boss(kind), in_group("boss"));
            assert_eq!(is_champion(kind), in_group("champion"));
            assert_eq!(is_common_champion(kind), matches!(kind, 1 | 6));
            assert_eq!(is_super_champion(kind), matches!(kind, 2 | 7));
            assert_eq!(is_mob_champion(kind), matches!(kind, 1 | 2));
        }
    }
}
