//! 原 4BEBD0 → 46B550 → 463730 的装备攻击资料追加；与角色面板属性分开消费。
use dnf_pvf::equipment::change_status as stat;
use crate::global::attack::{GetAttackInfoHitDelayRateDamager, SetAttackInfoHitDelayRateDamager};
use crate::global::attack::GetCurrentAttackBonusRate;
use crate::global::motion::GetUniformVelocity;
use crate::attack::AttackInfo;
use dnf_pvf::equipment::Ability;
use serde::{Deserialize, Serialize};

/// 5E3710 的 +8 修改当次 ATK，5B6790 的 +10 共用父项的有效时间和受体武器。
pub(crate) struct CNStriking {
    pub(crate) order: u64,
    pub(crate) stuck: f32,
    pub(crate) color: super::change_weapon_color::CNChangeWeaponColor,
}

impl CNStriking {
    /// 5E3710 直接加到 +108，不受 ATK +1C 武器伤害开关限制，也不改写面板命中率。
    pub(super) fn install(&self, attack: &mut AttackInfo, now: i32) {
        if self.color.active(now) {
            attack.stuck += self.stuck;
        }
    }
}

/// CNChangeStatus 的 +08 → 5B1740。35 只改写新安装 ATK 的 +188，
/// 不修改面板僵直度。先取当时的单精度倍率，百分比行和固定行依次累加。
pub(super) fn install_attack_changes(attack: &mut AttackInfo, changes: &[dnf_pvf::equipment::ChangeStatus]) {
    for c in changes {
        if c.kind == stat::HIT_DELAY_RATE_DAMAGER {
            let current = GetAttackInfoHitDelayRateDamager(attack);
            let add = if c.percent {
                (f64::from(current) * f64::from(c.value) * f64::from(0.01_f32)) as f32
            } else {
                c.value
            };
            SetAttackInfoHitDelayRateDamager(attack, current + add);
        }
    }
}

impl super::runtime_resources::CharacterResources {
    /// 644558、646338、677B18 只在三类物件安装 ATK 时调用一次所属角色的 +8。
    pub(crate) fn install_weapon_attack_change(&self, attack: Option<&mut AttackInfo>, now: i32) {
        if let Some(attack) = attack {
            install_attack_changes(attack, &self.attack_changes);
            if let Some(change) = &self.weapon_attack_change {
                change.install(attack, now);
            }
        }
    }

    /// 5B6640 每次取当前主体和第九槽，换装不重置效果起点。调用者只对实际武器附层提交。
    pub fn weapon_attack_color(&self, weapon: i32) -> Option<(i16, [u8; 4], bool)> {
        self.weapon_attack_change.as_ref()?.color.render(self.now_ms, weapon)
    }
}

/// 4C5BD0 逐个调有效附加的 +8。异常附加和元素附魔的武器条件、槽位规则不同。
pub(crate) struct StatusEnchantment {
    pub order: u64,
    pub skill: i32,
    pub start: i32,
    pub duration: i32,
    pub status: crate::attack::AttackActiveStatus,
}

impl StatusEnchantment {
    /// 5B7510 找到第一个空槽，否则覆盖最后一槽。直接复制参数向量，不累加同名异常。
    pub(super) fn install(&self, attack: &mut AttackInfo, now: i32) {
        if !(0..self.duration).contains(&now.wrapping_sub(self.start)) {
            return;
        }
        let slots = &mut attack.active_status;
        let i = slots.iter().position(|s| s.is_empty()).unwrap_or(slots.len() - 1);
        slots[i].clone_from(&self.status);
    }
}

/// 原 D201EC 的 CNEnchantWeapon。装备分支使用模式 2，寿命和延迟都从挂接时起算。
#[derive(Debug, Clone, Copy)]
pub struct CNEnchantWeapon {
    /// 83A504 的法术来源允许驱散。46EA0A 的装备来源不参与。
    pub(crate) dispel_order: Option<u64>,
    element: i32,
    start: i32,
    duration: i32,
    delay: i32,
    category: i32,
    damage_bonus: i32,
    light_visual: bool,
}

