//! Citris 2009 的 NOTI 13/14 物品行和 NOTI 37 进度；不混入后续版本的第二技能树。
use crate::Reader;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
mod consume;
mod repair;
pub use repair::{REPAIR_EQUIPMENT, RepairChange, RepairTarget};
mod stackable;
mod permanent;
pub use permanent::{INCREASE_STATUS, IncreaseEffect, IncreaseStatus, main_slot};
pub use stackable::{USE_STACKABLE, UseStackable};
pub use consume::{DELETE_ITEM, DROP_ITEM, Discard, Material};

/// 项目扩展，紧接注册和切换频道的保留编号。装扮在编号后携带从 1 起算的选项，零留给没有选项的物品。
pub const CLAIM_ITEM: u16 = u16::MAX - 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ClaimResult {
    Rejected = 0,
    Granted = 1,
    Full = 2,
}

/// 自助领取只发送物品、数量或属性选择，不携带角色或库存位置。
#[derive(Clone, Copy, Debug)]
pub struct ClaimItem {
    pub id: u32,
    pub selection: Option<u16>,
    pub amount: u32,
}

impl ClaimItem {
    // 项目扩展用独立标记区分数量与装扮选项，保留旧单件请求的零填充。
    const QUANTITY: u16 = u16::MAX;

    /// 未附选项的旧请求默认为一件，数量标记仅用于多件领取。
    pub fn read(mut reader: Reader<'_>) -> Result<Self> {
        let id = reader.u32()?;
        let option = if reader.finish().is_ok() {
            0
        } else {
            reader.u16()?
        };
        let (selection, amount) = match option {
            Self::QUANTITY => {
                let amount = reader.u32()?;
                ensure!(amount > 1, "invalid claim quantity");
                (None, amount)
            }
            value => (value.checked_sub(1), 1),
        };
        reader.padding()?;
        Ok(Self {
            id,
            selection,
            amount,
        })
    }

    /// 单件保留原请求，批量领取和装扮选项互斥。
    fn body(self) -> Result<Vec<u8>> {
        let mut body = self.id.to_le_bytes().to_vec();
        if self.amount != 1 {
            ensure!(
                self.amount > 1 && self.selection.is_none(),
                "invalid claim quantity"
            );
            body.extend_from_slice(&Self::QUANTITY.to_le_bytes());
            body.extend_from_slice(&self.amount.to_le_bytes());
        } else if let Some(index) = self.selection {
            let value = index
                .checked_add(1)
                .filter(|&value| value != Self::QUANTITY)
                .ok_or_else(|| anyhow::anyhow!("invalid avatar option"))?;
            body.extend_from_slice(&value.to_le_bytes());
        }
        Ok(body)
    }
}

impl crate::Client {
    /// 领取等到当前物品的 NOTI14 或整包最后的契约通知，统一由通知入口更新。
    pub fn claim_item(&mut self, request: ClaimItem) -> Result<ClaimResult> {
        let id = request.id;
        self.send(CLAIM_ITEM, &request.body()?)?;
        match self.wait(1, CLAIM_ITEM)?.body.as_slice() {
            [0] => Ok(ClaimResult::Rejected),
            [2] => Ok(ClaimResult::Full),
            [1] => {
                self.wait_until(|frame| {
                    if frame.kind != 0 {
                        return Ok(false);
                    }
                    if frame.opcode == PREMIUM && frame.body.starts_with(&[2, 0]) {
                        return Ok(true);
                    }
                    if frame.opcode != UPDATE_ITEM_LIST || !matches!(frame.body.first(), Some(0 | 1 | 7)) {
                        return Ok(false);
                    }
                    Ok(ItemList::parse(&frame.body, false)?
                        .items
                        .iter()
                        .any(|item| item.id == id))
                })?;
                Ok(ClaimResult::Granted)
            }
            _ => anyhow::bail!("invalid claim response"),
        }
    }
}

pub const PREMIUM: u16 = 66;
/// PREMIUM 类型 7 只携带总容量，扩容不重置已有物品列表。
pub fn cargo_upgrade(capacity: u16) -> Vec<u8> {
    [7u16.to_le_bytes(), capacity.to_le_bytes()].concat()
}

