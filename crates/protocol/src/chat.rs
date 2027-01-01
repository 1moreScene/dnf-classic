//! Citris 2009 的频道 CHAT 通知。系统消息和普通消息共用通知 12，不与同号命令混用。
use crate::{Reader, put_string};
use anyhow::{Context, Result, ensure};
use std::{
    borrow::Cow,
    time::{Duration, Instant},
};

// 两个可执行程序可单独打包，Cargo 会合并协议库的 feature。执行权限分别由两端控制。
#[cfg(debug_assertions)]
pub mod gm;

mod whisper;
pub use whisper::Whisper;

/// 管理命令在聊天分发前截获，禁用调试的构建同样不能把命令内容广播给玩家。
pub fn is_command(text: &str) -> bool {
    text.starts_with("//")
        || matches!(text, "/gm" | "!gm")
        || text.starts_with("/gm ")
        || text.starts_with("!gm ")
}

pub const CHAT: u16 = 12;
pub const CHAT_COMMAND: u16 = 17;
/// 427594 对跨频道发言读取角色名，不借用当前街道的 ActorId。
pub const SOCIAL_CHAT: u16 = 65;
/// 887E98 和 888008 的 ENUM_CMDPACKET_CREATURE_SEND_MESSAGE。
pub const CREATURE_SEND_MESSAGE: u16 = 124;
/// 438438[126] → 4272F2，与通知 12 共用正文。不得与决斗场的通知 124 混用。
pub const CREATURE_MESSAGE: u16 = 126;
pub const CREATURE_SCRIPT_MESSAGE: u16 = 131;
/// 887B78、887D59 比较宽字符个数。
pub const CREATURE_MESSAGE_LIMIT: usize = 70;

/// A62F7D 的两只计时器属同一聊天对象，切换频道不会清空。每端独立使用本地单调时钟。
#[derive(Clone, Debug, Default)]
pub struct ChatRate {
    attempted: Option<Instant>,
    sent: Option<(Instant, String)>,
}

impl ChatRate {
    // A62FA1、A62FC4 为每次尝试的间隔，A63770 仅在实际发包后设定。
    const INTERVAL: Duration = Duration::from_millis(100);
    const REPEAT: Duration = Duration::from_millis(1000);

    /// 只读检查两次提交的最短间隔，不触发重新计时。
    pub fn ready(&self, now: Instant) -> bool {
        self.attempted
            .is_none_or(|at| now.saturating_duration_since(at) >= Self::INTERVAL)
    }

    /// A62F98 两个分支都重启短计时器。重复检查只比较上一次已发送的正文。
    pub fn permit(&mut self, text: &str, now: Instant) -> bool {
        let ready = self.ready(now);
        self.attempted = Some(now);
        if !ready
            || self.sent.as_ref().is_some_and(|(at, last)| {
                last == text && now.saturating_duration_since(*at) < Self::REPEAT
            })
        {
            return false;
        }
        self.sent = Some((now, text.to_owned()));
        true
    }
}

/// A63906、A63A69 选择的公开发言类型。命令不能产生系统消息。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Channel {
    Party = 2,
    Guild = 6,
    Mentor = 8,
    Nearby = 3,
    // A63AE1 依据决斗场景的发言页选择房间或本队。
    PvpRoom = 5,
    PvpTeam = 11,
}
// B3E4A0 的长度必须小于传入的 256 字节缓冲大小。
const MAX_TEXT_BYTES: usize = 255;
const ENCODINGS: [&encoding_rs::Encoding; 3] =
    [encoding_rs::GBK, encoding_rs::EUC_KR, encoding_rs::UTF_8];

/// 与 ClientText 的多字节候选顺序一致，避免把恰好合法的中文代码页字节当成 UTF-8。
fn decode(bytes: &[u8]) -> Result<Cow<'_, str>> {
    // ClientText.DecodeClientText 优先识别带 BOM 的 UTF-8，避免按中文代码页误读。
    if let Some(body) = bytes.strip_prefix(b"\xef\xbb\xbf") {
        let text = std::str::from_utf8(body)?;
        ensure!(!text.starts_with('\u{feff}'), "duplicate CHAT BOM");
        return Ok(text.into());
    }
    ENCODINGS
        .into_iter()
        .find_map(|encoding| encoding.decode_without_bom_handling_and_without_replacement(bytes))
        .context("invalid CHAT encoding")
}

