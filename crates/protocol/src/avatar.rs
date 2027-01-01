//! MOVE_ITEMSPACE、USE_AVATAR_EMBLEM 与 ADD_AVATAR_SOCKET。双方均核对空间、槽号及物品编号。
use crate::{Client, Reader};
use crate::inventory::{ARTIFACT_SLOTS, CREATURE_CONSUMABLE_SLOTS, CREATURE_SLOTS};
use anyhow::{Result, ensure};

pub const MOVE_ITEMSPACE: u16 = 19;
pub const SORT_ITEM: u16 = 20;
pub const USE_AVATAR_EMBLEM: u16 = 214;
pub const ADD_AVATAR_SOCKET: u16 = 219;
/// 9A1491 按此编号定位媒介，219 正文只发送其槽号。
pub const AVATAR_DRILL: u32 = 7421;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub slot: u16,
    pub id: u32,
}
impl Cell {
    /// 读取共同的物品坐标。
    pub(crate) fn read(r: &mut Reader) -> Result<Self> {
        Ok(Self {
            slot: r.u16()?,
            id: r.u32()?,
        })
    }
    /// 写入槽号和客户端最后收到的编号。
    pub(crate) fn write(self, b: &mut Vec<u8>) {
        b.extend(self.slot.to_le_bytes());
        b.extend(self.id.to_le_bytes());
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Equip {
        bag: Cell,
        equipped: Cell,
    },
    Move {
        bag: Cell,
        equipped: Cell,
    },
    Swap {
        space: u8,
        destination: Cell,
        source: Cell,
    },
    Sort {
        space: u8,
    },
    Cargo {
        from: u8,
        source: Cell,
        to: u8,
        destination: Cell,
        amount: u32,
    },
    AddAvatarSocket {
        avatar: Cell,
        tool_slot: u16,
    },
    Inlay {
        avatar: Cell,
        jewels: Vec<(Cell, u8)>,
    },
}
impl Command {
    /// 副本开放的主背包操作不包含装扮、宠物空间和徽章镶嵌。
    pub fn main_inventory(&self) -> bool {
        matches!(self, Self::Equip { .. } | Self::Swap { space: 0, .. } | Self::Sort { space: 0 })
    }

    /// 488BF4..488D31 的副本穿脱入口。宠物背包的金库存取仍由城镇 NPC 处理。
    pub fn creature_inventory(&self) -> bool {
        matches!(
            self,
            Self::Move { equipped: Cell { slot: 19..=22, .. }, .. } | Self::Swap { space: 7, .. }
        )
    }

