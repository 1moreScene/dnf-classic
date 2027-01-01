//! 4F86A0、94546D 的场地 NPC。使用 NPC 注册表和原脚底排序，和战斗召唤对象分开。
use dnf_game::global::animation::{CreateAnimation, ProcAnimation};
use dnf_game::global::motion::IsMovablePosCollisionObject;
use dnf_game::global::object::GetDirection;
use super::*;
use dnf_game::{
    animation::{AnimationClip, CNRDAnimation},
    dungeon::{is_dungeon_npc, npc_waits_for_result},
    world::{CNRDMap, CollisionFootprint},
};
use dnf_protocol::peer::{NPC_NETWORK, SummonNpcPacket};
use dnf_pvf::{
    Archive,
    ani::Animation,
    npc::Npc,
    ui::{Control, Parameters},
};

pub(super) struct FieldNpc {
    pub uid: u16,
    pub position: [i32; 3],
    pub end: i32,
    start: i32,
    right: bool,
    pub from_map: bool,
    index: u32,
    npc: Npc,
    clock: CNRDAnimation,
    alpha: u8,
}

/// 52006E..520142 按本房间 MAP 的 [NPC] 顺序分配编号，保留原朝向和三轴坐标。
pub(super) fn map_npcs(pvf: &Archive, world: &MapScene, now: i32) -> Result<Vec<FieldNpc>> {
    world
        .map
        .npcs
        .iter()
        .enumerate()
        .filter(|(_, row)| !npc_waits_for_result(&world.map, row.id))
        .map(|(uid, row)| {
            FieldNpc::new(
                pvf,
                row.id.try_into()?,
                uid.try_into()?,
                row.position,
                row.direction == "[right]",
                now,
                None,
            )
        })
        .collect()
}

/// 4F86D2、4F86D7 取角色前方 100，Z 为零，51E7F0 分配房间内独立编号。
pub(super) fn make_packet(
    active: &mut ActiveCharacter,
    index: u32,
    now: i32,
) -> Result<SummonNpcPacket> {
    use dnf_game::character::movement::MovementDirection;
    let p = &mut active.player;
    let [x, y, _] = p.runtime.position();
    let right = GetDirection(&p.runtime.resources) == MovementDirection::Right;
    Ok(SummonNpcPacket {
        index: index.try_into()?,
        uid: p.objects.allocate_summon(NPC_NETWORK, now)?[1],
        right,
        position: [(x + if right { 100 } else { -100 }) as i16, y as i16, 0],
    })
}

impl DungeonScene {
    /// 每帧在绘制前淘汰已到期的场地对象，不让后续帧重复推进动画。
    pub(super) fn advance_npcs(&mut self, now: i32) -> Result<()> {
        self.npcs
            .retain(|npc| npc.from_map || now.wrapping_sub(npc.end) < 0);
        for npc in &mut self.npcs {
            npc.advance(now)?;
        }
        Ok(())
    }

    /// 9454DD 通过 NPC.LST 创建场地对象，94554F 按 200 范围、步长 3 修正落点。
    pub(super) fn place_npc(
        &mut self,
        pvf: &Archive,
        p: SummonNpcPacket,
        duration: i32,
        now: i32,
    ) -> Result<()> {
        let [x, y, z] = p.position.map(i32::from);
        let map = self.world.collision_map();
        let [x, y] = CNRDMap::find_position([x, y], 200, |x, y| {
            IsMovablePosCollisionObject(
                map,
                &CollisionFootprint {
                    position: [x, y, 0],
                    width: 1,
                    depth: 1,
                    team: 200,
                    bounded_by_map: true,
                },
                0,
                &[],
            )
        })
        .unwrap_or([x, y]);
        self.npcs.push(FieldNpc::new(
            pvf,
            p.index.into(),
            p.uid,
            [x, y, z],
            p.right,
            now,
            Some(duration),
        )?);
        Ok(())
    }

