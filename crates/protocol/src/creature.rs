//! Citris60-Server CreaturePackets、CreatureSync 和 CreatureRuntime。实例索引只有 UID，不以相同的 EQU 编号代替。
use crate::{
    Client, Reader,
    inventory::{self, CREATURE_CONSUMABLE_SLOTS, CREATURE_SLOTS, USE_STACKABLE},
    player::PlayerData,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, time::Instant};

pub const RENAME_CREATURE: u16 = 103;
pub const HATCH_CREATURE: u16 = 105;
pub const CREATURE_DIE: u16 = 100;
pub const CREATURE_RENAMED: u16 = 101;
pub const CREATURE_EXPERIENCE: u16 = 102;
pub const CREATURE_STATE: u16 = 103;
pub const CREATURE_ITEM_LIST: u16 = 105;
pub const CREATURE_REVIVAL: u16 = 107;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub uid: u32,
    pub stomach: u8,
    pub experience: u32,
    pub level: u8,
    pub name: String,
    pub no_charge: bool,
}
impl Record {
    /// 4336B7 将 105 的 event 字节写到 +20，9CE84F 以它决定是否显示「试用版宠物」。
    pub fn trial(&self) -> bool {
        self.no_charge
    }

    /// 免消耗实例和至少剩余一点饱食度的实例可继续出战。
    pub fn alive(&self) -> bool {
        self.trial() || self.stomach >= 1
    }
}

/// 未改名的实例保留零长字段。改名操作另由 A22B60 过滤空输入与禁用名称。
pub fn encoded_name(name: &str) -> Result<Vec<u8>> {
    if name.is_empty() {
        return Ok(Vec::new());
    }
    let bytes = crate::name_bytes(name)?;
    ensure!(bytes.len() <= 12, "creature name too long");
    Ok(bytes)
}

/// 原版昵称按客户端代码页传输。部分 GBK 串也恰好是合法 UTF-8，不能据此改换字符集。
pub(crate) fn read_name(r: &mut Reader<'_>, maximum: usize) -> Result<String> {
    r.gbk_string(maximum)
}

/// 43359C 的实例表。名字不含尾零，禁止多个物品共享一个实例。
pub fn list_body(rows: &[Record]) -> Result<Vec<u8>> {
    let mut body = vec![rows.len().try_into()?];
    let mut seen = std::collections::BTreeSet::new();
    for row in rows {
        ensure!(
            row.uid != 0 && row.level != 0 && seen.insert(row.uid),
            "invalid creature record"
        );
        body.extend(row.uid.to_le_bytes());
        body.push(row.stomach);
        body.extend(row.experience.to_le_bytes());
        body.push(row.level);
        crate::put_string(&mut body, &encoded_name(&row.name)?);
        body.push(row.no_charge.into());
    }
    Ok(body)
}

/// 43364C..4336C2 先构造实例再按 UID 登记。整张表读完才能替换旧资料。
pub fn read_list(body: &[u8]) -> Result<BTreeMap<u32, Record>> {
    let mut r = Reader::new(body);
    let mut rows = BTreeMap::new();
    for _ in 0..r.u8()? {
        let mut row = Record {
            uid: r.u32()?,
            stomach: r.u8()?,
            experience: r.u32()?,
            level: r.u8()?,
            name: read_name(&mut r, 29)?,
            no_charge: false,
        };
        let flag = r.u8()?;
        ensure!(
            flag <= 1 && row.uid != 0 && row.level != 0,
            "invalid creature record"
        );
        row.no_charge = flag == 1;
        ensure!(
            rows.insert(row.uid, row).is_none(),
            "duplicate creature uid"
        );
    }
    r.finish()?;
    Ok(rows)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Hatch { slot: u16 },
    UseStackable { slot: u16 },
    Rename { slot: u16, name: String },
}
impl Command {
    /// 孵化先写空间，使用堆叠物品和改名先写槽号。
    pub fn slot(&self) -> u16 {
        match self {
            Self::Hatch { slot } | Self::UseStackable { slot } | Self::Rename { slot, .. } => *slot,
        }
    }