    /// 488A20 穿脱均先写背包，488560 同栏移动先写落点再写来源。
    fn endpoints(&self) -> Option<[(u8, Cell); 2]> {
        match *self {
            Self::Equip { bag, equipped } => Some([(0, bag), (3, equipped)]),
            Self::Move { bag, equipped } => Some([
                (if (19..=22).contains(&equipped.slot) { 7 } else { 1 }, bag),
                (3, equipped),
            ]),
            Self::Swap {
                space,
                destination,
                source,
            } => Some([(space, destination), (space, source)]),
            Self::Cargo {
                from,
                source,
                to,
                destination,
                ..
            } => Some([(from, source), (to, destination)]),
            Self::Inlay { .. } | Self::AddAvatarSocket { .. } | Self::Sort { .. } => None,
        }
    }
    /// 末尾四字节是当前连接的背包校验值，独立于槽位与移动数量。
    pub fn parse(opcode: u16, body: &[u8]) -> Result<(Self, Option<u32>)> {
        let mut check = None;
        let mut r = Reader::new(body);
        let cmd = match opcode {
            SORT_ITEM => {
                let space = r.u8()?;
                ensure!(matches!(space, 0 | 2), "unsupported sort space");
                Self::Sort { space }
            }
            MOVE_ITEMSPACE => {
                let a = r.u8()?;
                let first = Cell::read(&mut r)?;
                let count = r.u32()?;
                let b = r.u8()?;
                let second = Cell::read(&mut r)?;
                check = Some(r.u32()?);
                match (a, b, count) {
                    (0 | 7, 2, 1..) | (2, 0 | 7, 1..) | (2, 2, _) => {
                        ensure!(
                            first.id != 0 && (a != b || first.slot != second.slot),
                            "invalid storage move"
                        );
                        Self::Cargo {
                            from: a,
                            source: first,
                            to: b,
                            destination: second,
                            amount: count,
                        }
                    }
                    (0, 3, 1) => {
                        ensure!(
                            crate::inventory::equipment_bag_slot(first.slot)
                                && (9..19).contains(&second.slot)
                                && (first.id != 0 || second.id != 0),
                            "invalid equipment slots"
                        );
                        Self::Equip {
                            bag: first,
                            equipped: second,
                        }
                    }
                    (7, 3, 1) => {
                        ensure!(
                            ((CREATURE_SLOTS.contains(&first.slot) && second.slot == 19)
                                || (ARTIFACT_SLOTS.contains(&first.slot) && (20..=22).contains(&second.slot)))
                                && (first.id != 0 || second.id != 0),
                            "invalid creature slot"
                        );
                        Self::Move {
                            bag: first,
                            equipped: second,
                        }
                    }
                    (1, 3, 1) => {
                        ensure!(
                            first.slot < 105
                                && second.slot < 9
                                && (first.id != 0 || second.id != 0),
                            "invalid avatar slots"
                        );
                        Self::Move {
                            bag: first,
                            equipped: second,
                        }
                    }
                    (1, 1, 0) | (0, 0, 0) | (7, 7, 0) => {
                        let range = match a {
                            1 => 0..105,
                            7 if CREATURE_SLOTS.contains(&first.slot) => CREATURE_SLOTS,
                            7 if ARTIFACT_SLOTS.contains(&first.slot) => ARTIFACT_SLOTS,
                            7 => CREATURE_CONSUMABLE_SLOTS,
                            _ => 3..232,
                        };
                        ensure!(
                            range.contains(&first.slot)
                                && range.contains(&second.slot)
                                && first.slot != second.slot
                                && second.id != 0,
                            "invalid swap slots"
                        );
                        Self::Swap {
                            space: a,
                            destination: first,
                            source: second,
                        }
                    }
                    _ => anyhow::bail!("invalid move spaces or count"),
                }
            }
            ADD_AVATAR_SOCKET => {
                let avatar = Cell::read(&mut r)?;
                let tool_slot = r.u16()?;
                ensure!(avatar.slot < 105 && avatar.id != 0 && (3..232).contains(&tool_slot),
                    "invalid avatar drill slots");
                Self::AddAvatarSocket { avatar, tool_slot }
            }
            USE_AVATAR_EMBLEM => {
                let avatar = Cell::read(&mut r)?;
                let count = r.u8()?;
                ensure!(
                    avatar.slot <= 104 && avatar.id != 0 && (1..=5).contains(&count),
                    "invalid jewel count"
                );
                let mut jewels = Vec::new();
                let mut used = 0u8;
                for _ in 0..count {
                    let cell = Cell::read(&mut r)?;
                    let socket = r.u8()?;
                    ensure!(
                        socket < 5
                            && used & (1 << socket) == 0
                            && (169..232).contains(&cell.slot)
                            && cell.id != 0,
                        "invalid jewel slot"
                    );
                    used |= 1 << socket;
                    jewels.push((cell, socket));
                }
                Self::Inlay { avatar, jewels }
            }
            _ => anyhow::bail!("unknown avatar command"),
        };
        r.padding()?;
        Ok((cmd, check))
    }
    /// 488820 的跨空间数量来自实例，仓库内部也允许显式合堆数量。
    fn amount(&self) -> u32 {
        match self {
            Self::Cargo { amount, .. } => *amount,
            Self::Equip { .. } | Self::Move { .. } => 1,
            _ => 0,
        }
    }
    /// 生成命令正文，复用接收端的范围检查。
    pub fn packet(&self, check: u32) -> Result<(u16, Vec<u8>)> {
        let mut b = Vec::new();
        let opcode = match self {
            Self::Sort { space } => {
                b.push(*space);
                SORT_ITEM
            }
            Self::Equip { .. } | Self::Move { .. } | Self::Swap { .. } | Self::Cargo { .. } => {
                let [(a, first), (z, second)] = self.endpoints().unwrap();
                b.push(a);
                first.write(&mut b);
                b.extend(self.amount().to_le_bytes());
                b.push(z);
                second.write(&mut b);
                b.extend(check.to_le_bytes());
                MOVE_ITEMSPACE
            }
            Self::AddAvatarSocket { avatar, tool_slot } => {
                avatar.write(&mut b);
                b.extend(tool_slot.to_le_bytes());
                ADD_AVATAR_SOCKET
            }
            Self::Inlay { avatar, jewels } => {
                avatar.write(&mut b);
                b.push(jewels.len().try_into()?);
                for (item, slot) in jewels {
                    item.write(&mut b);
                    b.push(*slot);
                }
                USE_AVATAR_EMBLEM
            }
        };
        ensure!(
            Self::parse(opcode, &b)? == (self.clone(), self.endpoints().map(|_| check)),
            "invalid command"
        );
        Ok((opcode, b))
    }
    /// 成功应答回传规范化槽号或每个消耗堆栈的剩余量。
    pub fn success(&self, remaining: &[(u16, u32)]) -> Vec<u8> {
        let mut b = vec![1];
        match self {
            Self::Sort { space } => b.push(*space),
            Self::Equip { .. } | Self::Move { .. } | Self::Swap { .. } | Self::Cargo { .. } => {
                let [(a, first), (z, second)] = self.endpoints().unwrap();
                b.push(a);
                b.extend(first.slot.to_le_bytes());
                b.extend(self.amount().to_le_bytes());
                b.push(z);
                b.extend(second.slot.to_le_bytes());
            }
            Self::AddAvatarSocket { avatar, tool_slot } => {
                b.extend(avatar.slot.to_le_bytes());
                b.extend(tool_slot.to_le_bytes());
            }
            Self::Inlay { .. } => {
                b.push(remaining.len() as u8);
                for (slot, count) in remaining {
                    b.extend(slot.to_le_bytes());
                    b.extend(count.to_le_bytes());
                }
            }
        }
        b
    }
}
/// 应答只携带余量，消耗数与物品编号来自同一请求。
#[derive(Debug, Clone)]
pub struct EmblemStack {
    cell: Cell,
    consumed: u32,
    remaining: u32,
}

/// 414F38 的应答包含每个实际消耗槽的最终数量。失败错误码保留给界面选择原词条。
#[derive(Debug, Clone)]
pub enum Reply {
    Cargo(u16),
    Applied(Vec<EmblemStack>),
    SocketAdded(u16),
    Rejected(u8),
}

impl Reply {
    /// 按来源槽首次出现顺序匹配请求；所有堆栈核对完毕前不修改任何一行。
    pub fn read(command: &Command, body: &[u8]) -> Result<Self> {
        if let [0, error, rest @ ..] = body {
            ensure!(
                !matches!(command, Command::Inlay { .. } | Command::AddAvatarSocket { .. }) || rest.is_empty(),
                "trailing emblem failure bytes"
            );
            return Ok(Self::Rejected(*error));
        }
        if let Command::Cargo {
            from: 2,
            source,
            to: 0,
            amount,
            ..
        } = command
        {
            // 取出后可能补入背包已有堆。核对源、数量和目标空间，只允许实际落点变化。
            let mut reader = Reader::new(body);
            ensure!(
                reader.u8()? == 1
                    && reader.u8()? == 2
                    && reader.u16()? == source.slot
                    && reader.u32()? == *amount
                    && reader.u8()? == 0,
                "unexpected cargo response"
            );
            let slot = reader.u16()?;
            reader.finish()?;
            ensure!((3..232).contains(&slot), "invalid cargo destination");
            return Ok(Self::Cargo(slot));
        }
        let Command::Inlay { jewels, .. } = command else {
            ensure!(body == command.success(&[]), "unexpected move response");
            if let Command::AddAvatarSocket { tool_slot, .. } = command {
                return Ok(Self::SocketAdded(*tool_slot));
            }
            return Ok(Self::Applied(vec![]));
        };
        let mut reader = Reader::new(body);
        ensure!(reader.u8()? == 1, "unexpected emblem response");
        let count = usize::from(reader.u8()?);
        let mut remaining = Vec::<EmblemStack>::new();
        for &(cell, _) in jewels {
            if let Some(stack) = remaining.iter_mut().find(|s| s.cell.slot == cell.slot) {
                ensure!(stack.cell == cell, "conflicting emblem source");
                stack.consumed += 1;
                continue;
            }
            ensure!(reader.u16()? == cell.slot, "unexpected emblem source");
            remaining.push(EmblemStack {
                cell,
                consumed: 1,
                remaining: reader.u32()?,
            });
        }
        reader.finish()?;
        ensure!(count == remaining.len(), "unexpected emblem stack count");
        Ok(Self::Applied(remaining))
    }

