//! 590B60、590C70 和 590E70 选择本次碰撞对应的装备能力。只在重建穿戴时查套装。
use dnf_pvf::equipment::change_status as stat;
use crate::jobs::constants::{fighter, job, mage, swordman};
use crate::global::object::GetState;
use crate::global::status::IsValidActiveStatus;
use super::{ChangeStatus, SetAbilitySelection};
use crate::character::{
    active_status::ActiveStatus, equipment::WEAPON_SLOT, runtime::CharacterRuntime,
    state::CharacterState, weapon::*,
};
use crate::combat::damage::DamageCalculationInput;

/// 59F8D0 检查破招并按目标类别和模式选取骨戒倍率。
const HALGIS_BONE_RING: u32 = 24081;
/// 4BEAE1 的穿戴序列中，戒指位于武器与上衣之后。
const RING_SLOT: usize = 18;
/// 59F3E0 在第九槽先修改武器自身的物攻和力量。
const BABY_BLUE: u32 = 30227;
/// 59F580 先检查碧玉重甲的套装主件，再取当前武器。
const MESSE_QUADRAT: u32 = 11253;

/// 4F78A0 取得实例能力。+90 物攻、+28 力量的基值和临时增量都是整数。
#[derive(Debug, Copy, Clone, Default)]
struct WeaponStats {
    physical: i32,
    strength: i32,
}

impl WeaponStats {
    /// 每件按原 +90、+28 独立取整，不能先合并百分比。
    fn scaled(self, rate: f32, include_strength: bool) -> Self {
        let amount = |base: i32| crate::numeric::truncate_i32(f64::from(base) * f64::from(rate));
        Self {
            physical: amount(self.physical),
            strength: if include_strength { amount(self.strength) } else { 0 },
        }
    }

    /// 590C17 → 45CAB0 按字段写入对应实例，45B885、45B8B5 再合计各个生效实例。
    fn add(&mut self, value: Self) {
        self.physical = self.physical.wrapping_add(value.physical);
        self.strength = self.strength.wrapping_add(value.strength);
    }

    /// 同一次命中的整数和只乘一次角色倍率，角色面板和后续命中不受影响。
    fn apply(self, input: &mut DamageCalculationInput, r: &CharacterRuntime) {
        if self.physical != 0 {
            input.attacker.weapon_attack[0] += r.attributes.weapon_attack[0].combat_delta(self.physical);
        }
        if self.strength != 0 && let Ok(stat) = r.attributes.get("[physical attack]") {
            input.attacker.strength += stat.combat_delta(self.strength);
        }
    }
}

#[derive(Debug, Copy, Clone, Default)]
pub(crate) struct Specific {
    jacket: u32,
    weapon: u32,
    title: u32,
    shoulder: u32,
    bracelet: u32,
    weapon_stats: WeaponStats,
    baby_blue: bool,
    ranged_defense: i32,
    pub(crate) bullet_guard: bool,
    boots: bool,
    enabled: bool,
    bone_ring: bool,
}

/// 原主件的 +148 与 +134 必须同时成立，清单不是逐件效果。
pub(super) fn requires_set(id: u32) -> bool {
    matches!(
        id,
        10068
            | 10086
            | 10087
            | 10092
            | 10094
            | 10095
            | 10100
            | 10457
            | 10472
            | 10476
            | 10871
            | 10872
            | 10875
            | 10876
            | MESSE_QUADRAT
            | 11259
            | 11274
            | 11634
            | 20116
            | 20117
    )
}

