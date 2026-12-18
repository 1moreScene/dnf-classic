//! 56EF50 与 8CC2CA..8CCD83。按职业表取 EXJ，保留制作和分解各自的列。
use super::*;

#[derive(Debug, Default)]
pub struct ExpertJob {
    pub items: BTreeMap<u32, [u32; 3]>,
    pub experience: Vec<(u32, u32, TextValue)>,
    pub rates: Vec<[i32; 4]>,
    pub skills: Vec<(u32, u32)>,
    pub quests: Vec<u32>,
    pub giveup_cost: Vec<u32>,
    pub potions: Vec<[u32; 2]>,
    pub machine: DisjointMachine,
}

#[derive(Debug, Default)]
pub struct DisjointMachine {
    pub upgrade: Vec<[u32; 2]>,
    pub repair: Vec<[u32; 2]>,
    pub limit: u32,
    pub reduce: [u32; 2],
    pub initial: u32,
    pub base_const: u32,
    pub additional_const: u32,
    pub gain: [u32; 2],
    pub additional: Vec<[i32; 3]>,
    pub big_win: Vec<[i32; 3]>,
    pub results: Vec<DisjointResult>,
}

#[derive(Debug)]
pub struct DisjointResult {
    pub machine: u32,
    pub rarity: u32,
    pub item: u32,
    pub rate: f32,
    pub additional: u32,
    pub big_win: u32,
    pub jackpot_percent: u32,
    pub bonus_rate: f32,
}

impl ExpertJob {
    /// 只装入 LST 登记的副职业，保留原编号。
    pub fn load_all(archive: &Archive) -> Result<BTreeMap<u32, Self>> {
        numbered_paths(&archive.read("character/expertjob.lst")?)?
            .into_iter()
            .map(|(id, path)| {
                Ok((
                    id,
                    Self::parse(&archive.read(&format!("character/{path}"))?)
                        .with_context(|| format!("read {path}"))?,
                ))
            })
            .collect()
    }

    /// 固定参数不消费闭标签，变长记录逐行按宽度读取。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut job = Self::default();
        let mut r = Reader::new(raw)?;
        let mut seen = BTreeSet::new();
        while r.more() {
            let tag = r.tag()?;
            ensure!(seen.insert(tag.clone()), "duplicate EXJ field");
            match tag.as_str() {
                "[clear quests]" => job.quests = list(&mut r, number)?,
                "[giveup cost]" => job.giveup_cost = list(&mut r, number)?,
                "[expertness exp]" => {
                    job.experience = list(&mut r, |r| Ok((number(r)?, number(r)?, r.text()?)))?
                }
                "[compound rate]" => job.rates = list(&mut r, |r| r.integers())?,
                "[skill]" => job.skills = list(&mut r, |r| Ok((number(r)?, number(r)?)))?,
                "[items]" => {
                    for (index, recipe, item, level) in list(&mut r, |r| {
                        Ok((number(r)?, number(r)?, number(r)?, number(r)?))
                    })? {
                        ensure!(
                            job.items.insert(recipe, [index, item, level]).is_none(),
                            "duplicate EXJ recipe"
                        );
                    }
                }
                "[potion info]" => job.potions = list(&mut r, variation)?,
                "[upgrade cost]" => job.machine.upgrade = list(&mut r, variation)?,
                "[endurance repair cost]" => job.machine.repair = list(&mut r, variation)?,
                "[additional result]" => job.machine.additional = list(&mut r, |r| r.integers())?,
                "[big win result]" => job.machine.big_win = list(&mut r, |r| r.integers())?,
                "[disjoint result]" => {
                    job.machine.results = list(&mut r, |r| {
                        Ok(DisjointResult {
                            machine: number(r)?,
                            rarity: number(r)?,
                            item: number(r)?,
                            rate: r.float()?,
                            additional: number(r)?,
                            big_win: number(r)?,
                            jackpot_percent: number(r)?,
                            bonus_rate: r.float()?,
                        })
                    })?
                }
                _ => {
                    let m = &mut job.machine;
                    match tag.as_str() {
                        "[limit disjoint gold]" => m.limit = number(&mut r)?,
                        "[endurance reduce]" => m.reduce = variation(&mut r)?,
                        "[endurance initial value]" => m.initial = number(&mut r)?,
                        "[base const]" => m.base_const = number(&mut r)?,
                        "[additional const]" => m.additional_const = number(&mut r)?,
                        "[gain exp]" => m.gain = variation(&mut r)?,
                        _ => bail!("unknown EXJ field {tag}"),
                    }
                    continue;
                }
            }
            expect(&mut r, &format!("[/{}", &tag[1..]))?;
        }
        ensure!(
            !job.experience.is_empty()
                && ((!job.rates.is_empty() && !job.items.is_empty())
                    || (!job.machine.results.is_empty()
                        && !job.machine.repair.is_empty()
                        && job.machine.initial > 0))
                && !job.skills.is_empty()
                && job.experience.windows(2).all(|p| p[0].0 < p[1].0)
                && job.rates.windows(2).all(|p| p[0][0] < p[1][0])
                && job
                    .rates
                    .iter()
                    .all(|v| (0..=100).contains(&v[1]) && 0 <= v[2] && v[2] <= v[3]),
            "invalid EXJ table"
        );
        Ok(job)
    }
    /// PlanExpertMachine 先算全修费用，金币不足才按整点耐久单价折算。
    pub fn plan_machine(
        &self,
        exp: u32,
        level: u32,
        endurance: u32,
        gold: u32,
        upgrade: bool,
    ) -> Result<(u32, u32, u32), u8> {
        let machine = &self.machine;
        let index = level.checked_sub(1).ok_or(19u8)? as usize;
        let &[full, max] = machine.repair.get(index).ok_or(19u8)?;
        if max == 0 || endurance > max {
            return Err(19);
        }
        if upgrade {
            if level as usize >= self.rank(exp) {
                return Err(19);
            }
            let &[_, target] = machine.repair.get(index + 1).ok_or(19u8)?;
            let &[_, fee] = machine
                .upgrade
                .iter()
                .find(|&&[n, c]| n == level + 1 && c > 0)
                .ok_or(19u8)?;
            if gold < fee {
                return Err(22);
            }
            return Ok((fee, level + 1, target));
        }
        let fee = full - (u64::from(full) * u64::from(endurance) / u64::from(max)) as u32;
        if gold >= fee {
            return Ok((fee, level, max));
        }
        let unit = full / max;
        if unit == 0 || gold < unit {
            return Err(22);
        }
        let gain = (gold / unit).min(max - endurance);
        Ok((gain * unit, level, endurance + gain))
    }

    /// 56F3B0 在末档以上仍返回表长。
    pub fn rank(&self, exp: u32) -> usize {
        (self.experience.partition_point(|v| v.0 < exp) + 1).min(self.experience.len())
    }

    /// 由配方等级和熟练度之差选择成功率及经验区间。
    pub fn compound_rate(&self, recipe: u32, exp: u32) -> Result<&[i32; 4]> {
        let level = self.items.get(&recipe).context("recipe outside EXJ")?[2];
        let rank = self.rank(exp);
        let delta = i32::try_from(level)? - i32::try_from(rank)?;
        self.rates
            .iter()
            .find(|v| delta <= v[0])
            .or_else(|| self.rates.last())
            .context("empty compound rate")
    }
}
