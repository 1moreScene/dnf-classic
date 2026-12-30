//! 复用 Citris60-Server 的怪物经验参考表、经验倍率、普通金币表和免费翻牌的金币计算。
mod buildings;
mod tower;
mod cards;
pub(super) mod loot;
pub(super) use cards::ClearCards;
use super::*;
use dnf_protocol::{
    dungeon::{GroundItem, MapMonster},
    inventory::{Item, ItemList, UPDATE_ITEM_LIST},
};
use dnf_pvf::{
    Archive, appearance::numbered_paths, monster::MonsterDocument as Doc, passive_object::relative,
};
use crate::db::{OptionalExtension, params};
use std::collections::BTreeMap;
use dnf_pvf::monster::drops::{DropChoices, MonsterDrops};

/// GameServices 按独立表、地图指定次数、怪物类型依次抽取。结果中零号仅代表独立金币。
fn monster_drops(
    script: &MonsterDrops,
    difficulty: u8,
    members: usize,
    count: i32,
    kind: u8,
    rng: &mut impl Rng,
    mut emit: impl FnMut(u32, u32) -> Result<()>,
) -> Result<()> {
    ensure!(
        difficulty < 4 && (1..=4).contains(&members),
        "invalid monster drop context"
    );
    for row in &script.independent {
        let trials = row.trials[members - 1];
        if row.item == 0 && row.choices.is_none() {
            if trials != 0 {
                emit(0, trials)?;
            }
            continue;
        }
        // 独立表先完成所有概率判定，再按成功次数抽列表。两类随机数不可交错。
        let mut successes = 0;
        for _ in 0..trials {
            if successes >= row.limit {
                break;
            }
            if rng.random_range(0..1_000_000u32) < row.probability[usize::from(difficulty)] {
                successes += 1;
            }
        }
        let total = row.choices.as_ref().map_or(0, DropChoices::total);
        for _ in 0..successes {
            let item = match &row.choices {
                None => row.item,
                Some(table) => table
                    .select(rng.random_range(0..total))
                    .context("invalid drop weight")?,
            };
            if item != 0 {
                emit(item, 1)?;
            }
        }
    }
    let mut roll = |table: &DropChoices| -> Result<()> {
        let (bound, table) = script
            .specific
            .as_ref()
            .map_or((10001, table), |(n, t)| (*n, t));
        if let Some(id) = table.select(rng.random_range(0..u64::from(bound)))
            && id != 0
        {
            emit(id, 1)?;
        }
        Ok(())
    };
    for _ in 0..count {
        roll(&script.items)?;
    }
    match kind {
        0 => Ok(()),
        1 => roll(&script.common_champion),
        2 => roll(&script.super_champion),
        3 => roll(&script.boss),
        _ => anyhow::bail!("invalid monster type {kind}"),
    }
}

// CharacterStore.Experience.cs 的 monster_reward_ref，从第一级开始。
const EXPERIENCE: [u32; 99] = [
    30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160, 170, 185, 201, 218, 235, 253,
    271, 290, 310, 330, 351, 372, 394, 417, 440, 464, 488, 513, 539, 565, 592, 619, 647, 676, 705,
    735, 765, 796, 828, 860, 893, 926, 960, 995, 1030, 1066, 1102, 1139, 1177, 1215, 1254, 1293,
    1333, 1374, 1415, 1457, 1499, 1542, 1586, 1630, 1675, 1720, 1766, 1813, 1860, 1908, 1956, 2005,
    2055, 2105, 2156, 2207, 2259, 2312, 2365, 2419, 2473, 2528, 2584, 2640, 2697, 2754, 2812, 2871,
    2930, 2990, 3050, 3111, 3173, 3235, 3298, 3361, 3425, 3490, 3555,
];