impl Specific {
    /// 46B821 过滤损坏件的面板属性，+44C(9) 仍可查询原武器。59E690 的 +EEC 仅作用于远程攻击。
    pub(crate) fn new(
        worn: &[u32; 23],
        sets: &[SetAbilitySelection],
        actual_weapon: Option<u32>,
        physical: i32,
        strength: i32,
        job: u8,
    ) -> Self {
        let jacket = worn[11];
        let jacket =
            if !requires_set(jacket) || sets.iter().any(|s| s.item == jacket && s.count == 0) {
                jacket
            } else {
                0
            };
        // 不同职业的技能表可复用同一数字。
        let jacket = match jacket {
            10068 if i32::from(job) != job::FIGHTER => 0,
            10871 if i32::from(job) != job::SWORDMAN => 0,
            _ => jacket,
        };
        let shoulder = worn[12];
        let bracelet = worn[17];
        let ranged_defense = match jacket {
            10054 => 30,
            10086 => 300,
            10100 => 400,
            _ => 0,
        } + match shoulder {
            14457 => 50,
            14468 => 150,
            _ => 0,
        } + if bracelet == 22078 { 300 } else { 0 };
        let title = worn[10];
        let weapon = worn[WEAPON_SLOT];
        let bone_ring = worn[RING_SLOT] == HALGIS_BONE_RING;
        let enabled = bone_ring || matches!(
            weapon,
            27063 | 27514 | 27547 | 29346 | 29955 | 29976 | BABY_BLUE | 31657 | 33331 | 39352 | 39394
        ) || matches!(title, 26057 | 26070 | 26080)
            || matches!(jacket, 10068 | 10871 | 10872 | MESSE_QUADRAT);
        Self {
            jacket,
            weapon,
            title,
            shoulder,
            bracelet,
            weapon_stats: WeaponStats { physical, strength },
            baby_blue: actual_weapon == Some(BABY_BLUE),
            ranged_defense,
            enabled,
            bone_ring,
            boots: worn[14] == 18909,
            ..Default::default()
        }
    }

    /// 7067E0…7068C2 先检查实际武器。4DEB40 只过滤职业默认件，其他武器会挡住锦鳞战袍分支。
    pub(crate) fn runner_speed(self, weapon: Option<u32>) -> Option<ChangeStatus> {
        let value = match weapon {
            Some(32265) => 20.,
            None if self.jacket == 10095 => 15.,
            _ => return None,
        };
        Some(crate::global::status::CreateChangeStatus(stat::MOVE_SPEED, true, value))
    }

    /// 星临的 21008 在施放者生成时写入伤害，收包不再乘一次。
    pub(crate) fn spire(self) -> bool {
        self.jacket == 10876
    }

    /// 5A1130 只在本次创建普通炫纹时读取套装开关。
    pub(crate) fn chaser(self) -> bool {
        self.jacket == 10472
    }

    /// 5A8040 查询类别 7，5A3660 检查类别 19，5A8270 取实际离地高度。
    pub(crate) fn attack(
        self,
        r: &CharacterRuntime,
        input: &mut DamageCalculationInput,
        z: i32,
        body: bool,
        monster: Option<(u16, &[usize], i32)>,
    ) {
        if !self.enabled {
            return;
        }
        let state = GetState(&r.action);
        let skill = r.action.getCurrentSkillIndex();
        // 4FD7BA、4FD812 取实际攻击者的属性。4AA99A 虽调用装备，590C51 只刷新
        // 主人的属性，不会回填物件已保存的 +7A8、+7AC。三件破招装备遵守同一边界。
        let counter = body && input.event.counter_attack && input.attack.can_counter_attack();
        let dash = state == CharacterState::DashAttack;
        let jump = state == CharacterState::JumpAttack;
        let (index, categories, weight) = monster.unwrap_or_default();
        let mut bonus = 0;
        let mut weapon = WeaponStats::default();
        let mut current = self.weapon_stats;
        // 4BEAE1..4BEB50 按槽位升序。先改第九槽实例，后续两件均从此实例读取。
        // 46B821 只在主人重算时改用默认件，破损武器自身的增量不能直接加进面板。
        if counter && self.baby_blue {
            let gain = current.scaled(0.2, true);
            current.add(gain);
            if self.weapon == BABY_BLUE {
                weapon.add(gain);
            }
        }
        match self.jacket {
            10068 if skill == fighter::LOW => bonus += 15,
            10871 if matches!(skill, swordman::ASHEN_FORK | swordman::AIR_CHAIN_SLASH) => bonus += 20,
            10872 if dash => bonus += 15,
            MESSE_QUADRAT if counter => weapon.add(current.scaled(0.5, true)),
            _ => {}
        }
        if counter && self.bone_ring {
            // 59F950…59F970 两项同时满足才使用人型系数。
            let human = input.event.target_rate_categories[0] && r.resources.statuses.uses_human_rate();
            weapon.add(current.scaled(if human { 0.25 } else { 0.5 }, true));
        }
        match self.title {
            26070 | 26080 if dash => bonus += 10,
            26057 if matches!(index, 250..=253 | 3002) => weapon.add(self.weapon_stats.scaled(0.3, false)),
            _ => {}
        }
        match self.weapon {
            27063 if categories.contains(&7) => bonus += 150,
            27514 if IsValidActiveStatus(r, ActiveStatus::Bleeding) => bonus += 50,
            27547 | 39394 if categories.contains(&19) => weapon.add(self.weapon_stats.scaled(0.2, false)),
            // 5A0B03、5A0B44 使用克，80 千克以下不增加，BC7400 以 200000 为上界。
            29346 if weight >= 80000 => {
                let n = crate::random::interpolate_range(15., 30., weight, 200000) as i32;
                weapon.add(self.weapon_stats.scaled(n as f32 * 0.01, false));
            }
            29955 if dash => bonus += 10,
            29976 if jump => bonus += 25,
            31657 if dash => bonus += 100,
            33331 if jump => bonus += 50,
            39352 if z > 0 => bonus += 20,
            _ => {}
        }
        weapon.apply(input, r);
        if bonus != 0 {
            input.attacker.damage_multiplier *= 1. + bonus as f32 * 0.01;
        }
    }

