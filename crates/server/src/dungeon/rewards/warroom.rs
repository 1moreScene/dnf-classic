//! 战场物品按单人拾取发放，生成和入库复用地下城的同一物品实例。
use super::*;
use dnf_protocol::warroom::{Gain, Spawn};
use dnf_pvf::town::dungeon::WarRoomRules;

impl RewardRules {
    /// 战场和普通地下城的世界表按等级独立缓存，不能复用另一张表已解析的行。
    pub(crate) fn war_rewards(&self, pvf: &Archive) -> Result<Self> {
        let mut rules = self.clone();
        rules.world = Arc::new(Doc::parse(&pvf.read("etc/worlddropwararea.etc")?)?);
        rules.world_rows.clear();
        Ok(rules)
    }

    /// 项目规则按战场 DGN 类型表、专用世界表与实际 MOB 依次抽取，掉落结果只创建一次。
    pub(crate) fn war_drops(
        &mut self,
        pvf: &Archive,
        rules: &WarRoomRules,
        spawn: Spawn,
        next: &mut u16,
        rng: &mut impl Rng,
    ) -> Result<Vec<GroundItem>> {
        let kind = usize::from(spawn.kind);
        let index = rules.monsters[kind][usize::from(spawn.sequence)];
        let mut items = Vec::new();
        if rng.random_range(0..100u32) < rules.gold_drop_prob {
            items.push((0, self.gold_amount(spawn.level, rng)?));
        }
        if rng.random_range(0..100u32) < rules.item_drop_prob[kind]
            && let Some(&item) = rules.item_drop[kind].choose(rng)
        {
            items.push((item, 1));
        }
        if let Some(item) = self.world_drop(pvf, spawn.level, rng)? {
            items.push((item, 1));
        }
        let (_, doc) = Doc::load(pvf, &self.mobs, index)?;
        monster_drops(&doc.drops()?, 0, 1, 1, spawn.kind, rng, |id, amount| {
            items.push((id, amount));
            Ok(())
        })?;
        self.instantiate(pvf, spawn.level, items, next, rng)
    }

    /// 42DB73 的 93 对本人附带金额或落入的槽，旁观者没有该字段。
    pub(crate) fn war_grant(
        &self,
        db: &crate::db::Connection,
        id: i64,
        item: GroundItem,
    ) -> Result<Option<(Gain, Frame)>> {
        let index = if item.is_gold() { 0 } else { item.index };
        Ok(grant_instance(
            db,
            id,
            self,
            index,
            item.additional,
            item.enhance,
            item.value,
        )?
        .map(|(slot, frame)| {
            let gain = if item.is_gold() {
                Gain::Gold(item.additional)
            } else {
                Gain::Slot(slot)
            };
            (gain, frame)
        }))
    }
}
