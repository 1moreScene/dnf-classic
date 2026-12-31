//! 原 43B330 重置及 8A19D0 安装后的公共攻击信息；名字按职责命名，未声称恢复原结构符号。
use anyhow::{Result, bail};
use dnf_pvf::attack::{AttackDocument, AttackValue};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[cfg(test)]
#[path = "attack_test.rs"]
mod members_test;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AttackActiveStatus {
    pub status: i32,
    pub probability: f32,
    pub level: i32,
    pub duration: i32,
    pub parameters: Vec<i32>,
}
impl AttackActiveStatus {
    /// 原 ATK 仅 [none] 表示空槽，未识别的编号不能当成空槽覆盖。
    pub(crate) fn is_empty(&self) -> bool {
        self.status == dnf_pvf::active_status::NONE
    }
}

impl Default for AttackActiveStatus {
    /// 原三个状态槽都以状态 18、零参数及空向量重置。
    fn default() -> Self {
        Self {
            status: dnf_pvf::active_status::NONE,
            probability: 0.0,
            level: 0,
            duration: 0,
            parameters: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AttackInfo {
    pub damage: f32,
    pub absolute_damage: i32,
    pub damage_bonus: i32,
    pub attack_type: i32,
    pub weapon_damage_apply: bool,
    pub attack_myself: bool,
    pub attack_friend: bool,
    pub attack_enemy: bool,
    pub elemental_properties: BTreeSet<i32>,
    pub active_status: [AttackActiveStatus; 3],
    pub human_active_status_rate: f32,
    pub damage_reaction: i32,
    pub push_aside: i32,
    pub lift_up: i32,
    pub critical_hit: f32,
    /// 原 +1B4 的运行时追加背击暴击概率，原脚本安装保留重置的零值。
    pub additional_back_critical_hit: f32,
    /// 原 +1BC 的运行时总伤害百分比，原脚本没有给它补造标签。
    pub damage_rate_percent: f32,
    pub stuck: f32,
    pub stuck_prob_increase: bool,
    pub knuck_back: i32,
    pub weakness: [f32; 2],
    pub bounce: i32,
    pub ignore_defense: bool,
    pub human_damage_rate: f32,
    pub fort_damage_rate: f32,
    pub monster_damage_rate: f32,
    pub hit_wav: String,
    pub attack_direction: i32,
    pub hit_attack_type: i32,
    pub blood: bool,
    pub hit_integer: i32,
    pub hit_scale: f32,
    pub hit_direction: i32,
    pub ignore_super_armor: i32,
    pub ignore_weight: i32,
    pub hp_drain: bool,
    pub mp_drain: bool,
    pub is_hit_number_increasing: bool,
}
impl Default for AttackInfo {
    /// 原 43B330 的完整脚本可见缺省值，不从出现最多的来源 ATK 推断默认值。
    fn default() -> Self {
        Self {
            damage: 0.0,
            absolute_damage: 0,
            damage_bonus: 0,
            attack_type: 0,
            weapon_damage_apply: false,
            attack_myself: false,
            attack_friend: false,
            attack_enemy: true,
            elemental_properties: BTreeSet::new(),
            active_status: std::array::from_fn(|_| AttackActiveStatus::default()),
            human_active_status_rate: 1.0,
            damage_reaction: 1,
            push_aside: 0,
            lift_up: 0,
            critical_hit: 0.0,
            additional_back_critical_hit: 0.0,
            damage_rate_percent: 100.0,
            stuck: 0.0,
            stuck_prob_increase: false,
            knuck_back: 0,
            weakness: [0.0; 2],
            bounce: 0,
            ignore_defense: false,
            human_damage_rate: 100.0,
            fort_damage_rate: 100.0,
            monster_damage_rate: 100.0,
            hit_wav: String::new(),
            attack_direction: 1,
            hit_attack_type: 5,
            blood: false,
            hit_integer: -1,
            hit_scale: -1.0,
            hit_direction: 0,
            ignore_super_armor: 0,
            ignore_weight: 0,
            hp_drain: false,
            mp_drain: false,
            is_hit_number_increasing: true,
        }
    }
}

/// 原文本枚举未识别时保留既有值，不能把拼写近似值改为某个已知分支。
fn install_enum(destination: &mut i32, text: &str, values: &[&str]) {
    if let Some(index) = values.iter().position(|value| *value == text) {
        *destination = index as i32;
    }
}
impl AttackInfo {
    /// 899A30 的火、水、暗、光之后是无属性编号。
    pub(crate) const NO_ELEMENT: i32 = 4;

    /// A331 只改当前 ATK 的攻击种类。武器、伤害反应和元素位分别由各自字段控制。
    #[allow(non_snake_case)]
    pub(crate) fn setAttackType(&mut self, value: i32) {
        self.attack_type = value;
    }

    /// A332 472480 只投影四个有效属性，936650 的无属性要求四者全部缺失。
    #[allow(non_snake_case)]
    pub(crate) fn isValidElement(&self, element: i32) -> bool {
        if element == Self::NO_ELEMENT {
            self.elemental_properties.range(0..Self::NO_ELEMENT).next().is_none()
        } else {
            (0..Self::NO_ELEMENT).contains(&element) && self.elemental_properties.contains(&element)
        }
    }

    /// A334 按 85852B 的完整替换顺序清空再写入。装备附加元素和脚本逐项装填保留并集。
    #[allow(non_snake_case)]
    pub(crate) fn setElement(&mut self, element: i32) {
        self.elemental_properties.clear();
        self.elemental_properties.insert(element);
    }

    /// 4700D0 检查 +1C、+00 和 +08。4FD2C0 未通过时返回零伤害，仍可产生受击动作。
    pub fn has_damage(&self) -> bool {
        self.weapon_damage_apply || self.damage > 0. || self.absolute_damage > 0
    }

    /// 4C1CB4、4C1D05 查询 +178。返回延时附加的资源种类，真为 HP、假为 MP，空为直接命中。
    pub(crate) fn delayed_hit_hp(&self) -> Option<bool> {
        match self.hit_attack_type {
            2 => Some(true),
            4 => Some(false),
            _ => None,
        }
    }

    /// 4C1D5B 从两种延时挂接直接跳至 +404，绕过 4C1E0E 的即时 14h。命中回调和反应仍执行。
    pub(crate) fn reports_hit_damage(&self) -> bool {
        self.has_damage() && self.delayed_hit_hp().is_none()
    }

    /// 4F941E 与伤害入口共用三项条件，完全无伤害的辅助碰撞不延长连击。
    pub fn can_combo(&self) -> bool {
        self.has_damage()
    }

    /// 4F98F0 除三种伤害来源外也接受带受击反应的攻击，再由目标 +480 判断当前动作。
    pub fn can_counter_attack(&self) -> bool {
        self.can_combo() || self.damage_reaction != 0
    }

    /// 4BE45B..4BE49D 在霸体和死亡分支之前排除无反应及人型护甲例外。
    pub fn reacts_to_hit(&self, human_armor: bool) -> bool {
        self.damage_reaction != 0 && !(self.damage_reaction == 3 && human_armor)
    }

    /// 4FB855..4FBA32 的受击音效选择，STUCK 时不播放本次 hit wav。
    pub fn hit_sound(&self, stuck: bool) -> &str {
        if !stuck {
            &self.hit_wav
        } else if self.blood {
            "STUCK_BLADE"
        } else {
            "STUCK_BLUNT"
        }
    }
    /// 944324、773481、603BE0 按原槽序查找首个空槽，已满时没有可追加位置。
    pub(crate) fn first_empty_status(&mut self) -> Option<&mut AttackActiveStatus> {
        self.active_status.iter_mut().find(|slot| slot.is_empty())
    }

    /// 944324 在第一个空槽写入类型、概率和等级，保留该槽原有的时长与参数。
    pub fn add_active_status(
        &mut self,
        p: dnf_protocol::peer::AddAttackActiveStatusPacket,
    ) -> bool {
        if p.status >= dnf_protocol::peer::ACTIVE_STATUS_COUNT {
            return false;
        }
        let Some(s) = self.first_empty_status() else {
            return false;
        };
        s.status = p.status.into();
        s.probability = f32::from(p.probability) * 0.01;
        s.level = p.level.into();
        true
    }
    /// 5113B0 加载 MOB 的攻击资料时用实例等级修正非空槽。脚本值是有符号偏移，
    /// 512ED3、513021 均先复制模板再加一次，命中重播和直接异常请求不能再加。
    pub(crate) fn from_monster_script(raw: &[u8], level: i32) -> Result<Self> {
        let mut attack = Self::from_script(raw)?;
        for slot in &mut attack.active_status {
            if !slot.is_empty() {
                slot.level = slot.level.wrapping_add(level);
            }
        }
        Ok(attack)
    }

    /// 角色、怪物和被动对象共用原 8A19D0 的播放读取与安装顺序。
    pub fn from_script(raw: &[u8]) -> Result<Self> {
        Self::from_document(&AttackDocument::parse_for_playback(raw)?)
    }
    /// 按原声明顺序安装全部 ATK 标签；重复标量覆盖，元素去重，状态参数追加。
    pub fn from_document(document: &AttackDocument) -> Result<Self> {
        let mut result = Self::default();
        for declaration in &document.declarations {
            let tag = declaration.tag.as_str();
            match (tag, &declaration.value) {
                ("[damage]", AttackValue::Float(value)) => result.damage = *value,
                ("[absolute damage]", AttackValue::Integer(value)) => {
                    result.absolute_damage = *value
                }
                ("[damage bonus]", AttackValue::Integer(value)) => result.damage_bonus = *value,
                ("[attack type]", AttackValue::Text(value)) => install_enum(
                    &mut result.attack_type,
                    value,
                    &["[physic]", "[magic]", "[ignore defense]"],
                ),
                ("[weapon damage apply]", AttackValue::Integer(value)) => {
                    result.weapon_damage_apply = *value != 0
                }
                ("[attack myself]", AttackValue::Integer(value)) => {
                    result.attack_myself = *value != 0
                }
                ("[attack friend]", AttackValue::Integer(value)) => {
                    result.attack_friend = *value != 0
                }
                ("[attack enemy]", AttackValue::Integer(value)) => {
                    result.attack_enemy = *value != 0
                }
                ("[elemental property]", AttackValue::Text(value)) => {
                    let element = dnf_pvf::attack::elemental_property(value);
                    if element != Self::NO_ELEMENT {
                        result.elemental_properties.insert(element);
                    } else {
                        result.elemental_properties.clear();
                    }
                }
                ("[active status]", AttackValue::ActiveStatus(value)) => {
                    // 原 8A19D0 根据第一个槽是否仍为 none 选择 0 或 1，并不会依声明次数依次占满三个槽。
                    let index = usize::from(!result.active_status[0].is_empty());
                    let status = &mut result.active_status[index];
                    install_enum(
                        &mut status.status,
                        &value.status,
                        &dnf_pvf::active_status::NAMES,
                    );
                    status.probability = value.probability;
                    status.level = value.level;
                    if let Some(duration) = value.duration {
                        status.duration = duration;
                    }
                    status.parameters.extend_from_slice(&value.parameters);
                }
                ("[damage reaction]", AttackValue::Text(value)) => install_enum(
                    &mut result.damage_reaction,
                    value,
                    &["[none]", "[damage]", "[down]", "[damage except human]"],
                ),
                ("[push aside]", AttackValue::Integer(value)) => result.push_aside = *value,
                ("[lift up]", AttackValue::Integer(value)) => result.lift_up = *value,
                ("[critical hit]", AttackValue::Float(value)) => result.critical_hit = *value,
                ("[stuck]", AttackValue::Float(value)) => result.stuck = *value,
                ("[stuck prob increase]", AttackValue::Integer(value)) => {
                    result.stuck_prob_increase = *value != 0
                }
                ("[knuck back]", AttackValue::Integer(value)) => result.knuck_back = *value,
                ("[weakness]", AttackValue::Weakness(value)) => result.weakness = *value,
                ("[bounce]", AttackValue::Integer(value)) => result.bounce = *value,
                ("[ignore defense]", AttackValue::Integer(value)) => {
                    result.ignore_defense = *value != 0
                }
                ("[human damage rate]", AttackValue::Float(value)) => {
                    result.human_damage_rate = *value
                }
                ("[fort damage rate]", AttackValue::Float(value)) => {
                    result.fort_damage_rate = *value
                }
                ("[monster damage rate]", AttackValue::Float(value)) => {
                    result.monster_damage_rate = *value
                }
                ("[hit wav]", AttackValue::Text(value)) => result.hit_wav = value.clone(),
                ("[attack direction]", AttackValue::Text(value)) => install_enum(
                    &mut result.attack_direction,
                    value,
                    &["[hit lift up]", "[hit horizon]", "[hit down]"],
                ),
                ("[hit info]", AttackValue::HitInfo(value)) => {
                    install_enum(
                        &mut result.hit_attack_type,
                        &value.attack,
                        &["[blow]", "[cut]", "[burn]", "[etc]", "[mana burn]"],
                    );
                    match value.blood.as_str() {
                        "[blood]" => result.blood = true,
                        "[no blood]" => result.blood = false,
                        _ => {}
                    }
                    crate::global::attack::SetCurrentAttackeHitStunTime(&mut result, value.integer);
                    crate::global::attack::SetAttackInfoHitDelayRateDamager(&mut result, value.scale);
                }
                ("[hit direction]", AttackValue::Text(value)) => install_enum(
                    &mut result.hit_direction,
                    value,
                    &["[auto]", "[front]", "[back]", "[outer]", "[inner]"],
                ),
                ("[ignore super armor]", AttackValue::Integer(value)) => {
                    result.ignore_super_armor = *value
                }
                ("[ignore weight]", AttackValue::Integer(value)) => result.ignore_weight = *value,
                ("[hp drain]", AttackValue::Integer(value)) => result.hp_drain = *value != 0,
                ("[mp drain]", AttackValue::Integer(value)) => result.mp_drain = *value != 0,
                ("[human active status rate]", AttackValue::Float(value)) => {
                    result.human_active_status_rate =
                        (f64::from(*value) * f64::from(0.01_f32)) as f32
                }
                ("[is hit number increasing]", AttackValue::Integer(value)) => {
                    result.is_hit_number_increasing = *value != 0
                }
                _ => bail!(
                    "invalid ATK declaration at line {}: {tag}",
                    declaration.line
                ),
            }
        }
        Ok(result)
    }
}
