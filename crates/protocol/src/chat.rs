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

/// 管理命令在聊天分发前截获，禁用调试的构建同样不能把命令内容广播给玩家。
pub fn is_command(text: &str) -> bool {
    text.starts_with("//")
        || matches!(text, "/gm" | "!gm")
        || text.starts_with("/gm ")
        || text.starts_with("!gm ")
}

pub const CHAT: u16 = 12;
pub const CHAT_COMMAND: u16 = 17;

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
fn encode(text: &str) -> Result<Cow<'_, [u8]>> {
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
    // 线帧没有代码页标志，拒绝接收端会按另一代码页解成不同文字的消息。
    ensure!(
        decode(&bytes)? == text,
        "聊天消息无法按客户端代码页无损显示"
    );
    Ok(bytes)
}

impl Channel {
    /// A632AE、A63437 使用本机 UID 和零值的四字节字段，正文按字节计长。
    pub fn command(self, actor: u16, text: &str) -> Result<Vec<u8>> {
        let bytes = encode(text)?;
        let mut body = vec![self as u8];
        body.extend_from_slice(&actor.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        put_string(&mut body, &bytes);
        Ok(body)
    }
}

/// 命令 17 保留原始正文供转发，限频时比较解码后的文字。
pub struct ChatCommand<'a> {
    pub channel: Channel,
    pub text: Cow<'a, str>,
    bytes: &'a [u8],
}

impl<'a> ChatCommand<'a> {
    /// Handle_CHAT 校验完整正文和填充。忽略玩家声明的身份，收件范围由服务端判断。
    pub fn parse(body: &'a [u8]) -> Result<Self> {
        let mut reader = Reader::new(body);
        let channel = match reader.u8()? {
            2 => Channel::Party,
            3 => Channel::Nearby,
            5 => Channel::PvpRoom,
            11 => Channel::PvpTeam,
            _ => anyhow::bail!("unsupported CHAT type"),
        };
        reader.u16()?;
        reader.u32()?;
        let len = reader.u32()? as usize;
        ensure!((1..=MAX_TEXT_BYTES).contains(&len), "invalid CHAT length");
        let bytes = reader.take(len)?;
        reader.padding()?;
        let text = decode(bytes)?;
        ensure!(
            !text.trim().is_empty() && !text.chars().any(char::is_control),
            "invalid CHAT text"
        );
        Ok(Self {
            channel,
            text,
            bytes,
        })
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
    /// Citris 的普通发言与系统消息使用相同的通知 12 正文布局。
    fn body(kind: u8, actor: u16, bytes: &[u8]) -> Vec<u8> {
        let mut body = vec![kind];
        body.extend_from_slice(&actor.to_le_bytes());
        put_string(&mut body, bytes);
        body
    }

    /// sendChat(0, text) 经 AdaptLegacyChatNotification 后只保留零类型、零 UID 和长度正文。
    pub fn system_body(text: &str) -> Result<Vec<u8>> {
        Ok(Self::body(0, 0, &encode(text)?))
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
mod tests {
    use super::*;

    /// 与 test_chat_exe 的原指令样本逐项核对，避免依赖真实网络耗时或线程调度。
    #[test]
    fn chat_rate_boundaries() {
        let start = Instant::now();
        for samples in [
            [
                (0, "甲", true),
                (99, "乙", false),
                (100, "乙", false),
                (200, "乙", true),
                (300, "甲", true),
            ],
            [
                (0, "Ab", true),
                (100, "Ab", false),
                (900, "Ab", false),
                (1000, "Ab", true),
                (1100, "ab", true),
            ],
        ] {
            let mut rate = ChatRate::default();
            for (ms, text, allowed) in samples {
                assert_eq!(
                    rate.permit(text, start + Duration::from_millis(ms)),
                    allowed,
                    "{ms}ms {text}"
                );
            }
        }
        let mut rate = ChatRate::default();
        assert!(rate.permit("123", start));
        assert!(!rate.permit("123", start + Duration::from_millis(999)));
    }
}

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
        put_string(&mut body, &encode(text)?);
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
        let name = r.string(30)?;
        let len = r.u32()? as usize;
        ensure!((1..=MAX_TEXT_BYTES).contains(&len), "invalid megaphone length");
        let text = decode(r.take(len)?)?.into_owned();
        r.finish()?;
        Ok((channel, name, Chat { kind, actor_id, text }))
    }
}
