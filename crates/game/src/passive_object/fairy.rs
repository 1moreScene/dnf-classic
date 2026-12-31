//! 60DFF0 共用构造和 636210 模板编号解码。
use dnf_pvf::equipment::change_status as stat;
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
    Deathmatch(u32, Vec<i32>),
    Buff(&'static str, i32),
    Status(ActiveStatus, i32),
}
impl Effect {
    /// 636370 只选择受体，恢复、霸体、无敌、祝福、加速仍走同一份 +3CC。
    pub fn apply(
        &self,
        player: &mut crate::jobs::player::PlayerCharacter,
        effects: &mut EquipmentEffects,
        attacker: [u16; 2],
        rules: &crate::combat::damage::DamageRules,
        pvf: &Archive,
        now: i32,
    ) -> Result<()> {
        use crate::character::active_status::ActiveStatusSource;
        let r = &mut player.runtime;
        match *self {
            Effect::Deathmatch(2950, ref data) => {
                for hp in [true, false] {
                    let maximum = if hp {
                        player.runtime.attributes.integer("[hp max]")?
                    } else {
                        player.skill_environment.maximum_mp
                    };
                    let amount = dnf_pvf::equipment::RecoveryAmount {
                        value: dnf_pvf::equipment::RecoveryValue::Fixed(maximum * data[0] / 100),
                        duration_ms: 1000,
                    };
                    effects.recover(player, hp, amount, pvf, now)?;
                }
            }
            Effect::Deathmatch(index, ref data) => {
                effects.deathmatch_changes(index, data, rules, now)?;
            }
            Effect::Restore { hp, mp, divisor } => {
                let max_hp = r.attributes.integer("[hp max]")?;
                for (enabled, is_hp, current, max) in [
                    (hp, true, r.hp.value, max_hp),
                    (
                        mp,
                        false,
                        player.usage.mp.value,
                        player.skill_environment.maximum_mp,
                    ),
                ] {
                    if enabled && current < max {
                        let amount = dnf_pvf::equipment::RecoveryAmount {
                            value: dnf_pvf::equipment::RecoveryValue::Fixed(
                                (max - current).min(max / divisor),
                            ),
                            duration_ms: 1000,
                        };
                        effects.recover(player, is_hp, amount, pvf, now)?;
                    }
                }
            }
            Effect::Buff(key, duration) => {
                effects.buffs.apply(key, now, duration);
                effects.buffs.sync(player, pvf, now)?;
            }
            Effect::Status(kind, level) => {
                let slot =
                    kind.parameters(&r.resources.statuses.table, level, r.queue.object_flags);
                let source = ActiveStatusSource {
                    identity: Some(attacker),
                    ..Default::default()
                };
                r.set_active_status(kind, slot.level, slot.duration, &slot.parameters, source)?;
            }
        }

        Ok(())
    }
}

