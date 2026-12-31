//! A44130 在屏幕边缘显示目标的图标与名字；5B2119 另将卫星定位挂在受体头顶。
use super::{ActiveCharacter, Assets, DungeonScene, Layer, Scene};
use crate::{
    font::Font,
    layout::{image, styled_text},
    town::mobile,
};
use anyhow::Result;
use dnf_pvf::ui::{Control, Parameters, TextStyle};

/// A44158…A441AD 沿实际画幅向两侧留出 20，纵向在画面外时连名字一起跳过。
fn edge(scene: &Scene, [x, y]: [i32; 2]) -> Option<bool> {
    let view = scene.screen_view();
    if !(0..mobile::HEIGHT).contains(&y)
        || (view.left - 20..view.left + view.width + 20).contains(&x)
    {
        return None;
    }
    Some(x >= view.left + view.width)
}

/// A4C977 初始化两个宽 72 的单行描边样式。角色与卫星定位使用不同的左右帧。
fn draw_edge(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    key: &str,
    point: [i32; 2],
    player: bool,
    name: &str,
    rgba: [u8; 4],
) -> Result<()> {
    let Some(right) = edge(scene, point) else {
        return Ok(());
    };
    let view = scene.screen_view();
    let end = view.left + view.width;
    let frame = if right { 90 } else { 88 } - i32::from(player);
    let x = if right { end - 21 } else { view.left + 12 };
    image(
        scene,
        assets,
        &format!("{key}-arrow"),
        "interface/base.img",
        frame,
        [x, point[1] - 70],
    )?;
    let x = if right { end - 95 } else { view.left + 24 };
    styled_text(
        scene,
        assets,
        font,
        &format!("{key}-name"),
        name,
        [x, point[1] - 67],
        TextStyle {
            string_id: -1,
            width: 72,
            alignment: if right { 2 } else { 0 },
            bold: false,
            outline: true,
            line_limit: 1,
            rgba,
        },
    )?;
    Ok(())
}

impl DungeonScene {
    /// 705476…705579 提交活动敌人，5B2129 限制锁定图仅对来源一方可见。
    pub(super) fn draw_radar(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        active: &ActiveCharacter,
        hud: bool,
    ) -> Result<()> {
        let team = self
            .pvp
            .as_ref()
            .and_then(|p| p.team(active.actor_id).ok())
            .unwrap_or(0);
        let mut drawn = std::collections::BTreeSet::new();
        for p in std::iter::once(&active.player)
            .chain(self.others.iter().map(|m| &m.active.player))
            .chain(self.combat.battle.apcs.iter().map(|a| &a.player))
        {
            for c in p.radar_contacts(team) {
                if hud {
                    if !c.label || !std::ptr::eq(p, &active.player) {
                        continue;
                    }
                } else if c.mark.is_none() || !drawn.insert(c.id) {
                    continue;
                }
                let mon = self
                    .combat
                    .battle
                    .monsters
                    .iter()
                    .find(|m| !m.acknowledged && m.identity() == c.id);
                let apc = self
                    .combat
                    .battle
                    .apcs
                    .iter()
                    .zip(&self.combat.apc_views)
                    .find(|(a, _)| !a.acknowledged && a.identity() == c.id);
                let member = self
                    .others
                    .iter()
                    .find(|m| m.active.player.runtime.network_identity == Some(c.id));
                let (position, height) = if let Some(m) = mon {
                    (m.position(), m.hit_height())
                } else if let Some((a, _)) = apc {
                    (a.player.runtime.position(), a.player.runtime.height)
                } else if let Some(m) = member {
                    (
                        m.active.player.runtime.position(),
                        m.active.player.runtime.height,
                    )
                } else {
                    continue;
                };
                let [x, y] = self.world.screen_position(position, Layer::Normal);
                let key = format!("radar-{}-{}", c.id[0], c.id[1]);
                if hud {
                    let point = self
                        .world
                        .camera_zoom
                        .map_or([x, y], |zoom| zoom.point([x, y]));
                    if edge(scene, point).is_none() {
                        continue;
                    }
                    let name = if let Some(m) = mon {
                        super::monster_name::display_name(assets, m)?
                    } else if let Some((_, view)) = apc {
                        view.character.name.clone()
                    } else if let Some(m) = member {
                        m.view.character.name.clone()
                    } else {
                        continue;
                    };
                    let rgba = if c.affected {
                        [210, 0, 255, 255]
                    } else {
                        [0, 0, 255, 255]
                    };
                    draw_edge(scene, assets, font, &key, point, false, &name, rgba)?;
                } else if let Some((path, clock)) = c.mark {
                    let id = scene.add_control(
                        Control::new(
                            key,
                            [x, y - height],
                            Parameters::Animation {
                                path: path.to_owned(),
                            },
                        )?,
                        assets,
                    )?;
                    scene.sync_game_animation(id, clock, false, 1.)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "launcher_satellite_test.rs"]
mod tests;