impl CNEnchantWeapon {
    /// 4773C0 → 5B7CD8 的模式 0。等级和状态表上限都从一基转换到零基。
    pub(crate) fn spell(element: i32, level: i32, max_level: i32, now: i32, random: u32) -> Self {
        Self {
            element,
            dispel_order: Some(crate::character::appendage_order()),
            light_visual: false,
            category: 0,
            start: now,
            duration: 10_000,
            delay: (random % 100) as i32,
            damage_bonus: GetUniformVelocity(2., 200., level - 1, max_level - 1),
        }
    }

    /// 5B7C64 和 75D097 的子项记主技能的类别和驱散顺序，与装备和怪物附魔分别回收。
    pub(crate) fn skill_order(&self)->Option<u64> {
        self.dispel_order.filter(|_|matches!(self.category,1 | 0x2f))
    }

    /// 5B8574 光效只在 +98 从零变为一的这一帧创建。
    pub(crate) fn begin_light_visual(&mut self,now:i32)->bool {
        if !self.light_visual || !self.active(now) {return false;}
        self.light_visual=false;
        true
    }

    /// 578EA0 的到期检查也用于仍处在启动延迟中的对象。
    pub(crate) fn expired(&self, now: i32) -> bool {
        !(self.category==0x31 && self.duration==0) && now.wrapping_sub(self.start) >= self.duration
    }

    /// 578EA0 在到达持续时间的那一帧撤销，5B84F0 仅在严格越过延迟后开放效果。
    pub fn active(&self, now: i32) -> bool {
        let elapsed = now.wrapping_sub(self.start);
        elapsed > self.delay && !self.expired(now)
    }

    /// 4C5BD0 → 5B7D80 在所有常驻装备之后插入元素。模式 2 的 +84 加值为零。
    pub fn install(&self, attack: &mut AttackInfo, now: i32) {
        if attack.weapon_damage_apply && self.active(now) {
            attack.elemental_properties.insert(self.element);
            attack.damage_bonus = GetCurrentAttackBonusRate(attack).wrapping_add(self.damage_bonus);
        }
    }

    /// 5B78C0 按火、水、暗、光选择 AD7F30 的图形效果和单色值，透明度取对象时钟。
    pub fn color(&self, now: i32) -> Option<(i16, [u8; 4])> {
        if !self.active(now) {
            return None;
        }
        let phase = now.wrapping_sub(self.start) % 500;
        let alpha = GetUniformVelocity(100., 220., phase.min(500 - phase), 250) as u8;
        Some(match self.element {
            0 => (2, [255, 0, 0, alpha]),
            1 => (2, [0, 0, 255, alpha]),
            2 => (3, [255, 255, 255, alpha]),
            3 => (2, [255, 255, 255, alpha]),
            _ => return None,
        })
    }
}

impl super::runtime::CharacterRuntime {
    /// 6A4DB0 创建的模式二光属性跟随类别 31h 的能力附加，离开单只白虎范围即回收。
    pub(crate) fn sync_baekho(&mut self,active:bool,now:i32) {
        if !active {
            self.resources.enchantments.retain(|e|e.category!=0x31 || e.duration!=0);
        }else if !self.has_baekho(){
            self.resources.enchantments.push(CNEnchantWeapon{
                element:3,category:0x31,dispel_order:None,start:now,duration:0,
                delay:(self.damage.random_value()%100) as i32,damage_bonus:0,light_visual:false,
            });
        }
    }

    /// 物件已回收时也要让受体的光附加再参与一次范围清理。
    pub(crate) fn has_baekho(&self)->bool{
        self.resources.enchantments.iter().any(|e| e.category==0x31 && e.duration==0)
    }

    /// 6F7628 → 4773C0(等级,光,1)。+7C 的物攻倍率由同序号的能力附加提供。
    pub(crate) fn enchant_light(&mut self,duration:i32,now:i32,order:u64) {
        self.resources.enchantments.retain(|e|e.category!=1 || e.skill_order().is_none());
        self.resources.enchantments.push(CNEnchantWeapon{
            element:3,category:1,dispel_order:Some(order),start:now,duration,
            delay:(self.damage.random_value()%100) as i32,damage_bonus:0,light_visual:true,
        });
    }

