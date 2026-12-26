//! Citris60-Server DropRules.Random、WorldDrop、Add 和 PartyPickupHandlers。
use super::*;
use dnf_pvf::equipment::{ItemFields, TYPES};

#[derive(Clone, Copy)]
pub(in crate::dungeon) struct Routing {
    pub space: u8,
    choice: bool,
    roll: bool,
}
impl Routing {
    /// 直接拾取、默认掷骰和窗口选择在抽取后复用同一份脚本字段。
    pub(in crate::dungeon) fn read(fields: &ItemFields, stack: bool, space: u8) -> Self {
        Self {
            space,
            choice: fields.loot_choice(),
            roll: !stack || fields.number("[rarity]").unwrap_or_default() > 0,
        }
    }
    /// 只有选择物品读取请求中的分配标记。
    pub(in crate::dungeon) fn roll(self, requested: bool) -> bool {
        if self.choice { requested } else { self.roll }
    }
}
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Category {
    Stackable,
    Equipment,
    Recipe,
    Artifact,
    Character,
}
pub(super) struct Candidate {
    pub id: u32,
    pub weight: u64,
    grade: i32,
    rarity: i32,
    kind: Category,
    pub end: i64,
}
impl Candidate {
    /// 只保留可生成的 STK、普通 EQU 和三类宠物装备。
    pub fn read(id: u32, stack: bool, f: &ItemFields) -> Option<Self> {
        let weight = f.number("[creation rate]")?;
        if weight <= 0 {
            return None;
        }
        let kind = if stack {
            if f.value("[stackable type]") == "[recipe]" {
                Category::Recipe
            } else {
                Category::Stackable
            }
        } else {
            match TYPES
                .iter()
                .position(|v| *v == f.value("[equipment type]"))?
            {
                9..=18 => Category::Character,
                20..=22 => Category::Artifact,
                _ => return None,
            }
        };
        Some(Self {
            id,
            weight: weight as u64,
            kind,
            grade: f.number("[grade]").unwrap_or_default(),
            rarity: f.number("[rarity]").unwrap_or_default(),
            end: crate::avatar::absolute_deadline(f.number("[expiration date]"), 0),
        })
    }
    /// 生成区间左闭右开。配方也属于堆叠物品，宠物装备也属于非堆叠物品。
    pub fn matches(&self, category: Category, rarity: i32, range: std::ops::Range<i32>) -> bool {
        self.rarity == rarity
            && range.contains(&self.grade)
            && (self.kind == category
                || matches!(
                    (category, self.kind),
                    (Category::Stackable, Category::Recipe)
                        | (
                            Category::Equipment,
                            Category::Character | Category::Artifact
                        )
                ))
    }
}
impl RewardRules {
    /// HellDropTable.Roll 先取千分概率，再按难度档的六个累计阈值确定稀有度。
    pub(super) fn hell_drops(
        &mut self,
        pvf: &Archive,
        level: i32,
        difficulty: u8,
        grade: u8,
        trials: i32,
        rng: &mut impl Rng,
        out: &mut Vec<(u32, u32)>,
    ) -> Result<()> {
        let t = Doc::parse(&pvf.read("etc/itemdropinfo_monster_hell.etc")?)?;
        let p = t.field("[dungeon difficulty drop prob]")?;
        ensure!(
            p.values.len() == usize::try_from(t.field("[drop prob count]")?.integer(0)?)? * 6
                && difficulty < 4,
            "invalid hell probabilities"
        );
        let Some(i) = (0..p.values.len()).step_by(6).find(|&i| {
            p.integer(i).is_ok_and(|a| a <= level) && p.integer(i + 1).is_ok_and(|b| level <= b)
        }) else {
            return Ok(());
        };
        let chance = p.integer(i + 2 + usize::from(difficulty))?;
        let b = t.field("[item drop ref table]")?;
        let Some(j) = (0..b.values.len())
            .step_by(3)
            .find(|&i| b.integer(i).ok() == Some(level))
        else {
            return Ok(());
        };
        let range = [b.integer(j + 1)?, b.integer(j + 2)?];
        let q = t.field("[basis of rarity dicision]")?;
        ensure!(
            grade > 0 && i32::from(grade) <= q.integer(0)?,
            "bad hell grade"
        );
        for _ in 0..trials {
            if rng.random_range(1..=1000) > chance {
                continue;
            }
            let roll = rng.random_range(1..=10000);
            for k in 0..6 {
                if roll <= q.integer(1 + usize::from(grade - 1) * 6 + k)? {
                    if let Some(id) = self.generated_with(
                        pvf,
                        level,
                        k as i32,
                        range,
                        Category::Equipment,
                        |total| rng.random_range(1..=total),
                    )? {
                        out.push((id, 1));
                    }
                    break;
                }
            }
        }
        Ok(())
    }
    /// 概率用地下城等级，金额和装备等级区间用死亡对象等级。每个类别独立抽取。
    pub(super) fn random_drops(
        &mut self,
        pvf: &Archive,
        m: &MapMonster,
        basis: i32,
        difficulty: u8,
        members: usize,
        rng: &mut impl Rng,
        out: &mut Vec<(u32, u32)>,
    ) -> Result<()> {
        let t = &self.monster;
        let prob = t.field("[drop prob]")?;
        let Some(i) = (0..prob.values.len()).step_by(7).find(|&i| {
            prob.integer(i).is_ok_and(|v| v <= basis)
                && prob.integer(i + 1).is_ok_and(|v| v >= basis)
        }) else {
            return Ok(());
        };
        let chance = |k: usize| -> Result<f64> {
            Ok(f64::from(prob.integer(i + 2 + k)?)
                * rate(
                    t,
                    "[monster type drop bonusrate]",
                    4 * k + usize::from(m.role()),
                )?
                * rate(
                    t,
                    "[dungeon difficulty drop bonusrate]",
                    4 * k + usize::from(difficulty),
                )?
                * rate(t, "[party member drop bonusrate]", 4 * k + members - 1)?)
        };
        if f64::from(rng.random_range(0..=10000)) < chance(0)? {
            let (base, spread) = self.gold(m.monster_level)?;
            out.push((
                0,
                (base + base * rng.random_range(-spread..=spread) / 100).max(1) as u32,
            ));
        }
        let level = i32::from(m.monster_level);
        let band = t.field("[item drop ref table]")?;
        let Some(j) = (0..band.values.len())
            .step_by(3)
            .find(|&j| band.integer(j).ok() == Some(level))
        else {
            return Ok(());
        };
        let range = [band.integer(j + 1)?, band.integer(j + 2)?];
        let rates = [chance(1)?, chance(2)?, chance(3)?, chance(4)?];
        for (k, category) in [
            Category::Stackable,
            Category::Equipment,
            Category::Recipe,
            Category::Artifact,
        ]
        .into_iter()
        .enumerate()
        {
            if rates[k] <= 0. || f64::from(rng.random_range(0..=10000)) > rates[k] {
                continue;
            }
            let rarity = self.monster.field("[basis of rarity dicision]")?;
            let roll = rng.random_range(0..=10000);
            for n in 0..6 {
                if roll <= rarity.integer(6 * k + n)? {
                    if let Some(id) = self.generated(pvf, level, n as i32, range, category, rng)? {
                        out.push((id, 1));
                    }
                    break;
                }
            }
        }
        Ok(())
    }

