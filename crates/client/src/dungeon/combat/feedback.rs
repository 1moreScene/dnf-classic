//! A52780 地面名称、4F0800 物品和 4EFCC0 金币的角色跟随动画。
use super::*;
use crate::animation::{Clip, Frame, Player};
use std::sync::Arc;

/// A52890 根据实际物品编号和实例数量选取格式，装备附加值为品级种子。
pub(super) fn field_label(
    assets: &Assets,
    fields: &dnf_pvf::equipment::ItemFields,
    item: GroundItem,
) -> Result<(String, [u8; 4])> {
    use crate::game_ui::item_info::{instance_name, name_color};
    if item.index == 0 {
        return Ok((format!("{}G", item.additional), [255; 4]));
    }
    let slot = assets
        .equipped_catalog()?
        .0
        .get(&item.index)
        .map(|e| e.slot);
    let mut name = instance_name(assets, fields, slot, 0)?;
    if slot.is_none() && item.additional > 1 && !name.is_empty() {
        let count = assets
            .strings
            .getStr(46031)?
            .replacen("%d", &item.additional.to_string(), 1);
        name.push_str(&format!("({count})"));
    }
    Ok((name, name_color(fields, slot).to_le_bytes()))
}

enum Recipient {
    Actor(u16),
    Seat(u8),
}

pub(super) struct Pickup {
    recipient: Recipient,
    above: i32,
    images: Vec<Player>,
}

impl Pickup {
    /// 4F0872 取物品常规图标。42D71F 为掷点结果预留 500 毫秒。
    pub(super) fn item(assets: &mut Assets, winner: u16, index: u32, rolled: bool) -> Result<Self> {
        let icon = assets.equipped_catalog()?.icon(index)?;
        let image = (icon.path.clone(), icon.frame);
        let size = assets.sprite(&image.0, image.1)?.canvas;
        Ok(Self {
            recipient: Recipient::Actor(winner),
            above: 20,
            images: vec![rise(
                image,
                size.map(|v| -(v / 2)),
                if rolled { 500 } else { 0 },
            )],
        })
    }

    /// 4EFE45 依次累加原画布宽度，整串相对角色居中。第十帧表示 G。
    pub(super) fn gold(assets: &mut Assets, seat: u8, amount: u32) -> Result<Self> {
        let path = "common/etc/moneyup.img";
        let mut glyphs = Vec::new();
        let mut width = 0;
        for n in amount
            .to_string()
            .bytes()
            .map(|b| i32::from(b - b'0'))
            .chain([10])
        {
            let [w, h] = assets.sprite(path, n)?.canvas;
            glyphs.push((n, width, h));
            width += w;
        }
        let images = glyphs
            .into_iter()
            .map(|(n, x, h)| rise((path.into(), n), [x - width / 2, -(h / 2)], 0))
            .collect();
        Ok(Self {
            recipient: Recipient::Seat(seat),
            above: 45,
            images,
        })
    }

    /// 同一串的帧长相同，最后一帧结束时整串移除。
    pub(super) fn advance(&mut self, elapsed: u64) -> bool {
        for p in &mut self.images {
            p.advance(elapsed);
        }
        !self.images[0].state.finished
    }
}

/// 4EFF48、4F0875 共用空帧、上移三十像素的插值帧和停留帧。
fn rise(image: (String, i32), [x, y]: [i32; 2], delay: u64) -> Player {
    let frames = [
        (delay, None, y, false),
        (300, Some(image.clone()), y, true),
        (600, Some(image), y - 30, false),
    ]
    .into_iter()
    .map(|(delay, image, y, interpolate)| Frame {
        shadow: false,
        centered: false,
        image,
        position: [x, y],
        delay,
        interpolate,
        rgba: [255; 4],
        scale: [1.; 2],
        rotation: 0.,
        effect: 0,
        effect_rgb: None,
        flip: 0,
        clip: None,
        flag: None,
        sound: None,
        loop_start: false,
        loop_end: None,
        loop_target: None,
    })
    .collect();
    let mut player = Player::new(Arc::new(Clip {
        global_shadow: false,
        frames,
        looping: false,
    }));
    player.advance(0);
    player
}

impl DungeonScene {
    /// A52780 以当前三轴投影上移十像素为底边，选中项最后绘制，避免重叠时遮住拾取目标。
    pub(in crate::dungeon) fn draw_drop_names(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut crate::font::Font,
    ) -> Result<()> {
        let combat = &self.combat;
        let selected = combat.loot.selected;
        let drops = combat
            .ground
            .values()
            .filter(|d| Some(d.item.uid) != selected)
            .chain(selected.and_then(|uid| combat.ground.get(&uid)));
        for d in drops {
            if d.label.is_empty() {
                continue;
            }
            let [x, y] = self.world.screen_position(d.position, d.layer());
            let id = crate::layout::text(
                scene,
                assets,
                font,
                &format!("drop-name-{}", d.item.uid),
                &d.label,
                [x, y - 10, u16::MAX.into(), font.height],
                d.color,
            )?;
            scene.set_text_layout(
                id,
                crate::scene::TextLayout::Popup {
                    selected: Some(d.item.uid) == selected,
                },
            )?;
        }
        Ok(())
    }

    /// 521B70 挂到实际获得者上，角色移动或跳跃时保留头顶的相对高度。
    pub(in crate::dungeon) fn draw_pickups(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        owner: &ActiveCharacter,
        seat: u8,
    ) -> Result<()> {
        for (i, pickup) in self.combat.loot.pickups.iter().enumerate() {
            let matches = match pickup.recipient {
                Recipient::Actor(id) => owner.actor_id == id,
                Recipient::Seat(n) => seat == n,
            };
            if !matches {
                continue;
            }
            let actor = &owner.player.runtime;
            let [x, y, z] = actor.position();
            let [px, py] = self
                .world
                .screen_position([x, y, z + actor.height + pickup.above], Layer::Normal);
            for (j, player) in pickup.images.iter().enumerate() {
                let frame = player.visual();
                let Some((path, n)) = frame.image else {
                    continue;
                };
                let [dx, dy] = frame.position;
                crate::layout::image(
                    scene,
                    assets,
                    &format!("pickup-{i}-{j}"),
                    &path,
                    n,
                    [px + dx, py + dy],
                )?;
            }
        }
        Ok(())
    }
}
