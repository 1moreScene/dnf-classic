//! Citris60-Server DropRules.Buildings 与 prepareObjectDrops。只在首次进图时抽取。
use super::*;
use dnf_protocol::dungeon::{MapCreateInfo, MapItem};
use dnf_pvf::{equipment::ItemFields, town::dungeon_map::SpecialObjectContent};

type EquipmentPool = std::sync::Arc<[loot::Candidate]>;
type PoolKey = (String, u32, u32);

#[derive(Clone, Default)]
pub(super) struct Buildings {
    pub(super) equipment: Arc<BTreeMap<u32, String>>,
    pub(super) pool: Option<EquipmentPool>,
    pub(super) eligible: std::collections::BTreeSet<u32>,
    pub(super) selected: BTreeMap<u32, (u16, bool)>,
}

impl RewardRules {
    /// 场景掉落和两排通关牌共用装备的耐久及封装规则。
    pub(super) fn register_equipment(
        &mut self,
        pvf: &Archive,
        index: u32,
        name: String,
    ) -> Result<u16> {
        let fields = ItemFields::parse(&pvf.read(&relative("equipment/equipment.lst", &name)?)?)?;
        let durability = fields
            .number("[durability]")
            .unwrap_or_default()
            .try_into()?;
        let space = if dnf_pvf::equipment::TYPES[20..].contains(&fields.value("[equipment type]")) {
            7
        } else {
            0
        };
        self.routing
            .insert(index, loot::Routing::read(&fields, false, space));
        if self.amplify.eligible(&fields) {
            self.buildings.eligible.insert(index);
        }
        self.buildings.selected.insert(
            index,
            (
                durability,
                matches!(
                    fields.value("[attach type]"),
                    "[sealing]" | "[sealing trade]"
                ),
            ),
        );
        Ok(durability)
    }
    /// 只在普通表首次抽到装备时建立带权索引，同一挑战的所有房间共用。
    pub(super) fn object_equipment(
        &mut self,
        pvf: &Archive,
        level: i32,
        rarity: i32,
        range: [i32; 2],
        rng: &mut impl Rng,
    ) -> Result<Option<u32>> {
        self.generated(pvf, level, rarity, range, loot::Category::Character, rng)
    }

    /// 普通怪物、破坏物和翻牌共用生成权重。只有翻牌必须排除宠物装备。
    pub(super) fn generated(
        &mut self,
        pvf: &Archive,
        level: i32,
        rarity: i32,
        range: [i32; 2],
        category: loot::Category,
        rng: &mut impl Rng,
    ) -> Result<Option<u32>> {
        self.generated_with(pvf, level, rarity, range, category, |total| rng.random_range(0..=total))
    }

    /// 加载 PVF 时预热装备候选表，避免首次击杀或首张翻牌持锁扫描全部 LST。
    pub(crate) fn prepare_candidates(&mut self,pvf:&Archive)->Result<()>{
        if self.buildings.pool.is_none() {
            // 使用 PVF 树标识隔离版本，掉落实例、UID 与随机数仍归各次挑战所有。
            static POOLS: std::sync::LazyLock<std::sync::Mutex<BTreeMap<PoolKey, EquipmentPool>>> =
                std::sync::LazyLock::new(Default::default);
            let key = (
                pvf.header.guid.clone(),
                pvf.header.version,
                pvf.header.tree_crc32,
            );
            let mut pools = POOLS
                .lock()
                .map_err(|_| anyhow::anyhow!("equipment pool lock"))?;
            if let Some(rows) = pools.get(&key) {
                self.buildings.pool = Some(rows.clone());
            } else {
                let mut rows = Vec::new();
                for (list, paths, stack) in [
                    ("stackable/stackable.lst", &self.items, true),
                    ("equipment/equipment.lst", &self.buildings.equipment, false),
                ] {
                    for (&id, name) in paths.iter() {
                        let raw = pvf.read(&relative(list, name)?)?;
                        if !raw
                            .windows(b"[creation rate]".len())
                            .any(|v| v == b"[creation rate]")
                        {
                            continue;
                        }
                        let fields = ItemFields::parse(&raw)?;
                        if let Some(row) = loot::Candidate::read(id, stack, &fields) {
                            rows.push(row);
                        }
                    }
                }
                let rows: EquipmentPool = rows.into();
                pools.insert(key, rows.clone());
                self.buildings.pool = Some(rows);
            }
        }
        Ok(())
    }

