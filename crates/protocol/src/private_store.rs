//! CNRDPrivateStoreWindow 的命令、同街道通知与商品行。
use crate::{Client, Frame, Reader, inventory::Item, put_string};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeSet;

pub const BUY_PRIVATE_STORE_ITEM: u16 = 85;
pub const ENTER_PRIVATE_STORE: u16 = 86;
pub const EXIT_PRIVATE_STORE: u16 = 87;
pub const CREATE_PRIVATE_STORE: u16 = 88;
pub const REMOVE_PRIVATE_STORE: u16 = 89;
pub const COMPLETE_PRIVATE_STORE: u16 = 90;

pub const CREATED: u16 = 78;
pub const REMOVED: u16 = 79;
pub const FORCE_REMOVE: u16 = 80;
pub const COMPLETE_DISPLAY: u16 = 81;
pub const SOLD: u16 = 82;
pub const PRIVATE_STORE_ITEM: u16 = 83;
pub const PRIVATE_STORE_LIST: u16 = 84;
pub const SLOTS: u16 = 14;

/// 协议编号和方向共同决定分派，命令 78..84 不属于商店。强制收摊另发成功的命令 89。
pub fn is_notice(f: &Frame) -> bool {
    f.kind == 0 && matches!(f.opcode, CREATED..=PRIVATE_STORE_LIST)
        || f.kind == 1 && f.opcode == REMOVE_PRIVATE_STORE && f.body.first() == Some(&1)
}

/// 82 成交通知已经携带扣除手续费后的持金。卖家不依赖另一个背包增量。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sale {
    pub balance: u32,
    pub item: u32,
    pub slot: u16,
    pub amount: u32,
    pub buyer: String,
    pub gross: u32,
    pub fee: u32,
}

impl Sale {
    /// 按 PrivateStores.Buy 成交通知写入顺序编码。姓名采用角色名的 GBK 长度限制。
    pub fn body(&self) -> Result<Vec<u8>> {
        let mut b = vec![1];
        b.extend(self.balance.to_le_bytes());
        b.extend(self.item.to_le_bytes());
        b.extend(self.slot.to_le_bytes());
        b.extend(self.amount.to_le_bytes());
        put_string(&mut b, &crate::name_bytes(&self.buyer)?);
        b.extend(self.gross.to_le_bytes());
        b.extend(self.fee.to_le_bytes());
        Ok(b)
    }

    /// 拒绝通知只携带错误码。完整读取成功通知后才允许提交余额。
    pub fn parse(b: &[u8]) -> Result<Result<Self, u8>> {
        let mut r = Reader::new(b);
        let result = match r.u8()? {
            0 => Err(r.u8()?),
            1 => Ok(Self {
                balance: r.u32()?,
                item: r.u32()?,
                slot: r.u16()?,
                amount: r.u32()?,
                buyer: r.gbk_string(29)?,
                gross: r.u32()?,
                fee: r.u32()?,
            }),
            _ => anyhow::bail!("个人商店成交状态无效"),
        };
        r.finish()?;
        Ok(result)
    }

