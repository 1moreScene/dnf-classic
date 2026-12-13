//! 首次加载时的角色资料、起始点和通道附加通行表。
use super::{Direction, Room};
use crate::{
    random::SeededRandom,
    world::{CNRDMap, CollisionFootprint},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{dungeon::FinishLoading, player::PlayerData};
use dnf_pvf::town::Tile;

/// 本阶段开放的资源集来自 dungeon.lst 的 Act1/Lorien.dgn。地图、迷宫和通道并不按此编号分支。
pub const LORIEN: u16 = 1;

/// 936050 和 936560 使用同一连接值，原 B3D27C 调 BD3C60 后仅有 15 位。
#[derive(Clone, Copy, Debug)]
pub struct LoadingValues {
    inventory: u32,
    skills: u32,
}

impl LoadingValues {
    /// 936050 的前三个货币槽、936560 的技能表。当前只开放未装入其他物品的初始角色资料。
    pub fn from_player(data: &PlayerData) -> Result<Self> {
        let details = data.local_details().context("missing player details")?;
        ensure!(!data.stats_outdated, "character stats not synchronized");
        ensure!(
            !details.equipment.iter().any(|e| (9..19).contains(&e.slot))
                && data
                    .inventory
                    .spaces
                    .get(&0)
                    .is_some_and(|items| items.range(3..232).next().is_none()),
            "equipment or item valuation unavailable"
        );
        let mut inventory = 0u32;
        for slot in 0..3 {
            inventory =
                inventory.wrapping_add(data.inventory.currency(slot).context("missing currency")?);
        }
        // 936596…9365BA 把同一槽号交给 56AB50 和 92AF10，技能编号和等级取自槽内对象。
        let info = data.skill_info.as_ref().context("missing SKILL_INFO")?;
        info.validate()?;
        let mut skills = 0u32;
        for &[slot, id, level] in &info.skills {
            if !(174..216).contains(&slot) {
                skills = skills.wrapping_add(u32::from(slot) * (u32::from(id) + u32::from(level)));
            }
        }
        Ok(Self { inventory, skills })
    }

    /// 92AEF0、92AF50 对两个独立累计值异或相同的连接字段。
    pub fn command(self, connection_value: u16) -> FinishLoading {
        let mask = u32::from(connection_value & 0x7fff);
        FinishLoading {
            values: [self.inventory ^ mask, self.skills ^ mask],
        }
    }

    /// 本服务端只比对当前角色快照与两项的共同掩码，不把该值视为身份凭据。
    pub fn matches(self, request: &FinishLoading) -> bool {
        let mask = request.values[0] ^ self.inventory;
        mask <= 0x7fff && request.values[1] ^ self.skills == mask
    }
}

impl Room {
    /// 550EED 使用角色 +44 的 UID 乘 MAP +50 的地图编号，48F550 在扣除足迹后依次抽取 X、Y。
    pub fn spawn(&self, actor_id: u16, footprint: [i32; 2]) -> Result<[i32; 2]> {
        let mut random = SeededRandom {
            seed: u32::from(actor_id) * u32::from(self.map_index),
        };
        let mut position = [0; 2];
        for (i, size) in footprint.into_iter().enumerate() {
            ensure!(size >= 0, "negative character footprint");
            let range = i64::from(self.start_area[i + 2]) - i64::from(size) + 1;
            let offset = if range > 0 {
                i64::from(random.next_value()) % range
            } else {
                0
            };
            position[i] =
                (i64::from(self.start_area[i]) + i64::from(size / 2) + offset).try_into()?;
        }
        ensure!(
            position
                .iter()
                .all(|&v| (i32::MIN + 200..=i32::MAX - 200).contains(&v)),
            "invalid start area"
        );
        let can_place = |x, y| {
            self.collision.can_place_character(
                &CollisionFootprint {
                    position: [x, y, 0],
                    width: footprint[0],
                    depth: footprint[1],
                    team: 0,
                    bounded_by_map: true,
                },
                0,
                &[],
            )
        };
        // 48F7EE 对 +BC 即 4A61A0 传入 200、-1、3。
        CNRDMap::find_position(position, 200, can_place).context("no passable dungeon start point")
    }
}

impl CNRDMap {
    /// 48F520、6223F0、4904B0 将通道 TIL 按格对齐并取更高通行值，左右外缘一直铺到地图边界。
    pub fn apply_pathgate(
        &mut self,
        direction: Direction,
        [x, y]: [i32; 2],
        [ox, oy]: [i32; 2],
        tile: &Tile,
    ) -> Result<()> {
        let left = x / 16 - ox;
        let top = y / 12 - oy;
        let columns = self.columns() as i32;
        let base = self.base_rows();
        for (j, row) in tile.pass_type.iter().enumerate() {
            let y = top + i32::try_from(j)?;
            if !(0..self.rows() as i32).contains(&y) {
                continue;
            }
            let y = y as usize;
            for (i, &value) in row.iter().enumerate() {
                let x = left + i as i32;
                if !(0..columns).contains(&x) {
                    continue;
                }
                let from = if i == 0 && direction == Direction::Left {
                    0
                } else {
                    x
                };
                let to = if i == 13 && direction == Direction::Right {
                    columns - 1
                } else {
                    x
                };
                for column in from..=to {
                    let col = column as usize;
                    let line = if y < base {
                        self.tiles[col / 14].get_mut(y)
                    } else {
                        let r = y - base;
                        let index = r / 10 * self.tiles.len() + col / 14;
                        self.extended_tiles[index].get_mut(r % 10)
                    }
                    .context("missing gate pass row")?;
                    line[col % 14] = line[col % 14].max(value);
                }
            }
        }
        Ok(())
    }
}
