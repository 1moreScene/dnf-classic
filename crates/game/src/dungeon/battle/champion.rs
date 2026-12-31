//! 5100F0 的精英元素和 +26F0 属性序列。仅在建怪时推进房间种子，不依赖帧率和控制权。
use crate::global::attack::GetAttackType;
use super::{Doc, Monster, State, native_rtti};
use crate::random::next_15_bits;

// 8EB641…8EB6C7 的 E97DD0、FED0D0。9291C3 的 EA3158 按同一顺序抽签。
pub(super) const PROPERTIES: [(&str, u32); 28] = [
    ("[Immune-Magic]", 0x1ff00),
    ("[Immune-Physic]", 0x0ff01),
    ("[Enhance-Physicaldefense]", 0x2ff02),
    ("[Enhance-Magicaldefense]", 0x2ff03),
    ("[Immune-Fire]", 0x30004),
    ("[Immune-Water]", 0x30005),
    ("[Immune-Light]", 0x30006),
    ("[Immune-Dark]", 0x30007),
    ("[Immune-ActiveStatus]", 0x40008),
    ("[Enchant-Fire]", 0x3fe09),
    ("[Enchant-Water]", 0x3fe0a),
    ("[Enchant-Light]", 0x3fe0b),
    ("[Enchant-Dark]", 0x3fe0c),
    ("[Speedup-Move]", 0x2000d),
    ("[Speedup-Attack]", 0x3000e),
    ("[Speedup-Hitrecovery]", 0x3000f),
    ("[Speedup-Wakeup]", 0x20010),
    ("[Speedup-Hpregen]", 0x40011),
    ("[Etc-Neverfly]", 0x10012),
    ("[Etc-Reserrection]", 0x20013),
    ("[onAttack-stun]", 0x2fd14),
    ("[onAttack-bleeding]", 0x2fd15),
    ("[onAttack-confuse]", 0x2fd16),
    ("[onAttack-slow]", 0x2fd17),
    ("[onAttack-lightning]", 0x2fd18),
    ("[onAttack-poison]", 0x2fd19),
    ("[onAttack-blind]", 0x2fd1a),
    ("[high-activestatus]", 0x3001b),
];

/// 8EB6B4 未匹配的字符串不进入摆放行 +28。保留匹配顺序，互斥检查留给 9290B0。
pub(super) fn declared(names: &[String]) -> Vec<u32> {
    names
        .iter()
        .filter_map(|name| {
            PROPERTIES
                .iter()
                .find(|(tag, _)| tag == name)
                .map(|&(_, code)| code)
        })
        .collect()
}

/// 9290B0 按第三字节查 EA31C8。相同编号或相同 FD、FE、FF 组都不重复扣点。
fn add(properties: &mut Vec<u32>, points: &mut i32, code: u32) {
    let cost = [10, 8, 5, 3, 2][(code >> 16) as usize];
    let group = code & 0xff00;
    if *points >= cost
        && !properties
            .iter()
            .any(|&p| p == code || (group >= 0xfd00 && p & 0xff00 == group))
    {
        *points -= cost;
        properties.push(code);
    }
}

/// 49564D 重置后由 926B40 先抽元素。929270 取通知等级，指定属性不够点时跳过且不补抽。
pub(super) fn select(doc: &Doc, level: u8, mut seed: u32, declared: &[u32]) -> (usize, Vec<u32>) {
    let elements = doc.champion_elements();
    let roll = next_15_bits(&mut seed) as usize;
    let element = if elements.is_empty() {
        roll % 4 + 1
    } else {
        elements[roll % elements.len()]
    };
    let mut points =
        crate::numeric::truncate_i32((f64::from(level) - 1.) * f64::from(0.2_f32) + 2.);
    let mut properties = Vec::new();
    if declared.is_empty() {
        // 9291A0 先模 28 再排除指定专用项，拒绝也消耗一次抽取。
        for _ in 0..0xaf0 {
            if points < 2 {
                break;
            }
            let code = PROPERTIES[next_15_bits(&mut seed) as usize % PROPERTIES.len()].1;
            if !matches!(code, 0xff01 | 0x1ff00 | 0x30004..=0x30007 | 0x40008
                | 0x3fe09..=0x3fe0c | 0x20013)
            {
                add(&mut properties, &mut points, code);
            }
        }
    } else {
        for &code in declared {
            add(&mut properties, &mut points, code);
        }
    }
    (element, properties)
}

