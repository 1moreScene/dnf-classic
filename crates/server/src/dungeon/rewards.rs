//! 复用 Citris60-Server 的怪物经验参考表、经验倍率、普通金币表和免费翻牌的金币计算。
use super::*;
use dnf_protocol::{
    dungeon::{GroundItem, MapMonster},
    inventory::{Item, ItemList, UPDATE_ITEM_LIST},
};
use dnf_pvf::{
    Archive, appearance::numbered_paths, monster::MonsterDocument as Doc, passive_object::relative,
};
use rusqlite::{OptionalExtension, Transaction, params};
use std::collections::BTreeMap;

// CharacterStore.Experience.cs 的 monster_reward_ref，从第一级开始。
const EXPERIENCE: [u32; 99] = [
    30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160, 170, 185, 201, 218, 235, 253,
    271, 290, 310, 330, 351, 372, 394, 417, 440, 464, 488, 513, 539, 565, 592, 619, 647, 676, 705,
    735, 765, 796, 828, 860, 893, 926, 960, 995, 1030, 1066, 1102, 1139, 1177, 1215, 1254, 1293,
    1333, 1374, 1415, 1457, 1499, 1542, 1586, 1630, 1675, 1720, 1766, 1813, 1860, 1908, 1956, 2005,
    2055, 2105, 2156, 2207, 2259, 2312, 2365, 2419, 2473, 2528, 2584, 2640, 2697, 2754, 2812, 2871,
    2930, 2990, 3050, 3111, 3173, 3235, 3298, 3361, 3425, 3490, 3555,
];

pub(super) struct RewardRules {
    server: Doc,
    monster: Doc,
    common: Doc,
    clear: Doc,
    rank: Doc,
    mobs: BTreeMap<u32, String>,
    items: BTreeMap<u32, String>,
    pub(super) slots: BTreeMap<u32, (u16, u16, u32)>,
}
pub(super) struct Settlement {
    pub result: Vec<u8>,
    pub reward: dnf_protocol::dungeon::ClearReward,
    pub gold: u32,
}

impl Settlement {
    /// CalculateCitrisBaseClearExp 的频道和装扮分项分别取整。达到等级上限时不再发经验。
    pub(super) fn apply_bonuses(&mut self, level: u8, percent: u32, avatar: bool, members: usize) {
        if level >= dnf_game::character::experience::CHARACTER_LEVEL_LIMIT {
            return;
        }
        let base = self.reward.base;
        if percent != 0 {
            self.reward.channel =
                ((f64::from(base) * f64::from(percent as f32 / 100.)) as u32).max(1);
        }
        if avatar {
            let rate = if members > 1 { 5 } else { 2 };
            self.reward.avatar = (u64::from(base) * rate / 100).max(1) as u32;
        }
    }
}

/// 从已解析的标签读取某一列的倍率。
fn rate(doc: &Doc, field: &str, n: usize) -> Result<f64> {
    Ok(doc
        .field(field)?
        .values
        .get(n)
        .context("missing rate")?
        .parse::<f32>()? as f64)
}
/// 参考服的 A66BaseExperiencePenalty 以怪物减角色计算等级差。
fn penalty(hero: u8, mob: u8) -> f64 {
    let value: f32 = match i32::from(mob) - i32::from(hero) {
        ..=-7 | 10.. => 0.05,
        -6 => 0.2,
        -5 | 9 => 0.5,
        -4 | 6 => 0.75,
        1..=3 => 1.12,
        7 => 0.7,
        8 => 0.6,
        _ => 1.,
    };
    value.into()
}