    /// 48995B、48915B、A22976 三条发送路径共用原物品空间 7。
    pub fn packet(&self, check: u32) -> Result<(u16, Vec<u8>)> {
        let slot = self.slot();
        let mut body = slot.to_le_bytes().to_vec();
        let op = match self {
            Self::Hatch { .. } => {
                body.insert(0, 7);
                HATCH_CREATURE
            }
            Self::UseStackable { .. } => {
                body.push(7);
                body.extend(check.to_le_bytes());
                USE_STACKABLE
            }
            Self::Rename { name, .. } => {
                body.push(7);
                crate::put_string(&mut body, &encoded_name(name)?);
                RENAME_CREATURE
            }
        };
        Self::parse(op, &body)?;
        Ok((op, body))
    }
    /// 输入空间、实体格、字节数和填充全部核对，库存校验只随命令 47 发送。
    pub fn parse(op: u16, body: &[u8]) -> Result<(Self, Option<u32>)> {
        let mut r = Reader::new(body);
        let mut check = None;
        let command = match op {
            HATCH_CREATURE => {
                ensure!(r.u8()? == 7, "wrong egg space");
                let slot = r.u16()?;
                ensure!(CREATURE_SLOTS.contains(&slot), "wrong egg slot");
                Self::Hatch { slot }
            }
            USE_STACKABLE | RENAME_CREATURE => {
                let slot = r.u16()?;
                ensure!(
                    r.u8()? == 7 && CREATURE_CONSUMABLE_SLOTS.contains(&slot),
                    "wrong creature consumable slot"
                );
                if op == USE_STACKABLE {
                    check = Some(r.u32()?);
                    Self::UseStackable { slot }
                } else {
                    let name = read_name(&mut r, 12)?;
                    encoded_name(&name)?;
                    Self::Rename { slot, name }
                }
            }
            _ => anyhow::bail!("unknown creature command"),
        };
        r.padding()?;
        Ok((command, check))
    }
    /// 孵化应答只含结果，其它两种成功应答回显槽和空间。
    pub fn success(&self) -> Vec<u8> {
        if matches!(self, Self::Hatch { .. }) {
            return vec![1];
        }
        let [lo, hi] = self.slot().to_le_bytes();
        vec![1, lo, hi, 7]
    }
}

impl Client {
    /// 同步命令完成前读取实际槽位更新，防止下一次使用看到旧堆叠。
    pub fn creature_command(&mut self, cmd: &Command, mask: u16) -> Result<bool> {
        let check = if matches!(cmd, Command::UseStackable { .. }) {
            self.player_data.inventory_value()? ^ u32::from(mask & 0x7fff)
        } else {
            0
        };
        let (op, body) = cmd.packet(check)?;
        self.send(op, &body)?;
        let reply = self.wait(1, op)?;
        if matches!(reply.body.as_slice(), [0, _] | [0, _, 7]) {
            return Ok(false);
        }
        ensure!(reply.body == cmd.success(), "invalid creature response");
        self.wait_matching(0, inventory::UPDATE_ITEM_LIST, |f| {
            Ok(f.body.first() == Some(&7)
                && inventory::ItemList::parse(&f.body, false)?
                    .items
                    .iter()
                    .any(|i| i.slot == cmd.slot()))
        })?;
        Ok(true)
    }
}
impl PlayerData {
    /// 本机的出战实例只由穿戴表 19 号槽指向。
    pub fn active_creature_uid(&self) -> Option<u32> {
        self.local_details()?
            .equipment
            .iter()
            .find(|e| e.slot == 19)
            .map(|e| e.additional)
            .filter(|&uid| uid != 0)
    }
    /// 不用模板号查找，保留同名同种宠物各自的等级和饱食度。
    pub fn active_creature(&self) -> Option<&Record> {
        self.creatures.get(&self.active_creature_uid()?)
    }

    /// 饲料作用于实际喂食的宠物，切换出战与过期后不复用旧倍率。
    pub fn creature_feed_rate(&self) -> i32 {
        self.creature_feed
            .filter(|&(uid, _, until)| {
                Some(uid) == self.active_creature_uid() && until > Instant::now()
            })
            .map_or(0, |(_, rate, _)| rate)
    }

    /// 433922 按 UID 写饱食度，4336E3 只更新当前出战对象，生命周期消息仅按 ActorId 分派。
    pub(crate) fn receive_creature(&mut self, op: u16, body: &[u8]) -> Result<bool> {
        let mut r = Reader::new(body);
        match op {
            CREATURE_ITEM_LIST => self.creatures = read_list(body)?,
            CREATURE_STATE => {
                let uid = r.u32()?;
                let stomach = u8::try_from(r.u32()?)?;
                r.finish()?;
                let Some(row) = self.creatures.get_mut(&uid) else {
                    return Ok(false);
                };
                row.stomach = stomach;
            }
            CREATURE_EXPERIENCE => {
                let level = r.u8()?;
                let experience = r.u32()?;
                r.finish()?;
                ensure!(level > 0, "zero creature level");
                let Some(uid) = self.active_creature_uid() else {
                    return Ok(false);
                };
                let Some(row) = self.creatures.get_mut(&uid) else {
                    return Ok(false);
                };
                row.experience = experience;
                row.level = level;
            }
            CREATURE_RENAMED | CREATURE_DIE | CREATURE_REVIVAL => {
                let actor = r.u16()?;
                let name = (op == CREATURE_RENAMED)
                    .then(|| read_name(&mut r, 19))
                    .transpose()?;
                r.finish()?;
                if self.actor_id != Some(actor) {
                    return Ok(false);
                }
                let Some(uid) = self.active_creature_uid() else {
                    return Ok(false);
                };
                let Some(row) = self.creatures.get_mut(&uid) else {
                    return Ok(false);
                };
                match name {
                    Some(name) => row.name = name,
                    None if op == CREATURE_DIE => row.stomach = 0,
                    None => row.stomach = row.stomach.max(1),
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
