//! 4F86A0、94546D 的场地 NPC。使用 NPC 注册表和原脚底排序，和战斗召唤对象分开。
use super::*;
use dnf_game::{
    animation::{AnimationClip, CNRDAnimation},
    world::{CNRDMap, CollisionFootprint},
};
use dnf_protocol::peer::{NPC_NETWORK, SummonNpcPacket};
use dnf_pvf::{
    Archive,
    ani::Animation,
    appearance::numbered_paths,
    passive_object::declarations,
    ui::{Control, Parameters},
};

pub(super) struct FieldNpc {
    pub uid: u16,
    pub position: [i32; 3],
    pub end: i32,
    start: i32,
    right: bool,
    path: String,
    name: dnf_pvf::character::TextValue,
    clock: CNRDAnimation,
    alpha: u8,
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
    let right = p.runtime.resources.facing == MovementDirection::Right;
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
        self.npcs.retain(|npc| now.wrapping_sub(npc.end) < 0);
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
        let paths = numbered_paths(&pvf.read("npc/npc.lst")?)?;
        let file = format!(
            "npc/{}",
            paths.get(&u32::from(p.index)).context("unknown NPC")?
        );
        let fields = declarations(&pvf.read(&file)?)?;
        let animation = fields
            .iter()
            .find(|f| f.tag == "[field animation]")
            .context("missing field animation")?;
        let path = relative(&file, animation.first()?)?;
        let field_name = fields
            .iter()
            .find(|f| f.tag == "[field name]")
            .context("missing NPC field name")?;
        let name = dnf_pvf::character::TextValue::reference(field_name.first()?)?;
        let clip =
            AnimationClip::from_animation(&Animation::parse_for_playback(&pvf.read(&path)?)?)?;
        let [x, y, z] = p.position.map(i32::from);
        let map = self.world.collision_map();
        let [x, y] = CNRDMap::find_position([x, y], 200, |x, y| {
            map.can_place_character(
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
        self.npcs.push(FieldNpc {
            uid: p.uid,
            position: [x, y, z],
            end: now.wrapping_add(duration),
            start: now,
            path,
            name,
            right: p.right,
            clock: CNRDAnimation::new(clip.into(), now)?,
            alpha: 0,
        });
        Ok(())
    }
}

impl FieldNpc {
    /// 4A2600、4A39BA 用独立的一秒透明度计时，不延后生存时钟。
    pub(super) fn advance(&mut self, now: i32) -> Result<()> {
        self.alpha =
            dnf_game::random::interpolate_range(0., 255., now.wrapping_sub(self.start), 1000) as u8;
        self.clock.advance(now)?;
        Ok(())
    }
    /// 以 NPC 自己的 ANI 原点、朝向和透明度绘制。
    pub(super) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        world: &MapScene,
        font: &mut crate::font::Font,
    ) -> Result<()> {
        let pos = world.screen_position(self.position, Layer::Normal);
        let id = scene.add_control(
            Control::new(
                format!("field-npc-{}", self.uid),
                pos,
                Parameters::Animation {
                    path: self.path.clone(),
                },
            )?,
            assets,
        )?;
        scene.sync_game_animation(id, &self.clock, !self.right, 1.)?;
        scene.set_alpha(id, self.alpha)?;
        // 4A47CC 取第零帧的裁剪上沿，4A2F7A 额外上移 16，按场地名居中绘制。
        let height = assets
            .animation(&self.path)?
            .frames
            .first()
            .context("empty NPC animation")?
            .bounds(assets, 1.)?
            .top;
        let name = assets.script_text(&self.name)?;
        let width = font.width(&name)?;
        crate::layout::styled_text(
            scene,
            assets,
            font,
            &format!("field-npc-name-{}", self.uid),
            &name,
            [pos[0] - width / 2, pos[1] - height - 16],
            dnf_pvf::ui::TextStyle {
                string_id: 0,
                width: u16::MAX,
                alignment: 0,
                bold: false,
                outline: true,
                line_limit: 1,
                rgba: 0xff9bc8e6_u32.to_le_bytes(),
            },
        )?;
        Ok(())
    }
}
