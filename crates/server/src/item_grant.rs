//! 项目自助领取与管理发放共用入库事务和角色通知。
use crate::{Session, Store, Stored, town_presence::notification};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{
    Frame, Reader,
    inventory::{ClaimResult, Item, ItemList, UPDATE_ITEM_LIST},
};
use crate::db::{Connection, params};
use std::collections::BTreeMap;

impl Store {
    /// 按原库存空间、截止时间和堆叠上限制定完整计划，容量不足时不写入任何一行。
    pub(super) fn store_item(
        &self,
        tx: &Connection,
        row: &Stored,
        id: u32,
        amount: u32,
        seed: u32,
        selection: u16,
    ) -> Result<Option<Frame>> {
        let (_, item) =
            dnf_game::inventory::template(&self.equipment, &self.archive, id, seed, selection)?;
        self.store_template_until(tx, row, item, amount, 0)
    }

    /// 装扮和堆叠物品按各自的原始期限规则限制发放，指定购买天数也不能晚于绝对截止日。
    pub(super) fn grant_deadline(&self, id: u32, start: i64, until: i64) -> Result<i64> {
        if let Some(avatar) = self.equipment.0.get(&id).and_then(|e| e.avatar.as_ref()) {
            crate::avatar::deadline(&avatar.integers, start, until)
        } else {
            self.stack_deadline(id, start, until)
        }
    }

    /// 商城期限从支付时计算，普通发放仍沿用装备和 STK 的原始期限。
    pub(super) fn store_template_until(
        &self,
        tx: &Connection,
        row: &Stored,
        template: Item,
        amount: u32,
        until: i64,
    ) -> Result<Option<Frame>> {
        let id = template.id;
        let dest = dnf_game::inventory::destination(&self.equipment, &self.archive, id)?;
        let space = dest.space;
        let acquired = crate::avatar::now()?;
        let expires = self.grant_deadline(id, acquired, until)?;
        ensure!(
            expires == 0 || expires > acquired,
            "物品已超过原脚本截止日期"
        );
        // 即使到期行暂未被会话清理，也必须保留其物理槽位；不能借隐藏行覆盖旧物品。
        let rows = tx
            .prepare(
                "SELECT slot,expires_at FROM character_items WHERE character_id=?1 AND space=?2",
            )?
            .query_map(params![row.id, space], |r| {
                Ok((r.get::<_, u16>(0)?, r.get::<_, i64>(1)?))
            })?
            .collect::<crate::db::Result<BTreeMap<_, _>>>()?;
        let mut current: BTreeMap<_, _> = rows
            .keys()
            .map(|&slot| {
                (
                    slot,
                    Item {
                        slot,
                        id: u32::MAX,
                        ..Default::default()
                    },
                )
            })
            .collect();
        for (s, item, _) in self.inventory(tx, row, true)? {
            if s == space {
                current.insert(item.slot, item);
            }
        }
        let Some(plan) = dnf_game::inventory::try_plan_with_merge(
            &dest, &template, amount, &current, |slot| {
                Ok(rows.get(&slot) == Some(&expires)
                    && !crate::item_attr::locked(tx, row.id, space, slot)?)
            },
        )? else {
            return Ok(None);
        };
        for item in &plan {
            self.check_item(&row.character, space, item, 0, false)?;
            tx.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional,durability,sealed,avatar_sockets,acquired_at,expires_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10) ON DUPLICATE KEY UPDATE additional=VALUES(additional)", params![row.id, space, item.slot, item.id, item.additional, item.durability, item.sealed, item.avatar_sockets, acquired, expires])?;
            // 确认整个计划能放下后逐件分配实例。同种宠物各自成长，蛋在孵化前不分配。
            if space == 7 && dnf_protocol::inventory::CREATURE_SLOTS.contains(&item.slot)
                && self.equipment.get(item.id)?.parameters.as_ref().and_then(|p| p.sub_type) == Some(0)
            {
                self.ensure_creature(tx, row.id, space, item.slot, item.id)?;
            }
        }
        let items = self
            .inventory(tx, row, true)?
            .into_iter()
            .filter(|(s, i, _)| *s == space && plan.iter().any(|p| p.slot == i.slot))
            .map(|(_, mut i, _)| {
                if space == 1 && i.avatar_sockets.is_empty() {
                    i.avatar_sockets.resize(30, 0);
                }
                i
            })
            .collect();
        Ok(Some(notification(
            UPDATE_ITEM_LIST,
            ItemList {
                space,
                cargo_capacity: None,
                items,
            }
            .body(false)?,
        )))
    }
}

