//! 原 4BD0E0 的目标 STUCK 修正，供命中分派共用；不在具体职业内重写闪避计算。
use crate::global::animation::GetCurrentAnimation;
use crate::global::object::GetState;
use crate::numeric::truncate_i32;
use anyhow::Result;

pub trait StuckDefenseEnvironment {
    /// 原目标 +368(3) 返回的同一属性快照，读取 +150 整数点数和 +1D8 倍率。
    fn base_stuck_attributes(&mut self) -> Result<(i32, f32)>;
    /// 原 RTTI 转为 IRDCharacter 后才读取 4E1FF0；非角色返回 None。
    fn character_damage_motion_bonus(&mut self) -> Result<Option<f64>>;
    /// 原共享 4F9880(目标,攻击方)，不是单独按站位推断。
    fn is_back_attack(&mut self) -> Result<bool>;
    /// 原再次读取目标 +368(3) 的 +348 浮点。
    fn back_attack_stuck_bonus(&mut self) -> Result<f32>;
    /// 原目标 +2C(0x211)，非怪物不读取攻击类型或怪物原型。
    fn target_is_monster(&mut self) -> Result<bool>;
    /// 原攻击方 +1A8 返回资料中的 +18。
    fn attack_type(&mut self) -> Result<i32>;
    /// 原攻击方 +1C4；基础 43E3D0 查询自身类型位 0x11，具体对象可覆盖。
    fn attacker_is_character(&mut self) -> Result<bool>;
    /// 原目标 +5D8 原型的 +134/+138 两个整数，分别用于非角色/角色攻击者。
    fn monster_physical_stuck_bonus(&mut self, character_attacker: bool) -> Result<i32>;
}

/// 4BD0F4..4BD136 的点数与倍率，截断后的十分之一先写回单精度。
pub(crate) fn base_modifier(points: i32, multiplier: f32) -> f32 {
    let adjusted = truncate_i32(f64::from(points as f32) * f64::from(multiplier));
    (f64::from(adjusted) * f64::from(0.1_f32)) as f32
}

impl crate::character::runtime::CharacterRuntime {
    /// 7A0C70、4BD0E0。角色和怪物攻击共用目标的动作、受击保护和背击回避。
    pub fn stuck_defense(&self, back: bool) -> Result<f64> {
        let mut value = self.attributes.get("[stuck resistance]")?;
        value.add_base(self.skill_effects.grab_evasion);
        if super::character_damage::character_counter_state(GetState(&self.action)) {
            value.add_base(self.attributes.counter_stuck);
        }
        let base = base_modifier(value.base, value.multiplier);
        let mut rate = (f64::from(base) + self.damage.stuck_bonus()) as f32;
        if back {
            rate += self.attributes.back_stuck;
        }
        // 75BC00 在 4BD0E0 返回后才加回避，不放大背击或角色面板数值。
        if let Some((limit, points)) = self.skill_effects.quick_parry
            && let Some((_, body)) = GetCurrentAnimation(&self.resources.motions)
            && body.frame_start_ms.wrapping_add(body.frame_elapsed_ms()) <= limit
        {
            rate += points as f32 * 0.1;
        }
        Ok(f64::from(rate))
    }
}

/// 原完整计算顺序与精度：点数先转 f32，乘后截断，末尾怪物整数加成不再写回 f32。
pub fn target_stuck_modifier(environment: &mut impl StuckDefenseEnvironment) -> Result<f64> {
    let (points, multiplier) = environment.base_stuck_attributes()?;
    let mut value = base_modifier(points, multiplier);
    if let Some(bonus) = environment.character_damage_motion_bonus()? {
        value = (bonus + f64::from(value)) as f32;
    }
    if environment.is_back_attack()? {
        value = (f64::from(environment.back_attack_stuck_bonus()?) + f64::from(value)) as f32;
    }
    if environment.target_is_monster()? && environment.attack_type()? == 0 {
        let character_attacker = environment.attacker_is_character()?;
        return Ok(
            f64::from(environment.monster_physical_stuck_bonus(character_attacker)?)
                + f64::from(value),
        );
    }
    Ok(f64::from(value))
}