impl RewardRules {
    /// PVF 缺少 ranksysteminfo.etc 时，参考服使用同版本 config/rank_system.etc。
    pub fn load(pvf: &Archive) -> Result<Self> {
        let read = |p: &str| Doc::parse(&pvf.read(p)?).with_context(|| p.to_string());
        Ok(Self {
            server: read("etc/serverparameter.etc")?,
            monster: read("etc/itemdropinfo_monseter.etc")?,
            common: read("etc/itemdropinfo_common.etc")?,
            clear: read("etc/itemdropinfo_clearreward.etc")?,
            rank: if pvf.find("etc/ranksysteminfo.etc").is_ok() {
                read("etc/ranksysteminfo.etc")?
            } else {
                Doc::parse(include_bytes!("../../../../config/rank_system.etc"))?
            },
            mobs: Doc::paths(pvf)?,
            items: numbered_paths(&pvf.read("stackable/stackable.lst")?)?,
            slots: BTreeMap::new(),
        })
    }
    /// 单怪和通关都在应用等级差之前截断，通关使用地下城基准等级。
    pub fn experience(
        &self,
        entry: &DungeonEntry,
        hero: u8,
        members: usize,
        level: u8,
        monster: Option<&MapMonster>,
        count: u32,
    ) -> Result<u32> {
        if hero >= dnf_game::character::experience::CHARACTER_LEVEL_LIMIT {
            return Ok(0);
        }
        let base = EXPERIENCE
            .get(usize::from(level).wrapping_sub(1))
            .context("invalid reward level")?;
        let mut exp = f64::from(*base) * f64::from(count) / 2.
            * rate(
                &self.server,
                "[party user number exp bonusrate]",
                members - 1,
            )?
            * rate(&self.server, "[dungeon difficulty exp bonusrate]", 0)?
            * f64::from(entry.script().experience_increasing_point.unwrap_or(1.));
        if let Some(m) = monster {
            exp *= rate(&self.server, "[monster exp bonusrate]", 0)?
                * rate(
                    &self.server,
                    "[drop bonusrate of monster kind]",
                    m.monster_type.into(),
                )?;
            if named_monster(m.monster_index) {
                exp *= 3.;
            }
        }
        Ok((f64::from(exp as u32) * penalty(hero, level) / members as f64) as u32)
    }
    /// MonsterExperienceHandler 和 SettlementHandler 用同一个比例拆出已包含的组队分项。
    pub fn party_bonus(&self, gain: u32, members: usize) -> Result<u32> {
        let mult = rate(
            &self.server,
            "[party user number exp bonusrate]",
            members - 1,
        )?;
        Ok(if mult > 1. {
            gain - (f64::from(gain) / mult) as u32
        } else {
            0
        })
    }
    /// 按等级查找金币基数及百分比浮动范围。
    fn gold(&self, level: u8) -> Result<(i32, i32)> {
        let table = self.common.field("[gold drop ref table]")?;
        for i in (0..table.values.len()).step_by(3) {
            if table.integer(i)? == i32::from(level) {
                return Ok((table.integer(i + 1)?, table.integer(i + 2)?));
            }
        }
        anyhow::bail!("no gold level {level}")
    }
    /// PvfScriptHelpers.ItemDefinition 的普通背包分类，仅允许已登记可堆叠物品。
    pub(super) fn register(&mut self, pvf: &Archive, index: u32) -> Result<bool> {
        if self.slots.contains_key(&index) {
            return Ok(true);
        }
        let Some(name) = self.items.get(&index) else {
            return Ok(false);
        };
        let doc = Doc::parse(&pvf.read(&relative("stackable/stackable.lst", name)?)?)?;
        let (first, last) = match doc.field("[stackable type]")?.first()? {
            "[material]" => (73, 104),
            "[material expert job]" => (137, 168),
            "[quest]" => (105, 136),
            "[avatar emblem]" | "[avatar jewel]" => (169, 231),
            "[creature]" | "[feed]" => return Ok(false),
            _ => (41, 72),
        };
        let limit = doc
            .get("[stack limit]")
            .map(|v| v.integer(0))
            .transpose()?
            .unwrap_or(i32::MAX);
        self.slots.insert(index, (first, last, limit.try_into()?));
        Ok(true)
    }
    /// 只按 MAP 两个独立次数投骰；未命中指定物品时保留空结果。
    pub fn drops(
        &mut self,
        pvf: &Archive,
        m: &MapMonster,
        dungeon_level: i32,
        placement: &dnf_pvf::town::dungeon_map::Monster,
        members: usize,
        next: &mut u16,
    ) -> Result<Vec<GroundItem>> {
        let mut rng = rand::rng();
        let mut out = Vec::new();
        let mut add = |index, additional| -> Result<()> {
            *next = next
                .checked_add(1)
                .filter(|&v| v < u16::MAX)
                .context("ground UID overflow")?;
            out.push(GroundItem {
                uid: *next,
                index,
                additional,
                durability: 0,
                enhance: 0,
                value: 0,
                owner: u16::MAX,
            });
            Ok(())
        };
        let prob = self.monster.field("[drop prob]")?;
        // DropRules.Chance 以地下城基准等级选择概率段，金币金额才使用实际怪物等级。
        for i in (0..prob.values.len()).step_by(7) {
            if (prob.integer(i)?..=prob.integer(i + 1)?).contains(&dungeon_level) {
                let chance = f64::from(prob.integer(i + 2)?)
                    * rate(
                        &self.monster,
                        "[monster type drop bonusrate]",
                        m.monster_type.into(),
                    )?
                    * rate(&self.monster, "[party member drop bonusrate]", members - 1)?
                    * rate(&self.monster, "[dungeon difficulty drop bonusrate]", 0)?;
                let (base, spread) = self.gold(m.monster_level)?;
                for _ in 0..placement.random_item_drop {
                    if f64::from(rng.random_range(0..=10000)) < chance {
                        add(
                            0,
                            (base + base * rng.random_range(-spread..=spread) / 100).max(1) as u32,
                        )?;
                    }
                }
                break;
            }
        }
        let (_, doc) = Doc::load(pvf, &self.mobs, m.monster_index)?;
        if let Some(items) = doc.get("[item]") {
            for _ in 0..placement.specified_item_drop {
                let mut roll = rng.random_range(0..=10000);
                for i in (0..items.values.len()).step_by(2) {
                    roll -= items.integer(i + 1)?;
                    if roll < 0 {
                        let id = items.integer(i)? as u32;
                        if self.register(pvf, id)? {
                            add(id, 1)?;
                        }
                        break;
                    }
                }
            }
        }
        Ok(out)
    }
    /// BuildPlayResult、CalculateCitrisBaseClearExp 及 BuildClearReward，空席位没有翻牌内容。
    pub fn settle(
        &self,
        entry: &DungeonEntry,
        hero: u8,
        members: usize,
        score: u8,
        elapsed: u32,
        kills: [u32; 4],
    ) -> Result<Settlement> {
        let level = entry
            .script()
            .basis_level
            .context("missing level")?
            .try_into()?;
        let grades = self.rank.field("[rank grade]")?;
        let mut rank = 0;
        let mut bonus = 0.;
        // 此版 rank_system.etc 的四行时间加分全部为零。
        for i in 0..grades.values.len() {
            let grade = grades.integer(i)? as u8;
            if score >= grade {
                rank = grade;
                if i < 5 {
                    bonus = rate(&self.server, "[clear rank exp bonusrate]", 4 - i)?;
                }
                break;
            }
        }
        let mut result = vec![rank];
        result.extend(elapsed.to_le_bytes());
        result.extend([0, score]);
        let base = self.experience(entry, hero, members, level, None, kills.iter().sum())?;
        let extra = (f64::from(base) * bonus) as u32;
        let (unit, spread) = self.gold(level)?;
        let mult = rate(&self.clear, "[dungeon difficulty gold drop bonusrate]", 0)?
            * rate(&self.clear, "[party member drop bonusrate]", members - 1)?
            * (1. + bonus);
        let weighted = kills[0] + kills[2] + 2 * kills[1] + 4 * kills[3];
        let mid = (f64::from((175 * unit as u32 / 1000) * weighted / 2) * mult).floor();
        let gold = ((mid / 2. / members as f64 * mult).floor()
            * f64::from(100 + rand::rng().random_range(-spread..=spread))
            / 100.) as u32;
        let cost = self.clear.field("[gold card cost table]")?;
        let i = (0..cost.values.len())
            .step_by(2)
            .find(|&i| cost.integer(i).ok() == Some(i32::from(level)))
            .context("missing gold card cost")?;
        let reward = dnf_protocol::dungeon::ClearReward {
            base,
            rank: extra,
            party: self.party_bonus(base, members)?,
            cost: cost.integer(i + 1)?.try_into()?,
            ..Default::default()
        };
        Ok(Settlement {
            result,
            reward,
            gold,
        })
    }
}

