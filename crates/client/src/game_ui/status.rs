//! 角色会话中的公共属性及当前 HP/MP，HUD 和个人信息读取同一所有者。
use dnf_game::global::status::IsValidActiveStatus;
use anyhow::Result;
use dnf_game::{
    character::{attributes::CharacterAttributes, hp::HpState},
    combat::mp::MpState,
};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct PlayerStatus<'a> {
    pub actor_id: u16,
    pub attributes: &'a CharacterAttributes,
    #[serde(skip)]
    pub poisoned: bool,
    pub hp: &'a HpState,
    pub mp: &'a MpState,
    #[serde(skip)]
    pub rules: &'a dnf_game::combat::damage::DamageRules,
}
impl<'a> PlayerStatus<'a> {
    /// 正式会话和本地打击测试都借用施放者当前的属性、生命值与技能消耗。
    pub(crate) fn from_player(
        actor_id: u16,
        player: &'a dnf_game::jobs::player::PlayerCharacter,
        rules: &'a dnf_game::combat::damage::DamageRules,
    ) -> Self {
        Self {
            actor_id,
            attributes: &player.runtime.attributes,
            poisoned: IsValidActiveStatus(
                &player.runtime,
                dnf_game::character::active_status::ActiveStatus::Poison,
            ),
            hp: &player.runtime.hp,
            mp: &player.usage.mp,
            rules,
        }
    }

    /// A07430 的三十项数字共用角色最终 getter，速度面板读取倍率，恢复量按每分钟换算。
    pub fn personal_value(&self, index: usize) -> Result<Option<String>> {
        Ok(match index {
            0 => Some(format!(
                "{}/{}",
                self.hp.value,
                self.attributes.integer("[hp max]")?
            )),
            1 => Some(format!(
                "{}/{}",
                self.mp.value,
                self.attributes.integer("[mp max]")?
            )),
            2..=5 => Some(self.attributes.primary_stats()?[index - 2].to_string()),
            6..=29 => {
                let number = self.personal_number(index)?;
                let percent = matches!(index, 10..=14 | 16 | 17);
                Some(if percent {
                    let plus = if matches!(index, 12..=14 | 16) {
                        number >= 0.0
                    } else {
                        number > 0.0
                    };
                    crate::help::format_numbers(
                        if plus { "+%3.1f%%" } else { "%3.1f%%" },
                        &[number],
                    )?
                } else {
                    format!("{}", number as i32)
                })
            }
            _ => None,
        })
    }
    /// 原面板顺序与 CHR 标签顺序不同；所有值读取同一个角色所有者，不从文本回读数值。
    pub fn personal_number(&self, index: usize) -> Result<f64> {
        let attributes = self.attributes;
        Ok(match index {
            0 => f64::from(self.hp.value),
            1 => f64::from(self.mp.value),
            2..=5 => f64::from(attributes.primary_stats()?[index - 2]),
            6..=7 => f64::from(attributes.panel_attack(index - 6, self.rules)?),
            8..=9 => f64::from(attributes.panel_defense(index - 8, self.rules)?),
            10..=11 => f64::from(attributes.critical_hit[index - 10]),
            12..=14 => {
                (f64::from(
                    attributes
                        .get(["[attack speed]", "[cast speed]", "[move speed]"][index - 12])?
                        .multiplier,
                ) - 1.0)
                    * 100.0
            }
            15 => f64::from(attributes.exorcism),
            16 => f64::from(attributes.hit_rate),
            17 => f64::from(attributes.integer("[stuck resistance]")?) * f64::from(0.1_f32),
            18 => f64::from(dnf_game::numeric::truncate_i32(
                f64::from(attributes.integer("[hp regen speed]")?) * f64::from(0.6_f32),
            )),
            19 => f64::from(attributes.integer("[mp regen speed]")?.wrapping_mul(3)),
            20 => f64::from(attributes.hit_stun.integer()),
            21 => f64::from(attributes.integer("[hit recovery]")?),
            22..=29 => {
                let element = [0, 1, 3, 2][(index - 22) / 2];
                f64::from(if index.is_multiple_of(2) {
                    attributes.elemental_damage[element].integer()
                } else {
                    attributes.integer(
                        [
                            "[fire resistance]",
                            "[water resistance]",
                            "[dark resistance]",
                            "[light resistance]",
                        ][element],
                    )?
                })
            }
            _ => anyhow::bail!("personal attribute outside native table"),
        })
    }
    /// 原 A05DA0 的说明编号与 A09B00 的动态参数共用同一数值源，最后经过原两次 printf 转义。
    pub fn personal_description(
        &self,
        index: usize,
        assets: &crate::assets::Assets,
    ) -> Result<String> {
        let mut key = *super::catalog::PERSONAL_ATTRIBUTE_DESCRIPTIONS
            .get(index)
            .ok_or_else(|| anyhow::anyhow!("personal description outside native table"))?;
        let mut arguments = Vec::new();
        match index {
            6..=7 => {
                let extra = self.attributes.armor_ignore_attack[index - 6];
                arguments.push(self.personal_number(index)? - f64::from(extra));
                if extra == 0 {
                    key = 202;
                } else {
                    key = 201;
                    arguments.push(f64::from(extra));
                }
            }
            8..=9 => {
                let result = self.attributes.defense_reduction(index - 8, self.rules)?;
                let base = result.defense_rate * 100.0;
                let flat = result.flat_reduction * 100.0;
                arguments.extend([f64::from(base + flat), f64::from(base), f64::from(flat)]);
                let extra = self.attributes.armor_ignore_defense[index - 8];
                if extra == 0 {
                    key = 209;
                } else {
                    key = 208;
                    arguments.push(f64::from(extra));
                }
            }
            10..=14 | 16 | 17 => {
                let number = self.personal_number(index)?;
                if number < 0.0 {
                    key = match index {
                        10 => 0x53c3,
                        11 => 0x53c4,
                        12 => 0x53be,
                        13 => 0x53c0,
                        14 => 0x53bf,
                        16 => 0x53c1,
                        17 => 0x53c2,
                        _ => unreachable!(),
                    };
                }
                arguments.push(number.abs());
                if index == 14 {
                    arguments.push(f64::from(self.attributes.action_speed("[move speed]")?));
                }
            }
            18 | 19 => arguments.push(self.personal_number(index)?),
            _ => {}
        }
        let text = assets.strings.getStr(key)?;
        crate::help::format_numbers(&crate::help::format_numbers(text, &arguments)?, &[])
    }
}
