//! 8BA561..8BA9FF 按相同的零起始下标组织聊天触发词组与动画资料。
use crate::{Archive, reader::Reader, script::TokenKind};
use anyhow::{Result, ensure};

/// 标签保留原文和次序。动画列不改写大小写，声音列为空时仍占一项。
#[derive(Debug, Clone)]
pub struct Emoticon {
    pub tags: Vec<String>,
    pub animation: String,
    pub parameter: i32,
    pub sound: String,
}

#[derive(Debug, Clone)]
pub struct EmoticonTypeTags {
    pub entries: Vec<Emoticon>,
}

impl EmoticonTypeTags {
    /// 与 EQU 的聊天表情编号共用同一份注册表。
    pub fn load(archive: &Archive) -> Result<Self> {
        Self::parse(&archive.read("etc/emoticontypetags.etc")?)
    }

    /// 每个 $END 都结束一组，连续结束符也占用下标。第二段必须逐组给出完整的三列。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        ensure!(r.exact_tag()? == "[EMOTICON TAG]", "missing [EMOTICON TAG]");
        let mut groups = Vec::new();
        let mut tags = Vec::new();
        while r.peek().is_some_and(|v| v.kind == TokenKind::Quoted) {
            let value = r.string()?;
            if value == "$END" {
                groups.push(std::mem::take(&mut tags));
            } else {
                tags.push(value);
            }
        }
        ensure!(tags.is_empty(), "missing emoticon $END");
        ensure!(
            r.exact_tag()? == "[/EMOTICON TAG]",
            "missing [/EMOTICON TAG]"
        );
        ensure!(
            r.exact_tag()? == "[emoticon animation info]",
            "missing [emoticon animation info]"
        );
        let mut entries = Vec::with_capacity(groups.len());
        for tags in groups {
            entries.push(Emoticon {
                tags,
                animation: r.string()?,
                parameter: r.integer()?,
                sound: r.string()?,
            });
        }
        ensure!(
            r.exact_tag()? == "[/emoticon animation info]" && !r.more(),
            "unexpected emoticon data"
        );
        Ok(Self { entries })
    }
}

#[cfg(test)]
#[path = "emoticon_test.rs"]
mod tests;
