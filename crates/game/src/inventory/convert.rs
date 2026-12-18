//! 8AB33F、8AB41D 的装扮转换表。
use dnf_protocol::inventory::Item;
use dnf_pvf::{
    Archive,
    equipment::{Catalog, ItemFields, JOBS},
};

/// AvatarSocketRules.AvatarDisjointBooster 按孔实例抽取，同色的多个孔分别计入。
pub fn avatar_disjoint_booster(
    catalog: &Catalog,
    pvf: &Archive,
    item: &Item,
    roll: u32,
) -> Result<u32, u8> {
    let e = catalog
        .0
        .get(&item.id)
        .filter(|e| e.avatar.is_some() && e.slot <= 8)
        .ok_or(17)?;
    let fields = catalog.item_info(pvf, item.id).map_err(|_| 17)?;
    if fields
        .args("[impossible contents]")
        .iter()
        .any(|v| matches!(v.as_str(), "disjoint" | "[disjoint]"))
    {
        return Err(17);
    }
    if item.additional != 0 {
        return Err(23);
    }
    let grade = fields
        .number("[grade]")
        .filter(|v| (1..=3).contains(v))
        .ok_or(19)? as usize
        - 1;
    let table =
        ItemFields::parse(&pvf.read("etc/disjoint.etc").map_err(|_| 17)?).map_err(|_| 17)?;
    let colors: Vec<usize> = item
        .avatar_sockets
        .chunks_exact(6)
        .filter_map(|v| {
            let mask = u16::from_le_bytes([v[0], v[1]]);
            (mask.is_power_of_two() && mask <= 16).then_some(mask.trailing_zeros() as usize)
        })
        .collect();
    let entry = if e.slot == 8 || colors.is_empty() {
        table
            .args("[avatar disjoint for parts info]")
            .get(grade * 9 + usize::from(e.slot))
    } else {
        let job = JOBS
            .iter()
            .rev()
            .find(|tag| {
                e.jobs
                    .iter()
                    .any(|j| j.eq_ignore_ascii_case(tag) || j == "[all]")
            })
            .ok_or(17)?;
        let by_job = &table.field("[avatar disjoint info]").ok_or(17)?.children;
        by_job
            .args(job)
            .get(grade * 5 + colors[roll as usize % colors.len()])
    };
    entry.ok_or(17)?.parse().map_err(|_| 17)
}
