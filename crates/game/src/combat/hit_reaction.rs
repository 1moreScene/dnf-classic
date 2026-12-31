//! 原 4BE410、4C9960 的公共受击选择与硬直计算；职业只提供资源和阶段帧。
use crate::global::attack::{GetAttackInfoHitDelayRateDamager, SetAttackInfoHitDelayRateDamager, SetCurrentAttackeHitStunTime};
use crate::global::attack::GetCurrentAttackeDamageAct;
use crate::{attack::AttackInfo, numeric::truncate_i32};
use anyhow::{Context, Result, ensure};
use dnf_pvf::{Archive, character::WeaponHitInfo, parameter::EtcParameterDocument};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct HitRecoveryRule {
    pub recovery_max: i32,
    pub delay_max_ms: i32,
    pub delay_min_ms: i32,
    /// 原 109223C 两个模式槽，独立的硬直计算探针不执行起身。
    #[serde(default)]
    pub stand_up_invincible_ms: i32,
}
impl HitRecoveryRule {
    /// 原 44C358..44C48B 顺序安装两个模式槽；本地动作验证使用非 PvP 槽。
    pub fn load(archive: &Archive, pvp: bool) -> Result<Self> {
        let document = EtcParameterDocument::parse(&archive.read("etc/etcparameter.etc")?)?;
        let mut slots = [None; 4];
        for declaration in &document.declarations {
            let at = match declaration.tag.as_str() {
                "[hit recovery max]" => 0,
                "[hit delay time max]" => 1,
                "[hit delay time min]" => 2,
                "[stand up invincible time]" => 3,
                _ => continue,
            };
            slots[at] = Some(
                declaration
                    .values
                    .get(usize::from(pvp))
                    .context("missing hit recovery mode")?
                    .integer()?,
            );
        }
        Ok(Self {
            recovery_max: slots[0].context("missing [hit recovery max]")?,
            delay_max_ms: slots[1].context("missing [hit delay time max]")?,
            delay_min_ms: slots[2].context("missing [hit delay time min]")?,
            stand_up_invincible_ms: slots[3].context("missing [stand up invincible time]")?,
        })
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct KnockbackContext {
    pub kind: i32,
    pub no_push: bool,
    pub hit_scale: f32,
    pub recovery: i32,
    pub recovery_multiplier: f32,
    pub damage_motion_bonus: i32,
    pub attacker_recovery_reduction: i32,
    pub push_enabled: bool,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct KnockbackMotion {
    pub speed: i32,
    pub acceleration: i32,
    pub duration_ms: i32,
}
impl KnockbackContext {
    /// 原完整 4C9960：硬直与位移减速时间分别计算，所有整数乘减保持 i32 回绕。
    pub fn motion(self, rule: HitRecoveryRule) -> Result<KnockbackMotion> {
        let (mut speed, stop_ms, duration_ms): (i32, i32, i32) = if matches!(self.kind, 1 | 2) {
            let duration = truncate_i32(f64::from(self.hit_scale) * 333.);
            (if self.kind == 1 { 800 } else { 400 }, duration, duration)
        } else {
            let (speed, stop) = if self.no_push {
                (0, 0)
            } else if self.kind == -1 {
                (0, 30)
            } else {
                (400, 150)
            };
            let recovery =
                truncate_i32(f64::from(self.recovery as f32) * f64::from(self.recovery_multiplier))
                    .wrapping_add(self.damage_motion_bonus)
                    .wrapping_sub(self.attacker_recovery_reduction);
            let scaled = rule
                .delay_max_ms
                .wrapping_sub(rule.delay_min_ms)
                .wrapping_mul(rule.recovery_max.wrapping_sub(recovery))
                .checked_div(rule.recovery_max)
                .context("invalid hit recovery divisor")?;
            let duration = truncate_i32(
                f64::from(scaled.max(0).wrapping_add(rule.delay_min_ms))
                    * f64::from(self.hit_scale),
            );
            (speed, stop.min(duration), duration)
        };
        let acceleration = if !self.push_enabled {
            speed = 0;
            0
        } else if stop_ms == 0 {
            0
        } else {
            speed
                .wrapping_mul(-1000)
                .checked_div(stop_ms)
                .context("invalid knockback divisor")?
        };
        // 减速时间只参与加速度，不作为硬直结束时间保存。
        Ok(KnockbackMotion {
            speed,
            acceleration,
            duration_ms,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CharacterHitInfo {
    pub attack_type: i32,
    pub blood: bool,
    pub pause_ms: i32,
    pub scale: f32,
}
impl CharacterHitInfo {
    /// 原 CHR 武器记录 +10/+14/+18/+20 → 4E4140/4E41A0/4E42C0/4E4320。
    pub fn from_declaration(value: &WeaponHitInfo) -> Result<Self> {
        let name = value.attack_type.literal()?;
        let attack_type = ["[blow]", "[cut]", "[burn]", "[etc]"]
            .iter()
            .position(|v| *v == name)
            .context("unknown weapon hit type")? as i32;
        Ok(Self {
            attack_type,
            blood: value.blood.literal()? == "[blood]",
            pause_ms: value.integer_parameter,
            scale: value.float_parameters[0] as f32,
        })
    }
    /// 原 4DECC0 在复制前暂补缺省命中资料，复制后恢复来源；这里只修改安装副本。
    pub fn install(self, attack: &mut AttackInfo) {
        if attack.hit_attack_type == 5 {
            attack.hit_attack_type = self.attack_type;
            attack.blood = self.blood;
        }
        if attack.hit_integer == -1 {
            SetCurrentAttackeHitStunTime(attack, self.pause_ms);
        }
        let rate = GetAttackInfoHitDelayRateDamager(attack);
        if f64::from(rate).abs() * f64::from(f32::EPSILON)
            >= (f64::from(rate) + 1.).abs()
        {
            SetAttackInfoHitDelayRateDamager(attack, self.scale);
        }
    }
}

/// 原 4C1E82..4C228F 在防御、霸体等判断后为存活角色和普通怪物选择站立受击或倒地。
pub fn living_character_reaction(
    attack: &AttackInfo,
    airborne_or_down: bool,
) -> Result<Option<bool>> {
    ensure!(
        (0..=3).contains(&attack.damage_reaction),
        "unknown damage reaction"
    );
    Ok(match GetCurrentAttackeDamageAct(attack) {
        0 => None,
        1 | 3 => Some(airborne_or_down),
        2 => Some(true),
        _ => unreachable!(),
    })
}
