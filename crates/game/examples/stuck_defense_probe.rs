//! 原目标修正的无窗口探针，实际复用受击时间、方向、攻击资料与 CRT 消费者。
use anyhow::Result;
use dnf_game::{
    attack::AttackInfo,
    character::movement::MovementDirection,
    combat::{
        damage_motion::{DamageMotionBonusRules, DamageMotionBonusState, DamageMotionContext},
        hit_direction::HitDirectionContext,
        stuck_defense::{StuckDefenseEnvironment, target_stuck_modifier},
    },
};
use serde::Deserialize;
use std::io::{self, Read};
#[derive(Deserialize)]
struct Case {
    state: DamageMotionBonusState,
    rules: DamageMotionBonusRules,
    context: DamageMotionContext,
    direction: HitDirectionContext,
    target_facing: MovementDirection,
    weapon: bool,
    damage_bits: u32,
    absolute: i32,
    target_flags: u32,
    character: bool,
    points: i32,
    multiplier: f32,
    back_bonus: f32,
    attack_type: i32,
    monster_bonuses: [i32; 2],
}
impl StuckDefenseEnvironment for Case {
    /// 明确目标同一属性快照。
    fn base_stuck_attributes(&mut self) -> Result<(i32, f32)> {
        Ok((self.points, self.multiplier))
    }
    /// 实际复用公共 PvP 公式，仅角色 RTTI 成功时读取。
    fn character_damage_motion_bonus(&mut self) -> Result<Option<f64>> {
        Ok(self
            .character
            .then(|| self.state.stuck_bonus(self.context, &self.rules.stuck)))
    }
    /// 实际共享攻击资料与方向消费者，不能输入预先计算好的背击答案。
    fn is_back_attack(&mut self) -> Result<bool> {
        let attack = AttackInfo {
            weapon_damage_apply: self.weapon,
            damage: f32::from_bits(self.damage_bits),
            absolute_damage: self.absolute,
            ..AttackInfo::default()
        };
        Ok(self.direction.is_back_attack(&attack, self.target_facing))
    }
    /// 独立的背击属性读取。
    fn back_attack_stuck_bonus(&mut self) -> Result<f32> {
        Ok(self.back_bonus)
    }
    /// 原目标类型门。
    fn target_is_monster(&mut self) -> Result<bool> {
        Ok(self.target_flags & 0x211 == 0x211)
    }
    /// 实际攻击类型原值。
    fn attack_type(&mut self) -> Result<i32> {
        Ok(self.attack_type)
    }
    /// 基础对象虚接口查询本体 0x11 类型。
    fn attacker_is_character(&mut self) -> Result<bool> {
        Ok(self.direction.attacker_flags & 0x11 == 0x11)
    }
    /// 怪物原型的两个整数值保留有符号位模式。
    fn monster_physical_stuck_bonus(&mut self, character_attacker: bool) -> Result<i32> {
        Ok(self.monster_bonuses[usize::from(character_attacker)])
    }
}
/// 返回双精度位模式以检查最后的怪物整数没有提前转成 f32。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let output: Result<Vec<_>> = cases
        .into_iter()
        .map(|mut case| Ok(target_stuck_modifier(&mut case)?.to_bits()))
        .collect();
    println!("{}", serde_json::to_string(&output?)?);
    Ok(())
}
