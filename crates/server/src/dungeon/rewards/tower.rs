//! CombatHandler 只抽一次胜点，GameServices.GenerateTowerDrops 在选中后按人数复制。
use super::*;
use dnf_pvf::town::dungeon::Parameter;

/// DropRules.SelectTowerDrops 对 APC 逐项抽取，对普通怪只抽一次累积区间。
fn tower_items(choices: &DropChoices, apc: bool, mut roll: impl FnMut() -> u32) -> Vec<u32> {
    let valid = |item: &u32| *item != 0 && *item != u32::MAX;
    if apc {
        choices
            .0
            .iter()
            .filter_map(|&(item, weight)| (roll() < weight).then_some(item))
            .filter(valid)
            .collect()
    } else {
        choices
            .select(u64::from(roll()))
            .filter(valid)
            .into_iter()
            .collect()
    }
}

impl RewardRules {
    /// 关闭 [tower item drop] 不影响胜点。固定行与点数行共用同一个 AIC。
    pub(in crate::dungeon) fn tower_drops(
        &mut self,
        pvf: &Archive,
        m: &MapMonster,
        entry: &DungeonEntry,
        members: usize,
        next: &mut u16,
        rng: &mut impl Rng,
    ) -> Result<(Vec<GroundItem>, u32)> {
        ensure!(
            (1..=4).contains(&members) && entry.tower_floor().is_some(),
            "invalid tower reward"
        );
        let doc = if m.is_apc() {
            let path = relative(
                "aicharacter/aicharacter.lst",
                self.apcs
                    .get(&u32::from(m.monster_index))
                    .context("unknown tower APC")?,
            )?;
            Doc::parse(&pvf.read(&path)?)?
        } else {
            Doc::load(pvf, &self.mobs, m.monster_index)?.1
        };
        let points = if m.is_apc()
            && let Some(field) = doc.get("[pvp win point]")
        {
            let low = u32::try_from(field.integer(0)?)?;
            let high = u32::try_from(field.integer(1)?)?;
            ensure!(
                field.values.len() == 2 && low <= high,
                "invalid APC win point range"
            );
            rng.random_range(low..=high)
        } else {
            0
        };
        let enabled = entry
            .script()
            .parameters
            .iter()
            .all(|(tag, p)| tag != "[tower item drop]" || matches!(p, Parameter::Integer(1)));
        if !enabled {
            return Ok((vec![], points));
        }
        let choices = doc.drops()?.death_tower;
        let items = tower_items(&choices, m.is_apc(), || rng.random_range(0..10000));
        let drops = items
            .into_iter()
            .flat_map(|id| std::iter::repeat_n((id, 1), members))
            .collect();
        Ok((
            self.instantiate(pvf, m.monster_level, drops, next, rng)?,
            points,
        ))
    }
}

/// 独立抽取允许同一次击杀出现多个道具，零号只消耗一次抽取。
#[test]
fn tower_apc_drops() {
    let table = DropChoices(vec![(1, 20), (0, 30), (2, 50)]);
    assert_eq!(tower_items(&table, true, || 19), [1, 2]);
    assert_eq!(tower_items(&table, true, || 20), [2]);
    assert_eq!(tower_items(&table, false, || 19), [1]);
    assert!(tower_items(&table, false, || 20).is_empty());
    assert_eq!(tower_items(&table, false, || 50), [2]);
    assert!(tower_items(&table, false, || 100).is_empty());
}

