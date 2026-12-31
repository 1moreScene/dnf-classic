//! 43FB80 的 agetype 属于当前客户端。怪物、角色、接收到的物件共享同一分级。
use std::collections::BTreeSet;

/// 40C94F 先写 2，连接频道后 423B41 按 userAge 和频道组重新赋值。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum AgeType {
    Normal = 0,
    Adult = 1,
    #[default]
    Teen = 2,
}

impl AgeType {
    /// 本地 Citris60-1.1.0-full 内部 launch_citris 的 402123 格式串，第 8 项为 userAge。
    pub const CITRIS_USER_AGE: i32 = 20;

    /// 43FE20 的有符号比较，年龄不足 15、15..17、18 以上分成三档。
    pub const fn from_user_age(age: i32) -> Self {
        match age {
            ..15 => Self::Teen,
            15..18 => Self::Normal,
            _ => Self::Adult,
        }
    }

    /// 423A88、B0BD5C 经 4392A0 将 ID 转为小写。测试账号和轻量服务器优先于年龄。
    pub fn for_channel(
        user_age: i32,
        account: &str,
        group: u8,
        light_servers: &BTreeSet<i32>,
    ) -> Self {
        if light_servers.contains(&i32::from(group))
            || ["testman111", "dnftest248", "dnftest249", "dnftest250"]
                .iter()
                .any(|id| account.eq_ignore_ascii_case(id))
        {
            Self::Teen
        } else {
            Self::from_user_age(user_age)
        }
    }

    /// 423B46..423B70 交给 BC92A0 的两字符资源变体；空串清除上个频道的变体。
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Normal => "18",
            Self::Adult => "",
            Self::Teen => "TN",
        }
    }
}

#[cfg(test)]
include!("age_type_test.rs");