/// 对应 EncodeClientText 和 sendChat 的回退，按线上字节数检查长度。
fn encode(text: &str, player_chat: bool) -> Result<Cow<'_, [u8]>> {
    let text = text.trim_start_matches('\u{feff}');
    // 每个字符至少占一字节，编码前先限制过长输入的分配。
    ensure!(
        text.chars().nth(MAX_TEXT_BYTES).is_none(),
        "聊天消息编码后不能超过 {MAX_TEXT_BYTES} 字节"
    );
    ensure!(!text.trim().is_empty(), "聊天消息不能为空");
    ensure!(
        !text.chars().any(char::is_control),
        "聊天消息含无效控制字符"
    );
    let bytes = ENCODINGS
        .into_iter()
        .find_map(|encoding| {
            let (bytes, _, failed) = encoding.encode(text);
            (!failed).then_some(bytes)
        })
        .context("聊天消息编码失败")?;
    ensure!(
        bytes.len() <= MAX_TEXT_BYTES,
        "聊天消息编码后不能超过 {MAX_TEXT_BYTES} 字节"
    );
    if decode(&bytes).is_ok_and(|decoded| decoded == text) {
        return Ok(bytes);
    }
    ensure!(player_chat, "聊天消息无法按客户端代码页无损显示");
    // CP949 的表情词可能同时是合法的 CP936 字节。用 ClientText 已支持的 BOM
    // 消除歧义，长度仍包括标记本身，避免频道回送后变成另一组正文。
    ensure!(text.len() + 3 <= MAX_TEXT_BYTES, "聊天消息编码后不能超过 {MAX_TEXT_BYTES} 字节");
    Ok(Cow::Owned([b"\xef\xbb\xbf".as_slice(), text.as_bytes()].concat()))
}

impl Channel {
    /// 887EA6..887F17、888016..888087。频道之后是零 WORD 和主人的 DWORD。
    pub fn creature_message(self, actor: u16, text: &str) -> Result<Vec<u8>> {
        ensure!(text.encode_utf16().count() <= CREATURE_MESSAGE_LIMIT, "long creature message");
        let mut body = vec![self as u8];
        body.extend(0u16.to_le_bytes());
        body.extend(u32::from(actor).to_le_bytes());
        put_string(&mut body, &encode(text, true)?);
        Ok(body)
    }

    /// A632AE、A63437 使用本机 UID 和零值的四字节字段，正文按字节计长。
    pub fn command(self, actor: u16, text: &str) -> Result<Vec<u8>> {
        player_command(self as u8, actor, text)
    }
}

/// A63437..A63473，公开频道使用本人编号，悄悄话使用目标编号，后者另有姓名。
fn player_command(kind: u8, actor: u16, text: &str) -> Result<Vec<u8>> {
    let mut body = vec![kind];
    body.extend_from_slice(&actor.to_le_bytes());
    body.extend_from_slice(&0u32.to_le_bytes());
    put_string(&mut body, &encode(text, true)?);
    Ok(body)
}

/// 普通聊天与私聊共用正文字节校验，调用处分别消费后续字段和填充。
fn read_text<'a>(reader: &mut Reader<'a>) -> Result<(&'a [u8], Cow<'a, str>)> {
    let len = reader.u32()? as usize;
    ensure!((1..=MAX_TEXT_BYTES).contains(&len), "invalid CHAT length");
    let bytes = reader.take(len)?;
    let text = decode(bytes)?;
    ensure!(
        !text.trim().is_empty() && !text.chars().any(char::is_control),
        "invalid CHAT text"
    );
    Ok((bytes, text))
}

/// Handle_CHAT.BuildPrivatePacket 和公会通知共用通知 65 的消息结构。
fn social_body(kind: u8, error: u8, name: &[u8], bytes: &[u8]) -> Vec<u8> {
    let mut body = vec![kind, error];
    put_string(&mut body, name);
    put_string(&mut body, bytes);
    body
}

/// 命令 17 保留原始正文供转发，限频时比较解码后的文字。
pub struct ChatCommand<'a> {
    pub channel: Channel,
    pub text: Cow<'a, str>,
    bytes: &'a [u8],
}

