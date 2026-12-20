//! CNEntranceChannel 读取的频道表、地下城分类、推荐等级和独立脚本缓存。
use crate::{Archive, passive_object::declarations};
use aes::{
    Aes128,
    cipher::{BlockDecrypt, BlockEncrypt, KeyInit},
};
use anyhow::{Context, Result, bail, ensure};
use std::collections::{BTreeMap, BTreeSet};

pub const INFO: &str = "etc/channel_info.etc";
pub const RECOMMEND: &str = "etc/channelrecommendlevel.etc";

/// 919FA7..91A009 [light server no] 的每个整数都是大区号。919440 查询该集合。
pub fn light_servers(pvf: &Archive) -> Result<BTreeSet<i32>> {
    crate::passive_object::section(pvf, "etc/serverparameter.etc", "light server no")?
        .iter()
        .map(|value| crate::script::integer_value(value))
        .collect()
}

#[derive(Debug, Clone)]
pub struct Dungeon {
    pub name: String,
    pub indices: BTreeSet<u16>,
}
#[derive(Debug, Clone)]
pub struct Channel {
    pub number: u8,
    pub name: String,
    pub kind: u8,
    pub tag: String,
    pub bonus: u32,
    pub grid_percent: [f32; 10],
}
#[derive(Debug, Clone)]
pub struct Recommendation {
    pub levels: std::ops::RangeInclusive<u8>,
    pub indices: BTreeSet<u16>,
}
#[derive(Debug, Clone, Default)]
pub struct Script {
    pub dungeons: BTreeMap<String, Dungeon>,
    pub servers: BTreeMap<u8, BTreeMap<u8, Channel>>,
    pub recommendations: BTreeMap<String, Recommendation>,
}

/// 频道服务与客户端使用同一 GBK 词条格式。
pub fn strings(raw: &[u8]) -> Result<BTreeMap<String, String>> {
    let text = encoding_rs::GBK
        .decode_without_bom_handling_and_without_replacement(raw)
        .context("invalid GBK strings")?;
    Ok(text
        .lines()
        .filter(|line| !line.starts_with("//"))
        .filter_map(|line| line.split_once('>'))
        .map(|(k, v)| (k.into(), v.replace("\\n", "\n")))
        .collect())
}

/// 独立脚本可以直接携带名字，Script.pvf 的名称则来自 string.lst 的 etc 表。
pub fn resolve<'a>(name: &'a str, table: &'a BTreeMap<String, String>) -> Result<&'a str> {
    if !name.starts_with('<') {
        return Ok(name);
    }
    let key = name
        .strip_prefix("<4::")
        .and_then(|s| s.strip_suffix('>'))
        .context("invalid channel string reference")?;
    table
        .get(key)
        .map(String::as_str)
        .context("unknown channel string")
}

/// 每条区段必须有对应的结束标签，不能把下一条声明的数据当作当前行。
fn sections(raw: &[u8]) -> Result<Vec<crate::passive_object::Declaration>> {
    let mut rows = declarations(raw)?.into_iter();
    let mut out = Vec::new();
    while let Some(start) = rows.next() {
        let end = rows.next().context("missing channel closing tag")?;
        ensure!(
            end.tag == start.tag.replacen('[', "[/", 1) && end.values.is_empty(),
            "invalid channel block at line {}",
            start.line
        );
        out.push(start);
    }
    Ok(out)
}

/// 8BAF60 将 [first] 的名字读完后丢弃，其余大区段分别保存，供邮件发件人匹配。
pub fn gm_senders(archive: &Archive, group: &str) -> Result<BTreeSet<String>> {
    let tag = format!("[{group}]");
    let mut senders = BTreeSet::new();
    for section in sections(&archive.read("etc/gmlist.etc")?)? {
        if section.tag != "[first]" && section.tag == tag {
            senders.extend(section.values);
        }
    }
    Ok(senders)
}

/// 地下城编号按两个表各自记录的集合保存，推荐表不能替代经验加成表。
fn indices(values: &[String]) -> Result<BTreeSet<u16>> {
    values.iter().map(|s| Ok(s.parse()?)).collect()
}

