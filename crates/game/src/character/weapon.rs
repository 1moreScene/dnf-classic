//! 4DCBD0 的返回值由职业解释。编号和名称见 CFC341..CFC543、9CB0FA..9CB116。

macro_rules! weapon_types {
    ($name:ident { $($(#[$doc:meta])* $variant:ident = $code:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[cfg_attr(feature = "probe", derive(serde::Deserialize, serde::Serialize))]
        #[cfg_attr(feature = "probe", serde(try_from = "i32", into = "i32"))]
        #[repr(u8)]
        pub enum $name {
            $($(#[$doc])* $variant = $code,)+
        }

        impl TryFrom<i32> for $name {
            type Error = &'static str;

            /// 拒绝空指针和越界编号，不能先截成字节再比较。
            fn try_from(value: i32) -> Result<Self, Self::Error> {
                match value {
                    $($code => Ok(Self::$variant),)+
                    _ => Err(concat!("invalid ", stringify!($name))),
                }
            }
        }

        impl From<$name> for i32 {
            /// 保留原始 EQU 子类型，供 SKL 列号和探针使用。
            fn from(value: $name) -> Self {
                value as i32
            }
        }

        impl $name {
            /// CHR 与职业动作表以原子类型为下标。
            pub const fn index(self) -> usize {
                self as usize
            }
        }
    };
}

weapon_types!(SwordmanWeapon {
    /// 短剑
    ShortSword = 0,
    /// 太刀
    Katana = 1,
    /// 钝器
    Blunt = 2,
    /// 巨剑
    GreatSword = 3,
    /// 剑。名称表保留此项，里鬼剑术没有对应动作。
    Sword = 4,
    /// 光剑
    LightSword = 5,
});
impl Default for SwordmanWeapon {
    /// 未绑定角色时沿用 CNSwordman 输入上下文的初始零值，穿戴数据另行安装。
    fn default() -> Self {
        Self::ShortSword
    }
}

weapon_types!(FighterWeapon {
    /// 手套
    Knuckle = 0,
    /// 臂铠
    Gauntlet = 1,
    /// 爪
    Claw = 2,
    /// 拳套
    BoxingGlove = 3,
    /// 钝器。名称表保留此项。
    Blunt = 4,
    /// 东方棍
    Tonfa = 5,
});
weapon_types!(GunnerWeapon {
    /// 左轮枪
    Revolver = 0,
    /// 自动手枪
    AutomaticPistol = 1,
    /// 步枪
    Rifle = 2,
    /// 手炮
    HandCannon = 3,
    /// 手弩
    Bowgun = 4,
});
weapon_types!(MageWeapon {
    /// 矛
    Spear = 0,
    /// 棍棒
    Pole = 1,
    /// 魔杖
    Wand = 2,
    /// 法杖
    Staff = 3,
    /// 扫把
    Broom = 4,
});
weapon_types!(PriestWeapon {
    /// 十字架
    Cross = 0,
    /// 念珠
    Rosary = 1,
    /// 图腾
    Totem = 2,
    /// 镰刀
    Scythe = 3,
    /// 战斧
    BattleAxe = 4,
});

/// 职业共用逻辑必须同时保留职业和子类型，男女神枪手共用枪械表。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponSubType {
    Swordman(SwordmanWeapon),
    Fighter(FighterWeapon),
    Gunner(GunnerWeapon),
    Mage(MageWeapon),
    Priest(PriestWeapon),
}

impl WeaponSubType {
    /// 按角色职业解释 +644 返回的有符号整数，未装入实例时无匹配。
    pub fn from_native(job: u8, value: i32) -> Option<Self> {
        use crate::jobs::constants::job;
        Some(match i32::from(job) {
            job::SWORDMAN => Self::Swordman(value.try_into().ok()?),
            job::FIGHTER => Self::Fighter(value.try_into().ok()?),
            job::GUNNER | job::AT_GUNNER => Self::Gunner(value.try_into().ok()?),
            job::MAGE => Self::Mage(value.try_into().ok()?),
            job::PRIEST => Self::Priest(value.try_into().ok()?),
            _ => return None,
        })
    }

    /// 返回原角色虚表 +644 的装备子类型。
    pub fn native_code(self) -> i32 {
        match self {
            Self::Swordman(w) => w.into(),
            Self::Fighter(w) => w.into(),
            Self::Gunner(w) => w.into(),
            Self::Mage(w) => w.into(),
            Self::Priest(w) => w.into(),
        }
    }
}