    /// 表中第二列在参考服载入末尾被有效权重和覆盖。按等级缓存过滤后的行。
    pub(super) fn world_drop(
        &mut self,
        pvf: &Archive,
        level: u8,
        rng: &mut impl Rng,
    ) -> Result<Option<u32>> {
        if !self.world_rows.contains_key(&level) {
            let row = self.world.field("[world drop]")?;
            let mut choices = DropChoices::default();
            let mut i = 0;
            while i < row.values.len() {
                let matches = row.integer(i)? == i32::from(level);
                row.integer(i + 1)?;
                i += 2;
                while row.integer(i)? != -1 {
                    if matches {
                        choices
                            .0
                            .push((row.integer(i)?.try_into()?, row.integer(i + 1)?.try_into()?));
                    }
                    i += 2;
                }
                i += 1;
                if matches {
                    break;
                }
            }
            let mut valid = DropChoices::default();
            for (id, w) in choices.0 {
                if w > 0 && self.available(pvf, id)? {
                    valid.0.push((id, w));
                }
            }
            self.world_rows.insert(level, Arc::new(valid));
        }
        let row = &self.world_rows[&level];
        let total = row.total();
        if total == 0 || rng.random_range(0..=100000u64) > total {
            return Ok(None);
        }
        Ok(row.select(rng.random_range(0..=total)))
    }
    /// 按 LST 分类登记，未定义或已过期的物品不占用地面编号。
    fn available(&mut self, pvf: &Archive, id: u32) -> Result<bool> {
        if self.items.contains_key(&id) {
            return self.register(pvf, id);
        }
        if self.buildings.selected.contains_key(&id) {
            return Ok(true);
        }
        let Some(name) = self.buildings.equipment.get(&id) else {
            return Ok(false);
        };
        let fields = ItemFields::parse(&pvf.read(&relative("equipment/equipment.lst", name)?)?)?;
        let end = crate::avatar::absolute_deadline(fields.number("[expiration date]"), 0);
        if (end != 0 && end <= crate::avatar::now()?)
            || !matches!(
                TYPES
                    .iter()
                    .position(|v| *v == fields.value("[equipment type]")),
                Some(9..=18 | 20..=22)
            )
        {
            return Ok(false);
        }
        self.register_equipment(pvf, id, name.clone())?;
        Ok(true)
    }
    /// 项目掉落规则。非空选项的合计权重对应未净化，具体属性留到命令 217 才抽。
    /// 同版参考服务端只写零，原版的初次生成概率尚未证实。
    pub(super) fn drop_option(&self, index: u32, rng: &mut impl Rng) -> u8 {
        if !self.buildings.eligible.contains(&index) {
            return 0;
        }
        let total = self.amplify.options.iter().map(|row| row.1).sum::<u32>();
        let mut draw = rng.random_range(0..total);
        for &(kind, weight, _) in &self.amplify.options {
            if draw < weight {
                return if kind == 0 {
                    0
                } else {
                    dnf_game::inventory::UNPURIFIED
                };
            }
            draw -= weight;
        }
        unreachable!("validated amplifyitem.etc weights")
    }

