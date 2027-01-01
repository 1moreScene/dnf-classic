//! 邮箱命令和 433EBE 读取的双段列表。
use crate::{Client, Reader, inventory::Item, name_bytes, put_string};
use anyhow::{Result, ensure};
use std::collections::BTreeMap;
pub const SEND_MAIL: u16 = 97;
pub const MAILBOX_EXTRACT_ITEM: u16 = 98;
pub const MAILBOX_OPEN: u16 = 99;
/// 通知 99 与命令 99 分属不同方向，4342E7 只读取一个有符号短整数。
pub const MAILBOX_UNLOADED: u16 = 99;
pub const CHANGE_LETTER_STAT: u16 = 144;
pub const MAILBOX_LIST: u16 = 97;
pub const PAGE_SIZE: usize = 20;
pub const RETENTION: u32 = 15 * 86400;

#[derive(Debug, Clone, Default)]
pub struct Draft {
    pub to: String,
    /// 9FF97D 命令尾的公会编号，普通信件为零。
    pub guild_id: u32,
    pub gold: u32,
    pub space: u8,
    pub slot: u16,
    pub item: u32,
    pub count: u32,
    pub text: String,
}
#[derive(Debug, Clone)]
pub enum Request {
    Open,
    Extract(u32),
    Change(u32, u16),
    Send(Draft),
}
#[derive(Default, Clone, Debug)]
pub struct Mail {
    pub id: u32,
    pub sender: String,
    pub text: String,
    pub time: u32,
    pub state: u16,
    pub gold: u32,
    pub item: Item,
    pub seconds: u32,
}
/// 按客户端正文的字节限制编码，禁止替代字符。
pub fn content(s: &str) -> Result<Vec<u8>> {
    let (bytes, _, bad) = encoding_rs::GBK.encode(s);
    ensure!(
        !bad && bytes.len() <= 512 && !bytes.contains(&0),
        "invalid letter"
    );
    Ok(bytes.into_owned())
}
impl Draft {
    /// 9FB0B7、9FC294..9FC2EC 在基础邮费上加物品差额和封顶的金币手续费。
    pub fn fee(&self, guild_mail: u32) -> u32 {
        if self.guild_id != 0 {
            // 9FC3B2、9FCFB4 公会邮费单独从 etc/guild.etc 取值。
            guild_mail
        } else {
            100 + u32::from(self.item != 0) * 900 + (self.gold / 20).min(10000)
        }
    }
    /// 同步校验空附件和空白邮件，避免空槽携带数量。
    pub fn valid(&self) -> bool {
        name_bytes(&self.to).is_ok()
            && content(&self.text).is_ok()
            && (self.guild_id == 0 || (self.item == 0 && self.gold == 0))
            && self.gold <= i32::MAX as u32
            && if self.item == 0 {
                (self.space, self.slot, self.count) == (0, 0, 0)
                    && (self.gold > 0 || !self.text.is_empty())
            } else {
                matches!(self.space, 0 | 1 | 7) && self.count > 0 && self.count <= i32::MAX as u32
            }
    }
}
impl Request {
    /// 仅接受单附件版本的字段和命令尾部对齐。
    pub fn parse(op: u16, body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let req = match op {
            MAILBOX_OPEN => Self::Open,
            MAILBOX_EXTRACT_ITEM => Self::Extract(r.u32()?),
            CHANGE_LETTER_STAT => {
                let id = r.u32()?;
                let action = r.u16()?;
                ensure!(matches!(action, 0 | 2 | 3), "invalid letter state");
                Self::Change(id, action)
            }
            SEND_MAIL => {
                let d = Draft {
                    to: r.gbk_string(29)?,
                    gold: r.u32()?,
                    space: r.u8()?,
                    slot: r.u16()?,
                    item: r.u32()?,
                    count: r.u32()?,
                    text: r.gbk_text(512)?,
                    guild_id: r.u32()?,
                };
                ensure!(
                    (d.guild_id == 0 || d.to == "g") && d.valid(),
                    "invalid mail"
                );
                Self::Send(d)
            }
            _ => anyhow::bail!("unknown mail command"),
        };
        r.padding()?;
        Ok(req)
    }
    /// 打开邮箱时正文为空，信件操作都以邮件编号开头。
    fn wire(&self) -> Result<(u16, Vec<u8>)> {
        let mut b = vec![];
        let op = match self {
            Self::Open => MAILBOX_OPEN,
            Self::Extract(id) => {
                b.extend(id.to_le_bytes());
                MAILBOX_EXTRACT_ITEM
            }
            Self::Change(id, action) => {
                b.extend(id.to_le_bytes());
                b.extend(action.to_le_bytes());
                CHANGE_LETTER_STAT
            }
            Self::Send(d) => {
                ensure!(d.valid(), "invalid mail");
                // 9FF8E3 用 D2FA3C 的 g 代替本地化组合框文字，最后才写公会编号。
                if d.guild_id != 0 {
                    put_string(&mut b, b"g");
                } else {
                    put_string(&mut b, &name_bytes(&d.to)?);
                }
                b.extend(d.gold.to_le_bytes());
                b.push(d.space);
                b.extend(d.slot.to_le_bytes());
                b.extend(d.item.to_le_bytes());
                b.extend(d.count.to_le_bytes());
                put_string(&mut b, &content(&d.text)?);
                b.extend(d.guild_id.to_le_bytes());
                SEND_MAIL
            }
        };
        Ok((op, b))
    }
}
impl Mail {
    /// 信件已领取附件后仍可以阅读。
    pub fn attached(&self) -> bool {
        self.gold != 0 || self.item.id != 0
    }
    /// 附件和信件共用编号，只有时装多出镶嵌字段。
    pub fn page(rows: &[Self], remaining: u16) -> Result<Vec<u8>> {
        ensure!(rows.len() <= PAGE_SIZE, "oversize mailbox");
        let mut b = vec![0, 1];
        for m in rows.iter().filter(|m| m.attached()) {
            b[0] += 1;
            b.extend(m.id.to_le_bytes());
            put_string(&mut b, &name_bytes(&m.sender)?);
            let i = &m.item;
            b.extend(m.gold.to_le_bytes());
            b.extend(i.id.to_le_bytes());
            b.push(i.sealed);
            b.extend(i.additional.to_le_bytes());
            b.extend(i.durability.to_le_bytes());
            b.push(i.attribute);
            b.extend(i.enchant.to_le_bytes());
            b.push(i.enhance_type);
            b.extend(i.enhance_value.to_le_bytes());
            if !i.avatar_sockets.is_empty() {
                ensure!(i.avatar_sockets.len() == 30, "invalid sockets");
                put_string(&mut b, &i.avatar_sockets);
            }
            b.extend(m.seconds.to_le_bytes());
            b.extend(m.id.to_le_bytes());
        }
        b.extend(remaining.to_le_bytes());
        b.extend((rows.iter().filter(|m| !m.text.is_empty()).count() as u16).to_le_bytes());
        for m in rows.iter().filter(|m| !m.text.is_empty()) {
            b.extend(m.id.to_le_bytes());
            b.extend([0; 4]);
            put_string(&mut b, &name_bytes(&m.sender)?);
            put_string(&mut b, &content(&m.text)?);
            b.extend(m.time.to_le_bytes());
            b.extend(m.state.to_le_bytes());
        }
        Ok(b)
    }
    /// 按编号合并同一封信的附件和正文，保留只有附件的系统邮件。
    pub fn read(
        body: &[u8],
        mut avatar: impl FnMut(u32) -> Result<bool>,
    ) -> Result<(bool, u16, BTreeMap<u32, Self>)> {
        let mut r = Reader::new(body);
        let mut rows = BTreeMap::new();
        let n = r.u8()?;
        let append = r.u8()? != 0;
        for _ in 0..n {
            let id = r.u32()?;
            let sender = r.gbk_string(30)?;
            let gold = r.u32()?;
            let mut item = Item {
                id: r.u32()?,
                sealed: r.u8()?,
                additional: r.u32()?,
                durability: r.u16()?,
                attribute: r.u8()?,
                enchant: r.u32()?,
                enhance_type: r.u8()?,
                enhance_value: r.u16()?,
                ..Default::default()
            };
            if item.id != 0 && avatar(item.id)? {
                ensure!(r.u32()? == 30, "invalid sockets");
                item.avatar_sockets = r.take(30)?.to_vec();
            }
            let seconds = r.u32()?;
            let reference = r.u32()?;
            ensure!(reference == 0 || reference == id, "unexpected mail group");
            rows.insert(
                id,
                Self {
                    id,
                    sender,
                    gold,
                    item,
                    seconds,
                    state: 1,
                    ..Default::default()
                },
            );
        }
        let remaining = r.u16()?;
        for _ in 0..r.u16()? {
            let id = r.u32()?;
            ensure!(r.u32()? == 0, "invalid letter");
            let m = rows.entry(id).or_default();
            m.id = id;
            m.sender = r.gbk_string(30)?;
            m.text = r.gbk_text(512)?;
            m.time = r.u32()?;
            m.state = r.u16()?;
        }
        r.finish()?;
        Ok((append, remaining, rows))
    }
}
impl Client {
    /// 先到的附件页和库存增量由频道通知队列消费，确认包核对原编号。
    pub fn mail(&mut self, req: &Request) -> Result<Result<u16, u8>> {
        let (op, b) = req.wire()?;
        self.send(op, &b)?;
        let frame = self.wait(1, op)?;
        if let [0, e] = frame.body.as_slice() {
            return Ok(Err(*e));
        }
        let mut r = Reader::new(&frame.body);
        ensure!(r.u8()? == 1, "mail reply");
        let left = match req {
            Request::Open => r.u16()?,
            Request::Send(_) => 0,
            _ => {
                ensure!(r.take(b.len())? == b, "mail mismatch");
                0
            }
        };
        r.finish()?;
        Ok(Ok(left))
    }
}

