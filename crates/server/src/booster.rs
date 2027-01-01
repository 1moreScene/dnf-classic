//! Handle_USE_BOOSTER_ITEM。服务器独立检查整包、抽取、提交和随后发送的库存通知。
use crate::{Session, Store, avatar};
use anyhow::{Context, Result, ensure};
use dnf_game::{
    character::attributes::CharacterAttributes,
    inventory::{self, InventoryWeight},
};
use dnf_protocol::{
    Frame,
    booster::{self, PackageReward},
    inventory::{Item, ItemList, Material},
};
use rand::Rng;
use std::collections::BTreeMap;

struct Opened {
    owner: i64,
    reply: Vec<u8>,
    notice: Option<Vec<u8>>,
    updates: Vec<Frame>,
}

impl Session {
    /// 只有背包容量不足回 4。其他拒绝沿用参考服 17，失败事务不发送局部通知。
    pub(super) fn use_booster(
        &mut self,
        store: &mut Store,
        body: &[u8],
        updates: &mut Vec<Frame>,
        lottery: bool,
    ) -> Result<Vec<u8>> {
        match self.open_booster(store, body, lottery) {
            Ok(Some(opened)) => {
                self.install_grant(store, opened.owner, &opened.updates)?;
                updates.extend(opened.updates);
                if let Some(body) = opened.notice {
                    store.parties.broadcast_channel(self.channel, &crate::town_presence::notification(
                        dnf_protocol::upgrade::ITEM_NOTICE, body));
                }
                Ok(opened.reply)
            }
            Ok(None) => Ok(vec![0, booster::FULL]),
            Err(error) => {
                server_error!("拒绝开启礼包：{error:#}");
                Ok(vec![0, booster::REJECTED])
            }
        }
    }