    /// AA75AD..AA78FB 按控制角色落点安置 MAP 声明，地图实例的编号空间独立于同伴召唤。
    pub(super) fn place_result_npcs(
        &mut self,
        pvf: &Archive,
        local: &ActiveCharacter,
        now: i32,
    ) -> Result<()> {
        use dnf_game::character::movement::MovementDirection;
        let host = self.combat.battle.host_actor();
        let actor = self
            .others
            .iter()
            .find(|m| m.active.actor_id == host)
            .map_or(local, |m| &m.active);
        let runtime = &actor.player.runtime;
        let [mut x, mut y, _] = runtime.position();
        let map = self.world.collision_map();
        let width = map.tiles.len() as i32 * crate::town::TILE_WIDTH;
        let valid = |x, y| {
            IsMovablePosCollisionObject(
                map,
                &CollisionFootprint {
                    position: [x, y, 0],
                    width: 1,
                    depth: 1,
                    team: 200,
                    bounded_by_map: true,
                },
                0,
                &[],
            )
        };
        if x < 0 && y < 0 {
            [x, y] = CNRDMap::find_position_step([width / 2, 270], 300, 10, valid)
                .unwrap_or([width / 2, 270]);
        }
        x += if GetDirection(&runtime.resources) == MovementDirection::Right {
            80
        } else {
            -80
        };
        if x <= 200 {
            x = 200;
        } else if x >= width - 200 {
            x = width - 200;
        }
        let point = if x > width - 300 || (x >= 300 && valid(x - 100, y)) {
            [x - 100, y, 0]
        } else if x < 300 || valid(x + 100, y) {
            [x + 100, y, 0]
        } else {
            [x, y + 10, 0]
        };
        for (uid, row) in self.world.map.npcs.iter().enumerate() {
            if npc_waits_for_result(&self.world.map, row.id) {
                self.npcs.push(FieldNpc::new(
                    pvf,
                    row.id.try_into()?,
                    uid.try_into()?,
                    point,
                    row.direction == "[right]",
                    now,
                    None,
                )?);
            }
        }
        Ok(())
    }
}

impl FieldNpc {
    /// 地图对象随房间回收。只有物品召唤携带单独的存活期限。
    pub(super) fn new(
        pvf: &Archive,
        index: u32,
        uid: u16,
        position: [i32; 3],
        right: bool,
        now: i32,
        duration: Option<i32>,
    ) -> Result<Self> {
        let npc = Npc::load(pvf, index)?;
        let clip = AnimationClip::from_animation(&Animation::parse_for_playback(
            &pvf.read(&npc.animation)?,
        )?)?;
        Ok(Self {
            uid,
            position,
            right,
            index,
            npc,
            start: now,
            from_map: duration.is_none(),
            end: now.wrapping_add(duration.unwrap_or_default()),
            clock: CreateAnimation(clip.into(), now)?,
            // 4A4E41 默认不淡入，94557F 只为物品召唤调用 4A2600。
            alpha: if duration.is_none() { 255 } else { 0 },
        })
    }
    /// 4A2600、4A39BA 用独立的一秒透明度计时，不延后生存时钟。
    pub(super) fn advance(&mut self, now: i32) -> Result<()> {
        if !self.from_map {
            self.alpha =
                dnf_game::random::interpolate_range(0., 255., now.wrapping_sub(self.start), 1000) as u8;
        }
        ProcAnimation(&mut self.clock, now)?;
        Ok(())
    }
    /// 以 NPC 自己的 ANI 原点、朝向和透明度绘制。
    pub(super) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        world: &MapScene,
        entry: &DungeonEntry,
        font: &mut crate::font::Font,
    ) -> Result<()> {
        let pos = world.screen_position(self.position, Layer::Normal);
        let name = if self.from_map {
            format!("map-npc-{}", self.uid)
        } else {
            format!("field-npc-{}", self.uid)
        };
        let id = scene.add_control(
            Control::new(
                &name,
                pos,
                Parameters::Animation {
                    path: self.npc.animation.clone(),
                },
            )?,
            assets,
        )?;
        scene.sync_game_animation(id, &self.clock, !self.right, 1.)?;
        scene.set_alpha(id, self.alpha)?;
        if entry.is_arena() || !is_dungeon_npc(self.index) {
            scene.draw_npc_name(assets, font, id, &self.npc, &name)?;
            return Ok(());
        }
        scene.register_npc(assets, font, id, self.index, &self.npc, &name)
    }
}

#[cfg(test)]
#[path = "npc_test.rs"]
mod tests;
