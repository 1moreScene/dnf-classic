//! 首次加载时的角色资料、起始点和通道附加通行表。
use crate::global::animation::CurrentAnimationProc;
use crate::global::object::{GetMap, GetMapIndex, IsAiCharacter, IsMyControlObject, IsTowerDungeon};
use super::{Direction, Room};
use crate::{
    random::SeededRandom,
    world::{CNRDMap, CollisionFootprint},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{dungeon::FinishLoading, player::PlayerData};
use dnf_pvf::town::Tile;

/// 936050 和 936560 使用同一连接值，原 B3D27C 调 BD3C60 后仅有 15 位。
#[derive(Clone, Copy, Debug)]
pub struct LoadingValues {
    inventory: u32,
    skills: u32,
}

impl LoadingValues {
    /// 936050 与物品移动共用装备和背包值，936560 独立遍历技能表。
    pub fn from_player(data: &PlayerData) -> Result<Self> {
        ensure!(!data.stats_outdated, "character stats not synchronized");
        let inventory = data.inventory_value()?;
        let skills = Self::skill_value(data, 0)?;
        Ok(Self { inventory, skills })
    }

    /// 领主确认只读取技能表，升级通知之间无需等待物品或属性快照更新。
    pub fn skill_value(data: &PlayerData, connection_value: u16) -> Result<u32> {
        // 936596…9365BA 把同一槽号交给 56AB50 和 92AF10，技能编号和等级取自槽内对象。
        let info = data.skill_info.as_ref().context("missing SKILL_INFO")?;
        info.validate()?;
        let mut skills = 0u32;
        for &[slot, id, level] in &info.skills {
            if !(174..216).contains(&slot) {
                skills = skills.wrapping_add(u32::from(slot) * (u32::from(id) + u32::from(level)));
            }
        }
        Ok(skills ^ u32::from(connection_value & 0x7fff))
    }

    /// 92AEF0、92AF50 对两个独立累计值异或相同的连接字段。
    pub fn command(self, connection_value: u16) -> FinishLoading {
        let mask = u32::from(connection_value & 0x7fff);
        FinishLoading {
            values: [self.inventory ^ mask, self.skills ^ mask],
        }
    }

    /// 本服务端只比对当前角色快照与两项的共同掩码，不把该值视为身份凭据。
    pub fn mask(self, request: &FinishLoading) -> Option<u32> {
        let mask = request.values[0] ^ self.inventory;
        (mask <= 0x7fff && request.values[1] ^ self.skills == mask).then_some(mask)
    }
}

impl crate::jobs::player::PlayerCharacter {
    /// 跨房间的玩家和 APC 重新绑定物件世界、地图种子和动作时钟。
    pub fn place_in_room(&mut self, room: &Room, now: i32, point: [i32; 2]) -> Result<()> {
        // 550736…550826 对塔内的存活队员执行 +35C。随行 APC 有独立的移交入口。
        if IsTowerDungeon(room) && !self.runtime.hp.dead && !IsAiCharacter(&self.skill_environment) {
            self.reset_tower_actor(now)?;
        }
        self.runtime.resources.surface = room.movement_surface();
        self.place_in_scene(room.start.map_random_seed, now, point)?;
        self.objects.place_followers(GetMap(room));
        Ok(())
    }

    /// 战场和待机酒馆共用角色落点、控制权和物件世界初始化。
    pub fn place_in_scene(&mut self, seed: u32, now: i32, point: [i32; 2]) -> Result<()> {
        self.runtime.resources.statuses.room_seed = seed;
        let owner = self.runtime.network_identity.context("missing object owner")?;
        self.objects.reset_with_followers(owner, point);
        self.particles.reset_for_room();
        self.refresh_object_source()?;
        self.objects.install_scene(
            owner,
            !IsMyControlObject(&self.runtime),
            std::sync::Arc::from([]),
        );
        for (axis, coordinate) in self
            .runtime
            .physics
            .axes
            .iter_mut()
            .zip([point[0], point[1], 0])
        {
            axis.position = coordinate as f32;
        }
        CurrentAnimationProc(&mut self.runtime.resources.motions, now)?;
        Ok(())
    }
}

impl super::PathGate {
    /// 从左门进入面向右方，其余方向沿用角色原来的进门朝向规则。
    pub fn entry_facing(&self) -> crate::character::movement::MovementDirection {
        use crate::character::movement::MovementDirection;
        if self.direction == Direction::Left { MovementDirection::Right } else { MovementDirection::Left }
    }
    /// 491601 为左右与上下通道分别创建 92ACD0 的矩形。
    pub fn area(&self) -> [i32; 4] {
        self.direction.spawn_area(self.position)
    }
    /// 54F2B2、92AD50 使用脚底平面坐标和左闭右开区间。
    pub fn contains(&self, [x, y]: [i32; 2]) -> bool {
        let [l, t, w, h] = self.area();
        (l..l + w).contains(&x) && (t..t + h).contains(&y)
    }
}

impl Room {
    /// 首次入场、过图和复活都读取这一房间的 DGN、MAP 与阴影状态。
    pub fn movement_surface(&self) -> crate::character::character_entry::MovementSurface {
        crate::character::character_entry::MovementSurface {
            dungeon_index: i32::from(self.monster_difficulty.dungeon_index.unwrap_or_default()),
            map_index: i32::from(GetMapIndex(self)),
            shadow_type: self.shadow_type,
        }
    }

    /// 550EED 使用角色 +44 的 UID 乘 MAP +50 的地图编号，48F550 在扣除足迹后依次抽取 X、Y。
    pub fn spawn(&self, actor_id: u16, footprint: [i32; 2]) -> Result<[i32; 2]> {
        self.spawn_at(
            actor_id,
            footprint,
            self.start_area.context("missing dungeon start area")?,
        )
    }
    /// 550E7F 从来路所对应的通道矩形选择落点，沿用首房的种子及足迹检查。
    pub fn spawn_at(
        &self,
        actor_id: u16,
        footprint: [i32; 2],
        start_area: [i32; 4],
    ) -> Result<[i32; 2]> {
        self.spawn_seeded(
            u32::from(actor_id) * u32::from(GetMapIndex(self)),
            footprint,
            start_area,
        )
    }
    /// 48F550 的伪随机序列也接收 132 传入的出生种子。
    pub fn spawn_seeded(&self, seed:u32, footprint:[i32;2],start_area:[i32;4])->Result<[i32;2]>{
        self.collision.spawn_seeded(seed,footprint,start_area)
    }

    /// B1D739 传入练习席位的出场种子、足迹和对应矩形，通行检查保留各自组号。
    pub fn practice_spawn(
        &self, seed: u32, footprint: [i32; 2], area: [i32; 4], group: u16,
    ) -> Result<[i32; 2]> {
        self.collision.getPVPStartPos(seed, footprint, area, group)
    }
}

impl CNRDMap {
    /// 48F550 依次抽取两个维度的偏移量，容不下角色的维度取零且不消耗随机数。
    fn sample_start_area(
        random: &mut SeededRandom, footprint: [i32; 2], start_area: [i32; 4], team: i32,
    ) -> Result<CollisionFootprint> {
        let mut position = [0; 2];
        for (i, size) in footprint.into_iter().enumerate() {
            ensure!(size >= 0, "negative character footprint");
            let range = i64::from(start_area[i + 2]) - i64::from(size) + 1;
            let offset = if range > 0 {
                i64::from(random.next_value()) % range
            } else {
                0
            };
            position[i] = (i64::from(start_area[i]) + i64::from(size / 2) + offset).try_into()?;
        }
        ensure!(
            position
                .iter()
                .all(|&v| (i32::MIN + 200..=i32::MAX - 200).contains(&v)),
            "invalid start area"
        );
        Ok(CollisionFootprint {
            position: [position[0], position[1], 0],
            width: footprint[0],
            depth: footprint[1],
            team,
            bounded_by_map: true,
        })
    }

    /// 通道和待机地图在首次落点附近按角色足迹校正。
    pub fn spawn_seeded(&self, seed:u32, footprint:[i32;2],start_area:[i32;4])->Result<[i32;2]>{
        let actor = Self::sample_start_area(&mut SeededRandom { seed }, footprint, start_area, 0)?;
        self.character_spawn_position(actor, 0).context("no passable dungeon start point")
    }

    /// 48F820 每次失败继续在原矩形内取样，计数耗尽时返回最后一次结果。
    #[allow(non_snake_case)]
    pub fn getPVPStartPos(
        &self, seed: u32, footprint: [i32; 2], area: [i32; 4], group: u16,
    ) -> Result<[i32; 2]> {
        let mut random = SeededRandom { seed };
        let mut remaining = 1000;
        loop {
            let actor = Self::sample_start_area(&mut random, footprint, area, group.into())?;
            remaining -= 1;
            if crate::global::motion::IsMovablePosCollisionObject(self, &actor, 0, &[])
                || remaining == 0
            {
                let [x, y, _] = actor.position;
                return Ok([x, y]);
            }
        }
    }
}

/// 用十四列整数的摘要匹配经过宽屏修改的 TIL。生成阶段排除与原档重名的摘要。
fn original_gate(tile: &Tile) -> Option<&'static [[i32; 14]]> {
    use sha2::{Digest, Sha256};
    use std::{collections::BTreeMap, sync::LazyLock};
    #[derive(serde::Deserialize)]
    struct Gate {
        original: Vec<[i32; 14]>,
    }
    static GATES: LazyLock<BTreeMap<String, Gate>> = LazyLock::new(|| {
        serde_json::from_slice(include_bytes!("../../../../dnf-client/native/wide-gate-tiles.json"))
            .expect("invalid wide gate tiles")
    });
    let mut hash = Sha256::new();
    for cell in tile.pass_type.as_flattened() {
        hash.update(cell.to_le_bytes());
    }
    GATES.get(&format!("{:x}", hash.finalize())).map(|g| g.original.as_slice())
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
        let original = original_gate(tile).unwrap_or(&tile.pass_type);
        for j in 0..tile.pass_type.len().max(original.len()) {
            let y = top + i32::try_from(j)?;
            if !(0..self.rows() as i32).contains(&y) {
                continue;
            }
            let y = y as usize;
            for i in 0..14 {
                let value = tile.pass_type.get(j).map_or(0, |row| row[i]);
                let old_value = original.get(j).map_or(0, |row| row[i]);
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
                    // 每次叠门都在各自的旧值上取最大，后装入的门可能再次封住同一格。
                    let cell = [col, y];
                    let before = line[col % 14];
                    let old = self.original_gate_cells.get(&cell).copied();
                    let original = old.unwrap_or(before).max(old_value);
                    let wide = before.max(value);
                    line[col % 14] = wide;
                    if original != wide {
                        std::sync::Arc::make_mut(&mut self.original_gate_cells).insert(cell, original);
                    } else if old.is_some() {
                        std::sync::Arc::make_mut(&mut self.original_gate_cells).remove(&cell);
                    }
                }
            }
        }
        Ok(())
    }
}

impl Direction {
    /// 491601 的通道落点矩形同时用于普通换房与塔内出生。
    pub(super) fn spawn_area(self, [x,y]:[i32;2]) -> [i32;4] {
        match self {
            Direction::Left => [x, y - 53, 120, 106],
            Direction::Right => [x - 120, y - 53, 120, 106],
            Direction::Up | Direction::Down => [x - 70, y - 20, 140, 40],
        }
    }
}

#[cfg(test)]
include!("entry_test.rs");