impl<'a> ChatCommand<'a> {
    /// 宠物与玩家共用频道及字节串校验。宠物前缀的两个整数按 887EC6、887EF2 校验。
    pub fn parse_creature(body: &'a [u8], actor: u16) -> Result<Self> {
        let mut reader = Reader::new(body);
        reader.u8()?;
        ensure!(reader.u16()? == 0 && reader.u32()? == u32::from(actor), "invalid creature owner");
        let command = Self::parse(body)?;
        ensure!(command.text.encode_utf16().count() <= CREATURE_MESSAGE_LIMIT, "long creature message");
        Ok(command)
    }

    /// Handle_CHAT 校验完整正文和填充。忽略玩家声明的身份，收件范围由服务端判断。
    pub fn parse(body: &'a [u8]) -> Result<Self> {
        let mut reader = Reader::new(body);
        let channel = match reader.u8()? {
            2 => Channel::Party,
            3 => Channel::Nearby,
            5 => Channel::PvpRoom,
            6 => Channel::Guild,
            8 => Channel::Mentor,
            11 => Channel::PvpTeam,
            _ => anyhow::bail!("unsupported CHAT type"),
        };
        reader.u16()?;
        reader.u32()?;
        let (bytes, text) = read_text(&mut reader)?;
        reader.padding()?;
        Ok(Self {
            channel,
            text,
            bytes,
        })
    }

    /// Handle_CHAT 的公会收件人可以位于其他频道，角色名由服务器补入。
    pub fn guild_body(&self, name: &str) -> Result<Vec<u8>> {
        ensure!(self.channel == Channel::Guild, "not guild chat");
        self.group_body(name)
    }

    /// Handle_CHAT 的类别 6、8 共用通知 65，实际成员由服务器按关系查询。
    pub fn group_body(&self, name: &str) -> Result<Vec<u8>> {
        ensure!(matches!(self.channel, Channel::Guild | Channel::Mentor), "not a group chat");
        Ok(social_body(self.channel as u8, 0, &crate::name_bytes(name)?, self.bytes))
    }

    /// Citris 在各普通聊天频道分发前截获解散命令。
    pub fn disband_guild(&self) -> bool {
        let text = self.text.trim();
        text == "/解散公会" || text.eq_ignore_ascii_case("/guilddisband")
    }

    /// 仅使用登录连接的实际 UID，原始字节不经二次编码。
    pub fn notification(&self, actor: u16) -> Vec<u8> {
        Chat::body(self.channel as u8, actor, self.bytes)
    }
}

#[derive(Clone, Debug)]
pub struct Chat {
    pub kind: u8,
    pub actor_id: u16,
    pub text: String,
}

impl Chat {
    /// 427594..4277A9。跨频道消息自带姓名；按失败回执的原始类型分派。
    fn social(body: &[u8]) -> Result<(u8, String, Self)> {
        let mut r = Reader::new(body);
        let kind = r.u8()?;
        let error = r.u8()?;
        let name = r.gbk_string(30)?;
        ensure!(error != 0 || !name.is_empty(), "empty chat speaker");
        let (_, text) = read_text(&mut r)?;
        r.finish()?;
        Ok((error, name, Self { kind, actor_id: 0, text: text.into_owned() }))
    }

    /// 427594..4277A9。跨频道公会发言不绑定场景对象，不显示街道气泡。
    pub fn guild(body: &[u8]) -> Result<(String, Self)> {
        let (name, chat) = Self::group(body)?;
        ensure!(chat.kind == Channel::Guild as u8, "invalid guild chat");
        Ok((name, chat))
    }

    /// 427594 解析公开的跨频道发言，私聊和失败回执仍由其独立入口消费。
    pub fn group(body: &[u8]) -> Result<(String, Self)> {
        let (error, name, chat) = Self::social(body)?;
        ensure!(matches!(chat.kind, 6 | 8) && error == 0, "invalid group chat");
        Ok((name, chat))
    }

    /// 类型 33 的独立对话窗口走 A02350，不能借用悄悄话记录或回复对象。
    pub fn whisper(body: &[u8]) -> Result<(u8, String, Self)> {
        let (error, name, chat) = Self::social(body)?;
        ensure!(matches!(chat.kind, 1 | 7), "not whisper");
        Ok((error, name, chat))
    }

