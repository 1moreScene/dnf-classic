//! 60DFF0 共用构造和 636210 模板编号解码。
use super::*;
use crate::character::active_status::ActiveStatus;

#[derive(Clone, Copy)]
pub struct Fairy {
    pub group: bool,
    size: usize,
    kind: u32,
}
pub enum Effect {
    Restore { hp: bool, mp: bool, divisor: i32 },
    Buff(&'static str, i32),
    Status(ActiveStatus, i32),
}
impl Fairy {
    /// 工厂只登记每组的三档单人和三档全队模板。
    pub fn from_index(id: u32) -> Option<Self> {
        if !(20..=26).contains(&(id / 100)) || !matches!(id%100,0..=2|10..=12) {
            return None;
        }
        Some(Self {
            group: id % 100 >= 10,
            size: (id % 10) as usize,
            kind: id / 100,
        })
    }
    /// 636210 只对主体和第一层应用倍率。
    pub fn scale(self) -> f32 {
        [0.7, 1., 1.3][self.size]
    }
    /// 636E40 至 6373E0 的吸收声音。
    pub(super) fn sound(self) -> &'static str {
        match self.kind {
            21 => "TINGKERBELL_MP_ABSORB",
            22 => "TINGKERBELL_ALL_ABSORB",
            _ => "TINGKERBELL_HP_ABSORB",
        }
    }
    /// 6359C0、636680、635ED0、637670、637770 分别读取上限除数、时长或异常等级。
    pub fn effect(self, data: &[i32]) -> Result<Effect> {
        Ok(match self.kind {
            20..=22 => Effect::Restore {
                hp: self.kind != 21,
                mp: self.kind != 20,
                divisor: [3, 2, 1][self.size],
            },
            23 | 24 => Effect::Buff(
                if self.kind == 23 {
                    "superarmor"
                } else {
                    "unbreakable"
                },
                [7000, 15000, 30000][self.size],
            ),
            _ => Effect::Status(
                if self.kind == 25 {
                    ActiveStatus::Bless
                } else {
                    ActiveStatus::Haste
                },
                *data.get(9 + self.size).context("missing fairy level")?,
            ),
        })
    }
}
impl PassiveObject {
    /// 6360E0 到时重置一万毫秒的时钟，539A70 只在前三秒显示原字符串槽。
    pub fn fairy_hint(&self) -> Option<&str> {
        let next = self.stage.fairy_hint?;
        if self.dead || !(7001..=10000).contains(&next.wrapping_sub(self.last)) {
            return None;
        }
        self.definition
            .document
            .string_data
            .get(8 + self.fairy()?.size)
            .map(String::as_str)
            .filter(|s| !s.is_empty())
    }

    /// 使用实例模板识别，远端只凭已注册的物件身份定位。
    pub fn fairy(&self) -> Option<Fairy> {
        Fairy::from_index(self.definition.index)
    }
}
