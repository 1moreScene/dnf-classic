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

impl TargetKind {
    /// 63B805、5C9A4E 共用地狱怪物、+630、3/8、12h 标签的倍率优先级。
    pub(crate) fn slow_rate(self, armor: bool, rates: [f32; 3]) -> f32 {
        match self {
            Self::Hell | Self::Boss => rates[1],
            Self::Special => rates[0],
            _ if armor => rates[2],
            _ => 1.,
        }
    }

    /// 501350 为 CNMonster 虚表 +630，比较的是怪物脚本编号而非房间分配的唯一编号。
    pub(crate) fn monster(index: u32, kind: u8, hell: bool, categories: &[usize]) -> Self {
        if hell {
            Self::Hell
        } else if matches!(index,50000..=51000|56000..=60000) {
            Self::Special
        } else if matches!(kind, 3 | 8) {
            Self::Boss
        } else if matches!(kind, 1 | 2 | 6 | 7) {
            Self::Champion
        } else if categories.contains(&18) {
            Self::HumanArmor
        } else {
            Self::Normal
        }
    }
}
