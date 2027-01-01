//! Citris60 好友命令 63、64 和通知 54、55、56。黑名单增删会推送同号的成功应答。
use crate::{Client, Frame, Reader, blacklist::DELETE_TO_BLACKLIST, name_bytes, put_string};
use anyhow::{Context, Result, ensure};

pub const ADD_FRIEND: u16 = 63;
pub const REMOVE_FRIEND: u16 = 64;
pub const FRIEND_LIST: u16 = 56;
pub const LIMIT: usize = 32;
pub const OFFLINE: u8 = u8::MAX;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Add(String),
    Remove(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub character_id: u32,
    pub name: String,
    pub level: u16,
    pub job: u8,
    pub grow: u8,
    pub channel: u8,
    pub online: bool,
    pub blocks_owner: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Added(Entry),
    Removed(String),
}

pub type Reply = std::result::Result<Change, u8>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    List(Vec<Entry>),
    Status {
        name: String,
        channel: u8,
        online: bool,
        blocks_owner: bool,
    },
    Removed(String),
    Unblocked(String),
}

/// 命令、应答、状态通知的变长名字均使用客户端代码页，不猜测恰巧可作 UTF-8 的 GBK 字节。
fn read_name(r: &mut Reader<'_>) -> Result<String> {
    let name = r.gbk_string(29)?;
    ensure!(!name.is_empty(), "empty social name");
    Ok(name)
}

/// Handle_FRIEND_CHANGE 和 Handle_BLACKLIST_CHANGE 共用长度、名字和零填充检查。
pub fn request_name(body: &[u8]) -> Result<String> {
    let mut r = Reader::new(body);
    let name = read_name(&mut r)?;
    r.padding()?;
    Ok(name)
}

/// 同账号可能并发收到另一角色引发的删除通知。等候应答时按目标名区分，失败包没有名字。
pub(crate) fn matches_target(frame: &Frame, raw: &[u8]) -> bool {
    frame.body.first() == Some(&0) || frame.body.strip_prefix(&[1]) == Some(raw)
}

/// 仅未匹配的删除成功应答可作为异步推送，公会上下线的通知 64 另有用途。
pub(crate) fn is_notice(frame: &Frame) -> bool {
    frame.kind == 1
        && matches!(frame.opcode, REMOVE_FRIEND | DELETE_TO_BLACKLIST)
        && frame.body.first() == Some(&1)
}

/// 好友列表的两个标志和状态通知末端的黑名单标志均由原服务端写入 0 或 1。
fn flag(r: &mut Reader<'_>) -> Result<bool> {
    let b = r.u8()?;
    ensure!(b <= 1, "invalid friend flag");
    Ok(b == 1)
}

/// 4306BA 每行逐次读入 0x2A 字节，名字为固定三十字节，等级占两字节。
fn parse_list(r: &mut Reader<'_>) -> Result<Vec<Entry>> {
    let count = usize::from(r.u8()?);
    ensure!(count <= LIMIT, "invalid friend count");
    let mut entries = Vec::<Entry>::with_capacity(count);
    for _ in 0..count {
        let channel = r.u8()?;
        let blocks_owner = flag(r)?;
        let online = flag(r)?;
        let field = r.take(30)?;
        let end = field
            .iter()
            .position(|b| *b == 0)
            .context("unterminated friend name")?;
        ensure!(
            end > 0 && field[end..].iter().all(|b| *b == 0),
            "invalid friend name"
        );
        let name = encoding_rs::GBK
            .decode_without_bom_handling_and_without_replacement(&field[..end])
            .context("invalid friend name")?
            .into_owned();
        let entry = Entry {
            name,
            level: r.u16()?,
            job: r.u8()?,
            grow: r.u8()?,
            character_id: r.u32()?,
            channel,
            online,
            blocks_owner,
        };
        ensure!(
            r.u8()? == channel
                && online == (channel != OFFLINE)
                && entry.character_id != 0
                && !entry.name.chars().any(char::is_control)
                && !entries
                    .iter()
                    .any(|e| e.character_id == entry.character_id || e.name == entry.name),
            "invalid friend entry"
        );
        entries.push(entry);
    }
    Ok(entries)
}