impl Fairy {
    /// 工厂只登记每组的三档单人和三档全队模板。
    pub fn from_index(id: u32) -> Option<Self> {
        if (2950..=2959).contains(&id) {
            return Some(Self {
                group: false,
                size: 1,
                kind: id,
            });
        }
        if !(20..=26).contains(&(id / 100)) || !matches!(id%100,0..=2|10..=12) {
            return None;
        }
        Some(Self {
            group: id % 100 >= 10,
            size: (id % 10) as usize,
            kind: id / 100,
        })
    }
    /// 60E5C0 派生对象没有大小档或全队分支。
    pub fn deathmatch(self) -> bool {
        (2950..=2959).contains(&self.kind)
    }
    /// 636210 只对主体和第一层应用倍率。
    pub fn scale(self) -> f32 {
        [0.7, 1., 1.3][self.size]
    }
    /// 636E40 至 6373E0 的吸收声音。
    pub(super) fn sound(self) -> &'static str {
        match self.kind {
            2950..=2959 => "DMATCH_ITEM_GET",
            21 => "TINGKERBELL_MP_ABSORB",
            22 => "TINGKERBELL_ALL_ABSORB",
            _ => "TINGKERBELL_HP_ABSORB",
        }
    }
    /// 6359C0、636680、635ED0、637670、637770 分别读取上限除数、时长或异常等级。
    pub fn effect(self, data: &[i32]) -> Result<Effect> {
        Ok(match self.kind {
            2950..=2959 => Effect::Deathmatch(
                self.kind,
                data.get(12..).context("missing DM effect")?.to_vec(),
            ),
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
    /// 944736 的 +268 回调按实例消费。普通精灵与死亡竞赛精灵都不因 13 的 STUCK 位跳过回调。
    pub fn claim_fairy(
        &mut self,
        target: crate::action::Kind,
        effects: &EquipmentEffects,
        now: i32,
    ) -> Result<Option<(bool, Effect)>> {
        // 637200、635F20 先查 +2C(111) 和 +34。APC 与玩家同属角色，但不能直接拾取。
        let Some(fairy) = self.fairy().filter(|f| {
            matches!(target, crate::action::Kind::Character(_))
                && !self.dead
                && self.attack_enabled
                && f.accepts(effects, now)
        }) else {
            return Ok(None);
        };
        let effect = fairy.effect(&self.definition.document.int_data)?;
        Ok(self.absorb_fairy(now)?.map(|f| (f.group, effect)))
    }

    /// 6360E0 到时重置一万毫秒的时钟，539A70 只在前三秒显示原字符串槽。
    pub fn fairy_hint(&self) -> Option<&str> {
        let next = self.stage.fairy_hint?;
        let fairy = self.fairy()?;
        let min = if fairy.deathmatch() { 5001 } else { 7001 };
        if self.dead || !(min..=10000).contains(&next.wrapping_sub(self.last)) {
            return None;
        }
        self.definition
            .document
            .string_data
            .get(if fairy.deathmatch() {
                6
            } else {
                8 + fairy.size
            })
            .map(String::as_str)
            .filter(|s| !s.is_empty())
    }

    /// 使用实例模板识别，远端只凭已注册的物件身份定位。
    pub fn fairy(&self) -> Option<Fairy> {
        Fairy::from_index(self.definition.index)
    }
}

use crate::character::equipment_effects::EquipmentEffects;

/// 60E7B0…60EC90 的 +5C 分类与 579A50 读取的 FD63D8 上限。任一分类仍有空位即可拾取。
fn limits(index: u32) -> &'static [(i32, usize)] {
    match index {
        2951 | 2952 => &[(stat::STRENGTH, 20)],
        2955 | 2956 => &[(stat::INTELLIGENCE, 20)],
        2953 | 2954 => &[(stat::PHYSICAL_CRITICAL, 3), (stat::MAGICAL_CRITICAL, 3)],
        2958 => &[(stat::PHYSICAL_DEFENSE, 20), (stat::MAGICAL_DEFENSE, 20)],
        2959 => &[(stat::ATTACK_SPEED, 7), (stat::MOVE_SPEED, 7)],
        2957 => &[
            (stat::STRENGTH, 20),
            (stat::INTELLIGENCE, 20),
            (stat::PHYSICAL_DEFENSE, 20),
            (stat::MAGICAL_DEFENSE, 20),
            (stat::ATTACK_SPEED, 7),
            (stat::MOVE_SPEED, 7),
        ],
        _ => &[],
    }
}

impl Fairy {
    /// 636010 未登记分类的恢复精灵可直接吸收，装备带来的同种加成不计入生存战层数。
    pub fn accepts(self, effects: &EquipmentEffects, now: i32) -> bool {
        let rows = limits(self.kind);
        rows.is_empty()
            || rows
                .iter()
                .any(|&(kind, cap)| effects.fairy_stacks(kind, now) < cap)
    }
}

impl EquipmentEffects {
    /// 579A50 只统计仍有效且来源类型相符的实例。
    fn fairy_stacks(&self, kind: i32, now: i32) -> usize {
        self.fairy_changes
            .iter()
            .filter(|(row, end)| row.kind == kind && now.wrapping_sub(*end) < 0)
            .count()
    }

    /// 637870…638580 的场景四分支。护盾以基准等级与物魔各自的防御系数换算。
    pub fn deathmatch_changes(
        &mut self,
        index: u32,
        data: &[i32],
        rules: &crate::combat::damage::DamageRules,
        now: i32,
    ) -> Result<()> {
        let blades = index == 2957;
        let duration = *data
            .get(if blades { 4 } else { 1 })
            .context("missing deathmatch duration")?;
        for &(kind, cap) in limits(index) {
            if self.fairy_stacks(kind, now) >= cap {
                continue;
            }
            let slot = if blades {
                match kind {
                    stat::INTELLIGENCE => 1,
                    stat::PHYSICAL_DEFENSE | stat::MAGICAL_DEFENSE => 2,
                    stat::ATTACK_SPEED | stat::MOVE_SPEED => 3,
                    _ => 0,
                }
            } else {
                0
            };
            let mut value = data[slot] as f32;
            if matches!(kind, stat::PHYSICAL_DEFENSE | stat::MAGICAL_DEFENSE) {
                let level = rules
                    .pvp_equalization
                    .as_ref()
                    .context("missing PVP reference level")?
                    .reference_level;
                let factor = if kind == stat::PHYSICAL_DEFENSE {
                    rules.physical_defense_level_coefficient
                } else {
                    rules.magical_defense_level_coefficient
                };
                ensure!(value != 0., "invalid defense divisor");
                value = level as f32 * factor / value;
            }
            self.fairy_changes.push((
                crate::global::status::CreateChangeStatus(
                    kind,
                    matches!(kind, 10 | 11 | 15 | 16),
                    value,
                ),
                now.wrapping_add(duration),
            ));
        }
        Ok(())
    }
}