    /// SelectGeneratedDrop 与 SelectDrop 共用候选和权重。调用者将各自原抽样区间换算为一基序号。
    pub(super) fn generated_with(
        &mut self,
        pvf: &Archive,
        level: i32,
        rarity: i32,
        range: [i32; 2],
        category: loot::Category,
        draw: impl FnOnce(u64) -> u64,
    ) -> Result<Option<u32>> {
        self.prepare_candidates(pvf)?;
        let now = crate::avatar::now()?;
        let choices = self
            .buildings
            .pool
            .as_deref()
            .unwrap_or_default()
            .iter()
            .filter(|row| {
                (row.end == 0 || row.end > now)
                    && row.matches(category, rarity, level - range[0]..level + range[1])
            });
        let total: u64 = choices.clone().map(|r| r.weight).sum();
        if total == 0 {
            return Ok(None);
        }
        let mut roll = draw(total);
        for row in choices {
            if roll <= row.weight {
                return Ok(Some(row.id));
            }
            roll -= row.weight;
        }
        Ok(None)
    }

    /// itemdropinfo_object.etc 当前版本只有金币和装备两列非零。金币用严格小于，装备含等号。
    fn object_random(
        &mut self,
        pvf: &Archive,
        level: i32,
        difficulty: u8,
        rng: &mut impl Rng,
        out: &mut Vec<(u32, u32)>,
    ) -> Result<()> {
        let table = &self.object;
        let prob = table.field("[drop prob]")?;
        for i in (0..prob.values.len()).step_by(7) {
            if !(prob.integer(i)?..=prob.integer(i + 1)?).contains(&level) {
                continue;
            }
            let chance = |category: usize| -> Result<f64> {
                Ok(f64::from(prob.integer(i + 2 + category)?)
                    * rate(table, "[monster type drop bonusrate]", category * 4)?
                    * rate(
                        table,
                        "[dungeon difficulty drop bonusrate]",
                        category * 4 + usize::from(difficulty),
                    )?)
            };
            if f64::from(rng.random_range(0..=10000)) < chance(0)? {
                let (base, spread) = self.gold(level.try_into()?)?;
                out.push((
                    0,
                    (base + base * rng.random_range(-spread..=spread) / 100).max(1) as u32,
                ));
            }
            let band = table.field("[item drop ref table]")?;
            let Some(row) = (0..band.values.len())
                .step_by(3)
                .find(|&j| band.integer(j).ok() == Some(level))
            else {
                break;
            };
            let range = [band.integer(row + 1)?, band.integer(row + 2)?];
            let chance = chance(2)?;
            if chance > 0. && f64::from(rng.random_range(0..=10000)) <= chance {
                let roll = rng.random_range(0..=10000);
                let rarity = table.field("[basis of rarity dicision]")?;
                for n in 0..6 {
                    if roll <= rarity.integer(6 + n)? {
                        if let Some(id) = self.generated(
                            pvf,
                            level,
                            n as i32,
                            range,
                            loot::Category::Equipment,
                            rng,
                        )? {
                            out.push((id, crate::item_attr::new_equipment_quality_seed(rng)));
                        }
                        break;
                    }
                }
            }
            break;
        }
        Ok(())
    }