/// 43081F、4308A5 使用频道、变长名字和对方是否拉黑本人。忽略无关类型，拒绝截断或多余正文。
pub fn parse_notice(frame: &Frame) -> Result<Option<Notice>> {
    let mut r = Reader::new(&frame.body);
    let notice = match (frame.kind, frame.opcode) {
        (0, FRIEND_LIST) => Notice::List(parse_list(&mut r)?),
        (0, 54 | 55) => {
            let channel = r.u8()?;
            let online = frame.opcode == 54;
            ensure!(online == (channel != OFFLINE), "invalid friend presence");
            Notice::Status {
                name: read_name(&mut r)?,
                channel,
                online,
                blocks_owner: flag(&mut r)?,
            }
        }
        _ if is_notice(frame) => {
            r.u8()?;
            let name = read_name(&mut r)?;
            if frame.opcode == REMOVE_FRIEND {
                Notice::Removed(name)
            } else {
                Notice::Unblocked(name)
            }
        }
        _ => return Ok(None),
    };
    r.finish()?;
    Ok(Some(notice))
}

/// syncFriends 首次入城下发固定行，空列表也要重置上一角色的好友资料。
pub fn list_frame(entries: &[Entry]) -> Result<Frame> {
    ensure!(entries.len() <= LIMIT, "invalid friend count");
    let mut body = vec![entries.len() as u8];
    for entry in entries {
        let name = name_bytes(&entry.name)?;
        body.extend([
            entry.channel,
            entry.blocks_owner.into(),
            entry.online.into(),
        ]);
        body.extend_from_slice(&name);
        body.resize(body.len() + 30 - name.len(), 0);
        body.extend(entry.level.to_le_bytes());
        body.extend([entry.job, entry.grow]);
        body.extend(entry.character_id.to_le_bytes());
        body.push(entry.channel);
    }
    Ok(Frame {
        kind: 0,
        opcode: FRIEND_LIST,
        body,
    })
}

impl Entry {
    /// 41891F 的新增应答只有单字节等级，黑名单状态由随后到达的 54 或 55 补全。
    pub fn add_body(&self) -> Result<Vec<u8>> {
        let mut body = vec![1];
        put_string(&mut body, &name_bytes(&self.name)?);
        body.extend([self.level.try_into()?, self.job, self.grow]);
        body.extend(self.character_id.to_le_bytes());
        body.extend([self.channel, self.channel]);
        Ok(body)
    }

    /// syncFriends 的后续更新逐名发送，不用同街道 ActorId 代替跨频道角色名。
    pub fn status_frame(&self) -> Result<Frame> {
        let mut body = vec![self.channel];
        put_string(&mut body, &name_bytes(&self.name)?);
        body.push(self.blocks_owner.into());
        Ok(Frame {
            kind: 0,
            opcode: if self.online { 54 } else { 55 },
            body,
        })
    }
}

/// 41891F 和 418B80 校验本人所请求的名字、后缀字段和失败码。
fn parse_reply(body: &[u8], request: &Request) -> Result<Reply> {
    if let [0, code] = body {
        return Ok(Err(*code));
    }
    let mut r = Reader::new(body);
    ensure!(r.u8()? == 1, "invalid friend reply");
    let name = read_name(&mut r)?;
    let change = match request {
        Request::Add(expected) => {
            ensure!(expected == &name, "friend name mismatch");
            let level = u16::from(r.u8()?);
            let job = r.u8()?;
            let grow = r.u8()?;
            let character_id = r.u32()?;
            let channel = r.u8()?;
            ensure!(
                character_id != 0 && r.u8()? == channel,
                "invalid friend reply"
            );
            Change::Added(Entry {
                character_id,
                name,
                level,
                job,
                grow,
                channel,
                online: channel != OFFLINE,
                blocks_owner: false,
            })
        }
        Request::Remove(expected) => {
            ensure!(expected == &name, "friend name mismatch");
            Change::Removed(name)
        }
    };
    r.finish()?;
    Ok(Ok(change))
}

impl Client {
    /// 好友为单向登记。新增和删除均等待本次应答，其间的黑名单联动由异步队列按序保留。
    pub fn friends(&mut self, request: &Request) -> Result<Reply> {
        let (op, name) = match request {
            Request::Add(name) => (ADD_FRIEND, name),
            Request::Remove(name) => (REMOVE_FRIEND, name),
        };
        let Ok(raw) = name_bytes(name) else {
            return Ok(Err(1));
        };
        let mut body = Vec::new();
        put_string(&mut body, &raw);
        self.send(op, &body)?;
        let reply = self.wait_matching(1, op, |f| {
            Ok(op != REMOVE_FRIEND || matches_target(f, &body))
        })?;
        parse_reply(&reply.body, request)
    }
}

#[cfg(test)]
#[path = "friends_test.rs"]
mod tests;