    /// +F0 的每个减伤回调只执行一次。暴击预读复用本击种子，不消耗第二次随机。
    pub(crate) fn defend(
        self,
        r: &CharacterRuntime,
        input: &mut DamageCalculationInput,
        ranged: bool,
        bullet: bool,
    ) {
        if ranged {
            input.defender.defense[0] += self.ranged_defense;
            if self.shoulder == 14059 {
                input.attacker.damage_multiplier *= if r.resources.statuses.uses_human_rate() {
                    0.9
                } else {
                    0.7
                };
            }
        }
        if self.boots && GetState(&r.action) == CharacterState::Running {
            // 5A30B0 把防御暴击抗性临时设为 -1000。
            input.defender.critical_resistance = -1000.;
        }
        if self.jacket == 11634 || self.bracelet == 22078 {
            let critical = input.critical_for_equipment();
            if self.jacket == 11634 && (critical || input.event.counter_attack) {
                input.attacker.damage_multiplier *= 0.5;
            }
            if self.bracelet == 22078 && critical {
                input.attacker.damage_multiplier *= 0.7;
            }
        }
        if self.bullet_guard && bullet {
            input.attacker.damage_multiplier *= 0.5;
        }
    }
}

impl CharacterRuntime {
    /// 付费生效时钟由穿戴实例持有，战斗只读已确认的结果。
    pub fn sync_bullet_guard(&mut self, active: bool) {
        self.resources.equipment_damage.specific.bullet_guard =
            active && self.resources.worn_ids[16] == 20115;
    }
}

/// 5A7990 按职业的武器种类查询，空手和耐久损坏不使用外观代替。
pub fn heavy_weapon(weapon: Option<WeaponSubType>) -> bool {
    matches!(
        weapon,
        Some(
            WeaponSubType::Swordman(SwordmanWeapon::GreatSword)
                | WeaponSubType::Fighter(FighterWeapon::Gauntlet)
                | WeaponSubType::Gunner(GunnerWeapon::HandCannon)
                | WeaponSubType::Mage(MageWeapon::Spear)
                | WeaponSubType::Priest(PriestWeapon::BattleAxe)
        )
    )
}

/// 59EEF0、5A2320 和 58C2D0 由生命比例选择一档，恢复后自动撤销。
pub(super) fn health_changes(id: u32, hp: i32, maximum: i32, out: &mut Vec<ChangeStatus>) {
    if maximum <= 0 || hp <= 0 {
        return;
    }
    let below = |percent| i64::from(hp) * 100 < i64::from(maximum) * i64::from(percent);
    let mut add = |kind, percent, value| {
        out.push(crate::global::status::CreateChangeStatus(kind, percent, value))
    };
    match id {
        10876 if below(15) => {
            add(stat::PHYSICAL_DEFENSE, false, 500.);
            add(stat::STRENGTH, false, 30.);
        }
        11259 if below(25) => add(stat::PHYSICAL_ATTACK, true, 25.),
        27555 if below(40) => add(stat::PHYSICAL_ATTACK, true, if below(15) { 10. } else { 5. }),
        35658 if below(40) => add(stat::MOVE_SPEED, true, if below(15) { 4. } else { 2. }),
        _ => {}
    }
}

use super::{Effect, EquipmentCondition, Test};