    /// 75CD7F、75CF82 创建模式二的元素附加，75D097 将其寿命绑定到同一份脉轮。
    pub(crate) fn enchant_chakra(&mut self, element:i32, duration:i32, now:i32, order:u64) {
        self.resources.enchantments.retain(|effect|effect.category!=0x2f || effect.skill_order().is_none());
        self.resources.enchantments.push(CNEnchantWeapon{
            element, category:0x2f, dispel_order:Some(order), start:now, duration,
            delay:(self.damage.random_value()%100) as i32,damage_bonus:0,light_visual:false,
        });
    }

    /// 46E979 → 4773C0 → 5B7BC0。每个有效效果独立调用 92B830(0)，不消耗房间概率序号。
    pub fn enchant_weapon(&mut self, element: i32, duration: i32, now: i32) {
        self.enchant_weapon_category(element, duration, now, 0);
    }

    /// 578F78 按 FD63D8 限制同类实例。类别 93 的上限是 1，类别 0 与装备效果独立共存。
    pub fn enchant_weapon_category(&mut self, element: i32, duration: i32, now: i32, category: i32) {
        if !(0..4).contains(&element) || duration <= 0 {
            return;
        }
        if category == 93 {
            self.resources.enchantments.retain(|effect| effect.category != category);
        }
        self.resources.enchantments.push(CNEnchantWeapon {
            dispel_order: None,
            light_visual: false,
            category,
            damage_bonus: 0,
            element,
            start: now,
            duration,
            delay: (self.damage.random_value() % 100) as i32,
        });
    }
}

impl super::runtime_resources::CharacterResources {
    /// 过期对象不再参与后续 ATK 安装和装备层绘制，已安装的副本保持原值。
    pub fn advance_enchantments(&mut self, now: i32) {
        self.weapon_colors.retain(|e|e.active(now));
        self.weapon_attack_change.take_if(|v| !v.color.active(now));
        self.enchantments
            .retain(|e| !e.expired(now));
    }
}

/// 保留部位及每次单精度相加边界；这是项目类型名，不声称恢复了原 C++ 符号。
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct EquipmentAttackAbility {
    pub slot: u8,
    #[serde(default)]
    pub push_aside: i32,
    #[serde(default)]
    pub lift_up: i32,
    /// 46A890 的实例 ATK 仅向当前攻击提供 +120、+128 这一对数值。
    pub weakness: Option<[f32; 2]>,
    pub elemental_property: Option<i32>,
    pub stuck: f32,
}

/// 4BEBD0 和 677AD0..677B03 都按穿戴顺序把 +B8 作用于新建的 ATK 副本。
pub(crate) fn install_equipment_attacks(attack: &mut AttackInfo, equipment: &[EquipmentAttackAbility]) {
    for ability in equipment {
        ability.install(attack);
    }
}

impl EquipmentAttackAbility {
    /// 从已通过作用域校验的本件或套装公共能力创建来源，不读取条件子段。
    pub fn from_ability(slot: u8, ability: &Ability) -> Self {
        Self {
            slot,
            push_aside: ability.push_aside,
            lift_up: ability.lift_up,
            weakness: None,
            elemental_property: ability.elemental_property,
            stuck: ability.floats.get("[stuck]").copied().unwrap_or_default(),
        }
    }

    /// 463736..4638DE 仅武器应用元素及缺省弱点。之后的三个增量不受部位或应用标志限制。
    pub fn install(&self, attack: &mut AttackInfo) {
        if self.slot == 9 && attack.weapon_damage_apply {
            if let Some(element) = self.elemental_property.filter(|&e| e != 4) {
                attack.elemental_properties.insert(element);
            }
            // 46388F 比较 |p| × FLT_EPSILON 与 |p|，有限值仅 ±0 允许覆盖。
            if attack.weakness[0] == 0.
                && let Some(pair) = self.weakness
            {
                attack.weakness = pair;
            }
        }
        attack.push_aside = attack.push_aside.wrapping_add(self.push_aside);
        attack.lift_up = attack.lift_up.wrapping_add(self.lift_up);
        attack.stuck += self.stuck;
    }
}