pub const ITEM_LIST: u16 = 13;
pub const UPDATE_ITEM_LIST: u16 = 14;
pub const PROGRESS: u16 = 37;
pub const COOLTIME_ITEM_INFO: u16 = 185;
pub const EFFECT_ITEM_INFO: u16 = 188;

/// 437093 按物品编号恢复剩余秒数。完整读完再向调用方交付，避免半包修改共享组。
pub fn cooltime_item_info(body: &[u8]) -> Result<Vec<(u32, i32)>> {
    let mut reader = Reader::new(body);
    let count = reader.u8()?;
    let mut rows = Vec::with_capacity(count.into());
    for _ in 0..count {
        rows.push((reader.u32()?, reader.u32()? as i32));
    }
    reader.finish()?;
    Ok(rows)
}

/// A51065、4D121C 将六个按键映射到主背包的实体格，前三格保留给货币。
pub const QUICK_ITEM_SLOTS: std::ops::Range<u16> = 3..9;
pub const EQUIPMENT_SLOTS: std::ops::Range<u16> = 9..41;
/// 97276F 读取 EAE860 的三段容量，空间 7 内的槽号连续。
pub const CREATURE_SLOTS: std::ops::Range<u16> = 0..140;
pub const ARTIFACT_SLOTS: std::ops::Range<u16> = 140..189;
pub const CREATURE_CONSUMABLE_SLOTS: std::ops::Range<u16> = 189..238;

