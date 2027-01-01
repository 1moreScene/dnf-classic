//! Citris 2009 拍卖行。两个搜索命令都以 196 应答，197 通知为独立的服务状态。
use crate::{Client, Reader, inventory::Item, name_bytes};
use anyhow::{Context, Result, bail, ensure};

pub const AUCTION_ASK_AVERAGE_PRICE: u16 = 192;
pub const AUCTION_REGIST_ITEM: u16 = 193;
pub const AUCTION_REGIST_CANCEL: u16 = 194;
pub const AUCTION_BIDDING: u16 = 195;
pub const AUCTION_SEARCH_BY_ITEM_KEY: u16 = 196;
pub const AUCTION_SEARCH_BY_NO_ITEM_KEY: u16 = 197;
pub const AUCTION_MY_REGISTED_ITEM_INFO: u16 = 198;
pub const AUCTION_MY_BIDDING_INFO: u16 = 199;
pub const AUCTION_SERVICE_STATE: u16 = 197;
pub const AUCTION_RESULT: u16 = 181;
pub const DEPOSIT: u32 = 10_000;
pub const PRICE_LIMIT: u32 = 300_000_000;
pub const PAGE_SIZE: usize = 60;
pub const MAX_KEYS: usize = 20;

/// 438438[181] → 436E80 的拍卖结果。物品列为脚本编号，末列与通知 99 同义。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuctionResult {
    pub kind: u8,
    pub item: u32,
    pub mail_count: i16,
}

impl AuctionResult {
    pub const OUTBID: u8 = 0;
    pub const SOLD: u8 = 1;
    pub const WON: u8 = 2;
    pub const UNSOLD: u8 = 3;
    pub const REFUNDED: u8 = 4;
    pub const CANCELLED: u8 = 5;

    /// 962D01 的六项选择表与 436ED9 的有符号短整数。
    pub fn parse(body: &[u8]) -> Result<Self> {
        ensure!(
            body.len() == 7 && body[0] <= Self::CANCELLED,
            "invalid auction result"
        );
        Ok(Self {
            kind: body[0],
            item: u32::from_le_bytes(body[1..5].try_into()?),
            mail_count: i16::from_le_bytes(body[5..7].try_into()?),
        })
    }

    /// 物品编号紧接类型字节，不插入内存对齐填充。
    pub fn body(self) -> Vec<u8> {
        let mut bytes = vec![self.kind];
        bytes.extend(self.item.to_le_bytes());
        bytes.extend(self.mail_count.to_le_bytes());
        bytes
    }
}

/// BidAuction 先将单精度 1.05 提升到双精度再截断。任何再次出价都须高于前价。
pub fn next_bid(previous: u32) -> u32 {
    ((f64::from(previous) * f64::from(1.05f32)) as u32).max(previous.saturating_add(1))
}

