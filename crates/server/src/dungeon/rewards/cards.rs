//! Citris60-Server ClearRewardRules。两排各按席位预抽一次，付费内容留在频道直到领取成功。
use super::*;

#[derive(Clone, Default)]
pub(in crate::dungeon) struct ClearCards {
    pub cost: u32,
    /// 每排至多一件装备。创建卡片时决定，领取失败或重试不能重抽。
    pub amplify: [u8; 2],
    pub rows: [Vec<(u32, u32)>; 2],
    pub selected: [Option<(u8, u8)>; 2],
}

impl RewardRules {
    /// 按组名和地下城基准等级查概率，再做类型、稀有度、等级区间和创建率抽取。
    fn clear_equipment(
        &mut self,
        pvf: &Archive,
        level: i32,
        difficulty: usize,
        group: &str,
        ratio: f64,
        rng: &mut impl Rng,
    ) -> Result<Option<(u32, u32)>> {
        let t = &self.clear;
        let p = t.field("[drop prob]")?;
        let mut active = false;
        let mut prob = None;
        let mut i = 0;
        while i < p.values.len() {
            if let Ok(low) = p.integer(i) {
                if active && (low..=p.integer(i + 1)?).contains(&level) {
                    prob = Some(p.integer(i + 2)?);
                }
                i += 3;
            } else {
                active = p.values[i] == group;
                i += 1;
            }
        }
        let chance = (f64::from(prob.context("missing reward probability")?) * ratio).floor()
            + rate(t, "[dungeon difficulty drop bonusrate]", difficulty)?;
        if f64::from(rng.random_range(0..=10000)) >= chance {
            return Ok(None);
        }
        let kinds = t.field("[drop item type prob]")?;
        let roll = rng.random_range(0..=10000);
        if roll < kinds.integer(0)? || roll >= kinds.integer(0)? + kinds.integer(1)? {
            return Ok(None);
        }
        let rarity = t.field("[basis of rarity dicision]")?;
        let roll = rng.random_range(0..=10000);
        let mut tier = 0;
        while tier < 6 && roll > rarity.integer(tier)? {
            tier += 1;
        }
        let band = t.field("[item drop ref table]")?;
        let j = (0..band.values.len())
            .step_by(3)
            .find(|&j| band.integer(j).ok() == Some(level))
            .context("missing reward range")?;
        let range = [band.integer(j + 1)?, band.integer(j + 2)?];
        let Some(id) = self.object_equipment(pvf, level, tier as i32, range, rng)? else {
            return Ok(None);
        };
        self.register_equipment(pvf, id, self.buildings.equipment[&id].clone())?;
        Ok(Some((
            id,
            crate::item_attr::new_equipment_quality_seed(rng),
        )))
    }

    /// GenerateClearCards 的通关房间比例仅作用于免费牌。当前领主房尚未移入 visited。
    pub(in crate::dungeon) fn clear_cards(
        &mut self,
        pvf: &Archive,
        entry: &DungeonEntry,
        prize: &Settlement,
        rng: &mut impl Rng,
    ) -> Result<ClearCards> {
        let rooms = &entry.layout().context("missing layout")?.rooms;
        let total = rooms.len();
        let current = entry.room().context("missing room")?.start.position;
        let visited = rooms
            .iter()
            .filter(|r| r.position == current || entry.visited(r.position))
            .count();
        ensure!(total > 0, "empty dungeon");
        let mut ratio = visited as f64 / total as f64;
        let rates = self.clear.field("[reward item rate per map max count]")?;
        for j in (0..rates.values.len()).step_by(2) {
            if rates.integer(j)? == total as i32 && rates.integer(j + 1)? != 0 {
                ratio *= f64::from(rates.integer(j + 1)?) / 10000.;
            }
        }
        let paid = rate(&self.clear, "[gold card create rate]", 0)?;
        let level = entry.script().basis_level.context("missing level")? as i32;
        let difficulty = usize::from(entry.difficulty());
        let mut result = ClearCards {
            cost: prize.reward.cost,
            rows: [
                vec![(0, prize.gold)],
                vec![(0, rng.random_range(0..=prize.paid_max))],
            ],
            ..Default::default()
        };
        for (kind, (row, (group, scale))) in result
            .rows
            .iter_mut()
            .zip([("default", ratio), ("event", paid)])
            .enumerate()
        {
            if let Some(item) = self.clear_equipment(pvf, level, difficulty, group, scale, rng)? {
                result.amplify[kind] = self.drop_option(item.0, rng);
                row.push(item);
            }
        }
        Ok(result)
    }
}