impl Session {
    /// 刷新当前角色、队伍的库存校验快照和下一次到期检查。
    pub(super) fn install_grant(
        &mut self,
        store: &mut Store,
        id: i64,
        frames: &[Frame],
    ) -> Result<()> {
        self.install_updates(store, frames)?;
        // 只记下本次发放已通知的期限，避免把另一频道并发开通的服务误记为已通知。
        for (owner, kind, end) in store.database.take_premium_changes() {
            if owner == id {
                if end == 0 {
                    self.premium_deadlines.remove(&kind);
                } else {
                    self.premium_deadlines.insert(kind, end);
                }
            }
        }
        store.parties.slots_changed(
            self.actor_id,
            self.loading_data.as_ref().context("missing player data")?,
        );
        // 这里只查询下次截止日，不静默删除尚未向客户端发出移除通知的旧行。
        let next = store.database.query_row("SELECT coalesce(min(expires_at),0) FROM character_items WHERE character_id=?1 AND expires_at>0", [id], |r| r.get::<_,i64>(0))?;
        if next != 0 && (self.next_expiry == 0 || next < self.next_expiry) {
            self.next_expiry = next;
        }

        Ok(())
    }

    /// 只向已进入城镇的本会话角色发放，按脚本分栏验证数量，整笔入库。
    fn claim_transaction(&self, store: &Store, reader: Reader<'_>) -> Result<Option<(i64, Vec<Frame>)>> {
        let dnf_protocol::inventory::ClaimItem { id, selection, amount } =
            dnf_protocol::inventory::ClaimItem::read(reader)?;
        let row = self.selected.as_ref().context("未选中角色")?;
        ensure!(
            self.account.is_some()
                && store.leases.contains(&row.id)
                && self.area.is_some()
                && self.loading_data.is_some()
                && self.selecting_dungeon.is_none()
                && self.dungeon.is_none()
                && store.parties.run(self.actor_id).is_none(),
            "角色不在城镇"
        );
        let category = dnf_game::inventory::destination(&store.equipment, &store.archive, id)?
            .claim_category(id, &store.entry_consumables)
            .context("该分栏不支持自助领取")?;
        ensure!(amount == 1 || category.allows_quantity(), "该分栏只能逐件领取");
        // 属性来源仅为当前物品的 EQU。具体下标由 template 共用的装扮校验再核对。
        let choices = store
            .equipment
            .0
            .get(&id)
            .and_then(|equ| equ.avatar.as_ref())
            .is_some_and(|avatar| !avatar.select_ability.is_empty());
        ensure!(choices == selection.is_some(), "装扮选择与物品不匹配");
        let tx = store.database.unchecked_transaction()?;
        ensure!(
            !Store::read_growth(&tx, &mut row.clone())?,
            "角色资料正在变更"
        );
        let Some(frame) =
            store.grant_requested_item(&tx, row, id, amount, selection.unwrap_or_default(), true)?
        else {
            return Ok(None);
        };
        tx.commit()?;
        Ok(Some((row.id, frame)))
    }

    /// 应答后的终帧为原物品更新或最后一条契约通知，其他同事务通知优先发送。
    pub(super) fn claim_item(
        &mut self,
        store: &mut Store,
        reader: Reader<'_>,
        before: &mut Vec<Frame>,
        frames: &mut Vec<Frame>,
    ) -> Result<ClaimResult> {
        match self.claim_transaction(store, reader) {
            Ok(Some((id, mut changes))) => {
                self.install_grant(store, id, &changes)?;
                let last=changes.iter().rposition(|f|f.opcode==dnf_protocol::inventory::PREMIUM).unwrap_or(0);
                frames.push(changes.remove(last));
                before.extend(changes);
                Ok(ClaimResult::Granted)
            }
            Ok(None) => Ok(ClaimResult::Full),
            Err(error) => {
                server_error!("物品自助领取失败：{error:#}");
                Ok(ClaimResult::Rejected)
            }
        }
    }
}
