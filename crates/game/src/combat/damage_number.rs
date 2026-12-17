//! 4BBE00、944890 与 4A5350。显示值、实际扣减和剩余生命分别传递。
use super::{damage::DamageCalculationResult, hit_dispatch::quantize_hit_contact};
use crate::{collision::CollisionBox, numeric::truncate_i32};
use dnf_protocol::peer::HpDamagePacket;

/// 控制端从同一次结算生成本机与对等端共用的通知。
pub fn report(
    attacker: [u16; 2],
    target: [u16; 2],
    contact: CollisionBox,
    value: DamageCalculationResult,
    before: i32,
    hp: i32,
    response: u8,
) -> HpDamagePacket {
    let (contact_x_bits, contact_remaining) = quantize_hit_contact(contact);
    HpDamagePacket {
        attacker,
        target,
        contact_x_bits,
        contact_remaining,
        damage: value.damage,
        applied: before.saturating_sub(hp),
        hp,
        critical: value.critical,
        additional: value.recorded_additional_damage,
        response,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DamageNumber {
    pub position: [i32; 3],
    pub value: i32,
    pub flags: u8,
}
impl DamageNumber {
    /// 944B49 按本机角色指针比较来源与目标。先抽高度，再抽横坐标。
    pub fn hit(
        p: HpDamagePacket,
        y: i32,
        own: bool,
        received: bool,
        mut random: impl FnMut() -> u32,
    ) -> Self {
        let [_, z, w, _, h] = p.contact_remaining;
        let center = |a: f32, b: i16| truncate_i32(f64::from(a) + f64::from(b) * 0.5);
        let z = center(z.into(), h).wrapping_add((random() % 20) as i32 + 40);
        let x =
            center(f32::from_bits(p.contact_x_bits), w).wrapping_add((random() % 20) as i32 - 10);
        Self {
            position: [x, y, z],
            value: p.damage,
            flags: own as u8 | (received as u8) << 1 | (p.critical as u8) << 4,
        }
    }
    /// 5282CC、52885B、528E9E、5B6C3A 使用目标当前高度，疾病没有攻击者颜色。
    pub fn periodic(
        [x, y, z]: [i32; 3],
        height: i32,
        value: i32,
        own: bool,
        received: bool,
    ) -> Self {
        Self {
            position: [x, y, z.wrapping_add(height).wrapping_add(15)],
            value,
            flags: 32 | own as u8 | (received as u8) << 1,
        }
    }
    /// 4A53B6 按分支顺序选择 Combo.img 的零字帧。
    pub fn base(self) -> i32 {
        if self.flags & 1 != 0 {
            143
        } else if self.flags & 2 != 0 {
            54
        } else if self.flags & 8 != 0 {
            74
        } else if self.flags & 4 != 0 && self.value >= 0 {
            64
        } else {
            44
        }
    }
    /// 4A5383 对绝对值作无符号上界比较，包括最小有符号值。
    pub fn digits(self) -> String {
        self.value.unsigned_abs().min(999999).to_string()
    }
    /// 4A5812 的三组五帧参数，帧间切换只在当前帧指定插值时执行。
    pub fn sample(self, ms: i32) -> Option<(f32, i32, u8, i16)> {
        if !(0..500).contains(&ms) {
            return None;
        }
        let status = self.flags & 0x30 == 0x20;
        let scale = if status {
            1.2
        } else if ms < 100 {
            2. - ms as f32 / 100.
        } else {
            1.
        };
        let (y, a) = match ms {
            0..=299 => (0, 255),
            300..=399 => (-23 * (ms - 300) / 100, 255 - 127 * (ms - 300) / 100),
            _ => (-23 - 15 * (ms - 400) / 100, 128 - 128 * (ms - 400) / 100),
        };
        Some((
            scale,
            y,
            a as u8,
            if ms < 100 && self.flags & 48 != 0 {
                5
            } else {
                0
            },
        ))
    }
}

/// 43E500、4FE5D6、4F9580。目标保留最近一次有效命中的对象时间和来源。
#[derive(Default, Clone)]
pub struct LastHit(Option<(i32, [u16; 2])>);
impl LastHit {
    /// 4FB047 判定之前只查询，未命中时不能替换原记录。
    pub(crate) fn recent_other(&self, now: i32, source: [u16; 2]) -> bool {
        self.0.is_some_and(|(start, id)| id != source && now.wrapping_sub(start) < 50)
    }
    /// 当前伤害读取旧来源，合格命中才替换记录。相同归属的另一枚投射物不构成夹击。
    pub fn record(&mut self, now: i32, source: [u16; 2], valid: bool) -> bool {
        if !valid {
            return false;
        }
        let recent = self.recent_other(now, source);
        self.0 = Some((now, source));
        recent
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 验证显示顺序、绝对值上界、非整接触坐标及 50 毫秒严格边界。
    #[test]
    fn damage_number_flags() {
        let p = HpDamagePacket {
            attacker: [1, 1],
            target: [1, 2],
            contact_x_bits: 3.75f32.to_bits(),
            contact_remaining: [1, 3, 3, 0, 5],
            damage: i32::MIN,
            applied: 0,
            hp: 0,
            critical: true,
            additional: 0,
            response: 0,
        };
        let mut rand = [19, 0].into_iter();
        let mut n = DamageNumber::hit(p, 100, true, true, || rand.next().unwrap());
        assert_eq!(n.position, [-5, 100, 64]);
        assert_eq!(n.digits(), "999999");
        assert_eq!(n.flags, 19);
        for (flags, frame) in [
            (3, 143),
            (2, 54),
            (0, 44),
            (8, 74),
            (4, 44),
            (32, 44),
            (17, 143),
        ] {
            n.flags = flags;
            assert_eq!(n.base(), frame);
        }
        let mut last = LastHit::default();
        assert!(!last.record(0, [1, 2], true));
        assert!(last.record(49, [1, 3], true));
        assert!(!last.record(50, [1, 3], true));
        assert!(!last.record(100, [1, 2], true));
    }
}
