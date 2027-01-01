//! 直接交易复用 REQ_PEER、RES_PEER 和 MOVE_ITEMSPACE。类型和端点在分发前区分。
use crate::{
    Client, Frame, Reader,
    avatar::{Cell, MOVE_ITEMSPACE},
    inventory::Item,
    party::{ACCEPTED, REQ_PEER, REQUEST, RES_PEER},
};
use anyhow::{Result, ensure};

pub const SPACE: u8 = 4;
pub const SLOTS: std::ops::Range<u16> = 3..27;
pub const SET_TRADE_STATE: u16 = 26;
pub const UPDATE: u16 = 15;
pub const CANCEL: u16 = 16;
pub const STATE: u16 = 17;
pub const COMPLETE: u16 = 18;

/// 先判别类型和空间，避免组队、金库和普通穿脱被交易处理器截获。
pub fn is_command(frame: &Frame) -> bool {
    match frame.opcode {
        REQ_PEER | RES_PEER => frame.body.get(2) == Some(&1),
        MOVE_ITEMSPACE => frame.body.first() == Some(&SPACE) || frame.body.get(11) == Some(&SPACE),
        SET_TRADE_STATE => true,
        _ => false,
    }
}

/// 对方拒绝和双方最后确认时的背包满是异步命令失败，不能丢弃。
pub fn is_notice(frame: &Frame) -> bool {
    match (frame.kind, frame.opcode) {
        (0, REQUEST | ACCEPTED) => frame.body.get(2) == Some(&1),
        (0, UPDATE | CANCEL | STATE | COMPLETE) => true,
        (1, RES_PEER) => frame.body == [0, 0x83, 1],
        (1, SET_TRADE_STATE) => frame.body == [0, 4],
        _ => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Movement {
    pub from: u8,
    pub source: Cell,
    pub amount: u32,
    pub to: u8,
    pub destination: Cell,
}

impl Movement {
    /// 回复中仅有两个空间、槽、数量和放入时的拍卖均价。
    pub fn reply(self, slot: u16, average: u32) -> Vec<u8> {
        let mut body = vec![1, self.from];
        body.extend(self.source.slot.to_le_bytes());
        body.extend(self.amount.to_le_bytes());
        body.push(self.to);
        body.extend(slot.to_le_bytes());
        if self.to == SPACE {
            body.extend(average.to_le_bytes());
        }
        body
    }

    /// 回执与当前命令逐项比对后才改变临时栏。
    pub fn check_reply(self, body: &[u8]) -> Result<(u16, u32)> {
        let mut r = Reader::new(body);
        ensure!(
            r.u8()? == 1
                && r.u8()? == self.from
                && r.u16()? == self.source.slot
                && r.u32()? == self.amount
                && r.u8()? == self.to,
            "交易移动回执不匹配"
        );
        let slot = r.u16()?;
        let average = if self.to == SPACE { r.u32()? } else { 0 };
        r.finish()?;
        Ok((slot, average))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Invite(u16, u32),
    Accept(u16, u32),
    Reject(u16),
    Move(Movement),
    State(u8),
}
impl Command {
    /// 48CD90、A23434 和 48D278 共用本会话的命令封装。
    pub fn frame(self) -> Frame {
        let mut body = Vec::new();
        let opcode = match self {
            Self::Invite(actor, _) | Self::Accept(actor, _) | Self::Reject(actor) => {
                body.extend(actor.to_le_bytes());
                body.push(1);
                let argument = match self {
                    Self::Invite(_, n) | Self::Accept(_, n) => n,
                    _ => 0,
                };
                body.extend(argument.to_le_bytes());
                if matches!(self, Self::Reject(_)) {
                    body.push(0x83);
                }
                if matches!(self, Self::Invite(..)) {
                    REQ_PEER
                } else {
                    RES_PEER
                }
            }
            Self::State(state) => {
                body.push(state);
                SET_TRADE_STATE
            }
            Self::Move(m) => {
                body.push(m.from);
                body.extend(m.source.slot.to_le_bytes());
                body.extend(m.source.id.to_le_bytes());
                body.extend(m.amount.to_le_bytes());
                body.push(m.to);
                body.extend(m.destination.slot.to_le_bytes());
                body.extend(m.destination.id.to_le_bytes());
                body.extend(0u32.to_le_bytes());
                MOVE_ITEMSPACE
            }
        };
        Frame {
            kind: 1,
            opcode,
            body,
        }
    }

    /// 参考服按金币槽和物品槽分别校验，通用解码只处理端点与命令宽度。
    pub fn parse(f: &Frame) -> Result<Self> {
        ensure!(is_command(f), "非交易命令");
        let mut r = Reader::new(&f.body);
        let command = match f.opcode {
            REQ_PEER | RES_PEER => {
                let actor = r.u16()?;
                ensure!(r.u8()? == 1);
                let weight = r.u32()?;
                if f.opcode == REQ_PEER {
                    Self::Invite(actor, weight)
                } else if f.body.get(7) == Some(&0x83) {
                    r.u8()?;
                    Self::Reject(actor)
                } else {
                    Self::Accept(actor, weight)
                }
            }
            MOVE_ITEMSPACE => {
                let from = r.u8()?;
                let source = Cell {
                    slot: r.u16()?,
                    id: r.u32()?,
                };
                let amount = r.u32()?;
                let to = r.u8()?;
                let destination = Cell {
                    slot: r.u16()?,
                    id: r.u32()?,
                };
                let _check = r.u32()?;
                ensure!(
                    matches!((from, to), (SPACE, 0 | 1 | 7) | (0 | 1 | 7, SPACE))
                        && (1..=i32::MAX as u32).contains(&amount)
                );
                Self::Move(Movement {
                    from,
                    source,
                    amount,
                    to,
                    destination,
                })
            }
            SET_TRADE_STATE => Self::State(r.u8()?),
            _ => unreachable!(),
        };
        r.padding()?;
        Ok(command)
    }
}

/// 428180 的报价行省去封装字节。仅有效装扮实例追加长度和五个镶嵌槽。
pub fn offer_body(i: &Item, average: u32) -> Vec<u8> {
    let mut b = i.slot.to_le_bytes().to_vec();
    b.extend(i.id.to_le_bytes());
    b.extend(i.additional.to_le_bytes());
    b.push(i.attribute);
    b.extend(i.durability.to_le_bytes());
    b.extend(i.enchant.to_le_bytes());
    b.push(i.enhance_type);
    b.extend(i.enhance_value.to_le_bytes());
    if !i.avatar_sockets.is_empty() && i.id != u32::MAX {
        b.extend((i.avatar_sockets.len() as u32).to_le_bytes());
        b.extend(&i.avatar_sockets);
    }
    b.extend(average.to_le_bytes());
    b
}

/// 装扮的判定来自当前 PVF 类型索引，不能由剩余长度猜测。
pub fn read_offer(body: &[u8], avatar: impl FnOnce(u32) -> bool) -> Result<(Item, u32)> {
    let mut r = Reader::new(body);
    let mut item = Item {
        slot: r.u16()?,
        id: r.u32()?,
        additional: r.u32()?,
        attribute: r.u8()?,
        durability: r.u16()?,
        enchant: r.u32()?,
        enhance_type: r.u8()?,
        enhance_value: r.u16()?,
        ..Item::default()
    };
    ensure!((item.slot == 0 && item.id == 0) || (SLOTS.contains(&item.slot) && item.id != 0));
    if item.id != u32::MAX && item.id != 0 && avatar(item.id) {
        ensure!(r.u32()? == 30, "装扮镶嵌长度错误");
        item.avatar_sockets = r.take(30)?.to_vec();
    }
    let average = r.u32()?;
    r.finish()?;
    Ok((item, average))
}

impl Client {
    /// 936050 使用当前会话库存。异步报价和结算通知仍经统一队列交付。
    pub fn exchange(&mut self, command: Command, mask: u16) -> Result<Frame> {
        let mut f = command.frame();
        if f.opcode == MOVE_ITEMSPACE {
            let check = self.player_data.inventory_value()? ^ u32::from(mask & 0x7fff);
            f.body[18..].copy_from_slice(&check.to_le_bytes());
        }
        self.send(f.opcode, &f.body)?;
        self.wait_matching(1, f.opcode, |f| {
            Ok(!(f.opcode == RES_PEER && f.body == [0, 0x83, 1]))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 交易拒绝和普通组队请求共用命令号，但只有特定正文转入此分发。
    #[test]
    fn exchange_commands_and_padding() {
        let movement = Movement {
            from: 0,
            source: Cell { slot: 43, id: 77 },
            amount: 2,
            to: SPACE,
            destination: Cell { slot: 0, id: 0 },
        };
        for cmd in [
            Command::Invite(12, 42),
            Command::Reject(12),
            Command::Accept(12, 30),
            Command::Move(movement),
            Command::State(3),
        ] {
            let mut f = cmd.frame();
            assert_eq!(Command::parse(&f).unwrap(), cmd);
            f.body.resize(f.body.len().div_ceil(16) * 16, 0);
            assert_eq!(Command::parse(&f).unwrap(), cmd);
            *f.body.last_mut().unwrap() = 1;
            assert!(Command::parse(&f).is_err());
        }
        assert!(!is_command(&crate::party::Command::Invite(12, 42).frame()));
        assert_eq!(
            movement.check_reply(&movement.reply(5, 108)).unwrap(),
            (5, 108)
        );
    }

    /// 交易行不是普通库存行。检查装扮长度、增强数据与均价的边界。
    #[test]
    fn exchange_avatar_and_gold() {
        let i = Item {
            slot: 3,
            id: 42,
            attribute: 7,
            enchant: 13,
            enhance_type: 2,
            enhance_value: 770,
            avatar_sockets: vec![3; 30],
            ..Default::default()
        };
        let body = offer_body(&i, 52);
        assert_eq!(body.len(), 58);
        assert_eq!(read_offer(&body, |_| true).unwrap(), (i, 52));
        assert!(read_offer(&body, |_| false).is_err());
        assert!(read_offer(&body[0..57], |_| true).is_err());
        let gold = Item {
            additional: 4000,
            ..Default::default()
        };
        assert_eq!(
            read_offer(&offer_body(&gold, 0), |_| false).unwrap(),
            (gold, 0)
        );
    }
}
