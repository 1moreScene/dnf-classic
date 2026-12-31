//! 4DEF10 的本机穿戴检查和 45C950 的逐部位抽样。33h 回执前不改动实例耐久。
use crate::global::object::IsMyControlObject;
use super::EquipmentBonuses;
use crate::{
    attack::AttackInfo, character::runtime::CharacterRuntime,
    combat::defense_response::DefenseResponse, numeric::truncate_i32, skill::WeaponEffectType,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::{character::Document, parameter::EtcParameterDocument};

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Wear {
    rates: [i32; 3],
    skill: f32,
    slots: u32,
    gunner: bool,
    adjustment: [f32; 2],
    pub(crate) weapon_reduction: i32,
    pub(crate) armor_reduction: i32,
}

impl Wear {
    // CF7A20 在收到频道倍率覆盖之前的初值。
    const DEFAULT_SCALE: i32 = 1000;
    /// 44BE3A..44BF47 的三个整数和独立浮点值。频道未发倍率变更时使用 CF7A20 的千分之一千。
    pub(crate) fn load(parameters: &EtcParameterDocument) -> Result<Self> {
        let get = |tag: &str| {
            parameters
                .declarations
                .iter()
                .rev()
                .find(|v| v.tag == tag)
                .with_context(|| format!("missing {tag}"))
        };
        let rates = &get("[durability decrease rate]")?.values;
        ensure!(rates.len() == 3, "invalid durability decrease rate");
        let [skill] = get("[skill durability decrease rate]")?.floats()?;
        Ok(Self {
            rates: [
                rates[0].integer()?,
                rates[1].integer()?,
                rates[2].integer()?,
            ],
            skill,
            ..Self::default()
        })
    }

    /// 召唤、怪物和其他仅借用异常表的对象不能借用玩家穿戴。
    pub(crate) fn without_owner(self) -> Self {
        Self {
            rates: self.rates,
            skill: self.skill,
            ..Self::default()
        }
    }

    /// 4DEFBC..4DF040 两次截断，中间的武器修正来自命中资料，并非 MP 和冷却倍率。
    fn skill_rate(self, value: i32, kind: WeaponEffectType) -> i32 {
        let scale =
            (f64::from(self.skill) * f64::from(Self::DEFAULT_SCALE) * f64::from(0.001_f32)) as f32;
        let base = truncate_i32(f64::from(scale) * f64::from(value));
        let change = match kind {
            WeaponEffectType::Physical => self.adjustment[0],
            WeaponEffectType::Magical => self.adjustment[1],
            WeaponEffectType::None => return base,
        };
        truncate_i32(f64::from(base as f32) * (1. + f64::from(change)))
    }

    /// 780ED0 先用破极兵刃倍率截断，再按武器节制的剩余百分比截断。
    pub(crate) fn ordinary_rate(self, slot: u8, multiplier: Option<i32>) -> i32 {
        let mut rate = self.rate(slot);
        if slot == 9 {
            if let Some(percent) = multiplier {
                rate = rate.wrapping_mul(percent) / 100;
            }
        }
        // 780F60 非武器沿用频道倍率截断后的基数，不受破极兵刃和武器节制影响。
        let reduction = if slot == 9 {
            self.weapon_reduction
        } else {
            self.armor_reduction
        };
        rate.wrapping_mul(100i32.wrapping_sub(reduction)) / 100
    }

    /// 79FDD0、79FE00、7A9AF0 区分普通武器、非武器和枪手武器。
    fn rate(self, slot: u8) -> i32 {
        self.rates[if slot != 9 {
            1
        } else if self.gunner {
            2
        } else {
            0
        }]
        .wrapping_mul(Self::DEFAULT_SCALE)
            / 1000
    }
}

impl EquipmentBonuses {
    /// 只为频道玩家安装可磨损部位，普通换装和损坏回执均重新生成。APC 不持有背包。
    pub fn install_wear(&self, runtime: &mut CharacterRuntime, doc: &Document) -> Result<()> {
        let wear = &mut runtime.resources.statuses.wear;
        let index = self.weapon_index()?;
        let hit = doc
            .weapon_hit_info
            .as_ref()
            .and_then(|v| v.get(index))
            .context("weapon hit information missing")?;
        wear.adjustment = [
            hit.float_parameters[1] as f32,
            hit.float_parameters[2] as f32,
        ];
        wear.gunner = matches!(self.job, 2 | 5);
        wear.slots = self.wear_slots;
        Ok(())
    }
}

impl CharacterRuntime {
    /// 45C950 无装备和耐久为零均不推进随机数。成功后交给既有频道队列。
    pub(crate) fn request_wear(&mut self, slot: u8, rate: i32) {
        let s = &mut self.resources.statuses;
        if !self.controlling || s.wear.slots & (1 << slot) == 0 {
            return;
        }
        let rate = if rate == -1 {
            s.wear.ordinary_rate(slot, self.common_skills.weapon_wear_percent())
        } else {
            rate
        };
        if ((self.damage.random_value() % 1000) as i32) < rate {
            s.durability_requests.push(slot);
        }
    }

    /// 4E9D8F 在技能通知被接受时执行一次，无须等待命中。
    pub(crate) fn skill_wear(&mut self, value: i32, kind: WeaponEffectType) {
        self.skill_wear_with_percent(value, kind, None);
    }

    /// 705660 先由 4DEF70 截断基础概率，再乘职业技能的百分比。最终仍只进行一次 45C950 抽样。
    pub(crate) fn skill_wear_with_percent(
        &mut self,
        value: i32,
        kind: WeaponEffectType,
        percent: Option<i32>,
    ) {
        if IsMyControlObject(self) && !self.hp.dead {
            let base = self.resources.statuses.wear.skill_rate(value, kind);
            self.request_wear(9, percent.map_or(base, |v| v.wrapping_mul(base) / 100));
        }
    }

    /// 4E0FA0 在异常、扣血及受击状态切换之前使用同一次防御查询的两个输出。
    pub(crate) fn defense_wear(
        &mut self,
        attack: &AttackInfo,
        response: DefenseResponse,
        stuck: bool,
    ) {
        if !IsMyControlObject(self)
            || self.hp.dead
            || stuck
            || !attack.can_combo()
            || response.damage_percent <= 0
            || response.kind == 2
            || self.hit_damage_type() == 2
        {
            return;
        }
        let mut slots = self.resources.statuses.wear.slots & !(1 << 9);
        while slots != 0 {
            self.request_wear(slots.trailing_zeros() as u8, -1);
            slots &= slots - 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::{character_hit::HitCharacter, hit_receive::HitCallback};
    use crate::jobs::player::PlayerCharacter;
    use crate::random::SeededRandom;

    /// 固定时钟，令 92B830 的下一次余数恰好落在被测边界。
    fn seed_for(remainder: u32) -> u32 {
        (0..)
            .find(|&seed| SeededRandom { seed }.next_value() % 1000 == remainder)
            .unwrap()
    }

    /// 通过实际穿戴和本体回调验证 33 请求，含技能通知、耗尽、远端和临界抽样。
    #[test]
    fn equipment_wear_callbacks() -> Result<()> {
        use crate::character::equipment::EquipmentRules;
        use dnf_protocol::player::EquippedItem;
        let pvf = dnf_pvf::Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
        let rules = EquipmentRules::load(&pvf)?;
        let (_, doc) = Document::for_job(&pvf, 0)?;
        let item = |id, slot| EquippedItem {
            id,
            slot,
            durability: 2,
            additional: 0,
            attribute: 0,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        };
        let mut items = [item(27675, 9), item(10442, 11)];
        let bonuses = rules.collect(&pvf, &catalog, 0, &items)?;
        let mut p = PlayerCharacter::load_job(&pvf, 0, [0.; 3], bonuses.weapon_index()?, 0, 1, 0)?;
        bonuses.install_wear(&mut p.runtime, &doc)?;
        let mut table = p.runtime.resources.statuses.wear;
        assert_eq!(table.slots, (1 << 9) | (1 << 11));
        assert_eq!([table.rate(9), table.rate(11)], [8, 20]);
        table.gunner = true;
        assert_eq!(table.rate(9), 7);
        table.adjustment = [0.2, -0.95];
        assert_eq!(table.skill_rate(20, WeaponEffectType::None), 12);
        assert_eq!(table.skill_rate(20, WeaponEffectType::Physical), 14);
        assert_eq!(table.skill_rate(20, WeaponEffectType::Magical), 0);
        p.runtime.damage.clock = || 0;
        p.runtime.controlling = true;
        p.runtime.resources.motions.attack.weapon_damage_apply = true;
        for (draw, stuck, control, count) in [
            (7, false, true, 1),
            (8, false, true, 0),
            (0, true, true, 0),
            (0, false, false, 0),
        ] {
            p.runtime.controlling = control;
            p.runtime.damage.random.borrow_mut().seed = seed_for(draw);
            p.hit_notification(HitCallback::Attacker, stuck)?;
            assert_eq!(
                std::mem::take(&mut p.runtime.resources.statuses.durability_requests),
                vec![9; count]
            );
        }
        p.runtime.controlling = true;
        // 679D6A 在 STUCK 后也尝试枪手武器。装备物件使用相同回调但不能再扣一次武器。
        let def = crate::passive_object::ObjectDefinition::load(&pvf, 5000)?;
        p.objects
            .create_stationary(def.into(), [0; 3], true, 0, 0, (0xf000, Some(17)))?;
        let o = &mut p.objects.instances[0];
        o.piercing_power = None;
        p.runtime.resources.statuses.wear.gunner = true;
        for (bullet, draw, count) in [(false, 0, 0), (true, 6, 1), (true, 7, 0)] {
            o.gunner_bullet = bullet;
            p.runtime.damage.random.borrow_mut().seed = seed_for(draw);
            crate::combat::character_hit::passive_attacker_hit(&mut p.runtime, o, true, || Ok(0))?;
            assert_eq!(
                std::mem::take(&mut p.runtime.resources.statuses.durability_requests),
                vec![9; count]
            );
        }
        p.runtime.resources.statuses.wear.gunner = false;
        p.runtime.damage.random.borrow_mut().seed = seed_for(19);
        let attack = p.runtime.resources.motions.attack.clone();
        let response = DefenseResponse {
            kind: 0,
            damage_percent: 100,
        };
        p.runtime.defense_wear(
            &attack,
            DefenseResponse {
                kind: 2,
                ..response
            },
            false,
        );
        p.runtime.defense_wear(&attack, response, true);
        p.runtime.defense_wear(&attack, response, false);
        assert_eq!(
            std::mem::take(&mut p.runtime.resources.statuses.durability_requests),
            [11]
        );
        // 普通受击也会磨损破甲异常范围以外的腰带，频道和对等端必须接受同一槽。
        let belt = item(16000, 15);
        rules
            .collect(&pvf, &catalog, 0, &[belt])?
            .install_wear(&mut p.runtime, &doc)?;
        p.runtime.damage.random.borrow_mut().seed = seed_for(19);
        p.runtime.defense_wear(&attack, response, false);
        let slots = std::mem::take(&mut p.runtime.resources.statuses.durability_requests);
        assert_eq!(slots, [15]);
        assert!(slots.into_iter().all(dnf_protocol::inventory::equipment_wear_slot));
        bonuses.install_wear(&mut p.runtime, &doc)?;
        p.runtime.damage.random.borrow_mut().seed = seed_for(11);
        p.runtime.skill_wear(20, WeaponEffectType::None);
        assert_eq!(
            std::mem::take(&mut p.runtime.resources.statuses.durability_requests),
            [9]
        );
        p.install_skills(&pvf, &[[5, 1]])?;
        let skill = crate::character::skill_use::SkillUseNotification {
            skill: 5,
            level: 1,
            remaining_mp: 0,
            run_skill_hooks: false,
        };
        let rate = p
            .runtime
            .resources
            .statuses
            .wear
            .skill_rate(20, WeaponEffectType::Magical);
        assert!(rate > 0);
        for (draw, count) in [(rate - 1, 1), (rate, 0)] {
            p.runtime.damage.random.borrow_mut().seed = seed_for(draw as u32);
            p.receive_skill_use(&skill)?;
            assert_eq!(
                std::mem::take(&mut p.runtime.resources.statuses.durability_requests),
                vec![9; count]
            );
        }
        items[0].durability = 0;
        rules
            .collect(&pvf, &catalog, 0, &items)?
            .install_wear(&mut p.runtime, &doc)?;
        p.runtime.damage.random.borrow_mut().seed = seed_for(0);
        p.hit_notification(HitCallback::Attacker, false)?;
        assert!(p.runtime.resources.statuses.durability_requests.is_empty());
        assert_eq!(p.runtime.damage.random.borrow().seed, seed_for(0));
        Ok(())
    }
}