impl Script {
    /// 从完整 PVF 读取频道声明和独立推荐等级。
    pub fn load(archive: &Archive) -> Result<Self> {
        Self::parse(&archive.read(INFO)?, &archive.read(RECOMMEND)?)
    }

    /// 按 8A53E0 的 [dungeon]、[server] 与 B0E82F 的 [channel] 分别建立索引。
    pub fn parse(raw: &[u8], recommend: &[u8]) -> Result<Self> {
        let mut script = Self::default();
        for row in sections(raw)? {
            let v = &row.values;
            match row.tag.as_str() {
                "[dungeon]" if v.len() >= 2 => {
                    let dungeon = Dungeon {
                        name: v[1].clone(),
                        indices: indices(&v[2..])?,
                    };
                    ensure!(
                        script.dungeons.insert(v[0].clone(), dungeon).is_none(),
                        "duplicate channel dungeon"
                    );
                }
                "[server]" if !v.is_empty() => {
                    let mut channels = BTreeMap::new();
                    let (rows, rest) = v[1..].as_chunks::<15>();
                    ensure!(rest.is_empty(), "incomplete channel row");
                    for fields in rows {
                        let mut grid_percent = [0.; 10];
                        for (f, text) in grid_percent.iter_mut().zip(&fields[5..]) {
                            *f = text.parse::<f32>()?;
                            ensure!(f.is_finite(), "invalid level grid percent");
                        }
                        let channel = Channel {
                            number: fields[0].parse()?,
                            name: fields[1].clone(),
                            kind: fields[2].parse()?,
                            tag: fields[3].clone(),
                            bonus: fields[4].parse()?,
                            grid_percent,
                        };
                        ensure!(
                            channel.tag == "[none]" || script.dungeons.contains_key(&channel.tag),
                            "unknown dungeon classification"
                        );
                        ensure!(
                            channels.insert(channel.number, channel).is_none(),
                            "duplicate channel number"
                        );
                    }
                    ensure!(
                        script.servers.insert(v[0].parse()?, channels).is_none(),
                        "duplicate server"
                    );
                }
                _ => bail!("invalid channel section at line {}", row.line),
            }
        }
        for row in sections(recommend)? {
            let v = &row.values;
            ensure!(
                row.tag == "[channel]" && v.len() >= 3,
                "invalid recommended channel"
            );
            let record = Recommendation {
                levels: v[1].parse()?..=v[2].parse()?,
                indices: indices(&v[3..])?,
            };
            ensure!(
                !record.levels.is_empty()
                    && script
                        .recommendations
                        .insert(v[0].clone(), record)
                        .is_none(),
                "invalid channel level range or duplicate"
            );
        }
        Ok(script)
    }

    /// CHANNELINFO 大区以零起算，脚本大区从一开始。频道编号直接取脚本值。
    pub fn channel(&self, group: u8, number: u8) -> Result<&Channel> {
        self.servers
            .get(&group.checked_add(1).context("invalid server group")?)
            .and_then(|rows| rows.get(&number))
            .context("unknown channel")
    }

    /// 只在该频道分类实际含有本次 DGN 时返回脚本百分比。
    pub fn clear_rate(&self, channel: &Channel, dungeon: u16) -> u32 {
        if self
            .dungeons
            .get(&channel.tag)
            .is_some_and(|d| d.indices.contains(&dungeon))
        {
            channel.bonus
        } else {
            0
        }
    }
}

/// B0EB70 的 32 字节混淆字段、16 字节标记和 AES 对齐的独立脚本。
pub struct ChannelScriptFile {
    pub key: [u8; 32],
    pub marker: [u8; 16],
    pub script: Vec<u8>,
}
impl ChannelScriptFile {
    /// B09420 逐双字还原，以首 16 字节作为 AES-128 的密钥。
    pub fn read(raw: &[u8]) -> Result<Self> {
        ensure!(raw.len() >= 52, "truncated channel cache");
        let size = u32::from_le_bytes(raw[48..52].try_into()?) as usize;
        ensure!(
            size > 0 && size < 0x32000 && size.is_multiple_of(16) && raw.len() == 52 + size,
            "invalid channel script size"
        );
        let mut key = [0; 32];
        for (item, word) in key
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(raw[..32].as_chunks::<4>().0)
        {
            *item = (u32::from_le_bytes(*word) ^ 0x02a886ae)
                .rotate_left(19)
                .to_le_bytes();
        }
        let aes = Aes128::new_from_slice(&key[..16]).unwrap();
        let mut data = raw[32..48].to_vec();
        data.extend_from_slice(&raw[52..]);
        for block in data.as_chunks_mut::<16>().0 {
            aes.decrypt_block(block.into());
        }
        let marker = data[..16].try_into()?;
        let script = data.split_off(16);
        Ok(Self {
            key,
            marker,
            script,
        })
    }

