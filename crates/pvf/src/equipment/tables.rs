//! 44B0F9 的旧装备属性表与 44DE70 的价格表，均在装备目录下独立读取。
use super::*;

#[derive(Debug)]
pub struct OldEquipmentStatInfoList(BTreeMap<u32, [i32; 33]>);

impl OldEquipmentStatInfoList {
    /// 44B13E 至 44B346 每项读取编号和 10 + 4 + 1 + 17 + 1 个整数。
    pub fn load(archive: &Archive) -> Result<Self> {
        let mut r = Reader::new(&archive.read("equipment/oldequipmentstatinfolist.dat")?)?;
        let mut entries = BTreeMap::new();
        while r.more() {
            let id = u32::try_from(r.integer()?)?;
            let row = r
                .integers()
                .with_context(|| format!("OldEquipmentStatInfoList {id}"))?;
            ensure!(
                entries.insert(id, row).is_none(),
                "duplicate old equipment {id}"
            );
        }
        Ok(Self(entries))
    }

    /// 467005 按注册编号查旧行。原值用于判断字段是否曾经存在，不替换现有 EQU 属性。
    pub fn get(&self, id: u32) -> Option<&[i32; 33]> {
        self.0.get(&id)
    }
}

#[derive(Debug)]
pub struct PriceTable {
    pub ratios: [i32; 3],
    pub rows: Vec<[i32; 100]>,
}

impl PriceTable {
    /// 8D13BE 先取三个倍率，随后按出现顺序装入各段，每段一百项。
    pub fn load(archive: &Archive) -> Result<Self> {
        let mut r = Reader::new(&archive.read("equipment/pricetable.tbl")?)?;
        expect(&mut r, "[비율]")?;
        let ratios = r.integers()?;
        let mut rows = vec![];
        while r.more() {
            r.tag()?;
            rows.push(r.integers()?);
        }
        Ok(Self { ratios, rows })
    }
}
