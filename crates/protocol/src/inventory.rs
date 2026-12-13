//! Citris 2009 的 NOTI 13/14 物品行和 NOTI 37 进度；不混入后续版本的第二技能树。
use crate::Reader;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const ITEM_LIST: u16 = 13;
pub const UPDATE_ITEM_LIST: u16 = 14;
pub const PROGRESS: u16 = 37;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub slot: u16,
    pub id: u32,
    /// 普通物品数量、装备品质种子、宠物编号或时装剩余秒数，解释权属于物品类型。
    pub additional: u32,
    pub attribute: u8,
    pub durability: u16,
    pub sealed: u8,
    pub enchant: u32,
    pub enhance_type: u8,
    pub enhance_value: u16,
    pub avatar_sockets: Vec<u8>,
}
impl Item {
    /// 严格读取公共二十一字节行及装扮空间的独立长度字段，保留全部镶嵌正文。
    fn read(
        reader: &mut Reader<'_>,
        space: u8,
        avatar_item: &mut impl FnMut(u32) -> Result<bool>,
    ) -> Result<Self> {
        let mut item = Self {
            slot: reader.u16()?,
            id: reader.u32()?,
            additional: reader.u32()?,
            attribute: reader.u8()?,
            durability: reader.u16()?,
            sealed: reader.u8()?,
            enchant: reader.u32()?,
            enhance_type: reader.u8()?,
            enhance_value: reader.u16()?,
            avatar_sockets: Vec::new(),
        };
        if space == 1 || (space == 3 && item.id != u32::MAX && avatar_item(item.id)?) {
            let size = reader.u32()? as usize;
            item.avatar_sockets = reader.take(size)?.to_vec();
        }
        Ok(item)
    }
    /// 写入同一原生布局；调用方须明确空间，不能把装扮正文静默丢弃。
    fn write(&self, avatar: bool, output: &mut Vec<u8>) -> Result<()> {
        ensure!(
            avatar || self.avatar_sockets.is_empty(),
            "sockets outside avatar inventory"
        );
        output.extend(self.slot.to_le_bytes());
        output.extend(self.id.to_le_bytes());
        output.extend(self.additional.to_le_bytes());
        output.push(self.attribute);
        output.extend(self.durability.to_le_bytes());
        output.push(self.sealed);
        output.extend(self.enchant.to_le_bytes());
        output.push(self.enhance_type);
        output.extend(self.enhance_value.to_le_bytes());
        if avatar {
            output.extend(u32::try_from(self.avatar_sockets.len())?.to_le_bytes());
            output.extend(&self.avatar_sockets);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemList {
    pub space: u8,
    pub cargo_capacity: Option<u16>,
    pub items: Vec<Item>,
}
impl ItemList {
    /// NOTI13 的仓库空间带容量，NOTI14 的同一空间省略容量；上层必须传递通知种类。
    pub fn parse(body: &[u8], initial: bool) -> Result<Self> {
        Self::parse_with(body, initial, |_| {
            anyhow::bail!("equipped inventory rows require item type resolution")
        })
    }
    /// 原 423320 在穿戴空间按物品工厂类型判断装扮正文，不能根据是否剩余字节猜测。
    pub fn parse_with(
        body: &[u8],
        initial: bool,
        mut avatar_item: impl FnMut(u32) -> Result<bool>,
    ) -> Result<Self> {
        let mut reader = Reader::new(body);
        let space = reader.u8()?;
        let cargo_capacity = if initial && space == 2 {
            Some(reader.u16()?)
        } else {
            None
        };
        let count = reader.u16()?;
        let mut items = Vec::new();
        for _ in 0..count {
            let item = Item::read(&mut reader, space, &mut avatar_item)?;
            items.push(item);
        }
        reader.finish()?;
        Ok(Self {
            space,
            cargo_capacity,
            items,
        })
    }
    /// 原格式重编码用于服务端，容量字段只允许出现在仓库初始列表。
    pub fn body(&self, initial: bool) -> Result<Vec<u8>> {
        self.body_with(initial, |_| {
            anyhow::bail!("equipped inventory rows require item type resolution")
        })
    }
    /// 编码穿戴空间时同样使用明确物品类型，空装扮镶嵌正文仍有独立长度字段。
    pub fn body_with(
        &self,
        initial: bool,
        mut avatar_item: impl FnMut(u32) -> Result<bool>,
    ) -> Result<Vec<u8>> {
        ensure!(
            self.cargo_capacity.is_some() == (initial && self.space == 2),
            "inventory capacity presence differs"
        );
        let mut output = vec![self.space];
        if let Some(capacity) = self.cargo_capacity {
            output.extend(capacity.to_le_bytes());
        }
        output.extend(u16::try_from(self.items.len())?.to_le_bytes());
        for item in &self.items {
            item.write(
                self.space == 1
                    || (self.space == 3 && item.id != u32::MAX && avatar_item(item.id)?),
                &mut output,
            )?;
        }
        Ok(output)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CNRDInventory {
    pub spaces: BTreeMap<u8, BTreeMap<u16, Item>>,
    pub cargo_capacity: Option<u16>,
}
impl CNRDInventory {
    /// 完整包解析成功后才修改容器；空间零的零号物品是金币，不能按空物品删除。
    pub fn apply(&mut self, body: &[u8], initial: bool) -> Result<()> {
        let packet = ItemList::parse(body, initial)?;
        let entries = self.spaces.entry(packet.space).or_default();
        if initial {
            entries.clear();
        }
        for item in packet.items {
            if item.id == u32::MAX || (item.id == 0 && !(packet.space == 0 && item.slot < 3)) {
                entries.remove(&item.slot);
            } else {
                entries.insert(item.slot, item);
            }
        }
        if packet.cargo_capacity.is_some() {
            self.cargo_capacity = packet.cargo_capacity;
        }
        Ok(())
    }
    /// 查询某空间中的真实槽位；缺失与数量为零仍保持区别。
    pub fn item(&self, space: u8, slot: u16) -> Option<&Item> {
        self.spaces.get(&space)?.get(&slot)
    }
    /// 原货币占用空间零的前三个槽位，由服务端行决定当前余额。
    pub fn currency(&self, slot: u16) -> Option<u32> {
        self.item(0, slot).map(|item| item.additional)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub level: u8,
    pub experience: u32,
    /// 原 42C798→编号词条 A4C9：组队经验。
    pub party_experience: u32,
    /// 原 42C7DC→编号词条 A4CA：师徒经验。
    pub master_apprentice_experience: u32,
    pub skill_points: u16,
    pub win_points: u32,
    /// 原 42C5C0 读取并在 42C826→编号词条 A4CB 消费：奖励经验，不是胜点增量。
    pub reward_experience: u32,
}
impl Progress {
    /// 原 42C484 的二十三字节读取链，拒绝第二套 SP 造成的字段错位。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(body);
        let result = Self {
            level: reader.u8()?,
            experience: reader.u32()?,
            party_experience: reader.u32()?,
            master_apprentice_experience: reader.u32()?,
            skill_points: reader.u16()?,
            win_points: reader.u32()?,
            reward_experience: reader.u32()?,
        };
        reader.finish()?;
        Ok(result)
    }
    /// 写出原生单技能树进度通知，不追加 Citris 服务端内部扩展。
    pub fn body(&self) -> Vec<u8> {
        let mut result = vec![self.level];
        for value in [
            self.experience,
            self.party_experience,
            self.master_apprentice_experience,
        ] {
            result.extend(value.to_le_bytes());
        }
        result.extend(self.skill_points.to_le_bytes());
        result.extend(self.win_points.to_le_bytes());
        result.extend(self.reward_experience.to_le_bytes());
        result
    }
}