    /// Citris 的普通发言与系统消息使用相同的通知 12 正文布局。
    fn body(kind: u8, actor: u16, bytes: &[u8]) -> Vec<u8> {
        let mut body = vec![kind];
        body.extend_from_slice(&actor.to_le_bytes());
        put_string(&mut body, bytes);
        body
    }

    /// sendChat(0, text) 经 AdaptLegacyChatNotification 后只保留零类型、零 UID 和长度正文。
    pub fn system_body(text: &str) -> Result<Vec<u8>> {
        Ok(Self::body(0, 0, &encode(text, false)?))
    }

    /// 427114、B3E4A0 按类型、角色 UID、长度及正文读取，旧版正文没有 serverGroup。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(body);
        let kind = reader.u8()?;
        let actor_id = reader.u16()?;
        let length = reader.u32()? as usize;
        ensure!(
            length <= MAX_TEXT_BYTES,
            "CHAT string exceeds native buffer"
        );
        let bytes = reader.take(length)?;
        reader.finish()?;
        ensure!(!bytes.contains(&0), "NUL in CHAT");
        let text = decode(bytes)?.into_owned();
        Ok(Self {
            kind,
            actor_id,
            text,
        })
    }
}

#[cfg(test)]
#[path = "chat_test.rs"]
mod tests;

/// 4331CF 的独立通知，名字随正文发送，跨频道无需查找街道上的对象。
pub const MEGAPHONE: u16 = 130;

#[derive(Clone, Copy, Debug)]
pub struct Megaphone {
    pub kind: u8,
    pub slot: u16,
}

impl Megaphone {
    /// 58BA1C..58BAD4 的两种消耗型喇叭。类型 15 还需要账号 GM 权限。
    pub fn from_item(id: u32, slot: u16) -> Option<Self> {
        Some(Self { kind: match id {36 => 13, 37 => 14, _ => return None}, slot })
    }

    /// 命令 17 的两个前导整数在喊话模式下改为主背包空间和槽号。
    pub fn command(self, text: &str) -> Result<Vec<u8>> {
        ensure!(!is_command(text), "invalid megaphone text");
        let mut body = vec![self.kind];
        body.extend(0u16.to_le_bytes());
        body.extend(u32::from(self.slot).to_le_bytes());
        put_string(&mut body, &encode(text, false)?);
        Ok(body)
    }

    /// sendMegaphone 保留客户端正文原字节，不接受类型 15、截断的槽号或非零填充。
    pub fn parse(body: &[u8]) -> Result<(Self, &[u8])> {
        let mut r = Reader::new(body);
        let kind = r.u8()?;
        ensure!(matches!(kind, 13 | 14) && r.u16()? == 0, "invalid megaphone");
        let slot = r.u32()?.try_into()?;
        let len = r.u32()? as usize;
        ensure!((1..=MAX_TEXT_BYTES).contains(&len), "invalid megaphone length");
        let bytes = r.take(len)?;
        r.padding()?;
        let text = decode(bytes)?;
        ensure!(!text.trim().is_empty() && !text.chars().any(char::is_control) && !is_command(&text),
            "invalid megaphone text");
        Ok((Self {kind, slot}, bytes))
    }

    /// SocialAndMegaphoneHandlers 的 130 正文。角色名和频道均取自连接。
    pub fn notification(self, channel: u8, actor: u16, name: &str, raw: &[u8]) -> Result<Vec<u8>> {
        let mut body = vec![self.kind, channel];
        body.extend(actor.to_le_bytes());
        put_string(&mut body, &crate::name_bytes(name)?);
        put_string(&mut body, raw);
        Ok(body)
    }

    /// 433222..433264 按原顺序读频道、UID、名字和正文。
    pub fn receive(body: &[u8]) -> Result<(u8, String, Chat)> {
        let mut r = Reader::new(body);
        let kind = r.u8()?;
        ensure!(matches!(kind, 13..=15), "invalid megaphone notification");
        let channel = r.u8()?;
        let actor_id = r.u16()?;
        let name = r.gbk_string(30)?;
        let len = r.u32()? as usize;
        ensure!((1..=MAX_TEXT_BYTES).contains(&len), "invalid megaphone length");
        let text = decode(r.take(len)?)?.into_owned();
        r.finish()?;
        Ok((channel, name, Chat { kind, actor_id, text }))
    }
}