    /// 414FB3 调用 SetCount，零余量移除整堆。频道快照、网络线程与画面使用同一入口。
    pub fn apply(&self, inventory: &mut crate::inventory::CNRDInventory) -> Result<()> {
        // 415344..4153AD 的成功应答没有余量，按回传槽扣一件，末件移除。
        if let Self::SocketAdded(slot) = self {
            let bag = inventory.spaces.get_mut(&0).ok_or_else(|| anyhow::anyhow!("missing main bag"))?;
            let tool = bag.get_mut(slot).filter(|i| i.id == AVATAR_DRILL && i.additional > 0)
                .ok_or_else(|| anyhow::anyhow!("stale avatar drill response"))?;
            tool.additional -= 1;
            if tool.additional == 0 {
                bag.remove(slot);
            }
            return Ok(());
        }
        let Self::Applied(remaining) = self else {
            return Ok(());
        };
        if remaining.is_empty() {
            return Ok(());
        }
        let bag = inventory
            .spaces
            .get_mut(&0)
            .ok_or_else(|| anyhow::anyhow!("missing main bag"))?;
        for stack in remaining {
            ensure!(
                bag.get(&stack.cell.slot).is_some_and(|item| {
                    item.id == stack.cell.id
                        && item.additional.checked_sub(stack.consumed) == Some(stack.remaining)
                }),
                "stale emblem response"
            );
        }
        for stack in remaining {
            if stack.remaining == 0 {
                bag.remove(&stack.cell.slot);
            } else if let Some(item) = bag.get_mut(&stack.cell.slot) {
                item.additional = stack.remaining;
            }
        }
        Ok(())
    }
}

impl Client {
    /// 214 的余量由应答给出，只有目标装扮正文等待空间一的通知 14。
    pub fn avatar_command(&mut self, command: &Command, mask: u16) -> Result<Reply> {
        let check = if command.endpoints().is_some() {
            self.player_data.inventory_value()? ^ u32::from(mask & 0x7fff)
        } else {
            0
        };
        let (opcode, b) = command.packet(check)?;
        self.send(opcode, &b)?;
        let frame = self.wait(1, opcode)?;
        let reply = Reply::read(command, &frame.body)?;
        if matches!(reply, Reply::Rejected(_)) {
            return Ok(reply);
        }
        reply.apply(&mut self.player_data.inventory)?;
        match command {
            Command::Equip { .. } | Command::Move { .. } => {
                // 同队换装可能先收到队友详情，只能用本人的穿戴通知完成请求。
                let actor = self.player_data.actor_id;
                self.wait_matching(0, crate::USERINFO, |f| {
                    Ok(f.body.first() == Some(&1)
                        && crate::player::CharacterDetails::parse(&f.body)?
                            .iter()
                            .any(|d| Some(d.actor_id) == actor))
                })?;
            }
            Command::Sort { space } => {
                self.wait_matching(0, crate::inventory::ITEM_LIST, |f| {
                    Ok(f.body.first() == Some(space))
                })?;
                self.wait(0, crate::item_attr::ITEM_LOCK_LIST)?;
            }
            Command::Cargo {
                from,
                source,
                to,
                destination,
                ..
            } => {
                // 两端各发一次最终值。同空间变更合在一个列表中。
                let actual = match &reply {
                    Reply::Cargo(slot) => *slot,
                    _ => destination.slot,
                };
                for (space, slot) in [(*from, source.slot), (*to, actual)] {
                    self.wait_matching(0, crate::inventory::UPDATE_ITEM_LIST, |f| {
                        if f.body.first() != Some(&space) {
                            return Ok(false);
                        }
                        let list = crate::inventory::ItemList::parse(&f.body, false)?;
                        let has = |index| list.items.iter().any(|i| i.slot == index);
                        Ok(has(slot) && (from != to || has(destination.slot)))
                    })?;
                    if from == to {
                        break;
                    }
                }
                // 锁定装备跨空间移动还会收到 270。源槽仍带锁时，两条 14 并未完成本次操作。
                if from != to && self.player_data.item_lock(*from, source.slot).is_some() {
                    self.wait_matching(0, crate::item_attr::ITEM_LOCK_LIST, |frame| {
                        let locks = crate::item_attr::ItemLockState::parse(&frame.body)?;
                        Ok(!locks.iter().any(|lock| lock.space == *from && lock.slot == source.slot))
                    })?;
                }
            }
            Command::Swap {
                space,
                destination,
                source,
            } => {
                self.wait_matching(0, crate::inventory::UPDATE_ITEM_LIST, |f| {
                    if f.body.first() != Some(space) {
                        return Ok(false);
                    }
                    let list = crate::inventory::ItemList::parse(&f.body, false)?;
                    Ok([destination, source]
                        .iter()
                        .all(|cell| list.items.iter().any(|i| i.slot == cell.slot)))
                })?;
            }
            Command::AddAvatarSocket { avatar, .. } => {
                // 4153CB 直接从已更新的装扮栏取结果，通知 14 在 219 应答之前到达。
                ensure!(self.player_data.inventory.item(1, avatar.slot).is_some_and(|i|
                    i.id == avatar.id && i.avatar_sockets.len() == 30
                    && i.avatar_sockets.chunks_exact(6).any(|s| s[..2] != [0, 0])),
                    "missing avatar socket update");
            }
            Command::Inlay { avatar, jewels } => {
                self.wait_matching(0, crate::inventory::UPDATE_ITEM_LIST, |f| {
                    if f.body.first() != Some(&1) {
                        return Ok(false);
                    }
                    let list = crate::inventory::ItemList::parse(&f.body, false)?;
                    Ok(list.items.iter().any(|i| {
                        i.slot == avatar.slot
                            && i.id == avatar.id
                            && i.avatar_sockets.len() == 30
                            && jewels.iter().all(|(source, index)| {
                                let offset = usize::from(*index) * 6 + 2;
                                i.avatar_sockets[offset..offset + 4] == source.id.to_le_bytes()
                            })
                    }))
                })?;
            }
        }
        Ok(reply)
    }
}

pub const DISJOINT_AVATAR: u16 = 215;
/// 489615 的单装扮转换。目标固定在装扮空间。
pub fn disjoint_avatar_cell(body: &[u8]) -> Result<Cell> {
    let mut r = Reader::new(body);
    let cell = Cell::read(&mut r)?;
    r.padding()?;
    Ok(cell)
}

/// 4150EF 的奖励格，数量是堆叠后的总数。
pub type Converted = Vec<(u8, u32, u32)>;
impl Client {
    /// 校验原槽和每个奖励格。库存变更由频道统一下发。
    pub fn disjoint_avatar(&mut self, cell: Cell) -> Result<Result<Converted,u8>> {
        let mut b = vec![];
        cell.write(&mut b);
        self.send(DISJOINT_AVATAR, &b)?;
        let f = self.wait(1, DISJOINT_AVATAR)?;
        if let [0, e] = f.body.as_slice() {
            return Ok(Err(*e));
        }
        let mut r = Reader::new(&f.body);
        ensure!(r.u8()? == 1 && r.u16()? == cell.slot, "avatar slot mismatch");
        let mut rows = vec![];
        for _ in 0..r.u16()? {
            rows.push((r.u8()?, r.u32()?, r.u32()?));
        }
        r.finish()?;
        Ok(Ok(rows))
    }
}
