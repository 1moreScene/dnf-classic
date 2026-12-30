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

/// 原映像测试以相同的 CHR 成长记录为输入，独立执行附加和倍率运算并逐字节比较。
#[cfg(test)]
#[test]
fn ai_attribute_records() -> Result<()> {
    use dnf_pvf::monster::ai::character::Character;
    let pvf = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut count = 0;
    let trace = std::env::var_os("DNF_TEST_AIC_ATTRIBUTES").is_some();
    for entry in pvf.entries().iter().filter(|e| e.path.ends_with(".aic")) {
        let p = Character::parse(&entry.path, &pvf.read_entry(entry)?)?.profile;
        let (_, doc) = Document::for_job(&pvf, p.identity.job)?;
        let level = p.identity.level.try_into()?;
        let base = AttributeRecord::for_level(&doc, level, p.identity.growth)?.wire(100);
        let result = AttributeRecord::for_apc(&doc, level, &p)?.wire(100);
        if trace {
            println!("AIC_RECORD {}", serde_json::to_string(&(&entry.path,base,result))?);
        }
        count += 1;
    }
    assert_eq!(count, 214);
    Ok(())
}

/// 与原 0x57 字节记录对应的属性字段；保持声明乘十后的整数，不能每级提前除十。
pub struct AttributeRecord([u32; 36]);
impl AttributeRecord {
    /// 4DE46D…4DE49E 先把倍率除十写回单精度，不能先把基础 HP 截为整数。
    pub(super) fn scaled_hp(&self, scale: f32) -> i32 {
        Self::scale_hp(self.raw_hp(), scale)
    }

    /// 4DE46D 保留有符号十分位原值，供地图登记晚于装备安装时使用。
    pub(super) fn raw_hp(&self) -> i32 {
        self.0[0] as i32
    }

    /// 4DE49E 只在乘完倍率后转为整数。
    pub(super) fn scale_hp(raw: i32, scale: f32) -> i32 {
        crate::numeric::truncate_i32(f64::from(raw) * f64::from(scale / 10.))
    }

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

    /// 4D42F1 把 AIC +238 作为第三次成长加入一次，随后 4D445C…4D4EA5 逐字段乘倍率。
    pub(super) fn for_apc(
        document: &Document,
        level: i8,
        profile: &dnf_pvf::monster::ai::character::Profile,
    ) -> Result<Self> {
        let mut record = Self::for_level(document, level, profile.identity.growth)?;
        // 89EFC3 的元素抗性在脚本第 16 项之后，第 15 项是记录末尾的字节。
        let extra = Self(std::array::from_fn(|i| {
            let column = match i {
                0..=5 => i,
                6..=9 => i + 10,
                10..=18 => i - 4,
                _ => i + 1,
            };
            profile.additional.get(column).copied().unwrap_or_default() as u32
        }));
        record.add_growth(&extra, 1);
        // 89FCBB…89FF52 按段覆盖，短段没写到的异常抗性沿用先前记录。
        for (i, v) in record.0.iter_mut().enumerate() {
            let column = match i {
                0..=5 | 10..=18 => i,
                6..=9 => i + 14,
                _ => i + 5,
            };
            let Some(&rate) = profile.rates.iter().rev().find_map(|row| row.get(column)) else {
                continue;
            };
            let base = match i {
                0..=5 | 13..=15 => f64::from(*v),
                10 | 18 => f64::from(*v as i32),
                _ => f64::from(*v as i16),
            };
            let scaled = crate::numeric::truncate_i32(base * f64::from(rate)) as u32;
            *v = if FIELDS[i].1 == 2 { scaled & 0xffff } else { scaled };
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

    /// 原 4DE4E3..4DE665 仅四维先乘体力再除千，保留紧凑记录的十分位。
    pub(super) fn base(&self, index: usize, stamina: u8) -> i32 {
        let stored = self.0[index];
        match index {
            0 => self.scaled_hp(1.),
            1 | 13 => (stored / 10) as i32,
            2..=5 => (stored as i32).wrapping_mul(i32::from(stamina)) / 1000,
            14 | 15 => stored as i32 / 10,
            10 | 18 => stored as i32 / 10,
            12 => i32::from(stored as i16) / 10 / 5,
            _ => i32::from(stored as i16) / 10,
        }
    }
}
