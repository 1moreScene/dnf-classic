//! etc/hellparty.etc。保留基础概率、难度奖励和怪物组，组号不连续。
use super::Reader;
use crate::Archive;
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;

#[derive(Debug)]
pub struct HellParty {
    base: BTreeMap<String, Vec<i32>>,
    pub difficulty: BTreeMap<u8, Difficulty>,
    pub groups: BTreeMap<u16, Group>,
}

#[derive(Debug)]
pub struct Difficulty {
    pub drops: u8,
    pub experience: u16,
    pub weights: [u32; 2],
}

#[derive(Debug)]
pub struct Group {
    pub grade: u8,
    pub members: Vec<(u16, bool)>,
}

/// ReadGrade 将 A 至 E 映射为通知 29 中的 1 至 5。
fn grade(r: &mut Reader) -> Result<u8> {
    let s = r.string()?;
    ensure!(matches!(s.as_bytes(), [b'A'..=b'E']), "invalid hell grade");
    Ok(s.as_bytes()[0] - b'A' + 1)
}

impl HellParty {
    /// 同名 sub base rates 分两行出现，按原顺序追加。
    pub fn load(pvf: &Archive) -> Result<Self> {
        Self::parse(&pvf.read("etc/hellparty.etc")?)
    }

    /// 按段核对固定列数和闭合标签，避免把残缺的下一组读为上一组的成员。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        let mut base = BTreeMap::<String, Vec<i32>>::new();
        ensure!(
            r.tag()? == "[hellparty basic values]",
            "missing hell basics"
        );
        loop {
            let tag = r.tag()?;
            let n = match tag.as_str() {
                "[/hellparty basic values]" => break,
                "[max base value]"
                | "[min base value]"
                | "[base value]"
                | "[base rising value]"
                | "[ancient dungeon add rate]" => 1,
                "[sub base rates]" => 1,
                "[level difference rates]" => 3,
                "[difficulty rates]" | "[party rates]" => 4,
                _ => anyhow::bail!("unexpected hell tag {tag}"),
            };
            let values = base.entry(tag.clone()).or_default();
            ensure!(
                values.is_empty() || tag == "[sub base rates]",
                "duplicate {tag}"
            );
            for _ in 0..n {
                values.push(r.integer()?);
            }
        }
        ensure!(
            base.len() == 9
                && base.values().flatten().all(|n| *n >= 0)
                && base["[max base value]"][0] > 0
                && base["[min base value]"][0] <= base["[base value]"][0]
                && base["[base value]"][0] <= base["[max base value]"][0]
                && base["[sub base rates]"].last().is_some_and(|n| *n <= 10000),
            "invalid hell progress"
        );
        ensure!(r.tag()? == "[difficulty]", "missing hell difficulty");
        let mut difficulty = BTreeMap::new();
        let count = r.integer()?;
        ensure!((1..=5).contains(&count), "invalid hell difficulty count");
        for _ in 0..count {
            let key = grade(&mut r)?;
            let [drops, exp, a, b] = r.integers()?;
            let rule = Difficulty {
                drops: drops.try_into()?,
                experience: exp.try_into()?,
                weights: [a.try_into()?, b.try_into()?],
            };
            ensure!(
                exp > 0 && difficulty.insert(key, rule).is_none(),
                "invalid hell difficulty"
            );
        }
        for i in 0..2 {
            ensure!(
                difficulty
                    .values()
                    .map(|d| u64::from(d.weights[i]))
                    .sum::<u64>()
                    == 100,
                "invalid difficulty weights"
            );
        }
        ensure!(
            r.tag()? == "[/difficulty]" && r.tag()? == "[hellparty monster group]",
            "missing hell groups"
        );
        let mut groups = BTreeMap::new();
        loop {
            let tag = r.tag()?;
            if tag == "[/hellparty monster group]" {
                break;
            }
            ensure!(tag == "[group index]", "unexpected hell group tag");
            let id = u16::try_from(r.integer()?)?;
            ensure!(id != 0 && r.tag()? == "[group]", "invalid hell group");
            let grade = grade(&mut r)?;
            ensure!(difficulty.contains_key(&grade), "unknown grade");
            let mut members = vec![];
            while !r.ended("[/group]")? {
                let [index, apc] = r.integers()?;
                ensure!(
                    index > 0 && matches!(apc, 0 | 1) && members.len() < 16,
                    "invalid hell member"
                );
                members.push((index.try_into()?, apc == 1));
            }
            ensure!(
                !members.is_empty() && groups.insert(id, Group { grade, members }).is_none(),
                "invalid group {id}"
            );
        }
        ensure!(
            !groups.is_empty() && r.tag()? == "[hellparty script end]" && !r.more(),
            "bad hell script end"
        );
        Ok(Self {
            base,
            difficulty,
            groups,
        })
    }

    /// HellPartyProgress.Initialize 每支新队伍独立初始化。
    pub fn initial(&self) -> f64 {
        f64::from(self.base["[base value]"][0])
    }

    /// HellPartyProgress.Roll 使用原值的整数部分，不能用界面显示的百分比抽取。
    pub fn selected(&self, value: f64, levels: &[u8], basis: i32, roll: u8) -> bool {
        let high = levels.iter().max().copied().unwrap_or_default();
        let low = levels.iter().min().copied().unwrap_or_default();
        (2..=4).contains(&levels.len())
            && i32::from(high) <= basis + 5
            && high - low <= 8
            && roll < 100
            && value as u32 >= u32::from(roll)
    }

    /// HellPartyProgress.Percent 将累计量换算为通知 221 的整数百分比。
    pub fn percent(&self, value: f64) -> u32 {
        (value * 100. / f64::from(self.base["[max base value]"][0])) as u32
    }

    /// HellPartyRules.Load 对重复的衰减系数取最后一次赋值。
    pub fn reduced(&self, value: f64) -> f64 {
        (value * (f64::from(*self.base["[sub base rates]"].last().unwrap()) / 10000.))
            .max(f64::from(self.base["[min base value]"][0]))
    }

    /// HellPartyProgress.Grow 在普通组队通关时按等级差、难度、队伍人数和远古标志累计。
    pub fn grown(
        &self,
        value: f64,
        members: usize,
        difficulty: u8,
        difference: u32,
        ancient: bool,
    ) -> f64 {
        if !(2..=4).contains(&members) || difficulty > 3 {
            return value;
        }
        let band = match difference {
            0..=10 => 0,
            11..=19 => 1,
            _ => 2,
        };
        let rate = |key: &str, i: usize| f64::from(self.base[key][i]) / 10000.;
        let gain = f64::from(self.base["[base rising value]"][0])
            * rate("[level difference rates]", band)
            * (1.
                + rate("[difficulty rates]", usize::from(difficulty))
                + rate("[party rates]", members - 1)
                + if ancient {
                    rate("[ancient dungeon add rate]", 0)
                } else {
                    0.
                });
        (value + gain).min(f64::from(self.base["[max base value]"][0]))
    }

    /// ChooseDifficulty 的抽样区间两端均含，付费和随机入场使用不同列。
    pub fn choose(&self, paid: bool, mut roll: u32) -> Result<u8> {
        ensure!((1..=100).contains(&roll), "invalid grade roll");
        for (&key, rule) in &self.difficulty {
            let w = rule.weights[usize::from(paid)];
            if roll <= w {
                return Ok(key);
            }
            roll -= w;
        }
        anyhow::bail!("missing hell grade")
    }

    /// PrepareHellRoom 先过滤难度，再按波次升序独立抽一组。相同模板的多行保留独立身份。
    pub fn waves(
        &self,
        grade: u8,
        rows: &[[i32; 3]],
        mut draw: impl FnMut(u64) -> u64,
    ) -> Result<Vec<(u8, &Group)>> {
        let mut waves = BTreeMap::<u8, Vec<(u64, &Group)>>::new();
        for &[id, weight, wave] in rows {
            let group = self
                .groups
                .get(&id.try_into()?)
                .context("missing hell group")?;
            ensure!(weight >= 0 && wave > 0, "invalid hell choice");
            if weight > 0 && group.grade == grade {
                waves
                    .entry(wave.try_into()?)
                    .or_default()
                    .push((weight as u64, group));
            }
        }
        ensure!(!waves.is_empty(), "no wave for grade {grade}");
        waves
            .into_iter()
            .map(|(wave, choices)| {
                let total = choices.iter().map(|c| c.0).sum();
                let mut roll = draw(total);
                ensure!((1..=total).contains(&roll), "invalid hell roll");
                for (weight, g) in choices {
                    if roll <= weight {
                        return Ok((wave, g));
                    }
                    roll -= weight;
                }
                anyhow::bail!("missing wave")
            })
            .collect()
    }
}
