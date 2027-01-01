//! 4B61B0 所查的称号气球登记表。独立于 EQU 的头顶称号动画。
use crate::{Archive, reader::Reader, script::TokenKind};
use anyhow::{Result, ensure};

#[derive(Debug, Clone)]
pub struct TitleBalloon {
    /// 共用动画的两个装备编号，第二项可以是 -1。
    pub equipment: [i32; 2],
    /// 依次为停留、移动时的原始动画文件名，允许两列相同。
    pub animations: [String; 2],
    pub offset: [i32; 2],
}

#[derive(Debug, Clone)]
pub struct TitleBalloonInfo {
    pub entries: Vec<TitleBalloon>,
}

impl TitleBalloonInfo {
    /// 从角色所在的 PVF 载入原表，避免在装备定义中按编号补列。
    pub fn load(archive: &Archive) -> Result<Self> {
        Self::parse(&archive.read("etc/titleballooninfo.etc")?)
    }

    /// 按两个编号、两列 ANI 文件名、两项有符号偏移读取，不丢弃共用同一动画的行。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        ensure!(
            r.exact_tag()? == "[title balloon info]",
            "missing [title balloon info]"
        );
        let mut entries = Vec::new();
        while r.peek().is_some_and(|v| v.kind == TokenKind::Atom) {
            entries.push(TitleBalloon {
                equipment: r.integers()?,
                animations: [r.string()?, r.string()?],
                offset: r.integers()?,
            });
        }
        ensure!(
            r.exact_tag()? == "[/title balloon info]" && !r.more(),
            "unexpected title balloon data"
        );
        Ok(Self { entries })
    }
}

#[cfg(test)]
#[path = "title_balloon_test.rs"]
mod tests;
