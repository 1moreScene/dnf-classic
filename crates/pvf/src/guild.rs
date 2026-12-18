//! 8CF191 起的 etc/guild.etc 参数表，保留公会建筑和仓库的列。
use crate::{Archive, reader::Reader, script::TokenKind};
use anyhow::{Result, ensure};

#[derive(Debug, Default)]
pub struct GuildRules {
    pub create: u32,
    pub levels: Vec<[u32; 3]>,
    pub point_ratio: u32,
    pub exp_prob: u32,
    pub weights: Vec<[u32; 3]>,
    pub mail: u32,
    pub agit_level: u32,
    pub book_level: u32,
    pub books: Vec<[u32; 2]>,
    pub agit: Vec<[u32; 4]>,
    pub storage: Vec<[u32; 5]>,
}

/// 每个段读到下一个标签为止，行内若提前遇到标签则拒绝残行。
fn rows<const N: usize>(r: &mut Reader) -> Result<Vec<[u32; N]>> {
    let mut rows = Vec::new();
    while r.peek().is_some_and(|t| t.kind != TokenKind::Tag) {
        let mut row = [0; N];
        for n in &mut row {
            *n = r.integer()?.try_into()?;
        }
        rows.push(row);
    }
    Ok(rows)
}

impl GuildRules {
    /// 9A42E7 使用的势力战券编号，需求数量取 [agit upgrade info]。
    pub const POWER_TICKET: u32 = 0xcbd;

    /// 只接受完整公会参数段，级别从一开始，频道内等级从零开始。
    pub fn load(a: &Archive) -> Result<Self> {
        let mut r = Reader::new(&a.read("etc/guild.etc")?)?;
        let mut g = Self::default();
        let mut seen = std::collections::BTreeSet::new();
        loop {
            let key = r.tag()?;
            ensure!(seen.insert(key.clone()), "duplicate guild field {key}");
            match key.as_str() {
                "[guild create cost]" => g.create = r.integer()?.try_into()?,
                "[guild levelup cost]" => g.levels = rows(&mut r)?,
                "[guild point acquirement ratio]" => g.point_ratio = r.integer()?.try_into()?,
                "[guild exp prob]" => g.exp_prob = r.integer()?.try_into()?,
                "[guild exp weight]" => g.weights = rows(&mut r)?,
                "[guild mail]" => g.mail = r.integer()?.try_into()?,
                "[guild level demand for agit]" => g.agit_level = r.integer()?.try_into()?,
                "[guild level demand for buying guild exp book]" => {
                    g.book_level = r.integer()?.try_into()?
                }
                "[guild exp book]" => g.books = rows(&mut r)?,
                "[agit upgrade info]" => g.agit = rows(&mut r)?,
                "[guild storage upgrade info]" => g.storage = rows(&mut r)?,
                "[guild parameter end]" => break,
                _ => anyhow::bail!("unknown guild tag {key}"),
            }
        }
        ensure!(
            !r.more()
                && !g.levels.is_empty()
                && g.levels
                    .iter()
                    .enumerate()
                    .all(|(i, v)| v[0] == i as u32 + 1)
                && seen.contains("[guild create cost]")
                && !g.weights.is_empty(),
            "invalid guild parameters"
        );
        Ok(g)
    }
}
