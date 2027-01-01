//! 49E4C7 开店、489548 使用、9A4E2B 收摊。命令编号为 Citris 2009 的实际线序。
use crate::{Client, Reader, put_string};
use anyhow::{Result, ensure};
pub const CREATE_DISJOINT_STORE: u16 = 248;
pub const REQUEST_DISJOINT_ITEM: u16 = 249;
pub const ENTER_DISJOINT_STORE: u16 = 255;
pub const CLOSE_DISJOINT_STORE: u16 = 256;
pub const DISJOINT_STORE_RESULT: u16 = 217;
pub const DISJOINT_STORE_INFO: u16 = 220;
pub const DISJOINT_STORE_CLOSED: u16 = 230;

#[derive(Clone, Debug)]
pub enum Command {
    Create {
        title: String,
        fee: u32,
        position: [u16; 2],
    },
    Enter(u16),
    Use {
        owner: u16,
        space: u8,
        slot: u16,
    },
    Close,
    Manage(u16),
}
#[derive(Clone, Debug)]
pub struct StoreInfo {
    pub owner: u16,
    pub title: String,
    pub town: u8,
    pub area: u8,
    pub position: [u16; 2],
}
impl StoreInfo {
    /// 220 通知只公开标题与位置，实际手续费和耐久在进入时读取。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let info = Self {
            owner: r.u16()?,
            title: r.gbk_text(256)?,
            town: r.u8()?,
            area: r.u8()?,
            position: [r.u16()?, r.u16()?],
        };
        r.finish()?;
        Ok(info)
    }
    /// 保持原始 GBK 长度，不把标题当作定长角色名。
    pub fn body(&self) -> Result<Vec<u8>> {
        let mut b = self.owner.to_le_bytes().to_vec();
        title(&mut b, &self.title)?;
        b.extend([self.town, self.area]);
        for x in self.position {
            b.extend(x.to_le_bytes());
        }
        Ok(b)
    }
}
/// 49E4C7 与商店通知共用标题编码。
fn title(out: &mut Vec<u8>, s: &str) -> Result<()> {
    let (raw, _, bad) = encoding_rs::GBK.encode(s);
    ensure!(
        !bad && raw.len() <= 256 && !s.contains('\0'),
        "invalid title"
    );
    put_string(out, &raw);
    Ok(())
}

impl Client {
    /// 进入响应含机器等级、价格和剩余耐久。使用成功后等待库存同步。
    pub fn disjoint_shop(&mut self, cmd: &Command) -> Result<Result<Option<(u8, u32, u32)>, u8>> {
        let mut b = vec![];
        let op = match cmd {
            Command::Create {
                title: s,
                fee,
                position,
            } => {
                title(&mut b, s)?;
                b.extend(fee.to_le_bytes());
                for x in position {
                    b.extend(x.to_le_bytes());
                }
                CREATE_DISJOINT_STORE
            }
            Command::Enter(actor) => {
                b.extend(actor.to_le_bytes());
                ENTER_DISJOINT_STORE
            }
            Command::Use { owner, space, slot } => {
                b.extend(owner.to_le_bytes());
                b.extend(slot.to_le_bytes());
                b.push(*space);
                REQUEST_DISJOINT_ITEM
            }
            Command::Close => {
                self.send(CLOSE_DISJOINT_STORE, &[])?;
                return Ok(Ok(None));
            }
            Command::Manage(op) => {
                return Ok(match self.manage_expert(*op)? {
                    Some(e) => Err(e),
                    None => Ok(None),
                });
            }
        };
        self.send(op, &b)?;
        let f = self.wait(1, op)?;
        if let [0, error] = f.body.as_slice() {
            return Ok(Err(*error));
        }
        let mut r = Reader::new(&f.body);
        ensure!(r.u8()? == 1, "bad disjoint store reply");
        let result = match cmd {
            Command::Enter(_) => Some((r.u8()?, r.u32()?, r.u32()?)),
            Command::Use { slot, space, .. } => {
                ensure!(
                    r.u16()? == *slot && r.u8()? == *space,
                    "unexpected disjoint target"
                );
                let count = r.u8()?;
                r.take(usize::from(count) * 10)?;
                r.u32()?;
                let left = r.u32()?;
                self.wait(0, crate::inventory::UPDATE_ITEM_LIST)?;
                Some((0, 0, left))
            }
            _ => None,
        };
        r.finish()?;
        Ok(Ok(result))
    }
}