/// 对照 9FF8CC..9FF985 的实际写包，单字母 g 仅在公会编号非零时才表示群发。
#[test]
fn guild_mail_packet() -> Result<()> {
    let mut draft = Draft {
        to: "全体公会成员".into(),
        guild_id: 0x11223344,
        text: "集合".into(),
        ..Default::default()
    };
    let mut expected = vec![1, 0, 0, 0, b'g'];
    expected.extend([0; 15]);
    expected.extend([4, 0, 0, 0, 0xbc, 0xaf, 0xba, 0xcf, 0x44, 0x33, 0x22, 0x11]);
    let (op, packet) = Request::Send(draft.clone()).wire()?;
    assert_eq!((op, &packet), (97, &expected));
    let Request::Send(sent) = Request::parse(op, &packet)? else {
        unreachable!()
    };
    assert_eq!((sent.guild_id, sent.fee(50000)), (draft.guild_id, 50000));
    for field in [4, 5, 9, 10, 12, 16] {
        let mut bad = packet.clone();
        bad[field] ^= 1;
        assert!(Request::parse(op, &bad).is_err());
    }
    draft.gold = 1;
    assert!(Request::Send(draft.clone()).wire().is_err());
    draft.to = "g".into();
    draft.guild_id = 0;
    let (_, personal) = Request::Send(draft).wire()?;
    let Request::Send(sent) = Request::parse(op, &personal)? else {
        unreachable!()
    };
    assert_eq!((sent.guild_id, sent.gold, sent.fee(50000)), (0, 1, 100));
    Ok(())
}