    /// 绑定号只对含 item 的行增加，box_index 则对所有行增加。通知 29 直接带出已抽取的 UID。
    pub(in crate::dungeon) fn buildings(
        &mut self,
        pvf: &Archive,
        entry: &DungeonEntry,
        map: &dnf_pvf::town::dungeon_map::DungeonMap,
        data: &mut MapCreateInfo,
        uid: &mut u16,
        next: &mut u16,
        rng: &mut impl Rng,
    ) -> Result<()> {
        let script = entry.script();
        let mut binding = 0usize;
        for (row, object) in map.special_passive_objects.iter().enumerate() {
            let mut has_items = false;
            for action in &object.contents {
                let SpecialObjectContent::Entry {
                    kind,
                    parameters: [id, a, b, c, _],
                } = action
                else {
                    continue;
                };
                if kind == "[monster]"
                    && *c > 0
                    && *b >= 0
                    && (1..=200).contains(a)
                    && rng.random_range(0..=100) <= 100i64 * i64::from(*b) / i64::from(*c)
                    && self.mobs.contains_key(&(*id as u32))
                    && data.monsters.len() < usize::from(u8::MAX)
                {
                    data.monsters.push(MapMonster {
                        prefix: 0,
                        list_index: data.monsters.len().try_into()?,
                        monster_unique_id: *uid,
                        monster_index: (*id).try_into()?,
                        monster_level: (*a).try_into()?,
                        monster_type: 0,
                        is_box_monster: 1,
                        box_index: row.try_into()?,
                    });
                    *uid = uid.checked_add(1).context("monster UID overflow")?;
                }
                if kind != "[item]" {
                    continue;
                }
                has_items = true;
                let Some(pool) = script.special_passive_object_item.get(*id as usize) else {
                    continue;
                };
                let level = if pool.value == -1 {
                    script.basis_level.context("missing basis level")?
                } else {
                    pool.value
                };
                let mut drops = Vec::new();
                for _ in 0..*b {
                    self.object_random(pvf, level, entry.difficulty(), rng, &mut drops)?;
                }
                for _ in 0..*a {
                    let mut roll = rng.random_range(0..=10000);
                    for &[index, weight] in &pool.items {
                        if roll < weight {
                            let id = index as u32;
                            let amount = if id == 1199 {
                                let (base, _) = self.gold(level.try_into()?)?;
                                (i64::from(base) * rng.random_range(300..=500) / 100)
                                    .clamp(50, i64::from(i32::MAX))
                                    as u32
                            } else if self.buildings.equipment.contains_key(&id) {
                                crate::item_attr::new_equipment_quality_seed(rng)
                            } else {
                                1
                            };
                            drops.push((id, amount));
                            break;
                        }
                        roll -= weight;
                    }
                }
                for (index, amount) in drops {
                    if data.items.len() >= usize::from(u8::MAX) {
                        break;
                    }
                    let durability = if let Some(name) = self.buildings.equipment.get(&index) {
                        self.register_equipment(pvf, index, name.clone())?
                    } else if index == 0 || index == 1199 || self.register(pvf, index)? {
                        0
                    } else {
                        continue;
                    };
                    *next = next
                        .checked_add(1)
                        .filter(|v| *v < u16::MAX)
                        .context("ground UID overflow")?;
                    data.items.push(MapItem {
                        script_line_num: binding.try_into()?,
                        item_unique_id: *next,
                        item_index: index,
                        data: amount,
                        durability,
                        amplify_type: self.drop_option(index, rng),
                        amplify_value: 0,
                    });
                }
            }
            binding += usize::from(has_items);
        }
        Ok(())
    }
}

/// 依照正式 EQU 的 creation rate 构建索引并验证首次抽取和复用。
#[test]
fn breakable_equipment_pool() -> Result<()> {
    use rand::{SeedableRng, rngs::StdRng};
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut rules = RewardRules::load(&pvf)?;
    let mut rng = StdRng::seed_from_u64(1);
    let id = rules
        .object_equipment(&pvf, 20, 0, [5, 5], &mut rng)?
        .context("empty equipment pool")?;
    let path = relative("equipment/equipment.lst", &rules.buildings.equipment[&id])?;
    let fields = ItemFields::parse(&pvf.read(&path)?)?;
    assert!(fields.number("[creation rate]").unwrap() > 0);
    assert!((15..25).contains(&fields.number("[grade]").unwrap()));
    let mut other = RewardRules::load(&pvf)?;
    other.object_equipment(&pvf, 20, 0, [5, 5], &mut rng)?;
    assert!(std::sync::Arc::ptr_eq(
        other.buildings.pool.as_ref().unwrap(),
        rules.buildings.pool.as_ref().unwrap()
    ));
    Ok(())
}