/// 58E9A0 中可用现有条件完整表达的登记也使用 2D 的穿戴槽和条件序号。
/// 只改动本次安装的副本，保留原脚本条件的顺序以及独立的附魔来源。
pub(super) fn complete_conditions(
    id: u32,
    set: Option<&SetAbilitySelection>,
    rows: &mut Vec<EquipmentCondition>,
) {
    if requires_set(id) != set.is_some() || set.is_some_and(|s| s.item != id || s.count != 0) {
        return;
    }
    let myself = || Effect::Target("myself".into(), None);
    let mut add = |tests, effects| rows.push(EquipmentCondition { tests, effects });
    match id {
        20116 => {
            for (test, count) in [(Test::MyState("down".into()), 1), (Test::MyDeath(1), 9)] {
                let mut effects = vec![myself(), Effect::Duration(100000)];
                effects.extend(std::iter::repeat_n(
                    Effect::SummonMonster(60030, -1, 9),
                    count,
                ));
                add(vec![test], effects);
            }
        }
        26030 | 26031 => {
            let (p, duration, buff) = if id == 26030 {
                (2, 15000, "superarmor")
            } else {
                (1, 8000, "unbreakable")
            };
            add(
                vec![Test::Hit(1)],
                vec![
                    myself(),
                    Effect::Probability(p),
                    Effect::Duration(duration),
                    Effect::Buff(buff.into()),
                ],
            );
        }
        // 5A2B30 的四选一，硬币的正反面由同一控制端决定。只对第一行做概率判定。
        26033 => {
            for (amount, duration) in [(290, 700), (220, 700), (50, 1000), (0, 0), (0, 0)] {
                let mut effects = vec![myself(), Effect::Probability(1)];
                if amount > 0 {
                    effects.push(Effect::Restore("hp".into(), "+".into(), amount, duration));
                }
                add(vec![Test::Hit(1)], effects);
            }
        }
        10092 => add(vec![Test::Hit(1)], vec![myself(), Effect::Probability(4)]),
        10094 => add(
            vec![Test::AttackSuccess(1), Test::AttackType("physical".into())],
            vec![myself(), Effect::Probability(1)],
        ),
        33630 => {
            for skill in [mage::LAUNCH_FLUORESCENT, mage::SUN_BURST] {
                add(
                    vec![Test::EventUseSkill("mage".into(), skill)],
                    vec![myself(), Effect::Probability(2)],
                );
            }
        }
        29119 => add(
            vec![Test::AttackSuccess(1)],
            vec![
                Effect::Target("party".into(), None),
                Effect::Probability(2),
                Effect::Duration(60000),
                Effect::ElementalWeapon("water".into()),
            ],
        ),
        27500 => rows.retain(|c| {
            !c.effects
                .iter()
                .any(|e| matches!(e, Effect::AddAbsoluteDamage(_, _, 40)))
        }),
        39361 => {
            for t in rows.iter_mut().flat_map(|row| &mut row.tests) {
                if matches!(t, Test::AttackSuccess(1)) {
                    *t = Test::Hit(1);
                }
            }
        }
        _ => {}
    }
}

impl CharacterRuntime {
    /// 只匹配生效中的武器，损坏、换装与外观不会冒充原来的登记。
    pub fn has_weapon_effect(&self, item: u32) -> bool {
        self.resources.worn_ids[WEAPON_SLOT] == item
    }
}

/// 装备借用的技能可能没有学习，甚至不属于穿戴者的职业。独立保留原版模式表。
#[derive(Default)]
pub(crate) struct EquipmentSkills(
    std::collections::BTreeMap<(i32, u8, u8), crate::skill::CNRDSkill>,
);

impl EquipmentSkills {
    /// 只在本角色首次触发该模式、职业和技能的组合时读取 PVF，不写学习等级与冷却。
    pub(crate) fn lookup(
        &mut self,
        pvf: &dnf_pvf::Archive,
        mode: i32,
        job: u8,
        id: u8,
    ) -> anyhow::Result<&crate::skill::CNRDSkill> {
        use std::collections::btree_map::Entry;
        Ok(match self.0.entry((mode, job, id)) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => {
                let data = crate::skill::learning::load_for_mode(pvf, job, id, mode.try_into()?)?;
                e.insert(crate::skill::CNRDSkill::new(i32::from(id), data))
            }
        })
    }
}