    /// 品级种子、金币袋金额及耐久在通知 38 前确定，拾取不重抽。
    pub(in crate::dungeon) fn instantiate(
        &mut self,
        pvf: &Archive,
        level: u8,
        items: Vec<(u32, u32)>,
        next: &mut u16,
        rng: &mut impl Rng,
    ) -> Result<Vec<GroundItem>> {
        let mut result = Vec::new();
        for (index, amount) in items {
            if result.len() == usize::from(u8::MAX) {
                break;
            }
            if index != 0 && !self.available(pvf, index)? {
                continue;
            }
            let (additional, durability) = if index == 1199 {
                let (base, _) = self.gold(level)?;
                (
                    (i64::from(base) * rng.random_range(300..=500) / 100)
                        .clamp(50, i64::from(i32::MAX)) as u32,
                    0,
                )
            } else if let Some(&(durability, _)) = self.buildings.selected.get(&index) {
                (
                    crate::item_attr::new_equipment_quality_seed(rng),
                    durability,
                )
            } else {
                (amount, 0)
            };
            *next = next
                .checked_add(1)
                .filter(|&v| v < u16::MAX)
                .context("ground UID overflow")?;
            result.push(GroundItem {
                uid: *next,
                index,
                additional,
                durability,
                enhance: self.drop_option(index, rng),
                value: 0,
                owner: u16::MAX,
            });
        }
        Ok(result)
    }
}

