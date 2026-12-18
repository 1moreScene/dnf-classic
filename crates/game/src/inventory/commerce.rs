//! 按 PvfScriptHelpers.ReadItemCommerce、SellItemValue 读取商店货币、交换材料与残值。
use super::destination;
use anyhow::{Context, Result, ensure};
use dnf_protocol::{
    commerce::Trade,
    inventory::{CNRDInventory, Item},
};
use dnf_pvf::{
    Archive,
    equipment::{Catalog, ItemFields},
    npc::ItemShop,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TradeQuote {
    pub trade: Trade,
    pub item: Item,
    pub gold: u32,
    pub points: u32,
    pub material: Option<(u32, u32)>,
}

/// 21 与 24 共用定价。客户端用于确认，频道从持有的库存独立读取原实例。
pub fn price(
    catalog: &Catalog,
    pvf: &Archive,
    bag: &CNRDInventory,
    trade: Trade,
) -> Result<TradeQuote> {
    let (item, count) = match trade {
        Trade::Buy { shop, id, count } => {
            ensure!(
                id != 0
                    && ItemShop::load(pvf, shop)?
                        .items
                        .contains(&i32::try_from(id)?),
                "missing goods"
            );
            (
                Item {
                    id,
                    ..Default::default()
                },
                count,
            )
        }
        Trade::Sell { space, slot, count } => (
            bag.item(space, slot).context("empty sale")?.clone(),
            count.into(),
        ),
    };
    let dst = destination(catalog, pvf, item.id)?;
    ensure!(
        matches!(dst.space, 0 | 7)
            && count > 0
            && count <= i32::MAX as u32
            && (dst.stackable || count == 1),
        "invalid order"
    );
    let f = catalog.item_info(pvf, item.id)?;
    let product = |v: u32| {
        v.checked_mul(count)
            .filter(|&n| n <= i32::MAX as u32)
            .context("trade overflow")
    };
    let mut q = TradeQuote {
        trade,
        item,
        gold: 0,
        points: 0,
        material: None,
    };
    match trade {
        Trade::Buy { .. } => {
            for key in [
                "[cash]",
                "[finish point price]",
                "[guild power war point]",
                "[user power war point]",
            ] {
                ensure!(
                    f.number(key).unwrap_or_default() == 0,
                    "unsupported currency"
                );
            }
            q.gold = product(f.number("[price]").unwrap_or_default().try_into()?)?;
            q.points = product(f.number("[medal]").unwrap_or_default().try_into()?)?;
            if f.field("[need material]").is_some() {
                let [id, n] = f.args("[need material]") else {
                    anyhow::bail!("invalid materials")
                };
                let (id, n) = (id.parse()?, product(n.parse()?)?);
                ensure!(id > 0 && n > 0, "invalid material");
                q.material = Some((id, n));
            }
            ensure!(
                f.number("[price]").is_some() || q.points > 0 || q.material.is_some(),
                "missing price"
            );
        }
        Trade::Sell { space, slot, .. } => {
            ensure!(
                dst.accepts(space, slot) && (!dst.stackable || q.item.additional >= count),
                "invalid slot"
            );
            ensure!(
                matches!(
                    f.value("[attach type]"),
                    "" | "[free]" | "[trade]" | "[sealing]" | "[sealing trade]"
                ) && f.number("[finish point price]").unwrap_or_default() == 0,
                "not tradable"
            );
            let base = u64::try_from(
                f.number("[value]")
                    .or_else(|| f.number("[price]"))
                    .unwrap_or_default(),
            )?;
            let table = ItemFields::parse(&pvf.read("equipment/pricetable.tbl")?)?;
            let rate = u64::try_from(table.number("[비율]").context("missing rate")?)?;
            ensure!(rate <= 1000, "invalid sell rate");
            let mut amount = base * rate / 1000;
            let max = u64::try_from(f.number("[durability]").unwrap_or_default())?;
            if !dst.stackable && max > 0 {
                amount = amount * max.min(q.item.durability.into()) / max;
            }
            q.gold = product(amount.try_into()?)?;
        }
    }
    Ok(q)
}