use super::{AttackInfo, MonsterDisplay, Motion, health};
use crate::character::active_status::ActiveStatus;
use crate::numeric::truncate_i32;
use std::{borrow::Cow, sync::Arc};

impl MonsterDisplay {
    /// 501380 按 +26F0 完整编号判断。低字节只作为原属性表下标。
    fn option(&self, index: usize) -> bool {
        self.properties.contains(&PROPERTIES[index].1)
    }

    /// 925878/9258C1 按 +2268 的档位处理 926B40 的结果。无属性写 +28、+38。
    pub(super) fn apply_element(
        &self,
        kind: u8,
        values: &mut dnf_pvf::monster::BaseParameter,
        resistance: &mut [i32; 4],
    ) {
        let Some(element) = self.element else { return };
        let tier = usize::from(crate::combat::is_super_champion(kind));
        if let Some(value) = resistance.get_mut(element) {
            *value = truncate_i32(
                f64::from(*value)
                    + f64::from(150i32.wrapping_sub(*value)) * f64::from([0.3_f32, 0.5][tier]),
            );
        } else if element == 4 {
            for value in &mut values[1..=2] {
                *value = truncate_i32(f64::from(*value) * [1.5, 2.][tier]);
            }
        }
    }

    /// 925800 在难度修正之后写回。+2B8/+2D8 是装备防御，不能改体力、精神。
    pub(super) fn apply_abilities(
        &self,
        values: &mut dnf_pvf::monster::BaseParameter,
        rates: &mut health::Rates,
        resistances: &mut [i32; 18],
        down: &mut Option<Motion>,
    ) {
        if self.element.is_none() {
            return;
        }
        for (index, value, factor) in [
            (13, &mut rates.movement, 1.5),
            (14, &mut rates.attack, 2.),
            (15, &mut rates.recovery, 2.),
        ] {
            if self.option(index) {
                *value = truncate_i32(f64::from(*value) * factor);
            }
        }
        for (index, column) in [(2, 8), (3, 10)] {
            if self.option(index) {
                values[column] = truncate_i32(f64::from(values[column]) * 2.5);
            }
        }
        rates.stuck = rates.stuck.wrapping_add(50);
        // 5108DE、51094A 都落到 AD8030 的末帧 +2C。换装重组也要从相同延迟开始。
        if self.option(16)
            && let Some(motion) = down
        {
            for clip in [&mut motion.clip, &mut motion.body_clip] {
                if let Some(last) = Arc::make_mut(clip).frames.last_mut() {
                    crate::global::animation::SetFrameDelayTime(last, 0);
                }
            }
        }
        // 92ABC0 将抗性列转为异常编号。510B34 跳过武器破坏、非异常属性和编号大于 15 的项。
        if self.option(27) {
            for (id, value) in resistances.iter_mut().enumerate() {
                if matches!(id, 0..=9 | 11 | 15) {
                    *value = value.wrapping_add(100i32.wrapping_sub(*value) / 4);
                }
            }
        }
    }

    /// 5067A0 的防御类型 2。任一攻击元素命中即可，暗、光的属性表顺序与 ATK 编号相反。
    pub(super) fn immune(&self, attack: &AttackInfo) -> bool {
        if self.properties.is_empty() {
            return false;
        }
        (GetAttackType(attack) == 1 && self.option(0))
            || (GetAttackType(attack) == 0 && self.option(1))
            || attack.elemental_properties.iter().any(|&e| match e {
                0..=3 => self.option([4, 5, 7, 6][e as usize]),
                _ => false,
            })
    }