/// 在调用者的事务中写入金额或可堆叠物品，供组队拾取一次提交所有席位。
pub(super) fn grant_item(
    tx: &Transaction<'_>,
    id: i64,
    rules: &RewardRules,
    index: u32,
    quantity: u32,
) -> Result<Option<(u16, Frame)>> {
    let (slot, additional) = if index == 0 {
        // CharacterStore.AddPartyGold 使用有符号上限。任何席位无法存入都保留地面金币。
        let Some(after) = tx.query_row(
            "UPDATE character_progress SET gold=gold+?2 WHERE character_id=?1 AND gold+?2<=?3 RETURNING gold",
            params![id, quantity, i32::MAX],
            |r| r.get(0),
        ).optional()? else {
            return Ok(None);
        };
        (0, after)
    } else {
        let &(first, last, limit) = rules.slots.get(&index).context("item not registered")?;
        if quantity == 0 || quantity > limit {
            return Ok(None);
        }
        let mut chosen = None;
        for slot in first..=last {
            let original=tx.query_row(
                "SELECT item_id,additional FROM character_items WHERE character_id=?1 AND space=0 AND slot=?2",
                params![id,slot], |r| Ok((r.get::<_,u32>(0)?,r.get::<_,u32>(1)?)),
            ).optional()?;
            match original {
                Some((n, v)) if n == index && v <= limit - quantity => {
                    chosen = Some((slot, v + quantity));
                    break;
                }
                None if chosen.is_none() => chosen = Some((slot, quantity)),
                _ => {}
            }
        }
        let Some((slot, count)) = chosen else {
            return Ok(None);
        };
        tx.execute(
            "INSERT INTO character_items(character_id,space,slot,item_id,additional) VALUES(?1,0,?2,?3,?4)
             ON CONFLICT(character_id,space,slot) DO UPDATE SET additional=excluded.additional",
            params![id,slot,index,count],
        )?;
        (slot, count)
    };
    let list = ItemList {
        space: 0,
        cargo_capacity: None,
        items: vec![Item {
            slot,
            id: index,
            additional,
            ..Default::default()
        }],
    };
    let body = list.body(false)?;
    Ok(Some((
        slot,
        crate::town_presence::notification(UPDATE_ITEM_LIST, body),
    )))
}