/// 488A20 的普通装备穿脱允许从装备页或快捷物品格发起，实际类型另查物品实例。
pub fn equipment_bag_slot(slot: u16) -> bool {
    QUICK_ITEM_SLOTS.contains(&slot) || EQUIPMENT_SLOTS.contains(&slot)
}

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
    pub(super) fn read(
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
    pub(crate) fn write(&self, avatar: bool, output: &mut Vec<u8>) -> Result<()> {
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
    /// 当前连接的 EQU 类型索引供 423320 解析和 936050 校验，不写入网络或玩家存档。
    #[serde(skip)]
    pub equipment_types: Option<std::sync::Arc<BTreeMap<u32, bool>>>,
    pub spaces: BTreeMap<u8, BTreeMap<u16, Item>>,
    pub cargo_capacity: Option<u16>,
}
/// 92AEB0 先按 32 位回绕乘十，按有符号数除十后折叠高低字。
fn item_value(slot: u16, id: u32, quantity: u32, attribute: u8, duration: u32) -> u32 {
    let sum = id
        .wrapping_add(quantity)
        .wrapping_add(attribute.into())
        .wrapping_add(duration);
    let product = sum.wrapping_mul(u32::from(slot)).wrapping_mul(10) as i32;
    let value = product / 10;
    ((value >> 16) + (value & 0xffff)) as u32
}

impl crate::player::PlayerData {
    /// 936050 从 USERINFO 读取穿戴装备，从主背包读取物品，92AEF0 最后累加三个货币槽。
    pub fn inventory_value(&self) -> Result<u32> {
        use anyhow::Context;
        let details = self.local_details().context("missing player details")?;
        let main = self
            .inventory
            .spaces
            .get(&0)
            .context("missing main inventory")?;
        // 46B3E9 把装备数量固定为一，45B0EB 只取属性低五位，品质种子不参与。
        let equipment = |slot, id, attribute: u8, durability: u16| {
            item_value(slot, id, 1, attribute & 0x1f, durability.into())
        };
        let mut sum = 0u32;
        for e in details
            .equipment
            .iter()
            .filter(|e| equipment_wear_slot(e.slot))
        {
            sum = sum.wrapping_add(equipment(e.slot.into(), e.id, e.attribute, e.durability));
        }
        for (&slot, i) in main.range(3..232) {
            let types = self
                .inventory
                .equipment_types
                .as_ref()
                .context("missing EQU index")?;
            let value = if types.contains_key(&i.id) {
                equipment(slot, i.id, i.attribute, i.durability)
            } else {
                // 59E1EB 将工厂第五参数交给 47DBE0，9361D3 仅接受正的有符号天数。
                let days = (i.enchant as i32).max(0) as u32;
                item_value(slot, i.id, i.additional, 0, days)
            };
            sum = sum.wrapping_add(value);
        }
        for slot in 0..3 {
            sum = sum.wrapping_add(self.inventory.currency(slot).context("missing currency")?);
        }
        Ok(sum)
    }
}

impl CNRDInventory {
    /// 完整包解析成功后才修改容器；空间零的零号物品是金币，不能按空物品删除。
    pub fn apply(&mut self, body: &[u8], initial: bool) -> Result<()> {
        let packet = ItemList::parse_with(body, initial, |id| {
            self.equipment_types
                .as_ref()
                .and_then(|index| index.get(&id))
                .copied()
                .ok_or_else(|| {
                    anyhow::anyhow!("equipped inventory rows require item type resolution: {id}")
                })
        })?;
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
    /// 486370 按主背包实体槽号查找第一堆，快捷栏和普通背包共用同一空间。
    pub fn first_stack(&self, id: u32) -> Option<&Item> {
        self.spaces.get(&0)?.values().find(|i| i.id == id && i.additional > 0)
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
    /// 构造没有组队、师徒及其他奖励分项的进度快照。
    pub fn new(level: u8, experience: u32, skill_points: u16, win_points: u32) -> Self {
        Self {
            level,
            experience,
            party_experience: 0,
            master_apprentice_experience: 0,
            skill_points,
            win_points,
            reward_experience: 0,
        }
    }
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

/// 45CA0E 至 4180CE 的频道命令。仅包含一个已穿戴槽，不能指定角色或扣减数量。
pub const DECREASE_DURABILITY: u16 = 0x33;

/// 4EF228..4EF24A 普通受击遍历非武器装备。52AB83 的四个防具槽只约束破甲异常。
/// 和角色实际装载的普通穿戴栏一致，耐久上限与是否耗尽另按实例判断。
pub fn equipment_wear_slot(slot: u8) -> bool {
    (9..=18).contains(&slot)
}

impl crate::player::CharacterDetails {
    /// 45AC50 每份成功应答扣一点，返回是否刚好损坏。
    pub fn decrease_durability(&mut self, slot: u8) -> Option<bool> {
        if !equipment_wear_slot(slot) {
            return None;
        }
        let item = self.equipment.iter_mut().find(|item| item.slot == slot)?;
        item.durability = item.durability.checked_sub(1)?;
        Some(item.durability == 0)
    }
}
impl crate::player::PlayerData {
    /// 只更新本人的 USERINFO1 和已装载的装备空间，拒绝重复扣零。
    pub fn decrease_durability(&mut self, slot: u8) -> Option<bool> {
        let info = self
            .details
            .iter_mut()
            .find(|d| Some(d.actor_id) == self.actor_id)?;
        let broken = info.decrease_durability(slot)?;
        if let Some(item) = self
            .inventory
            .spaces
            .get_mut(&3)
            .and_then(|items| items.get_mut(&u16::from(slot)))
        {
            let equipped = info.equipment.iter().find(|e| e.slot == slot)?;
            if item.id == equipped.id {
                item.durability = equipped.durability;
            }
        }
        Some(broken)
    }
}
impl crate::Client {
    /// 收齐成功标记和槽号后才更新连接持有的角色资料。
    pub fn decrease_durability(&mut self, slot: u8) -> Result<bool> {
        // 本地不适用的部位按未扣减处理，不进入传输错误的断线分支。
        if !equipment_wear_slot(slot) {
            return Ok(false);
        }
        self.send(DECREASE_DURABILITY, &[slot])?;
        let response = self.wait(1, DECREASE_DURABILITY)?;
        match response.body.as_slice() {
            [0, ..] => Ok(false),
            [1, s] if *s == slot => {
                ensure!(
                    self.player_data.decrease_durability(slot).is_some(),
                    "wear snapshot mismatch"
                );
                Ok(true)
            }
            _ => anyhow::bail!("invalid durability response"),
        }
    }
}