/// HellAndTowerRules.ReadTowerRewardRules 从楼层、破纪录标志和本塔上限共同计算翻牌数。
struct TowerRules {
    gold: f64,
    item: f64,
    gold_weight: f64,
    exp: f32,
    cards: usize,
}
impl TowerRules {
    /// 脚本按第一层起算；前十层逐层提高中奖概率，之后固定。
    fn read(
        doc: &Doc,
        dgn: &dnf_pvf::town::dungeon::DungeonScript,
        floor: u16,
        flags: usize,
    ) -> Result<Self> {
        let i = usize::from(floor.checked_sub(1).context("invalid tower floor")?);
        let max = dgn
            .parameters
            .iter()
            .find_map(|(n, v)| match v {
                Parameter::Integer(nr) if n == "[tower max clear item num]" => {
                    usize::try_from(*nr).ok()
                }
                _ => None,
            })
            .context("missing tower card limit")?;
        let prob = doc.field("[reward item prob]")?;
        ensure!(
            prob.values.len() == 3 && flags <= 3,
            "invalid tower reward probabilities"
        );
        let scale = f64::from(floor.min(10));
        let gold = rate(doc, "[reward item prob]", 0)? * scale;
        let item = gold + rate(doc, "[reward item prob]", 1)? * scale;
        let cards = usize::try_from(doc.field("[reward card num]")?.integer(i)?)?;
        let exp = rate(doc, "[reward exp weight]", i)? as f32;
        let gold_weight = rate(doc, "[reward gold weight]", 0)?;
        ensure!(
            exp.is_finite()
                && exp >= 0.
                && gold_weight.is_finite()
                && gold_weight >= 0.
                && gold >= 0.
                && item >= gold,
            "invalid tower rewards"
        );
        Ok(Self {
            gold,
            item,
            gold_weight,
            exp,
            cards: (cards + flags).min(max).min(10),
        })
    }
}

impl RewardRules {
    /// TowerSettlementHandler 和 RollTowerCards 取角色等级、普通难度、单人倍率和 Rank[1]。
    pub(in crate::dungeon) fn tower_prize(
        &mut self,
        pvf: &Archive,
        entry: &dnf_pvf::town::dungeon::DungeonScript,
        level: u8,
        floor: u16,
        flags: usize,
        percent: u32,
        rng: &mut impl Rng,
    ) -> Result<(u32, Vec<(u32, u32)>)> {
        let rules = TowerRules::read(
            &Doc::parse(&pvf.read("etc/deathtower.etc")?)?,
            entry,
            floor,
            flags,
        )?;
        let base = *EXPERIENCE
            .get(usize::from(level).wrapping_sub(1))
            .context("invalid reward level")?;
        let basic =
            (((u64::from(base) * u64::from(floor)) as f32) as f64 * f64::from(rules.exp)) as u32;
        let bonus = if percent > 0 {
            (u64::from(basic) * u64::from(percent) / 100).max(1)
        } else {
            0
        };
        let exp = (u64::from(basic) + bonus).min(1_100_000) as u32;
        let (unit, spread) = self.gold(level)?;
        ensure!(
            (0..=100).contains(&spread) && unit >= 0,
            "invalid tower gold"
        );
        let m = rate(&self.clear, "[dungeon difficulty gold drop bonusrate]", 0)?
            * rate(&self.clear, "[party member drop bonusrate]", 0)?
            * (1. + rate(&self.server, "[clear rank exp bonusrate]", 1)?);
        let amount =
            ((((175 * u64::try_from(unit)? / 1000 * 7 / 2) as f64 * m).floor() / 2.) * m).floor();
        let mut cards = vec![];
        for _ in 0..rules.cards {
            let roll = f64::from(rng.random_range(0..1000));
            let mut card = (u32::MAX, 0);
            if roll < rules.gold {
                let gold = ((amount * f64::from(100 + rng.random_range(-spread..=spread)) / 100.)
                    .floor()
                    * rules.gold_weight)
                    .floor();
                ensure!(
                    (0.0..=f64::from(i32::MAX)).contains(&gold),
                    "invalid tower gold"
                );
                card = (0, gold as u32);
            } else if roll < rules.item
                && let Some(item) =
                    self.clear_equipment(pvf, i32::from(level), 0, "default", 1., rng)?
            {
                ensure!(!(6500..7000).contains(&item.0), "temporary tower prize");
                card = item;
            }
            cards.push(card);
        }
        Ok((exp, cards))
    }
}
