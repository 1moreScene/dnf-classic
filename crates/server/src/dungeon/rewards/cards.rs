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
    pub(super) fn clear_equipment(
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
            rows: [vec![(0, prize.gold)], vec![]],
            ..Default::default()
        };
        if result.cost != 0 {
            result.rows[1].push((0, rng.random_range(0..=prize.paid_max)));
        }
        for (kind, (row, (group, scale))) in result
            .rows
            .iter_mut()
            .zip([("default", ratio), ("event", paid)])
            .enumerate()
        {
            if row.is_empty() {
                continue;
            }
            if let Some(item) = self.clear_equipment(pvf, level, difficulty, group, scale, rng)? {
                result.amplify[kind] = self.drop_option(item.0, rng);
                row.push(item);
            }
        }
        Ok(result)
    }
}

impl ClearCards {
    /// 仅等待客户端开放的行。没有黄金牌费用时客户端只画免费牌。
    pub(in crate::dungeon) fn finished(&self) -> bool {
        self.selected[0].is_some() && (self.cost == 0 || self.selected[1].is_some())
    }

    /// 先检查原余额。满栏装备转入邮箱，余额不足或溢出均回滚，归属只在事务提交后改变。
    pub(in crate::dungeon) fn claim(
        &self,
        db: &crate::db::Connection,
        world: &crate::world::World,
        id: i64,
        rules: &RewardRules,
        kind: usize,
    ) -> Result<Option<Vec<Frame>>> {
        if kind == 1 && self.cost == 0 {
            return Ok(None);
        }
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
            // StoreCardReward 取黄金牌原始奖励，不抵扣牌价，也不在邮件领取时重复记录。
            if index == 0 {
                world.record_mentor_contribution(&tx, id, value, 0)?;
            }
            updates.push(frame);
        }
        tx.commit()?;
        Ok(Some(updates))
    }
}

#[cfg(test)]
include!("cards_test.rs");