    /// 检查当前角色、负重、模板和槽快照。消耗后才排入奖励，允许末件所占格被再次使用。
    fn open_booster(&self, store: &Store, body: &[u8], lottery: bool) -> Result<Option<Opened>> {
        let slot = booster::slot(body)?;
        let owner = self.item_owner(store).context("not in town")?;
        let row = self.selected.as_ref().context("no character")?;
        let data = self.loading_data.as_ref().context("missing player")?;
        let source = data.inventory.item(0, slot).context("empty slot")?;
        let id = source.id;
        let c = &row.character;
        let catalog = &store.equipment;
        let now = avatar::now()?;
        let stk = catalog.1.stackables.get(&id).context("not a stackable")?;
        let mut rng = rand::rng();
        let mut prize = None;
        let info = if lottery {
            let rule = dnf_pvf::equipment::LotteryRule::read(catalog, &store.archive, id)?;
            if i32::from(c.level) < stk.minimum_level {
                return Ok(Some(Opened { owner, reply: vec![0, 14], updates: vec![], notice: None }));
            }
            ensure!(data.inventory.first_stack(id).is_some_and(|s| s.slot == slot)
                && stk.expiration_date.is_none_or(|t| t <= 0 || i64::from(t) > now), "invalid lottery source");
            prize = Some((rule.select(rng.random_range(0..=100_000)), rule.upgrade));
            None
        } else {
            Some(inventory::booster_info(catalog, &store.archive, id, now)?)
        };
        ensure!(
            inventory::stackable_destination(stk)?.accepts(0, slot)
                && stk.meets_level_and_enabled(c.level.into())
                && stk.usable_jobs.get(c.job as usize) == Some(&true),
            "invalid booster"
        );
        let details = data.local_details().context("missing character details")?;
        let doc = store
            .character_documents
            .get(&c.job)
            .context("missing CHR")?;
        let mut attrs = CharacterAttributes::from_session(doc, c, details, data.stats_outdated)?;
        store
            .equipment_rules
            .collect_with_creature(&store.archive, catalog, c.job, &details.equipment,
                data.active_creature().is_some_and(|record| record.alive()))?
            .apply(&mut attrs)?;
        ensure!(
            InventoryWeight::calculate(catalog, data, &attrs)?.can_open(),
            "overweight"
        );
        let costs = [Material {
            slot,
            id,
            amount: 1,
        }];
        let remaining = Material::remaining(&costs, &data.inventory)?;
        let tx = store.database.unchecked_transaction()?;
        ensure!(
            !crate::item_attr::locked(&tx, owner, 0, slot)?
                && crate::dungeon::consume_stacks(&tx, owner, data, &costs)?,
            "stale booster"
        );
        let mut rewards = Vec::new();
        let mut coins = 0u32;
        let mut cargo_target = 0;
        let mut changes = BTreeMap::<u8, BTreeMap<u16, Item>>::new();
        for i in remaining.items {
            changes.entry(0).or_default().insert(i.slot, i);
        }
        let mut grants = 0;
        let mut contracts = Vec::new();
        let mut notice = None;
        let mut lottery_reply = None;
        if let Some((choice, upgrade)) = prize {
            // MakeItemRewardGrant 只接受单件装备。抽中无效项时原事务撤销，不二次抽取。
            let item = choice.item;
            let dest = inventory::destination(catalog, &store.archive, item)?;
            ensure!(dest.stackable || choice.count == 1, "invalid lottery equipment count");
            let seed = if dest.stackable { 0 } else { crate::item_attr::new_equipment_quality_seed(&mut rng) };
            let (_, mut template) = inventory::template(catalog, &store.archive, item, seed, 0)?;
            if upgrade {
                let parameters = dnf_pvf::equipment::LotteryParameters::load(&store.archive)?;
                let fields = catalog.item_info(&store.archive, item)?;
                if !dest.stackable && fields.value("[equipment type]") != "[title name]" {
                    let band = parameters.band(rng.random_range(0..10000)).context("empty upgrade band")?;
                    template.attribute = rng.random_range(band);
                }
                if parameters.announce(&fields, template.attribute) {
                    let body = dnf_protocol::upgrade::UpgradeNotice {
                        lottery: true,
                        success: true, actor: self.actor_id, item, level: template.attribute,
                    }.body();
                    notice = Some(body);
                }
            }
            let Some(frame) = store.store_template_until(&tx, row, template, choice.count, 0)? else {
                return Ok(None);
            };
            let list = ItemList::parse(&frame.body, false)?;
            let first = list.items.first().context("empty lottery grant")?;
            lottery_reply = Some(booster::lottery_success(slot, first));
            for i in list.items {
                changes.entry(list.space).or_default().insert(i.slot, i);
            }
        }
        for group in info.into_iter().flat_map(|b| &b.groups) {
            for _ in 0..group.draws {
                let choice = group
                    .choose(rng.random_range(0..group.total))
                    .context("invalid weights")?;
                let (item, count) = (choice.item, choice.count);
                rewards.push(PackageReward { item, count });
                if let Some(contract) = catalog.1.premium.contract(item) {
                    contracts.push(store.extend_contract(&tx, owner, contract, count)?.0);
                    continue;
                }
                if let Some(capacity) = inventory::cargo_reward_capacity(item) {
                    cargo_target = cargo_target.max(capacity);
                    continue;
                }
                if item == 1 {
                    coins = coins.checked_add(count).context("coin overflow")?;
                    continue;
                }
                let stack = inventory::destination(catalog, &store.archive, item)?.stackable;
                let rows = if stack { 1 } else { count };
                ensure!(rows <= 100 - grants, "too many reward grants");
                grants += rows;
                let avatar = catalog
                    .0
                    .get(&item)
                    .is_some_and(|e| e.avatar.is_some())
                    .then(|| inventory::booster_avatar(catalog, &store.archive, &group.tag, choice))
                    .transpose()?;
                for _ in 0..rows {
                    let stored = if let Some((template, days)) = &avatar {
                        let until = if *days == 0 {
                            0
                        } else {
                            now + i64::from(*days) * 86400
                        };
                        store.store_template_until(&tx, row, template.clone(), 1, until)?
                    } else if stack {
                        store.store_item(&tx, row, item, count, 0, 0)?
                    } else {
                        let seed = crate::item_attr::new_equipment_quality_seed(&mut rng);
                        store.store_item(&tx, row, item, 1, seed, 0)?
                    };
                    let Some(frame) = stored else {
                        return Ok(None);
                    };
                    let list = ItemList::parse(&frame.body, false)?;
                    let space = changes.entry(list.space).or_default();
                    for i in list.items {
                        space.insert(i.slot, i);
                    }
                }
            }
        }
        if coins > 0 {
            let old = data.inventory.currency(1).context("no revival balance")?;
            let coin = crate::experience::grant_coins(&tx, owner, old, coins)?;
            changes.entry(0).or_default().insert(1, coin);
        }
        // 主背包通知最后发送，网络线程收到来源槽时所有其他空间已同步。
        let mut preview = data.inventory.clone();
        let mut updates = contracts;
        if cargo_target != 0 {
            updates.push(Store::upgrade_cargo(&tx, owner, cargo_target)?);
        }
        for (space, items) in changes.into_iter().rev() {
            let frame = avatar::changed(space, items.into_values().collect())?;
            preview.apply(&frame.body, false)?;
            updates.push(frame);
        }
        let reply = match lottery_reply {
            Some(body) => body,
            None => booster::success(slot, source.additional - 1, &rewards)?,
        };
        tx.commit()?;
        Ok(Some(Opened {
            owner,
            notice,
            reply,
            updates,
        }))
    }
}