    /// 截去 AES 尾部补零，写回时仍保留 script 的原始字节。
    pub fn text(&self) -> &[u8] {
        self.script.split(|&b| b == 0).next().unwrap_or_default()
    }

    /// 使用与读取相反的字变换写出，保留原缓存标记及补齐长度。
    pub fn write(&self) -> Result<Vec<u8>> {
        let size = self.script.len().next_multiple_of(16);
        ensure!(size > 0 && size < 0x32000, "invalid channel script size");
        let mut raw = Vec::with_capacity(52 + size);
        for word in self.key.as_chunks::<4>().0 {
            raw.extend((u32::from_le_bytes(*word).rotate_right(19) ^ 0x02a886ae).to_le_bytes());
        }
        raw.extend(self.marker);
        raw.extend((size as u32).to_le_bytes());
        raw.extend(&self.script);
        raw.resize(52 + size, 0);
        let aes = Aes128::new_from_slice(&self.key[..16]).unwrap();
        aes.encrypt_block((&mut raw[32..48]).into());
        for block in raw[52..].as_chunks_mut::<16>().0 {
            aes.encrypt_block(block.into());
        }
        Ok(raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 完整处理原频道表和缓存，区分规则里的地下城与推荐表里的地下城。
    #[test]
    fn citris_channels() -> Result<()> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        if !root.join("Script.pvf").is_file() {
            return Ok(());
        }
        let archive = Archive::open(root.join("Script.pvf"), &Default::default())?;
        let script = Script::load(&archive)?;
        assert!(gm_senders(&archive, "first")?.is_empty());
        assert!(gm_senders(&archive, "cain")?.is_empty());
        assert_eq!(gm_senders(&archive, "seria")?.len(), 1);
        assert_eq!(script.servers.len(), 11);
        assert_eq!(script.dungeons.len(), 7);
        assert_eq!(script.recommendations.len(), 13);
        let first = script.channel(0, 1)?;
        let next = script.channel(0, 10)?;
        assert!(script.channel(0, 2).is_err());
        assert_eq!(script.clear_rate(first, 1), 10);
        assert_eq!(script.clear_rate(first, 3), 0);
        assert!(script.recommendations[&next.tag].indices.contains(&1));
        assert_eq!(script.clear_rate(next, 1), 0);
        assert_eq!(script.clear_rate(next, 3), 5);
        assert_eq!(script.clear_rate(next, 1000), 5);
        let path = root.join("ChannelScript.pvf");
        if path.is_file() {
            let bytes = std::fs::read(path)?;
            let file = ChannelScriptFile::read(&bytes)?;
            assert_eq!(file.write()?, bytes);
            let cached = Script::parse(file.text(), &archive.read(RECOMMEND)?)?;
            assert_eq!(cached.servers.keys().copied().collect::<Vec<_>>(), vec![3]);
            assert!(ChannelScriptFile::read(&bytes[..bytes.len() - 1]).is_err());
        }
        Ok(())
    }

    /// 通道行少列、结束标签缺失、重复编号与倒置等级都不能进入正式索引。
    #[test]
    fn invalid_channels() {
        for raw in [
            "[server] 1 1 [/server]",
            "[server] 1",
            "[server] 1 [/server] [server] 1 [/server]",
        ] {
            assert!(Script::parse(raw.as_bytes(), b"").is_err());
        }
        assert!(Script::parse(b"", b"[channel] tag 9 1 [/channel]").is_err());
    }
}