/// 197 命令没有独立的成功或失败应答分支。
pub fn reply_opcode(opcode: u16) -> u16 {
    if opcode == AUCTION_SEARCH_BY_NO_ITEM_KEY {
        AUCTION_SEARCH_BY_ITEM_KEY
    } else {
        opcode
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Registration {
    pub space: u8,
    pub slot: u8,
    pub item: u32,
    pub count: u32,
    pub bid: u32,
    pub buyout: u32,
}

impl Registration {
    /// 961D36 的 FFFFFFFF 表示本栏未报价，至少须提供一种价格。
    pub fn valid(&self) -> bool {
        self.item != 0
            && (1..=i32::MAX as u32).contains(&self.count)
            && match (self.bid, self.buyout) {
                (u32::MAX, price) | (price, u32::MAX) => (1..PRICE_LIMIT).contains(&price),
                (bid, buyout) => bid > 0 && bid <= buyout && buyout < PRICE_LIMIT,
            }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Search {
    pub offset: u32,
    pub category: u16,
    pub rarity: u8,
    pub min_enhance: u8,
    pub max_enhance: u8,
    pub min_level: u8,
    pub max_level: u8,
    pub keys: Vec<u32>,
}

impl Default for Search {
    /// AuctionSearchCategory 的全部分类及 Handle_AUCTION 的无限制等级、稀有度。
    fn default() -> Self {
        Self {
            offset: 0,
            category: 10002,
            rarity: 6,
            min_enhance: 0,
            max_enhance: 31,
            min_level: 0,
            max_level: 0,
            keys: vec![],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Average(u32, u8),
    Register(Registration),
    Cancel(u64),
    Bid(u64, u32),
    Search(Search),
    Mine,
    Bids,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub id: u64,
    pub price: u32,
    pub buyout: u32,
    /// 搜索页均价，无报价时为 FFFFFFFF。
    pub average: u32,
    /// 上架页为当前竞拍者，搜索和竞拍页为卖家。
    pub name: String,
    pub my_bid: u32,
    pub hours: u8,
    pub item: Item,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Done,
    Average(u32),
    Rows { total: u32, rows: Vec<Row> },
}

impl Request {
    /// 9608D0、9609DF 分别发送带物品编号和不带编号的条件。
    pub fn wire(&self) -> Result<(u16, Vec<u8>)> {
        let mut b = vec![];
        let opcode = match self {
            Self::Average(id, level) => {
                b.extend(id.to_le_bytes());
                b.push(*level);
                AUCTION_ASK_AVERAGE_PRICE
            }
            Self::Register(reg) => {
                b.extend([reg.space, reg.slot]);
                for field in [reg.item, reg.count, reg.bid, reg.buyout] {
                    b.extend(field.to_le_bytes());
                }
                AUCTION_REGIST_ITEM
            }
            Self::Cancel(id) => {
                b.extend(id.to_le_bytes());
                AUCTION_REGIST_CANCEL
            }
            Self::Bid(id, amt) => {
                b.extend(amt.to_le_bytes());
                b.extend(id.to_le_bytes());
                AUCTION_BIDDING
            }
            Self::Search(s) => {
                b.extend(s.offset.to_le_bytes());
                if s.keys.is_empty() {
                    b.extend(s.category.to_le_bytes());
                    b.extend([
                        s.rarity,
                        s.min_enhance,
                        s.max_enhance,
                        s.min_level,
                        s.max_level,
                    ]);
                    AUCTION_SEARCH_BY_NO_ITEM_KEY
                } else {
                    ensure!(
                        s.keys.len() <= MAX_KEYS
                            && s.min_enhance <= s.max_enhance
                            && s.max_enhance <= 31,
                        "invalid auction search"
                    );
                    b.extend([s.min_enhance, s.max_enhance, s.keys.len() as u8]);
                    b.extend(s.category.to_le_bytes());
                    for id in &s.keys {
                        b.extend(id.to_le_bytes());
                    }
                    AUCTION_SEARCH_BY_ITEM_KEY
                }
            }
            Self::Mine => AUCTION_MY_REGISTED_ITEM_INFO,
            Self::Bids => AUCTION_MY_BIDDING_INFO,
        };
        Ok((opcode, b))
    }

    /// 按 ValidAuctionRequest 核对命令长度、编号数量和补零，报价错误由业务层返回原错误码。
    pub fn parse(opcode: u16, body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let req = match opcode {
            AUCTION_ASK_AVERAGE_PRICE => Self::Average(r.u32()?, r.u8()?),
            AUCTION_REGIST_ITEM => Self::Register(Registration {
                space: r.u8()?,
                slot: r.u8()?,
                item: r.u32()?,
                count: r.u32()?,
                bid: r.u32()?,
                buyout: r.u32()?,
            }),
            AUCTION_REGIST_CANCEL => Self::Cancel(u64::from_le_bytes(r.take(8)?.try_into()?)),
            AUCTION_BIDDING => {
                let amount = r.u32()?;
                Self::Bid(u64::from_le_bytes(r.take(8)?.try_into()?), amount)
            }
            AUCTION_SEARCH_BY_ITEM_KEY => {
                let offset = r.u32()?;
                let min_enhance = r.u8()?;
                let max_enhance = r.u8()?;
                let count = usize::from(r.u8()?);
                let category = r.u16()?;
                ensure!(
                    (1..=MAX_KEYS).contains(&count)
                        && min_enhance <= max_enhance
                        && max_enhance <= 31,
                    "invalid auction search"
                );
                let keys = (0..count).map(|_| r.u32()).collect::<Result<_>>()?;
                Self::Search(Search {
                    offset,
                    min_enhance,
                    max_enhance,
                    category,
                    keys,
                    ..Default::default()
                })
            }
            AUCTION_SEARCH_BY_NO_ITEM_KEY => Self::Search(Search {
                offset: r.u32()?,
                category: r.u16()?,
                rarity: r.u8()?,
                min_enhance: r.u8()?,
                max_enhance: r.u8()?,
                min_level: r.u8()?,
                max_level: r.u8()?,
                keys: vec![],
            }),
            AUCTION_MY_REGISTED_ITEM_INFO => Self::Mine,
            AUCTION_MY_BIDDING_INFO => Self::Bids,
            _ => bail!("unknown auction command"),
        };
        r.padding()?;
        Ok(req)
    }
}

/// 固定列保留末尾零，长角色名按 GBK 字符边界截断。
fn write_name(b: &mut Vec<u8>, name: &str, width: usize) -> Result<()> {
    let end = b.len() + width;
    if !name.is_empty() {
        let encoded = name_bytes(name)?;
        let mut n = encoded.len().min(width - 1);
        while encoding_rs::GBK
            .decode_without_bom_handling_and_without_replacement(&encoded[..n])
            .is_none()
        {
            n -= 1;
        }
        b.extend(&encoded[..n]);
    }
    b.resize(end, 0);
    Ok(())
}

impl Reply {
    /// 41EC71、41ED31、41EDE0 分别按 91、79、87 字节成行读取。
    pub fn body(&self, opcode: u16) -> Result<Vec<u8>> {
        let mut b = vec![1];
        match self {
            Self::Done => ensure!(
                matches!(opcode, AUCTION_REGIST_ITEM..=AUCTION_BIDDING),
                "unexpected auction reply"
            ),
            Self::Average(value) => {
                ensure!(opcode == AUCTION_ASK_AVERAGE_PRICE, "unexpected average");
                b.extend(value.to_le_bytes());
            }
            Self::Rows { total, rows } => {
                let op = reply_opcode(opcode);
                match op {
                    AUCTION_SEARCH_BY_ITEM_KEY => {
                        ensure!(
                            rows.len() <= PAGE_SIZE && *total >= rows.len() as u32,
                            "invalid auction page"
                        );
                        b.extend(total.to_le_bytes());
                        b.extend((rows.len() as u16).to_le_bytes());
                    }
                    AUCTION_MY_REGISTED_ITEM_INFO => b.push(rows.len().try_into()?),
                    AUCTION_MY_BIDDING_INFO => {
                        ensure!(rows.len() <= u8::MAX as usize, "too many auctions");
                        b.extend((rows.len() as u16).to_le_bytes());
                    }
                    _ => bail!("unexpected auction rows"),
                }
                for row in rows {
                    b.extend(row.id.to_le_bytes());
                    b.extend(row.price.to_le_bytes());
                    b.extend(row.buyout.to_le_bytes());
                    if op == AUCTION_SEARCH_BY_ITEM_KEY {
                        b.extend(row.average.to_le_bytes());
                        write_name(&mut b, &row.name, 21)?;
                    } else {
                        write_name(&mut b, &row.name, 13)?;
                    }
                    if op == AUCTION_MY_BIDDING_INFO {
                        b.extend(row.my_bid.to_le_bytes());
                        b.extend([0; 4]);
                    }
                    b.push(row.hours);
                    let i = &row.item;
                    b.push(i.sealed);
                    b.extend(i.id.to_le_bytes());
                    b.push(i.attribute);
                    b.extend(i.additional.to_le_bytes());
                    b.extend(i.durability.to_le_bytes());
                    b.extend(i.enchant.to_le_bytes());
                    b.push(i.enhance_type);
                    b.extend(i.enhance_value.to_le_bytes());
                    ensure!(
                        matches!(i.avatar_sockets.len(), 0 | 30),
                        "invalid auction sockets"
                    );
                    if i.avatar_sockets.is_empty() {
                        b.extend([0; 30]);
                    } else {
                        b.extend(&i.avatar_sockets);
                    }
                }
            }
        }
        Ok(b)
    }

    /// 拍卖物品总带 30 字节槽位，无需根据是否装扮猜测行长。
    pub fn read(opcode: u16, body: &[u8]) -> Result<Result<Self, u8>> {
        if let [0, code] = body {
            return Ok(Err(*code));
        }
        let mut r = Reader::new(body);
        ensure!(r.u8()? == 1, "invalid auction reply");
        let op = reply_opcode(opcode);
        let reply = match op {
            AUCTION_ASK_AVERAGE_PRICE => Self::Average(r.u32()?),
            AUCTION_REGIST_ITEM..=AUCTION_BIDDING => Self::Done,
            AUCTION_SEARCH_BY_ITEM_KEY
            | AUCTION_MY_REGISTED_ITEM_INFO
            | AUCTION_MY_BIDDING_INFO => {
                let search = op == AUCTION_SEARCH_BY_ITEM_KEY;
                let total = if search { Some(r.u32()?) } else { None };
                let count = if op == AUCTION_MY_REGISTED_ITEM_INFO {
                    usize::from(r.u8()?)
                } else {
                    usize::from(r.u16()?)
                };
                let total = total.unwrap_or(count as u32);
                ensure!(
                    count <= if search { PAGE_SIZE } else { 255 } && total >= count as u32,
                    "invalid auction row count"
                );
                let mut rows = Vec::with_capacity(count);
                for _ in 0..count {
                    let id = u64::from_le_bytes(r.take(8)?.try_into()?);
                    let price = r.u32()?;
                    let buyout = r.u32()?;
                    let average = if search { r.u32()? } else { u32::MAX };
                    let raw = r.take(if search { 21 } else { 13 })?;
                    let len = raw.iter().position(|&v| v == 0).unwrap_or(raw.len());
                    let name = encoding_rs::GBK
                        .decode_without_bom_handling_and_without_replacement(&raw[..len])
                        .context("invalid auction name")?
                        .into_owned();
                    let my_bid = if op == AUCTION_MY_BIDDING_INFO {
                        let n = r.u32()?;
                        r.u32()?;
                        n
                    } else {
                        0
                    };
                    let hours = r.u8()?;
                    let item = Item {
                        sealed: r.u8()?,
                        id: r.u32()?,
                        attribute: r.u8()?,
                        additional: r.u32()?,
                        durability: r.u16()?,
                        enchant: r.u32()?,
                        enhance_type: r.u8()?,
                        enhance_value: r.u16()?,
                        avatar_sockets: r.take(30)?.to_vec(),
                        ..Default::default()
                    };
                    rows.push(Row {
                        id,
                        price,
                        buyout,
                        average,
                        name,
                        my_bid,
                        hours,
                        item,
                    });
                }
                Self::Rows { total, rows }
            }
            _ => bail!("unknown auction reply"),
        };
        r.finish()?;
        Ok(Ok(reply))
    }
}

impl Client {
    /// 保留途中到达的库存和邮箱通知，197 检索等待 196 的结果。
    pub fn auction(&mut self, req: &Request) -> Result<Result<Reply, u8>> {
        let (opcode, body) = req.wire()?;
        self.send(opcode, &body)?;
        let reply = self.wait(1, reply_opcode(opcode))?;
        Reply::read(reply.opcode, &reply.body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 961D4E、A3BE90 和 9608D0 的字段顺序、块边界填充及检索编号上限。
    #[test]
    fn auction_commands() -> Result<()> {
        let reg = Request::Register(Registration {
            space: 0,
            slot: 73,
            item: 3171,
            count: 4,
            bid: 100,
            buyout: 900,
        });
        let (code, mut body) = reg.wire()?;
        assert_eq!(code, 193);
        assert_eq!(
            body,
            [0, 73, 99, 12, 0, 0, 4, 0, 0, 0, 100, 0, 0, 0, 132, 3, 0, 0]
        );
        body.resize(32, 0);
        assert_eq!(Request::parse(193, &body)?, reg);
        assert!(Request::parse(193, &body[..31]).is_err());
        body[31] = 1;
        assert!(Request::parse(193, &body).is_err());
        let bid = Request::Bid(0x0102030405060708, 100);
        assert_eq!(
            bid.wire()?,
            (195, vec![100, 0, 0, 0, 8, 7, 6, 5, 4, 3, 2, 1])
        );
        let search = Request::Search(Search {
            keys: (1..=20).collect(),
            ..Default::default()
        });
        let (code, mut body) = search.wire()?;
        assert_eq!((code, body.len()), (196, 89));
        assert_eq!(Request::parse(196, &body)?, search);
        body[6] = 21;
        body.extend(21u32.to_le_bytes());
        assert!(Request::parse(196, &body).is_err());
        assert_eq!(reply_opcode(197), 196);
        Ok(())
    }

    /// 三类行的长度各异。验证名称按完整字符截断、头部计数、尾部徽章和截断包。
    #[test]
    fn auction_rows() -> Result<()> {
        for (op, size, name) in [
            (196, 7 + 91, "甲乙丙丁戊A己"),
            (198, 2 + 79, "甲乙丙丁戊A"),
            (199, 3 + 87, "甲乙丙丁戊A"),
        ] {
            let row = Row {
                id: 12345,
                price: 555,
                buyout: u32::MAX,
                average: if op == 196 { 123 } else { u32::MAX },
                my_bid: if op == 199 { 555 } else { 0 },
                name: "甲乙丙丁戊A己".into(),
                hours: 71,
                item: Item {
                    id: 39000,
                    avatar_sockets: (0..30).collect(),
                    ..Default::default()
                },
            };
            let bytes = Reply::Rows {
                total: 1,
                rows: vec![row.clone()],
            }
            .body(op)?;
            assert_eq!((bytes.len(), bytes[size - 1]), (size, 29));
            let expected = Row {
                name: name.into(),
                ..row
            };
            assert_eq!(
                Reply::read(op, &bytes)?,
                Ok(Reply::Rows {
                    total: 1,
                    rows: vec![expected]
                })
            );
            assert!(Reply::read(op, &bytes[..size - 1]).is_err());
        }
        Ok(())
    }

    /// 961D36 的未填栏不参与比较。竞拍使用单精度常量提升后截断。
    #[test]
    fn auction_prices() {
        for (bid, buyout, valid) in [
            (1, u32::MAX, true),
            (u32::MAX, 1, true),
            (u32::MAX, u32::MAX, false),
            (1, 1, true),
            (2, 1, false),
            (0, 1, false),
            (1, PRICE_LIMIT, false),
        ] {
            let data = Registration {
                item: 3171,
                count: 1,
                bid,
                buyout,
                ..Default::default()
            };
            assert_eq!(data.valid(), valid);
        }
        assert_eq!(next_bid(1), 2);
        assert_eq!(next_bid(100), 104);
    }
}