/// 同一地面装备经入包及库存通知后保留未净化标记或已赋予属性。
#[test]
fn ground_amplification() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut rules = RewardRules::load(&pvf)?;
    let db = crate::db::Connection::open_in_memory()?;
    db.execute_batch("CREATE TABLE characters(character_id INTEGER PRIMARY KEY); INSERT INTO characters VALUES(1);")?;
    crate::player_store::schema(&db)?;
    assert!(rules.available(&pvf, 27106)?);
    use rand::{SeedableRng, rngs::StdRng};
    let mut rng = StdRng::seed_from_u64(217);
    let mut next = 0;
    let batch = rules.instantiate(&pvf, 55, vec![(27106, 1); 128], &mut next, &mut rng)?;
    assert!(batch.iter().all(|i| i.durability == 35 && i.value == 0 && matches!(i.enhance, 0 | 128)));
    assert!(batch.iter().any(|i| i.enhance == 128));
    assert!(batch.iter().any(|i| i.enhance == 0));
    let low = rules.instantiate(&pvf, 55, vec![(27000, 1); 128], &mut next, &mut rng)?;
    assert!(low.iter().all(|i| i.enhance == 0));
    for (kind, value) in [(128u8, 0u16), (1, 300)] {
        let (slot, frame) =
            super::grant_instance(&db, 1, &rules, 27106, 721, kind, value)?.unwrap();
        let saved=db.query_row("SELECT enhance_type,enhance_value FROM character_items WHERE character_id=1 AND space=0 AND slot=?1",[slot],|r|Ok((r.get(0)?,r.get(1)?)))?;
        assert_eq!(saved, (kind, value));
        let list = dnf_protocol::inventory::ItemList::parse(&frame.body, false)?;
        let item = &list.items[0];
        assert_eq!(
            (item.slot, item.enhance_type, item.enhance_value),
            (slot, kind, value)
        );
    }
    Ok(())
}

/// 同版五列普通表、世界表和指定 EQU 在同一套物品登记与 UID 分配上汇合。
#[test]
fn dungeon_loot_tables() -> Result<()> {
    use rand::{SeedableRng, rngs::StdRng};
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut rules = RewardRules::load(&pvf)?;
    let mut rng = StdRng::seed_from_u64(38);
    let mut found = [false; 4];
    let mut next = 0;
    for level in 1..=60 {
        let m = MapMonster {
            prefix: 0,
            list_index: 0,
            monster_unique_id: 1,
            monster_index: 1,
            monster_level: level,
            monster_type: 3,
            is_box_monster: 0,
            box_index: 0,
        };
        let mut items = vec![];
        for _ in 0..120 {
            rules.random_drops(&pvf, &m, level.into(), 0, 4, &mut rng, &mut items)?;
            if let Some(id) = rules.world_drop(&pvf, level, &mut rng)? {
                items.push((id, 1));
                found[3] = true;
            }
        }
        let rows = rules.instantiate(&pvf, level, items, &mut next, &mut rng)?;
        for item in rows {
            if item.is_gold() {
                found[0] = true;
                assert!(item.additional > 0);
            } else if let Some(&(durability, _)) = rules.buildings.selected.get(&item.index) {
                found[1] = true;
                assert_eq!(durability, item.durability);
            } else {
                assert!(rules.slots.contains_key(&item.index));
                found[2] = true;
            }
        }
    }
    assert_eq!(found, [true; 4]);
    Ok(())
}

/// 深渊专属表按地城等级和难度抽取，不能把派对 A/B/C 当作普通至王者的列号。
#[test]
fn hell_party_equipment() -> Result<()> {
    use rand::{SeedableRng, rngs::StdRng};
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut rules = RewardRules::load(&pvf)?;
    let mut rng = StdRng::seed_from_u64(38);
    let mut items = Vec::new();
    rules.hell_drops(&pvf, 18, 3, 1, 80, &mut rng, &mut items)?;
    assert!(items.is_empty());
    for grade in 1..=3 {
        let before = items.len();
        rules.hell_drops(&pvf, 23, 3, grade, 80, &mut rng, &mut items)?;
        assert!(items.len() > before);
    }
    let mut next = 0;
    let rows = rules.instantiate(&pvf, 23, items, &mut next, &mut rng)?;
    assert!(!rows.is_empty());
    for row in rows {
        let name = &rules.buildings.equipment[&row.index];
        let path = relative("equipment/equipment.lst", name)?;
        let fields = ItemFields::parse(&pvf.read(&path)?)?;
        assert!((17..26).contains(&fields.number("[grade]").unwrap()));
        assert!(fields.number("[creation rate]").is_some_and(|n| n > 0));
        assert_eq!(rules.buildings.selected[&row.index].0, row.durability);
    }
    Ok(())
}
