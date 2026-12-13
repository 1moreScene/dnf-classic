//! 原 CHR 紧凑属性记录；成长先在原字段宽度内累加，再进入角色基础属性换算。
use super::attributes::declaration_storage;
use anyhow::{Context, Result, ensure};
use dnf_pvf::character::{ATTRIBUTE_TAGS, Attributes, Document};

/// 原 90763C..907A22、908520 的字段顺序；末尾体力百分比与浮点参数不作为数值属性。
const FIELDS: &[(usize, usize)] = &[
    (0, 4),
    (4, 4),
    (8, 2),
    (10, 2),
    (12, 2),
    (14, 2),
    (16, 2),
    (18, 2),
    (20, 2),
    (22, 2),
    (0x3a, 4),
    (0x3e, 2),
    (0x40, 2),
    (0x42, 4),
    (0x46, 2),
    (0x48, 2),
    (0x4a, 2),
    (0x4c, 2),
    (0x4e, 4),
    (0x18, 2),
    (0x1a, 2),
    (0x1c, 2),
    (0x1e, 2),
    (0x20, 2),
    (0x22, 2),
    (0x24, 2),
    (0x26, 2),
    (0x28, 2),
    (0x2a, 2),
    (0x2c, 2),
    (0x2e, 2),
    (0x30, 2),
    (0x32, 2),
    (0x34, 2),
    (0x36, 2),
    (0x38, 2),
];

/// 与原 0x57 字节记录对应的属性字段；保持声明乘十后的整数，不能每级提前除十。
pub struct AttributeRecord([u32; 36]);
impl AttributeRecord {
    /// 原职业记录重置后逐标签写入；二字节字段的溢出在写入时发生。
    fn from_declarations(declarations: &Attributes) -> Self {
        Self(std::array::from_fn(|index| {
            let stored = declaration_storage(
                *declarations
                    .values
                    .get(ATTRIBUTE_TAGS[index])
                    .unwrap_or(&0.0),
            ) as u32;
            if FIELDS[index].1 == 2 {
                stored & 0xffff
            } else {
                stored
            }
        }))
    }

    /// 原 4D432C..4D444F 的整数乘加；四维、抗性和速度均保留各自字段宽度。
    fn add_growth(&mut self, growth: &Self, levels: i32) {
        for (index, value) in self.0.iter_mut().enumerate() {
            *value = value.wrapping_add(growth.0[index].wrapping_mul(levels as u32));
            if FIELDS[index].1 == 2 {
                *value &= 0xffff;
            }
        }
    }

    /// 原 4D429E..4D4456：十八级前使用成长一，其后使用当前转职的成长段；当前转职零仍用成长一。
    /// 觉醒段没有出现在这条公共数值合成链，不能根据标签名叠加或替换成长。
    pub fn for_level(document: &Document, level: i8, grow_type: u8) -> Result<Self> {
        ensure!(level > 0, "character level must be positive");
        ensure!(grow_type < 5, "character grow type outside fixed version");
        let mut record = Self::from_declarations(
            document
                .initial
                .as_ref()
                .context("CHR initial attributes missing")?,
        );
        let level = i32::from(level);
        // 原 912094..912167 清零全部六份记录；未声明的成长段仍是零，不回退到另一转职。
        if level > 1
            && let Some(growth) = document.growtypes.get(&1)
        {
            record.add_growth(
                &Self::from_declarations(&growth.attributes),
                level.min(18) - 1,
            );
        }
        if level > 18
            && let Some(growth) = document.growtypes.get(&(grow_type + 1))
        {
            record.add_growth(&Self::from_declarations(&growth.attributes), level - 18);
        }
        Ok(record)
    }

    /// USERINFO1 的八十三字节段与 CHR 紧凑记录共用前八十二字节数值布局；末字节单独传递体力。
    pub fn from_wire(raw: &[u8]) -> Result<Self> {
        ensure!(raw.len() == 83, "unsupported native attribute record size");
        let values = std::array::from_fn(|index| {
            let (offset, width) = FIELDS[index];
            if width == 2 {
                u32::from(u16::from_le_bytes(
                    raw[offset..offset + 2].try_into().unwrap(),
                ))
            } else {
                u32::from_le_bytes(raw[offset..offset + 4].try_into().unwrap())
            }
        });
        Ok(Self(values))
    }

    /// 按原字段宽度编码网络属性段，不能将最终 getter 结果重新当作乘十前的声明。
    pub fn wire(&self, stamina: u8) -> Vec<u8> {
        let mut raw = vec![0; 83];
        for (index, &(offset, width)) in FIELDS.iter().enumerate() {
            raw[offset..offset + width].copy_from_slice(&self.0[index].to_le_bytes()[..width]);
        }
        raw[82] = stamina;
        raw
    }

    /// 原 4DD440→4DE3C0 的无装备、无异常、普通模式及体力百分比一百路径。
    pub(super) fn base(&self, index: usize) -> i32 {
        let stored = self.0[index];
        match index {
            0 => crate::numeric::truncate_i32(f64::from(stored as i32) * f64::from(0.1_f32)),
            1 | 13 => (stored / 10) as i32,
            2..=5 => (stored as i32).wrapping_mul(100) / 1000,
            14 | 15 => stored as i32 / 10,
            10 | 18 => stored as i32 / 10,
            12 => i32::from(stored as i16) / 10 / 5,
            _ => i32::from(stored as i16) / 10,
        }
    }
}
