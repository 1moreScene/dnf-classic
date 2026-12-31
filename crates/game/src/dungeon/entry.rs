//! 首次加载时的角色资料、起始点和通道附加通行表。
use crate::global::animation::CurrentAnimationProc;
use crate::global::object::{GetMap, GetMapIndex, IsMyControlObject};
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

/// 换位已由连接确认、升级属性仍在传输时，命令 127 只取新技能槽与本连接掩码。
#[test]
fn review_boss_skill_snapshot() -> Result<()> {
    let mut data = PlayerData {
        stats_outdated: true,
        skill_info: Some(dnf_protocol::skill::SkillInfo {
            skills: vec![[0, 13, 1], [174, 14, 2]],
            ..Default::default()
        }),
        ..Default::default()
    };
    let mask = 0x5566;
    assert!(LoadingValues::from_player(&data).is_err());
    assert_eq!(LoadingValues::skill_value(&data, mask)?, u32::from(mask));
    data.skill_info.as_mut().unwrap().swap([0, 216]);
    assert_eq!(
        LoadingValues::skill_value(&data, mask)?,
        (216 * 14) ^ u32::from(mask)
    );
    Ok(())
}

impl crate::jobs::player::PlayerCharacter {
    /// 跨房间的玩家和 APC 重新绑定物件世界、地图种子和动作时钟。
    pub fn place_in_room(&mut self, room: &Room, now: i32, point: [i32; 2]) -> Result<()> {
        // 550736…550826 只对死亡之塔的存活角色执行 +35C。
        if room.monster_difficulty.tower && !self.runtime.hp.dead {
            self.leave_driver_scene(true)?;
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
}

impl CNRDMap {
    /// 48F550 在通道或战场矩形内按种子选点，再按角色足迹校正。待机地图没有地下城 Room。
    pub fn spawn_seeded(&self, seed:u32, footprint:[i32;2],start_area:[i32;4])->Result<[i32;2]>{
        let mut random = SeededRandom {seed};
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
        self.character_spawn_position(
            CollisionFootprint {
                position: [position[0], position[1], 0],
                width: footprint[0],
                depth: footprint[1],
                team: 0,
                bounded_by_map: true,
            },
            0,
        ).context("no passable dungeon start point")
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
