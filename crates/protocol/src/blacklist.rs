//! ServerSession.FriendsAndBlacklist 与 Handle_REQUEST_BLACKLIST 的账号黑名单。
use crate::{Client, Reader, name_bytes, put_string};
use anyhow::{Result, ensure};

pub const REGISTER_TO_BLACKLIST: u16 = 128;
pub const DELETE_TO_BLACKLIST: u16 = 129;
pub const REQUEST_BLACKLIST: u16 = 130;
pub use crate::friends::REMOVE_FRIEND;
pub const LIMIT: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    List,
    Add(String),
    Remove(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

pub type Reply = std::result::Result<Vec<Entry>, u8>;

/// 名字用线长限定，日期为原版 tm_year、tm_mon、tm_mday 三字节。
pub fn parse(body: &[u8]) -> Result<Reply> {
    if let [0, error] = body {
        return Ok(Err(*error));
    }
    let mut r = Reader::new(body);
    ensure!(r.u8()? == 1, "invalid blacklist status");
    let count = usize::from(r.u8()?);
    ensure!(count <= LIMIT, "invalid blacklist size");
    let mut entries = Vec::<Entry>::with_capacity(count);
    for _ in 0..count {
        let name = r.gbk_string(29)?;
        let year = 1900 + u16::from(r.u8()?);
        let month = r
            .u8()?
            .checked_add(1)
            .filter(|m| *m <= 12)
            .ok_or_else(|| anyhow::anyhow!("invalid blacklist month"))?;
        let day = r.u8()?;
        ensure!(
            (1..=31).contains(&day) && !name.is_empty() && !entries.iter().any(|e| e.name == name),
            "invalid blacklist entry"
        );
        entries.push(Entry {
            name,
            year,
            month,
            day,
        });
    }
    r.finish()?;
    Ok(Ok(entries))
}

impl Client {
    /// 增删应答只包含目标名，随后以 130 的日期和排序为准，不能用本机时钟补行。
    pub fn blacklist(&mut self, request: &Request) -> Result<Reply> {
        if let Request::Add(name) | Request::Remove(name) = request {
            let op = if matches!(request, Request::Add(_)) {
                REGISTER_TO_BLACKLIST
            } else {
                DELETE_TO_BLACKLIST
            };
            let Ok(raw) = name_bytes(name) else {
                return Ok(Err(76));
            };
            let mut body = Vec::new();
            put_string(&mut body, &raw);
            self.send(op, &body)?;
            let f = self.wait_matching(1, op, |f| {
                Ok(op != DELETE_TO_BLACKLIST || crate::friends::matches_target(f, &body))
            })?;
            if let [0, code] = f.body.as_slice() {
                return Ok(Err(*code));
            }
            ensure!(
                f.body.first() == Some(&1) && f.body[1..] == body,
                "invalid blacklist reply"
            );
        }
        self.send(REQUEST_BLACKLIST, &[])?;
        parse(&self.wait(1, REQUEST_BLACKLIST)?.body)
    }
}