impl ClearCards {
    /// 先检查原余额。满栏装备转入邮箱，余额不足或溢出均回滚，归属只在事务提交后改变。
    pub(in crate::dungeon) fn claim(
        &self,
        db: &crate::db::Connection,
        id: i64,
        rules: &RewardRules,
        kind: usize,
    ) -> Result<Option<Vec<Frame>>> {
        let tx = db.unchecked_transaction()?;
        if kind == 1
            && tx.execute(
                "UPDATE character_progress SET gold=gold-?2 WHERE character_id=?1 AND gold>=?2",
                params![id, self.cost],
            )? != 1
        {
            return Ok(None);
        }
        let mut updates = Vec::new();
        for &(index, value) in &self.rows[kind] {
            let option = if index == 0 { 0 } else { self.amplify[kind] };
            let Some((_, frame)) = grant_instance(&tx, id, rules, index, value, option, 0)? else {
                let Some(&(durability, sealed)) = rules.buildings.selected.get(&index) else {
                    return Ok(None);
                };
                crate::mail::post(
                    &tx,
                    id,
                    "Dungeon",
                    "Dungeon reward",
                    0,
                    &dnf_protocol::inventory::Item {
                        id: index,
                        additional: value,
                        durability,
                        sealed: u8::from(sealed),
                        enhance_type: option,
                        ..Default::default()
                    },
                )?;
                continue;
            };
            updates.push(frame);
        }
        tx.commit()?;
        Ok(Some(updates))
    }
}

/// 以实际 PVF 装备和背包表检查原余额门槛、满栏转寄、扣款及种子落库。
#[cfg(test)]
#[test]
fn paid_card_atomic() -> Result<()> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf");
    let pvf = Archive::open(&path, &dnf_pvf::KeyMaterial::default())?;
    let mut rules = RewardRules::load(&pvf)?;
    let mut rng = rand::rng();
    let (index, seed) = (0..100)
        .find_map(|_| {
            rules
                .clear_equipment(&pvf, 20, 0, "event", 1., &mut rng)
                .transpose()
        })
        .context("empty reward table")??;
    let db = crate::db::Connection::open_in_memory()?;
    db.execute_batch("CREATE TABLE characters(character_id INTEGER PRIMARY KEY); INSERT INTO characters VALUES(1);")?;
    crate::player_store::schema(&db)?;
    crate::mail::schema(&db)?;
    db.execute_batch("INSERT INTO character_progress(character_id,gold) VALUES(1,99)")?;
    let p = ClearCards {
        cost: 100,
        rows: [vec![], vec![(0, 50), (index, seed)]],
        ..Default::default()
    };
    assert!(p.claim(&db, 1, &rules, 1)?.is_none());
    db.execute_batch("UPDATE character_progress SET gold=100;")?;
    for slot in 9..=40 {
        db.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional) VALUES(1,0,?1,?2,0)",params![slot,index])?;
    }
    assert_eq!(p.claim(&db, 1, &rules, 1)?.unwrap().len(), 1);
    assert_eq!(
        db.query_row(
            "SELECT item_id, additional FROM character_mail",
            [],
            |r| Ok((r.get::<_, u32>(0)?, r.get::<_, u32>(1)?))
        )?,
        (index, seed)
    );
    let gold = || {
        db.query_row("SELECT gold FROM character_progress", [], |r| {
            r.get::<_, u32>(0)
        })
    };
    assert_eq!(gold()?, 50);
    db.execute_batch("UPDATE character_progress SET gold=100;")?;
    db.execute_batch("DELETE FROM character_items WHERE slot=40")?;
    assert_eq!(p.claim(&db, 1, &rules, 1)?.unwrap().len(), 2);
    assert_eq!(gold()?, 50);
    assert_eq!(
        db.query_row(
            "SELECT additional FROM character_items WHERE slot=40",
            [],
            |r| r.get::<_, u32>(0)
        )?,
        seed
    );
    // 第二次领取预先抽定的未净化装备，付费失败后不应重抽标记或品质。
    rules.register_equipment(&pvf, 27106, rules.buildings.equipment[&27106].clone())?;
    let marked = ClearCards {
        cost: 100,
        rows: [vec![], vec![(27106, seed)]],
        amplify: [0, dnf_game::inventory::UNPURIFIED],
        ..Default::default()
    };
    assert!(marked.claim(&db, 1, &rules, 1)?.is_none());
    db.execute_batch("UPDATE character_progress SET gold=100;")?;
    assert!(marked.claim(&db, 1, &rules, 1)?.unwrap().is_empty());
    assert_eq!(
        db.query_row(
            "SELECT enhance_type FROM character_mail WHERE item_id=27106 ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get::<_, u8>(0)
        )?,
        128
    );
    db.execute_batch(
        "DELETE FROM character_items WHERE slot=40; UPDATE character_progress SET gold=100;",
    )?;
    let frames = marked
        .claim(&db, 1, &rules, 1)?
        .context("missing marked equipment")?;
    assert!(frames.iter().any(|f| {
        dnf_protocol::inventory::ItemList::parse(&f.body, false).is_ok_and(|list| {
            list.items.iter().any(|i| {
                i.id == 27106
                    && i.enhance_type == 128
                    && i.enhance_value == 0
                    && i.additional == seed
            })
        })
    }));
    assert_eq!(
        db.query_row(
            "SELECT enhance_type,enhance_value FROM character_items WHERE slot=40",
            [],
            |r| Ok((r.get::<_, u8>(0)?, r.get::<_, u16>(1)?))
        )?,
        (128, 0)
    );
    Ok(())
}