    /// 角色在线资料和界面共用同一金币槽位，重复通知不可再次叠加。
    pub fn apply(&self, inventory: &mut crate::inventory::CNRDInventory) -> Result<()> {
        inventory
            .spaces
            .get_mut(&0)
            .and_then(|s| s.get_mut(&0))
            .context("缺少摊主金币栏")?
            .additional = self.balance;
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Display {
    pub slot: u16,
    pub price: u32,
    pub space: u8,
    pub source: u16,
    pub additional: u32,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Create {
        town: u8,
        area: u8,
        position: [u16; 2],
    },
    Complete {
        title: String,
        items: Vec<Display>,
    },
    Close,
    Enter(u16),
    Exit,
    Buy {
        slot: u16,
        amount: u32,
    },
}
/// 商店标题按 GBK 的字节数限制，拒绝不可表示的字符和零字节。
pub fn put_title(b: &mut Vec<u8>, title: &str) -> Result<()> {
    let (bytes, _, bad) = encoding_rs::GBK.encode(title);
    ensure!(
        !bad && bytes.len() <= 40 && !bytes.contains(&0),
        "个人商店标题无效"
    );
    put_string(b, &bytes);
    Ok(())
}
impl Command {
    /// 982276..982426、9839A1..983C88。原物品附加值对装备和堆叠分别处理。
    pub fn packet(&self) -> Result<(u16, Vec<u8>)> {
        let mut b = Vec::new();
        let op = match self {
            Self::Create {
                town,
                area,
                position,
            } => {
                b.extend([*town, *area]);
                for x in position {
                    b.extend(x.to_le_bytes())
                }
                CREATE_PRIVATE_STORE
            }
            Self::Complete { title, items } => {
                put_title(&mut b, title)?;
                b.push(items.len().try_into()?);
                for i in items {
                    b.extend(i.slot.to_le_bytes());
                    b.extend(i.price.to_le_bytes());
                    b.push(i.space);
                    b.extend(i.source.to_le_bytes());
                    b.extend(i.additional.to_le_bytes());
                }
                COMPLETE_PRIVATE_STORE
            }
            Self::Close => REMOVE_PRIVATE_STORE,
            Self::Enter(actor) => {
                b.extend(u32::from(*actor).to_le_bytes());
                ENTER_PRIVATE_STORE
            }
            Self::Exit => EXIT_PRIVATE_STORE,
            Self::Buy { slot, amount } => {
                b.extend(slot.to_le_bytes());
                b.extend(amount.to_le_bytes());
                BUY_PRIVATE_STORE_ITEM
            }
        };
        Ok((op, b))
    }
    /// 开店只允许每件物品、每个商店槽出现一次。协议接受参考服的两字节店主与原版四字节写法。
    pub fn parse(f: &Frame) -> Result<Self> {
        let mut r = Reader::new(&f.body);
        let cmd = match f.opcode {
            CREATE_PRIVATE_STORE => Self::Create {
                town: r.u8()?,
                area: r.u8()?,
                position: [r.u16()?, r.u16()?],
            },
            COMPLETE_PRIVATE_STORE => {
                let title = r.gbk_text(40)?;
                let count = r.u8()?;
                ensure!(
                    !title.is_empty() && (1..=SLOTS).contains(&u16::from(count)),
                    "商店标题或数量无效"
                );
                let (mut slots, mut sources) = (BTreeSet::new(), BTreeSet::new());
                let mut items = vec![];
                for _ in 0..count {
                    let i = Display {
                        slot: r.u16()?,
                        price: r.u32()?,
                        space: r.u8()?,
                        source: r.u16()?,
                        additional: r.u32()?,
                    };
                    ensure!(
                        i.slot < SLOTS
                            && (1..=i32::MAX as u32).contains(&i.price)
                            && matches!(i.space, 0 | 1 | 7)
                            && slots.insert(i.slot)
                            && sources.insert((i.space, i.source)),
                        "个人商店上架格无效"
                    );
                    items.push(i)
                }
                Self::Complete { title, items }
            }
            REMOVE_PRIVATE_STORE => Self::Close,
            ENTER_PRIVATE_STORE => Self::Enter(if f.body.len() == 4 {
                r.u32()?.try_into()?
            } else {
                r.u16()?
            }),
            EXIT_PRIVATE_STORE => Self::Exit,
            BUY_PRIVATE_STORE_ITEM => {
                let slot = r.u16()?;
                let amount = r.u32()?;
                ensure!(
                    slot < SLOTS && (1..=i32::MAX as u32).contains(&amount),
                    "购买数量无效"
                );
                Self::Buy { slot, amount }
            }
            _ => anyhow::bail!("未知商店命令"),
        };
        r.padding()?;
        Ok(cmd)
    }
}
/// 86 与 85 成功回包共用正文，封装字节只随正式库存通知同步。
pub fn put_item(b: &mut Vec<u8>, i: &Item) -> Result<()> {
    b.extend(i.id.to_le_bytes());
    b.extend(i.additional.to_le_bytes());
    b.push(i.attribute);
    b.extend(i.durability.to_le_bytes());
    b.extend(i.enchant.to_le_bytes());
    b.push(i.enhance_type);
    b.extend(i.enhance_value.to_le_bytes());
    if !i.avatar_sockets.is_empty() {
        ensure!(i.avatar_sockets.len() == 30, "装扮镶嵌信息无效");
        b.extend(30u32.to_le_bytes());
        b.extend(&i.avatar_sockets);
    }
    Ok(())
}
/// 按注册的物品类型读取装扮附加数据，避免把下一条货物误判为当前物品。
pub fn read_item(r: &mut Reader<'_>, slot: u16, avatar: impl FnOnce(u32) -> bool) -> Result<Item> {
    let mut i = Item {
        slot,
        id: r.u32()?,
        additional: r.u32()?,
        attribute: r.u8()?,
        durability: r.u16()?,
        enchant: r.u32()?,
        enhance_type: r.u8()?,
        enhance_value: r.u16()?,
        ..Default::default()
    };
    if avatar(i.id) {
        ensure!(r.u32()? == 30, "装扮孔长度无效");
        i.avatar_sockets = r.take(30)?.to_vec();
    }
    Ok(i)
}
impl Client {
    /// 只等待本次商店操作的回执，中途到达的通知沿用频道队列。
    pub fn private_store(&mut self, cmd: &Command) -> Result<Frame> {
        let (op, b) = cmd.packet()?;
        self.send(op, &b)?;
        let reply = self.wait(1, op)?;
        if op == BUY_PRIVATE_STORE_ITEM && reply.body.first() == Some(&1) {
            // 分堆时每个目标都有 85。消费至两份正式库存，避免剩余 85 匹配下次购买。
            for space in [0, 1] {
                self.wait_matching(0, crate::inventory::ITEM_LIST, |f| {
                    Ok(f.body.first() == Some(&space))
                })?;
            }
        }
        Ok(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 90 的格子不占用相邻字段，GBK 长度和十六字节尾部按线包实际长度计算。
    #[test]
    fn private_store_command_shapes() -> Result<()> {
        let lot = Display {
            slot: 13,
            price: 999,
            space: 0,
            source: 9,
            additional: 711,
        };
        for cmd in [
            Command::Create {
                town: 1,
                area: 0,
                position: [785, 158],
            },
            Command::Complete {
                title: "材料".into(),
                items: vec![lot.clone()],
            },
            Command::Buy {
                slot: 13,
                amount: 1,
            },
            Command::Enter(0x1234),
            Command::Exit,
            Command::Close,
        ] {
            let (opcode, mut body) = cmd.packet()?;
            if opcode == ENTER_PRIVATE_STORE {
                assert_eq!(body, [0x34, 0x12, 0, 0]);
            }
            if opcode == COMPLETE_PRIVATE_STORE {
                assert_eq!(body.len(), 4 + 4 + 1 + 13);
                assert_eq!(&body[..4], &4u32.to_le_bytes());
            }
            body.resize(body.len().next_multiple_of(16), 0);
            let f = Frame {
                kind: 1,
                opcode,
                body,
            };
            assert_eq!(Command::parse(&f)?, cmd);
            assert!(!is_notice(&f));
        }
        for mut invalid in [
            lot.clone(),
            Display {
                slot: 2,
                ..lot.clone()
            },
            Display {
                source: 10,
                ..lot.clone()
            },
        ] {
            invalid.price = 200;
            let (opcode, body) = Command::Complete {
                title: "商店".into(),
                items: vec![lot.clone(), invalid],
            }
            .packet()?;
            assert!(
                Command::parse(&Frame {
                    kind: 1,
                    opcode,
                    body
                })
                .is_err()
            );
        }
        assert!(put_title(&mut vec![], &"装".repeat(20)).is_ok());
        assert!(put_title(&mut vec![], &"装".repeat(21)).is_err());
        assert!(put_title(&mut vec![], "甲\0乙").is_err());
        Ok(())
    }

    /// 82 完整通知只替换净余额，拒绝、截断、重复均不能多发金币。
    #[test]
    fn private_store_sold_balance() -> Result<()> {
        let sale = Sale {
            balance: 10192,
            item: 3171,
            slot: 1,
            amount: 2,
            buyer: "买家".into(),
            gross: 200,
            fee: 8,
        };
        let body = sale.body()?;
        assert_eq!(Sale::parse(&body)?, Ok(sale));
        let mut player = crate::player::PlayerData::default();
        player.inventory.spaces.entry(0).or_default().insert(
            0,
            Item {
                additional: 10000,
                ..Default::default()
            },
        );
        assert!(player.receive(SOLD, &body[..body.len() - 1]).is_err());
        player.receive(SOLD, &[0, 22])?;
        assert_eq!(player.inventory.currency(0), Some(10000));
        for _ in 0..2 {
            player.receive(SOLD, &body)?;
            assert_eq!(player.inventory.currency(0), Some(10192));
        }
        Ok(())
    }

    /// 86 的装扮孔有独立长度，后接材料时也不能误读下一格。
    #[test]
    fn private_store_avatar_and_stack() -> Result<()> {
        let a = Item {
            slot: 3,
            id: 39000,
            avatar_sockets: (0..30).collect(),
            ..Default::default()
        };
        let b = Item {
            slot: 5,
            id: 3171,
            additional: 15,
            ..Default::default()
        };
        let mut bytes = vec![];
        put_item(&mut bytes, &a)?;
        put_item(&mut bytes, &b)?;
        assert_eq!(bytes.len(), 18 + 4 + 30 + 18);
        let mut r = Reader::new(&bytes);
        assert_eq!(read_item(&mut r, 3, |id| id == 39000)?, a);
        assert_eq!(read_item(&mut r, 5, |id| id == 39000)?, b);
        r.finish()?;
        bytes[18] = 29;
        assert!(read_item(&mut Reader::new(&bytes), 3, |_| true).is_err());
        Ok(())
    }
}
