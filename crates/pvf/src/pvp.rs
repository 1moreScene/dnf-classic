//! 决斗场地图顺序、基础资料、等级区间和比赛时限。
use crate::{
    Archive,
    passive_object::{Declaration, declarations},
};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;

#[derive(Debug)]
pub struct Rules {
    pub order: Vec<u16>,
    pub maps: BTreeMap<u16, [i32; 5]>,
    pub experience: Vec<u32>,
    pub loss: [i32; 2],
    pub rank_grade: i32,
    pub rank_rate: Vec<i32>,
    pub battle_time: [u32; 3],
    pub tournament_time: [u32; 3],
    pub practice: BTreeMap<u8, u32>,
    pub channels: BTreeMap<u8, Vec<Channel>>,
}
#[derive(Debug)]
pub struct Channel {
    pub name: String,
    pub lower: u8,
    pub upper: u8,
    pub kind: u8,
}

/// 逐段校验对应结束标记，保留同标签的多个声明。
fn blocks(archive: &Archive, path: &str) -> Result<Vec<Declaration>> {
    let mut rows = declarations(&archive.read(path)?)?.into_iter();
    let mut out = Vec::new();
    while let Some(row) = rows.next() {
        let end = rows.next().context("missing PVP closing tag")?;
        ensure!(
            end.tag == row.tag.replacen('[', "[/", 1) && end.values.is_empty(),
            "invalid PVP closing tag"
        );
        out.push(row);
    }
    Ok(out)
}
impl Rules {
    /// 每张地图的两个图像编号和三个标记保持脚本顺序。首项为 map.lst 未指向 MAP 的随机项。
    pub fn load(archive: &Archive) -> Result<Self> {
        let mut rows = blocks(archive, "etc/pvpmapbasicdata.etc")?.into_iter();
        let first = rows.next().context("missing PVP map order")?;
        ensure!(first.tag == "[pvp map order]", "missing PVP map order");
        let order = first
            .values
            .iter()
            .map(|s| s.parse::<u16>())
            .collect::<Result<Vec<_>, _>>()?;
        let mut maps = BTreeMap::new();
        for row in rows {
            ensure!(
                row.tag == "[pvp map basic data]" && row.values.len() == 6,
                "invalid PVP map row"
            );
            let [id, a, b, c, d, e] = row.numbers()?;
            ensure!(
                maps.insert(id.try_into()?, [a, b, c, d, e]).is_none(),
                "duplicate PVP map"
            );
        }
        ensure!(
            order.len() > 1
                && order.len() == maps.len()
                && order.iter().all(|m| maps.contains_key(m))
                && order
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    == order.len(),
            "invalid PVP map order"
        );
        let mut values = BTreeMap::new();
        let mut close = None;
        for row in declarations(&archive.read("etc/pvp_ref.etc")?)? {
            if let Some(expected) = close.take() {
                ensure!(
                    row.tag == expected && row.values.is_empty(),
                    "invalid PVP table end"
                );
                continue;
            }
            if matches!(row.tag.as_str(), "[pvp experience]" | "[pvp rank rate]") {
                close = Some(row.tag.replacen('[', "[/", 1));
            }
            ensure!(
                values.insert(row.tag.clone(), row).is_none(),
                "duplicate PVP parameter"
            );
        }
        ensure!(close.is_none(), "missing PVP table end");
        let mut get = |tag: &str| values.remove(tag).with_context(|| format!("missing {tag}"));
        let mut scalar = |tag: &str| -> Result<i32> {
            let r = get(tag)?;
            ensure!(r.values.len() == 1, "invalid {tag}");
            r.integer(0)
        };
        let max = usize::try_from(scalar("[pvp experience max grade]")?)?;
        let rank_grade = scalar("[pvp rank rate grade]")?;
        let mut times = |suffix: &str| -> Result<[u32; 3]> {
            let mut out = [0; 3];
            for (dst, kind) in out.iter_mut().zip(["normal", "deathmatch", "relay"]) {
                *dst = scalar(&format!("[pvp {kind} battle time{suffix}]"))?.try_into()?;
                ensure!(*dst > 0, "zero PVP time");
            }
            Ok(out)
        };
        let battle_time = times("")?;
        let tournament_time = times(" for tournament")?;
        let table = get("[pvp experience]")?;
        ensure!(
            max <= u8::MAX.into() && table.values.len() == max * 2,
            "invalid grade count"
        );
        let mut experience = vec![0];
        for i in 0..max {
            let value = u32::try_from(table.integer(i * 2 + 1)?)?;
            ensure!(
                table.integer(i * 2)? == i as i32 + 1 && value > experience[i],
                "invalid grade"
            );
            experience.push(value);
        }
        let loss = get("[pvp experience loss]")?;
        ensure!(loss.values.len() == 2, "invalid loss");
        let loss = loss.numbers()?;
        let rank_rate = get("[pvp rank rate]")?
            .values
            .iter()
            .map(|s| s.parse())
            .collect::<Result<_, _>>()?;
        ensure!(values.is_empty(), "unknown PVP parameter");
        let mut practice = BTreeMap::new();
        for row in blocks(archive, "etc/pvppracticeailist.etc")? {
            ensure!(
                row.tag == "[AI LIST]" && row.values.len() % 2 == 0,
                "invalid practice list"
            );
            for pair in row.values.chunks_exact(2) {
                ensure!(
                    practice
                        .insert(pair[0].parse()?, pair[1].parse()?)
                        .is_none(),
                    "duplicate practice slot"
                );
            }
        }
        let mut channels = BTreeMap::new();
        for row in blocks(archive, "etc/pvpchannellist.etc")? {
            ensure!(row.tag == "[PVP CHANNEL INFO]", "invalid PVP channel list");
            let mut fields = row.values.into_iter();
            while let Some(server) = fields.next() {
                let mut next = || fields.next().context("truncated PVP channel");
                let mut entries = vec![];
                for _ in 0..next()?.parse::<u8>()? {
                    entries.push(Channel {
                        name: next()?,
                        lower: next()?.parse()?,
                        upper: next()?.parse()?,
                        kind: next()?.parse()?,
                    });
                }
                ensure!(
                    channels.insert(server.parse()?, entries).is_none(),
                    "duplicate PVP group"
                );
            }
        }
        Ok(Self {
            order,
            maps,
            experience,
            loss,
            rank_grade,
            rank_rate,
            battle_time,
            tournament_time,
            practice,
            channels,
        })
    }
    /// PvpProgressRules.Grade 在达到阈值时立即进到下一级，降级也按同一张表反查。
    pub fn grade(&self, experience: u32) -> u8 {
        self.experience.partition_point(|&limit| limit <= experience).saturating_sub(1) as u8
    }

    /// PvpProgressRules.Lower / Upper 对末级和超过表尾的排名取最后一项。
    pub fn bounds(&self, grade: u8) -> Option<(u32, u32)> {
        let i = usize::from(grade);
        let last = self.experience.last()?;
        Some((*self.experience.get(i).unwrap_or(last), *self.experience.get(i + 1).unwrap_or(last)))
    }
    /// 422BB0 对 3、4 判定死亡竞赛，B1A9C0 对 2 单独处理擂台。
    pub fn duration(&self, mode: u8) -> u32 {
        self.battle_time[match mode {
            2 => 2,
            3 | 4 => 1,
            _ => 0,
        }]
    }
}
