//! 命令 17 的收件人字段及 Handle_CHAT.BuildPrivatePacket。公开频道解析器不接受私聊。
use super::{player_command, read_text, social_body};
use crate::{Reader, name_bytes, put_string};
use anyhow::{Result, ensure};
use std::borrow::Cow;

/// 名字为空才按目标 UID 查当前频道。保留原始姓名供离线回执使用。
#[derive(Debug)]
pub struct Whisper<'a> {
    pub actor: u16,
    pub name: String,
    pub text: Cow<'a, str>,
    kind: u8,
    recipient: &'a [u8],
    bytes: &'a [u8],
}

impl<'a> Whisper<'a> {
    /// A63B23..48、A63478..B9，目标不在本地角色表时仍附上姓名。末尾不写大区号。
    pub fn command(actor: u16, name: &str, text: &str) -> Result<Vec<u8>> {
        let mut body = player_command(1, actor, text)?;
        put_string(&mut body, &name_bytes(name)?);
        Ok(body)
    }

    /// 上行类型 1、7 与独立私聊窗口的 33 共享收件人格式。只接受完整字段和零填充。
    pub fn parse(body: &'a [u8]) -> Result<Self> {
        let mut reader = Reader::new(body);
        let kind = reader.u8()?;
        ensure!(matches!(kind, 1 | 7 | 33), "invalid private chat type");
        let actor = reader.u16()?;
        reader.u32()?;
        let (bytes, text) = read_text(&mut reader)?;
        let len = reader.u32()? as usize;
        ensure!(len <= 30, "invalid private recipient length");
        let recipient = reader.take(len)?;
        reader.padding()?;
        let name = encoding_rs::GBK
            .decode_without_bom_handling_and_without_replacement(recipient)
            .ok_or_else(|| anyhow::anyhow!("invalid private recipient"))?
            .into_owned();
        ensure!(
            !name.chars().any(char::is_control),
            "invalid private recipient"
        );
        Ok(Self {
            actor,
            name,
            text,
            kind: if kind == 7 { 1 } else { kind },
            recipient,
            bytes,
        })
    }

    /// 成功只投给收件人，姓名使用连接选定的角色。失败回给发件人并保留原文。
    pub fn notification(&self, error: u8, name: &str) -> Result<Vec<u8>> {
        let encoded;
        let name = if error != 0 && (name.is_empty() || name == self.name) {
            self.recipient
        } else {
            encoded = name_bytes(name)?;
            &encoded
        };
        Ok(social_body(self.kind, error, name, self.bytes))
    }
}