    /// 510668 的常驻属性和 4ABF90 的独立对象均删除无属性，保留原有元素。只修改本次 ATK。
    pub(super) fn enchanted<'a>(
        &self,
        attack: &'a AttackInfo,
        passive: bool,
    ) -> Cow<'a, AttackInfo> {
        let mut result = Cow::Borrowed(attack);
        if self.element.is_some() {
            for (index, element) in [(9, 0), (10, 1), (11, 3), (12, 2)] {
                if self.option(index) {
                    let elements = &mut result.to_mut().elemental_properties;
                    elements.remove(&4);
                    elements.insert(element);
                }
            }
            // 4AC108 在四个分支合流后对独立对象的 ATK+0 只乘一次。
            if passive {
                result.to_mut().damage *= 1.05;
            }
        }
        result
    }

    /// 507FA0 在七个互斥属性中取首个，返回 FECD90 的异常编号。
    pub(super) fn attack_status(&self) -> Option<ActiveStatus> {
        use ActiveStatus::*;
        self.properties.iter().find_map(|&code| {
            (0x2fd14..=0x2fd1a).contains(&code).then(|| {
                [Stun, Bleeding, Confuse, Slow, Lightning, Poison, Blind][(code - 0x2fd14) as usize]
            })
        })
    }

    /// 507206 的复活能力在共享模板中只决定是否需要加载 48001。
    pub(super) fn resurrection(&self) -> bool {
        self.option(19)
    }
}

impl Monster {
    /// 502DF8 只改变没有目标时的恢复端点。
    pub(super) fn champion_regeneration(&self) -> bool {
        self.display().option(17)
    }

    /// 4CAC71 在浮空距离和随机浮动计算后替换传给 522B60 的参数。
    pub(super) fn fall_distance(&self, distance: i32) -> i32 {
        if self.display().option(18) {
            0
        } else {
            distance
        }
    }

    /// 4C4097 在 +42C 拒绝安装，包括接收 0E 时的同一入口。
    pub(super) fn status_immune(&self) -> bool {
        self.display().option(8)
    }

    /// 507100 只移除当前实例的复活项，后面的文字应前移一行。
    pub fn champion_properties(&self) -> impl Iterator<Item = &u32> {
        self.display()
            .properties
            .iter()
            .filter(|&&code| !self.resurrected || code != PROPERTIES[19].1)
    }
}

impl Monster {
    /// 503F0F、503F6F 与派生 +574 的入口检查。入场、潜地和伪装期间不画姓名或属性。
    pub fn overhead_offset(&self) -> Option<i32> {
        let index = self.info.monster_index;
        if native_rtti::hide_monster_name(index)
            || self.camouflaged()
            || (self.state == State::ComeIn && !self.rising())
            || self.attack_motion.underground.is_some()
        {
            return None;
        }
        // 81E78E 按 +CC 朝向平移后进入 503EF0。
        Some(if native_rtti::lotus_name(index) {
            if self.right { 90 } else { -90 }
        } else {
            0
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 与 test_monster_overhead.py 隔离执行的 926B40、929270 比较完整编号序列。
    #[test]
    fn champion_properties() -> anyhow::Result<()> {
        let data: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../docs/resources/evidence/monster-overhead.json"
        ))?;
        assert_eq!(serde_json::json!(PROPERTIES), data["properties"]);
        for sample in data["samples"].as_array().unwrap() {
            let mut script = String::from("[common champion elemental property] ");
            for id in sample["elements"].as_array().unwrap() {
                let name = ["fire", "water", "dark", "light", "no"][id.as_u64().unwrap() as usize];
                script.push_str(&format!("`[{name} element]` "));
            }
            script.push_str("[/common champion elemental property]");
            let doc = Doc::parse(script.as_bytes())?;
            let codes: Vec<u32> = serde_json::from_value(sample["declared"].clone())?;
            let (element, result) = select(
                &doc,
                sample["level"].as_u64().unwrap() as u8,
                sample["seed"].as_u64().unwrap() as u32,
                &codes,
            );
            assert_eq!(element, sample["element"]);
            assert_eq!(serde_json::json!(result), sample["codes"]);
        }
        Ok(())
    }
}
