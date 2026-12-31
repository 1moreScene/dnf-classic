//! 角色职业及其实际持有的动作实例。职业号、武器子类型与运行时状态各有自己的用途。
use super::{BasicJob, Gunner, Swordman};
use crate::{
    character::runtime::CharacterRuntime,
    jobs::{common::BuffCaster, fighter::Fighter, mage::native::Mage, priest},
};
use anyhow::Result;

/// 一名角色只持有本职业的主体。鬼剑士的武器与连段记录在 Swordman 内，
/// 其他职业按需借用共用的起手动作表。圣职者各转职动作保存在 priest::Actions 中。
pub(in crate::jobs) enum Profession {
    Swordman(Box<Swordman>),
    Fighter(Box<Fighter>),
    Gunner(Box<Gunner>),
    Mage(Box<Mage>),
    Priest,
    AtGunner(Box<Gunner>),
}

impl Profession {
    /// 仅供需要共用起手动作的入口选择静态表，鬼剑士使用自身的上挑与武器连段。
    pub(super) fn basic_job(&self) -> Option<BasicJob> {
        Some(match self {
            Self::Swordman(_) => return None,
            Self::Fighter(_) => BasicJob::Fighter,
            Self::Gunner(_) => BasicJob::Gunner,
            Self::Mage(_) => BasicJob::Mage,
            Self::Priest => BasicJob::Priest,
            Self::AtGunner(_) => BasicJob::AtGunner,
        })
    }

    /// 装载后的运行时实例决定技能表，换装与模式切换不改变职业。
    pub(super) fn native_code(&self) -> i32 {
        use crate::jobs::constants::job;
        match self {
            Self::Swordman(_) => job::SWORDMAN,
            Self::Fighter(_) => job::FIGHTER,
            Self::Gunner(_) => job::GUNNER,
            Self::Mage(_) => job::MAGE,
            Self::Priest => job::PRIEST,
            Self::AtGunner(_) => job::AT_GUNNER,
        }
    }

    /// 男女神枪手共用动作实现，分别使用自己的 CHR 与 SKL 表。
    pub(in crate::jobs) fn gunner_job(&self) -> Option<BasicJob> {
        self.basic_job().filter(|job| job.gunner())
    }

    /// 读取角色实际持有的格斗动作。
    pub(in crate::jobs) fn fighter(&self) -> Option<&Fighter> {
        if let Self::Fighter(f) = self { Some(f) } else { None }
    }

    /// 独立借用格斗动作，允许同时更新本体或物件。
    pub(in crate::jobs) fn fighter_mut(&mut self) -> Option<&mut Fighter> {
        if let Self::Fighter(f) = self { Some(f) } else { None }
    }

    /// 读取施法与召唤状态。
    pub(in crate::jobs) fn mage(&self) -> Option<&Mage> {
        if let Self::Mage(m) = self { Some(m) } else { None }
    }

    /// 独立借用魔法师主体，附层和召唤物仍保留各自的寿命。
    pub(in crate::jobs) fn mage_mut(&mut self) -> Option<&mut Mage> {
        if let Self::Mage(m) = self { Some(m) } else { None }
    }

    /// 男女神枪手共用射击动作的只读查询。
    pub(in crate::jobs) fn gunner(&self) -> Option<&Gunner> {
        match self {
            Self::Gunner(g) | Self::AtGunner(g) => Some(g),
            _ => None,
        }
    }

    /// 男女神枪手共用射击动作的可写查询。
    pub(in crate::jobs) fn gunner_mut(&mut self) -> Option<&mut Gunner> {
        match self {
            Self::Gunner(g) | Self::AtGunner(g) => Some(g),
            _ => None,
        }
    }

    /// 进入与退出只借用本职业的增益执行器。
    pub(super) fn buff_caster<'a>(&'a mut self, priest: &'a priest::Actions) -> BuffCaster<'a> {
        match self {
            Self::Swordman(_) => BuffCaster::Swordman,
            Self::Fighter(f) => BuffCaster::Fighter(Some(f)),
            Self::Mage(m) => BuffCaster::Mage(Some(&mut m.buffs)),
            Self::Priest => BuffCaster::Priest(priest.exorcist.as_deref()),
            Self::Gunner(_) => BuffCaster::Gunner(BasicJob::Gunner),
            Self::AtGunner(_) => BuffCaster::Gunner(BasicJob::AtGunner),
        }
    }

    /// 职业刷新只修改本实例的输入集合。
    pub(super) fn refresh(&self, r: &mut CharacterRuntime) -> Result<()> {
        match self {
            Self::Swordman(s) => r.refresh_availability(&s.job),
            Self::Fighter(_) => BasicJob::Fighter.refresh(r),
            Self::Mage(_) => BasicJob::Mage.refresh(r),
            Self::Priest => BasicJob::Priest.refresh(r),
            Self::Gunner(_) => BasicJob::Gunner.refresh(r),
            Self::AtGunner(_) => BasicJob::AtGunner.refresh(r),
        }
    }
}
