//! 完成位图与 A6E6AB 的摩伽陀出发条件。
use anyhow::Result;
use dnf_protocol::town::AreaState;
use dnf_pvf::Archive;
use std::collections::{BTreeMap, BTreeSet};

pub const REQUIRED_QUEST: u16 = 0x113e;

/// 依原映射表生成选角任务块，返回是否所有完成记录都有同步位。
pub fn write_completed(out: &mut Vec<u8>, archive: &Archive, ids: &[u16]) -> Result<bool> {
    let mut blocks = BTreeMap::new();
    let mut complete = true;
    if !ids.is_empty() {
        let map = dnf_pvf::quest::completion_mapping(archive)?;
        for id in ids {
            if let Some(&(group, bit)) = map.get(id) {
                let block = blocks.entry(group).or_insert([0u8; 64]);
                block[bit / 8] |= 1 << (bit % 8);
            } else {
                complete = false;
            }
        }
    }
    out.push(blocks.len().try_into()?);
    for (group, block) in blocks {
        out.push(group);
        out.extend((block.len() as u32).to_le_bytes());
        out.extend(block);
    }
    Ok(complete)
}

/// 4115A7..411611 在进入城镇前将各组完成位还原到任务编号。
pub fn read_completed(archive: &Archive, blocks: &BTreeMap<u8, Vec<u8>>) -> Result<BTreeSet<u16>> {
    if blocks.is_empty() {
        return Ok(BTreeSet::new());
    }
    Ok(dnf_pvf::quest::completion_mapping(archive)?
        .into_iter()
        .filter_map(|(id, (group, bit))| {
            let byte = blocks.get(&group)?.get(bit / 8)?;
            (byte & (1 << (bit % 8)) != 0).then_some(id)
        })
        .collect())
}

/// B1E680..B1E740 按角色参数选择落点，沿用命令 38 和方向 5。
pub fn arrival(actor_id: u16, town: u8) -> Option<AreaState> {
    let (area, position) = match town {
        3 => (6, [272, 272]),
        6 => (0, [390, 270]),
        _ => return None,
    };
    Some(AreaState {
        actor_id,
        town,
        area,
        position,
        direction: 5,
    })
}