use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct RewardRules {
    amplify: Arc<dnf_pvf::equipment::AmplifyItem>,
    server: Arc<Doc>,
    monster: Arc<Doc>,
    world: Arc<Doc>,
    world_rows: BTreeMap<u8, Arc<DropChoices>>,
    pub(super) routing: BTreeMap<u32, loot::Routing>,
    object: Arc<Doc>,
    buildings: buildings::Buildings,
    common: Arc<Doc>,
    clear: Arc<Doc>,
    rank: Arc<Doc>,
    mobs: Arc<BTreeMap<u32, String>>,
    apcs: Arc<BTreeMap<u32,String>>,
    items: Arc<BTreeMap<u32, String>>,
    pub(super) slots: BTreeMap<u32, (dnf_game::inventory::Destination, i64, Option<i32>)>,
}
pub(super) struct Settlement {
    pub unlocked: u8,
    pub result: Vec<u8>,
    pub reward: dnf_protocol::dungeon::ClearReward,
    pub gold: u32,
    pub(super) paid_max: u32,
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
#[cfg(test)]
/// 固定概率两端，检查人数列、难度列、上限、独立金币、嵌套列表与精英额外一次。
#[test]
fn mob_drop_trials() -> Result<()> {
    use rand::{SeedableRng, rngs::StdRng};
    let doc = Doc::parse(
        b"[item] 12 10001 [/item]
        [common champion drop item] 13 10001 [/common champion drop item]
        [super champion drop item] 14 10001 [/super champion drop item]
        [independent drop]
        0 0 0 0 0 20 30 40 50 0 0
        0 0 1000000 0 0 1 2 3 4 2 1 [list] 15 1 [/list]
        16 1000000 0 0 0 1 1 1 1 1 0 [/independent drop]",
    )?;
    let drops = doc.drops()?;
    let mut rng = StdRng::seed_from_u64(1);
    let mut run = |script: &MonsterDrops, d, n, count, k| -> Result<Vec<_>> {
        let mut out = Vec::new();
        monster_drops(script, d, n, count, k, &mut rng, |id, qty| {
            out.push((id, qty));
            Ok(())
        })?;
        Ok(out)
    };
    assert_eq!(run(&drops, 0, 1, 0, 1)?, [(0, 20), (16, 1), (13, 1)]);
    assert_eq!(
        run(&drops, 1, 4, 1, 2)?,
        [(0, 50), (15, 1), (15, 1), (12, 1), (14, 1)]
    );
    assert_eq!(run(&drops, 2, 3, 0, 0)?, [(0, 40)]);
    assert!(run(&drops, 0, 0, 0, 0).is_err());
    assert!(run(&drops, 4, 1, 0, 0).is_err());
    let special = Doc::parse(b"[specific gen rate item] 1 17 1 [item] 12 10001")?.drops()?;
    assert_eq!(run(&special, 0, 1, 1, 3)?, [(17, 1), (17, 1)]);
    Ok(())
}

/// 参考服的 A66BaseExperiencePenalty 以怪物减角色计算等级差。
pub(super) fn penalty(hero: u8, mob: u8) -> f64 {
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
            amplify: Arc::new(dnf_pvf::equipment::AmplifyItem::load(pvf)?),
            server: Arc::new(read("etc/serverparameter.etc")?),
            world: Arc::new(read("etc/worlddrop.etc")?),
            world_rows: BTreeMap::new(),
            routing: BTreeMap::new(),
            monster: Arc::new(read("etc/itemdropinfo_monseter.etc")?),
            object: Arc::new(read("etc/itemdropinfo_object.etc")?),
            buildings: buildings::Buildings {equipment:Arc::new(numbered_paths(&pvf.read("equipment/equipment.lst")?)?),..Default::default()},
            common: Arc::new(read("etc/itemdropinfo_common.etc")?),
            clear: Arc::new(read("etc/itemdropinfo_clearreward.etc")?),
            rank: Arc::new(if pvf.find("etc/ranksysteminfo.etc").is_ok() {
                read("etc/ranksysteminfo.etc")?
            } else {
                Doc::parse(include_bytes!("../../../../config/rank_system.etc"))?
            }),
            mobs: Arc::new(Doc::paths(pvf)?),
            apcs: Arc::new(numbered_paths(&pvf.read("aicharacter/aicharacter.lst")?)?),
            items: Arc::new(numbered_paths(&pvf.read("stackable/stackable.lst")?)?),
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
            * rate(&self.server, "[dungeon difficulty exp bonusrate]", usize::from(entry.difficulty()))?
            * f64::from(entry.script().experience_increasing_point.unwrap_or(1.));
        if let Some(m) = monster {
            exp *= rate(&self.server, "[monster exp bonusrate]", 0)?
                * rate(
                    &self.server,
                    "[drop bonusrate of monster kind]",
                    m.role().into(),
                )?;
            if !m.is_apc() && named_monster(m.monster_index) {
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
    /// 读取 STK 的库存空间、期限、堆叠限制和分配规则。
    pub(super) fn register(&mut self, pvf: &Archive, index: u32) -> Result<bool> {
        if let Some((_, end, _)) = self.slots.get(&index) {
            return Ok(*end == 0 || *end > crate::avatar::now()?);
        }
        let Some(name) = self.items.get(&index) else {
            return Ok(false);
        };
        let path = relative("stackable/stackable.lst", name)?;
        let fields = dnf_pvf::equipment::ItemFields::parse(&pvf.read(&path)?)?;
        let item = dnf_pvf::equipment::Stackable::read(path, &fields)?;
        let mut dest = dnf_game::inventory::stackable_destination(&item)?;
        self.routing
            .insert(index, loot::Routing::read(&fields, true, dest.space));
        // PartyLootRules.IsQuickConsumableSlotRule 只允许消耗品补快捷堆。
        if dest.slots.start != 41 {
            dest.extra_stacks = None;
        }
        let end = crate::avatar::absolute_deadline(item.expiration_date, 0);
        self.slots.insert(
            index,
            (
                dest,
                end,
                item.period_days,
            ),
        );
        Ok(end == 0 || end > crate::avatar::now()?)
    }
    /// 普通表、MOB 独立表、指定表、类型和世界掉落共用地面 UID 与实例登记。
    #[cfg(test)]
    pub fn drops(
        &mut self,
        pvf: &Archive,
        m: &MapMonster,
        entry: &DungeonEntry,
        counts: [i32; 2],
        members: usize,
        next: &mut u16,
    ) -> Result<Vec<GroundItem>> {
        self.room_drops(pvf, m, entry, counts, members, next, 0)
    }

    /// 深渊组尾只替换专属掉落次数，普通掉落和世界掉落仍执行一次。
    pub fn room_drops(
        &mut self,
        pvf: &Archive,
        m: &MapMonster,
        entry: &DungeonEntry,
        [random, specific]: [i32; 2],
        members: usize,
        next: &mut u16,
        grade: u8,
    ) -> Result<Vec<GroundItem>> {
        let dungeon_level = entry
            .script()
            .basis_level
            .context("missing dungeon level")?;
        let difficulty = entry.difficulty();
        ensure!((1..=4).contains(&members), "invalid party size");
        let mut rng = rand::rng();
        let mut out = Vec::new();
        for _ in 0..random {
            self.random_drops(
                pvf,
                m,
                dungeon_level,
                difficulty,
                members,
                &mut rng,
                &mut out,
            )?;
        }
        let (path, doc) = if m.is_apc() {
            let path = dnf_pvf::passive_object::relative(
                "aicharacter/aicharacter.lst",
                self.apcs
                    .get(&u32::from(m.monster_index))
                    .context("unregistered APC")?,
            )?;
            let doc = Doc::parse(&pvf.read(&path)?)?;
            (path, doc)
        } else {
            Doc::load(pvf, &self.mobs, m.monster_index)?
        };
        // GameServices.GenerateMonsterDrops 总是先抽独立表。深渊与普通 APC 不抽 MOB 指定表。
        let ordinary = m.prefix == 0 && !m.is_apc();
        monster_drops(
            &doc.drops().with_context(|| path)?,
            difficulty,
            members,
            if ordinary { specific } else { 0 },
            if ordinary { m.role() } else { 0 },
            &mut rng,
            |id, amount| {
                out.push((id, amount));
                Ok(())
            },
        )?;
        if m.prefix != 0
            && specific > 0
            && !doc
                .get("[hell monster]")
                .is_some_and(|v| v.integer(0).is_ok_and(|n| n != 0))
        {
            self.hell_drops(
                pvf,
                dungeon_level,
                difficulty,
                grade,
                specific,
                &mut rng,
                &mut out,
            )?;
        }
        if let Some(id) = self.world_drop(pvf, m.monster_level, &mut rng)? {
            out.push((id, 1));
        }
        self.instantiate(pvf, m.monster_level, out, next, &mut rng)
    }
    /// BuildPlayResult、CalculateCitrisBaseClearExp 及 BuildClearReward，空席位没有翻牌内容。
    pub(super) fn settle(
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
        let mut unlocked = u8::from(entry.difficulty() == 0);
        let mut bonus = 0.;
        // 此版 rank_system.etc 的四行时间加分全部为零。
        for i in 0..grades.values.len() {
            let grade = grades.integer(i)? as u8;
            if score >= grade {
                rank = grade;
                // DungeonPermissionRules.UnlockedDungeonDifficulty 的 B、S 分档复用经验表索引。
                match entry.difficulty() {
                    1 if i <= 4 => unlocked = 2,
                    2 if i <= 2 => unlocked = 3,
                    _ => {}
                }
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
            unlocked,
            result,
            reward,
            gold,
            paid_max: ((mid / 2. / members as f64 * mult).floor() * f64::from(100 + spread) / 100.).floor() as u32,
        })
    }
}

/// 掉落、手动丢弃后的拾取与翻牌共用事务快照。快捷格即使不能补堆，仍计入携带量。
pub(super) fn ground_plan(
    db: &crate::db::Connection,
    id: i64,
    dest: &dnf_game::inventory::Destination,
    template: &Item,
    quantity: u32,
    look: u32,
    end: i64,
) -> Result<Option<Vec<Item>>> {
    let mut query = db.prepare(
        "SELECT space,slot,item_id,additional,attribute,durability,sealed,enchant,enhance_type,
                enhance_value,avatar_sockets,look,expires_at FROM character_items
         WHERE character_id=?1 AND space=?2 AND ((slot>=?3 AND slot<?4) OR item_id=?5)"
    )?;
    let mut rows = query.query(params![id, dest.space, dest.slots.start, dest.slots.end, template.id])?;
    let mut current = BTreeMap::new();
    let mut blocked = std::collections::BTreeSet::new();
    let now = crate::avatar::now()?;
    while let Some(row) = rows.next()? {
        let mut item = crate::player_store::inventory_item(row)?;
        if item.id == template.id {
            let expires = row.get::<_, i64>(12)?;
            if expires != 0 && expires <= now {
                // 到期行尚占物理槽位，但已不属于随身库存。
                item.id = u32::MAX;
            } else if expires != end || row.get::<_, u32>(11)? != look {
                blocked.insert(item.slot);
            }
        }
        current.insert(item.slot, item);
    }
    dnf_game::inventory::try_plan_with_merge(dest, template, quantity, &current, |slot| {
        Ok(!blocked.contains(&slot) && !crate::item_attr::locked(db, id, dest.space, slot)?)
    })
}

/// 在调用者的事务或容量试写保存点内写入金币、装备或堆叠物品。
pub(super) fn grant_item(
    tx: &crate::db::Connection,
    id: i64,
    rules: &RewardRules,
    index: u32,
    quantity: u32,
) -> Result<Option<(u16, Frame)>> {
    grant_instance(tx, id, rules, index, quantity, 0, 0)
}

/// 地面物品通知已包含异次元类型和值，拾取及队伍试投时均不得重新抽取。
pub(super) fn grant_instance(
    tx: &crate::db::Connection,
    id: i64,
    rules: &RewardRules,
    index: u32,
    quantity: u32,
    enhance: u8,
    value: u16,
) -> Result<Option<(u16, Frame)>> {
    plan_instance(tx,id,rules,index,quantity,enhance,value,true)
}

/// 掷骰与实际发放复用完全相同的槽位、锁定和合堆规则。金币始终直接分配。
pub(super) fn plan_instance(
    tx: &crate::db::Connection, id:i64, rules:&RewardRules, index:u32,
    quantity:u32, enhance:u8, value:u16, write:bool,
) -> Result<Option<(u16,Frame)>> {
    // 预分配装备的 additional 是品级种子，不能当成堆叠数量。
    if let Some(&(durability, sealed)) = rules.buildings.selected.get(&index) {
        let space = rules.routing[&index].space;
        let slots = if space == 7 {
            140u16..189
        } else {
            dnf_protocol::inventory::EQUIPMENT_SLOTS
        };
        let occupied=tx.prepare_cached("SELECT slot FROM character_items WHERE character_id=?1 AND space=?2 AND slot>=?3 AND slot<?4")?
            .query_map(params![id,space,slots.start,slots.end],|r|r.get::<_,u16>(0))?
            .collect::<crate::db::Result<std::collections::BTreeSet<_>>>()?;
        if let Some(slot)=slots.into_iter().find(|slot|!occupied.contains(slot)) {
            if write {
                tx.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional,durability,sealed,enhance_type,enhance_value) VALUES(?1,?7,?2,?3,?4,?5,?6,?8,?9)",
                    params![id,slot,index,quantity,durability,sealed,space,enhance,value])?;
            }
                let body=ItemList{space,cargo_capacity:None,items:vec![Item{slot,id:index,additional:quantity,durability,sealed:u8::from(sealed),enhance_type:enhance,enhance_value:value,..Default::default()}]}.body(false)?;
                return Ok(Some((slot,crate::town_presence::notification(UPDATE_ITEM_LIST,body))));
        }
        return Ok(None);
    }
    let items = if index == 0 {
        // CharacterStore.AddPartyGold 使用有符号上限。任何席位无法存入都保留地面金币。
        let Some(after) = tx.update_value(
            "UPDATE character_progress SET gold=gold+?2 WHERE character_id=?1 AND gold+?2<=?3",
            params![id, quantity, i32::MAX],
            "SELECT gold FROM character_progress WHERE character_id=?1", id, |r| r.get(0),
        ).optional()? else {
            return Ok(None);
        };
        vec![Item {
            slot: 0,
            id: index,
            additional: after,
            ..Default::default()
        }]
    } else {
        let (dest, absolute, days) = rules.slots.get(&index).context("item not registered")?;
        let acquired = crate::avatar::now()?;
        let end = &crate::avatar::stack_expiry(*days, acquired, *absolute)?;
        if quantity == 0 || (*end != 0 && *end <= crate::avatar::now()?) {
            return Ok(None);
        }
        let template = Item {
            id: index,
            ..Default::default()
        };
        let Some(plan) = ground_plan(tx, id, dest, &template, quantity, 0, *end)? else {
            return Ok(None);
        };
        for item in plan.iter().filter(|_|write) {
            tx.execute(
                "INSERT INTO character_items(character_id,space,slot,item_id,additional,expires_at,acquired_at) VALUES(?1,?7,?2,?3,?4,?5,?6)
                 ON CONFLICT(character_id,space,slot) DO UPDATE SET additional=excluded.additional",
                params![id, item.slot, index, item.additional, end, acquired, dest.space],
            )?;
        }
        plan
    };
    let slot = items[0].slot;
    let space = rules.routing.get(&index).map_or(0, |r| r.space);
    let body = ItemList {
        space,
        cargo_capacity: None,
        items,
    }
    .body(false)?;
    Ok(Some((
        slot,
        crate::town_presence::notification(UPDATE_ITEM_LIST, body),
    )))
}
